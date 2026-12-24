//! v1.7 Track 6: Java 26.3's attributes (`Attributes`, `RangedAttribute`,
//! `AttributeInstance`, `AttributeMap`) as far as `/attribute` changes
//! them: each entity's base values that differ from its default, and the
//! permanent modifiers commands added, saved with the entity.
//!
//! The game computes most of what Java keeps as attributes in its own
//! code (health boost, sprinting, armour from equipment). [`Attributes::value`]
//! takes those as the game's own modifiers and adds the command's, in
//! `AttributeInstance.calculateValue`'s order, so the value is Java's.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::equipment::Slot;
use crate::inventory::Stack;
pub use crate::simulation::effects::Operation;

/// `RangedAttribute`: the registry id, its en_us name, default and range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Def {
    pub id: &'static str,
    pub name: &'static str,
    pub default: f64,
    pub min: f64,
    pub max: f64,
}

const fn def(id: &'static str, name: &'static str, default: f64, min: f64, max: f64) -> Def {
    Def { id, name, default, min, max }
}

/// `Attributes`, in registry order (26.3 client jar).
pub const ALL: [Def; 38] = [
    def("air_drag_modifier", "Air Drag Modifier", 1.0, 0.0, 2048.0),
    def("armor", "Armor", 0.0, 0.0, 30.0),
    def("armor_toughness", "Armor Toughness", 0.0, 0.0, 20.0),
    def("attack_damage", "Attack Damage", 2.0, 0.0, 2048.0),
    def("attack_knockback", "Attack Knockback", 0.0, 0.0, 5.0),
    def("attack_speed", "Attack Speed", 4.0, 0.0, 1024.0),
    def("below_name_distance", "Name Tag Score Distance", 10.0, 0.0, 512.0),
    def("block_break_speed", "Block Break Speed", 1.0, 0.0, 1024.0),
    def("block_interaction_range", "Block Interaction Range", 4.5, 0.0, 64.0),
    def("bounciness", "Bounciness", 0.0, 0.0, 1.0),
    def("burning_time", "Burning Time", 1.0, 0.0, 1024.0),
    def("camera_distance", "Camera Distance", 4.0, 0.0, 32.0),
    def("explosion_knockback_resistance", "Explosion Knockback Resistance", 0.0, 0.0, 1.0),
    def("entity_interaction_range", "Entity Interaction Range", 3.0, 0.0, 64.0),
    def("fall_damage_multiplier", "Fall Damage Multiplier", 1.0, 0.0, 100.0),
    def("flying_speed", "Flying Speed", 0.4, 0.0, 1024.0),
    def("follow_range", "Mob Follow Range", 32.0, 0.0, 2048.0),
    def("friction_modifier", "Friction Modifier", 1.0, 0.0, 2048.0),
    def("gravity", "Gravity", 0.08, -1.0, 1.0),
    def("jump_strength", "Jump Strength", 0.42_f32 as f64, 0.0, 32.0),
    def("knockback_resistance", "Knockback Resistance", 0.0, -2.0, 1.0),
    def("luck", "Luck", 0.0, -1024.0, 1024.0),
    def("max_absorption", "Max Absorption", 0.0, 0.0, 2048.0),
    def("max_health", "Max Health", 20.0, 1.0, 1024.0),
    def("mining_efficiency", "Mining Efficiency", 0.0, 0.0, 1024.0),
    def("movement_efficiency", "Movement Efficiency", 0.0, 0.0, 1.0),
    def("movement_speed", "Speed", 0.7, 0.0, 1024.0),
    def("name_tag_distance", "Name Tag Distance", 64.0, 0.0, 512.0),
    def("oxygen_bonus", "Oxygen Bonus", 0.0, 0.0, 1024.0),
    def("safe_fall_distance", "Safe Fall Distance", 3.0, -1024.0, 1024.0),
    def("scale", "Scale", 1.0, 0.0625, 16.0),
    def("sneaking_speed", "Sneaking Speed", 0.3, 0.0, 1.0),
    def("spawn_reinforcements", "Zombie Reinforcements", 0.0, 0.0, 1.0),
    def("step_height", "Step Height", 0.6, 0.0, 10.0),
    def("submerged_mining_speed", "Submerged Mining Speed", 0.2, 0.0, 20.0),
    def("sweeping_damage_ratio", "Sweeping Damage Ratio", 0.0, 0.0, 1.0),
    def("tempt_range", "Mob Tempt Range", 10.0, 0.0, 2048.0),
    def("water_movement_efficiency", "Water Movement Efficiency", 0.0, 0.0, 1.0),
];

