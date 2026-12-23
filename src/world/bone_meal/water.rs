//! v1.14 Track 2: bone meal under water (Java 26.4.1
//! `BoneMealItem.growWaterPlant` and `SeagrassBlock`): on a sturdy side of a
//! block with a full block of water on it, where bone meal grows nothing of
//! the block itself, seagrass comes up on the bed around, and in a warm ocean
//! corals and coral fans too.

use glam::IVec3;

use crate::commands::tags::{block_tagged, tagged};
use crate::world::World;
use crate::world::block::{Block, Facing};
use crate::world::java_feature::JavaRandom;
use crate::world::mount_states::{collision_is_full, face_sturdy};
use crate::world::overworld_blocks as ob;
use crate::world::redstone_order::flags;
use crate::world::structure::Rng;
use crate::world::utilities::{wall_fan, wall_fan_of, wall_of, wall_ok};

/// Tries of `growWaterPlant`, the walk of each a step longer than those
/// sixteen before it.
const TRIES: i32 = 128;
/// The colours of coral.
const COLOURS: i32 = 5;

/// `is(Blocks.WATER)`: any water but a bubble column's.
fn water(b: Option<Block>) -> bool {
    b.is_some_and(|b| b.is_water() && !crate::world::bubble::is_column(b))
}

/// A live coral wall fan in water (`#wall_corals`), of any colour.
fn random_wall_fan(rng: &mut Rng, facing: Facing) -> Block {
    wall_fan(rng.next_int(COLOURS) as u16, false, facing, true)
}

/// One of `#underwater_bonemeals`: seagrass, the corals, their fans and
/// their wall fans.
fn random_plant(rng: &mut Rng) -> Block {
    match rng.next_int(1 + 3 * COLOURS) as u16 {
        0 => ob::SEAGRASS,
        n @ 1..=5 => ob::coral(1, n - 1, false),
        n @ 6..=10 => ob::coral(2, n - 6, false),
        n => wall_fan(n - 11, false, Facing::North, true),
    }
}

impl World {
    /// `BoneMealItem.useOn` on the side `face` of the block at `p`: grows the
    /// block, or else what lives in the water on that side. The cell it
    /// worked on, if it was used.
    pub fn use_bone_meal_on(&mut self, p: IVec3, face: IVec3) -> Option<IVec3> {
        if self.use_bone_meal(p) {
            return Some(p);
        }
        let beyond = p + face;
        let grown = self.get_block(p).is_some_and(|b| face_sturdy(b, face)) && self.water_bone_meal(beyond, Some(face));
        grown.then_some(beyond)
    }

    /// `GrowPlantDispenseBehavior` on the cell in front of a dispenser.
    pub(in crate::world) fn dispense_bone_meal(&mut self, front: IVec3) -> bool {
        self.use_bone_meal(front) || self.water_bone_meal(front, None)
    }

    /// `growWaterPlant` and its level event. `face` is the side that was
    /// clicked, `None` for a dispenser.
    fn water_bone_meal(&mut self, p: IVec3, face: Option<IVec3>) -> bool {
        // `getFluidState(pos).isFull()`.
        if !matches!(self.get_block(p), Some(Block::WATER | Block::FALLING_WATER)) {
            return false;
        }
        let mut rng = Rng(self.roll());
        for attempt in 0..TRIES {
            self.water_plant_try(p, face.filter(|_| attempt == 0), attempt / 16, &mut rng);
        }
        self.bone_meal_effect(p);
        true
    }

    /// One try: `steps` steps from `p`, and a plant where they end. `face` is
    /// given for the first, which hangs a coral fan on the clicked wall.
    fn water_plant_try(&mut self, mut p: IVec3, face: Option<IVec3>, steps: i32, rng: &mut Rng) {
        for _ in 0..steps {
            let dx = rng.between(-1, 1);
            let dy = rng.between(-1, 1) * rng.next_int(3) / 2;
            p += IVec3::new(dx, dy, rng.between(-1, 1));
            if self.get_block(p).is_none_or(collision_is_full) {
                return;
            }
        }
        let mut plant = ob::SEAGRASS;
        if tagged("worldgen/biome", "produces_corals_from_bonemeal", self.biome_name_at(p)) {
            if let Some(facing) = face.filter(|f| f.y == 0).and_then(Facing::from_offset) {
                plant = random_wall_fan(rng, facing);
            } else if rng.next_int(4) == 0 {
                plant = random_plant(rng);
            }
        }
        for _ in 0..4 {
            let Some((colour, ..)) = wall_fan_of(plant) else { break };
            if self.lives_on_the_bed(plant, p) {
                break;
            }
            plant = wall_fan(colour, false, Facing::ALL[rng.next_int(4) as usize], true);
        }
        if !self.lives_on_the_bed(plant, p) {
            return;
        }
        match self.get_block(p) {
            Some(Block::WATER | Block::FALLING_WATER) => _ = self.edit_flags(p, plant, flags::UPDATE_ALL),
            Some(ob::SEAGRASS) if water(self.get_block(p + IVec3::Y)) && rng.next_int(10) == 0 => {
                self.seagrass_bone_meal(p);
            }
            _ => {}
        }
    }

    /// `canSurvive` of seagrass, a coral, a coral fan or its wall fan.
    fn lives_on_the_bed(&self, plant: Block, p: IVec3) -> bool {
        if let Some(wall) = wall_of(plant) {
            return self.get_block(p + wall.offset()).is_some_and(|w| wall_ok(plant, w));
        }
        self.get_block(p - IVec3::Y).is_some_and(|below| {
            face_sturdy(below, IVec3::Y) && (plant != ob::SEAGRASS || !block_tagged("cannot_support_seagrass", below))
        })
    }

    /// `SeagrassBlock.performBonemeal`: tall seagrass, with water above.
    pub(in crate::world) fn seagrass_bone_meal(&mut self, p: IVec3) -> bool {
        let above = p + IVec3::Y;
        if !water(self.get_block(above)) {
            return false;
        }
        self.edit_flags(p, ob::TALL_SEAGRASS, flags::UPDATE_CLIENTS);
        self.edit_flags(above, ob::TALL_SEAGRASS_TOP, flags::UPDATE_CLIENTS)
    }
}
