//! v1.4: what players did, reported once and read by the statistics
//! (`session::stats`) and the advancement triggers (`session::advancements`).

use super::{PlayerSession, stats::Custom};
use crate::{
    entity::{Entities, MobKind},
    inventory::Stack,
    item::Item,
    world::{World, block::Block},
};

#[derive(Clone, Debug)]
pub enum PlayerEvent {
    /// `Stats.BLOCK_MINED`.
    Mined(Block),
    /// `Stats.ITEM_CRAFTED`, with how many.
    Crafted(Item, u32),
    /// `Stats.ITEM_USED`.
    Used(Item),
    /// `Stats.ITEM_BROKEN`.
    Broke(Item),
    /// `Stats.ITEM_PICKED_UP`, with how many.
    PickedUp(Stack, u32),
    /// `Stats.ITEM_DROPPED`, with how many.
    Dropped(Stack, u32),
    /// `Stats.ENTITY_KILLED`.
    Killed(MobKind),
    /// The Ender Dragon, which isn't a [`MobKind`].
    KilledDragon,
    /// `Stats.ENTITY_KILLED_BY`.
    KilledBy(MobKind),
    KilledByDragon,
    KilledByPlayer,
}

/// What a player did that only the entities saw (a kill, a catch).
#[derive(Clone, Debug)]
pub enum Deed {
    Event(PlayerEvent),
    Stat(Custom),
}

impl PlayerSession {
    /// Reports something this player did. Cheap and allocation-free enough
    /// for hot paths; the advancement triggers read it on the next tick.
    pub fn record(&mut self, event: PlayerEvent) {
        self.stats.record(&event);
        self.events.push(event);
    }

    /// `ItemEntity.playerTouch` for the items this player touches: what fits
    /// goes into the inventory. Returns whether anything did.
    pub fn pick_up_items(&mut self, entities: &mut Entities) -> bool {
        let picked = entities.pick_up_items(self.player.pos, &mut self.inventory);
        for &stack in &picked {
            // The whole stack counts, even when only part of it fits.
            self.record(PlayerEvent::PickedUp(stack, u32::from(stack.count)));
        }
        !picked.is_empty()
    }

    /// `Equippable.swapWithEquipmentSlot`: puts the held armour on.
    pub fn equip_held(&mut self, slot: usize, world: &World) -> bool {
        let held = self.inventory.get(slot).map(|s| s.item);
        let did = crate::survival_items::equip_armor(&self.player, &mut self.inventory, slot, self.mode, world);
        if let Some(item) = held.filter(|_| did) {
            self.record(PlayerEvent::Used(item));
        }
        did
    }

    /// `ItemStack.hurtEnemy`: hitting a living target with a weapon uses it.
    pub fn count_hit(&mut self, held: Option<Item>) {
        if let Some(item) = held.filter(|&i| crate::mining::wear(i, true) > 0) {
            self.record(PlayerEvent::Used(item));
        }
    }

    /// `MerchantResultSlot.onTake`'s statistics for a trade that gave
    /// `result`.
    pub fn count_trade(&mut self, result: Stack) {
        self.record(PlayerEvent::Crafted(result.item, u32::from(result.count)));
        self.stats.award(Custom::TradedWithVillager);
    }

    /// Takes over what the entities saw this player do. Every adapter calls
    /// it right before [`Self::tick_progress`].
    pub fn settle_deeds(&mut self, entities: &mut Entities) {
        for item in self.inventory.take_broken() {
            self.record(PlayerEvent::Broke(item));
        }
        for deed in entities.deeds.take(self.id) {
            match deed {
                Deed::Event(event) => self.record(event),
                Deed::Stat(stat) => self.stats.award(stat),
            }
        }
    }

    /// Forgets the events of a session whose statistics another game keeps
    /// (a LAN guest's own, which the host runs).
    pub fn drop_progress(&mut self) {
        self.events.clear();
        self.inventory.take_broken();
    }

    /// Every adapter calls it once a tick, for players this game owns (not a
    /// LAN guest's own session, which the host runs).
    pub fn tick_progress(&mut self) {
        self.tick_statistics();
        self.events.clear();
    }
}
