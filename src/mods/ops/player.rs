//! `player`: the players in the game, what they have and what they read.
//!
//! What a command does too is the command's own code
//! ([`crate::commands::players`]). A command tells the operators; these say
//! nothing, and the mod does with [`message`] if it wants to.
//!
//! A dead player can be looked up, sent text, kicked and have its game
//! mode, advancements and spawn point changed. What changes the body or the
//! inventory is refused until it respawns, since death takes both. A player
//! between levels can do everything but have items put on the ground.

use super::people::{self, Kind};
use super::prelude::*;
use crate::advancement;
use crate::agent::command::{XpChange, java_rotation};
use crate::commands::players::{player_slot_name, player_slots, read_item_test};
use crate::commands::{Output, Server, Target, TitleChange};
use crate::inventory::Stack;
use crate::mods::limits;
use crate::mods::values::{level_name, place_json, player_uuid, pos_json, room};
use crate::rules::GameMode;
use crate::text::Text;
use crate::world::terrain::Dimension;

pub static GROUP: Group = Group {
    name: "player",
    ops: &[
        op("list", list),
        op("get", get),
        op("message", message),
        op("actionbar", actionbar),
        op("title", title),
        op("give", give),
        op("take", take),
        op("inventory", inventory),
        op("set_slot", set_slot),
        op("game_mode", game_mode),
        op("experience", experience),
        op("hunger", hunger),
        op("advancement", advancement),
        op("spawn_point", spawn_point),
        op("kick", kick),
    ],
};

/// What `player.list` and `player.get` both say.
fn short(ctx: &mut Ctx, i: usize) -> Result<serde_json::Map<String, Value>, OpError> {
    let person = people::person(ctx, i)?;
    let server = ctx.server()?;
    let session = &*server.players[i].session;
    let v = json!({
        "player": player_uuid(&person.name),
        "name": person.name,
        "kind": person.kind.name(),
        "permission": person.permission,
        "level": level_name(server.dimension_of(Target::Player(i))),
        "in_level": people::in_level(server, i),
        "pos": place_json(session.player.pos),
        "health": session.vitals.health,
        "dead": session.vitals.is_dead(),
        "game_mode": session.mode.name(),
    });
    match v {
        Value::Object(o) => Ok(o),
        _ => unreachable!("an object literal"),
    }
}

/// `player.list`: every player in the game.
fn list(ctx: &mut Ctx, _: &Args) -> OpResult {
    let n = ctx.server()?.players.len();
    ctx.charge(6 * limits::PLAYER_FUEL * n as u64)?;
    (0..n).map(|i| short(ctx, i).map(Value::Object)).collect::<Result<Vec<_>, _>>().map(Value::Array)
}

fn experience_json(server: &Server, i: usize) -> Value {
    let xp = &server.players[i].session.vitals.xp;
    json!({"level": xp.level, "points": xp.points, "progress": xp.progress(), "total": xp.total})
}

/// `player.get {player}`.
fn get(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    ctx.charge(10 * limits::PLAYER_FUEL)?;
    let mut out = short(ctx, i)?;
    let server = ctx.server()?;
    let (selected, session) = (server.players[i].selected, &*server.players[i].session);
    let (player, vitals) = (&session.player, &session.vitals);
    let (yaw, pitch) = java_rotation(player.yaw, player.pitch);
    let more = json!({
        "rotation": [yaw, pitch],
        "max_health": vitals.max_health(),
        "food": vitals.hunger.food,
        "saturation": vitals.hunger.saturation,
        "experience": experience_json(server, i),
        "selected": selected,
        "sneaking": player.sneaking,
        "sprinting": player.sprinting,
        "flying": player.flying,
        "on_ground": player.on_ground,
    });
    let held = (session.inventory.get(selected), session.inventory.offhand);
    if let Value::Object(more) = more {
        out.extend(more);
    }
    let mut size = 0;
    out.insert("main_hand".into(), people::item_json(ctx, held.0.as_ref(), &mut size)?);
    out.insert("off_hand".into(), people::item_json(ctx, held.1.as_ref(), &mut size)?);
    Ok(Value::Object(out))
}

