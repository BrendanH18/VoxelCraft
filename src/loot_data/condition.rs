//! `LootItemCondition`: Java 26.3's `LootItemConditionTypes`, the types a
//! predicate file, a loot table or an item modifier's `condition` uses.
//! A condition written as a string is a reference to a predicate by id.

use glam::DVec3;
use serde_json::Value;

use super::number::{Float, FloatRange, IntRange, Level, kind};
use super::predicate::{BlockPred, DamagePred, EntityPred, ItemPred, LocationPred};
use super::{Ctx, Who, field, full_id, opt_bool, string};

#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// A predicate named by id (`Holder.Reference`).
    Reference(String),
    Inverted(Box<Condition>),
    AnyOf(Terms),
    AllOf(Terms),
    RandomChance(Float),
    RandomChanceWithEnchantedBonus {
        unenchanted: f32,
        enchanted: Level,
        enchantment: String,
    },
    EntityProperties(Who, Option<EntityPred>),
    KilledByPlayer,
    EntityScores(Who, Vec<(String, IntRange)>),
    MatchBlock(BlockPred),
    MatchTool(Option<ItemPred>),
    TableBonus(String, Vec<f32>),
    SurvivesExplosion,
    DamageSourceProperties(Option<DamagePred>),
    LocationCheck(Option<LocationPred>, [i32; 3]),
    WeatherCheck(Option<bool>, Option<bool>),
    TimeCheck {
        clock: String,
        period: Option<i64>,
        value: IntRange,
    },
    IntValueCheck(super::number::Int, IntRange),
    FloatValueCheck(Float, FloatRange),
    EnchantmentActiveCheck(bool),
    /// `environment_attribute_check`: the game has no environment
    /// attributes, so it never holds.
    EnvironmentAttributeCheck(String),
}

/// A composite condition takes one predicate, a list or a tag. Tags
/// must resolve in the evaluating registry, including during validation
/// of a candidate whose predicates have not been installed yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Terms {
    List(Vec<Condition>),
    Tag(String),
}

impl Terms {
    fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::Array(a) => a.iter().map(Condition::parse).collect::<Result<_, _>>().map(Self::List),
            Value::String(s) if s.starts_with('#') => Ok(Self::Tag(full_id(s))),
            other => Ok(Self::List(vec![Condition::parse(other)?])),
        }
    }

    pub(super) fn resolve<'a>(&'a self, registries: Option<&'a super::Registries>) -> Option<&'a [Condition]> {
        match self {
            Self::List(list) => Some(list),
            Self::Tag(tag) => registries?.predicate_tags.get(tag).map(Vec::as_slice),
        }
    }
}

