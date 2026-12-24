//! The operations mods call: one file for each group, and the table of them.
//!
//! # Adding an operation
//!
//! 1. Write a function in the group's file. It gets the [`Ctx`] and the
//!    request's arguments, and returns the reply's value or an error text:
//!
//!    ```ignore
//!    // src/mods/ops/world.rs
//!    use super::prelude::*;
//!
//!    pub static GROUP: Group = Group { name: "world", ops: &[op("height", height)] };
//!
//!    /// `world.height {level, x, z}`: the highest block of a column that stops light.
//!    fn height(ctx: &mut Ctx, args: &Args) -> OpResult {
//!        let (level, x, z) = (args.level("level")?, args.int("x")?, args.int("z")?);
//!        ctx.charge(200)?;
//!        let world = &ctx.level(level)?.world;
//!        Ok(json!(world.surface_height(x, z).ok_or("that place isn't loaded")?))
//!    }
//!    ```
//!
//! 2. A new group is a new file with a `GROUP`: add `pub mod world;` and
//!    `&world::GROUP` to [`GROUPS`] here.
//!
//! An operation needs the whole game unless it says otherwise. The table
//! answers for it where there is none (`vc_init`, before events), so the
//! function may count on [`Ctx::server`]:
//!
//! - [`Op::any_time`] works without the game too, from the mod's own state;
//! - [`Op::client`] is for the client half, which never has the game;
//! - [`Op::both`] is for either half, with or without the game.
//!
//! Rules: never panic on a request (use [`Args`]' getters and checked
//! arithmetic; every number and length comes from the mod); [`Ctx::charge`]
//! before the work, in proportion to it; bound what one call can do and
//! return. The game's effects go through `ctx.server()?.outputs`, as a
//! command's do, or [`View::change`]. What a group keeps for a mod goes in
//! `ctx.me.ext`, which is dropped when the mod stops.

pub mod client;
pub mod command;
pub mod dialog;
pub mod effect;
pub mod entity;
pub mod events;
pub mod game;
pub mod hud;
pub mod key;
pub mod menu;
pub mod mob;
pub mod net;
pub mod people;
pub mod player;
pub mod score;
pub mod screen;
pub mod storage;
pub mod timer;
pub mod world;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use serde_json::{Map, Value, json};

use super::runtime::{Env, Me};
use super::{Mod, Side, WorldInfo, limits};
use crate::commands::{LevelRef, Server};
use crate::entity::PlayerId;
use crate::entity::holder::Uuid;
use crate::rules::GameRules;
use crate::session::menus::ModMenus;
use crate::world::terrain::Dimension;

/// What an operation file needs.
pub mod prelude {
    pub use super::{Args, Change, Ctx, Group, OpError, OpResult, op};
    pub use serde_json::{Value, json};
}

/// Every group. Order doesn't matter.
static GROUPS: &[&Group] = &[
    &client::GROUP,
    &command::GROUP,
    &dialog::GROUP,
    &effect::GROUP,
    &entity::GROUP,
    &events::GROUP,
    &game::GROUP,
    &hud::GROUP,
    &key::GROUP,
    &menu::GROUP,
    &mob::GROUP,
    &net::GROUP,
    &player::GROUP,
    &score::GROUP,
    &screen::GROUP,
    &storage::GROUP,
    &timer::GROUP,
    &world::GROUP,
];

pub struct Group {
    /// What comes before the dot.
    pub name: &'static str,
    pub ops: &'static [Op],
}

pub type Run = fn(&mut Ctx, &Args) -> OpResult;
pub type OpResult = Result<Value, OpError>;

pub struct Op {
    pub(super) name: &'static str,
    run: Run,
    needs_game: bool,
    server: bool,
    client: bool,
}

/// An operation of server code that needs the game.
pub const fn op(name: &'static str, run: Run) -> Op {
    Op { name, run, needs_game: true, server: true, client: false }
}

impl Op {
    /// Works in `vc_init` and before events too.
    pub const fn any_time(self) -> Op {
        Op { needs_game: false, ..self }
    }

    /// Only for client code.
    pub const fn client(self) -> Op {
        Op { needs_game: false, server: false, client: true, ..self }
    }

    /// For server and client code, at any time.
    pub const fn both(self) -> Op {
        Op { needs_game: false, server: true, client: true, ..self }
    }
}

/// Why an operation didn't work.
#[derive(Clone, Debug, PartialEq)]
pub enum OpError {
    /// The mod reads this and goes on.
    Message(String),
    /// The mod is stopped ([`Ctx::charge`]).
    OutOfFuel,
}

impl From<String> for OpError {
    fn from(text: String) -> Self {
        OpError::Message(text)
    }
}

impl From<&str> for OpError {
    fn from(text: &str) -> Self {
        OpError::Message(text.to_owned())
    }
}

