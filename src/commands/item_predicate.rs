//! v1.8 Track 6: the component tests of an item predicate argument
//! (`ItemPredicateArgument` and `ComponentPredicateParser`), as
//! `execute if items` and `/clear` read them: after the item, tag or `*`,
//! `[…]` holds tests joined by `,` (all must pass), each a list of
//! alternatives joined by `|` (one must pass), each maybe negated by `!`:
//!
//! - `<component>`: the stack has the component;
//! - `<component>=<SNBT>`: the component has exactly that value;
//! - `<predicate>~<SNBT>`: a `DataComponentPredicate` (`damage`,
//!   `enchantments`, `custom_data`, …) passes; a component id there tests
//!   for the component (its value must be `{}`);
//! - `count` is a pseudo-component and pseudo-predicate: a
//!   `MinMaxBounds.Ints` against the stack's count.

use serde_json::Value;

use super::reader::{Parse, Reader};
use crate::inventory::{Stack, own};
use crate::loot_data::number::Bounds;
use crate::loot_data::predicate::{ComponentPred, NbtPred, components, json_equal};
use crate::nbt::{self, Tag};

/// Java 26.3's `DATA_COMPONENT_TYPE` registry.
pub const COMPONENTS: &[&str] = &[
    "additional_trade_cost",
    "attack_animation",
    "attack_range",
    "attribute_modifiers",
    "axolotl/variant",
    "banner_patterns",
    "base_color",
    "bees",
    "block_entity_data",
    "block_state",
    "block_transformer",
    "blocks_attacks",
    "break_sound",
    "brewing_fuel",
    "bucket_entity_data",
    "bundle_contents",
    "can_break",
    "can_place_on",
    "cat/collar",
    "cat/sound_variant",
    "cat/variant",
    "charged_projectiles",
    "chicken/sound_variant",
    "chicken/variant",
    "compostable",
    "consumable",
    "container",
    "container_loot",
    "cooking_fuel",
    "cow/sound_variant",
    "cow/variant",
    "creative_slot_lock",
    "cushion/color",
    "custom_data",
    "custom_model_data",
    "custom_name",
    "damage",
    "damage_resistant",
    "damage_type",
    "death_protection",
    "debug_stick_state",
    "dye",
    "dyed_color",
    "enchantable",
    "enchantment_glint_override",
    "enchantments",
    "entity_data",
    "equippable",
    "firework_explosion",
    "fireworks",
    "food",
    "fox/variant",
    "frog/variant",
    "glider",
    "horse/variant",
    "instrument",
    "intangible_projectile",
    "interact_animation",
    "item_model",
    "item_name",
    "jukebox_playable",
    "kinetic_weapon",
    "llama/variant",
    "lock",
    "lodestone_tracker",
    "lore",
    "map_decorations",
    "map_id",
    "map_post_processing",
    "max_damage",
    "max_stack_size",
    "minimum_attack_charge",
    "mob_visibility",
    "mooshroom/variant",
    "note_block_sound",
    "ominous_bottle_amplifier",
    "painting/variant",
    "parrot/variant",
    "piercing_weapon",
    "pig/sound_variant",
    "pig/variant",
    "pot_decorations",
    "potion_contents",
    "potion_duration_scale",
    "profile",
    "provides_banner_patterns",
    "provides_pottery_pattern",
    "provides_trim_material",
    "rabbit/variant",
    "rarity",
    "recipes",
    "repair_cost",
    "repairable",
    "salmon/size",
    "sheep/color",
    "shulker/color",
    "sign_text_back",
    "sign_text_front",
    "stored_enchantments",
    "sulfur_cube_content",
    "suspicious_stew_effects",
    "tool",
    "tooltip_display",
    "tooltip_style",
    "trim",
    "tropical_fish/base_color",
    "tropical_fish/pattern",
    "tropical_fish/pattern_color",
    "unbreakable",
    "use_cooldown",
    "use_effects",
    "use_remainder",
    "villager/variant",
    "villager_food",
    "waxed",
    "weapon",
    "wolf/collar",
    "wolf/sound_variant",
    "wolf/variant",
    "writable_book_content",
    "written_book_content",
    "zombie_nautilus/variant",
];

/// Java 26.3's `DATA_COMPONENT_PREDICATE_TYPE` registry.
pub const PREDICATES: &[&str] = &[
    "attribute_modifiers",
    "bundle_contents",
    "container",
    "custom_data",
    "damage",
    "enchantments",
    "firework_explosion",
    "fireworks",
    "jukebox_playable",
    "potion_contents",
    "stored_enchantments",
    "trim",
    "villager/variant",
    "writable_book_content",
    "written_book_content",
];

