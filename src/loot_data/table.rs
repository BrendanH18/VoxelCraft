//! `LootTable`, `LootPool` and the pool entries, for loot tables a data pack
//! supplies (the built-in structure tables roll in `world::loot`, which
//! shares this module's conditions and functions).

use serde_json::Value;

use super::number::{Float, Int};
use super::{Condition, Ctx, Function, Ids, field, full_id, short_id, string};
use crate::inventory::Stack;

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub random_sequence: Option<String>,
    pub pools: Vec<Pool>,
    pub modifier: Option<Function>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pool {
    pub entries: Vec<Entry>,
    pub condition: Option<Condition>,
    pub modifier: Option<Function>,
    pub rolls: Int,
    pub bonus_rolls: Float,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: EntryKind,
    pub weight: i32,
    pub quality: i32,
    pub condition: Option<Condition>,
    pub modifier: Option<Function>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryKind {
    Empty,
    Item(String),
    /// `loot_table`: tables by id, or inline.
    Table(super::HolderSet<TableRef>, bool),
    Tag(Ids, bool),
    Slots(Box<super::slot::SlotSource>),
    /// A dynamic drop needs a supplier from the caller.
    Unsupported(String),
    Alternatives(Vec<Entry>),
    Sequence(Vec<Entry>),
    Group(Vec<Entry>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TableRef {
    Id(String),
    Inline(Box<Table>),
}

/// An expanded entry contributes a separate weighted choice per member.
#[derive(Clone, Copy)]
enum Choice {
    Whole,
    Item(crate::item::Item),
    Table(usize),
}

fn opt_condition(v: &Value) -> Result<Option<Condition>, String> {
    v.get("condition").map(Condition::parse).transpose()
}
fn opt_modifier(v: &Value) -> Result<Option<Function>, String> {
    v.get("modifier").map(Function::parse).transpose()
}

impl Table {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            random_sequence: v.get("random_sequence").and_then(Value::as_str).map(full_id),
            pools: v
                .get("pools")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(Pool::parse)
                .collect::<Result<_, _>>()?,
            modifier: opt_modifier(v)?,
        })
    }

    /// `getRandomItems`: every stack the table yields, split to stack size.
    pub fn roll(&self, ctx: &mut Ctx) -> Vec<Stack> {
        let mut out = Vec::new();
        self.roll_raw(ctx, &[], 0, &mut out);
        // A failed evaluation must not deliver a prefix of its rewards.
        if ctx.remaining_work.is_none() {
            out.clear();
        }
        out
    }

    /// `getRandomItemsRaw`, its stacks passing through `outer` modifiers.
    pub(crate) fn roll_raw(&self, ctx: &mut Ctx, outer: &[&Function], depth: u32, out: &mut Vec<Stack>) {
        if depth > 32 || !ctx.spend(1) {
            return;
        }
        let mut chain: Vec<&Function> = self.modifier.iter().collect();
        chain.extend_from_slice(outer);
        for pool in &self.pools {
            if ctx.remaining_work.is_none() {
                return;
            }
            pool.roll(ctx, &chain, depth, out);
        }
    }
}

