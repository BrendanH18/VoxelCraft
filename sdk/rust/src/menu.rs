//! Chest menus of the mod's own: one to six rows of slots that hold items or
//! work as buttons. Server code only.
//!
//! A click on a button comes as [`MenuClicked`](crate::event::MenuClicked),
//! and [`MenuClosed`](crate::event::MenuClosed) when a player no longer
//! looks. Both come without anything else to do.
//!
//! ```
//! use voxelcraft_mod::event::{MenuClicked, PlayerJoin};
//! use voxelcraft_mod::menu::{self, Menu};
//! use voxelcraft_mod::{Handlers, Item, Result, player};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     on.event(|_, e: PlayerJoin| -> Result {
//!         let gift = Item::new("minecraft:cake").named("A cake for you");
//!         menu::show(e.player, Menu::new(1).title("Welcome").button(4, gift))?;
//!         Ok(())
//!     });
//!     on.event(|_, e: MenuClicked| -> Result {
//!         player::give_or_drop(e.player, Item::new("minecraft:cake"))?;
//!         menu::close(e.menu)?;
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! # let mut game = voxelcraft_mod::testing::Game::server(start);
//! # let player = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
//! # game.send(serde_json::json!({"event": "player.join", "name": "Ada", "player": player,
//! #     "level": "minecraft:overworld", "pos": [0.5, 64.0, 0.5]}));
//! # game.send(serde_json::json!({"event": "menu.clicked", "player": player, "menu": 1, "name": "menu",
//! #     "slot": 4, "click": "pickup", "button": 0}));
//! # assert_eq!(game.trouble(), [""; 0]);
//! # assert_eq!(game.take_calls().last().unwrap()["op"], "menu.close");
//! ```
//!
//! Slots count from 0 at the top left, nine to a row.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::player::Players;
use crate::text::Text;
use crate::{Item, Result, Uuid, call_as};

/// An open menu. It ends when the last player who looks at it closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MenuId(pub u32);

/// What players can do with a slot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Take what is in it and put something else there.
    #[default]
    Normal,
    /// Take what is in it.
    Output,
    /// Look at it. Its item is a picture and nobody ever gets it.
    Locked,
    /// Click it. Its item is a picture and nobody ever gets it.
    Button,
}

/// Where the items of a menu go when the last player closes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnClose {
    /// To that player, as from a crafting table.
    #[default]
    Return,
    /// On the ground.
    Drop,
    /// Nowhere: the game keeps them under the menu's name, and the next menu
    /// with that name has them again.
    Keep,
}

/// How a button was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Click {
    /// With the left (0) or right (1) mouse button.
    Pickup,
    /// The same with Shift.
    QuickMove,
    /// With the key of a hotbar slot, 0 to 8, or of the other hand, 40.
    Swap,
    /// With the middle mouse button.
    Clone,
    /// With the key that drops an item (0), or that and Ctrl (1).
    Throw,
    /// With a double click.
    PickupAll,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct SlotChange {
    slot: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<Kind>,
    /// `Some(None)` empties the slot.
    #[serde(skip_serializing_if = "Option::is_none")]
    item: Option<Option<Item>>,
}

macro_rules! slots {
    () => {
        /// Puts an item in a slot, or says with `None` that it is empty, and
        /// what players can do with the slot.
        #[must_use]
        pub fn slot(mut self, slot: usize, kind: Kind, item: impl Into<Option<Item>>) -> Self {
            self.slots.push(SlotChange { slot, kind: Some(kind), item: Some(item.into()) });
            self
        }

        /// Puts an item in a slot that is a button.
        #[must_use]
        pub fn button(self, slot: usize, item: Item) -> Self {
            self.slot(slot, Kind::Button, item)
        }

        /// Puts an item in a slot, or empties it with `None`. What players
        /// can do with the slot stays.
        #[must_use]
        pub fn item(mut self, slot: usize, item: impl Into<Option<Item>>) -> Self {
            self.slots.push(SlotChange { slot, kind: None, item: Some(item.into()) });
            self
        }
    };
}

/// A menu to [`show`].
///
/// ```
/// use voxelcraft_mod::Item;
/// use voxelcraft_mod::menu::{Kind, Menu, OnClose};
///
/// // A box for three items, with a button beside them. The game keeps what
/// // is in it.
/// let letters = Menu::new(1)
///     .title("Letters")
///     .rest(Kind::Locked)
///     .slot(0, Kind::Normal, None)
///     .slot(1, Kind::Normal, None)
///     .slot(2, Kind::Normal, None)
///     .button(8, Item::new("minecraft:feather").named("Send"))
///     .keep("letters");
/// ```
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Menu {
    rows: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<Text>,
    rest: Kind,
    on_close: OnClose,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    slots: Vec<SlotChange>,
}

impl Menu {
    /// An empty menu with this many rows, 1 to 6.
    pub fn new(rows: u32) -> Menu {
        Menu { rows, title: None, rest: Kind::Normal, on_close: OnClose::Return, name: None, slots: Vec::new() }
    }

