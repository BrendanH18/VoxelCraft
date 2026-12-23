//! Powered, detector and activator rails (ids 1471..=1506) plus Java's
//! `RailState` shape logic shared by every rail. Plain rails keep ids 500..=509.
//! Wet rails (BLD-04f waterlog partners) act as their dry originals here;
//! `World::edit` keeps their water when the shape or power changes.
//!
//! Special rails are straight or ascending only: id = 1471 + 12 * kind
//! (powered, detector, activator) + 6 * powered + shape (north_south,
//! east_west, ascending east/west/north/south, like [`RailShape`]).
use glam::IVec3;

use super::World;
use super::block::{Block, Facing, RailShape, RenderKind};

pub const POWERED_RAIL: Block = Block(1471);
pub const DETECTOR_RAIL: Block = Block(1483);
pub const ACTIVATOR_RAIL: Block = Block(1495);
/// Java detector entity search, shared by occupancy and comparator queries.
pub const DETECTOR_BOX: (glam::DVec3, glam::DVec3) = (glam::DVec3::new(0.2, 0.0, 0.2), glam::DVec3::new(0.8, 0.8, 0.8));
const FIRST: u16 = 1471;
const LAST: u16 = 1506;
/// First of twelve rail texture layers: kind * 4 + powered * 2 + east_west.
pub const TEXTURE: u16 = 1139;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RailKind {
    Plain,
    Powered,
    Detector,
    Activator,
}

pub const fn is_special(b: Block) -> bool {
    let b = Block(super::waterlog::canonical(b.0));
    b.0 >= FIRST && b.0 <= LAST
}

pub const fn special(kind: RailKind, shape: RailShape, powered: bool) -> Block {
    let k = match kind {
        RailKind::Powered => 0,
        RailKind::Detector => 1,
        _ => 2,
    };
    Block(FIRST + k * 12 + powered as u16 * 6 + shape as u16)
}

pub fn special_shape(b: Block) -> Option<RailShape> {
    let b = Block(super::waterlog::canonical(b.0));
    is_special(b).then(|| RailShape::ALL[((b.0 - FIRST) % 6) as usize])
}

pub fn kind(b: Block) -> Option<RailKind> {
    let b = Block(super::waterlog::canonical(b.0));
    match b.0 {
        500..=509 => Some(RailKind::Plain),
        FIRST..=1482 => Some(RailKind::Powered),
        1483..=1494 => Some(RailKind::Detector),
        1495..=LAST => Some(RailKind::Activator),
        _ => None,
    }
}

pub fn is_powered(b: Block) -> bool {
    let b = Block(super::waterlog::canonical(b.0));
    is_special(b) && (b.0 - FIRST) % 12 >= 6
}

/// The same rail with another shape (curves become north_south for straight kinds).
/// A wet rail stays wet, so an unchanged shape compares equal.
pub fn with_shape(b: Block, shape: RailShape) -> Block {
    let wet = b.is_waterlogged();
    let b = Block(super::waterlog::canonical(b.0));
    let out = match kind(b) {
        Some(RailKind::Plain) => Block::rail(shape),
        Some(k) => special(k, if shape as u16 > 5 { RailShape::NorthSouth } else { shape }, is_powered(b)),
        None => b,
    };
    out.with_water(wet)
}

pub fn with_power(b: Block, powered: bool) -> Block {
    let b = Block(super::waterlog::canonical(b.0));
    match special_shape(b).zip(kind(b)) {
        Some((shape, k)) => special(k, shape, powered),
        None => b,
    }
}

/// `BaseRailBlock.getStateForPlacement`, for every kind: the rail `raw` lies
/// along the way the player looks until its neighbours bend it.
pub fn placed(raw: Block, look: Facing) -> Option<Block> {
    let shape = if matches!(look, Facing::East | Facing::West) { RailShape::EastWest } else { RailShape::NorthSouth };
    kind(raw).map(|_| with_shape(raw, shape))
}

/// Item and drop form of a special rail: unpowered, north_south.
pub fn base(b: Block) -> Option<Block> {
    let b = Block(super::waterlog::canonical(b.0));
    is_special(b).then(|| Block(FIRST + (b.0 - FIRST) / 12 * 12))
}

