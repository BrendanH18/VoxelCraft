//! Fixed gameplay tick coordination, separate from frame rendering.
use super::*;

impl Game {
    /// v1.14 Track 19, second review: how far through its tick what waits in
    /// a frozen game is drawn (`getGameTimeDeltaPartialTick(false)`): at its
    /// end while it is frozen, or what was moving would go through its last
    /// tick for ever. The players move on, and what carries one, which
    /// `Entities::frozen` tells apart.
    pub(super) fn frozen_alpha(&self, alpha: f64) -> f64 {
        if self.tick_rate.runs_normally() { alpha } else { 1.0 }
    }

    /// R15c (AUT-02): the moving-piston block entities, after the entities
    /// moved, then the pushes they made. R15d (AUT-01b): the vibration
    /// listeners' block-entity tick first, with every game event the
    /// entities posted this tick delivered.
    pub(super) fn tick_moving_pistons_and_push(&mut self) {
        self.mobs.entities.flush_sculk_events(&mut self.world);
        self.world.tick_sculk();
        self.world.tick_daylight_detectors();
        self.world.tick_moving_pistons();
        if self.world.has_entity_pushes() {
            if self.has_host() {
                crate::world::piston::push_player(&self.world, &mut self.session.player);
            }
            for bot in self.agents.players.values_mut().filter(|b| b.active) {
                crate::world::piston::push_player(&self.world, &mut bot.agent.session.player);
            }
            self.mobs.entities.apply_piston_pushes(&self.world);
        }
    }

    /// One fixed gameplay step. Rendering and worker polling never
    /// change the amount of simulation time advanced here.
    pub(super) fn tick(&mut self) {
        // A view can close between frames. Drop its ear before any
        // level plays sounds, including when the last extra view closed.
        if self.has_host() {
            self.sync_listeners();
        }
        self.settle_bonus_chest();
        self.begin_mod_tick();
        // v1.7 Track 5: `TickRateManager.tick` starts the server tick; a
        // frozen game runs only its players.
        self.tick_rate.tick();
        let runs = self.tick_rate.runs_normally();
        // v1.12 Track 1: the level that counts the game time hasn't yet.
        self.across.time_counted = false;
        self.resolve_loaded_books();
        // v1.6 Track 2: `MinecraftServer.tickChildren` runs the function
        // tags before anything else.
        self.tick_functions();
        self.share_loot_text();
        // v1.0 final F11: every level ticks each game tick, in Java's order
        // (the Overworld, the Nether, the End): first those before the
        // host's, then the host's, then those after it ([`super::levels`]).
        // R15c (ENV-05): `ServerClockManager.tick`: every clock advances once a
        // server tick while `advance_time` holds; the End's has its own count.
        if runs && self.gamerules.bool("advance_time") {
            self.end_clock = self.end_clock.saturating_add(1);
        }
        // R13b: villagers' POI tickets in the dimensions they left.
        self.share_foreign_claims();
        self.tick_levels(true);
        // v1.0 second gap round R8b: the curse's particle ages and goes.
        self.elder_curse = self.elder_curse.map(|a| a + 1).filter(|&a| a < crate::entity::model::CURSE_TICKS);
        self.tick_attended();
        self.mod_level_tick();
        // R16c: the merchant's yes or no as its payment slots change.
        self.trade_notify();
        self.mount_gear_notify();
        self.tick_levels(false);
        if runs {
            // v1.5 Track 4: the other levels' command blocks, after their tick.
            self.run_command_blocks();
        }
        // v1.12 Track 1: what commands run in the levels did for players'
        // screens and players of other levels.
        self.flush_deferred_commands();
        self.show_waiting_menus();
        self.take_pearl_trip();
        // v1.10 Track 1: guests' trips between levels: pearls that landed
        // in another, then the arrivals whose ground has loaded.
        self.take_guest_pearl_trips();
        self.resolve_player_trips();
        self.take_spectators_along();
        self.open_waiting_levels();
        // v1.5 Track 2: the criteria follow what this tick did.
        self.track_scores();
        // v1.8 Track 7: the locator bar's waypoints, where this tick left
        // everyone.
        self.tick_waypoints();
        // v1.13 Track 0: the whole game is in place, so mods hear the tick.
        self.end_mod_tick();
    }

