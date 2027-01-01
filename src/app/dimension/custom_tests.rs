//! The example pack and mod through the same world, command and save paths
//! the desktop game uses. Each running world gets its own pack registries.

use std::fs;
use std::path::Path;

use super::*;
use crate::app::App;
use crate::app::mods::tests::Folder;
use crate::world::maps::MapData;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::inventory::{Lodestone, Stack};
use voxelcraft::item::Item;
use voxelcraft::mods::Installed;

const ROOM: &str = "workshop:rooms/blue_floor";
const AT: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const STEM: &str = "data/workshop/dimension/rooms/blue_floor.json";
const MEADOW: &str = "high_meadow:meadow";

fn workshop(f: &Folder) -> std::path::PathBuf {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/datapacks/workshop");
    let pack = f.0.join("world/datapacks/workshop");
    for file in [
        "pack.mcmeta",
        STEM,
        "data/workshop/function/visit.mcfunction",
        "data/workshop/function/lantern.mcfunction",
        "data/workshop/function/connector.mcfunction",
        "data/workshop/function/lens.mcfunction",
        "data/workshop/function/toggle_lens.mcfunction",
        "data/workshop/advancement/use_lens.json",
        "data/workshop/worldgen/template_pool/lanterns.json",
    ] {
        let to = pack.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(src.join(file), to).unwrap();
    }
    pack
}

fn app(f: &Folder, options: &[&str]) -> App {
    let args = ["--screenshot", "unused.png", "--seed", "42", "--world-type", "flat"];
    let args = crate::parse_args_from(args.into_iter().chain(options.iter().copied()).map(String::from)).unwrap();
    App::new(args, f.0.clone())
}

fn open(f: &Folder, options: &[&str], safe: bool, mods: Arc<Installed>) -> Game {
    let mut app = app(f, options);
    let (data, lock) = app.prepare_world("world", None, safe, false, &mods).unwrap();
    let mut game = Game::start(f.shell(mods, true), &app.args, &f.0, "world", None, data);
    game.session_lock = lock;
    game
}

fn run(game: &mut Game, text: &str) {
    let reply = game.run_server_command(None, PermissionLevel::Owners, text);
    assert!(reply.errors.is_empty(), "{text}: {:?}", reply.errors);
    game.apply_command_outputs();
}

#[test]
fn first_eviction_keeps_a_filled_chest_and_one_entity_across_recovery_and_save() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    for level in ["overworld", "nether", "end", ROOM] {
        let f = Folder::new("first-record");
        workshop(&f);
        let start =
            || open(&f, &["--dimension", level, "--pose", "1024.5,64,0.5,0,0"], false, Arc::new(Installed::none()));
        let pos = IVec3::new(1026, 64, 2);
        let at = pos.as_dvec3();
        let diamonds = Some(Stack::new(Item::DIAMOND, 7));
        let mut game = start();
        super::reload_tests::load(&mut game, at);
        run(&mut game, "setblock 1026 64 2 chest");
        game.world.chest_mut(pos).unwrap().slots[4] = diamonds;
        run(&mut game, "summon marker 1026.5 65 2.5 {data:{stage:3}}");
        assert_eq!(game.mobs.entities.displays.len(), 1);
        let dimension = game.dimension;
        assert_eq!(dimension.name(), level);
        let uuid = game.mobs.entities.displays[0].uuid;
        // No normal save. Unloading this distant column must be enough
        // to put its block state and entities into the same record.
        game.world.release_unloads();
        game.world.set_player_centers(&[]);
        game.world.update_background();
        game.mobs.entities.sync_chunk_entities(&mut game.world);
        assert!(game.world.get_block(pos).is_none(), "{level}");
        assert!(game.mobs.entities.displays.is_empty(), "{level}");
        game.world.flush_regions().unwrap();
        drop(game);
        let root = Storage::new(f.0.join("world"));
        let first = root.load_level().unwrap();
        assert_eq!(first.props["initial_level"], "1");
        assert_eq!(first.props[crate::world::REGION_KEY], "");
        assert_eq!(first.props[crate::world::GENERATION_KEY], "0");
        assert_eq!(first.props["terrain"], "2");
        if dimension != Dimension::Overworld {
            let local = storage_for(&root, dimension);
            assert!(!local.exists() && local.has_regions(), "{level}");
            let (_, _, notice) = load_dimension(&root, dimension, &first.props);
            assert_eq!(notice, None, "{level}");
        }
        for pass in 1..=2 {
            let mut game = start();
            super::reload_tests::load(&mut game, at);
            game.mobs.entities.sync_chunk_entities(&mut game.world);
            assert_eq!(game.world.chest(pos).unwrap().slots[4], diamonds, "{level} open {pass}");
            assert_eq!(game.mobs.entities.displays.len(), 1, "{level} open {pass}");
            assert_eq!(game.mobs.entities.displays[0].uuid, uuid);
            game.save();
            assert_eq!(game.save_error, None);
            assert_eq!(root.load_level().unwrap().props["terrain"], "2");
        }
    }
}

#[test]
fn a_damaged_level_file_does_not_claim_or_erase_unloaded_region_records() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    for level in ["nether", ROOM] {
        let f = Folder::new("damaged-record");
        workshop(&f);
        let start =
            || open(&f, &["--dimension", level, "--pose", "0.5,64,0.5,0,0"], false, Arc::new(Installed::none()));
        let pos = IVec3::new(1026, 64, 2);
        let diamonds = Some(Stack::new(Item::DIAMOND, 7));
        let mut game = start();
        super::reload_tests::load(&mut game, pos.as_dvec3());
        run(&mut game, "setblock 1026 64 2 chest");
        game.world.chest_mut(pos).unwrap().slots[4] = diamonds;
        run(&mut game, "summon marker 1026.5 65 2.5 {data:{stage:3}}");
        let uuid = game.mobs.entities.displays[0].uuid;
        let local = storage_for(&game.storage, game.dimension);
        game.world.release_unloads();
        game.world.set_player_centers(&[]);
        game.world.update_background();
        game.mobs.entities.sync_chunk_entities(&mut game.world);
        assert!(game.world.get_block(pos).is_none() && game.mobs.entities.displays.is_empty());
        game.save();
        assert_eq!(game.save_error, None);
        drop(game);

        assert!(local.exists() && local.has_regions());
        fs::write(local.dir().join(storage::LEVEL_FILE), "seed=42").unwrap();
        // Both copies are unusable. Even a save before the column is
        // visited again must leave its independently stored data intact.
        fs::write(local.dir().join(storage::LEVEL_OLD), "").unwrap();
        let mut game = start();
        assert_eq!(game.dimension.name(), level);
        assert!(game.world.get_block(pos).is_none());
        assert!(
            fs::read_dir(local.dir())
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("level.txt.damaged-"))
        );
        game.save();
        assert_eq!(game.save_error, None);
        drop(game);
        let mut game = start();
        super::reload_tests::load(&mut game, pos.as_dvec3());
        game.mobs.entities.sync_chunk_entities(&mut game.world);
        assert_eq!(game.world.chest(pos).unwrap().slots[4], diamonds, "{level}");
        assert_eq!(game.mobs.entities.displays.len(), 1, "{level}");
        assert_eq!(game.mobs.entities.displays[0].uuid, uuid);
    }
}

#[test]
fn the_seed_precedes_all_region_writes_even_when_a_custom_level_opens_first() {
    use crate::world::terrain::Generation;
    use crate::world::world_type::{WorldKind, WorldOptions};
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-level");
    let vanilla = || Arc::new(Installed::none());
    let pack = workshop(&f);
    let storage = Storage::new(f.0.join("world"));
    let mut owner = app(&f, &["--dimension", ROOM, "--no-structures"]);
    owner.args.seed = None;
    drop(owner.prepare_world("world", None, false, true, &Installed::none()).unwrap());
    assert!(!storage.exists(), "a capture does not create a world");
    let (data, lock) = owner.prepare_world("world", None, false, false, &Installed::none()).unwrap();
    let first = storage.load_level().unwrap();
    let options = WorldOptions::from_props(&first.props).unwrap();
    assert!(matches!(options.kind, WorldKind::Flat(_)) && !options.structures);
    assert_eq!(first.props["initial_level"], "1");
    assert!(first.props["datapacks"].contains("file/workshop"));
    assert!(!storage.dir().join("dimensions").exists());
    let mut game = Game::start(f.shell(vanilla(), true), &owner.args, &f.0, "world", None, data);
    game.session_lock = lock;
    assert_eq!(game.world.generator.seed, first.seed);
    assert_eq!(game.world.generator.generation, Generation::LATEST);
    assert_eq!(game.dimension.name(), ROOM);
    drop(game); // no save or autosave
    let mut reopened = open(&f, &["--dimension", ROOM], false, vanilla());
    assert_eq!(reopened.world.generator.seed, first.seed);
    assert_eq!(**reopened.world.generator.options(), options);
    reopened.save();
    assert_eq!(reopened.save_error, None);
    drop(reopened);
    assert!(!storage.load_level().unwrap().props.contains_key("initial_level"));

    // Replace a world with all three storage layouts, then interrupt it
    // before a normal save. Even the previous recovery copy must be gone.
    for folder in ["region", "nether/region", "end/region", "dimensions/other/old/island/region"] {
        let path = storage.dir().join(folder);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("r.0.0.vxr"), b"old terrain").unwrap();
    }
    fs::write(storage.dir().join("chunks.bin"), b"old chunks").unwrap();
    // The last replacement finished, but its cleanup was interrupted.
    fs::create_dir(storage.dir().join(".replacing")).unwrap();
    fs::write(storage.dir().join(".replacing/old"), b"kept").unwrap();
    let game = open(&f, &["--new", "--dimension", ROOM], false, vanilla());
    assert_eq!(game.world.generator.seed, 42);
    assert_eq!(storage.load_level().unwrap().seed, 42);
    assert!(!storage.dir().join("level.txt_old").exists());
    for record in ["region/r.0.0.vxr", "nether", "end", "dimensions/other", "chunks.bin", ".replacing"] {
        assert!(!storage.dir().join(record).exists(), "{record}");
    }
    assert!(pack.join(STEM).is_file());
    let kept = fs::read_dir(storage.dir())
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with(".replaced-"))
        .unwrap();
    assert_eq!(fs::read(kept.path().join("old")).unwrap(), b"kept");
    drop(game);
    let world = open(&f, &[], false, vanilla());
    assert_eq!(world.world.generator.seed, 42);
    assert!(world.world.generator.options().structures);
}

