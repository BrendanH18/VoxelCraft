//! Overworld structures added in v0.6: desert pyramids, jungle temples,
//! swamp huts, igloos, pillager outposts, shipwrecks, ocean ruins and ocean
//! monuments; and v0.15's woodland mansions (generation 4, laid out by
//! [`super::mansion`]).
//!
//! Placement follows Java's `random_spread` structure sets: the world is
//! cut into regions of `spacing` 16×16 chunks and each region holds at
//! most one start, at a seeded offset that keeps starts `separation`
//! chunks apart (monuments use Java's triangular spread). A start is kept
//! when the biome at its centre allows the structure. Layouts are original
//! builds in the shape and materials of Java's, built once per start,
//! cached, and painted clipped into every chunk they cross.

pub mod camp_templates;
pub(super) mod ocean_ruins;
mod outpost_templates;
mod scattered;

/// The generated abandoned camp catalogue (`jigsaw::abandoned_camps`).
pub(super) fn camp_catalogue() -> String {
    camp_templates::catalogue()
}

use std::sync::{Arc, Mutex};

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;

#[cfg(test)]
use super::bastion::Loot as L;
use super::biome::Biome;
use super::block::{Block, Facing};
use super::chest::Chest;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, index};
use super::fortress::Feature;
use super::noise::hash3;
use super::overworld_blocks as ob;
use super::structure::{Bounds, Rng};
use super::terrain::{Dimension, Generator, SEA_LEVEL};
use crate::color::DyeColor;
use crate::enchant::JavaRandom;
use crate::inventory::Stack;
use crate::item::Item;
#[cfg(test)]
use crate::item::{ArmorMaterial, ArmorPiece, Tier, ToolKind};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    DesertPyramid,
    JungleTemple,
    SwampHut,
    Igloo,
    Outpost,
    Shipwreck,
    OceanRuin,
    Monument,
    /// v0.15 Track F: woodland mansions, in generation 4 only.
    Mansion,
    /// v0.16 Track D: the eighteen `abandoned_camp_<biome>` structures of
    /// the `abandoned_camp` set, in generation 5 only.
    AbandonedCamp,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::DesertPyramid,
        Kind::JungleTemple,
        Kind::SwampHut,
        Kind::Igloo,
        Kind::Outpost,
        Kind::Shipwreck,
        Kind::OceanRuin,
        Kind::Monument,
        Kind::Mansion,
        Kind::AbandonedCamp,
    ];

    /// Java's structure id.
    pub fn name(self) -> &'static str {
        match self {
            Kind::DesertPyramid => "desert_pyramid",
            Kind::JungleTemple => "jungle_pyramid",
            Kind::SwampHut => "swamp_hut",
            Kind::Igloo => "igloo",
            Kind::Outpost => "pillager_outpost",
            Kind::Shipwreck => "shipwreck",
            Kind::OceanRuin => "ocean_ruin",
            Kind::Monument => "monument",
            Kind::Mansion => "mansion",
            Kind::AbandonedCamp => "abandoned_camp",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let name = match name {
            "jungle_temple" => "jungle_pyramid",
            "ocean_monument" => "monument",
            "outpost" => "pillager_outpost",
            "witch_hut" => "swamp_hut",
            "woodland_mansion" => "mansion",
            // `#abandoned_camp` and each `abandoned_camp_<biome>`.
            camp if camp.starts_with("abandoned_camp") => "abandoned_camp",
            other => other,
        };
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Java's `(spacing, separation, salt)` in 16×16 chunks.
    fn placement(self) -> (i32, i32, u64) {
        match self {
            Kind::DesertPyramid => (32, 8, 14_357_617),
            Kind::Igloo => (32, 8, 14_357_618),
            Kind::JungleTemple => (32, 8, 14_357_619),
            Kind::SwampHut => (32, 8, 14_357_620),
            Kind::OceanRuin => (20, 8, 14_357_621),
            Kind::Shipwreck => (super::shipwreck::SPACING, super::shipwreck::SEPARATION, super::shipwreck::SALT),
            Kind::Outpost => (32, 8, 165_745_296),
            Kind::Monument => (super::monument::SPACING, super::monument::SEPARATION, super::monument::SALT),
            Kind::Mansion => (super::mansion::SPACING, super::mansion::SEPARATION, super::mansion::SALT),
            Kind::AbandonedCamp => (camp_templates::SPACING, camp_templates::SEPARATION, camp_templates::SALT),
        }
    }

    /// Furthest a build reaches from its start chunk's centre.
    fn reach(self) -> i32 {
        match self {
            Kind::Mansion => super::mansion::REACH,
            // A tent and campsite from the start chunk's corner, and trees.
            Kind::AbandonedCamp => 48,
            // Generation 5's building, skirt and the start chunk's offset.
            Kind::Monument => super::monument::REACH,
            Kind::Shipwreck => super::shipwreck::REACH,
            Kind::Outpost | Kind::DesertPyramid | Kind::JungleTemple => 16,
            _ => 12,
        }
    }

    fn allowed(self, biome: Biome) -> bool {
        use Biome::*;
        match self {
            Kind::DesertPyramid => biome == Desert,
            Kind::JungleTemple => matches!(biome, Jungle | BambooJungle),
            Kind::SwampHut => biome == Swamp,
            Kind::Igloo => matches!(biome, SnowyPlains | SnowyTaiga | SnowySlopes),
            Kind::Outpost => matches!(
                biome,
                Desert
                    | Plains
                    | Savanna
                    | SnowyPlains
                    | Taiga
                    | Meadow
                    | FrozenPeaks
                    | JaggedPeaks
                    | StonyPeaks
                    | SnowySlopes
                    | Grove
                    | CherryGrove
            ),
            Kind::Shipwreck => biome.is_ocean() || biome == Beach || biome == SnowyBeach,
            Kind::OceanRuin => biome.is_ocean(),
            Kind::Monument => biome.is_deep_ocean(),
            Kind::Mansion => super::mansion::allowed(biome),
            Kind::AbandonedCamp => camp_templates::camp_of(biome).is_some(),
        }
    }
}

/// Loot tables of these structures (Java's `chests/*`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LootTable {
    DesertPyramid,
    JungleTemple,
    /// The arrows in a jungle temple's trap dispensers.
    Dispenser,
    Igloo,
    Outpost,
    ShipSupply,
    ShipTreasure,
    ShipMap,
    RuinSmall,
    RuinBig,
    RuinedPortal,
    BuriedTreasure,
    /// v0.15 Track F: `chests/woodland_mansion`.
    Mansion,
    /// v0.16 Track A: `chests/end_city_treasure` (End cities and ships).
    EndCity,
}

/// One built structure: its blocks, chests and where its mobs live.
pub struct Built {
    pub kind: Kind,
    pub bounds: Bounds,
    blocks: Vec<(IVec3, Block)>,
    features: Vec<(IVec3, Feature)>,
    /// Where the structure's own mobs spawn (witches, pillagers, guardians).
    pub spawns: Bounds,
    pub residents: Vec<(crate::entity::MobKind, IVec3)>,
    /// Generation 3 outposts; legacy structures keep their sparse block list.
    placed: Vec<super::jigsaw::Placed>,
    /// A woodland mansion's layout, painted by [`super::mansion`].
    pub mansion: Option<Arc<super::mansion::Layout>>,
}

impl Built {
    /// A woodland mansion as a temple: its box, chests and residents.
    fn mansion(layout: super::mansion::Layout) -> Built {
        Built {
            kind: Kind::Mansion,
            bounds: layout.bounds,
            blocks: Vec::new(),
            features: layout.features.clone(),
            spawns: layout.bounds,
            residents: layout.residents.clone(),
            placed: Vec::new(),
            mansion: Some(Arc::new(layout)),
        }
    }
}

/// Lays out a build in a rotated local frame: x across, z away from the
/// entrance, y up from `origin`.
struct Builder {
    origin: IVec3,
    size: IVec2,
    rot: u8,
    blocks: FxHashMap<IVec3, Block>,
    features: Vec<(IVec3, Feature)>,
    residents: Vec<(crate::entity::MobKind, IVec3)>,
    /// Java's `StructurePiece` frame, for pieces ported from the reference.
    scattered: Option<Scattered>,
}

/// A piece placed like Java's `ScatteredFeaturePiece`: an orientation and the
/// inclusive corners of its bounding box (local `y` counts up from `min.y`).
#[derive(Clone, Copy)]
struct Scattered {
    orient: Facing,
    min: IVec3,
    max: IVec3,
}

/// `Mirror.LEFT_RIGHT` then `Rotation.CLOCKWISE_90` for each piece
/// orientation (`StructurePiece.setOrientation`): north keeps local
/// directions, south mirrors north-south, west mirrors and turns, east turns.
fn piece_direction(orient: Facing, f: Facing) -> Facing {
    let mirror = |f: Facing| match f {
        Facing::North => Facing::South,
        Facing::South => Facing::North,
        f => f,
    };
    let clockwise = |f: Facing| match f {
        Facing::North => Facing::East,
        Facing::East => Facing::South,
        Facing::South => Facing::West,
        Facing::West => Facing::North,
    };
    match orient {
        Facing::North => f,
        Facing::South => mirror(f),
        Facing::West => clockwise(mirror(f)),
        Facing::East => clockwise(f),
    }
}

impl Builder {
    /// A piece of `width` (local x) by `depth` (local z) blocks whose box starts
    /// at `(x, y, z)` and extends toward +x and +z, as `makeBoundingBox`.
    fn scattered(at: IVec3, orient: Facing, width: i32, depth: i32) -> Self {
        let (dx, dz) = if matches!(orient, Facing::North | Facing::South) { (width, depth) } else { (depth, width) };
        let max = at + IVec3::new(dx - 1, 0, dz - 1);
        let mut b = Self::new(at, IVec2::new(width, depth), 0);
        b.scattered = Some(Scattered { orient, min: at, max });
        b
    }

    fn new(origin: IVec3, size: IVec2, rot: u8) -> Self {
        // Swapping width/depth must preserve the start's horizontal centre.
        // Otherwise a rotated narrow ship moves entirely off its locate point.
        let origin = if rot % 2 == 1 {
            let shift = size.x / 2 - size.y / 2;
            origin + IVec3::new(shift, 0, -shift)
        } else {
            origin
        };
        Self {
            origin,
            size,
            rot,
            blocks: FxHashMap::default(),
            features: Vec::new(),
            residents: Vec::new(),
            scattered: None,
        }
    }

    fn world(&self, x: i32, y: i32, z: i32) -> IVec3 {
        if let Some(Scattered { orient, min, max }) = self.scattered {
            // `StructurePiece.getWorldX/Z`.
            let wx = match orient {
                Facing::North | Facing::South => min.x + x,
                Facing::West => max.x - z,
                Facing::East => min.x + z,
            };
            let wz = match orient {
                Facing::North => max.z - z,
                Facing::South => min.z + z,
                Facing::West | Facing::East => min.z + x,
            };
            return IVec3::new(wx, min.y + y, wz);
        }
        let (w, d) = (self.size.x - 1, self.size.y - 1);
        let (dx, dz) = match self.rot {
            0 => (x, z),
            1 => (d - z, x),
            2 => (w - x, d - z),
            _ => (z, w - x),
        };
        self.origin + IVec3::new(dx, y, dz)
    }

    /// A local facing (south = +z, away from the entrance) in the world.
    fn turn(&self, f: Facing) -> Facing {
        if let Some(s) = self.scattered {
            return piece_direction(s.orient, f);
        }
        let mut f = f;
        for _ in 0..self.rot {
            f = match f {
                Facing::South => Facing::West,
                Facing::West => Facing::North,
                Facing::North => Facing::East,
                Facing::East => Facing::South,
            };
        }
        f
    }

    fn set(&mut self, x: i32, y: i32, z: i32, b: Block) {
        let p = self.world(x, y, z);
        self.blocks.insert(p, b);
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, b: Block) {
        for y in y0.min(y1)..=y0.max(y1) {
            for z in z0.min(z1)..=z0.max(z1) {
                for x in x0.min(x1)..=x0.max(x1) {
                    self.set(x, y, z, b);
                }
            }
        }
    }

    /// Walls of the box (no floor or ceiling) in `wall`, inside in `inside`.
    #[allow(clippy::too_many_arguments)]
    fn room(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, wall: Block, inside: Block) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let edge = x == x0 || x == x1 || z == z0 || z == z1;
                    self.set(x, y, z, if edge { wall } else { inside });
                }
            }
        }
    }

    /// `generateBox` with `MossStoneSelector`, in Java's y, x, z order.
    fn moss_box(&mut self, rng: &mut dyn PieceRandom, [x0, y0, z0, x1, y1, z1]: [i32; 6]) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let block = if rng.float() < 0.4 { Block::COBBLESTONE } else { Block::MOSSY_COBBLESTONE };
                    self.set(x, y, z, block);
                }
            }
        }
    }

    fn fill_box(&mut self, [x0, y0, z0, x1, y1, z1]: [i32; 6], b: Block) {
        self.fill(x0, y0, z0, x1, y1, z1, b);
    }

    /// `createDispenser`: a dispenser (facing in the piece's local frame) with arrows.
    fn dispenser(&mut self, x: i32, y: i32, z: i32, f: Facing, seed: u64) {
        let code = face_code(self.turn(f));
        self.set(x, y, z, super::redstone_blocks::dispenser(code, false));
        let p = self.world(x, y, z);
        self.features.push((p, Feature::TempleChest(seed, LootTable::Dispenser)));
    }

    /// `createChest`: facing as `StructurePiece.reorient` chooses from the solid
    /// blocks beside it (a lone solid side makes it face away; otherwise the
    /// legacy turn sequence from north).
    /// `drawn` is the loot seed a generation 7 piece drew (Java's
    /// `random.nextLong()`); without one the seed is mixed from `seed` and
    /// the chest's position, as generations 1 to 6 do.
    fn java_chest(&mut self, x: i32, y: i32, z: i32, seed: u64, drawn: Option<u64>, table: LootTable) {
        let p = self.world(x, y, z);
        let solid = |b: &Self, d: Facing| b.blocks.get(&(p + d.offset())).is_some_and(|blk| blk.is_opaque());
        let is_chest =
            |b: &Self, d: Facing| b.blocks.get(&(p + d.offset())).is_some_and(|blk| super::chest::is_chest(*blk));
        let clockwise = |f: Facing| match f {
            Facing::North => Facing::East,
            Facing::East => Facing::South,
            Facing::South => Facing::West,
            Facing::West => Facing::North,
        };
        let plane = [Facing::North, Facing::East, Facing::South, Facing::West];
        let mut found = None;
        let mut facing = None;
        for d in plane {
            if is_chest(self, d) {
                facing = Some(Facing::North);
                break;
            }
            if solid(self, d) {
                if found.is_some() {
                    found = None;
                    break;
                }
                found = Some(d);
            }
        }
        let facing = facing.unwrap_or_else(|| match found {
            Some(d) => d.opposite(),
            None => {
                let mut d = Facing::North;
                if solid(self, d) {
                    d = d.opposite();
                }
                if solid(self, d) {
                    d = clockwise(d);
                }
                if solid(self, d) {
                    d = d.opposite();
                }
                d
            }
        });
        self.blocks.insert(p, Block::CHEST.with_facing(facing));
        let seed = drawn.unwrap_or(seed ^ hash3(p.x, p.y, p.z, 0x7E));
        self.features.push((p, Feature::TempleChest(seed, table)));
    }

    fn facing(&self, b: Block, f: Facing) -> Block {
        b.with_facing(self.turn(f))
    }

    fn chest(&mut self, x: i32, y: i32, z: i32, f: Facing, seed: u64, table: LootTable) {
        let p = self.world(x, y, z);
        self.chest_seeded(x, y, z, f, seed ^ hash3(p.x, p.y, p.z, 0x7E), table);
    }

    /// A chest whose loot seed is `seed` itself.
    fn chest_seeded(&mut self, x: i32, y: i32, z: i32, f: Facing, seed: u64, table: LootTable) {
        let b = self.facing(Block::CHEST, f);
        self.set(x, y, z, b);
        let p = self.world(x, y, z);
        self.features.push((p, Feature::TempleChest(seed, table)));
    }

    /// Pillars of `b` from local `(x, y, z)` down to the ground under it.
    fn foundation(&mut self, g: &Generator, x: i32, y: i32, z: i32, b: Block, deepest: i32) {
        let p = self.world(x, y, z);
        let ground = g.column(p.x, p.z).height;
        for wy in (ground + 1).max(p.y - deepest)..=p.y {
            self.blocks.insert(IVec3::new(p.x, wy, p.z), b);
        }
    }

    fn finish(self, kind: Kind, spawns_up: i32) -> Built {
        let mut min = IVec3::splat(i32::MAX);
        let mut max = IVec3::splat(i32::MIN);
        for p in self.blocks.keys() {
            min = min.min(*p);
            max = max.max(*p);
        }
        let mut blocks: Vec<_> = self.blocks.into_iter().collect();
        blocks.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
        let bounds = Bounds { min, max };
        let spawns = Bounds { min, max: max + IVec3::Y * spawns_up };
        Built {
            kind,
            bounds,
            blocks,
            features: self.features,
            spawns,
            residents: self.residents,
            placed: Vec::new(),
            mansion: None,
        }
    }
}

type StructureCache = FxHashMap<(Kind, IVec2), Option<Arc<Built>>>;

pub struct Temples {
    seed: u64,
    cache: Mutex<StructureCache>,
    /// [`Temples::near_cached`]'s cells, most recent first.
    near: Mutex<std::collections::VecDeque<Arc<NearCell>>>,
}

const CACHE_LIMIT: usize = 256;

/// [`Temples::near_cached`]'s cell size in blocks, and how many cells it keeps.
const NEAR_CELL: i32 = 32;
const NEAR_CELLS: usize = 4;

