//! `world`: the blocks of a level, its light and biomes, and what can happen
//! in it. The changes are the commands' own (`/setblock`, `/fill`, `/data`,
//! `/loot spawn`), through [`crate::commands::mod_api`].

use glam::{DVec3, IVec3};

use super::prelude::*;
use crate::commands::blocks::Answer;
use crate::commands::mod_api::{self, FillMode, Heightmap, NEVER, Write};
use crate::commands::{Blast, Output, Target, block_nbt};
use crate::inventory::Stack;
use crate::mods::limits::*;
use crate::mods::{data, values};
use crate::nbt::Compound;
use crate::world::World;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::terrain::Dimension;

pub static GROUP: Group = Group {
    name: "world",
    ops: &[
        op("block", block),
        op("set_block", set_block),
        op("fill", fill),
        op("state_id", state_id).any_time(),
        op("block_data", block_data),
        op("set_block_data", set_block_data),
        op("biome", biome),
        op("light", light),
        op("height", height),
        op("is_loaded", is_loaded),
        op("raycast", raycast),
        op("explode", explode),
        op("drop_item", drop_item),
        op("find_blocks", find_blocks),
    ],
};

/// How far from the middle of a level blocks go (`Level.MAX_LEVEL_SIZE`).
const EDGE: u32 = 30_000_000;

/// An error about the argument `name`.
pub(super) fn wrong(name: &str, why: impl std::fmt::Display) -> OpError {
    OpError::Message(format!("\"{name}\": {why}"))
}

/// A loaded level's place among the server's.
pub(super) fn level_index(ctx: &mut Ctx, level: Dimension) -> Result<usize, OpError> {
    ctx.level(level)?;
    ctx.server()?.level_of(level).ok_or_else(|| "that level isn't loaded".into())
}

/// The level and the block that the arguments `level` and `name` give, once
/// the block can be read and changed.
fn cell(ctx: &mut Ctx, args: &Args, name: &str) -> Result<(usize, IVec3), OpError> {
    let (level, p) = (args.level("level")?, args.block_pos(name)?);
    let l = level_index(ctx, level)?;
    check_cell(ctx.server()?.levels[l].world, name, p)?;
    Ok((l, p))
}

fn check_cell(world: &World, name: &str, p: IVec3) -> Result<(), OpError> {
    if p.x.unsigned_abs().max(p.z.unsigned_abs()) > EDGE {
        return Err(wrong(name, "that is outside the world"));
    }
    if !world.contains_y(p.y) {
        let (least, most) = (world.min_y(), world.max_y() - 1);
        return Err(wrong(name, format_args!("that is outside the world, which goes from y {least} to {most}")));
    }
    if !world.is_loaded(p) {
        return Err(wrong(name, "that place isn't loaded"));
    }
    Ok(())
}

/// The level and the place the arguments give, once the chunk it is in is
/// loaded. It may be over or under the blocks, as an entity may.
pub(super) fn place(ctx: &mut Ctx, args: &Args, name: &str) -> Result<(usize, DVec3), OpError> {
    let (level, pos) = (args.level("level")?, args.pos(name)?);
    let l = level_index(ctx, level)?;
    check_place(ctx.server()?.levels[l].world, name, pos)?;
    Ok((l, pos))
}

pub(super) fn check_place(world: &World, name: &str, pos: DVec3) -> Result<(), OpError> {
    if pos.x.abs().max(pos.z.abs()) >= f64::from(EDGE) || pos.y.abs() >= 2e7 {
        return Err(wrong(name, "that is outside the world"));
    }
    if !mod_api::is_loaded(world, pos.floor().as_ivec3()) {
        return Err(wrong(name, "that place isn't loaded"));
    }
    Ok(())
}

/// `world.block {level, pos}`: the block there.
fn block(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(BLOCK_READ_FUEL)?;
    let (l, p) = cell(ctx, args, "pos")?;
    let found = ctx.server()?.levels[l].world.get_block(p);
    Ok(values::block_json(found.ok_or_else(|| wrong("pos", "that place isn't loaded"))?))
}

/// `world.state_id {block}`: the number `block_get` and `block_set` use for
/// a block state while the game runs.
fn state_id(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(BLOCK_READ_FUEL)?;
    Ok(values::read_block(&args.value("block")).map_err(|e| wrong("block", e))?.0.into())
}

