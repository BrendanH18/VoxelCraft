//! World save assembly and persistence, separate from event dispatch.
use super::*;
use crate::world::region::REGION_DIR;
/// v1.0 gap Track 8f: a player's ender pearls in their player data (Java's
/// `ender_pearls`).
pub(super) const PEARLS_KEY: &str = "ender_pearls";
/// R15c (ENV-05): the End's clock (`WorldClocks.THE_END`'s total ticks).
pub(super) const END_CLOCK_KEY: &str = "end_clock";

/// The End's clock a load starts from: the saved `end_clock`, or 0 for a
/// save from before R15c, as a world new to Java's clocks starts.
pub(super) fn saved_end_clock(props: &std::collections::BTreeMap<String, String>) -> i64 {
    props.get(END_CLOCK_KEY).and_then(|value| value.parse().ok()).unwrap_or(0)
}

impl Game {
    /// Saves the world and waits until it is on disk: quitting, changing
    /// dimension, `/save` and the LAN host's save all finish here before
    /// the world closes.
    pub(super) fn save(&mut self) {
        self.save_world(true);
    }

    /// v1.0 Track 3b: the periodic save. With region storage, the chunk
    /// records and level files are written by the I/O thread; write errors
    /// reach the player from [`Game::poll_region_storage`].
    pub(super) fn autosave(&mut self) {
        self.save_world(false);
    }

    /// Reports what the region I/O thread found since the last frame: write
    /// errors as a failed save, unreadable chunks as load damage.
    pub(super) fn poll_region_storage(&mut self) {
        let errors = self.world.take_region_errors();
        if !errors.is_empty() {
            let e = errors.join("; ");
            log::error!("save failed: {e}");
            self.show_popup(&format!("Could not save the world: {e}"));
            self.save_error = Some(e);
        }
        let notices = self.world.take_region_notices();
        if !notices.is_empty() {
            self.report_load_damage(&notices.join(" "));
        }
    }