/// One cell of [`Temples::near_cached`]: what [`Temples::around`] finds
/// for any `radius` square centred in the cell.
struct NearCell {
    cell: IVec2,
    radius: i32,
    /// Every placement region the cell's square reaches, with what
    /// [`Temples::get`] found there.
    regions: FxHashMap<(Kind, IVec2), Option<Arc<Built>>>,
    /// The structures found, in `around`'s order, each with its region,
    /// start centre and reach.
    found: Vec<(Kind, IVec2, IVec2, i32, Arc<Built>)>,
}

impl Temples {
    pub fn new(seed: u64) -> Self {
        Self { seed, cache: Mutex::new(FxHashMap::default()), near: Mutex::default() }
    }

    /// The start chunk (16×16) of `kind` in `region` (Java's
    /// `RandomSpreadStructurePlacement.getPotentialStructureChunk`).
    fn start(&self, kind: Kind, region: IVec2) -> IVec2 {
        let (spacing, separation, salt) = kind.placement();
        let seed = self
            .seed
            .wrapping_add((region.x as i64).wrapping_mul(341_873_128_712) as u64)
            .wrapping_add((region.y as i64).wrapping_mul(132_897_987_541) as u64)
            .wrapping_add(salt);
        let mut rng = JavaRandom::new(seed as i64);
        let span = spacing - separation;
        let offset = |rng: &mut JavaRandom| {
            if matches!(kind, Kind::Monument | Kind::Mansion) {
                (rng.next_bounded(span) + rng.next_bounded(span)) / 2
            } else {
                rng.next_bounded(span)
            }
        };
        let ox = offset(&mut rng);
        let oz = offset(&mut rng);
        region * spacing + IVec2::new(ox, oz)
    }

    /// Whether an abandoned camp generates in placement region `region`.
    pub fn camp_at(&self, g: &Generator, region: IVec2) -> bool {
        self.get(g, Kind::AbandonedCamp, region).is_some()
    }

    /// The start chunk `kind` would use in placement region `region`.
    pub fn start_chunk(&self, kind: Kind, region: IVec2) -> IVec2 {
        self.start(kind, region)
    }

    /// Whether a structure of `kind` starts at its placement's start chunk
    /// `start` (the checks `get` builds after), without building it.
    pub fn generates(&self, g: &Generator, kind: Kind, start: IVec2) -> bool {
        self.valid_start(g, kind, start)
    }

    /// Whether the ocean ruin starting at `start` is a warm one (Java's
    /// `ocean_ruin_warm`, which shares the `ocean_ruins` placement).
    pub fn ocean_ruin_is_warm(&self, g: &Generator, start: IVec2) -> bool {
        ocean_ruins::start_is_warm(g, start)
    }

    /// The structure of `kind` in `region`, built on first use.
    fn get(&self, g: &Generator, kind: Kind, region: IVec2) -> Option<Arc<Built>> {
        if g.dimension != Dimension::Overworld {
            return None;
        }
        if let Some(found) = self.cache.lock().unwrap().get(&(kind, region)) {
            return found.clone();
        }
        let start = self.start(kind, region);
        let built = if kind == Kind::AbandonedCamp {
            let seed = hash3(start.x, start.y, kind as i32, self.seed ^ 0x7E3D);
            self.valid_start(g, kind, start).then(|| camp_templates::build(g, start, seed)).flatten().map(Arc::new)
        } else if kind == Kind::Shipwreck && g.generation >= super::terrain::Generation::V5 {
            // v0.16 Track F: Java's shipwreck set, catalogue and heights.
            let seed = hash3(start.x, start.y, kind as i32, self.seed ^ 0x7E3D);
            super::shipwreck::start(g, start).map(|s| Arc::new(shipwreck_v5(g, s, seed)))
        } else if kind == Kind::Monument && g.generation >= super::terrain::Generation::V5 {
            // v0.16 Track F: Java's `OceanMonumentPieces`, laid out once per start.
            self.valid_start(g, kind, start).then(|| Arc::new(monument_v5(g, start)))
        } else if kind == Kind::Mansion {
            // Laid out once per start and cached with the other structures.
            super::mansion::start(g, start).map(|s| Arc::new(Built::mansion(super::mansion::Layout::build(g, s))))
        } else if scattered::handles(g, kind) {
            // R8 (GEN-05d): generation 7's ports of Java's scattered pieces.
            scattered::valid(g, kind, start).then(|| Arc::new(scattered::build(g, kind, start)))
        } else {
            let centre = start * 16 + IVec2::splat(8);
            let col = g.column(centre.x, centre.y);
            let mut rng = Rng(hash3(start.x, start.y, kind as i32, self.seed ^ 0x7E3D));
            let ok = self.valid_start(g, kind, start);
            ok.then(|| Arc::new(self.build(g, kind, centre, col.height, &mut rng)))
        };
        let built = built
            .filter(|b| kind != Kind::Outpost || g.generation < super::terrain::Generation::V3 || !b.placed.is_empty());
        let mut cache = self.cache.lock().unwrap();
        if let Some(found) = cache.get(&(kind, region)) {
            return found.clone();
        }
        if cache.len() >= CACHE_LIMIT
            && let Some(k) = cache.keys().next().copied()
        {
            cache.remove(&k);
        }
        cache.entry((kind, region)).or_insert(built).clone()
    }

    /// Whether a structure of `kind` generates at its start chunk `start`:
    /// the biome and ground checks `get` builds after, without building it.
    fn valid_start(&self, g: &Generator, kind: Kind, start: IVec2) -> bool {
        if kind == Kind::Mansion {
            return super::mansion::start(g, start).is_some();
        }
        if kind == Kind::AbandonedCamp {
            return g.generation >= super::terrain::Generation::V5 && camp_templates::start_biome(g, start).is_some();
        }
        if kind == Kind::Monument && g.generation >= super::terrain::Generation::V5 {
            return super::monument::biomes_allow(g, start);
        }
        if kind == Kind::Shipwreck && g.generation >= super::terrain::Generation::V5 {
            return super::shipwreck::kind_at(g, start).is_some();
        }
        if scattered::handles(g, kind) {
            return scattered::valid(g, kind, start);
        }
        if kind == Kind::OceanRuin && g.generation >= super::terrain::Generation::V7 {
            return ocean_ruins::valid_v7(g, start);
        }
        let centre = start * 16 + IVec2::splat(8);
        let col = g.column(centre.x, centre.y);
        kind.allowed(col.biome)
            // Outposts keep away from villages, and stay on dry land.
            && (kind != Kind::Outpost
                || (self.outpost_frequency(start) && col.height > SEA_LEVEL && !self.near_village(g, centre)))
            && match kind {
                Kind::OceanRuin if g.generation >= super::terrain::Generation::V3 => true,
                Kind::Shipwreck | Kind::OceanRuin => col.height < SEA_LEVEL - 4 || col.biome.is_beach(),
                Kind::Monument => col.height < SEA_LEVEL - 18 && self.monument_biomes(g, centre),
                _ => col.height >= SEA_LEVEL - 1,
            }
    }

    /// `ChunkGenerator.findNearestMapStructure` for random-spread structures,
    /// as `DolphinSwimToTreasureGoal` calls it (`DOLPHIN_LOCATED`: ocean
    /// ruins and shipwrecks, 50 rings, no reference). Ring `r` holds the
    /// placement regions `r` regions out from the origin's; each kind takes
    /// the first valid start on the ring in Java's order (x outer, z inner),
    /// the nearer kind wins, and the search ends on the first ring with a
    /// find. The position is `getLocatePos`: the start chunk's lowest corner
    /// at y 0.
    pub fn locate_rings(&self, g: &Generator, kinds: &[Kind], origin: IVec3, max_rings: i32) -> Option<IVec3> {
        if g.dimension != Dimension::Overworld {
            return None;
        }
        let chunk = IVec2::new(origin.x, origin.z).div_euclid(IVec2::splat(16));
        let dist = |p: IVec3| (p - origin).as_i64vec3().length_squared();
        for ring in 0..=max_rings {
            let mut nearest: Option<IVec3> = None;
            for &kind in kinds {
                let (spacing, _, _) = kind.placement();
                let home = chunk.div_euclid(IVec2::splat(spacing));
                let found = (-ring..=ring).find_map(|x| {
                    (-ring..=ring).find_map(|z| {
                        if x.abs() != ring && z.abs() != ring {
                            return None;
                        }
                        let start = self.start(kind, home + IVec2::new(x, z));
                        (self.valid_start(g, kind, start)
                            && (!matches!(kind, Kind::Outpost | Kind::AbandonedCamp)
                                || (kind == Kind::Outpost && g.generation < super::terrain::Generation::V3)
                                || self.get(g, kind, home + IVec2::new(x, z)).is_some()))
                        .then(|| IVec3::new(start.x * 16, 0, start.y * 16))
                    })
                });
                if let Some(p) = found
                    && nearest.is_none_or(|n| dist(p) < dist(n))
                {
                    nearest = Some(p);
                }
            }
            if nearest.is_some() {
                return nearest;
            }
        }
        None
    }

    /// Java checks deep-ocean biomes within 16 blocks, and ocean/river
    /// biomes within 29 blocks. Sample on the biome noise's four-block grid.
    fn monument_biomes(&self, g: &Generator, centre: IVec2) -> bool {
        for dz in (-32..=28).step_by(4) {
            for dx in (-32..=28).step_by(4) {
                let biome = g.column(centre.x + dx, centre.y + dz).biome;
                if !biome.is_ocean() && !matches!(biome, Biome::River | Biome::FrozenRiver) {
                    return false;
                }
                if dx.abs().max(dz.abs()) <= 16 && !biome.is_deep_ocean() {
                    return false;
                }
            }
        }
        true
    }

    /// Java's legacy_type_1 reduction: one in five candidates, seeded
    /// independently of the layout and placement random streams.
    fn outpost_frequency(&self, chunk: IVec2) -> bool {
        let region_seed = (chunk.x >> 4) ^ ((chunk.y >> 4) << 4);
        let mut rng = JavaRandom::new(i64::from(region_seed) ^ self.seed as i64);
        rng.next_int();
        rng.next_bounded(5) == 0
    }

    fn near_village(&self, g: &Generator, at: IVec2) -> bool {
        g.villages.near(at, 10)
    }

    /// Every structure whose build may cross the box from `lo` to `hi`.
    pub fn near(&self, g: &Generator, p: IVec3, radius: i32) -> Vec<Arc<Built>> {
        let xz = IVec2::new(p.x, p.z);
        self.around(g, xz - IVec2::splat(radius), xz + IVec2::splat(radius))
            .into_iter()
            .filter(|b| {
                b.bounds.min.x <= p.x + radius
                    && b.bounds.max.x >= p.x - radius
                    && b.bounds.min.z <= p.z + radius
                    && b.bounds.max.z >= p.z - radius
            })
            .collect()
    }
    /// v0.16 Track D: the abandoned camps whose pieces' `beard_thin` may
    /// reach the chunk column at `base` (generation 5).
    pub(in crate::world) fn camp_terrain_pieces(
        &self,
        g: &Generator,
        base: IVec3,
        mut f: impl FnMut(&[super::jigsaw::Placed]),
    ) {
        if g.generation < super::terrain::Generation::V5 || g.dimension != Dimension::Overworld {
            return;
        }
        let span = camp_templates::SPACING * 16;
        let reach = Kind::AbandonedCamp.reach() + 13;
        let lo = IVec2::new(base.x, base.z);
        let hi = lo + IVec2::splat(CHUNK_SIZE_I - 1);
        let rlo = (lo - IVec2::splat(reach + 16)).div_euclid(IVec2::splat(span));
        let rhi = (hi + IVec2::splat(reach)).div_euclid(IVec2::splat(span));
        for z in rlo.y..=rhi.y {
            for x in rlo.x..=rhi.x {
                let region = IVec2::new(x, z);
                let c = self.start(Kind::AbandonedCamp, region) * 16;
                if c.x + reach < lo.x || c.x - reach > hi.x || c.y + reach < lo.y || c.y - reach > hi.y {
                    continue;
                }
                if let Some(b) = self.get(g, Kind::AbandonedCamp, region) {
                    f(&b.placed);
                }
            }
        }
    }
    /// Only the outpost placement set, with assembler extent plus the beard's
    /// 12-block kernel and the density column ring. No other temple lookups.
    pub(in crate::world) fn terrain_pieces(
        &self,
        g: &Generator,
        base: IVec3,
        mut f: impl FnMut(&[super::jigsaw::Placed]),
    ) {
        let span = 32 * 16;
        let reach = 96 + 13;
        let lo = IVec2::new(base.x, base.z);
        let hi = lo + IVec2::splat(CHUNK_SIZE_I - 1);
        let rlo = (lo - IVec2::splat(reach)).div_euclid(IVec2::splat(span));
        let rhi = (hi + IVec2::splat(reach)).div_euclid(IVec2::splat(span));
        for z in rlo.y..=rhi.y {
            for x in rlo.x..=rhi.x {
                let region = IVec2::new(x, z);
                let c = self.start(Kind::Outpost, region) * 16 + IVec2::splat(8);
                if c.x + reach < lo.x || c.x - reach > hi.x || c.y + reach < lo.y || c.y - reach > hi.y {
                    continue;
                }
                if let Some(b) = self.get(g, Kind::Outpost, region) {
                    f(&b.placed);
                }
            }
        }
    }
    fn around(&self, g: &Generator, lo: IVec2, hi: IVec2) -> Vec<Arc<Built>> {
        self.around_kinds(g, lo, hi, &Kind::ALL)
    }

    fn around_kinds(&self, g: &Generator, lo: IVec2, hi: IVec2, kinds: &[Kind]) -> Vec<Arc<Built>> {
        let mut out = Vec::new();
        for &kind in kinds {
            let Some((r, span)) = Self::reach_and_span(g, kind) else { continue };
            let (rlo, rhi) = Self::regions_reaching(lo, hi, r, span);
            for rz in rlo.y..=rhi.y {
                for rx in rlo.x..=rhi.x {
                    let region = IVec2::new(rx, rz);
                    let c = self.start(kind, region) * 16 + IVec2::splat(8);
                    if !Self::reaches(c, r, lo, hi) {
                        continue;
                    }
                    if let Some(b) = self.get(g, kind, region) {
                        out.push(b);
                    }
                }
            }
        }
        out
    }

    /// How far a `kind` structure reaches from its start centre and its
    /// placement regions' span in blocks; `None` for a kind `g` lacks.
    fn reach_and_span(g: &Generator, kind: Kind) -> Option<(i32, i32)> {
        let (spacing, _, _) = kind.placement();
        if kind == Kind::AbandonedCamp && g.generation < super::terrain::Generation::V5 {
            return None;
        }
        let r = if g.generation >= super::terrain::Generation::V3 && matches!(kind, Kind::Outpost | Kind::OceanRuin) {
            96
        } else {
            kind.reach()
        };
        Some((r, spacing * 16))
    }

    /// The placement regions [`Temples::around`] visits for the square `lo..=hi`.
    fn regions_reaching(lo: IVec2, hi: IVec2, r: i32, span: i32) -> (IVec2, IVec2) {
        (
            (lo - IVec2::splat(r + 16)).div_euclid(IVec2::splat(span)),
            (hi + IVec2::splat(r)).div_euclid(IVec2::splat(span)),
        )
    }

    /// Whether a start centred at `c` reaching `r` blocks meets the square `lo..=hi`.
    fn reaches(c: IVec2, r: i32, lo: IVec2, hi: IVec2) -> bool {
        !(c.x + r < lo.x || c.x - r > hi.x || c.y + r < lo.y || c.y - r > hi.y)
    }

    /// [`Temples::near`] for natural spawning, which asks it round each
    /// player every tick (2026-11-30 performance work: a lookup whose
    /// structures had left the shared cache rebuilt them on the main
    /// thread, 10 to 15 ms each). The structures `around` finds for any
    /// square of `radius` centred in one 32-block cell are found once and
    /// kept for the last [`NEAR_CELLS`] cells, and a new cell takes what
    /// the kept ones already found in the regions it shares with them.
    /// Each query then keeps exactly what `around` would visit and find for
    /// its own square, in the same order, so it returns what
    /// [`Temples::near`] does.
    pub fn near_cached(&self, g: &Generator, p: IVec3, radius: i32) -> Vec<Arc<Built>> {
        let xz = IVec2::new(p.x, p.z);
        let cell = self.near_cell(g, xz.div_euclid(IVec2::splat(NEAR_CELL)), radius);
        let (lo, hi) = (xz - IVec2::splat(radius), xz + IVec2::splat(radius));
        cell.found
            .iter()
            .filter(|&&(kind, region, c, r, _)| {
                let Some((_, span)) = Self::reach_and_span(g, kind) else { return false };
                let (rlo, rhi) = Self::regions_reaching(lo, hi, r, span);
                region.cmpge(rlo).all() && region.cmple(rhi).all() && Self::reaches(c, r, lo, hi)
            })
            .map(|(_, _, _, _, b)| b)
            .filter(|b| {
                b.bounds.min.x <= p.x + radius
                    && b.bounds.max.x >= p.x - radius
                    && b.bounds.min.z <= p.z + radius
                    && b.bounds.max.z >= p.z - radius
            })
            .cloned()
            .collect()
    }