    /// The host's level's tick, with the host's own.
    fn tick_attended(&mut self) {
        // v1.0 final F11: its tickets (portals, pearls far away) load and
        // tick chunks beyond the players' own.
        self.update_level_tickets();
        // v1.0 gap Track 8f: a host watching the End credits has left the
        // level with their chunk tickets (`showEndCredits`), so only the
        // other players keep chunks ticking. v1.11 Track 0: as with no host.
        let host_pos = (self.has_host() && self.credits.is_none()).then_some(self.session.player.pos);
        self.world.set_simulation_players_with_host(
            host_pos,
            self.agents.players.values().filter(|b| b.active).map(|b| b.agent.session.player.pos),
            std::iter::once(self.session.mode == voxelcraft::rules::GameMode::Spectator).chain(
                self.agents
                    .players
                    .values()
                    .filter(|b| b.active)
                    .map(|b| b.agent.session.mode == voxelcraft::rules::GameMode::Spectator),
            ),
        );
        // v1.0 gap Track 8f: pearls leave and come back with their owners.
        self.sync_owned_pearls();
        self.world.set_tile_drops(self.gamerules.bool("block_drops"));
        // Before any interaction this tick: breaking a cart or lighting a TNT
        // cart reads these rules directly in Java.
        self.mobs.entities.entity_drops = self.gamerules.bool("entity_drops");
        self.mobs.entities.block_drops = self.gamerules.bool("block_drops");
        self.mobs.entities.tnt_explodes = self.gamerules.bool("tnt_explodes");
        self.world.rules =
            crate::world::WorldRules { difficulty: self.difficulty.id(), ..self.gamerules.world_rules() };
        let dt = crate::simulation::TICK_SECONDS;
        // v1.11 Track 0: a dedicated server has no host to move or hurt.
        let host = self.has_host();
        let (input, arriving, moved) = if host { self.tick_host_moves() } else { (MoveInput::default(), false, 0.0) };
        // Framed maps mark their frames every 10 ticks, as Java's server
        // entity ticks a framed map (BLD-05b).
        if self.world.maps.game_ticks.is_multiple_of(10) {
            let frames = voxelcraft::entity::decor::framed_maps(&self.mobs.entities.decor);
            self.world.sync_frame_markers(&frames);
        }
        // v1.7 Track 5: a frozen game's weather and time stand still.
        let runs = self.tick_rate.runs_normally();
        if runs {
            self.weather.update_rules(dt, self.gamerules.bool("advance_weather"));
        }
        // v1.14 Track 4: after the weather, and in a frozen game too, as in
        // `ServerLevel.tick`.
        self.update_sleep();
        // Java's isRaining compares the faded rain level, not the target state.
        self.world.raining = self.weather.is_raining() && self.dimension.has_sky();
        // R18: the faded level, for `BEES_STAY_IN_HIVE`.
        self.world.rain_level = if self.dimension.has_sky() { self.weather.rain_level() } else { 0.0 };
        self.update_weathering(runs);
        if host {
            self.tick_host_vitals(dt, arriving, moved);
        } else {
            self.border_damage();
        }
        let now = std::time::Instant::now();
        if host {
            let acting = !self.menu.is_open() && !self.console.open && self.mouse_grabbed && !self.inventory_open;
            self.act(acting, dt);
            self.tick_server_destroy();
            // v1.0 R2: `Gui.tick` and `LocalPlayer.hurtTo` for every player's hearts.
            let v = &self.session.vitals;
            self.hearts.tick(v.health, !v.is_dead(), now);
        }
        for (name, bot) in &self.agents.players {
            let v = &bot.agent.session.vitals;
            self.seat_hearts.entry(name.clone()).or_default().tick(v.health, !v.is_dead(), now);
        }
        self.seat_hearts.retain(|name, _| self.agents.players.contains_key(name));
        self.drive_lan(dt);
        self.drive_pads(dt);
        self.tick_agents();
        // v1.10 Track 1: the guests' own portals.
        self.guest_portals();
        self.finish_advancements();
        self.explode_anchors();
        self.ride_minecarts(input);
        // R18: the sound instances (loops that follow their entity) the
        // host hears; the guests' go in their snapshots.
        if host {
            self.tick_sound_instances();
        }
        // Detectors share Java's skyDarken with spawning, then apply the sun
        // angle themselves (DaylightDetectorBlock.updateSignalStrength).
        let ticks = (self.day_time.rem_euclid(1.) * 24000.).floor() as u32;
        let darken = crate::simulation::lighting::SpawnLight::for_dimension(
            self.dimension,
            ticks,
            self.weather.rain_level(),
            self.weather.thunder_level(),
        )
        .sky_darken;
        let sun_angle = if self.dimension == crate::world::terrain::Dimension::Overworld {
            crate::simulation::lighting::sun_angle(ticks)
        } else {
            0.0
        };
        self.world.set_redstone_daylight(self.day_time, darken, sun_angle);
        // Plates name whoever pressed them as their game event's source.
        let source = |s: &voxelcraft::session::PlayerSession| crate::world::vibration::EventSource {
            untargetable: s.mode.is_creative(),
            ..crate::world::vibration::EventSource::player(s.id, s.player.sneaking)
        };
        let players =
            std::iter::once((self.session.player.pos, self.session.player.collision_shape(), source(&self.session)))
                .filter(|_| host && self.session.mode != GameMode::Spectator && self.session.vitals.health > 0.0)
                .chain(
                    self.agents
                        .players
                        .values()
                        .filter(|b| {
                            b.active
                                && b.agent.session.mode != GameMode::Spectator
                                && b.agent.session.vitals.health > 0.0
                        })
                        .map(|b| {
                            (
                                b.agent.session.player.pos,
                                b.agent.session.player.collision_shape(),
                                source(&b.agent.session),
                            )
                        }),
                );
        self.world.redstone_contacts_from(players, &self.mobs.entities);
        // Spectators view the slots without lifting lids, making sounds
        // or powering trapped chests, whichever input path opened them.
        let keyboard = match self.body.container {
            super::Container::Chest(p) if self.inventory_open && self.session.mode.can_interact() => Some(p),
            _ => None,
        };
        let opens = |name: &str| self.agents.players.get(name).is_some_and(|b| b.agent.session.mode.can_interact());
        let pads = self.pads.open_chests().filter_map(|(name, p)| opens(name).then_some(p));
        let open: Vec<_> = keyboard.into_iter().chain(pads).chain(self.open_chests()).collect();
        // v0.16 Track B: open shulker boxes lift their lids.
        self.world.set_shulker_viewers(&open);
        // v0.18 Track 9: chest lids and barrel tops, with their sounds.
        self.world.set_container_viewers(&open);
        self.world.set_chest_viewers(open);
        // v1.0 Track 9: vehicle stores closing post `container_close`.
        let vehicles = self.viewed_vehicles();
        self.mobs.entities.set_vehicle_viewers(vehicles);
        // v1.2 Track 4 (PLY-02c): falling blocks collide with boats,
        // shulkers and still happy ghasts.
        self.world.set_falling_solids(self.mobs.entities.collidable_boxes());
        // v1.7 Track 5: the world past the players (blocks, the border,
        // scheduled functions, entities, block entities and time) waits
        // while the game is frozen (`isEntityFrozen`, `runsNormally`).
        if !runs {
            // `entityManager.tick` runs in a frozen game as well: entities
            // leave with their chunks and come back with them. Those made
            // meanwhile get their numbers, by which guests know them.
            self.mobs.entities.ensure_mob_ids();
            self.mobs.entities.sync_chunk_entities(&mut self.world);
            // Nothing is drawn between two places it isn't moving between
            // (`getGameTimeDeltaPartialTick` for what is frozen).
            self.mobs.entities.snapshot_positions();
            self.world.snapshot_falling_positions();
            self.tick_particles();
            return;
        }
        // v1.6 Track 2: scheduled functions, at the game time just reached
        // (v1.12 Track 1: `ServerLevel.tickTime`, in the Overworld's tick,
        // after the border's move and before the block ticks).
        self.tick_border_and_time();
        // v1.11 Track 0: with no host the world ignores this position (as
        // in a background level, its players were registered above).
        crate::simulation::tick_world_rules_after_time(
            &mut self.world,
            if host { self.session.player.pos } else { DVec3::ZERO },
            self.gamerules.int("fire_spread_radius_around_player") != 0,
            self.gamerules.int("random_tick_speed") as u32,
        );
        // v1.5 Track 4: command blocks whose scheduled tick fired (and
        // command block minecarts set off last tick) run their commands.
        self.sync_operators();
        self.run_command_blocks();
        // Shriekers that heard a player check everyone's warning levels.
        {
            let mut players = Vec::new();
            if host {
                let host = &mut self.session;
                players.push(crate::world::sculk::ShriekPlayer {
                    id: host.id,
                    pos: host.player.pos,
                    alive: !host.vitals.is_dead(),
                    spectator: host.mode == GameMode::Spectator,
                    untargetable: host.mode.is_creative(),
                    tracker: &mut host.vitals.warden,
                });
            }
            for bot in self.agents.players.values_mut().filter(|b| b.active) {
                let s = &mut bot.agent.session;
                players.push(crate::world::sculk::ShriekPlayer {
                    id: s.id,
                    pos: s.player.pos,
                    alive: !s.vitals.is_dead(),
                    spectator: s.mode == GameMode::Spectator,
                    untargetable: s.mode.is_creative(),
                    tracker: &mut s.vitals.warden,
                });
            }
            let entities = &self.mobs.entities;
            self.world.resolve_shrieks(&mut players, |at| entities.warden_near(at));
        }
        // `Block.pushEntitiesUp` for snow layers and farmland turned to dirt.
        let block_pushes = self.world.take_block_pushes();
        for &(cell, bottom, top) in &block_pushes {
            use crate::world::precipitation::push_entity_up;
            if host {
                let shape = self.session.player.collision_shape();
                push_entity_up(&mut self.session.player.pos, shape, cell, bottom, top);
            }
            for bot in self.agents.players.values_mut().filter(|b| b.active) {
                let shape = bot.agent.session.player.collision_shape();
                push_entity_up(&mut bot.agent.session.player.pos, shape, cell, bottom, top);
            }
        }
        self.mobs.entities.apply_block_pushes(&block_pushes);
        self.play_notes();
        self.mobs.entities.stalactite_hits(self.world.stalactite_hits());
        // Players in a stalactite's cell as it lands are hit too, wherever
        // they move before their next vitals tick applies it.
        let landed = |world: &crate::world::World, s: &mut voxelcraft::session::PlayerSession| {
            let (min, max) = s.player.collision_shape().aabb(s.player.pos);
            s.stalactite = s.stalactite.max(world.stalactite_damage(min, max));
        };
        if host {
            landed(&self.world, &mut self.session);
        }
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            landed(&self.world, &mut bot.agent.session);
        }
        // v1.0 second gap round R15: a falling anvil hurts the mobs and the
        // players (not creative or spectating) in its cell as it lands.
        if !self.world.anvil_hits().is_empty() {
            let hits = self.world.anvil_hits().to_vec();
            self.mobs.entities.falling_block_hits(&hits, voxelcraft::simulation::damage::Cause::FALLING_ANVIL);
            let under = |s: &voxelcraft::session::PlayerSession| {
                let (min, max) = s.player.collision_shape().aabb(s.player.pos);
                let exposed = !matches!(s.mode, GameMode::Creative | GameMode::Spectator);
                hits.iter()
                    .filter(|(p, _)| p.as_dvec3().cmplt(max).all() && (p.as_dvec3() + DVec3::ONE).cmpgt(min).all())
                    .map(|&(_, d)| d)
                    .fold(0.0, f32::max)
                    * f32::from(u8::from(exposed))
            };
            let damage = if host { under(&self.session) } else { 0.0 };
            if damage > 0.0 {
                self.damage_player_armored(damage, voxelcraft::simulation::damage::Cause::FALLING_ANVIL);
            }
            for bot in self.agents.players.values_mut().filter(|b| b.active) {
                let damage = under(&bot.agent.session);
                if damage > 0.0 {
                    bot.agent.hurt(
                        damage,
                        voxelcraft::simulation::damage::Cause::FALLING_ANVIL,
                        DVec3::ZERO,
                        &mut self.mobs.entities,
                    );
                }
            }
        }
        if self.world.has_deferred_dispenses() {
            // v0.17 Track C2: dispensers dress players in front of them too.
            use voxelcraft::entity::dispensed::DispenseTarget;
            fn target(s: &mut voxelcraft::session::PlayerSession) -> DispenseTarget<'_> {
                let shape = s.player.collision_shape();
                DispenseTarget {
                    pos: s.player.pos,
                    half_width: shape.half_width,
                    height: shape.height,
                    can_equip: !s.vitals.is_dead() && s.mode != GameMode::Spectator,
                    armor: &mut s.inventory.armor,
                    offhand: &mut s.inventory.offhand,
                }
            }
            let mut players = Vec::new();
            if host {
                players.push(target(&mut self.session));
            }
            for bot in self.agents.players.values_mut().filter(|b| b.active) {
                players.push(target(&mut bot.agent.session));
            }
            self.world.tick_dispensed_entities_with(&mut self.mobs.entities, &mut players);
        } else {
            self.world.tick_dispensed_entities_with(&mut self.mobs.entities, &mut []);
        }
        self.tick_trial();
        self.tick_beacons();
        self.play_crafter_events();
        self.play_composter_events();
        self.tick_conduits();
        self.tick_potent_sulfur();
        self.tick_raid_omens();
        self.update_mobs(dt);
        self.take_pearl_tickets();
        self.apply_raid_outcomes();
        self.update_items();
        // v1.1 Track 6 (AUT-02): the hoppers' block-entity tick after the
        // entities moved (Java's `tickBlockEntities`), before the moving
        // blocks this tick's block events made.
        self.world.tick_hopper_entities(&mut self.mobs.entities);
        // v0.17 Track B, R15c (AUT-02): `tickBlockEntities` after the
        // entities moved: each moving block advances and pushes and launches
        // the players and entities it meets
        // (`PistonMovingBlockEntity.moveCollidedEntities`).
        self.tick_moving_pistons_and_push();
        self.tick_particles();
        (self.day_time, self.day_count) =
            crate::simulation::advance_day(self.day_time, self.day_count, dt, &self.gamerules);
    }

    /// The host's own part of the tick before the world's (`ServerPlayer
    /// .tick` and the client's movement): portals, movement, game events,
    /// progress and held maps. Returns the movement input, whether the host
    /// is arriving somewhere, and how far it moved across.
    fn tick_host_moves(&mut self) -> (MoveInput, bool, f64) {
        self.session.settle_wake(&self.world);
        // v1.0 gap Track 8b: `handlePortal` comes before the player moves,
        // and a trip it sets off holds them until they arrive.
        // v1.0 final Track F2: a ridden vehicle's portal marks the host's count.
        self.update_vehicle_portal();
        let arriving = self.update_arrival() || self.process_portal();
        // v1.0 gap Track 8e: a player watching the End credits has left the
        // level (`showEndCredits`) and doesn't move; their own tick
        // (`ServerPlayer.doTick`: effects, hunger, burning) runs on.
        let away = self.credits.is_some();
        let input = self.movement_input(arriving || away);
        self.jump_pressed = false;
        // v1.7 Track 6: `/spectate`'s camera holds the host on its entity.
        let away_watched = super::spectator::along::watched_player(&self.session)
            .is_some_and(|id| !input.descend && self.plays_elsewhere(id));
        if away_watched {
            super::spectator::along::hold_camera(&mut self.session);
        } else if self.session.camera.is_some() {
            let agents = &self.agents;
            let others = |id| {
                let bot = agents.players.values().find(|b| b.id == id && b.active)?;
                // `ServerPlayer.tick`: only while `camera.isAlive()`.
                let alive = !bot.agent.session.vitals.is_dead();
                alive.then(|| voxelcraft::spectating::Watched::of(&bot.agent.session, bot.agent.selected))
            };
            self.session.follow_camera(&self.world, &self.mobs.entities, others, input.descend);
        }
        // v1.14 Track 9: `LocalPlayer.isControlledCamera`: the keys move
        // nobody while the view is another's.
        let input = if self.session.camera.is_some() { MoveInput::default() } else { input };
        self.previous_eye = self.session.player.eye();
        let before = self.session.player.pos;
        if !arriving && !away {
            let on_cushion = self
                .session
                .player
                .vehicle
                .and_then(|id| self.mobs.entities.cart(id))
                .is_some_and(|c| c.kind.cushion().is_some());
            if self.session.player.vehicle.is_some()
                && (input.descend
                    || self.mobs.entities.rider_sinks(&self.world, &self.session.player, crate::entity::PlayerId::HOST))
                && let Some(pos) = self.mobs.entities.dismount(&self.world, crate::entity::PlayerId::HOST)
            {
                // `Cushion.removePassenger`: `CUSHION_GET_UP` (1, 1).
                if on_cushion {
                    let source = crate::audio::SoundSource::Neutral;
                    let sound = crate::audio::sounds::Sound::Building(crate::audio::building::Cue::CushionGetUp);
                    self.audio.play_in(source, sound, Some(pos), 1.0, (1.0, 1.0));
                }
                self.session.set_down(pos);
            }
            // `LivingEntity.canFreeze` reads the current armour, riding or not.
            self.session.player.powder_snow_equipment(&self.session.inventory.armor, self.session.vitals.ticks_frozen);
            if self.session.player.vehicle.is_none() {
                self.session.player.apply_effects(&self.session.vitals.effects);
                let armor = &self.session.inventory.armor;
                self.session
                    .player
                    .wear_boots(crate::enchant::armor_level(armor, crate::enchant::Enchantment::DepthStrider));
                self.session.player.auto_jump = self.settings.auto_jump;
                self.session.player.sprint_window = self.settings.sprint_window;
                // v1.0 round 2 R1: the boats, shulkers and ghasts it collides with.
                self.session.player.solid_entities = self.mobs.entities.solid_boxes_for(&self.session.player);
                self.session.player.tick(input, &self.world);
                self.world.powder_snow_fire(&self.session.player, self.session.vitals.burning());
                // `BigDripleafBlock.entityInside`: a leaf stood on starts to tilt.
                self.world.dripleaf_step(self.session.player.pos, self.session.player.on_ground);
                crate::particles::movement_effects(&self.session.player, before, &mut self.world);
                self.world.player_moved(
                    self.session.id,
                    &self.session.player,
                    before,
                    self.session.mode == GameMode::Spectator,
                    self.session.mode.is_creative(),
                );
                self.session.tread(&mut self.world);
                self.update_portal();
            } else {
                // v1.1 Track 2: the flight toggle runs while riding.
                let jumpable = self.mobs.entities.rides_jumpable(crate::entity::PlayerId::HOST, &self.session.player);
                self.session.player.ride_tick(input, jumpable);
                self.session.player.vel = DVec3::ZERO;
                self.session.player.on_ground = true;
                self.session.player.refresh_riding_contact(&self.world);
            }
        }
        let nausea = self.session.vitals.effects.get(voxelcraft::simulation::effects::Effect::Nausea).map(|e| e.ticks);
        let in_portal = self.portal_effect();
        self.view.distortion.tick(nausea, in_portal);
        self.tick_lightmap_clock();
        // Damage, death and armor changes as game events.
        self.world.player_vitals(
            self.session.id,
            self.session.player.pos,
            self.session.vitals.health,
            self.session.inventory.armor.map(|s| s.map(|s| s.item)),
            self.session.event_source(),
        );
        let source = self.session.event_source();
        self.world.player_totem(&self.session.player, &mut self.session.vitals.totem_burst, source);
        let moved = (self.session.player.pos - before).with_y(0.0).length();
        self.session.tick_lodestones(&self.world);
        // A LAN guest's recipe book is the host's to unlock.
        if self.lan.client.is_none() {
            self.session.tick_recipe_book(&self.world);
            // Until they arrive, the host isn't yet where the trip leads.
            if self.arrival.is_none() {
                self.session.count_movement(before, &self.world, &self.mobs.entities);
                self.session.settle_deeds(&mut self.mobs.entities);
                self.session.tick_progress(&self.world, &self.mobs.entities);
            } else {
                self.session.tick_statistics();
            }
        } else {
            self.session.drop_progress();
        }
        // A LAN guest's maps are the host's: their images arrive in map
        // packets (R7, GEN-06).
        let own_maps = self.lan.client.is_none();
        for stack in [self.session.inventory.get(self.body.actions.selected), self.session.inventory.offhand]
            .into_iter()
            .flatten()
            .filter(|_| own_maps)
        {
            self.world.tick_map(stack, self.session.player.pos, self.session.id.0 as u64);
        }
        (input, arriving, moved)
    }

    /// The host's vitals after the world's weather and sleep: breath, fire,
    /// hunger, effects, damage and the sounds of each, and the world border.
    fn tick_host_vitals(&mut self, dt: f64, arriving: bool, moved: f64) {
        let env = crate::simulation::survival::Env {
            respiration: crate::enchant::armor_level(
                &self.session.inventory.armor,
                crate::enchant::Enchantment::Respiration,
            ),
            fire_protection: crate::enchant::armor_levels(
                &self.session.inventory.armor,
                crate::enchant::Enchantment::FireProtection,
            ),
            frost_walker: crate::enchant::armor_level(
                &self.session.inventory.armor,
                crate::enchant::Enchantment::FrostWalker,
            ) > 0,
            turtle_helmet: self.session.inventory.armor[0].is_some_and(|s| s.item == Item::TURTLE_HELMET),
            stalactite: std::mem::take(&mut self.session.stalactite),
            ..crate::simulation::player_environment(&self.session.player, &self.world, moved)
        };
        let burning = self.session.vitals.burning();
        let was_alive = !self.session.vitals.is_dead();
        let hurts = if arriving || self.arrival.is_some() {
            Default::default()
        } else {
            self.session.vitals.tick_rules(
                dt as f32,
                &env,
                self.session.mode.invulnerable(),
                self.difficulty,
                self.gamerules.bool("natural_health_regeneration"),
            )
        };
        if self.session.sleeping.is_some() {
            self.session.vitals.time_since_rest = 0;
        }
        // Wither damage lands inside the rule tick, not through `damage_player`.
        if was_alive && self.session.vitals.is_dead() {
            self.session.totem_saves(self.body.actions.selected);
        }
        if burning {
            let top = self.session.player.collision_shape().aabb(self.session.player.pos).1.y;
            self.world.douse_in_cauldron(self.session.player.pos, top);
        }
        self.air_bubble_pops();
        // R16c: `MobEffect.onEffectAdded`'s sound as Bad Omen or Raid Omen
        // is newly given (`PLAYERS`, 1, 1, at the player).
        for effect in self.session.vitals.effects.take_added_sounds() {
            use voxelcraft::simulation::effects::Effect;
            let cue = match effect {
                Effect::RaidOmen => voxelcraft::event_cues::Cue::RaidOmenAdded,
                // v1.9 Track 3: `event.mob_effect.freezing`.
                Effect::Freezing => voxelcraft::event_cues::Cue::FreezingAdded,
                // v1.10 Track 5: `event.mob_effect.trial_omen`.
                Effect::TrialOmen => voxelcraft::event_cues::Cue::TrialOmenAdded,
                _ => voxelcraft::event_cues::Cue::BadOmenAdded,
            };
            self.audio.play_event(cue, None, Some(crate::audio::SoundSource::Players));
        }
        // R16c: `playEntityOnFireExtinguishedSound` as water, rain or powder
        // snow puts the player's fire out (`PLAYERS`, 0.7, `1.6 + (r - r) × 0.4`).
        if burning && !self.session.vitals.burning() && (env.in_water || env.wet || env.in_powder_snow) {
            let cue = voxelcraft::event_cues::Cue::GenericExtinguishFire;
            self.audio.play_event(cue, None, Some(crate::audio::SoundSource::Players));
        }
        use voxelcraft::simulation::damage::Cause;
        // v1.0 R2: Poison (magic) and Wither through the full hurt path,
        // first, as the rule tick's effects came first before.
        // v1.14 Track 3: after the void and a smothering block, which
        // `LivingEntity.baseTick` checks before its effects.
        for (damage, cause) in [
            (hurts.void, Cause::OUT_OF_WORLD),
            (hurts.in_wall, Cause::IN_WALL),
            (hurts.poison, Cause::MAGIC),
            (hurts.wither, Cause::WITHER),
            (hurts.magic, Cause::MAGIC),
        ] {
            if damage > 0.0 {
                let before = self.session.vitals.health;
                self.damage_player_armored(damage, cause);
                // R16c: `lavaHurt`'s `GENERIC_BURN` on a hit that hurt
                // (`PLAYERS`, 0.4, `2 + r × 0.4`).
                if cause == Cause::LAVA && self.session.vitals.health < before {
                    let cue = voxelcraft::event_cues::Cue::GenericBurn;
                    self.audio.play_event(cue, None, Some(crate::audio::SoundSource::Players));
                }
            }
        }
        if hurts.freeze > 0.0 {
            self.damage_player_armored(hurts.freeze, Cause::FREEZE);
        }
        // v1.14 Track 8: dust of the block landed on, before its `fallOn`.
        let player = &mut self.session.player;
        crate::particles::player_landing(player, hurts.landed, hurts.landing_power, &mut self.world);
        self.session.land(&mut self.world, hurts.landed);
        self.session.count_fall(hurts.landed);
        // R16: the landing's sounds, as `causeFallDamage` (or powder snow's
        // `fallOn`) plays them.
        let below = (self.session.player.pos - DVec3::Y * 0.2).floor().as_ivec3();
        let landed_on = self.world.get_block(below);
        let powder = landed_on == Some(crate::world::scaffolding::POWDER_SNOW) && hurts.landed > 0.0;
        self.audio.fall_sounds(hurts.fall, powder.then_some(hurts.landed), landed_on, None);
        // R16b: `BubbleColumnAmbientSoundHandler`: the first bubble column in
        // the box, 0.4 shorter at each end.
        let (lo, hi) = self.session.player.collision_shape().aabb(self.session.player.pos);
        let (lo, hi) = (lo + DVec3::new(1e-6, 0.4 + 1e-6, 1e-6), hi - DVec3::new(1e-6, 0.4 + 1e-6, 1e-6));
        let mut column = None;
        if lo.y <= hi.y {
            'cells: for y in lo.y.floor() as i32..=hi.y.floor() as i32 {
                for z in lo.z.floor() as i32..=hi.z.floor() as i32 {
                    for x in lo.x.floor() as i32..=hi.x.floor() as i32 {
                        if let Some(b) = self.world.get_block(glam::IVec3::new(x, y, z))
                            && crate::world::bubble::is_column(b)
                        {
                            column = Some(crate::world::bubble::drags(b));
                            break 'cells;
                        }
                    }
                }
            }
        }
        let spectator = self.session.mode == voxelcraft::rules::GameMode::Spectator;
        self.audio.bubble_column(column, spectator);
        // v1.14 Track 8: entity event 67, seen by everyone.
        if hurts.drown > 0.0 {
            let pos = self.session.player.pos;
            self.world.particles.push(crate::particles::Request::Event {
                pos,
                event: crate::particles::Event::Drown,
                data: 0,
            });
        }
        // Armor takes its share of each type outside `#bypasses_armor`.
        for (damage, cause) in [
            (hurts.fall, Cause::FALL),
            (hurts.drown, Cause::DROWN),
            (hurts.lava, Cause::LAVA),
            (hurts.stalactite, Cause::FALLING_STALACTITE),
            (hurts.stalagmite, Cause::STALAGMITE),
            (hurts.kinetic, Cause::FLY_INTO_WALL),
            (hurts.fire, Cause::IN_FIRE),
            (hurts.hot_floor, Cause::HOT_FLOOR),
            (hurts.campfire, Cause::CAMPFIRE),
            (hurts.cactus, Cause::CACTUS),
            (hurts.berries, Cause::SWEET_BERRY_BUSH),
            (hurts.burn, Cause::ON_FIRE),
            (hurts.starve, Cause::STARVE),
        ] {
            if damage > 0.0 {
                self.damage_player_armored(damage, cause);
            }
        }
        self.border_damage();

        // v0.15 Track D: silverfish from hits taken under Infested, and
        // Frost Walker's ice.
        self.session.settle_effect_hooks(&mut self.mobs.entities);
        self.session.frost_walk(&mut self.world, &self.mobs.entities);
        let boots = self.session.inventory.armor[3].map(|s| s.item);
        if self.session.tick_soul_speed(&mut self.world)
            && let Some(boots) = boots
        {
            // As a hit's armor wear does when a piece breaks.
            self.show_popup(&format!("{} broke", super::capitalize(boots.name())));
            self.audio.play_event(voxelcraft::event_cues::Cue::ItemBreak, None, None);
        }
        self.session.tick_elytra();
        // R18: `LivingEntity.tick` sheds stuck arrows and stingers.
        self.session.player.stuck.tick();
    }
}

