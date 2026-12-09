//! v1.0 R17c: Java's merchant screen (`MerchantScreen`) and menu
//! (`MerchantMenu`, `MerchantContainer`, `MerchantResultSlot`), for every
//! player who trades through a screen: the host's mouse and keyboard,
//! controller seats and LAN guests run the same [`Screen`] transactions on
//! their own sessions. The two payment slots are the player's
//! `session.work[0..2]` (returned on closing, as `MerchantMenu.removed`
//! does), and the selected offer (`shopItem`, the container's
//! `selectionHint`) is `session.work_choice`, an index into the merchant's
//! offer array. CLI agents keep their atomic `trade` command.
use super::gui::style::{self, token};
use super::hud::{SlotRef, draw_model, draw_stack};
use super::screen::Screen;
use super::{Container, Game};
use crate::entity::villager::{LEVEL_XP, Villager, pays};
use crate::inventory::{Stack, move_into};
use crate::render::ui::{Color, Ui, WHITE};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::storage::{TO_PLAYER, TO_PLAYER_FORWARDS};

/// `MerchantScreen`'s image is 276 wide; its inventory (Java's x 108) sits
/// where every other screen's does (x 8), so a Java x is `x - JAVA_X` from
/// the standard panel's corner. y is the same.
pub(super) const JAVA_X: f32 = 100.0;
pub(super) const WIDTH: f32 = 276.0;
/// The top section's height: the inventory at Java's y 84.
pub(super) const TOP_H: f32 = 84.0 - 1.0 - 18.0;
/// The payment slots' and the result's frames (`MerchantMenu`'s slots at
/// (136, 37), (162, 37) and (220, 37), frames a pixel up and left).
pub(super) const PAY: [(f32, f32); 2] = [(136.0 - JAVA_X - 1.0, 36.0), (162.0 - JAVA_X - 1.0, 36.0)];
pub(super) const RESULT: (f32, f32) = (220.0 - JAVA_X - 1.0, 36.0);
/// `NUMBER_OF_OFFER_BUTTONS`, and the buttons' place and size
/// (`TradeOfferButton`: x 5, from y 18, 88 × 20).
pub(super) const BUTTONS: usize = 7;
pub(super) const BUTTON: (f32, f32, f32, f32) = (5.0 - JAVA_X, 18.0, 88.0, 20.0);
/// The scroll bar: x 94, y 18 to 157 (139 high), the scroller 6 × 27.
const SCROLL_X: f32 = 94.0 - JAVA_X;
const SCROLL_Y: f32 = 18.0;
const SCROLL_H: f32 = 139.0;
const SCROLLER: (f32, f32) = (6.0, 27.0);

/// The offers in list order: the filled entries of the offer array, as
/// Java's `MerchantOffers` list holds them.
pub(super) fn offer_list(v: &Villager) -> Vec<usize> {
    (0..v.offers.len()).filter(|&i| v.offers[i].is_some()).collect()
}

/// `canScroll`: more offers than buttons.
fn can_scroll(n: usize) -> bool {
    n > BUTTONS
}

/// The selected offer (`shopItem`) as an index into the offer array: the
/// player's choice, else the list's first (Java's 0).
pub(super) fn selected(v: &Villager, session: &PlayerSession) -> Option<usize> {
    let list = offer_list(v);
    session.work_choice.map(usize::from).filter(|i| list.contains(i)).or_else(|| list.first().copied())
}

/// The payment slots' active offer and the result slot
/// (`MerchantContainer.updateSellItem`) for `session`.
pub(super) fn sell_item(v: &Villager, session: &PlayerSession) -> (Option<(usize, bool)>, Option<Stack>) {
    v.sell_item([session.work[0], session.work[1]], session.work_choice.map(usize::from), session.id)
}

/// `MerchantContainer.getFutureXp`: the active offer's experience while
/// the result slot holds something.
fn future_xp(v: &Villager, session: &PlayerSession) -> u16 {
    match sell_item(v, session) {
        (Some((i, _)), Some(_)) => v.offers[i].map_or(0, |o| o.xp),
        _ => 0,
    }
}