/// Scheduled-tick family of a detector rail (the engine keys ticks by block family).
pub fn family(b: Block) -> Option<Block> {
    let b = Block(super::waterlog::canonical(b.0));
    (kind(b) == Some(RailKind::Detector) && is_special(b)).then_some(DETECTOR_RAIL)
}

pub fn palette_ids() -> impl Iterator<Item = u16> {
    [FIRST, 1483, 1495].into_iter()
}

pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    if id < FIRST || id > LAST {
        return None;
    }
    let i = id - FIRST;
    let name = match i / 12 {
        0 => "powered rail",
        1 => "detector rail",
        _ => "activator rail",
    };
    let east_west = matches!(i % 6, 1..=3);
    let layer = TEXTURE + (i / 12) * 4 + (i % 12 / 6) * 2 + east_west as u16;
    Some((name, RenderKind::Shaped, [layer; 6]))
}

impl RailShape {
    pub fn is_ascending(self) -> bool {
        matches!(self, Self::AscendingEast | Self::AscendingWest | Self::AscendingNorth | Self::AscendingSouth)
    }

    /// Java `RailState.updateConnections`: neighbouring rail cells relative to this one.
    pub fn connections(self) -> [IVec3; 2] {
        const N: IVec3 = IVec3::NEG_Z;
        const S: IVec3 = IVec3::Z;
        const W: IVec3 = IVec3::NEG_X;
        const E: IVec3 = IVec3::X;
        const UP: IVec3 = IVec3::Y;
        match self {
            Self::NorthSouth => [N, S],
            Self::EastWest => [W, E],
            Self::AscendingEast => [W, E.wrapping_add(UP)],
            Self::AscendingWest => [W.wrapping_add(UP), E],
            Self::AscendingNorth => [N.wrapping_add(UP), S],
            Self::AscendingSouth => [N, S.wrapping_add(UP)],
            Self::SouthEast => [E, S],
            Self::SouthWest => [W, S],
            Self::NorthWest => [W, N],
            Self::NorthEast => [E, N],
        }
    }

    /// Java `AbstractMinecart.EXITS`: the two track ends, lower end carrying -1 in y.
    pub fn exits(self) -> (IVec3, IVec3) {
        let v = IVec3::new;
        match self {
            Self::NorthSouth => (v(0, 0, -1), v(0, 0, 1)),
            Self::EastWest => (v(-1, 0, 0), v(1, 0, 0)),
            Self::AscendingEast => (v(-1, -1, 0), v(1, 0, 0)),
            Self::AscendingWest => (v(-1, 0, 0), v(1, -1, 0)),
            Self::AscendingNorth => (v(0, 0, -1), v(0, -1, 1)),
            Self::AscendingSouth => (v(0, -1, -1), v(0, 0, 1)),
            Self::SouthEast => (v(0, 0, 1), v(1, 0, 0)),
            Self::SouthWest => (v(0, 0, 1), v(-1, 0, 0)),
            Self::NorthWest => (v(0, 0, -1), v(-1, 0, 0)),
            Self::NorthEast => (v(0, 0, -1), v(1, 0, 0)),
        }
    }
}

/// Java `RailState`: a rail and the cells it currently joins.
#[derive(Clone, Copy)]
struct RailState {
    pos: IVec3,
    conns: [IVec3; 3],
    n: usize,
    straight: bool,
}

impl RailState {
    fn new(pos: IVec3, shape: RailShape, straight: bool) -> Self {
        let [a, b] = shape.connections();
        Self { pos, conns: [pos + a, pos + b, IVec3::ZERO], n: 2, straight }
    }

    fn has_connection(&self, p: IVec3) -> bool {
        self.conns[..self.n].iter().any(|c| c.x == p.x && c.z == p.z)
    }

    fn can_connect_to(&self, other: &RailState) -> bool {
        self.has_connection(other.pos) || self.n != 2
    }
}

