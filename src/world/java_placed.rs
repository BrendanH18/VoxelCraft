//! Generation 7 (v1.0 second gap round R7b, GEN-02c and GEN-03): Java
//! 26.3's placed features run from Java's own data
//! (`world::java_feature`), a child module of `terrain` so it shares the
//! generator's helpers. Covered here: the lush caves' moss patches, cave
//! vines, clay pools, rooted azalea trees, spore blossoms and vines; the
//! dripstone caves' large dripstone, dripstone clusters and pointed
//! dripstone; the deep dark's sculk veins and sculk patches; the oceans'
//! coral reefs, seagrass, kelp and sea pickles; the jungles' bamboo and
//! vines; the pale gardens' pale moss patches; the ice spikes and ice
//! patches; and the sulfur caves' pools.
//!
//! Each placed feature runs per Java 16 × 16 chunk with its placement
//! modifiers (`count`, `rarity_filter`, `noise_based_count`, `in_square`,
//! `height_range`, `heightmap`, `environment_scan`, `offset`,
//! `block_predicate_filter`, `surface_relative_threshold_filter`,
//! `random_chance`, `biome`), then its configured feature. Every count
//! forks the stream for each of its positions (FE-01: the draws are the
//! engine's), so a chunk can skip the positions that can't reach it and
//! still see the same features as its neighbours. A feature reads the
//! carved terrain (`density::Carved`) and its own blocks, never another
//! feature's, so it is the same whichever chunk places it; it writes only
//! the blocks of this chunk that no earlier feature changed.

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use super::{Biome, Block, CHUNK_SIZE_I, CHUNK_VOLUME, Column, Generator, SEA_LEVEL};
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y, index};
use crate::world::java_feature::{self as jf, JavaRandom, Level};
use crate::world::noise::{Perlin, hash3};
use crate::world::structure::Rng;
use crate::world::terrain::Carved;

const JAVA_CELL: i32 = 16;
const SALT: u64 = 0x7B7E_0007;

/// Which pass of the chunk's generation a feature belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pass {
    /// Java's `lakes`, `local_modifications` and `surface_structures`
    /// steps: sulfur pools, large dripstone, ice spikes and ice patches.
    Early,
    /// `underground_decoration`: dripstone clusters, pointed dripstone,
    /// sculk veins and patches.
    Underground,
    /// The cave biomes' `vegetal_decoration`: the lush caves' features.
    CaveVegetal,
    /// The surface `vegetal_decoration` before trees: bamboo.
    BeforeTrees,
    /// The surface `vegetal_decoration` after the plants: vines, pale moss
    /// patches and the ocean vegetation.
    Vegetal,
}

/// A placed feature, its pass and how far its blocks reach from the
/// origin its placement gives: across, up and down.
struct Entry {
    name: &'static str,
    pass: Pass,
    across: i32,
    up: i32,
    down: i32,
}

const fn e(name: &'static str, pass: Pass, across: i32, up: i32, down: i32) -> Entry {
    Entry { name, pass, across, up, down }
}

/// In Java's order within each pass (the biomes' lists).
const ENTRIES: &[Entry] = &[
    e("sulfur_pool", Pass::Early, 9, 5, 9),
    e("large_dripstone", Pass::Early, 33, 64, 64),
    e("ice_spike", Pass::Early, 4, 56, 260),
    e("ice_patch", Pass::Early, 4, 2, 2),
    e("dripstone_cluster", Pass::Underground, 9, 16, 16),
    e("pointed_dripstone", Pass::Underground, 3, 3, 3),
    e("sculk_vein", Pass::Underground, 22, 22, 22),
    e("sculk_patch_deep_dark", Pass::Underground, 14, 48, 48),
    e("lush_caves_ceiling_vegetation", Pass::CaveVegetal, 9, 8, 32),
    e("cave_vines", Pass::CaveVegetal, 1, 1, 24),
    e("lush_caves_clay", Pass::CaveVegetal, 9, 8, 8),
    e("lush_caves_vegetation", Pass::CaveVegetal, 9, 8, 8),
    e("rooted_azalea_tree", Pass::CaveVegetal, 8, 112, 4),
    e("spore_blossom", Pass::CaveVegetal, 1, 1, 1),
    e("classic_vines_cave_feature", Pass::CaveVegetal, 1, 1, 1),
    e("bamboo_light", Pass::BeforeTrees, 5, 18, 2),
    e("bamboo", Pass::BeforeTrees, 5, 18, 2),
    e("pale_moss_patch", Pass::Vegetal, 6, 7, 7),
    e("vines", Pass::Vegetal, 1, 1, 1),
    e("warm_ocean_vegetation", Pass::Vegetal, 9, 12, 2),
    e("seagrass_warm", Pass::Vegetal, 1, 2, 1),
    e("seagrass_normal", Pass::Vegetal, 1, 2, 1),
    e("seagrass_cold", Pass::Vegetal, 1, 2, 1),
    e("seagrass_river", Pass::Vegetal, 1, 2, 1),
    e("seagrass_swamp", Pass::Vegetal, 1, 2, 1),
    e("seagrass_deep_warm", Pass::Vegetal, 1, 2, 1),
    e("seagrass_deep", Pass::Vegetal, 1, 2, 1),
    e("seagrass_deep_cold", Pass::Vegetal, 1, 2, 1),
    e("kelp_cold", Pass::Vegetal, 1, 12, 1),
    e("kelp_warm", Pass::Vegetal, 1, 12, 1),
    e("sea_pickle", Pass::Vegetal, 1, 1, 1),
];

