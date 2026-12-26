//! A debug world from its making to its second opening: what
//! `MinecraftServer.setInitialSpawn`, `setupDebugLevel` and `createLevels` do
//! in Java 26.4.1.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::mods::Installed;

use super::*;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::test_config;
use crate::app::startup::WorldData;
use crate::entity::MobKind;
use crate::world::block::Block;
use crate::world::storage::Storage;
use crate::world::terrain::Dimension;
use crate::world::world_type::BonusChest;

const TYPE: [&str; 2] = ["--world-type", "debug_all_block_states"];
// One adult per mob kind, plus the 36 kinds that exhibit young.
const GRID_MOBS: usize = MobKind::ALL.len() + 36;

fn start(f: &Folder, options: &[&str]) -> Game {
    let args = [&["--screenshot", "unused.png", "--seed", "42"][..], &TYPE, options].concat();
    let args = crate::parse_args_from(args.iter().map(|a| a.to_string())).unwrap();
    let installed = Arc::new(Installed::none());
    let level = crate::app::read_level(&Storage::new(f.0.join("world")), false).unwrap();
    let data = WorldData::open(&Storage::new(f.0.join("world")), level, None, &installed).unwrap();
    Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
}

/// Runs the game until the whole entity grid's chunks are loaded.
fn load_grid(game: &mut Game) {
    // One place in each chunk of a side.
    let along: [f64; 4] = [-8.0, -56.0, -88.0, -104.0];
    let centers: Vec<DVec3> = along.iter().flat_map(|&x| along.map(|z| DVec3::new(x, 72.0, z))).collect();
    let until = Instant::now() + Duration::from_secs(60);
    // Every chunk the grid is in, those between the centres too.
    let chunks: Vec<IVec3> = (-4..0).flat_map(|x| (-4..0).map(move |z| IVec3::new(x * 32, 72, z * 32))).collect();
    let loaded = |game: &Game| chunks.iter().all(|&c| game.world.get_block(c).is_some());
    while !loaded(game) {
        assert!(Instant::now() < until, "the grid's chunks load");
        game.world.set_player_centers(&centers);
        game.world.update_background();
        game.tick();
        std::thread::sleep(Duration::from_millis(2));
    }
    game.tick();
}

/// Each boat, minecart and cushion with its place, and the TNT with its.
fn vehicles(game: &Game) -> Vec<String> {
    let e = &game.mobs.entities;
    let carts = e.minecarts.iter().map(|c| format!("{:?} {}", c.kind, c.pos));
    let mut all: Vec<_> = carts.chain(e.tnt.iter().map(|t| format!("tnt {} {}", t.pos, t.fuse))).collect();
    all.sort();
    all
}

/// Each mob with its place, health and name.
fn mobs(game: &Game) -> Vec<String> {
    let mut all: Vec<_> = game
        .mobs
        .entities
        .mobs
        .iter()
        .map(|m| format!("{:?} {} {} {} {}", m.kind, m.pos, m.health, m.shown_name(), m.baby))
        .collect();
    all.sort();
    all
}