#[test]
fn failed_initialization_keeps_the_world_closed_and_failed_replacement_restores_the_records() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-level-failure");
    let dir = f.0.join("world");
    let mut owner = app(&f, &[]);
    fs::create_dir_all(dir.join("level.txt.tmp")).unwrap();
    assert!(owner.prepare_world("world", None, false, false, &Installed::none()).is_err());
    assert!(!dir.join("level.txt").exists() && !dir.join("region").exists());
    fs::remove_dir(dir.join("level.txt.tmp")).unwrap();
    // The final rename can't replace a directory. Everything moved
    // aside up to that point must go back where the game found it.
    fs::create_dir(dir.join("level.txt")).unwrap();
    fs::create_dir(dir.join("region")).unwrap();
    let record = dir.join("region/r.0.0.vxr");
    fs::write(&record, b"old terrain").unwrap();
    fs::write(dir.join("level.txt_old"), b"seed=321\n").unwrap();
    let mut owner = app(&f, &["--new"]);
    assert!(owner.prepare_world("world", None, false, false, &Installed::none()).is_err());
    assert!(!owner.args.new_world);
    assert_eq!(fs::read(&record).unwrap(), b"old terrain");
    assert_eq!(fs::read(dir.join("level.txt_old")).unwrap(), b"seed=321\n");
    assert!(!dir.join(".replacing").exists());
    // A process could also be lost between the moves and the commit.
    // The former seed must not be opened with part of its terrain hidden.
    fs::remove_dir(dir.join("level.txt")).unwrap();
    fs::rename(dir.join("level.txt_old"), dir.join("level.txt")).unwrap();
    fs::create_dir(dir.join(".replacing")).unwrap();
    fs::write(dir.join(".replacing/level.txt"), b"seed=123\n").unwrap();
    fs::rename(dir.join("region"), dir.join(".replacing/region")).unwrap();
    for options in [&[][..], &["--new"][..]] {
        let mut owner = app(&f, options);
        let failure = owner.prepare_world("world", None, false, false, &Installed::none()).err().unwrap();
        assert!(failure.message().contains(".replacing"));
        assert!(matches!(failure, crate::app::startup::OpenFailure::Access(_)));
    }
    assert_eq!(fs::read(dir.join("level.txt")).unwrap(), b"seed=321\n");
    assert_eq!(fs::read(dir.join(".replacing/region/r.0.0.vxr")).unwrap(), b"old terrain");
}

#[test]
#[cfg(unix)]
fn a_linked_world_below_a_folder_named_dimensions_can_save_and_reopen_the_workshop() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let parent = Folder::new("trusted-world");
    let f = Folder(parent.0.join("dimensions/saves"));
    fs::create_dir_all(&f.0).unwrap();
    let real = parent.0.join("linked");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, f.0.join("world")).unwrap();
    workshop(&f);
    let start = || open(&f, &["--dimension", ROOM], false, Arc::new(Installed::none()));
    let mut game = start();
    super::reload_tests::load(&mut game, AT);
    run(&mut game, "setblock 0 64 0 gold_block");
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    assert!(real.join("dimensions/workshop/rooms/blue_floor/level.txt").is_file());
    let mut game = start();
    super::reload_tests::load(&mut game, AT);
    assert_eq!(game.world.get_block(IVec3::new(0, 64, 0)), Some(Block::GOLD_BLOCK));
}

#[test]
#[cfg(unix)]
fn a_linked_replacement_folder_cannot_be_opened_or_reused() {
    let f = Folder::new("linked-stage");
    let dir = f.0.join("world");
    let unrelated = f.0.join("other-world");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&unrelated).unwrap();
    fs::write(unrelated.join("record"), b"unchanged").unwrap();
    std::os::unix::fs::symlink(&unrelated, dir.join(".replacing")).unwrap();
    for replace in [false, true] {
        let failure = crate::app::read_level(&Storage::new(&dir), replace).err().unwrap();
        assert!(matches!(failure, crate::app::startup::OpenFailure::Access(_)));
        assert!(failure.message().contains("is a link"));
    }
    assert_eq!(fs::read(unrelated.join("record")).unwrap(), b"unchanged");
    assert!(!dir.join("level.txt").exists());
}

#[test]
fn a_new_dedicated_server_also_has_a_seed_before_the_first_save() {
    use crate::app::server::tests::{start_test_server_with, test_config};
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-server-level");
    workshop(&f);
    let mut config = test_config(&f.0);
    config.seed = None;
    config.generate_structures = false;
    let game = start_test_server_with(config);
    let storage = Storage::new(f.0.join("world"));
    // Dedicated startup performs a full save before accepting commands.
    // Its backup is the initial record that preceded all chunk writes.
    let first = storage.load_level_old().unwrap();
    let saved = storage.load_level().unwrap();
    assert_eq!(first.seed, game.world.generator.seed);
    assert_eq!(first.seed, saved.seed);
    assert!(!saved.props.contains_key("initial_level"));
    assert_eq!(first.props["datapacks"], saved.props["datapacks"]);
    assert_eq!(first.props["initial_level"], "1");
    assert!(first.props["datapacks"].contains("file/workshop"));
    drop(game);
    let mut game = start_test_server_with(test_config(&f.0));
    assert_eq!(game.world.generator.seed, first.seed);
    assert!(!game.world.generator.options().structures);
    assert!(game.stop_server());
    assert!(!storage.load_level().unwrap().props.contains_key("initial_level"));
}