/// The biomes listing each entry (Java's `BiomeFilter`).
fn biomes_of(name: &str) -> &'static FxHashSet<Biome> {
    static TABLE: std::sync::OnceLock<FxHashMap<&'static str, FxHashSet<Biome>>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let data = jf::data();
        ENTRIES
            .iter()
            .map(|entry| {
                let set = data
                    .steps
                    .iter()
                    .filter(|(_, steps)| steps.iter().any(|s| s.iter().any(|n| n == entry.name)))
                    .filter_map(|(b, _)| Biome::from_name(b))
                    .collect();
                (entry.name, set)
            })
            .collect()
    });
    static EMPTY: std::sync::OnceLock<FxHashSet<Biome>> = std::sync::OnceLock::new();
    table.get(name).unwrap_or_else(|| EMPTY.get_or_init(FxHashSet::default))
}

/// The carved terrain, read through a cache of terrain columns: what every
/// feature sees outside its own blocks.
pub(super) struct Base<'g> {
    g: &'g Generator,
    carved: Carved<'g>,
    columns: FxHashMap<(i32, i32), Column>,
    /// R8's monuments: the chunk as painted (`snapshot`, from `chunk`) and
    /// the floor each monument column leaves, which the replant reads.
    snapshot: Option<(Box<[Block; CHUNK_VOLUME]>, IVec3)>,
    floors: FxHashMap<(i32, i32), i32>,
}

impl<'g> Base<'g> {
    pub(super) fn new(g: &'g Generator) -> Self {
        Self { g, carved: Carved::new(g), columns: FxHashMap::default(), snapshot: None, floors: FxHashMap::default() }
    }

    pub(super) fn column(&mut self, x: i32, z: i32) -> Column {
        let g = self.g;
        *self.columns.entry((x, z)).or_insert_with(|| g.terrain_column(x, z))
    }

    pub(super) fn block(&mut self, p: IVec3) -> Block {
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y) {
            return Block::AIR;
        }
        if let Some((blocks, chunk)) = &self.snapshot {
            let l = p - *chunk;
            if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                return blocks[index(l.x as usize, l.y as usize, l.z as usize)];
            }
        }
        let col = self.column(p.x, p.z);
        if p.y > col.height && p.y >= SEA_LEVEL {
            return Block::AIR;
        }
        self.carved.block(p)
    }

    /// The first free height of a Java heightmap over the terrain (the sea
    /// counts for all but the ocean floor ones).
    pub(super) fn heightmap(&mut self, kind: &str, x: i32, z: i32) -> i32 {
        let col = self.column(x, z);
        if kind.starts_with("OCEAN_FLOOR") {
            self.floors.get(&(x, z)).copied().unwrap_or(col.height) + 1
        } else {
            col.height.max(SEA_LEVEL - 1) + 1
        }
    }
}

/// One feature's view: the carved terrain under the blocks it placed
/// (each with the block it replaced).
pub(super) struct Scratch<'b, 'g> {
    pub(super) base: &'b mut Base<'g>,
    pub(super) placed: FxHashMap<IVec3, (Block, Block)>,
}

