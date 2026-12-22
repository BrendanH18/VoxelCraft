//! What mobs do: having one go somewhere, look at something or attack, in
//! place of what it would do itself.
//!
//! What a mob is told holds until it is told something else, until
//! [`clear_intent`], or until it can't go on: whoever it is about is gone, or
//! it got no further for ten seconds. It isn't saved with the world. Anything
//! but a living mob is an [`Error`](crate::Error), players too, and so is one
//! that can't be steered, such as a bat or a squid.
//!
//! Server code only, from [`ServerStart`](crate::event::ServerStart) on, and
//! not in before events.
//!
//! ```no_run
//! use voxelcraft_mod::event::Chat;
//! use voxelcraft_mod::{Result, entity, mob};
//!
//! /// Every wolf nearby comes to whoever whistles.
//! fn said(e: Chat) -> Result {
//!     if e.text == "*whistles*" {
//!         for wolf in entity::find(e.level).kind("minecraft:wolf").near(e.pos, 48.0).run()? {
//!             mob::move_to(wolf.uuid, e.player).speed(1.3).within(3.0).run()?;
//!         }
//!     }
//!     Ok(())
//! }
//! ```

use serde::Serialize;
use serde_json::json;

use crate::call::request;
use crate::{BlockPos, Result, Uuid, Vec3, call_as};

/// Where a mob goes or looks: a place, or an entity wherever it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Target {
    /// A place.
    Place(Vec3),
    /// A player or an entity.
    Entity(Uuid),
}

impl From<Vec3> for Target {
    fn from(place: Vec3) -> Target {
        Target::Place(place)
    }
}

impl From<BlockPos> for Target {
    /// The middle of the block's floor.
    fn from(block: BlockPos) -> Target {
        Target::Place(block.center() - Vec3::new(0.0, 0.5, 0.0))
    }
}

impl From<Uuid> for Target {
    fn from(entity: Uuid) -> Target {
        Target::Entity(entity)
    }
}

/// Has a mob go to a place, or after a player or an entity.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Uuid, mob};
/// # fn f(cow: Uuid, player: Uuid) -> voxelcraft_mod::Result {
/// mob::move_to(cow, BlockPos::new(10, 64, -3)).run()?;
/// mob::move_to(cow, player).speed(1.5).run()?;
/// # Ok(()) }
/// ```
pub fn move_to(mob: Uuid, target: impl Into<Target>) -> MoveTo {
    MoveTo(json!({"entity": mob, "move_to": target.into()}))
}

request! {
    /// A mob to be sent somewhere: what [`move_to`] returns.
    MoveTo = "mob.intent" -> ()
}

impl MoveTo {
    /// How fast, where 1 is its own speed. Up to 4.
    pub fn speed(self, speed: f64) -> MoveTo {
        self.set("speed", speed)
    }

    /// How near is near enough, 0.5 to 64 blocks. Otherwise 1.5.
    pub fn within(self, blocks: f64) -> MoveTo {
        self.set("within", blocks)
    }
}

/// Has a mob stand still and look at a place, a player or an entity.
pub fn look_at(mob: Uuid, target: impl Into<Target>) -> Result {
    call_as("mob.intent", json!({"entity": mob, "look_at": target.into()}))
}

/// Has a mob attack a player or an entity, at this speed or its own. An error
/// for a mob that can't hurt anyone, such as a cow.
///
/// ```no_run
/// use voxelcraft_mod::{Uuid, mob};
/// # fn f(golem: Uuid, thief: Uuid) -> voxelcraft_mod::Result {
/// mob::attack(golem, thief, None)?;
/// mob::attack(golem, thief, 1.5)?;
/// # Ok(()) }
/// ```
pub fn attack(mob: Uuid, victim: Uuid, speed: impl Into<Option<f64>>) -> Result {
    call_as("mob.intent", json!({"entity": mob, "attack": victim, "speed": speed.into()}))
}

/// Has a mob stand still.
pub fn stop(mob: Uuid) -> Result {
    call_as("mob.intent", json!({"entity": mob, "stop": true}))
}

/// Lets a mob do what it likes again. Returns whether it had been told
/// anything.
pub fn clear_intent(mob: Uuid) -> Result<bool> {
    call_as("mob.clear_intent", json!({"entity": mob}))
}

/// Turns a mob into a mod's own that is made from it, such as
/// `embers:ghoul`.
pub fn variant(mob: Uuid, variant: &str) -> Result {
    call_as("mob.variant", json!({"entity": mob, "variant": variant}))
}

/// Turns a mod's own mob into the game's that it is made from.
pub fn clear_variant(mob: Uuid) -> Result {
    call_as("mob.variant", json!({"entity": mob, "variant": null}))
}
