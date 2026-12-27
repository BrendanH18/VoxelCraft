//! Controller screens for local players, drawn inside their own view: a
//! pause menu (Start), the inventory with armor (Y), crafting, the creative
//! palette, chests and furnaces. The world keeps running, like Bedrock
//! split-screen.
//!
//! The D-pad or left stick moves the cursor. A clicks a slot like a left
//! click (take, place, swap or merge, using the inventory cursor), X like a
//! right click (half a stack, or one item), and Y like a shift-click.
//! v1.0 final track F1: with a stack held, holding A (or X) and moving the
//! cursor drags it across slots (shared evenly, or one each); a second A
//! within 250 ms gathers matching items and a second Y moves every
//! matching stack, as Java's double clicks do. LB/RB
//! switch between inventory, crafting and (in creative) the palette; B closes.
//! Slot clicks run the same screen transactions as the mouse
//! (`screen::Screen`) on the controller player's own session.

use glam::IVec3;

use super::gui::{self, style};
use super::hud::{MenuItems, SlotRef, draw_stack};
use super::tooltips::Tip;
use super::{Container, Game};
use crate::inventory::Stack;
use crate::item::ArmorPiece;
use crate::render::ui::{Ui, WHITE};
use voxelcraft::agent::Command;
use voxelcraft::creative::{self as cv, Kind};

/// Controller buttons as menu navigation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Nav {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Start,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Tab {
    Inventory,
    Crafting,
    /// v0.18 Track 4: one of Java's creative tabs (an index into
    /// the player's catalogue): the item tabs in Java's order, then Saved
    /// Hotbars. Search needs typing, so it stays with the mouse and keyboard.
    Palette(u8),
    Chest(IVec3),
    /// The player's own ender inventory, at the ender chest in this cell.
    EnderChest(IVec3),
    Vehicle(u32),
    Furnace(IVec3),
    Brewing(IVec3),
    Enchanting(IVec3),
    Anvil(IVec3),
    Grindstone(IVec3),
    Trading(u64),
    Smithing(IVec3),
    /// v0.15 Track B workstations: inputs and result on the first row,
    /// then the recipe or pattern choices nine to a row.
    Stonecutter(IVec3),
    Loom(IVec3),
    Cartography(IVec3),
    /// v0.16 Track C: the payment slot, power buttons and Done on the first row.
    Beacon(IVec3),
    /// v1.13 Track 4: a mod's menu ([`super::mod_menus`]).
    Mod(u32),
}

/// The first row of each v0.15 workstation tab.
const STONECUTTER: [SlotRef; 2] = [SlotRef::CutInput, SlotRef::CutResult];
const LOOM: [SlotRef; 4] = [SlotRef::LoomBanner, SlotRef::LoomDye, SlotRef::LoomPattern, SlotRef::LoomResult];
const CARTOGRAPHY: [SlotRef; 3] = [SlotRef::MapInput, SlotRef::MapExtra, SlotRef::MapResult];
/// v1.0 R17c: the merchant's payment slots and result, under the offers.
const TRADE: [SlotRef; 3] = [SlotRef::TradePay(0), SlotRef::TradePay(1), SlotRef::TradeResult];

/// Rows of choices a tab shows under its first row.
fn choice_rows(tab: Tab, lists: Lists) -> usize {
    match tab {
        Tab::Stonecutter(_) | Tab::Loom(_) => lists.choices.div_ceil(COLS),
        _ => 0,
    }
}

impl Tab {
    /// Only the tabs the controller can reach in this player's catalogue.
    fn palette(self, catalogue: Option<&cv::Catalogue>) -> Option<&cv::Tab> {
        let Tab::Palette(i) = self else { return None };
        catalogue?.tabs.get(i as usize).filter(|t| t.shown() && matches!(t.kind, Kind::Category | Kind::Hotbar))
    }

    fn palette_len(self, lists: Lists) -> usize {
        self.palette(lists.catalogue).map_or(0, |t| if t.kind == Kind::Hotbar { 9 * COLS } else { t.items.len() })
    }

    /// The host container screen whose rules this tab follows.
    pub fn container(self) -> Container {
        match self {
            Tab::Chest(p) => Container::Chest(p),
            Tab::EnderChest(p) => Container::EnderChest(p),
            Tab::Vehicle(id) => Container::Minecart(id),
            Tab::Furnace(p) => Container::Furnace(p),
            Tab::Brewing(p) => Container::Brewing(p),
            Tab::Enchanting(p) => Container::Enchanting(p),
            Tab::Anvil(p) => Container::Anvil(p),
            Tab::Grindstone(p) => Container::Grindstone(p),
            Tab::Trading(id) => Container::Trading(id),
            Tab::Smithing(p) => Container::Smithing(p),
            Tab::Stonecutter(p) => Container::Stonecutter(p),
            Tab::Loom(p) => Container::Loom(p),
            Tab::Cartography(p) => Container::Cartography(p),
            Tab::Beacon(p) => Container::Beacon(p),
            Tab::Mod(id) => Container::Mod(id),
            _ => Container::Inventory,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Menu {
    Pause {
        choice: usize,
    },
    /// v1.0 R17: Java's death screen in a controller player's view
    /// (`DeathScreen`, then `TitleConfirmScreen` when `confirm`): `choice`
    /// is the focused button, `opened` the client tick the screen opened,
    /// whose 20-tick delay the game checks before a press counts.
    Death {
        choice: usize,
        opened: u64,
        confirm: bool,
    },
    Items {
        tab: Tab,
        col: usize,
        row: usize,
    },
    /// One side of a sign, written on an on-screen keyboard (Java's sign
    /// screen has only a keyboard): the cursor picks `key` (column, row), A
    /// types it, X erases, Y shifts, LB/RB change `line`, and B or Start is
    /// Done, which keeps the text as Java's `onClose` does.
    Sign {
        cell: IVec3,
        front: bool,
        hanging: bool,
        line: usize,
        key: (usize, usize),
        shift: bool,
    },
    /// v0.18 Track 2: the anvil's name box at `pos`, typed on the sign
    /// editor's keyboard: A types, X erases, Y shifts, B or Start goes back
    /// to the anvil.
    Rename {
        pos: IVec3,
        key: (usize, usize),
        shift: bool,
    },
    /// v1.0 second gap round R15: a book on the lectern at `lectern`, or
    /// held in `slot`; `write` for a book and quill, on the sign editor's
    /// keyboard (`gamepad::pad_books`).
    Book {
        lectern: Option<IVec3>,
        slot: usize,
        page: usize,
        key: (usize, usize),
        shift: bool,
        write: bool,
        signing: bool,
    },
    /// v1.5 Track 5: the player's own advancement or statistics screen,
    /// the desktop's screens drawn in their view (`gamepad::pad_screens`).
    Screens,
    /// v1.6 Track 6: the on-screen keyboard over those screens, typing
    /// into the focused text box (the command block editor's command, on
    /// [`COMMAND_KEYS`]): A types, X erases, Y shifts, B or Start goes
    /// back to the screen.
    Keys {
        key: (usize, usize),
        shift: bool,
    },
}

/// A slot under the menu cursor.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Slot {
    /// A slot of the host's container screens.
    Ref(SlotRef),
    /// The nth craftable result.
    Recipe(usize),
    /// The nth creative palette item.
    Palette(usize),
    /// v0.18 Track 2: the anvil's name box (A opens the keyboard).
    AnvilName,
}

/// What a button press asks the game to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Action {
    None,
    Close,
    Leave,
    Click(Slot, bool),
    QuickMove(Slot),
    /// Sign editor: type a character, or erase the last one.
    Type(char),
    Erase,
    /// v1.0 second gap round R15: a book's page forward (true) or back,
    /// taking a lectern's book, and signing a book and quill.
    Page(bool),
    Take,
    Sign,
    /// v1.0 R17: a death screen button (the game checks its delay).
    Death(DeathButton),
    /// v1.5 Track 5: the pause menu's Advancements or Statistics.
    Open(PadScreen),
}

/// v1.5 Track 5: the screens a controller player opens from their pause
/// menu, as Java's Game Menu opens them (`PauseScreen`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum PadScreen {
    Advancements,
    Statistics,
    /// v1.6 Track 6: Choose Skin for their own profile.
    Skin,
}

/// v1.0 R17: the death screen's two answers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DeathButton {
    /// Respawn (Spectate World in Hardcore).
    Respawn,
    /// Title Screen: for a controller player, leaving the game.
    TitleScreen,
}

/// List lengths and the acting player's Creative catalogue, if any.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lists {
    pub crafts: usize,
    pub catalogue: Option<&'static cv::Catalogue>,
    pub container: usize,
    /// The stonecutter's recipes or the loom's patterns.
    pub choices: usize,
}
impl Default for Lists {
    fn default() -> Self {
        Self { crafts: 0, catalogue: None, container: 27, choices: 0 }
    }
}

/// The button that takes a controller player out of the game.
pub(super) const LEAVE: &str = "Leave game";

/// Java's Game Menu has Advancements and Statistics under Back to Game
/// (`PauseScreen.createPauseMenu`); v1.5 Track 5 gave controller players
/// them. v1.6 Track 6: Skin... chooses their own skin, as Options... →
/// Skin Customization does for the player at the keyboard.
const PAUSE_CHOICES: [&str; 5] = ["Resume", "Advancements", "Statistics", "Skin...", LEAVE];

/// v1.6 Track 6: the pause menu's title's top, its choices 20 pixels
/// under it and 22 apart, in a view `sh` high: as before Skin... was
/// added (the title 30 over the middle), raised 22 so the five fit a
/// half-height view.
fn pause_top(sh: f32) -> f32 {
    (sh / 2.0 - 52.0).floor()
}
/// The sign editor's keys, plain and shifted, then a row of Shift, Space,
/// Delete and Done.
const KEYS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.-"];
const SHIFTED: [&str; 4] = ["!@#$%&*()?", "QWERTYUIOP", "ASDFGHJKL\"", "ZXCVBNM;:_"];
const SPECIAL_KEYS: [&str; 4] = ["Shift", "Space", "Delete", "Done"];

/// An on-screen keyboard's character rows, plain and shifted (each pair
/// the same length), above the row of [`SPECIAL_KEYS`].
pub(super) struct Layout {
    plain: &'static [&'static str],
    shifted: &'static [&'static str],
}

