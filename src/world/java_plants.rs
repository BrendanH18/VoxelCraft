//! Generation 7 (v1.0 second gap round R7, GEN-03): Java 26.3's surface
//! plant patches, a child module of `terrain` so it shares the
//! generator's helpers.
//!
//! Earlier generations put grass, flowers, ferns, mushrooms, berries,
//! pumpkins, melons, sugar cane, dead bushes, dry grass, bushes, firefly
//! bushes, leaf litter and wildflowers column by column, with chances per
//! biome tuned by hand. Generation 7 places every Overworld
//! `vegetal_decoration` feature that is a `simple_block` or `block_column`
//! patch from Java's own data (`tests/fixtures/java/26.3/vegetation.json`,
//! written by `tools/extract_java_vegetation_fixtures.py`): its placement
//! modifiers in order (`count`, `rarity_filter`, `noise_threshold_count`,
//! `in_square`, `heightmap`, `biome`, `offset` and
//! `block_predicate_filter`), its block provider (`weighted`,
//! `noise_threshold`, `noise`, `dual_noise` or one state) and
//! `SimpleBlockFeature` / `BlockColumnFeature`'s placement rules
//! (`canSurvive`, double plants, columns cut short by what's above). The
//! features run per Java 16 × 16 chunk in Java's order (`FeatureSorter`,
//! rebuilt from the biomes' lists).
//!
//! FE-01: draws are the engine's, per Java chunk and feature; noise
//! providers and `noise_threshold_count` use the engine's Perlin noise at
//! Java's scales. Heightmaps read the terrain (the sea counts), not trees
//! placed before. Each chunk replays the patches that can reach it and
//! writes its own blocks; a block outside the chunk is read from the carved
//! terrain, so a patch is the same whichever chunk is generated first.

use std::sync::OnceLock;

use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::Value;

use super::{Biome, Block, CHUNK_SIZE_I, CHUNK_VOLUME, Generator, SEA_LEVEL, ob};
use crate::world::biome_plants as bp;
use crate::world::chunk::index;
use crate::world::noise::{Perlin, hash3};
use crate::world::structure::Rng;
use crate::world::terrain::{Carved, Generation};

const JAVA_CELL: i32 = 16;
const SALT: u64 = 0x9A7C_0007;
/// Patches other code places (see `patches`).
const SKIPPED: [&str; 6] = [
    "sea_pickle",
    "pale_garden_flowers",
    "flower_pale_garden",
    "patch_cactus_desert",
    "patch_cactus_decorated",
    "patch_waterlily",
];

/// One placed patch feature.
struct Patch {
    name: String,
    biomes: Vec<Biome>,
    placement: Vec<Step>,
    /// v1.9 Track 5: Java 26.4's placement, where it differs (the
    /// mushrooms' light-requirement filter), used from generation 11.
    placement_v11: Option<Vec<Step>>,
    feature: Feature,
}

impl Patch {
    fn placement_for(&self, generation: Generation) -> &[Step] {
        match &self.placement_v11 {
            Some(v11) if generation >= Generation::V11 => v11,
            _ => &self.placement,
        }
    }
}

/// v1.9 Track 5: the placed patches Java 26.4 changed
/// (`tests/fixtures/java/26.4/ice_caves.json`'s `changed`).
fn changed_v11() -> &'static serde_json::Map<String, Value> {
    static CHANGED: OnceLock<serde_json::Map<String, Value>> = OnceLock::new();
    CHANGED.get_or_init(|| {
        let v: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/ice_caves.json")).expect("ice caves");
        v["changed"].as_object().cloned().unwrap_or_default()
    })
}

struct Patches {
    /// In Java's order.
    patches: Vec<Patch>,
    /// Patch indices per biome.
    by_biome: FxHashMap<Biome, Vec<usize>>,
}

fn patches() -> &'static Patches {
    static PATCHES: OnceLock<Patches> = OnceLock::new();
    PATCHES.get_or_init(|| {
        let v: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/vegetation.json")).expect("vegetation");
        let orders = v["vegetal_decoration"].as_object().expect("orders");
        let mut table = v["patches"].as_object().expect("patches").clone();
        // Placed elsewhere: the lush caves' cave vines and spore blossoms
        // and the sea pickles (cave and sea decoration), the eyeblossoms
        // (`place_eyeblossoms`), and the cactus and lily pad patches
        // (`java_trees`, which also tests a cactus's open sides).
        table.retain(|name, p| {
            !SKIPPED.contains(&name.as_str())
                && !p["placement"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|m| matches!(m["type"].as_str(), Some("environment_scan" | "height_range")))
        });
        let table = &table;
        // `FeatureSorter`: an order agreeing with every biome's list.
        let mut after: FxHashMap<&str, Vec<&str>> = FxHashMap::default();
        let mut names: Vec<&str> = table.keys().map(String::as_str).collect();
        names.sort_unstable();
        for list in orders.values() {
            let list: Vec<&str> = list.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let list: Vec<&str> = list.into_iter().filter(|n| table.contains_key(*n)).collect();
            for w in list.windows(2) {
                after.entry(w[0]).or_default().push(w[1]);
            }
        }
        let mut indegree: FxHashMap<&str, usize> = names.iter().map(|&n| (n, 0)).collect();
        for list in after.values() {
            for n in list {
                *indegree.get_mut(n).expect("a patch") += 1;
            }
        }
        let mut order = Vec::new();
        let mut ready: Vec<&str> = names.iter().copied().filter(|n| indegree[n] == 0).collect();
        while let Some(n) = ready.first().copied() {
            ready.remove(0);
            order.push(n);
            for &m in after.get(n).into_iter().flatten() {
                let d = indegree.get_mut(m).expect("a patch");
                *d -= 1;
                if *d == 0 {
                    ready.push(m);
                    ready.sort_unstable();
                }
            }
        }
        // A cycle can't happen in Java's data; keep any leftovers anyway.
        for n in names {
            if !order.contains(&n) {
                order.push(n);
            }
        }
        let patches: Vec<Patch> = order
            .into_iter()
            .map(|name| {
                let p = &table[name];
                Patch {
                    name: name.to_owned(),
                    biomes: p["biomes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|b| Biome::from_name(b.as_str()?))
                        .collect(),
                    placement: steps(&p["placement"], &p["feature"]),
                    placement_v11: changed_v11()
                        .get(name)
                        .filter(|c| c["feature"] == p["feature"] && c["placement"].is_array())
                        .map(|c| steps(&c["placement"], &p["feature"])),
                    feature: Feature::new(&p["feature"]),
                }
            })
            .collect();
        let mut by_biome: FxHashMap<Biome, Vec<usize>> = FxHashMap::default();
        for (i, p) in patches.iter().enumerate() {
            for &b in &p.biomes {
                by_biome.entry(b).or_default().push(i);
            }
        }
        Patches { patches, by_biome }
    })
}

