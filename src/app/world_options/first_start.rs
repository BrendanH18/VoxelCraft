//! v1.14: whoever starts in a new world of any type, joins its server or
//! comes back to life in it lives there without touching a key. The void
//! kills, lava burns and a block round the head smothers.

use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::mods::Installed;
use voxelcraft::rules::GameMode;

use super::*;
use crate::app::Game;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::{join_player, start_test_server_with, test_config};
use crate::app::startup::WorldData;
use crate::world::block::Block;
use crate::world::storage::Storage;

/// The desktop game on the folder's world, with these options.
fn start(f: &Folder, seed: u64, kind: &str, options: &[&str]) -> Game {
    let installed = Arc::new(Installed::none());
    let seed = seed.to_string();
    let line = ["--screenshot", "unused.png", "--survival", "--seed", &seed, "--world-type", kind];
    let args = crate::parse_args_from(line.iter().chain(options).map(|a| a.to_string())).unwrap();
    let storage = Storage::new(f.0.join("world"));
    let level = crate::app::read_level(&storage, false).unwrap();
    let data = WorldData::open(&storage, level, None, &installed).unwrap();
    let mut game = Game::start(f.shell(installed, true), &args, &f.0, "world", None, data);
    game.run_console_command("gamerule spawn_mobs false");
    game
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

fn blocks_at(game: &Game, at: DVec3) -> [&'static str; 3] {
    [-1, 0, 1].map(|y| game.world.get_block(at.floor().as_ivec3() + IVec3::Y * y).map_or("unloaded", Block::name))
}

/// Ten seconds without touching a key.
#[track_caller]
fn host_lives(game: &mut Game, what: &str) {
    let at = game.session.player.pos;
    load(game, at);
    let blocks = blocks_at(game, at);
    for _ in 0..200 {
        game.tick();
    }
    let (health, now) = (game.session.vitals.health, game.session.player.pos);
    assert!(health > 17.0, "{what}: {health} health at {now}, from {at} in {blocks:?}");
}

/// Seeds whose generator picks a place in a trunk, in basalt or over lava.
#[test]
fn a_new_worlds_first_player_lives() {
    let deltas = "single_biome_surface=basalt_deltas";
    for (seed, kind) in [
        (6, "normal"),
        (114, "normal"),
        (1, deltas),
        (2, deltas),
        (4, "single_biome_surface=ice_spikes"),
        (3, "single_biome_surface=pale_garden"),
        (1, "flat=the_void"),
        (1, "flat=bottomless_pit"),
        (1, "amplified"),
    ] {
        let f = Folder::new(&format!("first-start-{seed}-{}", kind.replace('=', "-")));
        let mut game = start(&f, seed, kind, &[]);
        host_lives(&mut game, &format!("{kind} {seed}"));
    }
}

/// `MinecraftServer.setInitialSpawn`: the world spawn itself is a place to
/// stand, on a full block that no liquid covers. A world whose default mode
/// is Adventure starts everyone there, without a search for a better one.
#[test]
fn the_world_spawn_is_on_dry_ground() {
    let deltas = "single_biome_surface=basalt_deltas";
    for (seed, kind) in (1..=12).map(|s| (s, deltas)).chain([(6, "normal"), (114, "normal"), (1, "large_biomes")]) {
        let f = Folder::new(&format!("dry-spawn-{seed}-{}", kind.replace('=', "-")));
        let mut game = start(&f, seed, kind, &[]);
        let spawn = game.world_spawn.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        load(&mut game, spawn);
        let world = &game.world;
        let at = [-1, 0, 1].map(|y| world.get_block(game.world_spawn + IVec3::Y * y).unwrap());
        let free = !voxelcraft::physics::overlaps_solid(world, spawn, voxelcraft::player::SHAPE);
        assert!(at[0].is_solid() && free && !at.iter().any(|b| b.is_fluid()), "{kind} {seed}: {at:?}");
        game.default_mode = GameMode::Adventure;
        assert_eq!(game.world_spawn_point(GameMode::Adventure), spawn, "{kind} {seed}");
        // It is saved, and doesn't move when the world opens again.
        let spawn = game.world_spawn;
        game.save();
        drop(game);
        assert_eq!(start(&f, seed, kind, &[]).world_spawn, spawn);
    }
}

/// A death so far away that the world spawn has unloaded.
#[test]
fn a_player_who_dies_far_away_lives_at_the_spawn() {
    for (seed, kind) in
        [(1, "flat=the_void"), (1, "flat=water_world"), (6, "normal"), (1, "single_biome_surface=basalt_deltas")]
    {
        let f = Folder::new(&format!("far-death-{seed}-{}", kind.replace('=', "-")));
        let mut game = start(&f, seed, kind, &[]);
        let far = DVec3::new(6000.5, 200.0, 6000.5);
        game.session.player.pos = far;
        load(&mut game, far);
        assert!(game.world.get_block(game.world_spawn).is_none(), "the spawn has unloaded");
        game.session.vitals.damage(1000.0, "test", false);
        game.respawn_from_death();
        let feet = game.session.player.pos.floor().as_ivec3();
        let top = game.world.surface_height(feet.x, feet.z);
        assert!(top.is_some_and(|y| y <= feet.y), "{kind}: {feet} is under the top at {top:?}");
        host_lives(&mut game, &format!("{kind} {seed}"));
    }
}

/// The first player of a dedicated server, whose spawn nobody has loaded.
#[test]
fn a_servers_first_player_lives() {
    let layers = |block: &str, height: i32| {
        format!(
            r#"{{"biome":"minecraft:the_void","features":true,"layers":[{{"block":"minecraft:{block}","height":{height}}}],"structure_overrides":[]}}"#
        )
    };
    for (what, level_type, settings) in [
        ("void", "minecraft:flat", layers("air", 1)),
        ("water", "minecraft:flat", layers("water", 90)),
        ("noise", "minecraft:normal", "{}".to_owned()),
    ] {
        let f = Folder::new(&format!("first-guest-{what}"));
        let mut config = test_config(&f.0);
        (config.level_type, config.seed) = (level_type.into(), Some(6));
        config.generator_settings = generator_settings(&settings).unwrap();
        let mut host = start_test_server_with(config);
        host.run_console_command("gamerule spawn_mobs false");
        host.run_console_command("gamerule respawn_radius 10");
        let mut client = join_player(&mut host, "Alex");
        let pos = |g: &Game| g.agents.players["Alex"].agent.session.player.pos;
        let at = pos(&host);
        load(&mut host, at);
        for _ in 0..200 {
            host.poll_lan();
            let _ = client.poll();
            host.tick();
        }
        let health = host.agents.players["Alex"].agent.session.vitals.health;
        assert!(health > 17.0, "{what}: {health} health at {}, from {at} in {:?}", pos(&host), blocks_at(&host, at));
        assert!(host.stop_server());
    }
}

/// `ClientboundSetDefaultSpawnPositionPacket`: a guest's compass points at
/// the host's world spawn, not at that of the world its own game would make,
/// and follows `/setworldspawn`.
#[test]
fn a_guests_compass_points_at_the_hosts_spawn() {
    for (seed, level_type) in [(6, "minecraft:normal"), (2, "minecraft:flat"), (3, "minecraft:large_biomes")] {
        let f = Folder::new(&format!("guest-compass-{seed}"));
        let mut config = test_config(&f.0);
        (config.level_type, config.seed) = (level_type.into(), Some(seed));
        let mut host = start_test_server_with(config);
        let mut guest = f.guest(&mut host, "Alex", Arc::new(Installed::none()));
        for moved in [false, true] {
            if moved {
                host.run_console_command("setworldspawn 1000 70 -2000");
                assert_eq!(host.world_spawn, IVec3::new(1000, 70, -2000));
            }
            let until = Instant::now() + Duration::from_secs(20);
            while guest.world_spawn != host.world_spawn {
                assert!(Instant::now() < until, "{level_type}: {} is not {}", guest.world_spawn, host.world_spawn);
                host.poll_lan();
                host.tick();
                host.send_lan_state();
                guest.poll_lan();
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}