/// The sign editor's keyboard, shared by the anvil's name box and books.
pub(super) const SIGN_KEYS: Layout = Layout { plain: &KEYS, shifted: &SHIFTED };
/// v1.6 Track 6: the command block editor's, with a row of the brackets,
/// braces and signs selectors, NBT and JSON text need.
pub(super) const COMMAND_KEYS: Layout = Layout {
    plain: &["1234567890", "qwertyuiop", "asdfghjkl'", "zxcvbnm,.-", "[]{}=/+<>;"],
    shifted: &["!@#$%&*()?", "QWERTYUIOP", "ASDFGHJKL\"", "ZXCVBNM;:_", "~^|\\`/+<>;"],
};

impl Layout {
    fn rows(&self) -> usize {
        self.plain.len() + 1
    }

    fn count(&self, row: usize) -> usize {
        self.plain.get(row).map_or(SPECIAL_KEYS.len(), |r| r.chars().count())
    }

    fn char(&self, col: usize, row: usize, shift: bool) -> Option<char> {
        (if shift { self.shifted } else { self.plain }).get(row)?.chars().nth(col)
    }
}
const COLS: usize = 9;
const FURNACE: [SlotRef; 3] = [SlotRef::FurnaceInput, SlotRef::FurnaceFuel, SlotRef::FurnaceOutput];
const ENCHANTING: [SlotRef; 5] = [
    SlotRef::EnchantItem,
    SlotRef::EnchantLapis,
    SlotRef::EnchantOffer(0),
    SlotRef::EnchantOffer(1),
    SlotRef::EnchantOffer(2),
];
const ANVIL: [SlotRef; 3] = [SlotRef::AnvilLeft, SlotRef::AnvilRight, SlotRef::AnvilResult];
const SMITHING: [SlotRef; 4] =
    [SlotRef::SmithTemplate, SlotRef::SmithBase, SlotRef::SmithAddition, SlotRef::SmithResult];
const BREWING: [SlotRef; 5] = [
    SlotRef::BrewFuel,
    SlotRef::BrewIngredient,
    SlotRef::BrewBottle(0),
    SlotRef::BrewBottle(1),
    SlotRef::BrewBottle(2),
];

impl Menu {
    pub fn items(tab: Tab) -> Self {
        Self::items_with_lists(tab, Lists::default())
    }

    /// Use the same row count for the opening cursor as for drawing and input.
    pub fn items_with_lists(tab: Tab, lists: Lists) -> Self {
        // Start on the hotbar, or the first entry of a list.
        let row = match tab {
            Tab::Crafting | Tab::Palette(_) | Tab::Trading(_) | Tab::Mod(_) => 0,
            _ => rows(tab, lists) - 1,
        };
        Menu::Items { tab, col: 0, row }
    }

    /// Apply one press.
    pub fn press(&mut self, nav: Nav, lists: Lists) -> Action {
        match self {
            Menu::Pause { choice } => match nav {
                Nav::Up | Nav::Down => {
                    let n = PAUSE_CHOICES.len();
                    *choice = if nav == Nav::Up { (*choice + n - 1) % n } else { (*choice + 1) % n };
                    Action::None
                }
                Nav::A if *choice == 1 => Action::Open(PadScreen::Advancements),
                Nav::A if *choice == 2 => Action::Open(PadScreen::Statistics),
                Nav::A if *choice == 3 => Action::Open(PadScreen::Skin),
                Nav::A if *choice == 4 => Action::Leave,
                Nav::A | Nav::B | Nav::Start => Action::Close,
                _ => Action::None,
            },
            // Its presses go to the screens (`Game::pad_screen_nav`).
            Menu::Screens => Action::None,
            Menu::Keys { key, shift } => match keyboard_on(&COMMAND_KEYS, nav, key, shift) {
                Action::Close => {
                    *self = Menu::Screens;
                    Action::None
                }
                // v1.13 Track 4: Enter, for a dialog's box of several lines.
                _ if nav == Nav::Rb => Action::Type('\n'),
                action => action,
            },
            // `DeathScreen`: its buttons stacked, Escape does nothing. The
            // confirmation (`ConfirmScreen`): Title Screen then Respawn side
            // by side, Escape answers Respawn.
            Menu::Death { choice, confirm, .. } => match nav {
                Nav::Up | Nav::Down if !*confirm => {
                    *choice = 1 - *choice;
                    Action::None
                }
                Nav::Left | Nav::Right if *confirm => {
                    *choice = 1 - *choice;
                    Action::None
                }
                Nav::A => Action::Death(match (*confirm, *choice) {
                    (false, 0) | (true, 1) => DeathButton::Respawn,
                    _ => DeathButton::TitleScreen,
                }),
                Nav::B | Nav::Start if *confirm => Action::Death(DeathButton::Respawn),
                _ => Action::None,
            },
            Menu::Sign { line, key, shift, .. } => {
                match nav {
                    // `AbstractSignEditScreen.keyPressed`: up and down wrap through the four lines.
                    Nav::Lb => *line = (*line + 3) % 4,
                    Nav::Rb => *line = (*line + 1) % 4,
                    _ => return keyboard(nav, key, shift),
                }
                Action::None
            }
            Menu::Book { .. } => super::gamepad::pad_books::press(self, nav),
            Menu::Rename { pos, key, shift } => {
                let pos = *pos;
                match keyboard(nav, key, shift) {
                    Action::Close => {
                        *self = Menu::Items { tab: Tab::Anvil(pos), col: ANVIL.len(), row: 0 };
                        Action::None
                    }
                    action => action,
                }
            }
            Menu::Items { tab, col, row } => {
                let rows = rows(*tab, lists);
                // Crafting can shrink the list under the cursor.
                *row = (*row).min(rows.saturating_sub(1));
                let len = |r: usize| row_len(*tab, r, lists);
                match nav {
                    Nav::Up | Nav::Down | Nav::Left | Nav::Right | Nav::A | Nav::X | Nav::Y if rows == 0 => {}
                    Nav::Up => *row = (*row + rows - 1) % rows,
                    Nav::Down => *row = (*row + 1) % rows,
                    Nav::Left => *col = (*col + len(*row) - 1) % len(*row),
                    Nav::Right => *col = (*col + 1) % len(*row),
                    Nav::A if slot(*tab, *col, *row, lists) == Slot::AnvilName => {
                        if let Tab::Anvil(pos) = *tab {
                            *self = Menu::Rename { pos, key: (0, 0), shift: false };
                        }
                        return Action::None;
                    }
                    Nav::A => return Action::Click(slot(*tab, *col, *row, lists), false),
                    Nav::X => return Action::Click(slot(*tab, *col, *row, lists), true),
                    Nav::Y => return Action::QuickMove(slot(*tab, *col, *row, lists)),
                    Nav::Lb | Nav::Rb => {
                        let mut cycle = vec![Tab::Inventory, Tab::Crafting];
                        if let Some(c) = lists.catalogue {
                            cycle.extend(creative_tabs(c));
                        }
                        // Containers keep their own screen.
                        if let Some(i) = cycle.iter().position(|t| t == tab) {
                            let step = if nav == Nav::Rb { 1 } else { cycle.len() - 1 };
                            *self = Menu::items(cycle[(i + step) % cycle.len()]);
                        }
                        return Action::None;
                    }
                    Nav::B | Nav::Start => return Action::Close,
                }
                if rows > 0 {
                    *col = (*col).min(len(*row) - 1);
                }
                Action::None
            }
        }
    }

    /// The slot under the cursor, if any.
    pub fn slot(&self, lists: Lists) -> Option<Slot> {
        match *self {
            Menu::Items { tab, col, row } if rows(tab, lists) > 0 => {
                Some(slot(tab, col, row.min(rows(tab, lists) - 1), lists))
            }
            _ => None,
        }
    }
}

/// The on-screen keyboard shared by the sign editor and the anvil's name
/// box: the cursor moves over the keys, A types the key under it (or
/// Shift, Space, Delete, Done), X erases, Y shifts, B or Start is Done.
pub(super) fn keyboard(nav: Nav, key: &mut (usize, usize), shift: &mut bool) -> Action {
    keyboard_on(&SIGN_KEYS, nav, key, shift)
}

/// [`keyboard`] on `layout`'s keys.
pub(super) fn keyboard_on(layout: &Layout, nav: Nav, (col, row): &mut (usize, usize), shift: &mut bool) -> Action {
    let rows = layout.rows();
    let count = |row: usize| layout.count(row);
    match nav {
        Nav::Up | Nav::Down => {
            *row = if nav == Nav::Up { (*row + rows - 1) % rows } else { (*row + 1) % rows };
            *col = (*col).min(count(*row) - 1);
        }
        Nav::Left => *col = (*col + count(*row) - 1) % count(*row),
        Nav::Right => *col = (*col + 1) % count(*row),
        Nav::Y => *shift = !*shift,
        Nav::X => return Action::Erase,
        Nav::B | Nav::Start => return Action::Close,
        Nav::A => {
            if let Some(c) = layout.char(*col, *row, *shift) {
                return Action::Type(c);
            }
            match *col {
                0 => *shift = !*shift,
                1 => return Action::Type(' '),
                2 => return Action::Erase,
                _ => return Action::Close,
            }
        }
        Nav::Lb | Nav::Rb => {}
    }
    Action::None
}

/// Inventory and furnace: a top row (armor, or the furnace's input, fuel
/// and output), three main rows, hotbar. Chest: its storage rows, then the
/// player's. Lists: nine to a row.
fn container_cols(tab: Tab, lists: Lists) -> usize {
    // v1.13 Track 4: a mod's one row stays a row.
    if lists.container == 9 && !matches!(tab, Tab::Mod(_)) { 3 } else { COLS }
}
fn container_rows(tab: Tab, lists: Lists) -> usize {
    lists.container.div_ceil(container_cols(tab, lists))
}
fn rows(tab: Tab, lists: Lists) -> usize {
    match tab {
        Tab::Inventory
        | Tab::Furnace(_)
        | Tab::Brewing(_)
        | Tab::Enchanting(_)
        | Tab::Anvil(_)
        | Tab::Grindstone(_)
        | Tab::Smithing(_)
        | Tab::Beacon(_) => 5,
        Tab::Stonecutter(_) | Tab::Loom(_) | Tab::Cartography(_) => 5 + choice_rows(tab, lists),
        // v1.0 R17c: two rows of offers, the payments and result, then the
        // inventory.
        Tab::Trading(_) => 7,
        Tab::Chest(_) | Tab::EnderChest(_) | Tab::Vehicle(_) | Tab::Mod(_) => container_rows(tab, lists) + 4,
        Tab::Crafting => lists.crafts.div_ceil(COLS),
        Tab::Palette(_) => tab.palette_len(lists).div_ceil(COLS),
    }
}

