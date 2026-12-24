//! `entity`: any entity, players too, by its UUID. The changes are the
//! commands' own (`/summon`, `/teleport`, `/damage`, `/effect`, `/data`,
//! `/attribute`, `/tag`, `/ride`), through [`crate::commands::mod_api`].

use std::cell::RefCell;
use std::collections::HashMap;

use glam::DVec3;

use super::prelude::*;
use super::world::{changed_data, check_place, level_index, new_data, place, shown_data, wants_snbt, wrong};
use crate::agent::command::EffectChange;
use crate::commands::function::identifier;
use crate::commands::{Server, Target, mod_api};
use crate::entity::attributes::{self, Def, Modifier};
use crate::entity::custom::{Summoned, full_id};
use crate::entity::holder::Uuid;
use crate::entity::targets::Key;
use crate::entity::{Entities, tags};
use crate::mods::limits::*;
use crate::mods::{mobs, values};
use crate::simulation::damage::DamageType;
use crate::simulation::effects::{self, Effect};

pub static GROUP: Group = Group {
    name: "entity",
    ops: &[
        op("get", get),
        op("find", find),
        op("summon", summon),
        op("remove", remove),
        op("teleport", teleport),
        op("velocity", velocity),
        op("hurt", hurt),
        op("heal", heal),
        op("data", entity_data),
        op("merge_data", merge_data),
        op("effect", effect),
        op("clear_effect", clear_effect),
        op("attribute", attribute),
        op("set_attribute", set_attribute),
        op("tag", tag),
        op("untag", untag),
        op("ride", ride),
    ],
};

/// What looking at every entity of a level costs.
pub(super) fn scan_fuel(server: &Server, level: usize) -> u64 {
    (server.levels[level].mod_targets().count() + server.players.len()) as u64 * SCAN_FUEL
}

/// The player or loaded entity whose UUID the argument is, in any level.
pub(super) fn target(ctx: &mut Ctx, args: &Args, name: &str) -> Result<Target, OpError> {
    opt_target(ctx, args, name)?.ok_or_else(|| wrong(name, "it must be a player's or an entity's UUID"))
}

/// The same for an argument that may be left out or null.
pub(super) fn opt_target(ctx: &mut Ctx, args: &Args, name: &str) -> Result<Option<Target>, OpError> {
    let Some(v) = args.get(name) else { return Ok(None) };
    let uuid = v.as_str().filter(|id| id.len() == 36 && Uuid::parse(&id.to_ascii_lowercase()).is_some());
    let uuid = uuid.ok_or_else(|| wrong(name, "it must be a player's or an entity's UUID"))?;
    let fuel = values::look_fuel(ctx.server()?);
    ctx.charge(fuel)?;
    let found = values::find_target(ctx.server()?, uuid);
    found.map(Some).ok_or_else(|| wrong(name, "no player and no loaded entity has that UUID"))
}

/// Three numbers of at most [`VELOCITY`] each way.
pub(super) fn velocity_arg(args: &Args, name: &str) -> Result<DVec3, OpError> {
    let v = args.pos(name)?;
    if v.abs().max_element() > VELOCITY {
        return Err(wrong(name, format_args!("each number must be from -{VELOCITY} to {VELOCITY}")));
    }
    Ok(v)
}

/// `[yaw, pitch]` in degrees, as `/teleport` takes it.
fn rotation_arg(args: &Args, name: &str) -> Result<Option<[f64; 2]>, OpError> {
    let Some(v) = args.get(name) else { return Ok(None) };
    let turn = v.as_array().filter(|a| a.len() == 2).and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]));
    match turn {
        Some([yaw, pitch]) if yaw.abs() <= 1e6 && pitch.abs() <= 90.0 => {
            Ok(Some([(yaw + 180.0).rem_euclid(360.0) - 180.0, pitch]))
        }
        _ => Err(wrong(name, "it must be [yaw, pitch] in degrees, the pitch from -90 to 90")),
    }
}