    fn near_cell(&self, g: &Generator, cell: IVec2, radius: i32) -> Arc<NearCell> {
        let mut cells = self.near.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cells.iter().position(|c| c.cell == cell && c.radius == radius) {
            let found = cells.remove(i).unwrap();
            cells.push_front(Arc::clone(&found));
            return found;
        }
        // Every square of `radius` centred in the cell lies within this one.
        let lo = cell * NEAR_CELL - IVec2::splat(radius);
        let hi = cell * NEAR_CELL + IVec2::splat(NEAR_CELL - 1 + radius);
        let mut next = NearCell { cell, radius, regions: FxHashMap::default(), found: Vec::new() };
        for kind in Kind::ALL {
            let Some((r, span)) = Self::reach_and_span(g, kind) else { continue };
            let (rlo, rhi) = Self::regions_reaching(lo, hi, r, span);
            for rz in rlo.y..=rhi.y {
                for rx in rlo.x..=rhi.x {
                    let region = IVec2::new(rx, rz);
                    let c = self.start(kind, region) * 16 + IVec2::splat(8);
                    if !Self::reaches(c, r, lo, hi) {
                        continue;
                    }
                    let built = cells
                        .iter()
                        .find_map(|other| other.regions.get(&(kind, region)).cloned())
                        .unwrap_or_else(|| self.get(g, kind, region));
                    if let Some(b) = &built {
                        next.found.push((kind, region, c, r, Arc::clone(b)));
                    }
                    next.regions.insert((kind, region), built);
                }
            }
        }
        let next = Arc::new(next);
        cells.push_front(Arc::clone(&next));
        cells.truncate(NEAR_CELLS);
        next
    }

    /// Paints the structures crossing the chunk at `base`.
    pub fn paint(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        let chunk = Bounds { min: base, max: top };
        for b in self.around(g, IVec2::new(base.x, base.z), IVec2::new(top.x, top.z)) {
            if b.placed.is_empty() && !b.bounds.intersects(&chunk) {
                continue;
            }
            if b.kind == Kind::AbandonedCamp {
                camp_templates::paint(g, &b, blocks, base);
                continue;
            }
            if !b.placed.is_empty() {
                outpost_templates::paint(g, &b, blocks, base);
                continue;
            }
            if let Some(layout) = &b.mansion {
                layout.paint(blocks, base);
                continue;
            }
            // Generation 5 shipwrecks waterlog what they place in water, as
            // `StructureTemplate.placeInWorld` does.
            let waterlogs = b.kind == Kind::Shipwreck && g.generation >= super::terrain::Generation::V5;
            // R8 (GEN-05e): Java's icebergs (`local_modifications`) are in
            // place before a monument's `generateWaterBox`, which keeps ice
            // (`FILL_KEEP`); VoxelCraft lays its icebergs first too, so a
            // generation 7 monument's water leaves their ice.
            let keeps_ice = b.kind == Kind::Monument && g.generation >= super::terrain::Generation::V7;
            let start = b.blocks.partition_point(|(p, _)| p.y < base.y);
            for &(p, block) in &b.blocks[start..] {
                if p.y > top.y {
                    break;
                }
                if chunk.contains(p) {
                    let l = p - base;
                    let i = index(l.x as usize, l.y as usize, l.z as usize);
                    if keeps_ice
                        && matches!(block, Block::WATER | Block::AIR)
                        && matches!(blocks[i], Block::ICE | super::gadgets::PACKED_ICE | ob::BLUE_ICE)
                    {
                        continue;
                    }
                    blocks[i] = if waterlogs { super::waterlog::carried(blocks[i], block) } else { block };
                }
            }
        }
    }

    /// R8 (GEN-05d): whether column `(x, z)` lies in the footprint of a
    /// generation 7 desert pyramid, jungle temple, swamp hut or igloo,
    /// where Java's later vegetation can't root a tree.
    pub(super) fn covers_column(&self, g: &Generator, x: i32, z: i32) -> bool {
        let kinds = [Kind::DesertPyramid, Kind::JungleTemple, Kind::SwampHut, Kind::Igloo];
        let q = IVec2::new(x, z);
        self.around_kinds(g, q, q, &kinds)
            .iter()
            .any(|b| (b.bounds.min.x..=b.bounds.max.x).contains(&x) && (b.bounds.min.z..=b.bounds.max.z).contains(&z))
    }

    /// R8 (GEN-05e): the floor each column of a generation 7 monument's
    /// box in the chunk at `base` is left with (chunk-local `x`, `z`): the
    /// monument's highest solid block under the sea's surface, else the
    /// sea bed under the box, which `generateWaterBox` floods from its
    /// bottom up.
    pub(super) fn monument_floors(&self, g: &Generator, base: IVec3) -> Vec<(usize, usize, i32)> {
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        let mut out = Vec::new();
        for b in self.around_kinds(g, IVec2::new(base.x, base.z), IVec2::new(top.x, top.z), &[Kind::Monument]) {
            let area = b.spawns;
            let (x0, x1) = (area.min.x.max(base.x), area.max.x.min(top.x));
            let (z0, z1) = (area.min.z.max(base.z), area.max.z.min(top.z));
            if x0 > x1 || z0 > z1 {
                continue;
            }
            let mut floors: FxHashMap<IVec2, i32> = FxHashMap::default();
            for &(p, block) in &b.blocks {
                let inside = (x0..=x1).contains(&p.x) && (z0..=z1).contains(&p.z);
                if inside && p.y < SEA_LEVEL - 1 && !block.is_fluid() && block != Block::AIR {
                    let f = floors.entry(IVec2::new(p.x, p.z)).or_insert(p.y);
                    *f = (*f).max(p.y);
                }
            }
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let floor = floors
                        .get(&IVec2::new(x, z))
                        .copied()
                        .unwrap_or_else(|| g.column(x, z).height.min(area.min.y - 1));
                    out.push(((x - base.x) as usize, (z - base.z) as usize, floor));
                }
            }
        }
        out
    }

    /// Paints only the woodland mansions crossing the chunk at `base`: a
    /// mansion's roof can stand in a chunk above the terrain's open-sky
    /// cut-off (generation 4).
    pub fn paint_mansions(&self, g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        for b in self.around_kinds(g, IVec2::new(base.x, base.z), IVec2::new(top.x, top.z), &[Kind::Mansion]) {
            if let Some(layout) = &b.mansion {
                layout.paint(blocks, base);
            }
        }
    }

    /// Chests and dispensers of structures in the chunk at `cpos`.
    pub fn features(&self, g: &Generator, cpos: IVec3) -> Vec<(IVec3, Feature)> {
        let base = cpos * CHUNK_SIZE_I;
        let chunk = Bounds { min: base, max: base + IVec3::splat(CHUNK_SIZE_I - 1) };
        self.around(g, IVec2::new(chunk.min.x, chunk.min.z), IVec2::new(chunk.max.x, chunk.max.z))
            .iter()
            .flat_map(|b| b.features.iter().filter(|(p, _)| chunk.contains(*p)).copied().collect::<Vec<_>>())
            .collect()
    }

    /// The structure whose spawning area holds `p`, if any.
    pub fn at(&self, g: &Generator, p: IVec3) -> Option<Arc<Built>> {
        let q = IVec2::new(p.x, p.z);
        self.around(g, q, q).into_iter().find(|b| b.spawns.contains(p))
    }

    /// Nearest start of `kind` (`/locate structure`), searching regions
    /// outward from `origin` up to `max_blocks` away.
    pub fn nearest(&self, g: &Generator, kind: Kind, origin: IVec2, max_blocks: i32) -> Option<IVec3> {
        self.nearest_filtered(g, kind, origin, max_blocks, None)
    }
    /// Java's separate warm/cold IDs share one placement set.
    pub fn nearest_ocean_ruin(&self, g: &Generator, origin: IVec2, max_blocks: i32, warm: bool) -> Option<IVec3> {
        self.nearest_filtered(g, Kind::OceanRuin, origin, max_blocks, Some(warm))
    }
    fn nearest_filtered(
        &self,
        g: &Generator,
        kind: Kind,
        origin: IVec2,
        max_blocks: i32,
        ocean_warm: Option<bool>,
    ) -> Option<IVec3> {
        if g.dimension != Dimension::Overworld || max_blocks < 0 {
            return None;
        }
        let (spacing, _, _) = kind.placement();
        let span = spacing * 16;
        let home = origin.div_euclid(IVec2::splat(span));
        let rings = max_blocks / span + 1;
        let radius_squared = i64::from(max_blocks).pow(2);
        let mut best: Option<(i64, IVec3)> = None;
        for ring in 0..=rings {
            for dz in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs() != ring && dz.abs() != ring {
                        continue;
                    }
                    let region = home + IVec2::new(dx, dz);
                    let c = self.start(kind, region) * 16 + IVec2::splat(8);
                    let d =
                        (i64::from(c.x) - i64::from(origin.x)).pow(2) + (i64::from(c.y) - i64::from(origin.y)).pow(2);
                    if d > radius_squared || best.is_some_and(|(bd, _)| d >= bd) {
                        continue;
                    }
                    if ocean_warm.is_some_and(|want| ocean_ruins::warm(g.column(c.x, c.y).biome) != want) {
                        continue;
                    }
                    // A mansion's start is known without laying it out.
                    if kind == Kind::Mansion {
                        if let Some(s) = super::mansion::start(g, self.start(kind, region)) {
                            best = Some((d, IVec3::new(c.x, s.origin.y, c.y)));
                        }
                        continue;
                    }
                    if let Some(b) = self.get(g, kind, region) {
                        let y = (b.bounds.min.y + b.bounds.max.y) / 2;
                        best = Some((d, IVec3::new(c.x, y, c.y)));
                    }
                }
            }
            // A farther ring can still have a nearer start when the origin
            // lies near a region edge. Stop only once all unseen regions are
            // farther than the best start (or outside the requested radius).
            let lo = (home - IVec2::splat(ring)).as_i64vec2() * i64::from(span);
            let hi = (home + IVec2::splat(ring + 1)).as_i64vec2() * i64::from(span);
            let from = origin.as_i64vec2();
            let unseen = (from - lo).min(hi - from).min_element();
            if unseen * unseen > best.map_or(radius_squared, |(d, _)| d) {
                break;
            }
        }
        best.map(|(_, c)| c)
    }

    fn build(&self, g: &Generator, kind: Kind, centre: IVec2, ground: i32, rng: &mut Rng) -> Built {
        let rot = rng.below(4) as u8;
        let seed = rng.next_u64();
        match kind {
            Kind::DesertPyramid => desert_pyramid(g, centre, ground, rot, seed),
            Kind::JungleTemple => jungle_temple(g, centre, ground, rot, seed, rng),
            Kind::SwampHut => swamp_hut(g, centre, ground, rot),
            Kind::Igloo => igloo(g, centre, ground, rot, seed, rng),
            Kind::Outpost if g.generation >= super::terrain::Generation::V3 => {
                outpost_templates::build(g, centre, seed)
            }
            Kind::Outpost => outpost(g, centre, ground, rot, seed),
            Kind::Shipwreck => shipwreck(g, centre, ground, rot, seed, rng),
            Kind::OceanRuin if g.generation >= super::terrain::Generation::V3 => {
                ocean_ruins::build(g, centre, ocean_ruins::structure_seed(g, centre))
            }
            Kind::OceanRuin => ocean_ruin(g, centre, ground, rot, seed, rng),
            Kind::Monument => monument(g, centre, rot, rng),
            Kind::Mansion | Kind::AbandonedCamp => unreachable!("mansions and camps are built by `get`"),
        }
    }
}

fn desert_pyramid(g: &Generator, centre: IVec2, ground: i32, rot: u8, seed: u64) -> Built {
    let s = Block::SANDSTONE;
    let origin = IVec3::new(centre.x - 10, ground, centre.y - 10);
    let mut b = Builder::new(origin, IVec2::new(21, 21), rot);
    for z in 0..21 {
        for x in 0..21 {
            b.foundation(g, x, -1, z, s, 12);
        }
    }
    b.fill(0, 0, 0, 20, 0, 20, s);
    // A stepped pyramid: each layer one block in, hollow over the hall.
    for y in 1..=10 {
        for z in y..=20 - y {
            for x in y..=20 - y {
                let hall = y <= 5 && (4..=16).contains(&x) && (4..=16).contains(&z);
                b.set(x, y, z, if hall { Block::AIR } else { s });
            }
        }
    }
    // The two front towers, with orange and blue terracotta bands.
    for tx in [0, 16] {
        b.fill(tx, 1, 0, tx + 4, 10, 4, s);
        b.fill(tx + 1, 1, 1, tx + 3, 9, 3, Block::AIR);
        for x in tx..=tx + 4 {
            b.set(x, 7, 0, Block::terracotta(1));
            b.set(x, 8, 0, Block::stained_terracotta(DyeColor::Blue));
        }
        for x in [tx, tx + 2, tx + 4] {
            b.set(x, 11, 0, s);
            b.set(x, 11, 4, s);
        }
    }
    // Entrance and the hall's floor pattern.
    b.fill(9, 1, 0, 11, 3, 4, Block::AIR);
    b.fill(8, 0, 8, 12, 0, 12, Block::terracotta(1));
    b.fill(9, 0, 9, 11, 0, 11, s);
    b.set(10, 0, 10, Block::stained_terracotta(DyeColor::Blue));
    for (x, z) in [(10, 8), (10, 12), (8, 10), (12, 10)] {
        b.set(x, 0, z, Block::stained_terracotta(DyeColor::Blue));
    }
    // The hidden chamber: a drop under the blue tile, four chests and a TNT trap.
    b.fill(10, -9, 10, 10, -1, 10, Block::AIR);
    b.room(6, -14, 6, 14, -10, 14, s, Block::AIR);
    b.fill(6, -15, 6, 14, -15, 14, s);
    b.fill(7, -10, 7, 13, -10, 13, s);
    b.set(10, -10, 10, Block::AIR);
    b.fill(9, -16, 9, 11, -16, 11, Block::TNT);
    b.fill(9, -15, 9, 11, -15, 11, s);
    b.set(10, -15, 10, Block::TNT);
    b.set(10, -14, 10, super::redstone_blocks::STONE_PLATE);
    for (x, z, f) in [(10, 7, Facing::South), (10, 13, Facing::North), (7, 10, Facing::East), (13, 10, Facing::West)] {
        b.chest(x, -14, z, f, seed, LootTable::DesertPyramid);
    }
    b.finish(Kind::DesertPyramid, 0)
}

/// `JungleTemplePiece` (disassembled from the 26.3 server): a 12×10×15 piece at
/// its start chunk's corner, in a random orientation, on a solid 12×5×15 block
/// of moss-streaked cobblestone with an upper temple, the stepped roof, a
/// stair-fed basement and two tripwire arrow traps, a lever and piston puzzle
/// guarding the hidden chest, and the main chest behind the first trap.
/// `JungleTemplePiece$MossStoneSelector` picks cobblestone 40% of the time,
/// mossy cobblestone otherwise. Generations 1 to 6 draw from VoxelCraft's
/// stream and use stone bricks for the three chiseled stone bricks;
/// generation 7 ([`scattered`]) draws from Java's decoration random and
/// places them. The piece lies inside its start chunk, so the footprint's
/// average ground is the start chunk's, as Java's.
fn jungle_temple(g: &Generator, centre: IVec2, _ground: i32, rot: u8, seed: u64, rng: &mut Rng) -> Built {
    let orient = [Facing::North, Facing::East, Facing::South, Facing::West][rot as usize % 4];
    let corner = centre - IVec2::splat(8);
    let (dx, dz) = if matches!(orient, Facing::North | Facing::South) { (12, 15) } else { (15, 12) };
    // `ScatteredFeaturePiece.updateAverageGroundHeight`: the mean first open
    // height (`MOTION_BLOCKING_NO_LEAVES`) over the footprint.
    let (mut sum, mut count) = (0, 0);
    for z in corner.y..corner.y + dz {
        for x in corner.x..corner.x + dx {
            sum += g.column(x, z).height + 1;
            count += 1;
        }
    }
    let b = Builder::scattered(IVec3::new(corner.x, sum / count, corner.y), orient, 12, 15);
    jungle_temple_piece(b, seed, rng, Block::STONE_BRICKS)
}

/// The random a ported piece's `postProcess` draws from: VoxelCraft's
/// stream in generations 1 to 6, Java's decoration random in generation 7.
trait PieceRandom {
    /// `random.nextFloat()`, widened: a float `nextFloat` returns is below
    /// `0.4F` exactly when it is below `0.4`, so comparisons agree.
    fn float(&mut self) -> f64;
    /// A container's loot seed (`random.nextLong()`), or `None` where the
    /// legacy builders derive it from the structure's seed instead.
    fn loot(&mut self) -> Option<u64>;
}

impl PieceRandom for Rng {
    fn float(&mut self) -> f64 {
        self.unit()
    }
    fn loot(&mut self) -> Option<u64> {
        None
    }
}

impl PieceRandom for super::worldgen_random::WorldgenRandom {
    fn float(&mut self) -> f64 {
        f64::from(self.next_float())
    }
    fn loot(&mut self) -> Option<u64> {
        Some(self.next_long() as u64)
    }
}

