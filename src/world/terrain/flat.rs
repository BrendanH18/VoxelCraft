//! v1.14 Track 14: a Superflat world's land (Java 26.4.1 `FlatLevelSource`
//! and `FlatLevelGeneratorSettings`).
//!
//! The Overworld is its layers from the bottom of the world up, the same in
//! every column. There is no noise, so no caves, aquifers or surface rules,
//! and everything other code asks the generator (a column's height, its
//! biome, the ground a structure stands on) has one answer, kept in
//! [`Flat`].
//!
//! `adjustGenerationSettings` takes the layers `MOTION_BLOCKING` doesn't see
//! (a snow layer, carpets, plants) out of the land and lays them after the
//! last feature, where there is still air: structures stand on the ground
//! under them, and no height counts them.
//!
//! A chunk is made in Java's order: the layers, the lakes and geodes, the
//! structures, then the biome's other features ([`features`]) and last the
//! layers left out. A world without features skips the caches those need and
//! is laid out in a few microseconds a chunk.

use std::sync::{Arc, OnceLock};

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;

use super::{ChunkColumns, Column, Generator, StructureColumn, W};
use crate::world::biome::{Biome, Climate};
use crate::world::block::Block;
use crate::world::chunk::{
    CHUNK_SIZE, CHUNK_SIZE_I, CHUNK_VOLUME, ChunkData, WORLD_MAX_Y, WORLD_MIN_Y, chunk_of, index, local_of,
};
use crate::world::gen_cache::GenCache;
use crate::world::overworld_blocks as ob;
use crate::world::precipitation::{blocks_motion, motion_blocking};
use crate::world::terrain::Dimension;
use crate::world::world_type::{FlatSettings, WorldOptions};

mod features;
mod foreign;
#[cfg(test)]
mod foreign_tests;
mod overlay;
#[cfg(test)]
mod tests;

use features::{Decoration, Feature, JAVA_CHUNK, Pass};

/// Chunks in a column.
const ROWS: usize = ((WORLD_MAX_Y - WORLD_MIN_Y) / CHUNK_SIZE_I) as usize;
const AREA: usize = CHUNK_SIZE * CHUNK_SIZE;
/// Java chunks whose decorations are kept: more than the ring of columns
/// being loaded round a wide view needs.
const DECORATIONS: usize = 1024;
/// Chunk columns kept as the structures leave them, which the decorations of
/// the columns round them read.
const GROUNDS: usize = 256;
/// Finished columns kept while their twelve chunks are asked for.
const FINISHED: usize = 64;

/// What a flat Overworld is made of.
pub(in crate::world) struct Flat {
    /// The land's blocks from the bottom of the world up, air where a layer
    /// waits for the end.
    layers: Box<[Block]>,
    /// The layers laid last, only into air: height and block.
    late: Box<[(i32, Block)]>,
    /// The highest block of `#blocks_motion_in_heightmap` (`OCEAN_FLOOR_WG`
    /// less one) and of anything (`WORLD_SURFACE_WG` less one), one under
    /// the world where there is none.
    ground: i32,
    surface: i32,
    /// `getSpawnHeight`: over every layer, air and late ones too.
    spawn_height: i32,
    biome: Biome,
    early_features: Vec<Feature>,
    late_features: Vec<Feature>,
    /// `freeze_top_layer`, which runs over a whole column at the end.
    freezes: bool,
    /// Whether one of its features has to see what the chunks round its own
    /// were given ([`foreign::grown_before`]).
    looks_beside: bool,
    columns: Arc<ChunkColumns>,
    early: GenCache<IVec2, Arc<Decoration>>,
    decorated: GenCache<IVec2, Arc<Decoration>>,
    grounds: GenCache<IVec2, Arc<GroundColumn>>,
    finished: GenCache<IVec2, Arc<Finished>>,
    /// The world's spawn point, once asked for.
    spawn: OnceLock<IVec3>,
}

/// A chunk column with its structures, before the features after them.
struct GroundColumn {
    chunks: [ChunkData; ROWS],
    /// The highest block of each block column.
    tops: Box<[i16; AREA]>,
}

