//! What the player at this window sees of themselves: what their own HUD and
//! F3 screen show. Client code only.
//!
//! Client code knows nothing else about the world. Ask the mod's server half
//! for it ([`net`](crate::net)).

use serde::Deserialize;
use serde_json::{Value, json};

use crate::player::GameMode;
use crate::{Block, BlockPos, Item, Level, Result, Uuid, Vec3, call_as};

/// Which of the players at this window. There is one, and up to three more in
/// split screen: a number from 0, or the player's [`Uuid`]. The numbers
/// change when someone leaves, so remember the UUID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Seat {
    /// Their number. The one at the keyboard is 0.
    Number(u32),
    /// The player.
    Player(Uuid),
}

impl From<u32> for Seat {
    fn from(number: u32) -> Seat {
        Seat::Number(number)
    }
}

impl From<Uuid> for Seat {
    fn from(player: Uuid) -> Seat {
        Seat::Player(player)
    }
}

impl Seat {
    /// The arguments of an operation, with this seat in them.
    pub(crate) fn and(self, mut args: Value) -> Value {
        match self {
            Seat::Number(number) => args["seat"] = number.into(),
            Seat::Player(player) => args["player"] = json!(player),
        }
        args
    }
}

/// A player at this window.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Player {
    /// Their seat.
    pub seat: u32,
    /// The player.
    pub player: Uuid,
    /// The player's name.
    pub name: String,
    /// The world's name, or for a guest the server's address.
    pub world: String,
    /// They play on someone else's world.
    pub guest: bool,
    /// How many frames are drawn in a second.
    pub fps: f32,
    /// The level they are in.
    pub level: Level,
    /// Their game mode.
    pub game_mode: GameMode,
    /// 20 for ten hearts.
    pub health: f32,
    /// What it is when they are well.
    pub max_health: f32,
    /// The golden hearts on top.
    pub absorption: f32,
    /// 20 for ten drumsticks.
    pub food: u32,
    /// 20 for ten pieces of armour.
    pub armor: u32,
    /// How many ticks their breath lasts. Below 0 they drown.
    pub air: i32,
    /// What it is out of the water.
    pub max_air: i32,
    /// Their experience.
    pub experience: Experience,
    /// The hotbar slot in their hand, from 0.
    pub selected: u8,
    /// What is in their hand.
    pub held: Option<Item>,
    /// What is in their other hand.
    pub offhand: Option<Item>,
    /// The game rule `reduced_debug_info` is on. What comes after this is
    /// `None` then.
    pub reduced: bool,
    /// Where their feet are.
    pub pos: Option<Vec3>,
    /// Where they look, in Java's degrees: yaw (0 is south, 90 west) and
    /// pitch (90 is down).
    pub rotation: Option<[f32; 2]>,
    /// The biome, such as `minecraft:plains`. Also `None` where nothing is
    /// loaded yet.
    pub biome: Option<String>,
    /// The light at their feet.
    pub light: Option<Light>,
    /// The time.
    pub time: Option<Time>,
    /// The block they look at, if one is within reach.
    pub target_block: Option<TargetBlock>,
    /// Who or what they look at, if they are within reach.
    pub target_entity: Option<TargetEntity>,
}

/// The experience a player sees.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Experience {
    /// The number over the hotbar.
    pub level: i32,
    /// How full the bar is, 0 to 1.
    pub progress: f32,
}

/// How light a place is, each 0 to 15.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Light {
    /// From torches and the like.
    pub block: u8,
    /// From the sky, as if it were day.
    pub sky: u8,
}

/// The time in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Time {
    /// Whole days.
    pub day: i64,
    /// Ticks since the day began, 0 to 23,999. 6,000 is noon.
    pub time: u32,
}

/// The block a player looks at.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct TargetBlock {
    /// Its place.
    pub pos: BlockPos,
    /// The block.
    pub block: Block,
}

/// The entity a player looks at.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct TargetEntity {
    /// What it is, such as `minecraft:pig`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its name.
    pub name: String,
}

/// A player at this window as they are now.
///
/// ```no_run
/// use voxelcraft_mod::client;
/// # fn f() -> voxelcraft_mod::Result {
/// let me = client::player(0)?;
/// if let Some(pos) = me.pos.filter(|_| me.health < 6.0) {
///     voxelcraft_mod::info!("{} is in trouble at {:?}", me.name, pos.block());
/// }
/// # Ok(()) }
/// ```
pub fn player(seat: impl Into<Seat>) -> Result<Player> {
    call_as("client.player", seat.into().and(json!({})))
}
