//! Java 26.3's configured features, read from Java's own data (v1.0 second
//! gap round R7b, GEN-02c and GEN-03).
//!
//! `tests/fixtures/java/26.3/features.json` (written by
//! `tools/extract_java_feature_fixtures.py` from the pinned server jar)
//! holds the placed and configured features generation 7 places from data:
//! every tree selector and tree, the lush caves', dripstone caves' and deep
//! dark's features, the ocean vegetation, bamboo, vines, pale moss patches,
//! ice spikes and sulfur pools, with the block state providers and block
//! tags they use. This module reads that data and runs the features on a
//! [`Level`]: [`tree`] is Java's `TreeFeature` (trunk, foliage and root
//! placers, feature sizes and decorators) and the huge mushrooms, [`cave`]
//! the cave features and [`plants`] the ocean and surface ones. Placement
//! (counts, heights, heightmaps, biomes) is `world::terrain::java_placed`.
//!
//! v1.9 Track 5 adds Java 26.4's ice caves from
//! `tests/fixtures/java/26.4/ice_caves.json` (generation 11): their placed
//! and configured features, block tags and feature steps, which 26.3's
//! data lacks.
//!
//! Random draws are the engine's (FE-01): Java's `nextInt`, `nextFloat`
//! and `nextBoolean` become [`Rng::below`] and [`Rng::unit`] on the
//! engine's streams, in Java's order where the order matters to the shape.

use std::cell::RefCell;
use std::sync::OnceLock;

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use super::biome_plants as bp;
use super::block::{Block, Facing};
use super::cave_blocks::{self as cb, Multiface};
use super::nether_biome_blocks::Vine;
use super::overworld_blocks::{self as ob, Thickness};
use super::structure::Rng;

pub mod cave;
pub mod crevasse;
pub mod pillar;
pub mod plants;
pub mod tree;

/// The fixture, parsed once.
pub struct Data {
    pub placed: FxHashMap<String, Value>,
    pub configured: FxHashMap<String, Value>,
    pub providers: FxHashMap<String, Value>,
    /// Block tags as sets of [`norm`]ed ids; `water` sets the flag below.
    tags: FxHashMap<String, (FxHashSet<u16>, bool)>,
    /// Each Overworld biome's feature steps (Java's `GenerationStep`).
    pub steps: FxHashMap<String, Vec<Vec<String>>>,
    /// v1.14 Track 14: Java 26.4.1's whole lists, which Superflat worlds run
    /// (`world::terrain::flat`), of every biome of the three dimensions and
    /// The Void.
    pub flat_steps: FxHashMap<String, Vec<Vec<String>>>,
    /// The configured features 26.4.1 has otherwise than the tables above,
    /// which worlds of noise keep.
    changed: FxHashMap<String, Value>,
}

pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/features.json"))
            .expect("features fixture");
        // v1.9 Track 5: Java 26.4's ice caves (generation 11), whose
        // features, tags and steps join 26.3's where 26.3 lacks the name.
        let ice: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4/ice_caves.json"))
            .expect("ice caves fixture");
        // v1.14 Track 14: what Superflat worlds decorate with besides. No
        // name in the older two reaches one only this file has.
        let flat: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4.1/flat_features.json"))
            .expect("flat features fixture");
        let table = |k: &str| -> FxHashMap<String, Value> {
            let mut t: FxHashMap<String, Value> =
                v[k].as_object().into_iter().flatten().map(|(n, x)| (n.clone(), x.clone())).collect();
            for (n, x) in ice[k].as_object().into_iter().chain(flat[k].as_object()).flatten() {
                t.entry(n.clone()).or_insert_with(|| x.clone());
            }
            t
        };
        let mut tags = FxHashMap::default();
        let ice_tags =
            ice["tags"].as_object().into_iter().flatten().filter(|(n, _)| v["tags"].get(n.as_str()).is_none());
        let flat_tags = flat["tags"].as_object().into_iter().flatten();
        for (name, ids) in v["tags"].as_object().into_iter().flatten().chain(ice_tags).chain(flat_tags) {
            let mut set = FxHashSet::default();
            let mut water = false;
            for id in ids.as_array().into_iter().flatten().filter_map(Value::as_str) {
                if id == "water" {
                    water = true;
                }
                if let Some(b) = crate::java_registry::block(id, "") {
                    set.insert(norm(b));
                }
            }
            tags.insert(name.clone(), (set, water));
        }
        let biome_steps = |(biome, steps): (&String, &Value)| {
            let steps = steps
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| s.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect())
                .collect();
            (biome.clone(), steps)
        };
        let steps = v["steps"]
            .as_object()
            .into_iter()
            .flatten()
            .chain(ice["steps"].as_object().into_iter().flatten())
            .map(biome_steps)
            .collect();
        let flat_steps = flat["steps"].as_object().into_iter().flatten().map(biome_steps).collect();
        let changed = flat["changed"].as_object().into_iter().flatten().map(|(n, x)| (n.clone(), x.clone())).collect();
        Data {
            placed: table("placed"),
            configured: table("configured"),
            providers: table("providers"),
            tags,
            steps,
            flat_steps,
            changed,
        }
    })
}

/// A Java id without its `minecraft:` namespace. Features ask this of every
/// block they test, so it is a plain prefix check
/// (`trim_start_matches` sets up a substring search each time).
#[inline]
pub fn bare(mut id: &str) -> &str {
    while let Some(rest) = id.strip_prefix("minecraft:") {
        id = rest;
    }
    id
}

