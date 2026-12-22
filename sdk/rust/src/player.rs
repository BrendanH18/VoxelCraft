//! The players in the game: what they have, and what they read.
//!
//! A player is named by the [`Uuid`] events have. What only shows something
//! takes several too, or [`Everyone`]. Server code only.
//!
//! ```
//! use voxelcraft_mod::event::PlayerJoin;
//! use voxelcraft_mod::player::{self, Everyone};
//! use voxelcraft_mod::text::{Color, Text};
//! use voxelcraft_mod::{Handlers, Item, Result};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     on.event(|_, e: PlayerJoin| -> Result {
//!         player::give(e.player, Item::new("minecraft:bread").count(5))?;
//!         player::message(Everyone, Text::new(e.name).color(Color::GOLD).push(" brought bread"))?;
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! # let mut game = voxelcraft_mod::testing::Game::server(start);
//! # game.send(serde_json::json!({"event": "player.join", "name": "Ada", "level": "minecraft:overworld",
//! #     "player": "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0", "pos": [0.5, 64.0, 0.5]}));
//! # assert_eq!(game.trouble(), [""; 0]);
//! ```
//!
//! What changes a player's body or items is an error while they are dead.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

use crate::text::Text;
use crate::{BlockPos, Error, Item, Level, Result, Rotation, Uuid, Vec3, call_as};

/// Who reads something: a player, a list of players, or [`Everyone`].
#[diagnostic::on_unimplemented(
    message = "`{Self}` doesn't name players",
    note = "a `Uuid`, a list of them (`&[Uuid]`, `&Vec<Uuid>`, `[Uuid; 2]`) and `Everyone` do"
)]
pub trait Audience {
    /// The arguments of an operation, with these players in them.
    #[doc(hidden)]
    fn and(self, args: Value) -> Value;
}

/// Who gets a menu or a dialog: a player or a list of players.
#[diagnostic::on_unimplemented(
    message = "`{Self}` doesn't name players one by one",
    note = "a `Uuid` and a list of them (`&[Uuid]`, `&Vec<Uuid>`, `[Uuid; 2]`) do"
)]
pub trait Players: Audience {}

/// Every player who is in the game now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Everyone;

fn with(mut args: Value, key: &str, value: Value) -> Value {
    args[key] = value;
    args
}

impl Audience for Everyone {
    fn and(self, args: Value) -> Value {
        with(args, "all", true.into())
    }
}

impl Audience for Uuid {
    fn and(self, args: Value) -> Value {
        with(args, "player", json!(self))
    }
}

impl Players for Uuid {}

macro_rules! lists {
    ($(($($n:tt)*) $list:ty,)*) => {$(
        impl $($n)* Audience for $list {
            fn and(self, args: Value) -> Value {
                with(args, "players", json!(self[..]))
            }
        }

        impl $($n)* Players for $list {}
    )*};
}

lists! {
    () &[Uuid],
    () &Vec<Uuid>,
    () Vec<Uuid>,
    (<const N: usize>) [Uuid; N],
    (<const N: usize>) &[Uuid; N],
}

/// How someone plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The one whose world it is.
    Host,
    /// On the host's screen too, in split screen.
    Seat,
    /// Over the network.
    Guest,
    /// A program that plays. It reads nothing and has no menus.
    Agent,
}

/// What a player can do to the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    /// The usual.
    Survival,
    /// Has everything, and nothing hurts.
    Creative,
    /// Can't break blocks.
    Adventure,
    /// Flies through walls and touches nothing.
    Spectator,
}

/// The short form of a player, which [`list`] has.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Player {
    /// The player.
    pub player: Uuid,
    /// The player's name.
    pub name: String,
    /// How they play.
    pub kind: Kind,
    /// Which commands they may use: 0 for the usual ones, 2 for cheats, to 4
    /// for all.
    pub permission: u8,
    /// The level they are in or on the way to.
    pub level: Level,
    /// They are there. False while they are on the way.
    pub in_level: bool,
    /// Where their feet are.
    pub pos: Vec3,
    /// 20 for ten hearts.
    pub health: f64,
    /// They are dead and haven't respawned.
    pub dead: bool,
    /// Their game mode.
    pub game_mode: GameMode,
}

