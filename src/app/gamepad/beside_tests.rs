//! v1.14 Track 3: where the game puts the players it stands beside the host.
//! A block round the head smothers now, so none of them may end in rock.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::physics::overlaps_solid;
use voxelcraft::player::SHAPE;
use voxelcraft::simulation::survival::{Env, Vitals};
use voxelcraft::world::World;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

use super::*;
use crate::app::server::tests::{join_player, open_test_server};

/// A desktop world with one controller player, the host in a tunnel through
/// solid stone, one block wide and two high, that runs north and south.
fn in_a_tunnel(test: &str) -> (Game, std::path::PathBuf, String) {
    let (mut game, dir) = open_test_server(&format!("beside-{test}"));
    game.server = None;
    game.lan.profile = "Host".into();
    let mut rock = ChunkData::Uniform(Block::STONE);
    for z in 4..=12 {
        for y in 150..=151 {
            rock.set(8, y & 31, z, Block::AIR);
        }
    }
    let feet = DVec3::new(8.5, 150.0, 8.5);
    let mut chunks = rustc_hash::FxHashMap::default();
    chunks.insert(IVec3::new(0, 4, 0), Arc::new(rock));
    game.world = World::new_headless(Arc::new(Generator::new(1)), chunks, 2);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !(game.world.is_loaded(feet.as_ivec3()) && game.world.is_loaded(feet.as_ivec3() + IVec3::Y * 32)) {
        game.world.update(feet);
        assert!(Instant::now() < deadline, "the tunnel loads");
        std::thread::yield_now();
    }
    game.session.player.pos = feet;
    game.virtual_pad("none");
    let name = game.pads.seats[0].name.clone();
    (game, dir, name)
}

/// Vitals `fallen` blocks into a fall that has come down to `y`.
fn falling(vitals: &mut Vitals, fallen: f64, y: f64) {
    vitals.reset_fall_at(y + fallen);
    vitals.tick(0.05, &Env { y, ..Env::default() }, false);
    assert_eq!(vitals.fall_distance(y), fallen);
}

#[test]
fn nobody_the_game_stands_beside_the_host_smothers() {
    let (mut game, dir, name) = in_a_tunnel("rock");
    let check = |game: &Game, name: &str, how: &str| {
        let at = game.agents.players[name].agent.session.player.pos;
        assert!(!overlaps_solid(&game.world, at, SHAPE), "{how}: {name} at {at}");
        assert!(at.distance(game.session.player.pos) < 3.0, "{how}: {name} at {at}");
    };
    check(&game, &name, "a new controller player");
    // The single-level fallback takes a companion along.
    game.agents.players.get_mut(&name).unwrap().follows_host = true;
    game.relocate_agents();
    check(&game, &name, "following the host");
    // A profile saved in another level plays on in the host's.
    game.agents.players.get_mut(&name).unwrap().dimension = Some(Dimension::Nether);
    game.join_host_level();
    check(&game, &name, "back from another level");
    // A new CLI player and a new LAN guest.
    game.find_agent("Robo").unwrap();
    check(&game, "Robo", "a new agent");
    let guest = join_player(&mut game, "Alex");
    check(&game, "Alex", "a new guest");
    drop((guest, game));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_guest_of_a_host_that_spectates_in_the_rock_stands_on_top_of_it() {
    let (mut game, dir, _) = in_a_tunnel("spectator");
    game.session.player.noclip = true;
    // Three blocks into the rock, whose top is at 160.
    game.session.player.pos += DVec3::X * 3.0;
    let guest = join_player(&mut game, "Alex");
    let at = game.agents.players["Alex"].agent.session.player.pos;
    assert_eq!(at, game.session.player.pos.with_y(160.0));
    // In a hole one block high the host crawls, and so does whoever joins.
    game.world.set_block(game.session.player.pos.floor().as_ivec3(), Block::AIR);
    assert_eq!(game.beside_host(GameMode::Survival), game.session.player.pos);
    drop((guest, game));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_command_that_sends_a_companion_along_keeps_its_fall() {
    // `TeleportCommand.performTeleport` keeps `fallDistance`; following the
    // host is this game's own and starts afresh.
    let (mut game, dir, name) = in_a_tunnel("fall");
    game.settings_path = Some(dir.join("settings"));
    assert!(!game.keeps_levels(), "the single-level fallback");
    let host = game.session.player.pos;
    for (sent, fallen) in [(Some(host + DVec3::Z), 9.0), (None, 0.0)] {
        let bot = game.agents.players.get_mut(&name).unwrap();
        falling(&mut bot.agent.session.vitals, 9.0, 80.0);
        let id = bot.id;
        game.command_arrivals = sent.into_iter().map(|at| (id, at)).collect();
        game.relocate_agents();
        let s = &game.agents.players[&name].agent.session;
        assert_eq!(s.vitals.fall_distance(s.player.pos.y), fallen);
        assert_eq!(s.vitals.fall_distance(s.player.pos.y - 2.0), fallen + 2.0, "the next move counts");
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn whoever_smothers_takes_nothing_from_the_border() {
    // `LivingEntity.baseTick`: `isInWall`, else the border.
    let (mut game, dir, name) = in_a_tunnel("border");
    game.world.border.set_center(10_000.0, 0.0);
    game.world.border.set_size(10.0);
    let tunnel = game.session.player.pos;
    for (at, hurt) in [(tunnel + DVec3::X * 3.0, false), (tunnel, true)] {
        let bot = game.agents.players.get_mut(&name).unwrap();
        bot.agent.session.player.pos = at;
        let before = bot.agent.session.vitals.health;
        game.guest_border_damage();
        assert_eq!(game.agents.players[&name].agent.session.vitals.health < before, hurt, "at {at}");
    }
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
