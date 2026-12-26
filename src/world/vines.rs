//! v1.2 Track 8 (owner decision 10; UX-01, GEN-02c, PLY-03d): Java 26.3's
//! `VineBlock` with all five of its faces (`up`, `north`, `east`, `south`,
//! `west`): a vine holds any set of them, placing a vine on a vine adds a
//! face, faces go one at a time when their support goes, and random ticks
//! spread vines sideways, up and down under the `spread_vines` rule.
//!
//! A vine's faces are a mask: bit `Facing as u8` for each wall face
//! (south 1, north 2, east 4, west 8, in [`Facing::ALL`] order) and
//! [`UP`] (16) for the face under the block above. The states:
//!
//! - one wall face: the original vines 2054–2057 ([`ob::vine`]);
//! - the up face alone: R7c's ceiling vine 14214 ([`ob::CEILING_VINE`]);
//! - every other non-empty mask: `FIRST + mask`, states 31364–31395 from
//!   Track 8's reservation. The six slots of the masks above (and of the
//!   empty mask) stay unregistered, so 26 states are new.
//!
//! Every vine state answers as the vine for its item, drops, sounds,
//! climbing and fire ([`Block::alias`]); its shape, model and support are
//! its faces'. Saves keep their states: an old vine loads as the same
//! one-face state.

use glam::IVec3;

use super::World;
use super::block::{Block, Facing};
use super::overworld_blocks as ob;

/// `FIRST + mask` for the masks with two or more faces.
pub const FIRST: u16 = 31364;
pub const LAST: u16 = FIRST + 31;
/// The up face's bit.
pub const UP: u8 = 16;
/// Every face.
pub const ALL: u8 = 31;

/// The bit of a wall face.
pub const fn bit(f: Facing) -> u8 {
    1 << f as u8
}

/// The bit of a face by its direction out of the vine's cell (`None` for down).
pub fn bit_toward(d: IVec3) -> Option<u8> {
    if d == IVec3::Y { Some(UP) } else { Facing::from_offset(d).map(bit) }
}

/// One of the new multi-face states.
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST && (id - FIRST).count_ones() >= 2
}

/// The vine state with faces `mask`; `None` for no face (air in Java).
pub const fn vine(mask: u8) -> Option<Block> {
    let mask = mask & ALL;
    match mask {
        0 => None,
        UP => Some(ob::CEILING_VINE),
        m if m.count_ones() == 1 => Some(ob::vine(Facing::ALL[m.trailing_zeros() as usize])),
        m => Some(Block(FIRST + m as u16)),
    }
}

/// The faces of any vine state, `None` for other blocks.
pub const fn faces(b: Block) -> Option<u8> {
    match b.0 {
        2054..=2057 => Some(1 << (b.0 - 2054)),
        14214 => Some(UP),
        id if owns(id) => Some((id - FIRST) as u8),
        _ => None,
    }
}

/// Any vine.
pub const fn is_vine(b: Block) -> bool {
    faces(b).is_some()
}

/// Whether the vine has a face toward `d`.
pub fn has(mask: u8, d: IVec3) -> bool {
    bit_toward(d).is_some_and(|b| mask & b != 0)
}

/// `VineBlock.isAcceptableNeighbour` (`MultifaceBlock.canAttachTo`): the
/// neighbour toward `d` covers its face toward the vine with its support
/// shape or its collision shape. Leaves are the blocks whose support
/// shape is empty and collision shape full.
pub fn acceptable(neighbour: Block, d: IVec3) -> bool {
    neighbour != Block::AIR
        && !neighbour.is_fluid()
        && (super::mount_states::face_sturdy(neighbour, -d) || neighbour.is_leaves())
}

/// `VineBlock.canSupportAtFace` for the vine cell whose neighbours `get`
/// reads (by offset): never down; the neighbour that way; for a wall face
/// also the vine above with the same face.
pub fn can_support_at_face(get: &impl Fn(IVec3) -> Option<Block>, d: IVec3) -> bool {
    if d == IVec3::NEG_Y {
        return false;
    }
    if get(d).is_some_and(|n| acceptable(n, d)) {
        return true;
    }
    if d.y != 0 {
        return false;
    }
    get(IVec3::Y).and_then(faces).is_some_and(|above| has(above, d))
}

/// `VineBlock.getUpdatedState`: the faces of `mask` that still have
/// support (an unloaded neighbour keeps its face).
pub fn updated(mask: u8, get: &impl Fn(IVec3) -> Option<Block>) -> u8 {
    let mut out = mask;
    if mask & UP != 0 && get(IVec3::Y).is_some_and(|above| !acceptable(above, IVec3::Y)) {
        out &= !UP;
    }
    for f in Facing::ALL {
        let d = f.offset();
        if mask & bit(f) == 0 || get(d).is_none() || get(IVec3::Y).is_none() {
            continue;
        }
        if !can_support_at_face(get, d) {
            out &= !bit(f);
        }
    }
    out
}

/// `VineBlock.canSurvive`: some face keeps its support.
pub fn survives(mask: u8, get: &impl Fn(IVec3) -> Option<Block>) -> bool {
    updated(mask, get) != 0
}

