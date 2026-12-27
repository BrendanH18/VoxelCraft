//! v1.2 Track 6 (BLD-05c): bells' attachments (Java 26.3 `BellBlock`,
//! `BellAttachType`).
//!
//! The game's bells 949..=952 are Java's `attachment=floor` in each facing
//! (`Facing::ALL` order). States 31776..=31787, from Track 6's reservation
//! 31776–31903, add `ceiling`, `single_wall` and `double_wall`:
//! `31776 + (attachment - 1) * 4 + facing`. Each answers every property
//! question as the floor bell of its facing (name, drops, hardness, tool,
//! POI, ringing), with its own shapes, model frame, placement and survival:
//!
//! - **Shapes** (`getShape`, `getCollisionShape`): the bell
//!   (`column(6, 6, 13)` and `column(8, 4, 6)`) with the ceiling's
//!   `column(2, 13, 16)`, the single wall's `boxZ(2, 13, 15, 0, 13)` turned
//!   to its facing (toward its wall) or the double wall's `column(2, 16, 13,
//!   15)` along its facing's axis; a floor bell's is `cube(16, 16, 8)`
//!   across its facing's axis (the game's floor bells took their model's
//!   boxes before).
//! - **Placement** (`getStateForPlacement`): a click on a block's underside
//!   hangs it from the ceiling, on a top the floor, facing the player's
//!   horizontal direction; on a side it faces the clicked block, between
//!   walls when the opposite neighbour's face is sturdy too, else on that
//!   wall, else on the floor (a sturdy top below) or from the ceiling.
//! - **Survival** (`updateShape`, `canSurvive`): a ceiling bell needs
//!   `canSupportCenter` above, a floor or wall bell a sturdy face toward it;
//!   a double-wall bell losing a wall becomes a single-wall bell on the
//!   other, and a single-wall bell gaining the opposite wall a double-wall
//!   one.
//! - **Ringing** (`isProperHit`): side faces below the beam (0.8124); a
//!   floor bell on its facing's axis, a wall bell across it, a ceiling bell
//!   on any side.

use super::block::{Block, Facing};
use super::shape::{Box16, Boxes};
use glam::IVec3;

pub const FIRST: u16 = 31776;
pub const LAST: u16 = FIRST + 11;
const _: () = assert!(FIRST >= 31776 && LAST <= 31903, "Track 6's reservation is 31776-31903");

/// The game's floor bells (`attachment=floor`), one per facing.
const FLOOR_FIRST: u16 = 949;

/// Java's `BellAttachType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attach {
    Floor,
    Ceiling,
    SingleWall,
    DoubleWall,
}

impl Attach {
    pub const ALL: [Attach; 4] = [Attach::Floor, Attach::Ceiling, Attach::SingleWall, Attach::DoubleWall];
}

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// A bell's attachment and facing, or `None` for anything else.
pub fn decode(b: Block) -> Option<(Attach, Facing)> {
    let id = b.0;
    if (FLOOR_FIRST..FLOOR_FIRST + 4).contains(&id) {
        return Some((Attach::Floor, Facing::ALL[usize::from(id - FLOOR_FIRST)]));
    }
    if !owns(id) {
        return None;
    }
    let i = id - FIRST;
    Some((Attach::ALL[usize::from(i / 4 + 1)], Facing::ALL[usize::from(i % 4)]))
}

/// The bell state with this attachment and facing.
pub const fn state(attach: Attach, facing: Facing) -> Block {
    let f = facing as u16;
    match attach {
        Attach::Floor => Block(FLOOR_FIRST + f),
        Attach::Ceiling => Block(FIRST + f),
        Attach::SingleWall => Block(FIRST + 4 + f),
        Attach::DoubleWall => Block(FIRST + 8 + f),
    }
}

/// The floor bell a hung state answers property questions as.
pub const fn alias(id: u16) -> Option<u16> {
    if owns(id) { Some(FLOOR_FIRST + (id - FIRST) % 4) } else { None }
}

/// `with_facing` for a hung bell: the same attachment turned.
pub fn with_facing(b: Block, facing: Facing) -> Option<Block> {
    match decode(b)? {
        (Attach::Floor, _) => None,
        (attach, _) => Some(state(attach, facing)),
    }
}

const fn b16(min: [u8; 3], max: [u8; 3]) -> Box16 {
    Box16 { min, max }
}

/// The frame's bar Java's hung models draw (`bell_ceiling`, `bell_wall`,
/// `bell_between_walls`), turned to the facing: also its share of the
/// shapes.
fn bar(attach: Attach, facing: Facing) -> Option<Box16> {
    Some(match attach {
        Attach::Floor => return None,
        Attach::Ceiling => b16([7, 13, 7], [9, 16, 9]),
        // `boxZ(2, 13, 15, 0, 13)` facing north (its wall north); a south
        // facing is that turned twice.
        Attach::SingleWall => b16([7, 13, 3], [9, 15, 16]).turned(facing),
        Attach::DoubleWall => b16([7, 13, 0], [9, 15, 16]).turned(facing),
    })
}

/// A hung bell's model boxes: its frame's bar (drawn from Java's baked
/// faces, `mesh::java_uv`), then the body and lip the game draws for every
/// bell (`shape`'s floor bell; [`super::bell::is_body`]).
pub fn model_boxes(b: Block) -> Option<Boxes> {
    let (attach, facing) = decode(b)?;
    let bar = bar(attach, facing)?;
    let mut out = Boxes::from_box(bar);
    // v1.3 Track 3 (BLD-05c): Java `BellModel` body and lip (y 4–13).
    out.push(b16([5, 6, 5], [11, 13, 11]).turned(facing));
    out.push(b16([4, 4, 4], [12, 6, 12]).turned(facing));
    Some(out)
}

