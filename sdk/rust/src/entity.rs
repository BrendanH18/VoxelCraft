//! Players, mobs and everything else that isn't a block: finding, summoning,
//! moving, hurting and changing them.
//!
//! An entity is known by its [`Uuid`]. Players are entities in every
//! function here, but can't be removed and have no data to merge into.
//! Anyone who has left, and anything whose chunk isn't loaded, is an
//! [`Error`](crate::Error).
//!
//! Server code only, from [`ServerStart`](crate::event::ServerStart) on, and
//! not in before events.
//!
//! ```no_run
//! use voxelcraft_mod::event::PlayerRespawn;
//! use voxelcraft_mod::{Result, Vec3, entity};
//!
//! /// Company for someone who died.
//! fn respawned(e: PlayerRespawn) -> Result {
//!     let wolf = entity::summon(e.level, e.pos, "minecraft:wolf").run()?;
//!     entity::effect(wolf, "minecraft:strength").ticks(20 * 60).run()?;
//!     // The monsters nearby fly off.
//!     for monster in entity::find(e.level).kind("#minecraft:undead").near(e.pos, 16.0).run()? {
//!         entity::add_velocity(monster.uuid, Vec3::new(0.0, 1.0, 0.0))?;
//!     }
//!     Ok(())
//! }
//! ```

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::call::request;
use crate::{Error, Level, Result, Rotation, Uuid, Vec3, call_as};

/// What there is to know about an entity.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Entity {
    /// What it is known by.
    pub uuid: Uuid,
    /// Its type, such as `minecraft:cow`, `minecraft:player` or a mod's
    /// `embers:ghoul`.
    #[serde(rename = "type")]
    pub kind: String,
    /// For a mod's mob, the game's mob it is made from.
    pub base: Option<String>,
    /// A player's name, its own name if it has one, or its type's in
    /// English.
    pub name: String,
    /// The level it is in.
    pub level: Level,
    /// Where its feet are.
    pub pos: Vec3,
    /// Where it looks.
    pub rotation: Rotation,
    /// How it moves, in blocks a tick. `None` for a painting and the like, an
    /// End crystal and the ender dragon.
    pub velocity: Option<Vec3>,
    /// Its health, two a heart. For players, mobs and the ender dragon.
    pub health: Option<f64>,
    /// The most health it can have.
    pub max_health: Option<f64>,
    /// Whether it stands on something. For players, mobs, boats and
    /// minecarts.
    pub on_ground: Option<bool>,
    /// The tags of `/tag`.
    pub tags: Vec<String>,
    /// For an animal or a villager, below 0 the ticks until a baby grows up
    /// and above 0 until it can breed. For an item or an experience orb, how
    /// many ticks it has been there.
    pub age: Option<i64>,
    /// What rides it.
    pub passengers: Vec<Uuid>,
    /// What it rides.
    pub vehicle: Option<Uuid>,
}

/// What there is to know about a player or an entity.
pub fn get(entity: Uuid) -> Result<Entity> {
    call_as("entity.get", json!({"entity": entity}))
}

/// Looks for the living players and the entities of a level that fit
/// everything the methods of [`Find`] say.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Vec3, entity};
/// # fn f(home: Vec3) -> voxelcraft_mod::Result {
/// // The five cows and sheep nearest to a place, among those within 32 blocks.
/// let herd = entity::find(Level::Overworld)
///     .kind("minecraft:cow")
///     .kind("minecraft:sheep")
///     .near(home, 32.0)
///     .limit(5)
///     .run()?;
/// // Everything with a tag, wherever it is.
/// let guards = entity::find(Level::Overworld).tag("guard").limit(512).run()?;
/// # Ok(()) }
/// ```
pub fn find(level: Level) -> Find {
    Find(json!({"level": level}))
}

request! {
    /// What to look for: what [`find`] returns. [`run`](Find::run) gives up
    /// to 64 entities, or as many as [`limit`](Find::limit) says.
    Find = "entity.find" -> Vec<Entity>
}

impl Find {
    /// Of this type, such as `minecraft:cow`, or with this tag, such as
    /// `#minecraft:undead`. Given more than once, any of them will do.
    pub fn kind(mut self, kind: &str) -> Find {
        match &mut self.0["type"] {
            Value::Array(kinds) => kinds.push(kind.into()),
            none => *none = json!([kind]),
        }
        self
    }

