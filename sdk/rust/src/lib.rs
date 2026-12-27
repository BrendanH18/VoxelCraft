//! Write mods for VoxelCraft in Rust.
//!
//! A mod is a WebAssembly module in a folder with a `mod.json`. This crate
//! is the module's side of the game's interface: it makes the functions the
//! game calls, wraps the ones it offers, and turns events into Rust types.
//! `docs/modding.md` in VoxelCraft's repository goes from an empty folder to
//! a mod that runs, and `docs/mods.md` has every event and operation.
//!
//! ```
//! use voxelcraft_mod::event::{PlayerJoin, ServerStart};
//! use voxelcraft_mod::{Handlers, Result, info, storage};
//!
//! /// What the mod keeps in memory while the world is open.
//! struct Visits {
//!     opened: u32,
//! }
//!
//! voxelcraft_mod::entry!(server = start);
//!
//! /// Runs once when the world opens. The mod hears the events it names here.
//! fn start(on: &mut Handlers<Visits>) -> Result<Visits> {
//!     on.event(Visits::started);
//!     on.event(Visits::joined);
//!     Ok(Visits { opened: storage::get("opened")?.unwrap_or(0) })
//! }
//!
//! impl Visits {
//!     fn started(&mut self, _: ServerStart) -> Result {
//!         self.opened += 1;
//!         storage::set("opened", &self.opened)
//!     }
//!
//!     fn joined(&mut self, e: PlayerJoin) {
//!         info!("{} joined; the world was opened {} times", e.name, self.opened);
//!     }
//! }
//! # let mut game = voxelcraft_mod::testing::Game::server(start);
//! # game.send(serde_json::json!({"event": "server.start", "tick": 0}));
//! # assert_eq!(game.stored("opened"), Some(serde_json::json!(1)));
//! ```
//!
//! # Where things are
//!
//! - [`entry!`] names the function each half of the mod starts with, and
//!   [`Handlers`] is where that function says what it wants to hear.
//! - [`event`] has a type for each event.
//! - [`storage`], [`timer`], [`game`] and [`net`] each hold the operations of
//!   the group with that name.
//! - [`world`], [`entity`], [`mob`], [`score`] and [`effect`] do too, and
//!   [`command`] has the mod's own commands besides.
//! - [`player`], [`menu`] and [`dialog`] are for server code and do things
//!   with players and their screens. [`client`], [`screen`], [`hud`] and
//!   [`key`] are for client code. [`text`] has the words they all show.
//! - [`call`] runs any operation, also one that has no function here yet.
//! - [`Block`], [`Item`], [`BlockPos`], [`Vec3`], [`Level`] and [`Uuid`] are
//!   the forms events and operations use, with [`Rotation`], [`Face`] and
//!   [`Hand`].
//! - [`info!`], [`warn!`], [`error!`] and [`debug!`] write to the game's log.
//! - [`testing`] runs a mod in an ordinary `cargo test`, without the game.
//!
//! # When something goes wrong
//!
//! An operation that can't be done returns an [`Error`], and the mod goes on.
//! A handler may return it with `?`: the crate writes it to the log. A panic
//! is written to the log too, and then the game stops the mod until the world
//! is opened again. The world itself plays on.

mod call;
pub mod client;
pub mod command;
pub mod dialog;
pub mod effect;
pub mod entity;
pub mod event;
pub mod game;
pub mod hud;
pub mod key;
mod log;
pub mod menu;
pub mod mob;
pub mod net;
pub mod player;
mod random;
mod raw;
#[doc(hidden)]
pub mod run;
pub mod score;
pub mod screen;
mod state;
pub mod storage;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
pub mod text;
pub mod timer;
mod types;
pub mod world;

pub use call::{Error, Result, call, call_as};
#[doc(hidden)]
pub use log::write as __write;
pub use log::{Log, log};
pub use random::{chance, random, random_below, random_float};
pub use run::{Answer, Handlers, Outcome};
pub use serde_json::{Value, json};
pub use state::{State, block_get, block_set};
pub use types::{Block, BlockPos, CustomLevel, Face, Hand, Item, Level, Rotation, Uuid, Vec3};

/// The version of the mod interface this crate speaks: `api` in `mod.json`.
pub const API: i32 = 1;

/// The code in the README and in the author's guide, compiled with the
/// examples of the crate.
#[cfg(doctest)]
mod documents {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../../../docs/modding.md")]
    struct Guide;
}
