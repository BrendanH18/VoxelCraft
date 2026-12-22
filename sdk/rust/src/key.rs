//! Keys of the mod's own. Client code only.
//!
//! A key is registered while the mod starts. It is under Options, Controls,
//! Key Binds with the game's own, where the player can change it. Pressing it
//! comes as [`KeyPressed`](crate::event::KeyPressed) and letting it go as
//! [`KeyReleased`](crate::event::KeyReleased), without anything else to do.
//!
//! ```
//! use voxelcraft_mod::event::KeyPressed;
//! use voxelcraft_mod::key::{self, Key, Pad};
//! use voxelcraft_mod::{Handlers, Result, net};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     key::register(Key::new("cast", "Cast a Spell").starts_on("key.keyboard.k").pad(Pad::Up))?;
//!     on.event(|_, e: KeyPressed| -> Result {
//!         if e.id == "cast" {
//!             net::send_to_server_as(e.player, "magic:cast", &())?;
//!         }
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! # let mut game = voxelcraft_mod::testing::Game::client(start);
//! # game.send(serde_json::json!({"event": "key.pressed", "id": "cast", "seat": 0,
//! #     "player": "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0"}));
//! # assert_eq!(game.trouble(), [""; 0]);
//! # assert_eq!(game.take_sent()[0]["channel"], "magic:cast");
//! ```

use serde::Serialize;
use serde_json::json;

use crate::text::Text;
use crate::{Result, call_as};

/// A button of a controller that does nothing else while playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Pad {
    /// Up on the D-pad.
    Up,
    /// Left on the D-pad.
    Left,
    /// Right on the D-pad.
    Right,
}

/// A key to [`register`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Key {
    id: String,
    name: Text,
    default: Option<String>,
    pad: Option<Pad>,
}

impl Key {
    /// A key that is on nothing until the player picks something. `id` is for
    /// the mod, of `a` to `z`, `0` to `9` and `_.-`, and `name` for the
    /// player.
    pub fn new(id: impl Into<String>, name: impl Into<Text>) -> Key {
        Key { id: id.into(), name: name.into(), default: None, pad: None }
    }

    /// What it is on until the player changes it, by Java's name:
    /// `key.keyboard.k`, `key.keyboard.left.alt`, `key.mouse.4`. The game
    /// itself leaves `b`, `i`, `j`, `k`, `n`, `o`, `u`, `y` and `z` free.
    #[must_use]
    pub fn starts_on(mut self, key: impl Into<String>) -> Key {
        self.default = Some(key.into());
        self
    }

    /// The button for who plays with a controller. They can't change it.
    #[must_use]
    pub fn pad(mut self, button: Pad) -> Key {
        self.pad = Some(button);
        self
    }
}

/// Adds a key to the game. Only while the mod starts.
pub fn register(key: Key) -> Result {
    call_as("key.register", json!(key))
}
