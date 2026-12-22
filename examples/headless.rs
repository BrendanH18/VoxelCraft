//! Device-free engine smoke run, not a network server.
//! cargo run --release --no-default-features --example headless
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::DVec3;
use voxelcraft::entity::{Ctx, Entities, PlayerId, Target};
use voxelcraft::player::{MoveInput, Player};
use voxelcraft::simulation::{self, TICK_SECONDS, difficulty::Difficulty, survival::Vitals, weather::Weather};
use voxelcraft::world::{
    World,
    terrain::{Dimension, Generator},
};

/// Stream the selected dimension and run 200 fixed ticks without client devices or meshes.
fn main() {
    let dimension = match std::env::args().nth(1).as_deref() {
        None => Dimension::Overworld,
        Some("--nether") => Dimension::Nether,
        Some("--end") => Dimension::End,
        _ => panic!("usage: headless [--nether|--end]"),
    };
    let loading = Instant::now();
    let generator = Arc::new(Generator::for_dimension(12345, dimension));
    let spawn = generator.find_spawn().as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    let mut world = World::new_headless(generator, Default::default(), 2);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        world.update(spawn);
        // Streamed, not settled: generated springs keep fluids pending until
        // the ticks below run them.
        if world.loaded_chunks() > 0 && world.pending_jobs() == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "terrain streaming timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("{} streaming: {:.2} s", dimension.name(), loading.elapsed().as_secs_f64());
    let mut player = Player::new(spawn);
    let mut vitals = Vitals::default();
    let mut weather = Weather::new(12345);
    let mut entities = Entities::new(12345);
    let started = Instant::now();
    for _ in 0..200 {
        if dimension.has_sky() {
            weather.update(TICK_SECONDS);
        }
        world.raining = weather.raining;
        // Creative avoids damage; this smoke run exercises movement, world
        // systems and entity AI without duplicating the client's event handling.
        simulation::tick_player(&mut player, &mut world, &mut vitals, &[None; 4], MoveInput::default(), true);
        simulation::tick_world(&mut world, player.pos);
        let ctx = Ctx {
            spawn_light: voxelcraft::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId::HOST, player.pos, false)],
            daylight: 1.0,
            raining: weather.raining,
            spawning: dimension != Dimension::End,
            dimension,
        };
        entities.update_difficulty(TICK_SECONDS, &world, &ctx, Difficulty::Normal);
        world.update(player.pos);
        assert!(!world.has_mesh_updates());
    }
    println!(
        "200 ticks (10 game seconds), {} loaded chunks, {} mobs, no render meshes; {:.2} ms/tick",
        world.loaded_chunks(),
        entities.mobs.len(),
        started.elapsed().as_secs_f64() * 1000.0 / 200.0,
    );
}
