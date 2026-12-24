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
use rustc_hash::FxHashMap;

use super::{Biome, Block, CHUNK_VOLUME, Generator, SEA_LEVEL, ob};
use crate::world::block::{Facing, Wood};
use crate::world::java_feature::{self as jf, JavaRandom};
use crate::world::noise::hash3;
use crate::world::structure::Rng;
use serde_json::Value;

use super::java_placed::{Near, Overlay, Stage};
use crate::world::java_feature::Level;

const JAVA_CELL: i32 = 16;

/// R7b: the first free height over the logs and leaves of each Java
/// chunk's trees, per column: what Java's `MOTION_BLOCKING` heightmap adds
/// for the plant patches decorated after them in the same chunk. R7c:
/// without leaves (`MOTION_BLOCKING_NO_LEAVES`) and with them, from the
/// Java chunk's decoration up to its trees.
pub(super) type TreeTops = rustc_hash::FxHashMap<(i32, i32), std::sync::Arc<super::java_placed::Decoration>>;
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
    match jf::bare(cfg["type"].as_str().unwrap_or("")) {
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

/// The placed or configured feature's name a selector's choice names.
fn placed_name(choice: &Value) -> String {
    match choice {
        Value::String(s) => jf::bare(s).to_owned(),
        Value::Object(o) => jf::bare(o.get("feature").and_then(Value::as_str).unwrap_or("")).to_owned(),
        _ => String::new(),
    }
}

/// A fallen tree's wood and whether it is the super birch's, from the
/// placed or configured feature's name.
fn fallen(choice: &Value) -> Option<(Wood, bool)> {
    let name = placed_name(choice);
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
    /// Generation 7's trees, huge mushrooms, fallen trees and cacti that
    /// reach the chunk at `base`: the tree stage of each Java chunk's
    /// decoration round it (R7c: a Java chunk's trees see the ones it grew
    /// before them). A block is written where the chunk still holds the
    /// block the tree replaced, and a log over another Java chunk's leaves
    /// or plants.
    pub(super) fn place_trees_v7(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, near: &Near) -> TreeTops {
        for (_, dec) in &near.surface {
            for (i, c) in dec.changes_in(Stage::Trees, base) {
                let cur = blocks[i];
                if cur == c.was
                    || (c.now.is_log()
                        && (cur.is_leaves() || cur.kind() == crate::world::block::RenderKind::Cross)
                        && !cur.is_log())
                {
                    blocks[i] = c.now;
                }
            }
        }
        near.surface.iter().cloned().collect()
    }

    /// R7c: the trees, huge mushrooms, fallen trees, cacti, lily pads and
    /// forest rocks of Java chunk `(cx, cz)`, in Java's feature order, into
    /// its decoration (`level`), each seeing the ones before it.
    pub(super) fn place_trees_in_java_chunk(&self, level: &mut Overlay, cx: i32, cz: i32) {
        // The features of the biomes in the Java chunk, sampled on its
        // 4 × 4 biome grid as Java collects them.
        let mut present: Vec<Feature> = Vec::new();
        let mut include = |biome| {
            for &f in features_of(biome) {
                if !present.contains(&f) {
                    present.push(f);
                }
            }
        };
        if let Some(biomes) = self.explicit_biomes() {
            for &biome in biomes {
                include(biome);
            }
        } else {
            for qz in 0..4 {
                for qx in 0..4 {
                    include(self.terrain_column(cx * JAVA_CELL + qx * 4 + 2, cz * JAVA_CELL + qz * 4 + 2).biome);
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
                self.place_tree_v7(level, f, IVec2::new(x, z), &mut tree);
            }
        }
    }

    fn place_tree_v7(&self, level: &mut Overlay, f: Feature, at: IVec2, rng: &mut Rng) -> Option<()> {
        let col = self.terrain_column(at.x, at.y);
        let v12 = self.generation >= super::Generation::V12;
        let biome = self.biome_source.map_or(col.biome, |source| {
            let y = if !v12 {
                col.height + 1
            } else {
                let heightmap = match f {
                    Feature::CactusDesert | Feature::CactusDecorated => "WORLD_SURFACE_WG",
                    Feature::Waterlily | Feature::ForestRock => "MOTION_BLOCKING",
                    _ => "OCEAN_FLOOR",
                };
                level.heightmap(heightmap, at.x, at.y)
            };
            source.block(self, IVec3::new(at.x, y, at.y))
        });
        if !features_of(biome).contains(&f) || !self.terrain_vegetation(at.x, at.y) {
            return None;
        }
        if matches!(f, Feature::CactusDesert | Feature::CactusDecorated) {
            if v12 {
                self.cactus_patch_v12(level, at, rng);
            } else {
                self.cactus_patch(level, at, rng);
            }
            return None;
        }
        if f == Feature::Waterlily {
            if v12 {
                self.waterlily_patch_v12(level, at, rng);
            } else {
                self.waterlily_patch(level, at, rng);
            }
            return None;
        }
        if f == Feature::ForestRock {
            if v12 {
                // v1.10 Track 8: the `MOTION_BLOCKING` heightmap of the Java
                // chunk's decoration so far (the trees before the rock).
                let top = level.heightmap("MOTION_BLOCKING", at.x, at.y);
                self.forest_rock_v12(level, IVec3::new(at.x, top, at.y), rng);
            } else {
                self.forest_rock(level, IVec3::new(at.x, col.height + 1, at.y), rng);
            }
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
        // Java's selectors draw first, and the chosen feature goes on with
        // the same stream (R7c: the choice is the one placed). A fallen
        // tree is R7's port of `FallenTreeFeature` (the poplars' the
        // generation 5 port), everything else runs from Java's data: the
        // dappled forest's poplars too since R7c.
        let mut probe = Rng(rng.0);
        let choice = choose(sel, &mut probe);
        if let Some((wood, super_birch)) = fallen(&choice) {
            if v12 {
                // v1.10 Track 8: the origin on the `OCEAN_FLOOR` heightmap
                // of the decoration so far (an earlier tree's crown raises
                // it), and the placed feature's `would_survive` sapling
                // filter there, as Java's `fallen_*_tree` placed features.
                let ground = IVec3::new(at.x, level.heightmap("OCEAN_FLOOR", at.x, at.y) - 1, at.y);
                if placed_filters(&choice, level, ground + IVec3::Y) {
                    self.fallen_tree(level, ground, wood, super_birch, &mut probe);
                }
            } else {
                self.fallen_tree(level, ground, wood, super_birch, &mut probe);
            }
            return None;
        }
        if placed_name(&choice) == "fallen_poplar_tree" {
            let mut out: Vec<(IVec3, Block)> = Vec::new();
            let ground_at = |x: i32, z: i32| Some(self.terrain_column(x, z).height);
            super::super::poplar_trees::fallen_poplar(ground, probe.next_u64(), &ground_at, &mut |p, b| {
                out.push((p, b))
            });
            if !out.is_empty() && self.tree_terrain_clear(ground, &out) {
                for (p, b) in out {
                    put_into(level, p, b);
                }
            }
            return None;
        }
        let filter = top_sapling(f).map(|s| serde_json::json!({"type": "would_survive", "state": s}));
        self.grow_v7(level, ground, &choice, filter.as_ref(), &mut probe)
    }

    /// Runs the placed feature `placed` (a tree selector or a tree) from the
    /// trunk's foot over `ground`, against the Java chunk's decoration so
    /// far (R7c: the terrain and the trees before it), and keeps it unless
    /// it fails or cuts into an adapted terrain's relief.
    fn grow_v7(
        &self,
        level: &mut Overlay,
        ground: IVec3,
        placed: &Value,
        filter: Option<&Value>,
        rng: &mut Rng,
    ) -> Option<()> {
        let origin = ground + IVec3::Y;
        let mut own = Rng(rng.next_u64());
        let mut layer = Layer::new(level);
        if let Some(filter) = filter
            && !jf::test(filter, &mut layer, origin)
        {
            return None;
        }
        if !jf::place_placed(placed, &mut layer, &mut own, origin) {
            return None;
        }
        let grown = layer.changes();
        if grown.is_empty() || !self.tree_terrain_clear(ground, &grown) {
            return None;
        }
        layer.commit();
        Some(())
    }

    /// Whether `p` is open for a fallen log (`TreeFeature.validTreePos`)
    /// and whether the block under it is solid ground, from the terrain
    /// heights, which every chunk sees alike.
    fn fallen_cell(&self, level: &mut Overlay, p: IVec3) -> (bool, bool) {
        if self.generation >= super::Generation::V12 {
            // v1.10 Track 8: `TreeFeature.validTreePos` and
            // `isOverSolidGround` against the Java chunk's decorated
            // terrain (its real ground, water, plants and earlier trees).
            let b = level.get(p);
            let open = jf::air(b) || jf::in_tag("replaceable_by_trees", b);
            return (open, jf::sturdy(level.get(p - IVec3::Y), IVec3::Y));
        }
        let col = self.terrain_column(p.x, p.z);
        // R7c: and not a block an earlier tree of the Java chunk placed.
        let b = level.get(p);
        let free = jf::air(b) || jf::in_tag("replaceable_by_trees", b);
        let open = free && p.y > col.height && (p.y >= SEA_LEVEL || col.height >= SEA_LEVEL - 1);
        (open, p.y - 1 == col.height && col.height >= SEA_LEVEL - 1)
    }

    /// Where a fallen tree's decorators may put a vine or a mushroom: the
    /// open cell of [`Generator::fallen_cell`], and from generation 12 the
    /// decorators' own test, `isAir` against the decorated terrain.
    fn fallen_decoration_open(&self, level: &mut Overlay, p: IVec3) -> bool {
        if self.generation >= super::Generation::V12 {
            return jf::air(level.get(p));
        }
        self.fallen_cell(level, p).0
    }

    /// `FallenTreeFeature.place`: a stump on the ground with
    /// `trunk_vine` (oak and jungle), a log of the feature's length less two
    /// lying two or three blocks away in a random direction on ground no
    /// more than five lower, with at most two blocks of gap under it, and
    /// `attached_to_logs` mushrooms on top (one log in ten; red twice as
    /// often as brown).
    fn fallen_tree(&self, level: &mut Overlay, ground: IVec3, wood: Wood, super_birch: bool, rng: &mut Rng) {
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
                if rng.below(3) > 0 && self.fallen_decoration_open(level, stump + d) {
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
            let (open, over) = self.fallen_cell(level, start);
            if open && over {
                break;
            }
            start -= IVec3::Y;
        }
        let mut gap = 0;
        let fits = (0..length).all(|i| {
            let (open, over) = self.fallen_cell(level, start + dir * i);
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
                if (rng.unit() as f32) <= 0.1 && self.fallen_decoration_open(level, p + IVec3::Y) {
                    out.push((p + IVec3::Y, mushroom));
                }
            }
        }
        if !self.tree_terrain_clear(ground, &out) {
            return;
        }
        for (p, b) in out {
            put_into(level, p, b);
        }
    }

    /// `patch_waterlily` from origin `at`: ten tries offset by trapezoids
    /// (±7 across, ±3 up) from the `WORLD_SURFACE_WG` surface, each into
    /// air over still water (the sea, or a swamp's pools at y 62).
    fn waterlily_patch(&self, level: &mut Overlay, at: IVec2, rng: &mut Rng) {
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
                put_into(level, p, ob::LILY_PAD);
            }
        }
    }

    /// `forest_rock`: `BlockBlobFeature` of mossy cobblestone on the
    /// surface, three blobs of radius 0 to 1 per axis, each from a cell
    /// beside or below the last.
    fn forest_rock(&self, level: &mut Overlay, mut origin: IVec3, rng: &mut Rng) {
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
                put_into(level, p, b);
            }
        }
    }

    /// `patch_cactus_desert` / `patch_cactus_decorated` from origin `at`:
    /// ten tries offset by trapezoids (±7 across, ±3 up) from the
    /// `MOTION_BLOCKING` surface, each into air a cactus survives in, a
    /// column one to three blocks tall (biased to the bottom) with a
    /// flower on top one time in four.
    fn cactus_patch(&self, level: &mut Overlay, at: IVec2, rng: &mut Rng) {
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
                put_into(level, p + IVec3::Y * dy, Block::CACTUS);
            }
            if flower {
                put_into(level, p + IVec3::Y * tall, crate::world::biome_plants::CACTUS_FLOWER);
            }
        }
    }
}

