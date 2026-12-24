//! Mount state shared by commands and structure entities. The regular
//! equipment codec owns saddle and body.

use super::{Compound, Mob, MobKind, Tag, changed, slots_tag, stack_from_tag};
use crate::commands::PlayerRef;
use crate::entity::PlayerId;
use crate::entity::holder::Uuid;
use crate::entity::mounts::{State, camel, camel_like, chested, equine, max_temper, ownable};
use crate::waypoints::player_uuid;

// A native save can have only a disconnected player's local id.
const LOCAL_OWNER: &str = "voxelcraft:owner_id";

fn write_owner(s: &State, players: &[PlayerRef<'_>], out: &mut Compound) {
    let online = s.owner.and_then(|id| players.iter().find(|p| p.session.id == id));
    if let Some(id) = s.owner_uuid.or_else(|| online.map(|p| p.session.profile_uuid)) {
        out.put("Owner", Tag::IntArray(id.ints().to_vec()));
    } else if let Some(player) = s.owner {
        out.put(LOCAL_OWNER, Tag::Long(i64::from(player.0)));
    }
}

fn apply_owner(s: &mut State, kind: MobKind, players: &[PlayerRef<'_>], data: &Compound) {
    // EntityReference.readWithOldOwnerConversion accepts legacy names.
    let id = match data.get("Owner") {
        Some(Tag::String(name)) => Uuid::parse(name).or_else(|| {
            crate::control::valid_name(name).then(|| {
                players.iter().find(|p| p.name == *name).map_or_else(|| player_uuid(name), |p| p.session.profile_uuid)
            })
        }),
        Some(tag) => crate::entity::display::uuid(tag).filter(|id| id.is_some()),
        None => None,
    };
    s.owner = if let Some(id) = id {
        players.iter().find(|p| p.session.profile_uuid == id).map(|p| p.session.id)
    } else {
        data.get(LOCAL_OWNER).and_then(Tag::as_i64).and_then(|v| u32::try_from(v).ok()).map(PlayerId)
    };
    s.owner_uuid = id;
    if crate::entity::nautilus::is_nautilus(kind) {
        // TamableAnimal derives this from the owner. Horses save a separate Tame flag.
        s.tame = s.owner.is_some() || s.owner_uuid.is_some();
    }
}

fn attribute(id: &str, base: f64) -> Tag {
    let mut entry = Compound::new();
    entry.put("id", Tag::String(format!("minecraft:{id}")));
    entry.put("base", Tag::Double(base));
    Tag::Compound(entry)
}

pub(super) fn write(m: &Mob, out: &mut Compound, game_ticks: u64, players: &[PlayerRef<'_>]) {
    let Some(s) = &m.mount else { return };
    let kind = m.kind;
    if ownable(kind) {
        write_owner(s, players, out);
    }
    if equine(kind) {
        out.put("Tame", Tag::bool(s.tame));
        out.put("Temper", Tag::Int(i32::from(s.temper)));
        out.put("EatingHaystack", Tag::bool(s.eating));
        if !camel_like(kind) && m.custom_def().is_none() {
            // The three bases rolled at spawn or inherited from the parents.
            let bases = vec![
                attribute("max_health", f64::from(s.max_health)),
                attribute("movement_speed", s.speed),
                attribute("jump_strength", s.jump),
            ];
            out.put("attributes", Tag::List(bases));
        }
    }
    if chested(kind) {
        out.put("ChestedHorse", Tag::bool(s.chest));
        if s.chest {
            // AbstractChestedHorse indexes the chest alone, from zero.
            out.put("Items", slots_tag(s.slots[2..s.slot_count(kind)].iter().copied().enumerate()));
        }
    }
    match kind {
        MobKind::Horse => {
            out.put("Variant", Tag::Int(i32::from(s.variant) | i32::from(s.marking) << 8));
        }
        MobKind::SkeletonHorse => {
            let age = m.undead_mount.trap_age;
            out.put("SkeletonTrap", Tag::bool(age >= 0));
            out.put("SkeletonTrapTime", Tag::Int(age.max(0)));
        }
        MobKind::Llama | MobKind::TraderLlama => {
            out.put("Variant", Tag::Int(i32::from(s.variant)));
            out.put("Strength", Tag::Int(i32::from(s.strength)));
            if let Some(t) = &m.trader {
                out.put("DespawnDelay", Tag::Int((t.despawn * 20.).round() as i32));
            }
        }
        MobKind::Camel | MobKind::CamelHusk => {
            let tick = (game_ticks as i64).saturating_sub(i64::from(s.pose_time));
            out.put("LastPoseTick", Tag::Long(if s.camel_sitting { -tick.max(1) } else { tick.max(0) }));
        }
        MobKind::ZombieNautilus => {
            out.put("variant", Tag::string(if s.variant == 1 { "minecraft:warm" } else { "minecraft:temperate" }));
        }
        MobKind::Pig | MobKind::Strider => {
            let mut steering = Compound::new();
            steering.put("boosting", Tag::bool(s.boost_total > 0));
            steering.put("boost_time", Tag::Int(i32::from(s.boost_ticks)));
            steering.put("boost_time_total", Tag::Int(i32::from(s.boost_total)));
            out.put("item_based_steering", Tag::Compound(steering));
        }
        _ => {}
    }
}

/// Load a fresh cargo list in the new capacity, clearing even the hidden
/// slots. The death drop path visits the entire fixed storage array.
fn cargo(s: &mut State, kind: MobKind, data: &Compound) {
    s.slots[2..].fill(None);
    s.chest = data.boolean("ChestedHorse").unwrap_or(false);
    if !s.chest {
        return;
    }
    let end = s.slot_count(kind);
    let slots = &mut s.slots[2..end];
    for item in data.list("Items").unwrap_or_default().iter().filter_map(Tag::as_compound) {
        // ItemStackWithSlot defaults to slot zero. ItemStack's codec
        // permits 1..99, then SimpleContainer limits the stack to its own max.
        let number = |key, default| item.get(key).map_or(Some(default), Tag::as_i64);
        let Some(index) = number("Slot", 0).and_then(|n| usize::try_from(n).ok()) else { continue };
        if let Some(slot) = slots.get_mut(index)
            && let Some(1..=99) = number("count", 1)
            && let Some(mut stack) = stack_from_tag(item)
            && stack.item.is_valid()
        {
            stack.count = stack.count.min(stack.max());
            *slot = Some(stack);
        }
    }
}

/// Keep the bases in the ranges the native mount save can load.
fn attributes(s: &mut State, data: &Compound) {
    for entry in data.list("attributes").unwrap_or_default().iter().filter_map(Tag::as_compound) {
        let (Some(id), Some(base)) = (entry.string("id"), entry.number("base")) else { continue };
        match id.strip_prefix("minecraft:").unwrap_or(id) {
            "max_health" if (1.0..=53.0).contains(&base) => s.max_health = base as f32,
            "movement_speed" if (0.05..=0.4).contains(&base) => s.speed = base,
            "jump_strength" if (0.4..=1.0).contains(&base) => s.jump = base,
            _ => {}
        }
    }
}

pub(super) fn apply(m: &mut Mob, old: &Compound, new: &Compound, game_ticks: u64, players: &[PlayerRef<'_>]) {
    let changed = |key| changed(old, new, key);
    let kind = m.kind;
    let Some(s) = &mut m.mount else { return };
    if ownable(kind) && (changed("Owner") || changed(LOCAL_OWNER)) {
        apply_owner(s, kind, players, new);
    }
    if equine(kind) {
        if changed("Tame") {
            s.tame = camel_like(kind) || new.boolean("Tame").unwrap_or(false);
        }
        if changed("Temper") {
            s.temper = new.int("Temper").unwrap_or(0).clamp(0, i32::from(max_temper(kind))) as u8;
        }
        if changed("EatingHaystack") {
            s.eating = State::grazes(kind) && new.boolean("EatingHaystack").unwrap_or(false);
        }
    }
    if kind.is_llama() {
        if changed("Variant") {
            s.variant = new.int("Variant").unwrap_or(0).clamp(0, 3) as u8;
        }
        // Llama.readAdditionalSaveData sets strength before the chest is sized.
        if changed("Strength") {
            s.strength = new.int("Strength").unwrap_or(1).clamp(1, 5) as u8;
        }
        if let Some(t) = &mut m.trader
            && changed("DespawnDelay")
        {
            t.despawn = new.int("DespawnDelay").unwrap_or(47999).clamp(0, 48000) as f32 / 20.;
        }
    }
    if chested(kind) && (changed("ChestedHorse") || changed("Items") || kind.is_llama() && changed("Strength")) {
        cargo(s, kind, new);
    }
    match kind {
        MobKind::Horse if changed("Variant") => {
            let variant = new.int("Variant").unwrap_or(0);
            s.variant = (variant as u8) % 7;
            s.marking = ((variant >> 8) as u8) % 5;
        }
        MobKind::SkeletonHorse if changed("SkeletonTrap") || changed("SkeletonTrapTime") => {
            m.undead_mount.trap_age = if new.boolean("SkeletonTrap").unwrap_or(false) {
                new.int("SkeletonTrapTime").unwrap_or(0).clamp(0, 18001)
            } else {
                -1
            };
        }
        MobKind::Camel | MobKind::CamelHusk if changed("LastPoseTick") => {
            let tick = new.get("LastPoseTick").and_then(Tag::as_i64).unwrap_or(0);
            s.camel_sitting = tick < 0;
            let elapsed = game_ticks.saturating_sub(tick.unsigned_abs());
            s.pose_time = elapsed.min(u64::from(camel::POSE_TIME_CAP)) as u32;
        }
        MobKind::ZombieNautilus if changed("variant") => match new.string("variant") {
            Some("warm" | "minecraft:warm") => s.variant = 1,
            Some("temperate" | "minecraft:temperate") => s.variant = 0,
            _ => {}
        },
        MobKind::Pig | MobKind::Strider if changed("item_based_steering") => {
            let steering = new.compound("item_based_steering").filter(|c| c.boolean("boosting") == Some(true));
            let ticks = |key, max| steering.and_then(|c| c.int(key)).unwrap_or(0).clamp(0, max) as u16;
            // A loaded boost need not be one rolled by ItemBasedSteering.boost.
            s.boost_total = ticks("boost_time_total", i32::from(u16::MAX));
            s.boost_ticks = ticks("boost_time", i32::from(s.boost_total));
        }
        _ => {}
    }
    if old.contains("attributes") && changed("attributes") {
        attributes(s, new);
        m.health = m.health.min(m.max_health());
    }
}