/// How many entities mods may still add to the level player `i` is in.
pub(super) fn room(server: &Server, i: usize) -> usize {
    let level = server.level_of(server.dimension_of(Target::Player(i)));
    level.map_or(0, |l| ENTITIES.saturating_sub(server.levels[l].mod_targets().count()))
}

/// Refuses to add to a level that is full of entities.
pub(super) fn room_for_one(ctx: &mut Ctx, level: usize) -> Result<(), OpError> {
    let level = &mut ctx.server()?.levels[level];
    // Count restored entities before admitting another one. The normal
    // streaming pass can still be due when a mod acts in a new chunk.
    level.entities.load_command_entities(level.world);
    if level.mod_targets().take(ENTITIES).count() >= ENTITIES {
        return Err(format!("the level has {ENTITIES} entities loaded, and mods can add no more").into());
    }
    Ok(())
}

/// The entity's type: `minecraft:zombie`, `minecraft:player`, or a custom
/// mob's own id.
pub(super) fn type_id(server: &Server, t: Target) -> String {
    match custom_id(server, t) {
        Some(id) => id.to_owned(),
        None => full_id(&server.type_of(t)),
    }
}

fn custom_id<'a>(server: &'a Server, t: Target) -> Option<&'a str> {
    match t {
        Target::Entity(l, Key::Mob(i)) => server.levels[l].entities.mobs[i].custom_id(),
        _ => None,
    }
}

/// All `entity.get` tells.
fn record(server: &mut Server, t: Target) -> Value {
    let uuids = |server: &mut Server, list: Vec<Target>| -> Vec<Value> {
        list.into_iter().filter_map(|t| values::target_uuid(server, t)).map(Value::from).collect()
    };
    let uuid = values::target_uuid(server, t);
    let passengers = server.mod_passengers(t);
    let passengers = uuids(server, passengers);
    let vehicle = server.mod_vehicle(t).and_then(|v| values::target_uuid(server, v));
    let at = server.placement(t);
    let (on_ground, age) = match t {
        Target::Player(i) => (Some(server.players[i].session.player.on_ground), None),
        Target::Entity(l, k) => {
            let entities = &server.levels[l].entities;
            (entities.target_on_ground(k), entities.target_age(k))
        }
    };
    let health = server.mod_health(t);
    json!({
        "uuid": uuid,
        "type": type_id(server, t),
        "base": custom_id(server, t).is_some().then(|| full_id(&server.type_of(t))),
        "name": server.name(t),
        "level": values::level_name(server.dimension_of(t)),
        "pos": values::place_json(at.pos),
        "rotation": at.rotation,
        "velocity": server.mod_velocity(t).map(values::place_json),
        "health": health.map(|h| h.0),
        "max_health": health.map(|h| h.1),
        "on_ground": on_ground,
        "tags": server.tags(t).iter().collect::<Vec<_>>(),
        "age": age,
        "passengers": passengers,
        "vehicle": vehicle,
    })
}

/// What [`record`] costs: who rides it is found among the level's mobs.
fn record_fuel(server: &Server, t: Target) -> u64 {
    let mobs = match t {
        Target::Player(_) => 0,
        Target::Entity(l, _) => server.levels[l].entities.mobs.len() as u64,
    };
    RECORD_FUEL + mobs * RIDER_FUEL
}

/// `entity.get {entity}`: what there is to know about it.
fn get(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    let fuel = record_fuel(ctx.server()?, t);
    ctx.charge(fuel)?;
    Ok(record(ctx.server()?, t))
}

/// What `entity.find` is told to look for.
enum Kind {
    /// A type without `minecraft:`, or a custom mob's id.
    Id(String),
    Tag(String),
}

