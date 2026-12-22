//! How large a player's view is, what is open in it, and how much room a text
//! takes: what it takes to place a [`hud`](crate::hud). Client code only.

use serde::Deserialize;
use serde_json::json;

use crate::client::Seat;
use crate::hud::Label;
use crate::{Result, Uuid, call_as};

/// A kind of screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Screen {
    /// The player's own inventory, also in creative mode.
    Inventory,
    /// A crafting table.
    Crafting,
    /// A furnace, smoker or blast furnace.
    Furnace,
    /// A chest or something else with rows of slots.
    Chest,
    /// A brewing stand.
    Brewing,
    /// An enchanting table.
    Enchanting,
    /// An anvil.
    Anvil,
    /// A grindstone.
    Grindstone,
    /// Trading.
    Merchant,
    /// A smithing table.
    Smithing,
    /// A stonecutter.
    Stonecutter,
    /// A loom.
    Loom,
    /// A cartography table.
    Cartography,
    /// A beacon.
    Beacon,
    /// A mod's [`menu`](crate::menu).
    ModMenu,
    /// Writing on a sign.
    Sign,
    /// A book.
    Book,
    /// A [`dialog`](crate::dialog).
    Dialog,
    /// Typing in the chat.
    Chat,
    /// The player is dead.
    Death,
    /// The credits after the End.
    Credits,
    /// The pause menu, the options and anything else.
    #[serde(other)]
    Menu,
}

/// Someone who plays at this window.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Seated {
    /// The number of their seat. It changes when one before them leaves.
    pub seat: u32,
    /// The player.
    pub player: Uuid,
    /// The player's name.
    pub name: String,
}

/// A player's view.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Info {
    /// Whose it is.
    pub seat: u32,
    /// How wide it is, in the pixels a [`hud`](crate::hud) is measured in.
    pub width: f64,
    /// How high it is.
    pub height: f64,
    /// How many pixels of the window are in one of those.
    pub scale: f64,
    /// What is open in it.
    pub screen: Option<Screen>,
    /// The HUD is shown. F1 hides it, the mod's too.
    pub hud: bool,
    /// F3 is on. It is drawn over the mod's HUD.
    pub debug: bool,
    /// The game's language, such as `en_us`.
    pub language: String,
    /// Everyone at this window.
    pub seats: Vec<Seated>,
}

/// A player's view as it is now.
///
/// ```no_run
/// use voxelcraft_mod::screen;
/// # fn f() -> voxelcraft_mod::Result {
/// for seat in screen::info(0)?.seats {
///     let view = screen::info(seat.player)?;
///     let busy = view.screen.is_some();
/// }
/// # Ok(()) }
/// ```
pub fn info(seat: impl Into<Seat>) -> Result<Info> {
    call_as("screen.info", seat.into().and(json!({})))
}

/// The room a text takes.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct TextSize {
    /// The longest line, with the gap after its last letter.
    pub width: f64,
    /// All lines, 9 for each.
    pub height: f64,
    /// How many lines it is.
    pub lines: u32,
}

/// How much room a text takes in a HUD, as a plain text or as the [`Label`]
/// that is drawn.
///
/// ```no_run
/// use voxelcraft_mod::hud::{self, Anchor, Label, List, Rect};
/// use voxelcraft_mod::screen;
/// use voxelcraft_mod::text::Color;
/// # fn f() -> voxelcraft_mod::Result {
/// // A box that fits its text.
/// let label = Label::new("Under attack!").scale(2).at(4, 4);
/// let size = screen::text_size(&label)?;
/// let frame = Rect::new(size.width + 8.0, size.height + 8.0).color(Color::DARK_RED);
/// hud::set("alarm", List::new(Anchor::Top).draw(frame).draw(label))?;
/// # Ok(()) }
/// ```
pub fn text_size(text: impl Into<Label>) -> Result<TextSize> {
    call_as("screen.text_size", json!(text.into()))
}
