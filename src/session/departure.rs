//! Finish a player's interactions while the level they belong to is
//! still available. Presentation and the choice of destination stay
//! with the adapter.

use super::PlayerSession;
use crate::crafting::Grid;
use crate::entity::Entities;
use crate::inventory::Inventory;
use crate::world::vibration::GameEvent;

impl PlayerSession {
    /// Finish a same-level command teleport after dismounting. Applies to
    /// direct commands and to a rider recalled from a pending crossing.
    pub fn teleport_by_command(&mut self, pos: glam::DVec3) {
        self.sleeping = None;
        self.player.pos = pos;
        if !self.player.fall_flying {
            self.player.vel.y = 0.0;
        }
        self.vitals.arrive_at(pos.y);
    }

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

    /// `LivingEntity.dismountVehicle`: a ride ended and set the player down
    /// at `at`. What they fell on it, and the step down, is no fall of theirs.
    pub fn set_down(&mut self, at: glam::DVec3) {
        self.player.pos = at;
        self.player.vehicle = None;
        self.player.vel = glam::DVec3::ZERO;
        self.vitals.reset_fall_at(at.y);
    }

    /// Actions tied to the old body or level do not continue on arrival.
    /// Menu contents are settled separately under the relevant death rule.
    pub fn end_level_actions(&mut self, entities: &mut Entities) {
        self.stop_riding(entities);
        entities.drop_bobber(self.id);
        self.cancel_mining();
        self.cancel_brushing();
        self.protected_spawn = None;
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
        // v1.13 Track 4: and what an open mod menu would give back.
        let (back, dropped) = self.mod_menu_for_save();
        inventory.return_stacks(self.work.into_iter().chain(grid.cells).flatten().chain(back));
        dropped.into_iter().for_each(|s| inventory.spill_stack(s));
        inventory
    }

    /// Closing a screen returns its cursor and transient inputs. Persistent
    /// slots (such as a chest or a furnace) stay with their owner.
    pub fn close_menu(&mut self, entities: &mut Entities, grid: &mut Grid) {
        self.release_customer(entities);
        self.clear_anvil_name();
        self.work_choice = None;
        self.work_input = None;
        let work = std::mem::take(&mut self.work);
        let (back, dropped) = self.leave_mod_menu();
        self.inventory.return_stacks(work.into_iter().chain(grid.cells).flatten().chain(back));
        dropped.into_iter().for_each(|s| self.inventory.spill_stack(s));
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
