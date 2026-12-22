//! `game`: the world as a whole.

use super::prelude::*;
use crate::rules::{GameRules, RuleValue};

pub static GROUP: Group = Group {
    name: "game",
    ops: &[
        op("info", info).any_time(),
        op("mods", mods).both(),
        op("side", side).both(),
        op("rule", rule),
        op("set_rule", set_rule),
        op("time", time),
        op("set_time", set_time),
        op("weather", weather),
        op("set_weather", set_weather),
        op("difficulty", difficulty),
    ],
};

/// `game.info`: what doesn't change while the world is open. The seed is
/// text, since many languages' JSON numbers can't hold it.
fn info(ctx: &mut Ctx, _: &Args) -> OpResult {
    let w = ctx.world();
    Ok(json!({
        "game": env!("CARGO_PKG_VERSION"),
        "api": crate::mods::limits::API,
        "tick": ctx.tick(),
        "world": w.name,
        "seed": w.seed.to_string(),
        "dedicated": w.dedicated,
        "hardcore": w.hardcore,
    }))
}

/// `game.mods`: the mods running in this world.
fn mods(ctx: &mut Ctx, _: &Args) -> OpResult {
    let list = ctx.mods().iter().map(|m| m.manifest());
    Ok(list.map(|m| json!({"id": m.id, "name": m.name, "version": m.version.to_string()})).collect())
}

/// `game.side`: `server` or `client`, for code that is both halves.
fn side(ctx: &mut Ctx, _: &Args) -> OpResult {
    Ok(match ctx.me.side() {
        crate::mods::Side::Server => "server",
        crate::mods::Side::Client => "client",
    }
    .into())
}

/// `game.rule {name}`: true, false or a number.
fn rule(ctx: &mut Ctx, args: &Args) -> OpResult {
    let name = args.str("name")?;
    match ctx.view()?.rules.get(name).ok_or_else(|| GameRules::unknown(name))? {
        RuleValue::Bool(on) => Ok(on.into()),
        RuleValue::Int(n) => Ok(n.into()),
    }
}

/// `game.set_rule {name, value}`.
fn set_rule(ctx: &mut Ctx, args: &Args) -> OpResult {
    let name = args.str("name")?;
    let value = match args.get("value") {
        Some(Value::Bool(on)) => on.to_string(),
        Some(Value::Number(_)) => args.int("value")?.to_string(),
        _ => return Err("\"value\" must be true, false or a whole number".into()),
    };
    let view = ctx.view()?;
    view.rules.set(name, &value)?;
    view.change(Change::Rules);
    Ok(Value::Null)
}

/// `game.time`: `time` since the day began, whole `day`s and the world's
/// age in ticks.
fn time(ctx: &mut Ctx, _: &Args) -> OpResult {
    let now = ctx.view()?.day_time;
    let server = ctx.server()?;
    let here = server.dimension;
    let age = server.levels.iter().find(|l| l.dimension == here).map_or(0, |l| l.world.maps.game_ticks);
    Ok(json!({"time": now.rem_euclid(24_000), "day": now.div_euclid(24_000), "game_time": age}))
}

/// `game.set_time {time}`: the time of day, today.
fn set_time(ctx: &mut Ctx, args: &Args) -> OpResult {
    let time = i64::from(args.int_in("time", 0, 23_999)?);
    let view = ctx.view()?;
    view.day_time = view.day_time.div_euclid(24_000) * 24_000 + time;
    view.change(Change::DayTime(view.day_time));
    Ok(Value::Null)
}

/// `game.weather`: `clear`, `rain` or `thunder`.
fn weather(ctx: &mut Ctx, _: &Args) -> OpResult {
    let view = ctx.view()?;
    Ok(match (view.raining, view.thundering) {
        (false, _) => "clear",
        (true, false) => "rain",
        (true, true) => "thunder",
    }
    .into())
}

/// `game.set_weather {weather, ticks?}`: for a while, as `/weather` does.
fn set_weather(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (rain, thunder) = match args.str("weather")? {
        "clear" => (false, false),
        "rain" => (true, false),
        "thunder" => (true, true),
        _ => return Err("\"weather\" must be clear, rain or thunder".into()),
    };
    let ticks = args.get("ticks").map(|_| args.int_in("ticks", 1, 1_000_000)).transpose()?;
    let view = ctx.view()?;
    (view.raining, view.thundering) = (rain, thunder);
    view.change(Change::Weather(rain, thunder, ticks));
    Ok(Value::Null)
}

/// `game.difficulty`: `peaceful`, `easy`, `normal` or `hard`.
fn difficulty(ctx: &mut Ctx, _: &Args) -> OpResult {
    Ok(ctx.server()?.difficulty.map(|d| d.name()).into())
}
