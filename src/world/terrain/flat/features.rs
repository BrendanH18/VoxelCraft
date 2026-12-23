//! A Superflat world's features: the lava lakes and what its biome grows
//! (`FlatLevelGeneratorSettings.adjustGenerationSettings`), run from Java
//! 26.4.1's own data (`tests/fixtures/java/26.4.1/flat_features.json` over
//! the older fixtures, `world::java_feature`).
//!
//! Each Java chunk's features run once, in the order of their steps, over
//! the blocks the ones before them left, and write no further than Java's
//! `WorldGenRegion` lets them: into the eight chunks round their own. A
//! column of the game then takes the changes of the sixteen Java chunks that
//! reach it, so what it holds never depends on the order chunks load in.
//! Java's own order does: a chunk's features there see what the chunks
//! decorated before it left, here only the land and the structures.
//!
//! The kinds of feature only a flat world runs from data are here too (ores,
//! springs, geodes, icebergs, boulders, fallen trees, The Void's platform):
//! worlds of noise have code of their own for them. Those of the Nether's and
//! the End's biomes are in [`super::foreign`].

use std::sync::Arc;

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;
use serde_json::Value;

use super::{Flat, GroundColumn, foreign};
use crate::world::block::Block;
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y, chunk_of, local_of};
use crate::world::java_feature::{self as jf, JavaRandom, Level};
use crate::world::nether_biome_blocks::SOUL_FIRE;
use crate::world::noise::{Perlin, hash3};
use crate::world::overworld_blocks as ob;
use crate::world::precipitation::{blocks_motion, motion_blocking};
use crate::world::structure::Rng;
use crate::world::terrain::Generator;
use crate::world::terrain::java_placed::{count_of, height};
use crate::world::terrain::java_plants::noise_plant;
use crate::world::world_type::FlatSettings;

pub(super) const JAVA_CHUNK: i32 = 16;
const SALT: u64 = 0xF1A7_0001;

/// `GenerationStep.Decoration`.
const LAKES: u8 = 1;
const UNDERGROUND_STRUCTURES: u8 = 3;
const SURFACE_STRUCTURES: u8 = 4;
const TOP_LAYER_MODIFICATION: u8 = 10;
const STEPS: usize = TOP_LAYER_MODIFICATION as usize + 1;

/// `WorldGenerationContext.getMinGenY` with `FlatLevelSource.getMinY`: the
/// level heights `above_bottom` and `below_top` count from.
const BOTTOM: i32 = 0;

/// Which side of the structures' steps features run on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pass {
    Early,
    Late,
}

impl Pass {
    pub(super) fn steps(self) -> std::ops::RangeInclusive<u8> {
        match self {
            Pass::Early => 0..=UNDERGROUND_STRUCTURES - 1,
            Pass::Late => SURFACE_STRUCTURES + 1..=TOP_LAYER_MODIFICATION,
        }
    }
}

/// A placed feature of the world.
pub(super) struct Feature {
    pub(super) step: u8,
    /// Its place in the step, which with the step seeds its random stream.
    index: usize,
    pub(super) placement: &'static [Value],
    pub(super) configured: &'static Value,
}

impl Feature {
    pub(super) fn pass(&self) -> Pass {
        if self.step < UNDERGROUND_STRUCTURES { Pass::Early } else { Pass::Late }
    }

    /// Whether it has to see what the chunks round its own were given
    /// ([`foreign::grown_before`]).
    pub(super) fn looks_beside(&self) -> bool {
        let ty = self.configured["type"].as_str().map(jf::bare);
        matches!(ty, Some("chorus_plant" | "huge_fungus" | "netherrack_replace_blobs"))
    }
}

