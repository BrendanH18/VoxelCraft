//! Strongholds, laid out like Java's `StrongholdPieces`.
//!
//! Java places 128 strongholds on concentric rings around the origin: three
//! on the first ring 1280-2816 blocks out, more on each ring further out.
//! Each grows from a spiral staircase through corridors, turns, stairways,
//! crossings, prison cells, libraries and chest corridors to exactly one
//! portal room, whose twelve End portal frames each hold an eye one time in
//! ten. Pieces follow Java's weights and limits within 112 blocks and 50
//! steps of the start, and the finished stronghold is sunk below sea level.
//!
//! Like fortresses, a layout is a pure function of the seed, cached, and
//! painted per chunk. Walls are randomly cracked or mossy stone bricks; the
//! inside is carved out of solid ground, and caves crossing a stronghold
//! leave holes in it as in Java.

use std::sync::{Arc, Mutex, OnceLock};

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;

use super::block::{Block, Facing};
use super::chest::Chest;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME};
use super::fortress::Feature;
use super::noise::hash3;
use super::redstone_blocks;
use super::structure::{Bounds, Oriented, Paint, Rng};
use super::world_type::StructureSet;
use crate::entity::MobKind;
#[cfg(test)]
use crate::item::Item;

/// Java's `concentric_rings` placement: 128 strongholds, 32 chunks apart
/// per ring step, three on the first ring.
const COUNT: usize = 128;
const RING_DISTANCE: f64 = 32.0;
const FIRST_RING: u32 = 3;
/// New pieces must start within this many blocks of the start piece.
const REACH: i32 = 112;
/// No stronghold block lies farther than this from its start piece.
const EXTENT: i32 = REACH + 20;
const MAX_DEPTH: u32 = 50;
const SALT: u64 = 0x5354_524F_4E47;
/// Java's sea level and the depth the top of a stronghold keeps below it.
const SEA_LEVEL: i32 = 63;
const BELOW_SEA: i32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    StairsDown,
    Straight,
    PrisonHall,
    LeftTurn,
    RightTurn,
    RoomCrossing,
    StraightStairsDown,
    FiveCrossing,
    ChestCorridor,
    Library,
    PortalRoom,
    /// v0.16 Track E: Java's `FillerCorridor`, a short stub that closes a
    /// doorway against a piece at the same height (generation 5).
    FillerCorridor,
}

impl Kind {
    /// Box size and offset from the doorway, as in Java's `createPiece`s.
    /// Libraries are tall when they fit (see `Builder::create`).
    fn dims(self, tall: bool) -> (IVec3, IVec3) {
        let v = IVec3::new;
        match self {
            Kind::StairsDown => (v(5, 11, 5), v(-1, -7, 0)),
            Kind::Straight | Kind::ChestCorridor => (v(5, 5, 7), v(-1, -1, 0)),
            Kind::PrisonHall => (v(9, 5, 11), v(-1, -1, 0)),
            Kind::LeftTurn | Kind::RightTurn => (v(5, 5, 5), v(-1, -1, 0)),
            Kind::RoomCrossing => (v(11, 7, 11), v(-4, -1, 0)),
            Kind::StraightStairsDown => (v(5, 11, 8), v(-1, -7, 0)),
            Kind::FiveCrossing => (v(10, 9, 11), v(-4, -3, 0)),
            Kind::Library => (v(14, if tall { 11 } else { 6 }, 15), v(-4, -1, 0)),
            Kind::PortalRoom => (v(11, 8, 16), v(-4, -1, 0)),
            Kind::FillerCorridor => (v(5, 5, 4), v(-1, -1, 0)),
        }
    }
}

/// What fills a piece's entry doorway (Java's `SmallDoorType`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Door {
    Opening,
    Wood,
    Grates,
    Iron,
}

#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub kind: Kind,
    pub facing: Facing,
    pub bounds: Bounds,
    depth: u32,
    door: Door,
    /// Per-kind choices: corridor side exits, crossing exits, room type,
    /// a tall library.
    flags: u8,
    /// Seeds wall stones, cobwebs, eyes and loot.
    variant: u64,
    /// v0.16 Track E: laid out by [`Stronghold::generate_java`]
    /// (generation 5): Java's turn openings, filler corridors and infested
    /// wall stones.
    java: bool,
}

impl Oriented for Piece {
    fn facing(&self) -> Facing {
        self.facing
    }

    fn bounds(&self) -> &Bounds {
        &self.bounds
    }
}

struct Weight {
    kind: Kind,
    weight: u32,
    /// 0 for no limit.
    max: u32,
    placed: u32,
}

impl Weight {
    const fn new(kind: Kind, weight: u32, max: u32) -> Self {
        Self { kind, weight, max, placed: 0 }
    }

    /// Java's `doPlace`: libraries only past depth 4, the portal room past 5.
    fn can_place(&self, depth: u32) -> bool {
        let deep = match self.kind {
            Kind::Library => depth > 4,
            Kind::PortalRoom => depth > 5,
            _ => true,
        };
        deep && (self.max == 0 || self.placed < self.max)
    }

    fn exhausted(&self) -> bool {
        self.max > 0 && self.placed >= self.max
    }
}

/// Java's `STRONGHOLD_PIECE_WEIGHTS`.
fn weights() -> Vec<Weight> {
    vec![
        Weight::new(Kind::Straight, 40, 0),
        Weight::new(Kind::PrisonHall, 5, 5),
        Weight::new(Kind::LeftTurn, 20, 0),
        Weight::new(Kind::RightTurn, 20, 0),
        Weight::new(Kind::RoomCrossing, 10, 6),
        Weight::new(Kind::StraightStairsDown, 5, 5),
        Weight::new(Kind::StairsDown, 5, 5),
        Weight::new(Kind::FiveCrossing, 5, 4),
        Weight::new(Kind::ChestCorridor, 5, 4),
        Weight::new(Kind::Library, 10, 2),
        Weight::new(Kind::PortalRoom, 20, 1),
    ]
}

struct Builder {
    rng: Rng,
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    weights: Vec<Weight>,
    previous: Option<Kind>,
    /// The start's first child is always a five-way crossing (Java).
    imposed: Option<Kind>,
}

impl Builder {
    fn collides(&self, b: &Bounds) -> bool {
        self.pieces.iter().any(|p| p.bounds.intersects(b))
    }

    fn fits(&self, b: &Bounds) -> bool {
        b.min.y > 10 && !self.collides(b)
    }

    fn create(&mut self, kind: Kind, door: IVec3, facing: Facing, depth: u32) -> Option<Piece> {
        let mut tall = true;
        let (size, off) = kind.dims(true);
        let mut bounds = Bounds::oriented(door, off, size, facing);
        if kind == Kind::Library && !self.fits(&bounds) {
            tall = false;
            let (size, off) = kind.dims(false);
            bounds = Bounds::oriented(door, off, size, facing);
        }
        if !self.fits(&bounds) {
            return None;
        }
        let door = match self.rng.below(5) {
            0 | 1 => Door::Opening,
            2 => Door::Wood,
            3 => Door::Grates,
            _ => Door::Iron,
        };
        let flags = match kind {
            Kind::Straight => self.rng.below(2) as u8 | (self.rng.below(2) as u8) << 1,
            Kind::FiveCrossing => {
                let bit = |b: bool, i: u8| (b as u8) << i;
                bit(self.rng.below(2) == 0, 0)
                    | bit(self.rng.below(2) == 0, 1)
                    | bit(self.rng.below(2) == 0, 2)
                    | bit(self.rng.below(3) > 0, 3)
            }
            Kind::RoomCrossing => self.rng.below(5) as u8,
            Kind::Library => tall as u8,
            _ => 0,
        };
        let variant = self.rng.next_u64();
        Some(Piece { kind, facing, bounds, depth, door, flags, variant, java: false })
    }

    /// Java's `generatePieceFromSmallDoor`.
    fn pick(&mut self, door: IVec3, facing: Facing, depth: u32) -> Option<Piece> {
        if !self.weights.iter().any(|w| w.max > 0 && w.placed < w.max) {
            return None;
        }
        if let Some(kind) = self.imposed.take()
            && let Some(piece) = self.create(kind, door, facing, depth)
        {
            return Some(piece);
        }
        let total: u32 = self.weights.iter().map(|w| w.weight).sum();
        for _ in 0..5 {
            let mut r = self.rng.below(total) as i32;
            for i in 0..self.weights.len() {
                let w = &self.weights[i];
                r -= w.weight as i32;
                if r >= 0 {
                    continue;
                }
                if !w.can_place(depth) || self.previous == Some(w.kind) {
                    break;
                }
                let kind = w.kind;
                if let Some(piece) = self.create(kind, door, facing, depth) {
                    self.weights[i].placed += 1;
                    self.previous = Some(kind);
                    if self.weights[i].exhausted() {
                        self.weights.remove(i);
                    }
                    return Some(piece);
                }
            }
        }
        None
    }

