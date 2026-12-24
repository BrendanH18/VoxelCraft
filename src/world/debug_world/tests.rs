//! The debug world's grids. The numbers are those of Java 26.4.1's own data
//! (`generated/reports/blocks.json`, `registries.json`) and of
//! `DebugLevelSource`'s arithmetic.

use std::sync::Arc;

use super::*;
use crate::commands::blocks::{java_id, properties};
use crate::world::biome::Biome;
use crate::world::terrain::{Dimension, Generation, Generator};
use crate::world::world_type::{StructureSet, WorldKind, WorldOptions};

fn debug(dimension: Dimension) -> Generator {
    let options = WorldOptions::new(WorldKind::Debug);
    assert!(options.structures, "as a server's `generate-structures` leaves it");
    Generator::with_options(42, dimension, Generation::LATEST, Arc::new(options))
}

/// The block the generated chunks have at `p`.
fn at(g: &Generator, p: IVec3) -> Block {
    let chunk = g.generate(p.div_euclid(IVec3::splat(CHUNK_SIZE_I)));
    let i = p.rem_euclid(IVec3::splat(CHUNK_SIZE_I));
    chunk.get(i.x as usize, i.y as usize, i.z as usize)
}

#[test]
fn the_grid_is_as_large_as_javas() {
    assert_eq!(blocks().count(), 1_311);
    assert_eq!((grid().states.len(), grid().width), (37_840, 195));
    // Every state of the game that is one of Java's is on it. The rest are
    // those a Java state stands for as well, and this game's own.
    let shown: std::collections::BTreeSet<u16> = grid().states.iter().map(|b| b.0).collect();
    assert!(shown.len() > 8_000, "{} states", shown.len());
    let missing: Vec<_> = blocks().filter(|id| crate::commands::blocks::java_states(id).all(|b| b.is_none())).collect();
    for b in crate::world::technical_blocks::FIRST..=crate::world::technical_blocks::LAST {
        assert!(shown.contains(&b), "the grid is missing state {b}");
    }
    // Blocks have a place each whether the game has them or not.
    eprintln!(
        "{} cells of {} hold a block; {} blocks missing: {missing:?}",
        grid().states.iter().filter(|&&b| b != Block::AIR).count(),
        grid().states.len(),
        missing.len()
    );
}

/// An id of `blocks.json`, its block, and the properties that tell the state
/// from the block's others.
type State = (i32, &'static str, &'static [(&'static str, &'static str)]);

#[rustfmt::skip]
const IDS: [State; 24] = [
    (1, "stone", &[]),
    (8, "grass_block", &[("snowy", "true")]),
    (9, "grass_block", &[("snowy", "false")]),
    (89, "water", &[("level", "0")]),
    (92, "water", &[("level", "3")]),
    (139, "oak_log", &[("axis", "x")]),
    (140, "oak_log", &[("axis", "y")]),
    (141, "oak_log", &[("axis", "z")]),
    (5_464, "oak_stairs", &[("facing", "north"), ("half", "top")]),
    (5_494, "oak_stairs", &[("facing", "south"), ("half", "bottom")]),
    (5_534, "oak_stairs", &[("facing", "east"), ("half", "bottom")]),
    (5_544, "chest", &[("facing", "north"), ("type", "single")]),
    (5_562, "chest", &[("facing", "east"), ("type", "single")]),
    (6_883, "furnace", &[("facing", "north"), ("lit", "true")]),
    (6_890, "furnace", &[("facing", "east"), ("lit", "false")]),
    (9_110, "cake", &[("bites", "0")]),
    (9_116, "cake", &[("bites", "6")]),
    (13_494, "hopper", &[("enabled", "true"), ("facing", "north")]),
    (13_502, "hopper", &[("enabled", "false"), ("facing", "east")]),
    (16_003, "oak_slab", &[("type", "top")]),
    (16_007, "oak_slab", &[("type", "double")]),
    (25_130, "sweet_berry_bush", &[("age", "3")]),
    (28_890, "potent_sulfur", &[("potent_sulfur_state", "continuous")]),
    (37_839, "firefly_bush", &[]),
];

