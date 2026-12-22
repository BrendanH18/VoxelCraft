//! Messages between the mod's two halves. They arrive as
//! [`Message`](crate::event::Message) at the other one.
//!
//! A channel is `<mod id>:<name>`. The data is anything serde can write as
//! JSON, up to 32 KiB. A message can be lost when a player leaves or a mod
//! sends too many, so nothing that must be kept may depend on one.
//!
//! ```
//! use serde::{Deserialize, Serialize};
//! use voxelcraft_mod::event::{Message, PlayerJoin};
//! use voxelcraft_mod::{Handlers, Result, info, net};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Welcome {
//!     name: String,
//! }
//!
//! fn server(on: &mut Handlers) -> Result {
//!     on.event(|_, e: PlayerJoin| -> Result {
//!         net::send_to(e.player, "hall:welcome", &Welcome { name: e.name })?;
//!         Ok(())
//!     });
//!     Ok(())
//! }
//!
//! fn client(on: &mut Handlers) -> Result {
//!     on.event(|_, e: Message| -> Result {
//!         info!("welcome, {}", e.read::<Welcome>()?.name);
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! ```

use serde::Serialize;
use serde_json::{Value, json};

use crate::{Result, Uuid, call_as};

/// Sends from server code to one player's game. False when it didn't go out:
/// the player isn't there, has no such mod, or was sent too much.
pub fn send_to<T: Serialize + ?Sized>(player: Uuid, channel: &str, data: &T) -> Result<bool> {
    send(json!({"channel": channel, "data": serde_json::to_value(data)?, "to": player})).map(|n| n > 0)
}

/// Sends from server code to these players' games. Returns how many it went
/// to.
pub fn send_to_each<T: Serialize + ?Sized>(players: &[Uuid], channel: &str, data: &T) -> Result<u32> {
    send(json!({"channel": channel, "data": serde_json::to_value(data)?, "to": players}))
}

/// Sends from server code to every player whose game has the mod. Returns
/// how many that were.
pub fn send_to_all<T: Serialize + ?Sized>(channel: &str, data: &T) -> Result<u32> {
    send(json!({"channel": channel, "data": serde_json::to_value(data)?}))
}

/// Sends from client code to the server. False when it didn't go out: the
/// server hasn't got the mod, or the game hasn't joined yet.
pub fn send_to_server<T: Serialize + ?Sized>(channel: &str, data: &T) -> Result<bool> {
    send_to_all(channel, data).map(|n| n > 0)
}

/// [`send_to_server`] as one of the players at this computer, for a split
/// screen.
pub fn send_to_server_as<T: Serialize + ?Sized>(player: Uuid, channel: &str, data: &T) -> Result<bool> {
    send(json!({"channel": channel, "data": serde_json::to_value(data)?, "player": player})).map(|n| n > 0)
}

fn send(args: Value) -> Result<u32> {
    call_as("net.send", args)
}

/// In server code: whether this player's game runs the mod's client code.
/// Good from [`PlayerJoin`](crate::event::PlayerJoin) on.
pub fn has(player: Uuid) -> Result<bool> {
    call_as("net.has", json!({"player": player}))
}

/// In client code: whether the server runs the mod's server code. False until
/// the game has joined.
pub fn server_has() -> Result<bool> {
    call_as("net.has", Value::Null)
}
