//! v1.14 Track 2: what bone meal grows from grass, moss and the plants that
//! spread or grow taller (Java 26.4.1 `GrassBlock`,
//! `BonemealableFeaturePlacerBlock`, `SeaPickleBlock`, `TallGrassBlock`,
//! `BushBlock`, `FireflyBushBlock`, `TallDryGrassBlock`, `RootedDirtBlock`
//! and `HangingMossBlock`), and under water ([`water`]). [`World::apply_bone_meal`] asks here first; each
//! other plant's own module answers for it.
//!
//! The flowers a biome gives are the ones its patches generate
//! ([`Generator::bone_meal_flower`](super::terrain::Generator::bone_meal_flower)),
//! by the same noise, so bone meal brings up what grows there.

mod water;

use glam::IVec3;
use serde_json::{Value, json};

use super::World;
use super::biome_plants as bp;
use super::block::Block;
use super::gen5_blocks::RED_SHRUB;
use super::java_feature::{self as jf, JavaRandom};
use super::java_growth::Growing;
use super::overworld_blocks as ob;
use super::plant_soils::stands_on;
use super::redstone_order::flags;
use super::structure::Rng;
use super::terrain::Dimension;

/// Tries of `GrassBlock.performBonemeal`, the walk of each a step longer
/// than those sixteen before it.
const GRASS_TRIES: i32 = 128;
const HORIZONTAL: [IVec3; 4] = [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X];

/// `moss_patch_bonemeal` and `pale_moss_patch_bonemeal`, which no generated
/// place uses, so the feature data doesn't hold them.
fn moss_patch(pale: bool) -> &'static Value {
    static PATCHES: std::sync::LazyLock<[Value; 2]> = std::sync::LazyLock::new(|| {
        [("moss_block", "moss_vegetation"), ("pale_moss_block", "pale_moss_vegetation")].map(|(ground, plants)| {
            json!({
                "type": "vegetation_patch",
                "depth": 1,
                "extra_bottom_block_chance": 0.0,
                "extra_edge_column_chance": 0.75,
                "ground_state": { "id": ground },
                "replaceable": "#moss_replaceable",
                "surface": "floor",
                "vegetation_chance": 0.6,
                "vegetation_feature": { "feature": plants, "placement": [] },
                "vertical_range": 5,
                "xz_radius": { "type": "uniform", "min_inclusive": 1, "max_inclusive": 2 },
            })
        })
    });
    &PATCHES[usize::from(pale)]
}

fn coral_block(b: Block) -> bool {
    crate::commands::tags::block_tagged("coral_blocks", b)
}

impl World {
    /// `isEmptyBlock` within the build height.
    fn room_at(&self, p: IVec3) -> bool {
        self.contains_y(p.y) && self.get_block(p) == Some(Block::AIR)
    }

    /// Bone meal on one of this module's blocks: whether it was used, or
    /// `None` for another block.
    pub(super) fn spreading_bone_meal(&mut self, p: IVec3, b: Block) -> Option<bool> {
        let above = p + IVec3::Y;
        Some(match b.canonical() {
            Block::GRASS | Block::SNOWY_GRASS => {
                let room = self.room_at(above);
                if room {
                    self.grass_bone_meal(above);
                }
                room
            }
            ob::MOSS_BLOCK | ob::PALE_MOSS_BLOCK => {
                let room = self.get_block(above) == Some(Block::AIR);
                if room {
                    let mut rng = Rng(self.roll());
                    let patch = moss_patch(b == ob::PALE_MOSS_BLOCK);
                    jf::place(patch, &mut Growing { world: self }, &mut rng, above);
                }
                room
            }
            Block::TALL_GRASS | Block::FERN => self.grow_tall(p, b),
            // Any horizontal side with air where the plant could stand.
            bp::BUSH => self.spread_beside(p, bp::BUSH),
            bp::FIREFLY_BUSH => self.spread_beside(p, bp::FIREFLY_BUSH),
            RED_SHRUB => self.spread_beside(p, RED_SHRUB),
            bp::TALL_DRY_GRASS => self.spread_beside(p, bp::SHORT_DRY_GRASS),
            ob::ROOTED_DIRT => {
                let below = p - IVec3::Y;
                self.room_at(below) && self.edit_flags(below, ob::HANGING_ROOTS, flags::UPDATE_ALL)
            }
            ob::PALE_HANGING_MOSS | ob::PALE_HANGING_MOSS_TIP => self.grow_hanging_moss(p),
            c if ob::pickle_count(c).is_some() => self.pickle_bone_meal(p, b),
            _ => return None,
        })
    }

    /// `TallGrassBlock`: short grass or a fern becomes the double plant.
    fn grow_tall(&mut self, p: IVec3, b: Block) -> bool {
        let tall = if b == Block::FERN { ob::LARGE_FERN } else { ob::DOUBLE_TALL_GRASS };
        let above = p + IVec3::Y;
        if !self.room_at(above) || !self.get_block(p - IVec3::Y).is_some_and(|below| stands_on(tall, below)) {
            return false;
        }
        // The upper half first, so the lower one finds it.
        self.edit_flags(above, Block(tall.0 + 1), flags::UPDATE_CLIENTS);
        self.edit_flags(p, tall, flags::UPDATE_CLIENTS)
    }

