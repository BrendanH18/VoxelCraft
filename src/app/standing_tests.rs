//! v1.14: where the running game stands its players, now that a block round
//! the head smothers and the void kills: a new world's host, a server's first
//! guest, whoever comes back to life far from the world spawn, whoever joins
//! a host in the air, and a spectator whose watched player dies.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::mods::Installed;
use voxelcraft::physics::overlaps_solid;
use voxelcraft::player::SHAPE;
use voxelcraft::rules::GameMode;
use voxelcraft::world::hazards::in_wall;

use super::Game;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::{cli_request, join_player, open_test_server, start_test_server_with, test_config};
use crate::app::startup::WorldData;
use crate::world::World;
use crate::world::block::Block;
use crate::world::storage::Storage;

/// The desktop game on `f`'s world, made with `options` if it is new.
fn start(f: &Folder, seed: u64, options: &[&str]) -> Game {
    let seed = seed.to_string();
    let line = [&["--screenshot", "unused.png", "--rd", "4", "--seed", &seed][..], options].concat();
    let args = crate::parse_args_from(line.iter().map(|a| a.to_string())).unwrap();
    let installed = Arc::new(Installed::none());
    let storage = Storage::new(f.0.join("world"));
    let level = crate::app::read_level(&storage, false).unwrap();
    let data = WorldData::open(&storage, level, None, &installed).unwrap();
    Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
}