impl Pool {
    fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            entries: field(v, "entries")?
                .as_array()
                .ok_or("Not a list")?
                .iter()
                .map(Entry::parse)
                .collect::<Result<_, _>>()?,
            condition: opt_condition(v)?,
            modifier: opt_modifier(v)?,
            rolls: Int::parse(field(v, "rolls")?)?,
            bonus_rolls: v.get("bonus_rolls").map(Float::parse).transpose()?.unwrap_or(Float::Constant(0.0)),
        })
    }

    fn roll(&self, ctx: &mut Ctx, outer: &[&Function], depth: u32, out: &mut Vec<Stack>) {
        if let Some(c) = &self.condition
            && !c.test(ctx)
        {
            return;
        }
        let mut chain: Vec<&Function> = self.modifier.iter().collect();
        chain.extend_from_slice(outer);
        let rolls = self.rolls.get(ctx);
        let bonus = (self.bonus_rolls.get(ctx) * ctx.luck).floor() as i32;
        let rolls = rolls.saturating_add(bonus).max(0) as usize;
        if !ctx.spend(rolls) {
            return;
        }
        for _ in 0..rolls {
            if ctx.remaining_work.is_none() {
                return;
            }
            // `addRandomItem`: expand every entry, then pick by weight.
            let mut valid = Vec::new();
            for e in &self.entries {
                e.expand(ctx, &mut valid);
            }
            let Some(total) = valid.iter().try_fold(0i32, |n, v| n.checked_add(v.1)) else {
                log::warn!("Loot pool weight exceeds the random source's range");
                continue;
            };
            if total == 0 || valid.is_empty() {
                continue;
            }
            let pick = if valid.len() == 1 {
                0
            } else {
                let mut index = ctx.rng.bounded(total as u32) as i32;
                valid
                    .iter()
                    .position(|v| {
                        index -= v.1;
                        index < 0
                    })
                    .unwrap_or(0)
            };
            let (entry, _, choice) = valid[pick];
            entry.create(ctx, &chain, depth, choice, out);
        }
    }
}

impl Entry {
    fn parse(v: &Value) -> Result<Self, String> {
        let int = |k: &str, d: i32| {
            v.get(k).map_or(Ok(d), |n| {
                n.as_i64().and_then(|n| i32::try_from(n).ok()).ok_or_else(|| format!("Not an int: {n}"))
            })
        };
        let children = || -> Result<Vec<Entry>, String> {
            v.get("children").and_then(Value::as_array).into_iter().flatten().map(Entry::parse).collect()
        };
        let t = super::number::kind(v)?;
        let kind = match t {
            "empty" => EntryKind::Empty,
            "item" => EntryKind::Item(full_id(string(v, "name")?)),
            "loot_table" => EntryKind::Table(
                super::HolderSet::parse(field(v, "value")?, TableRef::parse)?,
                super::opt_bool(v, "expand", false)?,
            ),
            "tag" => {
                EntryKind::Tag(Ids::parse(v.get("items").ok_or("No key items")?)?, super::opt_bool(v, "expand", false)?)
            }
            "slots" => EntryKind::Slots(Box::new(super::slot::SlotSource::parse(field(v, "slot_source")?)?)),
            "dynamic" => EntryKind::Unsupported(full_id(t)),
            "alternatives" => EntryKind::Alternatives(children()?),
            "sequence" => EntryKind::Sequence(children()?),
            "group" => EntryKind::Group(children()?),
            other => return Err(format!("Unknown loot pool entry type: {other}")),
        };
        Ok(Self {
            kind,
            weight: int("weight", 1)?,
            quality: int("quality", 0)?,
            condition: opt_condition(v)?,
            modifier: opt_modifier(v)?,
        })
    }

    fn can_run(&self, ctx: &mut Ctx) -> bool {
        self.condition.as_ref().is_none_or(|c| c.test(ctx))
    }

    /// `getWeight(luck)`.
    fn weight(&self, luck: f32) -> i32 {
        ((self.weight as f32 + self.quality as f32 * luck).floor() as i32).max(0)
    }

    /// `expand`: whether the entry ran; its choices go to `valid`.
    fn expand<'e>(&'e self, ctx: &mut Ctx, valid: &mut Vec<(&'e Entry, i32, Choice)>) -> bool {
        if !ctx.spend(1) || !self.can_run(ctx) {
            return false;
        }
        match &self.kind {
            EntryKind::Alternatives(children) => children.iter().any(|c| c.expand(ctx, valid)),
            EntryKind::Sequence(children) => children.iter().all(|c| c.expand(ctx, valid)),
            EntryKind::Group(children) => {
                for c in children {
                    c.expand(ctx, valid);
                }
                true
            }
            EntryKind::Tag(ids, true) => {
                // Each item of the tag is its own choice, of the entry's weight.
                let w = self.weight(ctx.luck);
                if w > 0 {
                    let items = tag_items(ids);
                    if !ctx.spend(items.len()) {
                        return false;
                    }
                    valid.extend(items.into_iter().map(|item| (self, w, Choice::Item(item))));
                }
                true
            }
            EntryKind::Table(tables, true) => {
                let w = self.weight(ctx.luck);
                if w > 0
                    && let Some(tables) = tables.resolve(ctx.registries)
                {
                    if !ctx.spend(tables.len()) {
                        return false;
                    }
                    valid.extend((0..tables.len()).map(|i| (self, w, Choice::Table(i))));
                }
                true
            }
            _ => {
                let w = self.weight(ctx.luck);
                if w > 0 {
                    valid.push((self, w, Choice::Whole));
                }
                true
            }
        }
    }