    /// Java's `generateAndAddPiece`.
    fn grow(&mut self, (door, facing): (IVec3, Facing), depth: u32) {
        let start = self.pieces[0].bounds.min;
        if depth > MAX_DEPTH || (door.x - start.x).abs() > REACH || (door.z - start.z).abs() > REACH {
            return;
        }
        if let Some(piece) = self.pick(door, facing, depth + 1) {
            self.pieces.push(piece);
            self.pending.push(self.pieces.len() - 1);
        }
    }

    fn add_children(&mut self, i: usize) {
        let p = self.pieces[i];
        let d = p.depth;
        let flag = |bit: u8| p.flags >> bit & 1 == 1;
        match p.kind {
            Kind::StairsDown => {
                if i == 0 {
                    self.imposed = Some(Kind::FiveCrossing);
                }
                self.grow(p.ahead(1, 1), d);
            }
            Kind::Straight => {
                self.grow(p.ahead(1, 1), d);
                if flag(0) {
                    self.grow(p.side(true, 1, 2), d);
                }
                if flag(1) {
                    self.grow(p.side(false, 1, 2), d);
                }
            }
            Kind::ChestCorridor | Kind::StraightStairsDown | Kind::PrisonHall => self.grow(p.ahead(1, 1), d),
            Kind::LeftTurn => self.grow(p.side(true, 1, 1), d),
            Kind::RightTurn => self.grow(p.side(false, 1, 1), d),
            Kind::RoomCrossing => {
                self.grow(p.ahead(4, 1), d);
                self.grow(p.side(true, 1, 4), d);
                self.grow(p.side(false, 1, 4), d);
            }
            Kind::FiveCrossing => {
                self.grow(p.ahead(5, 1), d);
                if flag(0) {
                    self.grow(p.side(true, 3, 1), d);
                }
                if flag(1) {
                    self.grow(p.side(true, 5, 7), d);
                }
                if flag(2) {
                    self.grow(p.side(false, 3, 1), d);
                }
                if flag(3) {
                    self.grow(p.side(false, 5, 7), d);
                }
            }
            Kind::Library | Kind::PortalRoom | Kind::FillerCorridor => {}
        }
    }
}

/// One stronghold's pieces.
pub struct Stronghold {
    pub pieces: Vec<Piece>,
    pub bounds: Bounds,
}

impl Stronghold {
    /// Lays out the stronghold whose start corner is at `x, z`. Like Java,
    /// tries again until one has a portal room.
    fn generate(mut rng: Rng, x: i32, z: i32) -> Stronghold {
        loop {
            let facing = Facing::ALL[rng.below(4) as usize];
            let min = IVec3::new(x, 64, z);
            let start = Bounds { min, max: min + IVec3::new(4, 10, 4) };
            let door = match rng.below(5) {
                0 | 1 => Door::Opening,
                2 => Door::Wood,
                3 => Door::Grates,
                _ => Door::Iron,
            };
            let first = Piece {
                kind: Kind::StairsDown,
                facing,
                bounds: start,
                depth: 0,
                door,
                flags: 0,
                variant: rng.next_u64(),
                java: false,
            };
            let mut b = Builder {
                rng,
                pieces: vec![first],
                pending: Vec::new(),
                weights: weights(),
                previous: None,
                imposed: None,
            };
            b.add_children(0);
            while !b.pending.is_empty() {
                let i = b.rng.below(b.pending.len() as u32) as usize;
                let piece = b.pending.swap_remove(i);
                b.add_children(piece);
            }
            rng = b.rng;
            if !b.pieces.iter().any(|p| p.kind == Kind::PortalRoom) {
                continue;
            }
            // Java's `moveBelowSeaLevel`.
            let mut bounds = b.pieces.iter().fold(start, |acc, p| acc.union(&p.bounds));
            let ceiling = SEA_LEVEL - BELOW_SEA;
            let mut top = bounds.max.y - bounds.min.y + 1 + super::chunk::WORLD_MIN_Y + 1;
            if top < ceiling {
                top += rng.below((ceiling - top) as u32) as i32;
            }
            let shift = IVec3::new(0, top - bounds.max.y, 0);
            for p in &mut b.pieces {
                p.bounds = p.bounds.shifted(shift);
            }
            bounds = bounds.shifted(shift);
            return Stronghold { pieces: b.pieces, bounds };
        }
    }

    /// The portal room (every stronghold has one).
    pub fn portal_room(&self) -> &Piece {
        self.pieces.iter().find(|p| p.kind == Kind::PortalRoom).expect("strongholds have a portal room")
    }
}

// ---- Generation 5: Java's `StrongholdPieces` ------------------------------

/// v0.16 Track E: Java's `StrongholdPieces` generation, drawing from
/// `setLargeFeatureSeed(seed + tries, chunk)` in Java's order.
struct JavaBuilder {
    rng: crate::enchant::JavaRandom,
    pieces: Vec<Piece>,
    pending: Vec<usize>,
    weights: Vec<Weight>,
    previous: Option<Kind>,
    imposed: Option<Kind>,
    portal: bool,
}

impl JavaBuilder {
    fn collision(&self, b: &Bounds) -> Option<&Piece> {
        self.pieces.iter().find(|p| p.bounds.intersects(b))
    }

    /// `randomSmallDoor`.
    fn door(&mut self) -> Door {
        match self.rng.next_bounded(5) {
            0 | 1 => Door::Opening,
            2 => Door::Wood,
            3 => Door::Grates,
            _ => Door::Iron,
        }
    }

    /// The pieces' `createPiece`s: the box (`isOkBox`, no collision), then
    /// the constructor's draws.
    fn create(&mut self, kind: Kind, foot: IVec3, facing: Facing, depth: u32) -> Option<Piece> {
        let ok = |b: &Bounds, s: &Self| b.min.y > 10 && s.collision(b).is_none();
        let (size, off) = kind.dims(true);
        let mut bounds = Bounds::oriented(foot, off, size, facing);
        let mut tall = true;
        if !ok(&bounds, self) {
            if kind != Kind::Library {
                return None;
            }
            // `Library.createPiece`: the low library when the tall one won't fit.
            let (size, off) = kind.dims(false);
            bounds = Bounds::oriented(foot, off, size, facing);
            tall = false;
            if !ok(&bounds, self) {
                return None;
            }
        }
        let door = if kind == Kind::PortalRoom { Door::Opening } else { self.door() };
        let flags = match kind {
            Kind::Straight => {
                let left = self.rng.next_bounded(2) == 0;
                let right = self.rng.next_bounded(2) == 0;
                left as u8 | (right as u8) << 1
            }
            Kind::FiveCrossing => {
                let left_low = self.rng.next_boolean();
                let left_high = self.rng.next_boolean();
                let right_low = self.rng.next_boolean();
                let right_high = self.rng.next_bounded(3) > 0;
                left_low as u8 | (left_high as u8) << 1 | (right_low as u8) << 2 | (right_high as u8) << 3
            }
            Kind::RoomCrossing => self.rng.next_bounded(5) as u8,
            Kind::Library => tall as u8,
            _ => 0,
        };
        let variant = hash3(bounds.min.x, bounds.min.y, bounds.min.z, SALT);
        Some(Piece { kind, facing, bounds, depth, door, flags, variant, java: true })
    }

    /// `FillerCorridor.findPieceBox`: when the plain corridor would run into
    /// a piece at the same height, the longest stub (one to three) short of it.
    fn filler(&self, foot: IVec3, facing: Facing, depth: u32) -> Option<Piece> {
        let (size, off) = Kind::FillerCorridor.dims(true);
        let first = Bounds::oriented(foot, off, size, facing);
        let hit = self.collision(&first)?.bounds;
        if hit.min.y != first.min.y {
            return None;
        }
        for len in (1..=2).rev() {
            let b = Bounds::oriented(foot, off, IVec3::new(5, 5, len), facing);
            if !hit.intersects(&b) {
                let bounds = Bounds::oriented(foot, off, IVec3::new(5, 5, len + 1), facing);
                // `generatePieceFromSmallDoor` keeps it only above y 1.
                return (bounds.min.y > 1).then_some(Piece {
                    kind: Kind::FillerCorridor,
                    facing,
                    bounds,
                    depth,
                    door: Door::Opening,
                    flags: 0,
                    variant: 0,
                    java: true,
                });
            }
        }
        None
    }