/// `JungleTemplePiece.postProcess` into `b`, drawing from `rng` in Java's
/// order; `chiseled` is the block of its three chiseled stone bricks.
fn jungle_temple_piece(mut b: Builder, seed: u64, rng: &mut dyn PieceRandom, chiseled: Block) -> Built {
    use super::redstone_blocks as r;
    let (north, south, east, west) = (Facing::North, Facing::South, Facing::East, Facing::West);
    let mossy = Block::MOSSY_COBBLESTONE;
    // Java's `StairBlock.FACING` points at the tall back; the engine's at the low side.
    let stairs = |b: &Builder, f: Facing| {
        Block::stairs_of(Block::COBBLESTONE).expect("cobblestone stairs").with_facing(b.turn(f).opposite())
    };
    let wire = r::wire(0);
    let air = Block::AIR;

    b.moss_box(rng, [0, -4, 0, 11, 0, 14]);
    for bx in [
        [2, 1, 2, 9, 2, 2],
        [2, 1, 12, 9, 2, 12],
        [2, 1, 3, 2, 2, 11],
        [9, 1, 3, 9, 2, 11],
        [1, 3, 1, 10, 6, 1],
        [1, 3, 13, 10, 6, 13],
        [1, 3, 2, 1, 6, 12],
        [10, 3, 2, 10, 6, 12],
        [2, 3, 2, 9, 3, 12],
        [2, 6, 2, 9, 6, 12],
        [3, 7, 3, 8, 7, 11],
        [4, 8, 4, 7, 8, 10],
    ] {
        b.moss_box(rng, bx);
    }
    for bx in [
        [3, 1, 3, 8, 2, 11],
        [4, 3, 6, 7, 3, 9],
        [2, 4, 2, 9, 5, 12],
        [4, 6, 5, 7, 6, 9],
        [5, 7, 6, 6, 7, 8],
        [5, 1, 2, 6, 2, 2],
        [5, 2, 12, 6, 2, 12],
        [5, 5, 1, 6, 5, 1],
        [5, 5, 13, 6, 5, 13],
    ] {
        b.fill_box(bx, air);
    }
    for (x, z) in [(1, 5), (10, 5), (1, 9), (10, 9)] {
        b.set(x, 5, z, air);
    }
    for i in [0, 14] {
        for x in [2, 4, 7, 9] {
            b.moss_box(rng, [x, 4, i, x, 5, i]);
        }
    }
    b.moss_box(rng, [5, 6, 0, 6, 6, 0]);
    for i in [0, 11] {
        for j in (2..=12).step_by(2) {
            b.moss_box(rng, [i, 4, j, i, 5, j]);
        }
        b.moss_box(rng, [i, 6, 5, i, 6, 5]);
        b.moss_box(rng, [i, 6, 9, i, 6, 9]);
    }
    for bx in [
        [2, 7, 2, 2, 9, 2],
        [9, 7, 2, 9, 9, 2],
        [2, 7, 12, 2, 9, 12],
        [9, 7, 12, 9, 9, 12],
        [4, 9, 4, 4, 9, 4],
        [7, 9, 4, 7, 9, 4],
        [4, 9, 10, 4, 9, 10],
        [7, 9, 10, 7, 9, 10],
        [5, 9, 7, 6, 9, 7],
    ] {
        b.moss_box(rng, bx);
    }
    for (x, y, z, f) in [(5, 9, 6, north), (6, 9, 6, north), (5, 9, 8, south), (6, 9, 8, south)] {
        let st = stairs(&b, f);
        b.set(x, y, z, st);
    }
    for (x, y, z) in
        [(4, 0, 0), (5, 0, 0), (6, 0, 0), (7, 0, 0), (4, 1, 8), (4, 2, 9), (4, 3, 10), (7, 1, 8), (7, 2, 9), (7, 3, 10)]
    {
        let st = stairs(&b, north);
        b.set(x, y, z, st);
    }
    for bx in [[4, 1, 9, 4, 1, 9], [7, 1, 9, 7, 1, 9], [4, 1, 10, 7, 2, 10], [5, 4, 5, 6, 4, 5]] {
        b.moss_box(rng, bx);
    }
    let st = stairs(&b, east);
    b.set(4, 4, 5, st);
    let st = stairs(&b, west);
    b.set(7, 4, 5, st);
    // The stair shaft down to the basement.
    for i in 0..4 {
        let st = stairs(&b, south);
        b.set(5, -i, 6 + i, st);
        b.set(6, -i, 6 + i, st);
        b.fill_box([5, -i, 7 + i, 6, -i, 9 + i], air);
    }
    b.fill_box([1, -3, 12, 10, -1, 13], air);
    b.fill_box([1, -3, 1, 3, -1, 13], air);
    b.fill_box([1, -3, 1, 9, -1, 5], air);
    for i in (1..=13).step_by(2) {
        b.moss_box(rng, [1, -3, i, 1, -2, i]);
    }
    for i in (2..=12).step_by(2) {
        b.moss_box(rng, [1, -1, i, 3, -1, i]);
    }
    for bx in [[2, -2, 1, 5, -2, 1], [7, -2, 1, 9, -2, 1], [6, -3, 1, 6, -3, 1], [6, -1, 1, 6, -1, 1]] {
        b.moss_box(rng, bx);
    }
    // Trap one: the tripwire across the stairs' foot fires a dispenser by the main chest's wall.
    let hook = |b: &Builder, f: Facing| super::gadgets::hook(b.turn(f), true, false);
    let tripwire = super::gadgets::tripwire(false, true, false);
    let (h1, h2) = (hook(&b, east), hook(&b, west));
    b.set(1, -3, 8, h1);
    b.set(4, -3, 8, h2);
    b.set(2, -3, 8, tripwire);
    b.set(3, -3, 8, tripwire);
    for z in (2..=7).rev() {
        b.set(5, -3, z, wire);
    }
    b.set(5, -3, 1, wire);
    b.set(4, -3, 1, wire);
    b.set(3, -3, 1, mossy);
    let trap = rng.loot().unwrap_or(seed ^ 1);
    b.dispenser(3, -2, 1, north, trap);
    let v = ob::vine(b.turn(south));
    b.set(3, -2, 2, v);
    // Trap two.
    let (h1, h2) = (hook(&b, north), hook(&b, south));
    b.set(7, -3, 1, h1);
    b.set(7, -3, 5, h2);
    for z in 2..=4 {
        b.set(7, -3, z, tripwire);
    }
    b.set(8, -3, 6, wire);
    b.set(9, -3, 6, wire);
    b.set(9, -3, 5, wire);
    b.set(9, -3, 4, mossy);
    b.set(9, -2, 4, wire);
    let trap = rng.loot().unwrap_or(seed ^ 3);
    b.dispenser(9, -2, 3, west, trap);
    let v = ob::vine(b.turn(east));
    b.set(8, -1, 3, v);
    b.set(8, -2, 3, v);
    let main = rng.loot();
    b.java_chest(8, -3, 3, seed, main, LootTable::JungleTemple);
    for (x, y, z) in
        [(9, -3, 2), (8, -3, 1), (4, -3, 5), (5, -2, 5), (5, -1, 5), (6, -3, 5), (7, -2, 5), (7, -1, 5), (8, -3, 5)]
    {
        b.set(x, y, z, mossy);
    }
    b.moss_box(rng, [9, -1, 1, 9, -1, 5]);
    // The lever and piston puzzle that opens the hidden chest.
    b.fill_box([8, -3, 8, 10, -1, 10], air);
    for x in [8, 9, 10] {
        b.set(x, -2, 11, chiseled);
    }
    let lever = r::lever(1 + Facing::ALL.iter().position(|&a| a == b.turn(north)).unwrap() as u8, false);
    for x in [8, 9, 10] {
        b.set(x, -2, 12, lever);
    }
    b.moss_box(rng, [8, -3, 8, 8, -3, 10]);
    b.moss_box(rng, [10, -3, 8, 10, -3, 10]);
    b.set(10, -2, 9, mossy);
    b.set(8, -2, 9, wire);
    b.set(8, -2, 10, wire);
    b.set(10, -1, 9, wire);
    b.set(9, -2, 8, r::piston(4, true, false));
    let west_piston = r::piston(face_code(b.turn(west)), true, false);
    b.set(10, -2, 8, west_piston);
    b.set(10, -1, 8, west_piston);
    // Java's repeater `FACING` is its input side; the engine's is its output.
    let repeater = r::repeater(b.turn(north).opposite(), 1, false);
    b.set(10, -2, 10, repeater);
    let hidden = rng.loot();
    b.java_chest(9, -3, 10, seed ^ 2, hidden, LootTable::JungleTemple);
    b.finish(Kind::JungleTemple, 0)
}

/// Dispenser facing code (`Facing::ALL` order) of a horizontal facing.
fn face_code(f: Facing) -> u8 {
    Facing::ALL.iter().position(|&a| a == f).unwrap() as u8
}

/// Generations 1 to 6's original hut on the centre column's ground
/// (generation 7 ports `SwampHutPiece`, [`scattered`]).
fn swamp_hut(g: &Generator, centre: IVec2, ground: i32, rot: u8) -> Built {
    let floor = ground.max(SEA_LEVEL) + 2;
    let origin = IVec3::new(centre.x - 3, floor, centre.y - 4);
    let mut b = Builder::new(origin, IVec2::new(7, 9), rot);
    let planks = Block::SPRUCE_PLANKS;
    for (x, z) in [(1, 2), (5, 2), (1, 7), (5, 7)] {
        b.foundation(g, x, -1, z, Block::LOG, 8);
    }
    b.fill(1, 0, 1, 5, 0, 7, planks);
    b.room(1, 1, 2, 5, 3, 7, planks, Block::AIR);
    for (x, z) in [(1, 2), (5, 2), (1, 7), (5, 7)] {
        b.fill(x, 1, z, x, 3, z, Block::LOG);
    }
    b.set(3, 1, 2, Block::AIR);
    b.set(3, 2, 2, Block::AIR);
    b.set(1, 2, 4, Block::GLASS_PANE);
    b.set(5, 2, 4, Block::GLASS_PANE);
    b.fill(0, 4, 1, 6, 4, 8, planks);
    b.fill(1, 5, 2, 5, 5, 7, planks);
    b.set(4, 1, 6, Block::CRAFTING_TABLE);
    b.set(2, 1, 6, Block::BROWN_MUSHROOM);
    // `SwampHutPiece` spawns both at its (2, 2, 5); these stay a block
    // apart because saved worlds mark a populated hut by the pair
    // (`cat_spawner::legacy_hut_marker`).
    b.residents.push((crate::entity::MobKind::Witch, b.world(3, 1, 5)));
    b.residents.push((crate::entity::MobKind::Cat, b.world(2, 1, 5)));
    // v1.0 Track 6: `swamp_hut.json`'s overrides use the piece's box
    // (`bounding_box: piece`), `SwampHutPiece`'s 7 × 7 × 9 from Java's y 0
    // (one below this floor) to the top of the roof's box.
    let (a, c) = (b.world(0, -1, 0), b.world(6, 5, 8));
    let mut built = b.finish(Kind::SwampHut, 0);
    built.spawns = Bounds { min: a.min(c), max: a.max(c) };
    built
}

/// Extra shaft depth below the original four-piece laboratory: Java's
/// `nextInt(8) + 4` pieces of three blocks each, minus the four already built.
fn igloo_basement_drop(rng: &mut Rng) -> i32 {
    (rng.below(8) as i32) * 3
}

fn igloo(g: &Generator, centre: IVec2, ground: i32, rot: u8, seed: u64, rng: &mut Rng) -> Built {
    let origin = IVec3::new(centre.x - 4, ground + 1, centre.y - 4);
    let drop = (rng.below(2) == 0).then(|| igloo_basement_drop(rng));
    igloo_at(g, origin, rot, drop, seed, None)
}

/// The original igloo with its floor at `origin`'s y: a basement `drop`
/// blocks below the original four-piece laboratory, if any, and its
/// chest's loot seed `chest` (drawn in generation 7) or mixed from `seed`.
fn igloo_at(g: &Generator, origin: IVec3, rot: u8, drop: Option<i32>, seed: u64, chest: Option<u64>) -> Built {
    let mut b = Builder::new(origin, IVec2::new(9, 9), rot);
    for z in 0..9 {
        for x in 0..9 {
            b.foundation(g, x, -1, z, Block::SNOW, 4);
        }
    }
    // A snow dome: a hemisphere of radius 4 around (4, 0, 5).
    for y in 0..=4 {
        for z in 1..9 {
            for x in 0..9 {
                let d = ((x - 4) * (x - 4) + (z - 5) * (z - 5) + y * y) as f32;
                if d <= 17.0 {
                    b.set(x, y, z, if d >= 9.5 { Block::SNOW } else { Block::AIR });
                }
            }
        }
    }
    // Entrance tunnel.
    b.fill(3, 0, 0, 5, 2, 1, Block::SNOW);
    b.fill(4, 0, 0, 4, 1, 2, Block::AIR);
    b.fill(2, -1, 2, 6, -1, 8, Block::SNOW);
    b.set(2, 0, 5, Block::CRAFTING_TABLE);
    b.set(6, 0, 5, b.facing(Block::FURNACE, Facing::West));
    b.features.push((b.world(6, 0, 5), Feature::UtilityBlock(Block::FURNACE)));
    b.set(2, 0, 6, b.facing(Block::BED_FOOT, Facing::South));
    b.set(2, 0, 7, b.facing(Block::BED_HEAD, Facing::South));
    b.set(4, 0, 7, Block::TORCH);
    for z in 3..=7 {
        for x in 3..=5 {
            if (x, z) != (4, 7) {
                b.set(x, 0, z, Block::carpet(DyeColor::White));
            }
        }
    }
    if let Some(drop) = drop {
        // The secret basement: a trapdoor under the carpet, a ladder down
        // to a stone brick room with a chest and a brewing stand. Java's
        // `IglooPieces.addPieces` stacks `nextInt(8) + 4` three-block shaft
        // pieces, so the laboratory floor sits `depth * 3` blocks down
        // (12..=33); `drop` is how far below the original four-piece room.
        b.set(4, -1, 4, super::redstone_blocks::WOOD_TRAPDOOR);
        let ladder = b.facing(Block::LADDER, Facing::South);
        for y in (-9 - drop)..=-2 {
            b.set(4, y, 4, ladder);
            b.set(4, y, 3, Block::STONE_BRICKS);
        }
        b.room(1, -12 - drop, 4, 7, -9 - drop, 10, Block::STONE_BRICKS, Block::AIR);
        b.fill(1, -13 - drop, 4, 7, -13 - drop, 10, Block::STONE_BRICKS);
        b.fill(1, -8 - drop, 4, 7, -8 - drop, 10, Block::STONE_BRICKS);
        // Reopen the shaft after the room walls and ceiling have been
        // painted; otherwise two wall blocks seal the basement entrance.
        b.fill(4, -12 - drop, 4, 4, -8 - drop, 4, ladder);
        b.fill(4, -12 - drop, 3, 4, -2, 3, Block::STONE_BRICKS);
        let floor = -12 - drop;
        match chest {
            Some(drawn) => b.chest_seeded(2, floor, 9, Facing::North, drawn, LootTable::Igloo),
            None => b.chest(2, floor, 9, Facing::North, seed, LootTable::Igloo),
        }
        b.set(6, floor, 9, Block::BREWING_STAND);
        b.features.push((b.world(6, floor, 9), Feature::IglooBrewing));
        b.set(4, floor, 9, Block::TORCH);
        b.residents.push((crate::entity::MobKind::Villager, b.world(2, floor, 5)));
        b.residents.push((crate::entity::MobKind::ZombieVillager, b.world(6, floor, 5)));
        for (x0, x1) in [(1, 3), (5, 7)] {
            b.fill(x0, floor, 6, x1, floor + 2, 6, Block::IRON_BARS);
        }
        b.fill(3, floor, 4, 3, floor + 2, 6, Block::IRON_BARS);
        b.fill(5, floor, 4, 5, floor + 2, 6, Block::IRON_BARS);
    }
    b.finish(Kind::Igloo, 0)
}

fn outpost(g: &Generator, centre: IVec2, ground: i32, rot: u8, seed: u64) -> Built {
    let origin = IVec3::new(centre.x - 4, ground + 1, centre.y - 4);
    let mut b = Builder::new(origin, IVec2::new(9, 9), rot);
    let (log, planks, walls) = (Block::DARK_OAK_LOG, Block::DARK_OAK_PLANKS, Block::BIRCH_PLANKS);
    for z in 0..9 {
        for x in 0..9 {
            b.foundation(g, x, -1, z, Block::COBBLESTONE, 6);
        }
    }
    b.fill(0, 0, 0, 8, 0, 8, Block::COBBLESTONE);
    for (x, z) in [(1, 1), (7, 1), (1, 7), (7, 7)] {
        b.fill(x, 1, z, x, 18, z, log);
    }
    for y in [6, 12, 18] {
        b.fill(1, y, 1, 7, y, 7, planks);
    }
    // The upper room: birch walls with windows.
    b.room(1, 13, 1, 7, 17, 7, walls, Block::AIR);
    for (x, z) in [(1, 1), (7, 1), (1, 7), (7, 7)] {
        b.fill(x, 13, z, x, 17, z, log);
    }
    for i in [3, 5] {
        b.set(i, 15, 1, Block::AIR);
        b.set(i, 15, 7, Block::AIR);
        b.set(1, 15, i, Block::AIR);
        b.set(7, 15, i, Block::AIR);
    }
    // The lookout: a wider top with a fence railing.
    b.fill(0, 19, 0, 8, 19, 8, planks);
    for i in 0..9 {
        for (x, z) in [(i, 0), (i, 8), (0, i), (8, i)] {
            b.set(x, 20, z, Block::OAK_FENCE);
        }
    }
    let ladder = b.facing(Block::LADDER, Facing::South);
    for y in 1..=19 {
        b.set(4, y, 2, ladder);
        b.set(4, y, 1, if (13..=17).contains(&y) { walls } else { planks });
    }
    b.set(4, 20, 2, Block::AIR);
    b.chest(6, 20, 6, Facing::West, seed, LootTable::Outpost);
    for (x, y, z) in [(3, 20, 4), (5, 13, 4), (3, 1, 5)] {
        b.residents.push((crate::entity::MobKind::Pillager, b.world(x, y, z)));
    }
    b.finish(Kind::Outpost, 0)
}

