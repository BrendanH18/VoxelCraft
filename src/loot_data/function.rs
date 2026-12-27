//! `LootItemFunction`: Java 26.3's `LootItemFunctions`, the types an item
//! modifier file, a loot table's `functions` and `/item modify` use.
//!
//! A function that doesn't run here (book content, fireworks, banner
//! patterns, container contents, custom model data) leaves the stack
//! as it was; the verification record lists them. v1.8 Track 1: stacks
//! keep `custom_data`, and `copy_components`, `copy_state`,
//! `copy_custom_data` and `set_custom_data` run. v1.14 Track 6: so do
//! `set_attributes` and `toggle_tooltips`.

use serde_json::Value;

use super::condition::{Input, equipment_level, stack_level};
use super::number::{Float, Int, IntLimit, kind};
use super::predicate::ItemPred;
use super::{Condition, Ctx, Who, field, full_id, opt_bool, short_id, string};
use crate::inventory::{Stack, own};
use crate::item::Item;

/// A function and its optional `condition`.
#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub condition: Option<Condition>,
    pub kind: Kind,
}

/// `ApplyBonusCount`'s formulas.
#[derive(Clone, Debug, PartialEq)]
pub enum Formula {
    Binomial { extra: i32, probability: f32 },
    OreDrops,
    Uniform { multiplier: i32 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// An item modifier named by id.
    Reference(String),
    Sequence(super::HolderSet<Function>),
    SetCount(Int, bool),
    SetItem(String),
    EnchantWithLevels(Int, Option<super::Ids>),
    /// The holder set and `only_compatible`.
    EnchantRandomly(Option<super::Ids>, bool),
    SetEnchantments(Vec<(String, Int)>, bool),
    SmeltItem(bool),
    EnchantedCountIncrease(String, Float, i32),
    SetDamage(Float, bool),
    /// `custom_name` or `item_name`, from text or an entity's name.
    /// v1.8 Track 5: the name's component JSON, kept for its styles.
    SetName(Option<Value>, Option<Who>, bool),
    SetLore(super::lore::SetLore),
    CopyName(Option<Who>),
    ExplorationMap(Value),
    SetStewEffect(Vec<(String, Int)>),
    Filtered(Box<ItemPred>, Option<Box<Function>>, Option<Box<Function>>),
    LimitCount(IntLimit),
    ApplyBonus(String, Formula),
    ExplosionDecay,
    SetPotion(String),
    SetRandomPotion(Option<super::Ids>),
    SetInstrument(String),
    SetComponents(serde_json::Map<String, Value>),
    SetOminousBottleAmplifier(Int),
    /// v1.8 Track 1: `copy_components`: the source, and the `include`
    /// and `exclude` lists (namespaced component ids).
    CopyComponents(Source, Option<Vec<String>>, Option<Vec<String>>),
    /// v1.8 Track 1: `copy_state`: the block and the properties to copy.
    CopyState(String, Vec<String>),
    /// v1.8 Track 1: `copy_custom_data`: the NBT source and its
    /// operations.
    CopyCustomData(NbtSource, Vec<CopyOp>),
    /// v1.8 Track 1: `set_custom_data`: the compound merged in.
    SetCustomData(crate::nbt::Compound),
    /// v1.14 Track 6: `set_attributes`: the modifiers, and whether they
    /// replace the stack's.
    SetAttributes(Vec<AttributeEntry>, bool),
    /// v1.14 Track 6: `toggle_tooltips`: component ids, and whether each
    /// one's lines show.
    ToggleTooltips(Vec<(String, bool)>),
    Discard,
    /// A type whose component the game doesn't keep: no change.
    Unsupported(String),
}

/// `LootContextArg`: where `copy_components` and a context NBT provider
/// read from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    BlockEntity,
    Entity(Who),
    Tool,
}

impl Source {
    /// One of `LootContext.EntityTarget`, `BlockEntityTarget` or (when
    /// `tool` is allowed) `ItemStackTarget`.
    fn parse(v: &Value, tool: bool) -> Result<Self, String> {
        match v.as_str() {
            Some("block_entity") => Ok(Source::BlockEntity),
            Some("tool") if tool => Ok(Source::Tool),
            _ => Who::parse(v).map(Source::Entity),
        }
    }
}

/// `NbtProviders.CODEC`: a context target written inline or as
/// `{type: context, target}`, or `{type: storage, source}`.
#[derive(Clone, Debug, PartialEq)]
pub enum NbtSource {
    Context(Source),
    Storage(String),
}

impl NbtSource {
    fn parse(v: &Value) -> Result<Self, String> {
        if v.is_string() {
            return Source::parse(v, false).map(NbtSource::Context);
        }
        match kind(v)? {
            "context" => Source::parse(field(v, "target")?, false).map(NbtSource::Context),
            "storage" => Ok(NbtSource::Storage(full_id(string(v, "source")?))),
            other => Err(format!("Unknown NBT provider type: {other}")),
        }
    }