#[test]
fn a_debug_world_is_set_up_once_and_frozen_each_time() {
    let f = Folder::new("debug-world");
    let mut game = start(&f, &["--bonusChest", "--creative"]);
    assert_eq!(game.world_spawn, IVec3::new(0, 80, 0));
    assert_eq!(game.session.player.pos, DVec3::new(0.5, 80.0, 0.5));
    assert_eq!((game.session.mode, game.default_mode), (GameMode::Spectator, GameMode::Spectator));
    assert!(game.session.player.flying && game.session.player.noclip && game.allow_commands);
    assert_eq!((game.difficulty, game.difficulty_locked), (Difficulty::Normal, true));
    assert_eq!((game.day_time * 24_000.0, game.bonus_chest), (6_000.0, BonusChest::Off));
    for rule in ["advance_weather", "advance_time", "spawn_wandering_traders", "tnt_explodes"] {
        assert!(!game.gamerules.bool(rule), "{rule}");
    }
    assert!(game.gamerules.bool("spawn_mobs") && game.tick_rate.frozen());

    let parked = vehicles(&game);
    assert_eq!(parked.len(), 29 + 1);
    load_grid(&mut game);
    let placed = mobs(&game);
    assert_eq!(placed.len(), GRID_MOBS, "each kind and each kind's young");
    // Known apart, for a guest of a frozen game too: LAN packets go by number.
    let numbers: std::collections::BTreeSet<_> = game.mobs.entities.mobs.iter().map(|m| m.uid).collect();
    assert!(numbers.len() == placed.len() && !numbers.contains(&0), "{numbers:?}");
    assert_eq!(game.world.get_block(IVec3::new(1, 70, 3)), Some(Block::STONE));
    // Frozen, and then stepped through: nothing moves, falls or joins them.
    // (A cushion looks for its support every hundred ticks.)
    for _ in 0..110 {
        game.tick();
    }
    assert_eq!(vehicles(&game), parked, "what can fall waits for time to run");
    game.run_console_command("gamerule spawn_mobs false");
    let step = game.run_console_command("tick step 60");
    assert!(step.iter().any(|t| t.to_string().contains("Stepping 60")), "{step:?}");
    for _ in 0..70 {
        game.tick();
    }
    assert_eq!(mobs(&game), placed);

    // A player may change what Java lets them change, and it stays so;
    // it is frozen again all the same.
    game.run_console_command("gamerule advance_time true");
    game.run_console_command("time set 1000");
    game.run_console_command("tick unfreeze");
    assert!(!game.tick_rate.frozen());
    game.run_console_command("tick freeze");
    game.session.set_mode(GameMode::Creative);
    game.save();
    drop(game);
    let mut game = start(&f, &[]);
    assert!(game.tick_rate.frozen() && game.gamerules.bool("advance_time"));
    assert_eq!((game.session.mode, (game.day_time * 24_000.0).round()), (GameMode::Creative, 1_000.0));
    load_grid(&mut game);
    assert_eq!(mobs(&game), placed, "none twice, none lost");
}

/// The grid is placed with the world, most of it in chunks nobody was near
/// when the world is first saved.
#[test]
fn what_nobody_went_near_is_there_the_next_time_and_can_be_killed() {
    let f = Folder::new("debug-world-far");
    let mut game = start(&f, &[]);
    let (placed, parked) = (mobs(&game), vehicles(&game));
    assert_eq!(placed.len(), GRID_MOBS);
    for _ in 0..3 {
        game.tick();
    }
    game.save();
    drop(game);
    let mut game = start(&f, &[]);
    load_grid(&mut game);
    assert_eq!((mobs(&game), vehicles(&game)), (placed.clone(), parked));
    let e = &game.mobs.entities;
    assert_eq!((e.minecarts.len(), e.decor.len(), e.tnt.len(), e.crystals.len()), (29, 1, 1, 1));

    // `/kill` is the one thing that ends one, after a second of its time.
    game.run_console_command("gamerule spawn_mobs false");
    game.run_console_command("kill @e[type=cow]");
    game.tick();
    assert_eq!(mobs(&game).len(), placed.len(), "frozen");
    game.run_console_command("tick unfreeze");
    for _ in 0..25 {
        game.tick();
    }
    let left: Vec<_> = placed.into_iter().filter(|m| !m.starts_with("Cow ")).collect();
    assert_eq!(mobs(&game), left);
}

/// Whoever joins another's game has that world, whatever the command line
/// asked for its own.
#[test]
fn a_guest_sets_up_no_debug_world() {
    let f = Folder::new("debug-guest");
    let args = [&["--screenshot", "unused.png", "--join", "connected"][..], &TYPE].concat();
    let args = crate::parse_args_from(args.iter().map(|a| a.to_string())).unwrap();
    let game =
        Game::start(f.shell(Arc::new(Installed::none()), true), &args, &f.0, "lan-client", None, WorldData::guest());
    assert!(!game.tick_rate.frozen() && !game.allow_commands && game.mobs.entities.mobs.is_empty());
    assert_eq!((game.default_mode, game.session.mode), (GameMode::Survival, GameMode::Survival));
}

