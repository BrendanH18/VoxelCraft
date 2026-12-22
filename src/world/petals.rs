//! v1.14 Track 1 (BLD-01c): the turned and counted states of pink petals,
//! wildflowers and leaf litter (Java 26.4.1 `FlowerBedBlock`,
//! `LeafLitterBlock` and the `SegmentableBlock` they share).
//!
//! The states that existed keep their meaning and their ids: wildflowers
//! and leaf litter of each amount face north, and pink petals (2029) are
//! the full bed of four facing north, which is what worlds generate. The
//! others are in Track 1's reservation 32550–32611:
//!
//! | Id | State |
//! | --- | --- |
//! | 32568..=32579 | leaf litter, `facing` east, south, west × `segment_amount` 1–4 |
//! | 32580..=32591 | wildflowers, `facing` east, south, west × `flower_amount` 1–4 |
//! | 32592..=32594 | pink petals facing north, `flower_amount` 1–3 |
//! | 32595..=32606 | pink petals, `facing` east, south, west × `flower_amount` 1–4 |
//!
//! A new state answers name, drops, sound, mining and tint questions as the
//! state it was turned or thinned from ([`alias`]).

use super::biome_plants::{LEAF_LITTER, WILDFLOWERS};
use super::block::{Block, Facing};
use super::overworld_blocks::{self as ob, PINK_PETALS};
use super::shape::{Box16, Boxes};
use super::wall_torches::{FACINGS, facing_index};
use crate::datapack::game_tags::{self, BlockTag};

const LITTER_TURNED: u16 = 32568;
const FLOWERS_TURNED: u16 = LITTER_TURNED + 12;
const PINK_NORTH: u16 = FLOWERS_TURNED + 12;
const PINK_TURNED: u16 = PINK_NORTH + 3;
pub const LAST: u16 = PINK_TURNED + 11;
const _: () = assert!(LAST == 32606, "Track 1's reservation is 32550-32611");

/// `SegmentableBlock.MAX_SEGMENT`.
pub const MAX: u8 = 4;

/// One bed: which of [`LEAF_LITTER`], [`WILDFLOWERS`] and
/// [`PINK_PETALS`] it is, which way it faces and how many segments it has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Petals {
    pub family: Block,
    pub facing: Facing,
    pub amount: u8,
}

/// The bed `b` is; `None` for other blocks.
pub const fn state(b: Block) -> Option<Petals> {
    let (family, i) = match b.0 {
        // The older states face north.
        9984..=9987 => (LEAF_LITTER, b.0 - LEAF_LITTER.0),
        10000..=10003 => (WILDFLOWERS, b.0 - WILDFLOWERS.0),
        2029 => (PINK_PETALS, 3),
        LITTER_TURNED..FLOWERS_TURNED => (LEAF_LITTER, b.0 - LITTER_TURNED + 4),
        FLOWERS_TURNED..PINK_NORTH => (WILDFLOWERS, b.0 - FLOWERS_TURNED + 4),
        PINK_NORTH..PINK_TURNED => (PINK_PETALS, b.0 - PINK_NORTH),
        PINK_TURNED..=LAST => (PINK_PETALS, b.0 - PINK_TURNED + 4),
        _ => return None,
    };
    Some(Petals { family, facing: FACINGS[(i / 4) as usize], amount: (i % 4) as u8 + 1 })
}

/// The bed of `family` facing `facing` with `amount` segments (clamped to
/// 1–4).
pub const fn block(family: Block, facing: Facing, amount: u8) -> Block {
    let n = if amount < 1 {
        0
    } else if amount > MAX {
        MAX - 1
    } else {
        amount - 1
    } as u16;
    let turned = facing_index(facing);
    Block(match (family.0, turned) {
        (2029, 0) if n == 3 => PINK_PETALS.0,
        (2029, 0) => PINK_NORTH + n,
        (2029, f) => PINK_TURNED + (f - 1) * 4 + n,
        (_, 0) => family.0 + n,
        (_, f) if family.0 == LEAF_LITTER.0 => LITTER_TURNED + (f - 1) * 4 + n,
        (_, f) => FLOWERS_TURNED + (f - 1) * 4 + n,
    })
}