    /// With this tag of `/tag`.
    pub fn tag(self, tag: &str) -> Find {
        self.set("tag", tag)
    }

    /// With its feet within this many blocks of a place. The nearest come
    /// first.
    pub fn near(self, center: Vec3, radius: f64) -> Find {
        self.set("center", center).set("radius", radius)
    }

    /// In the box between two corners, or partly in it.
    pub fn within(self, from: Vec3, to: Vec3) -> Find {
        self.set("from", from).set("to", to)
    }

    /// The nearest to a place first, however far it is.
    pub fn nearest(self, center: Vec3) -> Find {
        self.set("center", center).set("sort", "nearest")
    }

    /// The furthest from a place first.
    pub fn furthest(self, center: Vec3) -> Find {
        self.set("center", center).set("sort", "furthest")
    }

    /// At most this many, 1 to 512.
    pub fn limit(self, count: u32) -> Find {
        self.set("limit", count)
    }
}

/// Summons a mob, with its feet at `pos`: one of the game's, or a mod's by
/// its own id. [`Summon::run`] returns the new mob.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Vec3, entity, json};
/// # fn f() -> voxelcraft_mod::Result {
/// let bob = entity::summon(Level::Overworld, Vec3::new(0.5, 64.0, 0.5), "minecraft:zombie")
///     .data(json!({"CustomName": "Bob", "PersistenceRequired": true}))
///     .run()?;
/// # Ok(()) }
/// ```
pub fn summon(level: Level, pos: Vec3, kind: &str) -> Summon {
    Summon(json!({"level": level, "pos": pos, "type": kind}))
}

/// A mob to be summoned: what [`summon`] returns.
#[derive(Clone, Debug)]
#[must_use = "nothing happens until `run`"]
pub struct Summon(Value);

impl Summon {
    /// Merges this into the new mob's data, as `/summon` does: an object, or
    /// SNBT as text.
    pub fn data(mut self, data: impl Into<Value>) -> Summon {
        self.0["data"] = data.into();
        self
    }

    /// Where it looks.
    pub fn rotation(mut self, rotation: Rotation) -> Summon {
        self.0["rotation"] = json!(rotation);
        self
    }

    /// Does it.
    pub fn run(self) -> Result<Uuid> {
        if self.0["type"].as_str().is_some_and(|t| t.trim_start_matches("minecraft:") == "lightning_bolt") {
            return Err(Error::new("entity.summon: lightning is gone at once; use entity::lightning"));
        }
        call_as("entity.summon", self.0)
    }
}

/// Lightning strikes.
pub fn lightning(level: Level, pos: Vec3) -> Result {
    call_as::<Value>("entity.summon", json!({"level": level, "pos": pos, "type": "minecraft:lightning_bolt"})).map(drop)
}

/// Takes an entity out of the world. It doesn't die, so it drops nothing.
/// An error for a player and the ender dragon.
pub fn remove(entity: Uuid) -> Result {
    call_as("entity.remove", json!({"entity": entity}))
}

/// Moves an entity.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Rotation, Uuid, Vec3, entity};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// entity::teleport(player, Vec3::new(100.5, 70.0, 0.5)).run()?;
/// entity::teleport(player, Vec3::new(0.5, 64.0, 0.5))
///     .level(Level::Nether)
///     .rotation(Rotation::new(180.0, 0.0))
///     .run()?;
/// # Ok(()) }
/// ```
pub fn teleport(entity: Uuid, pos: Vec3) -> Teleport {
    Teleport(json!({"entity": entity, "pos": pos}))
}

request! {
    /// Someone to be moved: what [`teleport`] returns.
    Teleport = "entity.teleport" -> ()
}

impl Teleport {
    /// To another level. Only for players, who get there once the event is
    /// over.
    pub fn level(self, level: Level) -> Teleport {
        self.set("level", level)
    }

    /// Where it looks then. Otherwise that stays.
    pub fn rotation(self, rotation: Rotation) -> Teleport {
        self.set("rotation", rotation)
    }
}

/// How an entity moves, in blocks a tick.
pub fn velocity(entity: Uuid) -> Result<Vec3> {
    call_as("entity.velocity", json!({"entity": entity}))
}

