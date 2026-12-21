//! `SlotRanges` (Java's slot names, as `/item` and `/loot replace` take
//! them) and `SlotSources` (the `slot_source` registry and its inline
//! forms).

use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use super::predicate::ItemPred;
use super::{Registries, Who, field, full_id};
use crate::inventory::Stack;

mod component;
pub use component::Component;

/// Leave room for a full array of full container components. A group
/// that names the previous group twice per level can otherwise exhaust
/// memory despite using only a few short registry entries.
const MAX_EXPANSION: usize = 256 * 256;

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
    world.loot_block_slot(p, usize::try_from(i).ok()?)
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
    Filtered(Box<SlotSource>, Arc<ItemPred>),
    Limit(Box<SlotSource>, u32),
    Range(SlotHolder, String, Vec<i32>),
    Contents(Box<SlotSource>, Component),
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
        slots.copies(&mut |(h, i)| get(h, i).flatten())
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
            "filtered" => SlotSource::Filtered(inner()?, Arc::new(ItemPred::parse(field(v, "item_filter")?)?)),
            "limit_slots" => SlotSource::Limit(
                inner()?,
                field(v, "limit")?
                    .as_u64()
                    .filter(|&n| (1..=i32::MAX as u64).contains(&n))
                    .ok_or("Expected a positive int")? as u32,
            ),
            "slot_range" => {
                let holder = match v.get("source").map(|_| super::string(v, "source")).transpose()? {
                    None | Some("container") => SlotHolder::Container,
                    Some("block_entity") => SlotHolder::BlockEntity,
                    Some(_) => SlotHolder::Entity(Who::parse(&v["source"])?),
                };
                let name = super::string(v, "slots")?;
                let slots = range(name).ok_or_else(|| format!("Unknown slot '{name}'"))?;
                SlotSource::Range(holder, name.to_string(), slots)
            }
            "contents" => SlotSource::Contents(inner()?, Component::parse(super::string(v, "component")?)?),
            "empty" => SlotSource::Empty,
            k => return Err(format!("Unknown slot source type: {k}")),
        })
    }

    /// `SlotSource.provide`: the slots, as a collection whose filters and
    /// limits apply as it is used. `exists` says whether a holder has a
    /// slot (`SlotProvider.getSlot` not null).
    pub fn provide(&self, registries: Option<&Registries>, exists: &dyn Fn(SlotHolder, i32) -> bool) -> Slots {
        let mut remaining = MAX_EXPANSION;
        self.provide_at(registries, exists, 0, &mut remaining).unwrap_or_else(|| {
            log::warn!("Slot source is too deeply nested or expands to too many slots");
            Slots::Of(Vec::new())
        })
    }

    fn provide_at(
        &self,
        registries: Option<&Registries>,
        exists: &dyn Fn(SlotHolder, i32) -> bool,
        depth: u32,
        remaining: &mut usize,
    ) -> Option<Slots> {
        if depth > 64 {
            return None;
        }
        *remaining = remaining.checked_sub(1)?;
        let descend = |s: &Self, left: &mut usize| s.provide_at(registries, exists, depth + 1, left);
        Some(match self {
            SlotSource::Reference(id) => descend(registries?.slot_sources.get(id)?, remaining)?,
            SlotSource::Group(terms) => {
                let terms = terms.resolve(registries)?;
                if terms.len() > *remaining {
                    return None;
                }
                Slots::Concat(terms.iter().map(|t| descend(t, remaining)).collect::<Option<_>>()?)
            }
            SlotSource::Filtered(inner, p) => Slots::Filtered(Box::new(descend(inner, remaining)?), p.clone()),
            SlotSource::Limit(inner, n) => Slots::Limited(Box::new(descend(inner, remaining)?), *n as i32),
            SlotSource::Range(holder, _, slots) => {
                *remaining = remaining.checked_sub(slots.len())?;
                Slots::Of(slots.iter().filter(|&&i| exists(*holder, i)).map(|&i| (*holder, i)).collect())
            }
            SlotSource::Contents(inner, kind) => Slots::Contents(Box::new(descend(inner, remaining)?), *kind),
            SlotSource::Empty => Slots::Of(Vec::new()),
        })
    }
}