/// v1.7 Track 5: the most of a frame a sprint spends ticking, so the
/// window still draws and takes input while it runs.
const SPRINT_FRAME: std::time::Duration = std::time::Duration::from_millis(40);

impl Game {
    /// Surface Detail's wet ground and settled snow follow the faded rain
    /// level, and stand still with the weather. A LAN guest's tick calls it
    /// too, with the host's level from the last snapshot.
    pub(super) fn update_weathering(&mut self, runs: bool) {
        let level = if self.dimension.has_sky() { self.weather.rain_level() } else { 0.0 };
        let dt = if runs { crate::simulation::TICK_SECONDS as f32 } else { 0.0 };
        self.weathering.update(dt, level);
    }

    /// v1.7 Track 5: `/tick sprint`'s ticks for this frame, back to back,
    /// until the sprint ends or the frame's share of time is spent.
    pub(super) fn sprint_ticks(&mut self) {
        let start = std::time::Instant::now();
        while start.elapsed() < SPRINT_FRAME && self.tick_rate.sprint_tick() {
            if self.lan.host.is_some() {
                self.world.update_block_light();
            } else {
                self.world.settle_light_for_ticks();
            }
            self.client_ticks += 1;
            self.titles.tick();
            self.locator_client_tick();
            self.tick_client_mods();
            let started = std::time::Instant::now();
            self.tick();
            self.respawn_if_due();
            self.clock.count_tick();
            self.tick_rate.record(started.elapsed().as_nanos() as u64, true);
            self.tick_views();
            self.send_lan_state();
            self.count_autosave();
        }
    }