/// The players among `to` who have a screen to read on.
fn readers(ctx: &mut Ctx, to: Vec<usize>) -> Result<Vec<usize>, OpError> {
    let mut out = Vec::with_capacity(to.len());
    for i in to {
        if people::person(ctx, i)?.kind.has_screen() {
            out.push(i);
        }
    }
    Ok(out)
}

/// `player.message {player | players | all, text}`: a line of chat.
fn message(ctx: &mut Ctx, args: &Args) -> OpResult {
    let to = people::some(ctx, args, true)?;
    let to = readers(ctx, to)?;
    let texts = people::texts(ctx, args, "text", &to, limits::TEXT_BYTES)?;
    people::send(ctx, &to, texts.longest())?;
    // The host and split-screen players read one chat: the same line is
    // there once.
    let mut shared: Vec<&Text> = Vec::new();
    for (n, &i) in to.iter().enumerate() {
        let text = texts.get(n);
        if matches!(people::person(ctx, i)?.kind, Kind::Host | Kind::Seat) {
            if shared.contains(&text) {
                continue;
            }
            shared.push(text);
        }
        let server = ctx.server()?;
        let id = server.players[i].session.id;
        server.outputs.push(Output::ChatText(id, text.clone()));
    }
    Ok(to.len().into())
}

/// `player.actionbar {player | players | all, text}`.
fn actionbar(ctx: &mut Ctx, args: &Args) -> OpResult {
    let to = people::some(ctx, args, true)?;
    let to = readers(ctx, to)?;
    let texts = people::texts(ctx, args, "text", &to, limits::TITLE_BYTES)?;
    people::send(ctx, &to, texts.longest())?;
    let server = ctx.server()?;
    for (n, &i) in to.iter().enumerate() {
        let id = server.players[i].session.id;
        server.outputs.push(Output::Title(id, TitleChange::ActionBar(texts.get(n).clone())));
    }
    Ok(to.len().into())
}

/// `player.title {player | players | all, title?, subtitle?, times?, clear?,
/// reset?}`: `/title`, all at once and in the order that shows them.
fn title(ctx: &mut Ctx, args: &Args) -> OpResult {
    let to = people::some(ctx, args, true)?;
    let to = readers(ctx, to)?;
    let read = |ctx: &mut Ctx, name| match args.get(name) {
        Some(_) => people::texts(ctx, args, name, &to, limits::TITLE_BYTES).map(Some),
        None => Ok(None),
    };
    let subtitle = read(ctx, "subtitle")?;
    let title = read(ctx, "title")?;
    let times = match args.get("times") {
        None => None,
        Some(Value::Array(a)) if a.len() == 3 => {
            let ticks = |v: &Value| v.as_u64().filter(|n| *n <= 1_000_000).map(|n| n as i32);
            let all: Option<Vec<i32>> = a.iter().map(ticks).collect();
            let all = all.ok_or("\"times\" must be three whole numbers of ticks, 0 to 1000000")?;
            Some([all[0], all[1], all[2]])
        }
        Some(_) => return Err("\"times\" must be a list of three: fade in, stay and fade out".into()),
    };
    let (reset, clear) = (args.bool_or("reset", false)?, args.bool_or("clear", false)?);
    if !(reset || clear || times.is_some() || subtitle.is_some() || title.is_some()) {
        return Err("give at least one of \"title\", \"subtitle\", \"times\", \"clear\" and \"reset\"".into());
    }
    let bytes = [&title, &subtitle].into_iter().flatten().map(people::Texts::longest).sum::<usize>() + 64;
    people::send(ctx, &to, bytes)?;
    let server = ctx.server()?;
    for (n, &i) in to.iter().enumerate() {
        let id = server.players[i].session.id;
        // A title starts to show when it comes, so it is the last.
        let changes = [
            reset.then_some(TitleChange::Reset),
            clear.then_some(TitleChange::Clear),
            times.map(TitleChange::Times),
            subtitle.as_ref().map(|t| TitleChange::Subtitle(t.get(n).clone())),
            title.as_ref().map(|t| TitleChange::Title(t.get(n).clone())),
        ];
        server.outputs.extend(changes.into_iter().flatten().map(|c| Output::Title(id, c)));
    }
    Ok(to.len().into())
}