/// The two registered after `water_movement_efficiency` (kept apart so
/// [`ALL`]'s indices stay those of the first 38).
pub const WAYPOINTS: [Def; 2] = [
    def("waypoint_transmit_range", "Waypoint Transmit Range", 0.0, 0.0, 6.0e7),
    def("waypoint_receive_range", "Waypoint Receive Range", 0.0, 0.0, 6.0e7),
];

pub fn every() -> impl Iterator<Item = &'static Def> {
    ALL.iter().chain(WAYPOINTS.iter())
}

/// An attribute by id, with or without `minecraft:`.
pub fn by_id(id: &str) -> Option<&'static Def> {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    every().find(|d| d.id == id)
}

/// The defaults of `name_tag_distance` and `below_name_distance`.
pub const NAME_DISTANCES: [f64; 2] = [64.0, 10.0];

/// `LivingEntity.createLivingAttributes`: every living entity has these.
const LIVING: [&str; 26] = [
    "max_health",
    "knockback_resistance",
    "movement_speed",
    "armor",
    "armor_toughness",
    "max_absorption",
    "step_height",
    "scale",
    "gravity",
    "safe_fall_distance",
    "fall_damage_multiplier",
    "jump_strength",
    "entity_interaction_range",
    "oxygen_bonus",
    "burning_time",
    "explosion_knockback_resistance",
    "water_movement_efficiency",
    "movement_efficiency",
    "attack_knockback",
    "camera_distance",
    "waypoint_transmit_range",
    "bounciness",
    "air_drag_modifier",
    "friction_modifier",
    "name_tag_distance",
    "below_name_distance",
];

/// `Player.createAttributes`'s additions, with its own defaults.
const PLAYER: [(&str, Option<f64>); 12] = [
    ("attack_damage", Some(1.0)),
    ("movement_speed", Some(0.1_f32 as f64)),
    ("attack_speed", None),
    ("luck", None),
    ("block_interaction_range", None),
    ("block_break_speed", None),
    ("submerged_mining_speed", None),
    ("sneaking_speed", None),
    ("mining_efficiency", None),
    ("sweeping_damage_ratio", None),
    ("waypoint_transmit_range", Some(6.0e7)),
    ("waypoint_receive_range", Some(6.0e7)),
];

/// v1.8 Track 6: Java's `DefaultAttributes` for every living entity type,
/// extracted from the jar by `tools/JavaDefaultAttributes.java` (26.4's
/// since v1.9 Track 4, which adds the frostbite's).
const KIND_DEFAULTS: &str = include_str!("../../tests/fixtures/java/26.4/default_attributes.json");

fn kind_defaults() -> &'static Value {
    static PARSED: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    PARSED.get_or_init(|| serde_json::from_str(KIND_DEFAULTS).expect("the default attributes fixture"))
}

/// v1.14 Track 6: whether `kind` (without `minecraft:`) is a living entity
/// type of Java's.
pub fn is_living(kind: &str) -> bool {
    kind_defaults()["entities"].get(kind).is_some()
}

/// v1.8 Track 6: the base an entity type's attribute supplier gives `d`,
/// `None` when the type lacks the attribute, or when `kind` (a Java entity
/// id without `minecraft:`, or a [`crate::entity::MobKind::name`]) has no
/// supplier.
pub fn kind_base(kind: &str, d: &Def) -> Option<f64> {
    let all = kind_defaults();
    let entity = all["entities"].get(kind.replace(' ', "_").as_str())?;
    let held = |list: &Value| list.as_array().is_some_and(|l| l.iter().any(|a| a.as_str() == Some(d.id)));
    if !held(&all["living"]) && !held(&entity["also"]) {
        return None;
    }
    Some(entity["base"][d.id].as_f64().unwrap_or(d.default))
}

/// Who has an attribute and its default base: a player, or a mob with its
/// type's Java defaults ([`kind_base`]) where the game doesn't roll its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Holder {
    Player,
    /// A mob of Java entity type `kind`, with the max health and movement
    /// speed the game gave it (a horse's are rolled), and a mount's rolled
    /// jump strength.
    Mob {
        kind: &'static str,
        max_health: f64,
        movement_speed: Option<f64>,
        jump_strength: Option<f64>,
        /// v1.13 Track 3: the custom mob it is, whose file sets some bases.
        custom: Option<&'static crate::mods::mobs::Definition>,
    },
}

