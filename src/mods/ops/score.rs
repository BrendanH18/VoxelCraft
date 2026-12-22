//! `score`: the world's scoreboard, changed by the code behind
//! `/scoreboard`, so what is displayed, saved and sent to guests follows.

use super::people;
use super::prelude::*;
use crate::commands::scoreboard::{Holders, ScoreCmd};
use crate::commands::text;
use crate::entity::holder::Uuid;
use crate::mods::{limits, values};
use crate::scoreboard::{Criterion, DisplaySlot};

pub static GROUP: Group = Group {
    name: "score",
    ops: &[op("get", get), op("set", set), op("add", add), op("objective", objective), op("display", display)],
};

const FUEL: u64 = 6_000;

/// `score.get {objective, holder}`: the score, or null without one.
fn get(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (holder, objective) = named(ctx, args)?;
    Ok(json!(ctx.server()?.board().score(&holder, &objective).map(|s| s.value)))
}

/// `score.set {objective, holder, value}`: the value.
fn set(ctx: &mut Ctx, args: &Args) -> OpResult {
    let value = args.int("value")?;
    change(ctx, args, |holder, objective| ScoreCmd::Set(holder, objective, value))
}

/// `score.add {objective, holder, value}`: the new score. One that isn't
/// there is 0 first.
fn add(ctx: &mut Ctx, args: &Args) -> OpResult {
    let value = args.int("value")?;
    change(ctx, args, |holder, objective| ScoreCmd::Add(holder, objective, value))
}

fn change(ctx: &mut Ctx, args: &Args, to: impl FnOnce(Holders, String) -> ScoreCmd) -> OpResult {
    let (holder, objective) = named(ctx, args)?;
    if ctx.server()?.board().score(&holder, &objective).is_none() {
        // Counting them looks at each holder.
        let board = ctx.server()?.board();
        let (holders, scores) = board.counts();
        let new = board.scores_of(&holder).is_empty();
        ctx.charge(20 * holders as u64)?;
        if scores >= limits::SCORES || (new && holders >= limits::SCORE_HOLDERS) {
            return Err("the scoreboard has too many scores".into());
        }
    }
    run(ctx, &to(Holders::Name(holder), objective))
}

/// `score.objective {action, name?, criterion?, title?}`: `create` and
/// `remove` say whether anything changed, `list` gives them all.
fn objective(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(FUEL)?;
    let action = args.str("action")?;
    if action == "list" {
        let list = ctx.server()?.board().objectives();
        let list: Vec<Value> = list
            .iter()
            .map(|o| {
                json!({
                    "name": o.name,
                    "criterion": o.criterion.name(),
                    "title": crate::text::to_json(&o.display_name),
                    "display": o.render.name(),
                })
            })
            .collect();
        ctx.charge(1_000 * list.len() as u64)?;
        return Ok(Value::Array(list));
    }
    let name = objective_name(args, "name")?.to_owned();
    let exists = ctx.server()?.board().objective(&name).is_some();
    match action {
        "create" => {
            let criterion = args.opt_str("criterion")?.unwrap_or("dummy");
            let criterion =
                Criterion::from_name(criterion).ok_or_else(|| format!("there is no criterion \"{criterion}\""))?;
            let title = match args.get("title") {
                None => None,
                Some(title) if title.to_string().len() > limits::SCORE_TITLE_BYTES => {
                    return Err(format!("\"title\" is longer than {} bytes", limits::SCORE_TITLE_BYTES).into());
                }
                Some(title) => {
                    let title = text::from_value(title, &[], 0).map_err(|e| format!("\"title\" is wrong: {e}"))?;
                    Some(text::unresolved(&title))
                }
            };
            if exists {
                return Ok(json!(false));
            }
            if ctx.server()?.board().objectives().len() >= limits::SCORE_OBJECTIVES {
                return Err("there are too many objectives".into());
            }
            run(ctx, &ScoreCmd::ObjectivesAdd(name, criterion, title))?;
            Ok(json!(true))
        }
        "remove" if !exists => Ok(json!(false)),
        "remove" => {
            let (holders, _) = ctx.server()?.board().counts();
            ctx.charge(200 * holders as u64)?;
            run(ctx, &ScoreCmd::ObjectivesRemove(name))?;
            Ok(json!(true))
        }
        _ => Err("\"action\" must be create, remove or list".into()),
    }
}