/// `adjustGenerationSettings`: the features of a flat world in their order,
/// and whether `freeze_top_layer` ends them.
pub(super) fn of(settings: &FlatSettings) -> (Vec<Feature>, bool) {
    let mut names: Vec<(u8, usize, &'static str)> = Vec::new();
    if settings.lakes {
        names.extend([(LAKES, 0, "lake_lava_underground"), (LAKES, 1, "lake_lava_surface")]);
    }
    let biome = settings.biome.name();
    if settings.features && (!settings.is_void() || biome == "the_void") {
        let steps = jf::data().flat_steps.get(biome).map(Vec::as_slice).unwrap_or_default();
        for (step, list) in (0u8..).zip(steps) {
            // The structures' steps hold the game's structures alone, and
            // the lakes' only those asked for above.
            if matches!(step, UNDERGROUND_STRUCTURES | SURFACE_STRUCTURES) || step == LAKES && settings.lakes {
                continue;
            }
            names.extend(list.iter().enumerate().map(|(i, name)| (step, i, name.as_str())));
        }
    }
    let mut freezes = false;
    let features = names
        .into_iter()
        .filter_map(|(step, index, name)| {
            match name {
                "freeze_top_layer" => freezes = true,
                // Its springs are structure templates, which the game has
                // in worlds of noise only.
                "rooted_sulfur_spring" => {}
                _ => {
                    let (placement, configured) = jf::flat_placed(name)?;
                    return Some(Feature { step, index, placement, configured });
                }
            }
            None
        })
        .collect();
    (features, freezes)
}

/// A block a step changed, packed: hundreds of Java chunks' are kept.
#[derive(Clone, Copy)]
pub(super) struct Change {
    /// Across, along and up from the corner of the eight chunks round, and
    /// [`STANDS`].
    at: u32,
    pub(super) was: Block,
    pub(super) now: Block,
}

/// What an ore turns a block into, and between which heights.
type Turns = Vec<((i32, i32), Block)>;

/// The change is a plant or the like that what is under it holds up.
const STANDS: u32 = 1 << 31;
/// The change hangs from what is over it or clings to what is beside it.
const HANGS: u32 = 1 << 30;

/// Whether `b` can stand on `below`: `java_feature::survives` for what needs
/// only what is under it. The lush caves' plants root in more than the game
/// lets them be planted on, and a turned or wet dripleaf stands as the plain
/// one does.
pub(super) fn stays(b: Block, below: Block) -> bool {
    use crate::world::{model_states::dripleaf_original, utilities::dripleaf_of};
    let plain = |b: Block| {
        let c = b.canonical();
        if dripleaf_of(c).is_some() { ob::BIG_DRIPLEAF } else { dripleaf_original(c).unwrap_or(c) }
    };
    let c = plain(b);
    if c == Block::CACTUS {
        return below.canonical() == Block::CACTUS || jf::in_tag("sand", below);
    }
    if c.is_fire() && c != SOUL_FIRE {
        return jf::sturdy(below, IVec3::Y);
    }
    if matches!(c, ob::AZALEA | ob::FLOWERING_AZALEA | ob::SMALL_DRIPLEAF | ob::BIG_DRIPLEAF | ob::BIG_DRIPLEAF_STEM)
        && (matches!(below, Block::CLAY | ob::MOSS_BLOCK) || ob::dirt_like(below))
    {
        return true;
    }
    if c == b.canonical() { b.can_stay_on(below) } else { c.can_stay_on(plain(below)) }
}

/// What is left of `b` by what it hangs from and clings to: vines, moss,
/// roots, spikes, pods and lichen, by the rules a change beside them asks.
/// `at` reads the blocks round it, `None` where they aren't known.
pub(super) fn hold(b: Block, at: impl Fn(IVec3) -> Option<Block>) -> Block {
    use crate::world::nether_biome_blocks::{Vine, hangs_from};
    use crate::world::{cave_blocks, ice_blocks, plant_ages::plain, vines};
    let gone = if b.holds_water() { Block::WATER } else { Block::AIR };
    if let Some(faces) = vines::faces(b) {
        return vines::vine(vines::updated(faces, &at)).unwrap_or(gone);
    }
    if let Some(kept) = cave_blocks::supported_faces(b, |i| at(cave_blocks::DIRS[i])) {
        return kept.unwrap_or(gone);
    }
    let c = plain(b.canonical());
    let weeping = matches!(Vine::of(c), Some((Vine::Weeping, _)));
    let loose = at(IVec3::Y).and_then(|above| ob::hangs_from(c, plain(above.canonical()))) == Some(false)
        || weeping && at(IVec3::Y).is_some_and(|above| !hangs_from(above))
        || ob::wall_of(c).and_then(|wall| ob::wall_ok(c, at(wall.offset())?)) == Some(false)
        || ice_blocks::crystal_of(c).and_then(|(way, _)| {
            ice_blocks::crystal_supported(c, at(-ice_blocks::DIRECTIONS[way as usize])?.canonical())
        }) == Some(false);
    if loose { gone } else { b }
}

/// Whether [`hold`] asks anything for `b`.
fn hangs(b: Block) -> bool {
    !b.is_opaque() && hold(b, |_| Some(Block::AIR)) != b
}

impl Change {
    fn new(p: IVec3, chunk: IVec2, was: Block, now: Block) -> Self {
        let l = p - corner(chunk);
        Self { at: (l.x | l.z << 6 | l.y << 12) as u32, was, now }
    }

    /// Where it is, of Java chunk `chunk`'s decoration.
    pub(super) fn at(self, chunk: IVec2) -> IVec3 {
        let bits = self.at as i32;
        corner(chunk) + IVec3::new(bits & 63, bits >> 12 & 0x1FF, bits >> 6 & 63)
    }

    /// Whether it needs what its own chunk's features had under it.
    pub(super) fn stands(self) -> bool {
        self.at & STANDS != 0
    }

    /// Whether it needs what its own chunk's features had over or beside it.
    pub(super) fn hangs(self) -> bool {
        self.at & HANGS != 0
    }
}

/// The lowest block of the nine Java chunks a chunk's features may change.
fn corner(chunk: IVec2) -> IVec3 {
    IVec3::new((chunk.x - 1) * JAVA_CHUNK, WORLD_MIN_Y, (chunk.y - 1) * JAVA_CHUNK)
}

/// What one Java chunk's features of a pass changed.
#[derive(Default)]
pub(super) struct Decoration {
    changes: Vec<Change>,
    /// Where each step's changes end.
    ends: [u32; STEPS],
    pub(super) ticks: Vec<IVec3>,
}

impl Decoration {
    pub(super) fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub(super) fn step(&self, step: u8) -> &[Change] {
        let step = usize::from(step);
        let from = if step == 0 { 0 } else { self.ends[step - 1] };
        &self.changes[from as usize..self.ends[step] as usize]
    }
}

impl Generator {
    /// The features of `pass` of Java chunk `chunk`.
    pub(super) fn decorate_flat(&self, flat: &Flat, chunk: IVec2, pass: Pass) -> Decoration {
        let mut grounds = Vec::new();
        if pass == Pass::Late {
            // The nine chunks round span two columns each way.
            let (lo, hi) = ((chunk - 1).div_euclid(IVec2::splat(2)), (chunk + 1).div_euclid(IVec2::splat(2)));
            for z in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let c = IVec2::new(x, z);
                    grounds.push((c, self.flat_ground_column(flat, c)));
                }
            }
        }
        let mut level = FlatLevel::new(self, flat, chunk, grounds);
        if pass == Pass::Late && flat.looks_beside {
            let before = foreign::grown_before(chunk);
            let grown = flat.decorated.get_all(&before, |c| Arc::new(self.decorate_flat(flat, c, Pass::Late)));
            for (c, decoration) in before.iter().zip(&grown) {
                level.see(*c, decoration);
            }
        }
        let noise = Perlin::new(self.seed ^ SALT);
        let features = if pass == Pass::Early { &flat.early_features } else { &flat.late_features };
        let origin = IVec3::new(chunk.x * JAVA_CHUNK, WORLD_MIN_Y, chunk.y * JAVA_CHUNK);
        for step in 0..STEPS as u8 {
            for f in features.iter().filter(|f| f.step == step) {
                let stream = i32::from(step) << 8 | f.index as i32;
                let mut rng = Rng(hash3(chunk.x, chunk.y, stream, self.seed ^ SALT));
                Run { level: &mut level, noise: &noise }.step(f.placement, f.configured, origin, &mut rng);
            }
            level.end_step(step);
        }
        let mut out = std::mem::take(&mut level.out);
        let rooted = |b: Block| (!b.is_opaque() || b == Block::CACTUS) && !stays(b, Block::AIR);
        for c in out.changes.iter_mut().filter(|c| rooted(c.now)) {
            let below = level.get(c.at(chunk) - IVec3::Y);
            if stays(c.now, below) {
                c.at |= STANDS;
            }
        }
        for c in out.changes.iter_mut().filter(|c| hangs(c.now)) {
            let p = c.at(chunk);
            let round = jf::DIRECTIONS.map(|d| level.get(p + d));
            let at = |d: IVec3| jf::DIRECTIONS.iter().position(|&e| e == d).map(|i| round[i]);
            if hold(c.now, at) == c.now {
                c.at |= HANGS;
            }
        }
        out
    }
}

