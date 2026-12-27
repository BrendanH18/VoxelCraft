//! Blocks, items, places, levels and players, in the forms events and
//! operations use.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::{Add, Mul, Sub};
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Error, raw};

/// A block with its properties.
///
/// ```
/// use voxelcraft_mod::{Block, json};
///
/// let stairs = Block::new("minecraft:oak_stairs").with("facing", "north").with("half", "top");
/// assert_eq!(stairs, Block::from("minecraft:oak_stairs[facing=north,half=top]"));
/// assert_eq!(stairs.get("facing"), Some("north"));
/// assert_eq!(
///     json!(stairs),
///     json!({"id": "minecraft:oak_stairs", "properties": {"facing": "north", "half": "top"}})
/// );
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Block {
    /// `minecraft:stone`, or `<mod id>:<name>` for a mod's.
    pub id: String,
    /// Such as `facing` and `lit`. A block the game sends has all of them. In
    /// one you send, those left out are the block's defaults.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, String>,
}

impl Block {
    /// A block with its default properties.
    pub fn new(id: impl Into<String>) -> Block {
        Block { id: id.into(), properties: BTreeMap::new() }
    }

    /// The same block with one property set.
    #[must_use]
    pub fn with(mut self, property: impl Into<String>, value: impl ToString) -> Block {
        self.properties.insert(property.into(), value.to_string());
        self
    }

    /// The value of a property.
    pub fn get(&self, property: &str) -> Option<&str> {
        self.properties.get(property).map(String::as_str)
    }
}

impl From<&str> for Block {
    /// `minecraft:stone` or `minecraft:furnace[lit=true]`. What isn't a block
    /// is only found out by the game.
    fn from(text: &str) -> Block {
        let Some((id, rest)) = text.strip_suffix(']').and_then(|t| t.split_once('[')) else { return Block::new(text) };
        let pairs = rest.split(',').filter_map(|p| p.split_once('='));
        Block { id: id.into(), properties: pairs.map(|(k, v)| (k.trim().into(), v.trim().into())).collect() }
    }
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.id)?;
        for (i, (key, value)) in self.properties.iter().enumerate() {
            write!(f, "{}{key}={value}", if i == 0 { '[' } else { ',' })?;
        }
        if self.properties.is_empty() { Ok(()) } else { f.write_str("]") }
    }
}

/// A stack of items. An empty slot is `None` of an `Option<Item>`.
///
/// ```
/// use voxelcraft_mod::{Item, json};
///
/// let bread = Item::new("minecraft:bread").count(3);
/// assert_eq!(json!(bread), json!({"id": "minecraft:bread", "count": 3}));
///
/// let worn = Item::new("minecraft:iron_sword").with("minecraft:damage", 20);
/// assert_eq!(worn.components["minecraft:damage"], 20);
/// ```
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// `minecraft:diamond`, or `<mod id>:<name>` for a mod's.
    pub id: String,
    /// How many there are.
    #[serde(default = "one")]
    pub count: u32,
    /// The item's components as `/data` shows them, such as
    /// `minecraft:damage`.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub components: Map<String, Value>,
}

fn one() -> u32 {
    1
}

impl Item {
    /// One of an item.
    pub fn new(id: impl Into<String>) -> Item {
        Item { id: id.into(), count: 1, components: Map::new() }
    }

    /// The same item, this many of it.
    #[must_use]
    pub fn count(mut self, count: u32) -> Item {
        self.count = count;
        self
    }

    /// The same item with one component set.
    #[must_use]
    pub fn with(mut self, component: impl Into<String>, value: impl Into<Value>) -> Item {
        self.components.insert(component.into(), value.into());
        self
    }
}

impl From<&str> for Item {
    /// One of `minecraft:bread`.
    fn from(id: &str) -> Item {
        Item::new(id)
    }
}

/// The place of a block.
///
/// ```
/// use voxelcraft_mod::{BlockPos, json};
///
/// let door = BlockPos::new(10, 64, -3);
/// assert_eq!(door + BlockPos::new(0, 1, 0), door.up(1));
/// assert_eq!(json!(door), json!([10, 64, -3]));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(from = "[i32; 3]", into = "[i32; 3]")]
pub struct BlockPos {
    /// Blocks east.
    pub x: i32,
    /// The height.
    pub y: i32,
    /// Blocks south.
    pub z: i32,
}

impl BlockPos {
    /// The block at these coordinates.
    pub const fn new(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    /// The place this many blocks higher, or lower with a number below 0.
    #[must_use]
    pub const fn up(self, blocks: i32) -> BlockPos {
        BlockPos::new(self.x, self.y.wrapping_add(blocks), self.z)
    }

    /// The middle of the block.
    pub fn center(self) -> Vec3 {
        let [x, y, z] = [self.x, self.y, self.z].map(|n| f64::from(n) + 0.5);
        Vec3 { x, y, z }
    }
}

impl From<[i32; 3]> for BlockPos {
    fn from([x, y, z]: [i32; 3]) -> BlockPos {
        BlockPos { x, y, z }
    }
}

impl From<BlockPos> for [i32; 3] {
    fn from(p: BlockPos) -> [i32; 3] {
        [p.x, p.y, p.z]
    }
}

impl Add for BlockPos {
    type Output = BlockPos;