impl GroundColumn {
    /// The block at chunk-local `x`, `z` and world height `y`.
    fn get(&self, x: usize, y: i32, z: usize) -> Block {
        let up = (y - WORLD_MIN_Y) as usize;
        self.chunks[up / CHUNK_SIZE].get(x, up % CHUNK_SIZE, z)
    }
}

/// A chunk column with everything in it, and the fluids that start flowing.
struct Finished {
    chunks: [ChunkData; ROWS],
    ticks: Vec<IVec3>,
}

impl Flat {
    /// The land of `options`' Overworld, if it is a flat one.
    pub(super) fn of(options: &WorldOptions, dimension: Dimension) -> Option<Self> {
        (dimension == Dimension::Overworld).then(|| options.flat(dimension)).flatten().map(Self::new)
    }

    fn new(settings: &FlatSettings) -> Self {
        let mut late = Vec::new();
        // `fillFromNoise` stops at the build height.
        let mut layers: Vec<Block> = settings.blocks().take((WORLD_MAX_Y - WORLD_MIN_Y) as usize).collect();
        let spawn_height = WORLD_MIN_Y + layers.len() as i32;
        for (y, b) in (WORLD_MIN_Y..).zip(&mut layers) {
            if *b != Block::AIR && !motion_blocking(*b) {
                late.push((y, std::mem::replace(b, Block::AIR)));
            }
        }
        let top = |found: fn(Block) -> bool| {
            layers.iter().rposition(|&b| found(b)).map_or(WORLD_MIN_Y - 1, |i| WORLD_MIN_Y + i as i32)
        };
        let (ground, surface) = (top(blocks_motion), top(|b| b != Block::AIR));
        let biome = settings.biome.overworld().unwrap_or(Biome::Plains);
        // Java's flat land never freezes by itself: only the feature does it.
        let column = Column { height: ground, biome, frozen: false, climate: Climate::default() };
        let (features, freezes) = features::of(settings);
        let looks_beside = features.iter().any(Feature::looks_beside);
        let (early_features, late_features) = features.into_iter().partition(|f| f.pass() == Pass::Early);
        Self {
            layers: layers.into(),
            late: late.into(),
            ground,
            surface,
            spawn_height,
            biome,
            early_features,
            late_features,
            freezes,
            looks_beside,
            columns: Arc::new(ChunkColumns { cols: [[column; W]; W], max_h: ground, min_h: ground, relief: None }),
            early: GenCache::new(DECORATIONS),
            decorated: GenCache::new(DECORATIONS),
            grounds: GenCache::new(GROUNDS),
            finished: GenCache::new(FINISHED),
            spawn: OnceLock::new(),
        }
    }

    /// The land's block at height `y`.
    pub(super) fn layer(&self, y: i32) -> Block {
        usize::try_from(y - WORLD_MIN_Y).ok().and_then(|i| self.layers.get(i)).copied().unwrap_or(Block::AIR)
    }

    pub(super) fn column(&self) -> Column {
        *self.columns.at(0, 0)
    }

    pub(super) fn columns(&self) -> Arc<ChunkColumns> {
        Arc::clone(&self.columns)
    }

    /// The height of the land's highest block, fluids included.
    pub(super) fn surface(&self) -> i32 {
        self.surface
    }

    /// The block plants and trees stand on.
    pub(super) fn ground_block(&self) -> Block {
        self.layer(self.ground)
    }

    /// `getBaseColumn`.
    pub(super) fn structure_column(&self) -> StructureColumn {
        StructureColumn { min_y: WORLD_MIN_Y, blocks: self.layers.to_vec() }
    }

    /// The highest block under `y` that is neither air nor a fluid, or the
    /// bottom of the world less `under`.
    pub(super) fn solid_below(&self, y: i32, under: i32) -> i32 {
        (WORLD_MIN_Y..y)
            .rev()
            .find(|&y| !matches!(self.layer(y), Block::AIR | Block::WATER | Block::LAVA))
            .unwrap_or(WORLD_MIN_Y - under)
    }