    fn save_world(&mut self, wait: bool) {
        // LAN clients do not own the world; benchmark scenes never write saves.
        if self.lan.client.is_some() || self.benchmark.is_some() {
            self.last_save = Instant::now();
            return;
        }
        self.saving.begin();
        self.before_mod_save();
        self.settle_crystal_hits();
        // A head placed between ticks already consumed its build. Save
        // its mob with the changed blocks, even on immediate shutdown.
        crate::entity::golem::finish_golems(&mut self.world, &mut self.mobs.entities);
        for level in &mut self.levels {
            crate::entity::golem::finish_golems(&mut level.world, &mut level.entities);
        }
        self.settle_conversion_scores();
        let mut props = std::collections::BTreeMap::new();
        let mods = self.save_mods(&mut props);
        props.insert("loot_sequences".into(), self.world.loot_sequences.serialize());
        props.insert("maps".into(), self.world.maps.serialize());
        // v1.5 Track 3: written only once there is something to keep.
        if !self.command_storage.is_empty() {
            props.insert("command_storage".into(), self.command_storage.serialize());
        }
        // v1.7 Track 6: Java's `stopwatches` saved data.
        if !self.stopwatches.is_empty() {
            props.insert("stopwatches".into(), self.stopwatches.serialize());
        }
        // v1.6 Track 2: `/schedule`'s events (Java's `scheduled_events`).
        if !self.functions.schedule.is_empty() {
            props.insert("scheduled_events".into(), self.functions.schedule.serialize());
        }
        if !self.boss_bars.is_empty() {
            props.insert("custom_boss_events".into(), self.boss_bars.serialize());
        }
        // v1.13 Track 4: what mods' kept menus hold.
        if let Some(kept) = self.mod_menus.serialize() {
            props.insert(MOD_MENUS_KEY.into(), kept);
        }
        // v1.6 Track 1: Java's `DataPacks` (`Enabled`, `Disabled`).
        props.insert("datapacks".into(), self.data_packs.config_for_save().serialize());
        props.insert("agents".into(), self.serialize_lan_profiles());
        props.insert("pads".into(), self.pads.serialize());
        props.insert("mode".to_string(), self.session.mode.name().to_string());
        if let Some(before) = self.debug.previous_mode() {
            props.insert(PREVIOUS_MODE_KEY.into(), before.name().into());
        }
        props.insert("difficulty".to_string(), self.difficulty.name().to_string());
        props.insert("hardcore".to_string(), self.hardcore.to_string());
        props.insert("difficulty_locked".to_string(), self.difficulty_locked.to_string());
        commands::record(&mut props, self.allow_commands, self.default_mode);
        props.insert("gamerules".to_string(), self.gamerules.serialize());
        props.insert("lan_rules".to_string(), self.lan.rules_text());
        props.insert(
            "world_spawn".to_string(),
            format!("{},{},{}", self.world_spawn.x, self.world_spawn.y, self.world_spawn.z),
        );
        if let Some(name) = self.missing_world_spawn_dimension.as_deref() {
            props.insert("world_spawn_dimension".into(), name.into());
        } else if self.world_spawn_dimension != Dimension::Overworld {
            props.insert("world_spawn_dimension".into(), self.world_spawn_dimension.name().into());
        }
        if self.world_spawn_angle != [0.0; 2] {
            let [yaw, pitch] = self.world_spawn_angle;
            props.insert("world_spawn_angle".into(), format!("{yaw},{pitch}"));
        }
        props.insert("name".to_string(), self.world_name.clone());
        props.insert("terrain".to_string(), self.terrain_version.to_string());
        // Save what's held or on the crafting grid as if the screen closed.
        let inventory = self.session.inventory_for_save(&self.craft);
        props.insert("inventory".to_string(), inventory.serialize());
        props.insert("health".to_string(), self.session.vitals.health.to_string());
        props.insert("air".to_string(), format!("{:.2}", self.session.vitals.air));
        // R9: Java's `PortalCooldown` (`Entity.saveWithoutId`), in ticks.
        props.insert("portal_cooldown".to_string(), super::dimension::save_portal_cooldown(self.portal_cooldown));
        props.insert("xp".to_string(), self.session.vitals.xp.serialize());
        props.insert("effects".to_string(), self.session.vitals.effects.serialize());
        // v1.7 Track 6: `/attribute`'s base values and modifiers.
        if !self.session.vitals.attributes.unsaved() {
            props.insert("attributes".into(), self.session.vitals.attributes.serialize());
        }
        props.insert("time_since_rest".into(), self.session.vitals.time_since_rest.to_string());
        props.insert("ticks_frozen".to_string(), self.session.vitals.ticks_frozen.to_string());
        props.insert("warden_spawn_tracker".into(), self.session.vitals.warden.save().to_string());
        // v1.0 round 2 R1: a fall or a mace smash's impulse in progress.
        if let Some(fall) = self.session.vitals.fall_state() {
            props.insert("fall_state".into(), fall.to_string());
        }
        let h = self.session.vitals.hunger;
        props.insert("hunger".to_string(), format!("{:.2},{:.2},{:.3}", h.food, h.saturation, h.exhaustion));
        if let Some(cause) = &self.session.vitals.death {
            props.insert("death".to_string(), cause.clone());
        }
        // v1.0 gap Track 8f: the host's pearls (`ServerPlayer.saveEnderPearls`).
        let host = crate::entity::PlayerId::HOST;
        if let Some(pearls) = self.saved_pearls(host) {
            props.insert(PEARLS_KEY.to_string(), pearls.to_string());
        }
        props.insert("dimension".to_string(), self.dimension.name().to_string());
        props.insert("time".to_string(), format!("{:.5}", self.day_time));
        props.insert("day_count".to_string(), self.day_count.to_string());
        props.insert(END_CLOCK_KEY.to_string(), self.end_clock.to_string());
        props.insert("weather".to_string(), self.weather.serialize());
        if self.credits_seen {
            props.insert("credits_seen".to_string(), "1".to_string());
        }
        if !self.owed_portals.is_empty() {
            props.insert(dimension::OWED_PORTALS_KEY.to_string(), dimension::owed_portals_text(&self.owed_portals));
        }
        // v1.0 final Track F2: travellers waiting for other dimensions, and
        // a vehicle on its way with the host.
        let arrivals = self.saved_portal_arrivals();
        if !arrivals.is_empty() {
            props.insert(
                super::portal_travel::PORTAL_ARRIVALS_KEY.to_string(),
                super::portal_travel::arrivals_text(&arrivals),
            );
        }
        if let Some(gateway) = self.saved_host_gateway() {
            props.insert(super::portal_travel::HOST_GATEWAY_KEY.into(), gateway);
        }
        if let Some(b) = self.session.spawn_bed {
            props.insert("bed".to_string(), format!("{},{},{}", b.x, b.y, b.z));
        }
        if let Some(level) = self.session.saved_spawn_dimension() {
            props.insert("spawn_dimension".into(), level.into());
        }
        // v1.0 R2: the angle stored with the spawn (an additive key).
        props.insert("spawn_angle".to_string(), self.session.spawn_angle_to_string());
        props.insert("ender_chest".to_string(), self.ender_for_save().serialize());
        if let Some(a) = self.session.spawn_anchor {
            props.insert("spawn_anchor".to_string(), format!("{},{},{}", a.x, a.y, a.z));
        }
        if let Some(text) = self.session.last_death_to_string() {
            props.insert("last_death".to_string(), text);
        }
        if let Some(text) = self.session.raid_omen_to_string() {
            props.insert("raid_omen_position".to_string(), text);
        }
        props.insert("stats".to_string(), self.session.stats.serialize());
        // v1.5 Track 2: the scoreboard (an additive key, written once it
        // holds something), Java's `ScoreboardSaveData` fields as JSON.
        if !self.scoreboard.is_empty() {
            props.insert("scoreboard".to_string(), self.scoreboard.to_json().to_string());
        }
        props.insert("advancements".to_string(), self.session.advancements.serialize());
        if !self.session.tags.is_empty() {
            props.insert("tags".to_string(), self.session.tags.serialize());
        }
        if let Some(text) = self.session.watch.nether_from_to_string() {
            props.insert("entered_nether_pos".to_string(), text);
        }
        // R11f: the parrots on the host's shoulders (an additive key, written
        // only when one sits there).
        if !self.session.shoulders.is_empty() {
            props.insert("shoulders".to_string(), self.session.shoulders.save().to_string());
        }
        // v1.8 Track 7: the locator bar icon `/waypoint modify` set, written
        // only when it has data, as Java's `locator_bar_icon` is.
        if self.session.waypoint_icon.has_data() {
            props.insert(voxelcraft::waypoints::ICON_KEY.into(), self.session.waypoint_icon.to_json().to_string());
        }
        props.insert("recipe_book".to_string(), self.session.recipe_book.serialize());
        if let Some(p) = self.session.spawn_point {
            props.insert("spawn_point".to_string(), format!("{},{},{}", p.x, p.y, p.z));
        }
        // v1.11 Track 0: a dedicated server's level file holds no player
        // (Java's `saveDataTag` writes no `Player` tag without a
        // single-player profile); its players are in `agents`.
        if !self.has_host() {
            for key in HOST_KEYS {
                props.remove(*key);
            }
        }
        let seed = self.world.generator.seed;
        record_generation(&mut props, self.world.generator.generation);
        // v1.14 Track 0: neither has a line in a default world.
        self.world.generator.options().to_props(&mut props);
        self.bonus_chest.to_props(&mut props);
        // v1.0 final F11: the levels running in the background first (an
        // Overworld among them gives the root level file its state).
        // v1.11 integration: a background level's failed write stays
        // reported though the level swapped in saves.
        let background_saved = self.save_background_levels(seed);
        if let Some(error) = dimension::blocked_folder(&self.storage, self.dimension) {
            log::error!("save failed: {error}");
            self.show_popup(&format!("Could not save the world: {error}"));
            self.save_error = Some(error);
            self.last_save = Instant::now();
            return;
        }
        if self.world.writes_records() {
            self.save_regions(seed, props, mods, wait, background_saved);
            self.saving.follow(&self.world);
            self.last_save = Instant::now();
            return;
        }
        // A dimension with region files keeps its chunks there. If they
        // couldn't be opened, saving without them would write a `chunks.bin`
        // and a level file without `region_chunks`, and the next launch
        // would move the region files aside as unsaved: refuse instead.
        let regions = dimension::storage_for(&self.storage, self.dimension).dir().join(REGION_DIR);
        if matches!(self.dimension, Dimension::Custom(_)) || may_hold_regions(&regions) {
            let e = "this dimension's region files couldn't be opened, so nothing was written over them";
            log::error!("save failed: {e} ({})", regions.display());
            self.show_popup(&format!("Could not save the world: {e}"));
            self.save_error = Some(e.to_string());
            self.last_save = Instant::now();
            return;
        }
        self.world.finish_leaves();
        let chunks = self.world.modified_chunks();
        // The overworld saves with the player; the Nether in its own folder.
        // A mod's file that can't be written is an error of this save, but
        // the world is saved all the same.
        let mods = mods.write();
        let result = match self.dimension {
            Dimension::Overworld => {
                props.extend(self.dimension_props());
                let player = self.host_place();
                self.storage.save(&LevelInfo { seed, player, props }, &chunks)
            }
            Dimension::Nether | Dimension::End | Dimension::Custom(_) => {
                let nether = LevelInfo { seed, player: None, props: self.dimension_props() };
                dimension::storage_for(&self.storage, self.dimension).save(&nether, &chunks).and_then(|()| {
                    props.extend(self.overworld_props.clone());
                    let player = self.host_place();
                    self.storage.save_level(&LevelInfo { seed, player, props })
                })
            }
        };
        match result.and(mods) {
            Ok(()) => {
                if background_saved {
                    self.save_error = None;
                }
                log::info!(
                    "saved {} modified {} chunks to {}",
                    chunks.len(),
                    self.dimension.name(),
                    self.storage.dir().display()
                )
            }
            Err(e) => {
                log::error!("save failed: {e}");
                self.show_popup(&format!("Could not save the world: {e}"));
                self.save_error = Some(e.to_string());
            }
        }
        self.last_save = Instant::now();
    }
}