const NORTH: IVec3 = IVec3::NEG_Z;
const SOUTH: IVec3 = IVec3::Z;
const WEST: IVec3 = IVec3::NEG_X;
const EAST: IVec3 = IVec3::X;

impl World {
    fn rail_block(&self, p: IVec3) -> Option<Block> {
        self.get_block(p).filter(|b| b.is_rail() && b.in_rails_tag())
    }

    /// Java `RailState.getRail`: the rail at, above or below `p`.
    fn rail_state_near(&self, p: IVec3) -> Option<RailState> {
        [p, p + IVec3::Y, p - IVec3::Y].into_iter().find_map(|q| {
            let b = self.rail_block(q)?;
            Some(RailState::new(q, b.rail_shape()?, kind(b) != Some(RailKind::Plain)))
        })
    }

    /// Java `removeSoftConnections`: drop joins the other rail does not return.
    fn soften(&self, rs: &mut RailState) {
        let mut kept = [IVec3::ZERO; 3];
        let mut m = 0;
        for i in 0..rs.n {
            if let Some(other) = self.rail_state_near(rs.conns[i])
                && other.has_connection(rs.pos)
            {
                kept[m] = other.pos;
                m += 1;
            }
        }
        rs.conns = kept;
        rs.n = m;
    }

    fn has_neighbor_rail(&self, p: IVec3, me: &RailState) -> bool {
        let Some(mut other) = self.rail_state_near(p) else { return false };
        self.soften(&mut other);
        other.can_connect_to(me)
    }

    /// A straight rail climbs to the rail above a neighbour. `RailState`
    /// looks north then south, and east then west, and keeps the last it
    /// finds: between two higher rails, south and west win.
    fn lift(&self, shape: RailShape, pos: IVec3) -> RailShape {
        let up = |d: IVec3| self.rail_block(pos + d + IVec3::Y).is_some();
        match shape {
            RailShape::NorthSouth if up(SOUTH) => RailShape::AscendingSouth,
            RailShape::NorthSouth if up(NORTH) => RailShape::AscendingNorth,
            RailShape::EastWest if up(WEST) => RailShape::AscendingWest,
            RailShape::EastWest if up(EAST) => RailShape::AscendingEast,
            _ => shape,
        }
    }

    /// `RailState.countPotentialConnections`: the sides with a rail level
    /// with this one, or one above or below that.
    fn rail_sides(&self, pos: IVec3) -> usize {
        let any = |p: IVec3| [p, p + IVec3::Y, p - IVec3::Y].into_iter().any(|q| self.rail_block(q).is_some());
        [NORTH, EAST, SOUTH, WEST].into_iter().filter(|&d| any(pos + d)).count()
    }

    /// Java `RailState.connectTo`: a neighbour joins `other`, reshaping it.
    fn rail_connect(&mut self, at: RailState, other: &RailState) {
        let Some(block) = self.rail_block(at.pos) else { return };
        let mut rs = at;
        if rs.n < 3 {
            rs.conns[rs.n] = other.pos;
            rs.n += 1;
        }
        let (n, s, w, e) = (
            rs.has_connection(at.pos + NORTH),
            rs.has_connection(at.pos + SOUTH),
            rs.has_connection(at.pos + WEST),
            rs.has_connection(at.pos + EAST),
        );
        let mut shape = None;
        if n || s {
            shape = Some(RailShape::NorthSouth);
        }
        if w || e {
            shape = Some(RailShape::EastWest);
        }
        if !rs.straight {
            if s && e && !n && !w {
                shape = Some(RailShape::SouthEast);
            }
            if s && w && !n && !e {
                shape = Some(RailShape::SouthWest);
            }
            if n && w && !s && !e {
                shape = Some(RailShape::NorthWest);
            }
            if n && e && !s && !w {
                shape = Some(RailShape::NorthEast);
            }
        }
        let shape = self.lift(shape.unwrap_or(RailShape::NorthSouth), at.pos);
        self.edit(at.pos, with_shape(block, shape), false);
    }

