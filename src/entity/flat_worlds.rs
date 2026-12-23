//! v1.14 Track 14: who lives in a Superflat world: no herds from the start
//! (`FlatLevelSource.spawnOriginalMobs`), slimes in slime chunks by day,
//! since all of the land is under y 40, and no wandering trader in The Void.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;

use super::*;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::{Generation, Generator};
use crate::world::world_type::{BiomeName, FlatSettings, WorldKind, WorldOptions, flat};

const SEED: u64 = 12345;

fn generator(kind: WorldKind) -> Generator {
    Generator::with_options(SEED, Dimension::Overworld, Generation::LATEST, Arc::new(WorldOptions::new(kind)))
}

fn preset(id: &str) -> FlatSettings {
    flat::preset(id).unwrap().settings.clone()
}

/// A world of `kind` with the land round the origin made.
fn loaded(kind: WorldKind, distance: i32) -> World {
    let mut world = World::new_headless(Arc::new(generator(kind)), Default::default(), distance);
    let edge = (distance - 1) * 32;
    let around = || (-edge..=edge).step_by(32);
    let until = Instant::now() + Duration::from_secs(120);
    while !around().all(|x| around().all(|z| world.column_loaded(x, z))) {
        assert!(Instant::now() < until, "the land is made");
        world.update(DVec3::new(0.5, 80.0, 0.5));
        std::thread::sleep(Duration::from_millis(2));
    }
    world.update_block_light();
    world
}

fn day(at: DVec3, spawning: bool) -> Ctx {
    Ctx {
        players: vec![Target::new(PlayerId::HOST, at, false)],
        daylight: 1.0,
        spawn_light: SpawnLight::DAY,
        spawning,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// An ordinary world comes with animals, a flat one of Plains with
/// none, natural spawning or not.
#[test]
fn no_herds_come_with_flat_land() {
    for (kind, herds) in [
        (WorldKind::Default, true),
        (WorldKind::Flat(preset("classic_flat")), false),
        (WorldKind::Flat(preset("overworld")), false),
    ] {
        let world = loaded(kind.clone(), 3);
        let mut e = Entities::new(SEED);
        for _ in 0..20 {
            e.update(0.05, &world, &day(DVec3::new(0.5, 80.0, 0.5), false));
        }
        let animals = e.mobs.iter().filter(|m| m.kind.category() == category::MobCategory::Creature).count();
        assert_eq!(animals > 0, herds, "{}: {animals}", kind.preset_name());
    }
}

/// `Slime.checkSlimeSpawnRules` under y 40: the monsters of a Superflat day.
#[test]
fn slimes_come_by_day_in_slime_chunks() {
    let world = loaded(WorldKind::Flat(preset("classic_flat")), 4);
    let mut e = Entities::new(3);
    let ctx = day(DVec3::new(0.5, -60.0, 0.5), true);
    let mut seen = FxHashMap::default();
    for _ in 0..20 * 120 {
        e.update(0.05, &world, &ctx);
        e.ensure_mob_ids();
        for m in e.mobs.iter().filter(|m| m.kind.category() == category::MobCategory::Monster) {
            seen.entry(m.uid).or_insert((m.kind, m.pos));
        }
        if seen.len() >= 12 {
            break;
        }
    }
    assert!(seen.len() >= 12, "{} came", seen.len());
    for (kind, pos) in seen.values() {
        assert_eq!(*kind, MobKind::Slime, "nothing else comes in the light");
        let c = pos.floor().as_ivec3().div_euclid(IVec3::splat(16));
        assert!(slime::slime_chunk(SEED, c.x, c.z), "{pos} is in no slime chunk");
        assert!((-60.0..-57.0).contains(&pos.y), "{pos} is on the grass");
    }
}

/// The biome tag `without_wandering_trader_spawns`.
#[test]
fn no_wandering_trader_comes_to_the_void() {
    for (biome, comes) in [("plains", true), ("the_void", false)] {
        let settings = FlatSettings { biome: BiomeName::parse(biome).unwrap(), ..preset("classic_flat") };
        let world = loaded(WorldKind::Flat(settings), 3);
        let mut e = Entities::new(9);
        let came = (0..50).any(|_| e.spawn_trader(&world, IVec3::new(8, -60, 8)));
        assert_eq!((came, !e.mobs.is_empty()), (comes, comes), "{biome}");
    }
}
