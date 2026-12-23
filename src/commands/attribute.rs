//! v1.7 Track 6: `/attribute` (`AttributeCommand`) over players and mobs.
//!
//! Base values and modifiers are kept in [`crate::entity::attributes`] and
//! saved with the entity. A value counts the game's own modifiers for the
//! attribute (effects, worn armour, the held weapon, sprinting and
//! Creative's reach) as Java's attribute map would hold them. What the
//! game reads back of a change is listed in the v1.7 Track 6 record.

use super::function::read_id;
use super::reader::{Parse, Reader};
use super::selector::{ENTITY, Selector};
use super::{Server, Source, Target};
use crate::entity::attributes::{self, Attributes, Def, Holder, Modifier, Operation};
use crate::entity::targets::Key;
use crate::nbt::java_double;

#[derive(Clone, Debug, PartialEq)]
pub enum AttrAction {
    Get(f64),
    BaseGet(f64),
    BaseSet(f64),
    BaseReset,
    ModifierAdd(String, f64, Operation),
    ModifierRemove(String),
    ModifierGet(String, f64),
}

#[derive(Clone, Debug)]
pub struct AttrCmd {
    pub target: Selector,
    pub attribute: &'static Def,
    pub action: AttrAction,
}

/// `/attribute …`, after its word.
pub(super) fn parse(r: &mut Reader) -> Parse<AttrCmd> {
    r.space()?;
    let target = Selector::parse(r, ENTITY)?;
    r.space()?;
    let at = r.at;
    r.suggest(at, attributes::every().map(|d| d.id));
    let id = r.id()?;
    let Some(attribute) = attributes::by_id(id) else {
        let id = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
        return r.error_at(at, format!("Can't find element '{id}' of type 'minecraft:attribute'"));
    };
    r.space()?;
    let scale = |r: &mut Reader| if r.more()? { r.double() } else { Ok(1.0) };
    let action = match r.literal(&["base", "get", "modifier"])? {
        "get" => AttrAction::Get(scale(r)?),
        "base" => {
            r.space()?;
            match r.literal(&["get", "reset", "set"])? {
                "get" => AttrAction::BaseGet(scale(r)?),
                "reset" => AttrAction::BaseReset,
                _ => {
                    r.space()?;
                    AttrAction::BaseSet(r.double()?)
                }
            }
        }
        _ => {
            r.space()?;
            match r.literal(&["add", "remove", "value"])? {
                "add" => {
                    r.space()?;
                    let id = read_id(r)?;
                    r.space()?;
                    let amount = r.double()?;
                    r.space()?;
                    let op = r.literal(&["add_multiplied_base", "add_multiplied_total", "add_value"])?;
                    AttrAction::ModifierAdd(id, amount, attributes::operation_from(op).expect("an operation"))
                }
                "remove" => {
                    r.space()?;
                    AttrAction::ModifierRemove(read_id(r)?)
                }
                _ => {
                    r.space()?;
                    r.literal(&["get"])?;
                    r.space()?;
                    let id = read_id(r)?;
                    AttrAction::ModifierGet(id, scale(r)?)
                }
            }
        }
    };
    Ok(AttrCmd { target, attribute, action })
}