/// The components every item's prototype has in 26.3 (`Item.Properties`'
/// defaults), which a stack has though it doesn't store them.
const EVERY_ITEM: &[&str] = &[
    "attribute_modifiers",
    "break_sound",
    "enchantments",
    "item_model",
    "item_name",
    "lore",
    "max_stack_size",
    "rarity",
    "repair_cost",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    /// The stack has the component (`minecraft:` id).
    Has(String),
    /// The component's value is exactly this.
    Equals(String, Value),
    /// The CustomData codecs compare tags, including their numeric types.
    EqualsData(String, Tag),
    /// `count`: the stack's count within the bounds.
    Count(Bounds),
    /// A `DataComponentPredicate`.
    Predicate(ComponentPred),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    pub negated: bool,
    pub test: Test,
}

/// Every group must have a passing term.
pub type Conditions = Vec<Vec<Term>>;

/// `[…]`, from its `[`.
pub(super) fn parse(r: &mut Reader) -> Parse<Conditions> {
    if !r.eat('[') {
        return r.error("Expected '['");
    }
    let mut groups = Vec::new();
    if r.eat(']') {
        return Ok(groups);
    }
    loop {
        let mut alternatives = vec![term(r)?];
        while r.eat('|') {
            alternatives.push(term(r)?);
        }
        groups.push(alternatives);
        if r.eat(',') {
            continue;
        }
        if r.eat(']') {
            return Ok(groups);
        }
        return r.error("Expected ']'");
    }
}

fn term(r: &mut Reader) -> Parse<Term> {
    let negated = r.eat('!');
    let at = r.at;
    r.suggest(at, COMPONENTS.iter().chain(PREDICATES.iter()).map(|c| format!("minecraft:{c}")));
    let id = r.id()?;
    let short = id.strip_prefix("minecraft:").unwrap_or(id).to_string();
    let full = format!("minecraft:{short}");
    let component = COMPONENTS.contains(&short.as_str());
    let test = if matches!(short.as_str(), "custom_data" | "bucket_entity_data") && r.eat('=') {
        Test::EqualsData(full, custom_data(r)?)
    } else if short == "custom_data" && r.eat('~') {
        Test::Predicate(ComponentPred::CustomData(NbtPred(custom_data(r)?)))
    } else if r.eat('=') {
        let value = tag(r)?;
        if short == "count" {
            Test::Count(bounds(r, &full, &value, false)?)
        } else if short == "debug_stick_state" {
            match own::debug_stick_state(&value) {
                Ok(map) => Test::Equals(full, serde_json::json!(map)),
                Err(e) => return r.error_at(at, format!("Malformed '{full}' component: '{e}'")),
            }
        } else if component {
            Test::Equals(full, value)
        } else {
            return r.error_at(at, format!("Unknown item component '{full}'"));
        }
    } else if r.eat('~') {
        let value = tag(r)?;
        if short == "count" {
            Test::Count(bounds(r, &full, &value, true)?)
        } else if PREDICATES.contains(&short.as_str()) {
            match ComponentPred::parse(&full, &value) {
                Ok(p) => Test::Predicate(p),
                Err(e) => return r.error_at(at, format!("Malformed '{full}' predicate: '{e}'")),
            }
        } else if component {
            // `createComponentExistencePredicate`: `Unit.CODEC`, `{}`.
            if !value.as_object().is_some_and(|o| o.is_empty()) {
                return r.error_at(at, format!("Malformed '{full}' predicate: 'Not a map: {value}'"));
            }
            Test::Has(full)
        } else {
            return r.error_at(at, format!("Unknown item predicate '{full}'"));
        }
    } else if short == "count" {
        // The pseudo-component's presence check passes for any stack.
        Test::Count(Bounds { min: None, max: None })
    } else if component {
        Test::Has(full)
    } else {
        return r.error_at(at, format!("Unknown item component '{full}'"));
    };
    Ok(Term { negated, test })
}

/// Both CustomData and NbtPredicate read a compound or its SNBT text.
fn custom_data(r: &mut Reader) -> Parse<Tag> {
    let at = r.at;
    let tag = match super::nbt_path::value(r)? {
        Tag::String(text) => match nbt::parse(&text) {
            Ok(tag) => tag,
            Err(e) => return r.error_at(at, e.message),
        },
        tag => tag,
    };
    if matches!(tag, Tag::Compound(_)) { Ok(tag) } else { r.error_at(at, "Expected compound tag") }
}

/// An SNBT value, as the JSON a codec takes.
fn tag(r: &mut Reader) -> Parse<Value> {
    Ok(crate::loot_data::nbt_json(&super::nbt_path::value(r)?))
}