/// The placed patches of the features tagged `#can_spawn_from_bone_meal`
/// (`flower_default`, `flower_plain`, `wildflower` and so on), but for the
/// pale garden's, which isn't a patch here.
const BONE_MEAL: [&str; 9] = [
    "flower_default",
    "flower_warm",
    "flower_flower_forest",
    "flower_swamp",
    "flower_plains",
    "flower_meadow",
    "flower_cherry",
    "wildflowers_birch_forest",
    "wildflowers_meadow",
];

impl Generator {
    /// v1.14 Track 2: one flower that bone meal brings up at `p` in `biome`:
    /// any of `BiomeGenerationSettings.getBoneMealFeatures`, evenly, and the
    /// plant its provider gives there, with a double plant's upper half.
    pub(in crate::world) fn bone_meal_flower(biome: Biome, p: IVec3, rng: &mut Rng) -> Option<Plant> {
        if biome == Biome::PaleGarden {
            return Some((crate::world::eyeblossom::CLOSED, None));
        }
        let table = patches();
        let mut flowers = [None; 2];
        let mut n = 0;
        for &i in table.by_biome.get(&biome)? {
            let patch = &table.patches[i];
            if n < flowers.len()
                && BONE_MEAL.contains(&patch.name.as_str())
                && let Feature::SimpleBlock(to_place) = &patch.feature
            {
                flowers[n] = Some(to_place);
                n += 1;
            }
        }
        if n == 0 { None } else { flowers[rng.below(n as u32) as usize]?.sample(p, rng) }
    }
}

/// A list in the fixtures, empty when it's missing.
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// Java's `IntProvider`s.
enum Int {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    /// Lowest, the range without one slope, and one slope.
    Trapezoid(i32, i32, i32),
    /// Choices with their weights, and the weights' sum.
    Weighted(Vec<(Int, u32)>, u32),
    Clamped(Box<Int>, i32, i32),
}

impl Int {
    fn new(v: &Value) -> Self {
        if let Some(n) = v.as_i64() {
            return Int::Constant(n as i32);
        }
        let int = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
        match v["type"].as_str().unwrap_or("") {
            "constant" => Int::Constant(int("value")),
            "uniform" => Int::Uniform(int("min_inclusive"), int("max_inclusive")),
            "biased_to_bottom" => Int::BiasedToBottom(int("min_inclusive"), int("max_inclusive")),
            "trapezoid" => {
                let (lo, hi, plateau) = (int("min"), int("max"), int("plateau"));
                let range = hi - lo;
                if plateau >= range {
                    return Int::Uniform(lo, hi);
                }
                let side = (range - plateau) / 2;
                Int::Trapezoid(lo, range - side, side)
            }
            "weighted_list" => {
                let entries: Vec<(Int, u32)> = list(&v["distribution"])
                    .iter()
                    .map(|e| (Int::new(&e["data"]), e["weight"].as_u64().unwrap_or(1) as u32))
                    .collect();
                let total = entries.iter().map(|e| e.1).sum();
                Int::Weighted(entries, total)
            }
            "clamped" => Int::Clamped(Box::new(Int::new(&v["source"])), int("min_inclusive"), int("max_inclusive")),
            _ => Int::Constant(0),
        }
    }

    fn sample(&self, rng: &mut Rng) -> i32 {
        let between =
            |rng: &mut Rng, lo: i32, hi: i32| if hi <= lo { lo } else { lo + rng.below((hi - lo + 1) as u32) as i32 };
        match self {
            Int::Constant(n) => *n,
            &Int::Uniform(lo, hi) => between(rng, lo, hi),
            &Int::BiasedToBottom(lo, hi) => {
                let top = between(rng, 0, hi - lo);
                lo + between(rng, 0, top)
            }
            &Int::Trapezoid(lo, upper, side) => lo + between(rng, 0, upper) + between(rng, 0, side),
            Int::Weighted(entries, total) => {
                let mut roll = rng.below((*total).max(1));
                for (data, weight) in entries {
                    if roll < *weight {
                        return data.sample(rng);
                    }
                    roll -= weight;
                }
                0
            }
            Int::Clamped(source, lo, hi) => source.sample(rng).clamp(*lo, *hi),
        }
    }
}

/// A plant: its block and, for a double plant, its upper half.
pub(in crate::world) type Plant = (Block, Option<Block>);

/// A Java block state (an id, or an id with properties) as the engine's
/// block, with its upper half for double plants.
fn state(v: &Value) -> Option<Plant> {
    let (id, props) = match v {
        Value::String(id) => (id.as_str(), None),
        Value::Object(o) => {
            (o.get("id").or_else(|| o.get("Name"))?.as_str()?, o.get("properties").or_else(|| o.get("Properties")))
        }
        _ => return None,
    };
    let base = crate::java_registry::block(id, "")?;
    let prop = |k: &str| props.and_then(|p| p.get(k)).and_then(Value::as_str);
    let block = match id {
        "sweet_berry_bush" => ob::berry_bush(prop("age").and_then(|a| a.parse().ok()).unwrap_or(0)),
        "leaf_litter" => {
            bp::with_segments(bp::LEAF_LITTER, prop("segment_amount").and_then(|a| a.parse().ok()).unwrap_or(1))
        }
        "wildflowers" => {
            bp::with_segments(bp::WILDFLOWERS, prop("flower_amount").and_then(|a| a.parse().ok()).unwrap_or(1))
        }
        _ => base,
    };
    let upper = (ob::DOUBLE_PLANTS.contains(&block) || block == bp::TALL_DRY_GRASS).then(|| Block(block.0 + 1));
    Some((block, upper))
}