    /// Java `RailState.place`: choose the shape from the neighbours, then
    /// re-join the rails it now touches. A rail just put down (`first`)
    /// joins them even if it keeps the shape it was placed with.
    fn rail_place(&mut self, pos: IVec3, block: Block, first: bool) {
        let Some(previous) = block.rail_shape() else { return };
        let straight = kind(block) != Some(RailKind::Plain);
        let me = RailState::new(pos, previous, straight);
        let (n, s, w, e) = (
            self.has_neighbor_rail(pos + NORTH, &me),
            self.has_neighbor_rail(pos + SOUTH, &me),
            self.has_neighbor_rail(pos + WEST, &me),
            self.has_neighbor_rail(pos + EAST, &me),
        );
        let (ns, ew) = (n || s, w || e);
        let mut shape = None;
        if ns && !ew {
            shape = Some(RailShape::NorthSouth);
        }
        if ew && !ns {
            shape = Some(RailShape::EastWest);
        }
        let (se, sw, ne, nw) = (s && e, s && w, n && e, n && w);
        if !straight {
            if se && !n && !w {
                shape = Some(RailShape::SouthEast);
            }
            if sw && !n && !e {
                shape = Some(RailShape::SouthWest);
            }
            if nw && !s && !e {
                shape = Some(RailShape::NorthWest);
            }
            if ne && !s && !w {
                shape = Some(RailShape::NorthEast);
            }
        }
        if shape.is_none() {
            if ns && ew {
                shape = Some(previous);
            } else if ns {
                shape = Some(RailShape::NorthSouth);
            } else if ew {
                shape = Some(RailShape::EastWest);
            }
            if !straight {
                // Redstone switches the preferred branch of a plain-rail junction.
                let mut corners = [
                    (nw, RailShape::NorthWest),
                    (ne, RailShape::NorthEast),
                    (sw, RailShape::SouthWest),
                    (se, RailShape::SouthEast),
                ];
                if self.redstone_power(pos) > 0 {
                    corners.reverse();
                }
                for (on, corner) in corners {
                    if on {
                        shape = Some(corner);
                    }
                }
            }
        }
        // With nothing to join, the shape it has stays, and doesn't climb.
        let shape = shape.map_or(previous, |s| self.lift(s, pos));
        let placed = with_shape(block, shape);
        let me = RailState::new(pos, shape, straight);
        if first || placed != block {
            self.edit(pos, placed, false);
            for &c in &me.conns[..me.n] {
                let Some(mut other) = self.rail_state_near(c) else { continue };
                self.soften(&mut other);
                if other.can_connect_to(&me) {
                    self.rail_connect(other, &me);
                }
            }
        }
    }

    fn rail_unsupported(&self, p: IVec3, shape: RailShape) -> bool {
        // `BaseRailBlock.shouldBeRemoved`: `canSupportRigidBlock` below, and
        // beside the high end of a slope.
        let solid = |q: IVec3| self.get_block(q).is_none_or(super::mount_states::supports_rigid);
        if !solid(p - IVec3::Y) {
            return true;
        }
        match shape {
            RailShape::AscendingEast => !solid(p + EAST),
            RailShape::AscendingWest => !solid(p + WEST),
            RailShape::AscendingNorth => !solid(p + NORTH),
            RailShape::AscendingSouth => !solid(p + SOUTH),
            _ => false,
        }
    }