    /// `NbtProvider.get`.
    fn get(&self, ctx: &Ctx) -> Option<crate::nbt::Tag> {
        let data = match self {
            NbtSource::Storage(id) => ctx.env.storage(id),
            NbtSource::Context(Source::BlockEntity) => ctx.env.block_entity_nbt(ctx.block_entity?),
            NbtSource::Context(Source::Entity(who)) => ctx.env.entity_nbt(ctx.entity(*who)?),
            NbtSource::Context(Source::Tool) => None,
        };
        data.map(crate::nbt::Tag::Compound)
    }
}

/// `CopyCustomDataFunction.MergeStrategy`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Merge {
    Replace,
    Append,
    Merge,
}

/// `CopyCustomDataFunction.CopyOperation`.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyOp {
    pub source: crate::commands::nbt_path::NbtPath,
    pub target: crate::commands::nbt_path::NbtPath,
    pub op: Merge,
}

impl CopyOp {
    fn parse(v: &Value) -> Result<Self, String> {
        let path = |key: &str| -> Result<crate::commands::nbt_path::NbtPath, String> {
            let text = string(v, key)?;
            let mut r = crate::commands::reader::Reader::new(text, &[]);
            let path =
                crate::commands::nbt_path::NbtPath::parse(&mut r).map_err(|_| format!("Invalid NBT path: {text}"))?;
            if r.at < text.len() {
                return Err(format!("Invalid NBT path: {text}"));
            }
            Ok(path)
        };
        let op = match string(v, "op")? {
            "replace" => Merge::Replace,
            "append" => Merge::Append,
            "merge" => Merge::Merge,
            other => return Err(format!("Unknown merge strategy: {other}")),
        };
        Ok(Self { source: path("source")?, target: path("target")?, op })
    }

    /// `CopyOperation.apply`: a path that finds nothing, or a target the
    /// operation can't write, changes nothing.
    fn apply(&self, target: &mut crate::nbt::Tag, source: &crate::nbt::Tag) {
        let Ok(found) = self.source.get(source) else { return };
        let Some(last) = found.last() else { return };
        let _ = match self.op {
            Merge::Replace => self.target.set(target, last),
            Merge::Append => self.target.insert(-1, target, &found),
            Merge::Merge => {
                let mut merged = 0;
                for with in found.iter().filter_map(crate::nbt::Tag::as_compound) {
                    merged += self.target.merge(target, with).unwrap_or(0);
                }
                Ok(merged)
            }
        };
    }
}

/// A list of ids (`DataComponentType.CODEC.listOf()`), namespaced.
fn id_list(v: &Value, key: &str) -> Result<Option<Vec<String>>, String> {
    v.get(key)
        .map(|l| {
            l.as_array()
                .ok_or_else(|| format!("Not a list: {l}"))?
                .iter()
                .map(|e| e.as_str().map(full_id).ok_or_else(|| format!("Not an id: {e}")))
                .collect()
        })
        .transpose()
}

/// v1.14 Track 6: `SetAttributesFunction.Modifier`.
#[derive(Clone, Debug, PartialEq)]
pub struct AttributeEntry {
    id: String,
    attribute: &'static str,
    operation: crate::entity::attributes::Operation,
    pub(super) amount: Float,
    /// One is drawn each time.
    slots: Vec<own::SlotGroup>,
}

impl AttributeEntry {
    fn parse(v: &Value, input: Input) -> Result<Self, String> {
        let slot = |v: &Value| {
            let name = v.as_str().ok_or("Not a string")?;
            own::SlotGroup::from_name(name).ok_or_else(|| format!("Unknown element name:{name}"))
        };
        let slots = match field(v, "slot")? {
            Value::Array(a) => a.iter().map(slot).collect::<Result<Vec<_>, String>>()?,
            one => vec![slot(one)?],
        };
        if slots.is_empty() {
            return Err("List must have contents".into());
        }
        let (attribute, operation) = (string(v, "attribute")?, string(v, "operation")?);
        Ok(Self {
            id: full_id(string(v, "id")?),
            attribute: crate::entity::attributes::by_id(attribute)
                .ok_or_else(|| format!("Unknown registry key: {attribute}"))?
                .id,
            operation: crate::entity::attributes::operation_from(operation)
                .ok_or_else(|| format!("Unknown element name:{operation}"))?,
            amount: input.float(field(v, "amount")?)?,
            slots,
        })
    }
}

/// `LootItemFunctions.CODEC`: an id, a typed object, or a list (a sequence).
impl Function {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Input::Json.function(v)
    }

    pub fn parse_file(v: &Value) -> Result<Self, String> {
        Input::Json.modifier(v)
    }
}

