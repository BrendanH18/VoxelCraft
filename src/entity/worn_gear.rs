//! v1.14: `LivingEntity.getItemBySlot` and `setItemSlot` for every mob. The
//! game keeps the saddle and body armour of the mobs that are ridden with
//! their other mount state, and a wolf's armour with the wolf's, where the
//! rest of the game wears, draws, drops and saves them. `/data`, `/summon`,
//! `/item` and predicates reach them by their slot, as any other gear.

use super::equipment::Slot;
use super::wolf_armor::DURABILITY;
use super::{Mob, MobKind};
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::dispensing::equippable_of;

impl Mob {
    /// What the mob has in `slot`.
    pub fn worn(&self, slot: Slot) -> Option<&Stack> {
        let own = match slot {
            Slot::Body if self.kind == MobKind::Wolf => self.wolf_armor.as_ref().and_then(|s| s.armor.as_ref()),
            Slot::Body => self.mount.as_ref().and_then(|s| s.slots[1].as_ref()),
            Slot::Saddle => self.mount.as_ref().and_then(|s| s.slots[0].as_ref()),
            _ => None,
        };
        own.or_else(|| self.equipment.get(slot))
    }

    /// Puts `stack` in `slot`: on the mob when it can wear it there, else
    /// with its other equipment, which any item fits.
    pub fn set_worn(&mut self, slot: Slot, stack: Option<Stack>) {
        let kind = self.kind;
        let wears = |s: &Stack| {
            equippable_of(s).is_some_and(|e| e.slot == slot && e.allowed.admits(kind))
                && (kind != MobKind::Wolf || s.item == Item::WOLF_ARMOR && s.damage < DURABILITY)
        };
        let own = match slot {
            Slot::Body if kind == MobKind::Wolf => self.wolf_armor.as_mut().map(|s| &mut s.armor),
            Slot::Body => self.mount.as_mut().map(|s| &mut s.slots[1]),
            Slot::Saddle => self.mount.as_mut().map(|s| &mut s.slots[0]),
            _ => None,
        };
        let mut left = stack;
        if let Some(own) = own {
            *own = left.take_if(|s| wears(s)).map(|s| Stack { count: 1, ..s });
        }
        self.equipment.set(slot, left);
    }
}