impl Generator {
    /// v1.10 Track 8 (generation 12): `patch_waterlily` as Java 26.4 places
    /// it, against the Java chunk's decorated terrain: the same tries as
    /// [`Generator::waterlily_patch`] from the `WORLD_SURFACE_WG` surface,
    /// each into air (`block_predicate_filter`) where a lily pad survives
    /// (`SimpleBlockFeature`, `LilyPadBlock.mayPlaceOn`): over a water
    /// source (`#supports_lily_pad` fluids) or `#supports_lily_pad` ice.
    fn waterlily_patch_v12(&self, level: &mut Overlay, at: IVec2, rng: &mut Rng) {
        let surface = level.heightmap("WORLD_SURFACE_WG", at.x, at.y);
        let trapezoid = |rng: &mut Rng, r: i32| rng.below(r as u32 + 1) as i32 - rng.below(r as u32 + 1) as i32;
        for _ in 0..10 {
            let p = IVec3::new(at.x + trapezoid(rng, 7), surface + trapezoid(rng, 3), at.y + trapezoid(rng, 7));
            if !jf::air(level.get(p)) {
                continue;
            }
            let below = level.get(p - IVec3::Y);
            let ice = LILY_PAD_ICE.iter().any(|id| jf::is_block(id, below));
            // The water the terrain's ice sheet will cover (painted after
            // the features, as Java's `freeze_top_layer` runs last) stays
            // bare, as in generation 7.
            if (jf::water_source(below) && !self.frozen_sheet(p)) || ice {
                level.set(p, ob::LILY_PAD);
            }
        }
    }