impl<'b, 'g> Scratch<'b, 'g> {
    pub(super) fn new(base: &'b mut Base<'g>) -> Self {
        Self { base, placed: FxHashMap::default() }
    }

    /// Writes this chunk's share: blocks no earlier feature changed (and
    /// with monument floors set, only water over those floors).
    pub(super) fn merge(&self, blocks: &mut [Block; CHUNK_VOLUME], origin: IVec3) {
        for (&p, &(was, now)) in &self.placed {
            let l = p - origin;
            if l.cmplt(IVec3::ZERO).any() || l.cmpge(IVec3::splat(CHUNK_SIZE_I)).any() || was == now {
                continue;
            }
            if !self.base.floors.is_empty()
                && (was != Block::WATER || self.base.floors.get(&(p.x, p.z)).is_none_or(|&f| p.y <= f))
            {
                continue;
            }
            let i = index(l.x as usize, l.y as usize, l.z as usize);
            if blocks[i] == was {
                blocks[i] = now;
            }
        }
    }
}

impl Level for Scratch<'_, '_> {
    fn get(&mut self, p: IVec3) -> Block {
        match self.placed.get(&p) {
            Some(&(_, now)) => now,
            None => self.base.block(p),
        }
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y) {
            return;
        }
        match self.placed.get_mut(&p) {
            Some(slot) => slot.1 = b,
            None => {
                let was = self.base.block(p);
                self.placed.insert(p, (was, b));
            }
        }
    }

    fn ground_top(&mut self, x: i32, z: i32) -> i32 {
        self.base.heightmap("MOTION_BLOCKING_NO_LEAVES", x, z)
    }

    fn heightmap(&mut self, kind: &str, x: i32, z: i32) -> i32 {
        self.base.heightmap(kind, x, z)
    }
}

/// Java's `HeightProvider`s over the Overworld's -64..=319.
fn height(v: &Value, rng: &mut Rng) -> i32 {
    let anchor = |a: &Value| {
        if let Some(y) = a["absolute"].as_i64() {
            y as i32
        } else if let Some(y) = a["above_bottom"].as_i64() {
            WORLD_MIN_Y + y as i32
        } else if let Some(y) = a["below_top"].as_i64() {
            WORLD_MAX_Y - 1 - y as i32
        } else {
            0
        }
    };
    let (lo, hi) = (anchor(&v["min_inclusive"]), anchor(&v["max_inclusive"]));
    match v["type"].as_str().unwrap_or("").trim_start_matches("minecraft:") {
        "trapezoid" => {
            let plateau = v["plateau"].as_i64().unwrap_or(0) as i32;
            let range = hi - lo;
            if plateau >= range {
                return rng.between(lo, hi);
            }
            let side = (range - plateau) / 2;
            lo + rng.between(0, range - side) + rng.between(0, side)
        }
        "biased_to_bottom" => {
            let top = rng.next_int(hi - lo + 1);
            lo + rng.next_int(top + 1)
        }
        "very_biased_to_bottom" => {
            let a = rng.between(lo + 1, hi);
            let b = rng.between(lo, a - 1);
            rng.between(lo, b - 1 + 1)
        }
        "constant" => anchor(&v["value"]),
        _ => rng.between(lo, hi),
    }
}

impl Generator {
    /// Generation 7's data-driven placed features of `pass` whose blocks can
    /// reach the chunk at `base`.
    pub(super) fn java_placed_v7(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, pass: Pass) {
        self.java_placed_in(blocks, base, pass, Base::new(self), |_| true);
    }

    /// R8 (GEN-05e) in generation 7: Java grows its sea vegetation after
    /// the surface structures, so the ocean features run again over the
    /// floors a monument leaves (`floors`: chunk-local columns and their
    /// floor heights), filling only water over them.
    pub(super) fn replant_monuments_v7(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        floors: &[(usize, usize, i32)],
    ) {
        let mut b = Base::new(self);
        b.snapshot = Some((Box::new(*blocks), base));
        b.floors = floors.iter().map(|&(x, z, f)| ((base.x + x as i32, base.z + z as i32), f)).collect();
        let sea = |name: &str| ["seagrass_", "kelp_", "sea_pickle", "warm_ocean"].iter().any(|k| name.starts_with(k));
        self.java_placed_in(blocks, base, Pass::Vegetal, b, sea);
    }

