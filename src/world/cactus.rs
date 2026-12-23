//! v1.14 Track 2: how a cactus stands, breaks and grows (Java 26.4.1
//! `CactusBlock` and `CactusFlowerBlock`).
//!
//! A cactus stands on a cactus or `#supports_cactus` (sand), with no solid
//! block ([`super::solid`]) or lava on its four sides and no liquid above. A
//! change beside it schedules a tick, and that tick breaks one that no longer
//! stands, so a tall cactus comes apart a block a tick, from the bottom up.
//!
//! With air above, each random tick adds one to a cactus's age, up to 15. At
//! 8 it may flower: one chance in ten, or one in four for a plant three or
//! more high. At 15 a plant less than three high puts a new cactus on top
//! and starts again from 0. Nothing grows through a flower. Ages are states
//! of [`super::growth_states`]; every cactus in a world from before v1.14 is
//! at 0, where Java's generated ones are too.
//!
//! It is drawn from `block/cactus` ([`crate::mesh`]): four sides a pixel in,
//! each as wide as the block, so that the spines painted on their edges stand
//! out of it, between a top and a bottom whose rim is see-through. Its
//! outline is a pixel in on the sides and as high as the block, its
//! collision box a pixel lower still. It hides no neighbour's face and lets
//! light through.

use glam::IVec3;

use super::World;
use super::block::Block;
use super::growth_states::{CACTUS_MAX_AGE, cactus, cactus_age};
use super::redstone_order::flags;
use super::sugar_cane::AGE_FLAGS;

/// The texture layer of its underside (`cactus_bottom`); its side and top
/// are [`super::block::tex::CACTUS_SIDE`] and the one after.
pub const BOTTOM_TEX: u16 = 5695;
/// One past it (layers 5695 to 5699 are reserved for this and what else
/// v1.14's leftovers need).
pub const TEX_END: u16 = BOTTOM_TEX + 1;

/// `CactusBlock.ATTEMPT_GROW_CACTUS_FLOWER_AGE`.
const FLOWER_AGE: u8 = 8;
/// `CactusBlock.MAX_CACTUS_GROWING_HEIGHT`.
const MAX_HEIGHT: i32 = 3;

/// `belowState.is(this) || belowState.is(#supports_cactus)`. What a pack
/// changes of the tag is asked first ([`Block::can_stay_on`]).
pub fn stands_on(below: Block) -> bool {
    cactus_age(below).is_some()
        || below == Block::SAND
        || below == Block::RED_SAND
        || matches!(super::archaeology::decode(below), Some((false, _)))
}

/// `CactusFlowerBlock.mayPlaceOn`: a cactus or farmland, or a block whose top
/// holds something at its centre.
pub fn flower_stands_on(below: Block) -> bool {
    cactus_age(below).is_some()
        || super::farmland::is_farmland(below)
        || super::mount_states::supports_center(below, IVec3::Y)
}

/// `CactusBlock.canSurvive` at `p` in the blocks `get` reads. A cell that
/// isn't loaded is no reason to break.
pub fn survives(get: impl Fn(IVec3) -> Option<Block>, p: IVec3) -> bool {
    [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X]
        .into_iter()
        .all(|d| get(p + d).is_none_or(|b| !super::solid::is_solid(b) && !b.is_lava()))
        && get(p - IVec3::Y).is_none_or(|below| Block::CACTUS.can_stay_on(below))
        && get(p + IVec3::Y).is_none_or(|above| !above.is_fluid())
}

impl World {
    pub fn cactus_survives(&self, p: IVec3) -> bool {
        survives(|q| self.get_block(q), p)
    }

    /// `CactusBlock.randomTick`.
    pub(super) fn tick_cactus(&mut self, p: IVec3, b: Block) {
        let (Some(age), above) = (cactus_age(b), p + IVec3::Y) else { return };
        if self.get_block(above) != Some(Block::AIR) {
            return;
        }
        let mut height = 1;
        while self.get_block(p - IVec3::Y * height).and_then(cactus_age).is_some() {
            height += 1;
            if height == MAX_HEIGHT && age == CACTUS_MAX_AGE {
                return;
            }
        }
        if age == FLOWER_AGE && self.cactus_survives(above) {
            let chance = if height >= MAX_HEIGHT { 0.25 } else { 0.1 };
            if self.loot_chance(chance) {
                self.edit_flags(above, super::biome_plants::CACTUS_FLOWER, flags::UPDATE_ALL);
            }
        } else if age == CACTUS_MAX_AGE && height < MAX_HEIGHT {
            self.edit_flags(above, Block::CACTUS, flags::UPDATE_ALL);
            self.edit_flags(p, cactus(0), AGE_FLAGS);
            self.neighbor_changed_at(above);
        }
        if age < CACTUS_MAX_AGE {
            self.edit_flags(p, cactus(age + 1), AGE_FLAGS);
        }
    }

    /// `CactusBlock.tick`: `destroyBlock` with drops if it can't stand.
    pub(super) fn cactus_scheduled_tick(&mut self, p: IVec3, b: Block) {
        if !self.cactus_survives(p) && self.destroy_block(p, true) {
            self.queue_break_sound(p, b);
        }
    }
}

#[cfg(test)]
mod tests;