impl Server<'_> {
    /// The attribute holder behind a target (`getLivingEntity`): players
    /// and mobs.
    pub(super) fn attribute_holder(&self, t: Target) -> Option<Holder> {
        match t {
            Target::Player(_) => Some(Holder::Player),
            Target::Entity(l, Key::Mob(i)) => {
                let m = &self.levels[l].entities.mobs[i];
                Some(m.attribute_holder())
            }
            _ => None,
        }
    }

    pub(super) fn attributes_of(&self, t: Target) -> Option<&Attributes> {
        match t {
            Target::Player(i) => Some(&self.players[i].session.vitals.attributes),
            Target::Entity(l, Key::Mob(i)) => self.levels[l].entities.mobs[i].attributes.as_deref(),
            _ => None,
        }
    }

    pub(super) fn change_attributes(&mut self, t: Target, f: impl FnOnce(&mut Attributes) -> bool) -> bool {
        match t {
            Target::Player(i) => {
                let s = &mut *self.players[i].session;
                let changed = f(&mut s.vitals.attributes);
                s.sync_attributes();
                changed
            }
            Target::Entity(l, Key::Mob(i)) => {
                let m = &mut self.levels[l].entities.mobs[i];
                let a = m.attributes.get_or_insert_with(Default::default);
                let changed = f(a);
                if a.is_empty() {
                    m.attributes = None;
                }
                let max = m.max_health();
                if m.health > max {
                    m.health = max;
                }
                changed
            }
            _ => false,
        }
    }

    /// The game's own modifiers on `d` for `t` (effects and equipment), as
    /// Java's attribute instance would hold them.
    fn own_modifiers(&self, t: Target, d: &Def) -> Vec<(f64, Operation)> {
        let Target::Player(i) = t else { return Vec::new() };
        let p = &self.players[i];
        let s = &p.session;
        let mut own = s.vitals.effects.attribute_modifiers(d.id);
        let inv = &s.inventory;
        let held = inv.get(p.selected);
        let armor = |e| f64::from(crate::enchant::armor_levels(&inv.armor, e));
        use crate::enchant::Enchantment as E;
        use Operation::*;
        // v1.8 Track 6: the enchantments' attribute effects, as each piece's
        // modifier adds up (their amounts are floats, widened).
        let extra: Option<(f64, Operation)> = match d.id {
            "armor" => Some((f64::from(inv.armor_points()), AddValue)),
            "armor_toughness" => Some((f64::from(inv.armor_toughness()), AddValue)),
            "knockback_resistance" => Some((f64::from(inv.knockback_resistance()), AddValue)),
            "explosion_knockback_resistance" => Some((f64::from(0.15_f32) * armor(E::BlastProtection), AddValue)),
            "attack_damage" => {
                Some((f64::from(crate::mining::attack_damage(held.and_then(|s| s.stat_item()))) - 1.0, AddValue))
            }
            "attack_speed" => Some((crate::mining::attack_speed(held.and_then(|s| s.stat_item())) - 4.0, AddValue)),
            "oxygen_bonus" => Some((armor(E::Respiration), AddValue)),
            "burning_time" => Some((f64::from(-0.15_f32) * armor(E::FireProtection), AddMultipliedBase)),
            "submerged_mining_speed" => Some((4.0 * armor(E::AquaAffinity), AddMultipliedTotal)),
            "water_movement_efficiency" => Some((f64::from(0.333_333_34_f32) * armor(E::DepthStrider), AddValue)),
            "sneaking_speed" => Some((f64::from(0.15_f32) * armor(E::SwiftSneak), AddValue)),
            "mining_efficiency" => {
                let held = held.map_or(crate::enchant::Enchants::NONE, |s| s.active_enchants());
                Some((f64::from(crate::enchant::efficiency_bonus(held)), AddValue))
            }
            "sweeping_damage_ratio" => held.map(|s| {
                let level = f64::from(s.active_enchants().level(E::SweepingEdge));
                (if level > 0.0 { level / (level + 1.0) } else { 0.0 }, AddValue)
            }),
            _ => None,
        };
        own.extend(extra.filter(|(amount, _)| *amount != 0.0));
        // v1.8 Track 7: sneaking and a carved pumpkin or head hide a player.
        if d.id == "waypoint_transmit_range" {
            own.extend(crate::waypoints::player_transmit_modifiers(&*p.session));
        }
        own
    }

    /// `getAttributeValue`.
    pub(super) fn attribute_value(&self, t: Target, d: &Def, default: f64) -> f64 {
        if let Target::Player(i) = t {
            let s = &self.players[i].session;
            // What the game computes with its own modifiers in.
            match d.id {
                "max_health" => return f64::from(s.vitals.max_health()),
                "movement_speed" => return f64::from(s.player.movement_speed()),
                "block_interaction_range" => return s.block_reach(),
                "entity_interaction_range" => return s.entity_reach(),
                _ => {}
            }
        }
        if let Target::Entity(l, Key::Mob(i)) = t {
            let m = &self.levels[l].entities.mobs[i];
            if d.id == "max_health" {
                return f64::from(m.max_health());
            }
            return m.attribute_value(d.id);
        }
        let own = self.own_modifiers(t, d);
        match self.attributes_of(t) {
            Some(a) => a.value(d, default, &own),
            None => attributes::calculate(d, default, own.into_iter()),
        }
    }

    pub(super) fn attribute(&mut self, source: &Source, cmd: &AttrCmd) -> Result<i32, String> {
        let t = self.target(&cmd.target, source)?;
        let d = cmd.attribute;
        let who = self.display_name(t);
        let Some(holder) = self.attribute_holder(t) else {
            return Err(format!("{who} is not a valid entity for this command"));
        };
        let name = d.name;
        let no_attribute = || format!("Entity {who} has no attribute {name}");
        let default = holder.default_base(d);
        match &cmd.action {
            AttrAction::Get(scale) => {
                let default = default.ok_or_else(no_attribute)?;
                let v = self.attribute_value(t, d, default);
                self.answer(format!("The value of attribute {name} for entity {who} is {}", java_double(v)));
                Ok((v * scale) as i32)
            }
            AttrAction::BaseGet(scale) => {
                let default = default.ok_or_else(no_attribute)?;
                let v = self.attributes_of(t).map_or(default, |a| a.base(d, default));
                self.answer(format!("The base value of attribute {name} for entity {who} is {}", java_double(v)));
                Ok((v * scale) as i32)
            }
            AttrAction::BaseSet(v) => {
                default.ok_or_else(no_attribute)?;
                self.change_attributes(t, |a| {
                    a.set_base(d, *v);
                    true
                });
                self.answer(format!("The base value for attribute {name} for entity {who} set to {}", java_double(*v)));
                Ok(1)
            }
            AttrAction::BaseReset => {
                let default = default.ok_or_else(no_attribute)?;
                self.change_attributes(t, |a| {
                    a.reset_base(d);
                    true
                });
                let v = default;
                self.answer(format!(
                    "The base value for attribute {name} for entity {who} reset to default {}",
                    java_double(v)
                ));
                Ok(1)
            }
            AttrAction::ModifierAdd(id, amount, op) => {
                default.ok_or_else(no_attribute)?;
                let m = Modifier { id: id.clone(), amount: *amount, operation: *op };
                if !self.change_attributes(t, |a| a.add_modifier(d, m)) {
                    return Err(format!("Modifier {id} is already present on attribute {name} for entity {who}"));
                }
                self.answer(format!("Added modifier {id} to attribute {name} for entity {who}"));
                Ok(1)
            }
            AttrAction::ModifierRemove(id) => {
                default.ok_or_else(no_attribute)?;
                if !self.change_attributes(t, |a| a.remove_modifier(d, id)) {
                    return Err(format!("Attribute {name} for entity {who} has no modifier {id}"));
                }
                self.answer(format!("Removed modifier {id} from attribute {name} for entity {who}"));
                Ok(1)
            }
            AttrAction::ModifierGet(id, scale) => {
                default.ok_or_else(no_attribute)?;
                let found = self.attributes_of(t).and_then(|a| a.modifier(d.id, id)).map(|m| m.amount);
                let Some(v) = found else {
                    return Err(format!("Attribute {name} for entity {who} has no modifier {id}"));
                };
                self.answer(format!(
                    "The value of modifier {id} on attribute {name} for entity {who} is {}",
                    java_double(v)
                ));
                Ok((v * scale) as i32)
            }
        }
    }
}