    /// The one block the layers put in the 32 levels from `y`, if so.
    fn uniform(&self, y: i32) -> Option<Block> {
        let first = self.layer(y);
        (y + 1..y + CHUNK_SIZE_I).all(|y| self.layer(y) == first).then_some(first)
    }

    fn has_features(&self) -> bool {
        self.freezes || !self.late_features.is_empty()
    }
}

/// The chunks of the four Java chunks across and along whose features can
/// reach chunk column `column`: a feature writes no further than one Java
/// chunk from its own (`WorldGenRegion.ensureCanWrite`).
fn java_chunks_near(column: IVec2) -> [IVec2; 16] {
    std::array::from_fn(|i| column * 2 - 1 + IVec2::new(i as i32 % 4, i as i32 / 4))
}

fn row_of(y: i32) -> usize {
    ((y - WORLD_MIN_Y) / CHUNK_SIZE_I) as usize
}

fn row_y(row: usize) -> i32 {
    WORLD_MIN_Y + row as i32 * CHUNK_SIZE_I
}

impl Generator {
    /// Superflat's chunk: whole, or for the structures that look at the land
    /// first, without ruined portals, what comes after them and buried
    /// treasure ([`Generator::portal_terrain`], [`Generator::treasure_terrain`]).
    pub(super) fn flat_chunk(&self, flat: &Flat, cpos: IVec3, portals: bool, treasure: bool) -> ChunkData {
        if !Dimension::Overworld.chunk_rows().contains(&cpos.y) {
            return ChunkData::Uniform(Block::AIR);
        }
        if !portals || !treasure {
            return self.flat_ground(flat, cpos, portals, treasure);
        }
        if flat.has_features() {
            return self.flat_finished(flat, IVec2::new(cpos.x, cpos.z)).chunks[row_of(cpos.y * CHUNK_SIZE_I)].clone();
        }
        let chunk = self.flat_ground(flat, cpos, true, true);
        let base = cpos.y * CHUNK_SIZE_I;
        if !flat.late.iter().any(|(y, _)| (base..base + CHUNK_SIZE_I).contains(y)) {
            return chunk;
        }
        let mut blocks = dense(&chunk);
        lay_late(&mut blocks, base, &flat.late);
        ChunkData::from_dense(blocks)
    }

