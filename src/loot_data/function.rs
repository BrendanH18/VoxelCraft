//! `LootItemFunction`: Java 26.3's `LootItemFunctions`, the types an item
//! modifier file, a loot table's `functions` and `/item modify` use.
//!
//! A function whose component the game's stacks don't keep (lore, custom
//! data, attribute modifiers, book content, fireworks, banner patterns,
//! container contents, custom model data, tooltip display) leaves the stack
//! as it was; the verification record lists them.

use serde_json::Value;

use super::condition::{equipment_level, stack_level};
use super::number::{Float, Int, IntLimit, kind};
use super::predicate::ItemPred;
use super::{Condition, Ctx, Who, field, full_id, opt_bool, short_id, string};
use crate::inventory::Stack;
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
    Sequence(Vec<Function>),
    SetCount(Int, bool),
    SetItem(String),
    /// `enchant_with_levels`: the levels and the raw options.
    EnchantWithLevels(Int, Value),
    /// `enchant_randomly`, kept raw for `world::loot`'s enchanting.
    EnchantRandomly(Value),
    SetEnchantments(Vec<(String, Int)>, bool),
    SmeltItem(bool),
    EnchantedCountIncrease(String, Float, i32),
    SetDamage(Float, bool),
    /// `custom_name` or `item_name`, from text or an entity's name.
    /// v1.8 Track 5: the name's component JSON, kept for its styles.
    SetName(Option<Value>, Option<Who>, bool),
    CopyName(Option<Who>),
    ExplorationMap(Value),
    SetStewEffect(Vec<(String, Int)>),
    Filtered(Box<ItemPred>, Option<Box<Function>>, Option<Box<Function>>),
    LimitCount(IntLimit),
    ApplyBonus(String, Formula),
    ExplosionDecay,
    SetPotion(String),
    SetRandomPotion(Option<Vec<String>>),
    SetInstrument(String),
    SetComponents(serde_json::Map<String, Value>),
    SetOminousBottleAmplifier(Int),
    Discard,
    /// A type whose component the game doesn't keep: no change.
    Unsupported(String),
}