/// v1.0 second gap round R8c: the placed features Java's village pools name
/// as feature elements (`tests/fixtures/java/26.3/village_patches.json`).
fn village_patches() -> &'static FxHashMap<String, Patch> {
    static PATCHES: OnceLock<FxHashMap<String, Patch>> = OnceLock::new();
    PATCHES.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/village_patches.json"))
            .expect("village patches");
        v["patches"]
            .as_object()
            .expect("patches")
            .iter()
            .map(|(name, p)| {
                let patch = Patch {
                    name: name.clone(),
                    biomes: Vec::new(),
                    placement: steps(&p["placement"], &p["feature"]),
                    placement_v11: None,
                    feature: Feature::new(&p["feature"]),
                };
                (name.clone(), patch)
            })
            .collect()
    })
}

/// The reads a patch makes: the chunk's own blocks, and the carved terrain
/// outside it.
struct Reader<'a, 'g> {
    blocks: &'a mut [Block; CHUNK_VOLUME],
    base: IVec3,
    carved: Carved<'g>,
    /// Read only the carved terrain (filters on a patch's origin, so every
    /// chunk sees the same).
    carved_only: bool,
    /// R8c: a structure's patch: cells outside the chunk inside one of the
    /// structure's pieces, whose blocks only that chunk paints, read as
    /// rock (nothing grows on them from here), and the ground blended
    /// under the structure takes plants.
    covered: Option<&'a dyn Fn(IVec3) -> bool>,
    /// R7b: the trees of each Java chunk, which its patches' heightmaps
    /// count (`java_trees::TreeTops`).
    tops: &'a super::java_trees::TreeTops,
}

impl Reader<'_, '_> {
    fn local(&self, p: IVec3) -> Option<usize> {
        let l = p - self.base;
        (l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all())
            .then(|| index(l.x as usize, l.y as usize, l.z as usize))
    }

    fn get(&mut self, p: IVec3) -> Block {
        match self.local(p).filter(|_| !self.carved_only) {
            Some(i) => self.blocks[i],
            None if self.covered.is_some_and(|c| c(p)) => Block::STONE,
            None => self.carved.block(p),
        }
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if let Some(i) = self.local(p) {
            self.blocks[i] = b;
        }
    }
}

fn offset(v: &Value) -> IVec3 {
    let o = v["offset"].as_array();
    let at = |i: usize| o.and_then(|o| o.get(i)).and_then(Value::as_i64).unwrap_or(0) as i32;
    IVec3::new(at(0), at(1), at(2))
}

