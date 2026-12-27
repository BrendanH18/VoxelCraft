//! World startup and restoration; the application only coordinates screens.
use super::*;

mod initial;
pub(super) use initial::STAGING;
use initial::initial_rules;

#[derive(Debug)]
pub(super) enum OpenFailure {
    Access(String),
    Level(String),
    Packs { error: String, can_recover: bool },
}

impl OpenFailure {
    pub(super) fn message(&self) -> &str {
        match self {
            Self::Access(e) | Self::Level(e) | Self::Packs { error: e, .. } => e,
        }
    }
}

impl App {
    /// Keep one-shot options through a successful load for `Game::start`.
    /// An unsuccessful attempt consumes them too, particularly `--new`:
    /// the next world selected must open with its own settings and files.
    pub(super) fn prepare_world(
        &mut self,
        world_dir: &str,
        new: Option<&title::NewWorld>,
        safe_mode: bool,
        scripted: bool,
        mods: &voxelcraft::mods::Installed,
    ) -> Result<(WorldData, Option<SessionLock>), OpenFailure> {
        WorldData::read(self, world_dir, new, safe_mode, scripted, mods).inspect_err(|_| self.args.clear_one_shot())
    }
}

/// Everything read from the level file and its pack selection before the
/// game can start writing a world or replacing process-wide registries.
pub(super) struct WorldData {
    existing: Option<LevelInfo>,
    data_packs: voxelcraft::datapack::PackManager,
    loot: Arc<voxelcraft::loot_data::Registries>,
    dialogs: voxelcraft::dialog::Registry,
    /// v1.13 Track 0: only vanilla, so no mod's code runs either.
    safe_mode: bool,
}

impl WorldData {
    fn read(
        app: &App,
        world_dir: &str,
        new: Option<&title::NewWorld>,
        safe_mode: bool,
        scripted: bool,
        mods: &voxelcraft::mods::Installed,
    ) -> Result<(Self, Option<SessionLock>), OpenFailure> {
        let path = app.saves_dir.join(world_dir);
        if let Some(e) = linked_world(&path, world_dir) {
            return Err(OpenFailure::Access(e));
        }
        let storage = Storage::for_world(path);
        // One process per save. Scripted captures and benchmarks can share
        // a read-only world with the game.
        let lock = match storage.lock() {
            Ok(file) => Some(file),
            Err(_) if scripted => None,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                return Err(OpenFailure::Access(format!(
                    "\"{world_dir}\" is open in another VoxelCraft window. Close it there, then try again."
                )));
            }
            Err(e) => {
                return Err(OpenFailure::Access(format!(
                    "Can't open \"{world_dir}\": {e}. Check that the saves folder can be written, then try again."
                )));
            }
        };
        let replacing = app.args.new_world || app.args.join.is_some();
        let existing = read_level(&storage, replacing)?;
        if new.is_some() && existing.is_some() {
            return Err(OpenFailure::Access(format!("A world named \"{world_dir}\" already exists.")));
        }
        // v1.14 Track 0: before anything is written.
        super::world_options::starting(existing.as_ref(), new, &app.args)
            .map_err(|e| OpenFailure::Access(format!("Can't open \"{world_dir}\": {e}")))?;
        let can_recover = existing.is_some();
        let mut data = if app.args.join.is_some() {
            Self::guest()
        } else if safe_mode {
            if !can_recover {
                return Err(OpenFailure::Access(format!("The save for {world_dir} is missing.")));
            }
            Self::safe_mode(&storage, existing)
        } else {
            Self::open(&storage, existing, new, mods).map_err(|error| OpenFailure::Packs { error, can_recover })?
        };
        if app.args.join.is_none() && app.args.server.is_none() {
            for (option, name) in [("--dimension", &app.args.dimension), ("--pad-dimension", &app.args.pad_dimension)] {
                if let Some(name) = name
                    && data.data_packs.dimensions.named(name).is_none()
                {
                    return Err(OpenFailure::Access(format!(
                        "{option}: {name} isn't defined by the packs enabled in \"{world_dir}\"."
                    )));
                }
            }
            if !scripted {
                data.initialize(&storage, new, &app.args, mods).map_err(OpenFailure::Access)?;
            }
        }
        Ok((data, lock))
    }

    /// A LAN guest starts with vanilla data. Its world is never read
    /// from local saves. A complete host install follows over the wire.
    pub(super) fn guest() -> Self {
        Self {
            existing: None,
            data_packs: voxelcraft::datapack::PackManager::none(),
            loot: Default::default(),
            dialogs: voxelcraft::dialog::Registry::builtin(),
            safe_mode: false,
        }
    }

    pub(super) fn safe_mode(storage: &Storage, existing: Option<LevelInfo>) -> Self {
        log::warn!("Safe Mode: loading only the vanilla data pack");
        let data_packs =
            voxelcraft::datapack::PackManager::recover(storage.dir(), Self::saved_packs(existing.as_ref()));
        let loot = Arc::new(voxelcraft::loot_data::Registries::from_packs(data_packs.packs()));
        Self { existing, data_packs, loot, dialogs: voxelcraft::dialog::Registry::builtin(), safe_mode: true }
    }

    fn saved_packs(existing: Option<&LevelInfo>) -> voxelcraft::datapack::DataPackConfig {
        existing
            .and_then(|level| level.props.get("datapacks"))
            .map(|text| voxelcraft::datapack::DataPackConfig::deserialize(text))
            .unwrap_or_default()
    }

    pub(super) fn open(
        storage: &Storage,
        existing: Option<LevelInfo>,
        new: Option<&title::NewWorld>,
        mods: &voxelcraft::mods::Installed,
    ) -> Result<Self, String> {
        use voxelcraft::datapack::{DATAPACK_DIR, DataPackConfig, PackManager};
        let load = |saved: &DataPackConfig| {
            PackManager::open_world(storage.dir(), saved, mods.mods()).map_err(|problems| {
                log::error!("Data pack validation failed:\n{}", problems.join("\n"));
                // v1.13 Track 8: a mod's own data can be what is broken.
                match voxelcraft::mods::packs::blame(mods.mods(), &problems[0]) {
                    Some(name) => format!("{} It seems to be the mod {name}'s: update it or turn it off.", problems[0]),
                    None => format!("{} Fix or remove the broken pack in {DATAPACK_DIR} and try again.", problems[0]),
                }
            })
        };
        let (data_packs, loot, dialogs) = if let Some(choice) = new.and_then(|n| n.data_packs.as_ref()) {
            copy_new_packs(&choice.dir, &storage.dir().join(DATAPACK_DIR), || load(&choice.config))?
        } else {
            load(&Self::saved_packs(existing.as_ref()))?
        };
        for d in data_packs.dimensions.custom() {
            if crate::world::storage::custom_dimension_dir(storage.dir(), d.name()).is_none() {
                return Err(format!("Can't safely open the save folder for dimension {}.", d.name()));
            }
        }
        Ok(Self { existing, data_packs, loot, dialogs, safe_mode: false })
    }
}

