//! Bastion remnants: four hand-authored layouts and Java chest pools.
//! Legacy layouts, generation 3 templates and generation 6's full Java
//! pool catalogue ([`catalogue`]) share Java Nether-complex placement.

pub mod catalogue;
mod templates;
pub use templates::Resident;
/// The jigsaw settings Java's `bastion_remnant` structure gives the assembler.
#[cfg(test)]
pub(crate) use templates::SETTINGS as JIGSAW;

#[cfg(test)]
use crate::item::Item;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChestKind {
    Treasure,
    Bridge,
    HoglinStable,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Treasure chests can hold an enchanted golden apple, hoglin stable and
    /// other chests a golden apple.
    #[test]
    fn bastion_chests_award_golden_apples() {
        let found =
            |kind, item| (0..4000u64).any(|seed| loot(seed, kind).slots.iter().flatten().any(|s| s.item == item));
        assert!(found(ChestKind::Treasure, Item::ENCHANTED_GOLDEN_APPLE));
        assert!(found(ChestKind::HoglinStable, Item::GOLDEN_APPLE));
        assert!(found(ChestKind::Other, Item::GOLDEN_APPLE));
    }
}

use super::{
    block::{Block, Facing},
    chunk::{CHUNK_SIZE, CHUNK_SIZE_I, CHUNK_VOLUME},
    fortress::Feature,
    nether_complexes::{self, Complex, REGION, START_MAX},
    noise::hash3,
    structure::{Bounds, Oriented, Paint, Rng},
};
use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex};

/// Hand-authored reductions of Java's four start pools, rather than a jigsaw port.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Housing,
    Stables,
    Treasure,
    Bridge,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceKind {
    Housing,
    Stable,
    Court,
    Tower,
    Treasure,
    Bridge,
    Face,
}
#[derive(Clone, Debug)]
pub struct Piece {
    pub kind: PieceKind,
    pub bounds: Bounds,
    pub facing: Facing,
    size: IVec3,
    seed: u64,
    chests: Vec<(IVec3, ChestKind)>,
}
impl Oriented for Piece {
    fn bounds(&self) -> &Bounds {
        &self.bounds
    }
    fn facing(&self) -> Facing {
        self.facing
    }
}
#[derive(Debug)]
pub struct Bastion {
    pub kind: Kind,
    pub bounds: Bounds,
    pub pieces: Vec<Piece>,
    placed: Vec<super::jigsaw::Placed>,
    /// Present only for generation 3, including an empty selected mob pool.
    pub template_residents: Option<Vec<Resident>>,
    /// Generation 6: `placed` comes from [`catalogue::library`].
    catalogue: bool,
}
impl Bastion {
    pub fn generate(seed: u64, start: IVec2, kind: Kind, facing: Facing) -> Self {
        // All pieces share the same local frame. Abutting floor edges and
        // doorways rotate together, including north/west mirrored frames.
        let frame = Piece {
            kind: PieceKind::Court,
            bounds: Bounds::oriented(IVec3::new(start.x, 33, start.y), IVec3::ZERO, IVec3::new(53, 38, 65), facing),
            facing,
            size: IVec3::ZERO,
            seed,
            chests: Vec::new(),
        };
        let mut pieces = Vec::new();
        let mut add = |k, offset: IVec3, size: IVec3, chests: &[(IVec3, ChestKind)]| {
            let a = frame.world(offset.x, offset.y, offset.z);
            let b = frame.world(offset.x + size.x - 1, offset.y + size.y - 1, offset.z + size.z - 1);
            pieces.push(Piece {
                kind: k,
                bounds: Bounds { min: a.min(b), max: a.max(b) },
                facing,
                size,
                seed: hash3(offset.x, offset.y, offset.z, seed),
                chests: chests.to_vec(),
            });
        };
        let v = IVec3::new;
        match kind {
            Kind::Housing => {
                add(PieceKind::Court, v(15, 0, 15), v(19, 5, 19), &[]);
                for x in [0, 34] {
                    for z in [0, 34] {
                        add(PieceKind::Housing, v(x, 0, z), v(15, 27, 15), &[(v(4, 9, 4), ChestKind::Other)]);
                    }
                }
                for z in [8, 34] {
                    add(PieceKind::Bridge, v(15, 0, z), v(19, 8, 7), &[]);
                }
                for x in [8, 34] {
                    add(PieceKind::Bridge, v(x, 0, 15), v(7, 8, 19), &[]);
                }
            }
            Kind::Stables => {
                add(
                    PieceKind::Stable,
                    v(0, 0, 0),
                    v(21, 22, 37),
                    &[(v(4, 9, 4), ChestKind::HoglinStable), (v(16, 17, 30), ChestKind::HoglinStable)],
                );
                add(PieceKind::Housing, v(32, 0, 0), v(21, 27, 37), &[(v(4, 9, 4), ChestKind::Other)]);
                add(PieceKind::Bridge, v(21, 0, 14), v(11, 8, 9), &[]);
            }
            Kind::Treasure => {
                add(
                    PieceKind::Treasure,
                    v(0, 0, 0),
                    v(33, 38, 33),
                    &[(v(15, 5, 15), ChestKind::Treasure), (v(17, 5, 15), ChestKind::Treasure)],
                );
                add(PieceKind::Bridge, v(13, 16, 33), v(7, 8, 15), &[]);
                for x in [0, 18] {
                    add(PieceKind::Tower, v(x, 8, 48), v(15, 27, 17), &[(v(4, 9, 4), ChestKind::Other)]);
                }
                add(PieceKind::Bridge, v(15, 16, 48), v(3, 8, 17), &[]);
            }
            Kind::Bridge => {
                add(PieceKind::Face, v(0, 0, 0), v(33, 31, 21), &[(v(16, 9, 8), ChestKind::Bridge)]);
                add(PieceKind::Bridge, v(12, 0, 21), v(9, 8, 32), &[]);
                add(PieceKind::Tower, v(9, 0, 53), v(15, 27, 12), &[(v(4, 9, 4), ChestKind::Other)]);
            }
        }
        let bounds = pieces
            .iter()
            .map(|p| p.bounds)
            .reduce(|a, b| Bounds { min: a.min.min(b.min), max: a.max.max(b.max) })
            .unwrap();
        Self { kind, bounds, pieces, placed: Vec::new(), template_residents: None, catalogue: false }
    }
}