    /// Java `PoweredRailBlock.findPoweredRailSignal`, at most eight rails along the line.
    fn rail_chain_powered(&self, p: IVec3, shape: RailShape, forward: bool, depth: u32) -> bool {
        if depth >= 8 {
            return false;
        }
        let mut q = p;
        let mut check_below = true;
        let line = match shape {
            RailShape::NorthSouth => {
                q.z += if forward { 1 } else { -1 };
                RailShape::NorthSouth
            }
            RailShape::EastWest => {
                q.x += if forward { -1 } else { 1 };
                RailShape::EastWest
            }
            RailShape::AscendingEast => {
                if forward {
                    q.x -= 1;
                } else {
                    q.x += 1;
                    q.y += 1;
                    check_below = false;
                }
                RailShape::EastWest
            }
            RailShape::AscendingWest => {
                if forward {
                    q.x -= 1;
                    q.y += 1;
                    check_below = false;
                } else {
                    q.x += 1;
                }
                RailShape::EastWest
            }
            RailShape::AscendingNorth => {
                if forward {
                    q.z += 1;
                } else {
                    q.z -= 1;
                    q.y += 1;
                    check_below = false;
                }
                RailShape::NorthSouth
            }
            RailShape::AscendingSouth => {
                if forward {
                    q.z += 1;
                    q.y += 1;
                    check_below = false;
                } else {
                    q.z -= 1;
                }
                RailShape::NorthSouth
            }
            _ => return false,
        };
        let kind = kind(self.get_block(p).unwrap_or(Block::AIR));
        self.same_rail_with_power(q, kind, forward, depth, line)
            || (check_below && self.same_rail_with_power(q - IVec3::Y, kind, forward, depth, line))
    }

    fn same_rail_with_power(
        &self,
        p: IVec3,
        kind_of: Option<RailKind>,
        forward: bool,
        depth: u32,
        line: RailShape,
    ) -> bool {
        let Some(b) = self.get_block(p) else { return false };
        if kind(b) != kind_of || !is_powered(b) {
            return false;
        }
        let Some(shape) = b.rail_shape() else { return false };
        let across = match line {
            RailShape::EastWest => {
                matches!(shape, RailShape::NorthSouth | RailShape::AscendingNorth | RailShape::AscendingSouth)
            }
            _ => matches!(shape, RailShape::EastWest | RailShape::AscendingEast | RailShape::AscendingWest),
        };
        !across && (self.redstone_power(p) > 0 || self.rail_chain_powered(p, shape, forward, depth + 1))
    }

    /// A rail that was just put down (`first`, Java's `onPlace`) takes its
    /// shape from its neighbours. One whose neighbour changed keeps it: only
    /// a plain rail where three tracks meet looks again, and only when a
    /// signal source changed beside it (`RailBlock.updateState`), so a rail
    /// laid against the middle of a straight track doesn't bend it. Powered
    /// and activator rails look at their power either way.
    pub(super) fn rail_update(&mut self, p: IVec3, b: Block, first: bool) {
        let Some(shape) = b.rail_shape() else { return };
        if self.rail_unsupported(p, shape) {
            self.spill_block(p, b);
            self.edit(p, Block::AIR, false);
            return;
        }
        let plain = kind(b) == Some(RailKind::Plain);
        if first || (plain && self.told_by_a_signal_source() && self.rail_sides(p) == 3) {
            self.rail_place(p, b, first);
        }
        let Some(b) = self.get_block(p).filter(|b| b.is_rail()) else { return };
        if !matches!(kind(b), Some(RailKind::Powered | RailKind::Activator)) {
            return;
        }
        let shape = b.rail_shape().unwrap_or(RailShape::NorthSouth);
        let powered = self.redstone_power(p) > 0
            || self.rail_chain_powered(p, shape, true, 0)
            || self.rail_chain_powered(p, shape, false, 0);
        if powered != is_powered(b) {
            self.edit(p, with_power(b, powered), false);
        }
    }

    /// A detector rail's scheduled check (`DetectorRailBlock.tick`): a
    /// powered one checks whether a cart still sits on it.
    pub(super) fn detector_tick(&mut self, p: IVec3, b: Block) {
        if is_powered(b) {
            let occupied = self.redstone.contacts.get(&p).is_some_and(|c| c.carts > 0);
            self.detector_check_pressed(p, b, occupied);
        }
    }