fn item_row_gap(tab: Tab, lists: Lists, r: usize) -> f32 {
    // The hotbar and the row above the main grid sit a little apart.
    match tab {
        Tab::Inventory
        | Tab::Furnace(_)
        | Tab::Brewing(_)
        | Tab::Enchanting(_)
        | Tab::Anvil(_)
        | Tab::Grindstone(_)
        | Tab::Smithing(_)
        | Tab::Beacon(_) => 4.0 * ((r >= 1) as u8 + (r >= 4) as u8) as f32,
        Tab::Stonecutter(_) | Tab::Loom(_) | Tab::Cartography(_) => {
            let k = choice_rows(tab, lists);
            4.0 * ((r >= 1) as u8 + (r > k) as u8 + (r >= 4 + k) as u8) as f32
        }
        Tab::Trading(_) => 4.0 * ((r >= 2) as u8 + (r >= 3) as u8 + (r >= 6) as u8) as f32,
        Tab::Chest(_) | Tab::EnderChest(_) | Tab::Vehicle(_) | Tab::Mod(_) => {
            let own = container_rows(tab, lists);
            4.0 * ((r >= own) as u8 + (r >= own + 3) as u8) as f32
        }
        Tab::Crafting | Tab::Palette(_) => 0.0,
    }
}

/// The visible item rows and the rectangle they occupy. Notices and
/// inventory drawing must use the same size even when the list scrolls.
pub(super) fn item_panel((sw, sh): gui::Size, tab: Tab, lists: Lists) -> (gui::Rect, usize) {
    let n = rows(tab, lists);
    let footer = if matches!(tab, Tab::Trading(_)) { 62.0 } else { 0.0 };
    let visible = (((sh - 40.0 - footer) / 18.0).floor() as usize).max(1);
    let shown = n.min(visible);
    let pw = COLS as f32 * 18.0 + 12.0;
    let ph = 18.0 * shown.max(1) as f32 + item_row_gap(tab, lists, n.saturating_sub(1)) + 26.0;
    let (px, py) = (((sw - pw) / 2.0).floor(), ((sh - ph - footer) / 2.0).floor().max(0.0));
    ([px, py, pw, ph], shown)
}

fn row_len(tab: Tab, row: usize, lists: Lists) -> usize {
    let list = match tab {
        Tab::Trading(_) if row < 2 => return 5,
        Tab::Trading(_) if row == 2 => return TRADE.len(),
        Tab::Chest(_) | Tab::EnderChest(_) | Tab::Vehicle(_) | Tab::Mod(_) if row < container_rows(tab, lists) => {
            return (lists.container - row * container_cols(tab, lists)).min(container_cols(tab, lists));
        }
        // v1.0 second gap round R3: the four armor slots and the off-hand.
        Tab::Inventory if row == 0 => return ArmorPiece::ALL.len() + 1,
        Tab::Furnace(_) if row == 0 => return FURNACE.len(),
        Tab::Brewing(_) if row == 0 => return BREWING.len(),
        Tab::Enchanting(_) if row == 0 => return ENCHANTING.len(),
        // v0.18 Track 2: the anvil's row ends with its name box.
        Tab::Anvil(_) if row == 0 => return ANVIL.len() + 1,
        Tab::Grindstone(_) if row == 0 => return ANVIL.len(),
        Tab::Smithing(_) if row == 0 => return SMITHING.len(),
        Tab::Stonecutter(_) if row == 0 => return STONECUTTER.len(),
        Tab::Loom(_) if row == 0 => return LOOM.len(),
        Tab::Cartography(_) if row == 0 => return CARTOGRAPHY.len(),
        Tab::Beacon(_) if row == 0 => return super::beacon::PAD_ROW.len(),
        Tab::Stonecutter(_) | Tab::Loom(_) if row <= choice_rows(tab, lists) => {
            return (lists.choices - (row - 1) * COLS).min(COLS);
        }
        Tab::Crafting => lists.crafts,
        Tab::Palette(_) => tab.palette_len(lists),
        _ => return COLS,
    };
    if row + 1 == list.div_ceil(COLS) && !list.is_multiple_of(COLS) { list % COLS } else { COLS }
}

fn slot(tab: Tab, col: usize, row: usize, lists: Lists) -> Slot {
    let inv = |i: usize| Slot::Ref(SlotRef::Inventory(i));
    match tab {
        Tab::Trading(_) if row < 2 => Slot::Ref(SlotRef::Trade(row * 5 + col)),
        Tab::Trading(_) if row == 2 => Slot::Ref(TRADE[col]),
        Tab::Trading(_) if row == 6 => inv(col),
        Tab::Trading(_) => inv(COLS * (row - 2) + col),
        Tab::Inventory if row == 0 && col == ArmorPiece::ALL.len() => Slot::Ref(SlotRef::Offhand),
        Tab::Inventory if row == 0 => Slot::Ref(SlotRef::Armor(ArmorPiece::ALL[col])),
        Tab::Furnace(_) if row == 0 => Slot::Ref(FURNACE[col]),
        Tab::Brewing(_) if row == 0 => Slot::Ref(BREWING[col]),
        Tab::Enchanting(_) if row == 0 => Slot::Ref(ENCHANTING[col]),
        Tab::Anvil(_) if row == 0 && col == ANVIL.len() => Slot::AnvilName,
        Tab::Anvil(_) | Tab::Grindstone(_) if row == 0 => Slot::Ref(ANVIL[col]),
        Tab::Smithing(_) if row == 0 => Slot::Ref(SMITHING[col]),
        Tab::Stonecutter(_) if row == 0 => Slot::Ref(STONECUTTER[col]),
        Tab::Loom(_) if row == 0 => Slot::Ref(LOOM[col]),
        Tab::Cartography(_) if row == 0 => Slot::Ref(CARTOGRAPHY[col]),
        Tab::Beacon(_) if row == 0 => Slot::Ref(super::beacon::PAD_ROW[col]),
        Tab::Stonecutter(_) if row <= choice_rows(tab, lists) => Slot::Ref(SlotRef::CutRecipe((row - 1) * COLS + col)),
        Tab::Loom(_) if row <= choice_rows(tab, lists) => Slot::Ref(SlotRef::LoomChoice((row - 1) * COLS + col)),
        Tab::Stonecutter(_) | Tab::Loom(_) | Tab::Cartography(_) => {
            let r = row - choice_rows(tab, lists);
            if r == 4 { inv(col) } else { inv(COLS * r + col) }
        }
        Tab::Inventory
        | Tab::Furnace(_)
        | Tab::Brewing(_)
        | Tab::Enchanting(_)
        | Tab::Anvil(_)
        | Tab::Grindstone(_)
        | Tab::Smithing(_)
        | Tab::Beacon(_)
            if row == 4 =>
        {
            inv(col)
        }
        Tab::Inventory
        | Tab::Furnace(_)
        | Tab::Brewing(_)
        | Tab::Enchanting(_)
        | Tab::Anvil(_)
        | Tab::Grindstone(_)
        | Tab::Smithing(_)
        | Tab::Beacon(_) => inv(COLS * row + col),
        Tab::Chest(_) | Tab::EnderChest(_) | Tab::Vehicle(_) | Tab::Mod(_) => {
            let own = container_rows(tab, lists);
            if row < own {
                Slot::Ref(SlotRef::Chest(container_cols(tab, lists) * row + col))
            } else if row == own + 3 {
                inv(col)
            } else {
                inv(COLS * (row - own + 1) + col)
            }
        }
        Tab::Crafting => Slot::Recipe(COLS * row + col),
        Tab::Palette(_) => Slot::Palette(COLS * row + col),
    }
}

/// v0.18 Track 4: the creative tabs a controller pages through with LB/RB:
/// Java's item tabs in its order, then Saved Hotbars.
fn creative_tabs(c: &cv::Catalogue) -> impl Iterator<Item = Tab> {
    let of = move |kind: Kind| c.shown().filter(move |&i| c.tabs[i].kind == kind).map(|i| Tab::Palette(i as u8));
    of(Kind::Category).chain(of(Kind::Hotbar))
}

/// Read a cell directly, keeping each stack's components (including a
/// light's level). Only Saved Hotbars can have an empty cell.
fn palette_cell(tab: &cv::Tab, hotbars: &cv::Hotbars, i: usize) -> Option<Option<Stack>> {
    if tab.kind == Kind::Hotbar {
        hotbars.rows.as_flattened().get(i).copied()
    } else {
        tab.items.get(i).copied().map(Some)
    }
}