impl Input {
    pub(super) fn function(self, v: &Value) -> Result<Function, String> {
        match v {
            Value::String(id) => Ok(Function { condition: None, kind: Kind::Reference(full_id(id)) }),
            Value::Array(_) => Ok(Function {
                condition: None,
                kind: Kind::Sequence(super::HolderSet::parse(v, |v| self.function(v))?),
            }),
            _ => self.typed_function(v),
        }
    }

    /// An item modifier file: a typed object or a list.
    pub(crate) fn modifier(self, v: &Value) -> Result<Function, String> {
        if v.is_string() {
            return Err(format!("Not an item modifier: {v}"));
        }
        self.function(v)
    }

    fn typed_function(self, v: &Value) -> Result<Function, String> {
        let condition = v.get("condition").map(|v| self.condition(v)).transpose()?;
        let int = |k: &str| self.int(field(v, k)?);
        let float = |k: &str| self.float(field(v, k)?);
        let sub = |k: &str| v.get(k).map(|v| self.function(v).map(Box::new)).transpose();
        let who = |k: &str| v.get(k).map(super::Who::parse).transpose();
        let t = kind(v)?;
        let kind = match t {
            "sequence" => Kind::Sequence(super::HolderSet::parse(field(v, "functions")?, |v| self.function(v))?),
            "set_count" => Kind::SetCount(int("count")?, opt_bool(v, "add", false)?),
            "set_item" => Kind::SetItem(full_id(string(v, "item")?)),
            "enchant_with_levels" => Kind::EnchantWithLevels(int("levels")?, super::enchantments::parse(v)?),
            "enchant_randomly" => {
                Kind::EnchantRandomly(super::enchantments::parse(v)?, opt_bool(v, "only_compatible", true)?)
            }
            "set_enchantments" => Kind::SetEnchantments(
                v.get("enchantments")
                    .map(|m| {
                        m.as_object()
                            .ok_or("Not a map")?
                            .iter()
                            .map(|(k, l)| Ok((full_id(k), self.int(l)?)))
                            .collect::<Result<Vec<_>, String>>()
                    })
                    .transpose()?
                    .unwrap_or_default(),
                opt_bool(v, "add", false)?,
            ),
            "furnace_smelt" => Kind::SmeltItem(opt_bool(v, "use_input_count", true)?),
            "enchanted_count_increase" => Kind::EnchantedCountIncrease(
                full_id(string(v, "enchantment")?),
                float("count")?,
                v.get("limit").and_then(Value::as_i64).unwrap_or(0) as i32,
            ),
            "set_damage" => Kind::SetDamage(float("damage")?, opt_bool(v, "add", false)?),
            "set_name" => Kind::SetName(
                v.get("name").filter(|n| text_of(n).is_some()).cloned(),
                who("entity")?,
                match v.get("target").and_then(Value::as_str) {
                    None | Some("custom_name") => false,
                    Some("item_name") => true,
                    Some(o) => return Err(format!("Unknown set_name target: {o}")),
                },
            ),
            "set_lore" => Kind::SetLore(super::lore::SetLore::parse(v)?),
            "copy_name" => Kind::CopyName(match string(v, "source")? {
                "block_entity" => None,
                _ => Some(super::Who::parse(field(v, "source")?)?),
            }),
            "exploration_map" => Kind::ExplorationMap(v.clone()),
            "set_stew_effect" => Kind::SetStewEffect(
                v.get("effects")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|e| Ok((full_id(string(e, "type")?), self.int(field(e, "duration")?)?)))
                    .collect::<Result<_, String>>()?,
            ),
            "filtered" => {
                Kind::Filtered(Box::new(ItemPred::parse(field(v, "item_filter")?)?), sub("on_pass")?, sub("on_fail")?)
            }
            "limit_count" => Kind::LimitCount(self.int_limit(field(v, "limit")?)?),
            "apply_bonus" => {
                let p = v.get("parameters");
                let num =
                    |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_f64).ok_or_else(|| format!("No key {k}"));
                let formula = match short_id(string(v, "formula")?) {
                    "binomial_with_bonus_count" => {
                        Formula::Binomial { extra: num("extra")? as i32, probability: num("probability")? as f32 }
                    }
                    "ore_drops" => Formula::OreDrops,
                    "uniform_bonus_count" => Formula::Uniform { multiplier: num("bonusMultiplier")? as i32 },
                    f => return Err(format!("Unknown formula: {f}")),
                };
                Kind::ApplyBonus(full_id(string(v, "enchantment")?), formula)
            }
            "explosion_decay" => Kind::ExplosionDecay,
            "set_potion" => Kind::SetPotion(full_id(string(v, "id")?)),
            "set_random_potion" => Kind::SetRandomPotion(v.get("options").map(super::Ids::parse).transpose()?),
            "set_instrument" => Kind::SetInstrument(string(v, "options")?.to_string()),
            "set_components" => Kind::SetComponents(field(v, "components")?.as_object().ok_or("Not a map")?.clone()),
            "set_ominous_bottle_amplifier" => Kind::SetOminousBottleAmplifier(int("amplifier")?),
            "discard" => Kind::Discard,
            "copy_components" => Kind::CopyComponents(
                Source::parse(field(v, "source")?, true)?,
                id_list(v, "include")?,
                id_list(v, "exclude")?,
            ),
            "copy_state" => Kind::CopyState(
                full_id(string(v, "block")?),
                field(v, "properties")?
                    .as_array()
                    .ok_or("Not a list")?
                    .iter()
                    .map(|p| p.as_str().map(String::from).ok_or_else(|| format!("Not a string: {p}")))
                    .collect::<Result<_, _>>()?,
            ),
            "copy_custom_data" => Kind::CopyCustomData(
                NbtSource::parse(field(v, "source")?)?,
                field(v, "ops")?.as_array().ok_or("Not a list")?.iter().map(CopyOp::parse).collect::<Result<_, _>>()?,
            ),
            // `TagParser.LENIENT_CODEC`: SNBT text, or the compound itself.
            "set_custom_data" => Kind::SetCustomData(match field(v, "tag")? {
                Value::String(text) => match crate::nbt::parse(text) {
                    Ok(crate::nbt::Tag::Compound(c)) => c,
                    _ => return Err(format!("Not a compound tag: {text}")),
                },
                tag @ Value::Object(_) => match super::json_nbt(tag) {
                    crate::nbt::Tag::Compound(c) => c,
                    _ => return Err("Not a compound tag".into()),
                },
                other => return Err(format!("Not a compound tag: {other}")),
            }),
            "set_attributes" => Kind::SetAttributes(
                field(v, "modifiers")?
                    .as_array()
                    .ok_or("Not a list")?
                    .iter()
                    .map(|v| AttributeEntry::parse(v, self))
                    .collect::<Result<_, _>>()?,
                opt_bool(v, "replace", true)?,
            ),
            "toggle_tooltips" => Kind::ToggleTooltips(
                field(v, "toggles")?
                    .as_object()
                    .ok_or("Not a map")?
                    .iter()
                    .map(|(k, on)| Ok((full_id(k), super::json_bool(on).ok_or("Not a boolean")?)))
                    .collect::<Result<_, String>>()?,
            ),
            "set_contents"
            | "modify_contents"
            | "set_loot_table"
            | "fill_player_head"
            | "set_banner_pattern"
            | "set_random_dyes"
            | "set_fireworks"
            | "set_firework_explosion"
            | "set_book_cover"
            | "set_written_book_pages"
            | "set_writable_book_pages"
            | "set_custom_model_data" => Kind::Unsupported(full_id(t)),
            other => return Err(format!("Unknown loot function type: {other}")),
        };
        Ok(Function { condition, kind })
    }
}