#[test]
fn safe_mode_keeps_the_generator_selected_by_pack_order_and_exclusions() {
    use voxelcraft::datapack::DataPackConfig;
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("recovered-room");
    let vanilla = || Arc::new(Installed::none());
    let pack = workshop(&f);
    let room = fs::read_to_string(pack.join(STEM)).unwrap();
    // Two higher alphabetical names both replace the floor. One is below
    // workshop in the actual stack, and the other is explicitly disabled.
    for (name, floor) in [("yellow", "gold_block"), ("zebra", "obsidian")] {
        let other = pack.parent().unwrap().join(name);
        fs::create_dir_all(other.join(STEM).parent().unwrap()).unwrap();
        fs::copy(pack.join("pack.mcmeta"), other.join("pack.mcmeta")).unwrap();
        fs::write(other.join(STEM), room.replace("light_blue_concrete", floor)).unwrap();
    }
    let selection = DataPackConfig {
        enabled: vec!["vanilla".into(), "file/yellow".into(), "file/workshop".into()],
        disabled: vec!["file/zebra".into()],
    };
    let storage = Storage::new(f.0.join("world"));
    let mut game = open(&f, &[], false, vanilla());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    storage.set_props(&[("datapacks", &selection.serialize())]).unwrap();
    let meta = pack.join("pack.mcmeta");
    let original = fs::read(&meta).unwrap();
    fs::write(&meta, "{").unwrap();
    let mut safe = open(&f, &[], true, vanilla());
    assert_eq!(safe.data_packs.config(), &DataPackConfig::default());
    assert_eq!(Dimension::from_id(ROOM), None);
    let failed = safe.run_server_command(None, PermissionLevel::Owners, "reload");
    assert!(!failed.errors.is_empty());
    safe.save();
    assert_eq!(safe.save_error, None);
    drop(safe);
    assert_eq!(DataPackConfig::deserialize(&storage.load_level().unwrap().props["datapacks"]), selection);
    fs::write(&meta, original).unwrap();
    let mut game = open(&f, &[], false, vanilla());
    assert_eq!(game.data_packs.config(), &selection);
    run(&mut game, "function workshop:visit");
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    assert_eq!(game.world.get_block(IVec3::new(0, 63, 0)), Block::from_name("light_blue_concrete"));
    drop(game);
    // Repair just one pack in Safe Mode. No other pack should be
    // disabled by implication, even after a second selection edit.
    let mut partial = open(&f, &[], true, vanilla());
    run(&mut partial, r#"datapack enable "file/workshop""#);
    partial.apply_data_pack_reload();
    assert_eq!(partial.data_packs.config().enabled, ["vanilla", "file/workshop"]);
    assert_eq!(partial.data_packs.config_for_save(), &selection);
    run(&mut partial, r#"datapack enable "file/zebra" before "file/workshop""#);
    partial.apply_data_pack_reload();
    assert_eq!(partial.data_packs.config_for_save().enabled, ["vanilla", "file/yellow", "file/zebra", "file/workshop"]);
    run(&mut partial, r#"datapack disable "file/zebra""#);
    partial.apply_data_pack_reload();
    partial.save();
    assert_eq!(partial.save_error, None);
    drop(partial);
    assert_eq!(DataPackConfig::deserialize(&storage.load_level().unwrap().props["datapacks"]), selection);
    // A successful explicit reload also follows the saved order.
    let mut repaired = open(&f, &[], true, vanilla());
    run(&mut repaired, "reload");
    repaired.apply_data_pack_reload();
    assert_eq!(repaired.data_packs.config(), &selection);
    assert_eq!(repaired.data_packs.config_for_save(), &selection);
}

fn capture_scene(f: &Folder, name: &str, installed: Arc<Installed>) -> Game {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let catalogue: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("tools/capture_scenes.json")).unwrap()).unwrap();
    let scene = catalogue["scenes"].as_array().unwrap().iter().find(|s| s["name"] == name).unwrap();
    let pose = scene["pose"].as_array().unwrap().iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
    let mut options = vec!["--creative", "--pose", &pose];
    if let Some(dimension) = scene["dimension"].as_str() {
        options.extend(["--dimension", dimension]);
    }
    options.extend(scene["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap()));
    open(f, &options, false, installed)
}

/// The workshop's crystal stands in the chunk beside the player's, and the
/// pack's commands need it loaded.
fn load_crystal(game: &mut Game) {
    super::reload_tests::load(game, DVec3::new(3., 64., 0.));
}

#[test]
fn the_workshop_capture_reaches_the_switch_with_a_right_click() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("workshop-lit");
    workshop(&f);
    let mut game = capture_scene(&f, "workshop-lit", Arc::new(Installed::none()));
    let start = game.session.player.pos;
    load_crystal(&mut game);
    super::reload_tests::load(&mut game, start);
    game.apply_placements();
    // A combined --turn and --press must click from the actual pose.
    game.turn = Some(180.);
    click_workshop_switch(&mut game);
}

fn stream_until_ready(game: &mut Game) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        game.update_arrival();
        game.stream_viewed_levels();
        if game.views_settled() {
            return;
        }
        assert!(std::time::Instant::now() < deadline, "the viewed levels finish streaming");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn click_workshop_switch(game: &mut Game) {
    use crate::app::ScreenshotState;
    stream_until_ready(game);
    check_crystal(game, false);
    let aim = game.session.player.forward();
    let dt = std::time::Duration::from_millis(100);
    // The scene has finished loading. Simulate several fast redraws
    // before the first tick that can run the click's advancement.
    game.screenshot_settled = Some(std::time::Instant::now() - crate::app::SCREENSHOT_FLUID_WAIT);
    for _ in 0..3 {
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Pressed(game.client_ticks));
        assert!(game.scripted_keys.is_empty());
        assert_eq!(game.session.player.forward(), aim);
        assert_eq!(game.capture_look(aim, dt), aim);
    }
    game.client_ticks += 1;
    game.tick();
    assert!(!game.screenshot_done());
    assert_eq!(game.screenshot_state, ScreenshotState::Settling);
    assert_eq!(game.capture_look(aim, dt), aim);
    stream_until_ready(game);
    assert!(!game.screenshot_done());
    assert_eq!(game.screenshot_state, ScreenshotState::Ready);
    if game.turn.is_some() {
        let mut before = crate::player::Player::new(game.session.player.pos);
        before.pitch = game.session.player.pitch;
        before.yaw = game.session.player.yaw - 18_f32.to_radians();
        assert!(game.capture_look(aim, dt).abs_diff_eq(before.forward(), 0.00001));
        assert_eq!(game.session.player.forward(), aim);
        game.screenshot_state = ScreenshotState::Requested;
        assert_eq!(game.capture_look(aim, dt), aim);
    }
    check_crystal(game, true);
}

#[test]
fn scripted_hands_survive_the_input_tick_and_a_late_edit_delays_capture() {
    use crate::app::ScreenshotState;
    if !crate::app::isolated_pack_test() {
        return;
    }
    let at = IVec3::new(3, 65, 0);
    for press in ["mouse.right+", "mouse.left+", "mouse.left"] {
        let f = Folder::new("capture-hands");
        let args = ["--creative", "--pose", "0.5,64,0.5,0,0", "--press", press];
        let mut game = open(&f, &args, false, Arc::new(Installed::none()));
        stream_until_ready(&mut game);
        game.apply_placements();
        let scope = press == "mouse.right+";
        game.session.inventory.slots[game.body.actions.selected] = scope.then(|| Stack::new(Item::SPYGLASS, 1));
        if !scope {
            assert!(game.world.set_block(at, Block::STONE));
        }
        stream_until_ready(&mut game);
        game.screenshot_settled = Some(std::time::Instant::now() - crate::app::SCREENSHOT_FLUID_WAIT);
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Pressed(game.client_ticks));
        assert!(!game.simulation_paused());
        game.client_ticks += 1;
        game.tick();
        if scope {
            assert_eq!(game.session.scoping_ticks(), 1);
        } else {
            assert_eq!(game.world.get_block(at), Some(Block::AIR), "{press}");
        }
        assert!(!game.screenshot_done());
        assert!(game.simulation_paused());
        stream_until_ready(&mut game);
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Ready);

        // Invalidate after the stream, before the picture is requested.
        game.world.remesh_all();
        assert_eq!(game.world.pending_jobs(), 0);
        assert!(game.world.chunks_awaiting_mesh() > 0);
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Settling);
        stream_until_ready(&mut game);
        game.arrival = Some(Arrival::Command { pos: AT });
        assert!(!game.simulation_paused());
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Settling);
        stream_until_ready(&mut game);
        assert!(!game.screenshot_done());
        assert_eq!(game.screenshot_state, ScreenshotState::Ready);
    }
}

fn check_crystal(g: &Game, lit: bool) {
    use voxelcraft::commands::blocks::state_java_id;
    use voxelcraft::entity::display::Picture;
    use voxelcraft::entity::wither::NETHER_STAR;
    assert_eq!(g.dimension.name(), ROOM);
    let entities = &g.mobs.entities.displays;
    assert_eq!(entities.len(), 3);
    let shard = entities.iter().find_map(|e| e.slot()).flatten().unwrap();
    assert_eq!(shard.item, if lit { NETHER_STAR } else { Item::AMETHYST_SHARD });
    let label = entities.iter().find_map(|e| match &e.display()?.picture {
        Picture::Text(t) => Some(t.text.as_str()),
        _ => None,
    });
    assert_eq!(label, Some(if lit { "Use the star" } else { "Use the crystal" }));
    let pedestal = g.world.get_block(IVec3::new(3, 64, 0)).and_then(state_java_id);
    assert_eq!(pedestal, Some(if lit { "ochre_froglight" } else { "waxed_cut_copper" }));
    assert!(entities.iter().find_map(|e| e.interaction()).unwrap().interaction.is_none());
}

#[test]
fn using_the_workshop_crystal_runs_its_reward_in_the_room_and_rearms_on_reload() {
    use voxelcraft::session::interact::{UseContext, Used};
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("workshop-lens");
    workshop(&f);
    let start = || open(&f, &[], false, Arc::new(Installed::none()));
    let mut game = start();
    super::reload_tests::load(&mut game, AT);
    run(&mut game, "function workshop:visit");
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    run(&mut game, "function workshop:lens");
    let click = |g: &mut Game| {
        g.session.player.yaw = 0.;
        g.session.player.pitch = 0.;
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        let reply = g.session.use_held(0, &mut g.world, &mut g.mobs.entities, &ctx).unwrap().unwrap();
        assert_eq!(reply.used, Used::Interaction { response: true });
        g.session.settle_deeds(&mut g.mobs.entities);
        g.session.tick_progress(&g.world, &g.mobs.entities);
        g.finish_advancements();
    };
    check_crystal(&game, false);
    click(&mut game);
    check_crystal(&game, true);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = start();
    super::reload_tests::load(&mut game, AT);
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    check_crystal(&game, true);
    click(&mut game);
    check_crystal(&game, false);
}