impl Screen<'_> {
    fn merchant(&self) -> Option<(u64, &Villager)> {
        let Container::Trading(id) = *self.container else { return None };
        Some((id, self.entities.merchant(id)?.villager.as_deref()?))
    }

    /// What the result slot holds for this player.
    pub(super) fn trade_shown(&self) -> Option<Stack> {
        self.merchant().and_then(|(_, v)| sell_item(v, self.session).1)
    }

    /// A press on offer button `index` (`MerchantScreen.postButtonClick`,
    /// then the server's `handleSelectTrade`): the offer becomes the
    /// selection hint and `MerchantMenu.tryMoveItems` runs. The payment
    /// slots empty into the inventory (hotbar from the right, then the main
    /// grid from the bottom, `moveItemStackTo(3, 39, true)`), stopping if
    /// one doesn't fit; once both are empty each fills from the inventory
    /// (main grid, then hotbar) with every matching stack until full.
    pub(super) fn select_trade(&mut self, index: usize) {
        let Container::Trading(id) = *self.container else { return };
        if !self.entities.merchant_in_reach(id, self.session.player.eye(), self.session.entity_screen_range()) {
            return;
        }
        // A level-up while the screen is open can unlock an explorer map.
        self.entities.prepare_merchant_maps(self.world, id);
        let owner = self.session.id;
        let Some((_, v)) = self.merchant() else { return };
        let Some(offer) = v.offers.get(index).copied().flatten() else { return };
        let costs = [Some(v.priced_for(offer, owner)), offer.second];
        self.session.work_choice = Some(index as u16);
        for i in 0..2 {
            if let Some(stack) = self.session.work[i].take() {
                let left = move_into(stack, &mut self.session.inventory.slots, &TO_PLAYER);
                if left.is_some() {
                    self.session.work[i] = left;
                    return;
                }
            }
        }
        for (i, cost) in costs.into_iter().enumerate() {
            let Some(cost) = cost else { continue };
            fill_payment(self.session, i, &cost);
        }
    }

    /// Taking the result slot (`MerchantResultSlot.onTake`): the payment
    /// slots pay, the merchant counts the trade and the experience orb
    /// appears. Returns the result.
    pub(super) fn take_trade_result(&mut self) -> Option<Stack> {
        let Container::Trading(id) = *self.container else { return None };
        if !self.entities.merchant_in_reach(id, self.session.player.eye(), self.session.entity_screen_range()) {
            return None;
        }
        let mut payment = [self.session.work[0], self.session.work[1]];
        let hint = self.session.work_choice.map(usize::from);
        let (result, xp) = self.entities.take_trade(id, &mut payment, hint, self.session.id)?;
        self.session.work[0] = payment[0];
        self.session.work[1] = payment[1];
        self.session.count_trade(result);
        // R13: a promotion's new trade set is drawn at once.
        self.entities.fill_trades(self.world);
        if let Some(pos) = self.entities.merchant(id).map(|m| m.pos) {
            self.entities.spawn_xp(pos + glam::DVec3::new(0.0, 0.5, 0.0), xp);
        }
        Some(result)
    }

    /// A click on a payment slot, the result or an offer button.
    pub(super) fn merchant_click(&mut self, slot: SlotRef, right: bool) {
        match slot {
            SlotRef::TradePay(i) => {
                crate::inventory::click_slot(&mut self.session.work[i], &mut self.session.inventory.cursor, right)
            }
            // `PICKUP` on the result: the whole result onto an empty cursor,
            // or onto a held stack of the same item it fits on whole.
            SlotRef::TradeResult => {
                let Some(shown) = self.trade_shown() else { return };
                match self.session.inventory.cursor {
                    None => self.session.inventory.cursor = self.take_trade_result(),
                    Some(c) if c.stacks_with(&shown) && c.count as u16 + shown.count as u16 <= c.max() as u16 => {
                        if let Some(r) = self.take_trade_result() {
                            self.session.inventory.cursor = Some(Stack { count: c.count + r.count, ..c });
                        }
                    }
                    Some(_) => {}
                }
            }
            SlotRef::Trade(i) => self.select_trade(i),
            _ => {}
        }
    }

    /// Shift on the merchant's slots (`MerchantMenu.quickMoveStack`): the
    /// result trades again and again into the inventory (hotbar from the
    /// right first) while it makes the same item, a part that doesn't fit
    /// being lost as in Java; a payment slot empties into the main grid,
    /// then the hotbar. An offer button is pressed.
    pub(super) fn merchant_quick_move(&mut self, slot: SlotRef) {
        match slot {
            SlotRef::TradeResult => {
                let mut first: Option<Stack> = None;
                for _ in 0..64 {
                    let Some(shown) = self.trade_shown() else { break };
                    if first.is_some_and(|f| f.item != shown.item) {
                        break;
                    }
                    let mut slots = self.session.inventory.slots;
                    if move_into(shown, &mut slots, &TO_PLAYER) == Some(shown) {
                        break;
                    }
                    let Some(result) = self.take_trade_result() else { break };
                    move_into(result, &mut self.session.inventory.slots, &TO_PLAYER);
                    first = Some(result);
                }
            }
            SlotRef::TradePay(i) => {
                let Some(stack) = self.session.work[i].take() else { return };
                self.session.work[i] = move_into(stack, &mut self.session.inventory.slots, &TO_PLAYER_FORWARDS);
            }
            SlotRef::Trade(i) => self.select_trade(i),
            _ => {}
        }
    }
}

