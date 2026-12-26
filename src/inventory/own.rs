//! v1.14 Track 6: the item components with a rule behind them, when a
//! stack sets its own: `/give`, `/item`, a data pack's loot and recipes and
//! mods can (Java 26.4.1's `DataComponents`).
//!
//! Each of [`KINDS`] is read with its Java codec, checked, and kept as that
//! codec's JSON in [`super::extra::Extra::own`], so equal components are one
//! interned value and stacks still compare and copy as a few numbers. What
//! the rules read is the parsed form, [`Own`], made once when the value is
//! interned. A component may also be taken away (`!minecraft:food`), which
//! hides the item's default.
//!
//! The item's defaults stay where the game had them (`Item::durability`,
//! `Item::as_armor`, …). [`Stack`]'s methods at the end of this file ask the
//! stack first and the item after, and are what the rest of the game calls.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::Stack;
use crate::entity::attributes::{self, Operation};
use crate::item::{ArmorMaterial, ArmorPiece, Item};
use crate::simulation::damage::{DamageTag, DamageType};
use crate::simulation::effects::{Active, Category, Effect, INFINITE};
use crate::text::Text;
use crate::world::block::Block;

mod tool;
pub use tool::Tool;

/// The components kept here, by Java id without `minecraft:`.
pub const KINDS: [&str; 28] = [
    "attribute_modifiers",
    "block_state",
    "blocks_attacks",
    "charged_projectiles",
    "consumable",
    "damage_resistant",
    "death_protection",
    "debug_stick_state",
    "enchantable",
    "enchantment_glint_override",
    "equippable",
    "food",
    "glider",
    "intangible_projectile",
    "item_name",
    "max_damage",
    "max_stack_size",
    "potion_contents",
    "potion_duration_scale",
    "rarity",
    "repairable",
    "suspicious_stew_effects",
    "tool",
    "tooltip_style",
    "unbreakable",
    "use_cooldown",
    "use_remainder",
    "weapon",
];

/// The most bytes of JSON one of them may take. Java has no such limit; the
/// longest a player types is a command block's 32767 characters.
pub const MAX_COMPONENT: usize = 32 * 1024;

/// How many lists and compounds a component may have inside each other. The
/// saved text is read back up to 128 deep.
const MAX_DEPTH: usize = 96;

/// The id of `component` in [`KINDS`] (with or without `minecraft:`).
pub fn kind(component: &str) -> Option<&'static str> {
    let short = component.strip_prefix("minecraft:").unwrap_or(component);
    KINDS.binary_search(&short).ok().map(|i| KINDS[i])
}

/// A stack's own components: each one's JSON, or `None` for one it takes
/// away from its item.
pub type Patch = BTreeMap<&'static str, Option<String>>;

// ---------------------------------------------------------------------------
// The values
// ---------------------------------------------------------------------------

/// `EquipmentSlot`.
pub use crate::entity::equipment::Slot as GearSlot;

/// `EquipmentSlotGroup`, in Java's order, which is the order of a tooltip's
/// headings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SlotGroup {
    #[default]
    Any,
    Mainhand,
    Offhand,
    Hand,
    Feet,
    Legs,
    Chest,
    Head,
    Armor,
    Body,
    Saddle,
}

impl SlotGroup {
    pub const ALL: [SlotGroup; 11] = [
        SlotGroup::Any,
        SlotGroup::Mainhand,
        SlotGroup::Offhand,
        SlotGroup::Hand,
        SlotGroup::Feet,
        SlotGroup::Legs,
        SlotGroup::Chest,
        SlotGroup::Head,
        SlotGroup::Armor,
        SlotGroup::Body,
        SlotGroup::Saddle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SlotGroup::Any => "any",
            SlotGroup::Mainhand => "mainhand",
            SlotGroup::Offhand => "offhand",
            SlotGroup::Hand => "hand",
            SlotGroup::Feet => "feet",
            SlotGroup::Legs => "legs",
            SlotGroup::Chest => "chest",
            SlotGroup::Head => "head",
            SlotGroup::Armor => "armor",
            SlotGroup::Body => "body",
            SlotGroup::Saddle => "saddle",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// `EquipmentSlotGroup.test`.
    pub fn holds(self, slot: GearSlot) -> bool {
        use GearSlot as S;
        match self {
            SlotGroup::Any => true,
            SlotGroup::Hand => matches!(slot, S::MainHand | S::OffHand),
            SlotGroup::Armor => matches!(slot, S::Feet | S::Legs | S::Chest | S::Head | S::Body),
            one => one.name() == slot.name(),
        }
    }
}

/// `ItemAttributeModifiers.Display`: how a tooltip shows a modifier.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Display {
    #[default]
    Default,
    Hidden,
    /// `override`: this text (a component's JSON) in place of the line.
    Text(String),
}

/// `ItemAttributeModifiers.Entry`.
#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    /// The attribute's id, without `minecraft:`.
    pub attribute: &'static str,
    /// The modifier's id, with its namespace.
    pub id: String,
    pub amount: f64,
    pub operation: Operation,
    pub slot: SlotGroup,
    pub display: Display,
}

/// A registry's `HolderSet`: a `#tag`, or ids (with their namespace).
#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    Tag(String),
    Ids(Vec<String>),
}

impl Set {
    /// A tag, one id or a list of ids, each of which `known` accepts.
    fn read(v: &Value, what: &str, known: impl Fn(&str) -> bool) -> Result<Self, String> {
        let one = |s: &str| {
            let id = crate::loot_data::full_id(s);
            if known(&id) { Ok(id) } else { Err(format!("unknown {what}: {id}")) }
        };
        match v {
            Value::String(s) => match s.strip_prefix('#') {
                Some(tag) => Ok(Set::Tag(crate::loot_data::full_id(tag))),
                None => Ok(Set::Ids(vec![one(s)?])),
            },
            Value::Array(a) => {
                let ids = a.iter().map(|v| one(v.as_str().ok_or_else(|| format!("{what}: not an id"))?));
                Ok(Set::Ids(ids.collect::<Result<_, String>>()?))
            }
            _ => Err(format!("{what}: an id, a #tag or a list of ids")),
        }
    }

    fn json(&self) -> Value {
        match self {
            Set::Tag(tag) => json!(format!("#{tag}")),
            Set::Ids(ids) if ids.len() == 1 => json!(ids[0]),
            Set::Ids(ids) => json!(ids),
        }
    }

    fn has(&self, registry: &str, id: &str) -> bool {
        match self {
            Set::Tag(tag) => crate::loot_data::tagged(registry, tag, id),
            Set::Ids(ids) => ids.iter().any(|i| i.strip_prefix("minecraft:").unwrap_or(i) == id || i == id),
        }
    }

    /// Whether the damage type is one of these. A tag of a data pack's own
    /// holds none of the game's types.
    pub fn holds_damage(&self, kind: DamageType) -> bool {
        match self {
            Set::Tag(tag) => DamageTag::from_id(tag).is_some_and(|t| kind.is(t)),
            Set::Ids(_) => self.has("damage_type", kind.id()),
        }
    }

    /// Whether the item with this Java id is one of these.
    pub fn holds_item(&self, id: &str) -> bool {
        self.has("item", id)
    }

    /// Whether the entity type is one of these.
    pub fn holds_entity(&self, id: &str) -> bool {
        self.has("entity_type", id)
    }

    /// Whether the block, in any state, is one of these.
    fn holds_block(&self, block: Block) -> bool {
        match self {
            Set::Tag(tag) => crate::commands::tags::block_tagged(tag.strip_prefix("minecraft:").unwrap_or(tag), block),
            Set::Ids(ids) => ids.iter().any(|id| crate::world::java_feature::is_block(id, block)),
        }
    }

    fn holds_effect(&self, effect: Effect) -> bool {
        self.has("mob_effect", effect.id())
    }
}

/// `ConsumeEffect`: what a consumed stack, or one that saved its holder
/// from death, does to who had it.
#[derive(Clone, Debug, PartialEq)]
pub enum ConsumeEffect {
    /// `apply_effects`: all of them, `probability` of the time.
    Apply(Vec<Active>, f32),
    /// `remove_effects`.
    Remove(Set),
    /// `clear_all_effects`.
    Clear,
    /// `teleport_randomly`: within half of `diameter` each way.
    Teleport { diameter: f32, directional_particles: bool },
    /// `play_sound`.
    Sound(String),
}

/// `PotionContents`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PotionContents {
    pub potion: Option<crate::potion::Potion>,
    pub custom_color: Option<i32>,
    pub custom_effects: Vec<Active>,
    pub custom_name: Option<String>,
}

/// `UseCooldown`.
#[derive(Clone, Debug, PartialEq)]
pub struct UseCooldown {
    pub seconds: f32,
    pub group: Option<String>,
}

impl UseCooldown {
    /// `UseCooldown.ticks`.
    pub fn ticks(&self) -> u32 {
        (self.seconds * 20.0) as u32
    }
}

/// `Weapon`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weapon {
    pub item_damage_per_attack: u32,
    pub disable_blocking_for_seconds: f32,
}

/// `BlocksAttacks.DamageReduction`.
#[derive(Clone, Debug, PartialEq)]
pub struct Reduction {
    pub angle: f32,
    pub kinds: Option<Set>,
    pub base: f32,
    pub factor: f32,
}

