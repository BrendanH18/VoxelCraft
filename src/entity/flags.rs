//! Map-maker flags and custom names. They belong to the entity, so removing
//! a potion, unloading a chunk or changing dimensions cannot lose them.

use super::{Entities, Mob, holder::Uuid, passing::Passing, targets::Key};
use crate::inventory::StackName;
use crate::simulation::effects::Effect;

#[cfg(test)]
mod object_tests;
#[cfg(test)]
mod tests;

pub(super) fn creative_attack(id: super::PlayerId) -> crate::simulation::damage::Cause {
    use crate::simulation::damage::Cause;
    Cause { creative_player: true, ..Cause::PLAYER_ATTACK.by(Some(super::trident::Owner::Player(id))) }
}

/// Bit numbers in save records and LAN looks. Append only.
#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Flag {
    NoAi = 0,
    NoGravity = 1,
    Invulnerable = 2,
    Silent = 3,
    Glowing = 4,
    Invisible = 5,
    CustomNameVisible = 6,
    HasVisualFire = 7,
    LeftHanded = 8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(u16);

impl Flags {
    pub fn has(self, flag: Flag) -> bool {
        self.0 & (1 << flag as u8) != 0
    }

    pub fn set(&mut self, flag: Flag, value: bool) {
        let bit = 1 << flag as u8;
        if value {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Only presentation flags travel in snapshots. The client also starts
    /// its own continuous sounds for mobs and minecarts, which need Silent.
    pub(super) fn visual(self) -> Self {
        const MASK: u16 = (1 << Flag::Glowing as u8)
            | (1 << Flag::Invisible as u8)
            | (1 << Flag::CustomNameVisible as u8)
            | (1 << Flag::HasVisualFire as u8)
            | (1 << Flag::LeftHanded as u8);
        Self(self.0 & MASK)
    }

    pub(super) fn with_local_sounds(self) -> Self {
        let mut flags = self.visual();
        flags.set(Flag::Silent, self.has(Flag::Silent));
        flags
    }

    pub(super) fn write(self, v: &mut serde_json::Value) {
        if !self.is_empty() {
            v["flags"] = self.0.into();
        }
    }

    pub(super) fn read(v: &serde_json::Value) -> Self {
        Self(v["flags"].as_u64().and_then(|n| n.try_into().ok()).unwrap_or_default())
    }
}

/// Mobs already store a styled name in their identity record. The other
/// command targets use this pair, including those that must remain `Copy`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapData {
    pub flags: Flags,
    pub name: StackName,
}

impl MapData {
    pub fn has(self, flag: Flag) -> bool {
        self.flags.has(flag)
    }

    pub(super) fn visual(self) -> Self {
        Self { flags: self.flags.visual(), name: self.name }
    }

    /// One optional field, safe for the space, comma and semicolon delimited
    /// formats. Name bytes are bounded and encoded exactly as on stacks.
    pub(crate) fn field(self) -> String {
        if self == Self::default() { String::new() } else { format!(",map={}:{}", self.flags.0, self.name.to_hex()) }
    }

    pub(super) fn take_field(fields: &mut Vec<&str>) -> Self {
        let Some(field) = fields.last().and_then(|s| s.strip_prefix("map=")) else { return Self::default() };
        fields.pop();
        Self::decode(field)
    }

    pub(crate) fn decode(s: &str) -> Self {
        let Some((bits, name)) = s.split_once(':') else { return Self::default() };
        Self { flags: Flags(bits.parse().unwrap_or_default()), name: StackName::from_hex(name).unwrap_or_default() }
    }

    /// Level saves keep UUIDs separately. Guests need the scoreboard
    /// holder of a glowing entity to pick the correct team colour.
    pub(super) fn for_guest(self, uuid: Uuid, mut record: String) -> String {
        if self.has(Flag::Glowing) && uuid.is_some() {
            use std::fmt::Write;
            let _ = write!(record, ",outline={uuid}");
        }
        record
    }

    pub(super) fn take_outline(fields: &mut Vec<&str>) -> Uuid {
        let Some(id) = fields.last().and_then(|s| s.strip_prefix("outline=")) else { return Uuid::default() };
        fields.pop();
        Uuid::parse(id).unwrap_or_default()
    }

    pub(super) fn write_look(self, uuid: Uuid, v: &mut serde_json::Value) {
        self.visual().write(v);
        if self.has(Flag::Glowing) && uuid.is_some() {
            v["uuid"] = uuid.to_string().into();
        }
    }

    /// JSON records (projectiles, TNT and dragons) and guest snapshots.
    pub(super) fn write(self, v: &mut serde_json::Value) {
        self.flags.write(v);
        if let Some(text) = self.name.text() {
            v["custom_name"] = crate::text::to_json(&text);
        }
    }

    pub(super) fn read(v: &serde_json::Value) -> Self {
        let name = &v["custom_name"];
        Self { flags: Flags::read(v), name: StackName::from_record(name, name) }
    }
}

impl Mob {
    pub(crate) fn saved_flags(&self) -> Flags {
        let mut flags = self.flags;
        if self.exhibit {
            flags.set(Flag::NoAi, true);
            flags.set(Flag::Invulnerable, true);
        }
        flags
    }