/// v1.14 Track 9: the level file's key for the game mode the host was in
/// before this one (Java's `previousPlayerGameType`), once there was one.
pub(super) const PREVIOUS_MODE_KEY: &str = "previous_mode";

/// v1.13 Track 4: the level file's key for what mods' kept menus hold.
pub(super) const MOD_MENUS_KEY: &str = "mod_menus";

/// v1.11 Track 0: the level file's keys that belong to the host player,
/// which a dedicated server doesn't write.
pub(super) const HOST_KEYS: &[&str] = &[
    "mode",
    PREVIOUS_MODE_KEY,
    "inventory",
    "health",
    "air",
    "portal_cooldown",
    super::portal_travel::HOST_GATEWAY_KEY,
    "xp",
    "effects",
    "attributes",
    "time_since_rest",
    "ticks_frozen",
    "warden_spawn_tracker",
    "fall_state",
    "hunger",
    "death",
    PEARLS_KEY,
    "credits_seen",
    "bed",
    "spawn_dimension",
    "spawn_angle",
    "ender_chest",
    "spawn_anchor",
    "last_death",
    "raid_omen_position",
    "stats",
    "advancements",
    "tags",
    "entered_nether_pos",
    "shoulders",
    voxelcraft::waypoints::ICON_KEY,
    "recipe_book",
    "spawn_point",
];