/// Streams in the land round `at`, as frames do.
fn load(game: &mut Game, at: DVec3) {
    let feet = at.floor().as_ivec3();
    let deadline = Instant::now() + Duration::from_secs(120);
    while !(-1..=1).all(|x| (-1..=1).all(|z| game.world.column_loaded(feet.x + x * 16, feet.z + z * 16))) {
        assert!(Instant::now() < deadline, "the land round {feet} loads");
        if game.server.is_some() {
            game.world.set_player_centers(&[at]);
            game.world.update_background();
        } else {
            game.world.update(at);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Whether the body and the eyes at `at` are clear of every block, and the
/// feet on something.
#[track_caller]
fn stands_free(game: &Game, at: DVec3, who: &str) {
    let cell = at.floor().as_ivec3();
    let blocks = [-1, 0, 1].map(|y| game.world.get_block(cell + IVec3::Y * y).map_or("unloaded", Block::name));
    assert!(!overlaps_solid(&game.world, at, SHAPE), "{who} at {at} in {blocks:?}");
    assert!(!in_wall(&game.world, at + DVec3::Y * 1.62, 0.6), "{who} at {at}, head in {blocks:?}");
    assert!(overlaps_solid(&game.world, at - DVec3::Y * 0.6, SHAPE), "{who} at {at} over {blocks:?}");
}

/// Flat stone whose top is at 64 round the origin, and nothing else.
fn flatten(game: &mut Game) {
    game.world = World::new_headless(game.world.generator.clone(), Default::default(), 4);
    for (x, z) in (-6..=6).flat_map(|x| (-6..=6).map(move |z| (x, z))) {
        game.world.load_test_column(IVec2::new(x, z), 63);
    }
    game.world.update_block_light();
    game.world_spawn = IVec3::new(0, 64, 0);
    game.run_console_command("gamerule spawn_mobs false");
}

/// A desktop host over [`flatten`]'s land, whom guests can join.
fn hosted(test: &str) -> (Game, std::path::PathBuf) {
    let (mut game, dir) = open_test_server(&format!("standing-{test}"));
    game.server = None;
    game.lan.profile = "Host".into();
    game.lan.mode = GameMode::Survival;
    flatten(&mut game);
    game.session.player.pos = DVec3::new(0.5, 64.0, 0.5);
    (game, dir)
}

fn position(game: &Game, name: &str) -> DVec3 {
    game.agents.players[name].agent.session.player.pos
}

/// Builds a slab of stone 25 blocks across and four high over the spawn.
fn build_over_the_spawn(game: &mut Game) {
    let c = game.world_spawn;
    for (x, z) in (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))) {
        for y in 0..4 {
            game.world.set_block(c + IVec3::new(x, y, z), Block::STONE);
        }
    }
}

#[test]
fn a_death_far_away_brings_nobody_back_inside_what_was_built_over_the_spawn() {
    let f = Folder::new("standing-far");
    let mut game = start(&f, 7919, &["--survival"]);
    game.run_console_command("gamerule spawn_mobs false");
    let spawn = game.world_spawn;
    load(&mut game, spawn.as_dvec3());
    build_over_the_spawn(&mut game);
    game.virtual_pad("none");
    let seat = game.agents.players.keys().next().unwrap().clone();
    game.find_agent("Robo").unwrap();
    game.agents.players.get_mut("Robo").unwrap().active = true;

    let far = spawn.as_dvec3() + DVec3::new(3000.0, 60.0, 0.0);
    game.session.player.pos = far;
    for bot in game.agents.players.values_mut() {
        bot.agent.session.player.pos = far;
    }
    load(&mut game, far);
    assert!(game.world.get_block(spawn).is_none(), "the spawn has unloaded");
    // Each while the spawn is still out.
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    let host = game.session.player.pos;
    load(&mut game, host);
    stands_free(&game, host, "the host");
    for name in [seat.as_str(), "Robo"] {
        load(&mut game, far);
        assert!(game.world.get_block(spawn).is_none());
        let vitals = &mut game.agents.players.get_mut(name).unwrap().agent.session.vitals;
        vitals.damage(1000.0, "test", false);
        assert_eq!(game.respawn_from_screen(name), Some(false));
        let at = position(&game, name);
        load(&mut game, at);
        stands_free(&game, at, name);
    }
    // And lives.
    load(&mut game, host);
    for _ in 0..60 {
        game.tick();
    }
    assert_eq!((game.session.vitals.is_dead(), game.session.vitals.health), (false, 20.0));
}

/// Nor does `/spreadplayers` put anyone inside it.
#[test]
fn players_spread_over_far_land_stand_on_what_was_built_there() {
    let f = Folder::new("standing-spread");
    let mut game = start(&f, 7919, &["--survival"]);
    let spawn = game.world_spawn;
    load(&mut game, spawn.as_dvec3());
    build_over_the_spawn(&mut game);
    let far = spawn.as_dvec3() + DVec3::new(3000.0, 60.0, 0.0);
    game.session.player.pos = far;
    load(&mut game, far);
    assert!(game.world.get_block(spawn).is_none(), "the spawn has unloaded");
    let said = game.run_console_command(&format!("spreadplayers {} {} 0 3 false @a", spawn.x, spawn.z));
    let at = game.session.player.pos;
    assert!(at.distance(spawn.as_dvec3()) < 100.0, "{said:?}: {at}");
    load(&mut game, at);
    stands_free(&game, at, "the host");
}

#[test]
fn a_bed_far_from_where_its_owner_died_is_not_missing() {
    let f = Folder::new("standing-bed");
    let mut game = start(&f, 7919, &["--survival"]);
    let spawn = game.world_spawn;
    load(&mut game, spawn.as_dvec3());
    let bed = spawn + IVec3::new(4, 20, 0);
    for (x, z) in (-3..=4).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        game.world.set_block(bed + IVec3::new(x, -1, z), Block::STONE);
    }
    game.world.set_block(bed, Block::BED_FOOT);
    game.world.set_block(bed + IVec3::X, Block::BED_HEAD);
    game.session.spawn_bed = Some(bed);

    let far = spawn.as_dvec3() + DVec3::new(3000.0, 60.0, 0.0);
    game.session.player.pos = far;
    load(&mut game, far);
    assert!(game.world.get_block(bed).is_none(), "the bed has unloaded");
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.session.spawn_bed, Some(bed));
    let at = game.session.player.pos;
    load(&mut game, at);
    assert!(at.distance(bed.as_dvec3()) < 4.0, "beside the bed: {at}");
    stands_free(&game, at, "the host");
}

