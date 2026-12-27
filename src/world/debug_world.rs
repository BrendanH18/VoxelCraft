//! v1.14 Track 16: Debug Mode's Overworld (`DebugLevelSource`): every state
//! of every block on a grid in the sky, and nothing else.
//!
//! The states stand at y 70, one on each odd x and z above 0, in the order
//! of Java's block registry and, within a block, of its `StateDefinition`.
//! `commands::blocks` knows which state of this game each of them is. Java's
//! own grid is kept: a cell whose state the game doesn't have stays empty, so
//! each of the others is where Java has it. A barrier floor spans the world.
//!
//! North-west of it stand Java's entity types ([`entity_grid`]), which
//! `entity::debug_grid` places as a new world is made.

use std::sync::OnceLock;

use glam::{DVec3, IVec3};

use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, ChunkData};

/// Where the world spawn is, and everyone who joins (`setInitialSpawn`).
pub const SPAWN: IVec3 = IVec3::new(0, 80, 0);
/// `DebugLevelSource.HEIGHT`, the grids' height.
pub const GRID_Y: i32 = 70;
/// `DebugLevelSource.BARRIER_HEIGHT`.
pub const FLOOR_Y: i32 = 60;
/// The entity grid's blocks from one to the next.
const ENTITY_STEP: i32 = 8;

fn ids(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines().filter(|l| !l.starts_with('#')).flat_map(str::split_whitespace)
}

/// Java's blocks in registry order.
fn blocks() -> impl Iterator<Item = &'static str> {
    ids(include_str!("debug_world/blocks.txt"))
}

/// `(int)Math.ceil(Math.sqrt(count))`.
fn width(count: usize) -> i32 {
    (count as f64).sqrt().ceil() as i32
}

struct Grid {
    /// `ALL_BLOCKS`: air for a state the game doesn't have.
    states: Vec<Block>,
    /// `GRID_WIDTH`.
    width: i32,
}

fn grid() -> &'static Grid {
    static GRID: OnceLock<Grid> = OnceLock::new();
    GRID.get_or_init(|| {
        let states: Vec<Block> =
            blocks().flat_map(crate::commands::blocks::java_states).map(|b| b.unwrap_or(Block::AIR)).collect();
        let width = width(states.len());
        Grid { states, width }
    })
}

/// `DebugLevelSource.getBlockStateFor`.
fn state_at(grid: &Grid, x: i32, z: i32) -> Block {
    if x <= 0 || z <= 0 || x % 2 == 0 || z % 2 == 0 {
        return Block::AIR;
    }
    // Its bound on z is `GRID_HEIGHT`, which the count implies.
    let (x, z) = (x / 2, z / 2);
    if x >= grid.width || z >= grid.width {
        return Block::AIR;
    }
    grid.states.get((x * grid.width + z) as usize).copied().unwrap_or(Block::AIR)
}

/// `DebugLevelSource.applyBiomeDecoration`: the chunk at `cpos`.
pub fn chunk(cpos: IVec3) -> ChunkData {
    let base = cpos * CHUNK_SIZE_I;
    let mut chunk = ChunkData::Uniform(Block::AIR);
    let heights = base.y..base.y + CHUNK_SIZE_I;
    if heights.contains(&FLOOR_Y) {
        for z in 0..CHUNK_SIZE_I {
            for x in 0..CHUNK_SIZE_I {
                chunk.set(x as usize, (FLOOR_Y - base.y) as usize, z as usize, Block::BARRIER);
            }
        }
    }
    if !heights.contains(&GRID_Y) || base.x.min(base.z) + CHUNK_SIZE_I <= 0 {
        return chunk;
    }
    let grid = grid();
    let end = grid.width * 2;
    if base.x > end || base.z > end {
        return chunk;
    }
    let y = (GRID_Y - base.y) as usize;
    for z in 0..CHUNK_SIZE_I {
        for x in 0..CHUNK_SIZE_I {
            let block = state_at(grid, base.x + x, base.z + z);
            if block != Block::AIR {
                chunk.set(x as usize, y, z as usize, block);
            }
        }
    }
    chunk
}

/// Java's entity types in registry order, also used by typed loot values.
pub(crate) fn entity_types() -> impl Iterator<Item = &'static str> {
    ids(include_str!("debug_world/entity_types.txt"))
}

/// `DebugLevelSource.getEntityTypeFor`: each of Java's entity types and where
/// it stands, on every eighth block below 0.
pub fn entity_grid() -> impl Iterator<Item = (&'static str, DVec3)> {
    let types: Vec<_> = entity_types().collect();
    let width = width(types.len());
    types.into_iter().enumerate().map(move |(i, id)| {
        let cell = IVec3::new(i as i32 / width + 1, 0, i as i32 % width + 1);
        (id, (cell * -ENTITY_STEP).with_y(GRID_Y).as_dvec3())
    })
}

#[cfg(test)]
mod tests;