fn read_kinds(args: &Args) -> Result<Vec<Kind>, OpError> {
    let list = match args.get("type") {
        None => return Ok(Vec::new()),
        Some(Value::String(one)) => vec![one.as_str()],
        Some(_) => args.strs("type")?,
    };
    if list.is_empty() || list.len() > FIND_TYPES {
        return Err(wrong("type", format_args!("it can list 1 to {FIND_TYPES} types")));
    }
    let read = |text: &str| {
        let shown = || text.chars().take(64).collect::<String>();
        let (tag, id) = text.strip_prefix('#').map_or((false, text), |id| (true, id));
        let id = identifier(id).ok_or_else(|| wrong("type", format_args!("{:?} is no id", shown())))?;
        let id = id.strip_prefix("minecraft:").unwrap_or(&id);
        match tag {
            true if mod_api::knows_type_tag(id) => Ok(Kind::Tag(id.to_owned())),
            true => Err(wrong("type", format_args!("there is no entity type tag {:?}", shown()))),
            false if Entities::knows_type(id) || mobs::find(id).is_some() => Ok(Kind::Id(id.to_owned())),
            false => Err(wrong("type", format_args!("there is no entity type {:?}", shown()))),
        }
    };
    list.into_iter().map(read).collect()
}

/// `entity.find {level, type?, tag?, from?, to?, center?, radius?, limit?,
/// sort?}`: the living players and loaded entities that fit, each as
/// `entity.get` tells of it.
fn find(ctx: &mut Ctx, args: &Args) -> OpResult {
    let level = args.level("level")?;
    let kinds = read_kinds(args)?;
    let tag = args.opt_str("tag")?;
    let corners = match (args.get("from"), args.get("to")) {
        (None, None) => None,
        _ => {
            let (a, b) = (args.pos("from")?, args.pos("to")?);
            Some((a.min(b), a.max(b)))
        }
    };
    let center = args.get("center").map(|_| args.pos("center")).transpose()?;
    let radius = args.get("radius").map(|_| args.num("radius")).transpose()?;
    if radius.is_some_and(|r| r < 0.0) {
        return Err(wrong("radius", "it must be 0 or more"));
    }
    if radius.is_some() && center.is_none() {
        return Err(wrong("center", "it must be there when \"radius\" is"));
    }
    let limit = args.int_or("limit", 1, FOUND_ENTITIES, 64)? as usize;
    let order = match (args.opt_str("sort")?, center) {
        (None, None) | (Some("none"), _) => None,
        (None, Some(_)) => Some(true),
        (Some(_), None) => return Err(wrong("center", "it must be there to sort by distance")),
        (Some("nearest"), _) => Some(true),
        (Some("furthest"), _) => Some(false),
        _ => return Err(wrong("sort", "it must be nearest, furthest or none")),
    };
    let l = level_index(ctx, level)?;
    let fuel = scan_fuel(ctx.server()?, l);
    ctx.charge(fuel)?;

    let server = ctx.server()?;
    // Each type there is tested once: a tag takes long to look through.
    let tested = RefCell::new(HashMap::new());
    let is_kind = |t: Target| {
        let kind = server.type_of(t);
        let own = custom_id(server, t);
        let test = || {
            kinds.iter().any(|k| match k {
                Kind::Id(id) => *id == kind || own == Some(id),
                Kind::Tag(tag) => mod_api::in_type_tag(tag, &kind),
            })
        };
        *tested.borrow_mut().entry(own.unwrap_or(&kind).to_owned()).or_insert_with(test)
    };
    let fits = |t: &Target| {
        let at = server.placement(*t);
        server.exists(*t)
            && server.alive(*t)
            && corners.is_none_or(|(min, max)| at.aabb.0.cmple(max).all() && at.aabb.1.cmpge(min).all())
            && radius.is_none_or(|r| center.is_some_and(|c| c.distance_squared(at.pos) <= r * r))
            && tag.is_none_or(|tag| server.tags(*t).has(tag))
            && (kinds.is_empty() || is_kind(*t))
    };
    let players = (0..server.players.len()).map(Target::Player).filter(|&t| server.in_level(t, level));
    let others = server.levels[l].mod_targets().map(|k| Target::Entity(l, k));
    let mut found: Vec<Target> =
        players.chain(others).filter(fits).take(if order.is_some() { usize::MAX } else { limit }).collect();
    if let (Some(nearest), Some(center)) = (order, center) {
        let mut by: Vec<(f64, Target)> =
            found.iter().map(|&t| (server.placement(t).pos.distance_squared(center), t)).collect();
        by.sort_by(|a, b| if nearest { a.0.total_cmp(&b.0) } else { b.0.total_cmp(&a.0) });
        found = by.into_iter().map(|(_, t)| t).take(limit).collect();
    }
    let fuel: u64 = found.iter().map(|&t| record_fuel(server, t)).sum();
    let tests = tested.borrow().len() * kinds.len();
    ctx.charge(fuel + tests as u64 * TEST_FUEL)?;
    let server = ctx.server()?;
    Ok(found.into_iter().map(|t| record(server, t)).collect())
}