impl Condition {
    /// `LootItemCondition.CODEC`: an id, or a typed object.
    pub fn parse(v: &Value) -> Result<Self, String> {
        if let Some(id) = v.as_str() {
            return Ok(Condition::Reference(full_id(id)));
        }
        Ok(match kind(v)? {
            "inverted" => Condition::Inverted(Box::new(Condition::parse(field(v, "term")?)?)),
            "any_of" => Condition::AnyOf(Terms::parse(field(v, "terms")?)?),
            "all_of" => Condition::AllOf(Terms::parse(field(v, "terms")?)?),
            "random_chance" => Condition::RandomChance(Float::parse(field(v, "chance")?)?),
            "random_chance_with_enchanted_bonus" => Condition::RandomChanceWithEnchantedBonus {
                unenchanted: field(v, "unenchanted_chance")?.as_f64().ok_or("Not a number")? as f32,
                enchanted: Level::parse(field(v, "enchanted_chance")?)?,
                enchantment: full_id(string(v, "enchantment")?),
            },
            "entity_properties" => Condition::EntityProperties(
                Who::parse(field(v, "entity")?)?,
                v.get("predicate").map(EntityPred::parse).transpose()?,
            ),
            "killed_by_player" => Condition::KilledByPlayer,
            "entity_scores" => Condition::EntityScores(
                Who::parse(field(v, "entity")?)?,
                field(v, "scores")?
                    .as_object()
                    .ok_or("Not a map")?
                    .iter()
                    .map(|(k, r)| Ok((k.clone(), IntRange::parse(r)?)))
                    .collect::<Result<_, String>>()?,
            ),
            "match_block" => Condition::MatchBlock(BlockPred::parse(v)?),
            "match_tool" => Condition::MatchTool(v.get("predicate").map(ItemPred::parse).transpose()?),
            "table_bonus" => {
                let chances: Vec<f32> = field(v, "chances")?
                    .as_array()
                    .ok_or("Not a list")?
                    .iter()
                    .map(|c| c.as_f64().map(|c| c as f32).ok_or("Not a number"))
                    .collect::<Result<_, _>>()?;
                if chances.is_empty() {
                    return Err("List must have contents".into());
                }
                Condition::TableBonus(full_id(string(v, "enchantment")?), chances)
            }
            "survives_explosion" => Condition::SurvivesExplosion,
            "damage_source_properties" => {
                Condition::DamageSourceProperties(v.get("predicate").map(DamagePred::parse).transpose()?)
            }
            "location_check" => {
                let offset = |k: &str| v.get(k).map_or(Some(0), |n| n.as_i64().map(|n| n as i32)).ok_or("Not an int");
                Condition::LocationCheck(
                    v.get("predicate").map(LocationPred::parse).transpose()?,
                    [offset("offsetX")?, offset("offsetY")?, offset("offsetZ")?],
                )
            }
            "weather_check" => Condition::WeatherCheck(
                v.get("raining").map(|_| opt_bool(v, "raining", false)).transpose()?,
                v.get("thundering").map(|_| opt_bool(v, "thundering", false)).transpose()?,
            ),
            "time_check" => Condition::TimeCheck {
                clock: full_id(string(v, "clock")?),
                period: v.get("period").map(|p| p.as_i64().ok_or("Not a long")).transpose()?,
                value: IntRange::parse(field(v, "value")?)?,
            },
            "int_value_check" => Condition::IntValueCheck(
                super::number::Int::parse(field(v, "value")?)?,
                IntRange::parse(field(v, "test")?)?,
            ),
            "float_value_check" => {
                Condition::FloatValueCheck(Float::parse(field(v, "value")?)?, FloatRange::parse(field(v, "test")?)?)
            }
            "enchantment_active_check" => Condition::EnchantmentActiveCheck(
                opt_bool(v, "active", false)
                    .and_then(|b| if v.get("active").is_some() { Ok(b) } else { Err("No key active".to_string()) })?,
            ),
            "environment_attribute_check" => Condition::EnvironmentAttributeCheck(full_id(string(v, "attribute")?)),
            k => return Err(format!("Unknown loot condition type: {k}")),
        })
    }