/// Everything about a player, from [`get`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Details {
    /// The player.
    pub player: Uuid,
    /// The player's name.
    pub name: String,
    /// How they play.
    pub kind: Kind,
    /// Which commands they may use: 0 for the usual ones, 2 for cheats, to 4
    /// for all.
    pub permission: u8,
    /// The level they are in or on the way to.
    pub level: Level,
    /// They are there. False while they are on the way.
    pub in_level: bool,
    /// Where their feet are.
    pub pos: Vec3,
    /// Where they look.
    pub rotation: Rotation,
    /// 20 for ten hearts.
    pub health: f64,
    /// What it is when they are well.
    pub max_health: f64,
    /// They are dead and haven't respawned.
    pub dead: bool,
    /// Their game mode.
    pub game_mode: GameMode,
    /// 20 for ten drumsticks.
    pub food: f64,
    /// How much of their food lasts longer.
    pub saturation: f64,
    /// Their experience.
    pub experience: Experience,
    /// The hotbar slot in their hand, from 0.
    pub selected: u8,
    /// They sneak.
    pub sneaking: bool,
    /// They sprint.
    pub sprinting: bool,
    /// They fly, as in creative mode.
    pub flying: bool,
    /// They stand on something.
    pub on_ground: bool,
    /// What is in their hand.
    pub main_hand: Option<Item>,
    /// What is in their other hand.
    pub off_hand: Option<Item>,
}

/// Every player in the game.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Uuid, player};
/// # fn f() -> voxelcraft_mod::Result {
/// let in_the_end = player::list()?.into_iter().filter(|p| p.level == Level::End);
/// let in_the_end: Vec<Uuid> = in_the_end.map(|p| p.player).collect();
/// player::message(&in_the_end, "The dragon is awake")?;
/// # Ok(()) }
/// ```
pub fn list() -> Result<Vec<Player>> {
    call_as("player.list", Value::Null)
}

/// Everything about a player.
pub fn get(player: Uuid) -> Result<Details> {
    call_as("player.get", json!({"player": player}))
}

/// Writes a line into their chat. Returns how many can read it: agents
/// can't.
pub fn message(to: impl Audience, text: impl Into<Text>) -> Result<usize> {
    call_as("player.message", to.and(json!({"text": text.into()})))
}

/// Shows a line over their hotbar for a moment. Returns how many can read
/// it.
pub fn actionbar(to: impl Audience, text: impl Into<Text>) -> Result<usize> {
    call_as("player.actionbar", to.and(json!({"text": text.into()})))
}

/// Large words in the middle of the screen, for [`title`]. A text is one
/// too. `Title::default()` has no words, so what is given to it only changes
/// the subtitle or the times.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Title {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    times: Option<[u32; 3]>,
    clear: bool,
    reset: bool,
}

impl Title {
    /// These words.
    pub fn new(title: impl Into<Text>) -> Title {
        Title { title: Some(title.into()), ..Title::default() }
    }

    /// Takes away the title that is there. What else is given comes after.
    pub fn clear() -> Title {
        Title { clear: true, ..Title::default() }
    }

    /// Takes away the title that is there and forgets its subtitle and
    /// times. What else is given comes after.
    pub fn reset() -> Title {
        Title { reset: true, ..Title::default() }
    }

    /// Smaller words under it. They only show with a title, this one or a
    /// later one.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Text>) -> Title {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// The ticks it takes to appear, to stay and to go. They hold for later
    /// titles too. Without them it is 10, 70 and 20.
    #[must_use]
    pub fn times(mut self, appear: u32, stay: u32, go: u32) -> Title {
        self.times = Some([appear, stay, go]);
        self
    }
}

impl<T: Into<Text>> From<T> for Title {
    fn from(title: T) -> Title {
        Title::new(title)
    }
}