pub struct Bastions {
    seed: u64,
    /// The world's generation: generation 3 builds bastions from templates.
    pub generation: super::terrain::Generation,
    /// Whether the world has bastions.
    pub(super) allowed: bool,
    /// The one biome round them ([`super::fortress::Fortresses::everywhere`]).
    pub(super) everywhere: Option<super::nether_biome::NetherBiome>,
    cache: Mutex<FxHashMap<IVec2, Arc<Bastion>>>,
    /// Java only starts bastions in biomes tagged `has_structure/bastion_remnant`.
    pub(super) biomes: super::nether_biome::NetherBiomeSource,
}
impl Bastions {
    pub fn new(seed: u64) -> Self {
        Self::with_generation(seed, super::terrain::Generation::LATEST)
    }

    pub fn with_generation(seed: u64, generation: super::terrain::Generation) -> Self {
        Self {
            seed,
            generation,
            allowed: true,
            everywhere: None,
            cache: Mutex::new(FxHashMap::default()),
            biomes: super::nether_biome::NetherBiomeSource::new(seed),
        }
    }
    /// Basalt deltas reject the bastion. A custom source can change
    /// within the start chunk, so test the actual jigsaw stub. Preserve
    /// the old centre-of-chunk test in existing generators.
    pub(super) fn biome_allows(&self, start: IVec2) -> bool {
        if let Some(source) = self.biomes.source
            && self.generation >= super::terrain::Generation::V3
        {
            if let Some(b) = source.terrain().fixed() {
                return b.nether().expect("validated Nether biome").has_bastions();
            }
            let lib = if self.generation >= super::terrain::Generation::V6 {
                catalogue::library()
            } else {
                super::jigsaw::bastions()
            };
            let region = start.div_euclid(IVec2::splat(REGION));
            let seed = hash3(region.x, 0, region.y, self.seed ^ 0xBA5710);
            let b = super::jigsaw::start_box(lib, templates::SETTINGS.start_pool, start, seed).expect("bastion start");
            let c = (b.min + b.max) / 2;
            return self.biomes.biome(c.x, c.z).has_bastions();
        }
        self.everywhere.unwrap_or_else(|| self.biomes.biome(start.x + 6, start.y + 6)).has_bastions()
    }
    /// The chunk the bastion of `region` starts in, if it has one.
    pub(super) fn start_in(&self, region: IVec2) -> Option<IVec2> {
        let (corner, kind) = nether_complexes::placement(self.seed, region);
        let bastion = self.allowed && kind == Complex::Bastion && self.biome_allows(corner);
        bastion.then(|| corner.div_euclid(IVec2::splat(16)))
    }
    pub fn get(&self, region: IVec2) -> Option<Arc<Bastion>> {
        if !self.allowed {
            return None;
        }
        let (start, selected) = nether_complexes::placement(self.seed, region);
        if selected != Complex::Bastion || !self.biome_allows(start) {
            return None;
        }
        if let Some(b) = self.cache.lock().unwrap().get(&region) {
            return Some(b.clone());
        }
        let seed = hash3(region.x, 0, region.y, self.seed ^ 0xBA5710);
        let mut rng = Rng(seed);
        let kind = [Kind::Housing, Kind::Stables, Kind::Treasure, Kind::Bridge][rng.below(4) as usize];
        let b = Arc::new(if self.generation >= super::terrain::Generation::V6 {
            templates::generate_catalogue(seed, start)
        } else if self.generation >= super::terrain::Generation::V3 {
            templates::generate(seed, start)
        } else {
            Bastion::generate(seed, start, kind, Facing::ALL[rng.below(4) as usize])
        });
        let mut cache = self.cache.lock().unwrap();
        if cache.len() >= 256 {
            cache.clear();
        }
        Some(cache.entry(region).or_insert(b).clone())
    }
    pub(super) fn near(&self, min: IVec2, max: IVec2) -> Vec<Arc<Bastion>> {
        if !self.allowed {
            return Vec::new();
        }
        let reach = if self.generation >= super::terrain::Generation::V3 { 100 } else { 65 };
        let lo = (min - START_MAX - reach).div_euclid(IVec2::splat(REGION));
        let hi = (max + reach).div_euclid(IVec2::splat(REGION));
        let mut out = Vec::new();
        for z in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let region = IVec2::new(x, z);
                let (p, k) = nether_complexes::placement(self.seed, region);
                if k != Complex::Bastion
                    || (p - reach).cmpgt(max).any()
                    || (p + reach).cmplt(min).any()
                    || !self.biome_allows(p)
                {
                    continue;
                }
                if let Some(b) = self.get(region)
                    && b.bounds.min.x <= max.x
                    && b.bounds.max.x >= min.x
                    && b.bounds.min.z <= max.y
                    && b.bounds.max.z >= min.y
                {
                    out.push(b);
                }
            }
        }
        out
    }
    /// Bastions whose bounds come within `r` blocks of column `p`, for
    /// placing their resident mobs.
    pub fn around(&self, p: IVec2, r: i32) -> Vec<Arc<Bastion>> {
        self.near(p - r, p + r)
    }
    pub fn nearest(&self, p: IVec2) -> Option<IVec3> {
        let r = p.div_euclid(IVec2::splat(REGION));
        (-2..=2)
            .flat_map(|z| (-2..=2).map(move |x| r + IVec2::new(x, z)))
            .filter_map(|r| self.get(r))
            .map(|b| {
                IVec3::new((b.bounds.min.x + b.bounds.max.x) / 2, b.bounds.min.y, (b.bounds.min.z + b.bounds.max.z) / 2)
            })
            .min_by_key(|at| (IVec2::new(at.x, at.z) - p).as_i64vec2().length_squared())
    }
    /// Whether bastions can reach heights `lo..=hi`: y 33 to 70 for the
    /// older generations; generation 6's catalogue pieces climb higher and
    /// its bridge legs hang lower, so every height is checked against the
    /// bastions' own boxes.
    fn reaches_height(&self, lo: i32, hi: i32) -> bool {
        self.generation >= super::terrain::Generation::V6 || (hi >= 33 && lo <= 70)
    }

    /// Paints the bastions in the box from `base` to `top` (inclusive),
    /// held X fastest, then Z, then Y.
    pub(super) fn paint_region(&self, blocks: &mut [Block], base: IVec3, top: IVec3) {
        if !self.reaches_height(base.y, top.y) {
            return;
        }
        let chunk = Bounds { min: base, max: top };
        for b in self.near(IVec2::new(base.x, base.z), IVec2::new(top.x, top.z)) {
            if b.bounds.max.y < base.y || b.bounds.min.y > top.y {
                continue;
            }
            if !b.placed.is_empty() {
                templates::paint(&b, blocks, base, top);
                continue;
            }
            for piece in &b.pieces {
                if piece.bounds.intersects(&chunk) {
                    Paint { blocks, base, top, piece, open: &|_, _, _, _| false, pillar: Block::BLACKSTONE, floor: 1 }
                        .bastion_piece();
                }
            }
        }
    }
    pub fn paint(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        self.paint_region(blocks, base, base + IVec3::splat(CHUNK_SIZE_I - 1));
    }
    pub fn column_at(&self, base: IVec3, mut terrain: [Block; CHUNK_SIZE]) -> [Block; CHUNK_SIZE] {
        self.paint_region(&mut terrain, base, base + IVec3::Y * (CHUNK_SIZE_I - 1));
        terrain
    }
    pub fn features(&self, cpos: IVec3) -> Vec<(IVec3, Feature)> {
        let base = cpos * CHUNK_SIZE_I;
        let chunk = Bounds { min: base, max: base + IVec3::splat(CHUNK_SIZE_I - 1) };
        let mut out = Vec::new();
        if !self.reaches_height(chunk.min.y, chunk.max.y) {
            return out;
        }
        for b in self.near(IVec2::new(base.x, base.z), IVec2::new(chunk.max.x, chunk.max.z)) {
            if !b.placed.is_empty() {
                out.extend(templates::features(&b).filter(|(p, _)| chunk.contains(*p)));
                continue;
            }
            for piece in &b.pieces {
                for &(local, kind) in &piece.chests {
                    let p = piece.world(local.x, local.y, local.z);
                    if chunk.contains(p) {
                        out.push((p, Feature::BastionChest(hash3(local.x, local.y, local.z, piece.seed), kind)));
                    }
                }
            }
        }
        out
    }
}