impl Holder {
    /// The default base value, or `None` when the holder lacks it
    /// (`AttributeMap.hasAttribute`).
    pub fn default_base(&self, d: &Def) -> Option<f64> {
        let living = LIVING.contains(&d.id);
        match self {
            Holder::Player => {
                if let Some((_, own)) = PLAYER.iter().find(|(id, _)| *id == d.id) {
                    return Some(own.unwrap_or(d.default));
                }
                living.then_some(d.default)
            }
            Holder::Mob { kind, max_health, movement_speed, jump_strength, custom } => {
                let own = custom.and_then(|c| match d.id {
                    "attack_damage" => c.attack,
                    "follow_range" => c.follow_range,
                    _ => None,
                });
                let base = own.or_else(|| kind_base(kind, d));
                match d.id {
                    "max_health" => Some(*max_health),
                    "movement_speed" => movement_speed.or(base).or(Some(d.default)),
                    "jump_strength" => jump_strength.or(base).or(Some(d.default)),
                    // A kind the fixture lacks: `Mob.createMobAttributes`.
                    "follow_range" => base.or(Some(16.0)),
                    _ => base.or(living.then_some(d.default)),
                }
            }
        }
    }
}

/// `AttributeModifier`.
#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    pub id: String,
    pub amount: f64,
    pub operation: Operation,
}

pub fn operation_name(op: Operation) -> &'static str {
    match op {
        Operation::AddValue => "add_value",
        Operation::AddMultipliedBase => "add_multiplied_base",
        Operation::AddMultipliedTotal => "add_multiplied_total",
    }
}

pub fn operation_from(name: &str) -> Option<Operation> {
    Some(match name {
        "add_value" => Operation::AddValue,
        "add_multiplied_base" => Operation::AddMultipliedBase,
        "add_multiplied_total" => Operation::AddMultipliedTotal,
        _ => return None,
    })
}

/// One attribute's changes: a base that isn't the default, and the
/// permanent modifiers in the order they were added.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Instance {
    pub base: Option<f64>,
    pub modifiers: Vec<Modifier>,
}

/// An entity's attribute changes, by attribute id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attributes {
    map: BTreeMap<&'static str, Instance>,
    /// v1.14 Track 6: the transient modifiers of worn and held stacks that
    /// carry their own `attribute_modifiers`
    /// (`ItemStack.forEachModifier`, `addTransientModifier`). What the game
    /// computes itself for an ordinary sword or helmet isn't here, and none
    /// of it is saved: the stacks are.
    gear: Vec<(&'static str, Modifier)>,
    /// What `gear` was worked out from: the own components in each
    /// equipment slot, by address (they are interned), 0 for none.
    gear_of: [usize; 8],
}

/// `AttributeInstance.calculateValue`: add the `add_value`s to the base,
/// add the base times each `add_multiplied_base`, multiply by one plus each
/// `add_multiplied_total`, then `sanitizeValue`.
pub fn calculate<'a>(d: &Def, base: f64, modifiers: impl Iterator<Item = (f64, Operation)> + Clone + 'a) -> f64 {
    let mut base = base;
    for (amount, op) in modifiers.clone() {
        if op == Operation::AddValue {
            base += amount;
        }
    }
    let mut result = base;
    for (amount, op) in modifiers.clone() {
        if op == Operation::AddMultipliedBase {
            result += base * amount;
        }
    }
    for (amount, op) in modifiers {
        if op == Operation::AddMultipliedTotal {
            result *= 1.0 + amount;
        }
    }
    if result.is_nan() { d.min } else { result.clamp(d.min, d.max) }
}