/// A block without its orientation or water, as tags list it.
pub fn norm(b: Block) -> u16 {
    b.canonical().base().0
}

/// Whether `b` is in Java's block tag `tag`.
pub fn in_tag(tag: &str, b: Block) -> bool {
    let tag = bare(tag.trim_start_matches('#'));
    match tag {
        "air" => b == Block::AIR,
        "leaves" => b.is_leaves(),
        "logs" | "logs_that_burn" => b.is_log(),
        _ => data().tags.get(tag).is_some_and(|(set, water)| (*water && b.is_water()) || set.contains(&norm(b))),
    }
}

/// v1.1 Track 5: whether [`in_tag`] knows the block tag `tag`.
pub fn knows_tag(tag: &str) -> bool {
    let tag = bare(tag.trim_start_matches('#'));
    matches!(tag, "air" | "leaves" | "logs" | "logs_that_burn") || data().tags.contains_key(tag)
}

/// v1.1 Track 5: one state of each block in the tag `tag` (cold path, for
/// tooltips), in id order.
pub fn tag_blocks(tag: &str) -> Vec<Block> {
    let mut seen = rustc_hash::FxHashSet::default();
    (0..crate::world::block::STATE_CAPACITY as u16)
        .map(Block)
        .filter(|&b| b.name() != "unknown" && !b.name().is_empty() && in_tag(tag, b) && !b.is_water())
        .filter(|&b| seen.insert(norm(b)))
        .collect()
}

/// Whether `b` is one of the blocks a `HolderSet` names: a `#tag`, an id
/// or a list of ids.
pub fn in_set(set: &Value, b: Block) -> bool {
    match set {
        Value::String(s) if s.starts_with('#') => in_tag(s, b),
        Value::String(s) => is_block(s, b),
        Value::Array(a) => a.iter().any(|v| in_set(v, b)),
        _ => false,
    }
}

/// Whether `b` is the block Java calls `id` (any of its states).
pub fn is_block(id: &str, b: Block) -> bool {
    let id = bare(id);
    match id {
        "air" | "cave_air" | "void_air" => b == Block::AIR,
        // Asked of open air by the thousand, and no other id is air.
        _ if b == Block::AIR => false,
        "water" => b.is_water(),
        "lava" => b == Block::LAVA,
        _ => named(id).is_some_and(|x| norm(x) == norm(b)),
    }
}

/// The block Java calls `id`, remembered by the thread: a sculk patch asks
/// for the same few at every block it looks at, and working one out goes
/// through the names of them all.
fn named(id: &str) -> Option<Block> {
    thread_local!(static NAMED: RefCell<FxHashMap<Box<str>, Option<Block>>> = RefCell::default());
    NAMED.with_borrow_mut(|known| {
        known.get(id).copied().unwrap_or_else(|| {
            let block = crate::java_registry::block(id, "");
            known.insert(id.into(), block);
            block
        })
    })
}

/// Where a feature reads and writes blocks.
pub trait Level {
    fn get(&mut self, p: IVec3) -> Block;
    fn set(&mut self, p: IVec3, b: Block);
    /// The first free height of `MOTION_BLOCKING_NO_LEAVES` over `(x, z)`.
    fn ground_top(&mut self, x: i32, z: i32) -> i32;
    /// The first free height of Java heightmap `kind` (`WORLD_SURFACE`,
    /// `OCEAN_FLOOR`, `MOTION_BLOCKING`, their `_WG` forms) over `(x, z)`.
    fn heightmap(&mut self, kind: &str, x: i32, z: i32) -> i32 {
        let _ = kind;
        self.ground_top(x, z)
    }
    /// v1.2 Track 8: the world generation placing the feature, for the
    /// changes later generations make (kelp and cave vine ages and vines
    /// on leaves from generation 9). Features placed while the game runs
    /// (saplings, bone meal) are the latest's.
    fn generation(&self) -> crate::world::terrain::Generation {
        crate::world::terrain::Generation::LATEST
    }
    /// The block's own support check, used by bamboo and lush cave features
    /// with their own placement rules.
    fn block_support(&self, plant: Block, below: Block) -> bool {
        plant.can_generate_on(self.generation(), below)
    }
    /// Ordinary plants in a running world also take every soil of their
    /// tag ([`super::plant_soils`]).
    fn stands(&self, plant: Block, below: Block) -> bool {
        self.block_support(plant, below)
    }
    /// v1.14 Track 14: `Feature.place` of the kinds [`place`] lacks, which
    /// worlds of noise place from code of their own.
    fn place_other(&mut self, _cfg: &Value, _rng: &mut Rng, _p: IVec3) -> bool {
        false
    }
    /// v1.14 Track 14: how many blocks `multiface_growth` looks each way,
    /// of its `search_range`. Java sets out from the origin again at every
    /// step (`pos.setWithOffset(origin, searchDirection)`) and so sees the
    /// first one only. Worlds of noise look the whole way, as they have
    /// since their caves were first made.
    fn growth_search(&self, search_range: i32) -> i32 {
        search_range
    }
    /// A block of a provider [`provide`] lacks.
    fn provide_other(&mut self, _provider: &Value, _rng: &mut Rng, _p: IVec3) -> Option<Block> {
        None
    }
}

/// Java's `BlockState.isAir`.
pub fn air(b: Block) -> bool {
    b == Block::AIR
}

/// Java's `isFaceSturdy(.., face)` of `b` on its side `face`.
pub fn sturdy(b: Block, face: IVec3) -> bool {
    b != Block::AIR && !b.is_fluid() && super::mount_states::face_sturdy(b, face)
}