/// Seeds whose spawn column has a tree on it.
#[test]
fn a_new_worlds_host_starts_clear_of_its_trees() {
    let dark = "single_biome_surface=dark_forest";
    let jungle = "single_biome_surface=jungle";
    let worlds: Vec<(u64, &str)> = [71_271, 158_380, 190_056]
        .map(|seed| (seed, "normal"))
        .into_iter()
        .chain((1..=8).map(|i| (i * 7919, dark)))
        .chain((1..=6).map(|i| (i * 7919, jungle)))
        .collect();
    let mut covered = 0;
    for (seed, kind) in worlds {
        let f = Folder::new(&format!("standing-start-{seed}"));
        let mut game = start(&f, seed, &["--survival", "--world-type", kind]);
        let at = game.session.player.pos;
        load(&mut game, at);
        let spawn = game.world_spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        // Where the generator puts the world spawn, by the bare land alone.
        let bare = game.world.generator.find_spawn().as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        covered += usize::from(overlaps_solid(&game.world, bare, SHAPE));
        stands_free(&game, at, &format!("the host of {kind} {seed}"));
        assert!((at - spawn).with_y(0.0).abs().max_element() <= 10.0, "{at} within `respawn_radius` of {spawn}");
        // Closed and opened again, they are where they were.
        game.save();
        drop(game);
        assert_eq!(start(&f, seed, &["--survival"]).session.player.pos, at);
    }
    assert!(covered > 5, "{covered} of these starts would be inside a tree");
}

#[test]
fn a_servers_first_guest_starts_clear_of_the_trees() {
    for seed in [71_271, 158_380, 190_056] {
        let f = Folder::new(&format!("standing-server-{seed}"));
        let mut config = test_config(&f.0);
        config.seed = Some(seed);
        let mut host = start_test_server_with(config);
        host.run_console_command("gamerule respawn_radius 10");
        let guest = join_player(&mut host, "Alex");
        let at = position(&host, "Alex");
        load(&mut host, at);
        stands_free(&host, at, &format!("the first guest of {seed}"));
        drop(guest);
    }
}

#[test]
fn whoever_joins_a_host_in_the_air_stands_on_the_ground_below() {
    let (mut game, dir) = hosted("flying");
    let up = game.session.player.pos + DVec3::Y * 40.0;
    game.session.player.pos = up;
    game.session.mode = GameMode::Creative;
    (game.session.player.can_fly, game.session.player.flying) = (true, true);
    let guest = join_player(&mut game, "Alex");
    assert_eq!(position(&game, "Alex"), up.with_y(64.0));
    game.find_agent("Robo").unwrap();
    assert_eq!(position(&game, "Robo"), up.with_y(64.0));
    // Lava below is no place to put anyone: the world spawn is.
    for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))) {
        game.world.set_block(IVec3::new(40 + x, 64, z), Block::LAVA);
    }
    game.session.player.pos = DVec3::new(40.5, 90.0, 0.5);
    game.find_agent("Rob").unwrap();
    let at = position(&game, "Rob");
    assert!(at.x < 11.0 && at.y == 64.0, "{at}");
    // Water is: they swim.
    game.session.player.pos = DVec3::new(-39.5, 90.0, 0.5);
    game.world.set_block(IVec3::new(-40, 64, 0), Block::WATER);
    game.find_agent("Robin").unwrap();
    assert_eq!(position(&game, "Robin"), DVec3::new(-39.5, 64.0, 0.5));
    drop((guest, game));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nobody_new_falls_out_of_a_debug_world() {
    let f = Folder::new("standing-debug");
    let mut game = start(&f, 42, &["--world-type", "debug_all_block_states"]);
    let host = game.session.player.pos;
    load(&mut game, host);
    assert_eq!(game.session.mode, GameMode::Spectator);
    for (name, mode) in [("Ann", GameMode::Survival), ("Bob", GameMode::Creative), ("Cid", GameMode::Spectator)] {
        game.default_mode = mode;
        game.find_agent(name).unwrap();
        game.agents.players.get_mut(name).unwrap().active = true;
        let at = position(&game, name);
        for _ in 0..200 {
            game.world.update(host);
            game.tick();
        }
        let s = &game.agents.players[name].agent.session;
        assert!(!s.vitals.is_dead(), "{name}, {mode:?}, started at {at} and is at {}", s.player.pos);
    }
}