    /// Whether the water under `p` turns into the terrain's ice sheet.
    fn frozen_sheet(&self, p: IVec3) -> bool {
        let col = self.terrain_column(p.x, p.z);
        col.frozen && self.ice_sheet_at(p.x, p.z)
    }

    /// v1.10 Track 8 (generation 12): Java 26.4's `cactus` placed by
    /// `patch_cactus_desert` and `patch_cactus_decorated`, against the
    /// Java chunk's decorated terrain: from the `MOTION_BLOCKING` heightmap
    /// (the trees before it), ten tries offset by trapezoids, each into air
    /// where `CactusBlock.canSurvive` holds (no solid block or lava beside
    /// it, `#supports_cactus` sand or a cactus under it, no liquid above),
    /// then `BlockColumnFeature`: the column grows while the cells above it
    /// are air, trimmed from the flower down.
    fn cactus_patch_v12(&self, level: &mut Overlay, at: IVec2, rng: &mut Rng) {
        let top = level.heightmap("MOTION_BLOCKING", at.x, at.y);
        let trapezoid = |rng: &mut Rng, r: i32| rng.below(r as u32 + 1) as i32 - rng.below(r as u32 + 1) as i32;
        for _ in 0..10 {
            let p = IVec3::new(at.x + trapezoid(rng, 7), top + trapezoid(rng, 3), at.y + trapezoid(rng, 7));
            // `biased_to_bottom` 1..=3 and the flower's weighted list.
            let bias = rng.below(3) + 1;
            let tall = 1 + rng.below(bias) as i32;
            let flower = rng.below(4) == 0;
            if !self.terrain_vegetation(p.x, p.z) || !jf::air(level.get(p)) || !cactus_survives(level, p) {
                continue;
            }
            // `BlockColumnFeature`: each cell from the one above the origin
            // must be air, else the column is trimmed from its tip.
            let mut heights = [tall, i32::from(flower)];
            let total = tall + i32::from(flower);
            for i in 0..total {
                if !jf::air(level.get(p + IVec3::Y * (i + 1))) {
                    let mut trim = total - i;
                    for h in heights.iter_mut().rev() {
                        let cut = (*h).min(trim);
                        *h -= cut;
                        trim -= cut;
                    }
                    break;
                }
            }
            for dy in 0..heights[0] {
                level.set(p + IVec3::Y * dy, Block::CACTUS);
            }
            if heights[1] > 0 {
                level.set(p + IVec3::Y * heights[0], crate::world::biome_plants::CACTUS_FLOWER);
            }
        }
    }

