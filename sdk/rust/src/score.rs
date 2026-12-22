//! The world's scoreboard: numbers with a name that players, entities and
//! anything else can have, which the game saves and can show.
//!
//! Server code only, from [`ServerStart`](crate::event::ServerStart) on, and
//! not in before events.
//!
//! ```no_run
//! use voxelcraft_mod::event::{EntityDied, ServerStart};
//! use voxelcraft_mod::score::{self, Slot};
//! use voxelcraft_mod::{Result, json};
//!
//! fn started(_: ServerStart) -> Result {
//!     // Does nothing if the world has it already.
//!     score::create("hunts").title(json!({"text": "Hunts", "color": "gold"})).run()?;
//!     score::display(Slot::Sidebar, "hunts")?;
//!     Ok(())
//! }
//!
//! fn died(e: EntityDied) -> Result {
//!     if let Some(hunter) = e.killer {
//!         score::add("hunts", hunter, 1)?;
//!     }
//!     Ok(())
//! }
//! ```

use std::fmt;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};

use crate::call::request;
use crate::{Result, Uuid, call_as};

/// Who has a score: a player or an entity by its [`Uuid`], a player by name,
/// or any other name, such as `#total`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Holder(String);

impl From<Uuid> for Holder {
    fn from(entity: Uuid) -> Holder {
        Holder(entity.to_string())
    }
}

impl From<&str> for Holder {
    fn from(name: &str) -> Holder {
        Holder(name.to_owned())
    }
}

impl From<String> for Holder {
    fn from(name: String) -> Holder {
        Holder(name)
    }
}

impl From<&String> for Holder {
    fn from(name: &String) -> Holder {
        Holder(name.clone())
    }
}

/// A score, or `None` when there is none yet. An error when there is no such
/// objective.
pub fn get(objective: &str, holder: impl Into<Holder>) -> Result<Option<i32>> {
    call_as("score.get", json!({"objective": objective, "holder": holder.into()}))
}

/// Sets a score.
pub fn set(objective: &str, holder: impl Into<Holder>, value: i32) -> Result {
    call_as::<i32>("score.set", json!({"objective": objective, "holder": holder.into(), "value": value})).map(drop)
}

/// Adds to a score, which is 0 when there is none yet, or takes away with a
/// number below 0. Returns what it is then.
///
/// ```no_run
/// use voxelcraft_mod::{Uuid, score};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// let gems = score::add("gems", player, 5)?;
/// score::add("gems", "#total", 5)?;
/// # Ok(()) }
/// ```
pub fn add(objective: &str, holder: impl Into<Holder>, value: i32) -> Result<i32> {
    call_as("score.add", json!({"objective": objective, "holder": holder.into(), "value": value}))
}

/// Makes an objective, which is what scores are of. [`Create::run`] returns
/// false when there is one with this name, which stays as it is.
///
/// ```no_run
/// use voxelcraft_mod::{json, score};
/// # fn f() -> voxelcraft_mod::Result {
/// score::create("gems").title("Gems").run()?;
/// // One the game counts itself.
/// score::create("deaths").criterion("deathCount").run()?;
/// # Ok(()) }
/// ```
pub fn create(objective: &str) -> Create {
    Create(json!({"action": "create", "name": objective}))
}

request! {
    /// An objective to be made: what [`create`] returns.
    Create = "score.objective" -> bool
}

impl Create {
    /// What the game counts by itself, as `/scoreboard` has it. Otherwise it
    /// is `dummy`, which only changes when something sets it.
    pub fn criterion(self, criterion: &str) -> Create {
        self.set("criterion", criterion)
    }

    /// What players read: text or a text component. Otherwise the name.
    pub fn title(self, title: impl Into<Value>) -> Create {
        self.set("title", title.into())
    }
}

/// Removes an objective with all its scores. Returns whether there was one.
pub fn remove(objective: &str) -> Result<bool> {
    call_as("score.objective", json!({"action": "remove", "name": objective}))
}

/// One of the world's objectives.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Objective {
    /// Its name.
    pub name: String,
    /// What it counts, `dummy` for what only commands and mods set.
    pub criterion: String,
    /// What players read: text or a text component.
    pub title: Value,
    /// How the scores look.
    pub display: Look,
}

/// How the scores of an [`Objective`] look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    /// As numbers.
    Integer,
    /// As hearts.
    Hearts,
}

/// All of the world's objectives.
pub fn objectives() -> Result<Vec<Objective>> {
    call_as("score.objective", json!({"action": "list"}))
}

/// Where scores can be shown.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The list of players that Tab shows.
    List,
    /// The right side of the screen.
    Sidebar,
    /// Below the names over players' heads.
    BelowName,
    /// The right side of the screen for the teams of a colour, such as
    /// `dark_red`.
    TeamSidebar(String),
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Slot::List => f.write_str("list"),
            Slot::Sidebar => f.write_str("sidebar"),
            Slot::BelowName => f.write_str("below_name"),
            Slot::TeamSidebar(color) => write!(f, "sidebar.team.{color}"),
        }
    }
}

impl Serialize for Slot {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// Shows an objective to everyone, or with `None` nothing. Returns whether
/// that changed anything.
///
/// ```no_run
/// use voxelcraft_mod::score::{self, Slot};
/// # fn f() -> voxelcraft_mod::Result {
/// score::display(Slot::Sidebar, "gems")?;
/// score::display(Slot::List, None)?;
/// # Ok(()) }
/// ```
pub fn display<'a>(slot: Slot, objective: impl Into<Option<&'a str>>) -> Result<bool> {
    call_as("score.display", json!({"slot": slot, "objective": objective.into()}))
}
