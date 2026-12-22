//! The world's blocks and what lies between them: reading and changing
//! blocks, light and biomes, looking along a line, blasts and dropped items.
//!
//! Server code only, and all but [`state_id`] wait for
//! [`ServerStart`](crate::event::ServerStart) and don't work in before
//! events. Only loaded chunks are read and changed; anywhere else is an
//! [`Error`](crate::Error).
//!
//! ```no_run
//! use voxelcraft_mod::{Block, BlockPos, Level, world};
//! # fn f() -> voxelcraft_mod::Result {
//! let here = BlockPos::new(10, 64, -3);
//! if world::block(Level::Overworld, here)?.id == "minecraft:oak_log" {
//!     world::set_block(Level::Overworld, here, "minecraft:air").destroy().run()?;
//! }
//! // A glass box without what was inside.
//! world::fill(Level::Overworld, here, here + BlockPos::new(4, 4, 4), "minecraft:glass").hollow().run()?;
//! # Ok(()) }
//! ```
//!
//! For many blocks there is [`block_get`](crate::block_get) and
//! [`block_set`](crate::block_set), which cost far less.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::call::request;
use crate::{Block, BlockPos, Face, Item, Level, Result, State, Uuid, Vec3, call_as};

/// The block at a place.
pub fn block(level: Level, pos: BlockPos) -> Result<Block> {
    call_as("world.block", json!({"level": level, "pos": pos}))
}

/// Sets a block as `/setblock` does, with its light and its neighbours'
/// reaction. [`SetBlock::run`] returns whether anything changed.
///
/// ```no_run
/// use voxelcraft_mod::{Block, BlockPos, Level, json, world};
/// # fn f() -> voxelcraft_mod::Result {
/// let at = BlockPos::new(10, 64, -3);
/// world::set_block(Level::Overworld, at, "minecraft:gold_block").run()?;
/// world::set_block(Level::Overworld, at.up(1), Block::new("minecraft:chest").with("facing", "east"))
///     .data(json!({"Items": [{"Slot": 0, "id": "minecraft:apple", "count": 3}]}))
///     .run()?;
/// # Ok(()) }
/// ```
pub fn set_block(level: Level, pos: BlockPos, block: impl Into<Block>) -> SetBlock {
    SetBlock(json!({"level": level, "pos": pos, "block": block.into()}))
}

request! {
    /// A block to be set: what [`set_block`] returns.
    SetBlock = "world.set_block" -> bool
}

impl SetBlock {
    /// The block there breaks first, and drops what it drops.
    pub fn destroy(self) -> SetBlock {
        self.set("mode", "destroy")
    }

    /// Only where there is air.
    pub fn keep(self) -> SetBlock {
        self.set("mode", "keep")
    }

    /// The blocks around it don't react.
    pub fn strict(self) -> SetBlock {
        self.set("mode", "strict")
    }

    /// What the block keeps, such as a chest's items: an object, or SNBT as
    /// text. An error for a block that keeps nothing.
    pub fn data(self, data: impl Into<Value>) -> SetBlock {
        self.set("data", data.into())
    }
}

/// Fills the box between two corners as `/fill` does, up to 8,192 blocks.
/// [`Fill::run`] returns how many changed.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Level, world};
/// # fn f(a: BlockPos, b: BlockPos) -> voxelcraft_mod::Result {
/// let gone = world::fill(Level::Overworld, a, b, "minecraft:air").only("#minecraft:leaves").run()?;
/// # Ok(()) }
/// ```
pub fn fill(level: Level, from: BlockPos, to: BlockPos, block: impl Into<Block>) -> Fill {
    Fill(json!({"level": level, "from": from, "to": to, "block": block.into()}))
}

request! {
    /// A box to be filled: what [`fill`] returns.
    Fill = "world.fill" -> u32
}