/// `MinMaxBounds.Ints.CODEC`.
fn bounds(r: &Reader, id: &str, v: &Value, predicate: bool) -> Parse<Bounds> {
    let ints = |n: &Value| n.is_null() || n.as_i64().is_some();
    let whole = v.as_i64().is_some() || (v.is_object() && ints(&v["min"]) && ints(&v["max"]));
    match Bounds::parse(v) {
        Ok(b) if whole => Ok(b),
        result => {
            let e = result.err().unwrap_or_else(|| format!("Not an integer range: {v}"));
            let what = if predicate { "predicate" } else { "component" };
            r.error_at(r.at, format!("Malformed '{id}' {what}: '{e}'"))
        }
    }
}

impl Term {
    pub fn matches(&self, stack: &Stack) -> bool {
        let pass = match &self.test {
            Test::Count(b) => b.matches(f64::from(stack.count)),
            Test::Predicate(p) => p.test(stack),
            Test::Has(id) => has(stack, id),
            Test::Equals(id, want) => value(stack, id).is_some_and(|have| json_equal(&have, want)),
            Test::EqualsData(id, want) => {
                super::entity_nbt::stack_tag(stack).compound("components").and_then(|c| c.get(id)) == Some(want)
            }
        };
        pass != self.negated
    }
}

/// `ItemStack.has`: the stack's own components, the defaults every item
/// has, and the durability components of a damageable item.
fn has(stack: &Stack, id: &str) -> bool {
    let short = id.strip_prefix("minecraft:").unwrap_or(id);
    // v1.14 Track 6: a stack may lack what its item has.
    if stack.removes(short) {
        return false;
    }
    EVERY_ITEM.contains(&short)
        || (matches!(short, "damage" | "max_damage") && stack.durability().is_some())
        || own::kind(short).is_some_and(|k| own::default_json(stack, k).is_some())
        // v1.10 Track 6: the other prototype components the 26.4 reports
        // list.
        || crate::loot_data::component_preds::has_default_component(stack, short)
        || components(stack).contains_key(id)
}

/// A component's value: the stack's own, or what the game knows of a
/// default one (stack size, durability and the empty defaults every item
/// has).
fn value(stack: &Stack, id: &str) -> Option<Value> {
    if let Some(v) = components(stack).get(id) {
        return Some(v.clone());
    }
    let short = id.strip_prefix("minecraft:").unwrap_or(id);
    if stack.removes(short) {
        return None;
    }
    if let Some(kind) = own::kind(short) {
        return own::default_json(stack, kind).and_then(|v| serde_json::from_str(&v).ok());
    }
    match id {
        "minecraft:damage" => stack.durability().map(|_| Value::from(stack.damage)),
        "minecraft:enchantments" => Some(Value::Object(Default::default())),
        "minecraft:lore" => Some(Value::Array(Vec::new())),
        "minecraft:repair_cost" => Some(Value::from(0)),
        _ => None,
    }
}

/// Every group has a passing term.
pub fn matches(conditions: &Conditions, stack: &Stack) -> bool {
    conditions.iter().all(|group| group.iter().any(|t| t.matches(stack)))
}

#[test]
fn debug_stick_predicates_and_stack_tags_use_the_same_block_ids() {
    use super::entity_nbt::{stack_from_tag, stack_tag};
    use crate::agent::item_argument;

    let plain = item_argument::parse("debug_stick").unwrap();
    let selected = item_argument::parse("debug_stick[debug_stick_state={oak_log:axis}]").unwrap();
    let removed = item_argument::parse("debug_stick[!debug_stick_state]").unwrap();
    for stack in [plain, selected, removed] {
        assert_eq!(stack_from_tag(&stack_tag(&stack)), Some(stack));
    }
    let tag = stack_tag(&selected);
    let map = tag.compound("components").unwrap().compound("minecraft:debug_stick_state").unwrap();
    assert_eq!(map.string("minecraft:oak_log"), Some("axis"));
    for (predicate, want) in [
        ("[debug_stick_state]", [true, true, false]),
        ("[debug_stick_state={}]", [true, false, false]),
        ("[debug_stick_state={oak_log:axis}]", [false, true, false]),
        (r#"[minecraft:debug_stick_state={"minecraft:oak_log":"axis"}]"#, [false, true, false]),
    ] {
        let conditions = parse(&mut Reader::quiet(predicate)).unwrap();
        assert_eq!([plain, selected, removed].map(|s| matches(&conditions, &s)), want);
    }
    assert!(parse(&mut Reader::quiet("[debug_stick_state={stone:lit}]")).is_err());
}
