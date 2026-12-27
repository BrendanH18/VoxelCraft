//! v1.14 Track 14: who lives in a Superflat world: no herds from the start
//! (`FlatLevelSource.spawnOriginalMobs`), slimes in slime chunks by day,
//! since all of the land is under y 40, and no wandering trader in The Void.

use std::sync::Arc;

use rustc_hash::FxHashMap;

use super::*;
use crate::world::chunk::CHUNK_SIZE_I;
use crate::world::terrain::{Generation, Generator};
use crate::world::world_type::{BiomeName, FlatSettings, WorldKind, WorldOptions, flat};

const SEED: u64 = 12345;
const CENTER: DVec3 = DVec3::new(0.5, 80.0, 0.5);

fn preset(id: &str) -> FlatSettings {
    flat::preset(id).unwrap().settings.clone()
}

/// Load exactly the requested square. Streaming can install extra columns
/// before the last one in the square arrives.
fn loaded(options: WorldOptions, distance: i32) -> World {
    let generator = Generator::with_options(SEED, Dimension::Overworld, Generation::LATEST, Arc::new(options));
    let mut world = World::new_headless(Arc::new(generator), Default::default(), distance);
    world.set_simulation_players([CENTER]);
    let radius = distance - 1;
    for z in -radius..=radius {
        for x in -radius..=radius {
            world.load_column_now(IVec3::new(x, 0, z) * CHUNK_SIZE_I);
        }
    }
    world.update_block_light();
    world
}

fn day(at: DVec3, spawning: bool) -> Ctx {
    Ctx { spawning, ..Ctx::overworld(vec![Target::new(PlayerId::HOST, at, false)], 1.0) }
}

/// With natural spawning off, only the standard world starts with herds.
#[test]
fn no_herds_come_with_flat_land() {
    let ctx = day(CENTER, false);
    for (name, kind, herds) in [
        ("default", WorldKind::Default, true),
        ("classic_flat", WorldKind::Flat(preset("classic_flat")), false),
        ("overworld", WorldKind::Flat(preset("overworld")), false),
    ] {
        // Structure residents count as creatures too, including the two
        // outpost allays in column (3, 1) of this seed's Overworld preset.
        let world = loaded(WorldOptions { kind, structures: false }, 3);
        // Only the inner 3×3 storage columns have all eight neighbours lit.
        // Each contains four 16-block columns eligible for the herd pass.
        let mut ready = 0;
        world.visit_spawn_columns(&mut |_| ready += 1);
        assert_eq!(ready, 36, "{name}");

        let mut e = Entities::new(SEED);
        for _ in 0..20 {
            e.update(0.05, &world, &ctx);
        }
        let animals = e.mobs.iter().filter(|m| m.kind.category() == category::MobCategory::Creature).count();
        assert_eq!(animals > 0, herds, "{name}: {animals}");
    }
}

/// `Slime.checkSlimeSpawnRules` under y 40: the monsters of a Superflat day.
#[test]
fn slimes_come_by_day_in_slime_chunks() {
    let world = loaded(WorldOptions::new(WorldKind::Flat(preset("classic_flat"))), 4);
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
        let world = loaded(WorldOptions::new(WorldKind::Flat(settings)), 3);
        let mut e = Entities::new(9);
        let came = (0..50).any(|_| e.spawn_trader(&world, IVec3::new(8, -60, 8)));
        assert_eq!((came, !e.mobs.is_empty()), (comes, comes), "{biome}");
    }
}