const BLACK: Block = Block::BLACKSTONE;
const BRICKS: Block = Block::POLISHED_BLACKSTONE_BRICKS;
const AIR: Block = Block::AIR;
impl Paint<'_, Piece> {
    fn bastion_piece(&mut self) {
        let IVec3 { x: w, y: h, z: d } = self.piece.size;
        self.fill(0, 0, 0, w - 1, h - 1, d - 1, AIR);
        self.fill(0, 0, 0, w - 1, 2, d - 1, BLACK);
        match self.piece.kind {
            PieceKind::Court => {
                self.fill(7, 3, 7, 11, 3, 11, Block::SOUL_SAND);
                self.fill(7, 4, 7, 11, 4, 11, Block::nether_wart(3));
            }
            PieceKind::Bridge => {
                self.fill(0, 2, 0, w - 1, 2, d - 1, BRICKS);
                self.fill(0, 4, 0, 0, 5, d - 1, BLACK);
                self.fill(w - 1, 4, 0, w - 1, 5, d - 1, BLACK);
                // Lateral bridges keep two open ends instead of sealed rails.
                if w > d {
                    self.fill(0, 4, 1, 0, 5, d - 2, AIR);
                    self.fill(w - 1, 4, 1, w - 1, 5, d - 2, AIR);
                    self.fill(0, 4, 0, w - 1, 5, 0, BLACK);
                    self.fill(0, 4, d - 1, w - 1, 5, d - 1, BLACK);
                }
            }
            _ => {
                self.shell(w, h, d);
                if self.piece.kind == PieceKind::Treasure {
                    self.treasure(w, d);
                } else {
                    self.floors(w, h, d);
                }
                if self.piece.kind == PieceKind::Stable {
                    for y in [3, 11, 19] {
                        for z in (6..d - 3).step_by(8) {
                            self.fill(2, y, z, 7, y + 2, z, crate::world::nether_blocks::shape_id(0, 5));
                            self.fill(w - 8, y, z, w - 3, y + 2, z, crate::world::nether_blocks::shape_id(0, 5));
                        }
                    }
                    self.fill(w / 2, 2, 3, w / 2, 2, d - 4, Block::LAVA);
                }
                if self.piece.kind == PieceKind::Face {
                    // Bridge bastion's piglin face: eyes, projecting snout and tusks.
                    self.fill(8, 13, d - 1, 24, 26, d - 1, Block::POLISHED_BLACKSTONE);
                    for x in [10, 21] {
                        self.fill(x, 22, d - 1, x + 1, 23, d - 1, Block::GOLD_BLOCK);
                    }
                    self.fill(13, 16, d - 2, 19, 20, d - 1, Block::CHISELED_POLISHED_BLACKSTONE);
                    for x in [12, 20] {
                        self.fill(x, 14, d - 1, x, 18, d - 1, Block::GILDED_BLACKSTONE);
                    }
                }
            }
        }
        for &(p, _) in &self.piece.chests {
            self.fill(p.x, p.y - 1, p.z, p.x, p.y - 1, p.z, BRICKS);
            self.fill(p.x, p.y, p.z, p.x, p.y, p.z, self.facing(Block::CHEST, Facing::South));
        }
    }
    fn shell(&mut self, w: i32, h: i32, d: i32) {
        self.fill(0, 3, 0, 1, h - 1, d - 1, BLACK);
        self.fill(w - 2, 3, 0, w - 1, h - 1, d - 1, BLACK);
        self.fill(2, 3, 0, w - 3, h - 1, 1, BLACK);
        self.fill(2, 3, d - 2, w - 3, h - 1, d - 1, BLACK);
        for y in (4..h).step_by(4) {
            for x in (2..w - 2).step_by(3) {
                for z in [0, d - 1] {
                    let roll = hash3(x, y, z, self.piece.seed) % 12;
                    let b = match roll {
                        0 if y > 10 => AIR,
                        1 => Block::GILDED_BLACKSTONE,
                        2..=4 => Block::CRACKED_POLISHED_BLACKSTONE_BRICKS,
                        _ => BRICKS,
                    };
                    self.fill(x, y, z, (x + 1).min(w - 2), (y + 2).min(h - 1), if z == 0 { 1 } else { z }, b);
                }
            }
        }
        for (x, z) in [(2, 2), (w - 3, 2), (2, d - 3), (w - 3, d - 3)] {
            self.fill(x, 3, z, x, h - 1, z, Block::POLISHED_BASALT);
        }
    }
    fn floors(&mut self, w: i32, h: i32, d: i32) {
        for y in (8..h - 3).step_by(8) {
            self.fill(2, y, 2, w - 3, y, d - 3, BRICKS);
            // Permanent stairwell: each flight rises eight blocks with a landing.
            let z0 = if y % 16 == 8 { 2 } else { d - 11 };
            self.fill(3, y, z0, 5, y, z0 + 8, AIR);
            for step in 0..8 {
                self.fill(
                    3,
                    y - 7 + step,
                    z0 + step,
                    5,
                    y - 7 + step,
                    z0 + step,
                    self.stairs(Block::POLISHED_BLACKSTONE_BRICKS, Facing::South),
                );
                self.fill(3, y - 6 + step, z0 + step, 5, y + 3, z0 + step, AIR);
            }
        }
        // Entrances on every side join the neighbouring pieces at deck height.
        for y in (3..h - 3).step_by(8) {
            self.fill(w / 2 - 2, y, 0, w / 2 + 2, y + 4, 1, AIR);
            self.fill(w / 2 - 2, y, d - 2, w / 2 + 2, y + 4, d - 1, AIR);
            self.fill(0, y, d / 2 - 2, 1, y + 4, d / 2 + 2, AIR);
            self.fill(w - 2, y, d / 2 - 2, w - 1, y + 4, d / 2 + 2, AIR);
        }
        self.fill(w / 2 - 2, 3, 0, w / 2 + 2, 7, 1, AIR);
        self.fill(w / 2 - 2, 3, d - 2, w / 2 + 2, 7, d - 1, AIR);
        self.fill(0, 3, d / 2 - 2, 1, 7, d / 2 + 2, AIR);
        self.fill(w - 2, 3, d / 2 - 2, w - 1, 7, d / 2 + 2, AIR);
        self.fill(w / 2 - 2, 2, d / 2 - 2, w / 2 + 2, 2, d / 2 + 2, Block::GOLD_BLOCK);
    }
    fn treasure(&mut self, w: i32, d: i32) {
        self.fill(3, 2, 3, w - 4, 2, d - 4, Block::MAGMA);
        self.fill(3, 3, 3, w - 4, 3, d - 4, Block::LAVA);
        self.fill(12, 3, 12, 20, 4, 20, BRICKS);
        self.fill(14, 4, 16, 18, 5, 18, Block::GOLD_BLOCK);
        self.fill(15, 6, 17, 17, 6, 17, Block::GOLD_BLOCK);
        for y in [8, 16, 24, 32] {
            self.fill(2, y, 2, w - 3, y, 4, BRICKS);
            self.fill(2, y, d - 5, w - 3, y, d - 3, BRICKS);
            self.fill(2, y, 5, 4, y, d - 6, BRICKS);
            self.fill(w - 5, y, 5, w - 3, y, d - 6, BRICKS);
        }
        // Stairs join the high bridge entrance to the central treasure island.
        for step in 0..15 {
            let z = d - 3 - step;
            self.fill(
                14,
                18 - step,
                z,
                18,
                18 - step,
                z,
                self.stairs(Block::POLISHED_BLACKSTONE_BRICKS, Facing::South),
            );
        }
        self.fill(13, 19, d - 2, 19, 23, d - 1, AIR);
        for x in [12, 20] {
            self.fill(x, 7, 16, x, 32, 16, Block::CHAIN);
        }
    }
}