/// `MerchantMenu.moveFromInventoryToPaymentSlot`: every inventory stack the
/// cost takes (main grid, then hotbar) moves into payment slot `slot` while
/// it is the same item and room is left.
fn fill_payment(session: &mut PlayerSession, slot: usize, cost: &Stack) {
    for &i in TO_PLAYER_FORWARDS.iter() {
        let Some(item) = session.inventory.slots[i] else { continue };
        if !pays(&item, cost) {
            continue;
        }
        let current = session.work[slot];
        if current.is_some_and(|c| !c.stacks_with(&item)) {
            continue;
        }
        let have = current.map_or(0, |c| c.count);
        let max = item.max();
        let moving = (max.saturating_sub(have)).min(item.count);
        session.inventory.slots[i] = (item.count > moving).then_some(Stack { count: item.count - moving, ..item });
        session.work[slot] = Some(Stack { count: have + moving, ..item });
        if have + moving >= max {
            break;
        }
    }
}

impl Game {
    /// R16c: `LivingEntity.onEquipItem` for gear put on through the host's
    /// mount screen: a saddle's `getEquipSound(SADDLE)`, and horse or
    /// nautilus armor's or a llama carpet's equip sound (the right-click
    /// path plays its own in `Entities::use_mount`).
    pub(super) fn mount_gear_notify(&mut self) {
        let Container::Minecart(id) = self.body.container else {
            self.mount_seen = None;
            return;
        };
        let Some(slots) = self.mobs.entities.vehicle_slots(id) else { return };
        let Some(m) = self.mobs.entities.mount(id) else { return };
        let gear = [slots.first().copied().flatten().map(|s| s.item), slots.get(1).copied().flatten().map(|s| s.item)];
        let seen = self.mount_seen.replace((id, gear));
        let Some((was_id, was)) = seen.filter(|(was_id, _)| *was_id == id) else { return };
        let _ = was_id;
        let (kind, pos, in_water) = (m.kind, m.pos, m.in_water);
        use voxelcraft::entity::MobSound;
        let mut sounds = Vec::new();
        if gear[0] != was[0]
            && gear[0] == Some(crate::item::Item::SADDLE)
            && let Some(cue) = voxelcraft::entity::mounts::saddle_cue(kind, in_water)
        {
            sounds.push(MobSound::Event(cue));
        }
        if gear[1] != was[1]
            && let Some(item) = gear[1]
        {
            if let Some(cue) = voxelcraft::combat_cues::Cue::equip(item) {
                sounds.push(MobSound::MobEquip(cue, false));
            } else if kind == voxelcraft::entity::MobKind::Llama {
                sounds.push(MobSound::Event(voxelcraft::event_cues::Cue::LlamaSwag));
            }
        }
        for sound in sounds {
            self.mobs.entities.play_sound_at(sound, pos);
        }
    }