/// `LootItemFunctions.CODEC`: an id, a typed object, or a list (a sequence).
impl Function {
    pub fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(id) => Ok(Function { condition: None, kind: Kind::Reference(full_id(id)) }),
            Value::Array(list) => Ok(Function {
                condition: None,
                kind: Kind::Sequence(list.iter().map(Function::parse).collect::<Result<_, _>>()?),
            }),
            _ => Self::typed(v),
        }
    }

    /// An item modifier file: a typed object or a list.
    pub fn parse_file(v: &Value) -> Result<Self, String> {
        if v.is_string() {
            return Err(format!("Not an item modifier: {v}"));
        }
        Self::parse(v)
    }

    fn typed(v: &Value) -> Result<Self, String> {
        let condition = v.get("condition").map(Condition::parse).transpose()?;
        let int = |k: &str| field(v, k).and_then(Int::parse);
        let float = |k: &str| field(v, k).and_then(Float::parse);
        let sub = |k: &str| v.get(k).map(Function::parse).transpose().map(|f| f.map(Box::new));
        let who = |k: &str| v.get(k).map(super::Who::parse).transpose();
        let t = kind(v)?;
        let kind = match t {
            "sequence" => Kind::Sequence(
                field(v, "functions")?
                    .as_array()
                    .ok_or("Not a list")?
                    .iter()
                    .map(Function::parse)
                    .collect::<Result<_, _>>()?,
            ),
            "set_count" => Kind::SetCount(int("count")?, opt_bool(v, "add", false)?),
            "set_item" => Kind::SetItem(full_id(string(v, "item")?)),
            "enchant_with_levels" => {
                Kind::EnchantWithLevels(int("levels")?, v.get("options").cloned().unwrap_or(Value::Null))
            }
            "enchant_randomly" => Kind::EnchantRandomly(v.clone()),
            "set_enchantments" => Kind::SetEnchantments(
                v.get("enchantments")
                    .map(|m| {
                        m.as_object()
                            .ok_or("Not a map")?
                            .iter()
                            .map(|(k, l)| Ok((full_id(k), Int::parse(l)?)))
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
                    .map(|e| Ok((full_id(string(e, "type")?), Int::parse(field(e, "duration")?)?)))
                    .collect::<Result<_, String>>()?,
            ),
            "filtered" => {
                Kind::Filtered(Box::new(ItemPred::parse(field(v, "item_filter")?)?), sub("on_pass")?, sub("on_fail")?)
            }
            "limit_count" => Kind::LimitCount(IntLimit::parse(field(v, "limit")?)?),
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
            "set_random_potion" => Kind::SetRandomPotion(match v.get("options") {
                None => None,
                Some(o) => Some(match super::Ids::parse(o)? {
                    super::Ids::List(l) => l,
                    super::Ids::Tag(t) => return Err(format!("Unknown potion tag: {t}")),
                }),
            }),
            "set_instrument" => Kind::SetInstrument(string(v, "options")?.to_string()),
            "set_components" => Kind::SetComponents(field(v, "components")?.as_object().ok_or("Not a map")?.clone()),
            "set_ominous_bottle_amplifier" => Kind::SetOminousBottleAmplifier(int("amplifier")?),
            "discard" => Kind::Discard,
            "set_custom_data"
            | "set_attributes"
            | "set_contents"
            | "modify_contents"
            | "set_loot_table"
            | "set_lore"
            | "fill_player_head"
            | "copy_custom_data"
            | "copy_state"
            | "set_banner_pattern"
            | "set_random_dyes"
            | "copy_components"
            | "set_fireworks"
            | "set_firework_explosion"
            | "set_book_cover"
            | "set_written_book_pages"
            | "set_writable_book_pages"
            | "toggle_tooltips"
            | "set_custom_model_data" => Kind::Unsupported(full_id(t)),
            other => return Err(format!("Unknown loot function type: {other}")),
        };
        Ok(Function { condition, kind })
    }

    /// `LootItemFunction.apply`: the stack after the function, `None` for
    /// an empty one.
    pub fn apply(&self, stack: Option<Stack>, ctx: &mut Ctx) -> Option<Stack> {
        if let Some(c) = &self.condition
            && !c.test(ctx)
        {
            return stack;
        }
        self.run(stack, ctx)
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
            Kind::Sequence(list) => list.iter().fold(stack, |s, f| f.apply(s, ctx)),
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
                crate::world::loot::enchant_with_cost(s, &name, cost.max(0) as u32, options, ctx.rng);
            }
            Kind::EnchantRandomly(raw) => crate::world::loot::enchant_random(s, &name, raw, ctx.rng),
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
                if let Some(max) = s.item.durability().filter(|&m| m > 0) {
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
                        if let Some(n) = text_of(&text).and_then(|t| crate::inventory::ItemName::new(&t)) {
                            s.item_name = Some(n);
                        }
                    } else if let Some(name) = crate::text::from_json(&text) {
                        s.name = crate::inventory::StackName::styled(&name).unwrap_or_default();
                    }
                }
            }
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
                    if let Some(code) = crate::entity::mooshroom::loot_stew_code(id, duration.max(0) as u32) {
                        s.entity_data = code;
                    }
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
                        let mut c = count;
                        for _ in 0..level + extra {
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
                        count + ctx.rng.bounded((multiplier * level + 1).max(1) as u32) as i32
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
                let all: Vec<crate::potion::Potion> = match options {
                    Some(ids) => ids.iter().filter_map(|i| crate::potion::Potion::from_id(i)).collect(),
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
            Kind::Unsupported(_) => {}
            Kind::Reference(_) | Kind::Sequence(_) | Kind::Filtered(..) | Kind::Discard => unreachable!(),
        }
        true
    }
}

/// `set_potion` on the game's potion items: a potion's item carries it, a
/// tipped arrow or lingering potion its `entity_data`.
pub fn set_potion(s: &mut Stack, name: &str, potion: crate::potion::Potion) {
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
            continue;
        }
        let id = full_id(k);
        match short_id(&id) {
            "damage" | "custom_name" | "enchantments" | "repair_cost" => {
                own.put(id.clone(), super::json_nbt(v));
            }
            _ => extra.push((id, v.clone())),
        }
    }
    tag.put("components", crate::nbt::Tag::Compound(own));
    let mut out = crate::commands::entity_nbt::stack_from_tag_over(Some(s), &tag)?;
    for (id, v) in extra {
        out = crate::inventory::extra::with_extra(out, |e| {
            let _ = e.set_json(short_id(&id), &v);
        });
    }
    Some(out)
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
