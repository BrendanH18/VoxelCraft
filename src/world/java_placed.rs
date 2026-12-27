//! Generation 7 (v1.0 second gap round R7b, GEN-02c and GEN-03): Java
//! 26.3's placed features run from Java's own data
//! (`world::java_feature`), a child module of `terrain` so it shares the
//! generator's helpers. Covered here: the lush caves' moss patches, cave
//! vines, clay pools, rooted azalea trees, spore blossoms and vines; the
//! dripstone caves' large dripstone, dripstone clusters and pointed
//! dripstone; the deep dark's sculk veins and sculk patches; the oceans'
//! coral reefs, seagrass, kelp and sea pickles; the jungles' bamboo and
//! vines; the pale gardens' pale moss patches; the ice spikes and ice
//! patches; and the sulfur caves' pools and (R7c) spikes.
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

use std::sync::Arc;

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use super::{Biome, Block, CHUNK_SIZE_I, CHUNK_VOLUME, Column, Generator, SEA_LEVEL};
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y, index};
use crate::world::gen_cache::GenCache;
use crate::world::java_feature::{self as jf, JavaRandom, Level};
use crate::world::noise::{Perlin, hash3};
use crate::world::ore::ChunkVeins;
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
pub(super) struct Entry {
    pub(super) name: &'static str,
    pass: Pass,
    across: i32,
    up: i32,
    down: i32,
}

const fn e(name: &'static str, pass: Pass, across: i32, up: i32, down: i32) -> Entry {
    Entry { name, pass, across, up, down }
}

/// In Java's order within each pass (the biomes' lists).
pub(super) const ENTRIES: &[Entry] = &[
    e("sulfur_pool", Pass::Early, 9, 5, 9),
    e("large_dripstone", Pass::Early, 33, 64, 64),
    e("ice_spike", Pass::Early, 4, 56, 260),
    e("ice_patch", Pass::Early, 4, 2, 2),
    e("dripstone_cluster", Pass::Underground, 9, 16, 16),
    e("pointed_dripstone", Pass::Underground, 3, 3, 3),
    e("sculk_vein", Pass::Underground, 22, 22, 22),
    e("sculk_patch_deep_dark", Pass::Underground, 14, 48, 48),
    // R7c: the sulfur caves' spikes (`SpeleothemClusterFeature` and
    // `SpeleothemFeature` with sulfur), after the ores.
    e("sulfur_spike_cluster", Pass::Underground, 9, 16, 16),
    e("sulfur_spike", Pass::Underground, 3, 16, 16),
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
    // v1.9 Track 5 (generation 11, Java 26.4): the ice caves' features,
    // after the others so that every earlier entry keeps its index (which
    // seeds its random stream); [`ordered`] runs them in their pass.
    // `large_icicle` is `large_dripstone`'s shape in packed ice and icicles.
    e("large_icicle", Pass::Early, 33, 64, 64),
    e("snow_layers", Pass::Underground, 6, 1, 33),
    e("ice_crystals", Pass::Underground, 4, 1, 33),
    e("icicle_cluster", Pass::Underground, 9, 16, 16),
    // A crevasse's two branches run 8 steps of a block, each claiming a
    // disc of radius 2 and sealing the cells beside it; each step's
    // surface may lie 4 blocks above or below the last, and the columns
    // carve 10 deep under theirs.
    e("ice_crevasse", Pass::Underground, 12, 40, 56),
];

/// The entries with their indices, each pass's in Java's order: the
/// list's order, with the entries appended for later generations moved
/// into their pass.
fn ordered() -> impl Iterator<Item = (usize, &'static Entry)> {
    static ORDER: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();
    let order = ORDER.get_or_init(|| {
        let rank = |p: Pass| match p {
            Pass::Early => 0,
            Pass::Underground => 1,
            Pass::CaveVegetal => 2,
            Pass::BeforeTrees => 3,
            Pass::Vegetal => 4,
        };
        let mut order: Vec<usize> = (0..ENTRIES.len()).collect();
        order.sort_by_key(|&i| rank(ENTRIES[i].pass));
        order
    });
    order.iter().map(|&i| (i, &ENTRIES[i]))
}

/// R7c: the features that share one Java chunk's decoration, so that each
/// sees the ones before it (Java's later features in a chunk see its
/// earlier ones): the cave biomes' and the surface's, which never meet
/// (`rooted_azalea_tree`, whose tree stands on the surface, is the
/// surface's).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Group {
    Cave,
    Surface,
}

fn group_of(e: &Entry) -> Group {
    match e.pass {
        Pass::Early if e.name.starts_with("ice_") => Group::Surface,
        // Its tree stands on the surface among the surface's trees.
        Pass::CaveVegetal if e.name == "rooted_azalea_tree" => Group::Surface,
        Pass::Early | Pass::Underground | Pass::CaveVegetal => Group::Cave,
        Pass::BeforeTrees | Pass::Vegetal => Group::Surface,
    }
}

/// The widest reach across of a group's features (the surface's trees
/// reach [`super::TREE_REACH`] and more for their decorators).
fn group_reach(group: Group) -> i32 {
    let entries = ENTRIES.iter().filter(|e| group_of(e) == group).map(|e| e.across).max().unwrap_or(0);
    match group {
        Group::Surface => entries.max(super::TREE_REACH + 8),
        Group::Cave => entries,
    }
}

/// A stage of a Java chunk's decoration: one pass of placed features, or
/// the trees.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Placed(Pass),
    Trees,
}