    /// The layers with the lakes and geodes in them and the structures.
    fn flat_ground(&self, flat: &Flat, cpos: IVec3, portals: bool, treasure: bool) -> ChunkData {
        let base = cpos * CHUNK_SIZE_I;
        let empty = self.structures.iter().next().is_none();
        if empty
            && flat.early_features.is_empty()
            && let Some(b) = flat.uniform(base.y)
        {
            return ChunkData::Uniform(b);
        }
        let mut blocks = ChunkData::new_dense(Block::AIR);
        for (y, level) in blocks.as_chunks_mut::<AREA>().0.iter_mut().enumerate() {
            let b = flat.layer(base.y + y as i32);
            if b != Block::AIR {
                level.fill(b);
            }
        }
        if !flat.early_features.is_empty() {
            let near = java_chunks_near(IVec2::new(cpos.x, cpos.z));
            let built = flat.early.get_all(&near, |c| Arc::new(self.decorate_flat(flat, c, Pass::Early)));
            for (chunk, decoration) in near.iter().zip(&built) {
                for c in decoration.changes() {
                    let l = c.at(*chunk) - base;
                    if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                        let i = index(l.x as usize, l.y as usize, l.z as usize);
                        if blocks[i] == c.was {
                            blocks[i] = c.now;
                        }
                    }
                }
            }
        }
        if !empty {
            // `ChunkGenerator.getWritableArea`: no structure changes the
            // lowest level of the world.
            let floor = (base.y == WORLD_MIN_Y).then(|| blocks[..AREA].to_vec());
            self.flat_structures(&mut blocks, base, portals, treasure);
            if let Some(floor) = floor {
                blocks[..AREA].copy_from_slice(&floor);
            }
        }
        ChunkData::from_dense(blocks)
    }

    /// Every structure in the chunk at `base`, by the decoration step it
    /// belongs to: underground, on the surface, strongholds and ancient
    /// cities. Each asks whether the world has it.
    fn flat_structures(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, portals: bool, treasure: bool) {
        self.mineshafts.paint(self, blocks, base);
        self.trail_ruins.paint(self, blocks, base);
        self.trial_chambers.paint(self, blocks, base);
        self.villages.paint(self, blocks, base);
        self.temples.paint(self, blocks, base);
        self.paint_foreign_surface(blocks, base);
        if portals {
            self.ruined_portals.paint(self, blocks, base);
            self.paint_foreign_underground(blocks, base);
        }
        self.strongholds.paint(self, blocks, base);
        self.ancient_cities.paint(self, blocks, base);
        if treasure {
            self.buried_treasure.paint(self, blocks, base);
        }
    }

    fn flat_ground_column(&self, flat: &Flat, column: IVec2) -> Arc<GroundColumn> {
        flat.grounds.get(column, || {
            let chunks: [ChunkData; ROWS] = std::array::from_fn(|row| {
                let cpos = IVec3::new(column.x, row_y(row) / CHUNK_SIZE_I, column.y);
                self.flat_ground(flat, cpos, true, true)
            });
            let mut tops = Box::new([(WORLD_MIN_Y - 1) as i16; AREA]);
            for (i, top) in tops.iter_mut().enumerate() {
                let (x, z) = (i % CHUNK_SIZE, i / CHUNK_SIZE);
                for (row, chunk) in chunks.iter().enumerate().rev() {
                    if matches!(chunk, ChunkData::Uniform(Block::AIR)) {
                        continue;
                    }
                    if let Some(y) = (0..CHUNK_SIZE).rev().find(|&y| chunk.get(x, y, z) != Block::AIR) {
                        *top = (row_y(row) + y as i32) as i16;
                        break;
                    }
                }
            }
            Arc::new(GroundColumn { chunks, tops })
        })
    }

    /// The column with the features of every Java chunk that reaches it, in
    /// the order of their steps, snow and ice, and the late layers.
    fn flat_finished(&self, flat: &Flat, column: IVec2) -> Arc<Finished> {
        flat.finished.get(column, || {
            let near = java_chunks_near(column);
            let built = flat.decorated.get_all(&near, |c| Arc::new(self.decorate_flat(flat, c, Pass::Late)));
            let mut canvas = Canvas::new(self.flat_ground_column(flat, column));
            let base = IVec3::new(column.x, 0, column.y) * CHUNK_SIZE_I;
            for step in Pass::Late.steps() {
                for (chunk, decoration) in near.iter().zip(&built) {
                    for c in decoration.step(step) {
                        let p = c.at(*chunk) - base;
                        if (0..CHUNK_SIZE_I).contains(&p.x) && (0..CHUNK_SIZE_I).contains(&p.z) {
                            canvas.change(p, c.was, c.now);
                            if c.stands() {
                                canvas.standing.push(p);
                            }
                            if c.hangs() {
                                canvas.hanging.push(p);
                            }
                        }
                    }
                }
            }
            canvas.drop_unsupported();
            canvas.mend_double_plants();
            canvas.drop_unhung(|p| self.flat_beside(flat, base + p));
            canvas.mend_tips();
            if flat.freezes {
                canvas.freeze(self, flat.biome);
            }
            let inside = |p: &&IVec3| {
                let c = chunk_of(**p);
                (c.x, c.z) == (column.x, column.y)
            };
            // The early features' fluids start with the rest of the column.
            let early = if flat.early_features.is_empty() {
                Vec::new()
            } else {
                flat.early.get_all(&near, |c| Arc::new(self.decorate_flat(flat, c, Pass::Early)))
            };
            let ticks = built.iter().chain(&early).flat_map(|d| &d.ticks).filter(inside).copied().collect();
            Arc::new(Finished { chunks: canvas.finish(&flat.late), ticks })
        })
    }

    /// The block at `p`, of a column beside one being finished, with that
    /// column's features in it.
    fn flat_beside(&self, flat: &Flat, p: IVec3) -> Block {
        let own = IVec2::new(p.x.div_euclid(JAVA_CHUNK), p.z.div_euclid(JAVA_CHUNK));
        let near: [IVec2; 9] = std::array::from_fn(|i| own - 1 + IVec2::new(i as i32 % 3, i as i32 / 3));
        let built = flat.decorated.get_all(&near, |c| Arc::new(self.decorate_flat(flat, c, Pass::Late)));
        let (c, l) = (chunk_of(p), local_of(p));
        let mut here = self.flat_ground_column(flat, IVec2::new(c.x, c.z)).get(l.x as usize, p.y, l.z as usize);
        for step in Pass::Late.steps() {
            for (chunk, decoration) in near.iter().zip(&built) {
                for c in decoration.step(step) {
                    if c.at(*chunk) == p && fits(here, c.was, c.now) {
                        here = c.now;
                    }
                }
            }
        }
        here
    }

    /// Whether water freezes and snow lies at height `y` of `biome`
    /// (`Biome.coldEnoughToSnow`): it cools from [`Generator::snow_level`]
    /// up, which in a flat world is near its bottom.
    fn cold_at(&self, biome: Biome, y: i32) -> bool {
        biome.temperature() - (y - self.snow_level()).max(0) as f32 * 0.05 / 40.0 < 0.15
    }

    /// Where fluids of a flat world's chunk start to flow: its springs, what
    /// stands beside a geode's crack, and the fountains of strongholds.
    pub(in crate::world) fn flat_ticks(&self, cpos: IVec3) -> Vec<IVec3> {
        let Some(flat) = self.flat.as_ref() else { return Vec::new() };
        let mut ticks = self.strongholds.fountains(self, cpos);
        if flat.has_features() {
            let column = self.flat_finished(flat, IVec2::new(cpos.x, cpos.z));
            ticks.extend(column.ticks.iter().filter(|p| chunk_of(**p) == cpos));
        } else if !flat.early_features.is_empty() {
            let near = java_chunks_near(IVec2::new(cpos.x, cpos.z));
            let built = flat.early.get_all(&near, |c| Arc::new(self.decorate_flat(flat, c, Pass::Early)));
            ticks.extend(built.iter().flat_map(|d| &d.ticks).filter(|p| chunk_of(**p) == cpos));
        }
        ticks
    }

    /// `MinecraftServer.setInitialSpawn`: the first Java chunk of a spiral of
    /// eleven round the origin with ground to stand on
    /// (`PlayerSpawnFinder.getSpawnPosInChunk`), else the middle of the first
    /// at `getSpawnHeight`, in the air.
    pub(super) fn flat_spawn(&self, flat: &Flat) -> IVec3 {
        *flat.spawn.get_or_init(|| {
            let land = Land { g: self, chunks: Default::default() };
            let (mut at, mut step) = (IVec2::ZERO, IVec2::new(0, -1));
            for _ in 0..11 * 11 {
                if at.abs().max_element() <= 5 {
                    for x in 0..16 {
                        for z in 0..16 {
                            if let Some(p) = land.spawn_in(at.x * 16 + x, at.y * 16 + z) {
                                return p;
                            }
                        }
                    }
                }
                let turns = at.x == at.y || at.x < 0 && at.x == -at.y || at.x > 0 && at.x == 1 - at.y;
                if turns {
                    step = IVec2::new(-step.y, step.x);
                }
                at += step;
            }
            IVec3::new(8, flat.spawn_height, 8)
        })
    }
}