impl Game {
    /// The host's place for the level file: none on a dedicated server.
    fn host_place(&self) -> Option<(DVec3, f32, f32)> {
        let p = &self.session.player;
        self.has_host().then_some((p.pos, p.yaw, p.pitch))
    }

    /// v1.0 Track 3b: a save with region storage. Entities stored in
    /// unloaded chunks and the level file's state for chunks that aren't
    /// loaded go to their records, loaded chunks whose blocks changed write
    /// them, and the level files (the dimension's, then the player's) are
    /// written by the I/O thread once those records are on disk, followed by
    /// moving a migrated `chunks.bin` aside. `wait` blocks until all of it
    /// is written.
    fn save_regions(
        &mut self,
        seed: u64,
        mut props: std::collections::BTreeMap<String, String>,
        mods: voxelcraft::mods::Save,
        wait: bool,
        background_saved: bool,
    ) {
        let started = Instant::now();
        let stored = self.mobs.entities.take_stored_batches(&mut self.world);
        let records = self.world.save_records(stored);
        let player = self.host_place();
        let dimension = dimension::storage_for(&self.storage, self.dimension);
        let legacy = self.dimension.builtin_code().is_some();
        let root = self.storage.clone();
        let (own, player_level) = match self.dimension {
            Dimension::Overworld => {
                props.extend(self.dimension_props());
                (LevelInfo { seed, player, props }, None)
            }
            Dimension::Nether | Dimension::End | Dimension::Custom(_) => {
                let own = LevelInfo { seed, player: None, props: self.dimension_props() };
                props.extend(self.overworld_props.clone());
                (own, Some(LevelInfo { seed, player, props }))
            }
        };
        let Some(store) = self.world.regions() else { return };
        store.after_writes(move || {
            // A mod's file that can't be written is an error of this save,
            // but the world is saved all the same.
            let mods = mods.write();
            dimension.save_level(&own)?;
            if let Some(level) = player_level {
                root.save_level(&level)?;
            }
            if legacy {
                dimension.retire_chunks_file()?;
            }
            mods
        });
        let result = if wait { self.world.flush_regions() } else { Ok(()) };
        match result {
            Ok(()) => {
                if wait && background_saved {
                    self.save_error = None;
                }
                log::info!(
                    "saved {records} {} chunk records to {} ({:.1} ms on the main thread{})",
                    self.dimension.name(),
                    self.storage.dir().display(),
                    started.elapsed().as_secs_f64() * 1000.0,
                    if wait { ", written" } else { "; writing" }
                );
            }
            Err(e) => {
                log::error!("save failed: {e}");
                self.show_popup(&format!("Could not save the world: {e}"));
                self.save_error = Some(e.to_string());
            }
        }
    }
}