impl Game {
    /// A seat shares the Controls option with the host, but has its own
    /// mode and permissions. A view can ask from outside the seat's level.
    pub(super) fn pad_catalogue(&self, name: &str) -> Option<&'static cv::Catalogue> {
        let bot = self
            .agents
            .players
            .get(name)
            .filter(|bot| bot.active)
            .or_else(|| self.online_bots().find_map(|(n, bot)| (n == name).then_some(bot)))?;
        let mode = bot.agent.session.mode;
        if !mode.is_creative() {
            return None;
        }
        let operator =
            self.settings.operator_items_tab && super::command_block_edit::game_master(self.player_level(name), mode);
        Some(cv::catalogue_for(operator))
    }

    /// Like the host's Creative screen, leave a tab as soon as it is
    /// hidden. Leaving Creative takes the player back to their inventory.
    pub(super) fn visible_pad_menu(&self, name: &str, menu: Menu) -> Menu {
        let Menu::Items { tab: tab @ Tab::Palette(_), .. } = menu else { return menu };
        let catalogue = self.pad_catalogue(name);
        if tab.palette(catalogue).is_some() {
            return menu;
        }
        Menu::items(catalogue.map_or(Tab::Inventory, |c| Tab::Palette(c.default_tab() as u8)))
    }

    /// v0.18 Track 5: the profile's recipe book, one entry per recipe it
    /// shows, with the result and whether it can be made now (empty for
    /// unknown names).
    pub(super) fn pad_crafts(&self, name: &str) -> Vec<(voxelcraft::crafting::book::RecipeId, Stack, bool)> {
        self.agents.players.get(name).map_or_else(Vec::new, |b| b.agent.book_entries(&self.world))
    }

    /// How many recipes or patterns `name`'s workstation tab offers.
    fn pad_choices(&self, name: &str, tab: Tab) -> usize {
        let Some(b) = self.agents.players.get(name) else { return 0 };
        match tab {
            Tab::Stonecutter(_) => super::workstations::cut_list(&b.agent.session).len(),
            Tab::Loom(_) => super::workstations::loom_view(&b.agent.session).0.len(),
            _ => 0,
        }
    }

    /// What a workstation slot or choice shows for controller player `name`:
    /// a choice shows what it would make.
    fn pad_workstation_slot(&self, name: &str, slot: SlotRef) -> Option<Stack> {
        use super::workstations as ws;
        let session = &self.agents.players.get(name)?.agent.session;
        match slot {
            SlotRef::CutRecipe(i) => {
                let &(item, n) = ws::cut_list(session).get(i)?;
                Some(Stack::new(item, n))
            }
            SlotRef::LoomChoice(i) => {
                let (list, _, _) = ws::loom_view(session);
                let [banner, dye, _] = session.work;
                voxelcraft::content::banner_patterns::loom_result(banner?, dye?, *list.get(i)?)
            }
            SlotRef::CutResult => ws::cut_result(session),
            SlotRef::LoomResult => ws::loom_view(session).2,
            SlotRef::MapResult => ws::cartography_result(session, &self.world),
            s => session.work[ws::work_index(s)?],
        }
    }

    /// v1.13 Track 4: controller player `name`'s open mod menu.
    fn pad_mod_menu(&self, name: &str, id: u32) -> Option<&voxelcraft::session::menus::OpenMenu> {
        self.agents.players.get(name)?.agent.session.mod_menu_as(id)
    }

    /// List lengths for `name`'s screens.
    pub(super) fn pad_lists(&self, name: &str, tab: Tab) -> Lists {
        let crafts = if tab == Tab::Crafting { self.pad_crafts(name).len() } else { 0 };
        self.pad_lists_with_crafts(name, tab, crafts)
    }

    fn pad_lists_with_crafts(&self, name: &str, tab: Tab, crafts: usize) -> Lists {
        Lists {
            choices: self.pad_choices(name, tab),
            crafts,
            catalogue: match tab {
                Tab::Inventory | Tab::Crafting | Tab::Palette(_) => self.pad_catalogue(name),
                _ => None,
            },
            container: match tab {
                Tab::Chest(p) => self.world.container_slots(p),
                Tab::Vehicle(id) => self.mobs.entities.vehicle_slots(id).map_or(0, |s| s.len()),
                Tab::Mod(id) => self.pad_mod_menu(name, id).map_or(0, |m| m.len()),
                _ => 27,
            },
        }
    }

    /// Do what a menu press asked for seat `seat`, playing `name`. Returns
    /// false to close the menu.
    pub(super) fn apply_menu(&mut self, seat: usize, name: &str, menu: &mut Menu, action: Action) -> bool {
        if let Menu::Book { .. } = menu {
            return self.pad_book(seat, name, menu, action);
        }
        let menu = *menu;
        // v1.6 Track 6: the keyboard types into the screen under it.
        if let Menu::Keys { .. } = menu {
            match action {
                Action::Type(c) => self.pad_screen_type(name, Some(c)),
                Action::Erase => self.pad_screen_type(name, None),
                _ => {}
            }
            return true;
        }
        if let Menu::Rename { .. } = menu {
            match action {
                Action::Type(c) => self.pad_rename_type(name, Some(c)),
                Action::Erase => self.pad_rename_type(name, None),
                _ => {}
            }
            return true;
        }
        if let Menu::Sign { cell, front, hanging, line, .. } = menu {
            match action {
                Action::Type(c) => self.pad_sign_type(seat, line, hanging, Some(c)),
                Action::Erase => self.pad_sign_type(seat, line, hanging, None),
                Action::Close | Action::Leave => {
                    self.pad_sign_done(seat, name, cell, front);
                    return false;
                }
                _ => {}
            }
            return true;
        }
        let Menu::Items { tab, .. } = menu else {
            return !matches!(action, Action::Close | Action::Leave);
        };
        let (slot, quick, right) = match action {
            Action::None => return true,
            Action::Close | Action::Leave => return false,
            Action::Click(slot, right) => (slot, false, right),
            Action::QuickMove(slot) => (slot, true, false),
            Action::Type(_)
            | Action::Erase
            | Action::Page(_)
            | Action::Take
            | Action::Sign
            | Action::Death(_)
            | Action::Open(_) => {
                return true;
            }
        };
        let slot = match slot {
            Slot::Ref(s) => s,
            Slot::Palette(i) => {
                let Some(t) = tab.palette(self.pad_catalogue(name)) else { return true };
                let Some(stack) = palette_cell(t, &self.hotbars, i) else { return true };
                // v0.18 Track 4: on Saved Hotbars, Y loads the row under
                // the cursor into this player's hotbar and X saves it there.
                if t.kind == Kind::Hotbar && (quick || right) {
                    let Some(bot) = self.agents.players.get_mut(name) else { return false };
                    if quick {
                        self.hotbars.load(i / COLS, &mut bot.agent.session.inventory);
                    } else {
                        self.hotbars.store(i / COLS, &bot.agent.session.inventory);
                        self.save_hotbars();
                    }
                    self.audio.ui_click();
                    return true;
                }
                stack.map_or(SlotRef::PaletteEmpty, SlotRef::Palette)
            }
            // The name box opens on A ([`Menu::press`]); X and Y do nothing.
            Slot::AnvilName => return true,
            Slot::Recipe(i) => {
                // v0.18 Track 5: A places one set through the recipe book and
                // takes it, Y every set (the book's shift-click); X toggles
                // the craftable filter.
                use voxelcraft::crafting::book::BookType;
                let entry = self.pad_crafts(name).get(i).map(|&(id, ..)| id);
                let Some(bot) = self.agents.players.get_mut(name) else { return false };
                if right {
                    let book = &mut bot.agent.session.recipe_book;
                    let filtering = book.settings(BookType::Crafting).filtering;
                    book.set_filtering(BookType::Crafting, !filtering);
                } else if let Some(id) = entry {
                    let recipe = Command::Recipe(id, quick);
                    let _ = bot.agent.execute_with_rules(
                        recipe,
                        &self.gamerules,
                        &mut self.world,
                        &mut self.mobs.entities,
                        &[],
                    );
                }
                self.audio.ui_click();
                return true;
            }
        };
        if !right && self.pad_double_click(seat, name, tab.container(), slot, quick) {
            self.audio.ui_click();
            return true;
        }
        // v1.0 final track F1: with a stack held, A or X starts a drag.
        if !quick && self.pad_begin_drag(seat, name, tab.container(), slot, right) {
            return true;
        }
        self.pad_click(seat, name, tab.container(), slot, quick, right);
        self.audio.ui_click();
        true
    }

    /// v1.0 second gap round R5: the screen slot under a controller
    /// player's cursor, a palette cell as its stack (`None` for a recipe,
    /// the name box or anything else that isn't a slot).
    pub(super) fn pad_slot_ref(&self, name: &str, tab: Tab, slot: Slot) -> Option<SlotRef> {
        match slot {
            Slot::Ref(s) => Some(s),
            // Slot keys act on category items only, never on Saved Hotbars.
            Slot::Palette(i) => tab.palette(self.pad_catalogue(name))?.items.get(i).copied().map(SlotRef::Palette),
            _ => None,
        }
    }

    /// Closing a screen returns the stack on the cursor to the inventory,
    /// throwing whatever doesn't fit.
    /// v1.0 gap track 6b: the stack in `slot` of controller player
    /// `name`'s screen on `tab`, where a bundle can be picked from: their
    /// inventory, the open chest, vehicle or ender chest, or the palette.
    pub(super) fn pad_slot_stack(&self, name: &str, tab: Tab, slot: Slot) -> Option<Stack> {
        let bot = self.agents.players.get(name)?;
        match slot {
            Slot::Ref(SlotRef::Inventory(i)) => bot.agent.session.inventory.slots.get(i).copied().flatten(),
            Slot::Ref(SlotRef::Chest(i)) => match tab {
                Tab::Vehicle(id) => self.mobs.entities.vehicle_slots(id).and_then(|s| s.get(i).copied().flatten()),
                Tab::Chest(pos) => self.world.chest_slot(pos, i),
                Tab::EnderChest(_) => bot.agent.session.ender.slots.get(i).copied().flatten(),
                Tab::Mod(id) => bot.agent.session.mod_menu_as(id)?.stack(i),
                _ => None,
            },
            Slot::Palette(i) => palette_cell(tab.palette(self.pad_catalogue(name))?, &self.hotbars, i)?,
            // v1.0 gap track 6c: the workstations' input slots, as the
            // controller screen draws them, so a bundle there can be picked.
            Slot::Ref(SlotRef::FurnaceInput | SlotRef::FurnaceFuel) => {
                let Tab::Furnace(pos) = tab else { return None };
                let furnace = self.world.furnace(pos)?;
                if slot == Slot::Ref(SlotRef::FurnaceInput) { furnace.input } else { furnace.fuel }
            }
            Slot::Ref(SlotRef::BrewIngredient | SlotRef::BrewFuel | SlotRef::BrewBottle(_)) => {
                let Tab::Brewing(pos) = tab else { return None };
                let brewing = self.world.brewing_stand(pos)?;
                match slot {
                    Slot::Ref(SlotRef::BrewBottle(i)) => brewing.bottles[i],
                    Slot::Ref(SlotRef::BrewIngredient) => brewing.ingredient,
                    _ => brewing.fuel,
                }
            }
            Slot::Ref(SlotRef::EnchantItem | SlotRef::AnvilLeft | SlotRef::SmithTemplate) => self.pad_work(name)[0],
            Slot::Ref(SlotRef::EnchantLapis | SlotRef::AnvilRight | SlotRef::SmithBase) => self.pad_work(name)[1],
            Slot::Ref(SlotRef::SmithAddition) => self.pad_work(name)[2],
            Slot::Ref(s) if super::workstations::is_workstation_slot(s) => self.pad_workstation_slot(name, s),
            _ => None,
        }
    }

    pub(super) fn close_pad_menu(&mut self, name: &str) {
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        bot.agent.close_menu(&mut self.mobs.entities);
    }

    /// The controller sign editor: the board with its four lines, the
    /// keyboard, and what the buttons do.
    fn pad_sign_ui(&self, ui: &mut Ui, name: &str, hanging: bool, line: usize, key: (usize, usize), shift: bool) {
        let (sw, sh) = ui.size();
        let Some(lines) = self.pad_sign_text(name) else { return };
        let title = if hanging { "Edit Hanging Sign Message" } else { "Edit Sign Message" };
        let top = (sh / 2.0 - 100.0).max(4.0).floor();
        ui.text(((sw - Ui::text_width(title)) / 2.0).floor(), top, title, WHITE);
        let width = if hanging { 60.0 } else { 90.0 } + 24.0;
        let left = ((sw - width) / 2.0).floor();
        ui.rect(left, top + 14.0, width, 4.0 * 12.0 + 8.0, [0.60, 0.47, 0.29, 1.0]);
        for (i, text) in lines.iter().enumerate() {
            let y = top + 18.0 + i as f32 * 12.0;
            let shown = if i == line { format!("> {text}_") } else { text.clone() };
            let x = ((sw - Ui::text_width(&shown)) / 2.0).floor();
            ui.text_flat(x, y, &shown, [0.0, 0.0, 0.0, 1.0]);
        }
        let y = pad_keyboard_ui(ui, top + 4.0 * 12.0 + 30.0, key, shift);
        let help = "A type  X delete  Y shift  LB/RB line  B done";
        ui.text(((sw - Ui::text_width(help)) / 2.0).floor(), y + 4.0, help, WHITE);
    }

    /// v0.18 Track 2: the controller's anvil name box: the text (or the
    /// item's own name) and the keyboard.
    fn pad_rename_ui(&self, ui: &mut Ui, name: &str, key: (usize, usize), shift: bool) {
        let (sw, sh) = ui.size();
        let title = "Repair & Name";
        let top = (sh / 2.0 - 80.0).max(4.0).floor();
        ui.text(((sw - Ui::text_width(title)) / 2.0).floor(), top, title, WHITE);
        let text = self.pad_anvil_name(name).unwrap_or_default();
        let (w, left) = (110.0, ((sw - 110.0) / 2.0).floor());
        style::inset(ui, left, top + 14.0, w, 16.0, 0x000000);
        let shown = gui::fit(&format!("{text}_"), w - 8.0);
        ui.text(left + 4.0, top + 18.0, &shown, WHITE);
        let y = pad_keyboard_ui(ui, top + 40.0, key, shift);
        let help = "A type  X delete  Y shift  B done";
        ui.text(((sw - Ui::text_width(help)) / 2.0).floor(), y + 4.0, help, WHITE);
    }

    /// The text the anvil's name box shows for controller player `name`:
    /// what they typed, or the left item's own name; `None` without one.
    pub(super) fn pad_anvil_name(&self, name: &str) -> Option<String> {
        let session = &self.agents.players.get(name)?.agent.session;
        let left = session.work[0]?;
        Some(session.anvil_name().map_or_else(|| left.display_name().to_string(), str::to_string))
    }

    /// A controller player typed or erased a character in the anvil's name box.
    fn pad_rename_type(&mut self, name: &str, typed: Option<char>) {
        let Some(mut text) = self.pad_anvil_name(name) else { return };
        match typed {
            Some(c) => text.push(c),
            None => {
                text.pop();
            }
        }
        if let Some(bot) = self.agents.players.get_mut(name)
            && bot.agent.session.set_anvil_name(&text)
        {
            self.audio.ui_click();
        }
    }
}

