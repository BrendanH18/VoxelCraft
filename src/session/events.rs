//! v1.4: what players did, reported once and read by the statistics
//! (`session::stats`) and the advancement triggers (`session::advancements`).

use super::PlayerSession;
use crate::{entity::MobKind, inventory::Stack, item::Item, world::block::Block};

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
    /// `Stats.ENTITY_KILLED_BY`.
    KilledBy(MobKind),
}

impl PlayerSession {
    /// Reports something this player did. Cheap and allocation-free enough
    /// for hot paths; the advancement triggers read it on the next tick.
    pub fn record(&mut self, event: PlayerEvent) {
        self.events.push(event);
    }

    /// Every adapter calls it once a tick, for players this game owns (not a
    /// LAN guest's own session, which the host runs).
    pub fn tick_progress(&mut self) {
        self.events.clear();
    }
}