impl Game {
    /// v1.0 final F11: saves each background level as the host's level is
    /// saved: entities stored in its unloaded chunks and its loaded chunks
    /// to their region records, then (once those are on disk) its level
    /// file. A background Overworld's level state goes into the root level
    /// file with the player's (`overworld_props`), written by the host's
    /// level's save after it. Each waits until it is on disk: they hold
    /// only what their tickets reach. Whether every one was written.
    fn save_background_levels(&mut self, seed: u64) -> bool {
        let mut saved = true;
        let writable = self.writable_levels();
        for i in 0..self.levels.len() {
            let result = self.with_level(i, |g| {
                if let Some(error) = dimension::blocked_folder(&g.storage, g.dimension) {
                    return Err(std::io::Error::other(error));
                }
                if !g.world.writes_records() {
                    // Background levels have no legacy chunks.bin fallback.
                    // Even a failure to create the very first region folder
                    // would lose edits, tickets and border changes.
                    if writable {
                        return Err(std::io::Error::other(format!(
                            "the region files for {} couldn't be opened, so its changes were not saved",
                            g.dimension.name()
                        )));
                    }
                    return Ok(None);
                }
                let stored = g.mobs.entities.take_stored_batches(&mut g.world);
                let records = g.world.save_records(stored);
                let props = g.dimension_props();
                log::info!("saved {records} {} chunk records (in the background)", g.dimension.name());
                if g.dimension == Dimension::Overworld {
                    return g.world.flush_regions().map(|()| Some(props));
                }
                let dimension = dimension::storage_for(&g.storage, g.dimension);
                let legacy = g.dimension.builtin_code().is_some();
                let own = LevelInfo { seed, player: None, props };
                if let Some(store) = g.world.regions() {
                    store.after_writes(move || {
                        dimension.save_level(&own)?;
                        if legacy {
                            dimension.retire_chunks_file()?;
                        }
                        Ok(())
                    });
                }
                g.world.flush_regions().map(|()| None)
            });
            match result {
                Ok(Some(overworld)) => self.overworld_props = overworld,
                Ok(None) => {}
                Err(e) => {
                    log::error!("save failed: {e}");
                    self.show_popup(&format!("Could not save the world: {e}"));
                    self.save_error = Some(e.to_string());
                    saved = false;
                }
            }
        }
        saved
    }
}