/// `BlocksAttacks`.
#[derive(Clone, Debug, PartialEq)]
pub struct BlocksAttacks {
    pub delay_seconds: f32,
    pub disable_cooldown_scale: f32,
    pub reductions: Vec<Reduction>,
    /// `ItemDamageFunction`: `threshold`, `base`, `factor`.
    pub item_damage: [f32; 3],
    pub bypassed_by: Option<Set>,
    pub block_sound: Option<String>,
    pub disabled_sound: Option<String>,
}

impl BlocksAttacks {
    /// `blockDelayTicks`.
    pub fn delay_ticks(&self) -> u32 {
        crate::loot_data::number::java_round(self.delay_seconds * 20.0) as u32
    }

    /// `disableBlockingForTicks`.
    pub fn disabled_ticks(&self, base_seconds: f32) -> u32 {
        let seconds = base_seconds * self.disable_cooldown_scale;
        if seconds > 0.0 { crate::loot_data::number::java_round(seconds * 20.0) as u32 } else { 0 }
    }

    /// `resolveBlockedDamage`: how much of `damage` is blocked when it comes
    /// from `angle` radians off where the blocker looks.
    pub fn blocked(&self, kind: DamageType, damage: f32, angle: f64) -> f32 {
        let part = |r: &Reduction| {
            let misses = angle > f64::from(std::f32::consts::PI / 180.0 * r.angle)
                || r.kinds.as_ref().is_some_and(|k| !k.holds_damage(kind));
            if misses { 0.0 } else { (r.base + r.factor * damage).clamp(0.0, damage) }
        };
        self.reductions.iter().map(part).sum::<f32>().min(damage)
    }

    /// `ItemDamageFunction.apply`: the uses a blocked hit takes.
    pub fn wear(&self, damage: f32) -> u32 {
        let [threshold, base, factor] = self.item_damage;
        if damage < threshold { 0 } else { (base + factor * damage).floor().max(0.0) as u32 }
    }
}

/// `Equippable`.
#[derive(Clone, Debug, PartialEq)]
pub struct Equippable {
    pub slot: GearSlot,
    pub equip_sound: Option<String>,
    /// The equipment asset its armor is drawn with (`minecraft:diamond`).
    pub asset_id: Option<String>,
    pub camera_overlay: Option<String>,
    pub allowed_entities: Option<Set>,
    pub dispensable: bool,
    pub swappable: bool,
    pub damage_on_hurt: bool,
    pub equip_on_interact: bool,
    pub can_be_sheared: bool,
    pub shearing_sound: Option<String>,
}

impl Equippable {
    /// `canBeEquippedBy`.
    pub fn worn_by(&self, entity: &str) -> bool {
        self.allowed_entities.as_ref().is_none_or(|s| s.holds_entity(entity))
    }

    /// The sound event of it going on.
    pub fn equip_sound(&self) -> &str {
        self.equip_sound.as_deref().unwrap_or("item.armor.equip_generic")
    }
}

/// `ItemUseAnimation`'s names by id, in the order of
/// [`crate::content::item_use::UseAnimation::ALL`].
pub(crate) const ANIMATIONS: [&str; 12] = [
    "none",
    "eat",
    "drink",
    "block",
    "bow",
    "trident",
    "crossbow",
    "spyglass",
    "toot_horn",
    "brush",
    "bundle",
    "spear",
];

/// `Consumable`.
#[derive(Clone, Debug, PartialEq)]
pub struct Consumable {
    pub consume_seconds: f32,
    pub animation: String,
    pub sound: Option<String>,
    pub has_consume_particles: bool,
    pub on_consume_effects: Vec<ConsumeEffect>,
}

impl Consumable {
    /// `consumeTicks`.
    pub fn ticks(&self) -> u32 {
        (self.consume_seconds * 20.0) as u32
    }

    /// Its `animation`'s id in `ItemUseAnimation`.
    pub fn animation_id(&self) -> usize {
        ANIMATIONS.iter().position(|a| *a == self.animation).unwrap_or(0)
    }
}

/// `FoodProperties`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Food {
    pub nutrition: u32,
    pub saturation: f32,
    pub can_always_eat: bool,
}

/// `Rarity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

impl Rarity {
    const ALL: [(Rarity, &'static str); 4] =
        [(Rarity::Common, "common"), (Rarity::Uncommon, "uncommon"), (Rarity::Rare, "rare"), (Rarity::Epic, "epic")];

    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].1
    }

    /// The item's in Java's item defaults. A goat horn of any sound and an
    /// ominous bottle of any strength is one item there and several here.
    fn of_item(item: Item) -> Self {
        if crate::content::goat_horn::instrument(item).is_some()
            || crate::world::trial::ominous_amplifier(item).is_some()
        {
            return Rarity::Uncommon;
        }
        let id = crate::content::advanced_tooltip::item_java_id(item);
        let rarity = defaults().components.get(&id).and_then(|c| c.get("rarity"));
        let named = |json: &String| Self::ALL.iter().find(|(_, name)| *name == json.trim_matches('"'));
        rarity.and_then(named).map_or(Rarity::Common, |(rarity, _)| *rarity)
    }

    /// `Rarity.color`.
    pub fn color(self) -> u32 {
        match self {
            Rarity::Common => crate::text::WHITE,
            Rarity::Uncommon => crate::text::YELLOW,
            Rarity::Rare => crate::text::AQUA,
            Rarity::Epic => crate::text::LIGHT_PURPLE,
        }
    }
}

/// `item_name`: the component's JSON, its text and that text's words.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnName {
    pub json: String,
    pub text: Text,
    pub words: String,
}

/// A stack's own components, parsed. `None` (or `false`) where it sets
/// none; what it takes away is in [`Own::removed`].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Own {
    pub removed: Vec<&'static str>,
    pub attribute_modifiers: Option<Vec<Modifier>>,
    /// `BlockItemStateProperties` keeps unknown names and values. Only
    /// placement asks whether the receiving block can use them.
    pub block_state: Option<BTreeMap<String, String>>,
    pub blocks_attacks: Option<BlocksAttacks>,
    /// `charged_projectiles`, when they aren't what loading makes of one
    /// bolt ([`Stack::charged_projectiles`]).
    pub charged: Option<Vec<Stack>>,
    pub consumable: Option<Consumable>,
    pub damage_resistant: Option<Set>,
    pub death_protection: Option<Vec<ConsumeEffect>>,
    /// `DebugStickState`: the selected property for each namespaced block id.
    pub debug_stick_state: Option<BTreeMap<String, String>>,
    pub enchantable: Option<u32>,
    pub glint: Option<bool>,
    pub equippable: Option<Equippable>,
    pub food: Option<Food>,
    pub glider: bool,
    pub intangible: bool,
    pub item_name: Option<OwnName>,
    pub max_damage: Option<u32>,
    pub max_stack_size: Option<u8>,
    pub potion: Option<PotionContents>,
    pub potion_duration_scale: Option<f32>,
    pub rarity: Option<Rarity>,
    pub repairable: Option<Set>,
    /// `suspicious_stew_effects`, each with its ticks.
    pub stew: Option<Vec<(Effect, u32)>>,
    pub tool: Option<Tool>,
    pub tooltip_style: Option<String>,
    pub unbreakable: bool,
    pub use_cooldown: Option<UseCooldown>,
    pub use_remainder: Option<Stack>,
    pub weapon: Option<Weapon>,
}

/// The same block and property codec for stack patches and predicates.
pub(crate) fn debug_stick_state(v: &Value) -> Result<BTreeMap<String, String>, String> {
    let mut selected = BTreeMap::new();
    for (block, value) in object(v, "debug_stick_state")? {
        let property = value.as_str().ok_or("Expected a property name")?;
        if crate::commands::blocks::property_values(crate::loot_data::short_id(block), property).is_none() {
            return Err(format!("No property on {block} with name: {property}"));
        }
        if selected.insert(crate::loot_data::full_id(block), property.to_owned()).is_some() {
            return Err(format!("Duplicate block: {block}"));
        }
    }
    Ok(selected)
}

impl Own {
    pub fn removes(&self, component: &str) -> bool {
        self.removed.contains(&component)
    }

    /// The parsed form of `patch`, each value of which was checked.
    pub(super) fn of(patch: &Patch) -> Self {
        let mut own = Self::default();
        for (&id, value) in patch {
            let set = value
                .as_ref()
                .map(|v| serde_json::from_str(v).map_err(|e| e.to_string()).and_then(|v| own.set(id, &v)));
            if !matches!(set, Some(Ok(()))) {
                own.removed.push(id);
            }
        }
        own
    }

