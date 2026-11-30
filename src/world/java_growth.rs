//! Saplings, azaleas and mushrooms grown by Java 26.3's own configured
//! features (v1.0 second gap round R7c, GEN-03).
//!
//! `TreeGrower` (`world.level.block.grower`) names the configured features
//! each sapling grows: a weighted list of trees, one of giant trees for a
//! 2 × 2 of saplings and one of trees chosen when a flower is within the
//! 5 × 3 × 5 box round the sapling (the `_bees_005` trees). `growTree`
//! tries the giant tree first (only where four saplings stand in a square,
//! `findTwoByTwoSaplingPos`), removing the saplings for its run and putting
//! them back if it fails; otherwise it removes the one sapling and places
//! a tree from the other lists. `MushroomBlock.growMushroom` and
//! `AzaleaBlock.performBonemeal` do the same with the huge mushrooms and
//! `TreeGrower.AZALEA`.
//!
//! The features run through R7b's interpreter ([`super::java_feature`])
//! on the world itself, so growth is the same in every generation: the
//! trees are generation 7's, read from `tests/fixtures/java/26.3/features.json`.
//! Poplars (`TreeGrower.POPLAR`) grow the generation 5 port of Java's
//! poplar placers ([`super::poplar_trees`]), which the interpreter doesn't
//! run. Draws come from the world's stream (FE-01).

use glam::IVec3;

use super::World;
use super::block::{Block, Wood};
use super::java_feature::{self as jf, JavaRandom, Level};
use super::overworld_blocks as ob;
use super::structure::Rng;

/// A weighted list of configured features (`WeightedList<ResourceKey<Feature>>`).
type Choices = &'static [(&'static str, i32)];

/// One of Java's `TreeGrower`s.
pub struct Grower {
    pub name: &'static str,
    pub trees: Choices,
    pub mega: Choices,
    pub flowers: Choices,
    /// `shortestTreeType`, whose trunk's base height bounds bone meal.
    pub shortest: Option<&'static str>,
}

const fn grower(name: &'static str, trees: Choices, mega: Choices, flowers: Choices, shortest: Option<&'static str>) -> Grower {
    Grower { name, trees, mega, flowers, shortest }
}

pub const OAK: Grower = grower(
    "oak",
    &[("oak", 9), ("fancy_oak", 1)],
    &[],
    &[("oak_bees_005", 9), ("fancy_oak_bees_005", 1)],
    Some("oak"),
);
pub const SPRUCE: Grower =
    grower("spruce", &[("spruce", 1)], &[("mega_spruce", 1), ("mega_pine", 1)], &[], Some("spruce"));
pub const MANGROVE: Grower = grower("mangrove", &[("mangrove", 15), ("tall_mangrove", 85)], &[], &[], Some("mangrove"));
pub const AZALEA: Grower = grower("azalea", &[("azalea_tree", 1)], &[], &[], Some("azalea_tree"));
pub const BIRCH: Grower = grower("birch", &[("birch", 1)], &[], &[("birch_bees_005", 1)], Some("birch"));
pub const JUNGLE: Grower =
    grower("jungle", &[("jungle_tree_no_vine", 1)], &[("mega_jungle_tree", 1)], &[], Some("jungle_tree_no_vine"));
pub const ACACIA: Grower = grower("acacia", &[("acacia", 1)], &[], &[], Some("acacia"));
pub const CHERRY: Grower = grower("cherry", &[("cherry", 1)], &[], &[("cherry_bees_005", 1)], Some("cherry"));
pub const DARK_OAK: Grower = grower("dark_oak", &[], &[("dark_oak", 1)], &[], None);
pub const PALE_OAK: Grower = grower("pale_oak", &[], &[("pale_oak_bonemeal", 1)], &[], None);
pub const POPLAR: Grower = grower(
    "poplar",
    &[("red_poplar", 1), ("orange_poplar", 1), ("yellow_poplar", 1)],
    &[],
    &[],
    Some("red_poplar"),
);

/// The grower of a sapling (either stage) or azalea.
pub fn grower_of(b: Block) -> Option<&'static Grower> {
    let b = b.canonical().base();
    if b == ob::AZALEA || b == ob::FLOWERING_AZALEA {
        return Some(&AZALEA);
    }
    if !b.is_sapling() {
        return None;
    }
    Some(match b.wood()? {
        Wood::Oak => &OAK,
        Wood::Spruce => &SPRUCE,
        Wood::Birch => &BIRCH,
        Wood::Jungle => &JUNGLE,
        Wood::Acacia => &ACACIA,
        Wood::DarkOak => &DARK_OAK,
        Wood::Mangrove => &MANGROVE,
        Wood::Cherry => &CHERRY,
        Wood::PaleOak => &PALE_OAK,
        Wood::Poplar => &POPLAR,
    })
}

