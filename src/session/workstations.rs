//! Player-owned workstation transactions. A screen supplies the session's
//! work slots. A one-shot command targets the station and names inventory
//! slots instead. Both make the result from live inputs and must be able to
//! deliver all of it before paying, awarding experience or wearing a block.

mod trading;

use super::PlayerSession;
use super::events::PlayerEvent;
use super::storage::{TO_PLAYER, TO_PLAYER_FORWARDS};
use crate::enchant::{self, AnvilResult};
use crate::entity::Entities;
use crate::inventory::{HOTBAR_SLOTS, SLOT_ORDER, SLOTS, Stack, move_into};
use crate::item::Item;
use crate::world::{World, block::Block};
use crate::{grindstone, smithing};
use glam::{DVec3, IVec3};

/// An open item combiner or grindstone, including the cell it was opened at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workstation {
    Anvil(IVec3),
    Grindstone(IVec3),
    Smithing(IVec3),
}

/// Where a screen take must put the whole output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    Cursor,
    QuickMove,
}

/// Feedback for the adapter, only after a successful take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkEvent {
    Anvil { pos: IVec3, broke: bool },
    Grindstone(IVec3),
    Smithing(IVec3),
}

pub(crate) enum HeldWork<'a> {
    Combine(usize),
    Rename(&'a str),
    Grind(Option<usize>),
    Smith,
}

type Inputs = [Option<Stack>; 3];
type Slots = [Option<Stack>; SLOTS];

/// Inventory sources may coincide for a pack recipe with overlapping
/// ingredients. Each use must be covered by a distinct item in the stack.
enum Source {
    Menu(Take),
    Inventory { selected: usize, slots: [Option<usize>; 3] },
}

fn valid(stack: &Stack) -> bool {
    (1..=stack.max()).contains(&stack.count)
}

impl Take {
    /// Stage a complete take. A failed partial merge is discarded with the
    /// scratch slots. The cursor is never used as extra inventory space.
    fn place(self, result: Stack, slots: &mut Slots, cursor: &mut Option<Stack>) -> Result<(), &'static str> {
        if !valid(&result) {
            return Err("invalid workstation result");
        }
        let left = match self {
            Self::Cursor => move_into(result, std::slice::from_mut(cursor), &[0]),
            Self::QuickMove => move_into(result, slots, &TO_PLAYER),
        };
        if left.is_some() {
            return Err("no room for the whole result");
        }
        Ok(())
    }
}

/// One-shot commands put a result in ordinary inventory order when it
/// doesn't replace the held item.
fn give_result(result: Stack, slots: &mut Slots) -> Result<(), &'static str> {
    if !valid(&result) || move_into(result, slots, &SLOT_ORDER).is_some() {
        return Err("inventory full");
    }
    Ok(())
}

impl Workstation {
    /// A click on an already open menu uses the buffered screen range,
    /// even if the player is no longer looking at the block.
    pub fn check(self, player: &PlayerSession, world: &World) -> Result<(), &'static str> {
        player.check_work_action()?;
        let (pos, accepts, error): (_, fn(Block) -> bool, _) = match self {
            Self::Anvil(p) => (p, Block::in_anvil_tag, "target is not an anvil"),
            Self::Grindstone(p) => (p, |b| b.base() == Block::GRINDSTONE, "target is not a grindstone"),
            Self::Smithing(p) => (p, |b| b == Block::SMITHING_TABLE, "target is not a smithing table"),
        };
        if !player.can_keep_using_block(pos) || !world.get_block(pos).is_some_and(accepts) {
            return Err(error);
        }
        Ok(())
    }

    /// The same slot predicates apply to a click, drag, swap and quick move.
    pub fn accepts(self, i: usize, stack: &Stack) -> bool {
        valid(stack)
            && match self {
                Self::Anvil(_) => i < 2,
                Self::Grindstone(_) => i < 2 && grindstone::accepts_stack(stack),
                Self::Smithing(_) => match i {
                    0 => smithing::is_template(stack.item),
                    1 => smithing::is_base(stack.item),
                    2 => smithing::is_addition(stack.item),
                    _ => false,
                },
            }
    }

    /// Before the survival cost and level checks, so the menu can show
    /// the price of an unaffordable repair.
    fn repair(self, [left, right, _]: Inputs, name: Option<&str>, creative: bool) -> Option<AnvilResult> {
        match self {
            Self::Anvil(_) => enchant::anvil_menu(left?, right, name, creative),
            Self::Grindstone(_) => grindstone::result(left, right),
            Self::Smithing(_) => None,
        }
    }
}

