//! v0.16 Track D: whether a drowned holds a trident. R12e: its
//! `DrownedTridentAttackGoal` runs on the hostile tables
//! ([`super::hostile`]).

use super::{Mob, MobKind};
use crate::weapons;

impl Mob {
    /// A drowned holding a trident in its main hand.
    pub fn holds_trident(&self) -> bool {
        self.kind == MobKind::Drowned && self.equipment.main_hand().is_some_and(|s| s.item == weapons::TRIDENT)
    }
}