/// A collection's access to the live slots of its holders.
pub trait SlotAccess {
    /// The first read of a block inventory can generate its loot.
    fn get(&mut self, slot: SlotRef) -> Option<Stack>;
    /// Whether the slot took the stack (an armor slot refuses other items).
    fn set(&mut self, slot: SlotRef, stack: Option<Stack>) -> bool;
}

/// `SlotCollection`: slots, with the filters and limits of the sources
/// that chose them.
#[derive(Clone, Debug, PartialEq)]
pub enum Slots {
    Of(Vec<SlotRef>),
    Concat(Vec<Slots>),
    Filtered(Box<Slots>, Arc<ItemPred>),
    Limited(Box<Slots>, i32),
    Contents(Box<Slots>, Component),
}

/// One write to the owning slot can represent several successful changes
/// to its children. Report those only if the owner accepts the new stack.
struct Change {
    stack: Option<Stack>,
    count: i32,
}

type Transform<'a, A> = dyn FnMut(&mut A, Option<Stack>) -> Option<Change> + 'a;

enum Action<'a, A: ?Sized> {
    Replace(&'a mut ItemProvider),
    Modify(&'a mut Transform<'a, A>),
}

impl<A: ?Sized> Action<'_, A> {
    fn ready(&self) -> bool {
        match self {
            Self::Replace(items) => items.has_next(),
            Self::Modify(_) => true,
        }
    }

    fn apply(&mut self, access: &mut A, old: Option<Stack>) -> Option<Change> {
        match self {
            Self::Replace(items) => Some(Change { stack: items.take_next(), count: 1 }),
            Self::Modify(f) => f(access, old),
        }
    }
}

impl Slots {
    /// A range's size is independent of its items. Filtering and
    /// opening a component require the actual stacks inside the range.
    pub fn size(&self, access: &mut dyn SlotAccess) -> usize {
        let remaining = Cell::new(Some(MAX_EXPANSION));
        let count = self.count(&mut |s| access.get(s), &remaining);
        if remaining.get().is_some() { count } else { 0 }
    }

    fn count(&self, get: &mut dyn FnMut(SlotRef) -> Option<Stack>, remaining: &Cell<Option<usize>>) -> usize {
        match self {
            Slots::Of(list) => list.len(),
            Slots::Concat(terms) => terms.iter().map(|t| t.count(get, remaining)).sum(),
            // Limited.size clamps the completed count. Its itemCopies
            // stream, by contrast, stops fetching as soon as it can.
            Slots::Limited(inner, n) => inner.count(get, remaining).min((*n).max(0) as usize),
            Slots::Filtered(..) | Slots::Contents(..) => {
                let mut count = 0;
                self.visit(get, remaining, &mut |_| {
                    count += 1;
                    true
                });
                count
            }
        }
    }

    /// `itemCopies`: every slot's stack, empty ones included.
    pub fn items(&self, access: &mut dyn SlotAccess) -> Vec<Option<Stack>> {
        self.copies(&mut |s| access.get(s))
    }

    fn copies(&self, get: &mut dyn FnMut(SlotRef) -> Option<Stack>) -> Vec<Option<Stack>> {
        let mut items = Vec::new();
        let remaining = Cell::new(Some(MAX_EXPANSION));
        self.visit(get, &remaining, &mut |stack| {
            items.push(stack);
            true
        });
        if remaining.get().is_none() {
            log::warn!("Slot contents exceed the copy limit");
            items.clear();
        }
        items
    }