    /// `BonemealableBlock.findSpreadableNeighbourPos` and the plant there.
    fn spread_beside(&mut self, p: IVec3, plant: Block) -> bool {
        let free = |w: &World, q: IVec3| {
            w.get_block(q) == Some(Block::AIR) && w.get_block(q - IVec3::Y).is_some_and(|b| stands_on(plant, b))
        };
        let sides = HORIZONTAL.map(|d| free(self, p + d).then_some(p + d));
        // The first free one of a shuffled four is any free one.
        let free: Vec<IVec3> = sides.into_iter().flatten().collect();
        if free.is_empty() {
            return false;
        }
        let q = free[(self.roll() % free.len() as u64) as usize];
        self.edit_flags(q, plant, flags::UPDATE_ALL)
    }

    /// `HangingMossBlock.performBonemeal`: one more below the tip.
    fn grow_hanging_moss(&mut self, p: IVec3) -> bool {
        let hanging = |b: Option<Block>| matches!(b, Some(ob::PALE_HANGING_MOSS | ob::PALE_HANGING_MOSS_TIP));
        let mut tip = p;
        while hanging(self.get_block(tip - IVec3::Y)) {
            tip -= IVec3::Y;
        }
        let below = tip - IVec3::Y;
        if !self.room_at(below) {
            return false;
        }
        self.edit_flags(below, ob::PALE_HANGING_MOSS_TIP, flags::UPDATE_ALL);
        self.edit_flags(tip, ob::PALE_HANGING_MOSS, flags::UPDATE_ALL);
        true
    }

    /// `GrassBlock.performBonemeal`, from the cell above the block: each try
    /// walks over the grass and grows something where it ends.
    fn grass_bone_meal(&mut self, above: IVec3) {
        let mut rng = Rng(self.roll());
        'tries: for attempt in 0..GRASS_TRIES {
            let mut p = above;
            for _ in 0..attempt / 16 {
                let dx = rng.between(-1, 1);
                let dy = rng.between(-1, 1) * rng.next_int(3) / 2;
                p += IVec3::new(dx, dy, rng.between(-1, 1));
                // `stopBonemealSpread`.
                let grass = matches!(self.get_block(p - IVec3::Y), Some(Block::GRASS | Block::SNOWY_GRASS));
                if !grass || self.get_block(p).is_some_and(super::mount_states::collision_is_full) {
                    continue 'tries;
                }
            }
            self.grass_effect(p, &mut rng);
        }
    }

    /// `GrassBlock.placeBonemealEffect`.
    fn grass_effect(&mut self, p: IVec3, rng: &mut Rng) {
        match self.get_block(p) {
            Some(Block::TALL_GRASS) => {
                if rng.next_float() < 0.1 {
                    self.grow_tall(p, Block::TALL_GRASS);
                }
            }
            Some(Block::AIR) if self.contains_y(p.y) => {
                let plant = if rng.next_float() < 0.125 {
                    // The Nether's and the End's biomes have no such flowers.
                    if self.generator.dimension != Dimension::Overworld {
                        return;
                    }
                    super::terrain::Generator::bone_meal_flower(self.biome_at(p), p, rng)
                } else {
                    Some((Block::TALL_GRASS, None))
                };
                if let Some((plant, upper)) = plant {
                    self.place_plant(p, plant, upper);
                }
            }
            _ => {}
        }
    }

    /// `SimpleBlockFeature.place` with its own state chosen.
    fn place_plant(&mut self, p: IVec3, plant: Block, upper: Option<Block>) {
        if !jf::survives(plant, &mut Growing { world: self }, p) {
            return;
        }
        if let Some(upper) = upper {
            if !self.get_block(p + IVec3::Y).is_some_and(|b| b == Block::AIR || b.is_replaceable() && !b.is_fluid()) {
                return;
            }
            self.edit_flags(p + IVec3::Y, upper, flags::UPDATE_CLIENTS);
        }
        self.edit_flags(p, plant, flags::UPDATE_CLIENTS);
        // `flower_pale_garden` has `schedule_tick`: it opens at night.
        if plant == super::eyeblossom::CLOSED {
            self.schedule_redstone(p, 1, 0);
        }
    }

    /// `SeaPickleBlock.performBonemeal`: living pickles on a coral block
    /// scatter one to four each over the coral round them, one cell in six
    /// of a diamond five wide and two high, and become four themselves.
    fn pickle_bone_meal(&mut self, p: IVec3, b: Block) -> bool {
        if !b.is_waterlogged() || !self.get_block(p - IVec3::Y).is_some_and(coral_block) {
            return false;
        }
        for dx in -2..=2i32 {
            let reach = 2 - dx.abs();
            for dz in -reach..=reach {
                for dy in -1..=0 {
                    let q = p + IVec3::new(dx, dy, dz);
                    if q != p
                        && self.one_in(6)
                        && self.get_block(q) == Some(Block::WATER)
                        && self.get_block(q - IVec3::Y).is_some_and(coral_block)
                    {
                        let count = (self.roll() % 4 + 1) as u8;
                        self.edit_flags(q, ob::sea_pickles(count).with_water(true), flags::UPDATE_ALL);
                    }
                }
            }
        }
        self.edit_flags(p, ob::sea_pickles(4).with_water(true), flags::UPDATE_CLIENTS);
        true
    }
}

#[cfg(test)]
mod tests;