/// Gives an entity a new velocity, in blocks a tick, from -10 to 10 each
/// way. Returns the one it has then.
pub fn set_velocity(entity: Uuid, velocity: Vec3) -> Result<Vec3> {
    call_as("entity.velocity", json!({"entity": entity, "velocity": velocity}))
}

/// Pushes an entity: adds to its velocity. Returns the one it has then.
///
/// ```no_run
/// use voxelcraft_mod::{Uuid, Vec3, entity};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// // The way they look, and a bit up.
/// let way = entity::get(player)?.rotation.direction();
/// entity::add_velocity(player, way * 1.5 + Vec3::new(0.0, 0.3, 0.0))?;
/// # Ok(()) }
/// ```
pub fn add_velocity(entity: Uuid, velocity: Vec3) -> Result<Vec3> {
    call_as("entity.velocity", json!({"entity": entity, "add": velocity}))
}

/// Hurts an entity as `/damage` does. A heart is 2. [`Hurt::run`] returns
/// whether that did anything: not in Creative, for example, nor just after
/// another hit.
///
/// ```no_run
/// use voxelcraft_mod::{Uuid, entity};
/// # fn f(victim: Uuid, witch: Uuid) -> voxelcraft_mod::Result {
/// entity::hurt(victim, 6.0).kind("minecraft:magic").by(witch).run()?;
/// # Ok(()) }
/// ```
pub fn hurt(entity: Uuid, amount: f64) -> Hurt {
    Hurt(json!({"entity": entity, "amount": amount}))
}

request! {
    /// A hit to be dealt: what [`hurt`] returns.
    Hurt = "entity.hurt" -> bool
}

impl Hurt {
    /// The type of the damage, such as `minecraft:fall`. Otherwise
    /// `minecraft:generic`.
    pub fn kind(self, kind: &str) -> Hurt {
        self.set("type", kind)
    }

    /// This player or mob did it.
    pub fn by(self, entity: Uuid) -> Hurt {
        self.set("by", entity)
    }
}

/// Heals a player or a mob, a heart by 2. Returns the health it has then.
pub fn heal(entity: Uuid, amount: f64) -> Result<f64> {
    call_as("entity.heal", json!({"entity": entity, "amount": amount}))
}

/// Everything the game keeps about an entity, as `/data get` shows it.
pub fn data(entity: Uuid) -> Result<Value> {
    call_as("entity.data", json!({"entity": entity}))
}

/// [`data`] as SNBT, which has the exact type of each number.
pub fn snbt(entity: Uuid) -> Result<String> {
    call_as("entity.data", json!({"entity": entity, "as": "snbt"}))
}

/// Merges `data` into an entity's, as `/data merge` does: an object, or SNBT
/// as text. A key with the value null is taken away. Returns whether
/// anything changed. An error for a player.
///
/// ```no_run
/// use voxelcraft_mod::{Uuid, entity, json};
/// # fn f(pig: Uuid) -> voxelcraft_mod::Result {
/// entity::merge_data(pig, json!({"NoAI": true}))?;
/// entity::merge_data(pig, "{Health:3.0f}")?;
/// # Ok(()) }
/// ```
pub fn merge_data(entity: Uuid, data: impl Into<Value>) -> Result<bool> {
    call_as("entity.merge_data", json!({"entity": entity, "data": data.into()}))
}

/// Gives a player or a mob an effect, for 30 seconds if nothing else is
/// said. [`Effect::run`] returns whether it took: not when a stronger one is
/// there already.
///
/// ```no_run
/// use voxelcraft_mod::{Uuid, entity};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// // Speed II for ten seconds.
/// entity::effect(player, "minecraft:speed").ticks(200).amplifier(1).run()?;
/// entity::clear_effect(player, "minecraft:poison")?;
/// # Ok(()) }
/// ```
pub fn effect(entity: Uuid, effect: &str) -> Effect {
    Effect(json!({"entity": entity, "effect": effect}))
}

request! {
    /// An effect to be given: what [`effect`] returns.
    Effect = "entity.effect" -> bool
}

impl Effect {
    /// How long it lasts.
    pub fn ticks(self, ticks: u32) -> Effect {
        self.set("ticks", ticks)
    }

    /// It lasts until something ends it.
    pub fn infinite(self) -> Effect {
        self.set("infinite", true)
    }