    /// v1.10 Track 8 (generation 12): Java 26.4's `BlockBlobFeature` for
    /// `forest_rock`: down from `origin` until the block under it is
    /// `#forest_rock_can_place_on` (giving up within three of the bottom),
    /// then three blobs of mossy cobblestone, each set over whatever is
    /// there (`setBlockAndUpdate`), from a cell beside or below the last.
    fn forest_rock_v12(&self, level: &mut Overlay, mut origin: IVec3, rng: &mut Rng) {
        let bottom = crate::world::chunk::WORLD_MIN_Y + 3;
        while origin.y > bottom && !forest_rock_ground(level.get(origin - IVec3::Y)) {
            origin.y -= 1;
        }
        if origin.y <= bottom {
            return;
        }
        let ground = origin - IVec3::Y;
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
        if self.tree_terrain_clear(ground, &out) {
            for (p, b) in out {
                level.set(p, b);
            }
        }
    }
}

/// Java 26.4's `#supports_lily_pad` blocks.
const LILY_PAD_ICE: [&str; 3] = ["ice", "brittle_ice", "frosted_ice"];

/// `CactusBlock.canSurvive` against the Java chunk's decoration.
fn cactus_survives(level: &mut Overlay, p: IVec3) -> bool {
    for d in [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
        let n = level.get(p + d);
        if jf::solid(n) || n.is_lava() {
            return false;
        }
    }
    let below = level.get(p - IVec3::Y);
    (below.canonical() == Block::CACTUS || jf::in_tag("sand", below)) && !level.get(p + IVec3::Y).is_fluid()
}