/// `VineBlock.canBeReplaced`: a vine cell takes a placement while it has a
/// free face (whatever the held item; a vine with all five faces takes none).
pub fn replaceable(b: Block) -> bool {
    faces(b).is_some_and(|m| m != ALL)
}

/// `VineBlock.getStateForPlacement` for a vine item placed into `at`: the
/// vine already there (or a new one) with the first face, in the order
/// `directions` gives (Java's `getNearestLookingDirections`), that is free
/// and has support. `None` if `raw` isn't the vine; `Some(None)` if no
/// face can take it.
pub fn placed(
    raw: Block,
    at: IVec3,
    directions: [IVec3; 6],
    get: impl Fn(IVec3) -> Option<Block>,
) -> Option<Option<Block>> {
    if raw.canonical() != ob::VINE {
        return None;
    }
    let existing = get(at).and_then(faces).unwrap_or(0);
    let near = |d: IVec3| get(at + d);
    for d in directions {
        let Some(b) = bit_toward(d) else { continue };
        if existing & b == 0 && can_support_at_face(&near, d) {
            return Some(vine(existing | b));
        }
    }
    Some(None)
}

/// Java's `BlockPlaceContext.getNearestLookingDirections`: the player's
/// nearest directions, with the clicked face's opposite first unless the
/// click replaces the clicked block.
pub fn looking_directions(look: glam::Vec3, face: IVec3, replace_clicked: bool) -> [IVec3; 6] {
    let mut dirs = super::mount_states::nearest_looking(look);
    if !replace_clicked && let Some(i) = dirs.iter().position(|&d| d == -face) {
        dirs[..=i].rotate_right(1);
    }
    dirs
}

/// Java's `Direction.values()` order, which `Direction.getRandom` draws from.
const DIRECTIONS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
/// `Direction.Plane.HORIZONTAL`'s order: north, east, south, west.
const HORIZONTAL: [Facing; 4] = [Facing::North, Facing::East, Facing::South, Facing::West];

impl World {
    /// `VineBlock.updateShape` for the vines beside `p`, whose block
    /// changed: each recomputes its faces (`getUpdatedState`) unless the
    /// change was below it; one left with none is destroyed
    /// (`updateOrDestroy`: its loot needs shears, so it drops nothing, and
    /// `block_destroy` goes out). Changed vines update their own
    /// neighbours in turn, so a hanging run follows the vine above it.
    pub(super) fn update_vines(&mut self, p: IVec3) {
        for d in DIRECTIONS {
            let q = p + d;
            // The vine above `p` sees the change below it: `super.updateShape`.
            if d == IVec3::Y {
                continue;
            }
            let Some(state) = self.get_block(q) else { continue };
            let Some(mask) = faces(state) else { continue };
            let next = updated(mask, &|o| self.block_with_piston_base(q + o));
            if next == mask {
                continue;
            }
            match vine(next) {
                Some(b) => {
                    self.set_block(q, b);
                }
                None => {
                    self.spill_block(q, state);
                    self.set_block(q, Block::AIR);
                    self.post_destroyed(q, state);
                    // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
                    self.queue_break_sound(q, state);
                }
            }
        }
    }

    /// `VineBlock.randomTick` for the vine `b` at `p`.
    pub(super) fn tick_vine(&mut self, p: IVec3, b: Block) {
        use super::redstone_order::flags::UPDATE_CLIENTS;
        let Some(state) = faces(b) else { return };
        if !self.rules.spread_vines || !self.roll().is_multiple_of(4) {
            return;
        }
        let test = DIRECTIONS[(self.roll() % 6) as usize];
        let above = p + IVec3::Y;
        let get = |w: &World, q: IVec3| w.get_block(q).unwrap_or(Block::AIR);
        let accepts = |w: &World, q: IVec3, d: IVec3| w.block_with_piston_base(q).is_some_and(|n| acceptable(n, d));
        let set = |w: &mut World, q: IVec3, mask: u8| {
            if let Some(v) = vine(mask) {
                w.edit_flags(q, v, UPDATE_CLIENTS);
            }
        };
        if let Some(dir) = Facing::from_offset(test)
            && state & bit(dir) == 0
        {
            if !self.vines_can_spread(p) {
                return;
            }
            let edge = p + test;
            if get(self, edge) == Block::AIR {
                let (cw, ccw) = (dir.clockwise(), dir.counter_clockwise());
                let (cw_has, ccw_has) = (state & bit(cw) != 0, state & bit(ccw) != 0);
                let (cw_test, ccw_test) = (edge + cw.offset(), edge + ccw.offset());
                if cw_has && accepts(self, cw_test, cw.offset()) {
                    set(self, edge, bit(cw));
                } else if ccw_has && accepts(self, ccw_test, ccw.offset()) {
                    set(self, edge, bit(ccw));
                } else {
                    let opposite = dir.opposite();
                    if cw_has && get(self, cw_test) == Block::AIR && accepts(self, p + cw.offset(), opposite.offset()) {
                        set(self, cw_test, bit(opposite));
                    } else if ccw_has
                        && get(self, ccw_test) == Block::AIR
                        && accepts(self, p + ccw.offset(), opposite.offset())
                    {
                        set(self, ccw_test, bit(opposite));
                    } else if self.next_float() < 0.05 && accepts(self, edge + IVec3::Y, IVec3::Y) {
                        set(self, edge, UP);
                    }
                }
            } else if accepts(self, edge, test) {
                set(self, p, state | bit(dir));
            }
            return;
        }
        if test == IVec3::Y && p.y < self.max_y() - 1 {
            if can_support_at_face(&|o| self.block_with_piston_base(p + o), IVec3::Y) {
                set(self, p, state | UP);
                return;
            }
            if get(self, above) == Block::AIR {
                if !self.vines_can_spread(p) {
                    return;
                }
                let mut up = state;
                for f in HORIZONTAL {
                    if self.next_bool() || !accepts(self, above + f.offset(), f.offset()) {
                        up &= !bit(f);
                    }
                }
                if up & !UP != 0 {
                    set(self, above, up);
                }
                return;
            }
        }
        if p.y > self.min_y() {
            let below = p - IVec3::Y;
            let under = get(self, below);
            let before = if under == Block::AIR { Some(0) } else { faces(under) };
            if let Some(before) = before {
                let mut after = before;
                for f in HORIZONTAL {
                    if self.next_bool() && state & bit(f) != 0 {
                        after |= bit(f);
                    }
                }
                if before != after && after & !UP != 0 {
                    set(self, below, after);
                }
            }
        }
    }

