//! Events the mod sends itself later, counted in ticks (20 a second). They
//! come as [`Timer`](crate::event::Timer).
//!
//! Timers end when the world closes. Set them again when it opens.
//!
//! ```
//! use voxelcraft_mod::event::Timer;
//! use voxelcraft_mod::{Handlers, Result, info, timer};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     timer::every(20 * 60, "a minute has passed")?;
//!     on.event(|_, e: Timer| -> Result {
//!         info!("{}", e.read::<String>()?);
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! # let mut game = voxelcraft_mod::testing::Game::server(start);
//! # game.ticks(20 * 60);
//! # assert_eq!(game.log(), ["a minute has passed"]);
//! ```

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{Result, call_as};

/// A running timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TimerId(pub u32);

/// One event after this many ticks, at least 1, with `data` in it (`()` for
/// none).
pub fn after(ticks: u32, data: impl Serialize) -> Result<TimerId> {
    call_as("timer.after", json!({"ticks": ticks, "data": serde_json::to_value(data)?}))
}

/// An event every so many ticks, at least 1, with `data` in it.
pub fn every(ticks: u32, data: impl Serialize) -> Result<TimerId> {
    call_as("timer.every", json!({"ticks": ticks, "data": serde_json::to_value(data)?}))
}

/// Ends a timer. True if it was still running.
pub fn cancel(id: TimerId) -> Result<bool> {
    call_as("timer.cancel", json!({"id": id}))
}