#[test]
fn a_cli_player_can_use_the_workshop_switch_while_the_host_stays_home() {
    use crate::app::server::tests::cli_request;

    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("cli-workshop-lens");
    workshop(&f);
    let mut game = open(&f, &["--allow-commands"], false, Arc::new(Installed::none()));
    game.agents.cheats = true;
    game.gamerules.set("spawn_mobs", "false").unwrap();
    super::reload_tests::load(&mut game, AT);
    let base = IVec3::new(3, 64, 0);
    assert!(game.world.set_block(base, Block::LOG));
    let cli = |g: &mut Game, line: &str| {
        let reply = cli_request(g, line);
        assert_eq!(reply["ok"], true, "{line}: {reply}");
        reply
    };
    assert_eq!(cli(&mut game, "observe")["state"]["dimension"], "overworld");
    cli(&mut game, "function workshop:visit");
    let room = game.level_index(Dimension::from_id(ROOM).unwrap()).unwrap();
    game.with_level(room, |g| super::reload_tests::load(g, AT));
    game.resolve_player_trips();
    assert_eq!(cli(&mut game, "observe")["state"]["dimension"], ROOM);
    cli(&mut game, "function workshop:lens");
    game.with_level(room, |g| check_crystal(g, false));

    // Using the map is ordinary play. Only the setup needs commands.
    game.agents.cheats = false;
    cli(&mut game, "look 0 0");
    cli(&mut game, "place");
    game.tick();
    game.with_level(room, |g| check_crystal(g, true));
    assert_eq!(game.dimension, Dimension::Overworld);
    assert_eq!(game.world.get_block(base), Some(Block::LOG));
    assert!(game.mobs.entities.displays.is_empty());
}

#[test]
fn a_controller_rearms_the_workshop_switch_after_a_restart_with_the_host_at_home() {
    use voxelcraft::rules::GameMode;

    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("pad-workshop-lens");
    workshop(&f);
    let seat = "Player2";
    let base = IVec3::new(3, 64, 0);
    let start = || {
        let mut g = open(&f, &[], false, Arc::new(Installed::none()));
        g.gamerules.set("spawn_mobs", "false").unwrap();
        super::reload_tests::load(&mut g, AT);
        g.virtual_pad("none");
        g
    };
    let arrive = |g: &mut Game| {
        let room = g.level_index(Dimension::from_id(ROOM).unwrap()).unwrap();
        g.with_level(room, |g| {
            super::reload_tests::load(g, AT);
            g.mobs.entities.sync_chunk_entities(&mut g.world);
        });
        g.resolve_player_trips();
        assert!(g.player_trips.is_empty());
    };
    let mut game = start();
    assert!(game.world.set_block(base, Block::LOG));
    let id = game.agents.players[seat].id;
    run(&mut game, "execute in workshop:rooms/blue_floor run tp Player2 0.5 64 0.5");
    arrive(&mut game);
    run(&mut game, "execute as Player2 at @s run function workshop:lens");
    game.with_player_level(seat, |g| {
        let agent = &mut g.agents.players.get_mut(seat).unwrap().agent;
        agent.set_mode(GameMode::Survival);
        agent.session.player.yaw = 0.0;
        agent.session.player.pitch = 0.0;
    })
    .unwrap();

    // Exercise the owning level's input queue and advancement rewards.
    // The second use relies on the restored seat, aim and interaction box.
    let toggle = |g: &mut Game, lit: bool| {
        g.allow_commands = false;
        g.agents.cheats = false;
        g.with_player_level(seat, |g| {
            assert_eq!(g.agents.players[seat].id, id);
            assert_eq!(g.agents.players[seat].agent.session.mode, GameMode::Survival);
            check_crystal(g, lit);
        })
        .unwrap();
        g.press_pad(false, true);
        g.press_pad(false, false);
        g.tick();
        g.with_player_level(seat, |g| check_crystal(g, !lit)).unwrap();
        assert_eq!(g.dimension, Dimension::Overworld);
        assert_eq!(g.world.get_block(base), Some(Block::LOG));
        assert!(g.mobs.entities.displays.is_empty());
    };
    toggle(&mut game, false);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = start();
    arrive(&mut game);
    toggle(&mut game, true);
}

#[test]
fn a_cross_level_clone_keeps_running_and_idle_timers_separate_on_disk() {
    use voxelcraft::world::composter;

    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("workshop-clone-timers");
    workshop(&f);
    let start = || open(&f, &["--creative"], false, Arc::new(Installed::none()));
    let mut game = start();
    super::reload_tests::load(&mut game, AT);
    run(&mut game, "setblock 1 64 1 composter[level=7]");
    run(&mut game, "setblock 2 64 1 composter[level=7] strict");
    for _ in 0..7 {
        game.world.tick_redstone();
    }
    run(&mut game, "function workshop:visit");
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    assert_eq!(game.dimension, Dimension::from_id(ROOM).unwrap());
    // Both cells have identical properties, but only the first has the
    // remaining 13 ticks of work. The workshop has its own clock.
    run(&mut game, "clone from overworld 1 64 1 2 64 1 4 64 4 strict");
    let levels = |g: &Game| [4, 5].map(|x| g.world.get_block(IVec3::new(x, 64, 4)).and_then(composter::level));
    assert_eq!(levels(&game), [Some(7), Some(7)]);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = start();
    assert_eq!(game.dimension, Dimension::from_id(ROOM).unwrap());
    super::reload_tests::load(&mut game, AT);
    for _ in 0..12 {
        game.world.tick_redstone();
    }
    assert_eq!(levels(&game), [Some(7), Some(7)]);
    game.world.tick_redstone();
    assert_eq!(levels(&game), [Some(8), Some(7)]);
    for _ in 0..20 {
        game.world.tick_redstone();
    }
    assert_eq!(levels(&game), [Some(8), Some(7)]);
}

#[test]
fn the_workshop_editors_save_preview_load_and_change_the_joint_by_mouse() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use voxelcraft::world::{frog_blocks::OCHRE, jigsaw_block::Joint, stone_blocks::DIAMOND_BLOCK};
    use winit::event::MouseButton;

    let f = Folder::new("workshop-editors");
    workshop(&f);
    let editor = |scene| {
        let mut game = capture_scene(&f, scene, Arc::new(Installed::none()));
        let at = game.session.player.pos;
        super::reload_tests::load(&mut game, at);
        game.apply_placements();
        game.press_scripted_keys();
        assert!(game.menu.is_open(), "{scene} opens on Use");
        assert!(!game.body.right_held);
        game
    };
    // The screen centres its controls in GUI pixels. Move the pointer
    // in window pixels, releasing in the menu if it stays open.
    let click = |game: &mut Game, x: f32, y: f32| {
        let scale = game.ui_scale();
        let center = (game.ui_size().0 as f32 / scale / 2.).floor();
        game.cursor_px = ((center + x) * scale, y * scale);
        game.menu_cursor_moved();
        game.menu_click(MouseButton::Left, true);
        if game.menu.is_open() {
            game.menu_click(MouseButton::Left, false);
        }
    };
    // Save and Load are the right-hand buttons on the mode row.
    let apply = |game: &mut Game| {
        click(game, 129., 195.);
        assert!(!game.menu.is_open());
    };
    let mut game = editor("workshop-save");
    apply(&mut game);
    assert_eq!(&*game.data_packs.generated_templates(), &["workshop:lantern"]);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = editor("workshop-load");
    let destination = IVec3::new(3, 64, 9);
    let size = |game: &Game| game.world.structure_block(destination).unwrap().size;
    let lamp = IVec3::new(5, 67, 11);
    let protected = IVec3::new(4, 64, 10);
    let cleared = IVec3::new(6, 64, 12);
    assert_eq!(size(&game), IVec3::ZERO);
    apply(&mut game);
    assert_eq!(size(&game), IVec3::new(3, 6, 3));
    assert_eq!(game.world.get_block(lamp), Some(Block::AIR));
    assert_eq!(game.world.get_block(protected), Some(DIAMOND_BLOCK));
    assert_eq!(game.world.get_block(cleared), Some(Block::GOLD_BLOCK));
    game.use_button(true);
    game.use_button(false);
    assert!(game.menu.is_open());
    apply(&mut game);
    assert_eq!(game.world.get_block(lamp), Some(OCHRE));
    assert_eq!(game.world.get_block(protected), Some(DIAMOND_BLOCK));
    assert_eq!(game.world.get_block(cleared), Some(Block::AIR));
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = editor("workshop-connector");
    assert_eq!(game.world.get_block(lamp), Some(OCHRE));
    let cap = IVec3::new(5, 69, 4);
    assert_eq!(game.world.jigsaw_block(cap).unwrap().joint, Joint::Rollable);
    click(&mut game, 104., 170.); // Joint
    assert!(game.menu.is_open());
    assert_eq!(game.world.jigsaw_block(cap).unwrap().joint, Joint::Rollable);
    click(&mut game, -79., 220.); // Done
    assert!(!game.menu.is_open());
    let edited = game.world.jigsaw_block(cap).unwrap();
    assert_eq!(edited.joint, Joint::Aligned);
    assert_eq!(edited.name, "workshop:cap");
    assert_eq!(edited.final_state, "minecraft:waxed_cut_copper");
    let expected = edited.clone();
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    // Reopen without the pack's setup commands or a preset camera.
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    super::reload_tests::load(&mut game, AT);
    assert_eq!(game.world.jigsaw_block(cap), Some(&expected));
    assert_eq!(game.world.get_block(lamp), Some(OCHRE));
}