    fn set(&mut self, id: &str, v: &Value) -> Result<(), String> {
        match id {
            "attribute_modifiers" => self.attribute_modifiers = Some(modifiers(v)?),
            "block_state" => {
                let fields = object(v, id)?
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), v.as_str().ok_or("block_state values must be strings")?.to_owned())));
                self.block_state = Some(fields.collect::<Result<_, String>>()?);
            }
            "blocks_attacks" => self.blocks_attacks = Some(blocks_attacks(v)?),
            "charged_projectiles" => {
                let all = v.as_array().ok_or("Not a list")?;
                if all.len() > MAX_CHARGED {
                    return Err(format!("List is too long: {}, expected range [0-{MAX_CHARGED}]", all.len()));
                }
                let stacks = all.iter().map(|v| template(v).ok_or("not an item stack"));
                self.charged = Some(stacks.collect::<Result<_, _>>()?);
            }
            "consumable" => self.consumable = Some(consumable(v)?),
            "damage_resistant" => {
                let types = v.get("types").ok_or("damage_resistant needs types")?;
                self.damage_resistant = Some(damage_types(types)?);
            }
            "death_protection" => {
                let o = object(v, id)?;
                self.death_protection = Some(consume_effects(o.get("death_effects"))?);
            }
            "debug_stick_state" => self.debug_stick_state = Some(debug_stick_state(v)?),
            "enchantable" => {
                self.enchantable =
                    Some(int(v, "value", None)?.filter(|&n| n > 0).ok_or("enchantable: value is over 0")?);
            }
            "enchantment_glint_override" => self.glint = Some(boolean(v).ok_or("Not a boolean")?),
            "equippable" => self.equippable = Some(equippable(v)?),
            "food" => {
                self.food = Some(Food {
                    nutrition: int(v, "nutrition", None)?.ok_or("food needs a nutrition of 0 or more")?,
                    saturation: v
                        .get("saturation")
                        .and_then(Value::as_f64)
                        .map(|n| n as f32)
                        .filter(|n| n.is_finite())
                        .ok_or("food needs a saturation")?,
                    can_always_eat: flag(v, "can_always_eat", false)?,
                });
            }
            "glider" => {
                object(v, id)?;
                self.glider = true;
            }
            "intangible_projectile" => {
                object(v, id)?;
                self.intangible = true;
            }
            "item_name" => {
                let json = crate::commands::text::item::component(v.clone())?;
                let text = crate::text::from_json(&json).ok_or("not a text component")?;
                let words = text.words().into_owned();
                self.item_name = Some(OwnName { json: json.to_string(), text, words });
            }
            "max_damage" => {
                let n = v.as_i64().filter(|n| (1..=i64::from(i32::MAX)).contains(n));
                self.max_damage = Some(n.ok_or("max_damage is a whole number over 0")? as u32);
            }
            "max_stack_size" => {
                let n = v.as_i64().filter(|n| (1..=99).contains(n));
                self.max_stack_size = Some(n.ok_or("max_stack_size is 1 to 99")? as u8);
            }
            "potion_contents" => self.potion = Some(potion_contents(v)?),
            "potion_duration_scale" => {
                self.potion_duration_scale = Some(number(v).filter(|&n| n >= 0.0).ok_or("Not a number of 0 or more")?);
            }
            "rarity" => {
                let found = Rarity::ALL.iter().find(|(_, n)| v.as_str() == Some(*n));
                self.rarity = Some(found.ok_or_else(|| format!("Unknown element name:{v}"))?.0);
            }
            "repairable" => {
                let items = v.get("items").ok_or("repairable needs items")?;
                self.repairable = Some(Set::read(items, "item", |id| crate::java_registry::item(id, "").is_some())?);
            }
            "suspicious_stew_effects" => {
                let entry = |e: &Value| {
                    let ticks =
                        e.get("duration").map_or(Some(160), Value::as_i64).ok_or("duration is a whole number")?;
                    effect(&json!({"id": e.get("id"), "duration": ticks})).map(|a| (a.effect, a.ticks))
                };
                self.stew = Some(list(Some(v), id)?.iter().map(entry).collect::<Result<_, _>>()?);
            }
            "tool" => self.tool = Some(Tool::read(v)?),
            "tooltip_style" => self.tooltip_style = Some(location(v)?),
            "unbreakable" => {
                object(v, id)?;
                self.unbreakable = true;
            }
            "use_cooldown" => {
                let seconds = v.get("seconds").and_then(number).filter(|&n| n > 0.0);
                self.use_cooldown = Some(UseCooldown {
                    seconds: seconds.ok_or("use_cooldown needs seconds over 0")?,
                    group: v.get("cooldown_group").map(location).transpose()?,
                });
            }
            "use_remainder" => {
                self.use_remainder = Some(template(v).ok_or("use_remainder is an item stack")?);
            }
            "weapon" => {
                self.weapon = Some(Weapon {
                    item_damage_per_attack: int(v, "item_damage_per_attack", Some(1))?.unwrap_or(1),
                    disable_blocking_for_seconds: positive(v, "disable_blocking_for_seconds", 0.0)?,
                });
            }
            _ => return Err(format!("the {id} component isn't one of a stack's own")),
        }
        Ok(())
    }

    /// The component as its codec writes it: what is at its default is left
    /// out.
    fn json(&self, id: &str) -> Option<Value> {
        Some(match id {
            "attribute_modifiers" => modifiers_json(self.attribute_modifiers.as_ref()?),
            "block_state" => json!(self.block_state.as_ref()?),
            "blocks_attacks" => blocks_attacks_json(self.blocks_attacks.as_ref()?),
            "charged_projectiles" => self.charged.as_ref()?.iter().map(template_json).collect(),
            "consumable" => consumable_json(self.consumable.as_ref()?),
            "damage_resistant" => json!({"types": self.damage_resistant.as_ref()?.json()}),
            "death_protection" => {
                let effects = self.death_protection.as_ref()?;
                if effects.is_empty() { json!({}) } else { json!({"death_effects": effects_json(effects)}) }
            }
            "debug_stick_state" => json!(self.debug_stick_state.as_ref()?),
            "enchantable" => json!({"value": self.enchantable?}),
            "enchantment_glint_override" => json!(self.glint?),
            "equippable" => equippable_json(self.equippable.as_ref()?),
            "food" => {
                let f = self.food?;
                let mut o = json!({"nutrition": f.nutrition, "saturation": float(f.saturation)});
                if f.can_always_eat {
                    o["can_always_eat"] = json!(true);
                }
                o
            }
            "glider" if self.glider => json!({}),
            "intangible_projectile" if self.intangible => json!({}),
            "item_name" => serde_json::from_str(&self.item_name.as_ref()?.json).ok()?,
            "max_damage" => json!(self.max_damage?),
            "max_stack_size" => json!(self.max_stack_size?),
            "potion_contents" => potion_json(self.potion.as_ref()?),
            "potion_duration_scale" => float(self.potion_duration_scale?),
            "rarity" => json!(self.rarity?.name()),
            "repairable" => json!({"items": self.repairable.as_ref()?.json()}),
            "suspicious_stew_effects" => stew_json(self.stew.as_ref()?),
            "tool" => self.tool.as_ref()?.json(),
            "tooltip_style" => json!(self.tooltip_style.as_ref()?),
            "unbreakable" if self.unbreakable => json!({}),
            "use_cooldown" => {
                let c = self.use_cooldown.as_ref()?;
                let mut o = json!({"seconds": float(c.seconds)});
                if let Some(group) = &c.group {
                    o["cooldown_group"] = json!(group);
                }
                o
            }
            "use_remainder" => template_json(self.use_remainder.as_ref()?),
            "weapon" => {
                let w = self.weapon?;
                let mut o = Map::new();
                if w.item_damage_per_attack != 1 {
                    o.insert("item_damage_per_attack".into(), json!(w.item_damage_per_attack));
                }
                if w.disable_blocking_for_seconds != 0.0 {
                    o.insert("disable_blocking_for_seconds".into(), float(w.disable_blocking_for_seconds));
                }
                Value::Object(o)
            }
            _ => return None,
        })
    }
}

/// The component `id` (one of [`KINDS`]) from its Java JSON, as the text
/// kept of it, or what is wrong with it.
pub fn read(id: &'static str, v: &Value) -> Result<String, String> {
    Ok(parse(id, v)?.1)
}

/// [`read`], with the component itself.
fn parse(id: &'static str, v: &Value) -> Result<(Own, String), String> {
    let mut own = Own::default();
    own.set(id, v).map_err(|e| format!("Malformed 'minecraft:{id}' component: '{e}'"))?;
    let text = own.json(id).ok_or("the component can't be kept")?.to_string();
    if text.len() > MAX_COMPONENT {
        return Err(format!("the {id} component is too long: {} > {MAX_COMPONENT} bytes", text.len()));
    }
    Ok((own, text))
}

/// Whether `v` has at most `depth` lists and compounds inside each other.
fn nests_within(v: &Value, depth: usize) -> bool {
    match v {
        Value::Array(a) => depth > 0 && a.iter().all(|v| nests_within(v, depth - 1)),
        Value::Object(o) => depth > 0 && o.values().all(|v| nests_within(v, depth - 1)),
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// The codecs
// ---------------------------------------------------------------------------

/// A Java `float` as JSON, with the digits it is written with.
fn float(n: f32) -> Value {
    n.to_string().parse::<f64>().map_or(Value::Null, |n| json!(n))
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}

/// `Codec.BOOL`, which NBT gives as a number.
fn boolean(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_f64() != Some(0.0)),
        _ => None,
    }
}

fn flag(v: &Value, key: &str, default: bool) -> Result<bool, String> {
    v.get(key).map_or(Ok(default), |b| boolean(b).ok_or_else(|| format!("{key} is a boolean")))
}

/// `NON_NEGATIVE_FLOAT` with a default.
fn positive(v: &Value, key: &str, default: f32) -> Result<f32, String> {
    v.get(key).map_or(Ok(default), |n| {
        number(n).filter(|&n| n >= 0.0).ok_or_else(|| format!("{key} is a number of 0 or more"))
    })
}

/// `NON_NEGATIVE_INT`, `None` when absent and without a default.
fn int(v: &Value, key: &str, default: Option<u32>) -> Result<Option<u32>, String> {
    match v.get(key) {
        None => Ok(default),
        Some(n) => {
            let n = n.as_i64().filter(|n| (0..=i64::from(i32::MAX)).contains(n));
            n.map(|n| Some(n as u32)).ok_or_else(|| format!("{key} is a whole number of 0 or more"))
        }
    }
}

fn object<'a>(v: &'a Value, what: &str) -> Result<&'a Map<String, Value>, String> {
    v.as_object().ok_or_else(|| format!("Not a map: {what}"))
}

