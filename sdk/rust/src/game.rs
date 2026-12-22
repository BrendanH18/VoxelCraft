//! The world as a whole: its time, weather and rules, and what is known
//! about it.
//!
//! Only [`side`] and [`mods`] work in client code, and only they and
//! [`info`] while the mod starts and in before events.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::{Result, call_as};

/// One of a mod's two halves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// `server` in `mod.json`: runs where the world does.
    Server,
    /// `client` in `mod.json`: runs in each player's own game.
    Client,
}

/// Which half this code runs as.
pub fn side() -> Result<Side> {
    call_as("game.side", Value::Null)
}

/// What stays the same while the world is open.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Info {
    /// The game's version, such as `1.13.0`.
    pub game: String,
    /// The version of the mod interface.
    pub api: i32,
    /// The server's ticks since the world opened.
    pub tick: u64,
    /// The world's name.
    pub world: String,
    /// The world's seed.
    #[serde(deserialize_with = "seed")]
    pub seed: u64,
    /// It is a dedicated server's.
    pub dedicated: bool,
    /// A player who dies stays dead.
    pub hardcore: bool,
}

/// It comes as text, since a JSON number can't hold every seed.
fn seed<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
}

/// What is known about the world.
///
/// ```no_run
/// use voxelcraft_mod::{game, info};
/// # fn f() -> voxelcraft_mod::Result {
/// let about = game::info()?;
/// info!("{} on {}", about.world, about.game);
/// # Ok(()) }
/// ```
pub fn info() -> Result<Info> {
    call_as("game.info", Value::Null)
}

/// A mod that runs in this world.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct ModInfo {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its version, `major.minor.patch`.
    pub version: String,
}

/// The mods that have code for this half, this one too, in load order.
pub fn mods() -> Result<Vec<ModInfo>> {
    call_as("game.mods", Value::Null)
}

/// The value of a game rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Rule {
    /// On or off.
    Bool(bool),
    /// A number.
    Int(i32),
}

impl From<bool> for Rule {
    fn from(on: bool) -> Rule {
        Rule::Bool(on)
    }
}

impl From<i32> for Rule {
    fn from(n: i32) -> Rule {
        Rule::Int(n)
    }
}

/// A game rule by the name `/gamerule` has for it.
///
/// ```no_run
/// use voxelcraft_mod::game::{self, Rule};
/// # fn f() -> voxelcraft_mod::Result {
/// if game::rule("keep_inventory")? == Rule::Bool(false) {
///     game::set_rule("keep_inventory", true)?;
/// }
/// # Ok(()) }
/// ```
pub fn rule(name: &str) -> Result<Rule> {
    call_as("game.rule", json!({"name": name}))
}

/// Sets a game rule.
pub fn set_rule(name: &str, value: impl Into<Rule>) -> Result {
    call_as("game.set_rule", json!({"name": name, "value": value.into()}))
}

/// The time in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Time {
    /// Ticks since the day began, 0 to 23,999. 6,000 is noon.
    pub time: u32,
    /// Whole days.
    pub day: i64,
    /// Ticks the world has run for. Sleeping and `/time` don't change it.
    pub game_time: i64,
}

/// What time it is.
pub fn time() -> Result<Time> {
    call_as("game.time", Value::Null)
}

/// Sets the time of the current day, 0 to 23,999.
pub fn set_time(time: u32) -> Result {
    call_as("game.set_time", json!({"time": time}))
}

/// The weather.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weather {
    /// No rain.
    Clear,
    /// Rain, or snow where it is cold.
    Rain,
    /// Rain with thunder and lightning.
    Thunder,
}

/// What the weather is.
pub fn weather() -> Result<Weather> {
    call_as("game.weather", Value::Null)
}

/// Changes the weather, for this many ticks or for as long as `/weather`
/// would.
///
/// ```no_run
/// use voxelcraft_mod::game::{self, Weather};
/// # fn f() -> voxelcraft_mod::Result {
/// game::set_weather(Weather::Rain, 20 * 60)?;
/// game::set_weather(Weather::Clear, None)?;
/// # Ok(()) }
/// ```
pub fn set_weather(weather: Weather, ticks: impl Into<Option<u32>>) -> Result {
    call_as("game.set_weather", json!({"weather": weather, "ticks": ticks.into()}))
}

/// How hard the world is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Difficulty {
    /// No monsters.
    Peaceful,
    /// Weaker monsters.
    Easy,
    /// The usual.
    Normal,
    /// Stronger monsters.
    Hard,
}

/// The world's difficulty.
pub fn difficulty() -> Result<Difficulty> {
    call_as("game.difficulty", Value::Null)
}