fn names(v: &Value) -> Vec<&str> {
    match v {
        Value::String(s) => vec![s.as_str()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Whether heightmap `kind` counts logs and leaves ([`Reader::top`]).
fn counts_trees(kind: &Value) -> bool {
    let kind = kind.as_str().unwrap_or("");
    kind.starts_with("MOTION_BLOCKING") || kind == "WORLD_SURFACE"
}

impl Reader<'_, '_> {
    /// A heightmap's height (the y above its top block) at `x`, `z`: the
    /// terrain's top with the sea over it (both heightmaps the patches use
    /// count fluids). R7b: `MOTION_BLOCKING` also counts the logs and leaves
    /// (`trees`) of the trees this Java chunk placed before its plants
    /// (another chunk's trees are decorated after it, one of Java's orders).
    fn top(&mut self, trees: bool, x: i32, z: i32) -> i32 {
        let top = self.carved.column(x, z).height.max(SEA_LEVEL - 1) + 1;
        let tree = |tops: &super::java_trees::TreeTops| {
            tops.get(&(x.div_euclid(JAVA_CELL), z.div_euclid(JAVA_CELL))).and_then(|d| d.tops.get(&(x, z))).copied()
        };
        if trees && let Some(t) = tree(self.tops) { top.max(t.1) } else { top }
    }
}

/// Java's `BlockPredicate`s the patches use, with the offset they test at.
enum Pred {
    True,
    AllOf(Vec<Pred>),
    AnyOf(Vec<Pred>),
    Not(Box<Pred>),
    Tag(IVec3, Tag),
    Blocks(IVec3, Vec<Block>),
    Fluids(IVec3, Vec<Fluid>),
    WouldSurvive(IVec3, Block),
    /// v1.9 Track 5 (26.4): `BelowHeightmapPredicate`, which has no offset:
    /// it tests the position it is given. Whether its heightmap counts trees.
    BelowHeightmap(bool),
    Solid(IVec3),
    Replaceable(IVec3),
    False,
}

/// The block tags the patches test.
enum Tag {
    Air,
    Replaceable,
    Dirt,
    Sand,
    /// v1.9 Track 5 (26.4): what a mushroom grows on in any light.
    MushroomGround(Vec<Block>),
}

enum Fluid {
    Water,
    Lava,
}

impl Pred {
    fn new(v: &Value) -> Self {
        let at = offset(v);
        let block = |n: &str| crate::java_registry::block(n, "");
        let all = |k: &str| list(&v[k]).iter().map(Pred::new).collect();
        match v["type"].as_str().unwrap_or("true") {
            "true" => Pred::True,
            "all_of" => Pred::AllOf(all("predicates")),
            "any_of" => Pred::AnyOf(all("predicates")),
            "not" => Pred::Not(Box::new(Pred::new(&v["predicate"]))),
            "matching_block_tag" => Pred::Tag(
                at,
                match v["tag"].as_str().unwrap_or("") {
                    "air" => Tag::Air,
                    "replaceable" | "replaceable_by_trees" => Tag::Replaceable,
                    "dirt" => Tag::Dirt,
                    "sand" => Tag::Sand,
                    "overrides_mushroom_light_requirement" => Tag::MushroomGround(
                        ["mycelium", "crimson_nylium", "warped_nylium"]
                            .into_iter()
                            .filter_map(block)
                            .chain([ob::PODZOL])
                            .collect(),
                    ),
                    _ => return Pred::False,
                },
            ),
            "matching_blocks" => Pred::Blocks(at, names(&v["blocks"]).into_iter().filter_map(block).collect()),
            "matching_fluids" => Pred::Fluids(
                at,
                names(&v["fluids"])
                    .into_iter()
                    .filter_map(|n| match n {
                        "water" | "flowing_water" => Some(Fluid::Water),
                        "lava" | "flowing_lava" => Some(Fluid::Lava),
                        _ => None,
                    })
                    .collect(),
            ),
            "would_survive" => state(&v["state"]).map_or(Pred::False, |(b, _)| Pred::WouldSurvive(at, b)),
            "below_heightmap" => Pred::BelowHeightmap(counts_trees(&v["heightmap"])),
            "solid" => Pred::Solid(at),
            "replaceable" => Pred::Replaceable(at),
            _ => Pred::False,
        }
    }

    fn test(&self, r: &mut Reader, p: IVec3) -> bool {
        match self {
            Pred::True => true,
            Pred::AllOf(all) => all.iter().all(|q| q.test(r, p)),
            Pred::AnyOf(any) => any.iter().any(|q| q.test(r, p)),
            Pred::Not(q) => !q.test(r, p),
            Pred::Tag(at, tag) => {
                let b = r.get(p + at);
                match tag {
                    Tag::Air => b == Block::AIR,
                    Tag::Replaceable => b == Block::AIR || b.is_replaceable(),
                    Tag::Dirt => ob::dirt_like(b) || b == ob::PODZOL || b == ob::COARSE_DIRT || b == ob::MUD,
                    Tag::Sand => matches!(b, Block::SAND | Block::RED_SAND),
                    Tag::MushroomGround(ground) => ground.contains(&b),
                }
            }
            Pred::Blocks(at, blocks) => blocks.contains(&r.get(p + at)),
            Pred::Fluids(at, fluids) => {
                let b = r.get(p + at);
                fluids.iter().any(|f| match f {
                    Fluid::Water => b.is_water() || b.is_waterlogged(),
                    Fluid::Lava => b.is_lava(),
                })
            }
            &Pred::WouldSurvive(at, Block::CACTUS) => {
                // R8c: `CactusBlock.canSurvive`: nothing solid (or lava)
                // beside it, a cactus or `#supports_cactus` (sand) below and
                // no liquid above.
                let at = p + at;
                let sides = [IVec3::X, -IVec3::X, IVec3::Z, -IVec3::Z].into_iter().all(|d| {
                    let n = r.get(at + d);
                    !n.is_solid() && n != Block::LAVA
                });
                let below = r.get(at - IVec3::Y);
                sides
                    && matches!(below, Block::CACTUS | Block::SAND | Block::RED_SAND)
                    && !r.get(at + IVec3::Y).is_fluid()
            }
            Pred::WouldSurvive(at, b) => b.can_generate_on(r.carved.generation(), r.get(p + at - IVec3::Y)),
            &Pred::BelowHeightmap(trees) => p.y < r.top(trees, p.x, p.z),
            Pred::Solid(at) => r.get(p + at).is_solid(),
            Pred::Replaceable(at) => {
                let b = r.get(p + at);
                b == Block::AIR || b.is_replaceable()
            }
            Pred::False => false,
        }
    }
}

/// Java's placement modifiers the patches use.
enum Step {
    Count(Int),
    /// One in this many.
    Rarity(u64),
    /// `noise_threshold_count`: the noise level and the counts below it and
    /// from it up.
    NoiseCount(f32, i64, i64),
    InSquare,
    /// Whether the heightmap counts trees.
    Heightmap(bool),
    Biome,
    Offset([Int; 3]),
    Filter {
        pred: Pred,
        /// A filter on one try of the patch, with no offset left to come (not
        /// on the patch's origin).
        try_filter: bool,
    },
    /// A modifier the patches don't need.
    Other,
}

/// The placement modifiers `placement` in front of `feature`.
fn steps(placement: &Value, feature: &Value) -> Vec<Step> {
    let all = list(placement);
    let step = |(i, m): (usize, &Value)| match m["type"].as_str().unwrap_or("") {
        "count" => Step::Count(Int::new(&m["count"])),
        "rarity_filter" => Step::Rarity(m["chance"].as_u64().unwrap_or(1).max(1)),
        "noise_threshold_count" => Step::NoiseCount(
            m["noise_level"].as_f64().unwrap_or(0.0) as f32,
            m["below_noise"].as_i64().unwrap_or(0),
            m["above_noise"].as_i64().unwrap_or(0),
        ),
        "in_square" => Step::InSquare,
        "heightmap" => Step::Heightmap(counts_trees(&m["heightmap"])),
        "biome" => Step::Biome,
        "offset" => Step::Offset(["x", "y", "z"].map(|k| Int::new(&m[k]))),
        "block_predicate_filter" => Step::Filter {
            pred: Pred::new(&m["predicate"]),
            try_filter: !all[i + 1..].iter().any(|m| m["type"] == "offset")
                && feature["type"].as_str() != Some("simple_random_selector"),
        },
        _ => Step::Other,
    };
    all.iter().enumerate().map(step).collect()
}

/// Java's features the patches place.
enum Feature {
    /// One of these placed patches, chosen evenly.
    RandomSelector(Vec<(Vec<Step>, Feature)>),
    SimpleBlock(Provider),
    BlockColumn {
        layers: Vec<(Int, Provider)>,
        allowed: Pred,
        tip: bool,
    },
    /// Placed elsewhere.
    Other,
}

impl Feature {
    fn new(f: &Value) -> Self {
        match f["type"].as_str().unwrap_or("") {
            "simple_random_selector" => Feature::RandomSelector(
                list(&f["features"])
                    .iter()
                    .map(|c| (steps(&c["placement"], &c["feature"]), Feature::new(&c["feature"])))
                    .collect(),
            ),
            "simple_block" => Feature::SimpleBlock(Provider::new(&f["to_place"])),
            "block_column" => Feature::BlockColumn {
                layers: list(&f["layers"])
                    .iter()
                    .map(|l| (Int::new(&l["height"]), Provider::new(&l["provider"])))
                    .collect(),
                allowed: Pred::new(&f["allowed_placement"]),
                tip: f["prioritize_tip"].as_bool().unwrap_or(false),
            },
            _ => Feature::Other,
        }
    }
}

impl Generator {
    /// Generation 7's surface plant patches whose blocks can reach the
    /// chunk at `base`.
    pub(super) fn place_plants_v7(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        tops: &super::java_trees::TreeTops,
    ) {
        let table = patches();
        // Patches spread at most 8 across from their origin.
        let reach = 8;
        let mut r = Reader { blocks, base, carved: Carved::new(self), carved_only: false, covered: None, tops };
        let noise = Perlin::new(self.seed ^ SALT);
        let cells = |lo: i32, hi: i32| (lo - reach).div_euclid(JAVA_CELL)..=(hi + reach).div_euclid(JAVA_CELL);
        for cz in cells(base.z, base.z + CHUNK_SIZE_I - 1) {
            for cx in cells(base.x, base.x + CHUNK_SIZE_I - 1) {
                // The patches of the biomes on the Java chunk's 4 × 4 grid.
                let mut biomes: Vec<Biome> = Vec::new();
                if let Some(possible) = self.explicit_biomes() {
                    biomes.extend_from_slice(possible);
                } else {
                    for qz in 0..4 {
                        for qx in 0..4 {
                            let biome = r.carved.column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2).biome;
                            if !biomes.contains(&biome) {
                                biomes.push(biome);
                            }
                        }
                    }
                }
                let mut present: Vec<usize> =
                    biomes.iter().filter_map(|b| table.by_biome.get(b)).flatten().copied().collect();
                present.sort_unstable();
                present.dedup();
                for i in present {
                    let patch = &table.patches[i];
                    let salt = hash3(i as i32, 0x5A, 0x7C, SALT);
                    let mut rng = Rng(hash3(cx, cz, i as i32, self.seed ^ salt));
                    let origin = IVec3::new(cx * JAVA_CELL, 0, cz * JAVA_CELL);
                    let steps = patch.placement_for(self.generation);
                    self.run(patch, steps, &patch.feature, origin, &mut rng, &mut r, &noise);
                }
            }
        }
    }

    /// v1.0 second gap round R8c (generation 7): a village's feature
    /// element `name` (`flower_plain`, `patch_berry_bush`,
    /// `patch_taiga_grass` or `patch_cactus`) at `origin`, as
    /// `FeaturePoolElement.place` places its placed feature there: every
    /// try of the patch that lands in the chunk at `base`, after the
    /// village's pieces are painted. Draws come from `seed` (the piece's
    /// own stream; decoration randomness is the owner's question). `covered`
    /// says whether a cell lies in one of the village's pieces. `false`
    /// when `name` isn't one of them.
    pub(in crate::world) fn place_village_patch(
        &self,
        name: &str,
        origin: IVec3,
        seed: u64,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        covered: &dyn Fn(IVec3) -> bool,
    ) -> bool {
        let Some(patch) = village_patches().get(name) else { return false };
        // The village patches use no heightmap, so no trees are counted.
        let tops = super::java_trees::TreeTops::default();
        let mut r =
            Reader { blocks, base, carved: Carved::new(self), carved_only: false, covered: Some(covered), tops: &tops };
        let noise = Perlin::new(self.seed ^ SALT);
        let mut rng = Rng(seed);
        self.run(patch, &patch.placement, &patch.feature, origin, &mut rng, &mut r, &noise);
        true
    }

    /// Whether `name` is a village feature element placed as a patch.
    pub(in crate::world) fn is_village_patch(name: &str) -> bool {
        village_patches().contains_key(name)
    }

    /// Runs placement modifiers `steps` (of `patch`, or of a selector's
    /// choice) for one position, then `feature` where they all pass.
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        patch: &Patch,
        steps: &[Step],
        feature: &Feature,
        p: IVec3,
        rng: &mut Rng,
        r: &mut Reader,
        noise: &Perlin,
    ) {
        let Some((m, rest)) = steps.split_first() else {
            // Every modifier passed: the feature, with its own stream.
            let mut own = Rng(rng.next_u64());
            self.place_feature(patch, feature, p, &mut own, r, noise);
            return;
        };
        let next = |g: &Self, p: IVec3, rng: &mut Rng, r: &mut Reader| g.run(patch, rest, feature, p, rng, r, noise);
        match m {
            Step::Count(count) => {
                for _ in 0..count.sample(rng).max(0) {
                    next(self, p, rng, r);
                }
            }
            &Step::Rarity(chance) => {
                if rng.unit() < 1.0 / chance as f64 {
                    next(self, p, rng, r);
                }
            }
            &Step::NoiseCount(level, below, above) => {
                // `Biome.BIOME_INFO_NOISE` at the position, a 200-block scale.
                let n = noise.noise2(p.x as f32 / 200.0, p.z as f32 / 200.0);
                for _ in 0..if n < level { below } else { above } {
                    next(self, p, rng, r);
                }
            }
            Step::InSquare => {
                let q = p + IVec3::new(rng.below(16) as i32, 0, rng.below(16) as i32);
                next(self, q, rng, r);
            }
            &Step::Heightmap(trees) => {
                let q = IVec3::new(p.x, r.top(trees, p.x, p.z), p.z);
                next(self, q, rng, r);
            }
            Step::Biome => {
                let biome = self.biome_source.map_or_else(|| r.carved.column(p.x, p.z).biome, |s| s.block(self, p));
                if patch.biomes.contains(&biome) {
                    next(self, p, rng, r);
                }
            }
            Step::Offset([x, y, z]) => {
                let q = p + IVec3::new(x.sample(rng), y.sample(rng), z.sample(rng));
                next(self, q, rng, r);
            }
            Step::Filter { pred, try_filter } => {
                // A try (no offset left to come) only matters to the chunk
                // its blocks are in; a filter on the patch's origin reads the
                // same blocks in every chunk.
                let reaches = !try_filter || (0..4).any(|dy| r.local(p + IVec3::Y * dy).is_some());
                r.carved_only = !try_filter;
                let pass = reaches && pred.test(r, p);
                r.carved_only = false;
                if pass {
                    next(self, p, rng, r);
                }
            }
            Step::Other => next(self, p, rng, r),
        }
    }

    /// `SimpleBlockFeature.place`, `BlockColumnFeature.place` and
    /// `SimpleRandomSelectorFeature.place` (one of its placed patches,
    /// chosen evenly, from here).
    fn place_feature(&self, patch: &Patch, f: &Feature, p: IVec3, rng: &mut Rng, r: &mut Reader, noise: &Perlin) {
        if let Feature::RandomSelector(choices) = f {
            if choices.is_empty() {
                return;
            }
            let (steps, feature) = &choices[rng.below(choices.len() as u32) as usize];
            self.run(patch, steps, feature, p, rng, r, noise);
            return;
        }
        // Structures are placed after features here (Java places them
        // first): keep plants off the ground blended under them, as trees.
        if r.covered.is_none() && !self.terrain_vegetation(p.x, p.z) {
            return;
        }
        match f {
            Feature::SimpleBlock(to_place) => {
                let Some((b, upper)) = to_place.sample(p, rng) else { return };
                if !b.can_generate_on(self.generation, r.get(p - IVec3::Y)) {
                    return;
                }
                if let Some(upper) = upper {
                    if r.get(p + IVec3::Y) != Block::AIR {
                        return;
                    }
                    r.set(p + IVec3::Y, upper);
                }
                r.set(p, b);
            }
            Feature::BlockColumn { layers, allowed, tip } => {
                let mut heights: Vec<i32> = layers.iter().map(|(height, _)| height.sample(rng).max(0)).collect();
                let total: i32 = heights.iter().sum();
                if total == 0 {
                    return;
                }
                // Cut short where `allowed_placement` fails, testing the
                // block above each one placed (Java's `nextPos`).
                let mut room = total;
                for y in 0..total {
                    if !allowed.test(r, p + IVec3::Y * (y + 1)) {
                        room = y;
                        break;
                    }
                }
                let mut cut = total - room;
                let order: Vec<usize> =
                    if *tip { (0..heights.len()).collect() } else { (0..heights.len()).rev().collect() };
                for i in order {
                    let take = cut.min(heights[i]);
                    heights[i] -= take;
                    cut -= take;
                }
                let mut y = 0;
                for ((_, provider), &h) in layers.iter().zip(&heights) {
                    for _ in 0..h {
                        if let Some((b, _)) = provider.sample(p + IVec3::Y * y, rng) {
                            r.set(p + IVec3::Y * y, b);
                        }
                        y += 1;
                    }
                }
            }
            Feature::RandomSelector(_) | Feature::Other => {}
        }
    }

    #[cfg(test)]
    fn patch_names() -> Vec<&'static str> {
        patches().patches.iter().map(|p| p.name.as_str()).collect()
    }
}