/// `WeightedList.getRandom`: nothing from an empty list, else one entry
/// by weight.
fn pick(list: Choices, rng: &mut Rng) -> Option<&'static str> {
    let total: i32 = list.iter().map(|e| e.1).sum();
    if total <= 0 {
        return None;
    }
    let mut roll = rng.next_int(total);
    for &(name, weight) in list {
        if roll < weight {
            return Some(name);
        }
        roll -= weight;
    }
    None
}

/// The world as a feature's level: Java's `ServerLevel` for a feature
/// placed by a block (`setBlock` with neighbour updates). An unloaded
/// cell reads as bedrock, so nothing grows into it; outside the build
/// height reads as air and takes no writes.
pub(super) struct Growing<'a> {
    pub world: &'a mut World,
}

impl Growing<'_> {
    fn inside(&self, y: i32) -> bool {
        let d = self.world.generator.dimension;
        (d.min_y()..d.max_y()).contains(&y)
    }
}

impl Level for Growing<'_> {
    fn get(&mut self, p: IVec3) -> Block {
        if !self.inside(p.y) {
            return Block::AIR;
        }
        self.world.get_block(p).unwrap_or(Block::BEDROCK)
    }

    fn set(&mut self, p: IVec3, b: Block) {
        if self.inside(p.y) && self.world.get_block(p).is_some() {
            self.world.edit(p, b, false);
        }
    }

    /// `MOTION_BLOCKING_NO_LEAVES`: one over the highest block that blocks
    /// motion or holds a fluid and isn't leaves.
    fn ground_top(&mut self, x: i32, z: i32) -> i32 {
        let d = self.world.generator.dimension;
        let mut y = d.max_y() - 1;
        while y >= d.min_y() {
            let p = IVec3::new(x, y, z);
            match self.world.get_block(p) {
                None => return y + 1,
                Some(b) if !b.is_leaves() && (super::precipitation::motion_blocking(b) || b.is_water()) => {
                    return y + 1;
                }
                _ => {}
            }
            y -= 1;
        }
        d.min_y()
    }
}

/// The trunk placer's `base_height` of configured tree `name`
/// (`TrunkPlacer.getBaseHeight`).
fn base_height(name: &str) -> i32 {
    jf::configured_named(name).and_then(|c| c["trunk_placer"]["base_height"].as_i64()).unwrap_or(0) as i32
}

impl World {
    /// Places configured feature `name` at `origin` as a block's growth
    /// does, populating the bee nests a tree's `BeehiveDecorator` adds
    /// (`BeehiveDecorator.place` puts two or three bees in each).
    fn grow_feature(&mut self, name: &str, origin: IVec3, rng: &mut Rng) -> bool {
        let Some(cfg) = jf::configured_named(name) else { return false };
        if cfg["type"].as_str().is_some_and(|t| t.trim_start_matches("minecraft:") == "tree") {
            let grown = {
                let mut level = Growing { world: self };
                jf::tree::place(cfg, &mut level, rng, origin, &mut |c, l, r, q| jf::place(c, l, r, q))
            };
            let Some(grown) = grown else { return false };
            for p in grown.decorations {
                if self.get_block(p).and_then(super::bees::hive).is_some() {
                    self.populate_bee_nest(p);
                }
            }
            return true;
        }
        let mut level = Growing { world: self };
        jf::place(cfg, &mut level, rng, origin)
    }

    /// `TreeGrower.growTree` for the sapling (or azalea) at `p`. Returns
    /// whether a tree grew.
    pub(super) fn grow_java_tree(&mut self, p: IVec3) -> bool {
        let Some(state) = self.get_block(p) else { return false };
        let Some(grower) = grower_of(state) else { return false };
        let mut rng = Rng(self.roll());
        if grower.name == "poplar" {
            return self.grow_poplar(p, &mut rng);
        }
        if let Some(mega) = pick(grower.mega, &mut rng)
            && let Some(corner) = self.two_by_two_of(p, state)
        {
            let square: Vec<(IVec3, Block)> = [IVec3::ZERO, IVec3::X, IVec3::Z, IVec3::new(1, 0, 1)]
                .into_iter()
                .filter_map(|d| self.get_block(corner + d).map(|b| (corner + d, b)))
                .collect();
            // `removeSaplings`: each cell keeps only its fluid.
            for &(q, _) in &square {
                self.edit(q, Block::AIR, false);
            }
            if self.grow_feature(mega, corner, &mut rng) {
                return true;
            }
            for (q, b) in square {
                self.edit_exact(q, b, false);
            }
            return false;
        }
        let flowers = self.sapling_has_flowers(p);
        let list = if flowers && !grower.flowers.is_empty() { grower.flowers } else { grower.trees };
        let Some(name) = pick(list, &mut rng) else { return false };
        self.edit(p, Block::AIR, false);
        if self.grow_feature(name, p, &mut rng) {
            return true;
        }
        self.edit_exact(p, state, false);
        false
    }