    /// Stop the stream at a limit, even in the middle of a group. A
    /// later term can belong to a still-unopened container. A local
    /// limit stops just its own stream, unlike the shared copy budget.
    fn visit(
        &self,
        get: &mut dyn FnMut(SlotRef) -> Option<Stack>,
        remaining: &Cell<Option<usize>>,
        accept: &mut dyn FnMut(Option<Stack>) -> bool,
    ) -> bool {
        match self {
            Slots::Of(list) => list.iter().all(|&s| accept(get(s))),
            Slots::Concat(terms) => terms.iter().all(|t| t.visit(get, remaining, accept)),
            Slots::Filtered(inner, p) => inner.visit(get, remaining, &mut |s| !p.test(s.as_ref()) || accept(s)),
            Slots::Limited(inner, n) => {
                if *n <= 0 {
                    return true;
                }
                let mut left = *n;
                let mut more = true;
                inner.visit(get, remaining, &mut |s| {
                    more = accept(s);
                    left -= 1;
                    more && left > 0
                });
                more && remaining.get().is_some()
            }
            Slots::Contents(inner, component) => inner.visit(get, remaining, &mut |s| {
                let Some(s) = s else { return true };
                component.read(s).into_iter().all(|item| {
                    let next = remaining.get().and_then(|n| n.checked_sub(1));
                    remaining.set(next);
                    next.is_some() && accept(item)
                })
            }),
        }
    }

    /// `replaceSlotItems`: how many slots took an item.
    pub fn replace(&self, access: &mut dyn SlotAccess, items: &mut ItemProvider, selector: &Selector) -> i32 {
        self.edit(access, &mut Action::Replace(items), selector)
    }

    /// Apply a modifier to each selected slot, in order, including empty
    /// slots. Later slots can observe earlier changes to the same holder.
    pub fn modify<A: SlotAccess + ?Sized>(
        &self,
        access: &mut A,
        mut f: impl FnMut(&mut A, Option<Stack>) -> Option<Stack>,
        selector: &Selector,
    ) -> i32 {
        self.edit(access, &mut Action::Modify(&mut |a, stack| Some(Change { stack: f(a, stack), count: 1 })), selector)
    }