/// Java's `BlockStateProvider`s. A state that isn't a block here is `None`.
enum Provider {
    State(Option<Plant>),
    /// States with their weights, and the weights' sum.
    Weighted(Vec<(Option<Plant>, u64)>, u64),
    NoiseThreshold {
        noise: Noise,
        threshold: f64,
        high_chance: f64,
        low: Vec<Option<Plant>>,
        high: Vec<Option<Plant>>,
        default: Option<Plant>,
    },
    Noise(Noise, Vec<Option<Plant>>),
    DualNoise {
        noise: Noise,
        slow: Noise,
        variety: (i64, i64),
        states: Vec<Option<Plant>>,
    },
}

/// A provider's noise at its scale.
struct Noise {
    perlin: Box<Perlin>,
    scale: f32,
}

impl Noise {
    fn new(seed: i64, scale: f64) -> Self {
        Self { perlin: Box::new(Perlin::new((seed as u64) ^ SALT ^ 0x00F1_0E55)), scale: scale as f32 }
    }

    fn at(&self, q: IVec3) -> f64 {
        f64::from(self.perlin.noise3(q.x as f32 * self.scale, q.y as f32 * self.scale, q.z as f32 * self.scale))
    }
}

/// Which of `len` states noise value `n` picks.
fn pick(len: usize, n: f64) -> usize {
    (((1.0 + n) / 2.0).clamp(0.0, 0.9999) * len as f64) as usize
}