impl Function {
    /// `LootItemFunction.apply`: the stack after the function, `None` for
    /// an empty one.
    pub fn apply(&self, stack: Option<Stack>, ctx: &mut Ctx) -> Option<Stack> {
        if !ctx.spend(1) || self.condition.as_ref().is_some_and(|c| !c.test(ctx)) {
            return stack;
        }
        let result = self.run(stack, ctx);
        if ctx.exhausted() { stack } else { result }
    }

    fn run(&self, stack: Option<Stack>, ctx: &mut Ctx) -> Option<Stack> {
        match &self.kind {
            Kind::Reference(id) => {
                let registries = ctx.registries;
                let Some(f) = registries.and_then(|r| r.item_modifiers.get(id)) else { return stack };
                let key = format!("item_modifier:{id}");
                if !ctx.enter(&key) {
                    return stack;
                }
                let out = f.apply(stack, ctx);
                ctx.leave();
                out
            }
            Kind::Sequence(list) => {
                list.resolve(ctx.registries).unwrap_or_default().iter().fold(stack, |s, f| f.apply(s, ctx))
            }
            Kind::Filtered(filter, pass, fail) => {
                let next = if filter.test(stack.as_ref()) { pass } else { fail };
                match next {
                    Some(f) => f.apply(stack, ctx),
                    None => stack,
                }
            }
            Kind::Discard => None,
            _ => {
                let mut s = stack?;
                self.change(&mut s, ctx).then_some(s).filter(|s| s.count > 0)
            }
        }
    }

