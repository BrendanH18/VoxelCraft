//! Storage screen transactions (v0.17 Track D2): clicks, shift-click quick
//! moves, number-key swaps and throws on the open storage screen of
//! whichever player acts. Storage is every chest-backed block (chests,
//! both halves of a double chest, trapped and copper chests, barrels,
//! shulker boxes, hoppers, dispensers and droppers), furnaces, smokers and
//! blast furnaces, brewing stands, chest and hopper carts (and the other
//! vehicles with storage) and the player's ender inventory.
//!
//! The desktop host, controller seats and LAN peers reach these through
//! the app's `screen::Screen`, which keeps the workstation screens;
//! headless callers and `tests/storage_transactions.rs` use them
//! directly. Java 26.3 references: `AbstractContainerMenu.doClick`
//! (`PICKUP`, `QUICK_MOVE`, `SWAP` and `THROW`), `moveItemStackTo`, and
//! `quickMoveStack` in `ChestMenu`, `ShulkerBoxMenu`, `HopperMenu`,
//! `DispenserMenu`, `AbstractFurnaceMenu` and `BrewingStandMenu`.

use glam::IVec3;

use super::PlayerSession;
use super::events::PlayerEvent;
use super::menus::{Click, OpenMenu, Rule};
use crate::entity::Entities;
use crate::inventory::{HOTBAR_SLOTS, Inventory, SLOTS, Stack, click_slot, move_into};
use crate::item::Item;
use crate::world::{World, brewing, furnace};

/// An open storage screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// A chest-backed block, read as one container (54 slots for a double
    /// chest, 5 for a hopper, 9 for a dispenser or dropper).
    Block(IVec3),
    /// A furnace, smoker or blast furnace.
    Furnace(IVec3),
    Brewing(IVec3),
    /// A chest or hopper cart, chest boat or pack animal
    /// ([`Entities::vehicle_slots`]).
    Vehicle(u32),
    /// The acting player's own ender inventory.
    Ender,
    /// v1.13 Track 4: the mod menu of this id the acting player has open
    /// ([`super::menus`]).
    Mod(u32),
}

/// A slot of a storage screen: the player's 36 inventory slots (hotbar
/// first) or one of the storage's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageSlot {
    Inventory(usize),
    /// Slot `i` of a [`Storage::Block`], [`Storage::Vehicle`],
    /// [`Storage::Ender`] or [`Storage::Mod`].
    Container(usize),
    FurnaceInput,
    FurnaceFuel,
    FurnaceOutput,
    /// Brewing stand bottles (left, middle, right), ingredient and fuel.
    BrewBottle(usize),
    BrewIngredient,
    BrewFuel,
}

/// Java's backwards `moveItemStackTo` over a menu's player slots: the
/// hotbar from the right, then the main grid from the bottom right.
pub const TO_PLAYER: [usize; SLOTS] = {
    let mut order = [0; SLOTS];
    let mut i = 0;
    while i < SLOTS {
        order[i] = if i < HOTBAR_SLOTS { HOTBAR_SLOTS - 1 - i } else { SLOTS - 1 - (i - HOTBAR_SLOTS) };
        i += 1;
    }
    order
};

/// The same slots forwards: the main grid from the top left, then the
/// hotbar from the left (`AbstractFurnaceMenu` for its input and fuel).
pub const TO_PLAYER_FORWARDS: [usize; SLOTS] = {
    let mut order = [0; SLOTS];
    let mut i = 0;
    while i < SLOTS {
        order[i] = if i < SLOTS - HOTBAR_SLOTS { HOTBAR_SLOTS + i } else { i - (SLOTS - HOTBAR_SLOTS) };
        i += 1;
    }
    order
};

/// A shift-clicked inventory stack no storage takes moves between the
/// hotbar and the main grid. Returns what didn't move.
pub fn between_sections(inventory: &mut Inventory, from: usize, stack: Stack) -> Option<Stack> {
    let order: Vec<usize> =
        if from < HOTBAR_SLOTS { (HOTBAR_SLOTS..SLOTS).collect() } else { (0..HOTBAR_SLOTS).collect() };
    move_into(stack, &mut inventory.slots, &order)
}