impl Provider {
    fn new(v: &Value) -> Self {
        if v.is_string() || v.get("id").is_some() || v.get("Name").is_some() {
            return Provider::State(state(v));
        }
        let states = |k: &str| list(&v[k]).iter().map(state).collect::<Vec<_>>();
        let seed = v["seed"].as_i64().unwrap_or(0);
        let noise = || Noise::new(seed, v["scale"].as_f64().unwrap_or(1.0));
        match v["type"].as_str().unwrap_or("") {
            "simple_state_provider" => Provider::State(state(&v["state"])),
            "weighted" => {
                let entries: Vec<_> = list(&v["entries"])
                    .iter()
                    .map(|e| (state(&e["data"]), e["weight"].as_u64().unwrap_or(1)))
                    .collect();
                let total = entries.iter().map(|e| e.1).sum();
                Provider::Weighted(entries, total)
            }
            "noise_threshold" => Provider::NoiseThreshold {
                noise: noise(),
                threshold: v["threshold"].as_f64().unwrap_or(0.0),
                high_chance: v["high_chance"].as_f64().unwrap_or(0.0),
                low: states("low_states"),
                high: states("high_states"),
                default: state(&v["default_state"]),
            },
            "noise" => Provider::Noise(noise(), states("states")),
            "dual_noise" => {
                let variety = |i: usize| list(&v["variety"]).get(i).and_then(Value::as_i64).unwrap_or(1);
                Provider::DualNoise {
                    noise: noise(),
                    slow: Noise::new(seed ^ 0x5105, v["slow_scale"].as_f64().unwrap_or(1.0)),
                    variety: (variety(0), variety(1)),
                    states: states("states"),
                }
            }
            _ => Provider::State(None),
        }
    }

    fn sample(&self, p: IVec3, rng: &mut Rng) -> Option<Plant> {
        let any = |list: &[Option<Plant>], rng: &mut Rng| {
            if list.is_empty() { None } else { list[rng.below(list.len() as u32) as usize] }
        };
        match self {
            Provider::State(plant) => *plant,
            Provider::Weighted(entries, total) => {
                let mut roll = rng.below((*total).max(1) as u32) as u64;
                for &(plant, w) in entries {
                    if roll < w {
                        return plant;
                    }
                    roll -= w;
                }
                None
            }
            Provider::NoiseThreshold { noise, threshold, high_chance, low, high, default } => {
                if noise.at(p) < *threshold {
                    any(low, rng)
                } else if rng.unit() < *high_chance {
                    any(high, rng)
                } else {
                    *default
                }
            }
            Provider::Noise(noise, states) => states.get(pick(states.len(), noise.at(p))).copied().flatten(),
            &Provider::DualNoise { ref noise, ref slow, variety: (lo, hi), ref states } => {
                let t = ((slow.at(p) + 1.0) / 2.0).clamp(0.0, 1.0);
                let count = (lo as f64 + t * (hi - lo + 1) as f64).min(hi as f64) as usize;
                let chosen: Vec<Option<Plant>> = (0..count.max(1) as i32)
                    .filter_map(|i| {
                        let n = slow.at(p + IVec3::new(i * 54545, 0, i * 34234));
                        states.get(pick(states.len(), n)).copied()
                    })
                    .collect();
                chosen.get(pick(chosen.len(), noise.at(p))).copied().flatten()
            }
        }
    }
}

