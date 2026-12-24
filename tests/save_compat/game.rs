//! Compiled in the binary's save module. Drive the same startup, profile,
//! level and save code as play, including the dedicated server's first save.

#[path = "releases.rs"]
mod releases;

use super::*;
use glam::IVec2;
use releases::{ANCHOR, FAR, NEAR, Release};
use std::path::Path;
use voxelcraft::crafting::book::{BookType, RecipeId};
use voxelcraft::enchant::Enchantment;
use voxelcraft::scoreboard::DisplaySlot;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::stats::{Custom, Type};
use voxelcraft::text::{GOLD, Text};
use voxelcraft::world::chunk::chunk_of;
use voxelcraft::world::storage::VERSION_KEY;
use voxelcraft::world::utilities::respawn_anchor;

fn open(dir: &Path, release: Release) -> Game {
    if release.server {
        let args = crate::parse_args_from(["--server".into(), dir.display().to_string()]).unwrap();
        let config = server::Config::load(dir.to_owned()).unwrap();
        assert_eq!(config.address, ([127, 0, 0, 1], 0).into());
        assert_eq!((config.max_players, config.view_distance), (40, 2));
        return server::open(&args, config).expect("dedicated world reopens");
    }
    // The capture flag skips grabbing a window. There is no frame loop,
    // and the desktop settings path keeps region storage writable.
    let args = crate::parse_args_from(["--screenshot".into(), "unused.png".into(), "--profile".into(), "Host".into()])
        .unwrap();
    let storage = Storage::new(dir.join("world"));
    let level = crate::app::read_level(&storage, false).unwrap();
    let data = crate::app::startup::WorldData::open(&storage, level, None, &Default::default()).unwrap();
    Game::start(shell(dir), &args, dir, "world", None, data)
}

fn shell(dir: &Path) -> Shell {
    let path = dir.join("options.txt");
    let mut settings = settings::Settings::load(&path);
    let packs = resource_packs::Packs::load(None, &[], &mut settings, &[]);
    Shell {
        renderer: Gpu::none(),
        audio: crate::audio::Audio::silent(),
        settings,
        settings_path: Some(path),
        session_options: Default::default(),
        updates: crate::update::Updater::new(dir, crate::update::Source::GitHub, false),
        packs,
        gilrs: None,
        loading: None,
        mods: Default::default(),
    }
}