    /// The functions that change a present stack; false empties it.
    fn change(&self, s: &mut Stack, ctx: &mut Ctx) -> bool {
        let name = crate::content::advanced_tooltip::java_id(s);
        let name = short_id(&name).to_string();
        match &self.kind {
            Kind::SetCount(count, add) => {
                let v = count.get(ctx) as i64 + if *add { s.count as i64 } else { 0 };
                s.count = v.clamp(0, 255) as u8;
            }
            Kind::SetItem(id) => match super::item_of(id) {
                Some(item) => s.item = item,
                None => return false,
            },
            Kind::EnchantWithLevels(levels, options) => {
                let cost = levels.get(ctx);
                crate::world::loot::enchant_with_cost(s, &name, cost, options.as_ref(), ctx);
            }
            Kind::EnchantRandomly(options, compatible) => {
                crate::world::loot::enchant_random(s, &name, *compatible, options.as_ref(), ctx);
            }
            Kind::SetEnchantments(list, add) => {
                if s.item == Item::BOOK {
                    s.item = Item::ENCHANTED_BOOK;
                }
                for (id, level) in list {
                    let Some(e) = crate::enchant::Enchantment::from_name(short_id(id)) else { continue };
                    let base = if *add { s.enchants.level(e) as i32 } else { 0 };
                    let level = (base.saturating_add(level.get(ctx))).clamp(0, 255);
                    s.enchants.set(e, level as u8);
                }
            }
            Kind::SmeltItem(use_count) => {
                if let Some(out) = crate::world::furnace::smelt(s.item) {
                    let n = if *use_count { s.count } else { 1 };
                    *s = Stack::new(out, n.min(out.max_stack()));
                }
            }
            Kind::EnchantedCountIncrease(enchantment, count, limit) => {
                let Some(attacker) = ctx.attacker else { return true };
                let level = equipment_level(attacker, enchantment);
                if level == 0 {
                    return true;
                }
                let add = level as f32 * count.get(ctx);
                let total = (s.count as i32 + super::number::java_round(add)).clamp(0, 255);
                s.count = total as u8;
                if *limit > 0 {
                    s.count = s.count.min((*limit).min(255) as u8);
                }
            }
            Kind::SetDamage(damage, add) => {
                if let Some(max) = s.durability().filter(|&m| m > 0) {
                    let base = if *add { 1.0 - s.damage as f32 / max as f32 } else { 0.0 };
                    let pct = 1.0 - (damage.get(ctx) + base).clamp(0.0, 1.0);
                    s.damage = (pct * max as f32).floor() as u16;
                }
            }
            Kind::SetName(text, who, item_name) => {
                let text = match who {
                    // An entity's name resolves `@s`-style text; the game
                    // keeps names plain, so the text stays as written.
                    Some(_) | None => text.clone(),
                };
                if let Some(text) = text {
                    if *item_name {
                        // v1.14 Track 6: any text; a translation key alone
                        // is `Stack::item_name`.
                        let key = text_of(&text).and_then(|t| crate::inventory::ItemName::new(&t));
                        if let Some(n) = key.filter(|n| text["translate"].as_str() == Some(n.key())) {
                            s.item_name = Some(n);
                        } else if let Ok(with) = s.with_own("item_name", Some(&text)) {
                            *s = with;
                        }
                    } else if let Some(name) = crate::text::from_json(&text) {
                        s.name = crate::inventory::StackName::styled(&name).unwrap_or_default();
                    }
                }
            }
            Kind::SetLore(lore) => lore.apply(s, ctx),
            Kind::CopyName(who) => {
                if let Some(name) = who.and_then(|w| ctx.entity(w)).and_then(|e| e.custom_name.clone()) {
                    s.name = crate::inventory::StackName::new(&name).unwrap_or_default();
                }
            }
            Kind::ExplorationMap(raw) => {
                if let Some(origin) = ctx.origin
                    && let Some(mapped) = ctx.env.exploration_map(*s, raw, origin)
                {
                    *s = mapped;
                }
            }
            Kind::SetStewEffect(effects) => {
                if s.item == Item::SUSPICIOUS_STEW && !effects.is_empty() {
                    let (id, duration) = &effects[ctx.rng.bounded(effects.len() as u32) as usize];
                    let duration = duration.get(ctx);
                    if let Some(effect) = crate::simulation::effects::Effect::from_id(short_id(id)) {
                        let ticks = if effect.is_instantaneous() { duration } else { duration.saturating_mul(20) };
                        let mut all = s.stew_effects();
                        all.push((effect, ticks.max(0) as u32));
                        let json = crate::inventory::own::stew_json(&all);
                        if let Ok(with) = s.with_own("suspicious_stew_effects", Some(&json)) {
                            *s = with;
                        }
                    }
                }
            }
            Kind::SetAttributes(entries, replace) => {
                let mut all = if *replace { Vec::new() } else { s.modifiers() };
                for e in entries {
                    let slot = e.slots[ctx.rng.bounded(e.slots.len() as u32) as usize];
                    let amount = f64::from(e.amount.get(ctx));
                    // `ItemAttributeModifiers.withModifierAdded`.
                    all.retain(|m| m.attribute != e.attribute || m.id != e.id);
                    all.push(own::Modifier {
                        attribute: e.attribute,
                        id: e.id.clone(),
                        amount,
                        operation: e.operation,
                        slot,
                        display: own::Display::Default,
                    });
                }
                if let Ok(with) = s.with_own("attribute_modifiers", Some(&own::modifiers_json(&all))) {
                    *s = with;
                }
            }
            Kind::LimitCount(limit) => s.count = limit.apply(ctx, s.count as i32).clamp(0, 255) as u8,
            Kind::ApplyBonus(enchantment, formula) => {
                let level = match &ctx.tool {
                    Some(Some(tool)) => stack_level(tool, enchantment),
                    _ => 0,
                };
                let count = s.count as i32;
                let new = match formula {
                    Formula::Binomial { extra, probability } => {
                        let trials = level.saturating_add(*extra).max(0) as usize;
                        if !ctx.spend(trials) {
                            return true;
                        }
                        let mut c = count;
                        for _ in 0..trials {
                            if ctx.rng.float() < *probability {
                                c += 1;
                            }
                        }
                        c
                    }
                    Formula::OreDrops if level > 0 => {
                        count * ((ctx.rng.bounded(level as u32 + 2) as i32 - 1).max(0) + 1)
                    }
                    Formula::OreDrops => count,
                    Formula::Uniform { multiplier } => {
                        let bound = multiplier.saturating_mul(level).saturating_add(1).max(1);
                        count.saturating_add(ctx.rng.bounded(bound as u32) as i32)
                    }
                };
                s.count = new.clamp(0, 255) as u8;
            }
            Kind::ExplosionDecay => {
                if let Some(r) = ctx.explosion_radius {
                    let p = 1.0 / r;
                    let mut kept = 0;
                    for _ in 0..s.count {
                        if ctx.rng.float() <= p {
                            kept += 1;
                        }
                    }
                    s.count = kept;
                }
            }
            Kind::SetPotion(id) => {
                if let Some(p) = crate::potion::Potion::from_id(id) {
                    set_potion(s, &name, p);
                }
            }
            Kind::SetRandomPotion(options) => {
                let all: std::borrow::Cow<'_, [crate::potion::Potion]> = match options {
                    Some(super::Ids::List(ids)) => {
                        ids.iter().filter_map(|i| crate::potion::Potion::from_id(i)).collect()
                    }
                    Some(super::Ids::Tag(tag)) => {
                        let Some(all) = ctx.registries.and_then(|r| r.potion_tags.get(tag)) else { return true };
                        std::borrow::Cow::Borrowed(all)
                    }
                    None => crate::potion::Potion::all().collect(),
                };
                if !all.is_empty() {
                    let p = all[ctx.rng.bounded(all.len() as u32) as usize];
                    set_potion(s, &name, p);
                }
            }
            Kind::SetInstrument(options) => {
                let variants = match short_id(options.trim_start_matches('#')) {
                    "regular_goat_horns" | "goat_horns" => Some(0..4),
                    "screaming_goat_horns" => Some(4..8),
                    _ => None,
                };
                if let Some(range) = variants
                    && (Item::GOAT_HORN.0..Item::GOAT_HORN.0 + 8).contains(&s.item.0)
                {
                    let pick = range.start + ctx.rng.bounded((range.end - range.start) as u32) as u16;
                    s.item = Item(Item::GOAT_HORN.0 + pick);
                }
            }
            Kind::SetComponents(components) => {
                if let Some(changed) = set_components(s, components) {
                    *s = changed;
                }
            }
            Kind::SetOminousBottleAmplifier(amplifier) => {
                let a = amplifier.get(ctx).clamp(0, 4) as u8;
                if crate::world::trial::ominous_amplifier(s.item).is_some() {
                    s.item = crate::world::trial::ominous_bottle(a);
                }
            }
            Kind::CopyComponents(source, include, exclude) => {
                // `DataComponentGetter`: the source's components as an item
                // stack's tag writes them.
                let from = match source {
                    // A block entity has no `block_state` component: the
                    // donor item's (a hive's honey) is `copy_state`'s.
                    Source::BlockEntity => ctx.block_entity_item.as_ref().map(|i| {
                        let mut c = stack_components(i);
                        c.remove("minecraft:block_state");
                        c
                    }),
                    Source::Tool => ctx.tool.flatten().as_ref().map(stack_components),
                    Source::Entity(who) => ctx.entity(*who).map(entity_components),
                };
                let Some(from) = from else { return true };
                let keep = |id: &str| {
                    include.as_ref().is_none_or(|l| l.iter().any(|i| i == id))
                        && !exclude.as_ref().is_some_and(|l| l.iter().any(|i| i == id))
                };
                if let Some(changed) = copy_components(s, &from, keep) {
                    *s = changed;
                }
            }
            Kind::CopyState(block, properties) => {
                let Some(state) = &ctx.block_state else { return true };
                // The properties of `block`'s state definition that the
                // broken state has (`hasProperty`).
                let known = crate::commands::blocks::property_names(short_id(block));
                let copied: Vec<(&str, &str)> = properties
                    .iter()
                    .filter(|p| known.as_ref().is_none_or(|k| k.iter().any(|n| n == p)))
                    .filter_map(|p| Some((p.as_str(), state.property(p)?)))
                    .collect();
                if let Some(changed) = copy_state(s, &copied) {
                    *s = changed;
                }
            }
            Kind::CopyCustomData(source, ops) => {
                let Some(from) = source.get(ctx) else { return true };
                let before = s.extra.and_then(|e| e.get().custom_data()).unwrap_or_default();
                let mut data = crate::nbt::Tag::Compound(before.clone());
                for op in ops {
                    op.apply(&mut data, &from);
                }
                if let crate::nbt::Tag::Compound(data) = data
                    && data != before
                {
                    *s = crate::inventory::extra::with_extra(*s, |e| e.set_custom_data(data));
                }
            }
            Kind::SetCustomData(tag) => {
                let mut data =
                    crate::nbt::Tag::Compound(s.extra.and_then(|e| e.get().custom_data()).unwrap_or_default());
                merge_compound(&mut data, tag);
                if let crate::nbt::Tag::Compound(data) = data {
                    *s = crate::inventory::extra::with_extra(*s, |e| e.set_custom_data(data));
                }
            }
            Kind::ToggleTooltips(toggles) => {
                let mut display = s.extra.and_then(|e| e.get().tooltip_display.clone()).unwrap_or_default();
                for (id, shown) in toggles {
                    display.hidden_components.retain(|c| c != id);
                    if !shown {
                        display.hidden_components.push(id.clone());
                    }
                }
                let display = (display != Default::default()).then_some(display);
                *s = crate::inventory::extra::with_extra(*s, |e| e.tooltip_display = display);
            }
            Kind::Unsupported(_) => {}
            Kind::Reference(_) | Kind::Sequence(_) | Kind::Filtered(..) | Kind::Discard => unreachable!(),
        }
        true
    }
}