/// Records the world's generator in its `level.txt` properties, for
/// `startup::world_generation` to read back.
pub(super) fn record_generation(props: &mut std::collections::BTreeMap<String, String>, generation: Generation) {
    props.insert(Generation::KEY.to_string(), generation.number().to_string());
}

/// Whether `regions` (a dimension's region folder) is there, or can't be
/// checked: either way the legacy `chunks.bin` save must not run.
fn may_hold_regions(regions: &std::path::Path) -> bool {
    !matches!(regions.try_exists(), Ok(false))
}

impl Game {
    /// v1.0 gap Track 8f: the pearls saved with the host's and each
    /// profile's player data, waiting until their owner is in their level.
    pub(super) fn load_owned_pearls(&mut self, root: &std::collections::BTreeMap<String, String>) {
        if let Some(v) = root.get(PEARLS_KEY).and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok()) {
            self.owned_pearls.load(&v, crate::entity::PlayerId::HOST);
        }
        for p in self.agents.offline.values_mut() {
            if let Some(id) = agents::profile_id(p)
                && let Some(pearls) = p.as_object_mut().and_then(|p| p.remove(PEARLS_KEY))
            {
                self.owned_pearls.load(&pearls, id);
            }
        }
    }

    /// v1.0 gap Track 8f: pearls are in the level only while their owner
    /// is (the host, or an active profile).
    pub(super) fn sync_owned_pearls(&mut self) {
        if self.lan.client.is_some() {
            return;
        }
        // v1.10 Track 1: a pearl stays in its level while its owner is in
        // the game, in whichever level (`PlayerList.remove` takes it out).
        let agents = &self.agents;
        self.owned_pearls.sync(&mut self.mobs.entities, self.dimension, |id| agents.online(id));
    }
}

// Exercise the private startup and save paths alongside the storage tests.
#[cfg(test)]
#[path = "../../tests/save_compat/game.rs"]
mod release_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn a_golem_built_just_before_shutdown_survives_in_each_level() {
        use crate::app::server::tests::{open_test_server, start_test_server};
        use glam::IVec3;
        use voxelcraft::entity::MobKind;
        use voxelcraft::world::block::Block;

        let (mut game, dir) = open_test_server("golem-before-save");
        let other = game.open_level(super::Dimension::Nether);
        let head = game.world_spawn.with_y(100);
        for world in [&mut game.world, &mut game.levels[other].world] {
            world.load_ground_now(head, 0);
            world.set_block(head - IVec3::Y * 2, Block::SNOW);
            world.set_block(head - IVec3::Y, Block::SNOW);
            assert!(world.set_block_by_command(head, Block::CARVED_PUMPKIN));
            assert_eq!(world.get_block(head), Some(Block::AIR));
        }
        assert!(game.stop_server());
        drop(game);

