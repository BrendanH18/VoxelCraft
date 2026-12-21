//! Two ways to supply a merchant's payment slots. A screen has already
//! moved the stacks out of the inventory. A one-shot purchase reserves the
//! exact costs there. Both take the live offer through the same result slot.

use super::{PlayerSession, TO_PLAYER, TO_PLAYER_FORWARDS, Take, give_result, valid};
use crate::entity::{
    Entities,
    villager::{Villager, pays},
};
use crate::inventory::{Stack, move_into};
use crate::world::World;
use glam::DVec3;

enum Purchase {
    Inventory(usize),
    Menu(Take),
}

impl PlayerSession {
    /// A one-shot purchase can use an idle merchant. An open screen
    /// excludes everyone except the player who claimed it.
    pub fn can_trade_with(&self, entities: &Entities, id: u64) -> bool {
        self.merchant_for_player(entities, id).is_some()
    }

    /// Claim the merchant when a menu actually opens. A second player
    /// may interact before the next tick, while command-only inspections
    /// and rejected opens must not leave a customer behind.
    pub fn begin_trade(&mut self, entities: &mut Entities, id: u64) -> bool {
        if !self.can_trade_with(entities, id) {
            return false;
        }
        let Some(v) = entities
            .mobs
            .iter_mut()
            .filter(|m| m.alive())
            .filter_map(|m| m.villager.as_deref_mut())
            .find(|v| v.id == id)
        else {
            return false;
        };
        if v.offers.iter().all(Option::is_none) {
            return false;
        }
        v.set_customer(Some(self.id));
        v.trading = true;
        self.work_choice = None;
        true
    }