/// The generated land, read where the search for a spawn point needs it.
struct Land<'g> {
    g: &'g Generator,
    chunks: std::cell::RefCell<FxHashMap<IVec3, ChunkData>>,
}

impl crate::physics::BlockSource for Land<'_> {
    fn block(&self, p: IVec3) -> Option<Block> {
        if !Dimension::Overworld.contains_y(p.y) {
            return Some(Block::AIR);
        }
        let c = chunk_of(p);
        let mut chunks = self.chunks.borrow_mut();
        let chunk = chunks.entry(c).or_insert_with(|| self.g.generate(c));
        let l = local_of(p);
        Some(chunk.get(l.x as usize, l.y as usize, l.z as usize))
    }
}

impl Land<'_> {
    /// `PlayerSpawnFinder.getLevelRespawnPos`.
    fn spawn_in(&self, x: i32, z: i32) -> Option<IVec3> {
        let get = |y| crate::physics::BlockSource::block(self, IVec3::new(x, y, z)).unwrap_or(Block::AIR);
        let top = |from: i32, found: fn(Block) -> bool| (WORLD_MIN_Y..=from).rev().find(|&y| found(get(y)));
        let surface = top(WORLD_MAX_Y - 1, |b| b != Block::AIR)?;
        let blocking = top(surface, motion_blocking)?;
        // Water over the ground: `WORLD_SURFACE` is no higher than what
        // blocks motion, and higher than the floor.
        if surface <= blocking && top(surface, blocks_motion).is_none_or(|floor| surface > floor) {
            return None;
        }
        crate::world::spawn_finder::column_spawn(self, x, z, blocking, WORLD_MIN_Y)
    }
}

