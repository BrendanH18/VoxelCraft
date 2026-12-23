//! v1.14 leftovers: what a block gives way to, state by state, from Java
//! 26.4.1: flowing fluid, a poured bucket, and a falling block.
//!
//! Java asks four questions that are easy to take for one another:
//!
//! - [`washed`]: `FlowingFluid.canHoldAnyFluid`, the block tag
//!   `#washed_away_by_fluids`. Flowing water and lava destroy these. A
//!   `LiquidBlockContainer` (every waterloggable block: rails, coral,
//!   candles) is asked `canPlaceLiquid` instead, which refuses flowing
//!   fluid, so it stays whatever the tag says.
//! - [`takes_fluid`]: `BlockBehaviour.canBeReplaced(state, fluid)`, a
//!   bucket's and a dispenser's question: replaceable, or not `isSolid`.
//! - [`free`]: `FallingBlock.isFree`: what a block starts to fall into.
//! - [`gives_way`]: `canBeReplaced(DirectionalPlaceContext)`: what a falling
//!   block may land in. It breaks into its item on anything else.
//!
//! `tests/fixtures/java/26.4.1/fluids_and_falls.json` holds Java's own answer
//! for each of its states.

use std::sync::LazyLock;

use rustc_hash::FxHashSet;

use super::block::{Block, StateSet};
use crate::commands::{blocks::state_java_id, tags};

/// Java's name of `b`; `None` for a mod's block.
fn java_id(b: Block) -> Option<&'static str> {
    state_java_id(b).filter(|id| !id.contains(':'))
}

/// The states of the blocks in the built-in block tag `tag`. `other` answers
/// for a mod's block.
fn tagged(tag: &str, other: fn(Block) -> bool) -> StateSet {
    let ids: FxHashSet<String> = tags::builtin_tag_ids("block", tag).into_iter().collect();
    StateSet::of(|b| java_id(b).map_or_else(|| other(b), |id| ids.contains(id)))
}

/// `#washed_away_by_fluids` as Java ships it. A mod's block is washed away
/// if it is drawn as a plant.
#[inline]
pub(super) fn washed(b: Block) -> bool {
    static WASHED: LazyLock<StateSet> =
        LazyLock::new(|| tagged("washed_away_by_fluids", |b| b.kind() == super::block::RenderKind::Cross));
    WASHED.has(b)
}

/// `FallingBlock.isFree`: air, fire, a fluid, or a block registered
/// `replaceable`.
#[inline]
pub fn free(b: Block) -> bool {
    static FREE: LazyLock<StateSet> = LazyLock::new(|| {
        let replaceable = tagged("replaceable", Block::is_replaceable);
        StateSet::of(|b| b == Block::AIR || b.is_fluid() || b.is_fire() || replaceable.has(b))
    });
    FREE.has(b)
}

/// `BlockState.canBeReplaced(DirectionalPlaceContext)` for a falling block,
/// whose context holds an empty stack: only one layer of snow gives way
/// (`SnowLayerBlock`), a vine while a side is bare (`VineBlock`), and a
/// sculk vein always (`MultifaceBlock`).
#[inline]
pub fn gives_way(b: Block) -> bool {
    static GIVES_WAY: LazyLock<StateSet> = LazyLock::new(|| {
        StateSet::of(|b| match java_id(b) {
            Some("snow" | "vine") => b.is_replaceable(),
            Some("sculk_vein") => true,
            _ => free(b),
        })
    });
    GIVES_WAY.has(b)
}

/// `BlockBehaviour.canBeReplaced(state, fluid)`, which only the End's portal
/// and gateway override.
#[inline]
pub(super) fn takes_fluid(b: Block) -> bool {
    static TAKES: LazyLock<StateSet> = LazyLock::new(|| {
        StateSet::of(|b| {
            !matches!(b, Block::END_PORTAL | Block::END_GATEWAY) && (free(b) || !super::solid::is_solid(b))
        })
    });
    TAKES.has(b)
}

#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod tests;