    /// `generatePieceFromSmallDoor`.
    fn pick(&mut self, foot: IVec3, facing: Facing, depth: u32) -> Option<Piece> {
        if !self.weights.iter().any(|w| w.max > 0 && w.placed < w.max) {
            return None;
        }
        if let Some(kind) = self.imposed.take()
            && let Some(piece) = self.create(kind, foot, facing, depth)
        {
            return Some(piece);
        }
        let total: u32 = self.weights.iter().map(|w| w.weight).sum();
        for _ in 0..5 {
            let mut r = self.rng.next_bounded(total as i32);
            for i in 0..self.weights.len() {
                let w = &self.weights[i];
                r -= w.weight as i32;
                if r >= 0 {
                    continue;
                }
                if !w.can_place(depth) || self.previous == Some(w.kind) {
                    break;
                }
                let kind = w.kind;
                if let Some(piece) = self.create(kind, foot, facing, depth) {
                    self.weights[i].placed += 1;
                    self.previous = Some(kind);
                    if self.weights[i].exhausted() {
                        self.weights.remove(i);
                    }
                    return Some(piece);
                }
            }
        }
        self.filler(foot, facing, depth)
    }

    /// `StrongholdPieces.generateAndAddPiece`.
    fn grow(&mut self, (foot, facing): (IVec3, Facing), depth: u32) {
        let start = self.pieces[0].bounds.min;
        if depth > MAX_DEPTH || (foot.x - start.x).abs() > REACH || (foot.z - start.z).abs() > REACH {
            return;
        }
        if let Some(piece) = self.pick(foot, facing, depth + 1) {
            self.pieces.push(piece);
            self.pending.push(self.pieces.len() - 1);
        }
    }

    /// Each piece's `addChildren`, with Java's world-axis offsets.
    fn add_children(&mut self, i: usize) {
        use super::java_pieces::{forward, left, right};
        let p = self.pieces[i];
        let (b, f, d) = (p.bounds, p.facing, p.depth);
        let flag = |bit: u8| p.flags >> bit & 1 == 1;
        let north_or_east = matches!(f, Facing::North | Facing::East);
        match p.kind {
            Kind::StairsDown => {
                if i == 0 {
                    self.imposed = Some(Kind::FiveCrossing);
                }
                self.grow(forward(&b, f, 1, 1), d);
            }
            Kind::Straight => {
                self.grow(forward(&b, f, 1, 1), d);
                if flag(0) {
                    self.grow(left(&b, f, 1, 2), d);
                }
                if flag(1) {
                    self.grow(right(&b, f, 1, 2), d);
                }
            }
            Kind::ChestCorridor | Kind::StraightStairsDown | Kind::PrisonHall => self.grow(forward(&b, f, 1, 1), d),
            Kind::LeftTurn if north_or_east => self.grow(left(&b, f, 1, 1), d),
            Kind::LeftTurn => self.grow(right(&b, f, 1, 1), d),
            Kind::RightTurn if north_or_east => self.grow(right(&b, f, 1, 1), d),
            Kind::RightTurn => self.grow(left(&b, f, 1, 1), d),
            Kind::RoomCrossing => {
                self.grow(forward(&b, f, 4, 1), d);
                self.grow(left(&b, f, 1, 4), d);
                self.grow(right(&b, f, 1, 4), d);
            }
            Kind::FiveCrossing => {
                let (a, c) = if matches!(f, Facing::West | Facing::North) { (5, 3) } else { (3, 5) };
                self.grow(forward(&b, f, 5, 1), d);
                if flag(0) {
                    self.grow(left(&b, f, a, 1), d);
                }
                if flag(1) {
                    self.grow(left(&b, f, c, 7), d);
                }
                if flag(2) {
                    self.grow(right(&b, f, a, 1), d);
                }
                if flag(3) {
                    self.grow(right(&b, f, c, 7), d);
                }
            }
            Kind::PortalRoom => self.portal = true,
            Kind::Library | Kind::FillerCorridor => {}
        }
    }
}

impl Stronghold {
    /// v0.16 Track E, generation 5: `StrongholdStructure.generatePieces` for
    /// the start chunk `chunk`. Each try reseeds with
    /// `setLargeFeatureSeed(seed + tries, chunk)`, grows the pieces from a
    /// spiral staircase facing a random way, and sinks them with
    /// `moveBelowSeaLevel(63, -64, random, 10)`, until one has a portal room.
    pub fn generate_java(seed: u64, chunk: IVec2) -> Stronghold {
        Self::generate_between(seed, chunk, (SEA_LEVEL, super::chunk::WORLD_MIN_Y))
    }

    /// [`Stronghold::generate_java`] in a world with this sea level and
    /// lowest y ([`RingBiomes::depths`]).
    fn generate_between(seed: u64, chunk: IVec2, (sea_level, lowest_y): (i32, i32)) -> Stronghold {
        let corner = chunk * 16 + IVec2::splat(2);
        for tries in 0u64.. {
            let rng = super::java_pieces::large_feature_random(seed.wrapping_add(tries), chunk);
            let mut b = JavaBuilder {
                rng,
                pieces: Vec::new(),
                pending: Vec::new(),
                weights: weights(),
                previous: None,
                imposed: None,
                portal: false,
            };
            let facing = super::java_pieces::random_horizontal(&mut b.rng);
            let bounds = super::java_pieces::make_box(IVec3::new(corner.x, 64, corner.y), facing, 5, 11, 5);
            b.pieces.push(Piece {
                kind: Kind::StairsDown,
                facing,
                bounds,
                depth: 0,
                door: Door::Opening,
                flags: 0,
                variant: hash3(bounds.min.x, bounds.min.y, bounds.min.z, SALT),
                java: true,
            });
            b.add_children(0);
            while !b.pending.is_empty() {
                let i = b.rng.next_bounded(b.pending.len() as i32) as usize;
                let piece = b.pending.remove(i);
                b.add_children(piece);
            }
            let all = b.pieces.iter().fold(bounds, |acc, p| acc.union(&p.bounds));
            let dy = super::java_pieces::below_sea_level_shift(&all, sea_level, lowest_y, &mut b.rng, BELOW_SEA);
            if !b.portal {
                continue;
            }
            let shift = IVec3::new(0, dy, 0);
            for p in &mut b.pieces {
                p.bounds = p.bounds.shifted(shift);
            }
            return Stronghold { pieces: b.pieces, bounds: all.shifted(shift) };
        }
        unreachable!("the tries never run out")
    }
}

/// Java's concentric ring placement: the start corner (block 2, 2 of a
/// chunk) of every stronghold.
fn ring_positions(seed: u64) -> Vec<IVec2> {
    let mut rng = Rng(seed ^ SALT);
    let mut angle = rng.unit() * std::f64::consts::TAU;
    let (mut ring, mut in_ring, mut spread) = (0u32, 0u32, FIRST_RING);
    let mut out = Vec::with_capacity(COUNT);
    for i in 0..COUNT {
        let dist = 4.0 * RING_DISTANCE + RING_DISTANCE * ring as f64 * 6.0 + (rng.unit() - 0.5) * RING_DISTANCE * 2.5;
        let chunk = IVec2::new((angle.cos() * dist).round() as i32, (angle.sin() * dist).round() as i32);
        out.push(chunk * 16 + IVec2::splat(2));
        angle += std::f64::consts::TAU / spread as f64;
        in_ring += 1;
        if in_ring == spread {
            ring += 1;
            in_ring = 0;
            spread += 2 * spread / (ring + 1);
            spread = spread.min((COUNT - 1 - i) as u32);
            angle += rng.unit() * std::f64::consts::TAU;
        }
    }
    out
}

/// v0.16 Track E, generation 5: `ChunkGeneratorStructureState
/// .generateRingPositions` drawing from Java's random sequence (seeded with
/// the world seed): the first angle, each position's distance and its
/// biome-search fork, the next ring's turn, and `spread = min(spread,
/// count - i)`. Java then moves each position to a random
/// `#stronghold_biased_to` biome within 112 blocks: generations 5 and 6
/// keep the ring position (see the Track E record); generation 7 searches
/// as Java does ([`biome_search`]).
fn java_ring_positions(seed: u64) -> Vec<IVec2> {
    java_rings(seed).into_iter().map(|(corner, _)| corner).collect()
}