fn list<'a>(v: Option<&'a Value>, what: &str) -> Result<&'a [Value], String> {
    match v {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        Some(_) => Err(format!("{what} is a list")),
    }
}

/// A resource location, with its namespace.
fn location(v: &Value) -> Result<String, String> {
    let id = v.as_str().ok_or("Not a string")?;
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    if !crate::resource_pack::stack::valid_location(ns, path) {
        return Err(format!("Not a valid resource location: {id}"));
    }
    Ok(format!("{ns}:{path}"))
}

/// `SoundEvent.CODEC`: its id, or `{sound_id, range}`, whose range the game
/// takes from the volume.
fn sound(v: &Value) -> Result<String, String> {
    location(v.get("sound_id").unwrap_or(v))
}

/// `ItemStackTemplate.CODEC`: an item stack, or an item's id alone.
fn template(v: &Value) -> Option<Stack> {
    match v {
        Value::String(id) => crate::java_registry::item(id, "").map(|i| Stack::new(i, 1)),
        v => match crate::commands::stack_nbt::json_tag(v) {
            crate::nbt::Tag::Compound(c) => crate::commands::entity_nbt::stack_from_tag(&c),
            _ => None,
        },
    }
}

fn template_json(stack: &Stack) -> Value {
    let tag = crate::commands::entity_nbt::stack_tag(stack);
    crate::commands::stack_nbt::tag_json(&crate::nbt::Tag::Compound(tag))
}

/// The most projectiles a crossbow holds: Java's 1024 is more than one
/// shot of this game's should make.
pub const MAX_CHARGED: usize = 64;

fn damage_types(v: &Value) -> Result<Set, String> {
    Set::read(v, "damage type", |id| DamageType::from_id(id).is_some())
}

/// `ItemAttributeModifiers.CODEC`: a list of entries.
fn modifiers(v: &Value) -> Result<Vec<Modifier>, String> {
    let entries = v.as_array().ok_or("Not a list")?;
    entries
        .iter()
        .map(|e| {
            let text = |key: &str| e.get(key).and_then(Value::as_str).ok_or_else(|| format!("No key {key}"));
            let kind = text("type")?;
            let display = match e.get("display") {
                None => Display::Default,
                Some(d) => match d.get("type").and_then(Value::as_str) {
                    Some("default") => Display::Default,
                    Some("hidden") => Display::Hidden,
                    Some("override") => {
                        let value = d.get("value").ok_or("No key value")?;
                        Display::Text(crate::commands::text::item::component(value.clone())?.to_string())
                    }
                    _ => return Err("display is default, hidden or override".to_owned()),
                },
            };
            let operation = text("operation")?;
            let slot = e.get("slot").map_or(Ok("any"), |s| s.as_str().ok_or("slot is a name"))?;
            Ok(Modifier {
                attribute: attributes::by_id(kind).ok_or_else(|| format!("unknown attribute: {kind}"))?.id,
                id: location(e.get("id").ok_or("No key id")?)?,
                amount: e.get("amount").and_then(Value::as_f64).filter(|n| n.is_finite()).ok_or("No key amount")?,
                operation: attributes::operation_from(operation)
                    .ok_or_else(|| format!("Unknown element name:{operation}"))?,
                slot: SlotGroup::from_name(slot).ok_or_else(|| format!("Unknown element name:{slot}"))?,
                display,
            })
        })
        .collect()
}

/// `attribute_modifiers` holding `all`.
pub fn modifiers_json(all: &[Modifier]) -> Value {
    all.iter().map(modifier_json).collect()
}

fn modifier_json(m: &Modifier) -> Value {
    let mut o = json!({
        "type": format!("minecraft:{}", m.attribute),
        "id": m.id,
        "amount": m.amount,
        "operation": attributes::operation_name(m.operation),
    });
    if m.slot != SlotGroup::Any {
        o["slot"] = json!(m.slot.name());
    }
    match &m.display {
        Display::Default => {}
        Display::Hidden => o["display"] = json!({"type": "hidden"}),
        Display::Text(text) => {
            let value: Value = serde_json::from_str(text).unwrap_or_default();
            o["display"] = json!({"type": "override", "value": value});
        }
    }
    o
}

/// `MobEffectInstance.CODEC`.
fn effect(v: &Value) -> Result<Active, String> {
    let id = v.get("id").and_then(Value::as_str).ok_or("No key id")?;
    let effect =
        Effect::from_id(id.strip_prefix("minecraft:").unwrap_or(id)).ok_or_else(|| format!("unknown effect: {id}"))?;
    let amplifier = v.get("amplifier").map_or(Some(0), Value::as_i64);
    // NBT holds the unsigned byte as a signed one.
    let amplifier = amplifier.map(|n| if (-128..0).contains(&n) { n + 256 } else { n });
    let amplifier = amplifier.filter(|n| (0..=255).contains(n)).ok_or("amplifier is 0 to 255")? as u8;
    let duration = v.get("duration").map_or(Some(0), Value::as_i64).ok_or("duration is a whole number")?;
    let ticks = if duration < 0 { INFINITE } else { duration.min(i64::from(i32::MAX)) as u32 };
    let particles = flag(v, "show_particles", true)?;
    Ok(Active::new(effect, amplifier, ticks).with_flags(
        flag(v, "ambient", false)?,
        particles,
        flag(v, "show_icon", particles)?,
    ))
}

fn effects(v: Option<&Value>, what: &str) -> Result<Vec<Active>, String> {
    list(v, what)?.iter().map(effect).collect()
}

fn effect_json(a: &Active) -> Value {
    let mut o = json!({"id": format!("minecraft:{}", a.effect.id())});
    if a.amplifier != 0 {
        o["amplifier"] = json!(a.amplifier);
    }
    if a.java_duration() != 0 {
        o["duration"] = json!(a.java_duration());
    }
    if a.ambient {
        o["ambient"] = json!(true);
    }
    if !a.particles {
        o["show_particles"] = json!(false);
    }
    o["show_icon"] = json!(a.show_icon);
    o
}

/// `SuspiciousStewEffects.CODEC`: 160 ticks are left out.
pub(crate) fn stew_json(effects: &[(Effect, u32)]) -> Value {
    effects
        .iter()
        .map(|(effect, ticks)| {
            let mut o = json!({"id": format!("minecraft:{}", effect.id())});
            if *ticks != 160 {
                o["duration"] = json!(if *ticks == INFINITE { -1 } else { i64::from(*ticks) });
            }
            o
        })
        .collect()
}

fn consume_effects(v: Option<&Value>) -> Result<Vec<ConsumeEffect>, String> {
    list(v, "the effects")?
        .iter()
        .map(|e| {
            let kind = e.get("type").and_then(Value::as_str).ok_or("No key type")?;
            Ok(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
                "apply_effects" => {
                    let chance = positive(e, "probability", 1.0)?;
                    if chance > 1.0 {
                        return Err("probability is 0 to 1".to_owned());
                    }
                    e.get("effects").ok_or("No key effects")?;
                    ConsumeEffect::Apply(effects(e.get("effects"), "effects")?, chance)
                }
                "remove_effects" => {
                    let which = e.get("effects").ok_or("No key effects")?;
                    let known = |id: &str| Effect::from_id(id.strip_prefix("minecraft:").unwrap_or(id)).is_some();
                    ConsumeEffect::Remove(Set::read(which, "effect", known)?)
                }
                "clear_all_effects" => ConsumeEffect::Clear,
                "teleport_randomly" => ConsumeEffect::Teleport {
                    diameter: Some(positive(e, "diameter", 16.0)?).filter(|&d| d > 0.0).ok_or("diameter is over 0")?,
                    directional_particles: flag(e, "directional_particles", true)?,
                },
                "play_sound" => ConsumeEffect::Sound(sound(e.get("sound").ok_or("No key sound")?)?),
                other => return Err(format!("Unknown registry key: {other}")),
            })
        })
        .collect()
}

fn effects_json(all: &[ConsumeEffect]) -> Value {
    all.iter()
        .map(|e| match e {
            ConsumeEffect::Apply(effects, chance) => {
                let effects: Vec<Value> = effects.iter().map(effect_json).collect();
                let mut o = json!({"type": "minecraft:apply_effects", "effects": effects});
                if *chance != 1.0 {
                    o["probability"] = float(*chance);
                }
                o
            }
            ConsumeEffect::Remove(set) => json!({"type": "minecraft:remove_effects", "effects": set.json()}),
            ConsumeEffect::Clear => json!({"type": "minecraft:clear_all_effects"}),
            ConsumeEffect::Teleport { diameter, directional_particles } => {
                let mut o = json!({"type": "minecraft:teleport_randomly"});
                if *diameter != 16.0 {
                    o["diameter"] = float(*diameter);
                }
                if !directional_particles {
                    o["directional_particles"] = json!(false);
                }
                o
            }
            ConsumeEffect::Sound(id) => json!({"type": "minecraft:play_sound", "sound": id}),
        })
        .collect()
}