        let mut game = start_test_server(&dir);
        let other = game.open_level(super::Dimension::Nether);
        let level = &mut game.levels[other];
        for (world, entities) in [(&mut game.world, &mut game.mobs.entities), (&mut level.world, &mut level.entities)] {
            world.load_ground_now(head, 0);
            entities.sync_chunk_entities(world);
            assert_eq!(world.get_block(head - IVec3::Y), Some(Block::AIR));
            let mut golems = entities.mobs.iter().filter(|m| m.kind == MobKind::SnowGolem);
            let golem = golems.next().unwrap();
            assert!(golem.built);
            assert_eq!(golem.pos.floor().as_ivec3(), head - IVec3::Y * 2);
            assert!(golems.next().is_none());
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn conversion_scores_settle_before_commands_and_before_saving_between_ticks() {
        use crate::app::server::tests::{open_test_server, start_test_server};
        use voxelcraft::entity::{MobKind, targets::Key};
        use voxelcraft::inventory::Stack;
        use voxelcraft::item::Item;
        use voxelcraft::scoreboard::Criterion;

        let (mut game, dir) = open_test_server("conversion-scores");
        let other = game.open_level(super::Dimension::Nether);
        let spawn = game.world_spawn;
        game.world.load_ground_now(spawn, 0);
        let e = &mut game.mobs.entities;
        let at = spawn.as_dvec3();
        let i = e.mobs.len();
        e.spawn(MobKind::Mooshroom, at);
        e.mobs[i].tags.add("orchard");
        let old = e.give_uuid(Key::Mob(i)).unwrap().to_string();
        game.scoreboard.add_team("farm");
        game.scoreboard.add_objective("points", Criterion::Dummy, "Points");
        game.scoreboard.join(&old, "farm");
        game.scoreboard.set(&old, "points", 17, None);
        assert!(e.use_mooshroom(i, Item::SHEARS).is_some());
        let cow = e.mobs[i].uuid.to_string();
        // A second level can run a command while the level containing
        // the replacement is held aside, before another scoreboard tick.
        game.with_level(other, |g| {
            g.run_console_command(
                "execute in overworld run scoreboard players set @e[type=cow,team=farm,tag=orchard] points 3",
            );
        });
        assert_eq!(game.scoreboard.score(&cow, "points").unwrap().value, 3);
        assert!(game.scoreboard.team_of(&old).is_none() && game.scoreboard.score(&old, "points").is_none());

        // A replacement during /data must also settle inside the command.
        let e = &mut game.mobs.entities;
        let i = e.mobs.len();
        e.spawn(MobKind::Tadpole, at);
        e.mobs[i].tags.add("pond");
        let tadpole = e.give_uuid(Key::Mob(i)).unwrap().to_string();
        game.scoreboard.join(&tadpole, "farm");
        game.scoreboard.set(&tadpole, "points", 11, None);
        game.run_console_command(
            "data merge entity @e[type=tadpole,tag=pond,limit=1] {Age:24000,AgeLocked:1b,NoAI:1b,Silent:1b,Glowing:1b}",
        );
        let frog = &game.mobs.entities.mobs[i];
        assert_eq!(frog.kind, MobKind::Frog);
        assert!(frog.tags.has("pond") && frog.no_ai() && frog.silent() && !frog.glowing());
        assert_eq!(game.scoreboard.team_of(&frog.uuid.to_string()).unwrap().name, "farm");
        assert!(game.scoreboard.score(&tadpole, "points").is_none() && game.scoreboard.team_of(&tadpole).is_none());

        // A capture with no command or tick before shutdown.
        let e = &mut game.mobs.entities;
        let i = e.mobs.len();
        e.spawn(MobKind::SulfurCube, at);
        let cube = e.give_uuid(Key::Mob(i)).unwrap().to_string();
        game.scoreboard.join(&cube, "farm");
        game.scoreboard.set(&cube, "points", 12, None);
        assert!(e.use_sulfur_cube(i, Some(Stack::new(Item::BUCKET, 1))).is_some());
        assert!(game.stop_server());
        drop(game);
        let mut game = start_test_server(&dir);
        assert!(game.scoreboard.team_of(&cube).is_none() && game.scoreboard.score(&cube, "points").is_none());
        assert_eq!(game.scoreboard.team_of(&cow).unwrap().name, "farm");
        assert_eq!(game.scoreboard.score(&cow, "points").unwrap().value, 3);
        // A dedicated server with no players need not have opened the
        // spawn column's entity record yet.
        game.world.load_ground_now(spawn, 0);
        game.mobs.entities.sync_chunk_entities(&mut game.world);
        assert!(game.mobs.entities.mobs.iter().any(|m| m.uuid.to_string() == cow && m.tags.has("orchard")));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_background_level_without_a_region_store_cannot_report_a_clean_save() {
        use super::Dimension;
        let (mut game, dir) = crate::app::server::tests::open_test_server("background-without-store");
        let d = Dimension::Nether;
        let i = game.open_level(d);
        let level = &mut game.levels[i];
        // Simulate a failure to create the region directory on a first visit,
        // independent of whether the test user has elevated permissions.
        level.world = game.world.level_source().open(d, Default::default(), 2);
        level.world.set_background(true);
        level.world.border.set_size(100.0);
        let region = super::dimension::storage_for(&game.storage, d).dir().join(super::REGION_DIR);
        if region.is_dir() {
            std::fs::remove_dir_all(&region).unwrap();
        }
        game.save();
        assert!(game.save_error.as_deref().is_some_and(|e| e.contains(d.name())), "{:?}", game.save_error);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// R15d (ENV-05): the End's clock goes through the level file as the
    /// save writes it and the load reads it, and the End's flashes after
    /// the reload are those the clock would have shown without one; a
    /// save from before R15c (the v0.18 fixture) starts it at 0.
    #[test]
    fn the_ends_clock_survives_save_and_reload() {
        use voxelcraft::world::storage::{LevelInfo, Storage};
        let dir = std::env::temp_dir().join(format!("voxelcraft-end-clock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::new(&dir);
        let clock: i64 = 9_876_543;
        let mut props = std::collections::BTreeMap::new();
        props.insert(super::END_CLOCK_KEY.to_string(), clock.to_string());
        storage.save_level(&LevelInfo { seed: 1, player: None, props }).unwrap();
        let loaded = super::saved_end_clock(&storage.load_level().unwrap().props);
        assert_eq!(loaded, clock);
        let (mut kept, mut reloaded) = (voxelcraft::atmosphere::EndFlash::default(), Default::default());
        let mut lit = 0;
        for t in 0..1_800 {
            kept.tick(clock + t);
            voxelcraft::atmosphere::EndFlash::tick(&mut reloaded, loaded + t);
            assert_eq!(kept, reloaded, "tick {t}");
            lit += usize::from(kept.intensity(1.0) > 0.0);
        }
        assert!(lit > 0, "three intervals hold flashes");
        std::fs::remove_dir_all(&dir).unwrap();
        let old = Storage::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/saves/v0.18/world"));
        let old = old.load_level().unwrap();
        assert!(!old.props.contains_key(super::END_CLOCK_KEY));
        assert_eq!(super::saved_end_clock(&old.props), 0);
    }

    /// Review fix S4, round 2: a region folder that can't be checked (here a
    /// symlink loop, which `Path::exists` reports as missing) counts as one
    /// that is there.
    #[cfg(unix)]
    #[test]
    fn a_region_folder_that_cant_be_checked_refuses_the_legacy_save() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-save-regions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let regions = dir.join("region");
        assert!(!super::may_hold_regions(&regions), "no folder: the legacy save may run");
        std::os::unix::fs::symlink(&regions, &regions).unwrap();
        assert!(!regions.exists());
        assert!(super::may_hold_regions(&regions));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