    /// `DetectorRailBlock.checkPressed` with the cart search's answer: a
    /// change is `setBlockAndUpdate`, then `updatePowerToConnected`, then
    /// updates around the rail and below it; a pressed rail checks again
    /// in 20 ticks, and comparators hear it each time (R15c: the rail's own
    /// update calls, no longer the compatibility notification).
    pub(super) fn detector_check_pressed(&mut self, p: IVec3, b: Block, pressed: bool) {
        use super::redstone_order::flags;
        if self.rail_unsupported(p, b.rail_shape().unwrap_or(RailShape::NorthSouth)) {
            return;
        }
        if pressed != is_powered(b) {
            let next = with_power(b, pressed);
            self.set_block_flags(p, next, flags::UPDATE_ALL);
            // `updatePowerToConnected`: `neighborChanged` at the two cells
            // the rail runs to, each told about its own block.
            for q in b.rail_shape().into_iter().flat_map(RailShape::connections).map(|d| p + d) {
                if let Some(joined) = self.get_block(q) {
                    self.neighbor_changed_from(q, joined);
                }
            }
            self.update_neighbors_at(p);
            self.update_neighbors_at(p - IVec3::Y);
        }
        if pressed {
            self.schedule_redstone(p, 20, 0);
        }
        self.update_neighbour_for_output_signal(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use std::sync::Arc;

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w
    }
    fn rail(w: &mut World, p: IVec3, b: Block) {
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, b);
    }
    #[test]
    fn normal_rails_connect_curves_slopes_and_drop_without_support() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        rail(&mut w, p, Block::RAIL);
        rail(&mut w, p + EAST, Block::RAIL);
        rail(&mut w, p + SOUTH, Block::RAIL);
        w.tick_redstone();
        assert_eq!(w.get_block(p).unwrap().rail_shape(), Some(RailShape::SouthEast));
        w.set_block(p + SOUTH, Block::AIR);
        rail(&mut w, p + WEST, Block::RAIL);
        rail(&mut w, p + EAST + IVec3::Y, Block::RAIL);
        w.tick_redstone();
        assert_eq!(w.get_block(p).unwrap().rail_shape(), Some(RailShape::AscendingEast));
        w.set_block(p - IVec3::Y, Block::AIR);
        w.tick_redstone();
        assert_eq!(w.get_block(p), Some(Block::AIR));
        assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from_block(Block::RAIL)));
    }
    fn shape(w: &World, p: IVec3) -> RailShape {
        w.get_block(p).and_then(Block::rail_shape).unwrap_or_else(|| panic!("no rail at {p}"))
    }

    /// `RailBlock.updateState` looks again only for a signal source, and
    /// `RailState.canConnectTo` refuses a rail that is joined at both ends.
    #[test]
    fn a_rail_beside_the_middle_of_a_straight_track_leaves_it_straight() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        for z in -2..=2 {
            rail(&mut w, p + IVec3::new(0, 0, z), Block::RAIL);
        }
        // Laid looking north, it has nothing to join and lies as it was laid.
        rail(&mut w, p + EAST, Block::RAIL);
        w.tick_redstone();
        for z in -2..=2 {
            assert_eq!(shape(&w, p + IVec3::new(0, 0, z)), RailShape::NorthSouth, "z {z}");
        }
        assert_eq!(shape(&w, p + EAST), RailShape::NorthSouth);
        // A block that is no signal source changing beside it changes nothing.
        w.set_block(p + WEST, Block::STONE);
        w.set_block(p + WEST, Block::AIR);
        w.tick_redstone();
        assert_eq!(shape(&w, p), RailShape::NorthSouth);
        // Beside the end of a track it joins and bends that end.
        rail(&mut w, p + SOUTH * 2 + EAST, Block::RAIL);
        w.tick_redstone();
        assert_eq!(shape(&w, p + SOUTH * 2), RailShape::NorthEast);
        assert_eq!(shape(&w, p + SOUTH), RailShape::NorthSouth);
    }

    /// Where three rails meet, a signal source that changes beside the
    /// junction switches it: `RailState.place` keeps the last corner of
    /// north-west, north-east, south-west and south-east without power, and
    /// of the reverse order with it.
    #[test]
    fn a_switch_beside_a_junction_turns_it() {
        use crate::world::redstone_blocks as r;
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        rail(&mut w, p, Block::RAIL);
        rail(&mut w, p + SOUTH, Block::RAIL);
        rail(&mut w, p + NORTH, Block::RAIL);
        rail(&mut w, p + EAST, Block::RAIL);
        // A lever on the ground west of it.
        w.set_block(p + WEST - IVec3::Y, Block::STONE);
        w.set_block(p + WEST, r::lever(0, false));
        w.tick_redstone();
        assert_eq!(shape(&w, p), RailShape::NorthSouth, "putting the lever down passes the air it replaced");
        assert!(w.use_redstone(p + WEST));
        w.tick_redstone();
        assert_eq!(shape(&w, p), RailShape::NorthEast);
        assert!(w.use_redstone(p + WEST));
        w.tick_redstone();
        assert_eq!(shape(&w, p), RailShape::SouthEast);
        // With a fourth rail it is a crossing, which no switch turns.
        w.set_block(p + WEST, Block::AIR);
        rail(&mut w, p + WEST, Block::RAIL);
        let crossing = shape(&w, p);
        w.set_block(p + IVec3::new(0, -1, 0), super::super::redstone_blocks::REDSTONE_BLOCK);
        w.set_block(p + IVec3::new(0, -1, 0), Block::STONE);
        w.tick_redstone();
        assert_eq!(shape(&w, p), crossing);
    }

    /// `RailState.place` and `connectTo` ask north then south, and east then
    /// west, and the last higher rail found is the one a slope climbs to.
    #[test]
    fn a_rail_between_two_higher_rails_climbs_south_or_west() {
        for (low, high, first, want) in [
            (NORTH, SOUTH, RailShape::NorthSouth, RailShape::AscendingSouth),
            (EAST, WEST, RailShape::EastWest, RailShape::AscendingWest),
        ] {
            let mut w = world();
            let p = IVec3::new(8, 140, 8);
            for d in [low, high] {
                w.set_block(p + d, Block::STONE);
                w.set_block(p + d + IVec3::Y, Block::rail(first));
            }
            rail(&mut w, p, Block::rail(first));
            w.tick_redstone();
            assert_eq!(shape(&w, p), want);
        }
    }

    #[test]
    fn a_powered_rail_keeps_its_shape_when_a_neighbour_changes() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        rail(&mut w, p, special(RailKind::Powered, RailShape::NorthSouth, false));
        rail(&mut w, p + NORTH, Block::RAIL);
        rail(&mut w, p + SOUTH, Block::RAIL);
        rail(&mut w, p + EAST, Block::RAIL);
        w.set_block(p - IVec3::Y, super::super::redstone_blocks::REDSTONE_BLOCK);
        w.tick_redstone();
        assert_eq!(w.get_block(p), Some(special(RailKind::Powered, RailShape::NorthSouth, true)));
    }

    #[test]
    fn powered_and_activator_chains_reach_eight_rails_and_turn_off() {
        for kind in [RailKind::Powered, RailKind::Activator] {
            let mut w = world();
            for x in 2..15 {
                rail(&mut w, IVec3::new(x, 140, 8), special(kind, RailShape::EastWest, false));
            }
            let source = IVec3::new(2, 139, 8);
            w.set_block(source, super::super::redstone_blocks::REDSTONE_BLOCK);
            w.tick_redstone();
            for x in 2..15 {
                assert_eq!(is_powered(w.get_block(IVec3::new(x, 140, 8)).unwrap()), x <= 10, "kind {kind:?}, x {x}");
            }
            w.set_block(source, Block::STONE);
            w.tick_redstone();
            for x in 2..15 {
                assert!(!is_powered(w.get_block(IVec3::new(x, 140, 8)).unwrap()));
            }
        }
    }
    #[test]
    fn special_rails_do_not_curve_or_cross_power_between_kinds() {
        let mut w = world();
        let p = IVec3::new(8, 140, 8);
        rail(&mut w, p, POWERED_RAIL);
        rail(&mut w, p + EAST, ACTIVATOR_RAIL);
        rail(&mut w, p + SOUTH, Block::RAIL);
        w.set_block(p - IVec3::Y, super::super::redstone_blocks::REDSTONE_BLOCK);
        w.tick_redstone();
        assert!((w.get_block(p).unwrap().rail_shape().unwrap() as u8) < 6);
        assert!(!is_powered(w.get_block(p + EAST).unwrap()));
    }
}