/// `player.give {player, item, count?, drop?}`: `/give`. `count` replaces
/// the item's own, up to 100 stacks. No more is dropped than the level has
/// room for, as with `world.drop_item`.
fn give(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    people::alive(ctx, i)?;
    let stack = people::item(ctx, &args.value("item"))?.ok_or("\"item\" is empty")?;
    let size = i32::from(stack.max());
    let count = args.int_or("count", 1, 100 * size, i32::from(stack.count))?;
    let drop = args.bool_or("drop", false)?;
    let stacks = (count as u64).div_ceil(size as u64);
    // Each stack is a copy, as `/give` makes them.
    let copy = crate::commands::run::stack_work(&stack) * limits::COMMAND_WORK_FUEL;
    ctx.charge(stacks * (500 + copy + if drop { limits::DROP_FUEL } else { 0 }))?;
    let server = ctx.server()?;
    let mut over = server.add_items(i, stack, count);
    let sum = |stacks: &[Stack]| stacks.iter().map(|s| i32::from(s.count)).sum::<i32>();
    let over_all = sum(&over);
    let room = if drop && people::in_level(server, i) { super::entity::room(server, i) } else { 0 };
    over.truncate(room);
    let dropped = sum(&over);
    let dropped = if dropped > 0 && server.scatter_at(i, over) { dropped } else { 0 };
    Ok(json!({"given": count - over_all, "dropped": dropped, "left": over_all - dropped}))
}

/// `player.take {player, item, count?, all?, whole?}`: `/clear`. The item is
/// text as `/clear` takes it, or an object that has to match in everything
/// but its count.
fn take(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    people::alive(ctx, i)?;
    let wanted = args.get("item").ok_or("\"item\" must be an item")?;
    let (test, exact) = match wanted {
        Value::String(text) if text.len() > limits::TEXT_BYTES => return Err("\"item\" is too long".into()),
        Value::String(text) => {
            ctx.charge(limits::ITEM_FUEL + 50 * text.len() as u64)?;
            room()?;
            (Some(read_item_test(text)?), None)
        }
        v => (None, Some(people::item(ctx, v)?.ok_or("\"item\" is empty")?)),
    };
    let matches = |s: &Stack| match (&test, &exact) {
        (Some(test), _) => test.matches(s),
        (None, Some(item)) => s.stacks_with(item),
        (None, None) => false,
    };
    let all = args.bool_or("all", false)?;
    let count = args.int_or("count", 0, limits::TAKE, exact.map_or(1, |s| i32::from(s.count)))?;
    let whole = args.bool_or("whole", false)?;
    // An id or a tag is looked up for each of 42 slots.
    ctx.charge(100_000)?;
    let server = ctx.server()?;
    let there = server.take_items(i, matches, Some(0));
    let most = match all {
        true => there,
        false if whole && there < count => 0,
        false => count.min(there),
    };
    let taken = if most > 0 { server.take_items(i, matches, Some(most)) } else { 0 };
    Ok(json!({"taken": taken, "left": there - taken}))
}

/// The slots `player.inventory` lists unless it is asked for others.
const SLOTS: [&str; 5] = ["hotbar.*", "inventory.*", "armor.*", "weapon.offhand", "player.cursor"];

/// `player.inventory {player, slots?}`: each slot's item by Java's name for
/// the slot. `slots` names them, ranges (`hotbar.*`, `enderchest.*`)
/// included.
fn inventory(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    let asked = args.strs("slots")?;
    if asked.len() > limits::TARGETS {
        return Err(format!("\"slots\" can name {} at most", limits::TARGETS).into());
    }
    let names = if args.get("slots").is_none() { &SLOTS[..] } else { &asked[..] };
    ctx.charge(1_000 * names.len() as u64)?;
    let mut wanted = std::collections::BTreeSet::new();
    for name in names {
        wanted.extend(player_slots(name).ok_or_else(|| no_slot(name))?);
    }
    let mut out = serde_json::Map::new();
    let mut size = 0;
    for slot in wanted {
        ctx.charge(200)?;
        let Some(stack) = ctx.server()?.player_slot(i, slot) else { continue };
        let Some(name) = player_slot_name(slot) else { continue };
        size += name.len() + 4;
        out.insert(name, people::item_json(ctx, stack.as_ref(), &mut size)?);
    }
    Ok(Value::Object(out))
}

fn no_slot(name: &str) -> OpError {
    let name: String = name.chars().take(64).collect();
    format!("a player has no slot \"{name}\"").into()
}