    fn merchant_for_player<'a>(&self, entities: &'a Entities, id: u64) -> Option<&'a Villager> {
        self.check_work_action().ok()?;
        entities
            .reachable_merchant(id, self.player.eye(), self.entity_screen_range())
            .filter(|v| v.customer.is_none_or(|owner| owner == self.id))
    }

    /// Any item can be put in either payment slot. The offer determines
    /// whether the combination actually buys something.
    pub fn click_trade_input(&mut self, entities: &Entities, id: u64, i: usize, right: bool) {
        if i < 2 && self.can_trade_with(entities, id) {
            crate::inventory::click_slot(&mut self.work[i], &mut self.inventory.cursor, right);
        }
    }

    /// The offer button fills payment slots, it doesn't buy anything.
    /// Return both old payments first so an inventory without room cannot
    /// leave only half the exchange applied.
    pub fn select_trade(&mut self, world: &mut World, entities: &mut Entities, id: u64, index: usize) {
        if !matches!(self.merchant_for_player(entities, id).and_then(|v| v.offers.get(index)), Some(Some(_))) {
            return;
        }
        let mut slots = self.inventory.slots;
        for stack in self.work[..2].iter().flatten() {
            if !valid(stack) || move_into(*stack, &mut slots, &TO_PLAYER).is_some() {
                return;
            }
        }
        // A promotion since opening the menu can unlock an explorer map.
        entities.prepare_merchant_maps(world, id);
        let Some(v) = entities.merchant(id).and_then(|m| m.villager.as_ref()) else { return };
        let Some(offer) = v.offers.get(index).copied().flatten() else { return };
        let costs = [Some(v.priced_for(offer, self.id)), offer.second];
        let mut payment = [None; 2];
        for (input, cost) in payment.iter_mut().zip(costs) {
            let Some(cost) = cost else { continue };
            for j in TO_PLAYER_FORWARDS {
                if let Some(item) = slots[j]
                    && valid(&item)
                    && pays(&item, &cost)
                {
                    slots[j] = move_into(item, std::slice::from_mut(input), &[0]);
                    if input.is_some_and(|s| s.count == s.max()) {
                        break;
                    }
                }
            }
        }
        self.inventory.slots = slots;
        self.work_choice = Some(index as u16);
        self.work[..2].copy_from_slice(&payment);
    }

    /// Recompute the result from the current payment and this player's
    /// prices. A selected offer that disappeared can't fall back to another.
    pub fn trade_preview(&self, v: &Villager) -> (Option<(usize, bool)>, Option<Stack>) {
        let hint = self.work_choice.map(usize::from);
        if v.customer.is_some_and(|owner| owner != self.id)
            || hint.is_some_and(|i| !matches!(v.offers.get(i), Some(Some(_))))
            || self.work[..2].iter().flatten().any(|s| !valid(s))
        {
            return (None, None);
        }
        v.sell_item([self.work[0], self.work[1]], hint, self.id)
    }

    /// Inspect or buy a numbered offer at the merchant under the crosshair.
    /// The host console and CLI both use the actor's ordinary entity reach.
    pub fn trade_target(
        &mut self,
        world: &mut World,
        entities: &mut Entities,
        index: Option<usize>,
    ) -> Result<u64, &'static str> {
        let id = entities
            .target_merchant(world, self.player.eye(), self.player.forward().as_dvec3(), self.entity_reach())
            .ok_or("no villager within reach")?;
        let v = self.merchant_for_player(entities, id).ok_or("villager cannot trade now")?;
        if let Some(i) = index
            && (i >= v.offers.len() || (v.offers[i].is_none() && v.trades_due == 0))
        {
            return Err("no such offer");
        }
        entities.prepare_merchant_maps(world, id);
        if let Some(index) = index {
            self.trade_once(world, entities, id, Purchase::Inventory(index))
                .inspect_err(|_| entities.notify_trade_updated(id, false))?;
        }
        Ok(id)
    }

    /// Shift-click repeats only while the current offer still produces
    /// the same item. Each iteration must independently fit and be paid.
    pub fn take_trade_result(&mut self, world: &mut World, entities: &mut Entities, id: u64, take: Take) {
        if !self.can_trade_with(entities, id) {
            return;
        }
        for _ in 0..64 {
            let Ok(result) = self.trade_once(world, entities, id, Purchase::Menu(take)) else { break };
            if take == Take::Cursor
                || entities
                    .merchant(id)
                    .and_then(|m| m.villager.as_ref())
                    .and_then(|v| self.trade_preview(v).1)
                    .is_none_or(|next| next.item != result.item)
            {
                break;
            }
        }
    }

    fn trade_once(
        &mut self,
        world: &mut World,
        entities: &mut Entities,
        id: u64,
        source: Purchase,
    ) -> Result<Stack, &'static str> {
        let merchant = entities.merchant(id).ok_or("villager gone")?;
        let pos = merchant.pos;
        let v = merchant.villager.as_ref().ok_or("villager gone")?;
        let mut inventory = self.inventory.slots;
        let mut cursor = self.inventory.cursor;
        let (mut payment, hint, shown) = match source {
            Purchase::Inventory(index) => {
                let payment = v.payment_from_inventory(index, &mut inventory, self.id)?;
                let (active, shown) = v.sell_item(payment, Some(index), self.id);
                if active.map(|a| a.0) != Some(index) {
                    return Err("invalid trade payment");
                }
                let shown = shown.ok_or("no matching trade")?;
                give_result(shown, &mut inventory)?;
                entities.notify_trade_updated(id, true);
                (payment, Some(index), shown)
            }
            Purchase::Menu(take) => {
                let shown = self.trade_preview(v).1.ok_or("no matching trade")?;
                take.place(shown, &mut inventory, &mut cursor)?;
                ([self.work[0], self.work[1]], self.work_choice.map(usize::from), shown)
            }
        };

        // No fallible inventory operations after the merchant records the use.
        let (result, xp) = entities.take_trade(id, &mut payment, hint, self.id).ok_or("trade unavailable")?;
        debug_assert_eq!(result, shown);
        self.inventory.slots = inventory;
        self.inventory.cursor = cursor;
        if matches!(source, Purchase::Menu(_)) {
            self.work[..2].copy_from_slice(&payment);
        }
        self.count_trade(result);
        entities.fill_trades(world);
        entities.spawn_xp(pos + DVec3::Y * 0.5, xp);
        Ok(result)
    }
}
