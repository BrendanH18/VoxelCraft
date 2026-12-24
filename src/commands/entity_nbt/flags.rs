//! Java 26.4.1 `Entity.saveWithoutId`, `Mob`, `ArmorStand` and `ItemFrame`.
//! Omitted false keys are significant for `nbt=` and `execute if data`.

use super::{Compound, Key, StackName, Tag, changed};
use crate::commands::LevelRef;
use crate::entity::{
    Entities,
    decor::Kind,
    flags::{Flag, Flags},
    passing::Passing,
};

/// (name, bit, saved even when false). Mob `Invisible` is an extension,
/// independent of an Invisibility effect. Java stores the bit directly
/// only on stands and frames.
type Field = (&'static str, Flag, bool);
const COMMON: &[Field] = &[
    ("Invulnerable", Flag::Invulnerable, true),
    ("NoGravity", Flag::NoGravity, false),
    ("Silent", Flag::Silent, false),
    ("Glowing", Flag::Glowing, false),
    ("CustomNameVisible", Flag::CustomNameVisible, false),
    ("HasVisualFire", Flag::HasVisualFire, false),
];
const MOB: &[Field] =
    &[("NoAI", Flag::NoAi, false), ("LeftHanded", Flag::LeftHanded, true), ("Invisible", Flag::Invisible, false)];
const INVISIBLE: &[Field] = &[("Invisible", Flag::Invisible, true)];

/// The subset left after BeehiveBlockEntity strips ignored bee tags.
pub(super) fn hive_fields() -> impl Iterator<Item = Field> {
    COMMON.iter().chain(MOB).copied().filter(|(_, flag, _)| !matches!(flag, Flag::NoGravity | Flag::LeftHanded))
}

fn fields(entities: &Entities, key: Key) -> impl Iterator<Item = Field> {
    let specific = match key {
        Key::Mob(_) | Key::Dragon | Key::Passing(Passing::Dragon(_)) => MOB,
        Key::Decor(i) => match entities.decor[i].kind {
            Kind::Stand | Kind::Frame { .. } => INVISIBLE,
            _ => &[],
        },
        _ => &[],
    };
    COMMON.iter().chain(specific).copied()
}

pub(super) fn write(level: &LevelRef<'_>, key: Key, out: &mut Compound) {
    let Some((data, cooldown)) = level.target_map_data(key) else { return };
    write_fields(out, data.flags, cooldown, fields(level.entities, key));
    if let Some(name) = data.name.text() {
        // The styled text codec wraps runs in an empty root with `extra`.
        // A single styled name has its own root in Entity NBT. Otherwise
        // merging {CustomName:{text:"new"}} leaves the old words appended.
        let tag = crate::text::to_tag(&name);
        let tag = match tag.as_compound().and_then(|c| c.list("extra")) {
            Some([one @ Tag::Compound(_)]) => one.clone(),
            _ => tag,
        };
        out.put("CustomName", tag);
    }
}

fn write_fields(out: &mut Compound, flags: Flags, cooldown: u16, fields: impl Iterator<Item = Field>) {
    for (name, flag, always) in fields {
        if always || flags.has(flag) {
            out.put(name, Tag::bool(flags.has(flag)));
        }
    }
    out.put("PortalCooldown", Tag::Int(i32::from(cooldown)));
}

/// A pack can test the mob's NBT even after the mob has gone from the
/// level, e.g. when rolling its death loot. Keep the command's omission rules.
pub(crate) fn write_mob_flags(out: &mut Compound, mob: crate::loot_data::MobFlagView) {
    write_fields(out, mob.flags, mob.portal_cooldown, COMMON.iter().chain(MOB).copied());
    out.put("CanPickUpLoot", Tag::bool(mob.can_pick_up_loot));
    out.put("PersistenceRequired", Tag::bool(mob.persistent));
}

pub(super) fn apply(level: &mut LevelRef<'_>, key: Key, old: &Compound, new: &Compound) {
    let Some((mut data, mut cooldown)) = level.target_map_data(key) else { return };
    let before = (data, cooldown);
    for (name, flag, _) in fields(level.entities, key) {
        if changed(old, new, name) {
            data.flags.set(flag, new.boolean(name).unwrap_or(false));
        }
    }
    if changed(old, new, "CustomName") {
        data.name = new
            .get("CustomName")
            .and_then(crate::text::from_tag)
            .and_then(|t| StackName::styled(&t))
            .unwrap_or_default();
    }
    if changed(old, new, "PortalCooldown") {
        cooldown = new.int("PortalCooldown").unwrap_or_default().clamp(0, u16::MAX.into()) as u16;
    }
    if before != (data, cooldown) {
        if let Key::Passing(Passing::Falling(i)) = key {
            if let Some(f) = level.world.falling_mut(i) {
                (f.identity.map_data, f.portal_cooldown) = (data, cooldown);
            }
        } else {
            level.entities.set_target_map_data(key, data, cooldown);
        }
    }
}