/// A bell's outline and collision (`getShape`, `getCollisionShape`): a
/// floor bell's `cube(16, 16, 8)` across its facing's axis, a hung bell's
/// body and bar.
pub fn shape(b: Block) -> Option<Boxes> {
    let (attach, facing) = decode(b)?;
    let Some(bar) = bar(attach, facing) else {
        return Some(Boxes::from_box(b16([0, 0, 4], [16, 16, 12]).turned(facing)));
    };
    let mut out = Boxes::from_box(b16([5, 6, 5], [11, 13, 11]));
    out.push(b16([4, 4, 4], [12, 6, 12]));
    out.push(bar);
    Some(out)
}

/// `BellBlock.getConnectedDirection(state).getOpposite()`: the way to what
/// holds the bell (for a double-wall bell, its facing's side).
fn support_direction(attach: Attach, facing: Facing) -> IVec3 {
    match attach {
        Attach::Floor => IVec3::NEG_Y,
        Attach::Ceiling => IVec3::Y,
        Attach::SingleWall | Attach::DoubleWall => facing.offset(),
    }
}

/// `BellBlock.canSurvive`.
fn survives(get: &impl Fn(IVec3) -> Option<Block>, at: IVec3, attach: Attach, facing: Facing) -> bool {
    let d = support_direction(attach, facing);
    let Some(n) = get(at + d) else { return true };
    if d == IVec3::Y {
        super::mount_states::supports_center(n, IVec3::NEG_Y)
    } else {
        super::mount_states::face_sturdy(n, -d)
    }
}

/// `BellBlock.getStateForPlacement` for the bell item: `None` if `raw`
/// isn't a bell, `Some(None)` when no attachment holds.
pub fn placed(
    raw: Block,
    ctx: &crate::session::placement::PlaceContext,
    get: impl Fn(IVec3) -> Option<Block>,
) -> Option<Option<Block>> {
    if raw.base() != Block::BELL {
        return None;
    }
    let at = ctx.at;
    let sturdy = |d: IVec3| get(at + d).is_some_and(|n| super::mount_states::face_sturdy(n, -d));
    if ctx.face.y != 0 {
        let attach = if ctx.face.y < 0 { Attach::Ceiling } else { Attach::Floor };
        return Some(survives(&get, at, attach, ctx.facing).then(|| state(attach, ctx.facing)));
    }
    let Some(facing) = Facing::from_offset(-ctx.face) else { return Some(None) };
    let double = sturdy(facing.offset()) && sturdy(-facing.offset());
    let attach = if double { Attach::DoubleWall } else { Attach::SingleWall };
    if survives(&get, at, attach, facing) {
        return Some(Some(state(attach, facing)));
    }
    let attach = if sturdy(IVec3::NEG_Y) { Attach::Floor } else { Attach::Ceiling };
    Some(survives(&get, at, attach, facing).then(|| state(attach, facing)))
}

/// `BellBlock.updateShape` for the bell `b` at `at` after its neighbour
/// toward `d` changed: `None` to break it, else its state (perhaps the
/// same).
pub fn updated(b: Block, at: IVec3, d: IVec3, get: impl Fn(IVec3) -> Option<Block>) -> Option<Block> {
    let Some((attach, facing)) = decode(b) else { return Some(b) };
    if d == support_direction(attach, facing) && attach != Attach::DoubleWall && !survives(&get, at, attach, facing) {
        return None;
    }
    if d.y == 0 && d.x.abs() + d.z.abs() == 1 && (d == facing.offset() || d == -facing.offset()) {
        let neighbour = get(at + d);
        // Java asks for the neighbour's face on the far side
        // (`isFaceSturdy(level, neighbourPos, directionToNeighbour)`); a
        // full block's are the same.
        let sturdy = neighbour.is_none_or(|n| super::mount_states::face_sturdy(n, d));
        if attach == Attach::DoubleWall && !sturdy {
            let other = Facing::from_offset(-d)?;
            return Some(state(Attach::SingleWall, other));
        }
        // `connectedDirection.getOpposite() == directionToNeighbour` with
        // the neighbour sturdy on the bell's facing: the wall behind it.
        if attach == Attach::SingleWall
            && d == -facing.offset()
            && neighbour.is_some_and(|n| super::mount_states::face_sturdy(n, facing.offset()))
        {
            return Some(state(Attach::DoubleWall, facing));
        }
    }
    Some(b)
}

/// `BellBlock.isProperHit`: whether a hit on the `face` side (its outward
/// normal) at `y` (0..1 up the cell) rings a bell in this state.
pub fn proper_hit(b: Block, face: IVec3, y: f64) -> bool {
    if face == IVec3::ZERO || face.y != 0 || y > 0.812_399_983_406_066_9 {
        return false;
    }
    let Some((attach, facing)) = decode(b) else { return false };
    let same_axis = (face.x != 0) == facing.along_x();
    match attach {
        Attach::Floor => same_axis,
        Attach::SingleWall | Attach::DoubleWall => !same_axis,
        Attach::Ceiling => true,
    }
}

#[cfg(test)]
mod tests;