/// Shows large words in the middle of their screen. Returns how many can
/// read them.
///
/// ```no_run
/// use voxelcraft_mod::player::{self, Everyone, Title};
/// # fn f(winner: voxelcraft_mod::Uuid) -> voxelcraft_mod::Result {
/// player::title(Everyone, "It's over")?;
/// player::title(winner, Title::new("You won").subtitle("Nobody was faster").times(5, 100, 20))?;
/// # Ok(()) }
/// ```
pub fn title(to: impl Audience, title: impl Into<Title>) -> Result<usize> {
    call_as("player.title", to.and(json!(title.into())))
}

/// What became of items that were given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Given {
    /// How many are in the inventory.
    pub given: u32,
    /// How many were dropped in front of the player.
    pub dropped: u32,
    /// How many there was no room for. The player doesn't have these.
    pub left: u32,
}

fn hand_over(player: Uuid, item: Item, drop: bool) -> Result<Given> {
    // More than a stack is fine as the operation's count, not as the item's.
    let count = item.count;
    call_as("player.give", json!({"player": player, "item": item.count(1), "count": count, "drop": drop}))
}

/// Puts items into a player's inventory, up to 100 stacks. Where there is no
/// room, [`Given::left`] says how many are missing.
pub fn give(player: Uuid, item: Item) -> Result<Given> {
    hand_over(player, item, false)
}

/// Puts items into a player's inventory, and drops what has no room in front
/// of them. In a level that is full of entities the rest is
/// [`Given::left`].
pub fn give_or_drop(player: Uuid, item: Item) -> Result<Given> {
    hand_over(player, item, true)
}

/// Which items to take, and how many, for [`take`]. The name of an item is
/// one too: one of it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Take {
    item: Wanted,
    count: u32,
    all: bool,
    whole: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
enum Wanted {
    Like(String),
    Exactly(Item),
}

impl Take {
    /// One item that matches `item`, which is what `/clear` takes: an id, a
    /// tag such as `#minecraft:logs`, or `*` for anything, with tests of
    /// components if they matter: `minecraft:bow[damage=0]`.
    pub fn new(item: impl Into<String>) -> Take {
        Take { item: Wanted::Like(item.into()), count: 1, all: false, whole: false }
    }

    /// This item with exactly these components, as many as its count says.
    pub fn exactly(item: Item) -> Take {
        let count = item.count;
        Take { item: Wanted::Exactly(item.count(1)), count, all: false, whole: false }
    }

    /// This many, or as many as there are.
    #[must_use]
    pub fn count(mut self, count: u32) -> Take {
        self.count = count;
        self
    }

    /// All of them.
    #[must_use]
    pub fn all(mut self) -> Take {
        self.all = true;
        self
    }

    /// All that are asked for, or nothing if there are fewer: a price.
    #[must_use]
    pub fn whole(mut self) -> Take {
        self.whole = true;
        self
    }
}

impl From<&str> for Take {
    fn from(item: &str) -> Take {
        Take::new(item)
    }
}

impl From<String> for Take {
    fn from(item: String) -> Take {
        Take::new(item)
    }
}

/// What became of items that were taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Taken {
    /// How many the mod has now.
    pub taken: u32,
    /// How many such items the player still has.
    pub left: u32,
}

/// Takes items from a player's inventory, armour, hands and mouse.
///
/// ```no_run
/// use voxelcraft_mod::Item;
/// use voxelcraft_mod::player::{self, Take};
/// # fn f(buyer: voxelcraft_mod::Uuid) -> voxelcraft_mod::Result {
/// let paid = player::take(buyer, Take::new("minecraft:emerald").count(5).whole())?;
/// if paid.taken == 5 {
///     player::give_or_drop(buyer, Item::new("minecraft:diamond"))?;
/// }
/// # Ok(()) }
/// ```
pub fn take(player: Uuid, items: impl Into<Take>) -> Result<Taken> {
    call_as("player.take", player.and(json!(items.into())))
}