/// The land and structures under what one Java chunk's features changed.
pub(super) struct FlatLevel<'g> {
    g: &'g Generator,
    flat: &'g Flat,
    chunk: IVec2,
    /// The columns the features may change, before the structures none: the
    /// land is the layers alone.
    grounds: Vec<(IVec2, Arc<GroundColumn>)>,
    now: FxHashMap<IVec3, Block>,
    /// What the chunks decorated before this one changed, where it has to
    /// know ([`foreign::grown_before`]).
    beside: FxHashMap<IVec3, Block>,
    /// What this step's changes replaced, and the order they came in.
    before: FxHashMap<IVec3, Block>,
    order: Vec<IVec3>,
    /// The highest change of each block column.
    touched: FxHashMap<IVec2, i32>,
    /// Over this height all is air: most of what a biome tries in flat land
    /// it tries up there.
    highest: i32,
    out: Decoration,
}

impl<'g> FlatLevel<'g> {
    pub(super) fn new(
        g: &'g Generator,
        flat: &'g Flat,
        chunk: IVec2,
        grounds: Vec<(IVec2, Arc<GroundColumn>)>,
    ) -> Self {
        let tops = grounds.iter().flat_map(|(_, column)| column.tops.iter());
        let highest = tops.max().map_or(flat.surface, |&y| flat.surface.max(i32::from(y)));
        Self {
            g,
            flat,
            chunk,
            grounds,
            now: FxHashMap::default(),
            beside: FxHashMap::default(),
            before: FxHashMap::default(),
            order: Vec::new(),
            touched: FxHashMap::default(),
            highest,
            out: Decoration::default(),
        }
    }
}

