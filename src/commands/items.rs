//! v1.6 Track 3: `/item` (`ItemCommands`, `BlockItemAccessor`,
//! `EntityItemAccessor`): `replace`, `fill` and `override` a holder's slots
//! with an item or another holder's items, or `modify` them with an item
//! modifier. Also the slots of the game's holders by Java's slot numbers
//! (`SlotProvider.getSlot`), which `/loot replace` shares.

use glam::IVec3;

use super::reader::{Parse, Position, Reader};
use super::selector::{ENTITIES, Selector};
use super::{Server, Source, Target};
use crate::entity::equipment::Slot;
use crate::entity::passing::Passing;
use crate::entity::targets::Key;
use crate::inventory::Stack;
use crate::loot_data::condition::Input;
use crate::loot_data::slot::{
    self, ItemProvider, Selector as SlotSelector, SlotAccess, SlotHolder, SlotRef, SlotSource, Slots, equipment_slot,
};
use crate::loot_data::{Function, ResourceOrId, Who};

/// `ItemAccessor`'s two kinds: a container block or entities.
#[derive(Clone, Debug)]
pub enum Holder {
    Block(Position),
    Entity(Selector),
}

/// A `ResourceOrIdArgument`: a registry id, resolved when the command runs,
/// or an inline value, decoded as it is read.
#[derive(Clone, Debug, PartialEq)]
pub enum ArgOf<T> {
    Id(String),
    Inline(T),
}

/// `SlotSourceArgument.Result`: the source and the name errors give it (a
/// slot range's name or a registry id; none for an inline source).
#[derive(Clone, Debug, PartialEq)]
pub struct SlotArg {
    pub name: Option<String>,
    pub source: ArgOf<SlotSource>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Replace,
    Fill,
    Override,
}

#[derive(Clone, Debug)]
pub enum Items {
    /// `with <item> [<count>]`.
    With(Stack),
    /// `from <holder> <sourceSlots> [<modifier>]`.
    From(Box<(Holder, SlotArg, Option<ArgOf<Function>>)>),
}

#[derive(Clone, Debug)]
pub enum ItemCmd {
    Set { mode: Mode, target: Holder, slots: SlotArg, items: Items },
    Modify { target: Holder, slots: SlotArg, modifier: Box<ArgOf<Function>> },
}

pub fn parse(r: &mut Reader) -> Parse<ItemCmd> {
    r.space()?;
    let word = r.literal(&["fill", "modify", "override", "replace"])?;
    r.space()?;
    let target = holder(r)?;
    r.space()?;
    let slots = slot_arg(r)?;
    r.space()?;
    if word == "modify" {
        return Ok(ItemCmd::Modify { target, slots, modifier: Box::new(modifier_arg(r)?) });
    }
    let mode = match word {
        "fill" => Mode::Fill,
        "override" => Mode::Override,
        _ => Mode::Replace,
    };
    let items = if r.literal(&["from", "with"])? == "with" {
        r.space()?;
        let mut stack = super::parse::item(r)?;
        stack.count = if r.more()? { r.int(1, 99)? as u8 } else { 1 };
        Items::With(stack)
    } else {
        r.space()?;
        let from = holder(r)?;
        r.space()?;
        let source = slot_arg(r)?;
        let modifier = if r.more()? { Some(modifier_arg(r)?) } else { None };
        Items::From(Box::new((from, source, modifier)))
    };
    Ok(ItemCmd::Set { mode, target, slots, items })
}

/// `block <pos>` or `entity <targets>`.
pub(super) fn holder(r: &mut Reader) -> Parse<Holder> {
    if r.literal(&["block", "entity"])? == "block" {
        r.space()?;
        Ok(Holder::Block(Position::parse(r, false, true)?))
    } else {
        r.space()?;
        Ok(Holder::Entity(Selector::parse(r, ENTITIES)?))
    }
}

/// `SlotSourceArgument`: a slot range's name, else a slot source by id or
/// inline.
pub(super) fn slot_arg(r: &mut Reader) -> Parse<SlotArg> {
    let start = r.at;
    if r.offers(start) {
        r.suggest(start, slot::names());
    }
    let word = r.rest().split(char::is_whitespace).next().unwrap_or("");
    if let Some(slots) = slot::range(word) {
        r.at += word.len();
        let name = word.to_string();
        return Ok(SlotArg {
            name: Some(name.clone()),
            source: ArgOf::Inline(SlotSource::Range(SlotHolder::Container, name, slots)),
        });
    }
    match resource_or_id(r, SlotSource::parse)? {
        ArgOf::Id(id) => Ok(SlotArg { name: Some(id.clone()), source: ArgOf::Id(id) }),
        inline => Ok(SlotArg { name: None, source: inline }),
    }
}