    pub fn test(&self, ctx: &mut Ctx) -> bool {
        match self {
            Condition::Reference(id) => {
                let registries = ctx.registries;
                // v1.8 Track 1: Java's own predicates (`tool/can_shear`).
                let found = registries.and_then(|r| r.predicates.get(id)).or_else(|| super::builtin::predicate(id));
                let Some(c) = found else { return false };
                // A predicate that names itself is an infinite loop: Java
                // logs it and fails.
                let key = format!("predicate:{id}");
                if !ctx.enter(&key) {
                    return false;
                }
                let held = c.test(ctx);
                ctx.leave();
                held
            }
            Condition::Inverted(c) => !c.test(ctx),
            Condition::AnyOf(terms) => {
                terms.resolve(ctx.registries).is_some_and(|list| list.iter().any(|c| c.test(ctx)))
            }
            Condition::AllOf(terms) => {
                terms.resolve(ctx.registries).is_some_and(|list| list.iter().all(|c| c.test(ctx)))
            }
            Condition::RandomChance(chance) => {
                let p = chance.get(ctx);
                ctx.rng.float() < p
            }
            Condition::RandomChanceWithEnchantedBonus { unenchanted, enchanted, enchantment } => {
                let level = ctx.attacker.map_or(0, |a| equipment_level(a, enchantment));
                let chance = if level > 0 { enchanted.calculate(level) } else { *unenchanted };
                ctx.rng.float() < chance
            }
            Condition::EntityProperties(who, p) => {
                let entity = ctx.entity(*who);
                p.as_ref().is_none_or(|p| p.matches(ctx, ctx.origin, entity))
            }
            Condition::KilledByPlayer => ctx.attacking_player.is_some(),
            Condition::EntityScores(who, scores) => {
                let Some(holder) = ctx.entity(*who).map(|e| e.holder.clone()) else { return false };
                for (objective, range) in scores {
                    let Some(value) = holder.as_deref().and_then(|h| ctx.env.score(h, objective)) else {
                        return false;
                    };
                    if !range.test(ctx, value) {
                        return false;
                    }
                }
                true
            }
            Condition::MatchBlock(p) => ctx.block_state.as_ref().is_some_and(|s| p.matches_state(s)),
            Condition::MatchTool(p) => match &ctx.tool {
                Some(tool) => p.as_ref().is_none_or(|p| p.test(tool.as_ref())),
                None => false,
            },
            Condition::TableBonus(enchantment, chances) => {
                let level = match &ctx.tool {
                    Some(Some(tool)) => stack_level(tool, enchantment),
                    _ => 0,
                };
                let chance = chances[(level.max(0) as usize).min(chances.len() - 1)];
                ctx.rng.float() < chance
            }
            Condition::SurvivesExplosion => match ctx.explosion_radius {
                Some(r) => ctx.rng.float() <= 1.0 / r,
                None => true,
            },
            Condition::DamageSourceProperties(p) => match (ctx.origin, &ctx.damage) {
                (Some(pos), Some(d)) => p.as_ref().is_none_or(|p| p.matches(ctx, Some(pos), d)),
                _ => false,
            },
            Condition::LocationCheck(p, offset) => match ctx.origin {
                Some(pos) => p.as_ref().is_none_or(|p| p.matches(ctx, pos + DVec3::from(offset.map(f64::from)))),
                None => false,
            },
            Condition::WeatherCheck(raining, thundering) => {
                raining.is_none_or(|r| r == ctx.env.raining()) && thundering.is_none_or(|t| t == ctx.env.thundering())
            }
            Condition::TimeCheck { clock, period, value } => {
                let mut time = ctx.env.clock(clock).unwrap_or(0);
                if let Some(p) = period.filter(|&p| p != 0) {
                    time %= p;
                }
                value.test(ctx, time as i32)
            }
            Condition::IntValueCheck(value, range) => {
                let v = value.get(ctx);
                range.test(ctx, v)
            }
            Condition::FloatValueCheck(value, range) => {
                let v = value.get(ctx);
                range.test(ctx, v)
            }
            Condition::EnchantmentActiveCheck(active) => ctx.enchantment_active == Some(*active),
            Condition::EnvironmentAttributeCheck(_) => false,
        }
    }
}

/// `EnchantmentHelper.getItemEnchantmentLevel`.
pub fn stack_level(stack: &crate::inventory::Stack, enchantment: &str) -> i32 {
    super::predicate::enchantments(stack).iter().find(|(e, _)| e == enchantment).map_or(0, |(_, l)| *l)
}

/// `EnchantmentHelper.getEnchantmentLevel(enchantment, entity)`: the
/// highest level on any equipped item.
pub fn equipment_level(e: &super::EntityView, enchantment: &str) -> i32 {
    e.equipment.iter().flatten().map(|s| stack_level(s, enchantment)).max().unwrap_or(0)
}