/// Places worked out from the ids in Java's `blocks.json`: the state with
/// id `n` is at x `n / 195 * 2 + 1`, z `n % 195 * 2 + 1`.
#[test]
fn states_stand_where_java_has_them() {
    let g = debug(Dimension::Overworld);
    let cell = |n: i32| IVec3::new(n / 195 * 2 + 1, 70, n % 195 * 2 + 1);
    for (n, id, wanted) in IDS {
        let block = at(&g, cell(n));
        let properties = properties(block);
        assert_eq!(java_id(block), id, "state {n}");
        assert!(wanted.iter().all(|p| properties.contains(p)), "state {n}: {id} {properties:?}");
    }
    // Only odd cells, and only this one layer.
    let stone = cell(1);
    assert_eq!(stone, IVec3::new(1, 70, 3));
    for beside in [IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::Y, IVec3::NEG_Y] {
        assert_eq!(at(&g, stone + beside), Block::AIR);
    }
    for x in [-1000, -1, 0, 1, 31, 32, 390, 6000] {
        for z in [-100, 0, 3, 32, 499] {
            assert_eq!(at(&g, IVec3::new(x, 60, z)), Block::BARRIER);
            assert_eq!(at(&g, IVec3::new(x, 59, z)), Block::AIR);
            assert_eq!(at(&g, IVec3::new(x, 61, z)), Block::AIR);
        }
    }
    // Past the last state, and past the grid.
    for n in [37_840, 195 * 195 - 1, 195 * 195 + 3] {
        assert_eq!(at(&g, cell(n)), Block::AIR);
    }
}

#[test]
fn nothing_else_is_generated() {
    let g = debug(Dimension::Overworld);
    let mut blocks = 0;
    for x in -3..14 {
        for z in -3..14 {
            for y in -2..10 {
                let c = IVec3::new(x, y, z);
                let chunk = g.generate(c);
                assert!(g.structure_features(c).is_empty());
                if y == 1 {
                    assert_eq!(chunk.get(0, 28, 0), Block::BARRIER);
                } else if y != 2 || x < 0 || z < 0 {
                    assert_eq!(chunk.uniform(), Some(Block::AIR), "{c}");
                } else if chunk.uniform().is_none() {
                    blocks += 1;
                }
            }
            assert_eq!(g.surface_biome(x * 100, z * 100), Biome::Plains);
            assert_eq!(g.biome_at(IVec3::new(x * 100, -40, z * 100)), Biome::Plains);
        }
    }
    assert_eq!(blocks, 13 * 13, "the grid's 390 by 390 blocks");
    assert!(StructureSet::ALL.iter().all(|&s| !g.allows(s)));
    assert_eq!(g.find_spawn(), SPAWN);
    // The other dimensions are as in any world.
    let ordinary = Generator::for_dimension(42, Dimension::Nether);
    let c = IVec3::new(1, 1, 1);
    assert!(debug(Dimension::Nether).generate(c).get(3, 3, 3) == ordinary.generate(c).get(3, 3, 3));
    assert!(debug(Dimension::Nether).allows(StructureSet::NetherComplexes));
}

#[test]
fn entity_types_stand_on_every_eighth_block() {
    let all: Vec<_> = entity_grid().collect();
    assert_eq!(all.len(), 163);
    // `ENTITY_GRID_WIDTH` is 13.
    assert_eq!(all[0], ("acacia_boat", DVec3::new(-8.0, 70.0, -8.0)));
    assert_eq!(all[12], ("birch_boat", DVec3::new(-8.0, 70.0, -104.0)));
    assert_eq!(all[13], ("birch_chest_boat", DVec3::new(-16.0, 70.0, -8.0)));
    assert_eq!(all[162].0, "fishing_bobber");
    assert_eq!(all[162].1, DVec3::new(-104.0, 70.0, -56.0));
}