/// `world.set_block {level, pos, block, mode?, data?}`: whether anything
/// changed.
fn set_block(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(PLACE_FUEL)?;
    let block = values::read_block(&args.value("block")).map_err(|e| wrong("block", e))?;
    let write = match args.opt_str("mode")?.unwrap_or("replace") {
        "replace" => Write { mode: FillMode::Replace, strict: false },
        "destroy" => Write { mode: FillMode::Destroy, strict: false },
        "keep" => Write { mode: FillMode::Keep, strict: false },
        "strict" => Write { mode: FillMode::Replace, strict: true },
        _ => return Err(wrong("mode", "it must be replace, destroy, keep or strict")),
    };
    let data = match args.get("data") {
        None => None,
        Some(_) if !mod_api::takes_data(block) => return Err(wrong("data", "that block keeps none")),
        Some(v) => Some(new_data(ctx, "data", v)?),
    };
    let (l, p) = cell(ctx, args, "pos")?;
    if matches!(write.mode, FillMode::Destroy) {
        ctx.charge(DESTROY_FUEL)?;
    }
    let server = ctx.server()?;
    // Written strictly, its light waits for the tick, as a fill's does.
    if !write.strict {
        server.levels[l].world.settle_light();
    }
    let before = server.levels[l].world.light_visits();
    let changed = server.mod_set_block(l, p, block, data.as_ref(), write);
    let light = server.levels[l].world.light_visits() - before;
    ctx.charge(light * LIGHT_CELL_FUEL)?;
    Ok(changed?.into())
}

/// Reads data for something new and charges for making it.
pub(super) fn new_data(ctx: &mut Ctx, name: &str, v: &Value) -> Result<Compound, OpError> {
    values::room()?;
    ctx.charge(text_fuel(v))?;
    let data = data::read(v).map_err(|e| wrong(name, e))?;
    ctx.charge(writable(name, data.weight())? * (DATA_FUEL + DATA_WRITE_FUEL))?;
    Ok(data)
}

/// How much data there is, if a mod may write as much.
fn writable(name: &str, weight: u64) -> Result<u64, OpError> {
    if weight > DATA_WRITTEN {
        return Err(wrong(name, format_args!("that is {weight} tags of data, and {DATA_WRITTEN} is the most")));
    }
    Ok(weight)
}

/// The stack that the argument `name` is, and charges for making it: its
/// components are data like any other.
pub(super) fn item_arg(ctx: &mut Ctx, args: &Args, name: &str) -> Result<Option<Stack>, OpError> {
    let item = args.value(name);
    ctx.charge(writable(name, values::weight(&item))? * (DATA_FUEL + DATA_WRITE_FUEL))?;
    values::read_item(&item).map_err(|e| wrong(name, e))
}

/// `data` as the arguments ask for it, or an error when it is too much, and
/// what making it cost.
pub(super) fn shown_data(ctx: &mut Ctx, name: &str, data: Compound, snbt: bool) -> OpResult {
    let weight = data.weight();
    ctx.charge(weight.min(DATA_READ) * DATA_FUEL)?;
    if weight > DATA_READ {
        return Err(wrong(name, format_args!("it has {weight} tags of data, and {DATA_READ} is the most to read")));
    }
    Ok(data::show(data, snbt))
}

/// Reads a change to `old`, which was just made and will be again to tell
/// what changed, and charges for that and for writing it. None when it
/// changes nothing.
pub(super) fn changed_data(ctx: &mut Ctx, old: &Compound, v: &Value) -> Result<Option<Compound>, OpError> {
    let weight = old.weight();
    ctx.charge(2 * weight.min(DATA_WRITTEN) * DATA_FUEL)?;
    if weight > DATA_WRITTEN {
        return Err(format!("it has {weight} tags of data, and only {DATA_WRITTEN} can be changed").into());
    }
    values::room()?;
    ctx.charge(text_fuel(v))?;
    let new = data::merged(old, v).map_err(|e| wrong("data", e))?;
    let weight = writable("data", new.weight())?;
    ctx.charge(weight * DATA_FUEL)?;
    if new == *old {
        return Ok(None);
    }
    ctx.charge(weight * DATA_WRITE_FUEL)?;
    Ok(Some(new))
}

/// SNBT is read again after the request was.
fn text_fuel(v: &Value) -> u64 {
    v.as_str().map_or(0, |t| t.len() as u64 * SNBT_FUEL)
}