    fn add(self, o: BlockPos) -> BlockPos {
        BlockPos::new(self.x.wrapping_add(o.x), self.y.wrapping_add(o.y), self.z.wrapping_add(o.z))
    }
}

impl Sub for BlockPos {
    type Output = BlockPos;

    fn sub(self, o: BlockPos) -> BlockPos {
        BlockPos::new(self.x.wrapping_sub(o.x), self.y.wrapping_sub(o.y), self.z.wrapping_sub(o.z))
    }
}

/// An exact place, such as a player's feet.
///
/// ```
/// use voxelcraft_mod::{BlockPos, Vec3};
///
/// let feet = Vec3::new(-0.5, 64.0, 3.25);
/// assert_eq!(feet.block(), BlockPos::new(-1, 64, 3));
/// assert_eq!(feet.distance(Vec3::new(-0.5, 67.0, 7.25)), 5.0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(from = "[f64; 3]", into = "[f64; 3]")]
pub struct Vec3 {
    /// Blocks east.
    pub x: f64,
    /// The height.
    pub y: f64,
    /// Blocks south.
    pub z: f64,
}

impl Vec3 {
    /// The place at these coordinates.
    pub const fn new(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3 { x, y, z }
    }

    /// The block this place is in.
    pub fn block(self) -> BlockPos {
        BlockPos::new(self.x.floor() as i32, self.y.floor() as i32, self.z.floor() as i32)
    }

    /// How far it is to another place, in blocks.
    pub fn distance(self, to: Vec3) -> f64 {
        let d = self - to;
        (d.x * d.x + d.y * d.y + d.z * d.z).sqrt()
    }
}

impl From<[f64; 3]> for Vec3 {
    fn from([x, y, z]: [f64; 3]) -> Vec3 {
        Vec3 { x, y, z }
    }
}

impl From<Vec3> for [f64; 3] {
    fn from(p: Vec3) -> [f64; 3] {
        [p.x, p.y, p.z]
    }
}

impl Add for Vec3 {
    type Output = Vec3;

    fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Vec3;

    fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Vec3;

    /// As far that way, times `by`.
    fn mul(self, by: f64) -> Vec3 {
        Vec3::new(self.x * by, self.y * by, self.z * by)
    }
}

/// Where something looks, in degrees as F3 shows them.
///
/// ```
/// use voxelcraft_mod::{Rotation, Vec3, json};
///
/// let east = Rotation::new(-90.0, 0.0);
/// assert!(east.direction().distance(Vec3::new(1.0, 0.0, 0.0)) < 1e-9);
/// assert_eq!(json!(east), json!([-90.0, 0.0]));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(from = "[f64; 2]", into = "[f64; 2]")]
pub struct Rotation {
    /// Around: 0 is south, 90 west, 180 north and -90 east.
    pub yaw: f64,
    /// Up and down: -90 is straight up, 90 straight down.
    pub pitch: f64,
}

impl Rotation {
    /// These two angles.
    pub const fn new(yaw: f64, pitch: f64) -> Rotation {
        Rotation { yaw, pitch }
    }

    /// One block that way.
    pub fn direction(self) -> Vec3 {
        let ((sin, cos), (down, flat)) = (self.yaw.to_radians().sin_cos(), self.pitch.to_radians().sin_cos());
        Vec3::new(-sin * flat, -down, cos * flat)
    }
}

impl From<[f64; 2]> for Rotation {
    fn from([yaw, pitch]: [f64; 2]) -> Rotation {
        Rotation { yaw, pitch }
    }
}

impl From<Rotation> for [f64; 2] {
    fn from(r: Rotation) -> [f64; 2] {
        [r.yaw, r.pitch]
    }
}

/// A side of a block.
///
/// ```
/// use voxelcraft_mod::{BlockPos, Face};
///
/// let clicked = BlockPos::new(4, 64, 4);
/// assert_eq!(clicked + Face::Up.offset(), clicked.up(1));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    /// The bottom.
    Down,
    /// The top.
    Up,
    /// Towards smaller z.
    North,
    /// Towards larger z.
    South,
    /// Towards smaller x.
    West,
    /// Towards larger x.
    East,
}

impl Face {
    /// The way to the block at this side.
    pub const fn offset(self) -> BlockPos {
        match self {
            Face::Down => BlockPos::new(0, -1, 0),
            Face::Up => BlockPos::new(0, 1, 0),
            Face::North => BlockPos::new(0, 0, -1),
            Face::South => BlockPos::new(0, 0, 1),
            Face::West => BlockPos::new(-1, 0, 0),
            Face::East => BlockPos::new(1, 0, 0),
        }
    }
}