impl Attributes {
    /// Whether every attribute has the value the game gives it.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty() && self.gear.is_empty()
    }

    /// Take on a saved or received copy, which has no equipment's modifiers
    /// in it, and keep the ones here.
    pub fn load(&mut self, saved: Self) {
        self.map = saved.map;
    }

    /// Whether there is nothing to save with the entity.
    pub fn unsaved(&self) -> bool {
        self.map.is_empty()
    }

    /// Whether a command or a worn or held stack changes `id`.
    pub fn touches(&self, id: &str) -> bool {
        self.map.contains_key(id) || self.gear.iter().any(|(of, _)| *of == id)
    }

    /// The equipment's own modifiers of `id`.
    pub fn gear(&self, id: &str) -> impl Iterator<Item = &Modifier> + Clone {
        self.gear.iter().filter(move |(of, _)| *of == id).map(|(_, m)| m)
    }

    /// `LivingEntity.collectEquipmentChanges`: take on the modifiers of what
    /// is worn and held now, in `EquipmentSlot` order. Only a stack that
    /// carries its own is looked into, and only when a slot changed. True
    /// when one did.
    pub fn wear(&mut self, worn: [Option<&Stack>; 8]) -> bool {
        let own = worn.map(|s| s.filter(|s| s.own_modifiers().is_some()).and_then(Stack::own));
        let of = own.map(|o| o.map_or(0, |o| std::ptr::from_ref(o) as usize));
        if of == self.gear_of {
            return false;
        }
        self.gear_of = of;
        self.gear.clear();
        for (slot, stack) in Slot::ALL.into_iter().zip(worn) {
            for m in stack.and_then(Stack::own_modifiers).unwrap_or_default() {
                if !m.slot.holds(slot) {
                    continue;
                }
                // `addTransientModifier` comes after `removeModifier`, so an
                // attribute has one of each id.
                self.gear.retain(|(of, had)| *of != m.attribute || had.id != m.id);
                self.gear.push((m.attribute, Modifier { id: m.id.clone(), amount: m.amount, operation: m.operation }));
            }
        }
        true
    }

    pub fn instance(&self, id: &str) -> Option<&Instance> {
        self.map.get(id)
    }

    /// `getBaseValue`, given the holder's default.
    pub fn base(&self, d: &Def, default: f64) -> f64 {
        self.map.get(d.id).and_then(|i| i.base).unwrap_or(default)
    }

    /// `setBaseValue`.
    pub fn set_base(&mut self, d: &'static Def, value: f64) {
        self.map.entry(d.id).or_default().base = Some(value);
    }

    /// `AttributeMap.resetBaseValue`.
    pub fn reset_base(&mut self, d: &Def) {
        if let Some(i) = self.map.get_mut(d.id) {
            i.base = None;
        }
        self.prune(d.id);
    }

    /// `ServerPlayer.restoreFrom` after a death: `assignBaseValues` keeps
    /// the bases; the permanent modifiers stay with the old body.
    pub fn bases_only(&self) -> Self {
        let mut out = self.clone();
        for i in out.map.values_mut() {
            i.modifiers.clear();
        }
        out.map.retain(|_, i| i.base.is_some());
        out.gear.clear();
        out.gear_of = Default::default();
        out
    }

    pub fn modifiers(&self, id: &str) -> &[Modifier] {
        self.map.get(id).map_or(&[], |i| &i.modifiers)
    }

    pub fn modifier(&self, id: &str, modifier: &str) -> Option<&Modifier> {
        self.modifiers(id).iter().chain(self.gear(id)).find(|m| m.id == modifier)
    }

    /// `addPermanentModifier`: false when one with that id is there.
    pub fn add_modifier(&mut self, d: &'static Def, m: Modifier) -> bool {
        if self.modifier(d.id, &m.id).is_some() {
            return false;
        }
        self.map.entry(d.id).or_default().modifiers.push(m);
        true
    }

    /// `removeModifier`.
    pub fn remove_modifier(&mut self, d: &Def, id: &str) -> bool {
        let Some(i) = self.map.get_mut(d.id) else { return false };
        let before = i.modifiers.len();
        i.modifiers.retain(|m| m.id != id);
        let removed = i.modifiers.len() != before;
        self.prune(d.id);
        removed
    }

    fn prune(&mut self, id: &str) {
        if self.map.get(id).is_some_and(|i| i.base.is_none() && i.modifiers.is_empty()) {
            self.map.remove(id);
        }
    }

    /// `getValue`: the base (or `default`) with the game's own modifiers
    /// (`own`) and the command's.
    pub fn value(&self, d: &Def, default: f64, own: &[(f64, Operation)]) -> f64 {
        let base = self.base(d, default);
        let added = self.modifiers(d.id).iter().chain(self.gear(d.id)).map(|m| (m.amount, m.operation));
        calculate(d, base, own.iter().copied().chain(added))
    }

    /// v1.8 Track 6: the base (or `default`) and the command's modifiers
    /// summed by operation, `[base, add_value, add_multiplied_base,
    /// product of (1 + add_multiplied_total)]`, for a value the game adds
    /// its own modifiers to later; `None` when nothing changed it.
    pub fn parts(&self, id: &str, default: f64) -> Option<[f64; 4]> {
        if !self.touches(id) {
            return None;
        }
        let all = self.modifiers(id).iter().chain(self.gear(id));
        let sum = |op: Operation| all.clone().filter(|m| m.operation == op).map(|m| m.amount).sum::<f64>();
        let product =
            all.clone().filter(|m| m.operation == Operation::AddMultipliedTotal).fold(1.0, |p, m| p * (1.0 + m.amount));
        let base = self.instance(id).and_then(|i| i.base).unwrap_or(default);
        Some([base, sum(Operation::AddValue), sum(Operation::AddMultipliedBase), product])
    }

    /// v1.8 Track 6: [`Attributes::value`] when the command changed the
    /// attribute, else `None` (the game's own code path, which is Java's
    /// value without a change).
    pub fn changed(&self, d: &Def, default: f64, own: &[(f64, Operation)]) -> Option<f64> {
        self.touches(d.id).then(|| self.value(d, default, own))
    }

    /// `LivingEntityRenderer.extractNameTags`: how near another must be to
    /// read its name, or the line under it. `None` where nothing changed it
    /// ([`NAME_DISTANCES`]).
    pub fn name_distances(&self) -> [Option<f64>; 2] {
        ["name_tag_distance", "below_name_distance"].map(|id| self.changed(by_id(id)?, by_id(id)?.default, &[]))
    }

    /// Those two as [`Attributes::to_json`] has them, for the copies other
    /// computers draw, which are told nothing else of an entity's own.
    pub fn name_distances_json(&self) -> Option<Value> {
        let changed = self.name_distances();
        let ids = ["name_tag_distance", "below_name_distance"];
        let told = ids.into_iter().zip(changed).filter_map(|(id, at)| Some((id.to_string(), json!({"base": at?}))));
        let told: serde_json::Map<String, Value> = told.collect();
        (!told.is_empty()).then_some(Value::Object(told))
    }

    /// The command's changes as JSON (`{"max_health":{"base":30.0,
    /// "modifiers":[{"id":…,"amount":…,"operation":…}]}}`).
    pub fn to_json(&self) -> Value {
        let all: serde_json::Map<String, Value> = self
            .map
            .iter()
            .map(|(id, i)| {
                let mut v = json!({});
                if let Some(b) = i.base {
                    v["base"] = json!(b);
                }
                if !i.modifiers.is_empty() {
                    let list: Vec<Value> = i
                        .modifiers
                        .iter()
                        .map(|m| json!({"id": m.id, "amount": m.amount, "operation": operation_name(m.operation)}))
                        .collect();
                    v["modifiers"] = Value::Array(list);
                }
                (id.to_string(), v)
            })
            .collect();
        Value::Object(all)
    }

    /// [`Attributes::to_json`] back; unknown attributes and malformed
    /// entries are dropped.
    pub fn from_json(v: &Value) -> Self {
        let mut out = Self::default();
        let Some(all) = v.as_object() else { return out };
        for (id, i) in all {
            let Some(d) = by_id(id) else { continue };
            if let Some(b) = i["base"].as_f64() {
                out.set_base(d, b);
            }
            for m in i["modifiers"].as_array().into_iter().flatten() {
                let (Some(mid), Some(amount), Some(op)) =
                    (m["id"].as_str(), m["amount"].as_f64(), m["operation"].as_str().and_then(operation_from))
                else {
                    continue;
                };
                out.add_modifier(d, Modifier { id: mid.to_string(), amount, operation: op });
            }
        }
        out
    }

    pub fn serialize(&self) -> String {
        self.to_json().to_string()
    }

    pub fn deserialize(text: &str) -> Self {
        serde_json::from_str(text).map(|v| Self::from_json(&v)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_follow_javas_order_and_range() {
        let d = by_id("minecraft:max_health").unwrap();
        let mut a = Attributes::default();
        assert_eq!(a.value(d, 20.0, &[]), 20.0);
        a.set_base(d, 10.0);
        let m = |id: &str, amount, operation| Modifier { id: id.into(), amount, operation };
        assert!(a.add_modifier(d, m("minecraft:a", 2.0, Operation::AddValue)));
        assert!(a.add_modifier(d, m("minecraft:b", 0.5, Operation::AddMultipliedBase)));
        assert!(a.add_modifier(d, m("minecraft:c", 1.0, Operation::AddMultipliedTotal)));
        assert!(!a.add_modifier(d, m("minecraft:a", 9.0, Operation::AddValue)), "ids are unique");
        // (10 + 2) = 12, + 12 × 0.5 = 18, × 2 = 36; Health Boost's +4 is an
        // `add_value` too: (10 + 2 + 4) × 1.5 × 2 = 48.
        assert_eq!(a.value(d, 20.0, &[]), 36.0);
        assert_eq!(a.value(d, 20.0, &[(4.0, Operation::AddValue)]), 48.0);
        let back = Attributes::deserialize(&a.serialize());
        assert_eq!(back.modifiers("max_health"), a.modifiers("max_health"));
        assert_eq!(back.base(d, 20.0), 10.0);
        a.set_base(d, 5000.0);
        assert_eq!(a.value(d, 20.0, &[]), 1024.0, "clamped to the range");
        // A command can't type NaN, but a calculation can reach it.
        assert_eq!(calculate(d, f64::NAN, std::iter::empty()), 1.0, "NaN is the minimum");
        a.reset_base(d);
        assert!(a.remove_modifier(d, "minecraft:a") && a.remove_modifier(d, "minecraft:b"));
        assert!(a.remove_modifier(d, "minecraft:c") && !a.remove_modifier(d, "minecraft:c"));
        assert!(a.is_empty());
    }

    #[test]
    fn holders_have_javas_attributes() {
        let get = |h: Holder, id: &str| h.default_base(by_id(id).unwrap());
        assert_eq!(get(Holder::Player, "attack_damage"), Some(1.0));
        assert_eq!(get(Holder::Player, "movement_speed"), Some(0.1_f32 as f64));
        assert_eq!(get(Holder::Player, "block_interaction_range"), Some(4.5));
        assert_eq!(get(Holder::Player, "waypoint_receive_range"), Some(6.0e7));
        assert_eq!(get(Holder::Player, "follow_range"), None);
        let zombie = Holder::Mob {
            kind: "zombie",
            max_health: 20.0,
            movement_speed: Some(0.23),
            jump_strength: None,
            custom: None,
        };
        assert_eq!(get(zombie, "follow_range"), Some(35.0));
        assert_eq!(get(zombie, "attack_damage"), Some(3.0));
        assert_eq!(get(zombie, "armor"), Some(2.0));
        assert_eq!(get(zombie, "spawn_reinforcements"), Some(0.0));
        assert_eq!(get(zombie, "luck"), None);
        let pig =
            Holder::Mob { kind: "pig", max_health: 10.0, movement_speed: None, jump_strength: None, custom: None };
        assert_eq!(get(pig, "attack_damage"), None, "Java's pig has no attack damage");
        assert_eq!(get(pig, "movement_speed"), Some(0.25));
        let horse = Holder::Mob {
            kind: "horse",
            max_health: 22.0,
            movement_speed: None,
            jump_strength: Some(0.6),
            custom: None,
        };
        assert_eq!(get(horse, "max_health"), Some(22.0));
        assert_eq!(get(horse, "jump_strength"), Some(0.6));
        assert_eq!(get(horse, "safe_fall_distance"), Some(6.0));
        assert_eq!(get(horse, "step_height"), Some(1.0));
        assert_eq!(every().count(), 40);
    }

    /// Every mob the game has is a type the fixture records, so each gets
    /// Java's defaults.
    #[test]
    fn every_mob_kind_has_javas_defaults() {
        let missing: Vec<_> = crate::entity::MobKind::ALL
            .into_iter()
            .filter(|k| kind_base(k.name(), by_id("max_health").unwrap()).is_none())
            .map(|k| k.name())
            .collect();
        assert_eq!(missing, Vec::<&str>::new());
    }

    /// The registry the fixture records is [`ALL`] and [`WAYPOINTS`], in
    /// order, with the same defaults and ranges.
    #[test]
    fn the_registry_matches_javas() {
        let java = kind_defaults()["attributes"].as_array().unwrap();
        assert_eq!(java.len(), every().count());
        for (j, d) in java.iter().zip(every()) {
            assert_eq!(j["id"].as_str(), Some(d.id));
            assert_eq!(j["default"].as_f64(), Some(d.default), "{}", d.id);
            assert_eq!((j["min"].as_f64(), j["max"].as_f64()), (Some(d.min), Some(d.max)), "{}", d.id);
        }
    }
}