/// The game, lent to the mods for one batch of events.
pub struct Access<'c, 'g> {
    /// The players, levels, scoreboard and the rest, as commands see them.
    pub server: &'c mut Server<'g>,
    pub view: &'c mut View,
}

impl<'g> Access<'_, 'g> {
    pub(super) fn lend(&mut self) -> Access<'_, 'g> {
        Access { server: &mut *self.server, view: &mut *self.view }
    }
}

/// The part of the game that commands don't see: copied for the batch, and
/// changed by the app once the batch is done.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The world's spawn, where the server's own commands run.
    pub spawn: IVec3,
    /// The time of day in ticks, with the whole days before it.
    pub day_time: i64,
    pub raining: bool,
    pub thundering: bool,
    /// The game rules, with what this batch changed.
    pub rules: GameRules,
    /// The players' games and the mods each runs client code of
    /// ([`net`]).
    pub clients: Arc<Vec<net::Client>>,
    /// What to apply, at most one of each kind ([`View::change`]).
    pub changes: Vec<Change>,
    /// The mods' menus themselves, not a copy: what an operation does to
    /// one is done.
    pub menus: ModMenus,
    /// The players, in the order [`Server`] has them.
    pub people: Vec<people::Person>,
    /// Each player's place in that order by UUID, once an operation has
    /// looked for one ([`people::one`]).
    pub uuids: Option<HashMap<Uuid, usize>>,
    /// The bytes sent to each player in this tick ([`people::send`]).
    pub sent: BTreeMap<PlayerId, usize>,
    /// The mod's dialog each player was shown last, with its number.
    pub dialogs: BTreeMap<PlayerId, (Arc<str>, u32)>,
    /// The names of guests to disconnect once the batch is done, and why.
    pub kicks: Vec<(String, String)>,
}

impl View {
    /// Notes a change, in place of an earlier one of its kind. So however
    /// often a mod asks, there is little to apply.
    pub fn change(&mut self, change: Change) {
        self.changes.retain(|c| std::mem::discriminant(c) != std::mem::discriminant(&change));
        self.changes.push(change);
    }
}

/// What a batch changes outside the players and levels
/// (`Game::apply_mod_changes` in `src/app/mods.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The new [`View::day_time`].
    DayTime(i64),
    /// Rain, thunder and for how many ticks.
    Weather(bool, bool, Option<i32>),
    /// [`View::rules`] are the new rules.
    Rules,
}

/// What an operation works with.
pub struct Ctx<'c, 'g> {
    /// The mod that asks.
    pub me: &'c mut Me,
    /// The game, except in `vc_init`, before events and client code.
    pub game: Option<Access<'c, 'g>>,
    env: &'c Env<'c>,
    fuel: u64,
}

const NO_GAME: &str = "this can't be used in vc_init or in a before event";

impl<'c, 'g> Ctx<'c, 'g> {
    pub(super) fn new(me: &'c mut Me, game: Option<Access<'c, 'g>>, env: &'c Env<'c>, fuel: u64) -> Self {
        Ctx { me, game, env, fuel }
    }

    /// The players, levels and the rest of the game.
    pub fn server(&mut self) -> Result<&mut Server<'g>, OpError> {
        Ok(&mut *self.game.as_mut().ok_or(NO_GAME)?.server)
    }

    pub fn view(&mut self) -> Result<&mut View, OpError> {
        Ok(&mut *self.game.as_mut().ok_or(NO_GAME)?.view)
    }

    /// A loaded level.
    pub fn level(&mut self, level: Dimension) -> Result<&mut LevelRef<'g>, OpError> {
        let server = self.server()?;
        server.prepare_level(level);
        let found = server.levels.iter_mut().find(|l| l.dimension == level);
        found.ok_or_else(|| format!("{} isn't loaded", super::events::level_name(level)).into())
    }

    /// Takes fuel for work about to be done (one unit is about one
    /// interpreted instruction, some nanoseconds). Without enough, the error
    /// stops the mod.
    pub fn charge(&mut self, fuel: u64) -> Result<(), OpError> {
        match self.fuel.checked_sub(fuel) {
            Some(left) => {
                self.fuel = left;
                Ok(())
            }
            None => {
                self.fuel = 0;
                Err(OpError::OutOfFuel)
            }
        }
    }

    pub(super) fn fuel_left(&self) -> u64 {
        self.fuel
    }

    /// Server ticks since the world opened.
    pub fn tick(&self) -> u64 {
        self.env.tick
    }

    /// The world's name, seed and kind.
    pub fn world(&self) -> &'c WorldInfo {
        self.env.world
    }

    /// The mods running in this world, in load order.
    pub fn mods(&self) -> &'c [Arc<Mod>] {
        self.env.mods
    }

    /// Whether this is `vc_init`.
    pub fn starting(&self) -> bool {
        self.env.starting
    }

    /// What client code shares with the window.
    pub fn local(&self) -> &'c client::Local {
        self.env.local
    }
}

