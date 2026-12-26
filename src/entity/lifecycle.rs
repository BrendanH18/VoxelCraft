//! Entity tick coordination, lifetime and event collection.
use super::projectile_tick::ProjectileTick;
use super::*;
use crate::particles::{Event, Kind, Request, about_body};
use crate::session::events::{Blow, Fact, Subject, Trigger};
impl Entities {
    /// v1.2 Track 7: `Entity.doWaterSplashEffect`'s particles for a body
    /// `width` across entering water at `pos` with `movement` (blocks a
    /// tick): `1 + width × 20` `BUBBLE`s moving with it and up to 0.2 more
    /// down, then as many `SPLASH`es moving with it, each within `width` of
    /// it across and at the height `top`. v1.12 Track 7: 26.4's water
    /// surface ([`crate::player::fluid::splash_top`]) rather than 26.3's
    /// top of the feet's block (`floor(y) + 1`).
    pub(super) fn splash_particles(&mut self, pos: DVec3, width: f64, movement: DVec3, top: f64) {
        use crate::particles::{Burst, Kind, Request};
        // Java's `i < 1.0F + width * 20.0F`, in floats.
        let limit = 1.0f32 + width as f32 * 20.0;
        let count = (0..64u16).take_while(|&i| f32::from(i) < limit).count();
        for kind in [Kind::Bubble, Kind::Splash] {
            for _ in 0..count {
                let xo = (self.rng.next_f64() * 2.0 - 1.0) * width;
                let zo = (self.rng.next_f64() * 2.0 - 1.0) * width;
                let mut velocity = movement;
                if kind == Kind::Bubble {
                    velocity.y -= self.rng.next_f64() * 0.2;
                }
                let mut b = Burst::new(kind, DVec3::new(pos.x + xo, top, pos.z + zo), 1);
                b.velocity = velocity;
                self.particles.push(Request::Burst(b));
            }
        }
    }