/// A block a stage changed, with what it replaced.
#[derive(Clone, Copy, Debug)]
pub(super) struct Change {
    pub(super) p: IVec3,
    pub(super) was: Block,
    pub(super) now: Block,
}

/// R7c: one Java chunk's decoration of a [`Group`]: each stage's changes
/// in order, and the heights its trees (and the features before them)
/// leave.
#[derive(Default, Debug)]
pub(super) struct Decoration {
    stages: Vec<StageChanges>,
    /// After the trees, per column: the first free height over the
    /// motion-blocking blocks placed, without leaves and with them
    /// (`MOTION_BLOCKING_NO_LEAVES` and `MOTION_BLOCKING`'s share).
    pub(super) tops: FxHashMap<(i32, i32), (i32, i32)>,
}

/// One stage's changes and the box round them.
#[derive(Debug)]
struct StageChanges {
    stage: Stage,
    changes: Vec<Change>,
    min: IVec3,
    max: IVec3,
}

impl Decoration {
    #[cfg(test)]
    pub(super) fn changes(&self, stage: Stage) -> impl Iterator<Item = &Change> {
        self.stages.iter().filter(move |s| s.stage == stage).flat_map(|s| &s.changes)
    }

    /// The stage's changes inside the chunk at `base`, with their index in it.
    pub(super) fn changes_in(&self, stage: Stage, base: IVec3) -> impl Iterator<Item = (usize, &Change)> {
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        self.stages
            .iter()
            .filter(move |s| s.stage == stage && s.min.cmple(top).all() && s.max.cmpge(base).all())
            .flat_map(|s| &s.changes)
            .filter_map(move |c| {
                let l = c.p - base;
                (l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all())
                    .then(|| (index(l.x as usize, l.y as usize, l.z as usize), c))
            })
    }
}

/// How many Java chunk decorations the generator keeps. Chunks load by the
/// column, outwards from the player, and a decoration is done with once the
/// columns round it have loaded, so this covers the ring being loaded (in
/// both groups) at any view distance.
const DECORATIONS: usize = 8192;

/// The kept decorations and the heights each Java chunk's can reach.
pub(super) struct DecorationCache {
    built: GenCache<DecorationKey, Arc<Decoration>>,
    spans: GenCache<DecorationKey, (i32, i32)>,
}

impl Default for DecorationCache {
    fn default() -> Self {
        Self { built: GenCache::new(DECORATIONS), spans: GenCache::new(DECORATIONS * 2) }
    }
}

/// A Java chunk and group.
type DecorationKey = (i32, i32, Group);

/// The decorations that can change one chunk, with their Java chunks, in
/// the order they are written.
pub(super) struct Near {
    cave: Vec<((i32, i32), Arc<Decoration>)>,
    pub(super) surface: Vec<((i32, i32), Arc<Decoration>)>,
}

/// R7c: a Java chunk's features' view while it is decorated: the carved
/// terrain under every block this chunk's features placed so far.
pub(super) struct Overlay<'b, 'g> {
    pub(super) base: &'b mut Base<'g>,
    now: FxHashMap<IVec3, Block>,
    /// Blocks changed in the current stage, with what they were before it.
    before: FxHashMap<IVec3, Block>,
    order: Vec<IVec3>,
    tops: FxHashMap<(i32, i32), (i32, i32)>,
    /// v1.1 Track 6 (GEN-02c, generation 8): this Java chunk's ores, once
    /// its cave decoration reaches Java's `underground_ores` step.
    ores: Option<OreLayer>,
    seen: Seen,
}

/// The blocks a decoration has read, in the box of three by three Java
/// chunks round its own. Dripstone and ice clusters look at the same cells
/// hundreds of thousands of times, most of all in a world that is one cave
/// biome, and there the maps under them were most of the work. The box is
/// made once a decoration has read enough to be worth it.
struct Seen {
    corner: IVec3,
    reads: u32,
    /// [`Seen::NONE`] where nothing was read yet.
    cells: Vec<Block>,
}

impl Seen {
    const NONE: Block = Block(u16::MAX);
    const SIDE: i32 = 3 * JAVA_CELL;
    const ENOUGH: u32 = 1 << 14;

    fn new(cx: i32, cz: i32) -> Self {
        let corner = IVec3::new((cx - 1) * JAVA_CELL, WORLD_MIN_Y, (cz - 1) * JAVA_CELL);
        Self { corner, reads: 0, cells: Vec::new() }
    }

    fn slot(&self, p: IVec3) -> Option<usize> {
        let l = p - self.corner;
        let inside = (0..Self::SIDE).contains(&l.x)
            && (0..Self::SIDE).contains(&l.z)
            && (0..WORLD_MAX_Y - WORLD_MIN_Y).contains(&l.y);
        (inside && !self.cells.is_empty())
            .then(|| ((l.z * Self::SIDE + l.x) * (WORLD_MAX_Y - WORLD_MIN_Y) + l.y) as usize)
    }

    /// Counts a read, and makes the box when there have been enough.
    fn count(&mut self) {
        self.reads += 1;
        if self.reads == Self::ENOUGH {
            self.cells = vec![Self::NONE; (Self::SIDE * Self::SIDE * (WORLD_MAX_Y - WORLD_MIN_Y)) as usize];
        }
    }
}

/// v1.1 Track 6 (GEN-02c): a Java chunk's ores under its later cave
/// features: the veins, the blocks the features before the ores placed
/// (what the ores replaced and judged air by), the cells worked out, and
/// the cells features placed since (which read as placed).
struct OreLayer {
    ores: Arc<ChunkVeins>,
    early: FxHashMap<IVec3, Block>,
    known: FxHashMap<IVec3, Block>,
    after: FxHashSet<IVec3>,
}