/// Java's `isSolid` (blocks movement, the legacy solid flag).
pub fn solid(b: Block) -> bool {
    b != Block::AIR && !b.is_fluid() && b.is_solid()
}

/// A water source or waterlogged block.
pub fn water_source(b: Block) -> bool {
    b == Block::WATER || b.is_waterlogged()
}

/// The `Direction` a JSON name gives.
pub fn direction(name: &str) -> IVec3 {
    match bare(name) {
        "up" => IVec3::Y,
        "down" => IVec3::NEG_Y,
        "north" => IVec3::NEG_Z,
        "south" => IVec3::Z,
        "west" => IVec3::NEG_X,
        "east" => IVec3::X,
        _ => IVec3::ZERO,
    }
}

/// Java's six directions in `Direction.values()` order.
pub const DIRECTIONS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
/// `Direction.Plane.HORIZONTAL`: north, east, south, west.
pub const HORIZONTAL: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

/// The engine's horizontal [`Facing`] of a unit step.
pub fn facing(d: IVec3) -> Facing {
    Facing::from_offset(d).unwrap_or(Facing::South)
}

/// Java's `RandomSource` calls on the engine's stream.
pub trait JavaRandom {
    fn next_int(&mut self, n: i32) -> i32;
    fn next_float(&mut self) -> f32;
    fn next_bool(&mut self) -> bool;
    fn between(&mut self, lo: i32, hi: i32) -> i32;
    fn gaussian(&mut self) -> f64;
    fn shuffle<T>(&mut self, items: &mut [T]);
}

impl JavaRandom for Rng {
    fn next_int(&mut self, n: i32) -> i32 {
        if n <= 0 { 0 } else { self.below(n as u32) as i32 }
    }
    fn next_float(&mut self) -> f32 {
        self.unit() as f32
    }
    fn next_bool(&mut self) -> bool {
        self.below(2) == 1
    }
    /// `nextIntBetweenInclusive`.
    fn between(&mut self, lo: i32, hi: i32) -> i32 {
        if hi <= lo { lo } else { lo + self.next_int(hi - lo + 1) }
    }
    fn gaussian(&mut self) -> f64 {
        // Box-Muller on two uniform draws.
        let u = self.unit().max(f64::MIN_POSITIVE);
        let v = self.unit();
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
    /// `Util.shuffle`: Fisher-Yates from the end.
    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.next_int(i as i32 + 1) as usize;
            items.swap(i, j);
        }
    }
}

/// Java's `IntProvider`s.
pub fn int(v: &Value, rng: &mut Rng) -> i32 {
    if let Some(n) = v.as_i64() {
        return n as i32;
    }
    let get = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
    match bare(v["type"].as_str().unwrap_or("")) {
        "constant" => get("value"),
        "uniform" => rng.between(get("min_inclusive"), get("max_inclusive")),
        "biased_to_bottom" => {
            let (lo, hi) = (get("min_inclusive"), get("max_inclusive"));
            let top = rng.next_int(hi - lo + 1);
            lo + rng.next_int(top + 1)
        }
        "trapezoid" => {
            let (lo, hi, plateau) = (get("min"), get("max"), get("plateau"));
            let range = hi - lo;
            if plateau >= range {
                return rng.between(lo, hi);
            }
            let side = (range - plateau) / 2;
            let upper = range - side;
            lo + rng.between(0, upper) + rng.between(0, side)
        }
        "weighted_list" => {
            let entries: Vec<(&Value, i32)> = v["distribution"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| (&e["data"], e["weight"].as_i64().unwrap_or(1) as i32))
                .collect();
            let total: i32 = entries.iter().map(|e| e.1).sum();
            let mut roll = rng.next_int(total.max(1));
            for (data, weight) in entries {
                if roll < weight {
                    return int(data, rng);
                }
                roll -= weight;
            }
            0
        }
        "clamped" => int(&v["source"], rng).clamp(get("min_inclusive"), get("max_inclusive").max(get("min_inclusive"))),
        "clamped_normal" => {
            let mean = v["mean"].as_f64().unwrap_or(0.0);
            let dev = v["deviation"].as_f64().unwrap_or(1.0);
            let n = mean + rng.gaussian() * dev;
            (n.clamp(f64::from(get("min_inclusive")), f64::from(get("max_inclusive")))) as i32
        }
        _ => 0,
    }
}

/// Java's `FloatProvider`s.
pub fn float(v: &Value, rng: &mut Rng) -> f32 {
    if let Some(n) = v.as_f64() {
        return n as f32;
    }
    let get = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
    match bare(v["type"].as_str().unwrap_or("")) {
        "constant" => get("value"),
        "uniform" => {
            let (lo, hi) = (get("min_inclusive"), get("max_exclusive"));
            lo + rng.next_float() * (hi - lo)
        }
        "clamped_normal" => {
            let n = get("mean") + rng.gaussian() as f32 * get("deviation");
            n.clamp(get("min"), get("max"))
        }
        "trapezoid" => {
            let (lo, hi, plateau) = (get("min"), get("max"), get("plateau"));
            let range = hi - lo;
            let side = (range - plateau) / 2.0;
            let upper = range - side;
            lo + rng.next_float() * upper + rng.next_float() * side
        }
        _ => 0.0,
    }
}