impl Game {
    /// Loads the world saved in `saves_dir/world_dir`, or creates it (also
    /// when `new` describes a world made on the title screen).
    pub(super) fn start(
        shell: Shell,
        args: &Args,
        saves_dir: &std::path::Path,
        world_dir: &str,
        new: Option<title::NewWorld>,
        data: WorldData,
    ) -> Game {
        let Shell { renderer, audio, settings, settings_path, session_options, updates, packs, gilrs, loading, mods } =
            shell;
        // v0.18 Track 4: saved hotbars live beside `options.txt`, like Java's `hotbar.nbt`.
        let hotbars_path = settings_path.as_ref().map(|_| saves_dir.join("hotbars.txt"));
        let storage = Storage::for_world(saves_dir.join(world_dir));
        let WorldData { existing, data_packs, loot, dialogs, safe_mode } = data;
        let seed = existing.as_ref().map_or_else(|| initial::new_seed(new.as_ref(), args), |level| level.seed);
        let first_start = existing.as_ref().is_none_or(|level| level.props.contains_key(initial::INITIAL));
        let root_props = existing.as_ref().map(|l| l.props.clone()).unwrap_or_default();
        // Guests receive their host's registry during the handshake.
        if args.join.is_none() {
            data_packs.dimensions.install();
        }
        data_packs.install();
        use voxelcraft::session::SpawnDimension;
        let (world_spawn_dimension, missing_world_spawn_dimension) =
            match root_props.get("world_spawn_dimension").and_then(|name| SpawnDimension::from_save(name)) {
                Some(SpawnDimension::Known(d)) => (d, None),
                Some(SpawnDimension::Missing(name)) => (Dimension::Overworld, Some(name)),
                None => (Dimension::Overworld, None),
            };
        // v1.11 Track 0: a dedicated server's main level is always the
        // Overworld; the host's saved level doesn't apply (it has no host).
        let saved_player = existing.as_ref().and_then(|l| l.player).filter(|_| args.server.is_none());
        let saved_dimension = if args.server.is_some() || args.join.is_some() {
            Dimension::Overworld
        } else if saved_player.is_none() {
            world_spawn_dimension
        } else {
            // A removed pack level keeps the saved player coordinates
            // and uses the world's current default level at this login.
            match root_props.get("dimension").and_then(|name| SpawnDimension::from_save(name)) {
                Some(SpawnDimension::Known(d)) => d,
                Some(SpawnDimension::Missing(_)) => world_spawn_dimension,
                None => Dimension::Overworld,
            }
        };
        let dimension = args
            .dimension
            .as_deref()
            .filter(|_| args.server.is_none() && args.join.is_none())
            .and_then(|name| data_packs.dimensions.named(name))
            .unwrap_or(saved_dimension);
        let overworld_props = dimension::dimension_props(&root_props);
        let (saved, dimension_props, load_notice) = if existing.is_some() {
            dimension::load_dimension(&storage, dimension, &overworld_props)
        } else {
            Default::default()
        };
        log::info!("world '{world_dir}' seed {seed}, {} modified chunks in the {}", saved.len(), dimension.name());

        let mode = new
            .as_ref()
            .map(|n| n.mode)
            .or(args.mode)
            .or_else(|| existing.as_ref().and_then(|l| l.props.get("mode")).and_then(|m| GameMode::from_name(m)))
            .unwrap_or_default();
        let previous_mode = existing.as_ref().and_then(|l| l.props.get(super::save::PREVIOUS_MODE_KEY));
        let previous_mode = previous_mode.and_then(|m| GameMode::from_name(m));
        let hardcore = starting_hardcore(new.as_ref(), existing.is_some(), args, &root_props);
        let world_name = new
            .as_ref()
            .map(|n| n.name.clone())
            .or_else(|| root_props.get("name").cloned())
            .unwrap_or_else(|| world_dir.to_string());
        // v1.13 Track 0: before the packs' functions are read, which may
        // use commands the mods add. A LAN guest never runs server code.
        let mods = super::mods::WorldMods::start(
            mods,
            args.join.is_none().then(|| voxelcraft::mods::WorldInfo {
                name: world_name.clone(),
                dir: Some(storage.dir().to_owned()),
                seed,
                dedicated: args.server.is_some(),
                hardcore,
            }),
            !safe_mode,
            root_props.get(voxelcraft::mods::manifest::WORLD_KEY),
        );
        // v1.0 R17d: the world's Allow Cheats and default game mode.
        let saved_props = existing.as_ref().map(|l| &l.props);
        let allow_commands = commands::starting_allow_commands(new.as_ref(), saved_props, args, mode, hardcore);
        let default_mode = commands::starting_default_mode(new.as_ref(), saved_props, mode, hardcore);
        let difficulty = if hardcore {
            Difficulty::Hard
        } else {
            new.as_ref()
                .map(|n| n.difficulty)
                .or_else(|| root_props.get("difficulty").and_then(|d| Difficulty::from_name(d)))
                .unwrap_or_default()
        };
        // A world made on the create screen starts with its More tab's rules.
        let gamerules = if first_start && new.is_some() {
            initial_rules(new.as_ref(), args)
        } else {
            starting_rules(root_props.get("gamerules").map(String::as_str), args)
        };
        let inventory = existing
            .as_ref()
            .and_then(|l| l.props.get("inventory"))
            .and_then(|s| Inventory::deserialize(s))
            .unwrap_or_else(|| match mode {
                GameMode::Creative => Inventory::with_hotbar(&CREATIVE_HOTBAR),
                GameMode::Survival | GameMode::Adventure | GameMode::Spectator => Inventory::default(),
            });

        let mut inventory = inventory;
        for &(item, count) in &args.give {
            inventory.add(item, count);
        }
        if let Some(item) = args.offhand {
            inventory.offhand = Some(Stack::new(item, 1));
        }
        for &item in &args.wear {
            if let Some((piece, _)) = item.as_armor() {
                inventory.armor[piece as usize] = Some(Stack::new(item, 1));
            } else if crate::world::skulls::kind_of_item(item).is_some() {
                // v1.1 Track 5: a head or skull goes in the head slot.
                inventory.armor[0] = Some(Stack::new(item, 1));
            }
        }
        if !args.dyes.is_empty() {
            use voxelcraft::inventory::components::apply_dyes;
            for slot in inventory.armor.iter_mut().chain(&mut inventory.slots[..1]) {
                if let Some(dyed) = slot.and_then(|s| apply_dyes(s, &args.dyes)) {
                    *slot = Some(dyed);
                }
            }
        }
        for &(e, level) in &args.enchants {
            match crate::enchant::command(inventory.slots[0], e, level) {
                Ok(stack) => inventory.slots[0] = Some(stack),
                Err(err) => log::warn!("--enchant: {err}"),
            }
        }

        let prop = |k: &str| existing.as_ref().and_then(|l| l.props.get(k));
        // R9: Java's `PortalCooldown`, in ticks (none in older saves).
        let portal_cooldown = super::dimension::load_portal_cooldown(prop("portal_cooldown").map(String::as_str));
        let mut vitals = Vitals::restore(
            prop("health").and_then(|s| s.parse().ok()).unwrap_or(survival::MAX_HEALTH),
            prop("air").and_then(|s| s.parse().ok()).unwrap_or(survival::MAX_AIR),
            prop("death").cloned(),
        );
        if let Some(h) = args.health {
            vitals = Vitals::restore(h, vitals.air, None);
        }
        if let Some(a) = args.air {
            vitals.air = a.clamp(0.0, survival::MAX_AIR);
        }
        if args.burning {
            vitals.ignite(600.0);
        }
        if let Some(text) = prop("hunger") {
            let n: Vec<f32> = text.split(',').filter_map(|v| v.parse().ok()).collect();
            if let [food, saturation, exhaustion] = n[..] {
                vitals.hunger = survival::Hunger::restore(food, saturation, exhaustion);
            }
        }
        if let Some(f) = args.food {
            vitals.hunger = survival::Hunger::restore(f, 0.0, 0.0);
        }
        if let Some(xp) = prop("xp").and_then(|t| crate::simulation::experience::Experience::parse(t)) {
            vitals.xp = xp;
        }
        vitals.time_since_rest =
            prop("time_since_rest").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0).min(i32::MAX as u32);
        vitals.ticks_frozen = prop("ticks_frozen").and_then(|s| s.parse::<u16>().ok()).unwrap_or(0).min(140);
        if let Some(v) = prop("warden_spawn_tracker").and_then(|t| serde_json::from_str(t).ok()) {
            vitals.warden = crate::world::sculk::WardenSpawnTracker::load(&v);
        }
        // v1.0 round 2 R1: a fall or a mace smash's impulse in progress.
        if let Some(v) = prop("fall_state").and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok()) {
            vitals.restore_fall_state(&v);
        }
        if let Some(text) = prop("effects") {
            vitals.effects = crate::simulation::effects::Effects::deserialize(text);
            if let Some(h) = prop("health").and_then(|s| s.parse().ok()) {
                vitals.restore_boosted_health(h);
            }
        }
        // v1.7 Track 6: `/attribute`'s base values and modifiers.
        if let Some(text) = prop("attributes") {
            vitals.attributes = voxelcraft::entity::attributes::Attributes::deserialize(text);
            if let Some(h) = prop("health").and_then(|s| s.parse().ok()) {
                vitals.restore_boosted_health(h);
            }
        }
        for &instance in &args.effects {
            let (damage, _) = vitals.give_effect(instance);
            vitals.damage(damage, voxelcraft::simulation::damage::Cause::MAGIC, mode.invulnerable());
        }
        if let Some(level) = args.xp {
            let total = (0..level.min(1000)).map(crate::simulation::experience::points_to_next).sum();
            vitals.xp = crate::simulation::experience::Experience::restore(level, 0, total);
        }

        let generation = world_generation(existing.as_ref());
        // v1.14 Track 0: `WorldData::read` and `server::open` refused the
        // world already if its options can't be read.
        let (options, bonus_chest) =
            super::world_options::starting(existing.as_ref(), new.as_ref(), args).expect("options checked before");
        let overworld = Generator::with_options(seed, Dimension::Overworld, generation, options);
        let generator = Arc::new(overworld.sibling(dimension));
        let mut player = Player::new(overworld.find_spawn().as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        // v1.11 Track 0: a dedicated server ignores the saved host player
        // (Java's reads level.dat's `Player` only for a single-player owner).
        if let Some((pos, yaw, pitch)) = saved_player {
            player.pos = pos;
            player.yaw = yaw;
            player.pitch = pitch;
        }
        // A custom level has no portal of its own. Start there like a
        // command teleport rather than placing a Nether portal in it.
        let arrival = (dimension != saved_dimension && args.pose.is_none()).then(|| {
            if matches!(dimension, Dimension::Custom(_)) {
                return dimension::Arrival::Command { pos: player.pos };
            }
            if dimension == Dimension::End {
                return dimension::Arrival::EndSpawn { vel: DVec3::ZERO };
            }
            let scale = saved_dimension.coordinate_scale() / dimension.coordinate_scale();
            let border = crate::world::border::WorldBorder::from_props(&dimension_props);
            let p = border.clamp_to_block(player.pos * DVec3::new(scale, 0.0, scale));
            dimension::Arrival::Portal(crate::world::portal::PortalTrip::without_portal(
                p.with_y(if dimension == Dimension::Nether { 64 } else { 100 }),
            ))
        });
        if let Some([x, y, z, yaw, pitch]) = args.pose {
            player.pos = DVec3::new(x, y, z);
            player.yaw = (yaw as f32).to_radians();
            player.pitch = (pitch as f32).to_radians();
            player.flying = true;
        }
        player.can_fly = mode.can_fly();
        player.noclip = mode == GameMode::Spectator;
        if mode == GameMode::Spectator {
            player.flying = true;
        }
        let mut world = World::new(generator, saved, settings.render_distance);
        world.set_simulation_distance(settings.simulation_distance);
        // v1.0 Track 3b: unloaded chunks live in region files. A LAN client
        // has none; scripted runs read them but never write.
        let load_notice = if args.join.is_none() {
            let writable = settings_path.is_some() || args.server.is_some();
            let region = dimension::attach_regions(&mut world, &storage, dimension, &dimension_props, writable);
            load_notice.into_iter().chain(region).reduce(|a, b| format!("{a} {b}"))
        } else {
            load_notice
        };
        world.set_tile_drops(gamerules.bool("block_drops"));
        log::info!("{} worker threads", world.worker_threads());

        let now = Instant::now();
        let previous_eye = player.eye();
        let mut agents = agents::Agents { cheats: args.agent_cheats, ..Default::default() };
        if let Some(address) = args.agent_listen {
            agents.host =
                Some(voxelcraft::control::Host::bind(address, args.agent_token.clone()).unwrap_or_else(|e| {
                    eprintln!("agent host: {e}");
                    std::process::exit(1);
                }));
            eprintln!("Agent host listening on {}", agents.host.as_ref().unwrap().address);
        }
        if let Some(text) = root_props.get("agents") {
            agents.restore(text, dimension.name(), player.pos);
        }
        if let Some(text) = root_props.get("pad_beds") {
            agents.restore_pad_beds(text);
        }
        let mut session = voxelcraft::session::PlayerSession::from_parts(
            crate::entity::PlayerId::HOST,
            player,
            inventory,
            vitals,
            mode,
        );
        let spawn_cell = |key: &str| {
            let mut xyz = root_props.get(key)?.split(',');
            let p = IVec3::new(xyz.next()?.parse().ok()?, xyz.next()?.parse().ok()?, xyz.next()?.parse().ok()?);
            (xyz.next().is_none() && voxelcraft::session::spawnable(p)).then_some(p)
        };
        session.spawn_bed = spawn_cell("bed");
        session.spawn_point = spawn_cell("spawn_point");
        session.restore_spawn_angle(root_props.get("spawn_angle").map(String::as_str));
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("last_death")) {
            session.load_last_death(text);
        }
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("raid_omen_position")) {
            session.load_raid_omen(text);
        }
        if let Some(text) = args.stats.as_ref().or_else(|| existing.as_ref()?.props.get("stats")) {
            session.stats = voxelcraft::session::stats::Stats::parse(text);
        }
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("advancements")) {
            session.advancements = voxelcraft::advancement::Progress::deserialize(text);
        }
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("tags")) {
            session.tags = voxelcraft::entity::tags::Tags::deserialize(text);
        }
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("entered_nether_pos")) {
            session.watch.load_nether_from(text);
        }
        // v1.8 Track 7: the locator bar icon.
        if let Some(icon) = existing
            .as_ref()
            .and_then(|l| l.props.get(voxelcraft::waypoints::ICON_KEY))
            .and_then(|t| serde_json::from_str(t).ok())
            .and_then(|v| voxelcraft::waypoints::Icon::from_json(&v))
        {
            session.waypoint_icon = icon;
        }
        // R11f: the parrots on the host's shoulders.
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("shoulders")) {
            session.shoulders = voxelcraft::entity::shoulder::Shoulders::load(
                &serde_json::from_str(text).unwrap_or(serde_json::Value::Null),
            );
        }
        // v0.18 Track 5: a save from before the recipe book starts from Java's
        // initial book; the first tick checks the loaded inventory.
        if let Some(text) = existing.as_ref().and_then(|l| l.props.get("recipe_book")) {
            session.recipe_book = crate::crafting::book::RecipeBook::deserialize(text);
        }
        session.spawn_anchor = spawn_cell("spawn_anchor");
        session.restore_spawn_dimension(root_props.get("spawn_dimension").map(String::as_str));
        session.ender = existing
            .as_ref()
            .and_then(|l| l.props.get("ender_chest"))
            .and_then(|text| crate::world::chest::Chest::deserialize(text))
            .unwrap_or_default();
        let mut game = Game {
            loading,
            mods,
            session,
            session_lock: None,
            agents,
            lan: lan::Lan::default(),
            split: split::Split {
                follow: args.split_screen.clone(),
                side_by_side: args.split_side,
                capture_dimension: args.pad_dimension.as_deref().and_then(|name| data_packs.dimensions.named(name)),
                ..Default::default()
            },
            // Screenshot runs never read controllers.
            virtual_pad: args.pad_player.clone(),
            pads: {
                let mut pads = gamepad::Pads::new(gilrs);
                let prop = |k: &str| root_props.get(k).map_or("", String::as_str);
                pads.restore(prop("pads"));
                pads
            },
            search: search::Search {
                query: args.inventory_search.clone().unwrap_or_default(),
                focused: args.open_inventory && args.screenshot.is_none(),
                ..Default::default()
            },
            console: console::Console { open: args.open_console, input: "/".into(), ..Default::default() },
            renderer,
            world,
            storage,
            keys: FxHashSet::default(),
            sneak_toggled: false,
            sprint_toggled: false,
            respawn_due: false,
            scroll: 0.0,
            bundle_selection: None,
            bundle_scroll: 0.0,
            screen_mouse: Default::default(),
            frame_limit: Default::default(),
            menu_moves: false,
            view: Default::default(),
            end_flash: Default::default(),
            modifiers: Default::default(),
            mouse_grabbed: false,
            jump_pressed: false,
            difficulty,
            hardcore,
            hearts: Default::default(),
            difficulty_locked: root_props.get("difficulty_locked").is_some_and(|v| v == "true"),
            allow_commands,
            default_mode,
            gamerules,
            inventory_open: args.open_inventory,
            craft: crate::crafting::Grid::new(2),
            recipe_book: Default::default(),
            toasts: Default::default(),
            creative: Default::default(),
            hotbars: hotbars_path
                .as_deref()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .map(|t| voxelcraft::creative::Hotbars::deserialize(&t))
                .unwrap_or_default(),
            hotbars_path,
            work_scroll: 0,
            trade_drag: false,
            trade_seen: None,
            mount_seen: None,
            bubble_popped: 0,
            cursor_px: args.cursor.unwrap_or((0.0, 0.0)),
            body: Default::default(),
            show_hud: !args.no_hud,
            captions: Vec::new(),
            hand: Default::default(),
            camera: args.camera,
            scripted_ride: args.ride.clone(),
            last_frame: now,
            clock: Default::default(),
            previous_eye,
            rendered_eye: previous_eye,
            day_time: args
                .time
                .or_else(|| existing.as_ref().and_then(|l| l.props.get("time")).and_then(|t| t.parse().ok()))
                .unwrap_or(0.08),
            day_count: root_props.get("day_count").and_then(|value| value.parse().ok()).unwrap_or(0),
            // R15c: older saves start the End's clock at 0, as a world new to
            // Java's clocks does.
            end_clock: super::save::saved_end_clock(&root_props),
            bonus_chest,
            credits_seen: root_props.get("credits_seen").is_some_and(|v| v == "1"),
            credits: None,
            owned_pearls: Default::default(),
            world_spawn_dimension,
            missing_world_spawn_dimension,
            world_spawn_angle: voxelcraft::session::parse_spawn_angle(
                root_props.get("world_spawn_angle").map(String::as_str),
            ),
            world_spawn: spawn_cell("world_spawn").unwrap_or_else(|| overworld.find_spawn()),
            weather: starting_weather(
                seed,
                existing.as_ref().and_then(|l| l.props.get("weather")).map(String::as_str),
                args,
            ),
            weathering: Default::default(),
            weather_verts: Vec::new(),
            started: now,
            animation_time: args.animation_time,
            dial_wobble: Default::default(),
            sky_memory: Default::default(),
            last_save: now,
            stats_since: now,
            frames: 0,
            frame_time_sum: 0.0,
            fps: 0.0,
            cpu_ms: 0.0,
            show_debug: args.debug_overlay,
            debug: super::debug::Debug::new(settings_path.as_deref(), previous_mode),
            shots: Default::default(),
            smooth: Default::default(),
            spectator: Default::default(),
            save_error: None,
            screenshot: args.screenshot.clone(),
            // v0.18 Track 7: a world this game hosts takes its icon; scripted
            // runs only when asked (`--world-icon`), LAN clients never.
            world_icon: (args.join.is_none() && (settings_path.is_some() || args.world_icon))
                .then(|| world_icon::WorldIcon::new(saves_dir.join(world_dir))),
            panorama_out: args.panorama.clone(),
            item_review: args.item_review.clone().map(|dir| item_review::ItemReview::new(dir, &args.item_review_range)),
            panorama_face: None,
            screenshot_state: ScreenshotState::Setup,
            screenshot_settled: None,
            open_trading: args.open_trading,
            open_book: args.open_book,
            place: args.place.clone(),
            scripted_commands: args.commands.clone(),
            scripted_keys: args.press.clone(),
            signs: args.signs.clone(),
            pots: args.pots.clone(),
            carts: args.carts.clone(),
            sound_instances: Vec::new(),
            elytra_sound: Default::default(),
            decor_scene: args.decor.clone(),
            brush_scene: args.brush.clone(),
            gateway_age: args.gateway_age,
            turn: args.turn,
            projectile_scene: args.projectiles.clone(),
            open_block: args.open_block,
            drop: args.drop.clone(),
            orbs: args.orbs.clone(),
            placed: false,
            bench_render: args.bench_render.then(Vec::new),
            benchmark: benchmark::Run::from_args(args),
            frame_started: None,
            audio,
            mobs: mobs::Mobs::new(seed, args.spawn.clone(), args.wait)
                .holding(args.spawn_held.clone())
                .babies(args.spawn_baby.clone())
                .captains(args.spawn_captain.clone())
                .villagers(args.spawn_villager.clone())
                .dressed(args.spawn_effects.clone(), args.spawn_trial.clone())
                .dragons(args.spawn_dragon.clone())
                .still(args.still_mobs)
                .burning(args.burning),
            particles: crate::particles::System::new(seed),
            menu: menu::startup_menu(args.open_menu.as_deref()),
            menu_action: None,
            death: Default::default(),
            client_ticks: 0,
            anvil_name: Default::default(),
            screen_focus: Default::default(),
            dropped: Vec::new(),
            pack_records: Vec::new(),
            system_toast: None,
            had_focus: false,
            away: false,
            settings,
            // v1.5 Track 6 (DEF-04): the data folder's skins folder,
            // or `--skin` for this session.
            skins: skins::Skins {
                local: skins::LocalSkin::new(settings_path.as_deref().and_then(skins::folder), args.skin.clone()),
                ..Default::default()
            },
            settings_path,
            session_options,
            updates,
            packs,
            dimension,
            unopened_nether_border: Default::default(),
            overworld_props: if dimension != Dimension::Overworld { overworld_props } else { Default::default() },
            arrival,
            portal: Default::default(),
            portal_seen: false,
            portal_locked: false,
            portal_cooldown,
            owed_portals: root_props
                .get(super::dimension::OWED_PORTALS_KEY)
                .map_or_else(Vec::new, |t| super::dimension::parse_owed_portals(t)),
            portal_arrivals: root_props
                .get(super::portal_travel::PORTAL_ARRIVALS_KEY)
                .map_or_else(Vec::new, |t| super::portal_travel::parse_arrivals(t)),
            carried_vehicle: None,
            command_arrivals: Vec::new(),
            levels: Vec::new(),
            command_outputs: Vec::new(),
            command_seed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64),
            tick_rate: Default::default(),
            titles: Default::default(),
            // v1.5 Track 2: a save without one (older) has an empty scoreboard.
            scoreboard: root_props
                .get("scoreboard")
                .and_then(|text| serde_json::from_str(text).ok())
                .map_or_else(Default::default, |v| voxelcraft::scoreboard::Scoreboard::from_json(&v)),
            command_storage: root_props
                .get("command_storage")
                .map(|s| voxelcraft::commands::data::CommandStorage::deserialize(s))
                .unwrap_or_default(),
            stopwatches: root_props
                .get("stopwatches")
                .map(|s| voxelcraft::commands::stopwatch::Stopwatches::deserialize(s))
                .unwrap_or_default(),
            functions: voxelcraft::commands::function::Functions::new(
                voxelcraft::commands::function::FunctionLibrary::from_packs(data_packs.packs()),
                root_props
                    .get("scheduled_events")
                    .map(|s| voxelcraft::commands::function::Schedule::deserialize(s))
                    .unwrap_or_default(),
            ),
            loot_registries: loot,
            locator: Default::default(),
            dialogs: super::dialogs::Dialogs::new(dialogs),
            server: None,
            server_saving_off: false,
            boss_bars: root_props
                .get("custom_boss_events")
                .map(|s| voxelcraft::bossbar::BossBars::deserialize(s))
                .unwrap_or_default(),
            boss_bar_lerp: Default::default(),
            mod_menus: root_props
                .get(super::save::MOD_MENUS_KEY)
                .map(|s| voxelcraft::session::menus::ModMenus::deserialize(s))
                .unwrap_or_default(),
            data_packs,
            tickets: Default::default(),
            empty_time: Default::default(),
            unattended: false,
            host_dimension: None,
            player_trips: Vec::new(),
            guest_pearls: Vec::new(),
            deferred_travels: Vec::new(),
            across: Default::default(),
            sleepers: Default::default(),
            saving: Default::default(),
            shows: (args.show.clone(), 0),
            pearl_trip: None,
            terrain_version: existing
                .as_ref()
                .map_or(2, |l| l.props.get("terrain").and_then(|v| v.parse().ok()).unwrap_or(1)),
            world_name,
        };
        if game.console.open {
            game.set_grab(false);
        }
        let offscreen = game.bench_render.is_some() || (game.benchmark.is_some() && args.benchmark_offscreen);
        if let Some(renderer) = game.renderer.get_mut() {
            renderer.force_offscreen = offscreen;
        }
        game.world.loot_sequences = root_props
            .get("loot_sequences")
            .and_then(|s| crate::world::loot::RandomSequences::load(s))
            .unwrap_or_default();
        game.world.maps =
            root_props.get("maps").and_then(|s| crate::world::maps::MapStorage::load(s)).unwrap_or_default();
        // v1.0 second gap round R7c (captures): a filled map given with
        // `--give` or `--offhand` has no map yet; it gets a fresh one centred
        // where the player stands, as using an empty map there would.
        let at = game.session.player.pos.floor().as_ivec3();
        let dimension = game.world.generator.dimension;
        let inventory = &mut game.session.inventory;
        for slot in inventory.slots.iter_mut().chain(std::iter::once(&mut inventory.offhand)) {
            if let Some(stack) = slot.as_mut().filter(|s| s.item == crate::item::Item::FILLED_MAP && s.map_id.is_none())
            {
                let data = crate::world::maps::MapData::fresh(at.x, at.z, 0, dimension, true, false);
                stack.map_id = game.world.maps.create(data, crate::item::Item::FILLED_MAP).map_id;
            }
        }
        game.sync_listeners();
        game.restore_dimension(&dimension_props, args.server.is_none() && args.join.is_none());
        if saved_player.is_some()
            && args.join.is_none()
            && args.pose.is_none()
            && root_props.get("dimension").is_some_and(|name| name == dimension.name())
        {
            game.restore_host_gateway(root_props.get(super::portal_travel::HOST_GATEWAY_KEY).map(String::as_str));
        }
        game.load_owned_pearls(&root_props);
        // v1.0 final F11: the other dimensions whose tickets are still
        // running, or that something waits for, run in the background.
        if args.join.is_none() {
            game.open_ticketed_levels();
        }
        // v0.18 Track 0's capture flags: `--open-recipe-book` opens the
        // crafting book (Track 5), `--creative-tab` selects a creative tab
        // (Track 4; the operator tab isn't shown, so it stays on the default).
        if args.open_recipe_book {
            game.session.recipe_book.set_open(crate::crafting::book::BookType::Crafting, true);
        }
        game.recipe_book.alternatives = args.recipe_alternatives.clone();
        if let Some(id) = args.creative_tab
            && let Some(tab) = voxelcraft::creative::catalogue().tabs.iter().position(|t| t.id == id)
        {
            game.creative_select(tab);
            // v1.12 Track 7: selecting the tab clears the search, so
            // `--inventory-search` fills the search tab's box after it.
            if let Some(query) = &args.inventory_search {
                game.search.query = query.clone();
            }
        }
        game.start_advancements(args);
        game.session.sync_attributes();
        if args.server.is_some() {
            // v1.11 Track 0: no window to grab, no host to be dead.
        } else if game.session.vitals.is_dead() {
            game.enter_death();
        } else if game.screenshot.is_none()
            && game.bench_render.is_none()
            && game.benchmark.is_none()
            && !game.console.open
        {
            game.set_grab(true);
        }
        // v1.0 R17d: guests join in the world's default game mode.
        game.lan.mode = game.default_mode;
        game.lan.cheats = args.lan_cheats;
        game.lan.pvp = args.lan_pvp;
        game.lan.restore_rules(root_props.get("lan_rules").map(String::as_str));
        // v1.11 Track 0: a dedicated server has no local profile (and writes
        // none in its folder): commands it runs are the server's own.
        game.lan.profile = if args.server.is_some() {
            "Server".into()
        } else {
            args.profile.clone().unwrap_or_else(|| lan::local_profile(saves_dir))
        };
        game.session.profile_uuid = voxelcraft::waypoints::player_uuid(&game.lan.profile);
        if let Some(address) = args.host_lan
            && let Err(e) = game.open_lan(address)
        {
            game.show_popup(&e);
        }
        // v1.0 Track 1: damage the load worked around.
        if let Some(notice) = load_notice {
            game.report_load_damage(&notice);
        }
        // A LAN guest gets the host's world for this one.
        if args.join.is_none() {
            if first_start && game.dimension == Dimension::Overworld {
                game.world_spawn = game.world.initial_spawn(game.world_spawn);
            }
            game.settle_bonus_chest();
            game.set_up_debug_world(first_start);
            // A saved host, one set down with `--pose` and one on a trip
            // have their place.
            let placed = args.server.is_some() || args.pose.is_some() || game.arrival.is_some();
            if !placed && game.dimension == game.world_spawn_dimension && saved_player.is_none() {
                game.stand_new_host(args.screenshot.is_some() || args.bench_render || args.benchmark_scene.is_some());
            }
        }
        game
    }
}