/// `"as"`: JSON or SNBT text.
pub(super) fn wants_snbt(args: &Args) -> Result<bool, OpError> {
    match args.opt_str("as")?.unwrap_or("json") {
        "json" => Ok(false),
        "snbt" => Ok(true),
        _ => Err(wrong("as", "it must be json or snbt")),
    }
}

/// `world.fill {level, from, to, block, mode?, filter?}`: how many blocks
/// changed.
fn fill(ctx: &mut Ctx, args: &Args) -> OpResult {
    let block = values::read_block(&args.value("block")).map_err(|e| wrong("block", e))?;
    let filter = args.get("filter").map(values::read_block_test).transpose().map_err(|e| wrong("filter", e))?;
    let (mode, strict) = match args.opt_str("mode")?.unwrap_or("replace") {
        "replace" => (FillMode::Replace, false),
        "destroy" => (FillMode::Destroy, false),
        "hollow" => (FillMode::Hollow, false),
        "keep" if filter.is_some() => return Err(wrong("filter", "it can't be used with the mode keep")),
        "keep" => (FillMode::Keep, false),
        "outline" => (FillMode::Outline, false),
        "strict" => (FillMode::Replace, true),
        _ => return Err(wrong("mode", "it must be replace, destroy, hollow, keep, outline or strict")),
    };
    let (most, each) = match mode {
        FillMode::Destroy => (DESTROY_BLOCKS, DESTROY_FUEL),
        _ if strict => (FILL_BLOCKS, STRICT_FUEL),
        _ => (FILL_BLOCKS, FILL_FUEL),
    };
    let rule = i64::from(ctx.server()?.rules.int("max_block_modifications"));
    let (l, a, b, volume) = cuboid(ctx, args, rule.min(most))?;
    ctx.charge(volume * (each + if filter.is_some() { FILTER_FUEL } else { 0 }))?;
    let count = ctx.server()?.mod_fill(l, [a, b], block, filter.as_ref(), Write { mode, strict })?;
    Ok(count.into())
}

/// The box between the arguments `from` and `to`, of at most `most` blocks
/// that are all loaded: its level, its two corners and its blocks.
fn cuboid(ctx: &mut Ctx, args: &Args, most: i64) -> Result<(usize, IVec3, IVec3, u64), OpError> {
    let (from, to) = (args.block_pos("from")?, args.block_pos("to")?);
    // Three sides of up to 2^32 don't fit an i64 together.
    let sides = (from.as_i64vec3() - to.as_i64vec3()).abs() + 1;
    let volume = sides.x.saturating_mul(sides.y).saturating_mul(sides.z);
    if volume > most {
        return Err(format!("\"from\" and \"to\" are {volume} blocks apart in all, and {most} is the most").into());
    }
    let (l, _) = cell(ctx, args, "from")?;
    cell(ctx, args, "to")?;
    // Its corners are at most `most` blocks apart, so these are few chunks.
    ctx.charge(volume as u64)?;
    if !mod_api::box_loaded(ctx.server()?.levels[l].world, from, to) {
        return Err("a part of the box from \"from\" to \"to\" isn't loaded".into());
    }
    Ok((l, from.min(to), from.max(to), volume as u64))
}

/// `world.block_data {level, pos, as?}`: the block entity's NBT, or null.
fn block_data(ctx: &mut Ctx, args: &Args) -> OpResult {
    let snbt = wants_snbt(args)?;
    let (l, p) = cell(ctx, args, "pos")?;
    // A container's stacks are made into NBT first and weighed after.
    ctx.charge(DATA_BASE_FUEL)?;
    match block_nbt::block_data(ctx.server()?.levels[l].world, p) {
        Some(found) => shown_data(ctx, "pos", found, snbt),
        None => Ok(Value::Null),
    }
}

/// `world.set_block_data {level, pos, data}`: whether anything changed.
fn set_block_data(ctx: &mut Ctx, args: &Args) -> OpResult {
    let change = args.get("data").ok_or_else(|| wrong("data", "it must be an object or SNBT text"))?;
    let (l, p) = cell(ctx, args, "pos")?;
    // Read before, written, and read again to tell what changed.
    ctx.charge(3 * DATA_BASE_FUEL)?;
    let old = block_nbt::block_data(ctx.server()?.levels[l].world, p);
    let old = old.ok_or_else(|| wrong("pos", "the block there keeps no data"))?;
    let Some(new) = changed_data(ctx, &old, change)? else { return Ok(false.into()) };
    let changed = ctx.server()?.mod_set_block_data(l, p, &old, new).map_err(|e| wrong("data", e))?;
    Ok(changed.into())
}