impl<'b, 'g> Overlay<'b, 'g> {
    /// The view of Java chunk (`cx`, `cz`)'s features.
    fn new(base: &'b mut Base<'g>, cx: i32, cz: i32) -> Self {
        Self {
            base,
            now: FxHashMap::default(),
            before: FxHashMap::default(),
            order: Vec::new(),
            tops: FxHashMap::default(),
            ores: None,
            seen: Seen::new(cx, cz),
        }
    }

    /// v1.10 Track 8: starts this decoration over another group's finished
    /// one (its blocks read as terrain, not as this decoration's changes).
    fn seed(&mut self, under: &Decoration) {
        for c in under.stages.iter().flat_map(|s| &s.changes) {
            self.now.insert(c.p, c.now);
        }
    }

    /// v1.1 Track 6 (GEN-02c): Java's `underground_ores` step in this
    /// chunk: from here on every block not yet placed reads as the terrain
    /// and earlier features under `ores` (Java's later features in a chunk
    /// see its ores).
    fn start_ores(&mut self, ores: Arc<ChunkVeins>) {
        self.ores =
            Some(OreLayer { ores, early: self.now.clone(), known: FxHashMap::default(), after: FxHashSet::default() });
        self.seen.cells.fill(Seen::NONE);
    }

    /// The block at `p` once this chunk's ores ran over the terrain and
    /// the early features (`p` holds nothing a feature placed since).
    fn ore_block(&mut self, p: IVec3) -> Block {
        let Overlay { base, ores, .. } = self;
        let Some(layer) = ores.as_mut() else { return base.block(p) };
        if let Some(&b) = layer.known.get(&p) {
            return b;
        }
        let early = &layer.early;
        let mut before = |q: IVec3| early.get(&q).copied().unwrap_or_else(|| base.block(q));
        let here = before(p);
        let dirs = crate::world::redstone_order::DIRECTIONS;
        let b = layer.ores.at(p, here, || dirs.iter().any(|&d| before(p + d) == Block::AIR));
        layer.known.insert(p, b);
        b
    }

    fn look(&mut self, p: IVec3) -> Block {
        // v1.1 Track 6: under the ores until a later feature places here.
        if self.ores.as_ref().is_some_and(|l| !l.after.contains(&p)) {
            return self.ore_block(p);
        }
        match self.now.get(&p) {
            Some(&b) => b,
            None => self.base.block(p),
        }
    }

    fn end_stage(&mut self, stage: Stage, out: &mut Decoration) {
        let mut changes = Vec::new();
        for p in self.order.drain(..) {
            let (Some(was), Some(&now)) = (self.before.remove(&p), self.now.get(&p)) else { continue };
            if was != now {
                changes.push(Change { p, was, now });
            }
        }
        let min = changes.iter().fold(IVec3::MAX, |m, c: &Change| m.min(c.p));
        let max = changes.iter().fold(IVec3::MIN, |m, c: &Change| m.max(c.p));
        out.stages.push(StageChanges { stage, changes, min, max });
    }
}

impl Level for Overlay<'_, '_> {
    fn get(&mut self, p: IVec3) -> Block {
        let Some(slot) = self.seen.slot(p) else {
            self.seen.count();
            return self.look(p);
        };
        if self.seen.cells[slot] == Seen::NONE {
            self.seen.cells[slot] = self.look(p);
        }
        self.seen.cells[slot]
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y) {
            return;
        }
        if !self.before.contains_key(&p) {
            let was = self.get(p);
            self.before.insert(p, was);
            self.order.push(p);
        }
        if let Some(layer) = &mut self.ores {
            layer.after.insert(p);
        }
        self.now.insert(p, b);
        if let Some(slot) = self.seen.slot(p) {
            self.seen.cells[slot] = b;
        }
        use crate::world::heightmap::Heightmap;
        let generation = self.base.g.generation;
        let blocking = Heightmap::MotionBlocking.generated(generation, b);
        let ground = Heightmap::MotionBlockingNoLeaves.generated(generation, b);
        if blocking || ground {
            // Either map can still be empty. Pale garden placement takes
            // one below its first free y, so the old i32::MIN sentinel
            // would wrap to a height above the world.
            let empty = if generation >= super::Generation::V13 { WORLD_MIN_Y } else { i32::MIN };
            let top = self.tops.entry((p.x, p.z)).or_insert((empty, empty));
            if blocking {
                top.1 = top.1.max(p.y + 1);
            }
            if ground {
                top.0 = top.0.max(p.y + 1);
            }
        }
    }

    fn ground_top(&mut self, x: i32, z: i32) -> i32 {
        self.heightmap("MOTION_BLOCKING_NO_LEAVES", x, z)
    }

    /// The terrain's heightmaps, raised by the blocks this Java chunk's
    /// features placed (Java's heightmaps follow every `setBlock`); the
    /// `_WG` ones are the terrain's alone, as Java fixes them before
    /// features.
    fn heightmap(&mut self, kind: &str, x: i32, z: i32) -> i32 {
        let h = self.base.heightmap(kind, x, z);
        if kind.ends_with("_WG") {
            return h;
        }
        match self.tops.get(&(x, z)) {
            Some(&(logs, any)) => h.max(if kind == "MOTION_BLOCKING_NO_LEAVES" { logs } else { any }),
            None => h,
        }
    }

    fn generation(&self) -> crate::world::terrain::Generation {
        self.base.g.generation
    }
}