    /// v1.7 Track 5: `LivingEntity.baseTick`'s world border damage, for
    /// every player of the level outside it and past its safe zone.
    fn border_damage(&mut self) {
        use voxelcraft::simulation::damage::Cause;
        let hurt = |world: &voxelcraft::world::World, s: &voxelcraft::session::PlayerSession| {
            if s.vitals.is_dead() {
                return None;
            }
            let (min, max) = s.player.collision_shape().aabb(s.player.pos);
            let damage = world.border.damage(s.player.pos.x, s.player.pos.z, min, max)?;
            // v1.14 Track 3: whoever smothers in a block takes that instead.
            (!voxelcraft::simulation::player_in_wall(&s.player, world)).then_some(damage)
        };
        if self.has_host()
            && let Some(damage) = hurt(&self.world, &self.session)
        {
            self.damage_player_armored(damage, Cause::OUTSIDE_BORDER);
        }
        self.guest_border_damage();
    }

    /// The world border's damage to this level's active LAN and agent
    /// players; v1.10 Track 1 also runs it for a background level the
    /// guests play in without the host.
    pub(super) fn guest_border_damage(&mut self) {
        use voxelcraft::simulation::damage::Cause;
        for bot in self.agents.players.values_mut().filter(|b| b.active && !b.agent.session.vitals.is_dead()) {
            let s = &bot.agent.session;
            let (min, max) = s.player.collision_shape().aabb(s.player.pos);
            if let Some(damage) = self.world.border.damage(s.player.pos.x, s.player.pos.z, min, max)
                && !voxelcraft::simulation::player_in_wall(&s.player, &self.world)
            {
                bot.agent.hurt(damage, Cause::OUTSIDE_BORDER, DVec3::ZERO, &mut self.mobs.entities);
            }
        }
    }