impl Fill {
    /// The blocks there break first, and drop what they drop. At most 2,048.
    pub fn destroy(self) -> Fill {
        self.set("mode", "destroy")
    }

    /// Only the walls, floor and ceiling, with air inside.
    pub fn hollow(self) -> Fill {
        self.set("mode", "hollow")
    }

    /// Only the walls, floor and ceiling. The inside stays as it was.
    pub fn outline(self) -> Fill {
        self.set("mode", "outline")
    }

    /// Only where there is air.
    pub fn keep(self) -> Fill {
        self.set("mode", "keep")
    }

    /// The blocks around don't react. Costs less.
    pub fn strict(self) -> Fill {
        self.set("mode", "strict")
    }

    /// Only in place of this block, or of those with a tag such as
    /// `#minecraft:logs`. Not together with [`keep`](Fill::keep).
    pub fn only(self, block: impl Into<Block>) -> Fill {
        self.set("filter", block.into())
    }
}

/// The number [`block_get`](crate::block_get) and
/// [`block_set`](crate::block_set) have for a block until the game is
/// closed. Works at any time, so ask once, while the mod starts.
///
/// ```no_run
/// use voxelcraft_mod::{Handlers, Result, State, world};
///
/// struct Mod {
///     stone: State,
/// }
///
/// fn start(on: &mut Handlers<Mod>) -> Result<Mod> {
///     Ok(Mod { stone: world::state_id("minecraft:stone")? })
/// }
/// ```
pub fn state_id(block: impl Into<Block>) -> Result<State> {
    call_as("world.state_id", json!({"block": block.into()}))
}

/// What a block keeps besides its properties, such as a chest's items or a
/// sign's text, as `/data get` shows it. `None` for a block that keeps
/// nothing.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Level, json, world};
/// # fn f() -> voxelcraft_mod::Result {
/// let chest = BlockPos::new(10, 64, -3);
/// if let Some(data) = world::block_data(Level::Overworld, chest)? {
///     let stacks = data["Items"].as_array().map_or(0, Vec::len);
///     world::set_block_data(Level::Overworld, chest, json!({"CustomName": format!("{stacks} stacks")}))?;
/// }
/// # Ok(()) }
/// ```
pub fn block_data(level: Level, pos: BlockPos) -> Result<Option<Value>> {
    call_as("world.block_data", json!({"level": level, "pos": pos}))
}

/// [`block_data`] as SNBT, which has the exact type of each number.
pub fn block_snbt(level: Level, pos: BlockPos) -> Result<Option<String>> {
    call_as("world.block_data", json!({"level": level, "pos": pos, "as": "snbt"}))
}

/// Merges `data` into what a block keeps, as `/data merge` does: an object,
/// or SNBT as text. A key with the value null is taken away. Returns whether
/// anything changed.
pub fn set_block_data(level: Level, pos: BlockPos, data: impl Into<Value>) -> Result<bool> {
    call_as("world.set_block_data", json!({"level": level, "pos": pos, "data": data.into()}))
}

/// The id of a place's biome, such as `minecraft:plains`.
pub fn biome(level: Level, pos: BlockPos) -> Result<String> {
    call_as("world.biome", json!({"level": level, "pos": pos}))
}

/// The light at a place, each from 0 to 15.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Light {
    /// From torches and other blocks.
    pub block: u8,
    /// From the sky at noon. `None` where the game has no light yet.
    pub sky: Option<u8>,
    /// The brighter of the two at this time of day and in this weather.
    /// `None` where the game has no light yet.
    pub now: Option<u8>,
}

/// How light it is at a place.
pub fn light(level: Level, pos: BlockPos) -> Result<Light> {
    call_as("world.light", json!({"level": level, "pos": pos}))
}

/// Which blocks [`height`] looks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeightMap {
    /// What one can't walk through, and water and lava.
    #[default]
    MotionBlocking,
    /// The same without leaves.
    MotionBlockingNoLeaves,
    /// What one can't walk through, so the ground below water.
    OceanFloor,
    /// Anything but air.
    WorldSurface,
}