/// `world.biome {level, pos}`: the biome's id.
fn biome(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(BIOME_FUEL)?;
    let (l, p) = cell(ctx, args, "pos")?;
    let name = ctx.server()?.levels[l].world.biome_name_at(p);
    Ok(crate::entity::custom::full_id(name).into())
}

/// `world.light {level, pos}`: the block light, the sky light, and the
/// brighter of the two at this time of day.
fn light(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(LIGHT_FUEL)?;
    let (l, p) = cell(ctx, args, "pos")?;
    let world = &ctx.server()?.levels[l].world;
    Ok(json!({
        "block": world.block_light(p),
        "sky": world.sky_light(p),
        "now": world.raw_brightness(p, world.sky_darken()),
    }))
}

/// `world.height {level, x, z, map?}`: the y above the highest block.
fn height(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (level, x, z) = (args.level("level")?, args.int("x")?, args.int("z")?);
    let map = match args.opt_str("map")?.unwrap_or("motion_blocking") {
        "world_surface" => Heightmap::WorldSurface,
        "motion_blocking" => Heightmap::MotionBlocking,
        "motion_blocking_no_leaves" => Heightmap::MotionBlockingNoLeaves,
        "ocean_floor" => Heightmap::OceanFloor,
        _ => {
            let maps = "world_surface, motion_blocking, motion_blocking_no_leaves or ocean_floor";
            return Err(wrong("map", format_args!("it must be {maps}")));
        }
    };
    for (name, v) in [("x", x), ("z", z)] {
        if v.unsigned_abs() > EDGE {
            return Err(wrong(name, "that is outside the world"));
        }
    }
    ctx.charge(HEIGHT_FUEL)?;
    let world = &ctx.level(level)?.world;
    if !world.column_loaded(x, z) {
        return Err("the column at \"x\" and \"z\" isn't loaded".into());
    }
    Ok(mod_api::column_top(world, map, IVec3::new(x, 0, z)).into())
}

/// `world.is_loaded {level, pos}`: whether the block can be read and changed.
fn is_loaded(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(BLOCK_GET_FUEL)?;
    let (level, p) = (args.level("level")?, args.block_pos("pos")?);
    let world = ctx.server()?.levels.iter().find(|l| l.dimension == level);
    Ok(world.is_some_and(|l| check_cell(l.world, "pos", p).is_ok()).into())
}

