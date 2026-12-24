//! v1.14 Track 2: how bamboo grows (Java 26.4.1 `BambooStalkBlock` and
//! `BambooSaplingBlock`).
//!
//! The top stalk grows on one random tick in three, in light 9 with air
//! above, while the plant is less than sixteen high. From the twelfth stalk
//! on a new one has a chance in four of `stage=1`, which never grows, and the
//! sixteenth always has it: that is how a plant ends at 12 to 16. A new stalk
//! carries small leaves over a bare one and large leaves over a leafy one,
//! whose leaves then move up. It is thick over a thick stalk, or once two
//! stalks are below; each thinner stalk under a thick one thickens in turn
//! (`updateShape`), so a plant is thick to the ground once it is four high.
//!
//! A shoot puts a thin stalk with small leaves on itself and becomes a bare
//! stalk.

use glam::IVec3;

use super::World;
use super::block::Block;
use super::growth_states::{bamboo, bamboo_state};
use super::overworld_blocks::BAMBOO_SAPLING;
use super::redstone_order::flags;

/// `BambooStalkBlock.MAX_HEIGHT`.
const MAX_HEIGHT: i32 = 16;
const SMALL: u8 = 1;
const LARGE: u8 = 2;

impl World {
    fn stalk(&self, p: IVec3) -> Option<(u8, u8, u8)> {
        self.get_block(p).and_then(bamboo)
    }

    /// Stalks above (`step` 1) or below (-1) `p`, at most `MAX_HEIGHT`
    /// (`getHeightAboveUpToMax`, `getHeightBelowUpToMax`).
    fn stalks(&self, p: IVec3, step: i32) -> i32 {
        (1..=MAX_HEIGHT).take_while(|&d| self.stalk(p + IVec3::Y * d * step).is_some()).count() as i32
    }

    /// `level.isEmptyBlock` within the build height.
    fn bamboo_room(&self, p: IVec3) -> bool {
        self.contains_y(p.y) && self.get_block(p) == Some(Block::AIR)
    }

    /// `randomTick` of a shoot or a growing stalk.
    pub(super) fn tick_bamboo(&mut self, p: IVec3, b: Block) {
        let above = p + IVec3::Y;
        if !self.one_in(3) || self.get_block(above) != Some(Block::AIR) || !self.lit_enough(above) {
            return;
        }
        if b == BAMBOO_SAPLING {
            self.grow_shoot(p);
            return;
        }
        let height = self.stalks(p, -1) + 1;
        if height < MAX_HEIGHT {
            self.grow_stalk(p, height);
        }
    }

    /// `BambooSaplingBlock.growBamboo`. The shoot becomes a stalk by its
    /// `updateShape` ([`World::bamboo_shape_update`]).
    fn grow_shoot(&mut self, p: IVec3) {
        self.edit_flags(p + IVec3::Y, bamboo_state(0, SMALL, 0), flags::UPDATE_ALL);
    }

    /// `BambooStalkBlock.growBamboo` on the top stalk at `p`, `height` high.
    pub(super) fn grow_stalk(&mut self, p: IVec3, height: i32) {
        let Some((age, ..)) = self.stalk(p) else { return };
        let (one, two) = (p - IVec3::Y, p - IVec3::Y * 2);
        let two_below = self.stalk(two);
        let leaves = match self.stalk(one) {
            Some((one_age, leaves, one_stage)) if leaves != 0 => {
                if let Some((two_age, _, two_stage)) = two_below {
                    self.edit_flags(one, bamboo_state(one_age, SMALL, one_stage), flags::UPDATE_ALL);
                    self.edit_flags(two, bamboo_state(two_age, 0, two_stage), flags::UPDATE_ALL);
                }
                LARGE
            }
            _ => SMALL,
        };
        let age = u8::from(age == 1 || two_below.is_some());
        let stage = u8::from(height >= 11 && self.loot_chance(0.25) || height == MAX_HEIGHT - 1);
        self.edit_flags(p + IVec3::Y, bamboo_state(age, leaves, stage), flags::UPDATE_ALL);
    }

    /// `updateShape` of a shoot or stalk at `p` for the block above it:
    /// what it becomes, if it changes.
    pub(super) fn bamboo_shape_update(&self, p: IVec3, b: Block) -> Option<Block> {
        let (above, ..) = self.stalk(p + IVec3::Y)?;
        if b == BAMBOO_SAPLING {
            return Some(bamboo_state(0, 0, 0));
        }
        let (age, leaves, stage) = bamboo(b)?;
        (above > age).then(|| bamboo_state(1, leaves, stage))
    }

    /// `isValidBonemealTarget` and `performBonemeal` of a shoot or stalk:
    /// whether the bone meal was used.
    pub(super) fn bamboo_bone_meal(&mut self, p: IVec3, b: Block) -> bool {
        if b == BAMBOO_SAPLING {
            let room = self.bamboo_room(p + IVec3::Y);
            if room {
                self.grow_shoot(p);
            }
            return room;
        }
        let (above, below) = (self.stalks(p, 1), self.stalks(p, -1));
        let grows = |w: &World, above: i32| {
            let top = p + IVec3::Y * above;
            above + below + 1 < MAX_HEIGHT
                && w.stalk(top).is_some_and(|(_, _, stage)| stage == 0)
                && w.bamboo_room(top + IVec3::Y)
        };
        if !grows(self, above) {
            return false;
        }
        for above in above..=above + (self.roll() % 2) as i32 {
            if !grows(self, above) {
                break;
            }
            self.grow_stalk(p + IVec3::Y * above, above + below + 1);
        }
        true
    }
}

#[cfg(test)]
mod tests;