/// `set_potion` on the game's potion items: a potion's item carries it, a
/// tipped arrow or lingering potion its `entity_data`.
pub fn set_potion(s: &mut Stack, name: &str, potion: crate::potion::Potion) {
    // v1.14 Track 6: `PotionContents.withPotion` keeps its colour, effects
    // and name; any other item takes the component.
    let holds = s.potion_contents();
    let set = s.own().is_some_and(|o| o.potion.is_some());
    if set || holds.is_none() {
        let holds = holds.map(std::borrow::Cow::into_owned).unwrap_or_default();
        let with = own::PotionContents { potion: Some(potion), ..holds };
        if let Ok(changed) = s.with_own("potion_contents", Some(&own::potion_json(&with))) {
            *s = changed;
        }
        return;
    }
    match name {
        "lingering_potion" | "tipped_arrow" => s.entity_data = u32::from(potion.0) + 1,
        "splash_potion" => s.item = Item::splash_potion(potion),
        "potion" => s.item = Item::potion(potion),
        _ if crate::potion::Potion::all().any(|p| Item::potion(p) == s.item) => s.item = Item::potion(potion),
        _ if crate::potion::Potion::all().any(|p| Item::splash_potion(p) == s.item) => {
            s.item = Item::splash_potion(potion)
        }
        _ => {}
    }
}