/// [`java_ring_positions`] with each position's `random.fork()` seed, the
/// seed of its biome search's `LegacyRandomSource`.
fn java_rings(seed: u64) -> Vec<(IVec2, i64)> {
    use super::java_pieces::{next_double, next_long};
    let mut rng = crate::enchant::JavaRandom::new(seed as i64);
    let mut angle = next_double(&mut rng) * std::f64::consts::TAU;
    let (mut circle, mut in_circle, mut spread) = (0i32, 0i32, FIRST_RING as i32);
    let mut out = Vec::with_capacity(COUNT);
    for i in 0..COUNT as i32 {
        let dist = 4.0 * RING_DISTANCE
            + RING_DISTANCE * f64::from(circle) * 6.0
            + (next_double(&mut rng) - 0.5) * (RING_DISTANCE * 2.5);
        let chunk = IVec2::new((angle.cos() * dist).round() as i32, (angle.sin() * dist).round() as i32);
        // `random.fork()` for the biome search.
        let fork = next_long(&mut rng);
        out.push((chunk * 16 + IVec2::splat(2), fork));
        angle += std::f64::consts::TAU / f64::from(spread);
        in_circle += 1;
        if in_circle == spread {
            circle += 1;
            in_circle = 0;
            spread += 2 * spread / (circle + 1);
            spread = spread.min(COUNT as i32 - i);
            angle += next_double(&mut rng) * std::f64::consts::TAU;
        }
    }
    out
}

/// Java 26.4's `#minecraft:stronghold_biased_to` biome tag: 26.3's and the
/// ice caves (v1.9 Track 5), which only generation 11 worlds have.
pub const BIASED_TO: [&str; 39] = [
    "plains",
    "sunflower_plains",
    "snowy_plains",
    "ice_spikes",
    "desert",
    "forest",
    "flower_forest",
    "birch_forest",
    "dark_forest",
    "pale_garden",
    "old_growth_birch_forest",
    "old_growth_pine_taiga",
    "old_growth_spruce_taiga",
    "taiga",
    "snowy_taiga",
    "savanna",
    "savanna_plateau",
    "windswept_hills",
    "windswept_gravelly_hills",
    "windswept_forest",
    "windswept_savanna",
    "jungle",
    "sparse_jungle",
    "bamboo_jungle",
    "badlands",
    "eroded_badlands",
    "wooded_badlands",
    "meadow",
    "cherry_grove",
    "grove",
    "snowy_slopes",
    "frozen_peaks",
    "jagged_peaks",
    "stony_peaks",
    "mushroom_fields",
    "dripstone_caves",
    "lush_caves",
    "sulfur_caves",
    "ice_caves",
];

/// The biomes a stronghold's ring position is moved towards.
pub trait RingBiomes {
    /// Whether the biome at block `(x, 0, z)` is in
    /// `#stronghold_biased_to` (Java samples the noise biome at y 0).
    fn stronghold_biased(&self, x: i32, z: i32) -> bool;
    /// Whether the world has strongholds.
    fn allowed(&self) -> bool {
        true
    }
    /// `ChunkGenerator.getSeaLevel` and `getMinY`, which a stronghold is
    /// sunk between.
    fn depths(&self) -> (i32, i32) {
        (SEA_LEVEL, super::chunk::WORLD_MIN_Y)
    }
    /// Whether the world has one biome only (`FixedBiomeSource`), which is
    /// searched by a draw instead of a look round.
    fn one_biome(&self) -> bool {
        false
    }
}

impl RingBiomes for super::terrain::Generator {
    fn stronghold_biased(&self, x: i32, z: i32) -> bool {
        BIASED_TO.contains(&self.biome_at(IVec3::new(x, 0, z)).name())
    }

    fn allowed(&self) -> bool {
        self.dimension == super::terrain::Dimension::Overworld && self.allows(StructureSet::Strongholds)
    }

    fn depths(&self) -> (i32, i32) {
        (self.sea_level(), self.lowest_y())
    }

    fn one_biome(&self) -> bool {
        self.fixed_biome().is_some()
    }
}

/// Java's biome search radius for a ring position, in blocks.
const SEARCH_RADIUS: i32 = 112;

/// v1.0 final F5 (generation 7): `ChunkGeneratorStructureState
/// .generateRingPositions`' move of a ring position (start corner
/// `corner`) by `BiomeSource.findBiomeHorizontal(chunk centre, y 0, 112,
/// #stronghold_biased_to, fork)`: every quart cell of the 57 × 57 square
/// round the chunk's centre, z then x, keeping each matching cell with
/// probability `1 / (matches so far + 1)` (`nextInt(found + 1) == 0`, the
/// first match taken without a draw). The stronghold starts in the chunk of
/// the cell kept, or stays put where none matches.
fn biome_search(biomes: &dyn RingBiomes, corner: IVec2, fork: i64) -> IVec2 {
    let chunk = corner.div_euclid(IVec2::splat(16));
    let centre = chunk * 16 + IVec2::splat(8);
    let (qx, qz, radius) = (centre.x >> 2, centre.y >> 2, SEARCH_RADIUS >> 2);
    let mut random = crate::enchant::JavaRandom::new(fork);
    let mut kept = None;
    let mut found = 0;
    for z in -radius..=radius {
        for x in -radius..=radius {
            let (bx, bz) = ((qx + x) << 2, (qz + z) << 2);
            if biomes.stronghold_biased(bx, bz) {
                if kept.is_none() || random.next_bounded(found + 1) == 0 {
                    kept = Some(IVec2::new(bx, bz));
                }
                found += 1;
            }
        }
    }
    kept.map_or(corner, |p| (p >> 4) * 16 + IVec2::splat(2))
}

/// v1.14 Track 14: [`biome_search`] in a world of one biome
/// (`FixedBiomeSource.findBiomeHorizontal`): anywhere in the square if the
/// biome is one of the tag's.
fn one_biome_search(biomes: &dyn RingBiomes, corner: IVec2, fork: i64) -> IVec2 {
    if !biomes.stronghold_biased(corner.x, corner.y) {
        return corner;
    }
    let centre = corner.div_euclid(IVec2::splat(16)) * 16 + IVec2::splat(8);
    let mut random = crate::enchant::JavaRandom::new(fork);
    let mut draw = || random.next_bounded(2 * SEARCH_RADIUS + 1) - SEARCH_RADIUS;
    let at = centre + IVec2::new(draw(), draw());
    (at >> 4) * 16 + IVec2::splat(2)
}

/// Every stronghold of one overworld, with cached layouts.
pub struct Strongholds {
    seed: u64,
    /// The seed their rings are drawn from.
    ring_seed: u64,
    /// Generation 5 places and lays out strongholds by Java's random sequence.
    generation: super::terrain::Generation,
    starts: OnceLock<Vec<IVec2>>,
    /// Each ring position's biome-search fork seed (generation 5 on).
    forks: OnceLock<Vec<i64>>,
    /// Generation 7's start corners after the biome search, worked out
    /// when a stronghold is first needed.
    moved: Vec<OnceLock<IVec2>>,
    cache: Mutex<FxHashMap<usize, Arc<Stronghold>>>,
}

impl Strongholds {
    pub fn new(seed: u64) -> Self {
        Self::with_generation(seed, super::terrain::Generation::LATEST)
    }

    pub fn with_generation(seed: u64, generation: super::terrain::Generation) -> Self {
        Self::with_ring_seed(seed, seed, generation)
    }

    /// v1.14 Track 14: strongholds whose rings are another seed's, as in
    /// every flat world (`ChunkGeneratorStructureState.createForFlat` draws
    /// them from seed 0). What they are built of is still the world's.
    pub fn with_ring_seed(seed: u64, ring_seed: u64, generation: super::terrain::Generation) -> Self {
        Self {
            seed,
            ring_seed,
            generation,
            starts: OnceLock::new(),
            forks: OnceLock::new(),
            moved: (0..COUNT).map(|_| OnceLock::new()).collect(),
            cache: Mutex::new(FxHashMap::default()),
        }
    }

    fn java(&self) -> bool {
        self.generation >= super::terrain::Generation::V5
    }

    /// The ring positions (start corners before generation 7's biome
    /// search) of all 128 strongholds.
    pub fn starts(&self) -> &[IVec2] {
        let seed = self.ring_seed;
        self.starts.get_or_init(|| if self.java() { java_ring_positions(seed) } else { ring_positions(seed) })
    }

    /// Whether ring positions move to a nearby `#stronghold_biased_to`
    /// biome (generation 7).
    fn searches(&self) -> bool {
        self.generation >= super::terrain::Generation::V7
    }

    /// How far a stronghold's start can lie from its ring position.
    fn moved_by(&self) -> i32 {
        if self.searches() { SEARCH_RADIUS + 16 } else { 0 }
    }