impl FlatLevel<'_> {
    pub(super) fn at(&self, p: IVec3) -> Block {
        if !(WORLD_MIN_Y..=self.highest).contains(&p.y) {
            return Block::AIR;
        }
        let changed = self.now.get(&p).or_else(|| self.beside.get(&p));
        changed.copied().unwrap_or_else(|| self.ground(p))
    }

    /// Lets this chunk's features see what Java chunk `chunk`'s changed.
    fn see(&mut self, chunk: IVec2, decoration: &Decoration) {
        for c in decoration.changes() {
            let p = c.at(chunk);
            self.beside.insert(p, c.now);
            self.raise(p);
        }
    }

    /// Counts a block at `p` among the highest of its column.
    fn raise(&mut self, p: IVec3) {
        let top = self.touched.entry(IVec2::new(p.x, p.z)).or_insert(p.y);
        *top = (*top).max(p.y);
        self.highest = self.highest.max(p.y);
    }

    fn ground(&self, p: IVec3) -> Block {
        let c = chunk_of(p);
        match self.grounds.iter().find(|(at, _)| (at.x, at.y) == (c.x, c.z)) {
            Some((_, column)) => {
                let l = local_of(p);
                column.get(l.x as usize, p.y, l.z as usize)
            }
            None => self.flat.layer(p.y),
        }
    }

    /// The highest block that isn't air in column (`x`, `z`), or higher.
    fn top(&self, x: i32, z: i32) -> i32 {
        let c = chunk_of(IVec3::new(x, 0, z));
        let ground = self.grounds.iter().find(|(at, _)| (at.x, at.y) == (c.x, c.z));
        let ground = ground.map_or(self.flat.surface, |(_, column)| {
            let l = local_of(IVec3::new(x, 0, z));
            i32::from(column.tops[l.x as usize + l.z as usize * crate::world::chunk::CHUNK_SIZE])
        });
        self.touched.get(&IVec2::new(x, z)).map_or(ground, |&y| y.max(ground))
    }

    /// `WorldGenRegion.ensureCanWrite`, at the height too.
    fn can_write(&self, p: IVec3) -> bool {
        let l = p - corner(self.chunk);
        l.cmpge(IVec3::ZERO).all() && l.x < 3 * JAVA_CHUNK && l.z < 3 * JAVA_CHUNK && p.y < WORLD_MAX_Y
    }

    fn end_step(&mut self, step: u8) {
        for p in self.order.drain(..) {
            let (Some(was), Some(&now)) = (self.before.remove(&p), self.now.get(&p)) else { continue };
            if was != now {
                self.out.changes.push(Change::new(p, self.chunk, was, now));
            }
        }
        self.out.ends[usize::from(step)] = self.out.changes.len() as u32;
    }

    /// `OreFeature.place`.
    fn ore(&mut self, cfg: &Value, rng: &mut Rng, p: IVec3) -> bool {
        let size = cfg["size"].as_i64().unwrap_or(0) as i32;
        // A vein starting over the ground is given up whole:
        // `maxRadius` blocks and two more under the origin.
        let radius = ((size as f32 / 16.0 * 2.0 + 1.0) / 2.0).ceil() as i32;
        if self.flat.ground + 1 < p.y - 2 - radius {
            return false;
        }
        let discard = cfg["discard_chance_on_air_exposure"].as_f64().unwrap_or(0.0) as f32;
        let targets = cfg["targets"].as_array().map(Vec::as_slice).unwrap_or_default();
        // What each kind of block met turns into, and at which heights: a
        // vein meets one or two.
        let mut met: Vec<(Block, Turns)> = Vec::new();
        let mut placed = false;
        for (low, high) in crate::world::ore::vein_columns(rng, p, size) {
            for y in low.y.max(WORLD_MIN_Y)..=high.min(WORLD_MAX_Y - 1) {
                let q = IVec3::new(low.x, y, low.z);
                if !self.can_write(q) {
                    continue;
                }
                let here = self.get(q);
                let found = met.iter().position(|(b, _)| *b == here).unwrap_or_else(|| {
                    let turns = targets
                        .iter()
                        .filter_map(|t| Some((rule_heights(&t["target"], here)?, jf::state(&t["state"])?)))
                        .collect();
                    met.push((here, turns));
                    met.len() - 1
                });
                let Some(&(_, ore)) = met[found].1.iter().find(|((lo, hi), _)| (lo..=hi).contains(&&y)) else {
                    continue;
                };
                let anywhere = discard <= 0.0 || discard < 1.0 && rng.next_float() >= discard;
                if anywhere || !jf::DIRECTIONS.iter().any(|&d| self.get(q + d) == Block::AIR) {
                    self.set(q, ore);
                    placed = true;
                }
            }
        }
        placed
    }

    /// `SpringFeature.place`.
    fn spring(&mut self, cfg: &Value, p: IVec3) -> bool {
        let valid = |level: &mut Self, q: IVec3| {
            let b = level.get(q);
            jf::in_set(&cfg["valid_blocks"], b)
        };
        if !valid(self, p + IVec3::Y)
            || cfg["requires_block_below"].as_bool().unwrap_or(true) && !valid(self, p - IVec3::Y)
            || self.get(p) != Block::AIR && !valid(self, p)
        {
            return false;
        }
        let sides = [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_Y];
        let rock = sides.iter().filter(|&&d| valid(self, p + d)).count() as i64;
        let holes = sides.iter().filter(|&&d| self.get(p + d) == Block::AIR).count() as i64;
        let count = |k: &str, default| cfg[k].as_i64().unwrap_or(default);
        if rock != count("rock_count", 4) || holes != count("hole_count", 1) {
            return false;
        }
        let Some(fluid) = jf::state(&cfg["state"]) else { return false };
        self.set(p, fluid);
        self.out.ticks.push(p);
        true
    }

    /// `GeodeFeature.place`, which the game lays out for worlds of noise
    /// too: it asks the generator for the land, which is the layers here.
    fn geode(&mut self, rng: &mut Rng, p: IVec3) -> bool {
        let Some(geode) = self.g.geodes.build(self.g, p, Rng(rng.next_u64())) else { return false };
        for &(q, b) in &geode.cells {
            if !crate::world::geode::cannot_replace(self.get(q)) {
                self.set(q, b);
            }
        }
        let ticks = geode.fluid_ticks.iter().copied().filter(|&q| self.can_write(q));
        self.out.ticks.append(&mut ticks.collect());
        true
    }

    /// `UnderwaterMagmaFeature.place`.
    fn underwater_magma(&mut self, cfg: &Value, rng: &mut Rng, p: IVec3) -> bool {
        if self.get(p) != Block::WATER {
            return false;
        }
        // `Column.scan`: down through the water, one block less than the
        // range.
        let mut floor = p;
        for _ in 1..cfg["floor_search_range"].as_i64().unwrap_or(0) {
            if self.get(floor) != Block::WATER {
                break;
            }
            floor.y -= 1;
        }
        if self.get(floor) == Block::WATER {
            return false;
        }
        let r = cfg["placement_radius_around_floor"].as_i64().unwrap_or(0) as i32;
        let chance = cfg["placement_probability_per_valid_position"].as_f64().unwrap_or(0.0) as f32;
        let mut placed = false;
        for q in cuboid(floor - r, floor + r) {
            let covers = |b: Block| b.is_opaque() && b.is_solid();
            if rng.next_float() < chance
                && !matches!(self.get(q), Block::WATER | Block::AIR)
                && covers(self.get(q - IVec3::Y))
                && jf::HORIZONTAL.iter().all(|&d| covers(self.get(q + d)))
            {
                self.set(q, Block::MAGMA);
                placed = true;
            }
        }
        placed
    }

    /// `BlockBlobFeature.place`: a boulder.
    fn block_blob(&mut self, cfg: &Value, rng: &mut Rng, mut p: IVec3) -> bool {
        while p.y > WORLD_MIN_Y + 3 && !jf::test(&cfg["can_place_on"], self, p - IVec3::Y) {
            p.y -= 1;
        }
        let Some(b) = jf::state(&cfg["state"]) else { return false };
        if p.y <= WORLD_MIN_Y + 3 {
            return false;
        }
        for _ in 0..3 {
            let r = IVec3::new(rng.next_int(2), rng.next_int(2), rng.next_int(2));
            let reach = r.element_sum() as f32 * 0.333 + 0.5;
            for q in cuboid(p - r, p + r) {
                if (q - p).length_squared() as f32 <= reach * reach {
                    self.set(q, b);
                }
            }
            p += IVec3::new(-1 + rng.next_int(2), -rng.next_int(2), -1 + rng.next_int(2));
        }
        true
    }

    /// `VoidStartPlatformFeature.place`: this Java chunk's part of The
    /// Void's platform.
    fn void_platform(&mut self, p: IVec3) -> bool {
        const RADIUS: i32 = 16;
        let middle = IVec3::new(8, p.y + 3, 8);
        for z in p.z..p.z + JAVA_CHUNK {
            for x in p.x..p.x + JAVA_CHUNK {
                let q = IVec3::new(x, middle.y, z);
                if (q - middle).abs().max_element() <= RADIUS {
                    self.set(q, if q == middle { Block::COBBLESTONE } else { Block::STONE });
                }
            }
        }
        true
    }
}