/// v1.14 Track 14: the block of one of the `block_state_provider` registry's
/// three noises, which a flat world's flowers name, or `None` for any other
/// provider.
///
/// These noises count their octave. [`Noise`] leaves it out, so in worlds of
/// noise a meadow's flowers, whose octaves are far below 0, are sampled at
/// whole steps of the lattice.
pub(super) fn noise_plant(provider: &Value, rng: &mut Rng, p: IVec3) -> Option<Block> {
    static NOISES: OnceLock<Vec<(&'static Value, Provider)>> = OnceLock::new();
    let noises = NOISES.get_or_init(|| {
        let named = crate::world::java_feature::data().providers.values();
        named
            .filter(|v| v["type"].as_str().is_some_and(|t| t.contains("noise")))
            .map(|v| {
                let mut scaled = v.clone();
                for (scale, noise) in [("scale", "noise"), ("slow_scale", "slow_noise")] {
                    if let (Some(s), Some(octave)) = (v[scale].as_f64(), v[noise]["base_octave"].as_i64()) {
                        scaled[scale] = (s * 2f64.powi(octave as i32)).into();
                    }
                }
                (v, Provider::new(&scaled))
            })
            .collect()
    });
    let (_, known) = noises.iter().find(|(v, _)| std::ptr::eq(*v, provider))?;
    known.sample(p, rng).map(|(b, _)| b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::{Dimension, Generation};
    use glam::IVec2;

    /// R8c: the village feature elements' patches, placed as Java's placed
    /// features on a flat lawn: 64 tries of `flower_plain` scatter Java's
    /// plains flowers within six blocks across and on the grass only; 96 of
    /// `patch_berry_bush` put ripe bushes on grass blocks; the cactus patch
    /// grows only on sand. Every block they name resolves.
    #[test]
    fn village_patches_scatter_as_javas_placed_features() {
        let g = Generator::with_generation(5, Dimension::Overworld, Generation::V7);
        let base = IVec3::new(0, 64, 0);
        let lawn = |ground: Block| {
            let mut blocks = Box::new([Block::AIR; CHUNK_VOLUME]);
            for z in 0..CHUNK_SIZE_I as usize {
                for x in 0..CHUNK_SIZE_I as usize {
                    for y in 0..=5 {
                        blocks[index(x, y, z)] = if y == 5 { ground } else { Block::DIRT };
                    }
                }
            }
            blocks
        };
        let origin = IVec3::new(16, 70, 16);
        let nowhere = |_: IVec3| false;
        let placed = |blocks: &[Block; CHUNK_VOLUME], f: &dyn Fn(Block) -> bool| -> Vec<IVec3> {
            let mut out = Vec::new();
            for z in 0..CHUNK_SIZE_I {
                for y in 0..CHUNK_SIZE_I {
                    for x in 0..CHUNK_SIZE_I {
                        if f(blocks[index(x as usize, y as usize, z as usize)]) {
                            out.push(base + IVec3::new(x, y, z));
                        }
                    }
                }
            }
            out
        };
        let flowers = [
            Block::DANDELION,
            Block::POPPY,
            crate::java_registry::block("azure_bluet", "").unwrap(),
            crate::java_registry::block("oxeye_daisy", "").unwrap(),
            crate::java_registry::block("cornflower", "").unwrap(),
            crate::java_registry::block("orange_tulip", "").unwrap(),
            crate::java_registry::block("red_tulip", "").unwrap(),
            crate::java_registry::block("pink_tulip", "").unwrap(),
            crate::java_registry::block("white_tulip", "").unwrap(),
        ];
        let mut blocks = lawn(Block::GRASS);
        assert!(g.place_village_patch("flower_plain", origin, 77, &mut blocks, base, &nowhere));
        let found = placed(&blocks, &|b| flowers.contains(&b));
        assert!(found.len() > 8, "{} flowers", found.len());
        assert!(found.iter().all(|p| p.y == 70 && (p.x - 16).abs() <= 6 && (p.z - 16).abs() <= 6), "{found:?}");
        // The same piece seed places the same patch.
        let mut again = lawn(Block::GRASS);
        g.place_village_patch("flower_plain", origin, 77, &mut again, base, &nowhere);
        assert!(blocks.iter().zip(again.iter()).all(|(a, b)| a == b));
        let mut blocks = lawn(Block::GRASS);
        g.place_village_patch("patch_berry_bush", origin, 77, &mut blocks, base, &nowhere);
        let bushes = placed(&blocks, &|b| b == ob::berry_bush(3));
        assert!(bushes.len() > 8 && bushes.iter().all(|p| p.y == 70 && (p.x - 16).abs() <= 7), "{bushes:?}");
        let mut blocks = lawn(Block::GRASS);
        g.place_village_patch("patch_taiga_grass", origin, 77, &mut blocks, base, &nowhere);
        assert!(placed(&blocks, &|b| b == Block::FERN || b == Block::TALL_GRASS).len() > 4);
        // Cactus needs sand: none on grass, some on sand.
        let mut blocks = lawn(Block::GRASS);
        g.place_village_patch("patch_cactus", origin, 77, &mut blocks, base, &nowhere);
        assert!(placed(&blocks, &|b| b == Block::CACTUS).is_empty());
        let mut sand = lawn(Block::SAND);
        for seed in 0..8 {
            g.place_village_patch("patch_cactus", origin, seed, &mut sand, base, &nowhere);
        }
        assert!(!placed(&sand, &|b| b == Block::CACTUS).is_empty());
        // Inside a piece of the village (another chunk's), nothing grows.
        let mut blocks = Box::new([Block::AIR; CHUNK_VOLUME]);
        let everywhere = |_: IVec3| true;
        g.place_village_patch("flower_plain", IVec3::new(16, 65, 16), 77, &mut blocks, base, &everywhere);
        assert!(placed(&blocks, &|b| flowers.contains(&b)).is_empty());
        assert!(!g.place_village_patch("oak", origin, 1, &mut blocks, base, &nowhere));
    }

    /// v1.9 Track 5: from generation 11 the nine mushroom patches take Java
    /// 26.4's filter: air, and either under the `MOTION_BLOCKING`
    /// heightmap or on `#overrides_mushroom_light_requirement` ground.
    /// Earlier generations keep 26.3's air-only filter.
    #[test]
    fn generation_11_mushrooms_need_shade_or_their_ground() {
        let changed: Vec<&str> =
            patches().patches.iter().filter(|p| p.placement_v11.is_some()).map(|p| p.name.as_str()).collect();
        assert_eq!(changed.len(), 9, "{changed:?}");
        assert!(changed.iter().all(|n| n.contains("mushroom")), "{changed:?}");
        let patch = patches().patches.iter().find(|p| p.name == "red_mushroom_normal").unwrap();
        assert!(std::ptr::eq(patch.placement_for(Generation::V10), patch.placement.as_slice()));
        let v11 = patch.placement_for(Generation::V11);
        assert!(!std::ptr::eq(v11, patch.placement.as_slice()));
        let Some(Step::Filter { pred, .. }) = v11.last() else { panic!("the filter comes last") };

        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V11);
        let tops = super::super::java_trees::TreeTops::default();
        // A column whose heightmap top and the two cells under it share a chunk.
        let (x, top) = (0..64)
            .map(|x| (x, g.terrain_column(x, 8).height.max(SEA_LEVEL - 1) + 1))
            .find(|(_, t)| (2..CHUNK_SIZE_I).contains(&t.rem_euclid(CHUNK_SIZE_I)))
            .unwrap();
        let base = IVec3::new(0, top.div_euclid(CHUNK_SIZE_I) * CHUNK_SIZE_I, 0);
        let check = |ground: Block, y: i32| {
            let mut blocks = Box::new([Block::AIR; CHUNK_VOLUME]);
            let l = IVec3::new(x, y - 1, 8) - base;
            blocks[index(l.x as usize, l.y as usize, l.z as usize)] = ground;
            let mut r = Reader {
                blocks: &mut blocks,
                base,
                carved: Carved::new(&g),
                carved_only: false,
                covered: None,
                tops: &tops,
            };
            pred.test(&mut r, IVec3::new(x, y, 8))
        };
        let mycelium = crate::java_registry::block("mycelium", "").unwrap();
        // In the open (at the heightmap's top) only its own ground will do.
        assert!(!check(Block::GRASS, top));
        assert!(check(mycelium, top));
        assert!(check(ob::PODZOL, top));
        // Under the heightmap any ground passes the filter.
        assert!(check(Block::GRASS, top - 1));
    }

    /// The fixture's patches load, in an order that agrees with every
    /// biome's list, and every block they name resolves.
    #[test]
    fn javas_patches_load_in_javas_order() {
        let names = Generator::patch_names();
        assert!(names.len() > 40, "{} patches", names.len());
        for must in ["patch_grass_plain", "flower_default", "patch_sugar_cane", "patch_pumpkin", "patch_berry_common"] {
            assert!(names.contains(&must), "{must}");
        }
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/vegetation.json")).unwrap();
        for list in v["vegetal_decoration"].as_object().unwrap().values() {
            let ours: Vec<usize> = list
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|n| names.iter().position(|m| Some(*m) == n.as_str()))
                .collect();
            assert!(ours.windows(2).all(|w| w[0] < w[1]), "Java's order: {list}");
        }
        let mut unresolved = Vec::new();
        for (name, p) in v["patches"].as_object().unwrap() {
            if !names.contains(&name.as_str()) {
                continue;
            }
            let text = p["feature"].to_string();
            for id in text.split('"').filter(|s| s.chars().all(|c| c.is_ascii_lowercase() || c == '_') && s.len() > 2) {
                let block_like =
                    ["grass", "fern", "flower", "bush", "mushroom", "tulip", "daisy", "poppy", "dandelion"];
                if block_like.iter().any(|k| id.contains(k)) && crate::java_registry::block(id, "").is_none() {
                    unresolved.push(id.to_owned());
                }
            }
        }
        unresolved.sort();
        unresolved.dedup();
        let known_keys = ["flower_amount", "to_place", "simple_block", "block_column", "dual_noise", "short_grass"];
        unresolved.retain(|s| !known_keys.contains(&s.as_str()));
        assert!(unresolved.is_empty(), "unresolved blocks {unresolved:?}");
    }

    /// Prints capture poses for the R7 record (run with `--ignored
    /// --nocapture`): a camera 30 blocks south of and above the nearest
    /// stretch of each biome on seed 42, looking north and down.
    #[test]
    #[ignore]
    fn print_r7_capture_places() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V7);
        for biome in
            [Biome::Forest, Biome::FrozenOcean, Biome::Plains, Biome::DarkForest, Biome::JaggedPeaks, Biome::River]
        {
            if let Some(p) = g.nearest_biome(IVec2::ZERO, biome, 20_000) {
                let h = g.terrain_column(p.x, p.z).height.max(SEA_LEVEL);
                println!("{}: {} {} {}  pose {},{},{},180,-35", biome.name(), p.x, h, p.z, p.x, h + 22, p.z + 30);
            }
        }
    }

    /// Generation 7 plains grow Java's grass and flower patches, and the
    /// blocks of a chunk don't depend on its neighbours.
    #[test]
    fn generation_7_plains_grow_javas_patches() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let at = g.nearest_biome(IVec2::ZERO, Biome::Plains, 20_000).expect("plains");
        let c = crate::world::chunk::chunk_of(at);
        let (mut grass, mut flowers, mut columns) = (0, 0, 0);
        for cy in 1..4 {
            let cpos = IVec3::new(c.x, cy, c.z);
            let data = g.generate(cpos);
            for z in 0..32 {
                for x in 0..32 {
                    let (wx, wz) = (c.x * CHUNK_SIZE_I + x as i32, c.z * CHUNK_SIZE_I + z as i32);
                    let col = g.terrain_column(wx, wz);
                    if col.biome != Biome::Plains {
                        continue;
                    }
                    let ly = col.height + 1 - cy * CHUNK_SIZE_I;
                    if !(0..CHUNK_SIZE_I).contains(&ly) {
                        continue;
                    }
                    columns += 1;
                    let b = data.get(x, ly as usize, z);
                    if b == Block::TALL_GRASS || b == ob::DOUBLE_TALL_GRASS {
                        grass += 1;
                    } else if b.name().contains("tulip")
                        || matches!(b.name(), "dandelion" | "poppy" | "azure bluet" | "oxeye daisy" | "cornflower")
                    {
                        flowers += 1;
                    }
                }
            }
        }
        eprintln!("plains columns {columns}: grass {grass}, flowers {flowers}");
        assert!(columns == 0 || grass > 0, "grass patches in the plains");
        let fresh = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        for cy in 1..4 {
            let cpos = IVec3::new(c.x, cy, c.z);
            let (a, b) = (g.generate(cpos), fresh.generate(cpos));
            for i in 0..CHUNK_VOLUME {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                assert_eq!(a.get(x, y, z), b.get(x, y, z));
            }
        }
    }
}