/// A number key over inventory slot `slot` on a screen without storage:
/// the two inventory stacks trade places.
pub fn swap_in_inventory(inventory: &mut Inventory, slot: usize, hotbar: usize) {
    if slot < SLOTS && hotbar < HOTBAR_SLOTS {
        inventory.slots.swap(slot, hotbar);
    }
}

/// Clicking off the screen throws the held stack (or one item of it).
/// Returns whether anything was thrown.
pub fn toss_cursor(session: &mut PlayerSession, entities: &mut Entities, one: bool) -> bool {
    if !session.mode.can_interact() {
        return false;
    }
    let Some(stack) = session.inventory.cursor else { return false };
    let count = if one { 1 } else { stack.count };
    // v1.13 Track 5: a stack a mod refuses to drop stays where it is.
    if session.refuses_drop(Stack { count, ..stack }) {
        return false;
    }
    session.inventory.cursor = stack.with_count(stack.count - count);
    toss(session, entities, Stack { count, ..stack });
    true
}

/// Drops one item (or the whole stack) of inventory slot `slot`, as the
/// drop key does. Returns what was thrown.
pub fn drop_slot(session: &mut PlayerSession, entities: &mut Entities, slot: usize, whole: bool) -> Option<Stack> {
    let stack = session.inventory.slots[slot]?;
    let count = if whole { stack.count } else { 1 };
    if session.refuses_drop(Stack { count, ..stack }) {
        return None;
    }
    session.inventory.slots[slot] = stack.with_count(stack.count - count);
    let thrown = Stack { count, ..stack };
    toss(session, entities, thrown);
    Some(thrown)
}

/// `Player.drop(stack, true)`: thrown by hand from the eyes along the view,
/// as an item entity.
pub fn toss(session: &mut PlayerSession, entities: &mut Entities, stack: Stack) {
    session.record(PlayerEvent::Dropped(stack, u32::from(stack.count)));
    session.tell_dropped(stack);
    entities.throw_by(session.id, stack, session.player.eye(), session.player.forward().as_dvec3());
}

/// `Slot.getMaxStackSize(stack)` for a storage screen slot: one potion per
/// bottle slot and one bucket in a furnace's fuel slot
/// (`BrewingStandMenu$PotionSlot`, `FurnaceFuelSlot`), otherwise the item's
/// own limit.
pub fn slot_max(slot: StorageSlot, stack: &Stack) -> u8 {
    match slot {
        StorageSlot::BrewBottle(_) => 1,
        StorageSlot::FurnaceFuel if stack.item == Item::BUCKET => 1,
        _ => stack.max(),
    }
}

/// One player's open storage screen.
pub struct StorageScreen<'a> {
    pub session: &'a mut PlayerSession,
    pub world: &'a mut World,
    pub entities: &'a mut Entities,
    pub storage: Storage,
}