    /// What is written over it.
    #[must_use]
    pub fn title(mut self, title: impl Into<Text>) -> Menu {
        self.title = Some(title.into());
        self
    }

    /// What players can do with the slots that aren't said to be otherwise.
    /// Without it they are [`Kind::Normal`].
    #[must_use]
    pub fn rest(mut self, kind: Kind) -> Menu {
        self.rest = kind;
        self
    }

    /// A name for the mod to know the menu by, which its events have. Without
    /// one it is `menu`.
    #[must_use]
    pub fn name(mut self, name: impl Into<String>) -> Menu {
        self.name = Some(name.into());
        self
    }

    /// Drops the items on the ground when the last player closes it, in
    /// place of handing them back.
    #[must_use]
    pub fn drop_items(mut self) -> Menu {
        self.on_close = OnClose::Drop;
        self
    }

    /// Keeps the items when the last player closes it, for the next menu
    /// with this name. Only one menu with the name can be open at a time:
    /// [`share`] it with whoever else wants to look.
    #[must_use]
    pub fn keep(mut self, name: impl Into<String>) -> Menu {
        self.on_close = OnClose::Keep;
        self.name(name)
    }

    slots!();
}

/// What to change about an open menu, for [`update`]. Nothing else changes.
///
/// ```no_run
/// use voxelcraft_mod::Item;
/// use voxelcraft_mod::menu::{self, Change, MenuId};
/// # fn f(menu: MenuId) -> voxelcraft_mod::Result {
/// menu::update(menu, Change::new().title("Sold out").item(4, None))?;
/// # Ok(()) }
/// ```
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Change {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<Text>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    slots: Vec<SlotChange>,
    take: bool,
}

impl Change {
    /// Nothing yet.
    pub fn new() -> Change {
        Change::default()
    }

    /// What is written over the menu.
    #[must_use]
    pub fn title(mut self, title: impl Into<Text>) -> Change {
        self.title = Some(title.into());
        self
    }

    slots!();

    /// What players can do with a slot. What is in it goes when that changes
    /// between an item one can get and a picture.
    #[must_use]
    pub fn kind(mut self, slot: usize, kind: Kind) -> Change {
        self.slots.push(SlotChange { slot, kind: Some(kind), item: None });
        self
    }

    /// Gives the items that lose their slot to the mod, in what [`update`]
    /// returns. Without it they go where the menu's items go when it closes.
    #[must_use]
    pub fn take(mut self) -> Change {
        self.take = true;
        self
    }
}

#[derive(Deserialize)]
struct Shown {
    menu: MenuId,
}

/// Opens a new menu for a player or a list of players, who all see and
/// change the same one. A menu they had open closes. Either all of them get
/// it or it is an error: who is dead, between levels, a spectator or an
/// agent can't.
pub fn show(to: impl Players, menu: Menu) -> Result<MenuId> {
    call_as("menu.show", to.and(json!(menu))).map(|shown: Shown| shown.menu)
}

/// Opens one of the mod's open menus for more players.
pub fn share(to: impl Players, menu: MenuId) -> Result {
    call_as("menu.show", to.and(json!({"menu": menu}))).map(|_: Shown| ())
}

/// A menu as it is now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Contents {
    /// The menu's name.
    pub name: String,
    /// What is written over it.
    pub title: Text,
    /// Its rows of nine slots.
    pub rows: u32,
    /// Where its items go when the last player closes it.
    pub on_close: OnClose,
    /// Who looks at it, the longest first.
    pub players: Vec<Uuid>,
    /// Every slot, in order.
    pub slots: Vec<Slot>,
}

/// A slot of a menu.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Slot {
    /// Its number.
    pub slot: usize,
    /// What players can do with it.
    pub kind: Kind,
    /// What is in it.
    pub item: Option<Item>,
}

/// What is in one of the mod's open menus.
pub fn get(menu: MenuId) -> Result<Contents> {
    call_as("menu.get", json!({"menu": menu}))
}

/// An item that lost its slot.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Replaced {
    /// The slot it was in.
    pub slot: usize,
    /// The item.
    pub item: Item,
}

/// Changes one of the mod's open menus, for everyone who looks. Returns the
/// items that lost their slot. With [`Change::take`] they are the mod's.
/// Else the player has them already. Pictures aren't among them.
pub fn update(menu: MenuId, change: Change) -> Result<Vec<Replaced>> {
    #[derive(Deserialize)]
    struct Reply {
        replaced: Vec<Replaced>,
    }
    let mut args = json!(change);
    args["menu"] = json!(menu);
    call_as("menu.update", args).map(|reply: Reply| reply.replaced)
}

/// Closes one of the mod's menus for everyone. Returns how many looked.
pub fn close(menu: MenuId) -> Result<usize> {
    call_as("menu.close", json!({"menu": menu}))
}

/// Closes one of the mod's menus for a player or a list of players. Returns
/// how many of them looked.
pub fn close_for(who: impl Players, menu: MenuId) -> Result<usize> {
    call_as("menu.close", who.and(json!({"menu": menu})))
}
