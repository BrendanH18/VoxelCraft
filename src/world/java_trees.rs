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
use crate::world::noise::hash3;
use crate::world::structure::Rng;
use crate::world::trees::*;

const JAVA_CELL: i32 = 16;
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

/// What a selector placed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Oak,
    FancyOak,
    Birch,
    SuperBirch,
    Spruce,
    Pine,
    MegaSpruce,
    MegaPine,
    Jungle,
    JungleBush,
    MegaJungle,
    Acacia,
    DarkOak,
    HugeRed,
    HugeBrown,
    SwampOak,
    Cherry,
    Mangrove,
    PaleOak,
    PaleOakCreaking,
    Fallen(Wood),
    FallenSuperBirch,
}

/// Java's `random_selector`: each entry in order with its chance
/// (`nextFloat() < chance`), else the default (`None`: the bamboo
/// jungle's default is a grass patch, placed with the other plants).
fn select(f: Feature, rng: &mut Rng) -> Option<Kind> {
    use Kind::*;
    let entries: &[(Kind, f32)] = match f {
        Feature::Plains => &[(FancyOak, 0.333_333_34), (Fallen(Wood::Oak), 0.0125)],
        Feature::Forest => &[(Fallen(Wood::Birch), 0.0025), (Birch, 0.2), (FancyOak, 0.1), (Fallen(Wood::Oak), 0.0125)],
        Feature::Birch => &[(Fallen(Wood::Birch), 0.0125)],
        Feature::BirchTall => &[(FallenSuperBirch, 0.00625), (SuperBirch, 0.5), (Fallen(Wood::Birch), 0.0125)],
        Feature::FlowerForest => &[(Fallen(Wood::Birch), 0.0025), (Birch, 0.2), (FancyOak, 0.1)],
        Feature::Taiga => &[(Pine, 0.333_333_34), (Fallen(Wood::Spruce), 0.0125)],
        Feature::Grove => &[(Pine, 0.333_333_34)],
        Feature::Jungle => {
            &[(FancyOak, 0.1), (JungleBush, 0.5), (MegaJungle, 0.333_333_34), (Fallen(Wood::Jungle), 0.0125)]
        }
        Feature::SparseJungle => &[(FancyOak, 0.1), (JungleBush, 0.5), (Fallen(Wood::Jungle), 0.0125)],
        Feature::Bamboo => &[(FancyOak, 0.05), (JungleBush, 0.15), (MegaJungle, 0.7)],
        Feature::Savanna | Feature::WindsweptSavanna => &[(Acacia, 0.8), (Fallen(Wood::Oak), 0.0125)],
        Feature::Snowy => &[(Fallen(Wood::Spruce), 0.0125)],
        Feature::WindsweptHills | Feature::WindsweptForest => {
            &[(Fallen(Wood::Spruce), 0.008325), (Spruce, 0.666), (FancyOak, 0.1), (Fallen(Wood::Oak), 0.0125)]
        }
        Feature::Water => &[(FancyOak, 0.1)],
        Feature::Badlands => &[(Fallen(Wood::Oak), 0.0125)],
        Feature::OldGrowthPine => &[
            (MegaSpruce, 0.025_641_026),
            (MegaPine, 0.307_692_32),
            (Pine, 0.333_333_34),
            (Fallen(Wood::Spruce), 0.0125),
        ],
        Feature::OldGrowthSpruce => &[(MegaSpruce, 0.333_333_34), (Pine, 0.333_333_34), (Fallen(Wood::Spruce), 0.0125)],
        Feature::DarkForest => &[
            (HugeBrown, 0.025),
            (HugeRed, 0.05),
            (DarkOak, 0.666_666_7),
            (Fallen(Wood::Birch), 0.0025),
            (Birch, 0.2),
            (Fallen(Wood::Oak), 0.0125),
            (FancyOak, 0.1),
        ],
        Feature::PaleGarden => &[(PaleOakCreaking, 0.1), (PaleOak, 0.9)],
        Feature::Meadow => &[(FancyOak, 0.5)],
        Feature::Mangrove | Feature::Cherry | Feature::Swamp => &[],
        // `mushroom_island_vegetation` is a `random_boolean_selector`.
        Feature::MushroomIsland => return Some(if rng.below(2) == 1 { HugeRed } else { HugeBrown }),
        Feature::Dappled
        | Feature::CactusDesert
        | Feature::CactusDecorated
        | Feature::ForestRock
        | Feature::Waterlily => return None,
    };
    for &(kind, chance) in entries {
        if (rng.unit() as f32) < chance {
            return Some(kind);
        }
    }
    match f {
        Feature::Plains | Feature::Forest | Feature::FlowerForest | Feature::Savanna => Some(Oak),
        Feature::WindsweptSavanna | Feature::WindsweptHills | Feature::WindsweptForest => Some(Oak),
        Feature::Water | Feature::Badlands | Feature::DarkForest => Some(Oak),
        Feature::Birch | Feature::BirchTall => Some(Birch),
        Feature::Taiga | Feature::Grove | Feature::Snowy => Some(Spruce),
        Feature::OldGrowthPine | Feature::OldGrowthSpruce => Some(Spruce),
        Feature::Jungle | Feature::SparseJungle => Some(Jungle),
        Feature::PaleGarden => Some(PaleOak),
        Feature::Meadow => Some(SuperBirch),
        Feature::Mangrove => Some(Mangrove),
        Feature::Cherry => Some(Cherry),
        Feature::Swamp => Some(SwampOak),
        _ => None,
    }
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

/// The soil a kind grows on: a sapling's (`would_survive`, `_checked`)
/// or a tree's root rule; the grove's trees stand `on_snow`.
fn soil_ok(f: Feature, kind: Kind, soil: Block) -> bool {
    let dirt = ob::dirt_like(soil) || soil == ob::PODZOL || soil == ob::COARSE_DIRT;
    match kind {
        Kind::HugeRed | Kind::HugeBrown => dirt || soil == ob::MYCELIUM,
        Kind::Mangrove => dirt || soil == ob::MUD || soil == Block::WATER,
        _ if f == Feature::Grove => dirt || soil == Block::SNOW,
        _ => dirt,
    }
}

impl Generator {
    /// Generation 7's trees, huge mushrooms, fallen trees and cacti whose
    /// origin can reach the chunk at `base`.
    pub(super) fn place_trees_v7(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
        let reach = TREE_REACH + 8;
        let lo = IVec2::new(base.x - reach, base.z - reach);
        let hi = IVec2::new(base.x + CHUNK_SIZE_I + reach, base.z + CHUNK_SIZE_I + reach);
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
                        self.place_tree_v7(blocks, base, f, IVec2::new(x, z), &mut tree);
                    }
                }
            }
        }
    }

    fn place_tree_v7(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, f: Feature, at: IVec2, rng: &mut Rng) {
        let col = self.terrain_column(at.x, at.y);
        if !features_of(col.biome).contains(&f) || !self.terrain_vegetation(at.x, at.y) {
            return;
        }
        if col.height + TREE_TOP < base.y || col.height - 8 > base.y + CHUNK_SIZE_I {
            return;
        }
        if matches!(f, Feature::CactusDesert | Feature::CactusDecorated) {
            self.cactus_patch(blocks, base, at, rng);
            return;
        }
        if f == Feature::Waterlily {
            self.waterlily_patch(blocks, base, at, rng);
            return;
        }
        if f == Feature::ForestRock {
            self.forest_rock(blocks, base, IVec3::new(at.x, col.height + 1, at.y), rng);
            return;
        }
        // `surface_water_depth_filter`: the sea fills up to y 62, over
        // ground lower than that.
        if let Some(depth) = max_water_depth(f)
            && SEA_LEVEL - 1 - col.height > depth
        {
            return;
        }
        let h = rng.next_u64();
        let ground = IVec3::new(at.x, col.height, at.y);
        let surface = self.ground_block(col, at.x, at.y);
        let mut tree_blocks: Vec<(IVec3, Block)> = Vec::new();
        let collect = &mut |p, b| tree_blocks.push((p, b));
        if f == Feature::Dappled {
            if !ob::dirt_like(surface) {
                return;
            }
            let ground_at = |x: i32, z: i32| Some(self.terrain_column(x, z).height);
            super::super::poplar_trees::dappled_forest_tree(ground, h, &ground_at, collect);
            self.finish_tree_v7(blocks, base, col.biome, ground, None, &tree_blocks, h, false);
            return;
        }
        let Some(kind) = select(f, rng) else { return };
        if !soil_ok(f, kind, surface) {
            return;
        }
        let v = (h >> 32) as u32;
        match kind {
            Kind::Fallen(wood) => return self.fallen_tree(blocks, base, ground, wood, false, rng),
            Kind::FallenSuperBirch => return self.fallen_tree(blocks, base, ground, Wood::Birch, true, rng),
            Kind::Oak => oak(ground, v, collect),
            Kind::FancyOak => fancy_oak(ground, v, collect),
            Kind::Birch => birch(ground, v, collect),
            Kind::SuperBirch => tall_birch(ground, v, collect),
            Kind::Spruce => spruce(ground, v, collect),
            Kind::Pine => pine(ground, v, collect),
            Kind::MegaSpruce => mega_spruce_v2(ground, v, false, collect),
            Kind::MegaPine => mega_spruce_v2(ground, v, true, collect),
            Kind::Jungle => jungle(ground, v, collect),
            Kind::JungleBush => jungle_bush(ground, v, collect),
            Kind::MegaJungle => mega_jungle_v2(ground, v, collect),
            Kind::Acacia => acacia(ground, v, collect),
            Kind::DarkOak => dark_oak(ground, v, collect),
            Kind::HugeRed => huge_mushroom(ground, v, true, collect),
            Kind::HugeBrown => huge_mushroom(ground, v, false, collect),
            Kind::SwampOak => swamp_oak(ground, v, collect),
            Kind::Cherry => cherry(ground, v, collect),
            Kind::Mangrove => mangrove(ground, v, collect),
            Kind::PaleOak => super::super::pale_garden::pale_oak(ground, h, false, collect),
            Kind::PaleOakCreaking => super::super::pale_garden::pale_oak(ground, h, true, collect),
        }
        // The forests' and wooded badlands' `_leaf_litter` trees.
        let litter = matches!(f, Feature::Forest | Feature::DarkForest | Feature::Badlands)
            && matches!(kind, Kind::Oak | Kind::FancyOak | Kind::Birch | Kind::DarkOak);
        self.finish_tree_v7(blocks, base, col.biome, ground, Some(kind), &tree_blocks, h, litter);
    }

    /// Writes a grown tree and its decorators: vines and cocoa (jungle
    /// trees, swamp oaks, mangroves), the giant spruces' podzol, bee nests,
    /// and the azalea roots generation 2 sends into lush caves.
    #[allow(clippy::too_many_arguments)]
    fn finish_tree_v7(
        &self,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        biome: Biome,
        ground: IVec3,
        kind: Option<Kind>,
        tree_blocks: &[(IVec3, Block)],
        h: u64,
        litter: bool,
    ) {
        if tree_blocks.is_empty() || !self.tree_terrain_clear(ground, tree_blocks) {
            return;
        }
        let variant = (h >> 32) as u32;
        let put = &mut |p, b| Self::put(blocks, base, p, b);
        for &(p, b) in tree_blocks {
            put(p, b);
        }
        if let Some((p, b)) = crate::world::bees::decorate_tree(biome, tree_blocks, h) {
            put(p, b);
        }
        match kind {
            Some(Kind::SwampOak | Kind::Mangrove | Kind::MegaJungle) => hang_vines(tree_blocks, variant, put),
            Some(Kind::Jungle) => {
                hang_vines(tree_blocks, variant, put);
                let trunk =
                    tree_blocks.iter().filter(|&&(p, b)| b == Block::JUNGLE_LOG && p.x == ground.x && p.z == ground.z);
                cocoa_pods(ground, trunk.count() as i32, variant, put);
            }
            _ => {}
        }
        if matches!(kind, Some(Kind::MegaSpruce | Kind::MegaPine)) {
            for (g, b) in podzol_disc(ground, variant) {
                let l = g - base;
                if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                    let i = index(l.x as usize, l.y as usize, l.z as usize);
                    if matches!(blocks[i], Block::GRASS | Block::SNOWY_GRASS | Block::DIRT) || blocks[i] == ob::PODZOL {
                        blocks[i] = b;
                    }
                }
            }
        }
        if litter {
            self.leaf_litter_round(blocks, base, ground, h);
        }
        let col = self.terrain_column(ground.x, ground.z);
        if self.lush_below(&col) && (h >> 24) % 100 < 50 {
            for dy in 0..12 {
                let g = ground - IVec3::Y * dy;
                let l = g - base;
                if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                    let i = index(l.x as usize, l.y as usize, l.z as usize);
                    if super::is_rock(blocks[i]) || blocks[i] == Block::GRASS {
                        blocks[i] = ob::ROOTED_DIRT;
                    } else if blocks[i] == Block::AIR {
                        blocks[i] = ob::HANGING_ROOTS;
                        break;
                    }
                }
            }
        }
    }

    /// The `_leaf_litter` trees' two `place_on_ground` decorators: 96 tries
    /// within 4 across and 2 up or down of the trunk's foot (litter of one
    /// to three leaves) and 150 within 2 (one to four), each on a solid
    /// top block under air at the surface.
    fn leaf_litter_round(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, ground: IVec3, h: u64) {
        let foot = ground + IVec3::Y;
        let mut rng = Rng(h ^ 0x1EAF_7007);
        for (tries, radius, most) in [(96, 4, 3u8), (150, 2, 4u8)] {
            for _ in 0..tries {
                let between = |rng: &mut Rng, lo: i32, hi: i32| lo + rng.below((hi - lo + 1) as u32) as i32;
                let pos = IVec3::new(
                    between(&mut rng, foot.x - radius, foot.x + radius),
                    between(&mut rng, foot.y - 2, foot.y + 2),
                    between(&mut rng, foot.z - radius, foot.z + radius),
                );
                let segments = 1 + rng.below(u32::from(most)) as u8;
                // A solid top block (the terrain's) with air over it.
                let col = self.terrain_column(pos.x, pos.z);
                if pos.y != col.height || col.height < SEA_LEVEL - 1 {
                    continue;
                }
                let soil = self.ground_block(col, pos.x, pos.z);
                if !soil.is_opaque() {
                    continue;
                }
                Self::put(
                    blocks,
                    base,
                    pos + IVec3::Y,
                    crate::world::biome_plants::with_segments(crate::world::biome_plants::LEAF_LITTER, segments),
                );
            }
        }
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
    /// time in three, a jungle tree a bush half the time.
    #[test]
    fn selectors_follow_javas_chances() {
        let mut rng = Rng(7);
        let n = 30_000;
        let fancy = (0..n).filter(|_| select(Feature::Plains, &mut rng) == Some(Kind::FancyOak)).count();
        assert!((fancy as f32 / n as f32 - 0.3333).abs() < 0.02, "plains fancy oaks {fancy}");
        let bush = (0..n).filter(|_| select(Feature::Jungle, &mut rng) == Some(Kind::JungleBush)).count();
        // Fancy oak (0.1) is tried first: 0.9 × 0.5.
        assert!((bush as f32 / n as f32 - 0.45).abs() < 0.02, "jungle bushes {bush}");
        let fallen = (0..n).filter(|_| matches!(select(Feature::Taiga, &mut rng), Some(Kind::Fallen(_)))).count();
        assert!(fallen > 0 && fallen < n / 50, "a few fallen spruces {fallen}");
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
