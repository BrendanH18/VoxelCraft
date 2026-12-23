//! v1.14 Track 1 (BLD-01b, BLD-05a): pillars on their side and open barrels,
//! blocks that only had one of the states Java 26.4.1 gives them.
//!
//! States of Track 1's reservation 32550–32611:
//!
//! | Id | State |
//! | --- | --- |
//! | 32558, 32559 | deepslate along x and z (`RotatedPillarBlock.AXIS`) |
//! | 32560, 32561 | muddy mangrove roots along x and z |
//! | 32562..=32567 | open barrel (`BarrelBlock.OPEN`) facing south, north, east, west, up, down |
//!
//! The upright pillars and the shut barrels keep their ids. A turned state
//! answers every property question but its faces and its own state as the
//! one it was turned or opened from ([`alias`]).

use super::block::{Block, Facing, tex};
use super::overworld_blocks::{MUDDY_MANGROVE_ROOTS, t as ob};
use super::village_blocks::{BARREL_DOWN, BARREL_UP};
use glam::IVec3;

const PILLARS: u16 = 32558;
const BARRELS: u16 = 32562;
const LAST: u16 = BARRELS + 5;
const _: () = assert!(LAST == 32567, "Track 1's reservation is 32550-32611");

/// The texture layers of Track 1 (5670–5679 reserved): the stems the petals'
/// model stands on, and the pillars' ends and turned sides.
pub mod t {
    pub const FIRST: u16 = 5670;
    /// `#stem` of pink petals and of wildflowers.
    pub const PINK_PETALS_STEM: u16 = FIRST;
    pub const WILDFLOWERS_STEM: u16 = FIRST + 1;
    /// Deepslate's cut end.
    pub const DEEPSLATE_TOP: u16 = FIRST + 2;
    /// The sides as Java's `cube_column_horizontal` turns them: the grain
    /// runs across.
    pub const DEEPSLATE_TURNED: u16 = FIRST + 3;
    pub const MUDDY_ROOTS_TURNED: u16 = FIRST + 4;
    pub const BARREL_TURNED: u16 = FIRST + 5;
    pub const END: u16 = FIRST + 6;
}

/// The pillar `id` lies on its side as, and its axis (1 x, 2 z).
const fn pillar(id: u16) -> Option<(Block, u16)> {
    if id < PILLARS || id >= BARRELS {
        return None;
    }
    let i = id - PILLARS;
    Some((if i < 2 { Block::DEEPSLATE } else { MUDDY_MANGROVE_ROOTS }, i % 2 + 1))
}

/// The axis (0 y, 1 x, 2 z) of deepslate or muddy mangrove roots.
pub const fn axis(b: Block) -> Option<u16> {
    match pillar(b.0) {
        Some((_, axis)) => Some(axis),
        None if b.0 == Block::DEEPSLATE.0 || b.0 == MUDDY_MANGROVE_ROOTS.0 => Some(0),
        None => None,
    }
}

/// Deepslate or muddy mangrove roots along `axis` (0 y, 1 x, 2 z).
pub const fn along(upright: Block, axis: u16) -> Block {
    let first = if upright.0 == Block::DEEPSLATE.0 { PILLARS } else { PILLARS + 2 };
    if axis == 0 { upright } else { Block(first + axis - 1) }
}

/// `b` upright and shut: for the rules that name a block and not one of its
/// states.
pub fn plain(b: Block) -> Block {
    alias(b.0).map_or(b, Block)
}

/// `RotatedPillarBlock.getStateForPlacement`: along the clicked face's axis.
pub fn placed(block: Block, normal: IVec3) -> Block {
    if axis(block) != Some(0) {
        return block;
    }
    along(
        block,
        if normal.x != 0 {
            1
        } else if normal.z != 0 {
            2
        } else {
            0
        },
    )
}

/// The shut barrel of each facing, in the order of the open ones.
const SHUT: [Block; 6] = [Block::BARREL, Block(906), Block(907), Block(908), BARREL_UP, BARREL_DOWN];

/// Whether a barrel is open, and which way it faces; `None` for other
/// blocks.
pub fn barrel(b: Block) -> Option<(bool, IVec3)> {
    let open = b.0 >= BARRELS && b.0 <= LAST;
    let i = if open { usize::from(b.0 - BARRELS) } else { SHUT.iter().position(|&s| s == b)? };
    let facing = match i {
        4 => IVec3::Y,
        5 => IVec3::NEG_Y,
        i => Facing::ALL[i].offset(),
    };
    Some((open, facing))
}

/// The barrel `b` with its lid open or shut; `None` for other blocks.
pub fn barrel_with(b: Block, open: bool) -> Option<Block> {
    let i = match b.0.checked_sub(BARRELS) {
        Some(i) if i < 6 => usize::from(i),
        _ => SHUT.iter().position(|&s| s == b)?,
    };
    Some(if open { Block(BARRELS + i as u16) } else { SHUT[i] })
}

/// The state a turned one shares its properties with.
pub const fn alias(id: u16) -> Option<u16> {
    match pillar(id) {
        Some((upright, _)) => Some(upright.0),
        None if id >= BARRELS && id <= LAST => Some(SHUT[(id - BARRELS) as usize].0),
        None => None,
    }
}

/// The faces of a turned state: a pillar's ends on its axis and its sides
/// with their grain along it (`cube_column_horizontal`), a barrel's own
/// with the open top at its front (`barrel_open`).
pub const fn faces(id: u16) -> Option<[u16; 6]> {
    if let Some((upright, axis)) = pillar(id) {
        return Some(if upright.0 == Block::DEEPSLATE.0 {
            super::block::pillar_tex(axis, tex::DEEPSLATE, t::DEEPSLATE_TURNED, t::DEEPSLATE_TOP)
        } else {
            super::block::pillar_tex(axis, ob::MUDDY_ROOTS_SIDE, t::MUDDY_ROOTS_TURNED, ob::MUDDY_ROOTS_TOP)
        });
    }
    if id < BARRELS || id > LAST {
        return None;
    }
    let i = (id - BARRELS) as usize;
    let mut faces = super::block::make(SHUT[i].0).tex;
    let front = match i {
        4 => 2,
        5 => 3,
        i => Facing::ALL[i].face(),
    };
    faces[front] = super::lids::BARREL_OPEN_TEX;
    Some(faces)
}

/// `with_facing`: a pillar has no facing and stays as it lies; an open
/// barrel turns and stays open.
pub fn with_facing(b: Block, facing: Facing) -> Option<Block> {
    match pillar(b.0) {
        Some(_) => Some(b),
        None if b.0 >= BARRELS && b.0 <= LAST => barrel_with(Block::BARREL.with_facing(facing), true),
        None => None,
    }
}

#[cfg(test)]
mod tests;