/// `PotionContents.CODEC`: its fields, or a potion's id alone.
fn potion_contents(v: &Value) -> Result<PotionContents, String> {
    let potion = |v: &Value| {
        let id = v.as_str().ok_or("potion is an id")?;
        crate::potion::Potion::from_id(id).ok_or_else(|| format!("unknown potion: {id}"))
    };
    if v.is_string() {
        return Ok(PotionContents { potion: Some(potion(v)?), ..Default::default() });
    }
    object(v, "potion_contents")?;
    let color = v.get("custom_color").map(|c| {
        let c = c.as_i64().filter(|n| i32::try_from(*n).is_ok() || (0..=i64::from(u32::MAX)).contains(n));
        c.map(|n| n as i32).ok_or("custom_color is a whole number")
    });
    Ok(PotionContents {
        potion: v.get("potion").map(potion).transpose()?,
        custom_color: color.transpose()?,
        custom_effects: effects(v.get("custom_effects"), "custom_effects")?,
        custom_name: match v.get("custom_name") {
            None => None,
            Some(n) => Some(n.as_str().ok_or("custom_name is a string")?.to_owned()),
        },
    })
}

pub(crate) fn potion_json(p: &PotionContents) -> Value {
    let mut o = Map::new();
    if let Some(potion) = p.potion {
        o.insert("potion".into(), json!(format!("minecraft:{}", potion.info().id)));
    }
    if let Some(color) = p.custom_color {
        o.insert("custom_color".into(), json!(color));
    }
    if !p.custom_effects.is_empty() {
        o.insert("custom_effects".into(), p.custom_effects.iter().map(effect_json).collect());
    }
    if let Some(name) = &p.custom_name {
        o.insert("custom_name".into(), json!(name));
    }
    Value::Object(o)
}

fn blocks_attacks(v: &Value) -> Result<BlocksAttacks, String> {
    object(v, "blocks_attacks")?;
    let reductions = match v.get("damage_reductions") {
        None => vec![Reduction { angle: 90.0, kinds: None, base: 0.0, factor: 1.0 }],
        some => list(some, "damage_reductions")?
            .iter()
            .map(|r| {
                Ok(Reduction {
                    angle: Some(positive(r, "horizontal_blocking_angle", 90.0)?)
                        .filter(|&a| a > 0.0)
                        .ok_or("horizontal_blocking_angle is over 0")?,
                    kinds: r.get("type").map(damage_types).transpose()?,
                    base: r.get("base").and_then(number).ok_or("No key base")?,
                    factor: r.get("factor").and_then(number).ok_or("No key factor")?,
                })
            })
            .collect::<Result<_, String>>()?,
    };
    let item_damage = match v.get("item_damage") {
        None => DEFAULT_ITEM_DAMAGE,
        Some(d) => {
            let get = |k: &str| d.get(k).and_then(number).ok_or_else(|| format!("No key {k}"));
            [
                Some(get("threshold")?).filter(|&n| n >= 0.0).ok_or("threshold is 0 or more")?,
                get("base")?,
                get("factor")?,
            ]
        }
    };
    Ok(BlocksAttacks {
        delay_seconds: positive(v, "block_delay_seconds", 0.0)?,
        disable_cooldown_scale: positive(v, "disable_cooldown_scale", 1.0)?,
        reductions,
        item_damage,
        bypassed_by: v.get("bypassed_by").map(damage_types).transpose()?,
        block_sound: v.get("block_sound").map(sound).transpose()?,
        disabled_sound: v.get("disabled_sound").map(sound).transpose()?,
    })
}

/// `ItemDamageFunction.DEFAULT`.
const DEFAULT_ITEM_DAMAGE: [f32; 3] = [1.0, 0.0, 1.0];

fn blocks_attacks_json(b: &BlocksAttacks) -> Value {
    let mut o = Map::new();
    if b.delay_seconds != 0.0 {
        o.insert("block_delay_seconds".into(), float(b.delay_seconds));
    }
    if b.disable_cooldown_scale != 1.0 {
        o.insert("disable_cooldown_scale".into(), float(b.disable_cooldown_scale));
    }
    if b.reductions != [Reduction { angle: 90.0, kinds: None, base: 0.0, factor: 1.0 }] {
        let all = b.reductions.iter().map(|r| {
            let mut o = json!({"base": float(r.base), "factor": float(r.factor)});
            if r.angle != 90.0 {
                o["horizontal_blocking_angle"] = float(r.angle);
            }
            if let Some(kinds) = &r.kinds {
                o["type"] = kinds.json();
            }
            o
        });
        o.insert("damage_reductions".into(), all.collect());
    }
    if b.item_damage != DEFAULT_ITEM_DAMAGE {
        let [threshold, base, factor] = b.item_damage.map(float);
        o.insert("item_damage".into(), json!({"threshold": threshold, "base": base, "factor": factor}));
    }
    if let Some(s) = &b.bypassed_by {
        o.insert("bypassed_by".into(), s.json());
    }
    for (key, sound) in [("block_sound", &b.block_sound), ("disabled_sound", &b.disabled_sound)] {
        if let Some(id) = sound {
            o.insert(key.into(), json!(id));
        }
    }
    Value::Object(o)
}

fn equippable(v: &Value) -> Result<Equippable, String> {
    let slot = v.get("slot").and_then(Value::as_str).ok_or("No key slot")?;
    let known = |id: &str| {
        let id = id.strip_prefix("minecraft:").unwrap_or(id);
        id == "player" || attributes::is_living(id)
    };
    Ok(Equippable {
        slot: GearSlot::from_name(slot).ok_or_else(|| format!("Unknown element name:{slot}"))?,
        equip_sound: v.get("equip_sound").map(sound).transpose()?,
        asset_id: v.get("asset_id").map(location).transpose()?,
        camera_overlay: v.get("camera_overlay").map(location).transpose()?,
        allowed_entities: v.get("allowed_entities").map(|s| Set::read(s, "entity type", known)).transpose()?,
        dispensable: flag(v, "dispensable", true)?,
        swappable: flag(v, "swappable", true)?,
        damage_on_hurt: flag(v, "damage_on_hurt", true)?,
        equip_on_interact: flag(v, "equip_on_interact", false)?,
        can_be_sheared: flag(v, "can_be_sheared", false)?,
        shearing_sound: v.get("shearing_sound").map(sound).transpose()?,
    })
}

fn equippable_json(e: &Equippable) -> Value {
    let mut o = json!({"slot": e.slot.name()});
    let texts = [
        ("equip_sound", &e.equip_sound),
        ("asset_id", &e.asset_id),
        ("camera_overlay", &e.camera_overlay),
        ("shearing_sound", &e.shearing_sound),
    ];
    for (key, id) in texts {
        if let Some(id) = id {
            o[key] = json!(id);
        }
    }
    if let Some(s) = &e.allowed_entities {
        o["allowed_entities"] = s.json();
    }
    let flags = [
        ("dispensable", e.dispensable, true),
        ("swappable", e.swappable, true),
        ("damage_on_hurt", e.damage_on_hurt, true),
        ("equip_on_interact", e.equip_on_interact, false),
        ("can_be_sheared", e.can_be_sheared, false),
    ];
    for (key, on, default) in flags {
        if on != default {
            o[key] = json!(on);
        }
    }
    o
}

fn consumable(v: &Value) -> Result<Consumable, String> {
    object(v, "consumable")?;
    let animation = v.get("animation").map_or(Ok("eat"), |a| a.as_str().ok_or("animation is a name"))?;
    if !ANIMATIONS.contains(&animation) {
        return Err(format!("Unknown element name:{animation}"));
    }
    Ok(Consumable {
        consume_seconds: positive(v, "consume_seconds", 1.6)?,
        animation: animation.to_owned(),
        sound: v.get("sound").map(sound).transpose()?,
        has_consume_particles: flag(v, "has_consume_particles", true)?,
        on_consume_effects: consume_effects(v.get("on_consume_effects"))?,
    })
}

fn consumable_json(c: &Consumable) -> Value {
    let mut o = Map::new();
    if c.consume_seconds != 1.6 {
        o.insert("consume_seconds".into(), float(c.consume_seconds));
    }
    if c.animation != "eat" {
        o.insert("animation".into(), json!(c.animation));
    }
    if let Some(s) = &c.sound {
        o.insert("sound".into(), json!(s));
    }
    if !c.has_consume_particles {
        o.insert("has_consume_particles".into(), json!(false));
    }
    if !c.on_consume_effects.is_empty() {
        o.insert("on_consume_effects".into(), effects_json(&c.on_consume_effects));
    }
    Value::Object(o)
}

// ---------------------------------------------------------------------------
// The items' defaults
// ---------------------------------------------------------------------------

/// Java 26.4.1's default components, for what the game's own item tables
/// don't say: the attribute lines of a tooltip, and whether a component a
/// stack sets is only its item's own again.
struct Defaults {
    modifiers: HashMap<String, Vec<Modifier>>,
    components: HashMap<String, HashMap<&'static str, String>>,
}

fn defaults() -> &'static Defaults {
    static DEFAULTS: OnceLock<Defaults> = OnceLock::new();
    DEFAULTS.get_or_init(|| {
        let modifiers = include_str!("../../tests/fixtures/java/26.4/item_predicates.json");
        let modifiers: Value = serde_json::from_str(modifiers).expect("item_predicates.json");
        let modifiers = modifiers["attribute_modifiers"].as_object().into_iter().flatten().map(|(item, all)| {
            let all = all.as_array().into_iter().flatten().filter_map(|m| {
                let id = crate::loot_data::full_id(m[2].as_str()?);
                Some(Modifier {
                    attribute: attributes::by_id(m[0].as_str()?)?.id,
                    // Heads and the pumpkin hide theirs (`Items`' waypoint
                    // hiding modifier has `Display.hidden()`).
                    display: if id == WAYPOINT_HIDING { Display::Hidden } else { Display::Default },
                    id,
                    amount: m[1].as_f64()?,
                    operation: attributes::operation_from(m[3].as_str()?)?,
                    slot: SlotGroup::from_name(m[4].as_str()?)?,
                })
            });
            (item.clone(), all.collect())
        });
        let modifiers = modifiers.collect();
        let values = include_str!("../../tests/fixtures/java/26.4.1/default_components.json");
        let values: Value = serde_json::from_str(values).expect("default_components.json");
        let mut components: HashMap<String, HashMap<&'static str, String>> = HashMap::new();
        for (id, groups) in values["components"].as_object().into_iter().flatten() {
            let Some(id) = kind(id) else { continue };
            for group in groups.as_array().into_iter().flatten() {
                let Ok(value) = read(id, &group["value"]) else { continue };
                for item in group["items"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    components.entry(item.to_owned()).or_default().insert(id, value.clone());
                }
            }
        }
        Defaults { modifiers, components }
    })
}

