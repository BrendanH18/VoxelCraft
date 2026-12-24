//! Test module added only to an archive of a release (see make-release.sh).
//! Give that game deterministic state before its main loop. The release
//! itself owns the player, profile, dimension, region and level writers.

use crate::app::*;
use glam::IVec2;
use std::path::Path;
use voxelcraft::agent::Agent;
use voxelcraft::crafting::book::{BookType, RecipeId};
use voxelcraft::enchant::Enchantment;
use voxelcraft::entity::MobKind;
use voxelcraft::inventory::components::Payload;
use voxelcraft::session::PlayerSession;

#[test]
fn write_release_fixture() {
    let dir = std::path::PathBuf::from(std::env::var_os("VC_FIXTURE_RUN").unwrap());
    let tag = std::env::var("VC_FIXTURE_TAG").unwrap();
    assert_eq!(env!("CARGO_PKG_VERSION"), format!("{}.0", tag.trim_start_matches('v')));
    start(&dir);
    let level = Storage::new(dir.join("world")).load_level().unwrap();
    assert_eq!(level.seed, 20261221);
    assert_eq!(level.props["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(level.player.is_none(), cfg!(feature = "fixture_server"));
    assert!(!dir.join("world/chunks.bin").exists());
}

// The desktop releases need a renderer. Let their own App create it under
// Xvfb and use the same synchronous save that runs on window close.
#[cfg(not(feature = "fixture_server"))]
fn start(dir: &Path) {
    use winit::event_loop::EventLoop;
    use winit::platform::x11::EventLoopBuilderExtX11;

    struct Writer(App);
    impl ApplicationHandler for Writer {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.0.resumed(event_loop);
            let game = self.0.game.as_mut().expect("the release opened its world");
            build(game);
            game.save();
            assert_eq!(game.save_error, None);
            game.save_settings().unwrap();
            event_loop.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    let args = [
        "--world",
        "world",
        "--seed",
        "20261221",
        "--rd",
        "2",
        "--mute",
        "--no-update-check",
        "--pose",
        "8.5,70,8.5,45,10",
        "--allow-commands",
    ];
    let app = App::new(crate::parse_args_from(args.map(String::from)).unwrap(), dir.to_owned());
    EventLoop::builder().with_any_thread(true).build().unwrap().run_app(&mut Writer(app)).unwrap();
}

#[cfg(feature = "fixture_server")]
fn start(dir: &Path) {
    use voxelcraft::world::redstone_blocks as redstone;

    // Supply a fixed comment date to the historical properties writer. No
    // random secret, real player data or public listener belongs in a fixture.
    let mut props = server_properties::Properties::parse(
        "server-ip=127.0.0.1\nserver-port=0\nlevel-seed=20261221\ndifficulty=hard\ngamemode=adventure\n\
         max-players=40\nview-distance=2\nop-permission-level=2\nmanagement-server-secret=\n",
    );
    let config = server::Config::from_properties(dir.to_owned(), &mut props).unwrap();
    std::fs::write(dir.join("server.properties"), props.store("Mon Dec 21 00:00:00 UTC 2026")).unwrap();
    let args = crate::parse_args_from(["--server".into(), dir.display().to_string()]).unwrap();
    let mut game = super::open(&args, config).unwrap();
    build(&mut game);
    game.run_console_command("whitelist add Zoe");
    game.run_console_command("op Guest00");
    let lists = &game.server.as_ref().unwrap().lists;
    assert!(lists.whitelisted("Zoe"));
    assert_eq!(lists.op_level("Guest00"), Some(2));

    // Stop between the last push and landing. In 1.11 progress and
    // progressO differ on disk, exercising the later reload migration.
    let base = IVec3::new(15, 70, 14);
    assert!(game.world.set_block(base, redstone::piston(2, true, false)));
    assert!(game.world.set_block(base + IVec3::X, Block::GOLD_BLOCK));
    assert!(game.world.set_block(base - IVec3::X, redstone::REDSTONE_BLOCK));
    game.world.tick_redstone();
    game.world.tick_redstone();
    let moving = game.world.moving_piston(base + 2 * IVec3::X).unwrap();
    assert_eq!((moving.progress, moving.progress_o), (1.0, 0.5));
    assert!(game.stop_server());
}

fn progress(player: &mut PlayerSession) {
    player.vitals.xp.add_points(187);
    player.vitals.xp.seed = -7621;
    player.recipe_book.unlock(RecipeId::from_name("diamond_pickaxe").unwrap());
    player.recipe_book.set_filtering(BookType::Crafting, true);
    player.ender.slots[12] = Some(Stack::new(Item::ENDER_PEARL, 4));
    let mut pick = Stack::new(Item::from_name("diamond_pickaxe").unwrap(), 1).with_name("Surveyor's pick").unwrap();
    pick.damage = 73;
    pick.repair_cost = 3;
    pick.enchants.set(Enchantment::Efficiency, 4);
    player.inventory.slots[2] = Some(pick);
    #[cfg(not(feature = "fixture_scores"))]
    player.stats.add(voxelcraft::session::raid::Stats::RAID_WIN, 2);
    #[cfg(feature = "fixture_scores")]
    {
        use voxelcraft::session::stats::{Custom, Type};
        use voxelcraft::text::{GOLD, Text};
        player.stats.add(Custom::RaidWin, 2);
        player.stats.count(Type::Mined, Type::Mined.find("diamond_ore"), 19);
        let root = voxelcraft::advancement::by_key("story/root").unwrap();
        assert!(player.advancements.grant(root, "crafting_table", 1796512345));
        player.waypoint_icon.color = Some(0x2468ac);
        let mut stack = Stack::new(Item::DIAMOND, 6);
        stack.name = voxelcraft::inventory::StackName::styled(&Text::plain("Prospector").in_color(GOLD)).unwrap();
        player.inventory.slots[8] = Some(stack);
    }
}

fn build(game: &mut Game) {
    assert!(game.world.writes_records());
    game.day_count = 37;
    game.default_mode = GameMode::Adventure;
    // Two columns in one region. Leave one loaded and evict the other so
    // both the level file and the region payload own real container data.
    game.world.load_test_column(IVec2::ZERO, 69);
    game.world.load_test_column(IVec2::X, 69);
    let near = IVec3::new(7, 70, 9);
    let far = IVec3::new(40, 70, 9);
    assert!(game.world.set_block(near, Block::CHEST));
    assert!(game.world.set_block(far, Block::CHEST));
    #[cfg(feature = "fixture_styled_chest")]
    {
        // 1.12 saves the styled name alongside its plain-text fallback.
        let chest =
            voxelcraft::agent::item_argument::parse(r#"chest[custom_name={text:"Supplies",color:"gold"}]"#).unwrap();
        game.world.apply_item_components(near, &chest);
        assert!(game.world.kept(near).name.styled_json().is_some());
    }
    game.world.chest_mut(near).unwrap().slots[5] = Some(Stack::new(Item::EMERALD, 13));
    let book = Stack::new(Item::WRITABLE_BOOK, 1)
        .with_payload(Payload::WritableBook(vec!["Route | 7,9".into(), "North\n雪".into()]));
    game.world.chest_mut(far).unwrap().slots[22] = Some(book);
    game.mobs.entities.spawn(MobKind::Cow, DVec3::new(41.5, 70.0, 8.5));
    game.mobs.entities.drop_from_block(Stack::new(Item::GOLD_INGOT, 3), far + IVec3::X);
    game.world.unload_test_column(IVec2::X);

    #[cfg(not(feature = "fixture_server"))]
    progress(&mut game.session);
    #[cfg(feature = "fixture_server")]
    for i in 0..32 {
        game.agents.insert(format!("Guest{i:02}"), Agent::new(DVec3::new(6.5, 70.0, 8.5)));
    }
    let mut guest = Agent::new(DVec3::new(3.5, 70.0, 5.5));
    progress(&mut guest.session);
    guest.selected = 2;
    guest.session.inventory.slots[0] = Some(Stack::new(Item::BREAD, 11));
    game.agents.insert("Zoe".into(), guest);

    #[cfg(feature = "fixture_scores")]
    {
        use voxelcraft::scoreboard::{Criterion, DisplaySlot};
        game.scoreboard.add_objective("ore", Criterion::Dummy, "Ore mined");
        game.scoreboard.set("Zoe", "ore", 19, None);
        game.scoreboard.set_display(DisplaySlot::Sidebar, Some("ore"));
        game.scoreboard.add_team("Miners");
        assert!(game.scoreboard.join("Zoe", "Miners"));
        game.command_storage
            .set("survey:camp", [("depth".into(), voxelcraft::nbt::Tag::Int(-28))].into_iter().collect());
    }
    #[cfg(feature = "fixture_dimensions")]
    {
        assert!(game.world.set_block(near + IVec3::X, voxelcraft::world::ice_blocks::brittle(2)));
        let anchor = IVec3::new(4, 70, 5);
        let i = game.open_level(Dimension::Nether);
        let nether = &mut game.levels[i].world;
        nether.load_test_column(IVec2::ZERO, 69);
        assert!(nether.set_block(anchor, voxelcraft::world::utilities::respawn_anchor(3)));
        let zoe = game.agents.players.get_mut("Zoe").unwrap();
        zoe.dimension = Some(Dimension::Nether);
        zoe.seen_credits = true;
        #[cfg(feature = "fixture_server")]
        {
            zoe.agent.session.spawn_anchor = Some(anchor);
        }
    }
}