/// R7c: a placed feature's run in one Java chunk's decoration: its
/// modifiers and its feature read and write the [`Overlay`].
struct ChunkRun<'r, 'b, 'g> {
    g: &'g Generator,
    level: &'r mut Overlay<'b, 'g>,
    biomes: &'r FxHashSet<Biome>,
    noise: &'r Perlin,
}

impl ChunkRun<'_, '_, '_> {
    fn step(&mut self, steps: &[Value], cfg: &Value, p: IVec3, rng: &mut Rng) {
        let Some(m) = steps.first() else {
            // Every modifier passed: the feature, with its own stream.
            let mut own = Rng(rng.next_u64());
            jf::place(cfg, self.level, &mut own, p);
            return;
        };
        let rest = &steps[1..];
        let ty = jf::bare(m["type"].as_str().unwrap_or(""));
        match ty {
            "count" | "noise_based_count" | "noise_threshold_count" => {
                let n = count_of(ty, m, p, rng, self.noise);
                for _ in 0..n.max(0) {
                    // Each position gets a stream of its own.
                    let mut child = Rng(rng.next_u64());
                    self.step(rest, cfg, p, &mut child);
                }
            }
            "height_range" => {
                let y = height(&m["height"], rng, WORLD_MIN_Y);
                self.step(rest, cfg, IVec3::new(p.x, y, p.z), rng);
            }
            "heightmap" => {
                let kind = m["heightmap"].as_str().unwrap_or("MOTION_BLOCKING");
                let q = IVec3::new(p.x, self.level.heightmap(kind, p.x, p.z), p.z);
                self.step(rest, cfg, q, rng);
            }
            "biome" => {
                if self.biomes.contains(&self.g.biome_3d(self.level.base, p)) {
                    self.step(rest, cfg, p, rng);
                }
            }
            "surface_relative_threshold_filter" => {
                let kind = m["heightmap"].as_str().unwrap_or("WORLD_SURFACE_WG");
                let surface = self.level.base.heightmap(kind, p.x, p.z);
                let lo = surface + m["min_inclusive"].as_i64().unwrap_or(i64::from(i32::MIN / 2)) as i32;
                let hi = surface + m["max_inclusive"].as_i64().unwrap_or(i64::from(i32::MAX / 2)) as i32;
                if (lo..=hi).contains(&p.y) {
                    self.step(rest, cfg, p, rng);
                }
            }
            "surface_water_depth_filter" => {
                let col = self.level.base.column(p.x, p.z);
                if (SEA_LEVEL - 1 - col.height).max(0) <= m["max_water_depth"].as_i64().unwrap_or(0) as i32 {
                    self.step(rest, cfg, p, rng);
                }
            }
            _ => {
                let mut out = Vec::new();
                jf::modify(m, self.level, rng, p, &mut out);
                for q in out {
                    self.step(rest, cfg, q, rng);
                }
            }
        }
    }
}

/// A count modifier's count at `p`.
pub(super) fn count_of(ty: &str, m: &Value, p: IVec3, rng: &mut Rng, noise: &Perlin) -> i32 {
    match ty {
        "count" => jf::int(&m["count"], rng),
        "noise_based_count" => {
            let factor = m["noise_factor"].as_f64().unwrap_or(1.0);
            let n = f64::from(noise.noise2((f64::from(p.x) / factor) as f32, (f64::from(p.z) / factor) as f32));
            let offset = m["noise_offset"].as_f64().unwrap_or(0.0);
            ((n + offset) * m["noise_to_count_ratio"].as_f64().unwrap_or(1.0)).ceil() as i32
        }
        _ => {
            let n = noise.noise2(p.x as f32 / 200.0, p.z as f32 / 200.0);
            let level = m["noise_level"].as_f64().unwrap_or(0.0) as f32;
            let k = if n < level { "below_noise" } else { "above_noise" };
            m[k].as_i64().unwrap_or(0) as i32
        }
    }
}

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
    /// R7c: the sulfur caves' strata noise, once a stone block needs it.
    sulfur: Option<Perlin>,
    /// The terrain's blocks already read (2026-11-30 performance work):
    /// features read the same cells again and again (a sculk patch's
    /// veins, ore blobs), and each read of carved terrain runs the cave,
    /// ravine and aquifer tests. This is the terrain under the features'
    /// writes, which never changes, so a remembered block is the block.
    /// Cleared when it reaches [`BASE_READS`] entries.
    reads: FxHashMap<IVec3, Block>,
}

/// Bound on [`Base`]'s memo of terrain reads.
const BASE_READS: usize = 1 << 20;

impl<'g> Base<'g> {
    pub(super) fn new(g: &'g Generator) -> Self {
        Self {
            g,
            carved: Carved::new(g),
            columns: FxHashMap::default(),
            snapshot: None,
            floors: FxHashMap::default(),
            sulfur: None,
            reads: FxHashMap::default(),
        }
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
        if let Some(&b) = self.reads.get(&p) {
            return b;
        }
        let b = self.terrain_block(p);
        if self.reads.len() >= BASE_READS {
            self.reads.clear();
        }
        self.reads.insert(p, b);
        b
    }