    /// R16c: `MerchantContainer.updateSellItem`'s `notifyTradeUpdated` for
    /// the host's merchant screen: whenever its payment slots change (a
    /// click, a drag, an offer button, a quick move, a controller or the
    /// result taken), the merchant hears whether the result slot holds a
    /// trade ([`voxelcraft::entity::Entities::notify_trade_updated`]).
    pub(super) fn trade_notify(&mut self) {
        let Container::Trading(id) = self.body.container else {
            self.trade_seen = None;
            return;
        };
        let payment = [self.session.work[0], self.session.work[1]];
        let seen = self.trade_seen.replace((id, payment));
        // The screen opens with empty slots, which updates nothing.
        if seen == Some((id, payment)) || seen.is_none_or(|(was, _)| was != id) && payment == [None, None] {
            return;
        }
        let valid = self
            .mobs
            .entities
            .merchant(id)
            .and_then(|m| m.villager.as_deref())
            .is_some_and(|v| sell_item(v, &self.session).1.is_some());
        self.mobs.entities.notify_trade_updated(id, valid);
    }

    /// Opens trading with a targeted merchant that has offers: Java's new
    /// screen starts on the first offer, scrolled to the top.
    pub(super) fn open_merchant(&mut self, id: u64) {
        if !self.inventory_open {
            self.body.container = Container::Trading(id);
            self.session.work_choice = None;
            self.work_scroll = 0;
            self.trade_drag = false;
            self.toggle_inventory();
        }
    }

    /// A controller seat's details under its trading screen for offer
    /// `index`: the merchant, the price (with the player's discount) and
    /// the second cost, and what A does.
    pub(super) fn pad_trade_details(
        &self,
        ui: &mut Ui,
        (id, owner): (u64, crate::entity::PlayerId),
        index: usize,
        x: f32,
        y: f32,
    ) {
        let Some(v) = self.mobs.entities.merchant(id).and_then(|m| m.villager.as_ref()) else { return };
        ui.text(x, y, if v.wandering { "Wandering Trader" } else { v.profession.name() }, WHITE);
        if !v.wandering {
            ui.text(x + 100.0, y, v.level_name(), WHITE);
        }
        if let Some(o) = v.offers.get(index).copied().flatten() {
            let dial = self.dial_of(&self.session.player);
            draw_stack(ui, x, y + 12.0, v.priced_for(o, owner), true, dial);
            ui.text(x + 22.0, y + 16.0, o.cost.item.name(), WHITE);
            let sx = x + 22.0 + Ui::text_width(o.cost.item.name()) + 10.0;
            if let Some(s) = o.second {
                draw_stack(ui, sx, y + 12.0, s, true, dial);
                ui.text(sx + 20.0, y + 16.0, s.item.name(), WHITE);
            }
            ui.text(
                x,
                y + 36.0,
                if o.stocked() {
                    "A: select (fills the payment slots)"
                } else if v.wandering {
                    "Out of stock"
                } else {
                    "Villagers restock up to two times per day."
                },
                WHITE,
            );
        }
    }

    /// The open merchant and its villager state.
    pub(super) fn open_villager(&self) -> Option<&Villager> {
        let Container::Trading(id) = self.body.container else { return None };
        self.mobs.entities.merchant(id)?.villager.as_deref()
    }

    /// The result slot's stack for the host's screen.
    pub(super) fn trade_result(&self) -> Option<Stack> {
        sell_item(self.open_villager()?, &self.session).1
    }

    /// The offer button under (`mx`, `my`) for a panel at (`px`, `py`),
    /// as the offer it shows (`TradeOfferButton`s are visible while their
    /// index is below the offer count).
    pub(super) fn trade_button_at(&self, px: f32, py: f32, mx: f32, my: f32) -> Option<SlotRef> {
        let list = offer_list(self.open_villager()?);
        let (bx, by, bw, bh) = BUTTON;
        (0..BUTTONS.min(list.len())).find_map(|k| {
            let (x, y) = (px + bx, py + by + 20.0 * k as f32);
            let hit = mx >= x && mx < x + bw && my >= y && my < y + bh;
            hit.then(|| list.get(k + self.work_scroll).map(|&i| SlotRef::Trade(i))).flatten()
        })
    }

