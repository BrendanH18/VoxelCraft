//! Finish a player's interactions while the level they belong to is
//! still available. Presentation and the choice of destination stay
//! with the adapter.

use super::PlayerSession;
use crate::crafting::Grid;
use crate::entity::{Entities, MobKind};
use crate::inventory::Inventory;
use crate::world::vibration::GameEvent;

impl PlayerSession {
    /// Leave both ends of a ride without moving to a dismount position.
    /// Teleports already have a destination and death keeps its location.
    pub fn stop_riding(&mut self, entities: &mut Entities) {
        let at = self.player.vehicle.take().and_then(|vehicle| entities.leave_vehicle(self.id, vehicle));
        // A lost or stale player-side pointer must not strand the actual
        // rider. Both lookups and removal check the actor's own identity.
        if let Some(at) = at.or_else(|| {
            let vehicle = entities.mount_for_player(self.id).or_else(|| entities.claim_rider(self.id))?;
            entities.leave_vehicle(self.id, vehicle)
        }) {
            entities.sculk.post(at, GameEvent::EntityDismount, self.event_source(), None);
        }
    }

    /// Actions tied to the old body or level do not continue on arrival.
    /// Menu contents are settled separately under the relevant death rule.
    pub fn end_level_actions(&mut self, entities: &mut Entities) {
        self.stop_riding(entities);
        entities.drop_bobber(self.id);
        self.cancel_mining();
        self.cancel_consumption();
        self.cancel_draw();
        self.stop_blocking();
        self.stop_scoping();
        self.sleeping = None;
        self.sleep_spot = None;
    }

    /// A save can be taken with a menu open, even from inside a command.
    /// Only the saved copy sees a closed menu.
    pub fn inventory_for_save(&self, grid: &Grid) -> Inventory {
        let mut inventory = self.inventory.clone();
        inventory.return_stacks(self.work.into_iter().chain(grid.cells).flatten());
        inventory
    }

    /// `Villager.startTrading` reserves the merchant before the screen
    /// opens. Two players may interact before the next mob tick.
    pub fn begin_trade(&mut self, entities: &mut Entities, merchant: u64) -> bool {
        if self.vitals.is_dead() || !self.mode.can_interact() {
            return false;
        }
        let Some(v) = entities
            .mobs
            .iter_mut()
            .filter(|m| matches!(m.kind, MobKind::Villager | MobKind::WanderingTrader) && m.alive() && m.age >= 0)
            .find_map(|m| m.villager.as_deref_mut().filter(|v| v.id == merchant))
        else {
            return false;
        };
        if v.sleeping || v.trading || v.customer.is_some() {
            return false;
        }
        v.set_customer(Some(self.id));
        v.trading = true;
        self.work_choice = None;
        true
    }

    /// Closing a screen returns its cursor and transient inputs. Persistent
    /// slots (such as a chest or a furnace) stay with their owner.
    pub fn close_menu(&mut self, entities: &mut Entities, grid: &mut Grid) {
        self.release_customer(entities);
        self.clear_anvil_name();
        self.work_choice = None;
        self.work_input = None;
        let work = std::mem::take(&mut self.work);
        self.inventory.return_stacks(work.into_iter().chain(grid.cells).flatten());
        *grid = Grid::new(2);
        self.drop_overflow(entities);
    }

    /// Includes leftovers restored from a full inventory saved mid-click.
    pub fn drop_overflow(&mut self, entities: &mut Entities) {
        for stack in self.inventory.take_spill() {
            entities.throw(stack, self.player.eye(), self.player.forward().as_dvec3());
        }
    }

    pub(super) fn release_customer(&self, entities: &mut Entities) {
        for mob in &mut entities.mobs {
            if let Some(v) = mob.villager.as_mut()
                && v.customer == Some(self.id)
            {
                v.set_customer(None);
                v.trading = false;
            }
        }
    }
}
