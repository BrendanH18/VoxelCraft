//! `SlotRanges` (Java's slot names, as `/item` and `/loot replace` take
//! them) and `SlotSources` (the `slot_source` registry and its inline
//! forms).

use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

use super::predicate::ItemPred;
use super::{Registries, Who, field, full_id};
use crate::inventory::Stack;

/// Java's equipment slot numbers for both commands and loot contexts.
pub(crate) fn equipment_slot(i: i32) -> Option<crate::entity::equipment::Slot> {
    use crate::entity::equipment::Slot;
    Some(match i {
        98 => Slot::MainHand,
        99 => Slot::OffHand,
        100 => Slot::Feet,
        101 => Slot::Legs,
        102 => Slot::Chest,
        103 => Slot::Head,
        105 => Slot::Body,
        106 => Slot::Saddle,
        _ => return None,
    })
}

pub(crate) fn block_slot(world: &crate::world::World, p: glam::IVec3, i: i32) -> Option<Option<Stack>> {
    let index = usize::try_from(i).ok()?;
    let size = crate::world::container_sides::size(world.container_kind(p)?);
    (index < size).then(|| world.container_stack(p, index))
}

/// The slots a Java slot name stands for (`SlotRanges.nameToIds`), in
/// Java's order; `None` for an unknown name.
pub fn range(name: &str) -> Option<Vec<i32>> {
    let numbered = |prefix: &str, offset: i32, size: i32| -> Option<Option<Vec<i32>>> {
        let rest = name.strip_prefix(prefix)?;
        if rest == "*" {
            return Some(Some((offset..offset + size).collect()));
        }
        // `StringRepresentable` names: `hotbar.0`, never `hotbar.00`.
        let i: i32 = rest.parse().ok().filter(|_| !rest.starts_with('+') && (rest == "0" || !rest.starts_with('0')))?;
        Some((0..size).contains(&i).then(|| vec![offset + i]))
    };
    for (prefix, offset, size) in [
        ("container.", 0, 54),
        ("hotbar.", 0, 9),
        ("inventory.", 9, 27),
        ("enderchest.", 200, 27),
        ("mob.inventory.", 300, 8),
        ("horse.", 500, 15),
        ("player.crafting.", 500, 4),
    ] {
        if let Some(found) = numbered(prefix, offset, size) {
            return found;
        }
    }
    Some(match name {
        "contents" => vec![0],
        "weapon" | "weapon.mainhand" => vec![98],
        "weapon.offhand" => vec![99],
        "weapon.*" => vec![98, 99],
        "armor.head" => vec![103],
        "armor.chest" => vec![102],
        "armor.legs" => vec![101],
        "armor.feet" => vec![100],
        "armor.body" => vec![105],
        "armor.*" => vec![103, 102, 101, 100, 105],
        "saddle" => vec![106],
        "horse.chest" | "player.cursor" => vec![499],
        _ => return None,
    })
}

/// Every slot name, for suggestions.
pub fn names() -> Vec<String> {
    let mut out = vec!["contents".to_string()];
    for (prefix, size) in [
        ("container.", 54),
        ("hotbar.", 9),
        ("inventory.", 27),
        ("enderchest.", 27),
        ("mob.inventory.", 8),
        ("horse.", 15),
    ] {
        out.extend((0..size).map(|i| format!("{prefix}{i}")));
        out.push(format!("{prefix}*"));
    }
    for n in [
        "weapon",
        "weapon.mainhand",
        "weapon.offhand",
        "weapon.*",
        "armor.head",
        "armor.chest",
        "armor.legs",
        "armor.feet",
        "armor.body",
        "armor.*",
        "saddle",
        "horse.chest",
        "player.cursor",
    ] {
        out.push(n.to_string());
    }
    out.extend((0..4).map(|i| format!("player.crafting.{i}")));
    out.push("player.crafting.*".into());
    out
}

/// Where a slot range reads: the command's target (`container`) or one of
/// the context's entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotHolder {
    Container,
    Entity(Who),
    BlockEntity,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlotSource {
    Reference(String),
    Group(super::HolderSet<SlotSource>),
    Filtered(Box<SlotSource>, Box<ItemPred>),
    Limit(Box<SlotSource>, u32),
    Range(SlotHolder, String, Vec<i32>),
    /// `contents`: slots inside a container item (bundle, shulker box),
    /// which the game's stacks don't expose: none.
    Contents(Box<SlotSource>),
    Empty,
}

/// One slot: who holds it and its Java index.
pub type SlotRef = (SlotHolder, i32);