    /// `mouseScrolled` over the screen: `scrollOff - scrollY`, truncated
    /// and clamped to the offers past the seventh.
    pub(super) fn trade_wheel(&mut self, lines: f64) {
        let Some(n) = self.open_villager().map(|v| offer_list(v).len()) else { return };
        if can_scroll(n) {
            let max = (n - BUTTONS) as f64;
            self.work_scroll = (self.work_scroll as f64 - lines).trunc().clamp(0.0, max) as usize;
        }
    }

    /// `mouseClicked`: a press on the scroll bar starts dragging the
    /// scroller (the click goes on to the screen as in Java).
    pub(super) fn trade_press(&mut self) {
        let Some(n) = self.open_villager().map(|v| offer_list(v).len()) else { return };
        let ((px, py), (mx, my)) = self.trade_mouse();
        let (x, y) = (px + SCROLL_X, py + SCROLL_Y);
        if can_scroll(n) && mx > x && mx < x + SCROLLER.0 && my > y && my <= y + SCROLL_H + 1.0 {
            self.trade_drag = true;
        }
    }

    /// `mouseDragged` while the scroller is held.
    pub(super) fn trade_dragged(&mut self) {
        if !self.trade_drag || !self.inventory_open {
            return;
        }
        let Some(n) = self.open_villager().map(|v| offer_list(v).len()) else { return };
        let ((_, py), (_, my)) = self.trade_mouse();
        let max = n.saturating_sub(BUTTONS);
        let top = py + SCROLL_Y;
        let scrolling = (my - top - 13.5) / (SCROLL_H - 27.0) * max as f32 + 0.5;
        self.work_scroll = (scrolling as i32).clamp(0, max as i32) as usize;
    }

    /// The panel's corner and the pointer, in GUI pixels.
    fn trade_mouse(&self) -> ((f32, f32), (f32, f32)) {
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let (px, py, _) = self.panel((w as f32 / scale, h as f32 / scale));
        let pointer = self.pointer_px();
        ((px, py), (pointer.0 / scale, pointer.1 / scale))
    }

    /// The stack an offer button's tooltip shows for the pointer's x
    /// (`TradeOfferButton.extractToolTip`): the first cost left of x 20,
    /// the second between 30 and 50, the result past 65.
    pub(super) fn trade_tooltip_stack(&self, index: usize) -> Option<Stack> {
        let v = self.open_villager()?;
        let offer = v.offers.get(index).copied().flatten()?;
        let ((px, _), (mx, _)) = self.trade_mouse();
        let x = mx - (px + BUTTON.0);
        if x < 20.0 {
            Some(v.priced_for(offer, self.session.id))
        } else if x > 30.0 && x < 50.0 {
            offer.second
        } else if x > 65.0 {
            Some(offer.output)
        } else {
            None
        }
    }

    /// `merchant.deprecated` over the selected offer's out-of-stock cross
    /// (`isHovering(186, 35, 22, 21)`), for a merchant that restocks.
    pub(super) fn trade_restock_tooltip(&self) -> bool {
        let Some(v) = self.open_villager() else { return false };
        let Some(o) = selected(v, &self.session).and_then(|i| v.offers[i]) else { return false };
        let ((px, py), (mx, my)) = self.trade_mouse();
        let (x, y) = (px + 186.0 - JAVA_X, py + 35.0);
        !o.stocked() && !v.wandering && mx >= x - 1.0 && mx < x + 22.0 + 1.0 && my >= y - 1.0 && my < y + 21.0 + 1.0
    }