    /// v1.7 Track 5: a finished sprint's report, as the server's operators
    /// read it (`sendSuccess` from the server, broadcast to admins).
    pub(super) fn sprint_reports(&mut self) {
        for line in self.tick_rate.take_reports() {
            self.chat_line(format!("[Server: {line}]"));
        }
    }

    /// R16c: `Hud.extractAirBubbles`' pop sound: under water, as the air
    /// supply crosses into another bubble that is popping (the bubble two
    /// ticks of air ahead is gone), `BUBBLE_POP` once per bubble at the
    /// player (`PLAYERS`), louder and higher as the bar empties:
    /// `0.5 + 0.1 × max(0, empty - 2)` and `1 + 0.1 × max(0, empty - 4)`.
    pub(super) fn air_bubble_pops(&mut self) {
        let under = self.session.player.head_in_water(&self.world);
        let max = voxelcraft::simulation::survival::MAX_AIR * 20.0;
        let air = (self.session.vitals.air * 20.0).round().clamp(0.0, max);
        if !under {
            self.bubble_popped = 0;
            return;
        }
        let bubble = |offset: f32| ((air + offset) * 10.0 / max).ceil() as i32;
        let (full, popping) = (bubble(-2.0), bubble(0.0));
        let delay = if air != 0.0 { 1.0 } else { 0.0 };
        let empty = 10 - bubble(delay);
        if full != popping && (1..=10).contains(&popping) && self.bubble_popped != popping {
            self.bubble_popped = popping;
            let volume = 0.5 + 0.1 * (empty - 2).max(0) as f32;
            let pitch = 1.0 + 0.1 * (empty - 4).max(0) as f32;
            let cue = voxelcraft::event_cues::Cue::HudBubblePop;
            self.audio.play_event_with(cue, None, Some(crate::audio::SoundSource::Players), volume, pitch);
        }
    }
}