impl SlotSource {
    /// `SlotLoot` reads copies. Filtering and limiting happen before empty
    /// stacks are discarded, just as they do in the command slot collection.
    pub(super) fn copies(&self, ctx: &super::Ctx) -> Vec<Option<Stack>> {
        let get = |holder: SlotHolder, i: i32| match holder {
            SlotHolder::Container => ctx.container?.get(usize::try_from(i).ok()?).copied(),
            SlotHolder::Entity(who) => ctx.env.entity_slot(ctx.entity(who)?, i),
            SlotHolder::BlockEntity => ctx.env.block_slot(ctx.block_entity?, i),
        };
        let slots = self.provide(ctx.registries, &|h, i| get(h, i).is_some());
        slots.copies(&|(h, i)| get(h, i).flatten())
    }

    /// `SlotSources.CODEC`: an id, a typed object or a list (a group).
    pub fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(id) => Ok(SlotSource::Reference(full_id(id))),
            Value::Array(_) => Ok(SlotSource::Group(super::HolderSet::parse(v, Self::parse)?)),
            _ => Self::typed(v),
        }
    }

    fn typed(v: &Value) -> Result<Self, String> {
        let inner = || field(v, "slot_source").and_then(Self::parse).map(Box::new);
        Ok(match super::number::kind(v)? {
            "group" => SlotSource::Group(super::HolderSet::parse(field(v, "terms")?, Self::parse)?),
            "filtered" => SlotSource::Filtered(inner()?, Box::new(ItemPred::parse(field(v, "item_filter")?)?)),
            "limit_slots" => SlotSource::Limit(
                inner()?,
                field(v, "limit")?.as_u64().filter(|&n| n > 0).ok_or("Value must be positive")? as u32,
            ),
            "slot_range" => {
                let holder = match v.get("source").and_then(Value::as_str) {
                    None | Some("container") => SlotHolder::Container,
                    Some("block_entity") => SlotHolder::BlockEntity,
                    Some(_) => SlotHolder::Entity(Who::parse(&v["source"])?),
                };
                let name = super::string(v, "slots")?;
                let slots = range(name).ok_or_else(|| format!("Unknown slot '{name}'"))?;
                SlotSource::Range(holder, name.to_string(), slots)
            }
            "contents" => SlotSource::Contents(inner()?),
            "empty" => SlotSource::Empty,
            k => return Err(format!("Unknown slot source type: {k}")),
        })
    }

    /// `SlotSource.provide`: the slots, as a collection whose filters and
    /// limits apply as it is used. `exists` says whether a holder has a
    /// slot (`SlotProvider.getSlot` not null).
    pub fn provide(&self, registries: Option<&Registries>, exists: &dyn Fn(SlotHolder, i32) -> bool) -> Slots {
        self.provide_at(registries, exists, 0)
    }

    fn provide_at(
        &self,
        registries: Option<&Registries>,
        exists: &dyn Fn(SlotHolder, i32) -> bool,
        depth: u32,
    ) -> Slots {
        if depth > 32 {
            return Slots::Concat(Vec::new());
        }
        match self {
            SlotSource::Reference(id) => registries
                .and_then(|r| r.slot_sources.get(id))
                .map_or(Slots::Concat(Vec::new()), |s| s.provide_at(registries, exists, depth + 1)),
            SlotSource::Group(terms) => Slots::Concat(
                terms
                    .resolve(registries)
                    .unwrap_or_default()
                    .iter()
                    .map(|t| t.provide_at(registries, exists, depth + 1))
                    .collect(),
            ),
            SlotSource::Filtered(inner, p) => {
                Slots::Filtered(Box::new(inner.provide_at(registries, exists, depth + 1)), p.as_ref().clone())
            }
            SlotSource::Limit(inner, n) => {
                Slots::Limited(Box::new(inner.provide_at(registries, exists, depth + 1)), *n as i32)
            }
            SlotSource::Range(holder, _, slots) => {
                Slots::Of(slots.iter().filter(|&&i| exists(*holder, i)).map(|&i| (*holder, i)).collect())
            }
            SlotSource::Contents(_) | SlotSource::Empty => Slots::Concat(Vec::new()),
        }
    }
}

/// Reads and writes slots for a [`Slots`] collection (`SlotAccess`).
pub trait SlotAccess {
    fn get(&self, slot: SlotRef) -> Option<Stack>;
    /// Whether the slot took the stack (an armor slot refuses other items).
    fn set(&mut self, slot: SlotRef, stack: Option<Stack>) -> bool;
}

/// `SlotCollection`: slots, with the filters and limits of the sources
/// that chose them.
#[derive(Clone, Debug, PartialEq)]
pub enum Slots {
    Of(Vec<SlotRef>),
    Concat(Vec<Slots>),
    Filtered(Box<Slots>, ItemPred),
    Limited(Box<Slots>, i32),
}

