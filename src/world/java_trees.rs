//! Generation 7 (v1.0 second gap round R7, GEN-03): trees, huge mushrooms,
//! fallen trees and cacti placed by Java 26.3's vegetal placed features,
//! a child module of `terrain` so it shares the generator's helpers.
//!
//! Earlier generations put at most one tree in each 5 × 5 cell with a
//! chance per biome tuned by hand. Generation 7 follows the placed
//! features each biome lists in Java 26.3's `worldgen/biome/*.json`: per
//! Java 16 × 16 chunk, each tree feature's `count` (or `rarity_filter`)
//! of origins `in_square`, the `surface_water_depth_filter`, the
//! `OCEAN_FLOOR` heightmap and the biome filter, then the configured
//! `random_selector` (each entry in order with its chance, else the
//! default) choosing the tree, huge mushroom or fallen tree. Tree shapes
//! are the engine's (`world::trees`); fallen trees follow
//! `FallenTreeFeature`; cactus patches follow `patch_cactus_desert` and
//! `patch_cactus_decorated` (10 tries offset by trapezoids, Java's
//! `cactus` block column). Draws are the engine's per Java chunk and
//! feature (FE-01), and every chunk replays the origins that can reach
//! it, so a tree is whole whichever chunk is generated first.

use glam::{IVec2, IVec3};

use super::{Biome, Block, CHUNK_SIZE_I, CHUNK_VOLUME, Generator, SEA_LEVEL, TREE_REACH, TREE_TOP, ob};
use crate::world::block::{Facing, Wood};
use crate::world::chunk::index;
use crate::world::java_feature::{self as jf, JavaRandom};
use crate::world::noise::hash3;
use crate::world::structure::Rng;
use serde_json::Value;

use super::java_placed::{Base, Scratch};

const JAVA_CELL: i32 = 16;

/// R7b: the first free height over the logs and leaves of each Java
/// chunk's trees, per column: what Java's `MOTION_BLOCKING` heightmap adds
/// for the plant patches decorated after them in the same chunk.
pub(super) type TreeTops = rustc_hash::FxHashMap<(i32, i32), rustc_hash::FxHashMap<(i32, i32), i32>>;
const TREE_SALT: u64 = 0x7EE7_0007;

/// A biome's tree placed feature in Java 26.3.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Feature {
    Plains,
    Forest,
    Birch,
    BirchTall,
    FlowerForest,
    Taiga,
    Grove,
    Jungle,
    SparseJungle,
    Bamboo,
    Savanna,
    WindsweptSavanna,
    Snowy,
    WindsweptHills,
    WindsweptForest,
    Water,
    Badlands,
    OldGrowthPine,
    OldGrowthSpruce,
    DarkForest,
    PaleGarden,
    Meadow,
    MushroomIsland,
    Mangrove,
    Cherry,
    Swamp,
    Dappled,
    CactusDesert,
    CactusDecorated,
    /// `patch_waterlily` (swamps and mangrove swamps).
    Waterlily,
    /// `forest_rock` (old growth taigas; Java places it in `local_modifications`).
    ForestRock,
}

const FEATURES: [Feature; 31] = {
    use Feature::*;
    [
        ForestRock,
        Plains,
        Forest,
        Birch,
        BirchTall,
        FlowerForest,
        Taiga,
        Grove,
        Jungle,
        SparseJungle,
        Bamboo,
        Savanna,
        WindsweptSavanna,
        Snowy,
        WindsweptHills,
        WindsweptForest,
        Water,
        Badlands,
        OldGrowthPine,
        OldGrowthSpruce,
        DarkForest,
        PaleGarden,
        Meadow,
        MushroomIsland,
        Mangrove,
        Cherry,
        Swamp,
        Dappled,
        CactusDesert,
        CactusDecorated,
        Waterlily,
    ]
};