/// One of a player's hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hand {
    /// The one with the selected slot of the hotbar.
    Main,
    /// The other.
    Off,
}

/// One of the world's levels: the game's own three, or one that a data pack
/// or a player made.
///
/// ```
/// use voxelcraft_mod::{Level, json};
/// assert_eq!(json!(Level::Nether), json!("minecraft:the_nether"));
///
/// let rooms: Level = "workshop:rooms/blue_floor".parse().unwrap();
/// assert_eq!(rooms.id(), "workshop:rooms/blue_floor");
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// `minecraft:overworld`
    #[default]
    Overworld,
    /// `minecraft:the_nether`
    Nether,
    /// `minecraft:the_end`
    End,
    /// Any other, made by parsing its id.
    Custom(CustomLevel),
}

/// The id of a level that isn't one of the game's own: [`Level::Custom`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CustomLevel(&'static str);

impl fmt::Debug for CustomLevel {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Debug::fmt(self.0, f)
    }
}

impl CustomLevel {
    /// Each id is kept once for as long as the mod runs, so a level is as
    /// cheap to copy as a number. A world has few.
    fn named(id: &str) -> CustomLevel {
        static IDS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let mut ids = IDS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = ids.get(id) {
            return CustomLevel(known);
        }
        let kept: &'static str = Box::leak(id.into());
        ids.insert(kept);
        CustomLevel(kept)
    }

    /// The game's number for it, asked once. `None` if there is no such level.
    fn number(self) -> Option<i32> {
        static NUMBERS: Mutex<BTreeMap<&'static str, i32>> = Mutex::new(BTreeMap::new());
        let mut numbers = NUMBERS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(&n) = numbers.get(self.0) {
            return Some(n);
        }
        let n = raw::level_number(self.0)?;
        numbers.insert(self.0, n);
        Some(n)
    }
}

impl Level {
    /// The game's own three.
    pub const ALL: [Level; 3] = [Level::Overworld, Level::Nether, Level::End];

    /// Its id, such as `minecraft:overworld`.
    pub const fn id(self) -> &'static str {
        match self {
            Level::Overworld => "minecraft:overworld",
            Level::Nether => "minecraft:the_nether",
            Level::End => "minecraft:the_end",
            Level::Custom(level) => level.0,
        }
    }

    /// What [`block_get`](crate::block_get) and
    /// [`block_set`](crate::block_set) name it by.
    pub(crate) fn number(self) -> Option<i32> {
        match self {
            Level::Overworld => Some(0),
            Level::Nether => Some(1),
            Level::End => Some(2),
            Level::Custom(level) => level.number(),
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.id())
    }
}

impl FromStr for Level {
    type Err = Error;

    /// Reads a whole id, such as `minecraft:the_end`. Whether the world has
    /// such a level only shows when it is used.
    fn from_str(id: &str) -> Result<Level, Error> {
        if let Some(level) = Level::ALL.into_iter().find(|l| l.id() == id) {
            return Ok(level);
        }
        match id.split_once(':') {
            Some((space, path)) if !space.is_empty() && !path.is_empty() => Ok(Level::Custom(CustomLevel::named(id))),
            _ => Err(Error::new(format!("\"{id}\" is no level's id"))),
        }
    }
}

impl Serialize for Level {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for Level {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Level, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// What a player or an entity is known by. A player's stays the same as long
/// as their name does, so it can be stored.
///
/// ```
/// use voxelcraft_mod::Uuid;
///
/// let id: Uuid = "0F1E2D3C-4b5a-6978-8796-a5b4c3d2e1f0".parse().unwrap();
/// assert_eq!(id.to_string(), "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0");
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(pub u128);

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let n = self.0;
        let (a, b, c) = (n >> 96, (n >> 80) & 0xffff, (n >> 64) & 0xffff);
        write!(f, "{a:08x}-{b:04x}-{c:04x}-{:04x}-{:012x}", (n >> 48) & 0xffff, n & 0xffff_ffff_ffff)
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Uuid {
    type Err = Error;

    fn from_str(text: &str) -> Result<Uuid, Error> {
        let bytes = text.as_bytes();
        let dashes = [8, 13, 18, 23];
        let mut n = (bytes.len() == 36).then_some(0u128);
        for (i, b) in bytes.iter().enumerate() {
            n = match char::from(*b).to_digit(16) {
                Some(digit) if !dashes.contains(&i) => n.map(|n| n << 4 | u128::from(digit)),
                None if dashes.contains(&i) && *b == b'-' => n,
                _ => None,
            };
        }
        n.map(Uuid).ok_or_else(|| Error::new(format!("\"{text}\" isn't a UUID")))
    }
}

impl Serialize for Uuid {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Uuid {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(d)?;
        text.parse().map_err(D::Error::custom)
    }
}