/// `player.set_slot {player, slot, item}`: `/item replace`. Returns the item
/// that was there, which is the mod's now.
fn set_slot(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    people::alive(ctx, i)?;
    let name = args.str("slot")?;
    ctx.charge(1_000)?;
    let slots = player_slots(name).ok_or_else(|| no_slot(name))?;
    let [slot] = slots[..] else { return Err(format!("\"{name}\" is more than one slot").into()) };
    if args.0.get("item").is_none() {
        return Err("\"item\" must be an item, or null to empty the slot".into());
    }
    let stack = people::item(ctx, &args.value("item"))?;
    let before = ctx.server()?.player_slot(i, slot).ok_or_else(|| no_slot(name))?;
    // What was there has to reach the mod, so its cost comes first.
    let before_json = people::item_json(ctx, before.as_ref(), &mut 0)?;
    if !ctx.server()?.set_player_slot(i, slot, stack) {
        return Err(format!("that item can't be worn in {name}").into());
    }
    Ok(before_json)
}

/// `player.game_mode {player, mode?}`: `/gamemode`, or what it is.
fn game_mode(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    let mode = match args.opt_str("mode")? {
        None => None,
        Some(name) => {
            let known = GameMode::ALL.into_iter().find(|m| m.name() == name);
            Some(known.ok_or("\"mode\" must be survival, creative, adventure or spectator")?)
        }
    };
    let server = ctx.server()?;
    if let Some(mode) = mode {
        server.change_mode(i, mode);
    }
    Ok(server.players[i].session.mode.name().into())
}

/// `player.experience {player, points? | levels?, set?}`: `/experience`, or
/// what they have.
fn experience(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    let set = args.bool_or("set", false)?;
    let least = if set { 0 } else { i32::MIN };
    let change = match (args.get("points").is_some(), args.get("levels").is_some()) {
        (true, true) => return Err("give \"points\" or \"levels\", not both".into()),
        (false, false) => None,
        (points, levels) => {
            let amount = args.int_in(if points { "points" } else { "levels" }, least, i32::MAX)?;
            Some(XpChange { set, amount: amount.into(), levels })
        }
    };
    if let Some(change) = change {
        people::alive(ctx, i)?;
        // Many points go through every level on the way.
        ctx.charge(500_000)?;
        let server = ctx.server()?;
        if !server.change_xp(i, change) {
            return Err("\"points\" is more than the player's level has room for".into());
        }
    }
    Ok(experience_json(ctx.server()?, i))
}

/// `player.hunger {player, food?, saturation?, exhaustion?}`: sets what is
/// given, and returns all three.
fn hunger(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    let read = |name: &str, most: f64| match args.get(name) {
        None => Ok(None),
        Some(_) => match args.num(name)? {
            n if (0.0..=most).contains(&n) => Ok(Some(n as f32)),
            _ => Err(OpError::Message(format!("\"{name}\" must be a number from 0 to {most}"))),
        },
    };
    let food = args.get("food").map(|_| args.int_in("food", 0, 20)).transpose()?;
    let (saturation, exhaustion) = (read("saturation", 20.0)?, read("exhaustion", 4.0)?);
    if food.is_some() || saturation.is_some() || exhaustion.is_some() {
        people::alive(ctx, i)?;
    }
    let hunger = &mut ctx.server()?.players[i].session.vitals.hunger;
    hunger.food = food.map_or(hunger.food, |n| n as f32);
    // `FoodData.eat`: never more than the food.
    hunger.saturation = saturation.unwrap_or(hunger.saturation).min(hunger.food);
    hunger.exhaustion = exhaustion.unwrap_or(hunger.exhaustion);
    Ok(json!({"food": hunger.food, "saturation": hunger.saturation, "exhaustion": hunger.exhaustion}))
}