/// The tree features a biome lists (`trees_*`, `*_vegetation`,
/// `birch_tall`, the cactus patches).
fn features_of(biome: Biome) -> &'static [Feature] {
    use Biome::*;
    use Feature as F;
    match biome {
        Plains | SunflowerPlains => &[F::Plains],
        Forest => &[F::Forest],
        BirchForest => &[F::Birch],
        OldGrowthBirchForest => &[F::BirchTall],
        FlowerForest => &[F::FlowerForest],
        Taiga | SnowyTaiga => &[F::Taiga],
        Grove => &[F::Grove],
        Jungle => &[F::Jungle],
        SparseJungle => &[F::SparseJungle],
        BambooJungle => &[F::Bamboo],
        Savanna | SavannaPlateau => &[F::Savanna],
        WindsweptSavanna => &[F::WindsweptSavanna],
        SnowyPlains | IceSpikes => &[F::Snowy],
        WindsweptHills | WindsweptGravellyHills => &[F::WindsweptHills],
        WindsweptForest => &[F::WindsweptForest],
        Ocean | DeepOcean | ColdOcean | DeepColdOcean | LukewarmOcean | DeepLukewarmOcean | WarmOcean | FrozenOcean
        | DeepFrozenOcean | River | FrozenRiver => &[F::Water],
        WoodedBadlands => &[F::Badlands, F::CactusDecorated],
        Badlands | ErodedBadlands => &[F::CactusDecorated],
        Desert => &[F::CactusDesert],
        OldGrowthPineTaiga => &[F::ForestRock, F::OldGrowthPine],
        OldGrowthSpruceTaiga => &[F::ForestRock, F::OldGrowthSpruce],
        DarkForest => &[F::DarkForest],
        PaleGarden => &[F::PaleGarden],
        Meadow => &[F::Meadow],
        MushroomFields => &[F::MushroomIsland],
        MangroveSwamp => &[F::Mangrove, F::Waterlily],
        CherryGrove => &[F::Cherry],
        Swamp => &[F::Swamp, F::Waterlily],
        DappledForest => &[F::Dappled],
        _ => &[],
    }
}

/// Java's `weighted_list` of `a` (weight 9) and `a + 1` (weight 1).
fn nine_to_one(rng: &mut Rng, a: u32) -> u32 {
    a + (rng.below(10) == 9) as u32
}

/// The placed feature's count for one Java chunk.
fn count(f: Feature, rng: &mut Rng) -> u32 {
    use Feature::*;
    match f {
        Plains => (rng.below(20) == 19) as u32,
        Forest | Birch | BirchTall | Taiga | Grove | OldGrowthPine | OldGrowthSpruce | Cherry => nine_to_one(rng, 10),
        FlowerForest => nine_to_one(rng, 6),
        Jungle => nine_to_one(rng, 50),
        SparseJungle | Swamp | WindsweptSavanna => nine_to_one(rng, 2),
        Bamboo => nine_to_one(rng, 30),
        Savanna => nine_to_one(rng, 1),
        Snowy | WindsweptHills | Water => nine_to_one(rng, 0),
        WindsweptForest => nine_to_one(rng, 3),
        Badlands => nine_to_one(rng, 5),
        DarkForest | PaleGarden => 16,
        Mangrove => 25,
        Dappled => 6,
        ForestRock => 2,
        Waterlily => 4,
        MushroomIsland => 1,
        // `rarity_filter`s: one origin, one Java chunk in n.
        Meadow => (rng.below(100) == 0) as u32,
        CactusDesert => (rng.below(6) == 0) as u32,
        CactusDecorated => (rng.below(13) == 0) as u32,
    }
}

