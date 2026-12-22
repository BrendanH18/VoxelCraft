//! Lines in the game's log.

use std::fmt;

use crate::raw;

/// How much a line matters. The game's log shows [`Log::Info`] and above
/// unless it is told otherwise (`RUST_LOG=voxelcraft=debug`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Log {
    /// Something is broken.
    Error,
    /// Something is odd, and the mod goes on.
    Warn,
    /// What a player may want to know later.
    Info,
    /// For the mod's author.
    Debug,
}

/// Writes one line. [`info!`](crate::info) and the others are shorter.
///
/// The game keeps the first 1,024 characters. A mod may write 100 lines at
/// once and 2 more each tick; what is over is left out.
///
/// ```no_run
/// use voxelcraft_mod::{Log, log};
/// log(Log::Warn, "the shop has nothing to sell");
/// ```
pub fn log(level: Log, line: &str) {
    raw::log(level as i32, line);
}

#[doc(hidden)]
pub fn write(level: Log, line: fmt::Arguments) {
    match line.as_str() {
        Some(line) => log(level, line),
        None => log(level, &line.to_string()),
    }
}

/// Writes an error to the game's log, with the arguments of [`format!`].
///
/// ```no_run
/// # let name = "shop";
/// voxelcraft_mod::error!("the list of {name} is damaged");
/// ```
#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => { $crate::__write($crate::Log::Error, ::core::format_args!($($arg)*)) };
}

/// Writes a warning to the game's log, with the arguments of [`format!`].
///
/// ```no_run
/// voxelcraft_mod::warn!("nobody is there");
/// ```
#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => { $crate::__write($crate::Log::Warn, ::core::format_args!($($arg)*)) };
}

/// Writes a line to the game's log, with the arguments of [`format!`].
///
/// ```no_run
/// # let count = 3;
/// voxelcraft_mod::info!("{count} players are ready");
/// ```
#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => { $crate::__write($crate::Log::Info, ::core::format_args!($($arg)*)) };
}

/// Writes a line that the game's log only shows when asked to, with the
/// arguments of [`format!`].
///
/// ```no_run
/// # let state = 3;
/// voxelcraft_mod::debug!("the state is {state}");
/// ```
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => { $crate::__write($crate::Log::Debug, ::core::format_args!($($arg)*)) };
}