#[test]
fn a_workshop_structure_survives_restart_and_can_be_placed_in_another_level() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use voxelcraft::commands::blocks::state_java_id;
    use voxelcraft::world::structure_block::Action;
    let f = Folder::new("workshop-structure");
    workshop(&f);
    let start = || open(&f, &["--creative"], false, Arc::new(Installed::none()));
    let mut game = start();
    let save = IVec3::new(3, 64, 2);
    let load = IVec3::new(3, 64, 9);
    let build = "function workshop:lantern";
    super::reload_tests::load(&mut game, AT);
    run(&mut game, build);
    assert!(game.world.structure_block(save).is_none());
    run(&mut game, "function workshop:visit");
    let d = game.dimension;
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    run(&mut game, build);
    let apply = |game: &mut Game, p: IVec3, action| {
        let settings = game.world.structure_block(p).expect("an editor in the sample pack").clone();
        assert_eq!(settings.name, "workshop:lantern");
        game.session.player.pos = p.as_dvec3() + DVec3::new(-1.5, 0., 0.5);
        game.with_command_server(None, |s, who| {
            s.edit_structure(who, PermissionLevel::Gamemasters, d, p, action, settings)
        })
        .unwrap()
        .unwrap()
    };
    assert!(apply(&mut game, save, Action::Save).starts_with("Structure saved"));
    assert_eq!(&*game.data_packs.generated_templates(), &["workshop:lantern"]);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = start();
    assert_eq!(game.dimension, d);
    super::reload_tests::load(&mut game, AT);
    assert_eq!(&*game.data_packs.generated_templates(), &["workshop:lantern"]);
    let at = |g: &Game, x, y, z| g.world.get_block(IVec3::new(x, y, z)).and_then(state_java_id);
    assert!(apply(&mut game, load, Action::Load).ends_with("position prepared"));
    assert_eq!(at(&game, 6, 64, 12), Some("gold_block"));
    assert_eq!(at(&game, 5, 67, 11), Some("air"));
    assert!(apply(&mut game, load, Action::Load).starts_with("Structure loaded"));
    assert_eq!(at(&game, 5, 67, 11), Some("ochre_froglight"));
    assert_eq!(at(&game, 4, 64, 10), Some("diamond_block"));
    assert_eq!(at(&game, 6, 64, 12), Some("air"));

    // Turn the cap into a connector, re-save the source and place it
    // through the pack's pool, replacing the jigsaw with the copper cap.
    run(&mut game, "function workshop:connector");
    assert_eq!(game.world.jigsaw_block(IVec3::new(5, 69, 4)).unwrap().name, "workshop:cap");
    assert!(apply(&mut game, save, Action::Save).starts_with("Structure saved"));
    run(&mut game, "place jigsaw workshop:lanterns workshop:cap 1 12 70 4");
    assert_eq!(at(&game, 12, 69, 4), Some("waxed_cut_copper"));
    assert_eq!(at(&game, 12, 67, 4), Some("ochre_froglight"));
    run(&mut game, "execute in overworld run tp @s 0.5 64 0.5");
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    assert_eq!(game.dimension, Dimension::Overworld);
    run(&mut game, "place template workshop:lantern 4 80 3");
    assert_eq!(at(&game, 5, 83, 4), Some("ochre_froglight"));
    assert_eq!(game.world.jigsaw_block(IVec3::new(5, 85, 4)).unwrap().name, "workshop:cap");
}

#[test]
fn the_map_guide_function_lights_an_unvisited_room_and_leaves_host_markers_alone() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("workshop-path");
    let pack = workshop(&f);
    // Load the guide's function as a pack author would, to cover both
    // function compilation and its live level and selector context.
    let guide = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/map-making.md")).unwrap();
    let example = guide
        .split("```mcfunction")
        .skip(1)
        .filter_map(|s| s.split_once("```"))
        .map(|(body, _)| body.trim())
        .find(|body| body.contains("lantern_site"))
        .expect("lantern site example in the map-making guide");
    fs::write(pack.join("data/workshop/function/path.mcfunction"), example).unwrap();
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    let room = Dimension::from_id(ROOM).unwrap();
    assert!(game.level_index(room).is_none());
    run(&mut game, "summon marker 8.5 120 1.5 {Tags:[lantern_site]}");
    let host = IVec3::new(8, 120, 1);
    assert_eq!(game.world.get_block(host), Some(Block::AIR));
    run(&mut game, "function workshop:path");
    assert_eq!(game.dimension, Dimension::Overworld);
    assert_eq!(game.world.get_block(host), Some(Block::AIR));
    let level = &game.levels[game.level_index(room).unwrap()];
    let light = crate::world::overworld_blocks::SEA_LANTERN;
    assert_eq!(level.world.get_block(IVec3::new(8, 64, 1)), Some(light));
    assert_eq!(level.entities.displays.len(), 1);
    assert!(level.world.forced.is_empty());
}

#[test]
fn summoning_in_a_dormant_room_restores_its_entities_before_testing_an_id() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("summon-room");
    workshop(&f);
    let start = || open(&f, &[], false, Arc::new(Installed::none()));
    let mut game = start();
    let room = Dimension::from_id(ROOM).unwrap();
    assert!(game.level_index(room).is_none());
    let summon = format!("execute in {ROOM} run summon marker 1026.5 65 2.5 {{UUID:[I;1,2,3,4],data:{{saved:1b}}}}");
    run(&mut game, &summon);
    let i = game.level_index(room).unwrap();
    let level = &game.levels[i];
    assert_eq!(game.dimension, Dimension::Overworld);
    assert!(game.mobs.entities.displays.is_empty());
    assert_eq!(level.entities.displays.len(), 1);
    assert!(level.world.is_loaded(IVec3::new(1026, 65, 2)));
    assert!(!level.world.is_loaded(IVec3::new(0, 65, 2)));
    assert!(level.world.forced.is_empty());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = start();
    let reply = game.run_server_command(None, PermissionLevel::Owners, &summon);
    assert!(reply.errors.iter().any(|e| e.contains("duplicate UUIDs")), "{reply:?}");
    run(&mut game, "execute if data entity 00000001-0000-0002-0000-000300000004 data.saved");
    run(&mut game, &format!("execute in {ROOM} positioned -800 80 32 summon armor_stand run tag @s add remote"));
    run(&mut game, &format!("execute in {ROOM} if entity @e[type=armor_stand,tag=remote,distance=0..]"));
    let level = &game.levels[game.level_index(room).unwrap()];
    assert_eq!(level.entities.displays.len(), 1);
    assert_eq!(level.entities.decor.len(), 1);
}

#[test]
fn function_travel_unvisited_level_edits_and_pack_removal() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("workshop-world");
    let pack = workshop(&f);
    let vanilla = || Arc::new(Installed::none());
    let mut game = open(&f, &[], false, vanilla());
    let room = Dimension::from_id(ROOM).unwrap();
    assert_eq!(game.dimension, Dimension::Overworld);
    assert!(game.level_index(room).is_none());
    // The first reference to the room comes from a nested command. Opening
    // it must not generate terrain or change the main level's border.
    run(&mut game, &format!("execute in {ROOM} run worldborder set 1024"));
    let i = game.level_index(room).unwrap();
    assert_eq!(game.levels[i].world.border.size(), 1024.0);
    assert_ne!(game.world.border.size(), 1024.0);
    assert!(!game.levels[i].world.is_loaded(AT.as_ivec3()));
    run(&mut game, &format!("execute in {ROOM} run forceload add 0 0"));
    assert!(game.levels[i].world.forced.contains(&(0, 0)));
    // v1.16 Track 0: and its land is in, with the ground it stands on.
    assert!(game.levels[i].world.is_loaded(AT.as_ivec3()));
    run(&mut game, &format!("execute in {ROOM} if block 0 63 0 light_blue_concrete"));
    assert!(game.world.forced.is_empty());
    run(&mut game, "function workshop:visit");
    assert_eq!(game.dimension, room);
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    assert_eq!(game.session.player.pos, AT);
    assert_eq!(game.world.get_block(IVec3::new(0, 63, 0)), Block::from_name("light_blue_concrete"));
    let marker = IVec3::new(2, 64, 2);
    run(&mut game, "setblock 2 64 2 diamond_block");
    let block = game.world.get_block(marker).unwrap();
    assert_ne!(block, Block::AIR);
    game.session.inventory.slots[0] = Some(Stack::new(Item::DIAMOND, 17));
    let compass = Stack { lodestone: Some(Lodestone { target: Some((marker, room)) }), ..Stack::new(Item::COMPASS, 1) };
    game.session.inventory.slots[1] = Some(compass);
    game.session.last_death = Some((marker, room));
    for level in [Dimension::Overworld, room] {
        game.world.maps.create(MapData::fresh(0, 0, 0, level, true, false), Item::FILLED_MAP);
    }
    // Changing the pack while playing does not replace the level.
    fs::rename(&pack, f.0.join("disabled")).unwrap();
    run(&mut game, "reload");
    assert_eq!(Dimension::from_name(ROOM), Some(room));
    assert_eq!(game.world.get_block(marker), Some(block));
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let dir = f.0.join("world/dimensions/workshop/rooms/blue_floor");
    assert!(dir.join("level.txt").is_file());
    // Only built-in levels can have a legacy chunk store.
    fs::write(dir.join("chunks.bin"), b"unrelated data").unwrap();

    let mut missing = open(&f, &[], false, vanilla());
    assert_eq!(missing.dimension, Dimension::Overworld);
    assert_eq!(missing.session.player.pos, AT);
    assert_eq!(Dimension::from_name(ROOM), None);
    assert_eq!(missing.session.inventory.slots[0], Some(Stack::new(Item::DIAMOND, 17)));
    assert_eq!(missing.world.maps.maps[&0].dimension, Dimension::Overworld);
    assert_eq!(missing.world.maps.maps[&1].dimension.name(), ROOM);
    assert_eq!(missing.session.last_death.unwrap().1.name(), ROOM);
    missing.save();
    assert_eq!(missing.save_error, None);
    drop(missing);

    fs::rename(f.0.join("disabled"), &pack).unwrap();
    let mut restored = open(&f, &[], false, vanilla());
    assert_eq!(Dimension::from_id(ROOM), Some(room));
    assert_eq!(restored.session.inventory.slots[1], Some(compass));
    assert_eq!(restored.session.last_death, Some((marker, room)));
    assert_eq!(restored.world.maps.maps[&1].dimension, room);
    let i = restored.level_index(room).expect("the forced ticket opens it at startup");
    assert!(restored.levels[i].world.forced.contains(&(0, 0)));
    assert_eq!(restored.levels[i].world.border.size(), 1024.0);
    run(&mut restored, "function workshop:visit");
    super::reload_tests::load(&mut restored, AT);
    restored.update_arrival();
    assert_eq!(restored.world.get_block(marker), Some(block));
    restored.save();
    assert_eq!(restored.save_error, None);
    drop(restored);
    assert_eq!(fs::read(dir.join("chunks.bin")).unwrap(), b"unrelated data");
    assert!(!dir.join("chunks.bin_old").exists());

    let reopened = open(&f, &[], false, vanilla());
    assert_eq!(reopened.dimension, room);
    assert_eq!(reopened.session.player.pos, AT);
    drop(reopened);
    let safe = open(&f, &[], true, vanilla());
    assert_eq!(safe.dimension, Dimension::Overworld);
    assert_eq!(safe.session.inventory.slots[0], Some(Stack::new(Item::DIAMOND, 17)));
    assert_eq!(safe.world.maps.maps[&1].dimension.name(), ROOM);
    assert_eq!(Dimension::from_name(ROOM), None);
}

