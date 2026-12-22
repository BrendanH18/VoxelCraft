//! Sounds and particles.
//!
//! Server code only, from [`ServerStart`](crate::event::ServerStart) on, and
//! not in before events. An effect of a potion is
//! [`entity::effect`](crate::entity::effect).
//!
//! ```no_run
//! use voxelcraft_mod::event::BlockBroken;
//! use voxelcraft_mod::{Result, Vec3, effect};
//!
//! /// Mining a diamond is worth a fanfare.
//! fn broken(e: BlockBroken) -> Result {
//!     if e.block.id == "minecraft:diamond_ore" {
//!         let at = e.pos.center();
//!         effect::sound("minecraft:entity.player.levelup").at(e.level, at).pitch(1.4).run()?;
//!         effect::particle("minecraft:happy_villager", e.level, at).count(20).delta(Vec3::new(0.4, 0.4, 0.4)).run()?;
//!     }
//!     Ok(())
//! }
//! ```

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::call::request;
use crate::{Level, Uuid, Vec3};

/// The volume slider of the settings a sound goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    /// The one for everything.
    Master,
    /// Music.
    Music,
    /// Jukeboxes and note blocks.
    Record,
    /// Weather.
    Weather,
    /// Blocks.
    Block,
    /// Monsters.
    Hostile,
    /// Friendly creatures.
    Neutral,
    /// Players.
    Player,
    /// Ambience.
    Ambient,
    /// Buttons and menus.
    Ui,
}

/// Plays a sound of the game or of a resource pack. Everyone near hears it,
/// or everyone at their own place when it has none. [`Sound::run`] returns
/// how many players that were.
///
/// ```no_run
/// use voxelcraft_mod::effect::{self, Category};
/// use voxelcraft_mod::{Level, Uuid, Vec3};
/// # fn f(player: Uuid, cow: Uuid) -> voxelcraft_mod::Result {
/// // For everyone, wherever they are.
/// effect::sound("minecraft:block.bell.use").run()?;
/// // In one place, and heard twice as far.
/// effect::sound("minecraft:block.bell.use").at(Level::Overworld, Vec3::new(8.5, 61.0, 8.5)).volume(2.0).run()?;
/// // Where a cow is, for one player only.
/// effect::sound("minecraft:block.bell.use").at_entity(cow).to([player]).category(Category::Block).run()?;
/// # Ok(()) }
/// ```
pub fn sound(sound: &str) -> Sound {
    Sound(json!({"sound": sound}))
}

request! {
    /// A sound to be played: what [`sound`] returns.
    Sound = "effect.sound" -> u32
}

impl Sound {
    /// It comes from this place.
    pub fn at(self, level: Level, pos: Vec3) -> Sound {
        self.set("level", level).set("pos", pos)
    }

    /// It comes from where this player or entity is now.
    pub fn at_entity(self, entity: Uuid) -> Sound {
        self.set("entity", entity)
    }

    /// Only for these players, at most 256.
    pub fn to(self, players: impl IntoIterator<Item = Uuid>) -> Sound {
        self.set("players", Vec::from_iter(players))
    }

    /// Which volume slider it goes by. Otherwise [`Category::Master`].
    pub fn category(self, category: Category) -> Sound {
        self.set("category", category)
    }

    /// How loud it is, where 1 is as usual. Above that it isn't louder but
    /// heard farther away, 16 blocks for each.
    pub fn volume(self, volume: f64) -> Sound {
        self.set("volume", volume)
    }

    /// How high it is, 0.5 to 2, where 1 is as usual.
    pub fn pitch(self, pitch: f64) -> Sound {
        self.set("pitch", pitch)
    }

    /// How loud those hear it who are too far away, 0 to 1. Otherwise they
    /// don't.
    pub fn min_volume(self, volume: f64) -> Sound {
        self.set("min_volume", volume)
    }
}

/// Stops sounds: all of them, or those the methods of [`StopSound`] say.
///
/// ```no_run
/// use voxelcraft_mod::effect::{self, Category};
/// # fn f() -> voxelcraft_mod::Result {
/// effect::stop_sound().category(Category::Music).run()?;
/// # Ok(()) }
/// ```
pub fn stop_sound() -> StopSound {
    StopSound(json!({}))
}

request! {
    /// Sounds to be stopped: what [`stop_sound`] returns.
    StopSound = "effect.stop_sound" -> ()
}

impl StopSound {
    /// Only this sound.
    pub fn sound(self, sound: &str) -> StopSound {
        self.set("sound", sound)
    }

    /// Only sounds of this category.
    pub fn category(self, category: Category) -> StopSound {
        self.set("category", category)
    }

    /// Only for these players, at most 256.
    pub fn to(self, players: impl IntoIterator<Item = Uuid>) -> StopSound {
        self.set("players", Vec::from_iter(players))
    }
}

/// Shows a particle, written as `/particle` takes it, with its options.
/// [`Particle::run`] returns how many players are near enough to see it.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Vec3, effect};
/// # fn f() -> voxelcraft_mod::Result {
/// let at = Vec3::new(8.5, 62.0, 8.5);
/// effect::particle("minecraft:flame", Level::Overworld, at).count(20).delta(Vec3::new(0.5, 0.5, 0.5)).run()?;
/// effect::particle("block{block_state:\"minecraft:stone\"}", Level::Overworld, at).count(8).run()?;
/// # Ok(()) }
/// ```
pub fn particle(particle: &str, level: Level, pos: Vec3) -> Particle {
    Particle(json!({"particle": particle, "level": level, "pos": pos}))
}

request! {
    /// Particles to be shown: what [`particle`] returns.
    Particle = "effect.particle" -> u32
}

impl Particle {
    /// How many, 1 if nothing is said. With 0 there is one, which flies the
    /// way [`delta`](Particle::delta) says.
    pub fn count(self, count: u32) -> Particle {
        self.set("count", count)
    }

    /// How far they spread each way, in blocks.
    pub fn delta(self, delta: Vec3) -> Particle {
        self.set("delta", delta)
    }

    /// How fast they fly.
    pub fn speed(self, speed: f64) -> Particle {
        self.set("speed", speed)
    }

    /// Seen from 512 blocks away, in place of 32.
    pub fn force(self) -> Particle {
        self.set("force", true)
    }

    /// Only if one of these players is near, at most 256. Others who are
    /// near see them too.
    pub fn to(self, players: impl IntoIterator<Item = Uuid>) -> Particle {
        self.set("players", Vec::from_iter(players))
    }
}