impl Slots {
    /// `itemCopies`: every slot's stack, empty ones included.
    pub fn items(&self, access: &dyn SlotAccess) -> Vec<Option<Stack>> {
        self.copies(&|s| access.get(s))
    }

    fn copies(&self, get: &dyn Fn(SlotRef) -> Option<Stack>) -> Vec<Option<Stack>> {
        match self {
            Slots::Of(list) => list.iter().copied().map(get).collect(),
            Slots::Concat(terms) => terms.iter().flat_map(|t| t.copies(get)).collect(),
            Slots::Filtered(inner, p) => inner.copies(get).into_iter().filter(|s| p.test(s.as_ref())).collect(),
            Slots::Limited(inner, n) => inner.copies(get).into_iter().take(*n as usize).collect(),
        }
    }

    /// `replaceSlotItems`: how many slots took an item.
    pub fn replace(&self, access: &mut dyn SlotAccess, items: &mut ItemProvider, selector: &Selector) -> i32 {
        match self {
            Slots::Of(list) => {
                let mut done = 0;
                for &slot in list {
                    if !items.has_next() {
                        break;
                    }
                    if selector.try_select(access.get(slot).as_ref()) && access.set(slot, items.take_next()) {
                        done += 1;
                    }
                }
                done
            }
            Slots::Concat(terms) => terms.iter().map(|t| t.replace(access, items, selector)).sum(),
            Slots::Filtered(inner, p) => inner.replace(access, items, &selector.filter(p.clone())),
            Slots::Limited(inner, n) => inner.replace(access, items, &selector.limit(*n)),
        }
    }

    /// `modifySlots`: `f` for each selected slot, in order.
    pub fn modify(
        &self,
        access: &mut dyn SlotAccess,
        f: &mut dyn FnMut(&mut dyn SlotAccess, SlotRef),
        selector: &Selector,
    ) {
        match self {
            Slots::Of(list) => {
                for &slot in list {
                    if selector.try_select(access.get(slot).as_ref()) {
                        f(access, slot);
                    }
                }
            }
            Slots::Concat(terms) => terms.iter().for_each(|t| t.modify(access, f, selector)),
            Slots::Filtered(inner, p) => inner.modify(access, f, &selector.filter(p.clone())),
            Slots::Limited(inner, n) => inner.modify(access, f, &selector.limit(*n)),
        }
    }
}

/// `SlotSelector` as Java 26.4 chains it: each filter and limit wraps the
/// selector it narrows, in the order the slot sources nest. A limit keeps
/// its own count of the slots it met, whether or not the selector inside
/// took them, so `filtered` and `limit_slots` apply in the order written
/// (MC-312753) and a limit inside a `group` doesn't share its count with
/// the others (MC-312903).
#[derive(Clone, Debug)]
pub enum Selector {
    /// `TrackingSlotSelector`: takes every slot, counting each.
    Tracking(Rc<Cell<i32>>),
    /// `FilteringSelector`: the predicate, then the selector inside.
    Filtering(Box<Selector>, ItemPred),
    /// `LimitingSelector`: the first `limit` slots it meets go to the
    /// selector inside.
    Limiting(Box<Selector>, i32, Rc<Cell<i32>>),
}

impl Selector {
    /// `new TrackingSlotSelector()`, with its count. `/item modify` takes
    /// empty slots too since Java 26.4 (MC-312967).
    pub fn tracking() -> (Self, Rc<Cell<i32>>) {
        let count = Rc::new(Cell::new(0));
        (Selector::Tracking(count.clone()), count)
    }

    fn try_select(&self, s: Option<&Stack>) -> bool {
        match self {
            Selector::Tracking(count) => {
                count.set(count.get() + 1);
                true
            }
            Selector::Filtering(inner, p) => p.test(s) && inner.try_select(s),
            Selector::Limiting(inner, limit, met) => {
                if met.get() < *limit {
                    met.set(met.get() + 1);
                    inner.try_select(s)
                } else {
                    false
                }
            }
        }
    }

    fn filter(&self, p: ItemPred) -> Self {
        Selector::Filtering(Box::new(self.clone()), p)
    }

    fn limit(&self, n: i32) -> Self {
        Selector::Limiting(Box::new(self.clone()), n, Rc::new(Cell::new(0)))
    }
}

/// `ItemProvider`: the items `/item` hands out, in order (`replace`),
/// round and round (`fill`) or then empties (`override`).
#[derive(Clone, Debug)]
pub struct ItemProvider {
    items: Vec<Option<Stack>>,
    next: usize,
    cycle: bool,
    fallback: bool,
    using_fallback: bool,
}