/// A request's arguments. Each getter's error names the argument.
#[derive(Debug, Default)]
pub struct Args(Map<String, Value>);

impl Args {
    fn wrong(name: &str, wanted: &str) -> OpError {
        OpError::Message(format!("\"{name}\" must be {wanted}"))
    }

    /// The argument, or `None` when it is missing or null.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|v| !v.is_null())
    }

    /// Whether the argument is there, null or not.
    pub fn has(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// Any JSON; an argument left out is null.
    pub fn value(&self, name: &str) -> Value {
        self.0.get(name).cloned().unwrap_or(Value::Null)
    }

    pub fn str(&self, name: &str) -> Result<&str, OpError> {
        self.opt_str(name)?.ok_or_else(|| Self::wrong(name, "text"))
    }

    pub fn opt_str(&self, name: &str) -> Result<Option<&str>, OpError> {
        self.get(name).map(|v| v.as_str().ok_or_else(|| Self::wrong(name, "text"))).transpose()
    }

    pub fn bool_or(&self, name: &str, default: bool) -> Result<bool, OpError> {
        self.get(name).map_or(Ok(default), |v| v.as_bool().ok_or_else(|| Self::wrong(name, "true or false")))
    }

    /// A whole number that fits an `i32`.
    pub fn int(&self, name: &str) -> Result<i32, OpError> {
        self.get(name).and_then(whole).ok_or_else(|| Self::wrong(name, "a whole number"))
    }

    /// A whole number from `least` to `most`.
    pub fn int_in(&self, name: &str, least: i32, most: i32) -> Result<i32, OpError> {
        let n = self.get(name).and_then(whole).filter(|n| (least..=most).contains(n));
        n.ok_or_else(|| Self::wrong(name, &format!("a whole number from {least} to {most}")))
    }

    /// As [`Args::int_in`], or `default` when it is left out.
    pub fn int_or(&self, name: &str, least: i32, most: i32, default: i32) -> Result<i32, OpError> {
        if self.get(name).is_none() { Ok(default) } else { self.int_in(name, least, most) }
    }

    /// A number that is neither infinite nor too large for an `f32`.
    pub fn num(&self, name: &str) -> Result<f64, OpError> {
        self.get(name).and_then(number).ok_or_else(|| Self::wrong(name, "a number"))
    }

    pub fn num_or(&self, name: &str, default: f64) -> Result<f64, OpError> {
        if self.get(name).is_none() { Ok(default) } else { self.num(name) }
    }

    pub fn list(&self, name: &str) -> Result<&[Value], OpError> {
        self.get(name).and_then(Value::as_array).map(Vec::as_slice).ok_or_else(|| Self::wrong(name, "a list"))
    }

    /// A list of texts, empty when it is left out.
    pub fn strs(&self, name: &str) -> Result<Vec<&str>, OpError> {
        if self.get(name).is_none() {
            return Ok(Vec::new());
        }
        self.list(name)?.iter().map(|v| v.as_str().ok_or_else(|| Self::wrong(name, "a list of texts"))).collect()
    }

    /// `[x, y, z]` in whole blocks.
    pub fn block_pos(&self, name: &str) -> Result<IVec3, OpError> {
        match self.get(name).and_then(Value::as_array).map(|a| a.iter().map(whole).collect::<Vec<_>>()).as_deref() {
            Some([Some(x), Some(y), Some(z)]) => Ok(IVec3::new(*x, *y, *z)),
            _ => Err(Self::wrong(name, "three whole numbers, [x, y, z]")),
        }
    }

    /// `[x, y, z]`, anywhere a player could be.
    pub fn pos(&self, name: &str) -> Result<DVec3, OpError> {
        match self.get(name).and_then(Value::as_array).map(|a| a.iter().map(number).collect::<Vec<_>>()).as_deref() {
            Some([Some(x), Some(y), Some(z)]) if [x, y, z].iter().all(|v| v.abs() <= 3e7) => Ok(DVec3::new(*x, *y, *z)),
            _ => Err(Self::wrong(name, "three numbers, [x, y, z], inside the world")),
        }
    }

    /// A level key in the running world's dimension registry.
    pub fn level(&self, name: &str) -> Result<Dimension, OpError> {
        self.opt_str(name)?.and_then(super::events::level_named).ok_or_else(|| Self::wrong(name, "a level's id"))
    }
}