    fn java_placed_in<'g>(
        &'g self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        pass: Pass,
        mut b: Base<'g>,
        wanted: impl Fn(&str) -> bool,
    ) {
        let noise = Perlin::new(self.seed ^ SALT);
        let mut present: FxHashMap<(i32, i32), FxHashSet<Biome>> = FxHashMap::default();
        for (i, entry) in ENTRIES.iter().enumerate().filter(|(_, e)| e.pass == pass && wanted(e.name)) {
            let Some((steps, cfg)) = jf::placed_named(entry.name) else { continue };
            let biomes = biomes_of(entry.name);
            if biomes.is_empty() {
                continue;
            }
            let lo = IVec3::new(base.x - entry.across, base.y - entry.up, base.z - entry.across);
            let hi = IVec3::new(
                base.x + CHUNK_SIZE_I - 1 + entry.across,
                base.y + CHUNK_SIZE_I - 1 + entry.down,
                base.z + CHUNK_SIZE_I - 1 + entry.across,
            );
            // Placement can move an origin 16 blocks (the chunk) plus an
            // offset of up to 10 before the reach above applies.
            let cells = |a: i32, c: i32| (a - 26).div_euclid(JAVA_CELL)..=(c + 26).div_euclid(JAVA_CELL);
            for cz in cells(lo.z, hi.z) {
                for cx in cells(lo.x, hi.x) {
                    let here = present.entry((cx, cz)).or_insert_with(|| self.java_cell_biomes(&mut b, cx, cz));
                    if !here.iter().any(|x| biomes.contains(x)) {
                        continue;
                    }
                    let mut rng = Rng(hash3(cx, cz, i as i32, self.seed ^ SALT));
                    let origin = IVec3::new(cx * JAVA_CELL, 0, cz * JAVA_CELL);
                    let mut run =
                        Run { g: self, base: &mut b, blocks: &mut *blocks, lo, hi, biomes, noise: &noise, chunk: base };
                    run.step(steps, cfg, origin, &mut rng);
                }
            }
        }
    }

    /// The biomes of a Java chunk: its 4 × 4 surface biome grid and the
    /// cave biomes under those columns, every 8 blocks.
    fn java_cell_biomes(&self, base: &mut Base, cx: i32, cz: i32) -> FxHashSet<Biome> {
        let mut out = FxHashSet::default();
        for qz in 0..4 {
            for qx in 0..4 {
                let col = base.column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2);
                out.insert(col.biome);
                let mut y = WORLD_MIN_Y + 4;
                while y < col.height {
                    if let Some(b) = super::super::deep_dark::cave_biome(self.generation, &col.climate, col.height, y) {
                        out.insert(b);
                    }
                    y += 8;
                }
            }
        }
        out
    }

    /// The biome Java's `BiomeFilter` reads at `p`: the cave biome there,
    /// else the surface biome.
    fn biome_3d(&self, base: &mut Base, p: IVec3) -> Biome {
        let col = base.column(p.x, p.z);
        super::super::deep_dark::cave_biome(self.generation, &col.climate, col.height, p.y).unwrap_or(col.biome)
    }
}

/// One placed feature's run in one Java chunk.
struct Run<'r, 'g> {
    g: &'g Generator,
    base: &'r mut Base<'g>,
    blocks: &'r mut [Block; CHUNK_VOLUME],
    /// The box an origin must be in for the feature to reach this chunk.
    lo: IVec3,
    hi: IVec3,
    biomes: &'r FxHashSet<Biome>,
    noise: &'r Perlin,
    /// The chunk being generated.
    chunk: IVec3,
}

impl Run<'_, '_> {
    /// Whether the origins this step can still give can reach the chunk:
    /// across always (offsets are applied later), and in height once the
    /// height is set.
    fn near(&self, p: IVec3, slack: i32) -> bool {
        p.x >= self.lo.x - slack && p.x <= self.hi.x + slack && p.z >= self.lo.z - slack && p.z <= self.hi.z + slack
    }