impl ItemProvider {
    pub fn of(items: Vec<Option<Stack>>) -> Self {
        Self { items, next: 0, cycle: false, fallback: false, using_fallback: false }
    }
    pub fn cycle(items: Vec<Option<Stack>>) -> Self {
        Self { cycle: true, ..Self::of(items) }
    }
    /// `orElseProvide(ItemStack.EMPTY)`.
    pub fn or_empty(items: Vec<Option<Stack>>) -> Self {
        Self { fallback: true, ..Self::of(items) }
    }

    fn inner_has_next(&self) -> bool {
        if self.cycle { !self.items.is_empty() } else { self.next < self.items.len() }
    }

    pub fn has_next(&self) -> bool {
        self.fallback || self.inner_has_next()
    }

    pub fn restart(&mut self) {
        self.next = 0;
        self.using_fallback = false;
    }

    pub fn take_next(&mut self) -> Option<Stack> {
        if self.fallback && (self.using_fallback || !self.inner_has_next()) {
            self.using_fallback = true;
            return None;
        }
        let i = if self.cycle { self.next % self.items.len() } else { self.next };
        self.next += 1;
        self.items[i]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use serde_json::json;

    /// Nine container slots: sticks in 0, 2 and 4, the rest empty.
    struct Nine([Option<Stack>; 9]);

    impl SlotAccess for Nine {
        fn get(&self, (_, i): SlotRef) -> Option<Stack> {
            self.0[i as usize]
        }
        fn set(&mut self, (_, i): SlotRef, stack: Option<Stack>) -> bool {
            self.0[i as usize] = stack;
            true
        }
    }

    fn nine() -> Nine {
        let mut slots = [None; 9];
        for i in [0, 2, 4] {
            slots[i] = Some(Stack::new(Item::STICK, 1));
        }
        Nine(slots)
    }

    /// The slots a source's `replace` fills with a diamond, and how many
    /// slots the command's tracking selector took.
    fn filled(source: Value) -> (Vec<usize>, i32) {
        let source = SlotSource::parse(&source).unwrap();
        let slots = source.provide(None, &|_, i| (0..9).contains(&i));
        let mut access = nine();
        let (selector, taken) = Selector::tracking();
        let diamond = Stack::new(Item::DIAMOND, 1);
        slots.replace(&mut access, &mut ItemProvider::cycle(vec![Some(diamond)]), &selector);
        let done = (0..9).filter(|&i| access.0[i] == Some(diamond)).collect();
        (done, taken.get())
    }

    fn range(slots: &str) -> Value {
        json!({"type": "slot_range", "slots": slots})
    }

    fn sticks() -> Value {
        json!({"items": "minecraft:stick"})
    }

    #[test]
    fn filters_and_limits_apply_in_the_order_written() {
        // MC-312753: a filter over a limit takes the sticks among the first
        // three slots; a limit over a filter takes the first two sticks.
        let filter_of_limit = json!({"type": "filtered", "item_filter": sticks(),
            "slot_source": {"type": "limit_slots", "limit": 3, "slot_source": range("container.*")}});
        assert_eq!(filled(filter_of_limit), (vec![0, 2], 2));
        let limit_of_filter = json!({"type": "limit_slots", "limit": 2,
            "slot_source": {"type": "filtered", "item_filter": sticks(), "slot_source": range("container.*")}});
        assert_eq!(filled(limit_of_filter), (vec![0, 2], 2));
        let limit_of_filter = json!({"type": "limit_slots", "limit": 3,
            "slot_source": {"type": "filtered", "item_filter": sticks(), "slot_source": range("container.*")}});
        assert_eq!(filled(limit_of_filter), (vec![0, 2, 4], 3));
        // The same order for reading (`itemCopies`).
        let source = SlotSource::parse(&json!({"type": "filtered", "item_filter": sticks(),
            "slot_source": {"type": "limit_slots", "limit": 3, "slot_source": range("container.*")}}))
        .unwrap();
        let slots = source.provide(None, &|_, i| (0..9).contains(&i));
        assert_eq!(slots.items(&nine()).len(), 2);
    }

    #[test]
    fn limits_in_a_group_count_their_own_slots() {
        // MC-312903: each limit inside the group takes its own two slots.
        let group = json!([
            {"type": "limit_slots", "limit": 2, "slot_source": range("container.*")},
            {"type": "limit_slots", "limit": 2, "slot_source": range("container.*")}
        ]);
        let (done, taken) = filled(group);
        assert_eq!((done, taken), (vec![0, 1], 4));
        let group = json!([
            {"type": "limit_slots", "limit": 2, "slot_source": range("container.0")},
            {"type": "limit_slots", "limit": 2, "slot_source": range("container.5")}
        ]);
        assert_eq!(filled(group), (vec![0, 5], 2));
    }
}