/// How many of an item a player has where [`take`] would find it.
pub fn count(player: Uuid, item: impl Into<Take>) -> Result<u32> {
    let none = Take { count: 0, all: false, ..item.into() };
    take(player, none).map(|t| t.left)
}

/// One of a player's slots.
///
/// ```
/// use voxelcraft_mod::player::Slot;
///
/// assert_eq!(Slot::Hotbar(0).to_string(), "hotbar.0");
/// assert_eq!("armor.head".parse(), Ok(Slot::Head));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    /// `hotbar.0` to `hotbar.8`.
    Hotbar(u8),
    /// The three rows above the hotbar, `inventory.0` to `inventory.26`.
    Inventory(u8),
    /// `armor.head`
    Head,
    /// `armor.chest`
    Chest,
    /// `armor.legs`
    Legs,
    /// `armor.feet`
    Feet,
    /// The hotbar slot that is selected, `weapon.mainhand`.
    MainHand,
    /// `weapon.offhand`
    OffHand,
    /// What hangs on the mouse in a menu, `player.cursor`.
    Cursor,
    /// `enderchest.0` to `enderchest.26`.
    EnderChest(u8),
}

impl Slot {
    /// The four armour slots, from the head down.
    pub const ARMOR: [Slot; 4] = [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet];

    const NAMED: [(&'static str, Slot); 7] = [
        ("armor.head", Slot::Head),
        ("armor.chest", Slot::Chest),
        ("armor.legs", Slot::Legs),
        ("armor.feet", Slot::Feet),
        ("weapon.mainhand", Slot::MainHand),
        ("weapon.offhand", Slot::OffHand),
        ("player.cursor", Slot::Cursor),
    ];

    /// The nine slots of the hotbar.
    pub fn hotbar() -> impl Iterator<Item = Slot> {
        (0..9).map(Slot::Hotbar)
    }

    /// The 27 slots above the hotbar.
    pub fn inventory() -> impl Iterator<Item = Slot> {
        (0..27).map(Slot::Inventory)
    }

    /// The 27 slots of the player's ender chest.
    pub fn ender_chest() -> impl Iterator<Item = Slot> {
        (0..27).map(Slot::EnderChest)
    }
}

impl fmt::Display for Slot {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Slot::Hotbar(n) => write!(f, "hotbar.{n}"),
            Slot::Inventory(n) => write!(f, "inventory.{n}"),
            Slot::EnderChest(n) => write!(f, "enderchest.{n}"),
            named => {
                let name = Slot::NAMED.iter().find(|(_, slot)| slot == named).map(|(name, _)| *name);
                f.write_str(name.unwrap_or_default())
            }
        }
    }
}

impl FromStr for Slot {
    type Err = Error;

    fn from_str(text: &str) -> Result<Slot, Error> {
        let named = Slot::NAMED.iter().find(|(name, _)| *name == text).map(|(_, slot)| *slot);
        let numbered = || {
            let (row, n) = text.split_once('.')?;
            let n: u8 = n.parse().ok()?;
            match row {
                "hotbar" if n < 9 => Some(Slot::Hotbar(n)),
                "inventory" if n < 27 => Some(Slot::Inventory(n)),
                "enderchest" if n < 27 => Some(Slot::EnderChest(n)),
                _ => None,
            }
        };
        named.or_else(numbered).ok_or_else(|| Error::new(format!("\"{text}\" isn't one of a player's slots")))
    }
}

impl Serialize for Slot {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Slot, D::Error> {
        struct Name;
        impl Visitor<'_> for Name {
            type Value = Slot;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a slot's name")
            }

            fn visit_str<E: de::Error>(self, name: &str) -> Result<Slot, E> {
                name.parse().map_err(E::custom)
            }
        }
        d.deserialize_str(Name)
    }
}