/// A whole number, also when a language wrote it as `5.0`.
pub(crate) fn whole(v: &Value) -> Option<i32> {
    match v.as_i64() {
        Some(n) => i32::try_from(n).ok(),
        None => v.as_f64().filter(|n| n.fract() == 0.0 && (*n as i32) as f64 == *n).map(|n| n as i32),
    }
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| (*n as f32).is_finite())
}

/// Runs a request (`None`: it was too long) and returns the reply, or
/// [`OpError::OutOfFuel`].
pub(super) fn run(ctx: &mut Ctx, request: Option<&[u8]>) -> Result<Vec<u8>, OpError> {
    let too_long = |what| OpError::Message(format!("the {what} is longer than {} MiB", limits::MESSAGE_BYTES >> 20));
    let result = match request {
        Some(request) => dispatch(ctx, request),
        None => Err(too_long("request")),
    };
    let reply = |result: Result<Value, OpError>| match result {
        Ok(value) => Ok(json!({"ok": value}).to_string().into_bytes()),
        Err(OpError::Message(text)) => Ok(json!({"error": text}).to_string().into_bytes()),
        Err(OpError::OutOfFuel) => Err(OpError::OutOfFuel),
    };
    let bytes = reply(result)?;
    // Also for one that is too long: the work was done.
    ctx.charge(limits::BYTE_FUEL * bytes.len() as u64)?;
    if bytes.len() > limits::MESSAGE_BYTES { reply(Err(too_long("reply"))) } else { Ok(bytes) }
}

fn dispatch(ctx: &mut Ctx, request: &[u8]) -> OpResult {
    let mut args = match serde_json::from_slice(request) {
        Ok(Value::Object(args)) => Args(args),
        Ok(_) => return Err("a request must be a JSON object".into()),
        Err(e) => return Err(format!("the request isn't valid JSON: {e}").into()),
    };
    let Some(Value::String(name)) = args.0.remove("op") else { return Err("the request has no \"op\"".into()) };
    let found = name.split_once('.').and_then(|(group, op)| {
        let group = GROUPS.iter().find(|g| g.name == group)?;
        group.ops.iter().find(|o| o.name == op)
    });
    let Some(op) = found else {
        let name: String = name.chars().take(64).collect();
        return Err(format!("there is no operation \"{name}\"").into());
    };
    match ctx.me.side() {
        Side::Server if !op.server => return Err(format!("\"{name}\" is only for client code").into()),
        Side::Client if !op.client => return Err(format!("\"{name}\" is only for server code").into()),
        _ => {}
    }
    if op.needs_game && ctx.game.is_none() {
        return Err(NO_GAME.into());
    }
    (op.run)(ctx, &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: Value) -> Args {
        match v {
            Value::Object(m) => Args(m),
            _ => Args::default(),
        }
    }

    #[test]
    fn every_operation_has_one_name() {
        let mut seen = std::collections::BTreeSet::new();
        for g in GROUPS {
            for o in g.ops {
                assert!(seen.insert(format!("{}.{}", g.name, o.name)), "{}.{} twice", g.name, o.name);
                assert!(o.server || o.client);
                assert!(!(o.client && o.needs_game), "client code never has the game");
            }
        }
    }

    #[test]
    fn arguments_are_checked() {
        let a = args(json!({
            "i": 5, "whole": 5.0, "half": 5.5, "big": 3_000_000_000u64, "huge": 1e300, "null": null,
            "s": "text", "p": [1, 2.0, -3], "short": [1, 2], "far": [1, 2, 4e7], "l": ["a", 1],
            "level": "the_nether", "nowhere": "minecraft:moon"
        }));
        assert_eq!((a.int("i"), a.int("whole")), (Ok(5), Ok(5)));
        for bad in ["half", "big", "huge", "null", "s", "missing"] {
            assert!(a.int(bad).is_err(), "{bad}");
        }
        assert_eq!(a.int_in("i", 6, 7), Err(OpError::Message("\"i\" must be a whole number from 6 to 7".into())));
        assert_eq!((a.int_or("null", 0, 9, 3), a.int_or("i", 0, 9, 3)), (Ok(3), Ok(5)));
        assert_eq!(a.num("half"), Ok(5.5));
        assert!(a.num("huge").is_err());
        assert_eq!(a.block_pos("p"), Ok(IVec3::new(1, 2, -3)));
        assert_eq!(a.pos("p"), Ok(DVec3::new(1.0, 2.0, -3.0)));
        assert!(a.block_pos("short").is_err() && a.pos("far").is_err() && a.strs("l").is_err());
        assert_eq!(a.strs("missing"), Ok(Vec::new()));
        assert_eq!(a.level("level"), Ok(Dimension::Nether));
        assert!(a.level("nowhere").is_err() && a.level("i").is_err());
        assert_eq!((a.value("missing"), a.opt_str("null")), (Value::Null, Ok(None)));
    }
}