#[test]
fn nested_levels_save_and_reopen_independently() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("nested-rooms");
    let pack = workshop(&f);
    fs::copy(pack.join(STEM), pack.join("data/workshop/dimension/rooms.json")).unwrap();
    let vanilla = || Arc::new(Installed::none());
    let mut game = open(&f, &[], false, vanilla());
    let rooms = [(ROOM, 1008.0), ("workshop:rooms", 2048.0)];
    for (id, size) in rooms {
        run(&mut game, &format!("execute in {id} run worldborder set {size}"));
        run(&mut game, &format!("execute in {id} run forceload add 0 0"));
    }
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let game = open(&f, &[], false, vanilla());
    for (id, size) in rooms {
        let level = &game.levels[game.level_index(Dimension::from_id(id).unwrap()).unwrap()];
        assert_eq!(level.world.border.size(), size, "{id}");
        assert!(level.world.forced.contains(&(0, 0)));
    }
}

#[test]
fn a_controller_and_cli_player_edit_the_same_cell_in_different_pack_levels() {
    use crate::app::server::tests::cli_request;
    use voxelcraft::rules::GameMode;
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("separate-workshops");
    let pack = workshop(&f);
    fs::copy(pack.join(STEM), pack.join("data/workshop/dimension/rooms.json")).unwrap();
    let seat = "Player2";
    let other = "workshop:rooms";
    let feet = DVec3::new(4.5, 64.0, 6.5);
    let target = IVec3::new(4, 64, 4);
    let edited = target + IVec3::Z;
    let start = || {
        let mut game = open(&f, &[], false, Arc::new(Installed::none()));
        game.allow_commands = true;
        game.agents.cheats = true;
        game.virtual_pad("none");
        game
    };
    let mut game = start();
    let host = game.session.player.pos;
    let cli = |game: &mut Game, line: &str| {
        let response = cli_request(game, line);
        assert_eq!(response["ok"], true, "{line}: {response}");
        response
    };
    cli(&mut game, "observe");
    let pad_id = game.agents.players[seat].id;
    let cli_id = game.agents.players["Agent"].id;
    run(&mut game, &format!("execute in {ROOM} run tp {seat} 4.5 64 6.5"));
    cli(&mut game, &format!("execute in {other} run tp @s 4.5 64 6.5"));
    let load = |game: &mut Game| {
        for id in [ROOM, other] {
            let i = game.level_index(Dimension::from_id(id).unwrap()).unwrap();
            game.with_level(i, |g| super::reload_tests::load(g, feet));
        }
        game.resolve_player_trips();
        assert!(game.player_trips.is_empty());
    };
    load(&mut game);
    game.with_player_level(seat, |g| {
        assert_eq!(g.dimension.id(), ROOM);
        assert!(g.world.set_block(target, Block::STONE));
        let a = &mut g.agents.players.get_mut(seat).unwrap().agent;
        a.set_mode(GameMode::Survival);
        a.session.inventory.slots[0] = Some(Stack::new(Block::DIRT, 3));
        let p = &mut a.session.player;
        assert_eq!(p.pos, feet);
        let aim = (target.as_dvec3() + DVec3::splat(0.5) - p.eye()).normalize();
        (p.yaw, p.pitch) = (aim.z.atan2(aim.x) as f32, aim.y.asin() as f32);
    })
    .unwrap();
    game.press_pad(false, true);
    game.press_pad(false, false);
    game.drive_pads(0.05);
    game.with_player_level(seat, |g| g.drive_pads(0.05)).unwrap();
    assert_eq!(cli(&mut game, "observe")["state"]["dimension"], other);
    cli(&mut game, "setblock 4 64 5 cobblestone");
    let check = |game: &Game| {
        assert_eq!(game.dimension, Dimension::Overworld);
        for (id, name, expected, block) in
            [(ROOM, seat, pad_id, Block::DIRT), (other, "Agent", cli_id, Block::COBBLESTONE)]
        {
            let i = game.level_index(Dimension::from_id(id).unwrap()).unwrap();
            let l = &game.levels[i];
            assert_eq!(l.players[name].id, expected);
            assert_eq!(l.world.get_block(edited), Some(block), "{name} in {id}");
        }
    };
    check(&game);
    assert_eq!(game.session.player.pos, host);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = start();
    assert_eq!(cli(&mut game, "observe")["state"]["dimension"], other);
    load(&mut game);
    check(&game);
}

#[test]
fn the_observatory_uses_its_named_type_and_builds_only_in_empty_space() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("observatory");
    let installed = Arc::new(Installed::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods")));
    let mut game = open(&f, &["--pose", "1.5,64,8.5,0,0"], false, installed.clone());
    let at = DVec3::new(1.5, 64.0, 8.5);
    let block_id = |w: &World, p| w.get_block(p).and_then(voxelcraft::commands::blocks::state_java_id);
    let rim = IVec3::new(12, 73, 8);
    let lamp = IVec3::new(7, 66, 5);
    super::reload_tests::load(&mut game, at);
    run(&mut game, "function high_meadow:build");
    assert_eq!(game.world.get_block(rim), Some(Block::AIR));
    run(&mut game, "function high_meadow:visit");
    let d = game.dimension;
    assert_eq!(d.name(), "high_meadow:observatory");
    assert!(d.has_fixed_time());
    assert_eq!(d.visual_moon_phase(17), 7);
    assert!(d.bed_rule(false).can_set_spawn(false));
    assert!(!d.bed_rule(false).can_sleep(true));
    assert_eq!(d.bed_rule(false).error_message.as_deref(), Some("The moon stays still here."));
    super::reload_tests::load(&mut game, at);
    game.update_arrival();
    assert_eq!(game.session.player.pos, at);
    assert!((game.session.player.pitch.to_degrees() - 19.43).abs() < 0.001);
    run(&mut game, "setblock 12 73 7 diamond_block");
    run(&mut game, "function high_meadow:build");
    assert_eq!(block_id(&game.world, rim - IVec3::Z), Some("diamond_block"));
    assert_eq!(block_id(&game.world, rim), Some("waxed_cut_copper"));
    assert_eq!(block_id(&game.world, lamp), Some("ochre_froglight"));
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = open(&f, &[], false, installed);
    assert_eq!(game.dimension, d);
    super::reload_tests::load(&mut game, at);
    assert_eq!(block_id(&game.world, rim), Some("waxed_cut_copper"));
    assert_eq!(block_id(&game.world, lamp), Some("ochre_froglight"));
}

#[test]
fn the_split_moonrise_scene_points_only_the_second_player_at_the_ring() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("split-moonrise");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let installed = Arc::new(Installed::load(&root.join("examples/mods")));
    let mut game = capture_scene(&f, "split-moonrise", installed);
    assert_eq!(game.split.capture_dimension.unwrap().id(), "high_meadow:observatory");
    let start = game.session.player.pos;
    super::reload_tests::load(&mut game, start);
    game.apply_placements();
    arrive_at_observatory(&mut game);
    check_observatory_guest(&mut game);
    assert_eq!(game.dimension, Dimension::Overworld);
    assert_eq!(game.session.player.pos, start);
}

fn arrive_at_observatory(game: &mut Game) {
    let pad = Dimension::from_id("high_meadow:observatory").unwrap();
    let index = game.level_index(pad).unwrap();
    game.with_level(index, |g| super::reload_tests::load(g, DVec3::new(1.5, 64., 8.5)));
    game.resolve_player_trips();
    assert!(game.player_trips.is_empty());
}