impl StorageScreen<'_> {
    /// How many [`StorageSlot::Container`] slots the storage has (furnaces
    /// and brewing stands use their named slots instead).
    pub fn container_len(&self) -> usize {
        match self.storage {
            Storage::Block(p) if self.world.chest(p).is_some() => self.world.container_slots(p),
            Storage::Vehicle(id) => self.entities.vehicle_slots(id).map_or(0, <[_]>::len),
            Storage::Ender => crate::world::chest::SLOTS,
            Storage::Mod(id) => self.mod_menu(id).map_or(0, OpenMenu::len),
            _ => 0,
        }
    }

    /// The open mod menu, unless its owner has closed it.
    fn mod_menu(&self, id: u32) -> Option<&OpenMenu> {
        self.session.menu.as_ref().filter(|m| m.id() == id && m.is_open())
    }

    /// v1.13 Track 4: whether `slot` is a mod menu's button, the click then
    /// reported to its owner and used up.
    pub fn press(&self, slot: StorageSlot, click: Click, button: u8) -> bool {
        let (StorageSlot::Container(i), Storage::Mod(id)) = (slot, self.storage) else { return false };
        self.mod_menu(id).is_some_and(|m| m.press(i, click, button))
    }

    /// `Slot.mayPickup`: false for a mod menu's locked slots and buttons.
    pub fn may_pickup(&self, slot: StorageSlot) -> bool {
        let (StorageSlot::Container(i), Storage::Mod(id)) = (slot, self.storage) else { return true };
        self.mod_menu(id).and_then(|m| m.rule(i)).is_some_and(Rule::may_pickup)
    }

    /// Every slot of this screen: the storage's, then the inventory's.
    pub fn slots(&self) -> Vec<StorageSlot> {
        let mut out: Vec<StorageSlot> = match self.storage {
            Storage::Furnace(_) => {
                vec![StorageSlot::FurnaceInput, StorageSlot::FurnaceFuel, StorageSlot::FurnaceOutput]
            }
            Storage::Brewing(_) => (0..3)
                .map(StorageSlot::BrewBottle)
                .chain([StorageSlot::BrewIngredient, StorageSlot::BrewFuel])
                .collect(),
            _ => (0..self.container_len()).map(StorageSlot::Container).collect(),
        };
        out.extend((0..SLOTS).map(StorageSlot::Inventory));
        out
    }

    /// The stack in `slot`, if the slot exists on this screen.
    pub fn get(&mut self, slot: StorageSlot) -> Option<Stack> {
        match (slot, self.storage) {
            (StorageSlot::Inventory(i), _) => self.session.inventory.slots.get(i).copied().flatten(),
            (StorageSlot::Container(i), Storage::Block(p)) if i < self.container_len() => {
                if self.session.mode.can_interact() {
                    self.world.read_chest_slot(p, i)
                } else {
                    self.world.may_unlock(p, None, true).then(|| self.world.chest_slot(p, i)).flatten()
                }
            }
            (StorageSlot::Container(i), Storage::Vehicle(id)) => {
                self.entities.vehicle_slots(id).and_then(|s| s.get(i).copied().flatten())
            }
            (StorageSlot::Container(i), Storage::Ender) => self.session.ender.slots.get(i).copied().flatten(),
            (StorageSlot::Container(i), Storage::Mod(id)) => self.mod_menu(id)?.stack(i),
            (StorageSlot::FurnaceInput, Storage::Furnace(p)) => self.world.furnace(p)?.input,
            (StorageSlot::FurnaceFuel, Storage::Furnace(p)) => self.world.furnace(p)?.fuel,
            (StorageSlot::FurnaceOutput, Storage::Furnace(p)) => self.world.furnace(p)?.output,
            (StorageSlot::BrewBottle(i), Storage::Brewing(p)) => {
                self.world.brewing_stand(p)?.bottles.get(i).copied()?
            }
            (StorageSlot::BrewIngredient, Storage::Brewing(p)) => self.world.brewing_stand(p)?.ingredient,
            (StorageSlot::BrewFuel, Storage::Brewing(p)) => self.world.brewing_stand(p)?.fuel,
            _ => None,
        }
    }

    /// Writes `slot` (`Container.setItem`), waking comparators; a new
    /// furnace input restarts its cook as in `AbstractFurnaceBlockEntity.setItem`.
    pub fn set(&mut self, slot: StorageSlot, stack: Option<Stack>) {
        if !self.session.mode.can_interact() {
            return;
        }
        match (slot, self.storage) {
            (StorageSlot::Inventory(i), _) => self.session.inventory.slots[i] = stack,
            (StorageSlot::Container(i), Storage::Block(p)) => {
                self.world.set_chest_slot(p, i, stack);
            }
            (StorageSlot::Container(i), Storage::Vehicle(id)) => {
                if let Some(cell) = self.entities.vehicle_slots_mut(id).and_then(|s| s.get_mut(i)) {
                    *cell = stack;
                }
            }
            (StorageSlot::Container(i), Storage::Ender) => self.session.ender.slots[i] = stack,
            (StorageSlot::Container(i), Storage::Mod(id)) => {
                if let Some(menu) = self.mod_menu(id) {
                    menu.set_stack(i, stack);
                }
            }
            (StorageSlot::FurnaceInput, Storage::Furnace(p)) => {
                if let Some(f) = self.world.furnace_mut(p) {
                    f.set_input(stack);
                }
            }
            (StorageSlot::FurnaceFuel, Storage::Furnace(p)) => {
                if let Some(f) = self.world.furnace_mut(p) {
                    f.fuel = stack;
                }
            }
            (StorageSlot::FurnaceOutput, Storage::Furnace(p)) => {
                if let Some(f) = self.world.furnace_mut(p) {
                    f.output = stack;
                }
            }
            (StorageSlot::BrewBottle(i), Storage::Brewing(p)) => {
                if let Some(b) = self.world.brewing_stand_mut(p) {
                    b.bottles[i] = stack;
                }
            }
            (StorageSlot::BrewIngredient, Storage::Brewing(p)) => {
                if let Some(b) = self.world.brewing_stand_mut(p) {
                    b.ingredient = stack;
                }
            }
            (StorageSlot::BrewFuel, Storage::Brewing(p)) => {
                if let Some(b) = self.world.brewing_stand_mut(p) {
                    b.fuel = stack;
                }
            }
            _ => {}
        }
    }

    /// Whether `slot` exists on this screen.
    pub fn has(&self, slot: StorageSlot) -> bool {
        match (slot, self.storage) {
            (StorageSlot::Inventory(i), _) => i < SLOTS,
            (StorageSlot::Container(i), _) => i < self.container_len(),
            (
                StorageSlot::FurnaceInput | StorageSlot::FurnaceFuel | StorageSlot::FurnaceOutput,
                Storage::Furnace(p),
            ) => self.world.furnace(p).is_some(),
            (StorageSlot::BrewBottle(i), Storage::Brewing(p)) => i < 3 && self.world.brewing_stand(p).is_some(),
            (StorageSlot::BrewIngredient | StorageSlot::BrewFuel, Storage::Brewing(p)) => {
                self.world.brewing_stand(p).is_some()
            }
            _ => false,
        }
    }

    /// `Slot.mayPlace` for `stack` in `slot`.
    pub fn may_place(&self, slot: StorageSlot, stack: &Stack) -> bool {
        if !self.has(slot) {
            return false;
        }
        match (slot, self.storage) {
            (StorageSlot::Container(i), Storage::Vehicle(id)) => self.entities.vehicle_accepts(id, i, stack.item),
            (StorageSlot::Container(i), Storage::Mod(id)) => {
                self.mod_menu(id).and_then(|m| m.rule(i)).is_some_and(Rule::may_place)
            }
            // `ShulkerBoxSlot.mayPlace`; v0.17 Track C1: `CrafterSlot.mayPlace`.
            (StorageSlot::Container(i), Storage::Block(p)) => {
                self.world.container_accepts(p, stack) && !self.world.crafter_slot_disabled(p, i)
            }
            // `FurnaceFuelSlot.mayPlace`: fuel, or an empty bucket.
            (StorageSlot::FurnaceFuel, _) => furnace::burn_time(stack.item).is_some() || stack.item == Item::BUCKET,
            // `FurnaceResultSlot.mayPlace`.
            (StorageSlot::FurnaceOutput, _) => false,
            // `BrewingStandMenu`'s potion, ingredient and fuel slots.
            (StorageSlot::BrewBottle(_), _) => brewing::fits_bottle_slot(stack.item),
            (StorageSlot::BrewIngredient, _) => brewing::is_ingredient(stack.item),
            (StorageSlot::BrewFuel, _) => stack.item == Item::BLAZE_POWDER,
            _ => true,
        }
    }

    /// A left (or right) click on `slot` with the cursor stack (`PICKUP`).
    pub fn click(&mut self, slot: StorageSlot, right: bool) {
        if !self.session.mode.can_interact() {
            return;
        }
        let bottle = self.potion(slot);
        self.click_in(slot, right);
        self.took_potion(slot, bottle);
    }

    /// The potion in a brewing stand's bottle slot (a water bottle counts).
    fn potion(&mut self, slot: StorageSlot) -> Option<Stack> {
        let StorageSlot::BrewBottle(_) = slot else { return None };
        self.get(slot).filter(|s| s.item != Item::GLASS_BOTTLE)
    }

    /// `PotionSlot.onTake`: `BREWED_POTION` when `before` left `slot`.
    fn took_potion(&mut self, slot: StorageSlot, before: Option<Stack>) {
        if before.is_some() && self.get(slot) != before {
            self.session.record(super::events::Trigger::BrewedPotion.fact());
        }
    }

    fn click_in(&mut self, slot: StorageSlot, right: bool) {
        match slot {
            StorageSlot::Inventory(i) if i < SLOTS => self.session.inventory.click(i, right),
            StorageSlot::Inventory(_) => {}
            StorageSlot::Container(i) => self.container_click(i, right),
            StorageSlot::FurnaceInput | StorageSlot::FurnaceFuel | StorageSlot::FurnaceOutput => {
                if let Storage::Furnace(p) = self.storage {
                    self.furnace_click(p, slot, right);
                }
            }
            StorageSlot::BrewBottle(_) | StorageSlot::BrewIngredient | StorageSlot::BrewFuel => {
                if let Storage::Brewing(p) = self.storage {
                    self.brewing_click(p, slot, right);
                }
            }
        }
    }

    fn container_click(&mut self, i: usize, right: bool) {
        if self.press(StorageSlot::Container(i), Click::Pickup, u8::from(right)) {
            return;
        }
        let cursor = &mut self.session.inventory.cursor;
        match self.storage {
            Storage::Vehicle(id) => {
                if cursor.is_none_or(|s| self.entities.vehicle_accepts(id, i, s.item))
                    && let Some(slot) = self.entities.vehicle_slots_mut(id).and_then(|slots| slots.get_mut(i))
                {
                    click_slot(slot, cursor, right);
                }
            }
            Storage::Ender => {
                if let Some(slot) = self.session.ender.slots.get_mut(i) {
                    click_slot(slot, cursor, right);
                }
            }
            Storage::Mod(id) => {
                if let Some(menu) = self.session.menu.as_ref().filter(|m| m.id() == id && m.is_open()) {
                    menu.click(i, cursor, right);
                }
            }
            Storage::Block(pos)
                if i < self.world.container_slots(pos)
                    // v0.16 Track B: `ShulkerBoxSlot.mayPlace`.
                    && cursor.is_none_or(|c| self.world.container_accepts(pos, &c))
                    // v0.17 Track C1: `CrafterSlot.mayPlace`: nothing into a disabled slot.
                    && !self.world.crafter_slot_disabled(pos, i) =>
            {
                self.world.with_chest_slots(pos, |slots| click_slot(&mut slots[i], cursor, right));
            }
            _ => {}
        }
    }

    /// A click on a brewing stand slot: bottles take one potion or glass
    /// bottle each, the ingredient slot only brewing ingredients and the
    /// fuel slot only blaze powder (Java's slot rules).
    fn brewing_click(&mut self, pos: IVec3, slot: StorageSlot, right: bool) {
        let cursor = &mut self.session.inventory.cursor;
        let Some(b) = self.world.brewing_stand_mut(pos) else { return };
        match slot {
            StorageSlot::BrewBottle(i) if i < 3 => {
                let cell = &mut b.bottles[i];
                match cursor {
                    None => *cursor = cell.take(),
                    Some(c) if !brewing::fits_bottle_slot(c.item) => {}
                    Some(c) if cell.is_none() => {
                        // The potion keeps its components (name, contents).
                        *cell = Some(Stack { count: 1, ..*c });
                        c.count -= 1;
                        if c.count == 0 {
                            *cursor = None;
                        }
                    }
                    Some(c) if c.count == 1 => std::mem::swap(cell, cursor),
                    Some(_) => {}
                }
            }
            StorageSlot::BrewIngredient if cursor.is_none_or(|c| brewing::is_ingredient(c.item)) => {
                click_slot(&mut b.ingredient, cursor, right)
            }
            StorageSlot::BrewFuel if cursor.is_none_or(|c| c.item == Item::BLAZE_POWDER) => {
                click_slot(&mut b.fuel, cursor, right)
            }
            _ => {}
        }
    }

    /// A click on a furnace slot. Fuel only takes things that burn; the
    /// output can only be taken from (`FurnaceResultSlot`): all of it, or
    /// half with the right button, onto an empty cursor, or all of it onto
    /// a matching held stack with room for it.
    fn furnace_click(&mut self, pos: IVec3, slot: StorageSlot, right: bool) {
        let cursor = &mut self.session.inventory.cursor;
        let Some(f) = self.world.furnace_mut(pos) else { return };
        let before = f.output;
        match slot {
            StorageSlot::FurnaceInput => f.click_input(cursor, right),
            StorageSlot::FurnaceFuel => match cursor {
                // `FurnaceFuelSlot.mayPlace` takes an empty bucket, one at a
                // time (`getMaxStackSize`), into an empty fuel slot.
                Some(c) if c.item == Item::BUCKET => {
                    if f.fuel.is_none() {
                        f.fuel = c.with_count(1);
                        c.count -= 1;
                        if c.count == 0 {
                            *cursor = None;
                        }
                    } else if c.count == 1 && f.fuel.is_some_and(|s| !s.stacks_with(c)) {
                        // The pickup swap: one bucket fits the slot's cap of one.
                        std::mem::swap(&mut f.fuel, cursor);
                    }
                }
                _ if cursor.is_none_or(|c| furnace::burn_time(c.item).is_some()) => {
                    click_slot(&mut f.fuel, cursor, right)
                }
                _ => {}
            },
            StorageSlot::FurnaceOutput => match (cursor.as_mut(), f.output) {
                (None, Some(out)) => {
                    let n = if right { out.count.div_ceil(2) } else { out.count };
                    *cursor = out.with_count(n);
                    f.output = out.with_count(out.count - n);
                }
                (Some(c), Some(out)) if c.stacks_with(&out) && c.count as u16 + out.count as u16 <= c.max() as u16 => {
                    c.count += out.count;
                    f.output = None;
                }
                _ => {}
            },
            _ => {}
        }
        self.award_furnace_xp(pos, before);
    }

    /// Taking any smelted items (the output held `before`) releases
    /// all the experience the furnace stored, as orbs at the player, like
    /// Java's result slot.
    pub fn award_furnace_xp(&mut self, pos: IVec3, before: Option<Stack>) {
        let entities = &mut *self.entities;
        let Some(furnace) = self.world.furnace_mut(pos) else { return };
        // v0.18 Track 5: the same take teaches the recipes the tally holds.
        let (kind, used) = (furnace.kind, furnace.recipes_used.clone());
        let left = furnace.output.map_or(0, |s| s.count);
        let count = before.map_or(0, |s| s.count);
        let Some(awards) = furnace.take_output_awards(count, || entities.roll()) else {
            return;
        };
        if let Some(made) = before {
            self.session.record(PlayerEvent::Crafted(made.item, u32::from(count.saturating_sub(left))));
        }
        self.session.recipe_book.cooked_tally(kind, &used);
        // v1.0 second gap round R15: one `ExperienceOrb.award` per recipe.
        for xp in awards {
            self.entities.spawn_xp(self.session.player.pos, xp);
        }
    }

    /// Shift-click (`QUICK_MOVE`): the whole stack in `slot` moves to the
    /// other side, as each menu's `quickMoveStack` does.
    pub fn quick_move(&mut self, slot: StorageSlot) {
        if !self.session.mode.can_interact()
            || !self.has(slot)
            || self.press(slot, Click::QuickMove, 0)
            || !self.may_pickup(slot)
        {
            return;
        }
        let Some(stack) = self.get(slot) else { return };
        if let StorageSlot::Inventory(i) = slot {
            self.session.inventory.slots[i] = None;
            let left = self.move_from_inventory(i, stack);
            self.session.inventory.slots[i] = left;
            return;
        }
        // `AbstractFurnaceMenu` moves its input and fuel forwards; every
        // other storage slot goes back to the player backwards.
        let order = match slot {
            StorageSlot::FurnaceInput | StorageSlot::FurnaceFuel => &TO_PLAYER_FORWARDS,
            _ => &TO_PLAYER,
        };
        let bottle = self.potion(slot);
        let left = move_into(stack, &mut self.session.inventory.slots, order);
        self.set(slot, left);
        self.took_potion(slot, bottle);
        if let (StorageSlot::FurnaceOutput, Storage::Furnace(p)) = (slot, self.storage) {
            // The helper compares the restored output with its original
            // count and drains stored XP once, even for a partial move.
            self.award_furnace_xp(p, Some(stack));
        }
    }

    /// Where a shift-clicked inventory stack goes. Returns what didn't move.
    pub fn move_from_inventory(&mut self, from: usize, stack: Stack) -> Option<Stack> {
        match self.quick_move_in(stack) {
            Some(left) => left,
            None => between_sections(&mut self.session.inventory, from, stack),
        }
    }

    /// The storage's part of a shift-click from the inventory: `Some` with
    /// what is left when the storage handled it (even if nothing fitted),
    /// `None` when the stack moves between the hotbar and the main grid
    /// instead.
    pub fn quick_move_in(&mut self, stack: Stack) -> Option<Option<Stack>> {
        if !self.session.mode.can_interact() {
            return Some(Some(stack));
        }
        match self.storage {
            Storage::Vehicle(id) => {
                if self.entities.vehicle_slots(id).is_none() {
                    return Some(Some(stack));
                }
                let left = self.entities.insert_vehicle(id, stack);
                // `AbstractMountInventoryMenu.quickMoveStack`: a stack no
                // mount slot takes moves between the hotbar and the main
                // grid instead (v1.0 gap Track 3); cart and boat chests
                // (`ChestMenu`) leave it where it was.
                if id & crate::entity::mounts::MOB_VEHICLE != 0 && left == Some(stack) {
                    return None;
                }
                Some(left)
            }
            Storage::Ender => {
                let order: Vec<usize> = (0..crate::world::chest::SLOTS).collect();
                Some(move_into(stack, &mut self.session.ender.slots, &order))
            }
            // `ChestMenu.quickMoveStack`: what doesn't fit stays put.
            Storage::Mod(id) => Some(self.mod_menu(id).map_or(Some(stack), |m| m.insert(stack))),
            Storage::Block(p) => {
                // v0.16 Track B: a shulker box doesn't move into a shulker box.
                if !self.world.container_accepts(p, &stack) {
                    return Some(Some(stack));
                }
                // v0.17 Track C1: a crafter's disabled slots take nothing (`CrafterSlot.mayPlace`).
                let order: Vec<usize> =
                    (0..self.world.container_slots(p)).filter(|&i| !self.world.crafter_slot_disabled(p, i)).collect();
                Some(self.world.with_chest_slots(p, |slots| move_into(stack, slots, &order)).unwrap_or(Some(stack)))
            }
            Storage::Furnace(p) => {
                // `AbstractFurnaceMenu.quickMoveStack`: smeltables to the
                // input, else fuel to the fuel slot, else between the
                // hotbar and the main grid.
                let smeltable = self.world.furnace(p).is_some_and(|f| f.kind.smelt(stack.item).is_some());
                let fuel = furnace::burn_time(stack.item).is_some();
                let f = self.world.furnace_mut(p)?;
                if smeltable {
                    // Into an empty input slot Java calls `setItem` (a fresh
                    // cook); merging into the same item keeps progress.
                    let mut cell = f.input;
                    let left = move_into(stack, std::slice::from_mut(&mut cell), &[0]);
                    if f.input.is_none() {
                        f.set_input(cell);
                    } else {
                        f.input = cell;
                    }
                    return Some(left);
                }
                fuel.then(|| move_into(stack, std::slice::from_mut(&mut f.fuel), &[0]))
            }
            Storage::Brewing(p) => {
                // `BrewingStandMenu.quickMoveStack`: blaze powder fills the
                // fuel slot and stops there; only when the fuel slot takes
                // none does it try the ingredient slot. Other ingredients go
                // to theirs, potions and bottles one into each empty bottle
                // slot. An ingredient or bottle that doesn't fit stays put.
                let b = self.world.brewing_stand_mut(p)?;
                let mut stack = stack;
                if stack.item == Item::BLAZE_POWDER {
                    let left = move_into(stack, std::slice::from_mut(&mut b.fuel), &[0]);
                    if left != Some(stack) {
                        return Some(left);
                    }
                }
                if brewing::is_ingredient(stack.item) {
                    return Some(move_into(stack, std::slice::from_mut(&mut b.ingredient), &[0]));
                }
                if brewing::fits_bottle_slot(stack.item) {
                    for cell in b.bottles.iter_mut().filter(|c| c.is_none()) {
                        *cell = Some(Stack { count: 1, ..stack });
                        stack.count -= 1;
                        if stack.count == 0 {
                            return Some(None);
                        }
                    }
                    return Some(Some(stack));
                }
                None
            }
        }
    }

    /// The number key `hotbar` (0..9) over `slot` (`SWAP`): the hotbar
    /// stack and the slot's trade places, as far as the slot allows.
    pub fn swap(&mut self, slot: StorageSlot, hotbar: usize) {
        if !self.session.mode.can_interact()
            || hotbar >= HOTBAR_SLOTS
            || !self.has(slot)
            || slot == StorageSlot::Inventory(hotbar)
            || self.press(slot, Click::Swap, hotbar as u8)
            || !self.may_pickup(slot)
        {
            return;
        }
        let source = self.session.inventory.slots[hotbar];
        let target = self.get(slot);
        let bottle = self.potion(slot);
        let output = match (slot, self.storage) {
            (StorageSlot::FurnaceOutput, Storage::Furnace(p)) => Some((p, target)),
            _ => None,
        };
        match (source, target) {
            (None, None) => return,
            (None, Some(t)) => {
                self.session.inventory.slots[hotbar] = Some(t);
                self.set(slot, None);
            }
            (Some(s), None) => {
                if !self.may_place(slot, &s) {
                    return;
                }
                let max = slot_max(slot, &s);
                if s.count > max {
                    self.set(slot, s.with_count(max));
                    self.session.inventory.slots[hotbar] = s.with_count(s.count - max);
                } else {
                    self.session.inventory.slots[hotbar] = None;
                    self.set(slot, Some(s));
                }
            }
            (Some(s), Some(t)) => {
                if !self.may_place(slot, &s) {
                    return;
                }
                let max = slot_max(slot, &s);
                if s.count > max {
                    // The slot takes what it can; the stack it held goes
                    // back into the inventory, or is dropped.
                    self.set(slot, s.with_count(max));
                    self.session.inventory.slots[hotbar] = s.with_count(s.count - max);
                    let left = self.session.inventory.add_stack(t);
                    if left > 0 {
                        toss(self.session, self.entities, Stack { count: left, ..t });
                    }
                } else {
                    self.session.inventory.slots[hotbar] = Some(t);
                    self.set(slot, Some(s));
                }
            }
        }
        self.took_potion(slot, bottle);
        if let Some((p, before)) = output {
            self.award_furnace_xp(p, before);
        }
    }

    /// The drop key over `slot` (`THROW`), with nothing held: one item, or
    /// the whole stack. Returns what was thrown.
    pub fn throw(&mut self, slot: StorageSlot, whole: bool) -> Option<Stack> {
        if !self.session.mode.can_interact() || self.session.inventory.cursor.is_some() || !self.has(slot) {
            return None;
        }
        if self.press(slot, Click::Throw, u8::from(whole)) || !self.may_pickup(slot) {
            return None;
        }
        let stack = self.get(slot)?;
        let bottle = self.potion(slot);
        let count = if whole { stack.count } else { 1 };
        if self.session.refuses_drop(Stack { count, ..stack }) {
            return None;
        }
        self.set(slot, stack.with_count(stack.count - count));
        self.took_potion(slot, bottle);
        let thrown = Stack { count, ..stack };
        toss(self.session, self.entities, thrown);
        if let (StorageSlot::FurnaceOutput, Storage::Furnace(p)) = (slot, self.storage) {
            self.award_furnace_xp(p, Some(stack));
        }
        Some(thrown)
    }
}