    pub fn invisible(&self) -> bool {
        self.flags.has(Flag::Invisible) || self.effects.has(Effect::Invisibility)
    }

    pub fn glowing(&self) -> bool {
        self.flags.has(Flag::Glowing) || self.effects.glowing()
    }

    pub fn silent(&self) -> bool {
        self.flags.has(Flag::Silent)
    }

    /// Each actor appends events in its own turn. Silence only those
    /// sounds, keeping neighbours' sounds and the game events heard by sculk.
    pub(super) fn filter_sounds(&self, events: &mut Vec<super::EntityEvent>, start: usize) {
        if self.silent() {
            events.extract_if(start.., |e| matches!(e, super::EntityEvent::Sound { .. })).for_each(drop);
        }
    }

    pub fn no_ai(&self) -> bool {
        self.flags.has(Flag::NoAi) || self.exhibit
    }

    pub(super) fn ticking(&self) -> bool {
        self.simulation_active || self.no_ai_tick
    }

    pub fn no_gravity(&self) -> bool {
        self.flags.has(Flag::NoGravity)
    }
}

impl Entities {
    /// `Entity.saveWithoutId` fields, including the pre-existing protection
    /// on debug mobs and the crystals of a dragon respawn ritual.
    pub(crate) fn target_map_data(&self, key: Key) -> Option<(MapData, u16)> {
        Some(match key {
            Key::Mob(i) => {
                let m = self.mobs.get(i)?;
                (MapData { flags: m.saved_flags(), name: m.name }, m.portal_cooldown)
            }
            Key::Item(i) => self.items.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Orb(i) => self.orbs.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Cart(i) => self.minecarts.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Decor(i) => self.decor.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Arrow(i) => self.arrows.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Trident(i) => self.tridents.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Tnt(i) => self.tnt.get(i).map(|e| (e.map_data, e.portal_cooldown))?,
            Key::Crystal(i) => {
                let c = self.crystals.list.get(i)?;
                let mut data = c.map_data;
                data.flags.set(Flag::Invulnerable, c.invulnerable);
                (data, c.portal_cooldown)
            }
            Key::Dragon => {
                let d = self.fight.as_ref()?.dragon.as_ref()?;
                (d.map_data, d.portal_cooldown)
            }
            Key::Passing(Passing::Dragon(i)) => {
                let d = &self.wild_dragons.dragons.get(i)?.dragon;
                (d.map_data, d.portal_cooldown)
            }
            Key::Passing(p) => {
                let (identity, cooldown) = self.object_fields(p)?;
                (identity.map_data, cooldown)
            }
            Key::Display(_) => return None,
        })
    }

    pub(crate) fn set_target_map_data(&mut self, key: Key, mut data: MapData, cooldown: u16) {
        match key {
            Key::Mob(i) => {
                let m = &mut self.mobs[i];
                m.exhibit &= data.has(Flag::NoAi) && data.has(Flag::Invulnerable);
                (m.flags, m.name, m.portal_cooldown) = (data.flags, data.name, cooldown);
            }
            Key::Item(i) => (self.items[i].map_data, self.items[i].portal_cooldown) = (data, cooldown),
            Key::Orb(i) => (self.orbs[i].map_data, self.orbs[i].portal_cooldown) = (data, cooldown),
            Key::Cart(i) => (self.minecarts[i].map_data, self.minecarts[i].portal_cooldown) = (data, cooldown),
            Key::Decor(i) => (self.decor[i].map_data, self.decor[i].portal_cooldown) = (data, cooldown),
            Key::Arrow(i) => (self.arrows[i].map_data, self.arrows[i].portal_cooldown) = (data, cooldown),
            Key::Trident(i) => (self.tridents[i].map_data, self.tridents[i].portal_cooldown) = (data, cooldown),
            Key::Tnt(i) => (self.tnt[i].map_data, self.tnt[i].portal_cooldown) = (data, cooldown),
            Key::Crystal(i) => {
                let c = &mut self.crystals.list[i];
                c.invulnerable = data.has(Flag::Invulnerable);
                data.flags.set(Flag::Invulnerable, false);
                (c.map_data, c.portal_cooldown) = (data, cooldown);
            }
            Key::Dragon => {
                if let Some(d) = self.fight.as_mut().and_then(|f| f.dragon.as_mut()) {
                    (d.map_data, d.portal_cooldown) = (data, cooldown);
                }
            }
            Key::Passing(Passing::Dragon(i)) => {
                let d = &mut self.wild_dragons.dragons[i].dragon;
                (d.map_data, d.portal_cooldown) = (data, cooldown);
            }
            Key::Passing(p) => {
                if let Some((identity, ticks)) = self.object_fields_mut(p) {
                    (identity.map_data, *ticks) = (data, cooldown);
                }
            }
            Key::Display(_) => {}
        }
    }
}