/// The on-screen keyboard from `y`, centred, with key `key` lit; returns
/// the y under it.
pub(super) fn pad_keyboard_ui(ui: &mut Ui, y: f32, key: (usize, usize), shift: bool) -> f32 {
    pad_keyboard_ui_on(&SIGN_KEYS, ui, y, key, shift)
}

/// [`pad_keyboard_ui`] for `layout`'s keys.
pub(super) fn pad_keyboard_ui_on(layout: &Layout, ui: &mut Ui, mut y: f32, key: (usize, usize), shift: bool) -> f32 {
    let sw = ui.size().0;
    {
        for row in 0..layout.rows() {
            let count = layout.count(row);
            let w = if row + 1 < layout.rows() { 16.0 } else { 40.0 };
            let x0 = ((sw - count as f32 * (w + 2.0)) / 2.0).floor();
            for col in 0..count {
                let x = x0 + col as f32 * (w + 2.0);
                let lit = (col, row) == key;
                // v0.18 Track 2: the lit key is the hot button, outlined white.
                style::button(ui, [x, y, w, 14.0], if lit { style::State::Hot } else { style::State::Normal });
                let label = match layout.char(col, row, shift) {
                    Some(c) => c.to_string(),
                    None if col == 0 && shift => "SHIFT".to_string(),
                    None => SPECIAL_KEYS.get(col).copied().unwrap_or_default().to_string(),
                };
                ui.text(x + ((w - Ui::text_width(&label)) / 2.0).floor(), y + 3.0, &label, WHITE);
            }
            y += 16.0;
        }
    }
    y
}

impl Game {
    /// v1.0 R17: Java's death screen (or its quit confirmation) in a
    /// controller player's view, as the host's own draws it: the red
    /// gradient, the title at twice its size, the death message and score,
    /// and the buttons, greyed for the first 20 client ticks.
    fn pad_death_ui(&self, ui: &mut Ui, name: &str, choice: usize, opened: u64, confirm: bool) {
        use super::death::{self, DeathScreen};
        let size = ui.size();
        let (sw, _) = size;
        style::backdrop(ui, style::DEATH_VEIL_TOP, style::DEATH_VEIL_BOTTOM);
        let live = death::live_since(opened, self.client_ticks);
        let state = |i: usize| match (live, i == choice) {
            (false, _) => style::State::Disabled,
            (true, true) => style::State::Hot,
            (true, false) => style::State::Normal,
        };
        let button = |ui: &mut Ui, rect: [f32; 4], label: &str, s: style::State| {
            style::button(ui, rect, s);
            let x = rect[0] + ((rect[2] - Ui::text_width(label)) / 2.0).floor();
            ui.text(x, rect[1] + ((rect[3] - 8.0) / 2.0).floor(), label, style::text_colour(s));
        };
        if confirm {
            let (top, [quit, again]) = death::confirm_layout(size);
            let title = "Are you sure you want to quit?";
            ui.text(((sw - Ui::text_width(title)) / 2.0).floor(), top, title, WHITE);
            button(ui, quit, "Title Screen", state(0));
            button(ui, again, "Respawn", state(1));
            return;
        }
        let Some(bot) = self.agents.players.get(name) else { return };
        let vitals = &bot.agent.session.vitals;
        let cause = vitals.death.as_deref().map(|cause| crate::simulation::death_message::line(name, Some(cause)));
        death::draw_text(ui, DeathScreen::title_text(self.hardcore), cause.as_deref(), vitals.xp.total, sw);
        let [respawn, title] = death::button_rects(size);
        button(ui, respawn, if self.hardcore { "Spectate World" } else { "Respawn" }, state(0));
        button(ui, title, "Title Screen", state(1));
    }

