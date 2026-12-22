//! A type for each event the game sends, and what the mod listens to.
//!
//! A handler's parameter says which event it is for
//! ([`Handlers::event`](crate::Handlers::event)). An event without a type
//! here is heard by its name ([`Handlers::named`](crate::Handlers::named)).
//! Those that can be refused have their type for both: before they happen
//! ([`Handlers::before`](crate::Handlers::before)) and after. A command of the
//! mod's own is no event here but a function
//! ([`Handlers::command`](crate::Handlers::command)).
//!
//! ```
//! use voxelcraft_mod::event::{BlockUsed, EntityHurt};
//! use voxelcraft_mod::{Answer, Handlers, Result, effect, world};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     // Nobody gets hurt by falling.
//!     on.before(|_, e: &EntityHurt| {
//!         if e.cause == "minecraft:fall" && e.is_player() { Answer::Cancel } else { Answer::Allow }
//!     });
//!     // A bell rings where someone clicks on gold.
//!     on.event(|_, e: BlockUsed| -> Result {
//!         if e.block.id == "minecraft:gold_block" {
//!             effect::sound("minecraft:block.bell.use").at(e.level, e.pos.center()).run()?;
//!         }
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! # voxelcraft_mod::testing::Game::server(start);
//! ```
//!
//! # Adding an event to this crate
//!
//! One entry in the `events!` table below: a line of documentation, its kind,
//! its name and its type with the fields. The kinds are `after`, `cancel`
//! for one that also has a `before.` form, and `blocks` for one that needs a
//! list of blocks. `tick` is added to each.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::dialog::DialogId;
use crate::menu::{Click, MenuId};
use crate::timer::TimerId;
use crate::{Block, BlockPos, Face, Hand, Item, Level, Result, Uuid, Vec3, call_as};

/// A type that is one of the game's events.
pub trait EventType: DeserializeOwned + 'static {
    /// The event's name, such as `player.join`.
    const NAME: &'static str;
}

/// An event a handler can be given for without anything else
/// ([`Handlers::event`](crate::Handlers::event)).
#[diagnostic::on_unimplemented(
    message = "`{Self}` can't be heard with `event`",
    label = "`BlockChanged` needs a list of blocks: use `on.block_changed([...], handler)`"
)]
pub trait After: EventType {}

/// An event that is also asked about before it happens, and can be refused
/// then ([`Handlers::before`](crate::Handlers::before)).
#[diagnostic::on_unimplemented(message = "`{Self}` has no before event, so it can't be refused")]
pub trait Before: EventType {}