/// Java 26.4's `#forest_rock_can_place_on`: `#substrate_overworld` (the
/// dirt, mud, moss and grass blocks) and `#base_stone_overworld`.
fn forest_rock_ground(b: Block) -> bool {
    const SUBSTRATE: [&str; 7] =
        ["mud", "muddy_mangrove_roots", "moss_block", "pale_moss_block", "grass_block", "podzol", "mycelium"];
    jf::in_tag("dirt", b) || jf::in_tag("base_stone_overworld", b) || SUBSTRATE.iter().any(|id| jf::is_block(id, b))
}

/// The `block_predicate_filter`s of placed feature `choice`'s own
/// placement (a fallen tree's `would_survive` sapling) at `origin`.
fn placed_filters(choice: &Value, level: &mut Overlay, origin: IVec3) -> bool {
    let Some((steps, _)) = jf::placed(choice) else { return true };
    steps.iter().all(|m| {
        jf::bare(m["type"].as_str().unwrap_or("")) != "block_predicate_filter"
            || jf::test(&m["predicate"], level, origin)
    })
}

/// [`Generator::put`]'s rule against the Java chunk's decoration: a block
/// goes into air, a non-leaf over leaves, mangrove roots and logs into
/// water, mud and plants, a log over a plant, a creaking heart into a pale
/// oak log.
fn put_into(level: &mut Overlay, p: IVec3, b: Block) {
    let slot = level.get(p);
    let mangrove = b == ob::MANGROVE_ROOTS || b == Block::MANGROVE_LOG;
    if slot == Block::AIR
        || (!b.is_leaves() && slot.is_leaves())
        || (mangrove && (slot == Block::WATER || slot == ob::MUD || slot.is_replaceable()))
        || (b.is_log() && slot.kind() == crate::world::block::RenderKind::Cross)
        || (crate::world::creaking::heart(b).is_some() && slot == ob::PALE_OAK_LOG)
    {
        level.set(p, b);
    }
}

/// R7c: one tree's writes over the Java chunk's decoration, kept apart
/// until the tree is accepted (a tree that fails, or would cut into an
/// adapted terrain's relief, leaves nothing).
struct Layer<'l, 'b, 'g> {
    parent: &'l mut Overlay<'b, 'g>,
    own: FxHashMap<IVec3, Block>,
    order: Vec<IVec3>,
}

impl<'l, 'b, 'g> Layer<'l, 'b, 'g> {
    fn new(parent: &'l mut Overlay<'b, 'g>) -> Self {
        Self { parent, own: FxHashMap::default(), order: Vec::new() }
    }

    /// The blocks this tree changes, with their new states.
    fn changes(&mut self) -> Vec<(IVec3, Block)> {
        let mut out = Vec::new();
        for &p in &self.order {
            let b = self.own[&p];
            if self.parent.get(p) != b {
                out.push((p, b));
            }
        }
        out
    }

    fn commit(self) {
        for p in self.order {
            self.parent.set(p, self.own[&p]);
        }
    }
}