/// `world.raycast {level, from, direction, distance?, fluids?, entities?,
/// ignore?}`: the first thing a ray meets, or null.
fn raycast(ctx: &mut Ctx, args: &Args) -> OpResult {
    let direction = args.pos("direction")?;
    // Scaled first, since the square of a tiny one is zero.
    let most = direction.abs().max_element();
    if most == 0.0 {
        return Err(wrong("direction", "it can't be [0, 0, 0]"));
    }
    let dir = (direction / most).normalize();
    let distance = args.num_or("distance", 64.0)?;
    if !(0.0..=RAY_LENGTH).contains(&distance) {
        return Err(wrong("distance", format_args!("it must be from 0 to {RAY_LENGTH}")));
    }
    let (fluids, entities) = (args.bool_or("fluids", false)?, args.bool_or("entities", false)?);
    let ignore = args.strs("ignore")?;
    if ignore.len() > RAY_IGNORED {
        return Err(wrong("ignore", format_args!("it can name at most {RAY_IGNORED} entities")));
    }
    let (l, from) = place(ctx, args, "from")?;
    ctx.charge(RAY_FUEL + (distance * RAY_BLOCK_FUEL as f64) as u64)?;
    let world = &ctx.server()?.levels[l].world;
    let hit = if fluids { world.raycast_fluids(from, dir, distance) } else { world.raycast_hit(from, dir, distance) };
    let reach = hit.as_ref().map_or(distance, |h| h.point.distance(from));
    if !loaded_along(world, from, dir, reach) {
        return Err("the ray leaves the loaded chunks before it meets anything".into());
    }
    if entities {
        let server = ctx.server()?;
        let fuel = super::entity::scan_fuel(server, l) + ignore.len() as u64 * super::entity::look_fuel(server);
        ctx.charge(fuel)?;
        let server = ctx.server()?;
        let ignored: Vec<Target> = ignore.iter().filter_map(|id| values::find_target(server, id)).collect();
        let level = server.levels[l].dimension;
        let players = (0..server.players.len()).map(Target::Player).filter(|&t| server.in_level(t, level));
        let others = server.levels[l].entities.targets().map(|k| Target::Entity(l, k));
        let nearest = players
            .chain(others)
            .filter(|t| server.exists(*t) && server.mod_can_be_hit(*t) && !ignored.contains(t))
            .filter_map(|t| {
                let (min, max) = server.placement(t).aabb;
                crate::physics::ray_aabb(from, dir, min, max).filter(|d| *d <= reach).map(|d| (d, t))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((distance, t)) = nearest {
            let (id, point) = (values::target_uuid(server, t), values::place_json(from + dir * distance));
            let kind = super::entity::type_id(server, t);
            return Ok(json!({"hit": "entity", "entity": id, "type": kind, "point": point, "distance": distance}));
        }
    }
    let Some(hit) = hit else { return Ok(Value::Null) };
    let world = &ctx.server()?.levels[l].world;
    Ok(json!({
        "hit": "block",
        "pos": values::pos_json(hit.cell),
        "block": world.get_block(hit.cell).map(values::block_json),
        "face": face(hit.normal),
        "point": values::place_json(hit.point),
        "distance": reach,
    }))
}

/// Java's name of the side a normal points out of; null when the ray began
/// inside the block.
fn face(normal: IVec3) -> Option<&'static str> {
    const FACES: [(IVec3, &str); 6] = [
        (IVec3::NEG_Y, "down"),
        (IVec3::Y, "up"),
        (IVec3::NEG_Z, "north"),
        (IVec3::Z, "south"),
        (IVec3::NEG_X, "west"),
        (IVec3::X, "east"),
    ];
    FACES.into_iter().find(|(n, _)| *n == normal).map(|(_, name)| name)
}

/// Whether every chunk section a ray passes through is loaded.
fn loaded_along(world: &World, from: DVec3, dir: DVec3, length: f64) -> bool {
    const SIZE: f64 = 16.0;
    let mut section = (from / SIZE).floor();
    // How far along the ray the next section begins, by axis.
    let next = |section: DVec3| {
        let edge = (section + DVec3::select(dir.cmpgt(DVec3::ZERO), DVec3::ONE, DVec3::ZERO)) * SIZE;
        DVec3::select(dir.cmpeq(DVec3::ZERO), DVec3::INFINITY, (edge - from) / dir)
    };
    // It crosses at most one border of each axis every 16 blocks.
    for _ in 0..3 * (length / SIZE) as usize + 4 {
        if !world.is_loaded((section * SIZE).as_ivec3()) {
            return false;
        }
        let t = next(section);
        let axis = if t.x <= t.y && t.x <= t.z {
            0
        } else if t.y <= t.z {
            1
        } else {
            2
        };
        if t[axis] > length {
            return true;
        }
        section[axis] += dir[axis].signum();
    }
    true
}

/// `world.explode {level, pos, power, fire?, break_blocks?, by?}`: goes off
/// once the mods are done with the event.
fn explode(ctx: &mut Ctx, args: &Args) -> OpResult {
    let power = args.num("power")?;
    if !(0.0..=EXPLOSION_POWER).contains(&power) {
        return Err(wrong("power", format_args!("it must be from 0 to {EXPLOSION_POWER}")));
    }
    let (fire, breaks_blocks) = (args.bool_or("fire", false)?, args.bool_or("break_blocks", true)?);
    let (l, pos) = place(ctx, args, "pos")?;
    let by = super::entity::opt_target(ctx, args, "by")?;
    let fuel = super::entity::scan_fuel(ctx.server()?, l);
    ctx.charge(fuel + EXPLODE_FUEL)?;
    if breaks_blocks {
        ctx.charge((power * power * EXPLODE_POWER_FUEL as f64) as u64)?;
    }
    let lines = lines_to_entities(ctx.server()?, l, pos, power);
    ctx.charge((lines * EXPLODE_LINE_FUEL as f64) as u64)?;
    let server = ctx.server()?;
    let by = by.and_then(|by| server.mod_owner(by));
    let level = server.levels[l].dimension;
    server.outputs.push(Output::Explode(Blast { level, pos, power: power as f32, fire, breaks_blocks, by }));
    Ok(Value::Null)
}

/// How many blocks long the lines are together that a blast is seen by
/// (`ServerExplosion.getSeenPercent`): one to every half block of everything
/// near it.
fn lines_to_entities(server: &crate::commands::Server, l: usize, pos: DVec3, power: f64) -> f64 {
    let level = server.levels[l].dimension;
    let players = (0..server.players.len()).map(Target::Player).filter(|&t| server.in_level(t, level));
    let others = server.levels[l].entities.targets().map(|k| Target::Entity(l, k));
    let near = players.chain(others).map(|t| server.placement(t)).filter(|at| at.pos.distance(pos) <= 2.0 * power);
    near.map(|at| (2.0 * (at.aabb.1 - at.aabb.0) + 2.0).element_product() * at.pos.distance(pos)).sum()
}

/// `world.drop_item {level, pos, item, velocity?, pickup_delay?}`: the new
/// item entity's UUID.
fn drop_item(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(DROP_FUEL)?;
    let item = item_arg(ctx, args, "item")?.ok_or_else(|| wrong("item", "there is nothing to drop"))?;
    let velocity = args.get("velocity").map(|_| super::entity::velocity_arg(args, "velocity")).transpose()?;
    let delay = args.int_or("pickup_delay", 0, NEVER, 10)?;
    let (l, pos) = place(ctx, args, "pos")?;
    super::entity::room_for_one(ctx, l)?;
    let server = ctx.server()?;
    let t = server.mod_drop(l, pos, item, velocity, delay);
    Ok(values::target_uuid(server, t).into())
}

/// `world.find_blocks {level, from, to, block, limit?}`: where the blocks
/// are, from the lowest z, then the lowest y, then the lowest x.
fn find_blocks(ctx: &mut Ctx, args: &Args) -> OpResult {
    let wanted = args.value("block");
    let tests = match &wanted {
        Value::Array(list) if (1..=FIND_KINDS).contains(&list.len()) => list.iter().collect(),
        Value::Array(_) => return Err(wrong("block", format_args!("it can list 1 to {FIND_KINDS} blocks"))),
        one => vec![one],
    };
    let tests = tests.into_iter().map(values::read_block_test).collect::<Result<Vec<_>, _>>();
    let tests = tests.map_err(|e| wrong("block", e))?;
    let limit = args.int_or("limit", 1, FIND_FOUND, 64)? as usize;
    let (l, a, b, volume) = cuboid(ctx, args, FIND_BLOCKS)?;
    ctx.charge(volume * FIND_FUEL)?;
    let rows = (a.z..=b.z).flat_map(|z| (a.y..=b.y).map(move |y| (y, z)));
    let cells = rows.flat_map(|(y, z)| (a.x..=b.x).map(move |x| IVec3::new(x, y, z)));
    // Each state in the box is tested once.
    let mut there = vec![0u32; STATE_CAPACITY];
    let world = &ctx.server()?.levels[l].world;
    for block in cells.clone().filter_map(|p| world.get_block(p)) {
        if let Some(there) = there.get_mut(usize::from(block.0)) {
            *there += 1;
        }
    }
    let states = there.iter().filter(|n| **n > 0).count() as u64;
    ctx.charge(states * tests.len() as u64 * TEST_FUEL)?;
    let mut answers = vec![Answer::No; STATE_CAPACITY];
    let (mut any, mut unsure) = (false, 0);
    for (state, n) in there.iter().enumerate().filter(|(_, n)| **n > 0) {
        for test in &tests {
            match test.answer(Block(state as u16)) {
                Answer::Yes => {
                    answers[state] = Answer::Yes;
                    break;
                }
                Answer::AskNeighbours => answers[state] = Answer::AskNeighbours,
                Answer::No => {}
            }
        }
        any |= answers[state] != Answer::No;
        if answers[state] == Answer::AskNeighbours {
            unsure += u64::from(*n);
        }
    }
    if !any {
        return Ok(json!([]));
    }
    // v1.13 Track 14: what a fence joins is asked of each fence.
    ctx.charge(unsure * tests.len() as u64 * BESIDE_FUEL)?;
    let world = &ctx.server()?.levels[l].world;
    let is_wanted = |p: &IVec3| match world.get_block(*p).and_then(|b| answers.get(usize::from(b.0))) {
        Some(Answer::Yes) => true,
        Some(Answer::AskNeighbours) => tests.iter().any(|t| t.matches_in(world, *p)),
        _ => false,
    };
    Ok(cells.filter(is_wanted).take(limit).map(values::pos_json).collect())
}