fn check_observatory_guest(game: &mut Game) -> voxelcraft::entity::PlayerId {
    let pad = Dimension::from_id("high_meadow:observatory").unwrap();
    game.with_player_level("Player2", |g| {
        assert_eq!(g.dimension, pad);
        let player = &g.agents.players["Player2"].agent.session.player;
        assert_eq!(player.pos, DVec3::new(1.5, 64., 8.5));
        assert!((player.pitch.to_degrees() - 19.43).abs() < 0.001);
        let rim = g.world.get_block(IVec3::new(12, 73, 8)).unwrap();
        assert_eq!(voxelcraft::commands::blocks::state_java_id(rim), Some("waxed_cut_copper"));
        assert_eq!(g.world.get_block(IVec3::new(3, 64, 0)), Some(Block::AIR));
        g.agents.players["Player2"].id
    })
    .unwrap()
}

#[test]
fn a_controller_joins_the_workshop_visits_the_observatory_and_brings_a_gift_back() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("workshop-round-trip");
    workshop(&f);
    let installed = Arc::new(Installed::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods")));
    let mut game = open(&f, &["--allow-commands"], false, installed.clone());
    super::reload_tests::load(&mut game, AT);
    game.execute_line("/function workshop:visit");
    super::reload_tests::load(&mut game, AT);
    game.update_arrival();
    game.execute_line("/function workshop:lens");
    let (first, second) = ([1; 16], [2; 16]);
    assert_eq!(game.seat_pad(None, first).unwrap(), "Player2");
    let id = game.agents.players["Player2"].id;

    // Follow the two players' instructions without preloading a pad
    // dimension or building the ring with a capture command.
    game.execute_line("/execute as Player2 run function high_meadow:visit");
    arrive_at_observatory(&mut game);
    game.execute_line("/execute as Player2 at @s run function high_meadow:build");
    assert_eq!(check_observatory_guest(&mut game), id);
    assert_eq!(game.world.get_block(IVec3::new(12, 73, 8)), Some(Block::AIR));
    assert_eq!(game.session.player.pos, AT);
    check_crystal(&game, false);

    game.execute_line("/give Player2 diamond 3");
    assert_eq!(game.seat_pad(None, second).unwrap(), "Player3");
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    // The second controller returns first. Taking the first free slot
    // would put its player in the observatory with the other inventory.
    let mut game = open(&f, &[], false, installed);
    super::reload_tests::load(&mut game, AT);
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    assert_eq!(game.seat_pad(None, second).unwrap(), "Player3");
    assert!(game.agents.players["Player3"].agent.session.inventory.find(Item::DIAMOND).is_none());
    assert_eq!(game.seat_pad(None, first).unwrap(), "Player2");
    arrive_at_observatory(&mut game);
    assert_eq!(check_observatory_guest(&mut game), id);
    game.execute_line("/execute as Player2 run function workshop:visit");
    game.resolve_player_trips();
    assert!(game.player_trips.is_empty());
    let guest = &game.agents.players["Player2"];
    assert_eq!(guest.id, id);
    let session = &guest.agent.session;
    assert_eq!(session.player.pos, AT);
    let slot = session.inventory.find(Item::DIAMOND).unwrap();
    assert_eq!(session.inventory.slots[slot], Some(Stack::new(Item::DIAMOND, 3)));
    assert!(game.session.inventory.find(Item::DIAMOND).is_none());
    check_crystal(&game, false);
}

#[test]
fn a_pack_switch_and_a_mod_observatory_share_one_window_and_reopen_apart() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("split-workshop");
    workshop(&f);
    let installed = Arc::new(Installed::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods")));
    let mut game = capture_scene(&f, "split-workshop", installed.clone());
    assert_eq!(game.split.capture_dimension.unwrap().id(), "high_meadow:observatory");
    let start = game.session.player.pos;
    load_crystal(&mut game);
    super::reload_tests::load(&mut game, start);
    game.apply_placements();
    arrive_at_observatory(&mut game);
    let id = check_observatory_guest(&mut game);
    click_workshop_switch(&mut game);
    assert_eq!(check_observatory_guest(&mut game), id);
    let player = &game.session.player;
    let pose = (player.pos, player.yaw, player.pitch);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    // No scripted camera, dimension, command, or click on the second launch.
    let mut game = open(&f, &[], false, installed);
    let player = &game.session.player;
    assert_eq!(player.pos, pose.0);
    assert!((player.yaw - pose.1).abs() < 0.0001 && (player.pitch - pose.2).abs() < 0.0001);
    assert!(game.allow_commands);
    super::reload_tests::load(&mut game, pose.0);
    game.virtual_pad("none");
    arrive_at_observatory(&mut game);
    assert_eq!(game.split.follow, ["Player2"]);
    stream_until_ready(&mut game);
    // The crystal's chunk isn't the player's, so it may be the last to load.
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    assert_eq!(game.viewports().len(), 2);
    assert_eq!(check_observatory_guest(&mut game), id);
    let rim = IVec3::new(12, 73, 8);
    assert_eq!(game.world.get_block(rim), Some(Block::AIR));
    check_crystal(&game, true);

    // The host can repair the ring with the documented command after
    // the guest arrives, without leaving the workshop.
    game.with_player_level("Player2", |g| assert!(g.world.set_block(rim, Block::AIR))).unwrap();
    game.execute_line("/execute as Player2 at @s run function high_meadow:build");
    assert_eq!(check_observatory_guest(&mut game), id);
    assert_eq!(game.world.get_block(rim), Some(Block::AIR));
    check_crystal(&game, true);
}

#[test]
fn the_launch_argument_uses_only_the_selected_world_and_mods() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("dimension-argument");
    let installed = Arc::new(Installed::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods")));
    assert!(installed.refused().is_empty(), "{:?}", installed.refused());
    let pad = "high_meadow:observatory";
    let game = open(
        &f,
        &["--dimension", MEADOW, "--pose", "1,110,2,0,0", "--pad-player", "play", "--pad-dimension", pad],
        false,
        installed,
    );
    assert_eq!(game.dimension.id(), MEADOW);
    assert_eq!(game.split.capture_dimension.unwrap().id(), pad);
    assert!(!game.world.generator.is_flat());
    assert_eq!(game.session.player.pos, DVec3::new(1.0, 110.0, 2.0));
    drop(game);
    let old = f.0.join("world/dimensions/old/deep/level.txt");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::write(&old, "old").unwrap();
    let mut wrong = app(&f, &["--new", "--dimension", MEADOW]);
    let failure = wrong.prepare_world("world", None, false, false, &Installed::none()).err().unwrap();
    assert!(failure.message().contains(MEADOW));
    assert!(wrong.args.dimension.is_none() && !wrong.args.new_world);
    assert!(old.is_file(), "validation precedes destructive replacement");
    let mut wrong = app(&f, &["--new", "--pad-dimension", pad, "--pad-player", "play"]);
    let failure = wrong.prepare_world("world", None, false, false, &Installed::none()).err().unwrap();
    assert!(failure.message().contains("--pad-dimension") && failure.message().contains(pad));
    assert!(old.is_file(), "the capture seat must use the selected registry before replacing a world");
    let pack = workshop(&f);
    let mut replace = app(&f, &["--new", "--dimension", ROOM]);
    drop(replace.prepare_world("world", None, false, true, &Installed::none()).unwrap());
    assert!(old.is_file(), "scripted runs leave old data alone");
    let game = open(&f, &["--new", "--dimension", ROOM], false, Arc::new(Installed::none()));
    assert_eq!(game.dimension.name(), ROOM);
    assert!(matches!(game.arrival, Some(Arrival::Command { .. })));
    assert!(!old.exists());
    assert!(pack.join(STEM).is_file());
    assert!(Dimension::from_id(MEADOW).is_none());
    for bad in ["bad", "demo:../test", "demo:x//y"] {
        assert!(crate::parse_args_from(["--dimension", bad].map(String::from)).is_err());
    }
}

#[test]
fn command_conditions_prepare_the_source_and_a_travellers_destination() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("command-sources");
    workshop(&f);
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    let room = Dimension::from_id(ROOM).unwrap();
    game.with_command_server(None, |server, _| {
        let mut source = server.mod_source(None, AT.as_ivec3());
        source.dimension = room;
        assert!(server.level_of(room).is_none());
        let ran = server.run_for_mod(&source, "execute unless loaded 0 64 0", 10_000_000);
        assert!(ran.errors.is_empty(), "{:?}", ran.errors);
        assert!(server.level_of(room).is_some(), "the mod starts in the unopened room");
    })
    .unwrap();
    let i = game.level_index(room).unwrap();
    assert!(!game.levels[i].world.is_loaded(AT.as_ivec3()));
    // A player between levels is already in the server's player list.
    // The terminal test has no nested command to do the opening for it.
    game.with_command_server(None, |server, runner| {
        server.player_levels[runner] = (Dimension::Nether, false);
        assert!(server.level_of(Dimension::Nether).is_none());
        server.players[runner].name = "Traveller".into();
        let reply =
            server.run_as_server(PermissionLevel::Owners, IVec3::ZERO, "execute at Traveller unless loaded 0 64 0");
        assert!(reply.errors.is_empty(), "{:?}", reply.errors);
        assert!(server.level_of(Dimension::Nether).is_some());
    })
    .unwrap();
    assert!(game.level_index(Dimension::Nether).is_some());
    assert_eq!(game.dimension, Dimension::Overworld);
}