    /// The start corner of stronghold `i`: its ring position, moved by the
    /// biome search in generation 7.
    pub fn start(&self, biomes: &dyn RingBiomes, i: usize) -> IVec2 {
        let ring = self.starts()[i];
        if !self.searches() {
            return ring;
        }
        *self.moved[i].get_or_init(|| {
            let forks = self.forks.get_or_init(|| java_rings(self.ring_seed).into_iter().map(|(_, f)| f).collect());
            let search = if biomes.one_biome() { one_biome_search } else { biome_search };
            search(biomes, ring, forks[i])
        })
    }

    fn get(&self, biomes: &dyn RingBiomes, i: usize) -> Arc<Stronghold> {
        if let Some(s) = self.cache.lock().unwrap().get(&i) {
            return s.clone();
        }
        let start = self.start(biomes, i);
        let stronghold = Arc::new(if self.java() {
            Stronghold::generate_between(self.seed, start.div_euclid(IVec2::splat(16)), biomes.depths())
        } else {
            let rng = Rng(hash3(start.x, 0, start.y, self.seed ^ SALT));
            Stronghold::generate(rng, start.x, start.y)
        });
        self.cache.lock().unwrap().entry(i).or_insert(stronghold).clone()
    }

    /// Strongholds with blocks in the columns from `min` to `max`.
    pub fn near(&self, biomes: &dyn RingBiomes, min: IVec2, max: IVec2) -> Vec<Arc<Stronghold>> {
        let mut out = Vec::new();
        if !biomes.allowed() {
            return out;
        }
        let reach = EXTENT + self.moved_by();
        for (i, &s) in self.starts().iter().enumerate() {
            if (s - reach).cmpgt(max).any() || (s + reach).cmplt(min).any() {
                continue;
            }
            let s = self.start(biomes, i);
            if (s - EXTENT).cmpgt(max).any() || (s + EXTENT).cmplt(min).any() {
                continue;
            }
            let sh = self.get(biomes, i);
            let b = sh.bounds;
            if b.min.x <= max.x && b.max.x >= min.x && b.min.z <= max.y && b.max.z >= min.y {
                out.push(sh);
            }
        }
        out
    }

    /// The start chunk of the stronghold a search from `p` leads to
    /// (`ChunkGenerator.getNearestGeneratedStructure` for concentric rings):
    /// the one the middle of whose chunk is closest across the ground, the
    /// height being the same for all; the first of two as close.
    pub(super) fn closest(&self, biomes: &dyn RingBiomes, p: IVec3) -> Option<IVec2> {
        if !biomes.allowed() {
            return None;
        }
        // Start corners are block (2, 2) of their chunks.
        let here = IVec2::new(p.x, p.z) - 6;
        self.closest_start(biomes, here).map(|i| self.start(biomes, i).div_euclid(IVec2::splat(16)))
    }

    /// The stronghold whose start corner is closest to `here`.
    fn closest_start(&self, biomes: &dyn RingBiomes, here: IVec2) -> Option<usize> {
        let ring = |i: usize| (self.starts()[i] - here).as_vec2().length();
        let closest_ring = (0..self.starts().len()).map(ring).reduce(f32::min)?;
        // Only ring positions that could still be nearest once moved.
        let slack = 2.0 * std::f32::consts::SQRT_2 * self.moved_by() as f32;
        (0..self.starts().len())
            .filter(|&i| ring(i) <= closest_ring + slack)
            .min_by_key(|&i| (self.start(biomes, i) - here).as_i64vec2().length_squared())
    }

    /// The staircase of the stronghold nearest `p`.
    pub fn nearest(&self, biomes: &dyn RingBiomes, p: IVec3) -> Option<IVec3> {
        if !biomes.allowed() {
            return None;
        }
        let i = self.closest_start(biomes, IVec2::new(p.x, p.z))?;
        let s = self.start(biomes, i);
        Some(IVec3::new(s.x + 2, self.get(biomes, i).pieces[0].bounds.min.y, s.y + 2))
    }

    /// Paints the stronghold pieces touching the chunk at `base`.
    pub fn paint(&self, biomes: &dyn RingBiomes, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        let chunk = Bounds { min: base, max: top };
        let solid = |_: i32, _: i32, _: i32, _: i32| false;
        for sh in self.near(biomes, IVec2::new(base.x, base.z), IVec2::new(top.x, top.z)) {
            for piece in sh.pieces.iter().filter(|p| p.bounds.intersects(&chunk)) {
                Paint { blocks: &mut *blocks, base, top, piece, open: &solid, pillar: Block::STONE_BRICKS }.piece();
            }
        }
    }

    /// v1.14 Track 14: the water of the fountains in chunk `cpos`, which
    /// `placeBlock` sets flowing. Rooms in thin flat land have no floor to
    /// keep it.
    pub fn fountains(&self, biomes: &dyn RingBiomes, cpos: IVec3) -> Vec<IVec3> {
        let base = cpos * CHUNK_SIZE_I;
        let chunk = Bounds { min: base, max: base + IVec3::splat(CHUNK_SIZE_I - 1) };
        let near = self.near(biomes, IVec2::new(base.x, base.z), IVec2::new(chunk.max.x, chunk.max.z));
        let rooms = near.iter().flat_map(|s| &s.pieces).filter(|p| p.kind == Kind::RoomCrossing && p.flags == 1);
        rooms.map(|p| p.world(5, 4, 5)).filter(|p| chunk.contains(*p)).collect()
    }

    /// Chests and the silverfish spawner strongholds put in a chunk.
    pub fn features(&self, biomes: &dyn RingBiomes, cpos: IVec3) -> Vec<(IVec3, Feature)> {
        let base = cpos * CHUNK_SIZE_I;
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        let chunk = Bounds { min: base, max: top };
        let mut out = Vec::new();
        for sh in self.near(biomes, IVec2::new(base.x, base.z), IVec2::new(top.x, top.z)) {
            for p in sh.pieces.iter().filter(|p| p.bounds.intersects(&chunk)) {
                let found: &[(IVec3, Feature)] = &match p.kind {
                    Kind::ChestCorridor => {
                        vec![(p.world(3, 2, 3), Feature::StrongholdChest(p.variant << 2 | CORRIDOR))]
                    }
                    Kind::RoomCrossing if p.flags == 2 => {
                        vec![(p.world(3, 4, 8), Feature::StrongholdChest(p.variant << 2 | CROSSING))]
                    }
                    Kind::Library => {
                        let mut v = vec![(p.world(5, 1, 5), Feature::StrongholdChest(p.variant << 2 | LIBRARY))];
                        if p.flags & 1 == 1 {
                            v.push((
                                p.world(11, 6, 1),
                                Feature::StrongholdChest(p.variant.rotate_left(7) << 2 | LIBRARY),
                            ));
                        }
                        v
                    }
                    Kind::PortalRoom => vec![(p.world(5, 3, 6), Feature::Spawner(MobKind::Silverfish))],
                    _ => vec![],
                };
                out.extend(found.iter().copied().filter(|(q, _)| chunk.contains(*q)));
            }
        }
        out
    }
}

/// Loot table tags mixed into a piece's seed.
const CORRIDOR: u64 = 1;
const CROSSING: u64 = 2;
const LIBRARY: u64 = 3;

/// Fills a stronghold chest; the table is picked by the seed's tag.
pub fn loot(seed: u64) -> Chest {
    super::loot::table(
        seed,
        match seed & 3 {
            CROSSING => "stronghold_crossing",
            LIBRARY => "stronghold_library",
            _ => "stronghold_corridor",
        },
    )
}

const AIR: Block = Block::AIR;
const BRICKS: Block = Block::STONE_BRICKS;
const SLAB: Block = Block::STONE_SLAB;
const BARS: Block = Block::IRON_BARS;