/// A server's is the same, with `gamemode` for those who join after its
/// first start (`DedicatedServer.initServer` sets it before the level).
#[test]
fn a_servers_debug_world_starts_in_spectator_mode() {
    let f = Folder::new("debug-server");
    let args = crate::parse_args_from(["--server".to_string()]).unwrap();
    let open = || {
        let mut config = test_config(&f.0);
        (config.level_type, config.bonus_chest) = (TYPE[1].into(), true);
        config.game_mode = GameMode::Creative;
        config.difficulty = Difficulty::Hard;
        crate::app::server::open(&args, config).unwrap()
    };
    let mut host = open();
    assert_eq!((host.default_mode, host.lan.mode), (GameMode::Spectator, GameMode::Spectator));
    // `forceDifficulty` is past the lock.
    assert_eq!((host.difficulty, host.difficulty_locked), (Difficulty::Hard, true));
    assert!(host.tick_rate.frozen() && host.bonus_chest == BonusChest::Off);
    let mut guest = f.guest(&mut host, "Alex", Arc::new(Installed::none()));
    let until = Instant::now() + Duration::from_secs(20);
    while guest.session.mode != GameMode::Spectator {
        assert!(Instant::now() < until, "Alex gets its state");
        host.poll_lan();
        host.tick();
        host.send_lan_state();
        guest.poll_lan();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((guest.session.mode, guest.session.player.pos), (GameMode::Spectator, DVec3::new(0.5, 80.0, 0.5)));
    assert_eq!(guest.world.generator.sibling(Dimension::Overworld).find_spawn(), IVec3::new(0, 80, 0));
    drop(guest);
    drop(host.lan.host.take());
    drop(host);
    let mut host = open();
    assert_eq!((host.default_mode, host.tick_rate.frozen()), (GameMode::Creative, true));
    // A body starts on the floor or grid. A zero radius makes the
    // barrier at the origin the only possible ground.
    host.gamerules.set("respawn_radius", "0").unwrap();
    let _guest = f.guest(&mut host, "Bo", Arc::new(Installed::none()));
    let bo = &host.agents.players["Bo"].agent.session;
    assert_eq!((bo.mode, bo.player.pos), (GameMode::Creative, DVec3::new(0.5, 61.0, 0.5)));
    let who = crate::app::lan::PlayerRef::Agent("Bo".into());
    assert_eq!(host.respawn_point_of(&who).unwrap().0, DVec3::new(0.5, 61.0, 0.5));
    host.run_console_command("gamemode spectator Bo");
    assert_eq!(host.respawn_point_of(&who).unwrap().0, DVec3::new(0.5, 80.0, 0.5));
}

/// `Mob.checkDespawn` is only asked in a level that runs
/// (`ServerLevel.tick`), so `difficulty=peaceful` leaves a frozen grid whole.
#[test]
fn a_peaceful_server_has_the_whole_grid_until_time_runs() {
    let f = Folder::new("debug-peaceful");
    let args = crate::parse_args_from(["--server".to_string()]).unwrap();
    let mut config = test_config(&f.0);
    (config.level_type, config.difficulty) = (TYPE[1].into(), Difficulty::Peaceful);
    let mut host = crate::app::server::open(&args, config).unwrap();
    load_grid(&mut host);
    host.tick();
    assert_eq!((host.difficulty, mobs(&host).len()), (Difficulty::Peaceful, GRID_MOBS));
    assert_eq!(host.mobs.entities.count(MobKind::Giant), 1);
    host.run_console_command("tick unfreeze");
    host.tick();
    let kinds: Vec<_> = host.mobs.entities.mobs.iter().map(|m| m.kind).collect();
    assert!(kinds.contains(&MobKind::Cow) && !kinds.contains(&MobKind::Creeper), "{kinds:?}");
    assert!(!kinds.contains(&MobKind::Giant));
}

/// Open to LAN starts at a debug world's Spectator, and its button comes
/// back to it: it goes through every game mode (`GameType.values()`).
#[test]
fn open_to_lan_offers_every_game_mode() {
    use crate::app::gui::Screen;
    use crate::app::menu::{LanId, OpenLan};
    let f = Folder::new("debug-lan");
    let mut game = start(&f, &[]);
    let modes: Vec<GameMode> = (0..5)
        .map(|_| {
            let mode = game.lan.mode;
            OpenLan.activate(&mut game, LanId::Mode);
            mode
        })
        .collect();
    use GameMode::{Adventure, Creative, Spectator, Survival};
    assert_eq!(modes, [Spectator, Survival, Creative, Adventure, Spectator]);
    drop(game);
}

/// `TickRateManager.isEntityFrozen`: in a frozen game an entity stands still
/// unless a player is aboard it.
#[test]
fn a_frozen_games_boats_and_carts_wait_unless_a_player_is_aboard() {
    use crate::entity::minecart::CartKind;
    let f = Folder::new("frozen-carts");
    let mut game = start(&f, &[]);
    load_grid(&mut game);
    game.session.set_mode(GameMode::Creative);
    game.session.player.flying = true;
    let at = DVec3::new(-4.0, 90.0, -4.0);
    let boat = CartKind::Boat { wood: 0, chest: false };
    let e = &mut game.mobs.entities;
    let [ridden, alone, cart] =
        [(boat, 0.0), (boat, 5.0), (CartKind::Rideable, 10.0)].map(|(kind, x)| e.spawn_cart(kind, at - DVec3::X * x));
    e.cart_mut(ridden).unwrap().rider = Some(crate::entity::PlayerId::HOST);
    // A dent in one heals with time, and a second hit breaks it at any time.
    assert_eq!(e.cart_mut(alone).unwrap().hurt_by(false, 3.0), None);
    game.session.player.vehicle = Some(ridden);
    game.session.player.pos = at;
    let place = |game: &Game, id| game.mobs.entities.minecarts.iter().find(|c| c.id == id).map(|c| c.pos);
    let before = (place(&game, alone), place(&game, cart));
    for _ in 0..20 {
        game.tick();
    }
    assert_eq!((place(&game, alone), place(&game, cart)), before);
    let pos = place(&game, ridden).unwrap();
    assert!(pos.y < at.y - 1.0, "the host's falls with them: {pos}");
    assert_eq!(game.session.player.vehicle, Some(ridden));
    assert!(game.mobs.entities.cart_mut(alone).unwrap().hurt_by(false, 1.5).is_some());
    game.tick();
    assert_eq!(place(&game, alone), None, "broken");

    game.run_console_command("tick unfreeze");
    for _ in 0..20 {
        game.tick();
    }
    assert!(place(&game, cart).unwrap().y < at.y - 1.0, "it falls with the rest");
}

/// A debug world's six open barrels are open for good: Java shuts one only
/// as whoever opened it leaves it.
#[test]
fn the_grids_open_barrels_stay_open() {
    let f = Folder::new("debug-barrels");
    let mut game = start(&f, &[]);
    let cells: Vec<(IVec3, Block)> = (0..20)
        .flat_map(|x| (0..20).map(move |z| IVec3::new(x, crate::world::debug_world::GRID_Y >> 5, z)))
        .flat_map(|c| {
            let data = crate::world::debug_world::chunk(c);
            let cells = (0..32).flat_map(move |x| (0..32).map(move |z| IVec3::new(x, 70 & 31, z)));
            cells.map(move |l| (c * 32 + l, data.get(l.x as usize, l.y as usize, l.z as usize))).collect::<Vec<_>>()
        })
        .filter(|(_, b)| (32_562..=32_567).contains(&b.0))
        .collect();
    assert_eq!(cells.len(), 6);
    let load = |game: &mut Game| {
        let until = Instant::now() + Duration::from_secs(60);
        let centers: Vec<DVec3> = cells.iter().map(|(p, _)| p.as_dvec3()).collect();
        while cells.iter().any(|(p, _)| game.world.get_block(*p).is_none()) {
            assert!(Instant::now() < until, "the grid's chunks load");
            game.world.set_player_centers(&centers);
            game.world.update_background();
            game.tick();
            std::thread::sleep(Duration::from_millis(2));
        }
        game.tick();
    };
    let shown = |game: &Game| cells.iter().map(|(p, _)| (*p, game.world.get_block(*p).unwrap())).collect::<Vec<_>>();
    load(&mut game);
    assert_eq!(shown(&game), cells);
    game.save();
    game.world.flush_regions().unwrap();
    let store = game.world.regions().unwrap();
    assert!(cells.iter().all(|(p, _)| store.read(*p >> 5).is_none()), "nobody touched them");
    // One that somebody opens is shut behind them, and stays shut; the others
    // aren't touched by a change beside them, saved with their chunk.
    let (used, open) = cells[0];
    game.world.set_container_viewers(&[used]);
    assert_eq!(game.world.get_block(used), Some(open));
    game.world.set_container_viewers(&[]);
    let shut = game.world.get_block(used).unwrap();
    assert_ne!(shut, open);
    game.save();
    drop(game);
    let mut game = start(&f, &[]);
    load(&mut game);
    let mut after = cells.clone();
    after[0].1 = shut;
    assert_eq!(shown(&game), after);
}