#[test]
fn an_unwritable_background_level_reports_a_failed_save() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("unwritable-room");
    workshop(&f);
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    let room = Dimension::from_id(ROOM).unwrap();
    let path = storage_for(&game.storage, room).dir().join(crate::world::region::REGION_DIR);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"unrelated file").unwrap();
    run(&mut game, &format!("execute in {ROOM} run worldborder set 1024"));
    assert!(!game.levels[game.level_index(room).unwrap()].world.writes_records());
    game.save();
    assert!(game.save_error.as_deref().is_some_and(|e| e.contains(ROOM)), "{:?}", game.save_error);
    assert_eq!(fs::read(&path).unwrap(), b"unrelated file");
    assert!(!path.parent().unwrap().join("level.txt").exists());
}

#[test]
fn a_dedicated_cli_player_first_joins_at_the_saved_workshop_spawn() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::app::server::tests::{cli_request, start_test_server_with, test_config};
    use voxelcraft::agent::command::from_java_rotation;
    let f = Folder::new("cli-shared-spawn");
    workshop(&f);
    let start = || {
        let mut config = test_config(&f.0);
        config.level_type = "flat".into();
        config.game_mode = voxelcraft::rules::GameMode::Spectator;
        start_test_server_with(config)
    };
    let mut game = start();
    game.run_console_command(&format!("execute in {ROOM} run setworldspawn 4 64 6 120 10"));
    assert_eq!(game.world_spawn_dimension.name(), ROOM);
    game.run_console_command("op Agent");
    assert!(game.stop_server());
    drop(game);

    let mut game = start();
    game.agents.cheats = false;
    assert_eq!(game.dimension, Dimension::Overworld);
    let reply = cli_request(&mut game, "observe");
    assert_eq!(reply["state"]["dimension"], ROOM, "{reply}");
    let room = game.level_index(Dimension::from_id(ROOM).unwrap()).unwrap();
    let p = &game.levels[room].players["Agent"].agent.session.player;
    assert_eq!(p.pos, glam::DVec3::new(4.5, 64., 6.5));
    assert_eq!((p.yaw, p.pitch), from_java_rotation(120., 10.));
    assert!(!game.agents.players.contains_key("Agent"));
    // The disabled listener keeps this operator inside the protected
    // square. Its Y is irrelevant, but the saved dimension is not.
    let spawn = IVec3::new(4, 64, 6);
    assert_eq!(game.spawn_protection_for("Agent"), None);
    let session = &game.levels[room].players["Agent"].agent.session;
    assert_eq!(session.protected_spawn, Some((spawn, 16)));
    assert!(session.spawn_protects(spawn + IVec3::new(-16, 60, 16)));
    assert!(!session.spawn_protects(spawn + IVec3::new(0, 0, 17)));
    game.run_console_command("execute in overworld run setworldspawn 4 64 6");
    assert_eq!(game.spawn_protection_for("Agent"), Some((spawn, 16)));
    assert_eq!(cli_request(&mut game, "observe")["state"]["dimension"], ROOM);
    assert_eq!(game.levels[room].players["Agent"].agent.session.protected_spawn, None);
    assert!(game.stop_server());
}

#[test]
fn a_servers_load_function_can_prepare_an_unvisited_room() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::app::server::tests::{start_test_server_with, test_config};
    let f = Folder::new("workshop-server");
    let pack = workshop(&f);
    let tag = pack.join("data/minecraft/tags/function/load.json");
    fs::create_dir_all(tag.parent().unwrap()).unwrap();
    fs::write(tag, r#"{"values":["workshop:prepare"]}"#).unwrap();
    fs::write(
        pack.join("data/workshop/function/prepare.mcfunction"),
        format!("execute in {ROOM} run forceload add 16 -48\nexecute in {ROOM} run worldborder set 2048\n"),
    )
    .unwrap();
    let server = || {
        let mut config = test_config(&f.0);
        config.level_type = "flat".into();
        start_test_server_with(config)
    };
    let mut game = server();
    let room = Dimension::from_id(ROOM).unwrap();
    game.tick_functions();
    let level = &game.levels[game.level_index(room).unwrap()];
    assert_eq!(level.world.border.size(), 2048.0);
    assert!(level.world.forced.contains(&(1, -3)));
    assert!(game.world.forced.is_empty());
    assert!(game.stop_server());
    drop(game);
    assert!(Dimension::from_name(ROOM).is_none());
    let mut reopened = server();
    let level = &reopened.levels[reopened.level_index(room).unwrap()];
    assert!(level.world.forced.contains(&(1, -3)));
    assert_eq!(level.world.border.size(), 2048.0);
    assert!(reopened.stop_server());
}

fn end_room(f: &Folder, fight: bool) {
    let rules = serde_json::json!({
        "has_skylight":true, "has_ceiling":false, "has_ender_dragon_fight":fight,
        "min_y":0, "height":256, "logical_height":256, "coordinate_scale":4.0,
        "infiniburn":"#minecraft:infiniburn_end", "ambient_light":0,
        "monster_spawn_block_light_limit":0, "monster_spawn_light_level":7
    });
    fs::write(
        workshop(f).join(STEM),
        serde_json::json!({"type":rules, "generator":{
            "type":"minecraft:noise","settings":"minecraft:end","biome_source":{"type":"minecraft:the_end"}
        }})
        .to_string(),
    )
    .unwrap();
}

#[test]
fn losing_the_departure_region_store_keeps_another_players_running_view() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::particles::{Particle, Texture};
    let f = Folder::new("legacy-portal-view");
    let mut game = open(&f, &["--dimension", "nether"], false, Arc::new(Installed::none()));
    game.virtual_pad("play");
    game.place_capture_pad(Dimension::End);
    let end = game.level_index(Dimension::End).unwrap();
    game.stream_viewed_levels();
    game.with_level(end, |g| {
        assert!(!g.world.is_background());
        g.world.take_mesh_reset();
        g.particles.pool.spawn(Particle::new(AT, Texture::Sprite(3)));
    });
    game.world = game.world.level_source().open(Dimension::Nether, Default::default(), 2);
    let dir = storage_for(&game.storage, Dimension::Nether).dir().join(crate::world::region::REGION_DIR);
    if dir.is_dir() {
        fs::remove_dir_all(dir).unwrap();
    }
    assert!(!game.keeps_levels());
    assert!(game.switch_dimension(Dimension::End, Arrival::Command { pos: AT }));
    assert!(game.level_index(Dimension::Nether).is_none());
    assert!(!game.world.take_mesh_reset());
    assert!(game.particles.pool.iter().any(|p| p.texture == Texture::Sprite(3)));
}

#[test]
fn a_legacy_departure_keeps_the_new_border_for_the_return_portal() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("legacy-portal-border");
    let nether = Dimension::Nether;
    let mut game = open(&f, &["--dimension", "nether"], false, Arc::new(Installed::none()));
    // A legacy world whose region directory couldn't be created still
    // saves chunks.bin. Returning must use its latest border.
    game.world = game.world.level_source().open(nether, Default::default(), 2);
    let region = storage_for(&game.storage, nether).dir().join(crate::world::region::REGION_DIR);
    if region.is_dir() {
        fs::remove_dir_all(&region).unwrap();
    }
    assert!(!game.keeps_levels());
    game.world.border.set_size(100.0);
    assert!(game.switch_dimension(Dimension::Overworld, Arrival::Command { pos: AT }));
    assert!(game.level_index(nether).is_none());
    let target = game.portal_target(nether, DVec3::new(8192.0, 64.0, -8192.0));
    assert_eq!(target, IVec3::new(49, 64, -50));
}

#[test]
fn portals_scale_between_types_and_dragon_fights_follow_the_type() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("custom-type-flags");
    let prepare = |fight| {
        end_room(&f, fight);
        open(&f, &["--dimension", ROOM, "--pose", "800,67,-401,0,0"], false, Arc::new(Installed::none()))
    };
    let mut game = prepare(false);
    assert!(game.world.generator.end().is_some());
    assert!(game.mobs.entities.fight.is_none());
    let pos = game.session.player.pos;
    let expected = IVec3::new(400, 67, -201);
    assert_eq!(game.portal_trip(Dimension::Nether).target, expected);
    let trip = game.nether_trip(Dimension::Nether, pos.as_ivec3(), pos, DVec3::ZERO, (0.6, 1.8));
    assert_eq!(trip.target, expected);
    run(&mut game, "execute in the_nether run worldborder set 200");
    let clamped = IVec3::new(99, 67, -100);
    assert_eq!(game.portal_trip(Dimension::Nether).target, clamped);
    assert_eq!(game.nether_trip(Dimension::Nether, pos.as_ivec3(), pos, DVec3::ZERO, (0.6, 1.8)).target, clamped);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let game = prepare(true);
    assert!(game.mobs.entities.fight.is_some());
    assert!(game.level_index(Dimension::Nether).is_none());
    assert_eq!(game.portal_trip(Dimension::Nether).target, clamped);
}

mod gateways;
mod vehicles;