/// The configured selector a tree feature runs (the `feature` of Java's
/// `trees_*` placed features).
fn selector(f: Feature) -> &'static str {
    match f {
        Feature::Plains => "trees_plains",
        Feature::Forest => "trees_birch_and_oak_leaf_litter",
        Feature::Birch => "trees_birch",
        Feature::BirchTall => "birch_tall",
        Feature::FlowerForest => "trees_flower_forest",
        Feature::Taiga => "trees_taiga",
        Feature::Grove => "trees_grove",
        Feature::Jungle => "trees_jungle",
        Feature::SparseJungle => "trees_sparse_jungle",
        Feature::Bamboo => "bamboo_vegetation",
        Feature::Savanna | Feature::WindsweptSavanna => "trees_savanna",
        Feature::Snowy => "trees_snowy",
        Feature::WindsweptHills | Feature::WindsweptForest => "trees_windswept_hills",
        Feature::Water => "trees_water",
        Feature::Badlands => "trees_badlands",
        Feature::OldGrowthPine => "trees_old_growth_pine_taiga",
        Feature::OldGrowthSpruce => "trees_old_growth_spruce_taiga",
        Feature::DarkForest => "dark_forest_vegetation",
        Feature::PaleGarden => "pale_garden_vegetation",
        Feature::Meadow => "meadow_trees",
        Feature::MushroomIsland => "mushroom_island_vegetation",
        Feature::Mangrove => "mangrove_vegetation",
        Feature::Cherry => "cherry_bees_005",
        Feature::Swamp => "swamp_oak",
        Feature::Dappled => "trees_dappled_forest",
        _ => "",
    }
}

/// The sapling a placed `trees_*` feature's own `would_survive` filter
/// tests (the selectors' entries carry their own).
fn top_sapling(f: Feature) -> Option<&'static str> {
    match f {
        Feature::Plains | Feature::Badlands | Feature::Swamp => Some("oak_sapling"),
        Feature::Birch => Some("birch_sapling"),
        Feature::Cherry => Some("cherry_sapling"),
        Feature::Snowy => Some("spruce_sapling"),
        _ => None,
    }
}

/// The placed feature a configured selector picks, drawing as Java's
/// `random_selector`, `random_boolean_selector` and
/// `weighted_random_selector` do; any other feature is its own choice.
fn choose(cfg: &Value, rng: &mut Rng) -> Value {
    let list = |k: &str| cfg[k].as_array().cloned().unwrap_or_default();
    match cfg["type"].as_str().unwrap_or("").trim_start_matches("minecraft:") {
        "random_selector" => {
            for e in list("features") {
                if rng.next_float() < e["chance"].as_f64().unwrap_or(0.0) as f32 {
                    return e["feature"].clone();
                }
            }
            cfg["default"].clone()
        }
        "random_boolean_selector" => {
            if rng.next_bool() {
                cfg["feature_true"].clone()
            } else {
                cfg["feature_false"].clone()
            }
        }
        "weighted_random_selector" => {
            let f = list("features");
            let total: i32 = f.iter().map(|e| e["weight"].as_i64().unwrap_or(1) as i32).sum();
            let mut roll = rng.next_int(total.max(1));
            for e in &f {
                let w = e["weight"].as_i64().unwrap_or(1) as i32;
                if roll < w {
                    return e["data"].clone();
                }
                roll -= w;
            }
            Value::Null
        }
        _ => serde_json::json!({ "feature": cfg.clone(), "placement": [] }),
    }
}

/// A fallen tree's wood and whether it is the super birch's, from the
/// placed or configured feature's name.
fn fallen(choice: &Value) -> Option<(Wood, bool)> {
    let name = match choice {
        Value::String(s) => s.trim_start_matches("minecraft:").to_owned(),
        Value::Object(o) => {
            o.get("feature").and_then(Value::as_str).unwrap_or("").trim_start_matches("minecraft:").to_owned()
        }
        _ => return None,
    };
    Some(match name.as_str() {
        "fallen_oak_tree" => (Wood::Oak, false),
        "fallen_birch_tree" => (Wood::Birch, false),
        "fallen_super_birch_tree" => (Wood::Birch, true),
        "fallen_spruce_tree" => (Wood::Spruce, false),
        "fallen_jungle_tree" => (Wood::Jungle, false),
        _ => return None,
    })
}

/// The deepest water the feature's `surface_water_depth_filter` allows.
fn max_water_depth(f: Feature) -> Option<i32> {
    match f {
        Feature::Mangrove => Some(5),
        // The meadow and mushroom island features and the cactus patches
        // have no water filter; the patches test each block.
        Feature::Meadow | Feature::MushroomIsland | Feature::CactusDesert | Feature::CactusDecorated => None,
        Feature::ForestRock | Feature::Waterlily => None,
        _ => Some(0),
    }
}