#[test]
fn failed_new_attempt_preserves_the_next_selected_world_and_drops_its_packs_on_exit() {
    use std::fs;
    use voxelcraft::datapack::{active, repository::new_pack_mcmeta};
    if !crate::app::isolated_pack_test() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("vc-open-after-error-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let release = releases::RELEASES.iter().find(|r| r.tag == "1.10").unwrap();
    releases::copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves/1.10"), &dir);
    let pack = |name: &str, json: &str| {
        let root = dir.join(name).join("datapacks/open-test");
        fs::create_dir_all(root.join("data/demo/advancement")).unwrap();
        fs::write(root.join("pack.mcmeta"), new_pack_mcmeta("world open test")).unwrap();
        fs::write(root.join("data/demo/advancement/test.json"), json).unwrap();
    };
    pack("broken", "{");
    pack("world", r#"{"criteria":{"used":{"trigger":"minecraft:impossible"}}}"#);
    let world = dir.join("world");
    // The fixture already contains real Overworld and Nether records.
    // Give the End a level file too so a stale --new would delete it.
    let end = world.join("end");
    fs::create_dir_all(&end).unwrap();
    fs::copy(world.join("nether/level.txt"), end.join("level.txt")).unwrap();
    let paths = ["level.txt", "nether/level.txt", "end/level.txt"];
    let before = paths.map(|p| fs::read(world.join(p)).unwrap());
    let args =
        crate::parse_args_from(["--world", "broken", "--new", "--seed", "33", "--profile", "Host"].map(str::to_owned))
            .unwrap();
    let mut app = crate::app::App::new(args, dir.clone());
    assert!(app.args.new_world);
    assert!(matches!(
        app.prepare_world("broken", None, false, false, &Default::default()),
        Err(crate::app::startup::OpenFailure::Packs { can_recover: false, .. })
    ));
    assert!(!app.args.new_world && app.args.seed.is_none());
    assert!(Storage::new(dir.join("broken")).lock().is_ok());
    let (data, lock) = app.prepare_world("world", None, false, false, &Default::default()).unwrap();
    // Skip capturing the cursor on a headless renderer.
    app.args.screenshot = Some("unused.png".into());
    let mut game = Game::start(shell(&dir), &app.args, &dir, "world", None, data);
    game.session_lock = lock;
    check_game(&mut game, *release, false);
    assert_eq!(paths.map(|p| fs::read(world.join(p)).unwrap()), before);
    let old = std::sync::Arc::downgrade(&active::active().unwrap());
    let _shell = game.into_shell();
    assert!(active::active().is_none());
    assert!(old.upgrade().is_none(), "leaving the world released the last pack reader");
    assert!(Storage::new(world).lock().is_ok());
    fs::remove_dir_all(dir).unwrap();
}

fn check_progress(player: &PlayerSession, scores: bool, gained: u32) {
    let xp = player.vitals.xp;
    assert_eq!((xp.level, xp.points, xp.total, xp.seed), (11, gained, 187 + gained, -7621));
    assert_eq!(player.stats.get(Custom::RaidWin), 2);
    let recipe = RecipeId::from_name("diamond_pickaxe").unwrap();
    assert!(player.recipe_book.knows(recipe) && player.recipe_book.highlighted(recipe));
    assert!(player.recipe_book.settings(BookType::Crafting).filtering);
    assert_eq!(player.ender.slots[12], Some(Stack::new(Item::ENDER_PEARL, 4)));
    let pick = player.inventory.slots[2].unwrap();
    assert_eq!(pick.item, Item::from_name("diamond_pickaxe").unwrap());
    assert_eq!(pick.name.as_str(), Some("Surveyor's pick"));
    assert_eq!(
        (pick.count, pick.damage, pick.repair_cost, pick.enchants.level(Enchantment::Efficiency)),
        (1, 73, 3, 4)
    );
    if scores {
        assert_eq!(player.stats.counted(Type::Mined, Type::Mined.find("diamond_ore").unwrap()), 19);
        let root = voxelcraft::advancement::by_key("story/root").unwrap();
        assert!(player.advancements.has(root, "crafting_table") && player.advancements.is_done(root));
        assert_eq!(player.waypoint_icon.color, Some(0x2468ac));
        let gems = player.inventory.slots[8].unwrap();
        assert_eq!((gems.item, gems.count), (Item::DIAMOND, 6));
        assert_eq!(gems.name.text(), Some(Text::plain("Prospector").in_color(GOLD)));
    }
}

fn check_game(game: &mut Game, release: Release, edited: bool) {
    assert!(game.world.writes_records());
    assert_eq!((game.world.generator.seed, game.day_count), (20261221, 37));
    assert_eq!(game.default_mode, GameMode::Adventure);
    assert_eq!(game.has_host(), !release.server);
    if release.server {
        assert_eq!(game.difficulty, Difficulty::Hard);
        let server = game.server.as_mut().unwrap();
        assert!(server.config.white_list && server.lists.whitelisted("Zoe"));
        assert_eq!(server.lists.op_level("Guest00"), Some(2));
        assert_eq!(server.lists.op_level("Zoe"), None);
        assert!(server.lists.can_login("Zoe", None, 0, &server.config).is_ok());
        assert!(server.lists.can_login("Guest01", None, 0, &server.config).is_err());
    } else {
        assert!(game.allow_commands);
        assert_eq!(game.session.mode, GameMode::Survival);
        let player = &game.session.player;
        assert_eq!(player.pos, DVec3::new(8.5, 70.0, 8.5));
        assert!((player.yaw - 45f32.to_radians()).abs() < 1e-5 && (player.pitch - 10f32.to_radians()).abs() < 1e-5);
        check_progress(&game.session, release.scores, 0);
    }
    if release.scores {
        assert_eq!(game.scoreboard.display(DisplaySlot::Sidebar).unwrap().name, "ore");
        assert_eq!(game.scoreboard.score("Zoe", "ore").unwrap().value, if edited { 20 } else { 19 });
        assert_eq!(game.scoreboard.team_of("Zoe").unwrap().name, "Miners");
        assert_eq!(game.command_storage.get("survey:camp").get("depth"), Some(&voxelcraft::nbt::Tag::Int(-28)));
    }
    // Resume Zoe so the next save writes a decoded profile. The other
    // visitors exercise the offline path and must keep every reserved ID.
    let count = if release.server { 33 } else { 1 };
    assert_eq!(game.agents.offline.len(), count);
    for i in 0..count - 1 {
        assert_eq!(game.agents.offline[&format!("Guest{i:02}")]["id"], i + 1);
    }
    game.resume_profile("Zoe").unwrap();
    let zoe = &game.agents.players["Zoe"];
    assert_eq!((zoe.id.0 as usize, zoe.agent.selected), (count, 2));
    assert_eq!(zoe.agent.session.player.pos, DVec3::new(3.5, 70.0, 5.5));
    assert_eq!(zoe.agent.session.inventory.slots[0], Some(Stack::new(Item::BREAD, 11)));
    assert_eq!(zoe.dimension, release.nether.then_some(Dimension::Nether));
    assert_eq!(zoe.seen_credits, release.nether);
    assert_eq!(zoe.agent.session.spawn_anchor, release.server.then_some(ANCHOR));
    check_progress(&zoe.agent.session, release.scores, if edited { 3 } else { 0 });
    if release.nether {
        assert_eq!(game.place_returning_guest("Zoe"), Dimension::Nether);
        let i = game.open_level(Dimension::Nether);
        assert!(game.levels[i].players.contains_key("Zoe"));
        let nether = &mut game.levels[i].world;
        assert!(nether.writes_records());
        nether.load_test_column(IVec2::ZERO, 60);
        assert_eq!(nether.get_block(ANCHOR), Some(respawn_anchor(if edited { 2 } else { 3 })));
    }
    releases::check_overworld(release, &mut game.world, &mut game.mobs.entities, if edited { 12 } else { 13 });
    if release.server {
        // 1.11 wrote 1.0 and its previous step 0.5. From 1.12 the writer
        // stores 0.5 for both. Both resume at 0.5, even after a resave.
        let pushed = IVec3::new(17, 70, 14);
        let moving = game.world.moving_piston(pushed).unwrap();
        assert_eq!((moving.moved, moving.progress, moving.progress_o), (Block::GOLD_BLOCK, 0.5, 0.5));
        if edited {
            game.world.tick_redstone();
            assert_eq!(game.world.moving_piston(pushed).unwrap().progress, 1.0);
            game.world.tick_redstone();
            assert_eq!(game.world.get_block(pushed), Some(Block::GOLD_BLOCK));
        }
    }
    if edited {
        assert_eq!(game.world.get_block(FAR + IVec3::Z), Some(Block::OBSIDIAN));
    }
}

fn edit(game: &mut Game, release: Release) {
    // Change the resumed guest independently of the host. Passing through
    // the original serialized profile would lose these points.
    let players = if release.nether {
        let i = game.open_level(Dimension::Nether);
        let level = &mut game.levels[i];
        assert!(level.world.set_block(ANCHOR, respawn_anchor(2)));
        &mut level.players
    } else {
        &mut game.agents.players
    };
    players.get_mut("Zoe").unwrap().agent.session.vitals.xp.add_points(3);
    if release.scores {
        game.scoreboard.set("Zoe", "ore", 20, None);
    }
    // Reverse which chest the level owns, and dirty a region's blocks.
    game.world.chest_mut(NEAR).unwrap().slots[5] = Some(Stack::new(Item::EMERALD, 12));
    game.world.unload_test_column(IVec2::ZERO);
    assert!(game.world.set_block(FAR + IVec3::Z, Block::OBSIDIAN));
}

#[test]
fn release_saves_upgrade_with_players_and_reopen_after_edits() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
    for &release in releases::RELEASES {
        let tag = release.tag;
        eprintln!("upgrading {tag}");
        let dir = std::env::temp_dir().join(format!("vc-game-upgrade-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        releases::copy_dir(&fixtures.join(tag), &dir);
        let world = dir.join("world");
        let original = std::fs::read(world.join("level.txt")).unwrap();
        let mut game = open(&dir, release);
        if release.server {
            // Dedicated startup saves immediately, before any visitor joins.
            assert_eq!(std::fs::read(world.join("level.txt_old")).unwrap(), original);
        }
        check_game(&mut game, release, false);
        edit(&mut game, release);
        if release.server {
            assert!(game.stop_server());
        } else {
            game.save();
            assert_eq!(game.save_error, None);
            assert_eq!(std::fs::read(world.join("level.txt_old")).unwrap(), original);
        }
        drop(game);
        let saved = Storage::new(&world).load_level().unwrap();
        assert_eq!(saved.props[VERSION_KEY], env!("CARGO_PKG_VERSION"));
        assert_eq!(saved.props[Generation::KEY], release.generation.number().to_string());
        assert_eq!(saved.player.is_none(), release.server);
        assert_eq!(saved.props.contains_key("inventory"), !release.server);
        let owned = World::parse_region_chunks(&saved.props[voxelcraft::world::REGION_KEY]);
        assert!(!owned.contains(&chunk_of(NEAR)) && owned.contains(&chunk_of(FAR)));
        if release.nether {
            let other = Storage::new(world.join("nether")).load_level().unwrap();
            assert_eq!(other.props[VERSION_KEY], env!("CARGO_PKG_VERSION"));
        }
        let mut game = open(&dir, release);
        check_game(&mut game, release, true);
        if release.server {
            assert!(game.stop_server());
        }
        drop(game);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
