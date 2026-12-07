//! `SlotRanges` (Java's slot names, as `/item` and `/loot replace` take
//! them) and `SlotSources` (the `slot_source` registry and its inline
//! forms).

use serde_json::Value;

use super::predicate::ItemPred;
use super::{Registries, Who, field, full_id};
use crate::inventory::Stack;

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
    Group(Vec<SlotSource>),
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
    /// `SlotSources.CODEC`: an id, a typed object or a list (a group).
    pub fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(id) => Ok(SlotSource::Reference(full_id(id))),
            Value::Array(terms) => Ok(SlotSource::Group(terms.iter().map(Self::parse).collect::<Result<_, _>>()?)),
            _ => Self::typed(v),
        }
    }

    fn typed(v: &Value) -> Result<Self, String> {
        let inner = || field(v, "slot_source").and_then(Self::parse).map(Box::new);
        Ok(match super::number::kind(v)? {
            "group" => SlotSource::Group(match field(v, "terms")? {
                Value::Array(a) => a.iter().map(Self::parse).collect::<Result<_, _>>()?,
                one => vec![Self::parse(one)?],
            }),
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
            SlotSource::Group(terms) => {
                Slots::Concat(terms.iter().map(|t| t.provide_at(registries, exists, depth + 1)).collect())
            }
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
        match self {
            Slots::Of(list) => list.iter().map(|&s| access.get(s)).collect(),
            Slots::Concat(terms) => terms.iter().flat_map(|t| t.items(access)).collect(),
            Slots::Filtered(inner, p) => inner.items(access).into_iter().filter(|s| p.test(s.as_ref())).collect(),
            Slots::Limited(inner, n) => inner.items(access).into_iter().take(*n as usize).collect(),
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

/// What a selector checks a slot's stack for.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    NonEmpty,
    Item(ItemPred),
}

impl Filter {
    fn test(&self, s: Option<&Stack>) -> bool {
        match self {
            Filter::NonEmpty => s.is_some_and(|s| s.count > 0),
            Filter::Item(p) => p.test(s),
        }
    }
}

/// `SlotSelector`: which slots are taken, counting them as it goes. Limits
/// share the count of the selector they narrow, as Java's do.
#[derive(Clone, Debug)]
pub enum Selector {
    Filtering(Vec<Filter>),
    Tracking(Box<Selector>, i32, std::rc::Rc<std::cell::Cell<i32>>),
}

impl Selector {
    /// `SlotSelector.tracking`: any slot (or those passing `filters`), counted.
    pub fn tracking(filters: Vec<Filter>) -> (Self, std::rc::Rc<std::cell::Cell<i32>>) {
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        (Selector::Tracking(Box::new(Selector::Filtering(filters)), i32::MAX, count.clone()), count)
    }

    fn try_select(&self, s: Option<&Stack>) -> bool {
        match self {
            Selector::Filtering(filters) => filters.iter().all(|f| f.test(s)),
            Selector::Tracking(inner, limit, count) => {
                if count.get() < *limit && inner.try_select(s) {
                    count.set(count.get() + 1);
                    true
                } else {
                    false
                }
            }
        }
    }

    fn filter(&self, p: ItemPred) -> Self {
        match self {
            Selector::Filtering(filters) => {
                let mut filters = filters.clone();
                filters.push(Filter::Item(p));
                Selector::Filtering(filters)
            }
            Selector::Tracking(inner, limit, count) => {
                Selector::Tracking(Box::new(inner.filter(p)), *limit, count.clone())
            }
        }
    }

    fn limit(&self, n: i32) -> Self {
        match self {
            Selector::Filtering(_) => {
                Selector::Tracking(Box::new(self.clone()), n, std::rc::Rc::new(std::cell::Cell::new(0)))
            }
            Selector::Tracking(inner, limit, count) if n < *limit => {
                Selector::Tracking(inner.clone(), n, count.clone())
            }
            Selector::Tracking(..) => self.clone(),
        }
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
