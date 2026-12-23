//! v1.14 Track 1 (BLD-04e): torches and soul torches on walls (Java 26.4.1
//! `WallTorchBlock`, whose item is `StandingAndWallBlockItem`).
//!
//! States 32550..=32557 of Track 1's reservation 32550–32611, each four in
//! north, east, south, west order, so a name alone gives Java's default
//! state (facing north):
//!
//! | Id | State |
//! | --- | --- |
//! | 32550..=32553 | wall torch, `facing` (away from its wall) |
//! | 32554..=32557 | soul wall torch, `facing` |
//!
//! A wall torch is registered under its own name and draws and stands by its
//! own rules, and answers every other property question as the standing torch
//! of its kind: `BlockBehaviour.Properties.wallVariant` gives Java's the
//! standing torch's loot table and name, and both take its properties (no
//! collision, broken at once, light 14 or 10, `SoundType.WOOD`,
//! `PushReaction.POPPED`).
//!
//! Generated structures still stand their torches up: the game's structure
//! templates name `torch` alone, and a world that exists must not change.

use super::block::{Block, Facing, RenderKind, tex};
use super::nether_biome_blocks::SOUL_TORCH;
use super::shape::{Box16, Boxes};
use super::{World, mount_states as ms};
use crate::session::placement::PlaceContext;
use glam::{DVec3, IVec3};

pub const FIRST: u16 = 32550;
pub const SOUL_FIRST: u16 = FIRST + 4;
pub const LAST: u16 = SOUL_FIRST + 3;
const _: () = assert!(FIRST == 32550 && LAST < 32558, "Track 1's reservation is 32550-32611");

/// The facing order of every state of this track: Java's default first.
pub const FACINGS: [Facing; 4] = [Facing::North, Facing::East, Facing::South, Facing::West];

/// Where `facing` stands in [`FACINGS`].
pub const fn facing_index(facing: Facing) -> u16 {
    match facing {
        Facing::North => 0,
        Facing::East => 1,
        Facing::South => 2,
        Facing::West => 3,
    }
}

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// Whether a wall torch burns soul fire, and its facing (away from its
/// wall); `None` for anything else.
pub const fn state(b: Block) -> Option<(bool, Facing)> {
    if !owns(b.0) {
        return None;
    }
    let i = b.0 - FIRST;
    Some((i >= 4, FACINGS[(i % 4) as usize]))
}

/// The wall torch on the wall behind `facing`.
pub const fn block(soul: bool, facing: Facing) -> Block {
    Block(if soul { SOUL_FIRST } else { FIRST } + facing_index(facing))
}

/// A torch or soul torch, on the floor or a wall.
pub const fn is_torch(b: Block) -> bool {
    owns(b.0) || b.0 == Block::TORCH.0 || b.0 == SOUL_TORCH.0
}

/// The standing torch a wall torch shares its properties and item with.
pub const fn alias(id: u16) -> Option<u16> {
    if !owns(id) {
        return None;
    }
    Some(if id >= SOUL_FIRST { SOUL_TORCH.0 } else { Block::TORCH.0 })
}

/// `lightLevel`: 14, and soul fire's 10.
pub const fn emission(id: u16) -> u8 {
    if id >= SOUL_FIRST { 10 } else { 14 }
}

pub const fn registry(id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    if id >= SOUL_FIRST {
        ("soul wall torch", RenderKind::Shaped, [tex::SOUL_TORCH; 6])
    } else {
        ("wall torch", RenderKind::Shaped, [tex::TORCH; 6])
    }
}

/// `with_facing` for a wall torch: the same torch turned.
pub const fn with_facing(b: Block, facing: Facing) -> Option<Block> {
    match state(b) {
        Some((soul, _)) => Some(block(soul, facing)),
        None => None,
    }
}

/// `StandingAndWallBlockItem.getPlacementState` for the torch and soul torch
/// items: the first look direction (never up) whose state survives, down for
/// the standing torch and any side for the wall torch. The wall torch itself
/// is the first horizontal look direction with a sturdy wall
/// (`WallTorchBlock.getStateForPlacement`). `None` if `raw` is neither item,
/// `Some(None)` when nothing holds it.
pub fn placed(raw: Block, ctx: &PlaceContext, get: impl Fn(IVec3) -> Option<Block>) -> Option<Option<Block>> {
    let soul = match raw {
        Block::TORCH => false,
        SOUL_TORCH => true,
        _ => return None,
    };
    let nearest = ms::context_looking(ctx);
    let wall = nearest.iter().filter(|d| d.y == 0).find_map(|&d| {
        let facing = Facing::from_offset(d)?.opposite();
        get(ctx.at + d).is_some_and(|b| ms::face_sturdy(b, -d)).then_some(facing)
    });
    let standing = get(ctx.at - IVec3::Y).is_some_and(|b| ms::supports_center(b, IVec3::Y));
    Some(nearest.iter().find_map(|&d| match d.y {
        1 => None,
        -1 => standing.then_some(raw),
        _ => wall.map(|f| block(soul, f)),
    }))
}

const fn b16(min: [u8; 3], max: [u8; 3]) -> Box16 {
    Box16 { min, max }
}

/// The boxes that stand in for the tilted model where only boxes are drawn
/// (the block-breaking overlay): the stick against the wall and its head, as
/// the copper and redstone wall torches have.
pub fn boxes(b: Block) -> Option<Boxes> {
    let (_, facing) = state(b)?;
    let mut out = Boxes::from_box(b16([7, 3, 1], [9, 11, 3]).turned(facing));
    out.push(b16([6, 10, 0], [10, 13, 4]).turned(facing));
    Some(out)
}

/// `WallTorchBlock.getShape` on whole pixels; the crosshair and the drawn
/// outline take its half pixels ([`super::offset::wall_torch_outline`]).
pub fn outline(b: Block) -> Option<Boxes> {
    state(b).map(|(_, facing)| Boxes::from_box(b16([5, 3, 0], [11, 13, 5]).turned(facing)))
}

/// Where a torch's flame and smoke start, from its cell's corner:
/// `TorchBlock.animateTick`'s 0.7 up its middle, and for a torch on a wall
/// `WallTorchBlock.animateTick`'s 0.22 higher and 0.27 nearer the wall, the
/// tip of the tilted model.
pub fn flame_place(wall_facing: Option<Facing>) -> DVec3 {
    let middle = DVec3::new(0.5, 0.7, 0.5);
    match wall_facing {
        Some(f) => middle + f.opposite().offset().as_dvec3() * 0.27 + DVec3::Y * 0.22,
        None => middle,
    }
}

impl World {
    /// `WallTorchBlock.updateShape`: a torch on a side of `p` breaks, with
    /// its drop, once `p` no longer holds it.
    pub(super) fn drop_unsupported_wall_torches(&mut self, p: IVec3) {
        for f in Facing::ALL {
            let at = p + f.offset();
            let Some(torch) = self.get_block(at).filter(|&t| state(t).is_some_and(|(_, facing)| facing == f)) else {
                continue;
            };
            if self.get_block(p).is_some_and(|wall| ms::face_sturdy(wall, f.offset())) {
                continue;
            }
            self.edit(at, Block::AIR, true);
            self.spill_block(at, torch);
            self.post_destroyed(at, torch);
            self.destroy_effects(at, torch);
        }
    }
}

#[cfg(test)]
mod tests;