/// The y just above the highest block of a column, or the bottom of the level
/// where there is none. Without a `map` it goes by
/// [`HeightMap::MotionBlocking`].
///
/// ```no_run
/// use voxelcraft_mod::world::{self, HeightMap};
/// use voxelcraft_mod::{BlockPos, Level};
/// # fn f() -> voxelcraft_mod::Result {
/// let ground = BlockPos::new(8, world::height(Level::Overworld, 8, 8, None)?, 8);
/// let below_trees = world::height(Level::Overworld, 8, 8, HeightMap::MotionBlockingNoLeaves)?;
/// # Ok(()) }
/// ```
pub fn height(level: Level, x: i32, z: i32, map: impl Into<Option<HeightMap>>) -> Result<i32> {
    call_as("world.height", json!({"level": level, "x": x, "z": z, "map": map.into()}))
}

/// Whether the block at a place can be read and changed. False, and no
/// error, for a place outside the world.
pub fn is_loaded(level: Level, pos: BlockPos) -> Result<bool> {
    call_as("world.is_loaded", json!({"level": level, "pos": pos}))
}

/// What [`raycast`] met.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "hit", rename_all = "lowercase")]
pub enum Hit {
    /// A block.
    Block(BlockHit),
    /// A player, a mob or another entity, only after
    /// [`entities`](Raycast::entities).
    Entity(EntityHit),
}

impl Hit {
    /// The exact place it was met at.
    pub fn point(&self) -> Vec3 {
        match self {
            Hit::Block(b) => b.point,
            Hit::Entity(e) => e.point,
        }
    }
}

/// A block that [`raycast`] met.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct BlockHit {
    /// Its place.
    pub pos: BlockPos,
    /// The block.
    pub block: Block,
    /// The side it was met from. `None` when the line began inside it.
    pub face: Option<Face>,
    /// The exact place it was met at.
    pub point: Vec3,
    /// How far from the start that is.
    pub distance: f64,
}

/// An entity that [`raycast`] met.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct EntityHit {
    /// The entity.
    pub entity: Uuid,
    /// Its type, such as `minecraft:pig`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The exact place it was met at.
    pub point: Vec3,
    /// How far from the start that is.
    pub distance: f64,
}

/// Looks along a straight line for the first thing it meets, as a player's
/// crosshair does. It goes 64 blocks far. [`Raycast::run`] returns `None`
/// when nothing is there.
///
/// ```no_run
/// use voxelcraft_mod::world::{self, Hit};
/// use voxelcraft_mod::{Uuid, Vec3, entity};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// // What a player looks at.
/// let me = entity::get(player)?;
/// let eyes = me.pos + Vec3::new(0.0, 1.62, 0.0);
/// let seen = world::raycast(me.level, eyes, me.rotation.direction()).entities().ignore([player]).run()?;
/// match seen {
///     Some(Hit::Entity(e)) => voxelcraft_mod::info!("a {}", e.kind),
///     Some(Hit::Block(b)) => voxelcraft_mod::info!("{} at {:?}", b.block, b.pos),
///     None => {}
/// }
/// # Ok(()) }
/// ```
pub fn raycast(level: Level, from: Vec3, direction: Vec3) -> Raycast {
    Raycast(json!({"level": level, "from": from, "direction": direction}))
}

request! {
    /// A line to look along: what [`raycast`] returns.
    Raycast = "world.raycast" -> Option<Hit>
}

impl Raycast {
    /// Looks this many blocks far, up to 256.
    pub fn distance(self, blocks: f64) -> Raycast {
        self.set("distance", blocks)
    }

    /// Stops at water and lava too.
    pub fn fluids(self) -> Raycast {
        self.set("fluids", true)
    }

