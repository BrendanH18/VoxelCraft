//! `mob`: what a mob does and which custom mob it is, by
//! [`crate::entity`]'s own functions.

use super::prelude::*;
use super::world::wrong;
use crate::commands::{Target, offline_uuid};
use crate::entity::custom::VariantError;
use crate::entity::holder::Uuid;
use crate::entity::intent::Intent;
use crate::mods::limits::*;
use crate::mods::values;

pub static GROUP: Group =
    Group { name: "mob", ops: &[op("intent", intent), op("clear_intent", clear_intent), op("variant", variant)] };

/// The level and the UUID of the living mob `entity` names.
fn mob(ctx: &mut Ctx, args: &Args) -> Result<(usize, Uuid), OpError> {
    let t = super::entity::target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let server = ctx.server()?;
    let Target::Entity(l, crate::entity::targets::Key::Mob(i)) = t else {
        return Err(wrong("entity", "that isn't a mob"));
    };
    if !server.alive(t) {
        return Err(wrong("entity", "that mob is dead"));
    }
    Ok((l, server.levels[l].entities.mobs[i].uuid))
}

/// `mob.intent {entity, move_to|look_at|attack|stop, speed?, within?}`: what
/// the mob does in place of its own goals.
fn intent(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (l, uuid) = mob(ctx, args)?;
    // As everywhere, null is the same as leaving it out, and what the
    // operation doesn't know is ignored.
    let keys = ["move_to", "look_at", "attack", "stop", "speed", "within"];
    let wanted: serde_json::Map<String, Value> =
        keys.iter().filter_map(|k| Some((k.to_string(), args.get(k)?.clone()))).collect();
    if wanted.contains_key("attack") {
        let fuel = values::look_fuel(ctx.server()?);
        ctx.charge(fuel)?;
    }
    let server = ctx.server()?;
    let player = |id: Uuid| {
        let found = server.players.iter().find(|p| Uuid::parse(&offline_uuid(&p.name)) == Some(id));
        found.map(|p| p.session.id)
    };
    let intent = Intent::parse(&wanted.into(), player).map_err(|e| e.to_string())?;
    server.levels[l].entities.set_mob_intent(uuid, intent).map_err(|e| wrong("entity", e))?;
    Ok(Value::Null)
}

/// `mob.clear_intent {entity}`: whether it had one.
fn clear_intent(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (l, uuid) = mob(ctx, args)?;
    Ok(ctx.server()?.levels[l].entities.clear_mob_intent(uuid).into())
}

/// `mob.variant {entity, variant}`: makes it that custom mob, or with null
/// its base again.
fn variant(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (l, uuid) = mob(ctx, args)?;
    if !args.has("variant") {
        return Err(wrong("variant", "it must be a custom mob's id, or null for the base"));
    }
    let id = args.opt_str("variant")?;
    let done = ctx.server()?.levels[l].entities.set_mob_variant(uuid, id);
    done.map_err(|e| wrong(if e == VariantError::NoMob { "entity" } else { "variant" }, e))?;
    Ok(Value::Null)
}