impl Paint<'_, Piece> {
    /// Java's random stone selector: cracked one time in five, mossy three
    /// in ten, plain otherwise, by position.
    fn stone(&self, x: i32, y: i32, z: i32) -> Block {
        let p = self.piece.world(x, y, z);
        match hash3(p.x, p.y, p.z, self.piece.variant) % 100 {
            0..20 => Block::CRACKED_STONE_BRICKS,
            20..50 => Block::MOSSY_STONE_BRICKS,
            // v0.16 Track E: `SmoothStoneSelector`'s 0.5..0.55 band.
            50..55 if self.piece.java => super::infested::INFESTED_STONE_BRICKS,
            _ => BRICKS,
        }
    }

    /// Java's `generateBox(..., skipAir, random, SMOOTH_STONE_SELECTOR)`:
    /// random stone bricks on the shell, air inside; with `skip_air`, cells
    /// that are already air (caves) stay open.
    #[allow(clippy::too_many_arguments)]
    fn shell(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, skip_air: bool) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let Some(i) = self.cell(x, y, z) else { continue };
                    if skip_air && self.blocks[i] == AIR {
                        continue;
                    }
                    let edge = x == x0 || x == x1 || y == y0 || y == y1 || z == z0 || z == z1;
                    self.blocks[i] = if edge { self.stone(x, y, z) } else { AIR };
                }
            }
        }
    }

    /// Java's `generateSmallDoor`: a 3x3 doorway at `(x, y, z)`.
    fn door(&mut self, door: Door, x: i32, y: i32, z: i32) {
        match door {
            Door::Opening => self.fill(x, y, z, x + 2, y + 2, z, AIR),
            Door::Wood => {
                self.fill(x, y, z, x, y + 2, z, BRICKS);
                self.fill(x + 2, y, z, x + 2, y + 2, z, BRICKS);
                self.set(x + 1, y + 2, z, BRICKS);
                let facing = self.piece.turn(Facing::South);
                self.set(x + 1, y, z, Block::door(facing, false, false));
                self.set(x + 1, y + 1, z, Block::door(facing, false, true));
            }
            Door::Iron => {
                self.fill(x, y, z, x, y + 2, z, BRICKS);
                self.fill(x + 2, y, z, x + 2, y + 2, z, BRICKS);
                self.set(x + 1, y + 2, z, BRICKS);
                let facing = self.piece.turn(Facing::South);
                self.set(x + 1, y, z, redstone_blocks::iron_door(facing, false, false));
                self.set(x + 1, y + 1, z, redstone_blocks::iron_door(facing, false, true));
                // `placeBlock` does not rotate block states, so Java's buttons
                // face world north and south whatever the piece's orientation.
                let button = |facing: Facing| redstone_blocks::button(facing as u8 + 1, false, false);
                self.set(x + 2, y + 1, z + 1, button(Facing::North));
                self.set(x + 2, y + 1, z - 1, button(Facing::South));
            }
            Door::Grates => {
                self.fill(x + 1, y, z, x + 1, y + 1, z, AIR);
                self.fill(x, y, z, x, y + 1, z, BARS);
                self.fill(x + 2, y, z, x + 2, y + 1, z, BARS);
                self.fill(x, y + 2, z, x + 2, y + 2, z, BARS);
            }
        }
    }

    fn piece(&mut self) {
        let p = *self.piece;
        match p.kind {
            Kind::StairsDown => self.stairs_down(),
            Kind::Straight => {
                self.shell(0, 0, 0, 4, 4, 6, true);
                self.door(p.door, 1, 1, 0);
                self.door(Door::Opening, 1, 1, 6);
                if p.flags & 1 == 1 {
                    self.fill(0, 1, 2, 0, 3, 4, AIR);
                }
                if p.flags & 2 == 2 {
                    self.fill(4, 1, 2, 4, 3, 4, AIR);
                }
            }
            Kind::ChestCorridor => {
                self.shell(0, 0, 0, 4, 4, 6, true);
                self.door(p.door, 1, 1, 0);
                self.door(Door::Opening, 1, 1, 6);
                self.fill(3, 1, 2, 3, 1, 4, BRICKS);
                for (x, y, z) in [(3, 1, 1), (3, 1, 5), (3, 2, 2), (3, 2, 4)] {
                    self.set(x, y, z, SLAB);
                }
                self.fill(2, 1, 2, 2, 1, 4, SLAB);
                self.set(3, 2, 3, self.facing(Block::CHEST, Facing::West));
            }
            Kind::StraightStairsDown => {
                self.shell(0, 0, 0, 4, 10, 7, true);
                self.door(p.door, 1, 7, 0);
                self.door(Door::Opening, 1, 1, 7);
                let steps = self.stairs(Block::COBBLESTONE, Facing::North);
                for i in 0..6 {
                    self.fill(1, 6 - i, 1 + i, 3, 6 - i, 1 + i, steps);
                    if i < 5 {
                        self.fill(1, 5 - i, 1 + i, 3, 5 - i, 1 + i, BRICKS);
                    }
                }
            }
            Kind::LeftTurn | Kind::RightTurn => {
                self.shell(0, 0, 0, 4, 4, 4, true);
                self.door(p.door, 1, 1, 0);
                // Java opens a left turn's local west side only when it
                // faces north or east (east otherwise), a right turn the
                // other way round; earlier generations mirror the doorway.
                let west = if p.java {
                    (p.kind == Kind::LeftTurn) == matches!(p.facing, Facing::North | Facing::East)
                } else {
                    p.kind == Kind::LeftTurn
                };
                let x = if west { 0 } else { 4 };
                self.fill(x, 1, 1, x, 3, 3, AIR);
            }
            Kind::FillerCorridor => {
                // `FillerCorridor.postProcess`: plain stone bricks round an
                // air core, `steps` long.
                for i in 0..p.length() {
                    self.fill(0, 0, i, 4, 4, i, BRICKS);
                    self.fill(1, 1, i, 3, 3, i, AIR);
                }
            }
            Kind::RoomCrossing => self.room_crossing(),
            Kind::PrisonHall => self.prison_hall(),
            Kind::FiveCrossing => self.five_crossing(),
            Kind::Library => self.library(),
            Kind::PortalRoom => self.portal_room(),
        }
    }

    /// The spiral staircase the stronghold starts from (and more like it).
    fn stairs_down(&mut self) {
        self.shell(0, 0, 0, 4, 10, 4, true);
        self.door(self.piece.door, 1, 7, 0);
        self.door(Door::Opening, 1, 1, 4);
        let bricks =
            [(2, 6, 1), (1, 5, 1), (1, 5, 2), (1, 4, 3), (2, 4, 3), (3, 3, 3), (3, 3, 2), (3, 2, 1), (2, 2, 1)];
        for (x, y, z) in bricks.into_iter().chain([(1, 1, 1), (1, 1, 2)]) {
            self.set(x, y, z, BRICKS);
        }
        for (x, y, z) in [(1, 6, 1), (1, 5, 3), (3, 4, 3), (3, 3, 1), (1, 2, 1), (1, 1, 3)] {
            self.set(x, y, z, SLAB);
        }
    }

    /// A large room crossed by three exits: plain, a pillar, a fountain or
    /// a balcony with a chest (Java's four room types).
    fn room_crossing(&mut self) {
        self.shell(0, 0, 0, 10, 6, 10, true);
        self.door(self.piece.door, 4, 1, 0);
        self.fill(4, 1, 10, 6, 3, 10, AIR);
        self.fill(0, 1, 4, 0, 3, 6, AIR);
        self.fill(10, 1, 4, 10, 3, 6, AIR);
        match self.piece.flags {
            0 => {
                self.fill(4, 1, 4, 6, 6, 6, BRICKS);
                for (x, z) in [(5, 3), (5, 7), (3, 5), (7, 5)] {
                    self.set(x, 1, z, SLAB);
                }
            }
            1 => {
                for i in 0..5 {
                    self.set(3, 1, 3 + i, Block::COBBLESTONE);
                    self.set(7, 1, 3 + i, Block::COBBLESTONE);
                    self.set(3 + i, 1, 3, Block::COBBLESTONE);
                    self.set(3 + i, 1, 7, Block::COBBLESTONE);
                }
                self.fill(5, 1, 5, 5, 3, 5, BRICKS);
                self.set(5, 4, 5, Block::WATER);
            }
            2 => {
                // A cobblestone balcony round the walls, reached by a ladder.
                for i in 1..=9 {
                    self.set(1, 3, i, Block::COBBLESTONE);
                    self.set(9, 3, i, Block::COBBLESTONE);
                    self.set(i, 3, 1, Block::COBBLESTONE);
                    self.set(i, 3, 9, Block::COBBLESTONE);
                }
                self.fill(5, 3, 1, 5, 3, 1, Block::COBBLESTONE);
                let ladder = self.facing(Block::LADDER, Facing::West);
                self.fill(9, 1, 3, 9, 3, 3, ladder);
                self.set(3, 4, 8, self.facing(Block::CHEST, Facing::North));
            }
            _ => {}
        }
    }

    /// Cells behind iron bars, with iron doors.
    fn prison_hall(&mut self) {
        self.shell(0, 0, 0, 8, 4, 10, true);
        self.door(self.piece.door, 1, 1, 0);
        self.fill(1, 1, 10, 3, 3, 10, AIR);
        for z in [1, 3, 7, 9] {
            self.fill(4, 1, z, 4, 3, z, BRICKS);
        }
        self.fill(4, 1, 4, 4, 3, 6, BARS);
        self.fill(5, 1, 5, 7, 3, 5, BARS);
        self.set(4, 3, 2, BARS);
        self.set(4, 3, 8, BARS);
        let facing = self.piece.turn(Facing::West);
        for z in [2, 8] {
            self.set(4, 1, z, redstone_blocks::iron_door(facing, false, false));
            self.set(4, 2, z, redstone_blocks::iron_door(facing, false, true));
        }
    }

    /// A tall junction with a raised walkway; exits low and high on each
    /// side by chance.
    fn five_crossing(&mut self) {
        let f = self.piece.flags;
        self.shell(0, 0, 0, 9, 8, 10, true);
        self.door(self.piece.door, 4, 3, 0);
        if f & 1 != 0 {
            self.fill(0, 3, 1, 0, 5, 3, AIR);
        }
        if f & 4 != 0 {
            self.fill(9, 3, 1, 9, 5, 3, AIR);
        }
        if f & 2 != 0 {
            self.fill(0, 5, 7, 0, 7, 9, AIR);
        }
        if f & 8 != 0 {
            self.fill(9, 5, 7, 9, 7, 9, AIR);
        }
        self.fill(5, 1, 10, 7, 3, 10, AIR);
        self.fill(1, 2, 1, 8, 2, 6, BRICKS);
        self.fill(4, 1, 5, 4, 4, 9, BRICKS);
        self.fill(8, 1, 5, 8, 4, 9, BRICKS);
        self.fill(1, 4, 7, 3, 4, 9, BRICKS);
        self.fill(1, 3, 5, 3, 3, 6, BRICKS);
        self.fill(1, 3, 4, 3, 3, 4, SLAB);
        self.fill(1, 4, 6, 3, 4, 6, SLAB);
        self.fill(5, 1, 7, 7, 1, 8, BRICKS);
        self.fill(5, 1, 9, 7, 1, 9, SLAB);
        self.fill(5, 2, 7, 7, 2, 7, SLAB);
        self.fill(4, 5, 7, 4, 5, 9, SLAB);
        self.fill(8, 5, 7, 8, 5, 9, SLAB);
        self.fill(5, 5, 7, 7, 5, 9, BRICKS);
    }

    /// Walls of bookshelves between oak pillars, rows of shelves, cobwebs,
    /// and in tall libraries a balcony with a railing and a ladder.
    fn library(&mut self) {
        let tall = self.piece.flags & 1 == 1;
        let h = if tall { 10 } else { 5 };
        self.shell(0, 0, 0, 13, h, 14, true);
        self.door(self.piece.door, 4, 1, 0);
        // Java's 7% cobwebs.
        for y in 1..=4 {
            for z in 1..=13 {
                for x in 2..=11 {
                    let w = self.piece.world(x, y, z);
                    if hash3(w.x, w.y, w.z, self.piece.variant ^ 0x77) % 100 < 7 {
                        self.set(x, y, z, Block::COBWEB);
                    }
                }
            }
        }
        let shelf_top = if tall { h - 1 } else { 4 };
        for z in 1..=13 {
            let block = if (z - 1) % 4 == 0 { Block::PLANKS } else { Block::BOOKSHELF };
            self.fill(1, 1, z, 1, shelf_top, z, block);
            self.fill(12, 1, z, 12, shelf_top, z, block);
        }
        for z in (3..12).step_by(2) {
            for x in [3, 6, 9] {
                self.fill(x, 1, z, x + 1, 3, z, Block::BOOKSHELF);
            }
        }
        if tall {
            // The balcony: planks round the walls at y = 5 with a fence rail.
            for z in 1..=13 {
                self.fill(1, 5, z, 3, 5, z, Block::PLANKS);
                self.fill(10, 5, z, 12, 5, z, Block::PLANKS);
            }
            self.fill(4, 5, 1, 9, 5, 2, Block::PLANKS);
            self.fill(4, 5, 12, 9, 5, 13, Block::PLANKS);
            self.fill(4, 6, 3, 9, 6, 3, Block::OAK_FENCE);
            self.fill(4, 6, 11, 9, 6, 11, Block::OAK_FENCE);
            self.fill(3, 6, 3, 3, 6, 11, Block::OAK_FENCE);
            self.fill(10, 6, 3, 10, 6, 11, Block::OAK_FENCE);
            self.fill(4, 1, 13, 4, 5, 13, AIR);
            let ladder = self.facing(Block::LADDER, Facing::North);
            self.fill(4, 1, 13, 4, 5, 13, ladder);
            self.set(11, 6, 1, self.facing(Block::CHEST, Facing::South));
        }
        self.set(5, 1, 5, self.facing(Block::CHEST, Facing::South));
    }

    /// Lava under a raised ring of twelve End portal frames, stairs up past
    /// a silverfish spawner, and barred windows.
    fn portal_room(&mut self) {
        self.shell(0, 0, 0, 10, 7, 15, false);
        self.door(Door::Grates, 4, 1, 0);
        self.fill(1, 6, 1, 1, 6, 14, BRICKS);
        self.fill(9, 6, 1, 9, 6, 14, BRICKS);
        self.fill(2, 6, 1, 8, 6, 2, BRICKS);
        self.fill(2, 6, 14, 8, 6, 14, BRICKS);
        self.fill(1, 1, 1, 2, 1, 4, BRICKS);
        self.fill(8, 1, 1, 9, 1, 4, BRICKS);
        self.fill(1, 1, 1, 1, 1, 3, Block::LAVA);
        self.fill(9, 1, 1, 9, 1, 3, Block::LAVA);
        self.fill(3, 1, 8, 7, 2, 12, BRICKS);
        self.fill(4, 1, 9, 6, 2, 11, Block::LAVA);
        for z in (3..=13).step_by(2) {
            self.fill(0, 3, z, 0, 4, z, BARS);
            self.fill(10, 3, z, 10, 4, z, BARS);
        }
        let up = self.stairs(BRICKS, Facing::South);
        self.fill(4, 1, 5, 6, 1, 5, up);
        self.fill(4, 1, 6, 6, 1, 7, BRICKS);
        self.fill(4, 2, 6, 6, 2, 6, up);
        self.fill(4, 2, 7, 6, 2, 7, BRICKS);
        // Twelve frames facing in, each with an eye one time in ten.
        let mut rng = Rng(self.piece.variant ^ 0xE7E);
        let mut frames = Vec::with_capacity(12);
        for x in 4..=6 {
            frames.push((x, 8, Facing::South));
            frames.push((x, 12, Facing::North));
        }
        for z in 9..=11 {
            frames.push((3, z, Facing::East));
            frames.push((7, z, Facing::West));
        }
        let mut all_eyes = true;
        for (x, z, inward) in frames {
            let eye = rng.unit() > 0.9;
            all_eyes &= eye;
            let frame = Block(Block::END_PORTAL_FRAME.0 + if eye { 4 } else { 0 });
            self.set(x, 3, z, self.facing(frame, inward));
        }
        if all_eyes {
            self.fill(4, 3, 9, 6, 3, 11, Block::END_PORTAL);
        }
        self.set(5, 3, 6, Block::SPAWNER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No biome is `#stronghold_biased_to`: ring positions stay put.
    struct Nowhere;

    impl RingBiomes for Nowhere {
        fn stronghold_biased(&self, _: i32, _: i32) -> bool {
            false
        }
    }

    /// Biomes from a closure of the block position.
    struct Biased<F: Fn(i32, i32) -> bool>(F);

    impl<F: Fn(i32, i32) -> bool> RingBiomes for Biased<F> {
        fn stronghold_biased(&self, x: i32, z: i32) -> bool {
            (self.0)(x, z)
        }
    }

    /// `findBiomeHorizontal(…, 112, …, false)`: the chunk centre's 57 × 57
    /// quart square, z then x, reservoir-sampled with `nextInt(found + 1)`.
    #[test]
    fn ring_biome_search_follows_find_biome_horizontal() {
        let corner = IVec2::new(-20 * 16 + 2, 100 * 16 + 2);
        // Centre block (-312, 1608): quart (-78, 402).
        // Nothing matches: the position stays.
        assert_eq!(biome_search(&Nowhere, corner, 5), corner);
        // One matching cell: taken without a draw.
        let one = Biased(|x, z| (x, z) == ((-78 + 28) << 2, (402 - 28) << 2));
        assert_eq!(biome_search(&one, corner, 5), IVec2::new(((-50 << 2) >> 4) * 16 + 2, ((374 << 2) >> 4) * 16 + 2));
        // Cells outside the square are never sampled.
        let outside = Biased(|x, z| x == (-78 - 29) << 2 || z == (402 + 29) << 2);
        assert_eq!(biome_search(&outside, corner, 5), corner);
        // Every cell matching: Java's reservoir over the 3249 cells in order.
        let mut random = crate::enchant::JavaRandom::new(77);
        let mut kept = None;
        let mut found = 0;
        for z in -28..=28 {
            for x in -28..=28 {
                if kept.is_none() || random.next_bounded(found + 1) == 0 {
                    kept = Some(IVec2::new((-78 + x) << 2, (402 + z) << 2));
                }
                found += 1;
            }
        }
        let expected = (kept.unwrap() >> 4) * 16 + IVec2::splat(2);
        assert_eq!(biome_search(&Biased(|_, _| true), corner, 77), expected);
    }

    /// Generation 7 moves each ring position into a `#stronghold_biased_to`
    /// biome within 112 blocks of its chunk's centre where one is found;
    /// generation 6 keeps Java's ring positions.
    #[test]
    fn generation_7_strongholds_start_in_a_biased_biome_near_their_ring() {
        use crate::world::terrain::{Dimension, Generation, Generator};
        let g = Generator::with_generation(11, Dimension::Overworld, Generation::V7);
        let old = Generator::with_generation(11, Dimension::Overworld, Generation::V6);
        let started = std::time::Instant::now();
        let mut moved = 0;
        for i in 0..6 {
            let ring = g.strongholds.starts()[i];
            assert_eq!(old.strongholds.start(&old, i), ring);
            assert_eq!(old.strongholds.starts()[i], ring);
            let s = g.strongholds.start(&g, i);
            let centre = ring.div_euclid(IVec2::splat(16)) * 16 + IVec2::splat(8);
            let d = (s - IVec2::splat(2)) - (centre - IVec2::splat(8));
            assert!(d.abs().max_element() <= 112 + 16, "stronghold {i} moved {d} from its ring");
            if s != ring {
                moved += 1;
            }
            let chunk = s.div_euclid(IVec2::splat(16));
            let biased = (chunk.x * 16..chunk.x * 16 + 16)
                .step_by(4)
                .any(|x| (chunk.y * 16..chunk.y * 16 + 16).step_by(4).any(|z| g.stronghold_biased(x, z)));
            assert!(biased || s == ring, "stronghold {i} moved to a chunk with no biased biome");
            let eye = g.strongholds.nearest(&g, IVec3::new(s.x + 5, 70, s.y - 5)).unwrap();
            assert_eq!((eye.x, eye.z), (s.x + 2, s.y + 2), "eyes lead to the moved start");
        }
        assert!(moved > 0, "no ring position moved");
        eprintln!("six generation 7 ring searches took {:?}", started.elapsed());
    }

    #[test]
    fn only_corridor_chests_hold_golden_apples() {
        let with_apple = |tag: u64| {
            (0..20_000u64)
                .filter(|n| loot(n * 4 + tag).slots.iter().flatten().any(|s| s.item == Item::GOLDEN_APPLE))
                .count()
        };
        assert!(with_apple(CORRIDOR) > 0 && with_apple(0) > 0);
        assert_eq!((with_apple(CROSSING), with_apple(LIBRARY)), (0, 0));
    }

    #[test]
    fn rings_start_with_three_far_out_and_hold_128() {
        let s = Strongholds::new(7);
        let starts = s.starts();
        assert_eq!(starts.len(), COUNT);
        for p in &starts[..3] {
            let d = p.as_vec2().length();
            assert!((1280.0..=2816.0 + 64.0).contains(&d), "first ring at {d}");
        }
        assert!(starts[3].as_vec2().length() > 3000.0, "the second ring lies farther out");
    }

    #[test]
    fn layouts_reach_a_portal_room_without_overlaps() {
        let s = Strongholds::new(11);
        for i in 0..6 {
            let sh = s.get(&Nowhere, i);
            let n = |k: Kind| sh.pieces.iter().filter(|p| p.kind == k).count();
            assert_eq!(n(Kind::PortalRoom), 1);
            assert!(n(Kind::Library) <= 2 && n(Kind::FiveCrossing) <= 5 && n(Kind::RoomCrossing) <= 6);
            assert_eq!(sh.pieces[1].kind, Kind::FiveCrossing, "the start leads to a five-way crossing");
            for (j, p) in sh.pieces.iter().enumerate() {
                for q in &sh.pieces[j + 1..] {
                    // Java's `FillerCorridor.findPieceBox` reaches one block
                    // into the piece it stops against.
                    if p.kind == Kind::FillerCorridor || q.kind == Kind::FillerCorridor {
                        continue;
                    }
                    assert!(!p.bounds.intersects(&q.bounds), "{p:?} overlaps {q:?}");
                }
            }
            // `moveBelowSeaLevel` keeps the ceiling at or below sea - 10.
            assert!(sh.bounds.max.y <= SEA_LEVEL - BELOW_SEA && sh.bounds.min.y > -64, "{:?}", sh.bounds);
            assert!(sh.bounds.max.y < crate::world::terrain::SEA_LEVEL, "under the sea: {:?}", sh.bounds);
            // Eyes lead to the start.
            let start = s.starts()[i];
            let to = s.nearest(&Nowhere, IVec3::new(start.x + 5, 70, start.y - 5)).unwrap();
            assert_eq!((to.x, to.z), (start.x + 2, start.y + 2));
        }
    }

    /// Java's `randomSmallDoor` draws `nextInt(5)`: 0-1 opening, 2 wooden
    /// door, 3 grates and 4 the iron door with a stone button on each side.
    #[test]
    fn entry_doors_include_iron_doors_with_buttons() {
        use crate::world::redstone_blocks::{self, Component};
        let s = Strongholds::new(5);
        let mut seen = [0u32; 4];
        for i in 0..8 {
            let sh = s.get(&Nowhere, i);
            for piece in &sh.pieces {
                if piece.kind == Kind::PortalRoom {
                    continue; // Java fixes its entry as grates
                }
                let (base, top) = (piece.bounds.min - IVec3::new(2, 0, 2), piece.bounds.max + IVec3::new(2, 0, 2));
                let size = top - base + IVec3::ONE;
                let mut blocks = vec![AIR; (size.x * size.y * size.z) as usize];
                let solid = |_: i32, _: i32, _: i32, _: i32| false;
                Paint { blocks: &mut blocks, base, top, piece, open: &solid, pillar: Block::STONE_BRICKS }.piece();
                let count = |f: &dyn Fn(Block) -> bool| blocks.iter().filter(|&&b| f(b)).count();
                let iron = count(&|b| matches!(redstone_blocks::component(b), Some(Component::IronDoor { .. })));
                let buttons =
                    count(&|b| matches!(redstone_blocks::component(b), Some(Component::Button { wood: false, .. })));
                let wood = count(&|b| {
                    b.is_door() && !matches!(redstone_blocks::component(b), Some(Component::IronDoor { .. }))
                });
                // The prison hall's two cells add two iron doors of their own.
                let cells = if piece.kind == Kind::PrisonHall { 4 } else { 0 };
                assert_eq!(wood, if piece.door == Door::Wood { 2 } else { 0 }, "{piece:?}");
                match piece.door {
                    Door::Iron => {
                        assert_eq!(iron, 2 + cells, "{piece:?}");
                        assert!(buttons >= 1, "{piece:?}");
                        seen[3] += 1;
                    }
                    Door::Wood => {
                        assert_eq!(iron, cells, "{piece:?}");
                        seen[1] += 1;
                    }
                    Door::Opening | Door::Grates => {
                        assert_eq!((iron, buttons), (cells, 0), "{piece:?}");
                        seen[if piece.door == Door::Opening { 0 } else { 2 }] += 1;
                    }
                }
            }
        }
        assert!(seen.iter().all(|&n| n > 5), "every door type occurs: {seen:?}");
    }

    #[test]
    fn stronghold_loot_tables() {
        for seed in 0..100u64 {
            for tag in [CORRIDOR, CROSSING, LIBRARY] {
                let n = loot((seed << 2) | tag).slots.iter().flatten().count();
                let (lo, hi) = match tag {
                    CROSSING => (1, 27),
                    LIBRARY => (2, 27),
                    // Corridor rolls on the copper horse armor or disc blanks leave a slot empty.
                    _ => (0, 27),
                };
                assert!((lo..=hi).contains(&n), "tag {tag}: {n} stacks");
            }
        }
    }
}