/// A chunk's blocks in full.
fn dense(chunk: &ChunkData) -> Box<[Block; CHUNK_VOLUME]> {
    let mut blocks = ChunkData::new_dense(Block::AIR);
    chunk.copy_row(0, &mut blocks[..]);
    blocks
}

/// `FillLayerFeature`: each late layer goes where there is still air.
fn lay_late(blocks: &mut [Block; CHUNK_VOLUME], base_y: i32, late: &[(i32, Block)]) {
    for &(y, b) in late {
        if let Ok(up) = usize::try_from(y - base_y)
            && up < CHUNK_SIZE
        {
            for slot in &mut blocks[up * AREA..(up + 1) * AREA] {
                if *slot == Block::AIR {
                    *slot = b;
                }
            }
        }
    }
}

/// A part of a plant with a tip that grows on, as its tip, and the way it
/// grows.
fn growing(b: Block) -> Option<(Block, IVec3)> {
    use crate::world::nether_biome_blocks::Vine;
    use crate::world::plant_ages::{is_cave_vines, is_kelp};
    if let Some((vine, _)) = Vine::of(b) {
        return Some((vine.head(0), vine.grows()));
    }
    match b {
        b if is_kelp(b) => Some((ob::KELP, IVec3::Y)),
        b if is_cave_vines(b) => Some((ob::CAVE_VINES, IVec3::NEG_Y)),
        ob::PALE_HANGING_MOSS | ob::PALE_HANGING_MOSS_TIP => Some((ob::PALE_HANGING_MOSS_TIP, IVec3::NEG_Y)),
        _ => None,
    }
}

/// `b` as the tip of its plant or as what comes before it, if it isn't yet.
/// A new tip is of age 0: Java's is of a random one, which only says how
/// much longer it grows.
fn with_tip(b: Block, tip: bool) -> Option<Block> {
    use crate::world::nether_biome_blocks::Vine;
    use crate::world::plant_ages::{Head, has_berries, head, is_cave_vines};
    if let Some((vine, age)) = Vine::of(b) {
        return (age.is_some() != tip).then(|| if tip { vine.head(0) } else { vine.plant() });
    }
    match (head(b), tip) {
        (Some((kind, _)), false) => Some(kind.body()),
        (Some(_), true) => None,
        (None, tip) if matches!(b, ob::PALE_HANGING_MOSS | ob::PALE_HANGING_MOSS_TIP) => {
            let wanted = if tip { ob::PALE_HANGING_MOSS_TIP } else { ob::PALE_HANGING_MOSS };
            (b != wanted).then_some(wanted)
        }
        (None, true) if is_cave_vines(b) => Some(Head::CaveVines { berries: has_berries(b) }.at(0)),
        (None, true) => Some(ob::KELP),
        (None, false) => None,
    }
}