    fn create(&self, ctx: &mut Ctx, outer: &[&Function], depth: u32, chosen: Choice, out: &mut Vec<Stack>) {
        let mut chain: Vec<&Function> = self.modifier.iter().collect();
        chain.extend_from_slice(outer);
        let mut emit = |s: Stack, ctx: &mut Ctx, known: bool| {
            if !ctx.spend(chain.len() + 1) {
                return;
            }
            let mut s = Some(s);
            for f in &chain {
                s = f.apply(s, ctx);
            }
            if let Some(mut s) = s.filter(|s| known && s.count > 0) {
                let max = s.item.max_stack().max(1);
                if out.len() + s.count.div_ceil(max) as usize > 65_536 {
                    log::warn!("Loot table produced more than 65536 stacks");
                    ctx.remaining_work = None;
                    return;
                }
                while s.count > max {
                    out.push(Stack { count: max, ..s });
                    s.count -= max;
                }
                out.push(s);
            }
        };
        match &self.kind {
            EntryKind::Item(id) => {
                let item = super::item_of(id);
                emit(Stack::new(item.unwrap_or(crate::item::Item::STICK), 1), ctx, item.is_some());
            }
            EntryKind::Tag(ids, expand) => {
                if *expand {
                    if let Choice::Item(item) = chosen {
                        emit(Stack::new(item, 1), ctx, true);
                    }
                } else {
                    for item in tag_items(ids) {
                        emit(Stack::new(item, 1), ctx, true);
                    }
                }
            }
            EntryKind::Slots(source) => {
                for s in source.copies(ctx).into_iter().flatten().filter(|s| s.count > 0) {
                    emit(s, ctx, true);
                }
            }
            EntryKind::Table(tables, _) => {
                let Some(tables) = tables.resolve(ctx.registries) else { return };
                let tables = match chosen {
                    Choice::Table(i) => tables.get(i).map(std::slice::from_ref).unwrap_or_default(),
                    _ => tables,
                };
                for t in tables {
                    if ctx.remaining_work.is_none() {
                        return;
                    }
                    // v1.8 Track 1: an id no pack has is Java's built-in
                    // table (block, mob, gameplay, chest), rolled in this
                    // context like any other.
                    let resolved = match t {
                        TableRef::Inline(t) => Some(t.as_ref()),
                        TableRef::Id(id) => match ctx.registries {
                            // A reload during the roll must not change how
                            // this table resolves a nested reference.
                            Some(r) if r.removed_tables.contains(id) => None,
                            Some(r) => r.loot_tables.get(id).map(AsRef::as_ref).or_else(|| super::builtin::table(id)),
                            None => super::builtin::referenced(id),
                        },
                    };
                    if let Some(table) = resolved {
                        table.roll_raw(ctx, &chain, depth + 1, out);
                    }
                }
            }
            EntryKind::Empty | EntryKind::Unsupported(_) => {}
            EntryKind::Alternatives(_) | EntryKind::Sequence(_) | EntryKind::Group(_) => {}
        }
    }
}

impl TableRef {
    fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(s) => Ok(TableRef::Id(full_id(s))),
            other => Ok(TableRef::Inline(Box::new(Table::parse(other)?))),
        }
    }
}

/// The game's items in an item holder set.
fn tag_items(ids: &Ids) -> Vec<crate::item::Item> {
    let names: Vec<String> = match ids {
        Ids::List(l) => l.clone(),
        Ids::Tag(t) => crate::commands::tags::values("item", short_id(t)),
    };
    names.iter().filter_map(|n| super::item_of(n.as_str())).collect()
}