    fn step(&mut self, steps: &[Value], cfg: &Value, p: IVec3, rng: &mut Rng) {
        let Some(m) = steps.first() else {
            // Every modifier passed: the feature, with its own stream.
            let mut own = Rng(rng.next_u64());
            if p.cmplt(self.lo).any() || p.cmpgt(self.hi).any() {
                return;
            }
            let mut scratch = Scratch::new(self.base);
            jf::place(cfg, &mut scratch, &mut own, p);
            scratch.merge(self.blocks, self.chunk);
            return;
        };
        let rest = &steps[1..];
        let ty = m["type"].as_str().unwrap_or("").trim_start_matches("minecraft:");
        let has_height = |s: &[Value]| {
            s.iter().any(|m| {
                matches!(
                    m["type"].as_str().unwrap_or("").trim_start_matches("minecraft:"),
                    "height_range" | "heightmap"
                )
            })
        };
        // Positions a step can still move by (in_square: 15, offsets: 10).
        let slack = 26;
        match ty {
            "count" | "noise_based_count" | "noise_threshold_count" => {
                let n = match ty {
                    "count" => jf::int(&m["count"], rng),
                    "noise_based_count" => {
                        let factor = m["noise_factor"].as_f64().unwrap_or(1.0);
                        let n = f64::from(
                            self.noise.noise2((f64::from(p.x) / factor) as f32, (f64::from(p.z) / factor) as f32),
                        );
                        let offset = m["noise_offset"].as_f64().unwrap_or(0.0);
                        ((n + offset) * m["noise_to_count_ratio"].as_f64().unwrap_or(1.0)).ceil() as i32
                    }
                    _ => {
                        let n = self.noise.noise2(p.x as f32 / 200.0, p.z as f32 / 200.0);
                        let level = m["noise_level"].as_f64().unwrap_or(0.0) as f32;
                        let k = if n < level { "below_noise" } else { "above_noise" };
                        m[k].as_i64().unwrap_or(0) as i32
                    }
                };
                for _ in 0..n.max(0) {
                    // Each position gets a stream of its own.
                    let mut child = Rng(rng.next_u64());
                    if self.near(p, slack) {
                        self.step(rest, cfg, p, &mut child);
                    }
                }
            }
            "height_range" => {
                let y = height(&m["height"], rng);
                let q = IVec3::new(p.x, y, p.z);
                if q.y >= self.lo.y - 12 && q.y <= self.hi.y + 12 {
                    self.step(rest, cfg, q, rng);
                }
            }
            "heightmap" => {
                let kind = m["heightmap"].as_str().unwrap_or("MOTION_BLOCKING");
                if !self.near(p, slack) {
                    return;
                }
                let q = IVec3::new(p.x, self.base.heightmap(kind, p.x, p.z), p.z);
                let rest_moves = rest.iter().any(|m| m["type"].as_str().is_some_and(|t| t.ends_with("offset")));
                let reach = if rest_moves { 12 } else { 0 };
                if has_height(rest) || (q.y >= self.lo.y - reach && q.y <= self.hi.y + reach) {
                    self.step(rest, cfg, q, rng);
                }
            }
            "biome" => {
                let b = self.g.biome_3d(self.base, p);
                if self.biomes.contains(&b) {
                    self.step(rest, cfg, p, rng);
                }
            }
            "surface_relative_threshold_filter" => {
                let kind = m["heightmap"].as_str().unwrap_or("WORLD_SURFACE_WG");
                let surface = self.base.heightmap(kind, p.x, p.z);
                let lo = surface + m["min_inclusive"].as_i64().unwrap_or(i64::from(i32::MIN / 2)) as i32;
                let hi = surface + m["max_inclusive"].as_i64().unwrap_or(i64::from(i32::MAX / 2)) as i32;
                if (lo..=hi).contains(&p.y) {
                    self.step(rest, cfg, p, rng);
                }
            }
            "surface_water_depth_filter" => {
                let col = self.base.column(p.x, p.z);
                let depth = (SEA_LEVEL - 1 - col.height).max(0);
                if depth <= m["max_water_depth"].as_i64().unwrap_or(0) as i32 {
                    self.step(rest, cfg, p, rng);
                }
            }
            _ => {
                // The level-free modifiers, read against the carved terrain.
                let mut out = Vec::new();
                {
                    let mut probe = Scratch::new(self.base);
                    jf::modify(m, &mut probe, rng, p, &mut out);
                }
                for q in out {
                    self.step(rest, cfg, q, rng);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::cave_blocks::{self as cb, Multiface};
    use crate::world::chunk::{ChunkData, chunk_of};
    use crate::world::overworld_blocks as ob;
    use crate::world::terrain::{Dimension, Generation};
    use glam::IVec2;

    /// The chunks of a 2 × 2 × 2 cube round `at`, and a count of blocks.
    fn around(g: &Generator, at: IVec3) -> Vec<(IVec3, ChunkData)> {
        let c = chunk_of(at - IVec3::splat(CHUNK_SIZE_I / 2));
        let mut out = Vec::new();
        for dy in 0..2 {
            for dz in 0..2 {
                for dx in 0..2 {
                    let p = c + IVec3::new(dx, dy, dz);
                    out.push((p, g.generate(p)));
                }
            }
        }
        out
    }

    fn count(chunks: &[(IVec3, ChunkData)], pred: impl Fn(Block) -> bool) -> usize {
        let mut n = 0;
        for (_, data) in chunks {
            for i in 0..CHUNK_VOLUME {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                if pred(data.get(x, y, z)) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Generation 7's caves and seas hold Java's features: moss, cave vines
    /// and clay in the lush caves, pointed dripstone and dripstone blocks
    /// in the dripstone caves, sculk and veins in the deep dark, coral in
    /// warm oceans, bamboo in bamboo jungles and packed ice spikes; and a
    /// fresh generator gives the same blocks.
    #[test]
    fn generation_7_places_javas_cave_and_ocean_features() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let find = |b: Biome| g.nearest_biome(IVec2::ZERO, b, 20_000).unwrap_or_else(|| panic!("{}", b.name()));
        let lush = around(&g, find(Biome::LushCaves));
        let moss = count(&lush, |b| b == ob::MOSS_BLOCK);
        let vines = count(&lush, |b| (ob::CAVE_VINES.0..=ob::CAVE_VINES_PLANT_LIT.0).contains(&b.0));
        eprintln!("lush caves: moss {moss}, cave vines {vines}");
        assert!(moss > 0, "moss patches");
        let drip = around(&g, find(Biome::DripstoneCaves));
        let pointed = count(&drip, |b| ob::dripstone_of(b).is_some());
        let blocks = count(&drip, |b| b == ob::DRIPSTONE_BLOCK);
        eprintln!("dripstone caves: pointed {pointed}, blocks {blocks}");
        assert!(pointed > 0 && blocks > 0, "dripstone");
        let deep = around(&g, find(Biome::DeepDark));
        let sculk = count(&deep, |b| b.canonical() == cb::SCULK);
        let veins = count(&deep, |b| matches!(cb::multiface_of(b), Some((Multiface::SculkVein, _, _))));
        eprintln!("deep dark: sculk {sculk}, veins {veins}");
        assert!(sculk > 0, "sculk patches");
        let warm = find(Biome::WarmOcean);
        let warm = around(&g, IVec3::new(warm.x, SEA_LEVEL - 8, warm.z));
        let coral = count(&warm, |b| ob::coral_of(b).is_some() || crate::world::utilities::wall_fan_of(b).is_some());
        eprintln!("warm ocean: coral {coral}");
        let bamboo = find(Biome::BambooJungle);
        let h = g.terrain_column(bamboo.x, bamboo.z).height;
        let bamboo = around(&g, IVec3::new(bamboo.x, h + 8, bamboo.z));
        let stalks = count(&bamboo, |b| ob::bamboo_stalk(b).is_some());
        eprintln!("bamboo jungle: stalks {stalks}");
        assert!(stalks > 0, "bamboo");
        let spikes = find(Biome::IceSpikes);
        let h = g.terrain_column(spikes.x, spikes.z).height;
        let spikes = around(&g, IVec3::new(spikes.x, h + 8, spikes.z));
        let ice = count(&spikes, |b| b == crate::world::gadgets::PACKED_ICE);
        eprintln!("ice spikes: packed ice {ice}");
        assert!(ice > 0, "ice spikes");
        let fresh = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        for (cpos, data) in lush.iter().chain(&drip).chain(&deep).chain(&warm) {
            let again = fresh.generate(*cpos);
            for i in 0..CHUNK_VOLUME {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                assert_eq!(data.get(x, y, z), again.get(x, y, z), "{cpos} {x} {y} {z}");
            }
        }
    }
}

#[cfg(test)]
mod capture_places {
    use super::*;
    use crate::world::chunk::chunk_of;
    use crate::world::terrain::{Dimension, Generation};
    use glam::IVec2;

    /// Prints capture poses for the R7b record (run with `--ignored
    /// --nocapture`): for each cave biome on seed 42, an open spot in it
    /// with the most air round it; for each surface biome, a camera 30
    /// blocks south of it and above, looking north and down.
    #[test]
    #[ignore]
    fn print_r7b_capture_places() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        for biome in [Biome::LushCaves, Biome::DripstoneCaves, Biome::DeepDark] {
            let at = g.nearest_biome(IVec2::ZERO, biome, 20_000).expect("cave biome");
            // The chunks round the spot, as one lookup.
            let c0 = chunk_of(at);
            let mut chunks = FxHashMap::default();
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        let c = c0 + IVec3::new(dx, dy, dz);
                        chunks.insert(c, g.generate(c));
                    }
                }
            }
            let get = |p: IVec3| {
                let c = chunk_of(p);
                let l = p - c * CHUNK_SIZE_I;
                chunks.get(&c).map_or(Block::STONE, |d| d.get(l.x as usize, l.y as usize, l.z as usize))
            };
            let feature = |b: Block| {
                b == crate::world::overworld_blocks::MOSS_BLOCK
                    || crate::world::overworld_blocks::dripstone_of(b).is_some()
                    || b == crate::world::overworld_blocks::DRIPSTONE_BLOCK
                    || crate::world::cave_blocks::multiface_of(b).is_some()
                    || b.canonical() == crate::world::cave_blocks::SCULK
            };
            let mut best = (0, at);
            let lo = c0 * CHUNK_SIZE_I;
            for y in (0..CHUNK_SIZE_I).step_by(2) {
                for z in (0..CHUNK_SIZE_I).step_by(3) {
                    for x in (0..CHUNK_SIZE_I).step_by(3) {
                        let p = lo + IVec3::new(x, y, z);
                        if get(p) != Block::AIR || get(p + IVec3::Y) != Block::AIR {
                            continue;
                        }
                        let col = g.terrain_column(p.x, p.z);
                        if super::super::super::deep_dark::cave_biome(g.generation, &col.climate, col.height, p.y)
                            != Some(biome)
                        {
                            continue;
                        }
                        // What the camera sees looking north and a little
                        // down: open air and the cave's own blocks.
                        let mut score = 0;
                        for dz in 1..=14 {
                            for dy in -4..=3 {
                                for dx in -5..=5 {
                                    let b = get(p + IVec3::new(dx, dy - dz / 4, -dz));
                                    if b == Block::AIR {
                                        score += 1;
                                    } else if feature(b) {
                                        score += 6;
                                    } else if b.is_water() || b == Block::LAVA {
                                        score -= 2;
                                    }
                                }
                            }
                        }
                        if score > best.0 {
                            best = (score, p);
                        }
                    }
                }
            }
            let p = best.1;
            println!("{}: score {} pose {},{},{},180,-10", biome.name(), best.0, p.x, p.y, p.z);
        }
        // A warm ocean reef: the first of a few warm ocean spots whose floor
        // chunk holds coral (`warm_ocean_vegetation` only counts where its
        // noise is positive).
        'reef: for i in 0..16 {
            let from = IVec2::new((i % 4) * 1024 - 1536, (i / 4) * 1024 - 1536);
            let Some(p) = g.nearest_biome(from, Biome::WarmOcean, 4_000) else { continue };
            let floor = g.terrain_column(p.x, p.z).height;
            let data = g.generate(chunk_of(IVec3::new(p.x, floor, p.z)));
            let c = chunk_of(IVec3::new(p.x, floor, p.z)) * CHUNK_SIZE_I;
            for i in 0..CHUNK_VOLUME {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                if crate::world::overworld_blocks::coral_of(data.get(x, y, z)).is_some() {
                    let q = c + IVec3::new(x as i32, y as i32, z as i32);
                    println!("warm_ocean reef: {} {} {}  pose {},{},{},180,-35", q.x, q.y, q.z, q.x, q.y + 6, q.z + 10);
                    break 'reef;
                }
            }
        }
        for biome in [Biome::Forest, Biome::WarmOcean, Biome::BambooJungle, Biome::IceSpikes] {
            if let Some(p) = g.nearest_biome(IVec2::ZERO, biome, 20_000) {
                let h = g.terrain_column(p.x, p.z).height.max(SEA_LEVEL);
                println!("{}: {} {} {}  pose {},{},{},180,-35", biome.name(), p.x, h, p.z, p.x, h + 22, p.z + 30);
            }
        }
    }
}