    /// Draws `menu` over a controller player's view.
    pub(super) fn pad_menu_ui(&self, ui: &mut Ui, name: &str, menu: Menu) {
        let (sw, sh) = ui.size();
        if !matches!(menu, Menu::Death { .. }) {
            ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        }
        let Some(bot) = self.agents.players.get(name) else { return };
        let inv = &bot.agent.session.inventory;
        let dial = crate::item::Dial {
            death: bot.agent.session.last_death,
            yaw: bot.agent.session.player.yaw,
            x: bot.agent.session.player.pos.x,
            z: bot.agent.session.player.pos.z,
            spawn_x: self.world_spawn.x as f64 + 0.5,
            spawn_z: self.world_spawn.z as f64 + 0.5,
            spawn_dimension: self.world_spawn_dimension,
            dimension: self.dimension,
            lodestone: None,
            day_time: self.day_time as f32,
            spin: self.lost_dials().0,
            clock_spin: self.lost_dials().1,
        };
        let (tab, col, row) = match menu {
            Menu::Pause { choice } => {
                let title = format!("{name}: paused");
                let top = pause_top(sh);
                ui.text(((sw - Ui::text_width(&title)) / 2.0).floor(), top, &title, WHITE);
                for (i, label) in PAUSE_CHOICES.iter().enumerate() {
                    let (w, y) = (100.0, top + 20.0 + 22.0 * i as f32);
                    let x = ((sw - w) / 2.0).floor();
                    let lit = i == choice;
                    style::button(ui, [x, y, w, 18.0], if lit { style::State::Hot } else { style::State::Normal });
                    ui.text(((sw - Ui::text_width(label)) / 2.0).floor(), y + 5.0, label, WHITE);
                }
                return;
            }
            Menu::Death { choice, opened, confirm } => {
                self.pad_death_ui(ui, name, choice, opened, confirm);
                return;
            }
            Menu::Items { tab, col, row } => (tab, col, row),
            Menu::Sign { hanging, line, key, shift, .. } => {
                self.pad_sign_ui(ui, name, hanging, line, key, shift);
                return;
            }
            Menu::Rename { key, shift, .. } => {
                self.pad_rename_ui(ui, name, key, shift);
                return;
            }
            Menu::Book { .. } => {
                self.pad_book_ui(ui, name, menu);
                return;
            }
            // v1.5 Track 5: `Game::pad_screens_ui` (v1.6 Track 6: with
            // the keyboard over it).
            Menu::Screens | Menu::Keys { .. } => return,
        };
        let items = MenuItems { session: &bot.agent.session, container: tab.container(), dial };
        let crafts = if tab == Tab::Crafting { self.pad_crafts(name) } else { Vec::new() };
        let lists = self.pad_lists_with_crafts(name, tab, crafts.len());
        let palette = tab.palette(lists.catalogue);
        let n = rows(tab, lists);
        let row = row.min(n.saturating_sub(1));
        let ([px, py, pw, ph], shown) = item_panel((sw, sh), tab, lists);
        // Long lists scroll to keep the cursor in view.
        let first = (row + 1).saturating_sub(shown / 2 + 1).min(n - shown);
        ui.rect(px, py, pw, ph, [0.12, 0.12, 0.14, 0.92]);
        style::outline(ui, [px - 1.0, py - 1.0, pw + 2.0, ph + 2.0], style::srgb(style::token::OUTLINE));
        let creative = lists.catalogue.is_some();
        // v0.18 Track 5: the crafting tab is the recipe book, with its filter.
        let filter = {
            use voxelcraft::crafting::book::{self, BookType};
            let filtering = bot.agent.session.recipe_book.settings(BookType::Crafting).filtering;
            if filtering { BookType::Crafting.filter_label() } else { book::SHOWING_ALL }
        };
        let book_title =
            format!("Recipe Book: {filter}  (X: filter, {})", if creative { "RB: items" } else { "LB: inventory" });
        let tab_title;
        let title = match tab {
            Tab::Inventory => "Inventory  (RB: recipe book)",
            Tab::Crafting => book_title.as_str(),
            Tab::Palette(_) => {
                let Some(t) = palette else { return };
                tab_title = if t.kind == Kind::Hotbar {
                    format!("{}  (Y: load row, X: save row)", t.title)
                } else {
                    format!("{}  (LB/RB: tabs)", t.title)
                };
                &tab_title
            }
            Tab::Chest(p) if super::crafter::is_crafter(&self.world, p) && self.world.custom_name(p).is_none() => {
                "Crafter  (A on an empty slot: toggle)"
            }
            // v1.1 Track 5: custom names (`getDisplayName`).
            Tab::Chest(p) => self.world.container_display_name(p, super::hud::container_title(self.world.get_block(p))),
            Tab::EnderChest(_) => "Ender Chest",
            Tab::Vehicle(id) => self.mobs.entities.vehicle_title(id),
            Tab::Furnace(_) => "Furnace",
            Tab::Brewing(_) => "Brewing Stand  (fuel, ingredient, bottles)",
            Tab::Enchanting(_) => "Enchant  (item, lapis, offers)",
            Tab::Anvil(_) => "Anvil  (item, material or book, result)",
            Tab::Grindstone(_) => "Repair & Disenchant  (item, item, result)",
            Tab::Trading(_) => "Trading  (offers; payments and result)",
            Tab::Smithing(_) => "Smithing  (template, diamond gear, ingot, result)",
            Tab::Stonecutter(_) => "Stonecutter  (input, result; then recipes)",
            Tab::Loom(_) => "Loom  (banner, dye, pattern, result; then patterns)",
            Tab::Cartography(_) => "Cartography Table  (map, paper/map/glass pane, result)",
            Tab::Beacon(_) => "Beacon  (payment, powers, done)",
            Tab::Mod(id) => {
                let title = bot.agent.session.mod_menu_as(id).map(|m| m.title()).unwrap_or_default();
                let title = super::mod_menus::title_line(&title, pw as i32 - 12);
                ui.styled(px + 6.0, py + 5.0, &title, WHITE);
                ""
            }
        };
        ui.text(px + 6.0, py + 5.0, title, WHITE);
        let chest = match tab {
            Tab::Chest(pos) => self.world.chest(pos),
            Tab::EnderChest(_) => Some(&bot.agent.session.ender),
            _ => None,
        };
        let furnace = match tab {
            Tab::Furnace(pos) => self.world.furnace(pos),
            _ => None,
        };
        let brewing = match tab {
            Tab::Brewing(pos) => self.world.brewing_stand(pos),
            _ => None,
        };
        // The table's slots and offers, as this player sees them.
        let work = self.pad_work(name);
        let offers = match (tab, work[0]) {
            (Tab::Enchanting(pos), Some(item)) if crate::enchant::table_accepts(item) => crate::enchant::offers(
                bot.agent.session.vitals.xp.seed,
                item,
                crate::enchant::bookshelves(&self.world, pos),
            ),
            _ => Default::default(),
        };
        let anvil = super::screen::anvil_preview(tab.container(), &bot.agent.session);
        let smithing = match tab {
            Tab::Smithing(_) => bot.agent.session.smithing_preview(),
            _ => None,
        };
        if let Some((r, too_expensive)) = anvil.filter(|_| !matches!(tab, Tab::Grindstone(_))) {
            // Java's cost line, beside the anvil's slots.
            let short = !bot.agent.session.mode.is_creative() && bot.agent.session.vitals.xp.level < r.cost;
            let (text, colour) = if too_expensive {
                ("Too Expensive!".to_string(), [1.0, 0.38, 0.38, 1.0])
            } else {
                (format!("Cost: {}", r.cost), if short { [1.0, 0.38, 0.38, 1.0] } else { [0.5, 1.0, 0.13, 1.0] })
            };
            ui.text(px + 6.0 + 18.0 * 4.0 + 6.0, py + 28.0, &text, colour);
        }
        // v0.18 Track 2: the name box's text beside the anvil's row.
        if let (Tab::Anvil(_), Some(text)) = (tab, self.pad_anvil_name(name)) {
            let x = px + 6.0 + 18.0 * 4.0 + 6.0;
            ui.text(x, py + 19.0, &gui::fit(&text, px + pw - x - 4.0), WHITE);
        }
        let mut hovered = None;
        let mut clue = None;
        for r in first..first + shown {
            for c in 0..row_len(tab, r, lists) {
                let offset = if matches!(tab, Tab::Chest(_) | Tab::EnderChest(_) | Tab::Vehicle(_))
                    && r < container_rows(tab, lists)
                {
                    if lists.container == 9 {
                        54.0
                    } else if lists.container == 5 {
                        36.0
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let (x, y) = (
                    px + 6.0 + offset + 18.0 * c as f32,
                    py + 18.0 + 18.0 * (r - first) as f32 + item_row_gap(tab, lists, r),
                );
                // v0.18 Track 2: slots keep a frame on the dark panel.
                ui.rect(x, y, 17.0, 17.0, [0.3, 0.3, 0.32, 0.95]);
                style::outline(ui, [x, y, 17.0, 17.0], style::veil(style::token::SLOT, 0.5));
                let cell = slot(tab, c, r, lists);
                let stack = match cell {
                    Slot::Ref(SlotRef::Armor(p)) => inv.armor[p as usize],
                    Slot::Ref(SlotRef::Offhand) => inv.offhand,
                    Slot::Ref(SlotRef::Trade(i)) => {
                        if let Tab::Trading(id) = tab {
                            self.mobs
                                .entities
                                .merchant(id)
                                .and_then(|m| m.villager.as_ref())
                                .and_then(|v| v.offers.get(i).copied().flatten())
                                .map(|o| o.output)
                        } else {
                            None
                        }
                    }
                    Slot::Ref(SlotRef::Inventory(i)) => inv.slots[i],
                    Slot::Ref(SlotRef::Chest(i)) => {
                        if let Tab::Vehicle(id) = tab {
                            self.mobs.entities.vehicle_slots(id).and_then(|s| s.get(i).copied().flatten())
                        } else if let Tab::Chest(pos) = tab {
                            self.world.chest_slot(pos, i)
                        } else if let Tab::Mod(id) = tab {
                            bot.agent.session.mod_menu_as(id).and_then(|m| m.stack(i))
                        } else {
                            chest.and_then(|ch| ch.slots[i])
                        }
                    }
                    Slot::Ref(SlotRef::FurnaceInput) => furnace.and_then(|f| f.input),
                    Slot::Ref(SlotRef::FurnaceFuel) => furnace.and_then(|f| f.fuel),
                    Slot::Ref(SlotRef::FurnaceOutput) => furnace.and_then(|f| f.output),
                    Slot::Ref(SlotRef::BrewBottle(i)) => brewing.and_then(|b| b.bottles[i]),
                    Slot::Ref(SlotRef::BrewIngredient) => brewing.and_then(|b| b.ingredient),
                    Slot::Ref(SlotRef::BrewFuel) => brewing.and_then(|b| b.fuel),
                    Slot::Ref(SlotRef::EnchantItem | SlotRef::AnvilLeft) => work[0],
                    Slot::Ref(SlotRef::EnchantLapis | SlotRef::AnvilRight) => work[1],
                    Slot::Ref(SlotRef::AnvilResult) => anvil.map(|(r, _)| r.output),
                    Slot::Ref(SlotRef::SmithTemplate) => work[0],
                    Slot::Ref(SlotRef::SmithBase) => work[1],
                    Slot::Ref(SlotRef::SmithAddition) => work[2],
                    Slot::Ref(SlotRef::SmithResult) => smithing,
                    Slot::Ref(SlotRef::TradePay(i)) => work[i],
                    Slot::Ref(SlotRef::TradeResult) => match tab {
                        Tab::Trading(id) => self
                            .mobs
                            .entities
                            .merchant(id)
                            .and_then(|m| m.villager.as_ref())
                            .and_then(|v| super::trading::sell_item(v, &bot.agent.session).1),
                        _ => None,
                    },
                    Slot::Ref(s) if super::workstations::is_workstation_slot(s) => self.pad_workstation_slot(name, s),
                    Slot::Ref(_) => None,
                    Slot::Recipe(i) => crafts.get(i).map(|&(_, result, _)| result),
                    Slot::Palette(i) => palette.and_then(|t| palette_cell(t, &self.hotbars, i)).flatten(),
                    Slot::AnvilName => {
                        // A name tag's shape marks the name box.
                        if let Some(layer) = crate::item::Item::NAME_TAG.icon_layer() {
                            ui.icon_shape(x, y, 16.0, layer, [0.0, 0.0, 1.0, 1.0], style::srgba(0xE0E0E0, 0.6));
                        }
                        None
                    }
                };
                // v1.0 gap Track 3b: a mount's empty saddle and body slots
                // show the item they take, as on the mount screen.
                if let (None, Tab::Vehicle(id), Slot::Ref(SlotRef::Chest(i @ (0 | 1)))) = (stack, tab, cell)
                    && let Some(layer) = super::hud::mount_slot_sprite(self.mobs.entities.mount_screen(id), i)
                {
                    super::hud::slot_hint(ui, x, y, layer);
                }
                if let Some(stack) = stack {
                    let pos = (x - 0.5, y - 0.5);
                    match cell {
                        Slot::Ref(slot) => {
                            let used = match slot {
                                SlotRef::Inventory(i) => bot.hand.slot_icon(inv, bot.agent.selected, Some(i)),
                                SlotRef::Offhand => bot.hand.slot_icon(inv, bot.agent.selected, None),
                                _ => None,
                            };
                            items.draw(ui, pos, Some(slot), stack, true, used);
                        }
                        _ => draw_stack(ui, pos.0, pos.1, stack, true, dial),
                    }
                }
                // v0.18 Track 5: recipes missing ingredients are red, as in the book.
                if let Slot::Recipe(i) = cell
                    && crafts.get(i).is_some_and(|&(.., craftable)| !craftable)
                {
                    ui.rect(x - 0.5, y - 0.5, 16.0, 16.0, [0.8, 0.1, 0.1, 0.35]);
                }
                // v0.16 Track C: the beacon's power buttons and Done.
                if let (Tab::Beacon(pos), Slot::Ref(s)) = (tab, cell) {
                    let levels = self.world.beacon(pos).map_or(0, |b| b.levels);
                    super::beacon::draw_pad_control(ui, &bot.agent.session, levels, s, x, y);
                }
                if let Slot::Ref(SlotRef::EnchantOffer(i)) = cell
                    && offers[i].cost > 0
                {
                    // The level cost, green when this player can pay it.
                    let a = &bot.agent;
                    let lapis = work[1].map_or(0, |s| s.count) as usize;
                    let paid = a.creative || (lapis > i && a.vitals.xp.level >= offers[i].cost);
                    let cost = offers[i].cost.to_string();
                    let colour = if paid { [0.5, 1.0, 0.13, 1.0] } else { [0.6, 0.35, 0.35, 1.0] };
                    ui.text(x + 9.0 - Ui::text_width(&cost) / 2.0, y + 5.0, &cost, colour);
                    if (c, r) == (col, row) {
                        clue = offers[i].clue;
                    }
                }
                // v0.17 Track C1: a crafter's disabled slots.
                if let (Tab::Chest(pos), Slot::Ref(SlotRef::Chest(i))) = (tab, cell)
                    && self.world.crafter_slot_disabled(pos, i)
                {
                    super::crafter::draw_disabled(ui, x, y, 17.0);
                }
                if (c, r) == (col, row) {
                    // The cursor: the hover veil and a white frame, so it
                    // shows without colour.
                    ui.rect(x, y, 17.0, 17.0, [1.0, 1.0, 1.0, 0.35]);
                    style::outline(ui, [x - 1.0, y - 1.0, 19.0, 19.0], WHITE);
                    hovered = Some((stack, x, y));
                }
            }
        }
        // v0.17 Track C1: the crafter's indicator and result preview beside its grid.
        if let Tab::Chest(pos) = tab
            && super::crafter::is_crafter(&self.world, pos)
            && first == 0
        {
            let (x, y) = (px + 6.0 + 54.0 + 18.0 * 3.0 + 4.0, py + 18.0 + 18.0);
            let powered =
                self.world.get_block(pos).and_then(crate::world::crafter::decode).is_some_and(|s| s.triggered);
            super::crafter::draw_indicator(ui, x, y, powered);
            ui.rect(x + 22.0, y - 1.0, 17.0, 17.0, [0.3, 0.3, 0.32, 0.95]);
            if let Some(stack) = self.world.crafter_result(pos) {
                draw_stack(ui, x + 21.5, y - 1.5, stack, true, dial);
            }
        }
        if let Some(f) = furnace {
            // Flame (fuel left) and arrow (cooking) beside the furnace slots.
            // v0.18 Track 2: the desktop screen's pixel flame and arrow.
            let (x, y) = (px + 6.0 + 18.0 * 3.0 + 4.0, py + 18.0);
            style::flame(ui, x, y + 1.0, f.burn_progress());
            style::arrow(ui, x + 16.0, y, f.cook_progress());
        }
        if n == 0 {
            ui.text(px + 6.0, py + 20.0, "Nothing to craft", [0.7, 0.7, 0.7, 1.0]);
        }
        if let Tab::Trading(id) = tab
            && row < 2
        {
            let i = row * 5 + col;
            self.pad_trade_details(ui, (id, bot.agent.session.id), i, px, py + ph + 18.0);
        }
        if let Some((stack, x, y)) = hovered {
            let palette = matches!(tab, Tab::Palette(_));
            let stack = stack.filter(|s| palette || !voxelcraft::inventory::extra::hides_tooltip(s));
            // v1.0 gap track 6b: a bundle's contents tooltip, with this
            // player's pick (the right stick), as the desktop shows it; Java
            // shows it even while a stack is held.
            if let Some(stack) = stack.filter(|s| voxelcraft::content::bundle::is_bundle(s.item)) {
                let selected = self.pad_bundle_pick(name);
                let lines = self.tooltip_lines(&stack, palette, &bot.agent.session, Vec::new());
                self.bundle_tooltip_at(ui, stack, selected, &Tip::of_item(&stack, lines), (x + 18.0, y + 6.0), dial);
            }
            if let Some(held) = inv.cursor {
                items.draw(ui, (x + 6.0, y + 6.0), None, held, true, None);
            } else if stack.is_some_and(|s| voxelcraft::content::bundle::is_bundle(s.item)) {
                // Its tooltip above names it.
            } else if let Some((e, level)) = clue {
                let text = format!("{} . . . ?", e.describe(level));
                let tx = (x + 9.0 - Ui::text_width(&text) / 2.0).clamp(0.0, (sw - Ui::text_width(&text)).max(0.0));
                let ty = (py + ph + 2.0).min(sh - 10.0);
                ui.rect(tx - 2.0, ty - 1.0, Ui::text_width(&text) + 4.0, 10.0, [0.0, 0.0, 0.0, 0.8]);
                ui.text(tx, ty, &text, WHITE);
            } else if let Some(stack) = stack {
                // v1.14 Track 6: the same tooltip as the mouse's, beside
                // the slot, inside this player's part of the screen.
                let lines = self.tooltip_lines(&stack, palette, &bot.agent.session, Vec::new());
                let tip = Tip::of_item(&stack, lines);
                let (w, h) = tip.size();
                let (tx, ty) = super::tooltips::beside((x + 9.0, y + 9.0), (sw, sh), w, h);
                tip.draw(ui, (tx, ty.max(4.0)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Lists = Lists { crafts: 0, catalogue: None, container: 27, choices: 0 };

    /// v1.0 second gap round R15 (AUT-04c): the controller's book menu.
    #[test]
    fn book_menus_turn_pages_take_books_write_and_sign() {
        let mut lectern = super::super::gamepad::pad_books::book_menu(Some(IVec3::ONE), 0, 0, false);
        assert_eq!(lectern.press(Nav::Left, NONE), Action::Page(false));
        assert_eq!(lectern.press(Nav::Rb, NONE), Action::Page(true));
        assert_eq!(lectern.press(Nav::A, NONE), Action::Take);
        assert_eq!(lectern.press(Nav::B, NONE), Action::Close);
        let mut held = super::super::gamepad::pad_books::book_menu(None, 2, 0, false);
        assert_eq!(held.press(Nav::A, NONE), Action::None, "a held book has nothing to take");
        let mut quill = super::super::gamepad::pad_books::book_menu(None, 2, 0, true);
        assert_eq!(quill.press(Nav::A, NONE), Action::Type('1'));
        assert_eq!(quill.press(Nav::X, NONE), Action::Erase);
        assert_eq!(quill.press(Nav::Rb, NONE), Action::Page(true));
        assert_eq!(quill.press(Nav::Start, NONE), Action::Sign);
        if let Menu::Book { signing, .. } = &mut quill {
            *signing = true;
        }
        assert_eq!(quill.press(Nav::Rb, NONE), Action::None, "no page turns on the title page");
        assert_eq!(quill.press(Nav::B, NONE), Action::None);
        assert!(matches!(quill, Menu::Book { signing: false, .. }), "B leaves the title page");
        assert_eq!(quill.press(Nav::B, NONE), Action::Close, "B is Done");
    }
    fn inv(i: usize) -> Option<Slot> {
        Some(Slot::Ref(SlotRef::Inventory(i)))
    }

    #[test]
    fn workstation_tabs_reject_replacements_of_another_type() {
        use crate::world::block::Block;
        let cases = [
            (Tab::Chest(IVec3::ZERO), Block::CHEST),
            (Tab::Furnace(IVec3::ZERO), Block::FURNACE),
            (Tab::Brewing(IVec3::ZERO), Block::BREWING_STAND),
            (Tab::Enchanting(IVec3::ZERO), Block::ENCHANTING_TABLE),
            (Tab::Anvil(IVec3::ZERO), Block::ANVIL),
            (Tab::Smithing(IVec3::ZERO), Block::SMITHING_TABLE),
        ];
        for (tab, expected) in cases {
            for (_, block) in cases {
                assert_eq!(tab.container().matches_block(block), block == expected, "{tab:?}: {block:?}");
            }
            assert!(!tab.container().matches_block(Block::AIR));
        }
        assert!(Tab::Anvil(IVec3::ZERO).container().matches_block(Block::CHIPPED_ANVIL));
        assert!(Tab::Anvil(IVec3::ZERO).container().matches_block(Block::DAMAGED_ANVIL));
        assert!(Tab::Furnace(IVec3::ZERO).container().matches_block(Block::LIT_FURNACE));
    }

    #[test]
    fn inventory_cursor_wraps_and_clamps_to_the_armor_row() {
        let mut m = Menu::items(Tab::Inventory);
        assert_eq!(m.slot(NONE), inv(0), "starts on the hotbar");
        m.press(Nav::Left, NONE);
        assert_eq!(m.slot(NONE), inv(8));
        m.press(Nav::Down, NONE);
        // v1.0 second gap round R3: the armor row ends with the off-hand.
        assert_eq!(m.slot(NONE), Some(Slot::Ref(SlotRef::Offhand)), "wraps to the armor row, clamped");
        m.press(Nav::Left, NONE);
        assert_eq!(m.slot(NONE), Some(Slot::Ref(SlotRef::Armor(ArmorPiece::Boots))));
        m.press(Nav::Down, NONE);
        assert_eq!(m.slot(NONE), inv(9 + 3));
        assert_eq!(m.press(Nav::A, NONE), Action::Click(Slot::Ref(SlotRef::Inventory(12)), false));
        assert_eq!(m.press(Nav::X, NONE), Action::Click(Slot::Ref(SlotRef::Inventory(12)), true));
        assert_eq!(m.press(Nav::B, NONE), Action::Close);
    }

    #[test]
    fn container_rows_map_to_their_slots_then_the_player() {
        let pos = IVec3::new(1, 2, 3);
        let mut m = Menu::items(Tab::Chest(pos));
        assert_eq!(m.slot(NONE), inv(0));
        m.press(Nav::Down, NONE);
        assert_eq!(m.slot(NONE), Some(Slot::Ref(SlotRef::Chest(0))));
        m.press(Nav::Up, NONE);
        m.press(Nav::Up, NONE);
        assert_eq!(m.slot(NONE), inv(27), "bottom main row");
        assert_eq!(m.press(Nav::Y, NONE), Action::QuickMove(Slot::Ref(SlotRef::Inventory(27))));
        m.press(Nav::Rb, NONE);
        assert!(matches!(m, Menu::Items { tab: Tab::Chest(_), .. }), "containers don't switch tabs");

        let mut f = Menu::items(Tab::Furnace(pos));
        f.press(Nav::Left, NONE);
        f.press(Nav::Down, NONE);
        assert_eq!(f.slot(NONE), Some(Slot::Ref(SlotRef::FurnaceOutput)), "clamped to three slots");
        f.press(Nav::Down, NONE);
        assert_eq!(f.slot(NONE), inv(9 + 2));

        let mut s = Menu::items(Tab::Smithing(pos));
        s.press(Nav::Down, NONE);
        assert_eq!(s.slot(NONE), Some(Slot::Ref(SlotRef::SmithTemplate)));
        s.press(Nav::Right, NONE);
        assert_eq!(s.slot(NONE), Some(Slot::Ref(SlotRef::SmithBase)));
        s.press(Nav::Right, NONE);
        assert_eq!(s.slot(NONE), Some(Slot::Ref(SlotRef::SmithAddition)));
        s.press(Nav::Right, NONE);
        assert_eq!(s.slot(NONE), Some(Slot::Ref(SlotRef::SmithResult)));
    }

    #[test]
    fn list_tabs_follow_their_lengths_and_cycle() {
        let lists = Lists { crafts: 11, ..NONE };
        let mut m = Menu::items(Tab::Inventory);
        m.press(Nav::Rb, lists);
        assert_eq!(m.slot(lists), Some(Slot::Recipe(0)));
        m.press(Nav::Down, lists);
        m.press(Nav::Right, lists);
        m.press(Nav::Right, lists);
        assert_eq!(m.slot(lists), Some(Slot::Recipe(9)), "second row has two results and wraps");
        // Nothing craftable: no slot, and presses do nothing.
        assert_eq!(m.slot(NONE), None);
        assert_eq!(m.press(Nav::A, NONE), Action::None);
        m.press(Nav::Rb, NONE);
        assert!(matches!(m, Menu::Items { tab: Tab::Inventory, .. }), "no palette in survival");

        let creative = Lists { catalogue: Some(cv::catalogue()), ..NONE };
        m.press(Nav::Lb, creative);
        assert!(matches!(m, Menu::Items { tab: Tab::Palette(_), .. }), "LB wraps back to the creative tabs");
        m.press(Nav::Up, creative);
        m.press(Nav::Right, creative);
        assert_eq!(m.slot(creative), Some(Slot::Palette(73)), "last row of Saved Hotbars");
    }

    #[test]
    fn pause_offers_resume_and_leave() {
        let mut d = Menu::Death { choice: 0, opened: 0, confirm: false };
        assert_eq!(d.press(Nav::B, NONE), Action::None, "Escape does nothing on the death screen");
        assert_eq!(d.press(Nav::A, NONE), Action::Death(DeathButton::Respawn));
        assert_eq!(d.press(Nav::Down, NONE), Action::None);
        assert_eq!(d.press(Nav::A, NONE), Action::Death(DeathButton::TitleScreen));
        let mut c = Menu::Death { choice: 0, opened: 0, confirm: true };
        assert_eq!(c.press(Nav::A, NONE), Action::Death(DeathButton::TitleScreen));
        assert_eq!(c.press(Nav::Right, NONE), Action::None);
        assert_eq!(c.press(Nav::A, NONE), Action::Death(DeathButton::Respawn));
        assert_eq!(c.press(Nav::B, NONE), Action::Death(DeathButton::Respawn), "Escape answers Respawn");
        let mut m = Menu::Pause { choice: 0 };
        assert_eq!(m.press(Nav::A, NONE), Action::Close);
        m.press(Nav::Down, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Open(PadScreen::Advancements), "v1.5 Track 5");
        m.press(Nav::Down, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Open(PadScreen::Statistics));
        m.press(Nav::Down, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Open(PadScreen::Skin), "v1.6 Track 6");
        m.press(Nav::Down, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Leave);
        m.press(Nav::Down, NONE);
        assert_eq!(m, Menu::Pause { choice: 0 }, "the choices wrap");
        m.press(Nav::Up, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Leave);
        assert_eq!(m.press(Nav::Start, NONE), Action::Close);
        assert_eq!(Menu::Screens.press(Nav::A, NONE), Action::None, "the screens take their own presses");
        // v1.6 Track 6: the five choices fit a half-height view of 180
        // pixels (a 720-pixel window at GUI scale 2), title included.
        let bottom = pause_top(180.0) + 20.0 + 22.0 * (PAUSE_CHOICES.len() - 1) as f32 + 18.0;
        assert!(pause_top(180.0) >= 0.0 && bottom <= 180.0, "{bottom}");
    }
    /// v1.6 Track 6: the keyboard over a controller player's command block
    /// editor types the characters commands need, erases, and goes back to
    /// the screen with B (the screen stays open).
    #[test]
    fn the_command_keyboard_types_brackets_and_returns_to_the_screen() {
        let mut m = Menu::Keys { key: (0, 0), shift: false };
        assert_eq!(m.press(Nav::A, NONE), Action::Type('1'));
        // Up from the top row wraps to Shift, Space, Delete, Done; up again
        // is the row of signs.
        m.press(Nav::Up, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::None, "Shift");
        assert!(matches!(m, Menu::Keys { shift: true, .. }));
        m.press(Nav::Y, NONE);
        m.press(Nav::Up, NONE);
        let typed: String = (0..10)
            .map(|_| {
                let Action::Type(c) = m.press(Nav::A, NONE) else { panic!("{m:?}") };
                m.press(Nav::Right, NONE);
                c
            })
            .collect();
        assert_eq!(typed, "[]{}=/+<>;");
        m.press(Nav::Up, NONE);
        m.press(Nav::Y, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Type('Z'));
        assert_eq!(m.press(Nav::X, NONE), Action::Erase);
        assert_eq!(m.press(Nav::B, NONE), Action::None);
        assert_eq!(m, Menu::Screens, "back to the editor");
        // Every row's plain and shifted keys pair up.
        for layout in [&SIGN_KEYS, &COMMAND_KEYS] {
            for (plain, shifted) in layout.plain.iter().zip(layout.shifted) {
                assert_eq!(plain.chars().count(), shifted.chars().count(), "{plain}");
            }
        }
    }

    #[test]
    fn the_sign_keyboard_types_shifts_erases_and_changes_lines() {
        let mut m = Menu::Sign { cell: IVec3::ZERO, front: true, hanging: false, line: 0, key: (0, 0), shift: false };
        assert_eq!(m.press(Nav::A, NONE), Action::Type('1'));
        // Down to "q", right to "w"; Y shifts it.
        m.press(Nav::Down, NONE);
        m.press(Nav::Right, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Type('w'));
        m.press(Nav::Y, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Type('W'));
        assert_eq!(m.press(Nav::X, NONE), Action::Erase);
        // The bottom row: Shift, Space, Delete, Done; up from the top row wraps to it.
        m.press(Nav::Up, NONE);
        m.press(Nav::Up, NONE);
        assert!(matches!(m, Menu::Sign { key: (1, 4), .. }), "{m:?}");
        assert_eq!(m.press(Nav::A, NONE), Action::Type(' '));
        m.press(Nav::Right, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Erase);
        m.press(Nav::Right, NONE);
        assert_eq!(m.press(Nav::A, NONE), Action::Close);
        // LB and RB wrap through the four lines.
        m.press(Nav::Lb, NONE);
        assert!(matches!(m, Menu::Sign { line: 3, .. }));
        m.press(Nav::Rb, NONE);
        assert!(matches!(m, Menu::Sign { line: 0, .. }));
        assert_eq!(m.press(Nav::B, NONE), Action::Close);
    }
    #[test]
    fn storage_containers_start_on_the_hotbar_and_expose_only_their_real_slots() {
        for n in [5, 9, 27, 54] {
            let lists = Lists { container: n, ..Default::default() };
            let mut menu = Menu::items_with_lists(Tab::Chest(IVec3::ZERO), lists);
            assert_eq!(menu.slot(lists), inv(0));
            menu.press(Nav::Down, lists);
            assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::Chest(0))));
            for _ in 0..n + 2 {
                menu.press(Nav::Right, lists);
                assert!(matches!(menu.slot(lists),Some(Slot::Ref(SlotRef::Chest(i))) if i<n));
            }
            for _ in 0..container_rows(Tab::Chest(IVec3::ZERO), lists) {
                menu.press(Nav::Down, lists);
            }
            assert!(matches!(menu.slot(lists),Some(Slot::Ref(SlotRef::Inventory(i))) if (9..18).contains(&i)));
        }
    }
}

#[cfg(test)]
mod trading_navigation_tests {
    use super::*;
    #[test]
    fn trading_offers_and_inventory_follow_the_controller_cursor() {
        let mut menu = Menu::items(Tab::Trading(7));
        let lists = Lists::default();
        assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::Trade(0))));
        menu.press(Nav::Right, lists);
        assert_eq!(menu.press(Nav::A, lists), Action::Click(Slot::Ref(SlotRef::Trade(1)), false));
        menu.press(Nav::Down, lists);
        assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::Trade(6))));
        // v1.0 R17c: the payment slots and result come next.
        menu.press(Nav::Down, lists);
        assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::TradePay(1))));
        menu.press(Nav::Right, lists);
        assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::TradeResult)));
        assert_eq!(menu.press(Nav::Y, lists), Action::QuickMove(Slot::Ref(SlotRef::TradeResult)));
        menu.press(Nav::Down, lists);
        assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::Inventory(11))));
        for _ in 0..3 {
            menu.press(Nav::Down, lists);
        }
        assert_eq!(menu.slot(lists), Some(Slot::Ref(SlotRef::Inventory(2))));
        assert_eq!(Tab::Trading(7).container(), Container::Trading(7));
    }
}