use super::chest::Chest;

pub fn loot(seed: u64, kind: ChestKind) -> Chest {
    super::loot::table(
        seed,
        match kind {
            ChestKind::Treasure => "bastion_treasure",
            ChestKind::Bridge => "bastion_bridge",
            ChestKind::HoglinStable => "bastion_hoglin_stable",
            ChestKind::Other => "bastion_other",
        },
    )
}

#[cfg(test)]
mod generation_tests {
    use super::*;
    use crate::world::{
        World,
        chunk::{chunk_of, index},
        terrain::{Dimension, Generator},
    };
    #[test]
    fn fortresses_and_bastions_never_claim_the_same_region() {
        let f = super::super::fortress::Fortresses::new(7);
        for x in -8..8 {
            for z in -8..8 {
                let r = IVec2::new(x, z);
                assert!(!(f.get(r).is_some() && f.bastions.get(r).is_some()));
            }
        }
    }
    #[test]
    fn bastions_skip_basalt_deltas_like_java() {
        use crate::world::nether_biome::{NetherBiome, NetherBiomeSource};
        let (seed, biomes) = (99, NetherBiomeSource::new(99));
        let bastions = Bastions::new(seed);
        let (mut kept, mut rejected) = (0, 0);
        for x in -40..40 {
            for z in -40..40 {
                let r = IVec2::new(x, z);
                let (start, kind) = nether_complexes::placement(seed, r);
                if kind != Complex::Bastion {
                    continue;
                }
                let deltas = biomes.biome(start.x + 6, start.y + 6) == NetherBiome::BasaltDeltas;
                assert_eq!(bastions.get(r).is_none(), deltas, "region {r}");
                if deltas { rejected += 1 } else { kept += 1 }
            }
        }
        assert!(kept > 100 && rejected > 10, "kept {kept}, rejected {rejected}");
    }
    #[test]
    fn all_four_variants_rotate_and_paint_columns_without_seams() {
        for kind in [Kind::Housing, Kind::Stables, Kind::Treasure, Kind::Bridge] {
            for facing in Facing::ALL {
                let b = Bastion::generate(42, IVec2::new(29, 29), kind, facing);
                assert!(b.pieces.len() >= 3);
                let mut gold = 0;
                let mut chests = 0;
                let mut lava = 0;
                // Compare the same layout painted as 32-cubes and single columns.
                let lo = chunk_of(b.bounds.min);
                let hi = chunk_of(b.bounds.max);
                for cx in lo.x..=hi.x {
                    for cz in lo.z..=hi.z {
                        for cy in lo.y..=hi.y {
                            let base = IVec3::new(cx, cy, cz) * CHUNK_SIZE_I;
                            let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
                            let chunk = Bounds { min: base, max: top };
                            let mut blocks = Box::new([Block::NETHERRACK; CHUNK_VOLUME]);
                            for piece in &b.pieces {
                                if piece.bounds.intersects(&chunk) {
                                    Paint {
                                        blocks: &mut *blocks,
                                        base,
                                        top,
                                        piece,
                                        open: &|_, _, _, _| false,
                                        pillar: BLACK,
                                        floor: 1,
                                    }
                                    .bastion_piece();
                                }
                            }
                            gold += blocks.iter().filter(|&&v| v == Block::GOLD_BLOCK).count();
                            chests += blocks.iter().filter(|&&v| v.base() == Block::CHEST).count();
                            lava += blocks.iter().filter(|&&v| v.is_lava()).count();
                            for (x, z) in [(0, 0), (31, 31), (0, 31), (31, 0), (15, 15)] {
                                let column_base = base + IVec3::new(x, 0, z);
                                let column_top = column_base + IVec3::Y * (CHUNK_SIZE_I - 1);
                                let mut column = [Block::NETHERRACK; CHUNK_SIZE];
                                for piece in &b.pieces {
                                    if piece.bounds.intersects(&Bounds { min: column_base, max: column_top }) {
                                        Paint {
                                            blocks: &mut column,
                                            base: column_base,
                                            top: column_top,
                                            piece,
                                            open: &|_, _, _, _| false,
                                            pillar: BLACK,
                                            floor: 1,
                                        }
                                        .bastion_piece();
                                    }
                                }
                                for y in 0..CHUNK_SIZE {
                                    assert_eq!(
                                        column[y],
                                        blocks[index(x as usize, y, z as usize)],
                                        "{kind:?} {facing:?} at {column_base:?} y {y}"
                                    );
                                }
                            }
                        }
                    }
                }
                assert!(gold >= 20 && chests >= 2, "{kind:?}: gold {gold}, chests {chests}");
                if matches!(kind, Kind::Treasure | Kind::Stables) {
                    assert!(lava > 0);
                }
                if kind == Kind::Treasure {
                    assert_eq!(
                        b.pieces.iter().flat_map(|p| &p.chests).filter(|(_, k)| *k == ChestKind::Treasure).count(),
                        2
                    );
                }
            }
        }
    }
    #[test]
    fn template_pool_guarantees_treasure_and_is_ten_percent_elsewhere() {
        for kind in [ChestKind::Treasure, ChestKind::Other, ChestKind::Bridge, ChestKind::HoglinStable] {
            let mut templates = 0;
            for seed in 0..10000 {
                let c = loot(seed, kind);
                assert!(c.slots.iter().flatten().all(|s| s.item.is_valid() && s.count > 0));
                templates += c
                    .slots
                    .iter()
                    .flatten()
                    .filter(|s| s.item == Item::NETHERITE_UPGRADE)
                    .map(|s| s.count as usize)
                    .sum::<usize>();
            }
            if kind == ChestKind::Treasure {
                assert_eq!(templates, 10000);
            } else {
                assert!((850..1150).contains(&templates), "{kind:?}: {templates}");
            }
        }
    }
    /// Items that gained their systems since the tables were written are no
    /// longer empty rolls in the Java chests that hold them.
    #[test]
    fn stable_and_other_chests_hold_saddles_apples_carrots_and_nylium() {
        let mut seen = std::collections::HashSet::new();
        for seed in 0..400u64 {
            for kind in [ChestKind::HoglinStable, ChestKind::Other] {
                for s in super::loot(seed, kind).slots.iter().flatten() {
                    seen.insert(s.item);
                }
            }
        }
        for item in [
            Item::SADDLE,
            Item::GOLDEN_APPLE,
            Item::GOLDEN_CARROT,
            Item::from_block(super::super::nether_biome_blocks::CRIMSON_NYLIUM),
            Item::from_block(super::super::nether_biome_blocks::BONE_BLOCK),
        ] {
            assert!(seen.contains(&item), "{} never appears", item.name());
        }
    }

    #[test]
    fn generated_bastion_chests_register_and_saved_loot_wins() {
        let seed = (0..100)
            .find(|&seed| {
                Bastions::with_generation(seed, super::super::terrain::Generation::V2)
                    .get(IVec2::ZERO)
                    .is_some_and(|b| b.kind == Kind::Treasure)
            })
            .unwrap();
        let bastions = Bastions::with_generation(seed, super::super::terrain::Generation::V2);
        let b = bastions.get(IVec2::ZERO).unwrap();
        let piece = &b.pieces[0];
        let local = piece.chests[0].0;
        let p = piece.world(local.x, local.y, local.z);
        let cpos = chunk_of(p);
        let generator =
            Arc::new(Generator::with_generation(seed, Dimension::Nether, super::super::terrain::Generation::V2));
        let data = generator.generate(cpos);
        let mut world = World::new_headless(generator, Default::default(), 2);
        world.register_structure_features(cpos, &data);
        let original = world.chests.get(&p).unwrap();
        assert!(original.slots.iter().flatten().any(|s| s.item == Item::NETHERITE_UPGRADE));
        world.chests.insert(p, Chest::default());
        world.register_structure_features(cpos, &data);
        assert!(world.chests[&p].slots.iter().all(Option::is_none));
    }
}