/// `BlockPos.betweenClosed`: across first, then up, then along.
fn cuboid(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    (lo.z..=hi.z).flat_map(move |z| (lo.y..=hi.y).flat_map(move |y| (lo.x..=hi.x).map(move |x| IVec3::new(x, y, z))))
}

/// The heights at which `RuleTest` `rule` takes block `b`.
fn rule_heights(rule: &Value, b: Block) -> Option<(i32, i32)> {
    const ALL: (i32, i32) = (i32::MIN, i32::MAX);
    match jf::bare(rule["predicate_type"].as_str().unwrap_or("")) {
        "always_true" => Some(ALL),
        "tag_match" => jf::in_tag(rule["tag"].as_str().unwrap_or(""), b).then_some(ALL),
        "block_match" => jf::is_block(rule["block"].as_str().unwrap_or(""), b).then_some(ALL),
        "height_match" => {
            let bound = |k: &str, none: i32| rule[k].as_i64().map_or(none, |y| y as i32);
            Some((bound("min_inclusive", i32::MIN), bound("max_inclusive", i32::MAX)))
        }
        "all_of" => rule["rules"].as_array()?.iter().try_fold(ALL, |(lo, hi), r| {
            let (a, b) = rule_heights(r, b)?;
            Some((lo.max(a), hi.min(b)))
        }),
        _ => None,
    }
}