/// Whether a feature's change of `was` to `now` goes in where there is `here`.
/// Each Java chunk's features saw only their own, so where two met the later
/// one goes in only if Java's would have: a trunk through leaves, anything
/// but a plant over plants, ore in the rock another vein left, ancient debris
/// in the basalt and blackstone the Nether's blobs leave.
fn fits(here: Block, was: Block, now: Block) -> bool {
    use crate::world::java_feature::in_tag;
    let open = || here == Block::AIR || here.is_replaceable() && !here.is_fluid();
    let rock = |b: Block| in_tag("base_stone_overworld", b);
    here == was
        || (now.is_log() || now.is_leaves() || now.is_opaque()) && open()
        || (here.is_leaves() && now.is_log())
        || (rock(here) && rock(was))
        || (now == Block::ANCIENT_DEBRIS && in_tag("base_stone_nether", here))
}

/// A column being finished: the ground, and the chunks features changed.
/// Positions are local across and along, and world heights up.
struct Canvas {
    ground: Arc<GroundColumn>,
    changed: [Option<Box<[Block; CHUNK_VOLUME]>>; ROWS],
    tops: Box<[i16; AREA]>,
    /// Where halves of double plants went.
    halves: Vec<IVec3>,
    /// What stood on the block under it as its own chunk's features left it.
    standing: Vec<IVec3>,
    /// What hung from the block over it or clung to those beside it.
    hanging: Vec<IVec3>,
    /// Where parts of the plants with a tip that grows on went.
    growing: Vec<IVec3>,
}

impl Canvas {
    fn new(ground: Arc<GroundColumn>) -> Self {
        let tops = ground.tops.clone();
        Self {
            ground,
            changed: Default::default(),
            tops,
            halves: Vec::new(),
            standing: Vec::new(),
            hanging: Vec::new(),
            growing: Vec::new(),
        }
    }