/// Whether the world is Hardcore: chosen on Create New World, saved in the
/// level file, or `--hardcore` for a world this run creates.
fn starting_hardcore(
    new: Option<&title::NewWorld>,
    existing: bool,
    args: &Args,
    root_props: &std::collections::BTreeMap<String, String>,
) -> bool {
    new.is_some_and(|n| n.hardcore)
        || (args.hardcore && !existing)
        || root_props.get("hardcore").is_some_and(|v| v == "true" || v == "1")
}

/// The saved game rules, with `--gamerule` values set over them (parsing
/// already checked each name and value).
fn starting_rules(saved: Option<&str>, args: &Args) -> GameRules {
    let mut rules = saved.map_or_else(GameRules::default, GameRules::deserialize);
    apply_rules(&mut rules, args);
    rules
}

fn apply_rules(rules: &mut GameRules, args: &Args) {
    for (name, value) in &args.gamerules {
        if let Err(e) = rules.set(name, value) {
            log::warn!("--gamerule {name}={value}: {e}");
        }
    }
}

/// The saved weather, or `--weather`'s at full strength from the start.
fn starting_weather(seed: u64, saved: Option<&str>, args: &Args) -> weather::Weather {
    let mut w = weather::Weather::new(seed);
    if let Some(text) = saved {
        w.deserialize(text);
    }
    match args.weather {
        Some(true) if args.thunder => w.set_thunder(true),
        Some(rain) => w.set(rain, true),
        None => {}
    }
    w
}