    /// The carved terrain and its painted strata at `p`, outside the snapshot.
    fn terrain_block(&mut self, p: IVec3) -> Block {
        let col = self.column(p.x, p.z);
        if p.y > col.height && p.y >= SEA_LEVEL {
            return Block::AIR;
        }
        let b = self.carved.block(p);
        // R7c: the sulfur caves' cinnabar and sulfur strata (surface
        // rules, painted before features), which their spikes grow from.
        if matches!(b, Block::STONE | Block::DEEPSLATE) && self.g.generation >= super::Generation::V5 {
            let g = self.g;
            let noise = self.sulfur.get_or_insert_with(|| g.sulfur_noise());
            if let Some(band) = g.sulfur_band(noise, &col, p) {
                return band;
            }
            // Generation 11: the ice caves' calcite and packed ice.
            if let Some(band) = g.ice_band(&col, p) {
                return band;
            }
        }
        b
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

    fn generation(&self) -> crate::world::terrain::Generation {
        self.base.g.generation
    }
}

/// Java's `HeightProvider`s over the 384 levels from `bottom` up: -64 in the
/// Overworld, and 0 in a flat one (`FlatLevelSource.getMinY`).
pub(super) fn height(v: &Value, rng: &mut Rng, bottom: i32) -> i32 {
    let anchor = |a: &Value| {
        if let Some(y) = a["absolute"].as_i64() {
            y as i32
        } else if let Some(y) = a["above_bottom"].as_i64() {
            bottom + y as i32
        } else if let Some(y) = a["below_top"].as_i64() {
            bottom + WORLD_MAX_Y - WORLD_MIN_Y - 1 - y as i32
        } else {
            0
        }
    };
    let (lo, hi) = (anchor(&v["min_inclusive"]), anchor(&v["max_inclusive"]));
    match jf::bare(v["type"].as_str().unwrap_or("")) {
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
    /// reach the chunk at `base`: this pass's changes of each Java chunk's
    /// decoration (R7c, [`Generator::decoration`]), written where the
    /// chunk still holds the block the change replaced.
    pub(super) fn java_placed_v7(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, pass: Pass, near: &Near) {
        for (_, dec) in near.cave.iter().chain(&near.surface) {
            for (i, c) in dec.changes_in(Stage::Placed(pass), base) {
                if blocks[i] == c.was {
                    blocks[i] = c.now;
                }
            }
        }
    }

    /// The decorations that can change the chunk at `base`.
    pub(super) fn decorations_round(&self, base: IVec3) -> Near {
        let group = |group: Group| {
            let cells = self.decorations_near(base, group);
            let keys: Vec<DecorationKey> = cells.iter().map(|&(cx, cz)| (cx, cz, group)).collect();
            let built = self.decorations.built.get_all(&keys, |(cx, cz, group)| self.build_decoration(cx, cz, group));
            cells.into_iter().zip(built).collect()
        };
        Near { cave: group(Group::Cave), surface: group(Group::Surface) }
    }

    /// R7c: the Java chunks whose `group` decoration can change the chunk
    /// at `base`: across, a placement's 26 blocks and the group's widest
    /// reach; in height, the cave group only below its cave biomes' tops
    /// and the surface group only near the terrain.
    fn decorations_near(&self, base: IVec3, group: Group) -> Vec<(i32, i32)> {
        let reach = 26 + group_reach(group);
        let cells = |a: i32| (a - reach).div_euclid(JAVA_CELL)..=(a + CHUNK_SIZE_I - 1 + reach).div_euclid(JAVA_CELL);
        let mut out = Vec::new();
        for cz in cells(base.z) {
            for cx in cells(base.x) {
                let (lo, hi) = self.java_cell_span_cached(cx, cz, group);
                if base.y + CHUNK_SIZE_I > lo && base.y <= hi {
                    out.push((cx, cz));
                }
            }
        }
        out
    }

    fn java_cell_span_cached(&self, cx: i32, cz: i32, group: Group) -> (i32, i32) {
        self.decorations.spans.get((cx, cz, group), || self.java_cell_span(cx, cz, group))
    }

    /// The heights a Java chunk's `group` decoration can reach (from its
    /// biomes, without running it): the cave group from the bottom of the
    /// world to above its highest cave biome sample, the surface group
    /// round its terrain (ice spikes the furthest up, `rooted_azalea_tree`
    /// and the ice spikes' pillars the furthest down).
    fn java_cell_span(&self, cx: i32, cz: i32, group: Group) -> (i32, i32) {
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        // A custom source can put cave biomes at any height, including
        // a band between two of the built-in generator's samples.
        if group == Group::Cave
            && let Some(biomes) = self.explicit_biomes()
        {
            return if biomes.iter().any(|b| b.is_cave()) { (WORLD_MIN_Y, WORLD_MAX_Y - 1) } else { (lo, hi) };
        }
        for qz in 0..4 {
            for qx in 0..4 {
                let col = self.terrain_column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2);
                match group {
                    // Ice spikes rise 56 over the surface; rooted azalea
                    // trees hang their roots up to 112 under it.
                    Group::Surface => {
                        lo = lo.min(col.height - 112);
                        hi = hi.max(col.height.max(SEA_LEVEL - 1) + 64);
                    }
                    // Large dripstone reaches 64 over its cave.
                    Group::Cave => {
                        let mut y = WORLD_MIN_Y + 4;
                        while y < col.height {
                            if self.cave_biome_in(&col.climate, col.height, y).is_some() {
                                lo = WORLD_MIN_Y;
                                hi = hi.max(y + 8 + 64);
                            }
                            y += 8;
                        }
                    }
                }
            }
        }
        (lo, hi)
    }

    /// R7c: one Java chunk's decoration of `group`, computed once and kept
    /// while chunks round it generate. The surface group's may ask for its
    /// own chunk's cave group (never the reverse).
    pub(super) fn decoration(&self, cx: i32, cz: i32, group: Group) -> Arc<Decoration> {
        self.decorations.built.get((cx, cz, group), || self.build_decoration(cx, cz, group))
    }

    fn build_decoration(&self, cx: i32, cz: i32, group: Group) -> Arc<Decoration> {
        Arc::new(self.decorate_java_chunk(&mut Base::new(self), cx, cz, group))
    }

    /// R7c: Java's decoration of one Java chunk for `group`: its features
    /// in Java's order, each reading the terrain and the blocks the
    /// features before it in this chunk placed (a Java chunk's
    /// `WorldGenRegion`); the surface group's trees run between its
    /// before-trees and vegetal passes. Nothing outside this Java chunk's
    /// features is read, so the result is the same whatever order chunks
    /// generate in.
    pub(super) fn decorate_java_chunk<'g>(&'g self, base: &mut Base<'g>, cx: i32, cz: i32, group: Group) -> Decoration {
        let mut out = Decoration::default();
        let here = self.java_cell_biomes(base, cx, cz);
        let noise = Perlin::new(self.seed ^ SALT);
        let mut level = Overlay::new(base, cx, cz);
        // v1.10 Track 8 (generation 12): the surface group reads the Java
        // chunk's cave decoration under it, so `rooted_azalea_tree` and
        // the surface's features see the lush caves' moss, clay and vines
        // placed before them (Java's one `WorldGenRegion`).
        if group == Group::Surface && self.generation >= super::Generation::V12 {
            let (lo, hi) = self.java_cell_span_cached(cx, cz, Group::Cave);
            if lo <= hi {
                level.seed(&self.decoration(cx, cz, Group::Cave));
            }
        }
        let mut trees_done = group == Group::Cave;
        let mut stage: Option<Stage> = None;
        for (i, entry) in ordered().filter(|(_, e)| group_of(e) == group) {
            if !trees_done && entry.pass == Pass::Vegetal {
                if let Some(s) = stage.take() {
                    level.end_stage(s, &mut out);
                }
                self.place_trees_in_java_chunk(&mut level, cx, cz);
                level.end_stage(Stage::Trees, &mut out);
                out.tops = level.tops.clone();
                trees_done = true;
            }
            let st = Stage::Placed(entry.pass);
            if stage != Some(st)
                && let Some(s) = stage.replace(st)
            {
                level.end_stage(s, &mut out);
            }
            // v1.1 Track 6 (GEN-02c, generation 8): the chunk's ores
            // (`underground_ores`) come between the early steps and the
            // underground decoration.
            if group == Group::Cave
                && self.generation >= super::Generation::V8
                && entry.pass != Pass::Early
                && level.ores.is_none()
            {
                level.start_ores(self.ore_veins(cx, cz));
            }
            let Some((steps, cfg)) = jf::placed_named(entry.name) else { continue };
            let biomes = biomes_of(entry.name);
            if !here.iter().any(|b| biomes.contains(b)) {
                continue;
            }
            let mut rng = Rng(hash3(cx, cz, i as i32, self.seed ^ SALT));
            let origin = IVec3::new(cx * JAVA_CELL, 0, cz * JAVA_CELL);
            let mut run = ChunkRun { g: self, level: &mut level, biomes, noise: &noise };
            run.step(steps, cfg, origin, &mut rng);
        }
        if let Some(s) = stage {
            level.end_stage(s, &mut out);
        }
        if !trees_done {
            self.place_trees_in_java_chunk(&mut level, cx, cz);
            level.end_stage(Stage::Trees, &mut out);
            out.tops = level.tops.clone();
        }
        out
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
        for (i, entry) in ordered().filter(|(_, e)| e.pass == pass && wanted(e.name)) {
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
        if let Some(biomes) = self.explicit_biomes() {
            // Just a prefilter. Every feature checks its origin and has
            // an independent random stream. Sparse probes would miss
            // zoomed edges, and lists can even put a forest underground.
            return biomes.iter().copied().collect();
        }
        let mut out = FxHashSet::default();
        for qz in 0..4 {
            for qx in 0..4 {
                let col = base.column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2);
                out.insert(col.biome);
                let mut y = WORLD_MIN_Y + 4;
                while y < col.height {
                    if let Some(b) = self.cave_biome_in(&col.climate, col.height, y) {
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
        if let Some(source) = self.biome_source {
            return source.block(self, p);
        }
        let col = base.column(p.x, p.z);
        self.cave_biome_in(&col.climate, col.height, p.y).unwrap_or(col.biome)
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
        let ty = jf::bare(m["type"].as_str().unwrap_or(""));
        let has_height = |s: &[Value]| {
            s.iter().any(|m| matches!(jf::bare(m["type"].as_str().unwrap_or("")), "height_range" | "heightmap"))
        };
        // Positions a step can still move by (in_square: 15, offsets: 10).
        let slack = 26;
        match ty {
            "count" | "noise_based_count" | "noise_threshold_count" => {
                let n = count_of(ty, m, p, rng, self.noise);
                for _ in 0..n.max(0) {
                    // Each position gets a stream of its own.
                    let mut child = Rng(rng.next_u64());
                    if self.near(p, slack) {
                        self.step(rest, cfg, p, &mut child);
                    }
                }
            }
            "height_range" => {
                let y = height(&m["height"], rng, WORLD_MIN_Y);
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

    /// v1.1 Track 6 (GEN-02c): Java's `underground_ores` (step 6) runs
    /// before a chunk's `underground_decoration` (sculk, dripstone; step 7)
    /// and its cave biomes' vegetation (step 9), which so meet the chunk's
    /// ores. Generation 8's cave features read each cell as the chunk's ore
    /// layer leaves it (`ChunkVeins`, over the terrain and the early
    /// features): where a vein holds an ore, the first change there
    /// replaced that ore, never the stone under it. Generation 7's features
    /// read the stone, and in the deep dark its sculk takes ores' cells.
    #[test]
    fn generation_8_cave_features_see_their_chunks_ores() {
        use crate::world::redstone_order::DIRECTIONS;
        let v7 = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let v8 = Generator::with_generation(42, Dimension::Overworld, Generation::V8);
        let at = v8.nearest_biome(IVec2::ZERO, Biome::DeepDark, 20_000).expect("a deep dark");
        let (cx, cz) = (at.x.div_euclid(JAVA_CELL), at.z.div_euclid(JAVA_CELL));
        // Changes at cells a vein holds: generation 7's taking the stone,
        // generation 8's (all taking the ore).
        let (mut v7_over_stone, mut v8_at_ores) = (0, 0);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let (x, z) = (cx + dx, cz + dz);
                let ores = v8.ore_veins(x, z);
                for (g, gen8) in [(&v7, false), (&v8, true)] {
                    let dec = g.decoration(x, z, Group::Cave);
                    let mut base = Base::new(g);
                    let early: FxHashMap<IVec3, Block> =
                        dec.changes(Stage::Placed(Pass::Early)).map(|c| (c.p, c.now)).collect();
                    let mut seen = FxHashSet::default();
                    for pass in [Pass::Underground, Pass::CaveVegetal] {
                        for c in dec.changes(Stage::Placed(pass)) {
                            if !seen.insert(c.p) {
                                continue;
                            }
                            let pre = early.get(&c.p).copied().unwrap_or_else(|| base.block(c.p));
                            let ore = ores.at(c.p, pre, || {
                                DIRECTIONS.iter().any(|&d| {
                                    early.get(&(c.p + d)).copied().unwrap_or_else(|| base.block(c.p + d)) == Block::AIR
                                })
                            });
                            if ore == pre {
                                continue;
                            }
                            if gen8 {
                                assert_eq!(c.was, ore, "generation 8's {pass:?} change at {} read the ore", c.p);
                                v8_at_ores += 1;
                            } else if c.was == pre {
                                v7_over_stone += 1;
                            }
                        }
                    }
                }
            }
        }
        eprintln!(
            "deep dark at {at}: generation 7 over ores' stone {v7_over_stone}, generation 8 at ores {v8_at_ores}"
        );
        assert!(v7_over_stone > 0, "generation 7's sculk took ores for stone");
        assert!(v8_at_ores < v7_over_stone, "generation 8's leave the ores");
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

/// R7c: features in one Java chunk see the ones before them, and chunks
/// don't depend on the order they generate in.
#[cfg(test)]
mod order_tests {
    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::{Dimension, Generation};
    use glam::IVec2;

    #[test]
    fn later_features_count_water_in_leaves_starting_with_generation_13() {
        let p = IVec3::new(8, 230, 8);
        for generation in [Generation::V12, Generation::V13] {
            let g = Generator::with_generation(42, Dimension::Overworld, generation);
            let mut base = Base::new(&g);
            let mut view = Overlay::new(&mut base, 0, 0);
            let ground = view.ground_top(p.x, p.z);
            assert!(ground < p.y);
            view.set(p, Block::LEAVES);
            assert_eq!(view.ground_top(p.x, p.z), ground);
            assert_eq!(view.heightmap("MOTION_BLOCKING", p.x, p.z), p.y + 1);
            if generation == Generation::V13 {
                assert_eq!(view.tops[&(p.x, p.z)], (WORLD_MIN_Y, p.y + 1));
            }
            view.set(p, Block::LEAVES.with_water(true));
            assert_eq!(view.ground_top(p.x, p.z), if generation == Generation::V12 { ground } else { p.y + 1 });
        }
    }

    /// In one Java chunk's decoration a feature sees the blocks the ones
    /// before it placed: an oak whose trunk would run into a forest rock an
    /// earlier feature left (`getMaxFreeTreeHeight`) isn't placed, and its
    /// leaves never replace an earlier tree's logs; without them it grows.
    #[test]
    fn a_java_chunks_later_features_see_its_earlier_ones() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let oak = jf::configured_named("oak").expect("oak");
        let p = IVec3::new(8, 200, 8);
        let mut base = Base::new(&g);
        let mut level = Overlay::new(&mut base, 0, 0);
        level.set(p + IVec3::Y * 2, Block::MOSSY_COBBLESTONE);
        assert!(!jf::place(oak, &mut level, &mut Rng(2), p), "the oak meets the rock");
        let mut base = Base::new(&g);
        let mut alone = Overlay::new(&mut base, 0, 0);
        assert!(jf::place(oak, &mut alone, &mut Rng(2), p), "alone it grows");
        // A second oak's leaves leave the first one's logs alone.
        let first: Vec<IVec3> = alone.now.iter().filter(|(_, b)| b.is_log()).map(|(&q, _)| q).collect();
        assert!(jf::place(oak, &mut alone, &mut Rng(3), p + IVec3::new(2, 0, 1)));
        assert!(first.iter().all(|&q| alone.get(q).is_log()));
        // The heightmaps follow what the chunk placed (Java's follow every
        // `setBlock`), but for the `_WG` ones fixed before features.
        let top = alone.heightmap("MOTION_BLOCKING", p.x, p.z);
        assert!(top > p.y + 3, "{top}");
        assert!(alone.heightmap("WORLD_SURFACE_WG", p.x, p.z) < p.y);
    }

    /// Generation 7's sulfur caves hold Java's speleothem spikes, and
    /// ceiling vines hang in its lush caves.
    #[test]
    fn generation_7_places_sulfur_spikes_and_ceiling_vines() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let count = |biome: Biome, pred: &dyn Fn(Block) -> bool| {
            let at = g.nearest_biome(IVec2::ZERO, biome, 20_000).expect("biome");
            // The 2 × 2 × 2 chunks round the spot, as R7b's test takes them.
            let c = crate::world::chunk::chunk_of(at - IVec3::splat(CHUNK_SIZE_I / 2));
            let mut n = 0;
            for i in 0..8 {
                let data = g.generate(c + IVec3::new(i & 1, (i >> 1) & 1, (i >> 2) & 1));
                for j in 0..CHUNK_VOLUME {
                    if pred(data.get(j % 32, j / 1024, j / 32 % 32)) {
                        n += 1;
                    }
                }
            }
            n
        };
        let spikes = count(Biome::SulfurCaves, &|b| crate::world::gen5_blocks::spike_of(b.canonical()).is_some());
        let vines = count(Biome::LushCaves, &|b| b == crate::world::overworld_blocks::CEILING_VINE);
        let walls = count(Biome::LushCaves, &|b| crate::world::overworld_blocks::vine_wall(b).is_some());
        eprintln!("sulfur caves: {spikes} spikes; lush caves: {vines} ceiling vines, {walls} wall vines");
        assert!(spikes > 0, "sulfur spikes");
        assert!(vines > 0, "ceiling vines");
    }

    /// A forest's and a lush cave's chunks are the same whichever order
    /// they generate in, and whichever generator (cache) makes them.
    #[test]
    fn chunks_dont_depend_on_generation_order() {
        let a = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        let b = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        for biome in [Biome::DarkForest, Biome::LushCaves] {
            let at = a.nearest_biome(IVec2::ZERO, biome, 20_000).expect("biome");
            let y = if biome == Biome::LushCaves { at.y } else { a.terrain_column(at.x, at.z).height };
            let c = crate::world::chunk::chunk_of(IVec3::new(at.x, y, at.z));
            let cubes: Vec<IVec3> =
                (0..8).map(|i| c + IVec3::new(i & 1, (i >> 1) & 1, (i >> 2) & 1) - IVec3::new(0, 1, 0)).collect();
            let forward: Vec<(IVec3, ChunkData)> = cubes.iter().map(|&q| (q, a.generate(q))).collect();
            for (q, data) in forward.iter().rev() {
                let again = b.generate(*q);
                for i in 0..CHUNK_VOLUME {
                    let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                    assert_eq!(data.get(x, y, z), again.get(x, y, z), "{} {q} {x} {y} {z}", biome.name());
                }
            }
        }
    }
}

/// R7c: capture poses (run with `--ignored --nocapture`): the nearest
/// sulfur caves and lush caves, scored for their spikes and ceiling vines,
/// and cameras over a dappled forest and a dark forest.
#[cfg(test)]
mod r7c_capture_places {
    use super::*;
    use crate::world::chunk::chunk_of;
    use crate::world::terrain::{Dimension, Generation};
    use glam::IVec2;

    #[test]
    #[ignore]
    fn print_r7c_capture_places() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        for biome in [Biome::SulfurCaves, Biome::LushCaves] {
            let at = g.nearest_biome(IVec2::ZERO, biome, 20_000).expect("cave biome");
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
                crate::world::gen5_blocks::spike_of(b.canonical()).is_some()
                    || b == crate::world::overworld_blocks::CEILING_VINE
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
                        let mut score = 0;
                        for dz in 1..=14 {
                            for dy in -4..=4 {
                                for dx in -5..=5 {
                                    let b = get(p + IVec3::new(dx, dy - dz / 4, -dz));
                                    if b == Block::AIR {
                                        score += 1;
                                    } else if feature(b) {
                                        score += 10;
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
            println!("{}: score {} pose {},{},{},180,-5", biome.name(), best.0, p.x, p.y, p.z);
        }
        for biome in [Biome::DappledForest, Biome::DarkForest] {
            if let Some(p) = g.nearest_biome(IVec2::ZERO, biome, 20_000) {
                let h = g.terrain_column(p.x, p.z).height.max(SEA_LEVEL);
                println!("{}: {} {} {}  pose {},{},{},180,-35", biome.name(), p.x, h, p.z, p.x, h + 22, p.z + 30);
            }
            // The spot of the most of it in sight: of a few nearest spots
            // from origins round spawn, the one whose 64-block square north
            // of the camera is most of this biome.
            let mut best = (0, IVec3::ZERO);
            for i in 0..16 {
                let from = IVec2::new((i % 4) * 1536 - 2304, (i / 4) * 1536 - 2304);
                let Some(p) = g.nearest_biome(from, biome, 3_000) else { continue };
                for (ox, oz) in [(0, 0), (24, 0), (-24, 0), (0, 24), (0, -24), (24, 24), (-24, -24)] {
                    let c = IVec3::new(p.x + ox, 0, p.z + oz);
                    let n = (0..8)
                        .flat_map(|a| (0..8).map(move |b| (a, b)))
                        .filter(|&(a, b)| g.terrain_column(c.x - 28 + a * 8, c.z - 56 + b * 8).biome == biome)
                        .count();
                    if n > best.0 {
                        best = (n, c);
                    }
                }
            }
            let c = best.1;
            let h = g.terrain_column(c.x, c.z).height.max(SEA_LEVEL);
            println!("{} (most in sight, {}/64): pose {},{},{},180,-30", biome.name(), best.0, c.x, h + 18, c.z);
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