impl Generator {
    /// Generation 7's trees, huge mushrooms, fallen trees and cacti whose
    /// origin can reach the chunk at `base`.
    pub(super) fn place_trees_v7(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) -> TreeTops {
        let mut tops = TreeTops::default();
        let reach = TREE_REACH + 8;
        let lo = IVec2::new(base.x - reach, base.z - reach);
        let hi = IVec2::new(base.x + CHUNK_SIZE_I + reach, base.z + CHUNK_SIZE_I + reach);
        let mut terrain = Base::new(self);
        for cz in lo.y.div_euclid(JAVA_CELL)..=hi.y.div_euclid(JAVA_CELL) {
            for cx in lo.x.div_euclid(JAVA_CELL)..=hi.x.div_euclid(JAVA_CELL) {
                // The features of the biomes in the Java chunk, sampled on
                // its 4 × 4 biome grid as Java collects them.
                let mut present: Vec<Feature> = Vec::new();
                for qz in 0..4 {
                    for qx in 0..4 {
                        let biome = self.terrain_column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2).biome;
                        for &f in features_of(biome) {
                            if !present.contains(&f) {
                                present.push(f);
                            }
                        }
                    }
                }
                // In Java's feature order.
                for f in FEATURES.into_iter().filter(|f| present.contains(f)) {
                    let salt = TREE_SALT ^ ((f as u64) << 32);
                    let mut rng = Rng(hash3(cx, cz, f as i32, self.seed ^ salt));
                    for _ in 0..count(f, &mut rng) {
                        let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                        let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                        let mut tree = Rng(rng.next_u64());
                        if x < lo.x || x >= hi.x || z < lo.y || z >= hi.y {
                            continue;
                        }
                        let grown = self.place_tree_v7(blocks, base, &mut terrain, f, IVec2::new(x, z), &mut tree);
                        let cell = tops.entry((cx, cz)).or_default();
                        for (p, b) in grown.into_iter().flatten() {
                            if b.is_log() || b.is_leaves() {
                                let top = cell.entry((p.x, p.z)).or_insert(i32::MIN);
                                *top = (*top).max(p.y + 1);
                            }
                        }
                    }
                }
            }
        }
        tops
    }

    #[allow(clippy::too_many_arguments)]
    fn place_tree_v7(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        terrain: &mut Base,
        f: Feature,
        at: IVec2,
        rng: &mut Rng,
    ) -> Option<Vec<(IVec3, Block)>> {
        let col = self.terrain_column(at.x, at.y);
        if !features_of(col.biome).contains(&f) || !self.terrain_vegetation(at.x, at.y) {
            return None;
        }
        if col.height + TREE_TOP < base.y || col.height - 8 > base.y + CHUNK_SIZE_I {
            return None;
        }
        if matches!(f, Feature::CactusDesert | Feature::CactusDecorated) {
            self.cactus_patch(blocks, base, at, rng);
            return None;
        }
        if f == Feature::Waterlily {
            self.waterlily_patch(blocks, base, at, rng);
            return None;
        }
        if f == Feature::ForestRock {
            self.forest_rock(blocks, base, IVec3::new(at.x, col.height + 1, at.y), rng);
            return None;
        }
        // `surface_water_depth_filter`: the sea fills up to y 62, over
        // ground lower than that.
        if let Some(depth) = max_water_depth(f)
            && SEA_LEVEL - 1 - col.height > depth
        {
            return None;
        }
        let ground = IVec3::new(at.x, col.height, at.y);
        let sel = jf::configured_named(selector(f))?;
        // Generation 5's poplars stay the engine's port (`poplar_trees`);
        // the dappled forest's spruces are Java's `spruce_checked` (R7b).
        if f == Feature::Dappled {
            let h = rng.next_u64();
            let total: u64 = super::super::poplar_trees::DAPPLED_SELECTOR.iter().map(|e| e.1).sum();
            let mut pick = (h >> 40) % total;
            let mut choice = 0;
            for (i, &(_, weight)) in super::super::poplar_trees::DAPPLED_SELECTOR.iter().enumerate() {
                if pick < weight {
                    choice = i;
                    break;
                }
                pick -= weight;
            }
            if choice == 3 {
                let spruce = Value::String("spruce_checked".into());
                return self.grow_v7(blocks, base, terrain, ground, &spruce, None, rng);
            }
            let surface = self.ground_block(col, at.x, at.y);
            if !ob::dirt_like(surface) {
                return None;
            }
            let mut tree_blocks: Vec<(IVec3, Block)> = Vec::new();
            let ground_at = |x: i32, z: i32| Some(self.terrain_column(x, z).height);
            super::super::poplar_trees::dappled_forest_tree(ground, h, &ground_at, &mut |p, b| {
                tree_blocks.push((p, b))
            });
            if !tree_blocks.is_empty() && self.tree_terrain_clear(ground, &tree_blocks) {
                for &(p, b) in &tree_blocks {
                    Self::put(blocks, base, p, b);
                }
                return Some(tree_blocks);
            }
            return None;
        }
        // Java's selectors draw first: a fallen tree is R7's port of
        // `FallenTreeFeature`, everything else runs from Java's data.
        let mut probe = Rng(rng.0);
        let choice = choose(sel, &mut probe);
        if let Some((wood, super_birch)) = fallen(&choice) {
            self.fallen_tree(blocks, base, ground, wood, super_birch, &mut probe);
            return None;
        }
        let filter = top_sapling(f).map(|s| serde_json::json!({"type": "would_survive", "state": s}));
        let selector = serde_json::json!({ "feature": sel.clone(), "placement": [] });
        self.grow_v7(blocks, base, terrain, ground, &selector, filter.as_ref(), rng)
    }

    /// Runs the placed feature `placed` (a tree selector or a tree) from the
    /// trunk's foot over `ground`, against the carved terrain, and writes
    /// this chunk's share: blocks no other tree took, logs over leaves and
    /// plants. Trees read only the terrain and themselves, so every chunk
    /// grows the same tree.
    #[allow(clippy::too_many_arguments)]
    fn grow_v7(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        terrain: &mut Base,
        ground: IVec3,
        placed: &Value,
        filter: Option<&Value>,
        rng: &mut Rng,
    ) -> Option<Vec<(IVec3, Block)>> {
        let origin = ground + IVec3::Y;
        let mut own = Rng(rng.next_u64());
        let mut scratch = Scratch::new(terrain);
        if let Some(filter) = filter
            && !jf::test(filter, &mut scratch, origin)
        {
            return None;
        }
        if !jf::place_placed(placed, &mut scratch, &mut own, origin) {
            return None;
        }
        let grown: Vec<(IVec3, Block)> =
            scratch.placed.iter().filter(|(_, (was, now))| was != now).map(|(&p, &(_, now))| (p, now)).collect();
        if grown.is_empty() || !self.tree_terrain_clear(ground, &grown) {
            return None;
        }
        for (&p, &(was, now)) in &scratch.placed {
            let l = p - base;
            if was == now || l.cmplt(IVec3::ZERO).any() || l.cmpge(IVec3::splat(CHUNK_SIZE_I)).any() {
                continue;
            }
            let i = index(l.x as usize, l.y as usize, l.z as usize);
            let cur = blocks[i];
            if cur == was
                || (now.is_log()
                    && (cur.is_leaves() || cur.kind() == crate::world::block::RenderKind::Cross)
                    && !cur.is_log())
            {
                blocks[i] = now;
            }
        }
        Some(grown)
    }

    /// Whether `p` is open for a fallen log (`TreeFeature.validTreePos`)
    /// and whether the block under it is solid ground, from the terrain
    /// heights, which every chunk sees alike.
    fn fallen_cell(&self, p: IVec3) -> (bool, bool) {
        let col = self.terrain_column(p.x, p.z);
        let open = p.y > col.height && (p.y >= SEA_LEVEL || col.height >= SEA_LEVEL - 1);
        (open, p.y - 1 == col.height && col.height >= SEA_LEVEL - 1)
    }

    /// `FallenTreeFeature.place`: a stump on the ground with
    /// `trunk_vine` (oak and jungle), a log of the feature's length less two
    /// lying two or three blocks away in a random direction on ground no
    /// more than five lower, with at most two blocks of gap under it, and
    /// `attached_to_logs` mushrooms on top (one log in ten; red twice as
    /// often as brown).
    fn fallen_tree(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        ground: IVec3,
        wood: Wood,
        super_birch: bool,
        rng: &mut Rng,
    ) {
        let mut out: Vec<(IVec3, Block)> = Vec::new();
        let stump = ground + IVec3::Y;
        out.push((stump, wood.log()));
        if matches!(wood, Wood::Oak | Wood::Jungle) {
            for (d, facing) in [
                (IVec3::NEG_X, Facing::East),
                (IVec3::X, Facing::West),
                (IVec3::NEG_Z, Facing::South),
                (IVec3::Z, Facing::North),
            ] {
                if rng.below(3) > 0 && self.fallen_cell(stump + d).0 {
                    out.push((stump + d, ob::vine(facing)));
                }
            }
        }
        let dir = [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X][rng.below(4) as usize];
        let (lo, hi) = match (wood, super_birch) {
            (_, true) => (5, 15),
            (Wood::Birch, _) => (5, 8),
            (Wood::Spruce, _) => (6, 10),
            (Wood::Jungle, _) => (4, 11),
            _ => (4, 7),
        };
        let length = lo + rng.below((hi - lo + 1) as u32) as i32 - 2;
        let mut start = stump + dir * (2 + rng.below(2) as i32) + IVec3::Y;
        for _ in 0..6 {
            let (open, over) = self.fallen_cell(start);
            if open && over {
                break;
            }
            start -= IVec3::Y;
        }
        let mut gap = 0;
        let fits = (0..length).all(|i| {
            let (open, over) = self.fallen_cell(start + dir * i);
            gap = if over { 0 } else { gap + 1 };
            open && gap <= 2
        });
        if fits {
            let log = crate::world::wood::axis_placed(wood.log(), dir).unwrap_or(wood.log());
            let logs: Vec<IVec3> = (0..length).map(|i| start + dir * i).collect();
            out.extend(logs.iter().map(|&p| (p, log)));
            // `attached_to_logs`: the logs in a shuffled order, each with
            // its chance; only `up` is listed.
            let mut order = logs;
            for i in (1..order.len()).rev() {
                order.swap(i, rng.below(i as u32 + 1) as usize);
            }
            for p in order {
                let mushroom = if rng.below(3) < 2 { Block::RED_MUSHROOM } else { Block::BROWN_MUSHROOM };
                if (rng.unit() as f32) <= 0.1 && self.fallen_cell(p + IVec3::Y).0 {
                    out.push((p + IVec3::Y, mushroom));
                }
            }
        }
        if !self.tree_terrain_clear(ground, &out) {
            return;
        }
        for (p, b) in out {
            Self::put(blocks, base, p, b);
        }
    }

    /// `patch_waterlily` from origin `at`: ten tries offset by trapezoids
    /// (±7 across, ±3 up) from the `WORLD_SURFACE_WG` surface, each into
    /// air over still water (the sea, or a swamp's pools at y 62).
    fn waterlily_patch(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, at: IVec2, rng: &mut Rng) {
        let surface = self.terrain_column(at.x, at.y).height.max(SEA_LEVEL - 1) + 1;
        let trapezoid = |rng: &mut Rng, r: i32| rng.below(r as u32 + 1) as i32 - rng.below(r as u32 + 1) as i32;
        for _ in 0..10 {
            let p = IVec3::new(at.x + trapezoid(rng, 7), surface + trapezoid(rng, 3), at.y + trapezoid(rng, 7));
            if p.y != SEA_LEVEL {
                continue;
            }
            let col = self.terrain_column(p.x, p.z);
            let water = if col.height < SEA_LEVEL - 1 {
                !(col.frozen && self.ice_sheet_at(p.x, p.z))
            } else {
                col.height == SEA_LEVEL - 1 && self.ground_block(col, p.x, p.z) == Block::WATER
            };
            if water {
                Self::put(blocks, base, p, ob::LILY_PAD);
            }
        }
    }

    /// `forest_rock`: `BlockBlobFeature` of mossy cobblestone on the
    /// surface, three blobs of radius 0 to 1 per axis, each from a cell
    /// beside or below the last.
    fn forest_rock(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, mut origin: IVec3, rng: &mut Rng) {
        let mut out = Vec::new();
        for _ in 0..3 {
            let r = IVec3::new(rng.below(2) as i32, rng.below(2) as i32, rng.below(2) as i32);
            let tr = (r.x + r.y + r.z) as f32 * 0.333 + 0.5;
            for y in -r.y..=r.y {
                for z in -r.z..=r.z {
                    for x in -r.x..=r.x {
                        if ((x * x + y * y + z * z) as f32) <= tr * tr {
                            out.push((origin + IVec3::new(x, y, z), Block::MOSSY_COBBLESTONE));
                        }
                    }
                }
            }
            origin += IVec3::new(-1 + rng.below(2) as i32, -(rng.below(2) as i32), -1 + rng.below(2) as i32);
        }
        if self.tree_terrain_clear(origin, &out) {
            for (p, b) in out {
                Self::put(blocks, base, p, b);
            }
        }
    }

    /// `patch_cactus_desert` / `patch_cactus_decorated` from origin `at`:
    /// ten tries offset by trapezoids (±7 across, ±3 up) from the
    /// `MOTION_BLOCKING` surface, each into air a cactus survives in, a
    /// column one to three blocks tall (biased to the bottom) with a
    /// flower on top one time in four.
    fn cactus_patch(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, at: IVec2, rng: &mut Rng) {
        let top = self.terrain_column(at.x, at.y).height + 1;
        let trapezoid = |rng: &mut Rng, r: i32| rng.below(r as u32 + 1) as i32 - rng.below(r as u32 + 1) as i32;
        for _ in 0..10 {
            let p = IVec3::new(at.x + trapezoid(rng, 7), top + trapezoid(rng, 3), at.y + trapezoid(rng, 7));
            // `biased_to_bottom` 1..=3 and the flower's weighted list.
            let bias = rng.below(3) + 1;
            let tall = 1 + rng.below(bias) as i32;
            let flower = rng.below(4) == 0;
            let col = self.terrain_column(p.x, p.z);
            if p.y != col.height + 1 || col.height < SEA_LEVEL - 1 || !self.terrain_vegetation(p.x, p.z) {
                continue;
            }
            let soil = self.ground_block(col, p.x, p.z);
            if !matches!(soil, Block::SAND | Block::RED_SAND) {
                continue;
            }
            // A cactus needs open air on its four sides.
            let sides_open = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .all(|&(dx, dz)| self.terrain_column(p.x + dx, p.z + dz).height < p.y);
            if !sides_open {
                continue;
            }
            for dy in 0..tall {
                Self::put(blocks, base, p + IVec3::Y * dy, Block::CACTUS);
            }
            if flower {
                Self::put(blocks, base, p + IVec3::Y * tall, crate::world::biome_plants::CACTUS_FLOWER);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::{Dimension, Generation};

    /// Java's selectors keep their shares: a plains tree is a fancy oak one
    /// time in three, a jungle tree a bush half the time, a few taiga trees
    /// fall.
    #[test]
    fn selectors_follow_javas_chances() {
        let name = |v: &Value| match v {
            Value::String(s) => s.trim_start_matches("minecraft:").to_owned(),
            other => other["feature"].as_str().unwrap_or("").trim_start_matches("minecraft:").to_owned(),
        };
        let sel = |f: Feature| jf::configured_named(selector(f)).expect("selector");
        let mut rng = Rng(7);
        let n = 30_000;
        let fancy = (0..n).filter(|_| name(&choose(sel(Feature::Plains), &mut rng)).starts_with("fancy_oak")).count();
        assert!((fancy as f32 / n as f32 - 0.3333).abs() < 0.02, "plains fancy oaks {fancy}");
        let bush = (0..n).filter(|_| name(&choose(sel(Feature::Jungle), &mut rng)) == "jungle_bush").count();
        // Fancy oak (0.1) is tried first: 0.9 × 0.5.
        assert!((bush as f32 / n as f32 - 0.45).abs() < 0.02, "jungle bushes {bush}");
        let fell = (0..n).filter(|_| fallen(&choose(sel(Feature::Taiga), &mut rng)).is_some()).count();
        assert!(fell > 0 && fell < n / 50, "a few fallen spruces {fell}");
    }

    /// Counts per Java chunk: ten trees in a forest, one in twenty plains
    /// chunks, fifty in a jungle.
    #[test]
    fn counts_follow_javas_placed_features() {
        let mut rng = Rng(3);
        let n = 20_000;
        let mean = |f: Feature, rng: &mut Rng| (0..n).map(|_| count(f, rng)).sum::<u32>() as f32 / n as f32;
        assert!((mean(Feature::Forest, &mut rng) - 10.1).abs() < 0.05);
        assert!((mean(Feature::Plains, &mut rng) - 0.05).abs() < 0.01);
        assert!((mean(Feature::Jungle, &mut rng) - 50.1).abs() < 0.05);
        assert!((mean(Feature::Meadow, &mut rng) - 0.01).abs() < 0.005);
    }

    /// Trunk feet and columns of `biome` in up to three chunk columns near
    /// its nearest stretch that lie wholly in it.
    fn logs_in(g: &Generator, biome: Biome) -> (usize, usize) {
        let at = g.nearest_biome(IVec2::ZERO, biome, 20_000).expect("biome");
        let c = crate::world::chunk::chunk_of(at);
        let whole = |cx: i32, cz: i32| {
            (0..=4).all(|i| {
                (0..=4).all(|j| {
                    g.terrain_column(cx * CHUNK_SIZE_I + i * 7 + 1, cz * CHUNK_SIZE_I + j * 7 + 1).biome == biome
                })
            })
        };
        let mut picked = Vec::new();
        for r in 0i32..10 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if (dx.abs() == r || dz.abs() == r) && picked.len() < 3 && whole(c.x + dx, c.z + dz) {
                        picked.push(IVec2::new(c.x + dx, c.z + dz));
                    }
                }
            }
        }
        assert!(!picked.is_empty(), "a chunk column wholly in {}", biome.name());
        let (mut trunks, mut columns) = (0, 0);
        for column in picked {
            {
                for cy in 1..5 {
                    let cpos = IVec3::new(column.x, cy, column.y);
                    let data = g.generate(cpos);
                    for z in 0..32 {
                        for x in 0..32 {
                            let (wx, wz) = (cpos.x * CHUNK_SIZE_I + x as i32, cpos.z * CHUNK_SIZE_I + z as i32);
                            let col = g.terrain_column(wx, wz);
                            if cy == 1 && col.biome == biome {
                                columns += 1;
                            }
                            let ly = col.height + 1 - cpos.y * CHUNK_SIZE_I;
                            if col.biome == biome
                                && (0..CHUNK_SIZE_I).contains(&ly)
                                && data.get(x, ly as usize, z).is_log()
                            {
                                trunks += 1;
                            }
                        }
                    }
                }
            }
        }
        (trunks, columns)
    }

    /// Generation 7 forests hold Java's ten trees a chunk and plains about
    /// one in twenty chunks; generation 6 keeps its hand-tuned cells.
    #[test]
    fn generation_7_tree_densities_follow_java() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let (forest, forest_cols) = logs_in(&g, Biome::Forest);
        let (plains, plains_cols) = logs_in(&g, Biome::Plains);
        let per_chunk = |trunks: usize, cols: usize| trunks as f32 * 256.0 / cols.max(1) as f32;
        eprintln!(
            "trunks per 16 x 16: forest {:.2} ({forest} in {forest_cols} columns), plains {:.2} ({plains} in {plains_cols})",
            per_chunk(forest, forest_cols),
            per_chunk(plains, plains_cols)
        );
        assert!(per_chunk(forest, forest_cols) > 4.0, "forests are dense");
        assert!(per_chunk(plains, plains_cols) < 1.0, "plains are open");
    }
}