/// `entity.summon {level, pos, type, data?, rotation?}`: the new mob's UUID,
/// or null for lightning.
fn summon(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(SUMMON_FUEL)?;
    let kind = args.str("type")?;
    let unknown = || wrong("type", format_args!("{:?} is no mob's id", kind.chars().take(64).collect::<String>()));
    let id = identifier(kind).ok_or_else(unknown)?;
    let id = id.strip_prefix("minecraft:").unwrap_or(&id);
    let mob = match Summoned::from_id(id) {
        None if id != "lightning_bolt" => return Err(unknown()),
        mob => mob,
    };
    let rotation = rotation_arg(args, "rotation")?;
    let data = args.get("data").map(|v| new_data(ctx, "data", v)).transpose()?;
    let (l, pos) = place(ctx, args, "pos")?;
    room_for_one(ctx, l)?;
    let server = ctx.server()?;
    let new = server.mod_summon(l, pos, mob, data.as_ref(), rotation)?;
    Ok(new.and_then(|t| values::target_uuid(server, t)).into())
}

/// `entity.remove {entity}`: it leaves the level without dying.
fn remove(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let fuel = record_fuel(ctx.server()?, t);
    ctx.charge(fuel)?;
    match t {
        Target::Player(_) => Err(wrong("entity", "a player can't be removed")),
        Target::Entity(_, Key::Dragon) => Err(wrong("entity", "the ender dragon can't be removed")),
        _ => {
            ctx.server()?.mod_remove(t);
            Ok(Value::Null)
        }
    }
}

/// `entity.teleport {entity, pos, level?, rotation?}`.
fn teleport(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let pos = args.pos("pos")?;
    let rotation = rotation_arg(args, "rotation")?;
    let to = match args.get("level") {
        Some(_) => args.level("level")?,
        None => ctx.server()?.dimension_of(t),
    };
    // A player's chunks load where they go, as with /teleport.
    if let Target::Entity(l, _) = t {
        let server = ctx.server()?;
        if server.levels[l].dimension != to {
            return Err(wrong("level", "only a player can be sent to another level"));
        }
        check_place(server.levels[l].world, "pos", pos)?;
    }
    ctx.server()?.mod_teleport(t, to, pos, rotation).map_err(|e| wrong("pos", e))?;
    Ok(Value::Null)
}

/// `entity.velocity {entity, velocity?, add?}`: its velocity, after setting
/// or adding to it.
fn velocity(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let none = || wrong("entity", "that kind of entity has no velocity");
    let old = ctx.server()?.mod_velocity(t).ok_or_else(none)?;
    let new = match (args.get("velocity"), args.get("add")) {
        (None, None) => return Ok(values::place_json(old)),
        (Some(_), Some(_)) => return Err("give either \"velocity\" or \"add\", not both".into()),
        (Some(_), None) => velocity_arg(args, "velocity")?,
        (None, Some(_)) => {
            let most = DVec3::splat(VELOCITY);
            (old + velocity_arg(args, "add")?).clamp(-most, most)
        }
    };
    if !ctx.server()?.mod_set_velocity(t, new) {
        return Err(none());
    }
    Ok(values::place_json(new))
}