    /// Stops at players, mobs, boats and the like too.
    pub fn entities(self) -> Raycast {
        self.set("entities", true)
    }

    /// Goes through these entities, at most 16: often the one that looks.
    pub fn ignore(self, entities: impl IntoIterator<Item = Uuid>) -> Raycast {
        self.set("ignore", Vec::from_iter(entities))
    }
}

/// Sets off a blast. A creeper's has the power 3, TNT's 4; the most is 12.
/// It goes off once the mods have heard the events there are now. If much
/// more has come near it by then than the mod has fuel for, it doesn't, and
/// the log says so.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Uuid, Vec3, world};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// world::explode(Level::Overworld, Vec3::new(0.5, 64.0, 0.5), 4.0).keep_blocks().by(player).run()?;
/// # Ok(()) }
/// ```
pub fn explode(level: Level, pos: Vec3, power: f64) -> Explode {
    Explode(json!({"level": level, "pos": pos, "power": power}))
}

request! {
    /// A blast to be set off: what [`explode`] returns.
    Explode = "world.explode" -> ()
}

impl Explode {
    /// It sets fires.
    pub fn fire(self) -> Explode {
        self.set("fire", true)
    }

    /// It breaks no blocks.
    pub fn keep_blocks(self) -> Explode {
        self.set("break_blocks", false)
    }

    /// This player or mob gets the blame, and the credit for what it kills.
    pub fn by(self, entity: Uuid) -> Explode {
        self.set("by", entity)
    }
}

/// Drops a stack of items. [`DropItem::run`] returns the item lying there.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Item, Level, Vec3, world};
/// # fn f() -> voxelcraft_mod::Result {
/// let at = BlockPos::new(0, 65, 0).center();
/// world::drop_item(Level::Overworld, at, Item::new("minecraft:diamond").count(3)).run()?;
/// // This one flies up, and nobody gets it for a second.
/// world::drop_item(Level::Overworld, at, "minecraft:bread")
///     .velocity(Vec3::new(0.0, 0.5, 0.0))
///     .pickup_delay(20)
///     .run()?;
/// # Ok(()) }
/// ```
pub fn drop_item(level: Level, pos: Vec3, item: impl Into<Item>) -> DropItem {
    DropItem(json!({"level": level, "pos": pos, "item": item.into()}))
}

request! {
    /// An item to be dropped: what [`drop_item`] returns.
    DropItem = "world.drop_item" -> Uuid
}

impl DropItem {
    /// How it flies off, in blocks a tick. Otherwise it hops to a random
    /// side.
    pub fn velocity(self, velocity: Vec3) -> DropItem {
        self.set("velocity", velocity)
    }

    /// How many ticks pass before it can be picked up. Otherwise 10; 32,767
    /// is never.
    pub fn pickup_delay(self, ticks: u32) -> DropItem {
        self.set("pickup_delay", ticks)
    }
}

/// Where some blocks are in the box between two corners, up to 64 blocks
/// each way. `blocks` may have tags too. It finds up to `limit` of them, 64
/// without one and 4,096 at most, from the lowest z, then the lowest y.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Level, world};
/// # fn f() -> voxelcraft_mod::Result {
/// let (from, to) = (BlockPos::new(-16, 0, -16), BlockPos::new(15, 63, 15));
/// let logs = world::find_blocks(Level::Overworld, from, to, ["#minecraft:logs"], 500)?;
/// # Ok(()) }
/// ```
pub fn find_blocks(
    level: Level,
    from: BlockPos,
    to: BlockPos,
    blocks: impl IntoIterator<Item = impl Into<Block>>,
    limit: impl Into<Option<u32>>,
) -> Result<Vec<BlockPos>> {
    let blocks: Vec<Block> = blocks.into_iter().map(Into::into).collect();
    call_as(
        "world.find_blocks",
        json!({"level": level, "from": from, "to": to, "block": blocks, "limit": limit.into()}),
    )
}