pub(super) fn modifier_arg(r: &mut Reader) -> Parse<ArgOf<Function>> {
    resource_or_id(r, |v| Input::Nbt.modifier(v))
}

/// `ResourceOrIdArgument.parse`: an id, or SNBT decoded by `decode`.
pub(super) fn resource_or_id<T>(
    r: &mut Reader,
    decode: impl Fn(&serde_json::Value) -> Result<T, String>,
) -> Parse<ArgOf<T>> {
    let start = r.at;
    if r.done() {
        return r.incomplete();
    }
    match ResourceOrId::read(r.rest()) {
        Ok((ResourceOrId::Id(id), used)) => {
            r.at += used;
            Ok(ArgOf::Id(id))
        }
        Ok((ResourceOrId::Inline(v), used)) => match decode(&v) {
            Ok(t) => {
                r.at += used;
                Ok(ArgOf::Inline(t))
            }
            Err(e) => r.error_at(start, format!("Failed to parse structure: {e}")),
        },
        Err(e) => r.error_at(start, e),
    }
}

/// Who holds a slot, as the server reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Owner {
    Block(usize, IVec3),
    Entity(Target),
}

/// `createEquipmentSlotAccess`: every slot but the head and hands takes
/// only what is worn there (`getEquipmentSlotForItem`).
fn fits(slot: Slot, stack: Option<&Stack>) -> bool {
    match (slot, stack) {
        (Slot::Head | Slot::MainHand | Slot::OffHand, _) | (_, None) => true,
        (_, Some(s)) => crate::world::dispensing::equippable_of(s).map_or(Slot::MainHand, |e| e.slot) == slot,
    }
}

/// A player's armor index (`Inventory.armor` is head first).
fn armor_index(slot: Slot) -> Option<usize> {
    Some(match slot {
        Slot::Head => 0,
        Slot::Chest => 1,
        Slot::Legs => 2,
        Slot::Feet => 3,
        _ => return None,
    })
}