    /// `MerchantScreen`'s drawing under the slots, for a standard panel at
    /// (`px`, `py`): the offer list's frame and scroll bar, the big arrow
    /// (crossed out when the selected offer is), the labels, the level bar
    /// and the offer buttons with their costs and results.
    pub(super) fn trading_ui(&self, ui: &mut Ui, px: f32, py: f32) {
        let Some(v) = self.open_villager() else { return };
        let jx = px - JAVA_X;
        let list = offer_list(v);
        let owner = self.session.id;
        let dial = self.dial_of(&self.session.player);
        // The list's sunken frame (4, 17)–(100, 158) with the divider
        // before the scroll bar at x 93.
        style::inset(ui, jx + 4.0, py + 17.0, 97.0, 142.0, token::SLOT);
        ui.rect(jx + 93.0, py + 18.0, 1.0, 140.0, style::srgb(token::SLOT_SHADE));
        ui.rect(jx + 93.0, py + 158.0, 1.0, 1.0, style::srgb(token::SLOT));
        big_arrow(ui, jx + 186.0, py + 38.0);
        style::big_slot(ui, px + RESULT.0, py + RESULT.1);
        let chosen = selected(v, &self.session);
        if chosen.and_then(|i| v.offers[i]).is_some_and(|o| !o.stocked()) {
            out_of_stock(ui, jx + 182.0, py + 35.0);
        }
        // Labels (`extractLabels`): the title centred over the right part,
        // "Trades" over the list, the inventory's at (107, 72).
        let title = if v.wandering {
            "Wandering Trader".to_string()
        } else {
            format!("{} - {}", v.profession.name(), v.level_name())
        };
        let tw = (Ui::text_width(&title) / 2.0).floor();
        style::title(ui, jx + 49.0 + WIDTH / 2.0 - tw, py + 6.0, &title);
        style::title(ui, jx + 5.0 - (Ui::text_width("Trades") / 2.0).floor() + 48.0, py + 6.0, "Trades");
        style::title(ui, jx + 107.0, py + 72.0, "Inventory");
        if list.is_empty() {
            return;
        }
        // The scroller.
        let n = list.len();
        let steps = n + 1 - BUTTONS.min(n + 1);
        if steps > 1 {
            let left = SCROLL_H as usize - (27 + (steps - 1) * SCROLL_H as usize / steps);
            let step_h = 1 + left / steps + SCROLL_H as usize / steps;
            let mut off = (self.work_scroll * step_h).min(113);
            if self.work_scroll == steps - 1 {
                off = 113;
            }
            scroller(ui, jx + 94.0, py + SCROLL_Y + off as f32, true);
        } else {
            scroller(ui, jx + 94.0, py + SCROLL_Y, false);
        }
        // The buttons, then each shown offer's costs, arrow and result.
        let ((_, _), (mx, my)) = self.trade_mouse();
        let (bx, by, bw, bh) = BUTTON;
        for k in 0..BUTTONS.min(n) {
            let (x, y) = (px + bx, py + by + 20.0 * k as f32);
            let hot = mx >= x && mx < x + bw && my >= y && my < y + bh;
            style::button(ui, [x, y, bw, bh], if hot { style::State::Hot } else { style::State::Normal });
        }
        let shown = if can_scroll(n) { &list[self.work_scroll.min(n - BUTTONS)..][..BUTTONS] } else { &list[..] };
        for (k, &i) in shown.iter().enumerate() {
            let Some(o) = v.offers[i] else { continue };
            // Item corners at Java's (10, 19 + 20k), (40, …) and (73, …);
            // frames a pixel up-left.
            let y = py + 18.0 + 20.0 * k as f32;
            let cost = v.priced_for(o, owner);
            cost_a(ui, jx + 9.0, y, o.cost, cost, dial);
            if let Some(b) = o.second {
                draw_stack(ui, jx + 39.0, y, b, true, dial);
            }
            trade_arrow(ui, jx + 60.0, y + 4.0, o.stocked());
            draw_stack(ui, jx + 72.0, y, o.output, true, dial);
        }
        if !v.wandering {
            self.level_bar(ui, v, jx, py);
        }
    }