fn shipwreck(g: &Generator, centre: IVec2, ground: i32, rot: u8, seed: u64, rng: &mut Rng) -> Built {
    let beached = g.column(centre.x, centre.y).biome.is_beach();
    let upside_down = !beached && rng.below(4) == 0;
    let wood = if rng.below(2) == 0 { Block::SPRUCE_PLANKS } else { Block::PLANKS };
    let inside = if beached { Block::AIR } else { Block::WATER };
    let origin = IVec3::new(centre.x - 3, ground - 1, centre.y - 10);
    let mut b = Builder::new(origin, IVec2::new(6, 20), rot);
    let integrity = 0.85;
    let put = |b: &mut Builder, rng: &mut Rng, x: i32, y: i32, z: i32, block: Block| {
        let y = if upside_down { 8 - y } else { y };
        let keep = block != wood || rng.unit() < integrity;
        b.set(x, y, z, if keep { block } else { inside });
    };
    for z in 0..20 {
        let narrow = !(2..=17).contains(&z);
        let (x0, x1) = if narrow { (1, 4) } else { (0, 5) };
        for x in x0..=x1 {
            for y in 0..=4 {
                let shell = y == 0 && !narrow || x == x0 || x == x1 || z == 0 || z == 19 || y == 4;
                let block = if shell { wood } else { inside };
                put(&mut b, rng, x, y, z, block);
            }
        }
    }
    // The cabin at the stern and the mast.
    for y in 5..=7 {
        for z in 14..=18 {
            for x in 1..=4 {
                let edge = x == 1 || x == 4 || z == 14 || z == 18 || y == 7;
                put(&mut b, rng, x, y, z, if edge { wood } else { inside });
            }
        }
    }
    put(&mut b, rng, 2, 5, 14, inside);
    put(&mut b, rng, 2, 6, 14, inside);
    for y in 5..=11 {
        put(&mut b, rng, 2, y, 7, Block::LOG);
    }
    let flip = |y: i32| if upside_down { 8 - y } else { y };
    b.chest(2, flip(1), 3, Facing::South, seed, LootTable::ShipSupply);
    b.chest(3, flip(1), 16, Facing::North, seed ^ 1, LootTable::ShipTreasure);
    b.chest(3, flip(5), 17, Facing::North, seed ^ 2, LootTable::ShipMap);
    b.finish(Kind::Shipwreck, 0)
}

fn ocean_ruin(g: &Generator, centre: IVec2, ground: i32, rot: u8, seed: u64, rng: &mut Rng) -> Built {
    let warm = matches!(
        g.column(centre.x, centre.y).biome,
        Biome::WarmOcean | Biome::LukewarmOcean | Biome::DeepLukewarmOcean
    );
    let big = rng.below(10) < 3;
    let size = if big { 12 } else { 7 };
    let origin = IVec3::new(centre.x - size / 2, ground, centre.y - size / 2);
    let mut b = Builder::new(origin, IVec2::new(size, size), rot);
    let pick = |rng: &mut Rng| -> Block {
        if warm {
            [Block::SANDSTONE, Block::SANDSTONE, Block::SMOOTH_STONE][rng.below(3) as usize]
        } else {
            [Block::STONE_BRICKS, Block::MOSSY_STONE_BRICKS, Block::CRACKED_STONE_BRICKS, Block::STONE_BRICKS]
                [rng.below(4) as usize]
        }
    };
    for z in 0..size {
        for x in 0..size {
            let block = pick(rng);
            b.set(x, 0, z, block);
        }
    }
    let rooms: &[(i32, i32, i32, i32)] = if big { &[(0, 0, 11, 11), (3, 3, 8, 8)] } else { &[(0, 0, 6, 6)] };
    for &(x0, z0, x1, z1) in rooms {
        for z in z0..=z1 {
            for x in x0..=x1 {
                if x != x0 && x != x1 && z != z0 && z != z1 {
                    continue;
                }
                let tall = 1 + rng.below(if big { 5 } else { 3 }) as i32;
                for y in 1..=tall {
                    if rng.unit() < 0.75 {
                        let block = pick(rng);
                        b.set(x, y, z, block);
                    }
                }
            }
        }
    }
    let (cx, cz) = if big { (5, 5) } else { (3, 3) };
    b.chest(cx, 1, cz, Facing::South, seed, if big { LootTable::RuinBig } else { LootTable::RuinSmall });
    if warm {
        b.set(cx + 1, 1, cz, Block::MAGMA);
    }
    b.finish(Kind::OceanRuin, 6)
}

/// v0.16 Track F: a generation 5 shipwreck (`super::shipwreck`) as a
/// temple: its template's blocks and chests.
fn shipwreck_v5(g: &Generator, start: super::shipwreck::Start, seed: u64) -> Built {
    let w = super::shipwreck::build(g, start, seed);
    Built {
        kind: Kind::Shipwreck,
        bounds: w.bounds,
        blocks: w.blocks,
        features: w.chests,
        spawns: w.bounds,
        residents: Vec::new(),
        placed: Vec::new(),
        mansion: None,
    }
}

/// v0.16 Track F: a generation 5 monument (`super::monument`) as a temple:
/// its blocks, the building's box as the spawn override's `full` box, and
/// its three elder guardians.
fn monument_v5(g: &Generator, start: IVec2) -> Built {
    let layout = super::monument::layout(g.seed, start);
    let built = super::monument::build(g, &layout);
    let mut min = IVec3::splat(i32::MAX);
    let mut max = IVec3::splat(i32::MIN);
    for (p, _) in &built.blocks {
        min = min.min(*p);
        max = max.max(*p);
    }
    Built {
        kind: Kind::Monument,
        bounds: Bounds { min, max },
        residents: super::monument::residents(&built),
        blocks: built.blocks,
        features: Vec::new(),
        spawns: built.bounds,
        placed: Vec::new(),
        mansion: None,
    }
}

/// Java's ocean monument: a 58×58 prismarine building on the deep sea
/// floor, two wings and a central tower over the gold-filled core room,
/// lit by sea lanterns and flooded inside.
fn monument(g: &Generator, centre: IVec2, rot: u8, rng: &mut Rng) -> Built {
    const BASE: i32 = 39;
    let origin = IVec3::new(centre.x - 29, BASE, centre.y - 29);
    let mut b = Builder::new(origin, IVec2::new(58, 58), rot);
    let (pr, br, dark, lamp) = (ob::PRISMARINE, ob::PRISMARINE_BRICKS, ob::DARK_PRISMARINE, ob::SEA_LANTERN);
    let w = Block::WATER;
    // Legs down to the sea floor.
    for z in (0..58).step_by(6) {
        for x in (0..58).step_by(6) {
            b.foundation(g, x, -1, z, pr, 30);
        }
    }
    for z in 0..58 {
        for x in [0, 57] {
            b.foundation(g, x, -1, z, pr, 30);
        }
        b.foundation(g, z, -1, 0, pr, 30);
        b.foundation(g, z, -1, 57, pr, 30);
    }
    // The ground floor: a flooded hall under the whole building.
    b.fill(0, 0, 0, 57, 0, 57, br);
    for y in 1..=7 {
        for z in 0..58 {
            for x in 0..58 {
                let edge = x == 0 || x == 57 || z == 0 || z == 57;
                let lamp_spot = edge && y == 4 && (x + z) % 6 == 3;
                b.set(
                    x,
                    y,
                    z,
                    if lamp_spot {
                        lamp
                    } else if edge {
                        pr
                    } else {
                        w
                    },
                );
            }
        }
    }
    b.fill(0, 8, 0, 57, 8, 57, br);
    // Pillars holding up the hall.
    for z in (6..52).step_by(9) {
        for x in (6..52).step_by(9) {
            b.fill(x, 1, z, x + 1, 7, z + 1, br);
            b.set(x, 4, z, lamp);
        }
    }
    // The entrance in the front wall.
    b.fill(25, 1, 0, 32, 6, 0, w);
    // Two wings with rooms for the elder guardians.
    for x0 in [2, 39] {
        b.room(x0, 9, 22, x0 + 16, 15, 55, pr, w);
        b.fill(x0, 16, 22, x0 + 16, 16, 55, br);
        b.fill(x0 + 7, 9, 34, x0 + 9, 9, 40, w);
        for z in (25..55).step_by(6) {
            b.set(x0, 12, z, lamp);
            b.set(x0 + 16, 12, z, lamp);
        }
        // Sponge rooms tucked under the wing roofs.
        if rng.below(2) == 0 {
            b.fill(x0 + 3, 15, 44, x0 + 6, 15, 47, ob::WET_SPONGE);
        }
    }
    // The central tower over the core.
    b.room(20, 9, 20, 37, 20, 49, pr, w);
    b.fill(20, 21, 20, 37, 21, 49, br);
    b.fill(24, 22, 24, 33, 22, 45, dark);
    b.fill(26, 23, 26, 31, 23, 43, dark);
    b.fill(27, 9, 27, 30, 9, 30, w);
    for z in (22..48).step_by(5) {
        b.set(20, 16, z, lamp);
        b.set(37, 16, z, lamp);
    }
    // Open passages through the hall ceiling into each upper room.
    for x0 in [2, 39] {
        b.fill(x0 + 7, 8, 34, x0 + 9, 9, 36, w);
    }
    b.fill(27, 8, 27, 30, 9, 29, w);
    // The core room: dark prismarine around eight blocks of gold.
    b.room(24, 10, 30, 33, 16, 39, dark, w);
    b.fill(24, 17, 30, 33, 17, 39, dark);
    b.fill(28, 12, 34, 29, 13, 35, Block::GOLD_BLOCK);
    b.set(25, 13, 31, lamp);
    b.set(32, 13, 38, lamp);
    b.set(28, 10, 30, w);
    b.set(28, 11, 30, w);
    for (x, y, z) in [(10, 12, 38), (47, 12, 38), (29, 18, 43)] {
        b.residents.push((crate::entity::MobKind::ElderGuardian, b.world(x, y, z)));
    }
    // R10 (MOB-01c): `monument.json`'s overrides hold over the structure's
    // full box, which is `MonumentBuilding`'s 58 × 23 × 58 from y 39 to 61
    // (`makeBoundingBox(west, 39, north, direction, 58, 23, 58)`). This
    // older building has the same footprint and base, so its box is that
    // one: not the legs down to the sea floor, nor four blocks over the roof.
    let (a, c) = (b.world(0, 0, 0), b.world(57, 22, 57));
    let mut built = b.finish(Kind::Monument, 4);
    built.spawns = Bounds { min: a.min(c), max: a.max(c) };
    built
}

// Tables are the Java 26.3 chest loot tables, pinned in
// `tests/fixtures/java/26.3/world_defects.json` and checked against it by
// `loot_tables_match_the_java_26_3_fixture`. Entries whose item does not exist
// yet (trim templates, experience bottles and stews) stay empty at their
// original weight rather than redistributing their probability.
#[cfg(test)]
const DESERTPYRAMID_0: &[L] = &[
    L { item: Some(Item::DIAMOND), weight: 5, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::IRON_INGOT), weight: 15, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::GOLD_INGOT), weight: 15, lo: 2, hi: 7, enchanted: false, damage: None },
    L { item: Some(Item::EMERALD), weight: 15, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::BONE), weight: 25, lo: 4, hi: 6, enchanted: false, damage: None },
    L { item: Some(Item::SPIDER_EYE), weight: 25, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::ROTTEN_FLESH), weight: 25, lo: 3, hi: 7, enchanted: false, damage: None },
    L { item: Some(Item::LEATHER), weight: 20, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(crate::equipment::COPPER_HORSE_ARMOR), weight: 15, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_horse_armor
    L { item: Some(Item::IRON_HORSE_ARMOR), weight: 15, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::GOLDEN_HORSE_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::DIAMOND_HORSE_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::BOOK), weight: 20, lo: 1, hi: 1, enchanted: true, damage: None },
    L { item: Some(Item::GOLDEN_APPLE), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::ENCHANTED_GOLDEN_APPLE), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: None, weight: 15, lo: 1, hi: 1, enchanted: false, damage: None }, // None
];
#[cfg(test)]
const DESERTPYRAMID_1: &[L] = &[
    L { item: Some(Item::BONE), weight: 10, lo: 1, hi: 8, enchanted: false, damage: None },
    L { item: Some(Item::GUNPOWDER), weight: 10, lo: 1, hi: 8, enchanted: false, damage: None },
    L { item: Some(Item::ROTTEN_FLESH), weight: 10, lo: 1, hi: 8, enchanted: false, damage: None },
    L { item: Some(Item::STRING), weight: 10, lo: 1, hi: 8, enchanted: false, damage: None },
    L { item: Some(Item::from_block(Block::SAND)), weight: 10, lo: 1, hi: 8, enchanted: false, damage: None },
];
#[cfg(test)]
const DESERTPYRAMID_2: &[L] = &[
    L { item: None, weight: 6, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: None, weight: 1, lo: 2, hi: 2, enchanted: false, damage: None }, // dune_armor_trim_smithing_template
];
#[cfg(test)]
const JUNGLETEMPLE_0: &[L] = &[
    L { item: Some(Item::DIAMOND), weight: 3, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::IRON_INGOT), weight: 10, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::GOLD_INGOT), weight: 15, lo: 2, hi: 7, enchanted: false, damage: None },
    L { item: Some(Item::from_block(ob::BAMBOO)), weight: 15, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::EMERALD), weight: 2, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::BONE), weight: 20, lo: 4, hi: 6, enchanted: false, damage: None },
    L { item: Some(Item::ROTTEN_FLESH), weight: 16, lo: 3, hi: 7, enchanted: false, damage: None },
    L { item: Some(Item::LEATHER), weight: 3, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(crate::equipment::COPPER_HORSE_ARMOR), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_horse_armor
    L { item: Some(Item::IRON_HORSE_ARMOR), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::GOLDEN_HORSE_ARMOR), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::DIAMOND_HORSE_ARMOR), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::BOOK), weight: 1, lo: 1, hi: 1, enchanted: true, damage: None },
];
#[cfg(test)]
const JUNGLETEMPLE_1: &[L] = &[
    L { item: None, weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: None, weight: 1, lo: 2, hi: 2, enchanted: false, damage: None }, // wild_armor_trim_smithing_template
];
#[cfg(test)]
const IGLOO_0: &[L] = &[
    L { item: Some(Item::APPLE), weight: 15, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::COAL), weight: 15, lo: 1, hi: 4, enchanted: false, damage: None },
    L { item: Some(Item::GOLD_NUGGET), weight: 10, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::tool(ToolKind::Axe, Tier::Stone)), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::ROTTEN_FLESH), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::EMERALD), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::WHEAT), weight: 10, lo: 2, hi: 3, enchanted: false, damage: None },
];
#[cfg(test)]
const IGLOO_1: &[L] = &[L { item: Some(Item::GOLDEN_APPLE), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }];
#[cfg(test)]
const OUTPOST_0: &[L] = &[L { item: Some(Item::CROSSBOW), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }];
#[cfg(test)]
const OUTPOST_1: &[L] = &[
    L { item: Some(Item::WHEAT), weight: 7, lo: 3, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::POTATO), weight: 5, lo: 2, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::CARROT), weight: 5, lo: 3, hi: 5, enchanted: false, damage: None },
];
#[cfg(test)]
const OUTPOST_2: &[L] =
    &[L { item: Some(Item::from_block(Block::DARK_OAK_LOG)), weight: 1, lo: 2, hi: 3, enchanted: false, damage: None }];
