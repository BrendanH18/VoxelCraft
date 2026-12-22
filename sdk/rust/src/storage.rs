//! What the mod keeps with the world: values by name, saved when the world
//! is. Server code only.
//!
//! A value is anything serde can write as JSON. A mod may store 4 MiB in one
//! world. Reading and writing works from the mod's start on.
//!
//! ```no_run
//! use serde::{Deserialize, Serialize};
//! use voxelcraft_mod::{BlockPos, Uuid, storage};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Home {
//!     pos: BlockPos,
//!     visits: u32,
//! }
//!
//! fn visit(player: Uuid) -> voxelcraft_mod::Result {
//!     let key = format!("home.{player}");
//!     if let Some(mut home) = storage::get::<Home>(&key)? {
//!         home.visits += 1;
//!         storage::set(&key, &home)?;
//!     }
//!     Ok(())
//! }
//! ```

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::{Result, call_as};

/// The value stored under `key`, or `None` without one. A value of another
/// form than `T` is an error.
pub fn get<T: DeserializeOwned>(key: &str) -> Result<Option<T>> {
    call_as("storage.get", json!({"key": key}))
}

/// Stores a value under `key`, in place of the one there.
pub fn set<T: Serialize + ?Sized>(key: &str, value: &T) -> Result {
    call_as("storage.set", json!({"key": key, "value": serde_json::to_value(value)?}))
}

/// Removes a value. True if there was one.
pub fn delete(key: &str) -> Result<bool> {
    call_as("storage.delete", json!({"key": key}))
}

/// The keys that start with `prefix`, in order. All of them for `""`.
pub fn keys(prefix: &str) -> Result<Vec<String>> {
    call_as("storage.keys", json!({"prefix": prefix}))
}