    /// `extractProgressBar` below Master: the level's experience and, while
    /// the result slot holds a trade, the experience it would add.
    fn level_bar(&self, ui: &mut Ui, v: &Villager, jx: f32, py: f32) {
        let level = v.level as usize;
        if level >= 5 {
            return;
        }
        let (x, y) = (jx + 136.0, py + 16.0);
        bar(ui, x, y, 102.0, &BAR_BACKGROUND);
        let (min, max) = (LEVEL_XP[level - 1], LEVEL_XP[level]);
        if v.xp < min {
            return;
        }
        let k = 102.0 / f32::from(max - min);
        let w = ((k * f32::from(v.xp - min)).floor()).min(102.0);
        clip_bar(ui, x, y, 0.0, w, &BAR_CURRENT);
        let future = future_xp(v, &self.session);
        if future > 0 {
            let fw = (f32::from(future) * k).floor().min(102.0 - w);
            clip_bar(ui, x, y, w, fw, &BAR_RESULT);
        }
    }
}

/// The first cost (`extractAndDecorateCostA`): the discounted (or raised)
/// price beside the struck-out base count when they differ, the "1" shown
/// for single items so the two counts read.
fn cost_a(ui: &mut Ui, x: f32, y: f32, base: Stack, cost: Stack, dial: crate::item::Dial) {
    draw_model(ui, x, y, cost, dial);
    if base.count == cost.count {
        super::hud::draw_decorations(ui, x, y, cost, true);
        return;
    }
    count_text(ui, x, y, base.count);
    count_text(ui, x + 14.0, y, cost.count);
    // `discount_strikethrough`, 9 × 2 at (x + 7, y + 12) from the item.
    ui.rect(x + 8.0, y + 13.0, 8.0, 1.0, style::srgb(STRIKE));
    ui.rect(x + 9.0, y + 14.0, 8.0, 1.0, style::srgb(token::SLOT_SHADE));
}

/// A count drawn as `itemDecorations` does with its text given.
fn count_text(ui: &mut Ui, x: f32, y: f32, n: u8) {
    let text = n.to_string();
    ui.text(x + 17.0 - Ui::text_width(&text), y + 9.0, &text, WHITE);
}

/// The red of the villager sprites (`out_of_stock`, the strikethrough) and
/// its dark edge.
const STRIKE: u32 = 0xBA370F;
const STRIKE_DARK: u32 = 0x962300;

/// The background's arrow between the payments and the result, 22 × 15:
/// a 3-row shaft into a head 15 high.
fn big_arrow(ui: &mut Ui, x: f32, y: f32) {
    let c = style::srgb(token::SLOT);
    for r in 0i32..15 {
        let half = 7 - (r - 7).abs();
        ui.rect(x + 14.0, y + r as f32, half as f32 + 1.0, 1.0, c);
    }
    ui.rect(x, y + 6.0, 14.0, 3.0, c);
    ui.rect(x + 14.0, y + 6.0, 6.0, 3.0, c);
}

/// An offer's small arrow (10 × 9), or the red cross of an offer out of
/// stock over a short one. Original drawings in the sprites' colours.
fn trade_arrow(ui: &mut Ui, x: f32, y: f32, stocked: bool) {
    let grey = style::srgb(token::PANEL);
    if stocked {
        for r in 0i32..9 {
            let half = 4 - (r - 4).abs();
            ui.rect(x + 5.0, y + r as f32, half as f32 + 1.0, 1.0, grey);
        }
        ui.rect(x, y + 3.0, 5.0, 3.0, grey);
        return;
    }
    ui.rect(x, y + 3.0, 4.0, 3.0, grey);
    cross(ui, x + 1.0, y, 8);
}

/// A red cross `size` pixels square with a dark edge.
fn cross(ui: &mut Ui, x: f32, y: f32, size: usize) {
    let (dark, red): (Color, Color) = (style::srgb(STRIKE_DARK), style::srgb(STRIKE));
    for i in 0..size {
        let (a, b) = (x + i as f32, x + (size - 1 - i) as f32);
        let yy = y + i as f32;
        for px in [a, b] {
            ui.rect(px - 0.0, yy, 2.0, 1.0, dark);
        }
    }
    for i in 1..size - 1 {
        let (a, b) = (x + i as f32, x + (size - 1 - i) as f32);
        let yy = y + i as f32;
        for px in [a, b] {
            ui.rect(px + 0.0, yy, 1.0, 1.0, red);
        }
    }
}

