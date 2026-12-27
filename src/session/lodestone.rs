//! Lodestone compasses: Java 26.3's `CompassItem.useOn`, `inventoryTick`
//! and `LodestoneTracker.tick`.

use glam::IVec3;

use super::PlayerSession;
use crate::entity::Entities;
use crate::inventory::{Lodestone, Stack};
use crate::item::Item;
use crate::survival_items::HeldSlot;
use crate::world::World;

impl PlayerSession {
    /// `CompassItem.useOn`: a compass used on a lodestone points to it. A
    /// lone compass outside Creative becomes the lodestone compass. Otherwise
    /// one copy (keeping its name and enchantments) goes into the inventory,
    /// or drops on Survival overflow. A lodestone compass can be locked again.
    /// `false` when this isn't a compass on a lodestone.
    pub fn lock_compass(&mut self, world: &World, entities: &mut Entities, slot: usize, pos: IVec3) -> bool {
        let Some(stack) = self.inventory.get(slot) else { return false };
        if stack.item != Item::COMPASS || world.get_block(pos) != Some(crate::world::utilities::LODESTONE) {
            return false;
        }
        let tracker = Some(Lodestone { target: Some((pos, world.generator.dimension)) });
        let compass = Stack { count: 1, lodestone: tracker, ..stack };
        let creative = self.mode.is_creative();
        let hand = HeldSlot { inventory: &mut self.inventory, slot, hands_swapped: self.clicks.off };
        hand.consume_and_place(compass, creative, entities, &self.player);
        // Java 26.4.1 ServerPlayerGameMode.useItemOn restores the Creative
        // count even if Inventory.add merged the copy into this very stack.
        if creative {
            *self.inventory.slot_mut(slot) = Some(stack);
        }
        true
    }

    /// `LodestoneTracker.tick` for each lodestone compass carried: one whose
    /// lodestone in this dimension is gone loses its target and spins.
    /// Lodestones in unloaded chunks are kept, since Java's check reads the
    /// saved points of interest and nothing here can remove one unloaded.
    pub fn tick_lodestones(&mut self, world: &World) {
        // The recovery compass's death mark is kept on the same tick path.
        self.record_death(world);
        let dimension = world.generator.dimension;
        let inventory = &mut self.inventory;
        for stack in inventory.slots.iter_mut().chain(&mut inventory.armor).chain([&mut inventory.offhand]).flatten() {
            if let Some(Lodestone { target: Some((pos, d)) }) = stack.lodestone
                && d == dimension
                && world.is_loaded(pos)
                && world.get_block(pos) != Some(crate::world::utilities::LODESTONE)
            {
                stack.lodestone = Some(Lodestone { target: None });
            }
        }
    }
}