/// `set_components`: the components the game keeps, written as `/give`'s
/// item argument would set them; a `!name` removes one.
pub(crate) fn set_components(s: &Stack, components: &serde_json::Map<String, Value>) -> Option<Stack> {
    let mut tag = crate::commands::entity_nbt::stack_tag(s);
    let mut own = tag.compound("components").cloned().unwrap_or_default();
    let mut extra = Vec::new();
    for (k, v) in components {
        if let Some(removed) = k.strip_prefix('!') {
            own.remove(&full_id(removed));
            own.put(format!("!{}", full_id(removed)), crate::nbt::Tag::Compound(Default::default()));
            continue;
        }
        let id = full_id(k);
        own.remove(&format!("!{id}"));
        if crate::inventory::extra::MODELLED.contains(&short_id(&id)) {
            extra.push((id, v.clone()));
        } else {
            // v1.14 Track 6: every other component as `/data` reads it.
            own.put(id, super::json_nbt(v));
        }
    }
    tag.put("components", crate::nbt::Tag::Compound(own));
    let mut out = crate::commands::entity_nbt::stack_from_tag_over(Some(s), &tag)?;
    for (id, v) in extra {
        out = crate::inventory::extra::with_extra(out, |e| {
            let _ = e.set_json(short_id(&id), &v);
        });
    }
    // `ItemStack.applyComponentsAndValidate`: a patch that makes an
    // impossible stack changes nothing.
    out.check_size().is_ok().then_some(out)
}

/// `CompoundTag.merge` at the root.
fn merge_compound(target: &mut crate::nbt::Tag, with: &crate::nbt::Compound) {
    let mut r = crate::commands::reader::Reader::new("{}", &[]);
    if let Ok(root) = crate::commands::nbt_path::NbtPath::parse(&mut r) {
        let _ = root.merge(target, with);
    }
}