/// `out_of_stock` (28 × 21 at (182, 35)): the big arrow cut short and a
/// red cross over it.
fn out_of_stock(ui: &mut Ui, x: f32, y: f32) {
    ui.rect(x + 4.0, y + 3.0, 22.0, 15.0, style::srgb(token::PANEL));
    ui.rect(x + 4.0, y + 9.0, 8.0, 3.0, style::srgb(token::SLOT));
    big_arrow_head(ui, x + 18.0, y + 6.0);
    cross(ui, x + 7.0, y + 3.0, 15);
}

/// The big arrow's head alone, 7 rows each side of its middle, 9 high.
fn big_arrow_head(ui: &mut Ui, x: f32, y: f32) {
    let c = style::srgb(token::SLOT);
    for r in 0i32..9 {
        let half = 4 - (r - 4).abs();
        ui.rect(x, y + r as f32, 2.0 * half as f32 + 1.0, 1.0, c);
    }
}

/// The 6 × 27 scroller: raised and gripped while the list scrolls, flat
/// grey when it can't.
fn scroller(ui: &mut Ui, x: f32, y: f32, active: bool) {
    let (w, h) = SCROLLER;
    let (light, shade) = (style::srgb(token::SLOT_LIGHT), style::srgb(0x555555));
    let fill = style::srgb(if active { token::PANEL } else { token::SLOT });
    ui.rect(x, y, w, h, fill);
    ui.rect(x, y, w - 1.0, 1.0, light);
    ui.rect(x, y + 1.0, 1.0, h - 2.0, light);
    ui.rect(x + 1.0, y + h - 1.0, w - 1.0, 1.0, shade);
    ui.rect(x + w - 1.0, y + 1.0, 1.0, h - 2.0, shade);
    let grip = style::srgb(if active { token::SLOT } else { 0x555555 });
    for r in (2..h as usize - 2).step_by(2) {
        ui.rect(x + 2.0, y + r as f32, 2.0, 1.0, grip);
    }
}

/// The level bar's rows: its outline, then three rows of fill.
const BAR_BACKGROUND: [u32; 3] = [0x293A27, 0x1A2A1E, 0x2B3B2A];
const BAR_CURRENT: [u32; 3] = [0xAEEE7A, 0x94CE65, 0x699843];
const BAR_RESULT: [u32; 3] = [0xECECEC, 0xB9B9B9, 0x8C8C8C];
const BAR_EDGE: u32 = 0x0E1110;

/// A 5-high bar `w` wide: a dark edge with its corners cut and `rows`.
fn bar(ui: &mut Ui, x: f32, y: f32, w: f32, rows: &[u32; 3]) {
    let edge = style::srgb(BAR_EDGE);
    ui.rect(x + 1.0, y, w - 2.0, 1.0, edge);
    ui.rect(x + 1.0, y + 4.0, w - 2.0, 1.0, edge);
    ui.rect(x, y + 1.0, 1.0, 3.0, edge);
    ui.rect(x + w - 1.0, y + 1.0, 1.0, 3.0, edge);
    for (r, c) in rows.iter().enumerate() {
        ui.rect(x + 1.0, y + 1.0 + r as f32, w - 2.0, 1.0, style::srgb(*c));
    }
}

/// Columns `from..from + w` of a 102-wide bar (`blitSprite` with a
/// source offset): the edge where it falls in them, and the fill.
fn clip_bar(ui: &mut Ui, x: f32, y: f32, from: f32, w: f32, rows: &[u32; 3]) {
    if w <= 0.0 {
        return;
    }
    let edge = style::srgb(BAR_EDGE);
    let (a, b) = (from.max(1.0), (from + w).min(101.0));
    if b > a {
        ui.rect(x + a, y, b - a, 1.0, edge);
        ui.rect(x + a, y + 4.0, b - a, 1.0, edge);
        for (r, c) in rows.iter().enumerate() {
            ui.rect(x + a, y + 1.0 + r as f32, b - a, 1.0, style::srgb(*c));
        }
    }
    if from < 1.0 {
        ui.rect(x, y + 1.0, 1.0, 3.0, edge);
    }
    if from + w > 101.0 {
        ui.rect(x + 101.0, y + 1.0, 1.0, 3.0, edge);
    }
}

#[cfg(test)]
mod tests;