/// A Java block state (an id, or an id with properties) as the engine's
/// block. Properties the engine stores are kept; others are dropped.
pub fn state(v: &Value) -> Option<Block> {
    let (id, props) = match v {
        Value::String(id) => (id.as_str(), None),
        Value::Object(o) => {
            (o.get("id").or_else(|| o.get("Name"))?.as_str()?, o.get("properties").or_else(|| o.get("Properties")))
        }
        _ => return None,
    };
    let id = bare(id);
    let prop = |k: &str| props.and_then(|p| p.get(k)).and_then(Value::as_str);
    let flag = |k: &str| prop(k) == Some("true");
    let num = |k: &str| prop(k).and_then(|a| a.parse::<u8>().ok());
    let block = match id {
        "cave_vines" if flag("berries") => ob::CAVE_VINES_LIT,
        "cave_vines" => ob::CAVE_VINES,
        "cave_vines_plant" if flag("berries") => ob::CAVE_VINES_PLANT_LIT,
        "cave_vines_plant" => ob::CAVE_VINES_PLANT,
        // v1.0 second gap round R6c: dripleaves keep their facing.
        "small_dripleaf" => {
            super::model_states::small_dripleaf(named_facing(prop("facing")), prop("half") == Some("upper"), false)
        }
        "big_dripleaf_stem" => super::model_states::dripleaf_stem(named_facing(prop("facing")), false),
        "big_dripleaf" => {
            super::utilities::big_dripleaf(named_facing(prop("facing")), super::utilities::Tilt::None, false)
        }
        "tall_seagrass" if prop("half") == Some("upper") => ob::TALL_SEAGRASS_TOP,
        "sea_pickle" => ob::sea_pickles(num("pickles").unwrap_or(1)),
        "mangrove_propagule" if flag("hanging") => ob::hanging_propagule(num("age").unwrap_or(0)),
        "pointed_dripstone" => {
            let t = match prop("thickness").unwrap_or("tip") {
                "tip_merge" => Thickness::TipMerge,
                "frustum" => Thickness::Frustum,
                "middle" => Thickness::Middle,
                "base" => Thickness::Base,
                _ => Thickness::Tip,
            };
            ob::pointed_dripstone(prop("vertical_direction") == Some("down"), t)
        }
        "sculk_catalyst" => cb::sculk_catalyst(flag("bloom")),
        "leaf_litter" => bp::with_segments(bp::LEAF_LITTER, num("segment_amount").unwrap_or(1)),
        "wildflowers" => bp::with_segments(bp::WILDFLOWERS, num("flower_amount").unwrap_or(1)),
        "sweet_berry_bush" => ob::berry_bush(num("age").unwrap_or(0)),
        "snow" => ob::SNOW_LAYER,
        _ => crate::java_registry::block(id, "")?,
    };
    // Logs and other pillars keep their axis.
    let block = match prop("axis") {
        Some("x") => super::wood::axis_placed(block, IVec3::X).unwrap_or(block),
        Some("z") => super::wood::axis_placed(block, IVec3::Z).unwrap_or(block),
        _ => block,
    };
    Some(if flag("waterlogged") { block.with_water(true) } else { block })
}

/// A Java `facing` value (north when missing, as Java's default state).
fn named_facing(name: Option<&str>) -> Facing {
    match name {
        Some("east") => Facing::East,
        Some("south") => Facing::South,
        Some("west") => Facing::West,
        _ => Facing::North,
    }
}

/// The upper half a double plant puts over `lower`, if it is one.
pub fn upper_half(lower: Block) -> Option<Block> {
    // A small dripleaf's upper half faces as its lower one (R6c).
    if let Some((facing, false, _)) = super::model_states::small_dripleaf_of(lower) {
        return Some(super::model_states::small_dripleaf(facing, true, false));
    }
    let c = lower.canonical();
    if ob::DOUBLE_PLANTS.contains(&c) || c == bp::TALL_DRY_GRASS {
        Some(Block(c.0 + 1))
    } else if c == ob::TALL_SEAGRASS {
        Some(ob::TALL_SEAGRASS_TOP)
    } else {
        None
    }
}

/// A provider reference: a named provider (a string naming an entry of the
/// `block_state_provider` registry) or an inline one.
fn resolve(v: &Value) -> &Value {
    if let Value::String(s) = v
        && let Some(p) = data().providers.get(bare(s))
    {
        return p;
    }
    v
}

