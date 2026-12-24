//! v1.14 Track 3: how a villager leaves its bed. Java 26.4.1's
//! `LivingEntity.stopSleeping` stands a sleeper up beside the bed, as it does
//! a player. A villager here used to stand up on the mattress, nine
//! sixteenths up: under a ceiling two blocks high its head was in the
//! ceiling, which held it there and now smothers it.

use glam::{DVec3, IVec3};

use super::Mob;
use crate::entity::villager::{lies_at, toward_foot};
use crate::physics::BlockSource;
use crate::world::{block::Facing, dismount};

impl Mob {
    /// Once a tick, before it moves: a villager that lies on its bed and
    /// doesn't sleep gets up, whatever woke it (the morning, a bell, a raid,
    /// a hit, or a save from the night opened by day).
    pub(super) fn get_up<W: BlockSource + ?Sized>(&mut self, world: &W) {
        let Some(bed) = self.villager.as_ref().filter(|v| !v.sleeping).and_then(|v| v.home) else { return };
        if self.pos != lies_at(bed) || self.riding.is_some() {
            return;
        }
        // A bed that is gone leaves it where it is.
        let Some(facing) = toward_foot(world, bed).and_then(|foot| Facing::from_offset(-foot)) else { return };
        let yaw = dismount::java_yaw_degrees(self.yaw);
        let above = (bed + IVec3::Y).as_dvec3() + DVec3::new(0.5, 0.1, 0.5);
        self.pos = dismount::stand_up_position_of(world, self.shape(), bed, facing, yaw).unwrap_or(above);
        self.previous_pos = self.pos;
        self.yaw = dismount::look_at_bed(self.pos, bed);
    }
}
