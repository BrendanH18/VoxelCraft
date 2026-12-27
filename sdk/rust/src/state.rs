//! Blocks by number: the fast way to look at and change many.

use serde::{Deserialize, Serialize};

use crate::{BlockPos, Level, raw};

/// A block with its properties, as a number. Comparing and copying one costs
/// next to nothing.
///
/// The numbers are only good until the game is closed. Store and send a
/// [`Block`](crate::Block), never one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct State(pub u16);

/// The block at a place, or `None` where nothing is loaded. Needs the world,
/// so it finds nothing while the mod starts and in a before event.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Level, block_get};
///
/// /// Whether two places hold the same block.
/// fn same(a: BlockPos, b: BlockPos) -> bool {
///     block_get(Level::Overworld, a) == block_get(Level::Overworld, b)
/// }
/// ```
pub fn block_get(level: Level, pos: BlockPos) -> Option<State> {
    u16::try_from(raw::block_get(level.number()?, pos.into())).ok().map(State)
}

/// Puts a block at a place. True if that changed something, and `None` where
/// nothing is loaded or there is no such block.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Level, block_get, block_set};
///
/// /// Copies the block at `from`.
/// fn copy(from: BlockPos, to: BlockPos) -> Option<bool> {
///     block_set(Level::Overworld, to, block_get(Level::Overworld, from)?)
/// }
/// ```
pub fn block_set(level: Level, pos: BlockPos, state: State) -> Option<bool> {
    match raw::block_set(level.number()?, pos.into(), i32::from(state.0)) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