#[cfg(test)]
const OUTPOST_3: &[L] = &[
    L { item: None, weight: 7, lo: 1, hi: 1, enchanted: false, damage: None }, // experience_bottle
    L { item: Some(Item::STRING), weight: 4, lo: 1, hi: 6, enchanted: false, damage: None },
    L { item: Some(Item::ARROW), weight: 4, lo: 2, hi: 7, enchanted: false, damage: None },
    L { item: Some(Item::from_block(super::gadgets::HOOK)), weight: 3, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::IRON_INGOT), weight: 3, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::BOOK), weight: 1, lo: 1, hi: 1, enchanted: true, damage: None },
];
#[cfg(test)]
const OUTPOST_4: &[L] = &[L { item: Some(Item::GOAT_HORN), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }];
#[cfg(test)]
const OUTPOST_5: &[L] = &[
    L { item: None, weight: 3, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: None, weight: 1, lo: 2, hi: 2, enchanted: false, damage: None }, // sentry_armor_trim_smithing_template
];
#[cfg(test)]
const SHIPSUPPLY_0: &[L] = &[
    L { item: Some(Item::PAPER), weight: 8, lo: 1, hi: 12, enchanted: false, damage: None },
    L { item: Some(Item::POTATO), weight: 7, lo: 2, hi: 6, enchanted: false, damage: None },
    L { item: Some(Item::from_block(ob::MOSS_BLOCK)), weight: 7, lo: 1, hi: 4, enchanted: false, damage: None },
    L { item: Some(Item::POISONOUS_POTATO), weight: 7, lo: 2, hi: 6, enchanted: false, damage: None },
    L { item: Some(Item::CARROT), weight: 7, lo: 4, hi: 8, enchanted: false, damage: None },
    L { item: Some(Item::WHEAT), weight: 7, lo: 8, hi: 21, enchanted: false, damage: None },
    L { item: None, weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // suspicious_stew
    L { item: Some(Item::COAL), weight: 6, lo: 2, hi: 8, enchanted: false, damage: None },
    L { item: Some(Item::ROTTEN_FLESH), weight: 5, lo: 5, hi: 24, enchanted: false, damage: None },
    L { item: Some(Item::from_block(Block::PUMPKIN)), weight: 2, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::from_block(ob::BAMBOO)), weight: 2, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::GUNPOWDER), weight: 3, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::from_block(Block::TNT)), weight: 1, lo: 1, hi: 2, enchanted: false, damage: None },
    L {
        item: Some(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather)),
        weight: 3,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    },
    L {
        item: Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Leather)),
        weight: 3,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    },
    L {
        item: Some(Item::armor(ArmorPiece::Leggings, ArmorMaterial::Leather)),
        weight: 3,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    },
    L {
        item: Some(Item::armor(ArmorPiece::Boots, ArmorMaterial::Leather)),
        weight: 3,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    },
];
#[cfg(test)]
const SHIPSUPPLY_1: &[L] = &[
    L { item: None, weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: None, weight: 1, lo: 2, hi: 2, enchanted: false, damage: None }, // coast_armor_trim_smithing_template
];
#[cfg(test)]
const SHIPSUPPLY_2: &[L] = &[
    L { item: None, weight: 148, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: Some(crate::equipment::COPPER_NAUTILUS_ARMOR), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_nautilus_armor
    L { item: Some(crate::equipment::IRON_NAUTILUS_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_nautilus_armor
    L { item: Some(crate::equipment::GOLDEN_NAUTILUS_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_nautilus_armor
    L { item: Some(crate::equipment::DIAMOND_NAUTILUS_ARMOR), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // diamond_nautilus_armor
];
#[cfg(test)]
const SHIPTREASURE_0: &[L] = &[
    L { item: Some(Item::IRON_INGOT), weight: 90, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::GOLD_INGOT), weight: 10, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::EMERALD), weight: 40, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::DIAMOND), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: None, weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // experience_bottle
];
#[cfg(test)]
const SHIPTREASURE_1: &[L] = &[
    L { item: Some(Item::IRON_NUGGET), weight: 50, lo: 1, hi: 10, enchanted: false, damage: None },
    L { item: Some(Item::GOLD_NUGGET), weight: 10, lo: 1, hi: 10, enchanted: false, damage: None },
    L { item: Some(Item::LAPIS_LAZULI), weight: 20, lo: 1, hi: 10, enchanted: false, damage: None },
];
#[cfg(test)]
const SHIPTREASURE_2: &[L] = &[
    L { item: None, weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: None, weight: 1, lo: 2, hi: 2, enchanted: false, damage: None }, // coast_armor_trim_smithing_template
];
#[cfg(test)]
const SHIPTREASURE_3: &[L] = &[
    L { item: None, weight: 148, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: Some(crate::equipment::COPPER_NAUTILUS_ARMOR), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_nautilus_armor
    L { item: Some(crate::equipment::IRON_NAUTILUS_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_nautilus_armor
    L { item: Some(crate::equipment::GOLDEN_NAUTILUS_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_nautilus_armor
    L { item: Some(crate::equipment::DIAMOND_NAUTILUS_ARMOR), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // diamond_nautilus_armor
];
#[cfg(test)]
const SHIPMAP_0: &[L] = &[
    L { item: Some(Item::BURIED_TREASURE_MAP), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // buried_treasure_map
];
#[cfg(test)]
const SHIPMAP_1: &[L] = &[
    L { item: Some(Item::COMPASS), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::MAP), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // map
    L { item: Some(Item::CLOCK), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::PAPER), weight: 20, lo: 1, hi: 10, enchanted: false, damage: None },
    L { item: Some(Item::FEATHER), weight: 10, lo: 1, hi: 5, enchanted: false, damage: None },
    L { item: Some(Item::BOOK), weight: 5, lo: 1, hi: 5, enchanted: false, damage: None },
];
#[cfg(test)]
const SHIPMAP_2: &[L] = &[
    L { item: None, weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: None, weight: 1, lo: 2, hi: 2, enchanted: false, damage: None }, // coast_armor_trim_smithing_template
];
#[cfg(test)]
const SHIPMAP_3: &[L] = &[
    L { item: None, weight: 148, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: Some(crate::equipment::COPPER_NAUTILUS_ARMOR), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_nautilus_armor
    L { item: Some(crate::equipment::IRON_NAUTILUS_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_nautilus_armor
    L { item: Some(crate::equipment::GOLDEN_NAUTILUS_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_nautilus_armor
    L { item: Some(crate::equipment::DIAMOND_NAUTILUS_ARMOR), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // diamond_nautilus_armor
];
#[cfg(test)]
const RUINSMALL_0: &[L] = &[
    L { item: Some(Item::COAL), weight: 10, lo: 1, hi: 4, enchanted: false, damage: None },
    L { item: Some(Item::tool(ToolKind::Axe, Tier::Stone)), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(crate::weapons::spear(Tier::Stone)), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // stone_spear
    L { item: Some(Item::ROTTEN_FLESH), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::EMERALD), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::WHEAT), weight: 10, lo: 2, hi: 3, enchanted: false, damage: None },
];
#[cfg(test)]
const RUINSMALL_1: &[L] = &[
    L {
        item: Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Leather)),
        weight: 1,
        lo: 1,
        hi: 1,
        enchanted: false,
        damage: None,
    },
    L {
        item: Some(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Gold)),
        weight: 1,
        lo: 1,
        hi: 1,
        enchanted: false,
        damage: None,
    },
    L { item: Some(Item::FISHING_ROD), weight: 5, lo: 1, hi: 1, enchanted: true, damage: None },
    L { item: Some(Item::BURIED_TREASURE_MAP), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // buried_treasure_map
];
#[cfg(test)]
const RUINSMALL_2: &[L] = &[
    L { item: None, weight: 148, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: Some(crate::equipment::COPPER_NAUTILUS_ARMOR), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_nautilus_armor
    L { item: Some(crate::equipment::IRON_NAUTILUS_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_nautilus_armor
    L { item: Some(crate::equipment::GOLDEN_NAUTILUS_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_nautilus_armor
    L { item: Some(crate::equipment::DIAMOND_NAUTILUS_ARMOR), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // diamond_nautilus_armor
];
#[cfg(test)]
const RUINBIG_0: &[L] = &[
    L { item: Some(Item::COAL), weight: 10, lo: 1, hi: 4, enchanted: false, damage: None },
    L { item: Some(Item::GOLD_NUGGET), weight: 10, lo: 1, hi: 3, enchanted: false, damage: None },
    L { item: Some(Item::EMERALD), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(crate::weapons::spear(Tier::Stone)), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // stone_spear
    L { item: Some(Item::WHEAT), weight: 10, lo: 2, hi: 3, enchanted: false, damage: None },
];
#[cfg(test)]
const RUINBIG_1: &[L] = &[
    L { item: Some(Item::GOLDEN_APPLE), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None },
    L { item: Some(Item::BOOK), weight: 5, lo: 1, hi: 1, enchanted: true, damage: None },
    L {
        item: Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Leather)),
        weight: 1,
        lo: 1,
        hi: 1,
        enchanted: false,
        damage: None,
    },
    L {
        item: Some(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Gold)),
        weight: 1,
        lo: 1,
        hi: 1,
        enchanted: false,
        damage: None,
    },
    L { item: Some(Item::FISHING_ROD), weight: 5, lo: 1, hi: 1, enchanted: true, damage: None },
    L { item: Some(Item::BURIED_TREASURE_MAP), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // buried_treasure_map
];
#[cfg(test)]
const RUINBIG_2: &[L] = &[
    L { item: None, weight: 148, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: Some(crate::equipment::COPPER_NAUTILUS_ARMOR), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_nautilus_armor
    L { item: Some(crate::equipment::IRON_NAUTILUS_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_nautilus_armor
    L { item: Some(crate::equipment::GOLDEN_NAUTILUS_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_nautilus_armor
    L { item: Some(crate::equipment::DIAMOND_NAUTILUS_ARMOR), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // diamond_nautilus_armor
];

#[cfg(test)]
const RUINEDPORTAL_0: &[L] = &[
    L { item: Some(Item::from_block(Block::OBSIDIAN)), weight: 40, lo: 1, hi: 2, enchanted: false, damage: None }, // obsidian
    L { item: Some(Item::FLINT), weight: 40, lo: 1, hi: 4, enchanted: false, damage: None }, // flint
    L { item: Some(Item::IRON_NUGGET), weight: 40, lo: 9, hi: 18, enchanted: false, damage: None }, // iron_nugget
    L { item: Some(Item::FLINT_AND_STEEL), weight: 40, lo: 1, hi: 1, enchanted: false, damage: None }, // flint_and_steel
    L { item: Some(Item::FIRE_CHARGE), weight: 40, lo: 1, hi: 1, enchanted: false, damage: None },     // fire_charge
    L { item: Some(Item::GOLDEN_APPLE), weight: 15, lo: 1, hi: 1, enchanted: false, damage: None },    // golden_apple
    L { item: Some(Item::GOLD_NUGGET), weight: 15, lo: 4, hi: 24, enchanted: false, damage: None },    // gold_nugget
    L { item: Some(Item::tool(ToolKind::Sword, Tier::Gold)), weight: 15, lo: 1, hi: 1, enchanted: true, damage: None }, // golden_sword
    L { item: Some(Item::tool(ToolKind::Axe, Tier::Gold)), weight: 15, lo: 1, hi: 1, enchanted: true, damage: None }, // golden_axe
    L { item: Some(Item::tool(ToolKind::Hoe, Tier::Gold)), weight: 15, lo: 1, hi: 1, enchanted: true, damage: None }, // golden_hoe
    L { item: Some(Item::tool(ToolKind::Shovel, Tier::Gold)), weight: 15, lo: 1, hi: 1, enchanted: true, damage: None }, // golden_shovel
    L {
        item: Some(Item::tool(ToolKind::Pickaxe, Tier::Gold)),
        weight: 15,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    }, // golden_pickaxe
    L {
        item: Some(Item::armor(ArmorPiece::Boots, ArmorMaterial::Gold)),
        weight: 15,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    }, // golden_boots
    L {
        item: Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Gold)),
        weight: 15,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    }, // golden_chestplate
    L {
        item: Some(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Gold)),
        weight: 15,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    }, // golden_helmet
    L {
        item: Some(Item::armor(ArmorPiece::Leggings, ArmorMaterial::Gold)),
        weight: 15,
        lo: 1,
        hi: 1,
        enchanted: true,
        damage: None,
    }, // golden_leggings
    L { item: Some(Item::GLISTERING_MELON_SLICE), weight: 5, lo: 4, hi: 12, enchanted: false, damage: None }, // glistering_melon_slice
    L { item: Some(Item::GOLDEN_HORSE_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_horse_armor
    L {
        item: Some(Item::from_block(super::redstone_blocks::plate(2, 0))),
        weight: 5,
        lo: 1,
        hi: 1,
        enchanted: false,
        damage: None,
    }, // light_weighted_pressure_plate
    L { item: Some(Item::GOLDEN_CARROT), weight: 5, lo: 4, hi: 12, enchanted: false, damage: None }, // golden_carrot
    L { item: Some(Item::CLOCK), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None },          // clock
    L { item: Some(Item::GOLD_INGOT), weight: 5, lo: 2, hi: 8, enchanted: false, damage: None },     // gold_ingot
    L { item: Some(Item::from_block(Block::BELL)), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // bell
    L { item: Some(Item::ENCHANTED_GOLDEN_APPLE), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // enchanted_golden_apple
    L { item: Some(Item::from_block(Block::GOLD_BLOCK)), weight: 1, lo: 1, hi: 2, enchanted: false, damage: None }, // gold_block
];
#[cfg(test)]
const RUINEDPORTAL_1: &[L] = &[
    L { item: None, weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L {
        item: Some(Item::from_block(super::utilities::LODESTONE)),
        weight: 2,
        lo: 1,
        hi: 2,
        enchanted: false,
        damage: None,
    }, // lodestone
];
#[cfg(test)]
const BURIEDTREASURE_0: &[L] = &[
    L { item: Some(Item::HEART_OF_THE_SEA), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // heart_of_the_sea
];
#[cfg(test)]
const BURIEDTREASURE_1: &[L] = &[
    L { item: Some(Item::IRON_INGOT), weight: 20, lo: 1, hi: 4, enchanted: false, damage: None }, // iron_ingot
    L { item: Some(Item::GOLD_INGOT), weight: 10, lo: 1, hi: 4, enchanted: false, damage: None }, // gold_ingot
    L { item: Some(Item::from_block(Block::TNT)), weight: 5, lo: 1, hi: 2, enchanted: false, damage: None }, // tnt
];
#[cfg(test)]
const BURIEDTREASURE_2: &[L] = &[
    L { item: Some(Item::EMERALD), weight: 5, lo: 4, hi: 8, enchanted: false, damage: None }, // emerald
    L { item: Some(Item::DIAMOND), weight: 5, lo: 1, hi: 2, enchanted: false, damage: None }, // diamond
    L { item: Some(Item::PRISMARINE_CRYSTALS), weight: 5, lo: 1, hi: 5, enchanted: false, damage: None }, // prismarine_crystals
];
#[cfg(test)]
const BURIEDTREASURE_3: &[L] = &[
    L {
        item: Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Leather)),
        weight: 1,
        lo: 1,
        hi: 1,
        enchanted: false,
        damage: None,
    }, // leather_chestplate
    L { item: Some(Item::tool(ToolKind::Sword, Tier::Iron)), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_sword
    L { item: Some(crate::weapons::spear(Tier::Iron)), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_spear
];
#[cfg(test)]
const BURIEDTREASURE_4: &[L] = &[
    L { item: Some(Item::COOKED_COD), weight: 1, lo: 2, hi: 4, enchanted: false, damage: None }, // cooked_cod
    L { item: Some(Item::COOKED_SALMON), weight: 1, lo: 2, hi: 4, enchanted: false, damage: None }, // cooked_salmon
];
#[cfg(test)]
const BURIEDTREASURE_5: &[L] = &[
    L { item: Some(Item::potion(crate::potion::Potion(14))), weight: 1, lo: 1, hi: 1, enchanted: false, damage: None }, // potion
];
#[cfg(test)]
const BURIEDTREASURE_6: &[L] = &[
    L { item: None, weight: 148, lo: 1, hi: 1, enchanted: false, damage: None }, // None
    L { item: Some(crate::equipment::COPPER_NAUTILUS_ARMOR), weight: 20, lo: 1, hi: 1, enchanted: false, damage: None }, // copper_nautilus_armor
    L { item: Some(crate::equipment::IRON_NAUTILUS_ARMOR), weight: 10, lo: 1, hi: 1, enchanted: false, damage: None }, // iron_nautilus_armor
    L { item: Some(crate::equipment::GOLDEN_NAUTILUS_ARMOR), weight: 5, lo: 1, hi: 1, enchanted: false, damage: None }, // golden_nautilus_armor
    L { item: Some(crate::equipment::DIAMOND_NAUTILUS_ARMOR), weight: 2, lo: 1, hi: 1, enchanted: false, damage: None }, // diamond_nautilus_armor
];

#[cfg(test)]
const REGULAR_GOAT_HORNS: u32 = 4;

/// Fills a structure's chest from its loot table.
pub fn loot(seed: u64, table: LootTable) -> Chest {
    loot_resolved(seed, table, |s| (s.item != Item::BURIED_TREASURE_MAP).then_some(s))
}

/// Resolves exploration functions before LootTable.fill shuffles or splits.
pub fn loot_resolved(seed: u64, table: LootTable, resolve: impl FnMut(Stack) -> Option<Stack>) -> Chest {
    super::loot::table_with_random(table.name(), &mut super::loot::LootRandom::new(seed), resolve)
}

impl LootTable {
    pub fn name(self) -> &'static str {
        match self {
            Self::DesertPyramid => "desert_pyramid",
            Self::JungleTemple => "jungle_temple",
            Self::Dispenser => "jungle_temple_dispenser",
            Self::Igloo => "igloo_chest",
            Self::Outpost => "pillager_outpost",
            Self::ShipSupply => "shipwreck_supply",
            Self::ShipTreasure => "shipwreck_treasure",
            Self::ShipMap => "shipwreck_map",
            Self::RuinSmall => "underwater_ruin_small",
            Self::RuinBig => "underwater_ruin_big",
            Self::RuinedPortal => "ruined_portal",
            Self::BuriedTreasure => "buried_treasure",
            Self::Mansion => "woodland_mansion",
            Self::EndCity => "end_city_treasure",
        }
    }
}

// The native hut frame starts at its floor (Java's floor is local y=1).
#[cfg(test)]
pub(crate) fn test_swamp_hut(rot: u8) -> Built {
    swamp_hut(&Generator::new(42), IVec2::ZERO, 70, rot)
}

#[cfg(test)]
mod tests {
    /// Spawning's cached lookup finds what `near` does, in the same order,
    /// on a walk that crosses cells and comes back to earlier ones.
    #[test]
    fn near_cached_matches_near() {
        let g = Generator::new(12345);
        let at = g.temples.nearest(&g, Kind::Shipwreck, IVec2::ZERO, 4000).unwrap_or(IVec3::ZERO);
        let mut seen = 0;
        for step in 0..120 {
            let t = f64::from(step) * 0.11;
            let p = at + IVec3::new((t.sin() * 300.0) as i32, 70, (t.cos() * 260.0) as i32 - 100);
            let key = |v: Vec<Arc<Built>>| v.iter().map(|b| (b.kind, b.bounds.min, b.bounds.max)).collect::<Vec<_>>();
            let near = key(g.temples.near(&g, p, 160));
            assert_eq!(key(g.temples.near_cached(&g, p, 160)), near, "at {p}");
            seen += near.len();
        }
        assert!(seen > 0, "the walk passes structures");
    }

    #[test]
    #[ignore]
    fn terrain_envelope_outpost_availability() {
        for seed in [42, 12345, 2024] {
            let g = Generator::new(seed);
            let (mut before, mut after, mut residents) = (0, 0, 0);
            for z in -22..=22 {
                for x in -22..=22 {
                    let r = IVec2::new(x, z);
                    if g.temples.valid_start(&g, Kind::Outpost, g.temples.start(Kind::Outpost, r)) {
                        before += 1;
                    }
                    if let Some(b) = g.temples.get(&g, Kind::Outpost, r) {
                        after += 1;
                        residents += usize::from(!b.residents.is_empty());
                    }
                }
            }
            println!("seed {seed}: 2025 cells; outposts {before} -> {after}, with residents {residents}");
            assert!(residents > 0, "no outpost residents survive placement");
        }
    }

    use super::*;

    #[test]
    fn java_seeded_starts_match_reference_coordinates() {
        for (seed, region, kind, expected) in [
            (1, IVec2::ZERO, Kind::DesertPyramid, IVec2::new(14, 10)),
            (5, IVec2::new(-3, 2), Kind::Shipwreck, IVec2::new(-59, 65)),
            (12345, IVec2::new(-7, -8), Kind::Monument, IVec2::new(-216, -242)),
        ] {
            assert_eq!(Temples::new(seed).start(kind, region), expected);
        }
    }

    #[test]
    fn rotated_builds_and_their_features_fit_the_discovery_radius() {
        let g = Generator::new(1);
        let centre = IVec2::new(-40, -56);
        for kind in Kind::ALL {
            for rot in 0..4 {
                let mut rng = Rng(3);
                let built = match kind {
                    Kind::DesertPyramid => desert_pyramid(&g, centre, 70, rot, 9),
                    Kind::JungleTemple => jungle_temple(&g, centre, 70, rot, 9, &mut rng),
                    Kind::SwampHut => swamp_hut(&g, centre, 70, rot),
                    Kind::Igloo => igloo(&g, centre, 70, rot, 9, &mut rng),
                    Kind::Outpost => outpost(&g, centre, 70, rot, 9),
                    Kind::Shipwreck => shipwreck(&g, centre, 40, rot, 9, &mut rng),
                    Kind::OceanRuin => ocean_ruin(&g, centre, 40, rot, 9, &mut rng),
                    Kind::Monument => monument(&g, centre, rot, &mut rng),
                    // Laid out by `mansion` and `camp_templates`, which have their own tests.
                    Kind::Mansion | Kind::AbandonedCamp => continue,
                };
                assert!(
                    built.bounds.contains(IVec3::new(centre.x, built.bounds.min.y, centre.y)),
                    "{kind:?} rotation {rot} moves off its start"
                );
                for &(p, _) in &built.blocks {
                    let offset = IVec2::new(p.x, p.z) - centre;
                    assert!(offset.abs().max_element() <= kind.reach(), "{kind:?} rotation {rot} clips {p}");
                }
                for (p, feature) in &built.features {
                    assert!(built.bounds.contains(*p));
                    let block = built.blocks.iter().find(|(q, _)| q == p).unwrap().1;
                    match feature {
                        Feature::TempleChest(..) => assert!(super::super::chest::is_chest(block)),
                        Feature::UtilityBlock(site) => assert_eq!(block.base(), *site),
                        Feature::IglooBrewing => assert_eq!(block, Block::BREWING_STAND),
                        _ => panic!("unexpected feature in {kind:?}"),
                    }
                }
                if kind == Kind::JungleTemple {
                    for &(p, block) in &built.blocks {
                        if let Some((facing, _, _)) = super::super::gadgets::hook_state(block) {
                            let support = p - facing.offset();
                            assert!(built.blocks.iter().find(|(q, _)| *q == support).unwrap().1.is_solid());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dispenser_loot_fits_the_visible_inventory() {
        for seed in 0..256 {
            let chest = loot(seed, LootTable::Dispenser);
            assert!(chest.slots[..9].iter().flatten().all(|s| s.item == Item::ARROW && (1..=7).contains(&s.count)));
            assert!((1..=9).contains(&chest.slots[..9].iter().flatten().count()));
            assert!((2..=14).contains(&chest.slots.iter().flatten().map(|s| s.count as u32).sum::<u32>()));
            assert!(chest.slots[9..].iter().all(Option::is_none));
            assert!(loot(seed, LootTable::Igloo).slots.iter().flatten().any(|s| s.item == Item::GOLDEN_APPLE));
            assert!(
                !loot(seed, LootTable::ShipTreasure).slots.iter().flatten().any(|s| s.item == Item::HEART_OF_THE_SEA)
            );
        }
    }

    #[test]
    fn locate_obeys_radius_and_dimension() {
        for dimension in [Dimension::Nether, Dimension::End] {
            let g = Generator::for_dimension(1, dimension);
            assert!(g.temples.nearest(&g, Kind::Shipwreck, IVec2::ZERO, 6000).is_none());
            assert!(g.temples.at(&g, IVec3::new(8, 40, 8)).is_none());
        }
        let g = Generator::new(1);
        assert!(g.temples.nearest(&g, Kind::Shipwreck, IVec2::ZERO, 1).is_none());
        let at = g.temples.nearest(&g, Kind::Shipwreck, IVec2::ZERO, 6000).unwrap();
        let distance = IVec2::new(at.x, at.z).as_dvec2().length();
        assert!(distance <= 6000.0);
        assert!(g.temples.nearest(&g, Kind::Shipwreck, IVec2::ZERO, distance.floor() as i32 - 1).is_none());
        assert_eq!(g.temples.nearest(&g, Kind::Shipwreck, IVec2::new(at.x, at.z), 0), Some(at));
    }

    #[test]
    fn structure_containers_register_once_and_survive_regeneration() {
        use super::super::chunk::{chunk_of, local_of};
        let g = Arc::new(Generator::new(1));
        let at = g.temples.nearest(&g, Kind::JungleTemple, IVec2::ZERO, 8000).unwrap();
        let built = g.temples.at(&g, at).unwrap();
        let mut world = super::super::World::new_headless(g.clone(), Default::default(), 1);
        for &(p, feature) in &built.features {
            let Feature::TempleChest(_, table) = feature else { continue };
            let chunk = chunk_of(p);
            let data = g.generate(chunk);
            let l = local_of(p);
            assert!(super::super::chest::is_chest(data.get(l.x as usize, l.y as usize, l.z as usize)));
            world.register_structure_features(chunk, &data);
            let chest = world.chest(p).expect("generated container registered");
            assert!(chest.slots.iter().any(Option::is_some));
            if table == LootTable::Dispenser {
                assert!(chest.slots[..9].iter().any(Option::is_some));
                assert!(chest.slots[9..].iter().all(Option::is_none));
            }
            world.chest_mut(p).unwrap().slots.fill(None);
            world.register_structure_features(chunk, &data);
            assert!(world.chest(p).unwrap().slots.iter().all(Option::is_none));
        }
    }

    /// The tables carry exactly the Java 26.3 pools: weights and counts in order,
    /// every present item named like Java's, and only items the game lacks empty.
    #[test]
    fn loot_tables_match_the_java_26_3_fixture() {
        let facts: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/world_defects.json")).unwrap();
        let loot = &facts["structure_loot"];
        let tables: [(&str, &[&[L]]); 11] = [
            ("desert_pyramid", &[DESERTPYRAMID_0, DESERTPYRAMID_1, DESERTPYRAMID_2]),
            ("jungle_temple", &[JUNGLETEMPLE_0, JUNGLETEMPLE_1]),
            ("igloo_chest", &[IGLOO_0, IGLOO_1]),
            ("pillager_outpost", &[OUTPOST_0, OUTPOST_1, OUTPOST_2, OUTPOST_3, OUTPOST_4, OUTPOST_5]),
            ("shipwreck_supply", &[SHIPSUPPLY_0, SHIPSUPPLY_1, SHIPSUPPLY_2]),
            ("shipwreck_treasure", &[SHIPTREASURE_0, SHIPTREASURE_1, SHIPTREASURE_2, SHIPTREASURE_3]),
            ("shipwreck_map", &[SHIPMAP_0, SHIPMAP_1, SHIPMAP_2, SHIPMAP_3]),
            ("underwater_ruin_small", &[RUINSMALL_0, RUINSMALL_1, RUINSMALL_2]),
            ("underwater_ruin_big", &[RUINBIG_0, RUINBIG_1, RUINBIG_2]),
            ("ruined_portal", &[RUINEDPORTAL_0, RUINEDPORTAL_1]),
            (
                "buried_treasure",
                &[
                    BURIEDTREASURE_0,
                    BURIEDTREASURE_1,
                    BURIEDTREASURE_2,
                    BURIEDTREASURE_3,
                    BURIEDTREASURE_4,
                    BURIEDTREASURE_5,
                    BURIEDTREASURE_6,
                ],
            ),
        ];
        // Java items the game does not have yet; their entries stay empty.
        let absent = [
            "coast_armor_trim_smithing_template",
            "dune_armor_trim_smithing_template",
            "sentry_armor_trim_smithing_template",
            "wild_armor_trim_smithing_template",
            "experience_bottle",
            "suspicious_stew",
        ];
        for (name, ours) in tables {
            let pools = loot[name].as_array().unwrap();
            assert_eq!(pools.len(), ours.len(), "{name} pools");
            for (i, (java, ours)) in pools.iter().zip(ours).enumerate() {
                let entries = java["entries"].as_array().unwrap();
                assert_eq!(entries.len(), ours.len(), "{name} pool {i}");
                for (e, o) in entries.iter().zip(ours.iter()) {
                    let id = e["name"].as_str().map(|n| n.trim_start_matches("minecraft:"));
                    let at = format!("{name} pool {i} {id:?}");
                    assert_eq!(o.weight as u64, e["weight"].as_u64().unwrap(), "{at} weight");
                    assert_eq!(
                        (o.lo as u64, o.hi as u64),
                        (e["count"][0].as_u64().unwrap(), e["count"][1].as_u64().unwrap()),
                        "{at} count"
                    );
                    let enchanted = e["modifiers"].as_array().unwrap().iter().any(|m| {
                        matches!(m.as_str(), Some("minecraft:enchant_randomly" | "minecraft:enchant_with_levels"))
                    });
                    assert_eq!(o.enchanted, enchanted, "{at} enchant");
                    match (id, o.item) {
                        (None, None) => {}
                        (Some(id), None) => assert!(absent.contains(&id), "{at} is empty but the item exists"),
                        (Some(id), Some(item)) => {
                            assert!(!absent.contains(&id), "{at} is listed absent but present");
                            let ours = item.name().replace(' ', "_");
                            let ok = ours == id
                                || ours == id.replace("golden_", "gold_")
                                || (id.starts_with("leather_")
                                    && item.as_armor().is_some_and(|(_, m)| m == ArmorMaterial::Leather))
                                || (id == "golden_helmet"
                                    && item.as_armor() == Some((ArmorPiece::Helmet, ArmorMaterial::Gold)))
                                || (id == "goat_horn" && ours.starts_with("goat_horn"))
                                || matches!(
                                    (id, ours.as_str()),
                                    (
                                        "bamboo"
                                            | "obsidian"
                                            | "gold_block"
                                            | "bell"
                                            | "light_weighted_pressure_plate"
                                            | "lodestone",
                                        _
                                    ) | ("potion", "potion_of_water_breathing")
                                        | (
                                            "sand"
                                                | "tnt"
                                                | "pumpkin"
                                                | "moss_block"
                                                | "dark_oak_log"
                                                | "tripwire_hook",
                                            _
                                        )
                                );
                            assert!(ok, "{at}: item is {}", item.name());
                        }
                        (None, Some(_)) => panic!("{at} should be empty"),
                    }
                }
            }
        }
        for (table, rolls) in [
            ("ruined_portal", vec![(4, 8), (1, 1)]),
            ("buried_treasure", vec![(1, 1), (5, 8), (1, 3), (0, 1), (2, 2), (0, 2), (1, 1)]),
        ] {
            for (pool, (lo, hi)) in loot[table].as_array().unwrap().iter().zip(rolls) {
                assert_eq!(pool["rolls"], serde_json::json!([lo, hi]));
            }
        }
        assert_eq!(loot["buried_treasure"][5]["modifier"]["id"], "minecraft:water_breathing");
        assert_eq!(BURIEDTREASURE_5[0].item.unwrap().as_potion().unwrap().info().id, "water_breathing");
        assert_eq!(facts["regular_goat_horns"].as_array().unwrap().len() as u32, REGULAR_GOAT_HORNS);
    }

    #[test]
    fn outpost_horns_are_regular_instruments_and_temple_books_use_thirty_levels() {
        let (mut horns, mut books) = (0, 0);
        for seed in 0..3000u64 {
            for stack in loot(seed, LootTable::Outpost).slots.iter().flatten() {
                if (Item::GOAT_HORN.0..Item::GOAT_HORN.0 + 8).contains(&stack.item.0) {
                    horns += 1;
                    assert!(stack.item.0 < Item::GOAT_HORN.0 + REGULAR_GOAT_HORNS as u16, "only regular horns");
                }
            }
            for stack in loot(seed, LootTable::JungleTemple).slots.iter().flatten() {
                if stack.item == Item::ENCHANTED_BOOK {
                    books += 1;
                    assert!(stack.enchants.iter().count() >= 1, "a 30-level book carries enchantments");
                }
            }
        }
        // Pool 4 rolls 0..=1 horns: about half of the chests have one.
        assert!((1300..1700).contains(&horns), "{horns}");
        assert!(books > 0);
    }

    /// The piece frame of `StructurePiece`: local x/z map to the box by orientation,
    /// and directions are mirrored/turned per `setOrientation`.
    #[test]
    fn scattered_pieces_use_javas_orientation_frame() {
        let at = IVec3::new(100, 64, 200);
        // (orientation, local (3, 7) -> world, box size)
        let cases = [
            (Facing::North, (103, 200 + 14 - 7), (12, 15)),
            (Facing::South, (103, 207), (12, 15)),
            (Facing::West, (100 + 14 - 7, 203), (15, 12)),
            (Facing::East, (107, 203), (15, 12)),
        ];
        for (orient, (wx, wz), (sx, sz)) in cases {
            let b = Builder::scattered(at, orient, 12, 15);
            assert_eq!(b.world(3, 5, 7), IVec3::new(wx, 69, wz), "{orient:?}");
            let corners = [b.world(0, 0, 0), b.world(11, 0, 14)];
            let (lo, hi) = (corners[0].min(corners[1]), corners[0].max(corners[1]));
            assert_eq!((lo.x, lo.z, hi.x - lo.x + 1, hi.z - lo.z + 1), (100, 200, sx, sz), "{orient:?} box");
        }
        // setOrientation: south mirrors N/S; west mirrors then turns clockwise; east turns.
        let turned = |o: Facing| Facing::ALL.map(|f| (f, piece_direction(o, f)));
        for f in Facing::ALL {
            assert_eq!(piece_direction(Facing::North, f), f);
        }
        assert_eq!(piece_direction(Facing::South, Facing::North), Facing::South);
        assert_eq!(piece_direction(Facing::South, Facing::East), Facing::East);
        assert_eq!(piece_direction(Facing::West, Facing::North), Facing::West);
        assert_eq!(piece_direction(Facing::West, Facing::South), Facing::East);
        assert_eq!(piece_direction(Facing::East, Facing::North), Facing::East);
        assert_eq!(piece_direction(Facing::East, Facing::West), Facing::North);
        for o in Facing::ALL {
            let mut seen: Vec<_> = turned(o).iter().map(|&(_, t)| t).collect();
            seen.sort_by_key(|f| *f as u8);
            seen.dedup();
            assert_eq!(seen.len(), 4, "{o:?} permutes the four directions");
        }
    }

    /// `JungleTemplePiece.postProcess`: the whole puzzle and trap set, in every orientation.
    #[test]
    fn jungle_temple_follows_the_java_piece() {
        use super::super::{gadgets, redstone_blocks as r};
        let g = Generator::new(1);
        let centre = IVec2::new(-40, -56);
        for rot in 0..4 {
            let built = jungle_temple(&g, centre, 70, rot, 9, &mut Rng(3));
            let at: FxHashMap<IVec3, Block> = built.blocks.iter().copied().collect();
            let count = |f: &dyn Fn(Block) -> bool| at.values().filter(|&&b| f(b)).count();
            // Two chests and two dispensers, three levers, three sticky pistons, one repeater.
            let chests = count(&|b| (53..57).contains(&b.0));
            assert_eq!(chests, 2, "rot {rot}");
            let is = |b: Block, c: &dyn Fn(r::Component) -> bool| r::component(b).is_some_and(c);
            assert_eq!(count(&|b| is(b, &|c| matches!(c, r::Component::Dispenser { .. }))), 2);
            assert_eq!(count(&|b| is(b, &|c| matches!(c, r::Component::Lever { .. }))), 3);
            assert_eq!(count(&|b| is(b, &|c| matches!(c, r::Component::Piston { sticky: true, .. }))), 3);
            assert_eq!(count(&|b| is(b, &|c| matches!(c, r::Component::Repeater { .. }))), 1);
            assert_eq!(count(&|b| gadgets::hook_state(b).is_some()), 4);
            assert_eq!(count(&|b| gadgets::is_tripwire(b)), 5);
            assert_eq!(count(&|b| ob::vine_wall(b).is_some()), 3);
            assert_eq!(count(&|b| b == Block::STONE_BRICKS), 3);
            // The 12x5x15 block of rubble is mostly mossy cobblestone (60% per block).
            let cobble = count(&|b| b == Block::COBBLESTONE);
            let moss = count(&|b| b == Block::MOSSY_COBBLESTONE);
            assert!(moss > cobble && moss + cobble > 600, "moss {moss} cobble {cobble}");
            // The piece spans y -4..=9 above its floor, and 12x15 (or 15x12) blocks.
            let (lo, hi) = (built.bounds.min, built.bounds.max);
            assert_eq!(hi.y - lo.y + 1, 14, "rot {rot}");
            assert_eq!(((hi.x - lo.x + 1) * (hi.z - lo.z + 1)), 12 * 15);
            // Each chest faces an open cell, never into rock.
            for (&p, &b) in &at {
                if (53..57).contains(&b.0) {
                    let f = Facing::ALL[(b.0 - 53) as usize];
                    assert!(!at.get(&(p + f.offset())).is_some_and(|b| b.is_opaque()), "chest at {p} faces rock");
                }
            }
            // Both dispensers shoot along open cells.
            for (&p, &b) in &at {
                if let Some(r::Component::Dispenser { facing, .. }) = r::component(b) {
                    let front = p + r::direction(facing);
                    assert!(!at.get(&front).is_some_and(|b| b.is_opaque()), "dispenser at {p} faces rock");
                }
            }
        }
    }

    #[test]
    fn generated_jungle_tripwire_fires_its_loaded_dispenser() {
        use super::super::chunk::chunk_of;
        let g = Arc::new(Generator::new(1));
        let at = g.temples.nearest(&g, Kind::JungleTemple, IVec2::ZERO, 8000).unwrap();
        let built = g.temples.at(&g, at).unwrap();
        let mut world = super::super::World::new_headless(g.clone(), Default::default(), 1);
        let (lo, hi) = (chunk_of(built.bounds.min), chunk_of(built.bounds.max));
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let cpos = IVec3::new(x, y, z);
                    world.insert_chunk(cpos, Arc::new(g.generate(cpos)), false);
                }
            }
        }
        let wire = built.blocks.iter().find(|(_, b)| super::super::gadgets::is_tripwire(*b)).unwrap().0;
        world.redstone.contacts.entry(wire).or_default().all = 1;
        world.refresh_tripwires();
        for _ in 0..8 {
            world.tick_redstone();
        }
        let mut entities = crate::entity::Entities::new(7);
        world.tick_automation_entities(&mut entities);
        assert_eq!(entities.arrows.len(), 1, "entering generated tripwire fires one arrow");
    }

    #[test]
    fn all_residents_fit_their_rotated_rooms() {
        use crate::{
            entity::MobKind,
            physics::{self, test_util::Grid},
        };
        let g = Generator::new(1);
        for rot in 0..4 {
            let buildings = [
                swamp_hut(&g, IVec2::ZERO, 70, rot),
                igloo(&g, IVec2::ZERO, 70, rot, 1, &mut Rng(1)),
                outpost(&g, IVec2::ZERO, 70, rot, 1),
                monument(&g, IVec2::ZERO, rot, &mut Rng(1)),
            ];
            for b in buildings {
                let mut grid = Grid::flat(-64);
                for &(p, block) in &b.blocks {
                    grid.set(p, block);
                }
                for &(kind, p) in &b.residents {
                    assert!(
                        !physics::overlaps_solid(&grid, p.as_dvec3() + glam::DVec3::new(0.5, 0.0, 0.5), kind.shape()),
                        "{:?} {kind:?} rot{rot} {p}",
                        b.kind
                    );
                }
                if b.kind == Kind::Monument {
                    assert_eq!(b.residents.iter().filter(|(k, _)| *k == MobKind::ElderGuardian).count(), 3);
                }
            }
        }
    }

    #[test]
    fn igloo_basement_ladder_is_open_all_the_way_to_the_floor() {
        let g = Generator::new(1);
        let centre = IVec2::ZERO;
        let built = (0..16)
            .find_map(|seed| {
                let mut rng = Rng(seed);
                let built = igloo(&g, centre, 70, 0, seed, &mut rng);
                built.features.iter().any(|(_, f)| matches!(f, Feature::TempleChest(..))).then_some(built)
            })
            .unwrap();
        for y in 59..=69 {
            let p = IVec3::new(0, y, 0);
            assert_eq!(built.blocks.iter().find(|(q, _)| *q == p).unwrap().1.base(), Block::LADDER);
        }
    }

    #[test]
    fn igloo_basement_depth_follows_java_piece_stacking() {
        // `IglooPieces.addPieces`: half of igloos stack `nextInt(8) + 4` shaft
        // pieces of three blocks, so the laboratory floor is 12..=33 blocks
        // below the igloo floor (local y 0, world 71 here), all eight depths
        // occurring.
        let g = Generator::new(1);
        let mut depths = std::collections::BTreeSet::new();
        let mut basements = 0;
        for seed in 0..400 {
            let built = igloo(&g, IVec2::ZERO, 70, 0, seed, &mut Rng(seed));
            let Some(&(chest, _)) = built.features.iter().find(|(_, f)| matches!(f, Feature::TempleChest(..))) else {
                continue;
            };
            basements += 1;
            let depth = (71 - chest.y) / 3;
            assert_eq!(71 - chest.y, depth * 3, "floor is a whole number of pieces down");
            depths.insert(depth);
            // The ladder runs unbroken from just under the trapdoor to the
            // laboratory ceiling, and the brewing stand shares the chest's floor.
            for y in (chest.y + 4)..=69 {
                let p = IVec3::new(0, y, 0);
                assert_eq!(built.blocks.iter().find(|(q, _)| *q == p).unwrap().1.base(), Block::LADDER, "{seed} {y}");
            }
            assert!(built.features.iter().any(|&(p, f)| p.y == chest.y && matches!(f, Feature::IglooBrewing)));
        }
        assert!((150..250).contains(&basements), "{basements} basements of 400");
        assert_eq!(depths.into_iter().collect::<Vec<_>>(), (4..=11).collect::<Vec<_>>());
    }

    #[test]
    fn igloo_utilities_register_and_keep_their_inventory() {
        use super::super::chunk::chunk_of;
        let g = Arc::new(Generator::new(1));
        let region = IVec2::ZERO;
        let centre = g.temples.start(Kind::Igloo, region) * 16 + IVec2::splat(8);
        let ground = g.column(centre.x, centre.y).height;
        let built = (0..16)
            .find_map(|seed| {
                let mut rng = Rng(seed);
                let built = igloo(&g, centre, ground, 1, seed, &mut rng);
                built.features.iter().any(|(_, f)| matches!(f, Feature::TempleChest(..))).then_some(built)
            })
            .unwrap();
        let built = Arc::new(built);
        g.temples.cache.lock().unwrap().insert((Kind::Igloo, region), Some(built.clone()));
        let mut world = super::super::World::new_headless(g.clone(), Default::default(), 1);
        let mut utilities = 0;
        for &(p, feature) in &built.features {
            let block = match feature {
                Feature::UtilityBlock(block) => block,
                Feature::IglooBrewing => Block::BREWING_STAND,
                _ => continue,
            };
            utilities += 1;
            let data = g.generate(chunk_of(p));
            world.register_structure_features(chunk_of(p), &data);
            if block == Block::FURNACE {
                let fuel = Some(Stack::new(Item::COAL, 3));
                world.furnace_mut(p).expect("usable generated furnace").fuel = fuel;
                world.register_structure_features(chunk_of(p), &data);
                assert_eq!(world.furnace(p).unwrap().fuel, fuel);
            } else {
                assert_eq!(
                    world.brewing_stand(p).unwrap().bottles[0].unwrap().item,
                    Item::splash_potion(crate::potion::Potion::from_id("weakness").unwrap())
                );
                let fuel = Some(Stack::new(Item::BLAZE_POWDER, 2));
                world.brewing_stand_mut(p).expect("usable generated brewing stand").fuel = fuel;
                world.register_structure_features(chunk_of(p), &data);
                assert_eq!(world.brewing_stand(p).unwrap().fuel, fuel);
            }
        }
        assert_eq!(utilities, 2);
    }

    #[test]
    fn every_kind_names_itself_and_places_in_its_biomes() {
        for k in Kind::ALL {
            assert_eq!(Kind::from_name(k.name()), Some(k));
        }
        assert_eq!(Kind::from_name("jungle_temple"), Some(Kind::JungleTemple));
        assert!(Kind::Monument.allowed(Biome::DeepOcean) && !Kind::Monument.allowed(Biome::Ocean));
        assert!(Kind::DesertPyramid.allowed(Biome::Desert));
    }

    #[test]
    fn starts_keep_their_separation() {
        let t = Temples::new(5);
        for kind in Kind::ALL {
            let (spacing, separation, _) = kind.placement();
            for r in -3..3 {
                let s = t.start(kind, IVec2::new(r, -r));
                let off = s - IVec2::new(r, -r) * spacing;
                assert!(
                    off.cmpge(IVec2::ZERO).all() && off.cmplt(IVec2::splat(spacing - separation)).all(),
                    "{kind:?}"
                );
            }
        }
    }

    #[test]
    fn every_structure_paints_its_blocks_across_chunk_boundaries() {
        // This legacy sparse-block fixture predates template painting; the
        // generation 3 outpost has dedicated chunk/marker/order regressions.
        let g = Generator::with_generation(1, Dimension::Overworld, super::super::terrain::Generation::V2);
        let mut found = 0;
        // Woodland mansions (generation 4) and abandoned camps (generation 5)
        // are templates with their own tests.
        for kind in Kind::ALL.into_iter().filter(|&k| !matches!(k, Kind::Mansion | Kind::AbandonedCamp)) {
            let at =
                g.temples.nearest(&g, kind, IVec2::ZERO, 8000).expect("seed 1 has every structure within 8000 blocks");
            found += 1;
            let built = g.temples.at(&g, at).or_else(|| {
                let q = IVec2::new(at.x, at.z);
                g.temples.around(&g, q, q).into_iter().find(|b| b.kind == kind)
            });
            let built = built.expect("the located structure is found again");
            assert!(!built.blocks.is_empty());
            let mut chunks = FxHashMap::default();
            for &(p, block) in &built.blocks {
                let cpos = super::super::chunk::chunk_of(p);
                let painted = chunks.entry(cpos).or_insert_with(|| {
                    let mut blocks = [Block::STONE; CHUNK_VOLUME];
                    g.temples.paint(&g, &mut blocks, cpos * CHUNK_SIZE_I);
                    blocks
                });
                let l = super::super::chunk::local_of(p);
                assert_eq!(painted[index(l.x as usize, l.y as usize, l.z as usize)], block, "{kind:?} at {p}");
            }
            // Eviction and regeneration cannot change seams or loot seeds.
            g.temples.cache.lock().unwrap().clear();
            let rebuilt = g.temples.at(&g, at).unwrap();
            assert_eq!(built.blocks, rebuilt.blocks);

            for (p, f) in &built.features {
                if let Feature::TempleChest(seed, table) = f {
                    let chest = loot(*seed, *table);
                    assert!(chest.slots.iter().any(Option::is_some), "{kind:?} chest at {p} is filled");
                }
            }
        }
        assert_eq!(found, Kind::ALL.len() - 2);
        // Loot is deterministic.
        assert_eq!(loot(9, LootTable::DesertPyramid).slots, loot(9, LootTable::DesertPyramid).slots);
    }
}

#[cfg(test)]
mod lever_puzzle_tests {
    //! v1.0 second gap round R8c (GEN-05d): `JungleTemplePiece`'s lever
    //! and piston puzzle, solved in a running world in every orientation.
    use super::super::{World, chunk::ChunkData, redstone_blocks as r, vibration::EventSource};
    use super::*;
    use std::sync::Arc;

    /// Whether air (anything without collision) joins the corridor in front
    /// of the levers to the hidden chest, within the temple's box.
    fn reachable(w: &World, bounds: Bounds, from: IVec3, chest: IVec3) -> bool {
        path(w, bounds, from, chest).is_some()
    }

    /// The air path from `from` to a cell beside `chest`, if any.
    fn path(w: &World, bounds: Bounds, from: IVec3, chest: IVec3) -> Option<Vec<(IVec3, Block)>> {
        let mut parent: FxHashMap<IVec3, IVec3> = FxHashMap::default();
        let mut queue = std::collections::VecDeque::from([from]);
        parent.insert(from, from);
        while let Some(p) = queue.pop_front() {
            if w.get_block(p).is_none_or(|b| b.is_solid()) {
                continue;
            }
            if (p - chest).abs().element_sum() == 1 {
                let mut out = vec![(p, w.get_block(p).unwrap_or(Block::AIR))];
                let mut at = p;
                while at != from {
                    at = parent[&at];
                    out.push((at, w.get_block(at).unwrap_or(Block::AIR)));
                }
                return Some(out);
            }
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                let q = p + d;
                if bounds.contains(q) && !parent.contains_key(&q) {
                    parent.insert(q, p);
                    queue.push_back(q);
                }
            }
        }
        None
    }

    #[test]
    fn the_jungle_temple_lever_puzzle_opens_the_hidden_chest() {
        let g = Arc::new(Generator::new(1));
        for rot in 0..4 {
            let built = jungle_temple(&g, IVec2::new(-40, -56), 70, rot, 9, &mut Rng(3));
            let fresh = || {
                let mut w = World::new_headless(g.clone(), Default::default(), 2);
                let size = IVec3::splat(super::super::chunk::CHUNK_SIZE_I);
                let (lo, hi) = (
                    (built.bounds.min - IVec3::splat(2)).div_euclid(size),
                    (built.bounds.max + IVec3::splat(2)).div_euclid(size),
                );
                for cy in lo.y..=hi.y {
                    for cz in lo.z..=hi.z {
                        for cx in lo.x..=hi.x {
                            w.insert_chunk(IVec3::new(cx, cy, cz), Arc::new(ChunkData::Uniform(Block::AIR)), false);
                        }
                    }
                }
                for &(p, b) in &built.blocks {
                    assert!(w.set_block(p, b), "{p}");
                }
                w
            };
            let mut levers: Vec<(IVec3, u8)> = built
                .blocks
                .iter()
                .filter_map(|&(p, b)| match r::component(b) {
                    Some(r::Component::Lever { mount, .. }) => Some((p, mount)),
                    _ => None,
                })
                .collect();
            assert_eq!(levers.len(), 3);
            // Facing the wall the levers hang on: left, middle, right.
            let wall = r::support(levers[0].1);
            let right = IVec3::new(-wall.z, 0, wall.x);
            levers.sort_by_key(|(p, _)| p.dot(right));
            let corridor = levers[1].0 - wall;
            let chest = built
                .blocks
                .iter()
                .filter(|(_, b)| (53..57).contains(&b.0))
                .map(|&(p, _)| p)
                .min_by_key(|p| (*p - levers[1].0).length_squared())
                .unwrap();
            let bounds = Bounds { min: built.bounds.min - IVec3::ONE, max: built.bounds.max + IVec3::ONE };
            let run = |sequence: &[usize]| {
                let mut w = fresh();
                for &i in sequence {
                    assert!(w.use_redstone_by(levers[i].0, EventSource::NONE));
                    for _ in 0..12 {
                        w.tick_redstone();
                    }
                }
                reachable(&w, bounds, corridor, chest)
            };
            let start = fresh();
            let open = path(&start, bounds, corridor, chest);
            assert!(
                open.is_none(),
                "rot {rot}: the hidden chest starts closed off; chest {chest}, corridor {corridor}, path {:?}",
                open.map(|p| p.into_iter().map(|(q, b)| (q - chest, b.name())).collect::<Vec<_>>())
            );
            let mut opening = Vec::new();
            let mut sequences: Vec<Vec<usize>> = vec![vec![]];
            for _ in 0..4 {
                sequences = sequences.iter().flat_map(|s| (0..3).map(move |i| [s.clone(), vec![i]].concat())).collect();
                opening.extend(sequences.iter().filter(|s| run(s)).cloned());
                if !opening.is_empty() {
                    break;
                }
            }
            eprintln!("rot {rot}: opening sequences (0 left, 2 right): {opening:?}");
            // Nothing shorter than four pulls opens it; every shortest
            // solution pulls each outer lever twice (the middle one is a
            // decoy), as in Java's (right, left, left, right, mirrored with
            // the piece).
            assert!(!opening.is_empty(), "rot {rot}: some lever sequence opens it");
            for s in &opening {
                assert_eq!(s.len(), 4, "rot {rot}: {s:?}");
                assert_eq!((s.iter().filter(|&&i| i == 0).count(), s.iter().filter(|&&i| i == 2).count()), (2, 2));
            }
            let java = if rot < 2 { [0, 2, 2, 0] } else { [2, 0, 0, 2] };
            assert!(opening.iter().any(|s| s[..] == java), "rot {rot}: {opening:?}");
        }
    }
}

#[cfg(test)]
mod swamp_hut_box_tests {
    use super::*;

    /// R10 (MOB-01c): a legacy monument's spawn box is
    /// `MonumentBuilding`'s 58 × 23 × 58 from y 39 to 61 over its footprint.
    #[test]
    fn legacy_monument_spawns_use_the_building_box() {
        use super::super::terrain::Generation;
        let g = Generator::with_generation(3, Dimension::Overworld, Generation::V4);
        for rot in 0..4 {
            let mut rng = Rng(9 + u64::from(rot));
            let b = monument(&g, IVec2::new(200, 300), rot, &mut rng);
            assert_eq!((b.spawns.min.y, b.spawns.max.y), (39, 61));
            assert_eq!(b.spawns.max - b.spawns.min + IVec3::ONE, IVec3::new(58, 23, 58));
            assert_eq!((b.spawns.min.x, b.spawns.min.z), (200 - 29, 300 - 29));
            for (_, at) in &b.residents {
                assert!(b.spawns.contains(*at), "elder guardian at {at}");
            }
        }
    }

    /// v1.0 Track 6: `swamp_hut.json`'s witch and cat overrides hold inside
    /// `SwampHutPiece`'s 7 × 7 × 9 box (`bounding_box: piece`), which
    /// stops at the top of the roof and starts a block under the floor.
    #[test]
    fn swamp_hut_spawns_use_the_java_piece_box() {
        let g = Generator::new(7);
        for rot in 0..4 {
            let b = swamp_hut(&g, IVec2::new(100, -40), 62, rot);
            let size = b.spawns.max - b.spawns.min + IVec3::ONE;
            assert_eq!(size.y, 7, "rotation {rot}");
            assert!(matches!((size.x, size.z), (7, 9) | (9, 7)), "rotation {rot}: {size}");
            for (kind, at) in &b.residents {
                assert!(b.spawns.contains(*at), "{kind:?} at {at} outside {:?}", b.spawns);
            }
            let top = b.spawns.max.y;
            assert!(b.blocks.iter().filter(|(_, block)| *block != Block::AIR).any(|(p, _)| p.y == top));
            assert!(
                !b.spawns.contains(IVec3::new(b.spawns.min.x, top + 1, b.spawns.min.z)),
                "the roof's top is outside"
            );
        }
    }
}