const WAYPOINT_HIDING: &str = "minecraft:waypoint_transmit_range_hide";

/// The item's own value of a component of [`KINDS`], as [`read`] keeps it.
/// `None` for one it doesn't have, or that isn't known (a mod's item).
pub fn default_json(stack: &Stack, id: &str) -> Option<String> {
    let item = crate::content::advanced_tooltip::java_id(stack);
    match id {
        "attribute_modifiers" => Some(modifiers_json(&default_modifiers(stack)).to_string()),
        "block_state" if stack.item == Item::from_block(Block::LIGHT) => Some(r#"{"level":"15"}"#.to_owned()),
        "debug_stick_state" if stack.item == Item::DEBUG_STICK => Some("{}".into()),
        "max_stack_size" => Some(stack.item.max_stack().to_string()),
        "max_damage" => stack.item.durability().map(|n| n.to_string()),
        "potion_contents" => {
            let holds = matches!(item.as_str(), "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow");
            holds
                .then(|| potion_json(&PotionContents { potion: stack.base_potion(), ..Default::default() }).to_string())
        }
        _ => {
            let own = defaults().components.get(&item).and_then(|c| c.get(id)).cloned();
            own.or_else(|| (id == "rarity").then(|| "\"common\"".to_owned()))
        }
    }
}

/// The modifiers the item gives by default.
pub fn default_modifiers(stack: &Stack) -> Vec<Modifier> {
    // A mod's tool has the two of its file.
    if let Some(tool) = crate::mods::content::item_type(stack.item).and_then(|t| t.def.tool.as_ref()) {
        let base = |attribute, id: &str, amount: f64| Modifier {
            attribute,
            id: id.to_owned(),
            amount,
            operation: Operation::AddValue,
            slot: SlotGroup::Mainhand,
            display: Display::Default,
        };
        return vec![
            base("attack_damage", BASE_ATTACK_DAMAGE, f64::from(tool.damage) - 1.0),
            base("attack_speed", BASE_ATTACK_SPEED, f64::from(tool.attack_speed) - 4.0),
        ];
    }
    defaults().modifiers.get(&crate::content::advanced_tooltip::java_id(stack)).cloned().unwrap_or_default()
}

/// `Item.BASE_ATTACK_DAMAGE_ID` and `BASE_ATTACK_SPEED_ID`: a tooltip adds
/// the player's own to these.
pub const BASE_ATTACK_DAMAGE: &str = "minecraft:base_attack_damage";
pub const BASE_ATTACK_SPEED: &str = "minecraft:base_attack_speed";

// ---------------------------------------------------------------------------
// What a stack has
// ---------------------------------------------------------------------------

impl PotionContents {
    /// `getAllEffects`: the potion's, then its own.
    pub fn effects(&self) -> impl Iterator<Item = Active> {
        let base = self.potion.into_iter().flat_map(crate::potion::Potion::effects);
        base.map(|(e, amplifier, ticks)| Active::new(e, amplifier, ticks)).chain(self.custom_effects.iter().copied())
    }

    pub fn has_effects(&self) -> bool {
        self.effects().next().is_some()
    }

    /// `forEachEffect` with a `potion_duration_scale`
    /// (`MobEffectInstance.withScaledDuration`): at least a tick each.
    pub fn scaled(&self, scale: f32) -> impl Iterator<Item = Active> {
        self.effects().map(move |a| a.scaled(scale))
    }

    /// `getColorOr`: its own colour, or its visible effects' mixed by
    /// level, or `otherwise`.
    pub fn colour_or(&self, otherwise: [u8; 3]) -> [u8; 3] {
        if let Some(c) = self.custom_color {
            let [_, r, g, b] = c.to_be_bytes();
            return [r, g, b];
        }
        let (mut sum, mut weight) = ([0u32; 3], 0);
        for a in self.effects().filter(|a| a.particles) {
            let w = u32::from(a.amplifier) + 1;
            weight += w;
            for (sum, c) in sum.iter_mut().zip(a.effect.colour()) {
                *sum += u32::from(c) * w;
            }
        }
        if weight == 0 { otherwise } else { sum.map(|c| (c / weight) as u8) }
    }

    /// `getColor`: [`Self::colour_or`] the water's blue.
    pub fn colour(&self) -> [u8; 3] {
        self.colour_or(crate::potion::WATER_COLOUR)
    }

    /// Whether it is only a potion, which the game keeps without a component.
    pub fn is_plain(&self) -> bool {
        self.custom_color.is_none() && self.custom_effects.is_empty() && self.custom_name.is_none()
    }
}

/// `ProjectileWeaponItem.draw`: what `crossbow` holds once loaded with
/// `bolt`. Each level of Multishot adds two copies that can't be picked up.
fn drawn(bolt: Stack, crossbow: &Stack) -> Vec<Stack> {
    let level = usize::from(crossbow.enchants.level(crate::enchant::Enchantment::Multishot));
    let mut all = vec![bolt];
    if level > 0 {
        let copy = super::extra::with_extra(bolt, |e| _ = e.own.insert("intangible_projectile", Some("{}".into())));
        all.resize((1 + 2 * level).min(MAX_CHARGED - 1), copy);
    }
    all
}

impl Stack {
    /// `BlockItemStateProperties.apply`: after the ordinary placement
    /// rules, change each property the resulting block accepts.
    pub fn apply_block_state(&self, mut block: Block) -> Block {
        if let Some(props) = self.own().and_then(|o| o.block_state.as_ref()) {
            for (key, value) in props {
                if let Some(changed) = crate::commands::blocks::with_property(block, key, value) {
                    block = changed;
                }
            }
        }
        block
    }

    /// The components it sets itself, if any.
    pub fn own(&self) -> Option<&'static Own> {
        self.extra.and_then(super::extra::StackExtra::own)
    }

    /// Whether it takes `component` (of [`KINDS`]) away from its item.
    pub fn removes(&self, component: &str) -> bool {
        self.own().is_some_and(|o| o.removes(component))
    }

    /// This stack with the component `id` set from its Java JSON, taken
    /// away (`None`), or as its item has it when that is the same
    /// (`PatchedDataComponentMap.set` drops a value that equals the
    /// prototype's).
    pub fn with_own(mut self, id: &'static str, value: Option<&Value>) -> Result<Stack, String> {
        if value.is_some_and(|v| !nests_within(v, MAX_DEPTH)) {
            return Err(format!("the {id} component nests more than {MAX_DEPTH} deep"));
        }
        let (own, json) = value.map(|v| parse(id, v)).transpose()?.unzip();
        let parsed = json.as_ref().and_then(|j| serde_json::from_str::<Value>(j).ok());
        match (id, &parsed) {
            // A potion's own item, and a stew's, tipped arrow's or map's
            // number, already say most of what the game makes.
            ("potion_contents", Some(v)) => {
                let contents = potion_contents(v)?;
                self = self.of_potion(contents.potion);
                if contents.is_plain() && self.base_potion() == contents.potion {
                    return Ok(self.without_own(id));
                }
            }
            ("suspicious_stew_effects", v) => {
                let code = match v.as_ref().and_then(|v| v.as_array()).map(Vec::as_slice) {
                    _ if self.item != Item::SUSPICIOUS_STEW => None,
                    Some([one]) => {
                        let ticks = one.get("duration").and_then(Value::as_u64).unwrap_or(160);
                        one["id"].as_str().and_then(|id| crate::entity::mooshroom::stew_code(id, ticks as u32))
                    }
                    Some([]) | None => Some(0),
                    _ => None,
                };
                if self.item == Item::SUSPICIOUS_STEW {
                    self.entity_data = code.unwrap_or(0);
                }
                if code.is_some() {
                    return Ok(self.without_own(id));
                }
            }
            // Read once: a crossbow may hold crossbows, and reading each
            // twice doubles the work with every one inside another.
            ("charged_projectiles", _) if matches!(self.item, Item::CROSSBOW | Item::CHARGED_CROSSBOW) => {
                return Ok(self.with_charged(&own.and_then(|o| o.charged).unwrap_or_default()));
            }
            ("item_name", v) => {
                let key =
                    v.as_ref().and_then(|v| v.as_object()).filter(|o| o.len() == 1).and_then(|o| o.get("translate"));
                self.item_name = key.and_then(Value::as_str).and_then(super::ItemName::new);
                if self.item_name.is_some() {
                    return Ok(self.without_own(id));
                }
            }
            _ => {}
        }
        let default = default_json(&self, id);
        if json == default {
            return Ok(self.without_own(id));
        }
        Ok(super::extra::with_extra(self, |e| _ = e.own.insert(id, json)))
    }

    /// This stack with the component as its item has it.
    pub(crate) fn without_own(self, id: &str) -> Stack {
        if self.extra.is_none_or(|e| !e.own.contains_key(id)) {
            return self;
        }
        super::extra::with_extra(self, |e| _ = e.own.remove(id))
    }

    /// A potion's, splash potion's, lingering potion's or tipped arrow's
    /// stack holding `potion`; any other stack as it is.
    fn of_potion(mut self, potion: Option<crate::potion::Potion>) -> Stack {
        let water = potion.unwrap_or(crate::potion::Potion::WATER);
        if self.item.as_potion().is_some() {
            self.item = Item::potion(water);
        } else if self.item.as_splash_potion().is_some() {
            self.item = Item::splash_potion(water);
        } else if matches!(self.item, Item::LINGERING_POTION | Item::TIPPED_ARROW) {
            self.entity_data = potion.map_or(0, |p| u32::from(p.0) + 1);
        }
        self
    }

    /// `ImbueRecipe.assemble`: this tipped arrow with the contents of `potion`.
    pub fn imbued_with(self, potion: &Stack) -> Stack {
        let arrow = self.of_potion(potion.potion_contents().and_then(|c| c.potion));
        match potion.extra.and_then(|e| e.own.get("potion_contents").cloned()) {
            Some(contents) => super::extra::with_extra(arrow, |e| _ = e.own.insert("potion_contents", contents)),
            None => arrow,
        }
    }

    /// `ItemStack.validateStrict`: what is wrong with its size.
    pub fn check_size(&self) -> Result<(), String> {
        let own = self.own();
        let most = own.and_then(|o| o.max_stack_size).unwrap_or_else(|| self.item.max_stack());
        if self.max_damage().is_some() && most > 1 {
            return Err("Item cannot be both damageable and stackable".into());
        }
        if let Some(max) = self.durability().filter(|&m| self.damage >= m) {
            return Err(format!("Item stack damage {} was equal to or greater than maximum: {max}", self.damage));
        }
        if self.count > most {
            return Err(format!("Item stack with stack size of {} was larger than maximum: {most}", self.count));
        }
        Ok(())
    }

    /// The `max_damage` component, which an unbreakable stack has too.
    pub fn max_damage(&self) -> Option<u32> {
        let own = self.own().and_then(|o| o.max_damage);
        own.or_else(|| self.item.durability().map(u32::from).filter(|_| !self.removes("max_damage")))
    }

    /// `charged_projectiles`: what a loaded crossbow shoots. The game keeps
    /// the bolt it was loaded with; with Multishot Java holds two more that
    /// can't be picked up (`ProjectileWeaponItem.draw`).
    pub fn charged_projectiles(&self) -> Vec<Stack> {
        if let Some(own) = self.own().and_then(|o| o.charged.as_ref()) {
            return own.clone();
        }
        if self.item != Item::CHARGED_CROSSBOW {
            return Vec::new();
        }
        drawn(self.bolt(), self)
    }

    /// A crossbow loaded with these, or with none (Java's empty list and no
    /// list both mean it isn't loaded).
    pub fn with_charged(self, all: &[Stack]) -> Stack {
        let loaded = self.with_bolt(all.first().copied());
        if loaded.charged_projectiles() == all {
            return loaded;
        }
        let json = all.iter().map(template_json).collect::<Value>().to_string();
        super::extra::with_extra(loaded, |e| _ = e.own.insert("charged_projectiles", Some(json)))
    }

    /// The one projectile a crossbow was loaded with, as its number and its
    /// payload keep it.
    fn bolt(&self) -> Stack {
        use crate::content::fireworks::FIREWORK_ROCKET;
        match self.entity_data {
            crate::session::ranged::FIREWORK_BOLT => Stack { payload: self.payload, ..Stack::new(FIREWORK_ROCKET, 1) },
            crate::entity::SPECTRAL_BOLT => Stack::new(Item::SPECTRAL_ARROW, 1),
            0 => Stack::new(Item::ARROW, 1),
            u32::MAX => Stack::new(Item::TIPPED_ARROW, 1),
            entity_data => Stack { entity_data, ..Stack::new(Item::TIPPED_ARROW, 1) },
        }
    }

    /// A crossbow loaded with one `projectile`, or unloaded: a bow's arrow
    /// of any kind, a rocket, or with anything else that thing as a
    /// component of the crossbow's own (it shoots as an arrow).
    pub fn with_bolt(self, projectile: Option<Stack>) -> Stack {
        use crate::content::fireworks::FIREWORK_ROCKET;
        use crate::inventory::components::Payload;
        let mut out = self.without_own("charged_projectiles");
        (out.payload, out.entity_data) = (None, 0);
        let Some(bolt) = projectile else {
            out.item = Item::CROSSBOW;
            return out;
        };
        let bolt = Stack { count: 1, ..bolt };
        out.item = Item::CHARGED_CROSSBOW;
        out.entity_data = match bolt.item {
            Item::SPECTRAL_ARROW => crate::entity::SPECTRAL_BOLT,
            Item::TIPPED_ARROW if bolt.entity_data == 0 => u32::MAX,
            Item::TIPPED_ARROW => bolt.entity_data,
            FIREWORK_ROCKET if matches!(bolt.payload(), None | Some(Payload::Fireworks(_))) => {
                out.payload = bolt.payload;
                crate::session::ranged::FIREWORK_BOLT
            }
            _ => 0,
        };
        if out.bolt() == bolt {
            return out;
        }
        let json = drawn(bolt, &self).iter().map(template_json).collect::<Value>().to_string();
        super::extra::with_extra(out, |e| _ = e.own.insert("charged_projectiles", Some(json)))
    }

    /// What eating it as a stew gives (`SuspiciousStewEffects`).
    pub fn stew_effects(&self) -> Vec<(Effect, u32)> {
        if let Some(own) = self.own().and_then(|o| o.stew.as_ref()) {
            return own.clone();
        }
        let code = (self.item == Item::SUSPICIOUS_STEW).then_some(self.entity_data);
        code.and_then(crate::entity::mooshroom::effect).into_iter().collect()
    }

    /// `ItemStack.isDamageableItem` and `getMaxDamage`: the uses it lasts,
    /// `None` for what doesn't wear.
    pub fn durability(&self) -> Option<u16> {
        let Some(own) = self.own() else { return self.item.durability() };
        if own.unbreakable || own.removes("max_damage") {
            return None;
        }
        // The game counts wear to 65535, Java to 2147483647.
        own.max_damage.map(|n| n.min(u32::from(u16::MAX)) as u16).or_else(|| self.item.durability())
    }

    /// `getRarity`: enchanting (not what a book stores) raises it.
    pub fn rarity(&self) -> Rarity {
        let own = self.own();
        let base = own.and_then(|o| o.rarity).unwrap_or_else(|| match self.item {
            _ if own.is_some_and(|o| o.removes("rarity")) => Rarity::Common,
            i if i.is_epic() => Rarity::Epic,
            i if i.is_rare() => Rarity::Rare,
            i if i.is_uncommon() => Rarity::Uncommon,
            _ if crate::content::banner_patterns::is_ominous(self) => Rarity::Uncommon,
            i => Rarity::of_item(i),
        });
        if self.active_enchants().is_empty() {
            return base;
        }
        match base {
            Rarity::Common | Rarity::Uncommon => Rarity::Rare,
            Rarity::Rare | Rarity::Epic => Rarity::Epic,
        }
    }

    /// `attribute_modifiers`: its own, or its item's.
    pub fn modifiers(&self) -> Vec<Modifier> {
        match self.own() {
            Some(o) if o.removes("attribute_modifiers") => Vec::new(),
            Some(Own { attribute_modifiers: Some(own), .. }) => own.clone(),
            _ => default_modifiers(self),
        }
    }

    /// Whether the game's own numbers for the item (its armor points, its
    /// attack damage) don't count, because the stack has modifiers of its
    /// own in their place.
    pub fn own_modifiers(&self) -> Option<&'static [Modifier]> {
        let own = self.own()?;
        if own.removes("attribute_modifiers") {
            return Some(&[]);
        }
        own.attribute_modifiers.as_deref()
    }

    /// The armor it counts as, unless its own modifiers replace the item's.
    pub fn as_armor(&self) -> Option<(ArmorPiece, ArmorMaterial)> {
        self.item.as_armor().filter(|_| self.own_modifiers().is_none())
    }

    /// The item, where its numbers (attack damage and speed, an animal's
    /// armor) count: none when the stack's own modifiers replace them.
    pub fn stat_item(&self) -> Option<Item> {
        self.own_modifiers().is_none().then_some(self.item)
    }

    /// `equippable` of its own.
    pub fn equippable(&self) -> Option<&'static Equippable> {
        self.own()?.equippable.as_ref()
    }

    /// The armor slot it goes in when used (`Item.use`: equippable and
    /// swappable), on a player.
    pub fn equip_piece(&self) -> Option<ArmorPiece> {
        match self.equippable() {
            Some(e) => e.slot.piece().filter(|_| e.swappable && e.worn_by("player")),
            None if self.removes("equippable") => None,
            None => self.item.equip_piece(),
        }
    }

    /// The armor slot it may be put in (`LivingEntity.isEquippableInSlot`),
    /// on a player.
    pub fn wear_slot(&self) -> Option<ArmorPiece> {
        self.wear_slot_of("player")
    }

    /// [`Self::wear_slot`] on an entity of a Java type.
    pub fn wear_slot_of(&self, entity: &str) -> Option<ArmorPiece> {
        match self.equippable() {
            Some(e) => e.slot.piece().filter(|_| e.worn_by(entity)),
            None if self.removes("equippable") => None,
            None => self.item.wear_slot(),
        }
    }

    /// Whether a dispenser puts it on (`Equippable.dispensable`).
    pub fn dispensable(&self) -> bool {
        self.equippable().is_none_or(|e| e.dispensable) && !self.removes("equippable")
    }

    /// Whether a hit on its wearer wears it (`Equippable.damageOnHurt`).
    pub fn damaged_on_hurt(&self) -> bool {
        match self.equippable() {
            Some(e) => e.damage_on_hurt,
            None => !self.removes("equippable") && self.item != crate::content::elytra::ELYTRA,
        }
    }

    /// `ItemStack.canBeHurtBy`: whether damage of this type gets at it
    /// (`damage_resistant`).
    pub fn hurt_by(&self, kind: DamageType) -> bool {
        match self.own() {
            Some(o) if o.removes("damage_resistant") => true,
            Some(Own { damage_resistant: Some(types), .. }) => !types.holds_damage(kind),
            _ => {
                !(kind.is(DamageTag::IsFire) && self.item.fire_resistant()
                    || kind.is(DamageTag::IsExplosion) && self.item.explosion_proof())
            }
        }
    }

    /// Whether it glides (`glider`) when worn.
    pub fn glides(&self) -> bool {
        match self.own() {
            Some(o) if o.glider => true,
            Some(o) if o.removes("glider") => false,
            _ => self.item == crate::content::elytra::ELYTRA,
        }
    }

    /// What it does when it saves its holder (`death_protection`): `None`
    /// when it can't, an empty list of its own when it only saves. The
    /// totem's own effects are [`Protection::Totem`].
    pub fn death_protection(&self) -> Option<Protection> {
        match self.own() {
            Some(o) if o.removes("death_protection") => None,
            Some(Own { death_protection: Some(effects), .. }) => Some(Protection::Own(effects)),
            _ => (self.item == Item::TOTEM_OF_UNDYING).then_some(Protection::Totem),
        }
    }

    /// `ItemStack.isValidRepairItem` of a stack with its own `repairable`:
    /// whether `with` repairs it at an anvil. `None` leaves it to the item.
    pub fn own_repair(&self, with: &Stack) -> Option<bool> {
        let own = self.own()?;
        if own.removes("repairable") {
            return Some(false);
        }
        own.repairable.as_ref().map(|s| s.holds_item(&crate::content::advanced_tooltip::java_id(with)))
    }

    /// `enchantable`: how readily an enchanting table takes it, 0 for not
    /// at all.
    pub fn enchantability(&self) -> u32 {
        match self.own() {
            Some(o) if o.removes("enchantable") => 0,
            Some(Own { enchantable: Some(value), .. }) => *value,
            _ => crate::enchant::enchantability(self.item),
        }
    }

    /// `weapon`: its own, `Some(None)` where it takes the item's away.
    pub fn own_weapon(&self) -> Option<Option<Weapon>> {
        let own = self.own()?;
        if own.removes("weapon") {
            return Some(None);
        }
        own.weapon.map(Some)
    }

    /// Whether it has a `weapon` component, so that a hit uses it.
    pub fn is_weapon(&self) -> bool {
        self.own_weapon().map_or_else(|| crate::mining::wear(self.item, true) > 0, |own| own.is_some())
    }

    /// `Weapon.itemDamagePerAttack` for a hit on a mob or player with it.
    pub fn attack_wear(&self) -> u16 {
        match self.own_weapon() {
            Some(own) => own.map_or(0, |w| w.item_damage_per_attack.min(u32::from(u16::MAX)) as u16),
            None => crate::mining::wear(self.item, true),
        }
    }

    /// Its own `use_cooldown`; `Some(None)` where it takes the item's away.
    pub fn own_cooldown(&self) -> Option<Option<&'static UseCooldown>> {
        let own = self.own()?;
        if own.removes("use_cooldown") {
            return Some(None);
        }
        own.use_cooldown.as_ref().map(Some)
    }

    /// `LivingEntity.getSecondsToDisableBlocking` with it in hand: how long
    /// its hit keeps a shield down. An axe's is five seconds.
    pub fn disables_blocking_for(&self) -> f32 {
        match self.own_weapon() {
            Some(own) => own.map_or(0.0, |w| w.disable_blocking_for_seconds),
            None => {
                let axe = self.item.as_tool().is_some_and(|(kind, _)| kind == crate::item::ToolKind::Axe);
                if axe { 5.0 } else { 0.0 }
            }
        }
    }

    /// What holding use with it blocks, if anything (`blocks_attacks`).
    pub fn blocks_attacks(&self) -> Option<Blocks> {
        match self.own() {
            Some(o) if o.removes("blocks_attacks") => None,
            Some(Own { blocks_attacks: Some(own), .. }) => Some(Blocks::Own(own)),
            _ => (self.item == Item::SHIELD).then_some(Blocks::Shield),
        }
    }

    /// `use_remainder`: what is left of one that was used up.
    pub fn remainder(&self) -> Option<Stack> {
        match self.own() {
            Some(o) if o.removes("use_remainder") => None,
            Some(Own { use_remainder: Some(left), .. }) => Some(*left),
            _ if self.item.as_potion().is_some() => Some(Stack::new(Item::GLASS_BOTTLE, 1)),
            _ => self.item.remainder().map(|i| Stack::new(i, 1)),
        }
    }

    /// The potion its item or its number tells: a potion's, a splash
    /// potion's, a lingering potion's or a tipped arrow's.
    pub fn base_potion(&self) -> Option<crate::potion::Potion> {
        self.item
            .as_potion()
            .or_else(|| self.item.as_splash_potion())
            .or_else(|| self.lingering_contents())
            .or_else(|| self.arrow_potion().filter(|_| self.item == Item::TIPPED_ARROW))
    }

    /// `potion_contents`: its own, or its item's; `None` for what holds no
    /// potion.
    pub fn potion_contents(&self) -> Option<std::borrow::Cow<'static, PotionContents>> {
        use std::borrow::Cow;
        if let Some(own) = self.own() {
            if own.removes("potion_contents") {
                return None;
            }
            if let Some(p) = &own.potion {
                return Some(Cow::Borrowed(p));
            }
        }
        let holds = self.item == Item::TIPPED_ARROW || self.item == Item::LINGERING_POTION;
        let potion = self.base_potion();
        (holds || potion.is_some()).then(|| Cow::Owned(PotionContents { potion, ..Default::default() }))
    }

    /// The name its own `potion_contents` give it (`PotionContents
    /// .getName`): the potion's, or its `custom_name`.
    pub(super) fn own_potion_name(&self) -> Option<&'static str> {
        let contents = self.own()?.potion.as_ref()?;
        let named = |p: crate::potion::Potion| -> Option<&'static str> {
            if self.item.as_potion().is_some() {
                Some(Item::potion(p).name())
            } else if self.item.as_splash_potion().is_some() {
                Some(Item::splash_potion(p).name())
            } else if self.item == Item::LINGERING_POTION {
                Some(crate::item::lingering_name(p))
            } else {
                (self.item == Item::TIPPED_ARROW).then(|| crate::item::tipped_arrow_name(p))
            }
        };
        let custom = contents.custom_name.as_deref()?;
        named(crate::potion::Potion::WATER)?;
        // The names are the potions' without their length and strength.
        Some(crate::potion::Potion::from_id(custom).and_then(named).unwrap_or(custom))
    }

    /// `potion_duration_scale`: how much of its effects' time it gives.
    pub fn potion_duration_scale(&self) -> f32 {
        match self.own() {
            Some(Own { potion_duration_scale: Some(scale), .. }) => *scale,
            Some(o) if o.removes("potion_duration_scale") => 1.0,
            _ if self.item == Item::TIPPED_ARROW => 0.125,
            _ if self.item == Item::LINGERING_POTION => 0.25,
            _ => 1.0,
        }
    }

    /// Its own `consumable`; `Some(None)` where it takes the item's away.
    pub fn own_consumable(&self) -> Option<Option<&'static Consumable>> {
        let own = self.own()?;
        if own.removes("consumable") {
            return Some(None);
        }
        own.consumable.as_ref().map(Some)
    }

    /// `food`: what eating it gives, its own or its item's.
    pub fn food(&self) -> Option<Food> {
        match self.own() {
            Some(o) if o.removes("food") => None,
            Some(Own { food: Some(food), .. }) => Some(*food),
            _ => self.item.food().map(|(nutrition, saturation)| Food {
                nutrition: u32::from(nutrition),
                saturation,
                can_always_eat: self.item.always_edible(),
            }),
        }
    }
}

/// What [`Stack::blocks_attacks`] says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blocks {
    /// The shield's (`Items.SHIELD`), whose numbers the session has.
    Shield,
    Own(&'static BlocksAttacks),
}

/// What [`Stack::death_protection`] does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Protection {
    /// The totem of undying's (`DeathProtection.TOTEM_OF_UNDYING`).
    Totem,
    Own(&'static [ConsumeEffect]),
}

impl ConsumeEffect {
    /// Whether a `remove_effects` takes this effect away.
    pub fn removes(&self, effect: Effect) -> bool {
        match self {
            ConsumeEffect::Remove(set) => set.holds_effect(effect),
            ConsumeEffect::Clear => true,
            _ => false,
        }
    }
}

/// The colour a tooltip writes an effect in (`MobEffectCategory`).
pub fn effect_colour(effect: Effect) -> u32 {
    if effect.category() == Category::Harmful { crate::text::RED } else { crate::text::BLUE }
}
