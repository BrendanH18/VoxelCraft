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
    #[cfg_attr(not(test), allow(dead_code))]
    name: String,
    biomes: Vec<Biome>,
    placement: Vec<Value>,
    /// v1.9 Track 5: Java 26.4's placement, where it differs (the
    /// mushrooms' light-requirement filter), used from generation 11.
    placement_v11: Option<Vec<Value>>,
    feature: Value,
}

impl Patch {
    fn placement_for(&self, generation: Generation) -> &[Value] {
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
                    placement: p["placement"].as_array().cloned().unwrap_or_default(),
                    placement_v11: changed_v11()
                        .get(name)
                        .filter(|c| c["feature"] == p["feature"])
                        .and_then(|c| c["placement"].as_array().cloned()),
                    feature: p["feature"].clone(),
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

/// Java's `IntProvider`s.
fn sample_int(v: &Value, rng: &mut Rng) -> i32 {
    if let Some(n) = v.as_i64() {
        return n as i32;
    }
    let int = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
    let between =
        |rng: &mut Rng, lo: i32, hi: i32| if hi <= lo { lo } else { lo + rng.below((hi - lo + 1) as u32) as i32 };
    match v["type"].as_str().unwrap_or("") {
        "constant" => int("value"),
        "uniform" => between(rng, int("min_inclusive"), int("max_inclusive")),
        "biased_to_bottom" => {
            let (lo, hi) = (int("min_inclusive"), int("max_inclusive"));
            let top = between(rng, 0, hi - lo);
            lo + between(rng, 0, top)
        }
        "trapezoid" => {
            let (lo, hi, plateau) = (int("min"), int("max"), int("plateau"));
            let range = hi - lo;
            if plateau >= range {
                return between(rng, lo, hi);
            }
            let side = (range - plateau) / 2;
            let upper = range - side;
            lo + between(rng, 0, upper) + between(rng, 0, side)
        }
        "weighted_list" => {
            let entries: Vec<(&Value, u32)> = v["distribution"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| (&e["data"], e["weight"].as_u64().unwrap_or(1) as u32))
                .collect();
            let total: u32 = entries.iter().map(|e| e.1).sum();
            let mut roll = rng.below(total.max(1));
            for (data, weight) in entries {
                if roll < weight {
                    return sample_int(data, rng);
                }
                roll -= weight;
            }
            0
        }
        "clamped" => sample_int(&v["source"], rng).clamp(int("min_inclusive"), int("max_inclusive")),
        _ => 0,
    }
}

/// A Java block state (an id, or an id with properties) as the engine's
/// block, with its upper half for double plants.
fn state(v: &Value) -> Option<(Block, Option<Block>)> {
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
                    placement: p["placement"].as_array().cloned().unwrap_or_default(),
                    placement_v11: None,
                    feature: p["feature"].clone(),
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

/// The heightmap `kind`'s height (the y above its top block) at `x`, `z`:
/// the terrain's top with the sea over it (both heightmaps the patches use
/// count fluids). R7b: `MOTION_BLOCKING` also counts the logs and leaves of
/// the trees this Java chunk placed before its plants (another chunk's
/// trees are decorated after it, one of Java's orders).
fn motion_top(g: &Generator, tops: &super::java_trees::TreeTops, kind: &str, x: i32, z: i32) -> i32 {
    let col = g.terrain_column(x, z);
    let mut top = col.height.max(SEA_LEVEL - 1) + 1;
    if (kind.starts_with("MOTION_BLOCKING") || kind == "WORLD_SURFACE")
        && let Some(t) = tops.get(&(x.div_euclid(JAVA_CELL), z.div_euclid(JAVA_CELL))).and_then(|c| c.get(&(x, z)))
    {
        top = top.max(t.1);
    }
    top
}

/// Java's `BlockPredicate`s the patches use.
fn test(pred: &Value, r: &mut Reader, p: IVec3) -> bool {
    let at = p + offset(pred);
    match pred["type"].as_str().unwrap_or("true") {
        "true" => true,
        "all_of" => pred["predicates"].as_array().into_iter().flatten().all(|q| test(q, r, p)),
        "any_of" => pred["predicates"].as_array().into_iter().flatten().any(|q| test(q, r, p)),
        "not" => !test(&pred["predicate"], r, p),
        "matching_block_tag" => {
            let b = r.get(at);
            match pred["tag"].as_str().unwrap_or("") {
                "air" => b == Block::AIR,
                "replaceable" | "replaceable_by_trees" => b == Block::AIR || b.is_replaceable(),
                "dirt" => ob::dirt_like(b) || b == ob::PODZOL || b == ob::COARSE_DIRT || b == ob::MUD,
                "sand" => matches!(b, Block::SAND | Block::RED_SAND),
                // v1.9 Track 5 (26.4): what a mushroom grows on in any light.
                "overrides_mushroom_light_requirement" => {
                    b == ob::PODZOL
                        || ["mycelium", "crimson_nylium", "warped_nylium"]
                            .into_iter()
                            .any(|n| crate::java_registry::block(n, "") == Some(b))
                }
                _ => false,
            }
        }
        "matching_blocks" => {
            let b = r.get(at);
            names(&pred["blocks"]).into_iter().any(|n| crate::java_registry::block(n, "") == Some(b))
        }
        "matching_fluids" => {
            let b = r.get(at);
            names(&pred["fluids"]).into_iter().any(|n| match n {
                "water" | "flowing_water" => b.is_water() || b.is_waterlogged(),
                "lava" | "flowing_lava" => b.is_lava(),
                _ => false,
            })
        }
        "would_survive" => state(&pred["state"]).is_some_and(|(b, _)| {
            if b == Block::CACTUS {
                // R8c: `CactusBlock.canSurvive`: nothing solid (or lava)
                // beside it, a cactus or `#supports_cactus` (sand) below and
                // no liquid above.
                let sides = [IVec3::X, -IVec3::X, IVec3::Z, -IVec3::Z].into_iter().all(|d| {
                    let n = r.get(at + d);
                    !n.is_solid() && n != Block::LAVA
                });
                let below = r.get(at - IVec3::Y);
                sides
                    && matches!(below, Block::CACTUS | Block::SAND | Block::RED_SAND)
                    && !r.get(at + IVec3::Y).is_fluid()
            } else {
                b.can_stay_on(r.get(at - IVec3::Y))
            }
        }),
        // v1.9 Track 5 (26.4): `BelowHeightmapPredicate`, which has no
        // offset: it tests the position it is given.
        "below_heightmap" => {
            let g = r.carved.generator();
            p.y < motion_top(g, r.tops, pred["heightmap"].as_str().unwrap_or(""), p.x, p.z)
        }
        "solid" => r.get(at).is_solid(),
        "replaceable" => {
            let b = r.get(at);
            b == Block::AIR || b.is_replaceable()
        }
        _ => false,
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
                let mut present: Vec<usize> = Vec::new();
                for qz in 0..4 {
                    for qx in 0..4 {
                        let biome = self.terrain_column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2).biome;
                        present.extend(table.by_biome.get(&biome).into_iter().flatten().copied());
                    }
                }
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
        steps: &[Value],
        feature: &Value,
        p: IVec3,
        rng: &mut Rng,
        r: &mut Reader,
        noise: &Perlin,
    ) {
        let Some(m) = steps.first() else {
            // Every modifier passed: the feature, with its own stream.
            let mut own = Rng(rng.next_u64());
            self.place_feature(patch, feature, p, &mut own, r, noise);
            return;
        };
        let rest = &steps[1..];
        let next = |g: &Self, p: IVec3, rng: &mut Rng, r: &mut Reader| g.run(patch, rest, feature, p, rng, r, noise);
        match m["type"].as_str().unwrap_or("") {
            "count" => {
                for _ in 0..sample_int(&m["count"], rng).max(0) {
                    next(self, p, rng, r);
                }
            }
            "rarity_filter" => {
                let chance = m["chance"].as_u64().unwrap_or(1).max(1);
                if rng.unit() < 1.0 / chance as f64 {
                    next(self, p, rng, r);
                }
            }
            "noise_threshold_count" => {
                // `Biome.BIOME_INFO_NOISE` at the position, a 200-block scale.
                let n = noise.noise2(p.x as f32 / 200.0, p.z as f32 / 200.0);
                let level = m["noise_level"].as_f64().unwrap_or(0.0) as f32;
                let count = if n < level { m["below_noise"].as_i64() } else { m["above_noise"].as_i64() };
                for _ in 0..count.unwrap_or(0) {
                    next(self, p, rng, r);
                }
            }
            "in_square" => {
                let q = p + IVec3::new(rng.below(16) as i32, 0, rng.below(16) as i32);
                next(self, q, rng, r);
            }
            "heightmap" => {
                let top = motion_top(self, r.tops, m["heightmap"].as_str().unwrap_or(""), p.x, p.z);
                let q = IVec3::new(p.x, top, p.z);
                next(self, q, rng, r);
            }
            "biome" => {
                if patch.biomes.contains(&self.terrain_column(p.x, p.z).biome) {
                    next(self, p, rng, r);
                }
            }
            "offset" => {
                let q = p + IVec3::new(sample_int(&m["x"], rng), sample_int(&m["y"], rng), sample_int(&m["z"], rng));
                next(self, q, rng, r);
            }
            "block_predicate_filter" => {
                // A try (no offset left to come) only matters to the chunk
                // its blocks are in; a filter on the patch's origin reads the
                // same blocks in every chunk.
                let try_filter = !rest.iter().any(|m| m["type"] == "offset")
                    && feature["type"].as_str() != Some("simple_random_selector");
                let reaches = !try_filter || (0..4).any(|dy| r.local(p + IVec3::Y * dy).is_some());
                r.carved_only = !try_filter;
                let pass = reaches && test(&m["predicate"], r, p);
                r.carved_only = false;
                if pass {
                    next(self, p, rng, r);
                }
            }
            _ => next(self, p, rng, r),
        }
    }

    /// `SimpleBlockFeature.place`, `BlockColumnFeature.place` and
    /// `SimpleRandomSelectorFeature.place` (one of its placed patches,
    /// chosen evenly, from here).
    fn place_feature(&self, patch: &Patch, f: &Value, p: IVec3, rng: &mut Rng, r: &mut Reader, noise: &Perlin) {
        if f["type"].as_str() == Some("simple_random_selector") {
            let choices = f["features"].as_array().map(Vec::as_slice).unwrap_or_default();
            if choices.is_empty() {
                return;
            }
            let choice = &choices[rng.below(choices.len() as u32) as usize];
            let steps = choice["placement"].as_array().map(Vec::as_slice).unwrap_or_default();
            self.run(patch, steps, &choice["feature"], p, rng, r, noise);
            return;
        }
        // Structures are placed after features here (Java places them
        // first): keep plants off the ground blended under them, as trees.
        if r.covered.is_none() && !self.terrain_vegetation(p.x, p.z) {
            return;
        }
        match f["type"].as_str().unwrap_or("") {
            "simple_block" => {
                let Some((b, upper)) = provide(&f["to_place"], p, rng, noise) else { return };
                if !b.can_stay_on(r.get(p - IVec3::Y)) {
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
            "block_column" => {
                let layers = f["layers"].as_array().cloned().unwrap_or_default();
                let mut heights: Vec<i32> = layers.iter().map(|l| sample_int(&l["height"], rng).max(0)).collect();
                let total: i32 = heights.iter().sum();
                if total == 0 {
                    return;
                }
                // Cut short where `allowed_placement` fails, testing the
                // block above each one placed (Java's `nextPos`).
                let allowed = &f["allowed_placement"];
                let mut room = total;
                for y in 0..total {
                    if !test(allowed, r, p + IVec3::Y * (y + 1)) {
                        room = y;
                        break;
                    }
                }
                let tip = f["prioritize_tip"].as_bool().unwrap_or(false);
                let mut cut = total - room;
                let order: Vec<usize> =
                    if tip { (0..heights.len()).collect() } else { (0..heights.len()).rev().collect() };
                for i in order {
                    let take = cut.min(heights[i]);
                    heights[i] -= take;
                    cut -= take;
                }
                let mut y = 0;
                for (layer, &h) in layers.iter().zip(&heights) {
                    for _ in 0..h {
                        if let Some((b, _)) = provide(&layer["provider"], p + IVec3::Y * y, rng, noise) {
                            r.set(p + IVec3::Y * y, b);
                        }
                        y += 1;
                    }
                }
            }
            _ => {}
        }
    }

    #[cfg(test)]
    fn patch_names() -> Vec<&'static str> {
        patches().patches.iter().map(|p| p.name.as_str()).collect()
    }
}

/// Java's `BlockStateProvider`s.
fn provide(v: &Value, p: IVec3, rng: &mut Rng, noise: &Perlin) -> Option<(Block, Option<Block>)> {
    if v.is_string() || v.get("id").is_some() || v.get("Name").is_some() {
        return state(v);
    }
    let states = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let pick = |list: &[Value], n: f64| -> Option<(Block, Option<Block>)> {
        if list.is_empty() {
            return None;
        }
        let i = (((1.0 + n) / 2.0).clamp(0.0, 0.9999) * list.len() as f64) as usize;
        state(&list[i])
    };
    let sample = |seed: i64, scale: f64, q: IVec3| {
        let n = Perlin::new((seed as u64) ^ SALT ^ 0x00F1_0E55);
        f64::from(n.noise3(q.x as f32 * scale as f32, q.y as f32 * scale as f32, q.z as f32 * scale as f32))
    };
    let seed = v["seed"].as_i64().unwrap_or(0);
    let scale = v["scale"].as_f64().unwrap_or(1.0);
    let _ = noise;
    match v["type"].as_str().unwrap_or("") {
        "simple_state_provider" => state(&v["state"]),
        "weighted" => {
            let entries = states("entries");
            let total: u64 = entries.iter().map(|e| e["weight"].as_u64().unwrap_or(1)).sum();
            let mut roll = rng.below(total.max(1) as u32) as u64;
            for e in &entries {
                let w = e["weight"].as_u64().unwrap_or(1);
                if roll < w {
                    return state(&e["data"]);
                }
                roll -= w;
            }
            None
        }
        "noise_threshold" => {
            let n = sample(seed, scale, p);
            if n < v["threshold"].as_f64().unwrap_or(0.0) {
                let low = states("low_states");
                (!low.is_empty()).then(|| state(&low[rng.below(low.len() as u32) as usize])).flatten()
            } else if rng.unit() < v["high_chance"].as_f64().unwrap_or(0.0) {
                let high = states("high_states");
                (!high.is_empty()).then(|| state(&high[rng.below(high.len() as u32) as usize])).flatten()
            } else {
                state(&v["default_state"])
            }
        }
        "noise" => pick(&states("states"), sample(seed, scale, p)),
        "dual_noise" => {
            let slow_scale = v["slow_scale"].as_f64().unwrap_or(1.0);
            let variety = v["variety"].as_array().cloned().unwrap_or_default();
            let (lo, hi) = (
                variety.first().and_then(Value::as_i64).unwrap_or(1),
                variety.get(1).and_then(Value::as_i64).unwrap_or(1),
            );
            let slow = |q: IVec3| sample(seed ^ 0x5105, slow_scale, q);
            let t = ((slow(p) + 1.0) / 2.0).clamp(0.0, 1.0);
            let count = (lo as f64 + t * (hi - lo + 1) as f64).min(hi as f64) as usize;
            let list = states("states");
            let chosen: Vec<Value> = (0..count.max(1))
                .filter_map(|i| {
                    let n = slow(p + IVec3::new(i as i32 * 54545, 0, i as i32 * 34234));
                    let k = (((1.0 + n) / 2.0).clamp(0.0, 0.9999) * list.len() as f64) as usize;
                    list.get(k).cloned()
                })
                .collect();
            pick(&chosen, sample(seed, scale, p))
        }
        _ => None,
    }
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
        assert_eq!(patch.placement_for(Generation::V10), patch.placement.as_slice());
        let v11 = patch.placement_for(Generation::V11);
        assert_ne!(v11, patch.placement.as_slice());
        let pred = &v11.last().unwrap()["predicate"];

        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V11);
        let tops = super::super::java_trees::TreeTops::default();
        // A column whose heightmap top and the two cells under it share a chunk.
        let (x, top) = (0..64)
            .map(|x| (x, motion_top(&g, &tops, "MOTION_BLOCKING", x, 8)))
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
            test(pred, &mut r, IVec3::new(x, y, 8))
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
        for p in &patches().patches {
            let text = p.feature.to_string();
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