    /// v1.2 Track 7: `Squid.spawnInk` for every squid hit since the last
    /// call: 30 `SQUID_INK` (`GLOW_SQUID_INK`) particles sent with a count of
    /// 0, so each moves exactly by its offset times 0.1: from a block below
    /// the squid along its body (`rotateVector`: turned by `xBodyRotO`, then
    /// by `-yBodyRotO`) and half a block up, along `(r × 0.6 - 0.3, -1,
    /// r × 0.6 - 0.3)` turned the same way and scaled by `0.3` (a baby's
    /// `0.1`) plus `r × 2`. Both types override the particle limiter.
    pub(super) fn squid_ink(&mut self) {
        use crate::particles::{Burst, Kind, Request};
        for i in 0..self.mobs.len() {
            if !std::mem::take(&mut self.mobs[i].ink) {
                continue;
            }
            let m = &self.mobs[i];
            let kind = if m.kind == MobKind::GlowSquid { Kind::GlowSquidInk } else { Kind::SquidInk };
            let x_rot = f64::from(m.anim.o_x_body_rot).to_radians();
            // Java's body yaw in degrees is the game's less 90.
            let y_rot = -(f64::from(m.body_yaw.to_degrees()) - 90.0).to_radians();
            let rotate = |v: DVec3| {
                // `Vec3.xRot`, then `Vec3.yRot`.
                let (s, c) = x_rot.sin_cos();
                let v = DVec3::new(v.x, v.y * c + v.z * s, v.z * c - v.y * s);
                let (s, c) = y_rot.sin_cos();
                DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s)
            };
            let (pos, baby) = (m.pos, m.is_baby());
            let at = rotate(DVec3::NEG_Y) + pos + DVec3::Y * 0.5;
            for _ in 0..30 {
                let a = f64::from(self.rng.next_f32());
                let b = f64::from(self.rng.next_f32());
                let dir = rotate(DVec3::new(a * 0.6 - 0.3, -1.0, b * 0.6 - 0.3));
                let scale = if baby { 0.1 } else { 0.3 } + f64::from(self.rng.next_f32()) * 2.0;
                let mut burst = Burst::new(kind, at, 1);
                burst.velocity = dir * scale * 0.1;
                burst.forced = true;
                self.particles.push(Request::Burst(burst));
            }
        }
    }

    /// v1.4: `LivingEntity.die` for the mobs [`Entities::tell_pet_deaths`]
    /// is about to tell of, and for dragons: `killedEntity` for the player
    /// whose hit it was, `awardKillScore` for the one with the kill credit.
    pub(super) fn count_kills(&mut self) {
        use crate::session::{
            events::{Deed, PlayerEvent},
            stats::Custom,
        };
        self.deeds.age();
        self.tell_mob_deaths();
        for m in &self.mobs {
            if m.dying.is_none() || m.death_told || m.health > 0.0 {
                continue;
            }
            if let Some(player) = m.killer {
                self.deeds.push(player, Deed::Event(PlayerEvent::Killed(m.kind)));
            }
            if let Some(player) = m.killed_by().map(|(player, _)| player).or(m.killer) {
                self.deeds.push(player, Deed::Stat(Custom::MobKills));
            }
        }
        let slain = self.fight.as_ref().and_then(|f| f.dragon.as_ref()).filter(|d| d.slain.is_some());
        if let Some(d) = slain {
            self.tell_dragon_death(d);
        }
        let fight = self.fight.as_mut().and_then(|f| f.dragon.as_mut());
        for d in fight.into_iter().chain(self.wild_dragons.dragons.iter_mut().map(|w| &mut w.dragon)) {
            let Some((killer, credit)) = d.slain.take() else { continue };
            if let Some(player) = killer {
                self.deeds.push(player, Deed::Event(PlayerEvent::KilledDragon));
            }
            if let Some(player) = credit {
                self.deeds.push(player, Deed::Stat(Custom::MobKills));
            }
        }
    }

    /// v1.4: hands on what players did to each mob since the last call.
    fn report_hits(&mut self) {
        let Self { mobs, reports, dimension, .. } = self;
        for m in mobs.iter_mut().filter(|m| !m.reports.is_empty()) {
            for (player, mut fact) in m.reports.drain(..) {
                if let Some(e) = &mut fact.entity {
                    e.dimension = *dimension;
                }
                reports.to(player, fact);
            }
        }
    }

    /// v1.2 Track 7 (PLY-03d): `TamableAnimal.die` for the wolves, cats,
    /// parrots, nautiluses and zombie nautiluses with an owner that died
    /// since the last call: their death message (`getDeathMessage`, from the
    /// last hit's damage type) for the owner, in [`Entities::pet_deaths`].
    pub(super) fn tell_pet_deaths(&mut self) {
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if m.dying.is_none() || m.death_told {
                continue;
            }
            let owner = match m.kind {
                MobKind::Wolf | MobKind::Cat | MobKind::Parrot => m.animal.as_ref().and_then(|a| a.owner),
                MobKind::Nautilus | MobKind::ZombieNautilus => {
                    m.mount.as_ref().filter(|s| s.tame).and_then(|s| s.owner)
                }
                _ => None,
            };
            let name = Self::attacker_of(m).name;
            let cause = m.last_cause;
            if let Some((player, blow)) = m.killed_by() {
                let kill = Trigger::PlayerKilledEntity.entity(Subject { dimension: self.dimension, ..m.subject() });
                self.reports.to(player, Fact { blow: Some(blow), ..kill });
                let uid = m.uid;
                for a in self.mobs.iter().filter(|a| a.alive() && a.hunts(uid)) {
                    self.pending_sounds.push(EntityEvent::AxolotlSupport { player, pos: a.pos });
                }
            }
            self.mobs[i].death_told = true;
            let Some(owner) = owner else { continue };
            let (death, pending) = match cause {
                Some(cause) => {
                    let (text, pending) =
                        crate::simulation::death_message::CombatTracker::default().death_message(cause, None);
                    (Some(text), pending)
                }
                None => (None, None),
            };
            if self.pet_deaths.len() < 64 {
                self.pet_deaths.push(PetDeath { owner, name, death, pending });
            }
        }
    }

    /// One tick on Normal, for tests and examples. Taking any world as `dyn`
    /// builds the simulation for them once, in this crate. A generic version
    /// was rebuilt for every synthetic world in every test target. The game
    /// calls [`Entities::update_difficulty`] with the concrete `World`,
    /// through `update_world`.
    pub fn update(&mut self, dt: f64, world: &dyn MobWorld, ctx: &Ctx) -> Vec<EntityEvent> {
        self.update_difficulty(dt, world, ctx, crate::simulation::difficulty::Difficulty::Normal)
    }

    /// [`Entities::update`] under this world's difficulty.
    pub fn update_difficulty<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        ctx: &Ctx,
        difficulty: crate::simulation::difficulty::Difficulty,
    ) -> Vec<EntityEvent> {
        self.update_with_targets(dt, world, ctx, difficulty, &mut std::iter::empty())
    }

    /// The world tick supplies additional targets from outside this list.
    pub(super) fn update_with_targets<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        ctx: &Ctx,
        difficulty: crate::simulation::difficulty::Difficulty,
        other_targets: &mut dyn Iterator<Item = holder::Uuid>,
    ) -> Vec<EntityEvent> {
        self.snapshot_positions();
        // v1.10 Track 3: the mobs' scoreboard teams, before anything targets.
        self.refresh_mob_teams();
        self.refresh_player_teams(ctx);
        for m in &mut self.mobs {
            // Server AI and the level's goal passes stop together. A NoAI
            // mob in a ticking chunk still gets its base tick below.
            let ticking = !m.exhibit && world.entity_ticking(m.pos.floor().as_ivec3());
            m.simulation_active = ticking && !m.no_ai();
            m.no_ai_tick = ticking && !m.simulation_active;
            if let Some(v) = &mut m.villager {
                v.active = m.simulation_active;
            }
        }
        self.difficulty = difficulty;
        // v1.13 Track 3: who follows a mod's intent this tick.
        self.aim_intents(ctx);
        // R18: the loaded columns' inhabited time, for local difficulty.
        let inhabited = &mut self.inhabited;
        inhabited.clear();
        world.inhabited_columns(&mut |c, t| {
            inhabited.insert(c, t);
        });
        let mut events = Vec::new();
        events.append(&mut self.pending_sounds);
        // v1.12 Track 5: `Shulker.hurtServer`'s reactions to hits made
        // since the last update (a player's attack, a command), before
        // anything ticks, as Java handles them inside the hit.
        self.react_to_shulker_hits(world, &mut events);
        if difficulty == crate::simulation::difficulty::Difficulty::Peaceful {
            self.despawn_hostiles();
        }
        // The normal caller advances one fixed 50 ms tick. Recount on each
        // spawn tick; never reuse a SpawnState across five ticks of entity changes.
        self.spawn_timer += dt.max(0.0);
        while self.spawn_timer >= 0.05 - 1e-9 {
            self.spawn_timer -= 0.05;
            // A newly generated column is consumed even with spawn_mobs
            // off. Changing the rule later mustn't repopulate it.
            if spawning::generation_enabled(ctx.dimension) && world.light_settled() {
                self.populate_generation(world, ctx.dimension);
            }
            if ctx.spawning {
                self.natural_spawn(world, ctx, difficulty);
            }
            self.spawn_ticks = self.spawn_ticks.wrapping_add(1);
        }
        if self.spawner_blocks {
            self.tick_cart_spawners(world, ctx);
        }
        if difficulty != crate::simulation::difficulty::Difficulty::Peaceful {
            if self.spawner_blocks {
                self.run_spawners(dt as f32, world, ctx);
            }
            self.populate_bastions(dt as f32, world, ctx);
        }

        self.spawn_phantoms(dt, world, ctx);
        self.sense_phantoms();
        self.populate_structures(dt as f32, world, ctx, difficulty);
        self.populate_end_cities(world);
        self.trader_tick(dt as f32, world, ctx);
        self.tick_decor(world);
        self.tick_displays();
        self.player_boxes.clear();
        self.player_boxes
            .extend(ctx.players.iter().filter(|t| t.alive && !t.spectator).map(|t| (t.id, t.shape.aabb(t.pos))));
        self.village_upkeep(dt as f32, world);
        self.villager_pickup(world);
        self.populate_village_residents(world, difficulty);
        self.populate_mineshaft_carts(world);
        self.populate_camp_cushions(world);
        self.cat_spawner_tick(dt, world, ctx);
        self.assign_hunts(ctx);
        self.zombie_village_sense(world, ctx);
        self.endermite_upkeep(dt, world);
        self.silverfish_upkeep(dt, world, &mut events);
        self.sulfur_cube_upkeep(dt, world, ctx, &mut events);
        self.illager_upkeep(dt, world, ctx, &mut events);
        self.raid_tick(dt, world, ctx, &mut events);
        self.happy_ghast_upkeep(dt, world, ctx);
        self.nautilus_upkeep(dt, world, ctx, &mut events);
        // Lightning and the earlier passes can replace or remove a mob.
        // Drop stale local numbers before checking for a missing Target.
        self.refresh_mob_references();
        self.forget_missing_bullet_targets(dt, world, other_targets);
        self.shulker_upkeep(dt, world, ctx, &mut events);
        self.trader_upkeep();
        // `Entity.hasMovedHorizontallyRecently`, from last update's positions.
        let moved: Vec<(PlayerId, bool)> = ctx
            .players
            .iter()
            .map(|t| {
                let last = self.player_spots.iter().find(|(id, _)| *id == t.id).map(|&(_, p)| p);
                (t.id, last.is_some_and(|p| (t.pos - p).with_y(0.0).length() > 1e-5))
            })
            .collect();
        self.player_spots.clear();
        self.player_spots.extend(ctx.players.iter().map(|t| (t.id, t.pos)));
        self.bee_box_players.clear();
        self.bee_box_players.extend(ctx.players.iter().filter(|t| !t.spectator).map(|t| {
            let (lo, hi) = t.shape.aabb(t.pos);
            (t.id, lo, hi)
        }));
        self.age_departed(dt as f32);
        self.resolve_hurt_by(ctx);
        self.call_reinforcements(world, ctx);
        self.nether_sense(dt as f32, world, ctx);
        self.aquatic_sense(dt as f32, world);
        self.grow_loaded_turtles(dt as f32, world, ctx);
        self.frog_upkeep(dt, world, ctx);
        self.polar_sense(dt, world, ctx);
        self.neutral_sense(world, ctx);
        self.panda_upkeep(dt, world, ctx, &mut events);
        self.armadillo_upkeep(dt, world, ctx, &mut events);
        self.ocelot_upkeep(dt, ctx);
        // R11c: the cats' and ocelots' target selectors.
        self.feline_upkeep(world, ctx, &mut events);
        self.parrot_upkeep();
        self.fox_upkeep(ctx);
        self.wolf_upkeep(world, ctx);
        // v1.1 Track 4: the killer bunnies' and snow golems' target selectors.
        self.killer_bunny_upkeep(world, ctx);
        self.snow_golem_upkeep(world, ctx);
        // v1.0 second gap round R12c: the hostile tables' target selectors.
        self.hostile_upkeep(world, ctx);
        // v1.0 second gap round R11d: the bees' target selectors.
        self.bee_upkeep(world, ctx);
        // R16b: wolves shaking dry, cats begging and hissing.
        self.pets_upkeep(dt, world, &mut events);
        self.cats_hiss(&mut events);
        self.pufferfish_upkeep(dt, ctx, &mut events);
        self.fox_village_stroll(world, ctx);
        self.tick_allays(dt, world, ctx, &mut events);
        self.tick_animals(dt as f32, world, ctx, &mut events);
        self.tick_leashes(dt as f32, world, ctx);
        self.tick_boat_leashes(dt as f32, world, ctx);
        self.tick_ghast_ropes();
        self.tick_llamas(world, ctx);
        // v1.1 Track 4: the snow golems' throws.
        self.snow_golem_throws();
        self.snow_golems(world);
        self.drop_sunken_riders(world);
        self.tick_undead_mounts(dt, world, ctx);
        self.piglin_rides(world, ctx);
        self.sense_goals(world);
        // v1.0 gap Track 2c: what the mobs' look goals and brains see.
        self.sense_looks(world);
        // v1.14 Track 5: spiders and chickens go where their riders want.
        self.steer_jockeys();
        self.sense_schools();
        self.sense_dolphins(world, &moved);
        // v0.16 Track C: the Wither's server AI before the mobs move.
        // v1.14 Track 11: `--still-mobs` holds its fight too.
        if self.still.is_none() {
            self.wither_tick(dt, world, ctx, &mut events);
        }
        // v1.0 gap Track 2b: lowered mob spears stab before the mobs move.
        self.mob_spear_stabs(world, ctx, &mut events);
        if self.still.is_some() {
            self.still_ticks = self.still_ticks.saturating_add(1);
        }
        // v1.1 Track 2 (MOB-02a): what the mobs collide with as they move.
        let mut solids = self.mob_solids();
        let mut removed = relations::RemovedMobs::default();
        let mut i = 0;
        while i < self.mobs.len() {
            let m = &mut self.mobs[i];
            if !m.ticking()
                // v1.14 Track 16: a debug world's mobs only die.
                && !(m.exhibit && world.entity_ticking(m.pos.floor().as_ivec3()) && m.tick_exhibit(dt as f32))
            {
                i += 1;
                continue;
            }
            let m = &self.mobs[i];
            let resident = matches!(
                m.kind,
                MobKind::Allay
                    | MobKind::CopperGolem
                    | MobKind::Villager
                    | MobKind::IronGolem
                    | MobKind::SnowGolem
                    | MobKind::WanderingTrader
                    | MobKind::TraderLlama
            ) || m.kind.never_distance_despawns() && !m.chicken_jockey()
                || m.kind == MobKind::Warden
                // v0.16 Track C: `WitherBoss.checkDespawn` only leaves in Peaceful.
                || m.kind == MobKind::Wither
                || m.ocelot.as_ref().is_some_and(|s| s.trusting || s.ticks <= 2400)
                || m.persistent
                || m.came_from_bucket()
                // R12d: `Enderman.requiresCustomPersistence` while it carries a block.
                || m.carried_block.is_some()
                // v1.14 Track 5: `Mob.requiresCustomPersistence` on a lead.
                || m.leash.is_some()
                || m.creaking.as_ref().is_some_and(|s| s.home.is_some())
                || m.built
                || m.riding.is_some()
                || m.player_riders().next().is_some()
                || m.convert_left > 0.0
                || m.villager.as_ref().is_some_and(|v| v.xp > 0)
                // `Raider.removeWhenFarAway`: never while in a raid.
                || m.illager.as_ref().is_some_and(|s| s.raider.raid.is_some());
            // `PatrollingMonster.removeWhenFarAway`: a patroller only goes
            // beyond 128 blocks.
            let patrolling = m.illager.as_ref().is_some_and(|s| s.raider.patrolling);
            // Java's `Mob.checkDespawn`: a despawnable mob goes at once beyond
            // its category's despawn distance, and at random (1 in 800 a tick)
            // beyond 32 blocks once it has done nothing for 600 ticks.
            let near = ctx.nearest_player_dist2(m.pos);
            let far = m.kind.category().despawn_distance();
            let calm = category::MobCategory::NO_DESPAWN_DISTANCE;
            // R13b: `noActionTime > 600` on Java's count (a raider's three a
            // tick).
            let idle_out = super::raid::no_action_time(m) > 600
                && near.is_some_and(|d| d > calm * calm)
                && (!patrolling || near.is_some_and(|d| d > super::raid::PATROL_DESPAWN_SQR));
            let gone = m.trader_leaves()
                || m.dying.is_some_and(|t| t >= mob::DEATH_TIME)
                || !resident
                    && (near.is_some_and(|d| d > far * far) || idle_out && self.rng.chance(dt as f32 * 20.0 / 800.0));
            let m = &mut self.mobs[i];
            if near.is_some_and(|d| d < calm * calm) {
                m.idle = 0.0;
            }
            if let Some(v) = &mut m.villager {
                v.active = m.simulation_active;
            }
            let m = &self.mobs[i];
            if gone {
                // A creaking that falls to bits leaves no puff.
                let torn = m.creaking.as_ref().is_some_and(|s| s.teardown > 0.0);
                if m.dying.is_some_and(|t| t >= mob::DEATH_TIME) && !torn {
                    // Entity event 60 (`makePoofParticles`).
                    self.particles.push(about_body(Kind::Poof, m.pos, m.shape(), 20, 0.0));
                }
                let dead = self.mobs.swap_remove(i);
                removed.record(dead.uid, dead.uuid);
                super::solid::mob_swap_removed(&mut solids, i, self.mobs.len());
                // v1.0 final F8: a death message may still name it.
                self.depart(&dead);
                // v1.14 Track 5: a merchant whose time is up lets go of the
                // llamas that stay.
                if dead.kind == MobKind::WanderingTrader
                    && let Some(v) = &dead.villager
                {
                    for led in self.led_by_merchant(v.id) {
                        if self.mobs[led].trader_llama_stays() {
                            self.take_from_trader(led);
                        }
                    }
                }
                if dead.dying.is_some_and(|t| t >= mob::DEATH_TIME)
                    && let Some(stack) = dead
                        .wolf_armor
                        .as_ref()
                        .and_then(|s| s.armor)
                        .filter(|s| !s.enchants.has(crate::enchant::Enchantment::VanishingCurse))
                {
                    self.items.push(ItemEntity::new(stack, dead.pos, DVec3::ZERO, 0.5, &mut self.rng));
                }
                if dead.dying.is_some_and(|t| t >= mob::DEATH_TIME)
                    && let Some(s) = &dead.copper_golem
                {
                    for stack in [s.cargo, s.antenna].into_iter().flatten() {
                        self.items.push(ItemEntity::new(stack, dead.pos, DVec3::ZERO, 0.5, &mut self.rng));
                    }
                }
                if dead.dying.is_some_and(|t| t >= mob::DEATH_TIME)
                    && let Some(s) = &dead.allay
                {
                    for stack in
                        [s.cargo, s.liked.filter(|s| !s.enchants.has(crate::enchant::Enchantment::VanishingCurse))]
                            .into_iter()
                            .flatten()
                    {
                        self.items.push(ItemEntity::new(stack, dead.pos, DVec3::ZERO, 0.5, &mut self.rng));
                    }
                }
                // Whatever a fox carries in its mouth or a dolphin plays with
                // (`setGuaranteedDrop`) drops, enchantments and names intact.
                if dead.dying.is_some_and(|t| t >= mob::DEATH_TIME)
                    && let Some(stack) =
                        dead.animal.as_ref().and_then(|a| a.mouth).or_else(|| dead.dolphin().and_then(|d| d.hand))
                {
                    self.items.push(ItemEntity::new(stack, dead.pos, DVec3::ZERO, 0.5, &mut self.rng));
                }
                if dead.dying.is_some_and(|t| t >= mob::DEATH_TIME)
                    && let Some(s) = &dead.mount
                {
                    for stack in s
                        .slots
                        .iter()
                        .flatten()
                        .copied()
                        .chain(s.chest.then(|| crate::inventory::Stack::new(Block::CHEST, 1)))
                    {
                        self.items.push(ItemEntity::new(stack, dead.pos, DVec3::ZERO, 0.5, &mut self.rng));
                    }
                }
                if dead.dying.is_some_and(|t| t >= mob::DEATH_TIME) && dead.kind.is_cube() && dead.size > 1 {
                    // `SulfurCube.getSplitCount`: two babies (none once primed).
                    let count = if dead.kind == MobKind::SulfurCube {
                        if dead.sulfur_cube.as_ref().is_some_and(|s| s.primed()) { 0 } else { 2 }
                    } else {
                        2 + (self.rng.next_f32() * 3.0) as usize
                    };
                    for n in 0..count {
                        let offset =
                            DVec3::new((n % 2) as f64 - 0.5, 0.5, (n / 2) as f64 - 0.5) * dead.size as f64 * 0.25;
                        let mut child = Mob::new(dead.kind, dead.pos + offset, self.rng.range(0.0, TAU));
                        child.inherit_conversion(&dead);
                        self.conversions.record(dead.uuid, child.uuid);
                        if dead.kind == MobKind::SulfurCube {
                            // `setUpSplitCube`: `setBaby(true)`.
                            child.set_sulfur_size(dead.size / 2);
                        } else {
                            child.set_size(dead.size / 2);
                        }
                        child.inherit_custom(&dead, &dead);
                        self.mobs.push(child);
                    }
                }
                continue;
            }
            // Fliers never land: they hold still after ten ticks.
            let uid = self.mobs[i].uid;
            let look = self.still_looks.iter().find(|(at, _)| *at == uid);
            if let Some(face) = self.still
                && (self.mobs[i].on_ground || self.still_ticks > 10 || look.is_some())
            {
                self.mobs[i].hold_still(world, face);
                if let Some((_, look)) = look {
                    self.mobs[i].keep_capture_look(look);
                }
                self.mobs[i].burning = self.still_burning;
                i += 1;
                continue;
            }
            let before_tame = self.mobs[i].mount.as_ref().map(|s| (s.tame, s.rider));
            let grounded = self.mobs[i].on_ground;
            self.mobs[i].difficulty = difficulty;
            self.mobs[i].griefing = self.villager_griefing;
            self.mobs[i].local_difficulty = self.local_difficulty_at(self.mobs[i].pos);
            self.mobs[i].trader_night = (0.5..0.96).contains(&self.village_time);
            super::solid::fill_mob_solids(i, &mut self.mobs[i], &solids);
            let old = (self.mobs[i].kind, self.mobs[i].uuid);
            self.mobs[i].update(dt, world, ctx, &mut self.rng, &mut events);
            // Water and snow conversions and zombie villager cures run in Mob::update.
            self.conversions.replaced(old, &self.mobs[i], &mut removed);
            self.refresh_mob_solid(i, &mut solids);
            if self.mobs[i].honey_sliding {
                let pos = self.mobs[i].pos;
                self.honey_slide_effects(pos);
            }
            // R11f: a rabbit's hop dust (entity event 1, `spawnSprintParticle`).
            if let Some((pos, vel, cell, block)) = self.mobs[i].goals.hop.dust.take() {
                self.particles.push(crate::particles::Request::Sprint { pos, vel, cell, block });
            }
            // v1.14 Track 8: an enderman's trail where it left, and a
            // villager glad of its last tick's trades (entity event 14).
            if let Some(from) = self.mobs[i].teleported.take() {
                let shape = self.mobs[i].shape();
                let (width, height) = ((shape.half_width * 2.0) as f32, shape.height as f32);
                self.particles.push(Request::EntityTeleport { old: from, new: from, width, height });
            }
            if self.mobs[i].villager.as_mut().is_some_and(|v| std::mem::take(&mut v.pleased)) {
                let (pos, shape) = (self.mobs[i].pos, self.mobs[i].shape());
                self.particles.push(about_body(Kind::HappyVillager, pos, shape, 5, 1.0));
            }
            // R13b: `TradeWithVillager`'s gaze lock reaches its partner now.
            self.apply_gaze_lock(i);
            // R13b: `HoldGroundAttackGoal`'s shout reaches the raiders now.
            self.raider_shout(i);
            // R13b: `ShowTradesToPlayer` read due offers: draw them and let it
            // finish its tick with them.
            if self.trade_sequences.is_some()
                && self.mobs[i].villager.as_ref().is_some_and(|v| v.offers_wanted && v.trades_due != 0)
            {
                self.read_offers(i);
                self.mobs[i].show_trades_tick(ctx);
            }
            let m = &self.mobs[i];
            if let Some((tame, rider)) = before_tame
                && let Some(s) = &m.mount
                && !tame
                && (s.tame || rider.is_some() && s.rider.is_none())
            {
                // `AbstractHorse.spawnTamingParticles` (entity events 7, 6).
                let kind = if s.tame { Kind::Heart } else { Kind::Smoke };
                self.particles.push(about_body(kind, m.pos, m.shape(), 7, 0.5));
            }
            // v1.14 Track 8: `AbstractCubeMob.tick`'s landing (a sulfur
            // cube's is its own upkeep's).
            if matches!(m.kind, MobKind::Slime | MobKind::MagmaCube) && !grounded && m.on_ground && m.alive() {
                let event = if m.kind == MobKind::Slime { Event::SlimeLand } else { Event::MagmaLand };
                let data = (m.shape().half_width * 200.0).round() as u32;
                self.particles.push(Request::Event { pos: m.pos, event, data });
            }
            // And the dust of the block something fell on.
            let power = std::mem::take(&mut self.mobs[i].landing_power);
            if power > 0 {
                let feet = self.mobs[i].pos;
                let block = world.block(super::item::below_pos(feet));
                if let Some(dust) = crate::particles::landing_dust(block, feet, f64::from(power)) {
                    self.particles.push(dust);
                }
            }
            // v1.2 Track 7: a splash into water's bubbles and splashes.
            if let Some((movement, sound)) = self.mobs[i].splash.take() {
                let (pos, shape) = (self.mobs[i].pos, self.mobs[i].shape());
                if !self.mobs[i].silent() {
                    events.push(EntityEvent::Sound { sound, pos });
                }
                let (min, max) = shape.aabb(pos);
                let top = crate::player::fluid::splash_top(world, min, max, pos);
                self.splash_particles(pos, shape.half_width * 2.0, movement, top);
            }
            // v1.3 Track 3 (UX-02): `Illusioner.aiStep` emits 16 cloud particles
            // when its images shuffle.
            if self.mobs[i].illusion.as_mut().is_some_and(|il| std::mem::take(&mut il.shuffled)) {
                let shape = self.mobs[i].shape();
                let mut b =
                    crate::particles::Burst::new(Kind::Cloud, self.mobs[i].pos + DVec3::Y * (shape.height * 0.5), 16);
                b.spread = DVec3::new(shape.half_width, shape.height * 0.5, shape.half_width);
                self.particles.push(crate::particles::Request::Burst(b));
            }
            i += 1;
        }
        removed.detach(self);
        self.resolve_breeding_in(world);
        self.illager_after(dt, world, ctx, &mut events);
        self.mobs_pick_up_loot(&mut events);
        self.mob_index.rebuild(&self.mobs);
        self.watch_doors(dt as f32, &mut events);
        self.resolve_strikes(ctx, &mut events);
        self.separate(dt, ctx, &mut events);
        self.position_undead_riders();
        let zombified = self.nether_upkeep(ctx, &mut events);
        self.dolphin_items();
        // `TurtleLayEggGoal` places its clutch (`setBlockAndUpdate`) in the
        // update that clears the turtle's eggs, so a save can't fall between.
        // Two clutches on one cell in one update: the later turtle's
        // overwrites the earlier, as consecutive `setBlockAndUpdate`s do.
        let mut clutches: Vec<(IVec3, u8)> = Vec::new();
        for m in &mut self.mobs {
            if let Some((cell, eggs)) = m.take_laid_eggs() {
                clutches.retain(|&(c, _)| c != cell);
                clutches.push((cell, eggs));
            }
        }
        for (cell, eggs) in clutches {
            events.push(EntityEvent::AnimalBlock {
                cell,
                from: Block::AIR,
                to: crate::world::overworld_blocks::turtle_eggs(eggs),
                by: None,
            });
        }
        let mut frog_clutches = std::collections::HashSet::new();
        for m in &mut self.mobs {
            if let Some(cell) = m.frog.as_mut().and_then(|s| s.laid.take())
                && frog_clutches.insert(cell)
            {
                m.animal.as_mut().unwrap().pregnant = false;
                m.frog.as_mut().unwrap().sounds |= 1 << super::frog::FrogSound::Lay as u8;
                events.push(EntityEvent::AnimalBlock {
                    cell,
                    from: Block::AIR,
                    to: crate::world::frog_blocks::FROGSPAWN,
                    by: None,
                });
            }
        }
        for m in &mut self.mobs {
            let silent = m.silent();
            if let Some(s) = &mut m.frog {
                let sounds = std::mem::take(&mut s.sounds);
                for sound in super::frog::FrogSound::ALL {
                    if !silent && sounds & (1 << sound as u8) != 0 {
                        events.push(EntityEvent::Sound { sound: MobSound::FrogAction(sound), pos: m.pos });
                    }
                }
            }
        }
        for m in &mut self.mobs {
            if let Some(stack) = m.panda.as_mut().and_then(|s| s.spit.take()) {
                self.items.push(ItemEntity::new(stack, m.pos, DVec3::ZERO, 0.5, &mut self.rng));
            }
        }
        // v1.0 Track 7: dragons no fight owns (spawn eggs).
        self.wild_dragons.griefing_off = !self.villager_griefing;
        // R12b: the players hurt by a living attacker in the last two ticks
        // (`lastHurtByMob`, aged by `fox_upkeep`), for the wings.
        let recent = self.recent_mob_hurt();
        self.wild_dragons.recent_mob_hurt.clone_from(&recent);
        if let Some(fight) = &mut self.fight {
            fight.recent_mob_hurt = recent;
            fight.griefing_off = !self.villager_griefing;
        }
        let dragons_from = events.len();
        let ritual = self.fight.as_ref().is_some_and(|f| f.dragon.is_none() && f.respawn.is_some());
        // v1.14 Track 11: `--still-mobs` holds these in the air.
        if self.still.is_none() {
            self.wild_dragons.update(dt, world, ctx, &mut self.rng, &self.crystals, self.fight.as_ref(), &mut events);
        }
        if let Some(fight) = &mut self.fight {
            fight.dragon_ticking = fight.dragon.as_ref().is_none_or(|d| world.entity_ticking(d.pos.floor().as_ivec3()));
            // The End's crystals tick with the fight.
            fight.update_beside(dt, world, ctx, &mut self.rng, &mut self.crystals, &self.wild_dragons, &mut events);
        } else if !self.crystals.is_empty() || !self.standalone_gateways.list.is_empty() {
            self.crystal_time += dt;
            while self.crystal_time >= 0.05 - 1e-9 {
                self.crystal_time -= 0.05;
                self.crystals.tick(world, false, &mut events);
                self.standalone_gateways.tick(world);
            }
        } else {
            self.crystal_time = 0.0;
        }
        // v1.14 Track 8: level event 2006 where a dragon's fireball burst.
        let fight = self.fight.iter_mut().flat_map(|f| &mut f.clouds);
        for (cell, silent) in fight.chain(&mut self.wild_dragons.clouds).filter_map(|c| c.burst.take()) {
            self.particles.push(Request::event(cell, Event::DragonBreath, 0));
            if !silent {
                let pos = cell.as_dvec3() + DVec3::splat(0.5);
                events.push(EntityEvent::Sound { sound: MobSound::DragonFireballExplode, pos });
            }
        }
        self.report_dragons(ritual && self.fight.as_ref().is_some_and(|f| f.dragon.is_some()));
        // v1.0 second gap round R12: the dragons' wings and bites on mobs.
        self.dragon_strikes(&mut events);
        // R12b: their breath on mobs.
        self.breath_on_mobs(&mut events);
        // v1.0 gap Track 8: `EnderDragon.aiStep`'s `processFlappingMovement`
        // posts `flap` at the dragon with each wing beat it sounds.
        for e in &events[dragons_from..] {
            if let EntityEvent::Sound { sound: super::MobSound::DragonFlap, pos } = *e {
                let none = crate::world::vibration::EventSource::NONE;
                self.sculk.post(pos, crate::world::vibration::GameEvent::Flap, none, None);
            }
        }

        // Mob bow/crossbow shots become arrows, blaze shots fireballs.
        for e in &events {
            match *e {
                EntityEvent::Shoot { from, target, cause, shooter } => {
                    let mut arrow = Arrow::aimed(from, target, cause, &mut self.rng);
                    arrow.shooter = Some(shooter);
                    arrow.custom_effect =
                        self.mobs.iter().find(|m| m.uid == shooter).and_then(|m| m.kind.arrow_effect());
                    if let Some(m) = self.mobs.iter().find(|m| m.uid == shooter) {
                        arrow.enchants = m
                            .equipment
                            .main_hand()
                            .filter(|s| s.item == crate::item::Item::BOW)
                            .map_or(Default::default(), |s| s.enchants);
                    }
                    arrow.tipped = arrow.custom_effect.is_some();
                    // v1.1 Track 3: a piglin's crossbow bolt hits with `CROSSBOW_HIT`.
                    arrow.crossbow = self.mobs.iter().any(|m| m.uid == shooter && m.holds_crossbow());
                    // `Projectile.tick`'s first tick: `projectile_shoot` from its owner.
                    let source = crate::world::vibration::EventSource::mob(shooter);
                    self.sculk.post(from, crate::world::vibration::GameEvent::ProjectileShoot, source, None);
                    self.arrows.push(arrow);
                }
                EntityEvent::MobArrow { from, vel, cause, shooter, enchants } => {
                    let mut arrow = Arrow::mob_shot(from, vel, cause, shooter);
                    arrow.enchants = enchants;
                    // R12d: a stray's, bogged's or parched's arrow at a mob
                    // carries its kind's effect, as at a player.
                    arrow.custom_effect =
                        self.mobs.iter().find(|m| m.uid == shooter).and_then(|m| m.kind.arrow_effect());
                    arrow.tipped = arrow.custom_effect.is_some();
                    // v1.1 Track 3: a pillager's bolt hits with `CROSSBOW_HIT`.
                    arrow.crossbow = self.mobs.iter().any(|m| m.uid == shooter && m.holds_crossbow());
                    let source = crate::world::vibration::EventSource::mob(shooter);
                    self.sculk.post(from, crate::world::vibration::GameEvent::ProjectileShoot, source, None);
                    self.arrows.push(arrow);
                }
                EntityEvent::ThrowTrident { from, target, shooter } => {
                    let stack = self
                        .mobs
                        .iter()
                        .find(|m| m.uid == shooter)
                        .and_then(|m| m.equipment.main_hand().copied())
                        .filter(|s| s.item == crate::weapons::TRIDENT)
                        .unwrap_or(crate::inventory::Stack::new(crate::weapons::TRIDENT, 1));
                    let uncertainty = crate::weapons::trident::mob_uncertainty(self.difficulty as u8);
                    let eye = from + DVec3::Y * f64::from(0.1f32);
                    let t =
                        super::trident::Trident::from_drowned(stack, shooter, eye, target, uncertainty, &mut self.rng);
                    let source = t.event_source();
                    self.sculk.post(t.pos, crate::world::vibration::GameEvent::ProjectileShoot, source, None);
                    self.tridents.push(t);
                }
                EntityEvent::ThrowIceBall { from, dir, uncertainty, shooter } => {
                    // v1.9 Track 4: `Projectile.spawnProjectileUsingShoot`
                    // with the frostbite as its owner: `projectile_shoot`.
                    let kind = super::frostbite::ICE_BALL_PROJECTILE;
                    let power = f64::from(super::frostbite::THROW_POWER);
                    let mut ball =
                        thrown::Thrown::dispensed(kind, from, dir, power, f64::from(uncertainty), &mut self.rng);
                    ball.shooter = Some(shooter);
                    self.sculk.shot(from, crate::world::vibration::EventSource::mob(shooter));
                    self.thrown.push(ball);
                }
                EntityEvent::ThrowPotion { from, vel, potion, thrower } => {
                    // R15d (AUT-01b): `projectile_shoot` from its owner, the witch.
                    self.sculk.shot(from, crate::world::vibration::EventSource::mob(thrower));
                    let mut thrown = potion::ThrownPotion::new(potion, None, from, vel);
                    thrown.thrower = Some(thrower);
                    self.potions.push(thrown);
                }
                EntityEvent::ShootWindCharge { from, dir, inaccuracy, shooter } => {
                    self.sculk.shot(from, crate::world::vibration::EventSource::mob(shooter));
                    self.thrown.push(thrown::Thrown::breeze_charge(from, dir, inaccuracy, shooter, &mut self.rng));
                }
                EntityEvent::ChargedBlast { center } => self.charged_blasts.push(center),
                EntityEvent::Fireball { from, dir, large, shooter } => {
                    let mut ball =
                        if large { fireball::Fireball::large(from, dir) } else { fireball::Fireball::new(from, dir) };
                    ball.owner = Some(super::trident::Owner::Mob(shooter));
                    // R15d (AUT-01b): from its owner, the ghast or blaze.
                    self.sculk.shot(from, crate::world::vibration::EventSource::mob(shooter));
                    self.fireballs.push(ball);
                }
                _ => {}
            }
        }
        // A piglin can loose a bolt in the tick it zombifies. Include
        // the queued shot before any projectile checks for a hit.
        zombified.detach(self);
        events.retain(|e| {
            !matches!(
                e,
                EntityEvent::Shoot { .. }
                    | EntityEvent::MobArrow { .. }
                    | EntityEvent::Fireball { .. }
                    | EntityEvent::ChargedBlast { .. }
                    | EntityEvent::ThrowPotion { .. }
                    | EntityEvent::ThrowTrident { .. }
                    | EntityEvent::ThrowIceBall { .. }
                    | EntityEvent::ShootWindCharge { .. }
            )
        });
        // v1.0 gap Track 4c: the crystals and dragon parts as they now
        // stand, for every projectile but arrows (which strike them at
        // once); their hits are applied once they have all moved.
        let boss = super::dragon::Boxes::new(self.fight.as_ref(), &self.wild_dragons, &self.crystals);
        self.update_wither_skulls(world, ctx, &boss, &mut events);
        // v1.4: the mobs a deflected fireball hit (`LargeFireball.onHitEntity`).
        let mut fireball_hits: Vec<(usize, PlayerId)> = Vec::new();
        {
            let (mobs, sculk) = (&self.mobs, &mut self.sculk);
            let carts: Vec<(u32, DVec3, DVec3)> = if self.fireballs.is_empty() {
                Vec::new()
            } else {
                self.minecarts.iter().map(|c| (c.id, c.aabb().0, c.aabb().1)).collect()
            };
            let hits = &mut fireball_hits;
            self.fireballs.retain_mut(|f| {
                if !world.entity_ticking(f.pos.floor().as_ivec3()) {
                    return true;
                }
                let before = f.pos;
                let from = events.len();
                sculk.flies(if f.large { "fireball" } else { "small_fireball" }, Default::default());
                let keep = f.update(dt, world, ctx, mobs, &carts, &boss, &mut events);
                if let (Some(i), Some(super::trident::Owner::Player(by))) = (f.struck.take(), f.owner) {
                    hits.push((i, by));
                }
                // R15d (AUT-01b): `Context.of(this)`, a projectile of its owner.
                let source = match f.owner {
                    Some(super::trident::Owner::Player(id)) => sculk_events::Sculk::projectile_source(Some(id), None),
                    Some(super::trident::Owner::Mob(uid)) => sculk_events::Sculk::projectile_source(None, Some(uid)),
                    None => sculk_events::Sculk::projectile_source(None, None),
                };
                // v1.1 Track 6: an entity hit posts at its hit location.
                if sculk.land_on_entities(&mut events, from, source) == 0 && !keep {
                    sculk.land(world, f.pos, f.pos - before, source);
                }
                keep
            });
        }
        for (i, by) in fireball_hits {
            let mob = &mut self.mobs[i];
            // `Ghast.hurtServer`: a reflected fireball's hit is 1000.
            let damage = if mob.kind == MobKind::Ghast { 1000.0 } else { super::fireball::LARGE_HIT };
            mob.player_hit_by(by);
            mob.blow = Some(Blow::new("fireball", "fireball"));
            let (kind, pos, burning) = (mob.kind, mob.pos, mob.burning);
            if mob.damage(damage, Some(DVec3::ZERO), &mut self.rng) {
                self.drop_loot_with_fire(kind, pos, 0, burning, true);
            }
            self.react_to_shulker_hits(world, &mut events);
        }
        if self.arrows.iter().any(|a| a.piercing()) {
            self.ensure_mob_ids();
        }
        let others = if self.arrows.is_empty() { Vec::new() } else { self.arrow_targets() };
        // v1.12 Track 5: shulkers a bullet's hit leaves behind during the
        // projectile passes, added once they end.
        let mut born = Vec::new();
        {
            let (sculk, mobs, rng) = (&mut self.sculk, &mut self.mobs, &mut self.rng);
            let mut tick = ProjectileTick {
                dt,
                world,
                ctx,
                mobs,
                boss: &boss,
                rng,
                events: &mut events,
                pvp: self.pvp,
                thundering: self.thundering,
            };
            let mut targets = super::dragon::Targets {
                fight: self.fight.as_mut(),
                wild: &mut self.wild_dragons,
                crystals: &mut self.crystals,
            };
            self.arrows.retain_mut(|a| {
                if !world.entity_ticking(a.pos.floor().as_ivec3()) {
                    return true;
                }
                let was_stuck = a.is_stuck();
                let before = a.pos;
                let from = tick.events.len();
                let uuid = sculk.name_projectile(&mut a.uuid);
                sculk.flies(if a.spectral { "spectral_arrow" } else { "arrow" }, uuid);
                let keep = a.update(&mut tick, &others, Some(&mut targets));
                // v1.12 Track 5: a shulker this arrow hit reacts inside the
                // hit, before the next arrow flies.
                if tick.events.len() > from {
                    super::shulker::react_to_hits(tick.mobs, world, tick.rng, sculk, tick.events, &mut born);
                }
                // `Projectile.onHit`: `projectile_land` at each entity it hit
                // (v1.1 Track 6: the hit location, every one a piercing
                // arrow passes), and on the block it stuck in.
                let source = sculk_events::Sculk::projectile_source(a.owner, a.shooter);
                let hits = sculk.land_on_entities(tick.events, from, source);
                if !was_stuck && (a.is_stuck() || !keep && hits == 0) {
                    let heading = if a.is_stuck() { a.dir.as_dvec3() } else { a.pos - before };
                    sculk.land(world, a.pos, heading, source);
                }
                keep
            });
            // Thrown things are removed when they hit (`Projectile.onHit`).
            let gateways = self.fight.as_mut().map_or(&mut self.standalone_gateways, |f| &mut f.gateway_entities);
            let pearl_tickets = &mut self.pearl_tickets;
            self.pearls.retain_mut(|p| {
                // v1.0 final F11: a pearl ticks where its chunk is
                // entity-ticking, which its own ticket keeps it (the
                // owner's `ENDER_PEARL` ticket, [`Entities::pearl_tickets`]),
                // in whatever level it flies.
                if !world.entity_ticking(p.pos.floor().as_ivec3()) {
                    return true;
                }
                let from = tick.events.len();
                sculk.flies("ender_pearl", Default::default());
                let keep = p.update(&mut tick, gateways);
                if tick.events.len() > from {
                    super::shulker::react_to_hits(tick.mobs, world, tick.rng, sculk, tick.events, &mut born);
                }
                // v1.1 Track 6 (AUT-01b): an entity hit posts at its hit location.
                let source = sculk_events::Sculk::projectile_source(p.owner, None);
                if sculk.land_on_entities(tick.events, from, source) == 0 && !keep {
                    sculk.land(world, p.pos, p.vel, source);
                }
                if keep && let Some(chunk) = p.ticket() {
                    pearl_tickets.push(chunk);
                }
                keep
            });
            self.potions.retain_mut(|p| {
                if !world.entity_ticking(p.pos.floor().as_ivec3()) {
                    return true;
                }
                let from = tick.events.len();
                sculk.flies(if p.lingering { "lingering_potion" } else { "splash_potion" }, Default::default());
                let keep = p.update(&mut tick);
                if tick.events.len() > from {
                    super::shulker::react_to_hits(tick.mobs, world, tick.rng, sculk, tick.events, &mut born);
                }
                // R15d (AUT-01b): a witch's potion is its projectile; v1.1
                // Track 6: an entity hit posts at its hit location.
                let source = sculk_events::Sculk::projectile_source(p.owner, p.thrower);
                if sculk.land_on_entities(tick.events, from, source) == 0 && !keep {
                    sculk.land(world, p.pos, p.vel, source);
                }
                keep
            });
            self.thrown.retain_mut(|t| {
                if !world.entity_ticking(t.pos.floor().as_ivec3()) {
                    return true;
                }
                let from = tick.events.len();
                if t.too_high(ctx.dimension, tick.events) {
                    return false;
                }
                sculk.flies(t.kind.java_id(), Default::default());
                let keep = t.update(&mut tick, &self.mob_index);
                if tick.events.len() > from {
                    super::shulker::react_to_hits(tick.mobs, world, tick.rng, sculk, tick.events, &mut born);
                }
                // v1.1 Track 6 (AUT-01b): an entity hit posts at its hit
                // location (llama spit at each it passes).
                let source = sculk_events::Sculk::projectile_source(t.owner, t.shooter);
                if sculk.land_on_entities(tick.events, from, source) == 0 && !keep {
                    sculk.land(world, t.pos, t.pos - t.previous_pos, source);
                }
                keep
            });
        }
        self.mobs.append(&mut born);
        self.pearl_endermites(&events, ctx);
        self.update_tridents(dt, world, ctx, &boss, &mut events);
        self.react_to_shulker_hits(world, &mut events);
        // v0.16 Track B: firework rockets.
        self.update_fireworks(world, ctx, &boss, &mut events);
        self.react_to_shulker_hits(world, &mut events);
        {
            let (rng, mobs, index) = (&mut self.rng, &self.mobs, &self.mob_index);
            let mut i = 0;
            while i < self.bobbers.len() {
                if !world.entity_ticking(self.bobbers[i].pos.floor().as_ivec3())
                    || self.bobbers[i].update(dt, world, rng, ctx, mobs, index, &boss)
                {
                    // v1.0 gap Track 8d: the block its flight hit.
                    let b = &mut self.bobbers[i];
                    // R16b: `FishingHook.catchingFish`: a bite splashes (0.25,
                    // `1 ± 0.4`).
                    if std::mem::take(&mut b.splashed) {
                        let cue = crate::event_cues::Cue::FishingBobberSplash;
                        events.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos: b.pos });
                    }
                    // v1.14 Track 8: the fish's wake, teasing splashes and bite.
                    if let Some(sign) = b.sign.take() {
                        for burst in sign.particles(b.pos).into_iter().flatten() {
                            self.particles.push(Request::Burst(burst));
                        }
                    }
                    if let Some(cell) = b.struck.take() {
                        events.push(super::projectile::block_hit(
                            cell,
                            b.pos,
                            b.burning(),
                            false,
                            Some(super::trident::Owner::Player(b.owner)),
                            false,
                        ));
                    }
                    i += 1;
                } else {
                    self.bobbers.swap_remove(i);
                }
            }
        }
        for e in &events {
            if let EntityEvent::LingeringCloud { pos, potion, own, owner } = *e {
                let mut cloud = super::lingering::Cloud::new(pos, potion, owner);
                cloud.own = own;
                self.clouds.push(cloud);
            }
        }
        events.retain(|e| !matches!(e, EntityEvent::LingeringCloud { .. }));
        self.ensure_mob_ids();
        self.stamp_sections(ctx, &boss);
        {
            let stamps = &self.section_stamps;
            let (mobs, rng) = (&mut self.mobs, &mut self.rng);
            self.clouds.retain_mut(|cloud| {
                !world.entity_ticking(cloud.pos.floor().as_ivec3())
                    || cloud.tick(dt, ctx, mobs, &boss, stamps, rng, &mut events)
            });
        }
        self.apply_dragon_hits(&mut events);
        self.update_eyes(dt, world, &mut events);
        self.apply_entity_shots(&events, ctx);
        self.resolve_mob_hits(&mut events);
        // v1.12 Track 5: the hits the clouds, the mobs' attacks and their
        // projectiles landed this update.
        self.react_to_shulker_hits(world, &mut events);
        for e in &events {
            match *e {
                EntityEvent::MobShot { kind, pos, killed, burning, player_kill, owner } => {
                    if killed {
                        self.drop_loot_with_fire(kind, pos, 0, burning, player_kill);
                    }
                    if kind == MobKind::Warden
                        && !killed
                        && let Some(owner) = owner
                        && let Some(i) = self.mobs.iter().position(|m| m.kind == kind && m.pos == pos && m.alive())
                    {
                        self.warden_hurt(i, crate::world::vibration::EntityRef::Player(owner), false);
                    }
                    // Java's `VILLAGER_HURT`/`VILLAGER_KILLED` reputation events fire for any
                    // damage a player causes, including arrows and splash potions.
                    if kind == MobKind::Villager
                        && let Some(owner) = owner
                        && let Some(i) = self.mobs.iter().position(|m| m.kind == kind && m.pos == pos)
                    {
                        self.note_villager_hurt(i, owner, killed);
                    }
                    if let Some(owner) = owner
                        && let Some(i) =
                            self.mobs.iter().position(|m| m.kind == kind && m.pos == pos && m.nether.is_some())
                    {
                        self.nether_hurt(i, nether::Foe::Player(owner));
                    }
                    // `HurtByTargetGoal`: projectiles credit their shooter too.
                    if let Some(owner) = owner
                        && !killed
                        && (matches!(
                            kind,
                            MobKind::Dolphin
                                | MobKind::Blaze
                                | MobKind::Panda
                                | MobKind::Armadillo
                                | MobKind::Endermite
                        ) || super::illager::State::for_kind(kind).is_some()
                            || super::neutral::is_neutral(kind))
                        && let Some(i) = self.mobs.iter().position(|m| m.kind == kind && m.pos == pos && m.alive())
                    {
                        self.hurt_by_player_target(i, owner);
                    }
                    // Java's OwnerHurtTargetGoal: a player's wolves join in on what they shoot.
                    if let Some(owner) = owner
                        && !killed
                        && let Some(i) = self.mobs.iter().position(|m| m.kind == kind && m.pos == pos && m.alive())
                    {
                        self.animals_owner_attack(i, owner);
                    }
                }
                EntityEvent::OwnerHurt { player, attacker } => self.mob_hurt_player(player, attacker),
                EntityEvent::DragonXp { pos, points } => {
                    if self.mob_loot {
                        self.spawn_xp(pos, points);
                    }
                }
                EntityEvent::MobKilled { kind, pos, burning, player_kill, looting } => {
                    self.drop_loot_with_fire(kind, pos, looting, burning, player_kill);
                }
                EntityEvent::LaidEgg { pos, variant, hen } => {
                    // `Chicken.aiStep`: `entity_place` at the hen, from it (R15d).
                    let source = crate::world::vibration::EventSource::mob(hen);
                    self.sculk.post(pos, crate::world::vibration::GameEvent::EntityPlace, source, None);
                    // `gameplay/chicken_lay`: the variant's egg (v1.7 Track 2: or
                    // a pack's table).
                    let hen_at = self.mobs.iter().position(|m| m.uid == hen);
                    match self.pack_gift("minecraft:gameplay/chicken_lay", hen_at, pos) {
                        Some(stacks) => {
                            for stack in stacks {
                                self.drop_from_block(stack, pos.floor().as_ivec3());
                            }
                        }
                        None => {
                            self.drop_from_block(crate::inventory::Stack::new(variant.egg(), 1), pos.floor().as_ivec3())
                        }
                    }
                }
                EntityEvent::Hatched { pos, count, variant } => {
                    for _ in 0..count {
                        self.spawn_baby(MobKind::Chicken, pos);
                        let chick = self.mobs.last_mut().unwrap();
                        chick.set_farm_variant(variant);
                        // v1.14 Track 3: one that hatches at a wall steps
                        // clear of it, or doesn't hatch at all.
                        if !chick.make_room(world, crate::physics::Shape::new(0.0, 0.0)) {
                            self.mobs.pop();
                            break;
                        }
                    }
                }
                EntityEvent::ExperienceBurst { pos, toward, points } => self.spawn_xp_toward(pos, toward, points),
                EntityEvent::DropEquipment { stack, pos } => self.scatter(stack, pos),
                EntityEvent::ThrowItem { stack, pos, vel } => {
                    self.items.push(item::ItemEntity::new(stack, pos, vel, 0.5, &mut self.rng));
                }
                EntityEvent::ItemParticle { pos, vel, item } => {
                    self.particles.push(crate::particles::Request::Item { pos, vel, item });
                }
                _ => {}
            }
        }
        events.retain(|e| {
            !matches!(
                e,
                EntityEvent::DragonXp { .. }
                    | EntityEvent::MobKilled { .. }
                    | EntityEvent::LaidEgg { .. }
                    | EntityEvent::Hatched { .. }
                    | EntityEvent::ExperienceBurst { .. }
                    | EntityEvent::DropEquipment { .. }
                    | EntityEvent::ThrowItem { .. }
                    | EntityEvent::ItemParticle { .. }
            )
        });
        let mut destroyed = Vec::new();
        // v1.2 Track 4 (PLY-02c): items, orbs and primed TNT collide with
        // boats, living shulkers and still happy ghasts, as they are after
        // the mobs' and carts' moves.
        let solids = self.collidable_boxes();
        self.items.retain_mut(|item| {
            if !world.entity_ticking(item.pos.floor().as_ivec3()) {
                return true;
            }
            let alive = item.update_among(dt, world, &solids);
            // Burnt or pricked to bits, not despawned or lost to the void: a
            // bundle spills what it holds (`ItemStack.onDestroyed`).
            if !alive && item.age < item::LIFETIME && !crate::physics::below_world(world, item.pos) {
                destroyed.push(*item);
            }
            alive
        });
        for item in destroyed {
            self.spill_destroyed(&item);
        }
        self.orbs.retain_mut(|orb| {
            !world.entity_ticking(orb.pos.floor().as_ivec3()) || orb.update_among(dt, world, ctx, &solids)
        });
        // v1.0 R15b (AUT-04a): `ExperienceOrb.tick`'s `scanForMerges` on
        // each ticking orb's own schedule (`tickCount % 20 == 1`), with
        // `canMerge`'s ids; orbs without one (loaded, made outside
        // `spawn_xp`) get theirs first.
        for i in 0..self.orbs.len() {
            if self.orbs[i].id == 0 {
                self.orbs[i].id = self.fresh_orb_id();
            }
        }
        let mut i = 0;
        while i < self.orbs.len() {
            let ticking = |p: DVec3| world.entity_ticking(p.floor().as_ivec3());
            if ticking(self.orbs[i].pos) && self.orbs[i].ticks % 20 == 1 {
                i = orb::scan_for_merges(&mut self.orbs, i, ticking);
            }
            i += 1;
        }
        let tnt_explodes = self.tnt_explodes;
        let mobs = &self.mobs;
        let alive = |uid| mobs.iter().find(|m| m.uid == uid && m.alive()).map(|m| m.kind);
        self.tnt.retain_mut(|t| {
            !world.entity_ticking(t.pos.floor().as_ivec3())
                || t.update(dt, world, &mut events, tnt_explodes, alive, &solids)
        });
        // v1.1 Track 2: TNT sliding down honey.
        for i in 0..self.tnt.len() {
            if std::mem::take(&mut self.tnt[i].honey_sliding) {
                let pos = self.tnt[i].pos;
                self.honey_slide_effects(pos);
            }
        }
        self.merge_timer -= dt as f32;
        if self.merge_timer <= 0.0 {
            self.merge_timer = MERGE_INTERVAL;
            item::merge_active(&mut self.items, |p| world.entity_ticking(p.floor().as_ivec3()));
        }

        for e in &events {
            if let EntityEvent::Vibration { pos, event, source } = *e {
                self.sculk.post(pos, event, source, None);
            }
        }
        events.retain(|e| !matches!(e, EntityEvent::Vibration { .. }));
        // v1.0 R15b (ENV-01a): the splashes over bubble columns.
        self.bubble_column_splashes(world, ctx);
        // v1.10 Track 5 (UX-02): items, projectiles and primed TNT
        // entering water.
        self.non_mob_splashes(world, &mut events);
        // v1.2 Track 7: the dragons' cries and squids' ink from this
        // update's hits (and the blows before it).
        // v1.12 Track 5: and any other hit this update (a blast).
        self.react_to_shulker_hits(world, &mut events);
        self.dragon_cries(&mut events);
        self.squid_ink();
        self.count_kills();
        self.report_hits();
        self.tell_pet_deaths();
        events
    }
}