/// An amount of health.
fn amount(args: &Args) -> Result<f32, OpError> {
    let n = args.num("amount")?;
    if !(0.0..=HEALTH).contains(&n) {
        return Err(wrong("amount", format_args!("it must be from 0 to {HEALTH}")));
    }
    Ok(n as f32)
}

/// `entity.hurt {entity, amount, type?, by?}`: whether it took any damage.
fn hurt(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let amount = amount(args)?;
    let kind = args.opt_str("type")?.unwrap_or("minecraft:generic");
    let kind = DamageType::from_id(kind).ok_or_else(|| wrong("type", "there is no such damage type"))?;
    let by = opt_target(ctx, args, "by")?;
    Ok(ctx.server()?.mod_hurt(t, amount, kind, by).into())
}

/// `entity.heal {entity, amount}`: its health now.
fn heal(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let amount = amount(args)?;
    let health = ctx.server()?.mod_heal(t, amount);
    Ok(health.ok_or_else(|| wrong("entity", "only a living player or mob can be healed"))?.into())
}

/// `entity.data {entity, as?}`: its NBT.
fn entity_data(ctx: &mut Ctx, args: &Args) -> OpResult {
    let snbt = wants_snbt(args)?;
    let t = target(ctx, args, "entity")?;
    ctx.charge(DATA_BASE_FUEL)?;
    let found = ctx.server()?.mod_entity_data(t);
    shown_data(ctx, "entity", found, snbt)
}

/// `entity.merge_data {entity, data}`: whether anything changed.
fn merge_data(ctx: &mut Ctx, args: &Args) -> OpResult {
    let change = args.get("data").ok_or_else(|| wrong("data", "it must be an object or SNBT text"))?;
    let t = target(ctx, args, "entity")?;
    let Target::Entity(l, _) = t else {
        return Err(wrong("entity", "a player's data can't be changed"));
    };
    // Read before, written, and read again to tell what changed.
    ctx.charge(3 * DATA_BASE_FUEL)?;
    let old = ctx.server()?.mod_entity_data(t);
    let Some(new) = changed_data(ctx, &old, change)? else { return Ok(false.into()) };
    if new.get("Pos") != old.get("Pos") {
        let pos = new.vec3("Pos").ok_or_else(|| wrong("data", "its Pos must be three numbers"))?;
        check_place(ctx.server()?.levels[l].world, "data", DVec3::from_array(pos))?;
    }
    let changed = ctx.server()?.mod_set_entity_data(t, &old, new).map_err(|e| wrong("data", e))?;
    Ok(changed.into())
}

/// Refuses what no effect can be on.
fn check_living(ctx: &mut Ctx, t: Target) -> Result<(), OpError> {
    match t {
        Target::Player(_) | Target::Entity(_, Key::Mob(_)) if ctx.server()?.alive(t) => Ok(()),
        _ => Err(wrong("entity", "only a living player or mob can have effects")),
    }
}

fn effect_arg(args: &Args) -> Result<Effect, OpError> {
    let id = args.str("effect")?;
    let effect = Effect::from_id(id.strip_prefix("minecraft:").unwrap_or(id));
    effect.ok_or_else(|| wrong("effect", "there is no such effect"))
}

/// `entity.effect {entity, effect, ticks?, infinite?, amplifier?,
/// particles?}`: whether it took.
fn effect(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let effect = effect_arg(args)?;
    let ticks = args.int_or("ticks", 1, 20_000_000, effect.command_duration_ticks(None) as i32)? as u32;
    let ticks = if args.bool_or("infinite", false)? { effects::INFINITE } else { ticks };
    let amplifier = args.int_or("amplifier", 0, 255, 0)? as u8;
    let particles = args.bool_or("particles", true)?;
    check_living(ctx, t)?;
    Ok(ctx.server()?.mod_effect(t, EffectChange::Give(effect, ticks, amplifier, particles)).into())
}

/// `entity.clear_effect {entity, effect?}`: whether it had it, or any.
fn clear_effect(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let effect = args.get("effect").map(|_| effect_arg(args)).transpose()?;
    check_living(ctx, t)?;
    Ok(ctx.server()?.mod_effect(t, EffectChange::Clear(effect)).into())
}