/// What `/item` does with each holder's chosen slots.
type Visit<'v, 'a> = dyn FnMut(&mut Server<'a>, Owner, &Slots, Option<Target>) + 'v;

impl<'a> Server<'a> {
    /// Whether a container block is at `p` (`getBlockEntity(pos) instanceof
    /// Container`), and its size.
    pub(super) fn container_size(&self, level: usize, p: IVec3) -> Option<usize> {
        let world = &*self.levels[level].world;
        let block = world.get_block(p)?;
        (world.chest(p).is_some() && crate::world::chest::is_chest(block))
            .then(|| crate::world::chest::block_slots(block))
    }

    /// `SlotProvider.getSlot` on an entity. Checking a block's slot
    /// numbers uses only its size, without reading any inventory.
    pub(super) fn entity_slot(&self, target: Target, i: i32) -> Option<Option<Stack>> {
        match target {
            Target::Player(n) => {
                let p = &self.players[n];
                let inv = &p.session.inventory;
                match i {
                    0..=35 => Some(inv.slots[i as usize]),
                    200..=226 => Some(p.session.ender.slots[(i - 200) as usize]),
                    499 => Some(inv.cursor),
                    98 => Some(inv.slots[p.selected]),
                    99 => Some(inv.offhand),
                    _ => Some(inv.armor[armor_index(equipment_slot(i)?)?]),
                }
            }
            Target::Entity(l, Key::Mob(m)) => {
                let slot = equipment_slot(i)?;
                Some(self.levels[l].entities.mobs.get(m)?.worn(slot).copied())
            }
            Target::Entity(l, Key::Item(n)) if i == 0 => {
                let item = self.levels[l].entities.items.get(n)?;
                Some(Some(item.stack).filter(|s| s.count > 0))
            }
            Target::Entity(l, Key::Display(n)) if i == 0 => self.levels[l].entities.displays.get(n)?.slot(),
            Target::Entity(l, Key::Arrow(n)) if i == 0 => {
                Some(Some(self.levels[l].entities.arrows.get(n)?.pickup_stack()))
            }
            Target::Entity(l, Key::Trident(n)) if i == 0 => Some(Some(self.levels[l].entities.tridents.get(n)?.stack)),
            Target::Entity(l, Key::Passing(Passing::Fireball(n))) if i == 0 => {
                Some(Some(self.levels[l].entities.fireballs.get(n)?.shown()))
            }
            Target::Entity(l, Key::Cart(n)) => {
                let cart = self.levels[l].entities.minecarts.get(n)?;
                cart.slots[..cart.slot_count()].get(i as usize).copied()
            }
            Target::Entity(l, Key::Decor(n)) => {
                use crate::entity::decor::Kind;
                let d = self.levels[l].entities.decor.get(n)?;
                match d.kind {
                    Kind::Frame { .. } if i == 0 => Some(d.item),
                    Kind::Stand | Kind::Mannequin => match i {
                        98 | 99 => Some(d.settings().hands[(i - 98) as usize]),
                        _ => Some(d.armor[armor_index(equipment_slot(i)?)?]),
                    },
                    _ => None,
                }
            }
            Target::Entity(..) => None,
        }
    }

    pub(super) fn slot_exists(&self, owner: Owner, i: i32) -> bool {
        match owner {
            Owner::Block(level, p) => self.container_size(level, p).is_some_and(|n| (0..n as i32).contains(&i)),
            Owner::Entity(target) => self.entity_slot(target, i).is_some(),
        }
    }

    /// `SlotAccess.set`: whether the slot took the stack.
    pub(super) fn slot_set(&mut self, owner: Owner, i: i32, stack: Option<Stack>) -> bool {
        let stack = stack.filter(|s| s.count > 0);
        // v1.13: a mod pays for each copy.
        if let Some(s) = &stack
            && self.mod_pays(|| super::run::stack_work(s)).is_err()
        {
            return false;
        }
        match owner {
            Owner::Block(level, p) => {
                let Some(index) = usize::try_from(i).ok() else { return false };
                self.levels[level].world.set_block_chest_slot(p, index, stack)
            }
            Owner::Entity(Target::Player(n)) => {
                let selected = self.players[n].selected;
                let session = &mut *self.players[n].session;
                let inv = &mut session.inventory;
                match i {
                    0..=35 => inv.slots[i as usize] = stack,
                    200..=226 => session.ender.slots[(i - 200) as usize] = stack,
                    499 => inv.cursor = stack,
                    98 => inv.slots[selected] = stack,
                    99 => inv.offhand = stack,
                    _ => {
                        let Some(slot) = equipment_slot(i) else { return false };
                        let Some(index) = armor_index(slot) else { return false };
                        if !fits(slot, stack.as_ref()) {
                            return false;
                        }
                        inv.armor[index] = stack;
                    }
                }
                true
            }
            Owner::Entity(Target::Entity(l, Key::Mob(m))) => {
                let Some(slot) = equipment_slot(i) else { return false };
                if !fits(slot, stack.as_ref()) {
                    return false;
                }
                match self.levels[l].entities.mobs.get_mut(m) {
                    Some(mob) => {
                        mob.set_worn(slot, stack);
                        true
                    }
                    None => false,
                }
            }
            Owner::Entity(Target::Entity(l, Key::Item(n))) if i == 0 => {
                let Some(item) = self.levels[l].entities.items.get_mut(n) else { return false };
                // ItemEntity.tick discards an entity that is still empty.
                // A group can address the same slot again in this command.
                if let Some(s) = stack {
                    if item.stack.count == 0 {
                        self.removed.remove(&(l, Key::Item(n)));
                    }
                    item.stack = s;
                } else {
                    item.stack.count = 0;
                    self.removed.insert((l, Key::Item(n)));
                }
                true
            }
            Owner::Entity(Target::Entity(l, Key::Display(n))) if i == 0 => {
                self.levels[l].entities.displays.get_mut(n).is_some_and(|e| e.set_slot(stack))
            }
            Owner::Entity(Target::Entity(l, Key::Arrow(n))) if i == 0 => {
                let Some(a) = self.levels[l].entities.arrows.get_mut(n) else { return false };
                a.replace_pickup(stack);
                true
            }
            Owner::Entity(Target::Entity(l, Key::Trident(n))) if i == 0 => {
                let Some(t) = self.levels[l].entities.tridents.get_mut(n) else { return false };
                t.stack = stack.map_or_else(|| Stack::new(crate::weapons::TRIDENT, 1), |s| Stack { count: 1, ..s });
                true
            }
            Owner::Entity(Target::Entity(l, Key::Passing(Passing::Fireball(n)))) if i == 0 => {
                let Some(f) = self.levels[l].entities.fireballs.get_mut(n) else { return false };
                f.own = stack.map(|s| Stack { count: 1, ..s });
                true
            }
            Owner::Entity(Target::Entity(l, Key::Cart(n))) => {
                let Some(c) = self.levels[l].entities.minecarts.get_mut(n) else { return false };
                if (i as usize) >= c.slot_count() {
                    return false;
                }
                c.slots[i as usize] = stack;
                true
            }
            Owner::Entity(Target::Entity(l, Key::Decor(n))) => {
                use crate::entity::decor::Kind;
                let Some(d) = self.levels[l].entities.decor.get_mut(n) else { return false };
                match d.kind {
                    Kind::Frame { .. } if i == 0 => d.item = stack.map(|s| Stack { count: 1, ..s }),
                    Kind::Stand | Kind::Mannequin => match i {
                        98 | 99 => d.settings_mut().hands[(i - 98) as usize] = stack,
                        _ => {
                            let Some(slot) = equipment_slot(i) else { return false };
                            let Some(index) = armor_index(slot) else { return false };
                            if !fits(slot, stack.as_ref()) {
                                return false;
                            }
                            d.armor[index] = stack;
                        }
                    },
                    _ => return false,
                }
                true
            }
            Owner::Entity(_) => false,
        }
    }

    /// The slot source a `SlotArg` names.
    fn slot_source(&self, arg: &SlotArg) -> Result<SlotSource, String> {
        use crate::loot_data::validate::{ParamSet, command_entry};
        let registries = self.loot.registries;
        let (name, source) = match &arg.source {
            ArgOf::Inline(s) => (None, s),
            ArgOf::Id(id) => (
                Some(id.as_str()),
                registries
                    .and_then(|r| r.slot_sources.get(id))
                    .ok_or_else(|| format!("Can't find element '{id}' in registry 'minecraft:slot_source'"))?,
            ),
        };
        command_entry("slot_source", ParamSet::COMMAND_SLOT_SOURCE, registries, name, |v, path| v.slots(path, source))?;
        Ok(source.clone())
    }

    /// The item modifier a `ResourceOrIdArgument` names.
    pub(super) fn modifier(&self, arg: &ArgOf<Function>) -> Result<Function, String> {
        let (f, name) = match arg {
            ArgOf::Inline(f) => (f.clone(), None),
            ArgOf::Id(id) => (
                self.loot
                    .registries
                    .and_then(|r| r.item_modifiers.get(id))
                    .cloned()
                    .ok_or_else(|| format!("Can't find element '{id}' in registry 'minecraft:item_modifier'"))?,
                Some(id.as_str()),
            ),
        };
        // v1.10 Track 7: `ValidationWrapper` in `command_modifier`.
        use crate::loot_data::validate::{ParamSet, command_element};
        command_element(ParamSet::COMMAND_MODIFIER, self.loot.registries, name, |v, path| v.function(path, &f))?;
        Ok(f)
    }

    /// `getSlotsFromProvider`: the slots `source` picks from `container`.
    /// `this` is the command source's entity.
    pub(super) fn slots_of(&self, source: &SlotSource, container: Owner, this: Option<Target>) -> Slots {
        let exists = |h: SlotHolder, i: i32| owner_of(h, container, this).is_some_and(|o| self.slot_exists(o, i));
        source.provide(self.loot.registries, &exists)
    }

    /// `BlockPosArgument.getLoadedBlockPos` for a holder, with the level.
    fn holder_block(&mut self, source: &Source, pos: Position) -> Result<(usize, IVec3), String> {
        let level = self.source_level(source)?;
        Ok((level, self.loaded_block(source, level, pos)?))
    }

    /// `getItems`: the stacks in `holder`'s slots, through `modifier`.
    /// Java 26.4 refuses a source with no slots only when `require` is set
    /// (`replace` and `fill`); `override` takes none and empties the target.
    fn items_from(
        &mut self,
        source: &Source,
        holder: &Holder,
        arg: &SlotArg,
        modifier: Option<&ArgOf<Function>>,
        require: bool,
    ) -> Result<Vec<Option<Stack>>, String> {
        let modifier = modifier.map(|m| self.modifier(m)).transpose()?;
        let mut items = self.holder_items(source, holder, arg)?;
        if let Some(m) = modifier {
            for item in &mut items {
                *item = self.modify_one(source, &m, *item);
            }
        }
        if require && items.is_empty() {
            return Err(match &arg.name {
                Some(name) => format!("The source does not have slot {name}"),
                None => "The source does not have the specified slots".into(),
            });
        }
        Ok(items)
    }

    /// `ItemAccessor.getSlots(…).itemCopies()` for a source holder: one
    /// entry per slot, empty ones included (v1.7 Track 6: `execute if
    /// items|slots` counts them).
    pub(super) fn holder_items(
        &mut self,
        source: &Source,
        holder: &Holder,
        arg: &SlotArg,
    ) -> Result<Vec<Option<Stack>>, String> {
        let mut items = Vec::new();
        self.visit_holder(source, holder, arg, |slots, access| items.extend(slots.items(access)))?;
        Ok(items)
    }

    /// `execute if slots` uses size, not itemCopies.
    pub(super) fn holder_slot_count(&mut self, source: &Source, holder: &Holder, arg: &SlotArg) -> Result<i32, String> {
        let mut count = 0;
        self.visit_holder(source, holder, arg, |slots, access| count += slots.size(access) as i32)?;
        Ok(count)
    }

    fn visit_holder(
        &mut self,
        source: &Source,
        holder: &Holder,
        arg: &SlotArg,
        mut visit: impl FnMut(&Slots, &mut dyn SlotAccess),
    ) -> Result<(), String> {
        let slot_source = self.slot_source(arg)?;
        let this = source.entity.filter(|&t| self.exists(t));
        let owners = match holder {
            Holder::Block(pos) => {
                let (level, p) = self.holder_block(source, *pos)?;
                if self.container_size(level, p).is_none() {
                    return Err(format!("Source position {}, {}, {} is not a container", p.x, p.y, p.z));
                }
                vec![Owner::Block(level, p)]
            }
            Holder::Entity(selector) => self.targets(selector, source)?.into_iter().map(Owner::Entity).collect(),
        };
        for owner in owners {
            let slots = self.slots_of(&slot_source, owner, this);
            visit(&slots, &mut Access { server: self, container: owner, this });
        }
        Ok(())
    }

    pub(super) fn item(&mut self, source: &Source, cmd: &ItemCmd) -> Result<i32, String> {
        match cmd {
            ItemCmd::Set { mode, target, slots, items } => {
                let (list, known) = match items {
                    Items::With(stack) => (vec![Some(*stack)], Some(*stack)),
                    Items::From(from) => {
                        let (holder, arg, modifier) = from.as_ref();
                        (self.items_from(source, holder, arg, modifier.as_ref(), *mode != Mode::Override)?, None)
                    }
                };
                let mut provider = match mode {
                    Mode::Replace => ItemProvider::of(list),
                    Mode::Fill => ItemProvider::cycle(list),
                    Mode::Override => ItemProvider::or_empty(list),
                };
                let (selector, selected) = SlotSelector::tracking();
                let mut tracked = Vec::new();
                self.each_target(source, target, slots, &mut |server, owner, slots, this| {
                    provider.restart();
                    let count = slots.replace(&mut Access { server, container: owner, this }, &mut provider, &selector);
                    tracked.push((owner, count));
                })?;
                if selected.get() == 0 {
                    return Err(no_slot(slots));
                }
                self.feedback_of(target, &tracked, known, false)
            }
            ItemCmd::Modify { target, slots, modifier } => {
                let modifier = self.modifier(modifier.as_ref())?;
                // Java 26.4's `TrackingSlotSelector` takes every slot, empty
                // ones too, so `set_item` can fill an empty slot.
                let (selector, selected) = SlotSelector::tracking();
                let mut tracked = Vec::new();
                self.each_target(source, target, slots, &mut |server, owner, slots, this| {
                    let count = slots.modify(
                        &mut Access { server, container: owner, this },
                        |access, stack| access.server.modify_one(source, &modifier, stack),
                        &selector,
                    );
                    tracked.push((owner, count));
                })?;
                if selected.get() == 0 {
                    return Err(no_slot(slots));
                }
                self.feedback_of(target, &tracked, None, true)
            }
        }
    }

    /// `ItemAccessor.setItems`: `f` for the block, or for each entity.
    fn each_target(
        &mut self,
        source: &Source,
        target: &Holder,
        slots: &SlotArg,
        f: &mut Visit<'_, 'a>,
    ) -> Result<(), String> {
        let slot_source = self.slot_source(slots)?;
        let this = source.entity.filter(|&t| self.exists(t));
        match target {
            Holder::Block(pos) => {
                let (level, p) = self.holder_block(source, *pos)?;
                if self.container_size(level, p).is_none() {
                    return Err(format!("Target position {}, {}, {} is not a container", p.x, p.y, p.z));
                }
                let owner = Owner::Block(level, p);
                let chosen = self.slots_of(&slot_source, owner, this);
                f(self, owner, &chosen, this);
            }
            Holder::Entity(selector) => {
                for t in self.targets(selector, source)? {
                    let owner = Owner::Entity(t);
                    let chosen = self.slots_of(&slot_source, owner, this);
                    f(self, owner, &chosen, this);
                }
            }
        }
        Ok(())
    }

    /// `CommandResponseTracker.sendFeedback` with `/item`'s messages.
    fn feedback_of(
        &mut self,
        target: &Holder,
        tracked: &[(Owner, i32)],
        known: Option<Stack>,
        modify: bool,
    ) -> Result<i32, String> {
        let total: i32 = tracked.iter().map(|t| t.1).sum();
        let changed: Vec<Owner> = tracked.iter().filter(|t| t.1 != 0).map(|t| t.0).collect();
        let item = known.map(|s| format!("[{}]", super::run::item_name(&s)));
        if changed.is_empty() {
            return Err(match &item {
                Some(name) => format!("No targets accepted item {name} into the specified slots"),
                None => "No targets accepted items into the specified slots".into(),
            });
        }
        let with = item.as_ref().map_or(String::new(), |name| format!(" with {name}"));
        let verb = if modify { "Modified" } else { "Replaced" };
        let line = match (target, changed.as_slice()) {
            (Holder::Block(_), _) => {
                let Owner::Block(_, p) = changed[0] else { unreachable!("a block holder") };
                format!("{verb} {total} slot(s) at {}, {}, {}{with}", p.x, p.y, p.z)
            }
            (Holder::Entity(_), [Owner::Entity(t)]) => format!("{verb} {total} slot(s) on {}{with}", self.name(*t)),
            (Holder::Entity(_), many) => format!("{verb} slot(s) on {} entities{with}", many.len()),
        };
        // Blocks' "multiple" message is empty; one block is all there is.
        self.say(line);
        Ok(total)
    }
}

fn no_slot(slots: &SlotArg) -> String {
    match &slots.name {
        Some(name) => format!("The target does not have slot {name}"),
        None => "The target does not have the specified slots".into(),
    }
}

/// Where a slot range reads in `COMMAND_SLOT_SOURCE`: the container, or
/// the source's entity for `this`; no other entity or block entity.
fn owner_of(h: SlotHolder, container: Owner, this: Option<Target>) -> Option<Owner> {
    match h {
        SlotHolder::Container => Some(container),
        SlotHolder::Entity(Who::This) => this.map(Owner::Entity),
        SlotHolder::Entity(_) | SlotHolder::BlockEntity => None,
    }
}

/// The server's slots as a slot collection reads and writes them.
struct Access<'s, 'a> {
    server: &'s mut Server<'a>,
    container: Owner,
    this: Option<Target>,
}

impl SlotAccess for Access<'_, '_> {
    fn get(&mut self, (h, i): SlotRef) -> Option<Stack> {
        match owner_of(h, self.container, self.this)? {
            // BlockItemAccessor reaches the addressed block entity, never
            // its partner or the command source as a player opener.
            Owner::Block(level, p) => self.server.levels[level].world.read_chest(p)?.slots[i as usize],
            Owner::Entity(target) => self.server.entity_slot(target, i)?,
        }
    }
    fn set(&mut self, (h, i): SlotRef, stack: Option<Stack>) -> bool {
        owner_of(h, self.container, self.this).is_some_and(|o| self.server.slot_set(o, i, stack))
    }
}