    fn get(&self, p: IVec3) -> Block {
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y) {
            return Block::AIR;
        }
        let (x, z) = (p.x as usize, p.z as usize);
        match &self.changed[row_of(p.y)] {
            Some(blocks) => blocks[index(x, (p.y - WORLD_MIN_Y) as usize % CHUNK_SIZE, z)],
            None => self.ground.get(x, p.y, z),
        }
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y) {
            return;
        }
        let row = row_of(p.y);
        let ground = &self.ground;
        let blocks = self.changed[row].get_or_insert_with(|| dense(&ground.chunks[row]));
        blocks[index(p.x as usize, (p.y - WORLD_MIN_Y) as usize % CHUNK_SIZE, p.z as usize)] = b;
        let top = &mut self.tops[p.x as usize + p.z as usize * CHUNK_SIZE];
        *top = (*top).max(p.y as i16);
    }

    /// A feature's change of `was` to `now`, if it [`fits`].
    fn change(&mut self, p: IVec3, was: Block, now: Block) {
        if !fits(self.get(p), was, now) {
            return;
        }
        if ob::double_of(now).is_some() || now.canonical() == ob::TALL_SEAGRASS || now == ob::TALL_SEAGRASS_TOP {
            self.halves.push(p);
        }
        if growing(now).is_some() {
            self.growing.push(p);
        }
        self.set(p, now);
    }

    /// Takes out what another Java chunk's feature left without a hold, from
    /// the ground up: a flower where it spread sculk, bamboo over its fern.
    fn drop_unsupported(&mut self) {
        let mut standing = std::mem::take(&mut self.standing);
        standing.sort_unstable_by_key(|p| p.y);
        for p in standing {
            let b = self.get(p);
            if b != Block::AIR && !features::stays(b, self.get(p - IVec3::Y)) {
                self.set(p, if b.holds_water() { Block::WATER } else { Block::AIR });
            }
        }
    }

    /// Takes out what hung from leaves or a block that another Java chunk's
    /// feature kept out, from the top down. `beside` reads the blocks of the
    /// next columns.
    fn drop_unhung(&mut self, beside: impl Fn(IVec3) -> Block) {
        let mut hanging = std::mem::take(&mut self.hanging);
        hanging.sort_unstable_by_key(|p| -p.y);
        for p in hanging {
            let b = self.get(p);
            let inside = |q: IVec3| (0..CHUNK_SIZE_I).contains(&q.x) && (0..CHUNK_SIZE_I).contains(&q.z);
            let kept = features::hold(b, |d| Some(if inside(p + d) { self.get(p + d) } else { beside(p + d) }));
            if kept != b {
                self.set(p, kept);
            }
        }
    }

    /// Gives the plants with a tip that grows on (kelp, cave vines, pale
    /// moss, the Nether's vines) one at their end and nowhere else, where
    /// two Java chunks grew them in one place (`GrowingPlantHeadBlock` and
    /// `GrowingPlantBodyBlock.updateShape`).
    fn mend_tips(&mut self) {
        for p in std::mem::take(&mut self.growing) {
            let b = self.get(p);
            let Some((plant, on)) = growing(b) else { continue };
            let goes_on = growing(self.get(p + on)).is_some_and(|(next, _)| next == plant);
            if let Some(mended) = with_tip(b, !goes_on) {
                self.set(p, mended);
            }
        }
    }

    /// Takes out a half of a double plant whose other half another Java
    /// chunk's feature replaced or kept out.
    fn mend_double_plants(&mut self) {
        for p in std::mem::take(&mut self.halves) {
            let b = self.get(p);
            let other = |upper: bool| p + if upper { IVec3::NEG_Y } else { IVec3::Y };
            let whole = if let Some((kind, upper)) = ob::double_of(b) {
                ob::double_of(self.get(other(upper))) == Some((kind, !upper))
            } else if b == ob::TALL_SEAGRASS_TOP {
                self.get(other(true)).canonical() == ob::TALL_SEAGRASS
            } else if b.canonical() == ob::TALL_SEAGRASS {
                self.get(other(false)) == ob::TALL_SEAGRASS_TOP
            } else {
                true
            };
            if !whole {
                self.set(p, if b.holds_water() { Block::WATER } else { Block::AIR });
            }
        }
    }

    /// `SnowAndFreezeFeature` over the whole column, so that snow lies on
    /// the trees of the Java chunks round it too.
    fn freeze(&mut self, g: &Generator, biome: Biome) {
        for i in 0..AREA {
            let (x, z) = ((i % CHUNK_SIZE) as i32, (i / CHUNK_SIZE) as i32);
            let mut y = i32::from(self.tops[i]);
            while y >= WORLD_MIN_Y && !motion_blocking(self.get(IVec3::new(x, y, z))) {
                y -= 1;
            }
            let (below, top) = (IVec3::new(x, y, z), IVec3::new(x, y + 1, z));
            if g.cold_at(biome, y) && self.get(below) == Block::WATER {
                self.set(below, Block::ICE);
            }
            let here = self.get(top);
            if g.cold_at(biome, y + 1)
                && !biome.is_dry()
                && top.y < WORLD_MAX_Y
                && (here == Block::AIR || ob::snow_layers(here).is_some())
                && ob::can_stay_on(ob::SNOW_LAYER, self.get(below)) == Some(true)
            {
                self.set(top, ob::SNOW_LAYER);
                let soil = self.get(below);
                let snowy = crate::world::snowy::with_snowy(soil, true);
                if snowy != soil {
                    self.set(below, snowy);
                }
            }
        }
    }

    fn finish(self, late: &[(i32, Block)]) -> [ChunkData; ROWS] {
        let mut changed = self.changed;
        std::array::from_fn(|row| {
            let base_y = row_y(row);
            let mut blocks = changed[row].take();
            if late.iter().any(|(y, _)| (base_y..base_y + CHUNK_SIZE_I).contains(y)) {
                lay_late(blocks.get_or_insert_with(|| dense(&self.ground.chunks[row])), base_y, late);
            }
            blocks.map_or_else(|| self.ground.chunks[row].clone(), ChunkData::from_dense)
        })
    }
}