impl Level for FlatLevel<'_> {
    fn get(&mut self, p: IVec3) -> Block {
        self.at(p)
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if !self.can_write(p) {
            return;
        }
        let was = self.get(p);
        if let std::collections::hash_map::Entry::Vacant(slot) = self.before.entry(p) {
            slot.insert(was);
            self.order.push(p);
        }
        self.now.insert(p, b);
        self.raise(p);
    }

    fn ground_top(&mut self, x: i32, z: i32) -> i32 {
        self.heightmap("MOTION_BLOCKING_NO_LEAVES", x, z)
    }

    /// The `_WG` heightmaps are fixed before structures and features; the
    /// others follow every block set.
    fn heightmap(&mut self, kind: &str, x: i32, z: i32) -> i32 {
        let found: fn(Block) -> bool = match kind {
            "OCEAN_FLOOR_WG" => return self.flat.ground + 1,
            "WORLD_SURFACE_WG" => return self.flat.surface + 1,
            "WORLD_SURFACE" => |b| b != Block::AIR,
            "OCEAN_FLOOR" => blocks_motion,
            "MOTION_BLOCKING" => motion_blocking,
            _ => |b| motion_blocking(b) && !b.is_leaves(),
        };
        let mut y = self.top(x, z);
        while y >= WORLD_MIN_Y && !found(self.get(IVec3::new(x, y, z))) {
            y -= 1;
        }
        y + 1
    }

    fn generation(&self) -> crate::world::terrain::Generation {
        self.g.generation
    }

    fn growth_search(&self, search_range: i32) -> i32 {
        search_range.min(1)
    }

    fn place_other(&mut self, cfg: &Value, rng: &mut Rng, p: IVec3) -> bool {
        match jf::bare(cfg["type"].as_str().unwrap_or("")) {
            "ore" => self.ore(cfg, rng, p),
            "spring_feature" => self.spring(cfg, p),
            "geode" => self.geode(rng, p),
            "underwater_magma" => self.underwater_magma(cfg, rng, p),
            "block_blob" => self.block_blob(cfg, rng, p),
            "fallen_tree" => {
                jf::tree::fallen(cfg, self, rng, p);
                true
            }
            "iceberg" => {
                let Some(main) = jf::state(&cfg["state"]) else { return false };
                let sea = IVec3::new(p.x, self.g.sea_level(), p.z);
                crate::world::icebergs::iceberg(self, rng, sea, main);
                true
            }
            "void_start_platform" => self.void_platform(p),
            // `blue_ice` is placed at y 30 to 61, and grows only under the
            // sea, which ends at the bottom of a flat world.
            "blue_ice" => false,
            _ => foreign::place(self, cfg, rng, p).unwrap_or(false),
        }
    }

    fn provide_other(&mut self, provider: &Value, rng: &mut Rng, p: IVec3) -> Option<Block> {
        noise_plant(provider, rng, p)
    }
}