fn attribute_arg(args: &Args) -> Result<&'static Def, OpError> {
    attributes::by_id(args.str("attribute")?).ok_or_else(|| wrong("attribute", "there is no such attribute"))
}

fn show_attribute(server: &Server, t: Target, d: &'static Def) -> OpResult {
    let missing = || wrong("entity", format_args!("it has no attribute minecraft:{}", d.id));
    let a = server.mod_attribute(t, d).ok_or_else(missing)?;
    let modifiers = server.mod_attributes(t).map_or(&[][..], |a| a.modifiers(d.id)).iter();
    let modifiers: Vec<Value> = modifiers
        .map(|m| json!({"id": m.id, "amount": m.amount, "operation": attributes::operation_name(m.operation)}))
        .collect();
    Ok(json!({"value": a.value, "base": a.base, "default": a.default, "modifiers": modifiers}))
}

/// `entity.attribute {entity, attribute}`.
fn attribute(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let d = attribute_arg(args)?;
    show_attribute(ctx.server()?, t, d)
}

/// `entity.set_attribute {entity, attribute, base?, reset?, remove?, add?}`:
/// what `entity.attribute` tells afterwards.
fn set_attribute(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    let d = attribute_arg(args)?;
    let base = args.get("base").map(|_| args.num("base")).transpose()?;
    if base.is_some_and(|b| b.abs() > ATTRIBUTE_BASE) {
        return Err(wrong("base", format_args!("it must be from -{ATTRIBUTE_BASE} to {ATTRIBUTE_BASE}")));
    }
    let reset = args.bool_or("reset", false)?;
    if reset && base.is_some() {
        return Err("give either \"base\" or \"reset\", not both".into());
    }
    let remove = args.opt_str("remove")?.map(|id| modifier_id("remove", id)).transpose()?;
    let add = args.get("add").map(read_modifier).transpose()?;
    let held = ctx.server()?.mod_attributes(t).map_or(0, |a| a.modifiers(d.id).len());
    ctx.charge(held as u64 * MODIFIER_FUEL)?;
    let server = ctx.server()?;
    show_attribute(server, t, d)?;
    let held = server.mod_attributes(t).map_or(&[][..], |a| a.modifiers(d.id));
    let gone = |id: &str| remove.as_deref() == Some(id) || add.as_ref().is_some_and(|m| m.id == id);
    if add.is_some() && held.iter().filter(|m| !gone(&m.id)).count() >= MODIFIERS {
        return Err(wrong("add", format_args!("the attribute has {MODIFIERS} modifiers already")));
    }
    if base.is_some() || reset || remove.is_some() || add.is_some() {
        server.mod_change_attributes(t, |a| {
            if let Some(base) = base {
                a.set_base(d, base);
            }
            if reset {
                a.reset_base(d);
            }
            if let Some(id) = &remove {
                a.remove_modifier(d, id);
            }
            if let Some(m) = add {
                // `AttributeInstance.addOrReplacePermanentModifier`.
                a.remove_modifier(d, &m.id);
                a.add_modifier(d, m);
            }
        });
    }
    show_attribute(server, t, d)
}

fn modifier_id(name: &str, id: &str) -> Result<String, OpError> {
    let read = identifier(id).filter(|id| id.len() <= MODIFIER_ID_CHARS && !id.ends_with(':'));
    read.ok_or_else(|| wrong(name, "a modifier needs an id such as my_mod:boost"))
}

fn read_modifier(v: &Value) -> Result<Modifier, OpError> {
    let (id, amount, operation) = (&v["id"], &v["amount"], &v["operation"]);
    let id = modifier_id("add", id.as_str().unwrap_or(":"))?;
    let amount = amount.as_f64().filter(|n| n.abs() <= ATTRIBUTE_AMOUNT).ok_or_else(|| {
        wrong("add", format_args!("its \"amount\" must be a number from -{ATTRIBUTE_AMOUNT} to {ATTRIBUTE_AMOUNT}"))
    })?;
    let operation = operation.as_str().and_then(attributes::operation_from).ok_or_else(|| {
        wrong("add", "its \"operation\" must be add_value, add_multiplied_base or add_multiplied_total")
    })?;
    Ok(Modifier { id, amount, operation })
}