/// `player.advancement {player, advancement, grant?, criterion?}`:
/// `/advancement`: true grants, false revokes, and without it nothing
/// changes.
fn advancement(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    let key = args.str("advancement")?;
    let short = |s: &str| s.chars().take(64).collect::<String>();
    let id = advancement::by_key(key).ok_or_else(|| format!("there is no advancement \"{}\"", short(key)))?;
    let criterion = args.opt_str("criterion")?;
    let entry = advancement::get(id);
    if let Some(name) = criterion.filter(|name| !entry.criteria.iter().any(|c| c.name == *name)) {
        return Err(format!("the advancement {} has no criterion \"{}\"", short(key), short(name)).into());
    }
    let grant = args.get("grant").map(|_| args.bool_or("grant", false)).transpose()?;
    // Its rewards may be recipes; a function or loot waits for the tick.
    let (fixed, each) = if grant.is_some() { (55_000, 5_000) } else { (5_000, 1_000) };
    ctx.charge(fixed + each * entry.criteria.len() as u64)?;
    let server = ctx.server()?;
    let changed = grant.is_some_and(|grant| server.change_advancement(i, grant, id, criterion));
    if changed {
        server.players[i].session.reward_advancements();
    }
    let progress = &server.players[i].session.advancements;
    let criteria: serde_json::Map<String, Value> =
        entry.criteria.iter().map(|c| (c.name.clone(), progress.has(id, &c.name).into())).collect();
    Ok(json!({"done": progress.is_done(id), "changed": changed, "criteria": criteria}))
}

/// `player.spawn_point {player, level?, pos?, yaw?, pitch?, clear?}`: where they
/// respawn: `/spawnpoint`, or what it is. Null is the world's spawn.
fn spawn_point(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    if args.bool_or("clear", false)? {
        if args.get("pos").is_some() {
            return Err("give \"pos\" or \"clear\", not both".into());
        }
        ctx.server()?.players[i].session.clear_spawn();
    } else if args.get("pos").is_some() {
        // Existing mods set Overworld points unless they opt into a level.
        let level = if args.get("level").is_some() { args.level("level")? } else { Dimension::Overworld };
        let pos = args.block_pos("pos")?;
        if !level.contains_y(pos.y) || !crate::session::spawnable(pos) {
            return Err("\"pos\" is outside the world".into());
        }
        let angle = |name: &str, most: f64| match args.num_or(name, 0.0)? {
            n if n.abs() <= most => Ok(n as f32),
            _ => Err(OpError::Message(format!("\"{name}\" must be a number from -{most} to {most}"))),
        };
        let angle = [angle("yaw", 180.0)?, angle("pitch", 90.0)?];
        ctx.server()?.players[i].session.set_spawn_point(level, pos, angle);
    }
    let s = &*ctx.server()?.players[i].session;
    let (kind, pos) = match (s.spawn_anchor, s.spawn_bed, s.spawn_point) {
        (Some(p), ..) => ("anchor", p),
        (_, Some(p), _) => ("bed", p),
        (.., Some(p)) => ("point", p),
        _ => return Ok(Value::Null),
    };
    let [yaw, pitch] = s.spawn_angle;
    let level = s.personal_spawn_dimension().map(level_name).or_else(|| s.saved_spawn_dimension());
    Ok(json!({"kind": kind, "level": level, "pos": pos_json(pos), "yaw": yaw, "pitch": pitch}))
}

/// `player.kick {player, reason?}`: `/kick`, for a player over the network.
/// They leave once this batch of events is done.
fn kick(ctx: &mut Ctx, args: &Args) -> OpResult {
    let i = people::one(ctx, args)?;
    let person = people::person(ctx, i)?;
    match person.kind {
        Kind::Guest => {}
        Kind::Host => return Err(format!("{} is the host and can't be kicked", person.name).into()),
        Kind::Seat => {
            return Err(format!("{} plays at the host's computer and can't be kicked", person.name).into());
        }
        Kind::Agent => return Err(format!("{} is an agent and can't be kicked", person.name).into()),
    }
    let reason = match args.get("reason") {
        None => "Kicked by an operator".to_owned(),
        Some(_) => {
            let texts = people::texts(ctx, args, "reason", &[i], limits::TEXT_BYTES)?;
            texts.get(0).words().into_owned()
        }
    };
    if reason.len() > limits::REASON_BYTES {
        return Err(format!("\"reason\" is longer than {} bytes", limits::REASON_BYTES).into());
    }
    ctx.charge(limits::SCREEN_FUEL)?;
    let kicks = &mut ctx.view()?.kicks;
    if !kicks.iter().any(|(name, _)| *name == person.name) {
        kicks.push((person.name, reason));
    }
    Ok(Value::Null)
}