    /// How strong it is, one less than the level shown: 1 is Speed II.
    pub fn amplifier(self, amplifier: u8) -> Effect {
        self.set("amplifier", amplifier)
    }

    /// Without the bubbles around whoever has it.
    pub fn hide_particles(self) -> Effect {
        self.set("particles", false)
    }
}

/// Ends one effect of an entity, or every one with `None`. Returns whether
/// there was any.
pub fn clear_effect<'a>(entity: Uuid, effect: impl Into<Option<&'a str>>) -> Result<bool> {
    call_as("entity.clear_effect", json!({"entity": entity, "effect": effect.into()}))
}

/// An attribute of a player or a mob, such as `minecraft:max_health`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Attribute {
    /// What counts, with all that its gear and effects add.
    pub value: f64,
    /// What it starts from.
    pub base: f64,
    /// The base such an entity usually has.
    pub default: f64,
    /// What commands and mods add.
    pub modifiers: Vec<Modifier>,
}

/// Something that changes an [`Attribute`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Modifier {
    /// Its id, `<mod id>:<name>`.
    pub id: String,
    /// How much.
    pub amount: f64,
    /// What is done with the amount.
    pub operation: Operation,
}

/// How a [`Modifier`] counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// The amount is added.
    AddValue,
    /// The amount times the base is added: 0.5 is half as much again.
    AddMultipliedBase,
    /// Everything before is multiplied by 1 and the amount.
    AddMultipliedTotal,
}

/// Reads an attribute. An error when such an entity has none.
pub fn attribute(entity: Uuid, attribute: &str) -> Result<Attribute> {
    call_as("entity.attribute", json!({"entity": entity, "attribute": attribute}))
}

/// Changes an attribute. [`SetAttribute::run`] returns what it is then.
///
/// ```no_run
/// use voxelcraft_mod::entity::{self, Operation};
/// use voxelcraft_mod::{Uuid, info};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// // Two more hearts, until the modifier is removed.
/// let health = entity::set_attribute(player, "minecraft:max_health")
///     .add("my_mod:gift", 4.0, Operation::AddValue)
///     .run()?;
/// info!("{} at most now", health.value);
/// entity::set_attribute(player, "minecraft:max_health").remove("my_mod:gift").run()?;
/// # Ok(()) }
/// ```
pub fn set_attribute(entity: Uuid, attribute: &str) -> SetAttribute {
    SetAttribute(json!({"entity": entity, "attribute": attribute}))
}

request! {
    /// A change of an attribute: what [`set_attribute`] returns. Does the
    /// base first, then what is removed, then what is added.
    SetAttribute = "entity.set_attribute" -> Attribute
}

impl SetAttribute {
    /// A new base.
    pub fn base(self, base: f64) -> SetAttribute {
        self.set("base", base)
    }

    /// The usual base again.
    pub fn reset(self) -> SetAttribute {
        self.set("reset", true)
    }

    /// Takes the modifier with this id away, if it is there.
    pub fn remove(self, id: &str) -> SetAttribute {
        self.set("remove", id)
    }

    /// Adds a modifier, in place of one with the same id.
    pub fn add(self, id: &str, amount: f64, operation: Operation) -> SetAttribute {
        self.set("add", json!({"id": id, "amount": amount, "operation": operation}))
    }
}

/// Gives an entity a tag, as `/tag` does. It is saved with the entity, and
/// selectors find it. Returns whether it is new.
pub fn tag(entity: Uuid, tag: &str) -> Result<bool> {
    call_as("entity.tag", json!({"entity": entity, "tag": tag}))
}

/// Takes a tag away. Returns whether it was there.
pub fn untag(entity: Uuid, tag: &str) -> Result<bool> {
    call_as("entity.untag", json!({"entity": entity, "tag": tag}))
}

/// Sets an entity on another one of its level, which can't be a player.
/// Returns whether anything changed.
pub fn ride(entity: Uuid, vehicle: Uuid) -> Result<bool> {
    call_as("entity.ride", json!({"entity": entity, "vehicle": vehicle}))
}

/// Has an entity get off what it rides. Returns whether it rode anything.
pub fn dismount(entity: Uuid) -> Result<bool> {
    call_as("entity.ride", json!({"entity": entity, "vehicle": null}))
}