impl Entities {
    /// Mob `attacker` hurt `player` (their `lastHurtByMob`): Java's
    /// `OwnerHurtByTargetGoal` sends their wolves at it, and (v1.0 gap
    /// Track 2f) foxes that trust them defend against it. v1.0 gap Track
    /// 8f: also the mob behind a blast that hurt them.
    ///
    /// [`EntityEvent::OwnerHurt`]; v1.0 gap Track 2h: also called by the game for a blast a mob is behind (a
    /// ghast's fireball, a creeper), as `hurtServer` records any living
    /// source entity.
    pub fn mob_hurt_player(&mut self, player: PlayerId, attacker: u32) {
        // R11: their wolves' `OwnerHurtByTargetGoal` reads the entry below
        // (`mob::wolf`).
        self.player_hurts = self.player_hurts.wrapping_add(1);
        // v1.0 gap Track 2f: the player's `lastHurtByMob`, which foxes that
        // trust it defend against.
        self.player_hurt_by.insert(player, (fox::Attacker::Mob(attacker), self.player_hurts, 0));
    }

    /// v1.0 gap Track 8f: a blast hurt mob `i`, and `by` was behind it
    /// (`DamageSource.getEntity`, for primed TNT its owner): `hurtServer`
    /// makes them its attacker (`setLastHurtByMob`, `lastHurtByPlayer`),
    /// as a projectile they shot does.
    pub(super) fn blamed_for_blast(&mut self, i: usize, by: super::trident::Owner, killed: bool) {
        use super::trident::Owner;
        let Some((kind, own_uid)) = self.mobs.get(i).map(|m| (m.kind, m.uid)) else { return };
        match by {
            Owner::Player(owner) => {
                if kind == MobKind::Villager {
                    self.note_villager_hurt(i, owner, killed);
                }
                if killed {
                    return;
                }
                if kind == MobKind::Warden {
                    self.warden_hurt(i, crate::world::vibration::EntityRef::Player(owner), false);
                }
                if self.mobs[i].nether.is_some() {
                    self.nether_hurt(i, nether::Foe::Player(owner));
                }
                self.hurt_by_player_target(i, owner);
                self.animals_owner_attack(i, owner);
            }
            // A mob isn't its own attacker (a creeper's blast is its own).
            Owner::Mob(uid) if uid != own_uid && !killed => {
                let Some(attacker) = self.mobs.iter().find(|a| a.uid == uid && a.alive()) else { return };
                if kind == MobKind::Wither && super::wither::friend(attacker.kind) {
                    return;
                }
                self.hurt_by_mob(i, uid, false);
            }
            Owner::Mob(_) => {}
        }
    }
}