impl PlayerSession {
    fn check_work_action(&self) -> Result<(), &'static str> {
        if !self.mode.can_interact() || self.vitals.is_dead() || self.sleeping.is_some() {
            return Err("cannot use a workstation now");
        }
        Ok(())
    }

    pub fn repair_preview(&self, station: Workstation) -> Option<(AnvilResult, bool)> {
        let creative = self.mode.is_creative();
        let result = station.repair(self.work, self.anvil_name(), creative)?;
        Some((result, !creative && result.cost >= enchant::TOO_EXPENSIVE))
    }

    pub fn smithing_preview(&self) -> Option<Stack> {
        let [template, base, addition] = self.work;
        smithing::result(template, base, addition).map(|(stack, _)| stack)
    }

    /// The name belongs to this instance of the left input. Clearing it
    /// now also covers removing and reinserting an identical stack between
    /// two screen updates.
    pub fn set_work_input(&mut self, i: usize, stack: Option<Stack>) {
        if i == 0 && self.work[0] != stack {
            self.clear_anvil_name();
        }
        if let Some(slot) = self.work.get_mut(i) {
            *slot = stack;
        }
    }

    pub fn click_work_input(&mut self, station: Workstation, i: usize, right: bool) {
        if i >= 2 && !matches!(station, Workstation::Smithing(_))
            || self.inventory.cursor.is_some_and(|s| !station.accepts(i, &s))
        {
            return;
        }
        let Some(mut input) = self.work.get(i).copied() else { return };
        crate::inventory::click_slot(&mut input, &mut self.inventory.cursor, right);
        self.set_work_input(i, input);
    }

    /// ItemCombinerMenu and GrindstoneMenu return inputs forwards and
    /// results backwards through the menu's player slots.
    pub fn return_work_input(&mut self, i: usize) {
        if let Some(Some(stack)) = self.work.get(i).copied() {
            let left = move_into(stack, &mut self.inventory.slots, &TO_PLAYER_FORWARDS);
            self.set_work_input(i, left);
        }
    }

    /// Shift-click from the inventory. Smithing chooses the first vacant
    /// matching slot. Both repair inputs accept the same kind of stack.
    pub fn move_into_work(&mut self, station: Workstation, stack: Stack) -> Option<Stack> {
        if let Workstation::Smithing(_) = station {
            let i = (0..3).find(|&i| self.work[i].is_none() && station.accepts(i, &stack));
            let Some(i) = i else { return Some(stack) };
            return move_into(stack, &mut self.work, &[i]);
        }
        if !station.accepts(0, &stack) {
            return Some(stack);
        }
        let mut inputs = [self.work[0], self.work[1]];
        let left = move_into(stack, &mut inputs, &[0, 1]);
        self.set_work_input(0, inputs[0]);
        self.work[1] = inputs[1];
        left
    }

    /// An ordinary or shift click on a result. Never accept an output or
    /// a price from a preview, including one sent by a remote player.
    pub fn take_work_result(
        &mut self,
        station: Workstation,
        take: Take,
        world: &mut World,
        entities: &mut Entities,
    ) -> Result<WorkEvent, String> {
        station.check(self, world)?;
        if let Workstation::Smithing(pos) = station {
            let [template, Some(base), addition] = self.work else { return Err("missing smithing base".into()) };
            let result = smithing::result(template, Some(base), addition).ok_or("those don't smith")?;
            let item = result.0.item;
            self.finish_smithing(self.work, result, Source::Menu(take))?;
            // Quick moves repeat while the same item is offered. Only
            // pack recipes have a stackable base. Each take spends one.
            if take == Take::QuickMove {
                for _ in 1..base.count {
                    let [t, b, a] = self.work;
                    let Some(next) = smithing::result(t, b, a) else { break };
                    if next.0.item != item || self.finish_smithing(self.work, next, Source::Menu(take)).is_err() {
                        break;
                    }
                }
            }
            return Ok(WorkEvent::Smithing(pos));
        }
        let (result, _) = self.repair_preview(station).ok_or("those don't combine")?;
        self.finish_repair(station, self.work, result, Source::Menu(take), world, entities)
    }

    /// A command must actually aim at the block within interaction reach.
    /// It never borrows a menu's inputs, selected offer or name field.
    pub(crate) fn work_held(
        &mut self,
        action: HeldWork<'_>,
        selected: usize,
        world: &mut World,
        entities: &mut Entities,
    ) -> Result<(), String> {
        use HeldWork::*;
        let pos = self.block_target_with(world, selected).map(|(p, _)| p);
        if let Some(at) = pos {
            self.check_spawn(at)?;
        }
        let station = match action {
            Combine(_) | Rename(_) => Workstation::Anvil(pos.ok_or("no anvil within reach")?),
            Grind(_) => Workstation::Grindstone(pos.ok_or("no grindstone within reach")?),
            Smith => Workstation::Smithing(pos.ok_or("no smithing table within reach")?),
        };
        station.check(self, world)?;
        let hotbar = |slot: usize| {
            if slot >= HOTBAR_SLOTS {
                return Err("hotbar slot out of range");
            }
            self.inventory.slots[slot].ok_or("empty hotbar slot")
        };
        let left = hotbar(selected)?;
        if matches!(station, Workstation::Smithing(_)) {
            return self.smith_held(selected, left);
        }
        let second = match action {
            Combine(i) => Some(i),
            Grind(i) => i,
            _ => None,
        };
        if second == Some(selected) {
            return Err("pick a different slot for the second item".into());
        }
        let name = match action {
            Rename(name) => Some(enchant::valid_anvil_name(name).ok_or("name too long")?),
            _ => None,
        };
        let inputs = [Some(left), second.map(hotbar).transpose()?, None];
        let result = station
            .repair(inputs, name.as_deref(), self.mode.is_creative())
            .ok_or(if matches!(action, Grind(_)) { "those don't grind" } else { "those don't combine" })?;
        let source = Source::Inventory { selected, slots: [Some(selected), second, None] };
        self.finish_repair(station, inputs, result, source, world, entities)?;
        Ok(())
    }

    fn finish_repair(
        &mut self,
        station: Workstation,
        inputs: Inputs,
        result: AnvilResult,
        source: Source,
        world: &mut World,
        entities: &mut Entities,
    ) -> Result<WorkEvent, String> {
        let survival = self.mode.is_survival();
        if survival && result.cost >= enchant::TOO_EXPENSIVE {
            return Err("too expensive".into());
        }
        if survival && self.vitals.xp.level < result.cost {
            return Err(format!("needs level {}", result.cost));
        }
        let mut spent = inputs.map(|s| s.map_or(0, |s| s.count));
        spent[2] = 0;
        if let Some(n) = result.uses {
            spent[1] = n;
        }
        self.commit_work(source, inputs, spent, result.output)?;
        match station {
            Workstation::Anvil(pos) => {
                if survival {
                    self.vitals.xp.add_levels(-i64::from(result.cost));
                }
                let broke = survival && enchant::wear_anvil(world, pos) == Some(true);
                Ok(WorkEvent::Anvil { pos, broke })
            }
            Workstation::Grindstone(pos) => {
                let xp = grindstone::xp(inputs[0], inputs[1], enchant::roll());
                entities.spawn_xp(pos.as_dvec3() + DVec3::splat(0.5), xp);
                Ok(WorkEvent::Grindstone(pos))
            }
            Workstation::Smithing(_) => unreachable!("only repair stations have a repair result"),
        }
    }

    /// Prefer a matching filled slot to an empty one. Either or both
    /// outside slots can be absent in a pack's smithing transform.
    fn smith_held(&mut self, selected: usize, base: Stack) -> Result<(), String> {
        let slots = &self.inventory.slots;
        let candidates = |accepts: fn(Item) -> bool| {
            slots
                .iter()
                .enumerate()
                .filter_map(move |(i, stack)| stack.filter(|s| accepts(s.item)).map(|s| Some((i, s))))
                .chain(std::iter::once(None))
        };
        for template in candidates(smithing::is_template) {
            for addition in candidates(smithing::is_addition) {
                let picks = [template, Some((selected, base)), addition];
                let sources = picks.map(|s| s.map(|(i, _)| i));
                if picks
                    .into_iter()
                    .flatten()
                    .any(|(i, s)| sources.iter().filter(|&&slot| slot == Some(i)).count() > usize::from(s.count))
                {
                    continue;
                }
                let inputs = picks.map(|s| s.map(|(_, stack)| stack));
                if let Some(result) = smithing::result(inputs[0], inputs[1], inputs[2]) {
                    let source = Source::Inventory { selected, slots: sources };
                    return self.finish_smithing(inputs, result, source);
                }
            }
        }
        Err("no template and addition in the inventory fit the selected item".into())
    }

    fn finish_smithing(
        &mut self,
        inputs: Inputs,
        (result, pack): (Stack, Option<String>),
        source: Source,
    ) -> Result<(), String> {
        self.commit_work(source, inputs, inputs.map(|s| u8::from(s.is_some())), result)?;
        self.smithed(result, pack, inputs);
        self.record(PlayerEvent::Crafted(result.item, u32::from(result.count)));
        Ok(())
    }

    /// Spend and place on copies. Even if just one item doesn't fit, leave
    /// the cursor, inputs and inventory unchanged. The selected slot takes
    /// a command result when it was emptied by the operation.
    fn commit_work(
        &mut self,
        source: Source,
        inputs: Inputs,
        spent: [u8; 3],
        result: Stack,
    ) -> Result<(), &'static str> {
        if inputs.iter().flatten().any(|s| !valid(s)) || !valid(&result) {
            return Err("invalid workstation stack");
        }
        let mut inventory = self.inventory.slots;
        let mut cursor = self.inventory.cursor;
        let mut work = self.work;
        for (i, n) in spent.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            let slot = match source {
                Source::Menu(_) => &mut work[i],
                Source::Inventory { slots, .. } => &mut inventory[slots[i].ok_or("missing input")?],
            };
            let stack = slot.ok_or("missing input")?;
            *slot = stack.with_count(stack.count.checked_sub(n).ok_or("missing input")?);
        }
        match source {
            Source::Menu(take) => {
                take.place(result, &mut inventory, &mut cursor)?;
                if work[0] != self.work[0] {
                    self.clear_anvil_name();
                }
                self.work = work;
            }
            Source::Inventory { selected, .. } if inventory[selected].is_none() => inventory[selected] = Some(result),
            Source::Inventory { .. } => give_result(result, &mut inventory)?,
        }
        self.inventory.slots = inventory;
        self.inventory.cursor = cursor;
        Ok(())
    }
}