/// A stack's components as its tag writes them (`ItemStack.CODEC`).
fn stack_components(stack: &Stack) -> crate::nbt::Compound {
    crate::commands::entity_nbt::stack_tag(stack).compound("components").cloned().unwrap_or_default()
}

/// The components an entity gives (`Entity.get`): its custom name and
/// what the caller put in its view (a sheep's colour, a mooshroom's
/// variant).
fn entity_components(e: &super::EntityView) -> crate::nbt::Compound {
    let mut out = crate::nbt::Compound::new();
    if let Some(name) = &e.custom_name {
        out.put("minecraft:custom_name", crate::nbt::Tag::string(name));
    }
    for (id, v) in &e.components {
        out.put(full_id(id), super::json_nbt(v));
    }
    out
}

/// `copy_components`: the components of `from` that `keep` allows, put on
/// the stack over its own (`ItemStack.applyComponents`). Components the
/// game's stacks don't keep are dropped, as everywhere.
pub(crate) fn copy_components(s: &Stack, from: &crate::nbt::Compound, keep: impl Fn(&str) -> bool) -> Option<Stack> {
    use crate::nbt::Tag;
    let mut tag = crate::commands::entity_nbt::stack_tag(s);
    let mut own = tag.compound("components").cloned().unwrap_or_default();
    let mut changed = false;
    for (id, value) in from.iter() {
        let id = full_id(id);
        match id.as_str() {
            // The game's own entry rides in `custom_data`: a hive's bees
            // are Java's `bees` (the honey is `block_state`'s), the rest
            // go with `custom_data` itself.
            "minecraft:custom_data" => {
                let Tag::Compound(theirs) = value else { continue };
                let mut data = own.compound("minecraft:custom_data").cloned().unwrap_or_default();
                let ours = theirs.compound("voxelcraft");
                let mut mine = data.compound("voxelcraft").cloned().unwrap_or_default();
                if keep("minecraft:bees")
                    && let Some(hive) = ours.and_then(|o| o.get("hive"))
                {
                    mine.put("hive", hive.clone());
                    changed = true;
                }
                if keep("minecraft:custom_data") {
                    for (k, v) in theirs.iter().filter(|(k, _)| *k != "voxelcraft") {
                        data.put(k, v.clone());
                    }
                    for (k, v) in ours.into_iter().flat_map(|o| o.iter()).filter(|(k, _)| *k != "hive") {
                        mine.put(k, v.clone());
                    }
                    changed = true;
                }
                if !mine.is_empty() {
                    data.put("voxelcraft", Tag::Compound(mine));
                }
                if !data.is_empty() {
                    own.put("minecraft:custom_data", Tag::Compound(data));
                }
            }
            _ if !id.starts_with('!') && keep(&id) => {
                own.remove(&format!("!{id}"));
                own.put(id, value.clone());
                changed = true;
            }
            _ => {}
        }
    }
    if !changed {
        return None;
    }
    tag.put("components", Tag::Compound(own));
    crate::commands::entity_nbt::stack_from_tag_over(Some(s), &tag)
}

/// `copy_state` adds to the stack's properties (`BlockItemStateProperties.with`).
/// A hive still keeps its honey with the bees in the saved inventory.
pub(crate) fn copy_state(s: &Stack, properties: &[(&str, &str)]) -> Option<Stack> {
    if properties.is_empty() {
        return None;
    }
    let mut out = *s;
    let mut state = match s.own().and_then(|o| o.block_state.as_ref()) {
        Some(props) => props.clone(),
        None if !s.removes("block_state") && s.item == Item::from_block(crate::world::block::Block::LIGHT) => {
            [("level".to_owned(), "15".to_owned())].into()
        }
        None => Default::default(),
    };
    for &(key, value) in properties {
        if key == "honey_level"
            && s.item.block().and_then(crate::world::bees::hive).is_some()
            && let Ok(honey @ 0..=5) = value.parse::<u8>()
        {
            let mut hive = s.hive.cloned().unwrap_or_default();
            hive.honey = honey;
            out.hive = Some(hive.intern());
        }
        state.insert(key.to_owned(), value.to_owned());
    }
    if let Some(hive) = out.hive {
        state.entry("honey_level".into()).or_insert_with(|| hive.honey.to_string());
        if state.len() == 1 {
            return Some(out.without_own("block_state"));
        }
    }
    out.with_own("block_state", Some(&serde_json::json!(state))).ok()
}

/// A text component's plain text: its string, its `text` (with `extra`),
/// or its translation key.
pub fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(a.iter().filter_map(text_of).collect()),
        Value::Object(o) => {
            let mut out = o
                .get("text")
                .and_then(Value::as_str)
                .or_else(|| o.get("translate").and_then(Value::as_str))?
                .to_string();
            for e in o.get("extra").and_then(Value::as_array).into_iter().flatten() {
                out += &text_of(e).unwrap_or_default();
            }
            Some(out)
        }
        _ => None,
    }
}