    fn edit<A: SlotAccess + ?Sized>(&self, access: &mut A, action: &mut Action<A>, selector: &Selector) -> i32 {
        match self {
            Slots::Of(list) => {
                let mut done = 0;
                for &slot in list {
                    if !action.ready() {
                        break;
                    }
                    let old = access.get(slot);
                    if selector.try_select(old.as_ref())
                        && let Some(change) = action.apply(access, old)
                        && access.set(slot, change.stack)
                    {
                        done += change.count;
                    }
                }
                done
            }
            Slots::Concat(terms) => terms.iter().map(|t| t.edit(access, action, selector)).sum(),
            Slots::Filtered(inner, p) => inner.edit(access, action, &selector.filter(p.clone())),
            Slots::Limited(inner, n) => inner.edit(access, action, &selector.limit(*n)),
            Slots::Contents(inner, component) => {
                // The outside filters count children. The slot source
                // inside the component selects the parents independently.
                inner.edit(
                    access,
                    &mut Action::Modify(&mut |a, s| component.edit(s?, a, action, selector)),
                    &selector.for_owners(),
                )
            }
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
    Tracking { selected: Rc<Cell<i32>>, bytes_left: Rc<Cell<usize>> },
    /// `FilteringSelector`: the predicate, then the selector inside.
    Filtering(Box<Selector>, Arc<ItemPred>),
    /// `LimitingSelector`: the first `limit` slots it meets go to the
    /// selector inside.
    Limiting(Box<Selector>, i32, Rc<Cell<i32>>),
}

impl Selector {
    /// `new TrackingSlotSelector()`, with its count. `/item modify` takes
    /// empty slots too since Java 26.4 (MC-312967).
    pub fn tracking() -> (Self, Rc<Cell<i32>>) {
        let count = Rc::new(Cell::new(0));
        let bytes_left = Rc::new(Cell::new(crate::inventory::components::MAX_FIELD));
        (Selector::Tracking { selected: count.clone(), bytes_left }, count)
    }

    /// Each component selects its own owners. All levels and all target
    /// entities share the command's allowance for newly encoded contents.
    fn for_owners(&self) -> Self {
        Selector::Tracking { selected: Rc::default(), bytes_left: self.bytes_left().clone() }
    }

    fn bytes_left(&self) -> &Rc<Cell<usize>> {
        match self {
            Selector::Tracking { bytes_left, .. } => bytes_left,
            Selector::Filtering(inner, _) | Selector::Limiting(inner, ..) => inner.bytes_left(),
        }
    }

    fn try_select(&self, s: Option<&Stack>) -> bool {
        match self {
            Selector::Tracking { selected, .. } => {
                selected.set(selected.get() + 1);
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

    fn filter(&self, p: Arc<ItemPred>) -> Self {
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

    /// Skip empty offers when appending to a bundle or loading a bolt.
    /// An all-empty cycling source terminates after one pass.
    fn next_non_empty(&mut self) -> Option<Stack> {
        let len = self.items.len();
        let end = if self.cycle { self.next + len } else { len };
        let index = (self.next..end).find(|&i| self.items[i % len].is_some())?;
        self.next = index;
        self.items[index % len]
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
        fn get(&mut self, (_, i): SlotRef) -> Option<Stack> {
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

    #[test]
    fn a_nested_write_charges_all_owners_against_the_same_command_limit() {
        let mut inventory = nine();
        let empty = Stack::new(crate::content::bundle::BUNDLE, 1);
        inventory.0[0] = Some(empty);
        inventory.0[1] = Some(empty);
        let prize = Stack::new(Item::EMERALD, 1);
        let (selector, _) = Selector::tracking();
        let write = |i, inventory: &mut Nine| {
            let slots = Slots::Of(vec![(SlotHolder::Container, i)]);
            let contents = Slots::Contents(Box::new(slots), Component::Bundle);
            contents.replace(inventory, &mut ItemProvider::of(vec![Some(prize)]), &selector)
        };
        let before = selector.bytes_left().get();
        assert_eq!(write(0, &mut inventory), 1);
        let cost = before - selector.bytes_left().get();
        assert!(cost > 1);
        assert_eq!(cost, inventory.0[0].unwrap().payload.unwrap().field().len());
        selector.bytes_left().set(cost - 1);
        assert_eq!(write(1, &mut inventory), 0);
        assert_eq!(inventory.0[1], Some(empty));
        selector.bytes_left().set(cost);
        assert_eq!(write(1, &mut inventory), 1);
        assert_eq!(inventory.0[1], inventory.0[0]);
        assert_eq!(selector.bytes_left().get(), 0);
    }

    #[test]
    fn repeated_group_membership_cannot_create_an_unbounded_menu_or_a_partial_write() {
        let mut registries = Registries::default();
        registries.slot_sources.insert("demo:0".into(), SlotSource::parse(&range("hotbar.0")).unwrap());
        for i in 1..31 {
            let previous = format!("demo:{}", i - 1);
            let repeated = SlotSource::parse(&json!([previous, previous])).unwrap();
            registries.slot_sources.insert(format!("demo:{i}"), repeated);
        }
        let provider = |i: usize| SlotSource::Reference(format!("demo:{i}")).provide(Some(&registries), &|_, _| true);
        let mut inventory = nine();
        assert_eq!(provider(4).items(&mut inventory), vec![inventory.0[0]; 16]);
        let old = inventory.0;
        let mut items = ItemProvider::cycle(vec![Some(Stack::new(Item::APPLE, 1))]);
        assert_eq!(provider(30).replace(&mut inventory, &mut items, &Selector::tracking().0), 0);
        assert_eq!(inventory.0, old);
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
        assert_eq!(slots.items(&mut nine()).len(), 2);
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