/// What is in each of a player's slots but the ender chest's.
///
/// The game writes an item's name and lore in a form of its own, so what
/// comes back isn't always `==` to what the mod gave. To find an item again
/// use [`Take::exactly`].
///
/// ```no_run
/// use voxelcraft_mod::player::{self, Slot};
/// # fn f(player: voxelcraft_mod::Uuid) -> voxelcraft_mod::Result {
/// let items = player::inventory(player)?;
/// let helmet: &Option<voxelcraft_mod::Item> = &items[&Slot::Head];
/// let empty = items.values().filter(|item| item.is_none()).count();
/// # Ok(()) }
/// ```
pub fn inventory(player: Uuid) -> Result<BTreeMap<Slot, Option<Item>>> {
    call_as("player.inventory", json!({"player": player}))
}

/// What is in these slots of a player. The ender chest's are
/// `Slot::ender_chest()`.
pub fn slots(player: Uuid, slots: impl IntoIterator<Item = Slot>) -> Result<BTreeMap<Slot, Option<Item>>> {
    let slots: Vec<Slot> = slots.into_iter().collect();
    call_as("player.inventory", json!({"player": player, "slots": slots}))
}

/// Puts an item into a slot, or empties it with `None`. Returns what was
/// there, which the player no longer has.
pub fn set_slot(player: Uuid, slot: Slot, item: impl Into<Option<Item>>) -> Result<Option<Item>> {
    call_as("player.set_slot", json!({"player": player, "slot": slot, "item": item.into()}))
}

/// A player's game mode.
pub fn game_mode(player: Uuid) -> Result<GameMode> {
    call_as("player.game_mode", json!({"player": player}))
}

/// Changes a player's game mode.
pub fn set_game_mode(player: Uuid, mode: GameMode) -> Result {
    call_as::<GameMode>("player.game_mode", json!({"player": player, "mode": mode})).map(drop)
}

/// A player's experience.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Experience {
    /// The number over the hotbar.
    pub level: u32,
    /// The points since that level began.
    pub points: u32,
    /// How full the bar is, 0 to 1.
    pub progress: f64,
    /// All points since the player last died.
    pub total: u32,
}

/// A player's experience.
pub fn experience(player: Uuid) -> Result<Experience> {
    call_as("player.experience", json!({"player": player}))
}

/// Gives a player points, or takes them with a number below 0. Returns what
/// they have then.
pub fn add_points(player: Uuid, points: i32) -> Result<Experience> {
    call_as("player.experience", json!({"player": player, "points": points}))
}

/// Gives a player levels, or takes them with a number below 0. Returns what
/// they have then.
pub fn add_levels(player: Uuid, levels: i32) -> Result<Experience> {
    call_as("player.experience", json!({"player": player, "levels": levels}))
}

/// Sets the points since the player's level began. It is an error if the
/// level has no room for them.
pub fn set_points(player: Uuid, points: u32) -> Result<Experience> {
    call_as("player.experience", json!({"player": player, "points": points, "set": true}))
}

/// Sets a player's level.
pub fn set_levels(player: Uuid, levels: u32) -> Result<Experience> {
    call_as("player.experience", json!({"player": player, "levels": levels, "set": true}))
}

/// How hungry a player is.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Hunger {
    /// 0 to 20, for ten drumsticks.
    pub food: f64,
    /// What goes before the food does, 0 to as much as the food.
    pub saturation: f64,
    /// What running and jumping add to. At 4 it takes one of the others.
    pub exhaustion: f64,
}

/// How hungry a player is.
pub fn hunger(player: Uuid) -> Result<Hunger> {
    call_as("player.hunger", json!({"player": player}))
}

/// Sets a player's food, 0 to 20. Saturation above it goes.
pub fn set_food(player: Uuid, food: u32) -> Result<Hunger> {
    call_as("player.hunger", json!({"player": player, "food": food}))
}

/// Sets a player's saturation, 0 to 20. It gets no higher than their food.
pub fn set_saturation(player: Uuid, saturation: f64) -> Result<Hunger> {
    call_as("player.hunger", json!({"player": player, "saturation": saturation}))
}