/// The generator a world uses: new worlds take the latest, saved ones keep
/// the one their `level.txt` records (see [`super::save::record_generation`]).
fn world_generation(existing: Option<&LevelInfo>) -> Generation {
    existing
        .map_or(Generation::LATEST, |level| Generation::from_prop(level.props.get(Generation::KEY).map(String::as_str)))
}

/// Only a newly created destination is ours to remove on failure. Never
/// merge a new world's temporary selection into an existing pack folder.
fn copy_new_packs<T>(
    from: &std::path::Path,
    to: &std::path::Path,
    load: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let copy_error = |e| format!("Failed to copy data packs to {}: {e}", to.display());
    let result = std::fs::create_dir(to).map_err(copy_error).and_then(|()| {
        let checked = copy_dir(from, to).map_err(copy_error).and_then(|()| load());
        if checked.is_err()
            && let Err(e) = std::fs::remove_dir_all(to)
        {
            log::warn!("Could not remove incomplete pack folder {}: {e}", to.display());
        }
        checked
    });
    if let Err(e) = std::fs::remove_dir_all(from) {
        log::warn!("Could not remove temporary pack folder {}: {e}", from.display());
    }
    result
}

/// `CreateWorldScreen.copyBetweenDirs`.
pub(super) fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if crate::world::storage::is_link(from) || crate::world::storage::is_link(to) {
        return Err(std::io::Error::other("Data pack folders cannot be symbolic links"));
    }
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_file() && !crate::world::storage::is_link(&target) {
            std::fs::copy(entry.path(), &target)?;
        } else {
            return Err(std::io::Error::other(format!("Not a regular data pack file: {}", entry.path().display())));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Args {
        crate::parse_args_from(list.iter().map(|s| s.to_string())).unwrap()
    }

    #[test]
    fn world_creation_cleans_up_a_failed_pack_copy_without_touching_an_existing_folder() {
        use std::fs;
        let work = std::env::temp_dir().join(format!("vc-copy-packs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        let temp = work.join("selection");
        let dest = work.join("datapacks");
        fs::create_dir_all(&temp).unwrap();
        fs::write(temp.join("bad.zip"), b"bad").unwrap();
        let error = copy_new_packs(&temp, &dest, || {
            assert!(dest.join("bad.zip").is_file());
            Err::<(), _>("bad metadata".to_owned())
        });
        assert_eq!(error.unwrap_err(), "bad metadata");
        assert!(!dest.exists() && !temp.exists());
        assert!(copy_new_packs(&temp, &dest, || Ok(())).is_err(), "source vanished");
        assert!(!dest.exists());
        fs::create_dir(&temp).unwrap();
        fs::write(temp.join("pack.zip"), b"new").unwrap();
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("pack.zip"), b"original").unwrap();
        assert!(copy_new_packs(&temp, &dest, || Ok(())).is_err());
        assert_eq!(fs::read(dest.join("pack.zip")).unwrap(), b"original");
        assert!(!temp.exists());
        fs::remove_dir_all(work).unwrap();
    }

    #[test]
    fn bench_lengths_must_be_finite() {
        for bad in ["NaN", "inf", "-1"] {
            assert!(crate::parse_args_from(["--bench-seconds", bad].map(String::from)).is_err(), "{bad}");
            assert!(crate::parse_args_from(["--bench-warmup", bad].map(String::from)).is_err(), "{bad}");
        }
        assert_eq!(args(&["--bench-seconds", "30"]).bench_seconds, 30.0);
    }

    #[test]
    fn session_graphics_flags_survive_autosave_without_replacing_player_preferences() {
        use crate::render::{Effects, Quality};
        let path = std::env::temp_dir().join(format!("vc-session-options-{}.txt", std::process::id()));
        let saved = settings::Settings {
            vsync: true,
            enhanced_graphics: true,
            improved_fog: true,
            sun_shadows: Quality::High,
            reflections: Quality::Medium,
            weather_opacity: 85,
            queue_notifications: false,
            effects: Effects::all(Quality::High),
            ..Default::default()
        };
        saved.save(&path).unwrap();
        let mut live = settings::Settings::load(&path);
        let mut flags = settings::SessionOptions::apply(
            &mut live,
            &args(&[
                "--graphics",
                "classic",
                "--sun-shadows",
                "off",
                "--reflections",
                "high",
                "--graphics-effects",
                "off",
                "--edge-smoothing",
                "on",
                "--queue-notices",
                "on",
                "--weather-opacity",
                "25",
                "--render-scale",
                "70",
                "--no-vsync",
                "--improved-fog",
                "off",
                "--rd",
                "11",
                "--main-hand",
                "left",
            ]),
        );
        assert!(!live.vsync && !live.enhanced_graphics && !live.improved_fog);
        assert_eq!((live.sun_shadows, live.reflections), (Quality::Off, Quality::High));
        assert_eq!(live.effects, Effects::all(Quality::Off));
        assert_eq!(live.weather_opacity, 25);
        assert_eq!(live.render_scale, 70);
        assert!(live.left_handed && live.queue_notifications && live.edge_smoothing);
        live.show_fps = !saved.show_fps;
        flags.edited(&live);
        settings::save_or_report(&flags.persistent(live), &path).unwrap();
        assert_eq!(settings::Settings::load(&path), settings::Settings { show_fps: live.show_fps, ..saved });
        // Both a new value and a deliberate switch back to the session
        // value should persist. Untouched overrides still do not.
        live.reflections = Quality::Off;
        live.sun_shadows = Quality::Medium;
        // One edited effect doesn't take the others with it.
        live.effects.bloom = Quality::Medium;
        flags.edited(&live);
        live.reflections = Quality::High;
        flags.edited(&live);
        settings::save_or_report(&flags.persistent(live), &path).unwrap();
        let read = settings::Settings::load(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            read,
            settings::Settings {
                show_fps: live.show_fps,
                sun_shadows: Quality::Medium,
                reflections: Quality::High,
                effects: Effects { bloom: Quality::Medium, ..saved.effects },
                ..saved
            }
        );
    }

    #[test]
    fn gui_scale_overrides_the_options_for_the_session() {
        let mut settings = settings::Settings::default();
        assert_eq!(settings.gui_scale, 0, "scripted runs start from Auto");
        settings::SessionOptions::apply(&mut settings, &args(&["--screenshot", "x.png", "--gui-scale", "2"]));
        assert_eq!(settings.gui_scale, 2);
        settings::SessionOptions::apply(&mut settings, &args(&["--screenshot", "x.png", "--gui-scale", "auto"]));
        assert_eq!(settings.gui_scale, 0);
        settings::SessionOptions::apply(&mut settings, &args(&[]));
        assert_eq!(settings.gui_scale, 0, "no flag keeps the option");
        // v1.0 R17c: `--main-hand`.
        settings::SessionOptions::apply(&mut settings, &args(&["--main-hand", "left"]));
        assert!(settings.left_handed);
        assert!(crate::parse_args_from(["--main-hand", "middle"].map(String::from)).is_err());
        let error = crate::parse_args_from(["--gui-scale", "2"].map(String::from)).err().unwrap();
        assert!(error.contains("--benchmark-scene"), "{error}");
        assert_eq!(args(&["--benchmark-scene", "nether", "--gui-scale", "2"]).gui_scale, Some(2));
        // At 1280x720 a requested 4 is capped at what fits, as in the options.
        assert_eq!(crate::render::ui::Ui::gui_scale(1280.0, 720.0, 4), 3.0);
        assert!(crate::parse_args_from(["--gui-scale".to_string(), "huge".to_string()]).is_err());
    }

    #[test]
    fn world_setup_flags_do_not_change_the_next_save() {
        let mut once = args(&[
            "--stats",
            "jump=12",
            "--dye",
            "red,blue",
            "--pot",
            "0,64,0,brick|||",
            "--projectile",
            "arrow,1,64,0",
            "--mute",
        ]);
        assert_eq!(once.stats.as_deref(), Some("jump=12"));
        assert_eq!((once.dyes.len(), once.pots.len(), once.projectiles.len()), (2, 1, 1));
        once.clear_one_shot();
        assert!(once.stats.is_none() && once.dyes.is_empty() && once.pots.is_empty() && once.projectiles.is_empty());
        assert!(once.mute, "session settings still apply");
    }

    #[test]
    fn help_lists_all_live_scenes() {
        let help = crate::parse_args_from(["--help".to_owned()]).err().unwrap();
        let line = help.lines().find(|line| line.contains("--benchmark-scene <")).unwrap();
        for name in voxelcraft::performance::SCENES {
            assert!(line.split(['<', '|', '>']).any(|s| s == name), "{name} missing from {line}");
        }
    }

    #[test]
    fn a_scripted_split_destination_needs_a_capture_and_a_seat() {
        let mut capture = args(&["--pad-dimension", "end", "--screenshot", "unused.png", "--pad-player", "play"]);
        assert_eq!(capture.pad_dimension.as_deref(), Some("end"));
        capture.clear_one_shot();
        assert!(capture.pad_dimension.is_none() && capture.pad_player.is_none());
        for flags in [
            &["--pad-dimension", "end", "--screenshot", "x.png"][..],
            &["--pad-dimension", "nether", "--pad-player", "play"],
            &["--pad-dimension", "bogus", "--pad-player", "play", "--screenshot", "x.png"],
        ] {
            assert!(crate::parse_args_from(flags.iter().map(|s| s.to_string())).is_err());
        }
    }

    #[test]
    fn recipe_book_and_creative_tab_open_their_screens() {
        let book = args(&["--open-recipe-book"]);
        assert!(book.open_recipe_book && book.open_inventory, "the recipe book opens in the inventory");
        let table = args(&["--open-recipe-book", "--open-block", "0,64,0"]);
        assert!(table.open_recipe_book && !table.open_inventory, "or beside the block's screen");
        // v1.12 Track 7: the alternatives of one button, with the book.
        let alternatives = args(&["--recipe-alternatives", "oak_stairs"]);
        assert!(alternatives.open_recipe_book && alternatives.open_inventory);
        assert_eq!(alternatives.recipe_alternatives.as_deref(), Some("oak_stairs"));
        assert!(crate::parse_args_from(["--recipe-alternatives", "no_such_item"].map(String::from)).is_err());

        let tab = args(&["--creative-tab", "minecraft:combat"]);
        assert_eq!(tab.creative_tab, Some("combat"));
        assert_eq!(tab.mode, Some(GameMode::Creative));
        assert!(tab.open_inventory);
        assert!(crate::parse_args_from(["--survival", "--creative-tab", "search"].map(String::from)).is_err());
        assert!(crate::parse_args_from(["--creative-tab", "everything"].map(String::from)).is_err());

        let mut once = args(&[
            "--open-recipe-book",
            "--recipe-alternatives",
            "oak_stairs",
            "--creative-tab",
            "search",
            "--hardcore",
        ]);
        once.clear_one_shot();
        assert!(!once.open_recipe_book && once.creative_tab.is_none() && !once.hardcore);
        assert!(once.recipe_alternatives.is_none());
    }

    #[test]
    fn hardcore_applies_to_worlds_this_run_creates() {
        let none = std::collections::BTreeMap::new();
        let hard = args(&["--hardcore"]);
        assert!(starting_hardcore(None, false, &hard, &none));
        assert!(!starting_hardcore(None, true, &hard, &none), "a saved world keeps its own setting");
        assert!(!starting_hardcore(None, false, &args(&[]), &none));
        let saved = std::collections::BTreeMap::from([("hardcore".to_string(), "true".to_string())]);
        assert!(starting_hardcore(None, true, &args(&[]), &saved));
    }

    #[test]
    fn gamerules_and_weather_hold_a_capture_steady() {
        let a = args(&["--gamerule", "advance_time=false", "--gamerule", "advance_weather=false"]);
        let rules = starting_rules(None, &a);
        assert!(!rules.bool("advance_time") && !rules.bool("advance_weather"));
        let saved = GameRules::default().serialize();
        assert!(!starting_rules(Some(&saved), &a).bool("advance_time"), "set over the saved rules");
        assert!(starting_rules(None, &args(&[])).bool("advance_time"));
        assert!(crate::parse_args_from(["--gamerule", "advance_time=soon"].map(String::from)).is_err());

        let thunder = starting_weather(1, None, &args(&["--weather", "thunder"]));
        assert!(thunder.raining && thunder.thundering && thunder.is_thundering(), "at full strength at once");
        let rain = starting_weather(1, None, &args(&["--weather", "rain"]));
        assert!(rain.raining && !rain.thundering && rain.strength == 1.0);
        let clear = starting_weather(1, Some("1,100,1,100"), &args(&["--weather", "clear"]));
        assert!(!clear.raining && !clear.thundering && clear.strength == 0.0);
    }

    #[test]
    fn new_worlds_save_and_reload_as_the_latest_generation() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-worldgen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::new(&dir);

        // A new world uses generation 13 from v1.15.
        let generation = world_generation(None);
        assert_eq!(generation, Generation::V13);
        let generator = Generator::with_generation(7, Dimension::Overworld, generation);
        let mut props = std::collections::BTreeMap::new();
        super::super::save::record_generation(&mut props, generator.generation);
        storage.save(&LevelInfo { seed: 7, player: None, props }, &[]).unwrap();
        let text = std::fs::read_to_string(dir.join("level.txt")).unwrap();
        assert!(text.lines().any(|line| line == "worldgen=13"), "{text}");

        // Reloaded, it stays generation 13.
        let saved = storage.load_level().unwrap();
        let reloaded = Generator::with_generation(saved.seed, Dimension::Overworld, world_generation(Some(&saved)));
        assert_eq!(reloaded.generation.number(), 13);

        // Older worlds keep theirs, including generation 12 from v1.10 to v1.14.
        storage.set_props(&[(Generation::KEY, "12")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V12);
        storage.set_props(&[(Generation::KEY, "11")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V11);
        storage.set_props(&[(Generation::KEY, "10")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V10);
        storage.set_props(&[(Generation::KEY, "9")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V9);
        storage.set_props(&[(Generation::KEY, "8")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V8);
        storage.set_props(&[(Generation::KEY, "7")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V7);
        storage.set_props(&[(Generation::KEY, "6")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V6);
        storage.set_props(&[(Generation::KEY, "5")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V5);
        storage.set_props(&[(Generation::KEY, "2")]).unwrap();
        assert_eq!(world_generation(Some(&storage.load_level().unwrap())), Generation::V2);
        let mut legacy = storage.load_level().unwrap();
        legacy.props.remove(Generation::KEY);
        assert_eq!(world_generation(Some(&legacy)), Generation::V1, "saved before v0.13");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