/// The older state a new one shares its properties with: the north bed of
/// its amount, or the full bed of pink petals.
pub const fn alias(id: u16) -> Option<u16> {
    if id < LITTER_TURNED || id > LAST {
        return None;
    }
    match state(Block(id)) {
        Some(p) if p.family.0 == PINK_PETALS.0 => Some(PINK_PETALS.0),
        Some(p) => Some(block(p.family, Facing::North, p.amount).0),
        None => None,
    }
}

/// `with_facing` for a bed: the same bed turned.
pub const fn with_facing(b: Block, facing: Facing) -> Option<Block> {
    match state(b) {
        Some(p) => Some(block(p.family, facing, p.amount)),
        None => None,
    }
}

/// Java's default state of a block named without properties. Pink petals'
/// first state is the full bed worlds have; their default is one segment.
pub(crate) fn command_default(b: Block) -> Block {
    if b == PINK_PETALS { block(b, Facing::North, 1) } else { b }
}

/// `SegmentableBlock.canBeReplaced`: whether placing `item_block` on a cell
/// that holds `existing` adds a segment to it. A player who holds sneak
/// puts a new bed beside it instead.
pub fn stacks(item_block: Block, existing: Block, sneaking: bool) -> bool {
    !sneaking && state(item_block).zip(state(existing)).is_some_and(|(i, e)| i.family == e.family && e.amount < MAX)
}

/// Whether `existing` is a bed of the kind `item_block` places, which is
/// never replaced by it (`BlockBehaviour.canBeReplaced`), only added to.
pub fn same_kind(item_block: Block, existing: Block) -> bool {
    state(item_block).zip(state(existing)).is_some_and(|(i, e)| i.family == e.family)
}

/// `SegmentableBlock.getStateForPlacement`: one more segment on a bed of
/// the same kind, which keeps its facing, else a bed of one facing the
/// player (`toward`). `None` if `item_block` is no bed.
pub fn placed(item_block: Block, existing: Block, toward: Facing) -> Option<Block> {
    let item = state(item_block)?;
    Some(match state(existing) {
        Some(e) if e.family == item.family => block(e.family, e.facing, (e.amount + 1).min(MAX)),
        _ => block(item.family, toward, 1),
    })
}

/// Whether a player can put the bed `b` down on `below`: vegetation's
/// ground for the flowers (`VegetationBlock.mayPlaceOn`,
/// `#supports_vegetation`), a full face for leaf litter
/// (`LeafLitterBlock.canSurvive`). Beds that are already there stand by
/// [`Block::can_stay_on`], which world generation also asks.
pub fn may_place_on(b: Block, below: Block) -> Option<bool> {
    let p = state(b)?;
    Some(if p.family == LEAF_LITTER {
        super::mount_states::face_sturdy(below, glam::IVec3::Y)
    } else {
        game_tags::block(BlockTag::SupportsVegetation, below).unwrap_or_else(|| ob::dirt_like(below))
    })
}

/// The shapes of `SegmentableBlock.getShapeCalculator`: a quadrant for one
/// segment, half the cell for two (`singleEncompassing`), the whole cell
/// for three or four, 3 pixels high for flowers and 1 for leaf litter
/// (`getShapeHeight`).
pub fn outline(b: Block) -> Option<Boxes> {
    let p = state(b)?;
    let h = if p.family == LEAF_LITTER { 1 } else { 3 };
    // North's; each segment is the next quadrant counter-clockwise.
    let (lo, hi) = match (p.amount, p.facing) {
        (1, Facing::North) => ([0, 0], [8, 8]),
        (1, Facing::East) => ([8, 0], [16, 8]),
        (1, Facing::South) => ([8, 8], [16, 16]),
        (1, Facing::West) => ([0, 8], [8, 16]),
        (2, Facing::North) => ([0, 0], [8, 16]),
        (2, Facing::East) => ([0, 0], [16, 8]),
        (2, Facing::South) => ([8, 0], [16, 16]),
        (2, Facing::West) => ([0, 8], [16, 16]),
        _ => ([0, 0], [16, 16]),
    };
    Some(Boxes::from_box(Box16 { min: [lo[0], 0, lo[1]], max: [hi[0], h, hi[1]] }))
}

#[cfg(test)]
mod tests;