/// `score.display {slot, objective?}`: shows an objective there, or nothing;
/// whether that changed it.
fn display(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(FUEL)?;
    let slot = args.str("slot")?;
    let slot = DisplaySlot::from_name(slot).ok_or_else(|| {
        let slot: String = slot.chars().take(64).collect();
        format!("there is no slot \"{slot}\"; there are list, sidebar, below_name and sidebar.team.<color>")
    })?;
    let objective = args.get("objective").map(|_| objective_name(args, "objective")).transpose()?.map(str::to_owned);
    let server = ctx.server()?;
    if let Some(name) = &objective {
        known(server, name)?;
    }
    if server.board().display(slot).map(|o| o.name.as_str()) == objective.as_deref() {
        return Ok(json!(false));
    }
    run(ctx, &ScoreCmd::SetDisplay(slot, objective))?;
    Ok(json!(true))
}

/// Runs what `/scoreboard` would; what it says goes nowhere.
fn run(ctx: &mut Ctx, cmd: &ScoreCmd) -> OpResult {
    let spawn = ctx.view()?.spawn;
    let server = ctx.server()?;
    let source = server.mod_source(None, spawn);
    Ok(json!(server.aside(|server| server.score_command(&source, cmd))?))
}

/// The arguments `holder` and `objective`, as the scoreboard has them.
fn named(ctx: &mut Ctx, args: &Args) -> Result<(String, String), OpError> {
    ctx.charge(FUEL)?;
    let objective = objective_name(args, "objective")?.to_owned();
    known(ctx.server()?, &objective)?;
    let name = args.str("holder")?;
    if let Some(uuid) = Uuid::parse(&name.to_ascii_lowercase()) {
        if let Some(i) = people::online(ctx, name)? {
            return Ok((ctx.server()?.players[i].name.clone(), objective));
        }
        let fuel = values::look_fuel(ctx.server()?);
        ctx.charge(fuel)?;
        let server = ctx.server()?;
        if let Some(entity) = values::find_target(server, name) {
            let name = values::target_uuid(server, entity).ok_or("that entity can't have a score")?;
            return Ok((name, objective));
        }
        // An entity that isn't loaded is there by its UUID.
        let holders = server.board().holders();
        ctx.charge(100 * holders.len() as u64)?;
        let id = uuid.to_string();
        if holders.contains(&id) {
            return Ok((id, objective));
        }
        // A player who isn't online is there by name, and each name has to
        // be made into its UUID to compare them.
        let names: Vec<String> = holders.into_iter().filter(|name| player_name(name)).collect();
        if names.len() > limits::SCORE_NAMES_TRIED {
            return Err(
                "nobody online has that UUID, and the scoreboard has too many names to find whose it is: give the name"
                    .into(),
            );
        }
        ctx.charge(5_000 * names.len() as u64)?;
        let known = names.into_iter().find(|name| same(uuid, name));
        return Ok((known.ok_or("no player, loaded entity or score has that UUID")?, objective));
    }
    let good = !name.starts_with('@') && name != "*" && !name.contains(|c: char| c.is_whitespace() || c.is_control());
    if !good || !(1..=limits::SCORE_NAME_CHARS).contains(&name.chars().count()) {
        let most = limits::SCORE_NAME_CHARS;
        return Err(format!(
            "\"holder\" must be a UUID or a name of at most {most} characters, without spaces and not a selector"
        )
        .into());
    }
    // `/scoreboard` takes an online player's name in any case.
    let player = if name.starts_with('#') { None } else { people::online(ctx, name)? };
    let name = match player {
        Some(i) => ctx.server()?.players[i].name.clone(),
        None => name.to_owned(),
    };
    Ok((name, objective))
}

/// Whether a player could be called that.
fn player_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Whether `uuid` is the player's who is called `name`.
fn same(uuid: Uuid, name: &str) -> bool {
    Uuid::parse(&crate::commands::offline_uuid(name)) == Some(uuid)
}

fn known(server: &crate::commands::Server, objective: &str) -> Result<(), OpError> {
    match server.board().objective(objective) {
        Some(_) => Ok(()),
        None => Err(format!("there is no objective \"{objective}\"").into()),
    }
}

/// An objective's name, with the letters `/scoreboard` takes.
fn objective_name<'a>(args: &'a Args, key: &str) -> Result<&'a str, OpError> {
    let name = args.str(key)?;
    let good = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+');
    if name.is_empty() || name.len() > limits::SCORE_NAME_CHARS || !name.chars().all(good) {
        let most = limits::SCORE_NAME_CHARS;
        return Err(format!("\"{key}\" must be 1 to {most} letters, digits, _, -, . and +").into());
    }
    Ok(name)
}