fn tag_arg(args: &Args) -> Result<&str, OpError> {
    let tag = args.str("tag")?;
    if tag.len() > TAG_CHARS || !tags::valid(tag) {
        let of = "letters, digits, _, -, . and +";
        return Err(wrong("tag", format_args!("it must be 1 to {TAG_CHARS} characters of {of}")));
    }
    Ok(tag)
}

/// What making a set of about these tags costs.
fn tags_fuel(has: tags::Tags) -> u64 {
    has.iter().map(|t| TAG_FUEL + t.len() as u64 * TAG_BYTE_FUEL).sum()
}

/// `entity.tag {entity, tag}`: whether the tag is new.
fn tag(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    let tag = tag_arg(args)?;
    let has = ctx.server()?.tags(t);
    ctx.charge(ENTITY_FUEL + tags_fuel(has))?;
    if has.has(tag) {
        return Ok(false.into());
    }
    if has.len() >= tags::MAX {
        return Err(wrong("entity", format_args!("it has {} tags already", tags::MAX)));
    }
    values::room()?;
    let tags = ctx.server()?.mod_tags(t).ok_or_else(|| wrong("entity", "it can't have tags"))?;
    Ok(tags.add(tag).into())
}

/// `entity.untag {entity, tag}`: whether it had the tag.
fn untag(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    let tag = tag_arg(args)?;
    let has = ctx.server()?.tags(t);
    ctx.charge(ENTITY_FUEL + tags_fuel(has))?;
    if !has.has(tag) {
        return Ok(false.into());
    }
    // What is left is another set of tags to keep.
    values::room()?;
    Ok(ctx.server()?.mod_tags(t).is_some_and(|tags| tags.remove(tag)).into())
}

/// `entity.ride {entity, vehicle}`: gets on, or with null gets off; whether
/// that changed anything.
fn ride(ctx: &mut Ctx, args: &Args) -> OpResult {
    let t = target(ctx, args, "entity")?;
    ctx.charge(ENTITY_FUEL)?;
    if !args.has("vehicle") {
        return Err(wrong("vehicle", "it must be an entity's UUID, or null to get off"));
    }
    let Some(vehicle) = opt_target(ctx, args, "vehicle")? else {
        return Ok(ctx.server()?.mod_dismount(t).into());
    };
    let stack = riders(ctx, t)? + carriers(ctx, vehicle)?;
    if stack > RIDERS {
        return Err(wrong("vehicle", format_args!("no more than {RIDERS} can ride on each other")));
    }
    ctx.server()?.mod_mount(t, vehicle).map_err(|e| wrong("vehicle", e))?;
    Ok(true.into())
}

/// `t` and everything that rides on it, counted up to one over the most.
fn riders(ctx: &mut Ctx, t: Target) -> Result<usize, OpError> {
    let (mut all, mut next) = (vec![t], 0);
    while let Some(&t) = all.get(next).filter(|_| all.len() <= RIDERS) {
        let fuel = record_fuel(ctx.server()?, t);
        ctx.charge(fuel)?;
        all.extend(ctx.server()?.mod_passengers(t));
        next += 1;
    }
    Ok(all.len())
}

/// `t` and everything it rides on, counted likewise.
fn carriers(ctx: &mut Ctx, t: Target) -> Result<usize, OpError> {
    let (mut under, mut count) = (t, 1);
    while count <= RIDERS {
        let fuel = record_fuel(ctx.server()?, under);
        ctx.charge(fuel)?;
        match ctx.server()?.mod_vehicle(under) {
            Some(v) => under = v,
            None => break,
        }
        count += 1;
    }
    Ok(count)
}