impl Level for Layer<'_, '_, '_> {
    fn get(&mut self, p: IVec3) -> Block {
        match self.own.get(&p) {
            Some(&b) => b,
            None => self.parent.get(p),
        }
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if !(crate::world::chunk::WORLD_MIN_Y..crate::world::chunk::WORLD_MAX_Y).contains(&p.y) {
            return;
        }
        if self.own.insert(p, b).is_none() {
            self.order.push(p);
        }
    }

    fn ground_top(&mut self, x: i32, z: i32) -> i32 {
        self.parent.ground_top(x, z)
    }

    fn heightmap(&mut self, kind: &str, x: i32, z: i32) -> i32 {
        self.parent.heightmap(kind, x, z)
    }

    fn generation(&self) -> crate::world::terrain::Generation {
        self.parent.generation()
    }
}

#[cfg(test)]
mod tests {
    use super::super::CHUNK_SIZE_I;
    use super::*;
    use crate::world::terrain::{Dimension, Generation};

    /// Java's selectors keep their shares: a plains tree is a fancy oak one
    /// time in three, a jungle tree a bush half the time, a few taiga trees
    /// fall.
    #[test]
    fn selectors_follow_javas_chances() {
        let name = |v: &Value| match v {
            Value::String(s) => jf::bare(s).to_owned(),
            other => jf::bare(other["feature"].as_str().unwrap_or("")).to_owned(),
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

    /// Up to three chunk columns near `biome`'s nearest stretch that lie
    /// wholly in it.
    fn whole_columns(g: &Generator, biome: Biome) -> Vec<IVec2> {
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
        picked
    }

    /// Trunk feet and columns of `biome` in up to three chunk columns near
    /// its nearest stretch that lie wholly in it.
    fn logs_in(g: &Generator, biome: Biome) -> (usize, usize) {
        let picked = whole_columns(g, biome);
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

    /// v1.10 Track 8 (GEN-03): generation 12's cacti and lily pads test the
    /// decorated chunk's ground as Java's `would_survive` filters and
    /// `CactusBlock.canSurvive` / `LilyPadBlock.mayPlaceOn` do: every cactus
    /// its biome's decorations place stands, in the generated chunk, on
    /// cactus or sand with nothing solid or lava beside it, and every lily
    /// pad floats on water or lies on ice.
    #[test]
    fn generation_12_cacti_and_lily_pads_stand_on_their_ground() {
        use super::super::java_placed::{Group, Stage};
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V12);
        for (biome, plant) in [(Biome::Desert, Block::CACTUS), (Biome::Swamp, ob::LILY_PAD)] {
            // The plants the Java chunks round the biome's nearest stretch
            // place (decorations are cheap; chunks are generated only where
            // a plant is).
            let at = g.nearest_biome(IVec2::ZERO, biome, 20_000).expect("biome");
            let c = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(JAVA_CELL));
            let mut placed = Vec::new();
            'search: for r in 0i32..40 {
                for dz in -r..=r {
                    for dx in -r..=r {
                        if dx.abs() != r && dz.abs() != r {
                            continue;
                        }
                        let dec = g.decoration(c.x + dx, c.y + dz, Group::Surface);
                        placed.extend(dec.changes(Stage::Trees).filter(|ch| ch.now == plant).map(|ch| ch.p));
                        if placed.len() >= 24 {
                            break 'search;
                        }
                    }
                }
            }
            assert!(!placed.is_empty(), "{} grows its plant", biome.name());
            let mut chunks = FxHashMap::default();
            let mut get = |p: IVec3| {
                let cp = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
                let l = p - cp * CHUNK_SIZE_I;
                chunks.entry(cp).or_insert_with(|| g.generate(cp)).get(l.x as usize, l.y as usize, l.z as usize)
            };
            let mut seen = 0;
            for &p in &placed {
                if get(p) != plant {
                    continue;
                }
                seen += 1;
                let below = get(p - IVec3::Y);
                if plant == Block::CACTUS {
                    assert!(below == Block::CACTUS || jf::in_tag("sand", below), "cactus at {p} on {below:?}");
                    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                        let n = get(p + d);
                        assert!(!jf::solid(n) && !n.is_lava(), "cactus at {p} beside {n:?}");
                    }
                } else {
                    let ice = LILY_PAD_ICE.iter().any(|id| jf::is_block(id, below));
                    assert!(below.is_water() || ice, "lily pad at {p} on {below:?}");
                }
            }
            eprintln!("{}: {seen} of {} placed {plant:?} checked", biome.name(), placed.len());
            assert!(seen > 0, "{}: its plants reach the generated chunks", biome.name());
        }
    }
}