#[test]
fn an_agents_respawn_command_goes_where_every_player_respawns() {
    let (mut game, dir) = hosted("agent");
    game.agents.cheats = true;
    cli_request(&mut game, "observe");
    game.run_console_command("setworldspawn 60 64 0");
    let respawn = |game: &mut Game| {
        game.run_console_command("kill Agent");
        game.tick();
        assert!(game.agents.players["Agent"].agent.session.vitals.is_dead());
        assert_eq!(cli_request(game, "respawn")["ok"], true);
        assert!(!game.agents.players["Agent"].agent.session.vitals.is_dead());
        position(game, "Agent")
    };
    let at = respawn(&mut game);
    assert!((at - DVec3::new(60.5, 64.0, 0.5)).abs().max_element() <= 10.0, "{at}");
    // A split-screen seat and a guest have the same way back.
    let bed = IVec3::new(-20, 64, 0);
    game.world.set_block(bed, Block::BED_FOOT);
    game.world.set_block(bed + IVec3::X, Block::BED_HEAD);
    game.agents.players.get_mut("Agent").unwrap().agent.session.spawn_bed = Some(bed);
    let at = respawn(&mut game);
    assert!(at.distance(bed.as_dvec3()) < 4.0, "beside its bed: {at}");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);

    // In a debug world, above the barrier floor or on the grid.
    let f = Folder::new("standing-agent-debug");
    let mut game = start(&f, 42, &["--world-type", "debug_all_block_states"]);
    let host = game.session.player.pos;
    load(&mut game, host);
    game.default_mode = GameMode::Survival;
    cli_request(&mut game, "observe");
    let at = respawn(&mut game);
    assert!([61.0, 71.0].contains(&at.y), "{at}");
    assert!(game.world.get_block(at.floor().as_ivec3() - IVec3::Y).is_some_and(Block::is_solid));
}

/// `ServerPlayer.tick`: a dead camera is let go of.
#[test]
fn a_spectator_lets_go_of_a_player_who_dies_in_the_void() {
    let (mut game, dir) = hosted("camera");
    let guest = join_player(&mut game, "Alex");
    let watching = join_player(&mut game, "Sam");
    game.run_console_command("gamemode spectator Host");
    game.run_console_command("gamemode spectator Sam");
    for who in ["Host", "Sam"] {
        game.run_console_command(&format!("spectate Alex {who}"));
    }
    assert!(game.session.camera.is_some() && game.agents.players["Sam"].agent.session.camera.is_some());
    let deep = DVec3::new(0.5, -140.0, 0.5);
    let alex = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
    alex.player.pos = deep;
    alex.vitals.arrive_at(deep.y);
    let mut ticks = 0;
    while !game.agents.players["Alex"].agent.session.vitals.is_dead() {
        game.tick();
        ticks += 1;
        assert!(ticks < 100, "the void kills");
    }
    for _ in 0..2 {
        game.tick();
    }
    assert!(game.session.camera.is_none(), "the host");
    assert!(game.agents.players["Sam"].agent.session.camera.is_none(), "a guest");
    // They fell too far with them to live. Back at the spawn they stay there.
    for _ in 0..100 {
        game.tick();
    }
    assert!(game.session.vitals.is_dead());
    game.respawn();
    for _ in 0..40 {
        game.tick();
    }
    assert!(!game.session.vitals.is_dead() && game.session.player.pos.y > 60.0, "{}", game.session.player.pos);

    // One that died watching is a new player without a camera, whoever it
    // watched lives on.
    game.run_console_command("spectate Alex Host");
    game.respawn_from_screen("Alex");
    game.run_console_command("spectate Alex Host");
    assert!(game.session.camera.is_some());
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert!(game.session.camera.is_none());
    drop((guest, watching, game));
    let _ = std::fs::remove_dir_all(dir);
}