/// Sets a player's exhaustion, 0 to 4.
pub fn set_exhaustion(player: Uuid, exhaustion: f64) -> Result<Hunger> {
    call_as("player.hunger", json!({"player": player, "exhaustion": exhaustion}))
}

/// How far a player is with an advancement.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Advancement {
    /// They have it.
    pub done: bool,
    /// The call changed something.
    pub changed: bool,
    /// Its criteria, true for those that are met.
    pub criteria: BTreeMap<String, bool>,
}

fn change_advancement(player: Uuid, id: &str, grant: Option<bool>, criterion: Option<&str>) -> Result<Advancement> {
    let args = json!({"player": player, "advancement": id, "grant": grant, "criterion": criterion});
    call_as("player.advancement", args)
}

/// How far a player is with an advancement such as
/// `minecraft:story/mine_diamond`.
pub fn advancement(player: Uuid, id: &str) -> Result<Advancement> {
    change_advancement(player, id, None, None)
}

/// Gives a player an advancement, with its rewards.
pub fn grant_advancement(player: Uuid, id: &str) -> Result<Advancement> {
    change_advancement(player, id, Some(true), None)
}

/// Takes an advancement from a player. Its rewards stay.
pub fn revoke_advancement(player: Uuid, id: &str) -> Result<Advancement> {
    change_advancement(player, id, Some(false), None)
}

/// Meets one criterion of an advancement. The last one gives the
/// advancement.
pub fn grant_criterion(player: Uuid, id: &str, criterion: &str) -> Result<Advancement> {
    change_advancement(player, id, Some(true), Some(criterion))
}

/// Takes one criterion of an advancement away again.
pub fn revoke_criterion(player: Uuid, id: &str, criterion: &str) -> Result<Advancement> {
    change_advancement(player, id, Some(false), Some(criterion))
}

/// What a player respawns at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpawnKind {
    /// A place set by `/spawnpoint` or a mod.
    Point,
    /// A bed.
    Bed,
    /// A respawn anchor.
    Anchor,
}

/// Where a player respawns.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct SpawnPoint {
    /// What is there.
    pub kind: SpawnKind,
    /// The level it is in.
    pub level: Level,
    /// The place.
    pub pos: BlockPos,
    /// Which way they look then, in degrees.
    pub yaw: f64,
    /// How far down they look then, in degrees.
    pub pitch: f64,
}

/// Where a player respawns, or `None` for the world's spawn.
pub fn spawn_point(player: Uuid) -> Result<Option<SpawnPoint>> {
    call_as("player.spawn_point", json!({"player": player}))
}

/// Makes a player respawn at a place in the Overworld, looking this way or
/// south.
///
/// ```no_run
/// use voxelcraft_mod::{BlockPos, Rotation, player};
/// # fn f(player: voxelcraft_mod::Uuid) -> voxelcraft_mod::Result {
/// player::set_spawn_point(player, BlockPos::new(0, 100, 0), None)?;
/// player::set_spawn_point(player, BlockPos::new(0, 100, 0), Rotation::new(90.0, 0.0))?;
/// # Ok(()) }
/// ```
pub fn set_spawn_point(player: Uuid, pos: BlockPos, rotation: impl Into<Option<Rotation>>) -> Result {
    let Rotation { yaw, pitch } = rotation.into().unwrap_or_default();
    let args = json!({"player": player, "pos": pos, "yaw": yaw, "pitch": pitch});
    call_as::<Option<SpawnPoint>>("player.spawn_point", args).map(drop)
}

/// Makes a player respawn at the world's spawn.
pub fn clear_spawn_point(player: Uuid) -> Result {
    call_as::<Option<SpawnPoint>>("player.spawn_point", json!({"player": player, "clear": true})).map(drop)
}

/// Sends a player away who plays over the network. They read `reason`.
pub fn kick(player: Uuid, reason: impl Into<Text>) -> Result {
    call_as("player.kick", json!({"player": player, "reason": reason.into()}))
}