    /// `VineBlock.canSpread`: at most four vines (this one included) in
    /// the 9 × 3 × 9 box around `p`.
    fn vines_can_spread(&self, p: IVec3) -> bool {
        let mut found = 0;
        for y in -1..=1 {
            for z in -4..=4 {
                for x in -4..=4 {
                    if self.get_block(p + IVec3::new(x, y, z)).is_some_and(is_vine) {
                        found += 1;
                        if found > 4 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// `RandomSource.nextBoolean` from the world's random ticks.
    fn next_bool(&mut self) -> bool {
        self.roll() & 1 == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mask_has_one_state_and_back() {
        let mut seen = std::collections::HashSet::new();
        for mask in 1..=ALL {
            let b = vine(mask).unwrap();
            assert_eq!(faces(b), Some(mask), "mask {mask:05b}");
            assert!(seen.insert(b), "mask {mask:05b} shares {b:?}");
            assert!(is_vine(b));
        }
        assert_eq!(vine(0), None);
        assert_eq!(seen.len(), 31);
        // The one-face masks keep the original states; 26 are new.
        assert_eq!(vine(bit(Facing::South)), Some(ob::VINE));
        assert_eq!(vine(UP), Some(ob::CEILING_VINE));
        assert_eq!((FIRST..=LAST).filter(|&id| owns(id)).count(), 26);
        assert!(!owns(FIRST) && !owns(FIRST + 1) && !owns(FIRST + 16) && owns(FIRST + 3));
    }

    #[test]
    fn faces_need_their_wall_or_the_vine_above() {
        // A vine on the north and east walls under a vine with a north face.
        let wall = |d: IVec3| match (d.x, d.y, d.z) {
            (0, 0, -1) => Some(Block::STONE),
            (0, 1, 0) => Some(vine(bit(Facing::North)).unwrap()),
            _ => Some(Block::AIR),
        };
        let mask = bit(Facing::North) | bit(Facing::East);
        assert_eq!(updated(mask, &wall), bit(Facing::North));
        // With the north wall gone, the vine above still holds the north face.
        let hanging = |d: IVec3| if d == IVec3::Y { Some(vine(bit(Facing::North)).unwrap()) } else { Some(Block::AIR) };
        assert_eq!(updated(bit(Facing::North), &hanging), bit(Facing::North));
        // The up face needs a block above whose underside is full.
        let ceiling = |d: IVec3| if d == IVec3::Y { Some(Block::STONE) } else { Some(Block::AIR) };
        assert_eq!(updated(UP | bit(Facing::West), &ceiling), UP);
        // Leaves hold vines (their collision shape is full).
        assert!(acceptable(Block::JUNGLE_LEAVES, IVec3::X));
        assert!(!acceptable(Block::AIR, IVec3::X));
        assert!(!replaceable(vine(ALL).unwrap()) && replaceable(ob::VINE));
    }

    #[test]
    fn looking_directions_put_the_clicked_wall_first() {
        // Looking mostly south and down, clicking a west wall's east face.
        let look = glam::Vec3::new(-0.2, -0.5, 0.8).normalize();
        let dirs = looking_directions(look, IVec3::X, false);
        assert_eq!(dirs[0], IVec3::NEG_X);
        let mut sorted = dirs.to_vec();
        sorted.sort_by_key(|d| (d.x, d.y, d.z));
        let mut all = DIRECTIONS.to_vec();
        all.sort_by_key(|d| (d.x, d.y, d.z));
        assert_eq!(sorted, all);
        assert_eq!(looking_directions(look, IVec3::X, true), super::super::mount_states::nearest_looking(look));
    }
}