impl crate::world::icebergs::Sea for FlatLevel<'_> {
    fn get(&mut self, p: IVec3) -> Block {
        Level::get(self, p)
    }

    fn put(&mut self, p: IVec3, b: Block) {
        self.set(p, b);
    }
}

/// One placed feature's run: its modifiers in order, then the feature at
/// each place they give. Every place a count gives has a random stream of
/// its own, as in worlds of noise (`java_placed`).
struct Run<'r, 'g> {
    level: &'r mut FlatLevel<'g>,
    noise: &'r Perlin,
}

impl Run<'_, '_> {
    fn step(&mut self, placement: &[Value], cfg: &Value, p: IVec3, rng: &mut Rng) {
        let Some((m, rest)) = placement.split_first() else {
            jf::place(cfg, self.level, &mut Rng(rng.next_u64()), p);
            return;
        };
        let bound = |k: &str, none: i64| m[k].as_i64().unwrap_or(none) as i32;
        let ty = jf::bare(m["type"].as_str().unwrap_or(""));
        match ty {
            "count" | "noise_based_count" | "noise_threshold_count" => {
                for _ in 0..count_of(ty, m, p, rng, self.noise) {
                    let mut own = Rng(rng.next_u64());
                    self.step(rest, cfg, p, &mut own);
                }
            }
            "height_range" => {
                let y = height(&m["height"], rng, BOTTOM);
                self.step(rest, cfg, IVec3::new(p.x, y, p.z), rng);
            }
            "heightmap" => {
                let y = self.level.heightmap(m["heightmap"].as_str().unwrap_or(""), p.x, p.z);
                if y > WORLD_MIN_Y {
                    self.step(rest, cfg, IVec3::new(p.x, y, p.z), rng);
                }
            }
            // `BiomeFilter`: the whole world is the biome whose list this is.
            "biome" => self.step(rest, cfg, p, rng),
            "surface_relative_threshold_filter" => {
                let surface = self.level.heightmap(m["heightmap"].as_str().unwrap_or(""), p.x, p.z);
                let far = i64::from(i32::MAX / 2);
                if (bound("min_inclusive", -far)..=bound("max_inclusive", far)).contains(&(p.y - surface)) {
                    self.step(rest, cfg, p, rng);
                }
            }
            "surface_water_depth_filter" => {
                let depth =
                    self.level.heightmap("WORLD_SURFACE", p.x, p.z) - self.level.heightmap("OCEAN_FLOOR", p.x, p.z);
                if depth <= bound("max_water_depth", 0) {
                    self.step(rest, cfg, p, rng);
                }
            }
            _ => {
                let mut out = Vec::new();
                match ty {
                    "count_on_every_layer" => foreign::on_every_layer(self.level, &m["count"], rng, p, &mut out),
                    "fixed_placement" => foreign::fixed(&m["positions"], p, &mut out),
                    _ => jf::modify(m, self.level, rng, p, &mut out),
                }
                for q in out {
                    self.step(rest, cfg, q, rng);
                }
            }
        }
    }
}
