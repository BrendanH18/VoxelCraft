//! Map-making blocks (Java 26.4.1). The invisible blocks have real states,
//! outlines and item sprites even though they draw no terrain geometry.

use super::block::{Block, Facing, RenderKind};
use super::crafter::{NORTH_UP, ORIENTATIONS, front_and_top, orientation_of};
use glam::IVec3;

pub const FIRST: u16 = 32704;
const LIGHT_START: u16 = FIRST + 2;
const STRUCTURE_START: u16 = LIGHT_START + 32 + 1;
const JIGSAW_START: u16 = STRUCTURE_START + 4;
pub const LAST: u16 = JIGSAW_START + ORIENTATIONS.len() as u16 - 1;
const _: () = assert!(LAST == 32754);
const MODES: [&str; 4] = ["save", "load", "corner", "data"];

/// Appended after the v1.9 potions, before any mod's items.
pub const PALETTE: [Block; 5] =
    [Block::BARRIER, Block::LIGHT, Block::STRUCTURE_VOID, Block::STRUCTURE_BLOCK, Block::JIGSAW];

impl Block {
    pub const BARRIER: Block = Block(FIRST);
    pub const LIGHT: Block = Block(LIGHT_START + 15);
    pub const STRUCTURE_VOID: Block = Block(STRUCTURE_START - 1);
    pub const STRUCTURE_BLOCK: Block = Block(STRUCTURE_START + 1);
    pub const JIGSAW: Block = Block(JIGSAW_START + NORTH_UP as u16);

    pub const fn is_barrier(self) -> bool {
        self.0 >= FIRST && self.0 < LIGHT_START
    }

    pub const fn is_light(self) -> bool {
        self.0 >= LIGHT_START && self.0 < Self::STRUCTURE_VOID.0
    }

    pub const fn is_structure_block(self) -> bool {
        self.0 >= STRUCTURE_START && self.0 < JIGSAW_START
    }

    pub const fn is_jigsaw(self) -> bool {
        self.0 >= JIGSAW_START && self.0 <= LAST
    }

    /// `GameMasterBlock`: only Creative operators can place or break one.
    pub fn is_game_master_block(self) -> bool {
        super::command_block::owns(self.0) || self.is_structure_block() || self.is_jigsaw()
    }

    pub const fn light_level(self) -> Option<u8> {
        if self.is_light() { Some(((self.0 - LIGHT_START) % 16) as u8) } else { None }
    }

    /// Cycle within the dry or wet set, preserving the water.
    pub fn next_light(self) -> Option<Block> {
        self.light_level().map(|level| if level == 15 { Block(self.0 - 15) } else { Block(self.0 + 1) })
    }
}

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

pub const fn base(b: Block) -> Option<Block> {
    if b.is_barrier() {
        Some(Block::BARRIER)
    } else if b.is_light() {
        Some(Block::LIGHT)
    } else if b.is_structure_block() {
        Some(Block::STRUCTURE_BLOCK)
    } else if b.is_jigsaw() {
        Some(Block::JIGSAW)
    } else {
        None
    }
}

pub const fn water_pair(id: u16) -> Option<(u16, bool)> {
    if Block(id).is_barrier() {
        Some((id ^ 1, id != FIRST))
    } else if Block(id).is_light() {
        let wet = id > Block::LIGHT.0;
        Some((if wet { id - 16 } else { id + 16 }, wet))
    } else {
        None
    }
}

/// Mode and orientation in Java's state codec.
pub fn property(b: Block) -> Option<(&'static str, &'static str)> {
    if b.is_structure_block() {
        Some(("mode", MODES[(b.0 - STRUCTURE_START) as usize]))
    } else if b.is_jigsaw() {
        Some(("orientation", ORIENTATIONS[(b.0 - JIGSAW_START) as usize]))
    } else {
        None
    }
}

/// `JigsawBlock.getStateForPlacement`. Like the crafter, a jigsaw uses
/// `FrontAndTop`, but its front is the clicked face.
pub fn placed_jigsaw(face: IVec3, horizontal: Facing) -> Block {
    let top = if face.y == 0 { IVec3::Y } else { horizontal.opposite().offset() };
    Block(JIGSAW_START + u16::from(orientation_of(face, top).unwrap_or(NORTH_UP)))
}

pub mod t {
    pub const BARRIER: u16 = 5705;
    pub const VOID: u16 = BARRIER + 1;
    pub const LIGHT: u16 = VOID + 1;
    pub const STRUCTURE: u16 = LIGHT + 16;
    pub const FRONT: u16 = STRUCTURE + 4;
    pub const BACK: u16 = FRONT + 1;
    pub const TOP: u16 = BACK + 1;
    pub const SIDE: u16 = TOP + 1;
    pub const END: u16 = SIDE + 1;
    const _: () = assert!(END <= 5737);
}

/// Front, back and top have distinct markings. The other three faces
/// share a rotationally symmetric plate.
const fn jigsaw_faces(orientation: u8) -> [u16; 6] {
    const fn face(v: IVec3) -> usize {
        match (v.x, v.y, v.z) {
            (1, _, _) => 0,
            (-1, _, _) => 1,
            (_, 1, _) => 2,
            (_, -1, _) => 3,
            (_, _, 1) => 4,
            _ => 5,
        }
    }
    let (front, top) = front_and_top(orientation);
    let mut faces = [t::SIDE; 6];
    faces[face(front)] = t::FRONT;
    faces[face(front) ^ 1] = t::BACK;
    faces[face(top)] = t::TOP;
    faces
}

pub const fn registry(id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    use RenderKind::{Opaque, Undrawn};
    let b = Block(id);
    if b.is_barrier() {
        ("barrier", Undrawn, [t::BARRIER; 6])
    } else if let Some(level) = b.light_level() {
        ("light", Undrawn, [t::LIGHT + level as u16; 6])
    } else if id == Block::STRUCTURE_VOID.0 {
        ("structure void", Undrawn, [t::VOID; 6])
    } else if b.is_structure_block() {
        ("structure block", Opaque, [t::STRUCTURE + (id - STRUCTURE_START); 6])
    } else {
        ("jigsaw", Opaque, jigsaw_faces((id - JIGSAW_START) as u8))
    }
}