macro_rules! events {
    ($(
        $(#[$doc:meta])*
        $kind:ident $name:literal $event:ident { $($(#[$about:meta])* $field:ident: $type:ty,)* }
    )*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Debug, PartialEq, Deserialize)]
            #[non_exhaustive]
            pub struct $event {
                /// The server's ticks since the world opened. In client code,
                /// the client's.
                pub tick: u64,
                $($(#[$about])* pub $field: $type,)*
            }

            impl EventType for $event {
                const NAME: &'static str = $name;
            }

            events!(@$kind $event);
        )*

        /// Any event, for a handler that takes several
        /// ([`Handlers::rest`](crate::Handlers::rest)).
        #[derive(Clone, Debug, PartialEq)]
        #[non_exhaustive]
        pub enum Event {
            $(
                $(#[$doc])*
                $event($event),
            )*
            /// An event this crate has no type for, such as one of a later
            /// game, or a `before.` event. Its name is in `event`.
            Other(Value),
        }

        impl Event {
            /// Reads an event as the game sends it.
            ///
            /// ```
            /// use voxelcraft_mod::event::Event;
            ///
            /// let e = Event::read(br#"{"event": "tick", "tick": 5}"#).unwrap();
            /// assert!(matches!(e, Event::Tick(e) if e.tick == 5));
            /// ```
            pub fn read(json: &[u8]) -> Result<Event> {
                Ok(match &*name(json)? {
                    $($name => Event::$event(serde_json::from_slice(json)?),)*
                    _ => Event::Other(serde_json::from_slice(json)?),
                })
            }
        }
    };
    (@after $event:ident) => { impl After for $event {} };
    (@cancel $event:ident) => { impl After for $event {} impl Before for $event {} };
    (@blocks $event:ident) => {};
}

events! {
    /// The world is open. The first event that can use it.
    after "server.start" ServerStart {}

    /// The world is about to close, after everyone left. What is stored now
    /// is still saved.
    after "server.stop" ServerStop {}

    /// The world is about to be saved.
    after "world.save" WorldSave {}

    /// The end of every server tick, 20 a second. In client code, of every
    /// client tick.
    after "tick" Tick {}

    /// The end of a level's tick. Not sent while `/tick freeze` holds.
    after "level.tick" LevelTick {
        /// The level.
        level: Level,
    }

    /// One of the mod's own timers is due ([`timer`](crate::timer)).
    after "timer" Timer {
        /// The timer.
        id: TimerId,
        /// What it was started with.
        #[serde(default)]
        data: Value,
    }

    /// A player is in the game now.
    after "player.join" PlayerJoin {
        /// The player.
        player: Uuid,
        /// The player's name.
        name: String,
        /// Where the player is.
        level: Level,
        /// Where the player's feet are.
        pos: Vec3,
    }

    /// A player has left the game.
    after "player.leave" PlayerLeave {
        /// The player.
        player: Uuid,
        /// The player's name.
        name: String,
        /// Where the player was.
        level: Level,
        /// Where the player's feet were.
        pos: Vec3,
    }

    /// Something a player says in chat, in a world that is open to others.
    cancel "chat" Chat {
        /// Who says it.
        player: Uuid,
        /// Their name.
        name: String,
        /// Where they are.
        level: Level,
        /// Where their feet are.
        pos: Vec3,
        /// What.
        text: String,
    }

    /// A player is back after dying.
    after "player.respawn" PlayerRespawn {
        /// The player.
        player: Uuid,
        /// The player's name.
        name: String,
        /// The level they are in now.
        level: Level,
        /// Where their feet are now.
        pos: Vec3,
    }

    /// A player has arrived in another level.
    after "player.changed_level" PlayerChangedLevel {
        /// The player.
        player: Uuid,
        /// The player's name.
        name: String,
        /// The level they are in now, the same as `to`.
        level: Level,
        /// Where their feet are now.
        pos: Vec3,
        /// The level they were in.
        from: Level,
        /// The level they are in now.
        to: Level,
    }

    /// A player has died. There is an [`EntityDied`] for it too.
    after "player.died" PlayerDied {
        /// The player.
        player: Uuid,
        /// The player's name.
        name: String,
        /// Where they died.
        level: Level,
        /// Where their feet were.
        pos: Vec3,
        /// The type of the damage, such as `minecraft:fall`.
        cause: String,
        /// The player or mob that gets the credit.
        killer: Option<Uuid>,
    }

    /// A player attacks something. Also what has no health, such as a
    /// minecart. Before and after the attack, not after the hit: that is
    /// [`EntityHurt`].
    cancel "player.attack" PlayerAttack {
        /// Who attacks.
        player: Uuid,
        /// The level they are in.
        level: Level,
        /// Where the feet of what they attack are.
        pos: Vec3,
        /// What they attack. `None` for the few things without a UUID, such
        /// as a fireball.
        entity: Option<Uuid>,
        /// Its type, such as `minecraft:cow`.
        #[serde(rename = "type")]
        kind: String,
        /// What they hold.
        item: Option<Item>,
    }

    /// Someone typed a command, one of the game's or of a mod's, whether it
    /// exists or not. Those of command blocks and functions aren't told of.
    cancel "command" CommandTyped {
        /// Who typed it. `None` for a dedicated server's console.
        player: Option<Uuid>,
        /// The line without its slash.
        text: String,
        /// Where the player is.
        level: Level,
        /// Where the player's feet are.
        pos: Vec3,
    }

    /// A player breaks a block by hand. For any other way there is
    /// [`BlockChanged`].
    cancel "block.broken" BlockBroken {
        /// Who breaks it.
        player: Uuid,
        /// The level it is in.
        level: Level,
        /// Its place.
        pos: BlockPos,
        /// The block, as it was.
        block: Block,
        /// What the player holds.
        tool: Option<Item>,
    }

    /// A player places a block by hand.
    cancel "block.placed" BlockPlaced {
        /// Who places it.
        player: Uuid,
        /// The level it is in.
        level: Level,
        /// Its place.
        pos: BlockPos,
        /// The block, as it stands then.
        block: Block,
        /// The stack it comes from, before one is used up.
        item: Item,
    }

    /// A player presses the use button on a block, whether or not that does
    /// anything. While they hold it, this comes again every 4 ticks.
    cancel "block.used" BlockUsed {
        /// Who clicks.
        player: Uuid,
        /// The level it is in.
        level: Level,
        /// Its place.
        pos: BlockPos,
        /// The block.
        block: Block,
        /// The side they click on.
        face: Face,
        /// What they hold.
        item: Option<Item>,
        /// The hand it is in. The off hand only counts when the main one is
        /// empty.
        hand: Hand,
        /// Whether they sneak.
        sneaking: bool,
    }

    /// One of the mod's own blocks has a random tick. Needs `"random_ticks":
    /// true` in the block's file.
    after "block.random_tick" BlockRandomTick {
        /// The level it is in.
        level: Level,
        /// Its place.
        pos: BlockPos,
        /// The block.
        block: Block,
    }

    /// Something next to one of the mod's own blocks changed, or sent a
    /// redstone signal. One change can bring several of these.
    after "block.neighbour" BlockNeighbour {
        /// The level it is in.
        level: Level,
        /// The place of the mod's block.
        pos: BlockPos,
        /// The mod's block.
        block: Block,
    }

    /// A player uses what they hold, when neither an entity nor a block took
    /// the click. It is asked about when it starts, and told of once the food
    /// is eaten or the arrow is shot.
    cancel "item.used" ItemUsed {
        /// Who uses it.
        player: Uuid,
        /// The level they are in.
        level: Level,
        /// Where their feet are.
        pos: Vec3,
        /// The stack, as it was before.
        item: Item,
        /// The hand it is in.
        hand: Hand,
        /// The block they look at, if one is in reach.
        on: Option<BlockPos>,
        /// Whether they sneak.
        sneaking: bool,
        /// Whether the game did something with it. Always false before it
        /// happens.
        #[serde(default)]
        acted: bool,
    }

    /// A player throws an item down.
    cancel "item.dropped" ItemDropped {
        /// Who throws it.
        player: Uuid,
        /// The level they are in.
        level: Level,
        /// Where their feet are.
        pos: Vec3,
        /// What they throw.
        item: Item,
    }

    /// A player picks an item up. One that is refused stays, and is asked
    /// about again in each tick they touch it.
    cancel "item.picked_up" ItemPickedUp {
        /// Who picks it up.
        player: Uuid,
        /// The level it is in.
        level: Level,
        /// Where it lies.
        pos: Vec3,
        /// What they take, which is less than what lies there when no more
        /// fits.
        item: Item,
        /// The item that lies there, as an entity.
        entity: Uuid,
    }

    /// A player took something from a crafting grid.
    after "item.crafted" ItemCrafted {
        /// Who made it.
        player: Uuid,
        /// The level they are in.
        level: Level,
        /// Where their feet are.
        pos: Vec3,
        /// What they made and how many, without its components.
        item: Item,
    }

    /// A player presses the use button on an entity, whether or not that
    /// does anything. While they hold it, this comes again every 4 ticks.
    cancel "entity.used" EntityUsed {
        /// Who clicks.
        player: Uuid,
        /// The level they are in.
        level: Level,
        /// Where the entity's feet are.
        pos: Vec3,
        /// The entity.
        entity: Uuid,
        /// Its type, such as `minecraft:villager`.
        #[serde(rename = "type")]
        kind: String,
        /// What they hold.
        item: Option<Item>,
        /// The hand it is in. The off hand only counts when the main one is
        /// empty.
        hand: Hand,
        /// Whether they sneak.
        sneaking: bool,
    }

    /// An entity is in the world now. Found at the end of each tick. Players
    /// join instead.
    after "entity.spawned" EntitySpawned {
        /// The entity.
        entity: Uuid,
        /// Its type, such as `minecraft:cow`.
        #[serde(rename = "type")]
        kind: String,
        /// The level it is in.
        level: Level,
        /// Where its feet are.
        pos: Vec3,
        /// It isn't new: it came with its chunk or through a portal, or was
        /// there when the world opened.
        loaded: bool,
    }

    /// An entity isn't in the world any more. Found at the end of each tick.
    /// Players leave instead.
    after "entity.removed" EntityRemoved {
        /// The entity.
        entity: Uuid,
        /// Its type, such as `minecraft:cow`.
        #[serde(rename = "type")]
        kind: String,
        /// The level it was in.
        level: Level,
        /// Where its feet were.
        pos: Vec3,
        /// It isn't gone for good: it left with its chunk or through a
        /// portal.
        loaded: bool,
    }

    /// A player or a mob is hurt. Not by `/kill`, nor when a shield stops the
    /// hit.
    cancel "entity.hurt" EntityHurt {
        /// Who is hurt.
        entity: Uuid,
        /// Their type, such as `minecraft:cow` or `minecraft:player`.
        #[serde(rename = "type")]
        kind: String,
        /// The level they are in.
        level: Level,
        /// Where their feet are.
        pos: Vec3,
        /// How strong the hit is, two a heart, before armour and effects.
        amount: f64,
        /// The type of the damage, such as `minecraft:player_attack`.
        cause: String,
        /// The player or mob behind it.
        attacker: Option<Uuid>,
        /// What it took from their health. 0 before it happens.
        #[serde(default)]
        dealt: f64,
    }

    /// A player or a mob has died.
    after "entity.died" EntityDied {
        /// Who.
        entity: Uuid,
        /// Their type, such as `minecraft:cow` or `minecraft:player`.
        #[serde(rename = "type")]
        kind: String,
        /// The level they were in.
        level: Level,
        /// Where their feet were.
        pos: Vec3,
        /// The type of the damage, such as `minecraft:lava`.
        cause: String,
        /// The player or mob that gets the credit.
        killer: Option<Uuid>,
    }

    /// An arrow, a snowball or another projectile hit something.
    after "projectile.hit" ProjectileHit {
        /// The projectile. `None` for all but arrows and tridents, which have
        /// no UUID.
        projectile: Option<Uuid>,
        /// Its type, such as `minecraft:arrow`.
        #[serde(rename = "type")]
        kind: String,
        /// The level it is in.
        level: Level,
        /// Where it hit.
        pos: Vec3,
        /// The player or mob that shot it.
        owner: Option<Uuid>,
        /// The block it hit. `None` when it hit an entity.
        block: Option<Block>,
        /// The place of that block.
        block_pos: Option<BlockPos>,
        /// The entity it hit.
        entity: Option<Uuid>,
    }

    /// Something explodes. One that is refused does nothing at all, but what
    /// exploded is gone.
    cancel "explosion" Explosion {
        /// The level it is in.
        level: Level,
        /// Its middle.
        pos: Vec3,
        /// Its power. A creeper's is 3, TNT's 4.
        power: f64,
        /// What the game rules count it as.
        kind: ExplosionKind,
        /// The type of its damage, such as `minecraft:explosion`.
        cause: String,
        /// The player or mob behind it.
        source: Option<Uuid>,
        /// The blocks it breaks, the nearest first, at most 4,096.
        blocks: Vec<BlockPos>,
        /// How many blocks it breaks.
        block_count: u32,
    }

    /// One of the blocks a mod watches came or went
    /// ([`Handlers::block_changed`](crate::Handlers::block_changed)).
    blocks "block.changed" BlockChanged {
        /// The level it is in.
        level: Level,
        /// Its place.
        pos: BlockPos,
        /// What was there.
        from: Block,
        /// What is there now.
        to: Block,
    }

    /// Something from the mod's other half ([`net`](crate::net)). What comes
    /// from a player's game is untrusted: check it.
    after "message" Message {
        /// In server code the player whose game sent it. In client code the
        /// player it is for.
        player: Uuid,
        /// The channel it was sent on, `<mod id>:<name>`.
        channel: String,
        /// What was sent.
        #[serde(default)]
        data: Value,
    }

    /// A player clicked a button of one of the mod's own menus
    /// ([`menu`](crate::menu)). Comes without a subscription.
    after "menu.clicked" MenuClicked {
        /// Who clicked.
        player: Uuid,
        /// The menu.
        menu: MenuId,
        /// The menu's name.
        name: String,
        /// The button's slot.
        slot: usize,
        /// How it was clicked.
        click: Click,
        /// Which mouse button or key it was: see [`Click`].
        button: u8,
    }

    /// A player no longer looks at one of the mod's own menus, for whatever
    /// reason. Comes without a subscription.
    after "menu.closed" MenuClosed {
        /// Who looked.
        player: Uuid,
        /// The menu.
        menu: MenuId,
        /// The menu's name.
        name: String,
    }

    /// A player used a button of one of the mod's own dialogs that answers
    /// ([`dialog`](crate::dialog)). Comes without a subscription. What it
    /// says is untrusted: check it.
    after "dialog.answered" DialogAnswered {
        /// Who answered.
        player: Uuid,
        /// The dialog.
        dialog: DialogId,
        /// The button's id, as the mod gave it. One without a `:` has
        /// `minecraft:` in front in the game's own form of the event.
        #[serde(deserialize_with = "own_id")]
        id: String,
        /// What was filled in, under the keys of the inputs, with what the
        /// button adds.
        #[serde(default)]
        payload: Value,
    }

    /// A player pressed one of the mod's own keys while playing
    /// ([`key`](crate::key)). Client code only. Comes without a
    /// subscription.
    after "key.pressed" KeyPressed {
        /// The key's id.
        id: String,
        /// The number of the player's seat at this window.
        seat: u32,
        /// Who pressed it.
        player: Uuid,
    }

    /// A player let go of one of the mod's own keys, or something opened
    /// over the game. Follows each [`KeyPressed`]. Client code only. Comes
    /// without a subscription.
    after "key.released" KeyReleased {
        /// The key's id.
        id: String,
        /// The number of the player's seat at this window. It is 0 for one who
        /// left while holding the key, so go by `player`.
        seat: u32,
        /// Who had pressed it.
        player: Uuid,
    }
}

/// What an [`Explosion`] comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExplosionKind {
    /// A creeper, a ghast's fireball or the wither.
    Mob,
    /// TNT.
    Tnt,
    /// A bed or a respawn anchor in the wrong level, or an End crystal.
    Block,
}

impl EntityHurt {
    /// Whether it is a player.
    pub fn is_player(&self) -> bool {
        self.kind == "minecraft:player"
    }
}

impl EntityDied {
    /// Whether it was a player.
    pub fn is_player(&self) -> bool {
        self.kind == "minecraft:player"
    }
}

impl Timer {
    /// The timer's data in a type of yours.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        Ok(T::deserialize(&self.data)?)
    }
}

impl Message {
    /// The message in a type of yours. An error means the other half sent
    /// something else.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        Ok(T::deserialize(&self.data)?)
    }
}

impl DialogAnswered {
    /// What was filled in, in a type of yours: a field for each input. A
    /// slider's number can be a whole one if it is on one. An error means
    /// something else came.
    pub fn read<T: DeserializeOwned>(&self) -> Result<T> {
        let mut payload = self.payload.clone();
        for value in payload.as_object_mut().into_iter().flat_map(|o| o.values_mut()) {
            // A slider at 3 comes as 3.0, which isn't a `u32` to serde. Each
            // whole number up to 2^53 has an exact `f64`.
            let whole = |n: &f64| n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_992.0;
            if let Some(n) = value.as_f64().filter(|n| value.is_f64() && whole(n)) {
                *value = (n as i64).into();
            }
        }
        Ok(T::deserialize(payload)?)
    }
}

/// A button's id without the namespace that Java adds.
fn own_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let id = String::deserialize(d)?;
    Ok(id.strip_prefix("minecraft:").map(str::to_owned).unwrap_or(id))
}

/// An event's name.
pub(crate) fn name(json: &[u8]) -> Result<String> {
    #[derive(Deserialize)]
    struct Head {
        event: String,
    }
    Ok(serde_json::from_slice::<Head>(json)?.event)
}

/// Starts to listen to events by name, also later than the mod's start. The
/// handlers given to [`Handlers`](crate::Handlers) don't need it.
///
/// ```no_run
/// use voxelcraft_mod::event;
/// # fn f() -> voxelcraft_mod::Result {
/// event::subscribe(&["tick"])?;
/// // ... and when there is nothing more to do each tick:
/// event::unsubscribe(&["tick"])?;
/// # Ok(()) }
/// ```
pub fn subscribe(events: &[&str]) -> Result {
    call_as("events.subscribe", json!({"events": events}))
}

/// Stops to listen to events. Their handlers stay, for a later
/// [`subscribe`].
pub fn unsubscribe(events: &[&str]) -> Result {
    call_as("events.unsubscribe", json!({"events": events}))
}
