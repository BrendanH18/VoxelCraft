use std::sync::Arc;

use super::*;
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;

const P: IVec3 = IVec3::new(6, 70, 6);

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
    for y in w.generator.dimension.chunk_rows() {
        w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    }
    w
}

fn named(id: &str) -> Block {
    crate::java_registry::block(id, "").unwrap()
}

/// `canSurvive`: `isSolid`, but for `FenceGateBlock`s.
#[test]
fn a_path_turns_to_dirt_a_tick_after_a_solid_block_covers_it() {
    for (above, dirt) in [
        ("stone", true),
        ("glass", true),
        ("oak_slab", true),
        ("oak_fence", true),
        ("chest", true),
        ("oak_leaves", true),
        ("oak_fence_gate", false),
        ("white_carpet", false),
        ("torch", false),
        ("rail", false),
        ("snow", false),
        ("water", false),
    ] {
        let mut w = world();
        w.set_block(P, Block::DIRT_PATH);
        w.set_block(P + IVec3::Y, named(above));
        assert_eq!(w.get_block(P), Some(Block::DIRT_PATH), "{above}: not at once");
        w.tick_redstone();
        let expected = if dirt { Block::DIRT } else { Block::DIRT_PATH };
        assert_eq!(w.get_block(P), Some(expected), "under {above}");
    }
}

/// `tick` doesn't ask `canSurvive` again, and `updateShape` asks only for
/// the block above.
#[test]
fn the_tick_comes_even_if_the_block_is_gone_and_only_from_above() {
    let mut w = world();
    w.set_block(P, Block::DIRT_PATH);
    w.set_block(P + IVec3::Y, Block::STONE);
    w.set_block(P + IVec3::Y, Block::AIR);
    w.tick_redstone();
    assert_eq!(w.get_block(P), Some(Block::DIRT));
    // One covered before v1.14 waits for its own top to change.
    let q = P + IVec3::X * 4;
    w.edit_exact(q + IVec3::Y, Block::STONE, false);
    w.edit_exact(q, Block::DIRT_PATH, false);
    w.set_block(q + IVec3::X, Block::STONE);
    w.tick_redstone();
    assert_eq!(w.get_block(q), Some(Block::DIRT_PATH));
}