    /// `TreeGrower.hasFlowers`: a flower within ±2 across and ±1 up.
    fn sapling_has_flowers(&self, p: IVec3) -> bool {
        (-1..=1).any(|dy| {
            (-2..=2).any(|dx| {
                (-2..=2).any(|dz| self.get_block(p + IVec3::new(dx, dy, dz)).is_some_and(super::bees::sapling_flower))
            })
        })
    }

    /// `TreeGrower.findTwoByTwoSaplingPos`: the north-west corner of the
    /// first 2 × 2 of `state`'s block containing `p`, trying x and then z
    /// offsets from 0 down to -1.
    pub(super) fn two_by_two_of(&self, p: IVec3, state: Block) -> Option<IVec3> {
        let block = state.canonical().base();
        [0, -1].into_iter().flat_map(|x| [0, -1].map(move |z| p + IVec3::new(x, 0, z))).find(|&q| {
            [IVec3::ZERO, IVec3::X, IVec3::Z, IVec3::new(1, 0, 1)]
                .into_iter()
                .all(|d| self.get_block(q + d).is_some_and(|b| b.canonical().base() == block))
        })
    }

    /// `SaplingBlock.isValidBonemealTarget`: `TreeGrower.canGrow` (a dark
    /// or pale oak sapling only in a 2 × 2) and room in the build height
    /// for the shortest tree's base height.
    pub(super) fn sapling_bone_meal_target(&self, p: IVec3, state: Block) -> bool {
        let Some(grower) = grower_of(state) else { return false };
        if grower.trees.is_empty() && !grower.mega.is_empty() && self.two_by_two_of(p, state).is_none() {
            return false;
        }
        let height = grower.shortest.map_or(0, base_height);
        p.y + height < self.generator.dimension.max_y()
    }

    /// `AzaleaBlock`: bone meal needs room for the azalea tree's base
    /// height and two more, and no fluid above; 45% of uses grow
    /// `TreeGrower.AZALEA`'s tree. Returns whether the bone meal was used.
    pub(super) fn azalea_bone_meal(&mut self, p: IVec3) -> bool {
        let room = p.y + base_height("azalea_tree") + 2 < self.generator.dimension.max_y();
        let above = self.get_block(p + IVec3::Y);
        if !room || above.is_none_or(|b| b.is_water() || b.is_waterlogged() || b == Block::LAVA) {
            return false;
        }
        if self.roll() % 100 < 45 {
            self.grow_java_tree(p);
        }
        true
    }

    /// `MushroomBlock`: bone meal needs room for the huge mushroom's stem
    /// and cap (`4 + foliageRadius`); 40% of uses run `growMushroom`, which
    /// takes the mushroom away for the feature and puts it back if the
    /// feature fails. Returns whether the bone meal was used.
    pub(super) fn mushroom_bone_meal(&mut self, p: IVec3, mushroom: Block) -> bool {
        let name = if mushroom == Block::RED_MUSHROOM { "huge_red_mushroom" } else { "huge_brown_mushroom" };
        let Some(cfg) = jf::configured_named(name) else { return false };
        let radius = cfg["foliage_radius"].as_i64().unwrap_or(2) as i32;
        if p.y + 4 + radius >= self.generator.dimension.max_y() {
            return false;
        }
        let mut rng = Rng(self.roll());
        if rng.next_float() < 0.4 {
            self.edit(p, Block::AIR, false);
            if !self.grow_feature(name, p, &mut rng) {
                self.edit(p, mushroom, false);
            }
        }
        true
    }

    /// `TreeGrower.POPLAR`: red, orange or yellow poplar, each as likely,
    /// from the generation 5 port of Java's poplar placers.
    fn grow_poplar(&mut self, p: IVec3, rng: &mut Rng) -> bool {
        let colour = rng.next_int(3) as u16;
        let seed = rng.next_u64();
        let mut blocks = Vec::new();
        super::poplar_trees::poplar(colour, p - IVec3::Y, seed, None, &mut |q, b| blocks.push((q, b)));
        let room = blocks.iter().filter(|(_, b)| b.is_log()).all(|&(q, _)| {
            q == p || self.get_block(q).is_some_and(|b| b == Block::AIR || b.is_replaceable() || b.is_leaves())
        });
        if !room {
            return false;
        }
        for (q, b) in blocks {
            let free = self.get_block(q).is_some_and(|cur| cur == Block::AIR || (b.is_log() && !cur.is_log()));
            if q == p || free {
                self.edit(q, b, false);
            }
        }
        let soil = p - IVec3::Y;
        if self.get_block(soil) == Some(Block::GRASS) || self.get_block(soil).is_some_and(Block::is_farmland) {
            self.edit(soil, Block::DIRT, false);
        }
        true
    }
}