/// Java's `BlockStateProvider.getOptionalState` (`None`: nothing to place).
pub fn provide(v: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> Option<Block> {
    let v = resolve(v);
    if v.is_string() || v.get("id").is_some() || v.get("Name").is_some() {
        return state(v);
    }
    let list = |k: &str| v[k].as_array().map_or(&[][..], Vec::as_slice);
    match bare(v["type"].as_str().unwrap_or("")) {
        "simple_state_provider" => state(&v["state"]),
        "weighted" => {
            let entries = list("entries");
            let total: i32 = entries.iter().map(|e| e["weight"].as_i64().unwrap_or(1) as i32).sum();
            let mut roll = rng.next_int(total.max(1));
            for e in entries {
                let w = e["weight"].as_i64().unwrap_or(1) as i32;
                if roll < w {
                    return provide(&e["data"], level, rng, p);
                }
                roll -= w;
            }
            None
        }
        "rule_based" => {
            for rule in list("rules") {
                if test(&rule["if_true"], level, p) {
                    return provide(&rule["then"], level, rng, p);
                }
            }
            v.get("fallback").and_then(|f| provide(f, level, rng, p))
        }
        "randomized_int" => {
            let b = provide(&v["source"], level, rng, p)?;
            let n = int(&v["values"], rng);
            Some(with_int(b, v["property"].as_str().unwrap_or(""), n, level.generation()))
        }
        "random_block" => {
            // A random member of a tag or list.
            let names = tag_members(&v["blocks"]);
            if names.is_empty() {
                return None;
            }
            names.get(rng.next_int(names.len() as i32) as usize).copied()
        }
        "rotated" => {
            let b = provide(&v["state"], level, rng, p)?;
            Some(rotate(b, direction(v["direction"].as_str().unwrap_or("north"))))
        }
        _ => level.provide_other(v, rng, p),
    }
}

/// `getState`: the provider's state, or air where it gives none.
pub fn provide_state(v: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> Block {
    provide(v, level, rng, p).unwrap_or(Block::AIR)
}

/// The blocks of a tag or list, as the engine's default states, in the
/// fixture's (sorted) order.
pub fn tag_members(set: &Value) -> Vec<Block> {
    static CACHE: OnceLock<std::sync::Mutex<FxHashMap<String, Vec<Block>>>> = OnceLock::new();
    let key = set.to_string();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(v) = cache.lock().unwrap().get(&key) {
        return v.clone();
    }
    let ids: Vec<String> = match set {
        Value::String(s) if s.starts_with('#') => {
            let tag = bare(s.trim_start_matches('#'));
            fixture_tag_ids(tag)
        }
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let blocks: Vec<Block> = ids.iter().filter_map(|id| crate::java_registry::block(id, "")).collect();
    cache.lock().unwrap().insert(key, blocks.clone());
    blocks
}

fn fixture_tag_ids(tag: &str) -> Vec<String> {
    static RAW: OnceLock<Value> = OnceLock::new();
    let raw = RAW.get_or_init(|| {
        let v: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/features.json")).expect("fixture");
        v["tags"].clone()
    });
    raw[tag].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// `b` with an integer property set (the ages and counts the providers
/// randomise).
fn with_int(b: Block, property: &str, n: i32, generation: crate::world::terrain::Generation) -> Block {
    match property {
        "pickles" if ob::pickle_count(b.canonical()).is_some() => {
            let wet = b.is_waterlogged();
            ob::sea_pickles(n.clamp(1, 4) as u8).with_water(wet)
        }
        "age" if ob::propagule_age(b.canonical()).is_some() => ob::hanging_propagule(n.clamp(0, 4) as u8),
        // v1.2 Track 8: kelp's (20-23) and cave vine heads' (23-25) ages
        // from generation 9; earlier generations keep the age-0 states
        // (the draw is made either way).
        "age"
            if generation >= crate::world::terrain::Generation::V9
                && let Some((kind, _)) = super::plant_ages::head(b.canonical()) =>
        {
            kind.at(n.clamp(0, i32::from(super::plant_ages::MAX_AGE)) as u8)
        }
        "age" if let Some((vine, Some(_))) = Vine::of(b) => vine.head(n.max(0) as u8),
        _ => b,
    }
}

/// A wall block turned to face `d` (Java's `rotated` provider for the
/// corals' wall fans: `facing` away from the block it hangs on).
fn rotate(b: Block, d: IVec3) -> Block {
    match super::utilities::wall_fan_of(b) {
        Some((colour, dead, _, wet)) => super::utilities::wall_fan(colour, dead, facing(d), wet),
        None => b,
    }
}

/// Java's `BlockPredicate`s.
pub fn test(pred: &Value, level: &mut dyn Level, p: IVec3) -> bool {
    let o = pred["offset"].as_array();
    let at = p + IVec3::new(
        o.and_then(|o| o.first()).and_then(Value::as_i64).unwrap_or(0) as i32,
        o.and_then(|o| o.get(1)).and_then(Value::as_i64).unwrap_or(0) as i32,
        o.and_then(|o| o.get(2)).and_then(Value::as_i64).unwrap_or(0) as i32,
    );
    match bare(pred["type"].as_str().unwrap_or("true")) {
        "true" => true,
        "all_of" => pred["predicates"].as_array().into_iter().flatten().all(|q| test(q, level, p)),
        "any_of" => pred["predicates"].as_array().into_iter().flatten().any(|q| test(q, level, p)),
        "not" => !test(&pred["predicate"], level, p),
        "matching_block_tag" => {
            let b = level.get(at);
            in_tag(pred["tag"].as_str().unwrap_or(""), b)
        }
        "matching_blocks" => {
            let b = level.get(at);
            in_set(&pred["blocks"], b)
        }
        "matching_fluids" => {
            let b = level.get(at);
            let fluid = match &pred["fluids"] {
                Value::String(s) => fluid_is(s, b),
                Value::Array(a) => a.iter().filter_map(Value::as_str).any(|s| fluid_is(s, b)),
                _ => false,
            };
            // Java 26.4's optional `state`: the fluid state's properties.
            fluid
                && pred.get("state").is_none_or(|state| {
                    crate::loot_data::predicate::StatePred::parse(state).is_ok_and(|s| s.matches(&fluid_state(b)))
                })
        }
        // Java 26.4: below the heightmap's height at the origin; it takes no
        // offset (`BelowHeightmapPredicate` is no `StateTestingPredicate`).
        "below_heightmap" => {
            let kind = pred["heightmap"].as_str().unwrap_or("MOTION_BLOCKING");
            p.y < level.heightmap(kind, p.x, p.z)
        }
        "would_survive" => {
            let Some(b) = state(&pred["state"]) else { return false };
            survives(b, level, at)
        }
        "solid" => solid(level.get(at)),
        "replaceable" => {
            let b = level.get(at);
            b == Block::AIR || b.is_replaceable()
        }
        "has_sturdy_face" => {
            let d = direction(pred["direction"].as_str().unwrap_or("up"));
            sturdy(level.get(at), d)
        }
        "inside_world_bounds" => (super::chunk::WORLD_MIN_Y..super::chunk::WORLD_MAX_Y).contains(&at.y),
        _ => false,
    }
}

/// `BlockState.getFluidState()`'s properties as Java names them: a source
/// has `falling=false`; flowing fluid adds `level` (its amount, 1 to 8),
/// and falling fluid is level 8 with `falling=true`.
fn fluid_state(b: Block) -> crate::loot_data::BlockView {
    let (id, level, falling) = if b.is_water() || b.is_waterlogged() {
        match b.water_level() {
            Some(l @ 1..=7) => ("minecraft:flowing_water", Some(8 - l), false),
            _ if b == Block::FALLING_WATER => ("minecraft:flowing_water", Some(8), true),
            _ => ("minecraft:water", None, false),
        }
    } else if b.is_lava() {
        match b.fluid_level() {
            Some(l @ 1..=7) => ("minecraft:flowing_lava", Some(8 - l), false),
            _ if b == Block::FALLING_LAVA => ("minecraft:flowing_lava", Some(8), true),
            _ => ("minecraft:lava", None, false),
        }
    } else {
        ("minecraft:empty", None, false)
    };
    let mut properties = vec![("falling".to_string(), falling.to_string())];
    if let Some(l) = level {
        properties.push(("level".to_string(), l.to_string()));
    }
    if id == "minecraft:empty" {
        properties.clear();
    }
    crate::loot_data::BlockView { id: id.into(), properties }
}

fn fluid_is(name: &str, b: Block) -> bool {
    match bare(name) {
        "water" | "flowing_water" => b.is_water() || b.is_waterlogged(),
        "lava" | "flowing_lava" => b.is_lava(),
        _ => false,
    }
}

/// Java's `canSurvive` for the blocks features place.
pub fn survives(b: Block, level: &mut dyn Level, p: IVec3) -> bool {
    let c = b.canonical();
    // Turned dripleaves as the north ones (R6c).
    let c = super::model_states::dripleaf_original(c).unwrap_or(c);
    let c = if super::utilities::dripleaf_of(c).is_some() { ob::BIG_DRIPLEAF } else { c };
    // v1.2 Track 8: aged kelp and cave vine heads as their age-0 states.
    let c = super::plant_ages::plain(c);
    let below = level.get(p - IVec3::Y);
    let above = level.get(p + IVec3::Y);
    if c == ob::CAVE_VINES || c == ob::CAVE_VINES_LIT || c == ob::CAVE_VINES_PLANT || c == ob::CAVE_VINES_PLANT_LIT {
        // `GrowingPlantHeadBlock`: hangs from a sturdy ceiling or more vine.
        let a = super::plant_ages::plain(above.canonical());
        return sturdy(above, IVec3::NEG_Y)
            || [ob::CAVE_VINES, ob::CAVE_VINES_LIT, ob::CAVE_VINES_PLANT, ob::CAVE_VINES_PLANT_LIT].contains(&a);
    }
    if c == ob::SPORE_BLOSSOM {
        return sturdy(above, IVec3::NEG_Y) && !level.get(p).is_water();
    }
    if c == ob::HANGING_ROOTS {
        return sturdy(above, IVec3::NEG_Y);
    }
    if c == ob::SEAGRASS || c == ob::TALL_SEAGRASS || c == ob::KELP || c == ob::KELP_PLANT {
        return sturdy(below, IVec3::Y) && below != Block::MAGMA && level.get(p).is_water();
    }
    if ob::pickle_count(c).is_some() {
        return sturdy(below, IVec3::Y);
    }
    if ob::is_coral(c) || super::utilities::wall_fan_of(b).is_some() {
        return sturdy(below, IVec3::Y);
    }
    if matches!(c, ob::AZALEA | ob::FLOWERING_AZALEA | ob::SMALL_DRIPLEAF | ob::BIG_DRIPLEAF | ob::BIG_DRIPLEAF_STEM) {
        return level.block_support(b, below) || matches!(below, Block::CLAY | ob::MOSS_BLOCK) || ob::dirt_like(below);
    }
    if c == ob::MOSS_CARPET || c == ob::PALE_MOSS_CARPET {
        return below != Block::AIR;
    }
    if c == Block::CACTUS {
        // `CactusBlock.canSurvive`: sand or cactus under it, nothing solid
        // or hot beside it, dry above.
        let free = |n: Block| !solid(n) && !n.is_lava();
        return HORIZONTAL.iter().all(|d| free(level.get(p + *d)))
            && (below.canonical() == Block::CACTUS || in_tag("sand", below))
            && !above.is_fluid();
    }
    level.stands(b, below)
}

/// The engine's multiface block for Java's `sculk_vein` / `glow_lichen`.
pub fn multiface_kind(id: &str) -> Option<Multiface> {
    match bare(id) {
        "sculk_vein" => Some(Multiface::SculkVein),
        "glow_lichen" => Some(Multiface::GlowLichen),
        _ => None,
    }
}

/// Configured feature `v`: a name in the `configured` table, or inline.
pub fn configured(v: &Value) -> Option<&Value> {
    match v {
        Value::String(s) => data().configured.get(bare(s)),
        Value::Object(_) => Some(v),
        _ => None,
    }
}

/// A configured feature of the fixture by name.
pub fn configured_named(name: &str) -> Option<&'static Value> {
    data().configured.get(bare(name))
}

/// A placed feature of the fixture by name: `(placement, configured
/// feature)`.
pub fn placed_named(name: &str) -> Option<(&'static [Value], &'static Value)> {
    let p = data().placed.get(bare(name))?;
    let steps = p["placement"].as_array().map(Vec::as_slice).unwrap_or_default();
    let cfg = match &p["feature"] {
        Value::String(s) => configured_named(s)?,
        v => v,
    };
    Some((steps, cfg))
}

/// [`placed_named`] as Java 26.4.1 has it, for Superflat worlds.
pub fn flat_placed(name: &str) -> Option<(&'static [Value], &'static Value)> {
    let (steps, cfg) = placed_named(name)?;
    let changed = data().placed[bare(name)]["feature"].as_str().and_then(|n| data().changed.get(bare(n)));
    Some((steps, changed.unwrap_or(cfg)))
}

/// A placed feature reference: `(placement, configured feature)`. A name in
/// the `placed` table, or an inline `{feature, placement}`.
pub fn placed(v: &Value) -> Option<(&[Value], &Value)> {
    let p = match v {
        Value::String(s) => data().placed.get(bare(s))?,
        Value::Object(_) => v,
        _ => return None,
    };
    let steps = p["placement"].as_array().map(Vec::as_slice).unwrap_or_default();
    Some((steps, configured(&p["feature"])?))
}

/// `PlacedFeature.place` for a placed feature reference (a name or an
/// inline `{feature, placement}`).
pub fn place_placed(v: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> bool {
    match placed(v) {
        Some((steps, cfg)) => run(steps, cfg, level, rng, p),
        None => false,
    }
}

/// `FeaturePlacer.place`: the placement modifiers `steps` in order from
/// `p`, then `cfg` at every position they give. Modifiers that need the
/// generator (biomes, heights over the world, noise counts) are the
/// top-level runner's (`world::terrain::java_placed`); nested ones are the
/// ones here.
pub fn run(steps: &[Value], cfg: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> bool {
    let Some(m) = steps.first() else { return place(cfg, level, rng, p) };
    let rest = &steps[1..];
    let mut out = Vec::new();
    modify(m, level, rng, p, &mut out);
    let mut any = false;
    for q in out {
        any |= run(rest, cfg, level, rng, q);
    }
    any
}

/// One placement modifier's positions from `p`.
pub fn modify(m: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3, out: &mut Vec<IVec3>) {
    match bare(m["type"].as_str().unwrap_or("")) {
        "count" => {
            for _ in 0..int(&m["count"], rng).max(0) {
                out.push(p);
            }
        }
        "rarity_filter" => {
            let chance = m["chance"].as_i64().unwrap_or(1).max(1);
            if rng.next_float() < 1.0 / chance as f32 {
                out.push(p);
            }
        }
        "random_chance" => {
            if rng.next_float() < m["chance"].as_f64().unwrap_or(0.0) as f32 {
                out.push(p);
            }
        }
        "in_square" => out.push(p + IVec3::new(rng.next_int(16), 0, rng.next_int(16))),
        "offset" => {
            let d = IVec3::new(int(&m["x"], rng), int(&m["y"], rng), int(&m["z"], rng));
            out.push(p + d);
        }
        "block_predicate_filter" => {
            if test(&m["predicate"], level, p) {
                out.push(p);
            }
        }
        "environment_scan" => {
            if let Some(q) = environment_scan(m, level, p) {
                out.push(q);
            }
        }
        "heightmap" => {
            let kind = m["heightmap"].as_str().unwrap_or("MOTION_BLOCKING");
            out.push(IVec3::new(p.x, level.heightmap(kind, p.x, p.z), p.z));
        }
        "cuboid" => {
            let height = int(&m["y_size"], rng);
            let width = int(&m["xz_size"], rng);
            let length = int(&m["xz_size"], rng);
            let edges = m["include_edges"].as_bool().unwrap_or(true);
            let interior = m["include_interior"].as_bool().unwrap_or(true);
            for x in 0..=width {
                for y in 0..=height {
                    for z in 0..=length {
                        let ex = x == 0 || x == width;
                        let ey = y == 0 || y == height;
                        let ez = z == 0 || z == length;
                        if (edges || !ex || !ey)
                            && (edges || !ez || !ey)
                            && (edges || !ex || !ez)
                            && (interior || ex || ey || ez)
                        {
                            out.push(p + IVec3::new(x, y, z));
                        }
                    }
                }
            }
        }
        // Biome filters nest only under top-level features, which passed
        // theirs already.
        _ => out.push(p),
    }
}

/// `EnvironmentScanPlacement.modify`.
pub fn environment_scan(m: &Value, level: &mut dyn Level, p: IVec3) -> Option<IVec3> {
    let dir = direction(m["direction_of_search"].as_str().unwrap_or("down"));
    let target = &m["target_condition"];
    let allowed = m.get("allowed_search_condition").filter(|v| !v.is_null());
    let ok = |level: &mut dyn Level, q: IVec3| allowed.is_none_or(|a| test(a, level, q));
    let mut q = p;
    if !ok(level, q) {
        return None;
    }
    for _ in 0..m["max_steps"].as_i64().unwrap_or(1) {
        if test(target, level, q) {
            return Some(q);
        }
        q += dir;
        if !(super::chunk::WORLD_MIN_Y..super::chunk::WORLD_MAX_Y).contains(&q.y) {
            return None;
        }
        if !ok(level, q) {
            break;
        }
    }
    test(target, level, q).then_some(q)
}

/// `Feature.place` of configured feature `cfg` at `p`.
pub fn place(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> bool {
    let list = |k: &str| cfg[k].as_array().map(Vec::as_slice).unwrap_or_default();
    match bare(cfg["type"].as_str().unwrap_or("")) {
        "no_op" => true,
        "tree" => tree::place(cfg, level, rng, p, &mut |c, l, r, q| place(c, l, r, q)).is_some(),
        "huge_red_mushroom" | "huge_brown_mushroom" => tree::huge_mushroom(cfg, level, rng, p).is_some(),
        "random_selector" => {
            for e in list("features") {
                if rng.next_float() < e["chance"].as_f64().unwrap_or(0.0) as f32 {
                    return place_placed(&e["feature"], level, rng, p);
                }
            }
            place_placed(&cfg["default"], level, rng, p)
        }
        "simple_random_selector" => {
            let f = list("features");
            if f.is_empty() {
                return false;
            }
            let i = rng.next_int(f.len() as i32) as usize;
            place_placed(&f[i], level, rng, p)
        }
        "random_boolean_selector" => {
            let k = if rng.next_bool() { "feature_true" } else { "feature_false" };
            place_placed(&cfg[k], level, rng, p)
        }
        "weighted_random_selector" => {
            let f = list("features");
            let total: i32 = f.iter().map(|e| e["weight"].as_i64().unwrap_or(1) as i32).sum();
            if total <= 0 {
                return false;
            }
            let mut roll = rng.next_int(total);
            for e in f {
                let w = e["weight"].as_i64().unwrap_or(1) as i32;
                if roll < w {
                    return place_placed(&e["data"], level, rng, p);
                }
                roll -= w;
            }
            false
        }
        "sequence" => {
            for f in list("features") {
                if !place_placed(f, level, rng, p) {
                    return false;
                }
            }
            true
        }
        "overlay" => {
            let mut any = false;
            for f in list("features") {
                any |= place_placed(f, level, rng, p);
            }
            any
        }
        "simple_block" => simple_block(cfg, level, rng, p),
        "block_column" => block_column(cfg, level, rng, p),
        "vegetation_patch" => cave::vegetation_patch(cfg, level, rng, p, false),
        "waterlogged_vegetation_patch" => cave::vegetation_patch(cfg, level, rng, p, true),
        "root_system" => cave::root_system(cfg, level, rng, p),
        "multiface_growth" => cave::multiface_growth(cfg, level, rng, p),
        "sculk_patch" => cave::sculk_patch(cfg, level, rng, p),
        "speleothem" => cave::speleothem(cfg, level, rng, p),
        "speleothem_cluster" => cave::speleothem_cluster(cfg, level, rng, p),
        "large_dripstone" | "large_speleothem" => cave::large_dripstone(cfg, level, rng, p),
        "crevasse" => crevasse::place(cfg, level, rng, p),
        "bamboo" => plants::bamboo(cfg, level, rng, p),
        "vines" => plants::vines(level, p),
        "spike" => plants::spike(cfg, level, rng, p),
        "coral_tree" => plants::coral_tree(cfg, level, rng, p),
        "coral_claw" => plants::coral_claw(cfg, level, rng, p),
        "lake" => plants::lake(cfg, level, rng, p),
        "disk" => plants::disk(cfg, level, rng, p),
        "single_block_pillar" => pillar::single_block(cfg, level, rng, p),
        "projected_random_patchy_square" => pillar::patchy_square(cfg, level, rng, p),
        _ => level.place_other(cfg, rng, p),
    }
}

/// `SimpleBlockFeature.place`.
fn simple_block(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> bool {
    let Some(b) = provide(&cfg["to_place"], level, rng, p) else { return false };
    if !survives(b, level, p) {
        return false;
    }
    let here = level.get(p);
    let wet = water_source(here);
    let b = if b.waterloggable() { b.with_water(wet) } else { b };
    if let Some(upper) = upper_half(b) {
        let above = level.get(p + IVec3::Y);
        let same_fluid = above.holds_water() == here.holds_water();
        if !air(above) && !(same_fluid && above.is_replaceable()) {
            return false;
        }
        level.set(p, b);
        let up_wet = water_source(above);
        level.set(p + IVec3::Y, if upper.waterloggable() { upper.with_water(up_wet) } else { upper });
    } else {
        level.set(p, b);
    }
    true
}

/// `BlockColumnFeature.place`.
fn block_column(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, p: IVec3) -> bool {
    let layers = cfg["layers"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut heights: Vec<i32> = layers.iter().map(|l| int(&l["height"], rng).max(0)).collect();
    let total: i32 = heights.iter().sum();
    if total == 0 {
        return false;
    }
    let dir = direction(cfg["direction"].as_str().unwrap_or("up"));
    let tip = cfg["prioritize_tip"].as_bool().unwrap_or(false);
    let mut next = p + dir;
    for y in 0..total {
        if !test(&cfg["allowed_placement"], level, next) {
            // `truncate`.
            let mut remove = total - y;
            let order: Vec<usize> = if tip { (0..heights.len()).collect() } else { (0..heights.len()).rev().collect() };
            for i in order {
                if remove <= 0 {
                    break;
                }
                let take = heights[i].min(remove);
                remove -= take;
                heights[i] -= take;
            }
            break;
        }
        next += dir;
    }
    let mut at = p;
    for (layer, &count) in layers.iter().zip(&heights) {
        for _ in 0..count {
            let b = provide_state(&layer["provider"], level, rng, at);
            let wet = water_source(level.get(at));
            level.set(at, if b.waterloggable() { b.with_water(wet) } else { b });
            at += dir;
        }
    }
    true
}

#[cfg(test)]
mod tests;
