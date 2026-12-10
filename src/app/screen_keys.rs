//! v1.9 Track 8: keyboard navigation in the gameplay screens, as Java
//! 26.4 has it (`Screen.keyPressed`'s focus navigation,
//! `AbstractContainerScreen`'s slot groups and keyboard clicks,
//! `InputType` and `MouseHandler`'s cursor hiding).
//!
//! Tab and Shift+Tab move between Java's tab-order groups (the recipe book
//! 0, equipment 1, container 2, input 4, second input 5, fuel 6 (brewing's
//! 3), result 8, the inventory 10 and the hotbar and Destroy Item 11; the
//! workstation lists 7, the merchant's offers 3, the beacon's powers 3 and
//! Done and Cancel 7; the inventory's recipe book button 9, the others' 0).
//! The arrows move by the focused element's border (`focus_nav`). Enter or
//! Space presses the focused element; on a slot that is a left click (a
//! right click with Control, a shift click with Shift) that goes through
//! the same press, drag and release as the mouse, so the arrows extend a
//! held drag and a double press collects.
//!
//! While the keyboard is in use the cursor hides and the screens read the
//! focused element as the pointer ([`Game::pointer_px`]); moving the mouse
//! more than 7 GUI pixels, a mouse button or the wheel hands back to it.

use std::time::Instant;

use winit::event::{ElementState, KeyEvent, MouseButton};
use winit::keyboard::{KeyCode, PhysicalKey};

use super::focus_nav::{self, Dir, Event, Node, Rect};
use super::hud::{SLOT, SlotRef};
use super::recipe_book::Control;
use super::{Container, Game};
use voxelcraft::crafting::book as rb;

/// Something on a gameplay screen that takes keyboard focus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Target {
    /// A slot, or a button the screens address as one (offers, recipes,
    /// patterns, beacon powers, Done and Cancel).
    Slot(SlotRef),
    /// A cell of the creative grid (its stack changes as it scrolls).
    Cell(usize),
    /// The recipe book's controls and its button.
    Book(Control),
    AnvilName,
    CreativeTab(usize),
    CreativeSearch,
    /// v1.10 Track 2 (UX-03c): VoxelCraft's own inventory search bar.
    InventorySearch,
}

/// v1.10 Track 2: the inventory search bar's tab-order group, after the
/// hotbar's 11, so Tab still starts in the slots and Shift+Tab (or Up from
/// the top row) reaches the bar. Java has no such widget.
const SEARCH_TAB: i32 = 12;

/// The inventory search bar's node, at `search_bounds`' (x, y, width).
fn search_node((x, y, w): (f32, f32, f32)) -> Node<Target> {
    Node::leaf(Target::InventorySearch, Rect::of(x, y, w, 14.0), SEARCH_TAB)
}

/// Java's `Slot.Section`, in its order (`setSlotWidgets` adds the groups in
/// `EnumMap` order).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Section {
    Equipment,
    Container,
    Input,
    SecondInput,
    Fuel,
    Result,
    Inventory,
    Hotbar,
    DestroyItem,
}

impl Section {
    /// `AbstractContainerScreen.getTabOrderGroup` (and `BrewingStandScreen`'s
    /// fuel at 3).
    fn tab(self, brewing: bool) -> i32 {
        match self {
            Section::Equipment => 1,
            Section::Container => 2,
            Section::Input => 4,
            Section::SecondInput => 5,
            Section::Fuel if brewing => 3,
            Section::Fuel => 6,
            Section::Result => 8,
            Section::Inventory => 10,
            Section::Hotbar | Section::DestroyItem => 11,
        }
    }
}

/// What kind of chest-like screen `SlotRef::Chest` slots belong to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Chest {
    Plain,
    /// `CrafterSlot`s are inputs.
    Crafter,
    /// A mount's saddle (0) and body (1) are `ArmorSlot`s.
    Mount,
}

/// The section of a slot of the open screen (the slots' `Slot.Section`s in
/// Java's menus); `None` for the button-like refs.
fn section(slot: SlotRef, container: Container, chest: Chest) -> Option<Section> {
    use Section as S;
    Some(match slot {
        SlotRef::Armor(_) | SlotRef::Offhand => S::Equipment,
        SlotRef::Chest(_) if chest == Chest::Crafter => S::Input,
        SlotRef::Chest(0 | 1) if chest == Chest::Mount => S::Equipment,
        SlotRef::Chest(_) => S::Container,
        SlotRef::Craft(_)
        | SlotRef::FurnaceInput
        | SlotRef::BrewIngredient
        | SlotRef::EnchantItem
        | SlotRef::EnchantLapis
        | SlotRef::AnvilLeft
        | SlotRef::SmithTemplate
        | SlotRef::SmithBase
        | SlotRef::SmithAddition
        | SlotRef::TradePay(_)
        | SlotRef::CutInput
        | SlotRef::LoomBanner
        | SlotRef::LoomDye
        | SlotRef::LoomPattern
        | SlotRef::MapInput
        | SlotRef::BeaconPayment => S::Input,
        // `GrindstoneMenu`'s second input is an input; the anvil's isn't.
        SlotRef::AnvilRight if matches!(container, Container::Grindstone(_)) => S::Input,
        SlotRef::AnvilRight | SlotRef::MapExtra => S::SecondInput,
        SlotRef::FurnaceFuel | SlotRef::BrewFuel => S::Fuel,
        SlotRef::CraftResult
        | SlotRef::FurnaceOutput
        | SlotRef::BrewBottle(_)
        | SlotRef::AnvilResult
        | SlotRef::SmithResult
        | SlotRef::TradeResult
        | SlotRef::CutResult
        | SlotRef::LoomResult
        | SlotRef::MapResult => S::Result,
        SlotRef::Inventory(i) if i < 9 => S::Hotbar,
        SlotRef::Inventory(_) => S::Inventory,
        SlotRef::Destroy => S::DestroyItem,
        _ => return None,
    })
}

/// The keyboard focus of the open gameplay screen.
#[derive(Default)]
pub(super) struct ScreenFocus {
    pub focus: Option<Target>,
    /// `InputType.isKeyboard()`: the last input was a navigation key.
    pub keyboard: bool,
    /// The focused element's rectangle this frame (GUI pixels).
    pub rect: Option<Rect>,
    /// The cursor where the keyboard took over (`inputTypeAnchor`), in
    /// window pixels.
    anchor: (f32, f32),
    /// The screen the focus belongs to; another one starts with none.
    screen: Option<(Container, bool)>,
    /// Enter or Space held down on a slot, and the mouse button it stands for.
    held: Option<(KeyCode, MouseButton)>,
    /// The carried item's eased position and when it was last drawn
    /// (`carriedItemAnimX`, `carriedItemAnimY`, `carriedItemAnimTime`).
    carried: std::cell::Cell<Option<((f32, f32), Instant)>>,
    /// An edit box focused by an arrow is highlighted but not edited until
    /// Enter or Space (`EditBox.canChangeValue`).
    pub highlighted_box: bool,
}

/// Java's `MOUSE_INPUT_SWITCH_DISTANCE`, in GUI pixels.
const MOUSE_SWITCH: f32 = 7.0;

impl Game {
    fn gui_screen(&self) -> (f32, f32) {
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        (w as f32 / scale, h as f32 / scale)
    }

    /// The focus tree of the open screen, in Java's child order.
    pub(super) fn focus_tree(&self) -> Vec<Node<Target>> {
        if !self.inventory_open {
            return Vec::new();
        }
        let screen = self.gui_screen();
        if self.shows_palette() {
            return self.creative_tree(screen);
        }
        let mut out = Vec::new();
        let container = self.body.container;
        let chest = if matches!(container, Container::Chest(p) if super::crafter::is_crafter(&self.world, p)) {
            Chest::Crafter
        } else if self.mount_screen().is_some() {
            Chest::Mount
        } else {
            Chest::Plain
        };
        let brewing = matches!(container, Container::Brewing(_));
        if !self.book_covers_menu() {
            out.extend(slot_groups(
                self.inventory_slots(screen)
                    .into_iter()
                    .filter_map(|(r, x, y)| Some((section(r, container, chest)?, r, x, y))),
                brewing,
            ));
        }
        if self.shows_search() {
            out.push(search_node(self.search_bounds(screen)));
        }
        let (px, py, _) = self.panel(screen);
        let py = py + self.search_h();
        match container {
            Container::Anvil(_) => {
                // `AnvilScreen`'s name box: (62, 24), 103 x 12.
                let (x, y, w) = super::anvil::NAME_TEXT;
                let node = Node::leaf(Target::AnvilName, Rect::of(px + x, py + y, w, 12.0), 0);
                out.push(if self.session.work[0].is_some() { node } else { node.inactive() });
            }
            Container::Stonecutter(_) | Container::Loom(_) => out.push(self.work_list_group(px, py)),
            Container::Enchanting(_) => {
                let offers = self.enchant_offers();
                let children: Vec<Node<Target>> = (0..3)
                    .map(|i| {
                        let (x, y, w, h) = super::hud::enchant_offer_rect(px, py, i);
                        let node = Node::leaf(Target::Slot(SlotRef::EnchantOffer(i)), Rect::of(x, y, w, h), 7);
                        if self.can_take_offer(i, offers[i]) { node } else { node.inactive() }
                    })
                    .collect();
                let (x, y, _, _) = super::hud::enchant_offer_rect(px, py, 0);
                out.push(Node::group(Rect::of(x, y, 108.0, 57.0), 7, false, children));
            }
            Container::Trading(_) => {
                if let Some(group) = self.trade_group(px, py) {
                    out.push(group);
                }
            }
            Container::Beacon(pos) => {
                let levels = self.world.beacon(pos).map_or(0, |b| b.levels);
                let (primary, _) = super::beacon::choice(&self.session);
                for i in 0..7u8 {
                    let slot = SlotRef::BeaconPower(i);
                    let Some((x, y, w, h)) = super::beacon::rect(slot) else { continue };
                    let node = Node::leaf(Target::Slot(slot), Rect::of(px + x, py + y, w, h), 3);
                    // The upgrade button is hidden without a primary.
                    let shown = super::beacon::button(i, primary).is_some();
                    let usable = shown && super::beacon::button_active(i, levels, primary);
                    out.push(if usable { node } else { node.inactive() });
                }
                for (slot, active) in
                    [(SlotRef::BeaconDone, super::beacon::confirm_active(&self.session)), (SlotRef::BeaconCancel, true)]
                {
                    let Some((x, y, w, h)) = super::beacon::rect(slot) else { continue };
                    let node = Node::leaf(Target::Slot(slot), Rect::of(px + x, py + y, w, h), 7);
                    out.push(if active { node } else { node.inactive() });
                }
            }
            _ => {}
        }
        if let Some(menu) = self.book_menu() {
            if self.book_open() {
                out.push(self.book_group(menu, screen));
            }
            let narrow_open = self.book_open() && Self::book_narrow(screen.0);
            if !narrow_open && let Some(r) = self.book_toggle_rect(screen) {
                // `InventoryScreen.getRecipeBookButtonTabOrderGroup`: 9.
                let tab = if container == Container::Inventory { 9 } else { 0 };
                out.push(Node::leaf(Target::Book(Control::Toggle), Rect::of(r.x, r.y, r.w, r.h), tab));
            }
        }
        out
    }

    /// The stonecutter's or loom's list (`ScrollableLayout`, group 7, no Tab
    /// inside): every entry, those scrolled away above or below the window.
    fn work_list_group(&self, px: f32, py: f32) -> Node<Target> {
        let container = self.body.container;
        let (len, rows) = self.work_list();
        let children = (0..len)
            .filter_map(|i| {
                let (x, y, w, h) = super::workstations::button_rect_any(container, i, self.work_scroll)?;
                let slot = match container {
                    Container::Stonecutter(_) => SlotRef::CutRecipe(i),
                    _ => SlotRef::LoomChoice(i),
                };
                Some(Node::leaf(Target::Slot(slot), Rect::of(px + x, py + y, w, h), 7))
            })
            .collect();
        let (x, y, w, h) = super::workstations::button_rect_any(container, 0, 0).unwrap_or_default();
        let cols = super::workstations::COLS as f32;
        Node::group(Rect::of(px + x, py + y, w * cols, h * rows as f32), 7, false, children)
    }

    /// The merchant's offers (`ScrollableLayout`, group 3, no Tab inside).
    fn trade_group(&self, px: f32, py: f32) -> Option<Node<Target>> {
        let list = super::trading::offer_list(self.open_villager()?);
        let (bx, by, bw, bh) = super::trading::BUTTON;
        let children = list
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let y = py + by + 20.0 * (k as f32 - self.work_scroll as f32);
                Node::leaf(Target::Slot(SlotRef::Trade(i)), Rect::of(px + bx, y, bw, bh), 3)
            })
            .collect();
        Some(Node::group(Rect::of(px + bx, py + by, bw, 139.0), 3, false, children))
    }

    /// `RecipeBookComponent` (group 0, Tab inside): the tab bar, search
    /// box, filter button, the alternatives when open, and the page (its
    /// recipe grid with no Tab inside, then the page arrows).
    fn book_group(&self, menu: super::recipe_book::BookMenu, screen: (f32, f32)) -> Node<Target> {
        let l = self.book_layout(screen);
        let (xo, yo) = l.origin;
        let mut children = Vec::new();
        let tab_nodes: Vec<Node<Target>> = l
            .tabs
            .iter()
            .map(|&(i, r)| Node::leaf(Target::Book(Control::Tab(i)), Rect::of(r.x, r.y, r.w, r.h), 0))
            .collect();
        let selected = l.tabs.iter().position(|&(i, _)| i == self.recipe_book.tab);
        // `updateTabs`: 35 wide, 27 per tab of the book.
        let all = menu.book.tabs().len() as f32;
        children.push(Node::tabs(Rect::of(xo - 30.0, yo + 3.0, 35.0, 27.0 * all), 0, selected, tab_nodes));
        let s = l.search;
        children.push(Node::leaf(Target::Book(Control::Search), Rect::of(s.x, s.y, s.w, s.h), 0));
        let f = l.filter;
        children.push(Node::leaf(Target::Book(Control::Filter), Rect::of(f.x, f.y, f.w, f.h), 0));
        let overlay_open = if let Some((index, x, y)) = self.recipe_book.overlay {
            let count = self.book_entries(index).len();
            let rects: Vec<_> = (0..count).map(|i| super::recipe_book::overlay_rect(x, y, count, i)).collect();
            let items = rects
                .iter()
                .enumerate()
                .map(|(i, r)| Node::leaf(Target::Book(Control::Overlay(i)), Rect::of(r.x, r.y, r.w, r.h), 0))
                .collect();
            children.push(Node::slot_group(items, 0));
            true
        } else {
            false
        };
        let buttons = (0..rb::PER_PAGE)
            .filter(|&i| self.book_page_entry(i))
            .map(|i| {
                let r = l.buttons[i];
                Node::leaf(Target::Book(Control::Button(i)), Rect::of(r.x, r.y, r.w, r.h), 0)
            })
            .collect();
        // `RecipeBookPage.init`: the grid, 5 x 25 wide and 100 high, at (11, 31).
        let mut grid = Node::group(Rect::of(xo + 11.0, yo + 31.0, 125.0, 100.0), 0, false, buttons);
        // `setRecipeGridActive(!overlay.isVisible())`.
        grid.active = !overlay_open;
        let mut page = vec![grid];
        let pages = self.book_page_count();
        if pages > 1 && self.recipe_book.page > 0 {
            let b = l.back;
            page.push(Node::leaf(Target::Book(Control::Back), Rect::of(b.x, b.y, b.w, b.h), 0));
        }
        if pages > 1 && self.recipe_book.page + 1 < pages {
            let f = l.forward;
            page.push(Node::leaf(Target::Book(Control::Forward), Rect::of(f.x, f.y, f.w, f.h), 0));
        }
        children.push(Node::group(Rect::of(xo + 11.0, yo + 31.0, 125.0, 126.0), 0, true, page));
        Node::group(Rect::of(xo, yo, rb::IMAGE_WIDTH, rb::IMAGE_HEIGHT), 0, true, children)
    }

    /// `CreativeModeInventoryScreen`: its slot groups, the two tab bars and
    /// the search box (shown on the search tab).
    fn creative_tree(&self, screen: (f32, f32)) -> Vec<Node<Target>> {
        let mut slots = Vec::new();
        let (x0, y0) = self.creative_origin(screen);
        for (r, x, y) in self.creative_slots(screen) {
            let entry = match r {
                SlotRef::Palette(_) | SlotRef::PaletteEmpty => {
                    let cell =
                        (((y - (y0 + 17.0)) / SLOT).round() as usize) * 9 + ((x - (x0 + 8.0)) / SLOT).round() as usize;
                    (Section::Container, Target::Cell(cell))
                }
                r => match section(r, Container::Inventory, Chest::Plain) {
                    Some(s) => (s, Target::Slot(r)),
                    None => continue,
                },
            };
            slots.push((entry.0, entry.1, x, y));
        }
        let mut out = slot_groups_targets(slots, false);
        for top in [true, false] {
            let tabs = self.creative_tab_rects(screen, top);
            let selected = tabs.iter().position(|&(i, _)| i == self.creative.tab());
            let nodes = tabs.iter().map(|&(i, r)| Node::leaf(Target::CreativeTab(i), r, 0)).collect();
            let y = if top { y0 - 28.0 } else { y0 + super::creative::H - 4.0 };
            out.push(Node::tabs(Rect::of(x0, y, super::creative::W, 32.0), 0, selected, nodes));
        }
        if self.creative.kind() == voxelcraft::creative::Kind::Search {
            // `searchBox`: (82, 6), 80 x 9.
            out.push(Node::leaf(Target::CreativeSearch, Rect::of(x0 + 82.0, y0 + 6.0, 80.0, 9.0), 0));
        }
        out
    }

    /// Refreshes the focus for this frame: a new screen starts with none
    /// (`setScreen` from play sets the mouse as the last input), and the
    /// focused element's rectangle is looked up for drawing and pointing.
    pub(super) fn screen_focus_frame(&mut self) {
        let screen = self.inventory_open.then_some((self.body.container, self.shows_palette()));
        if screen != self.screen_focus.screen {
            let was_open = self.screen_focus.screen.is_some();
            self.screen_focus.screen = screen;
            self.screen_focus.focus = None;
            self.screen_focus.held = None;
            self.screen_focus.carried.set(None);
            self.screen_focus.highlighted_box = false;
            self.anvil_name.focused = false;
            // A new `RecipeBookComponent` has no last recipe.
            self.recipe_book.last = None;
            if self.screen_focus.keyboard && was_open && self.inventory_open {
                self.renderer.window.set_cursor_visible(true);
            }
            self.screen_focus.keyboard = false;
        }
        self.screen_focus.rect = match self.screen_focus.focus {
            Some(target) if self.inventory_open => {
                focus_nav::find(&self.focus_tree(), &target).filter(|n| n.active).map(|n| n.rect)
            }
            _ => None,
        };
    }

    /// `Minecraft.setLastInputType`: the keyboard hides the cursor and
    /// anchors it; the mouse shows it again.
    fn set_keyboard(&mut self, keyboard: bool) {
        if keyboard == self.screen_focus.keyboard {
            return;
        }
        self.screen_focus.keyboard = keyboard;
        if keyboard {
            self.screen_focus.anchor = self.cursor_px;
        } else {
            self.screen_focus.carried.set(None);
        }
        if self.inventory_open && !self.mouse_grabbed {
            self.renderer.window.set_cursor_visible(!keyboard);
        }
    }

    /// The mouse moved: past 7 GUI pixels from where the keyboard took
    /// over, it is the pointer again (`hasMovedAwayFromInputTypeAnchor`).
    pub(super) fn screen_cursor_moved(&mut self) {
        if !self.screen_focus.keyboard || !self.inventory_open {
            return;
        }
        let scale = self.ui_scale();
        let (dx, dy) = (
            (self.cursor_px.0 - self.screen_focus.anchor.0) / scale,
            (self.cursor_px.1 - self.screen_focus.anchor.1) / scale,
        );
        if moved_away(dx, dy) {
            self.set_keyboard(false);
        }
    }

    /// A mouse button or the wheel on a screen: the mouse is the pointer,
    /// and a press on an element focuses it (`ContainerEventHandler.mouseClicked`).
    pub(super) fn screen_mouse_used(&mut self, pressed: bool) {
        self.set_keyboard(false);
        if !pressed || !self.inventory_open {
            return;
        }
        let scale = self.ui_scale();
        let mouse = (self.cursor_px.0 / scale, self.cursor_px.1 / scale);
        let tree = self.focus_tree();
        let hit =
            focus_nav::leaves(&tree).into_iter().find(|n| n.active && n.rect.contains(mouse)).and_then(|n| {
                match n.kind {
                    focus_nav::Kind::Leaf(t) => Some(t),
                    _ => None,
                }
            });
        if let Some(target) = hit {
            // A press on the name box gives it the keys again (`EditBox`
            // takes focus on a click); one elsewhere takes them away.
            self.anvil_name.focused = target == Target::AnvilName;
            self.screen_focus.focus = Some(target);
            self.screen_focus.highlighted_box = false;
        }
    }

    /// Where the screens point: the focused element's centre while the
    /// keyboard is in use, else the mouse (window pixels).
    pub(super) fn pointer_px(&self) -> (f32, f32) {
        match self.screen_focus.rect {
            Some(r) if self.screen_focus.keyboard && self.inventory_open => {
                let scale = self.ui_scale();
                ((r.x as f32 + r.w as f32 / 2.0) * scale, (r.y as f32 + r.h as f32 / 2.0) * scale)
            }
            _ => self.cursor_px,
        }
    }

    /// The keyboard-focused element's rectangle, while the keyboard is in use.
    pub(super) fn keyboard_focus_rect(&self) -> Option<Rect> {
        self.screen_focus.rect.filter(|_| self.screen_focus.keyboard && self.inventory_open)
    }

    /// Where a tooltip `w` x `h` goes (its text's corner, GUI pixels):
    /// beside the mouse, or for a keyboard focus under the element, above
    /// it when there's no room (`BelowOrAboveWidgetTooltipPositioner`).
    pub(super) fn tooltip_origin(&self, ui: &crate::render::ui::Ui, w: f32, h: f32) -> (f32, f32) {
        if let Some(r) = self.keyboard_focus_rect() {
            return below_or_above(r, ui.size(), w, h);
        }
        (self.cursor_px.0 / ui.scale + 10.0, self.cursor_px.1 / ui.scale - 12.0)
    }

    /// The carried stack's frame corner: under the mouse, or eased toward
    /// the keyboard focus (`extractCarriedItem`: the item at the widget's
    /// (x + 2, y - 2), `1 - exp(-dt / 50 ms)` of the way each frame).
    pub(super) fn carried_origin(&self, ui_scale: f32) -> (f32, f32) {
        if let Some(r) = self.keyboard_focus_rect() {
            let target = (r.x as f32 + 1.0, r.y as f32 - 3.0);
            let now = Instant::now();
            let at = match self.screen_focus.carried.get() {
                Some((from, then)) => ease_carried(from, target, (now - then).as_secs_f32()),
                None => target,
            };
            self.screen_focus.carried.set(Some((at, now)));
            return (at.0.round(), at.1.round());
        }
        self.screen_focus.carried.set(None);
        (self.cursor_px.0 / ui_scale - 9.0, self.cursor_px.1 / ui_scale - 9.0)
    }

    /// v1.9 Track 8: an edit box the arrows focused (highlighted, not yet
    /// edited) shows a white frame (`EditBox`'s highlighted sprite).
    pub(super) fn keyboard_focus_ui(&self, ui: &mut crate::render::ui::Ui) {
        if !self.screen_focus.highlighted_box {
            return;
        }
        let Some(r) = self.keyboard_focus_rect() else { return };
        let (x, y, w, h) = (r.x as f32 - 1.0, r.y as f32 - 1.0, r.w as f32 + 2.0, r.h as f32 + 2.0);
        for (rx, ry, rw, rh) in [(x, y, w, 1.0), (x, y + h - 1.0, w, 1.0), (x, y, 1.0, h), (x + w - 1.0, y, 1.0, h)] {
            ui.rect(rx, ry, rw, rh, crate::render::ui::WHITE);
        }
    }

    /// Whether an edit box on the screen takes typing now
    /// (`isInputCaptured`).
    fn editing(&self) -> bool {
        (self.book_open() && self.recipe_book.search_focused)
            || ((self.shows_palette() || self.shows_search()) && self.search.focused)
            || self.anvil_editing()
    }

    /// The anvil's name box is focused and holds an item to name.
    pub(super) fn anvil_editing(&self) -> bool {
        self.anvil_name.focused && matches!(self.body.container, Container::Anvil(_)) && self.session.work[0].is_some()
    }

    /// Moves the focus to `target`, by Tab (`tab`) or an arrow: edit boxes
    /// edit when tabbed to and are only highlighted by an arrow; a tab bar
    /// selects the tab it focuses (`TabNavigationBar.setFocused`).
    fn focus(&mut self, target: Target, tab: bool) {
        let previous = self.screen_focus.focus.replace(target);
        self.screen_focus.highlighted_box = false;
        self.recipe_book.search_focused = false;
        if self.shows_palette() || self.shows_search() {
            self.search.focused = false;
            self.search.selected = false;
        }
        self.anvil_name.focused = false;
        match target {
            Target::InventorySearch => {
                self.search.focused = tab;
                self.screen_focus.highlighted_box = !tab;
            }
            Target::Book(Control::Search) => {
                self.recipe_book.search_focused = tab;
                self.screen_focus.highlighted_box = !tab;
            }
            Target::CreativeSearch => {
                self.search.focused = tab;
                self.screen_focus.highlighted_box = !tab;
            }
            Target::AnvilName => {
                self.anvil_name.focused = tab;
                self.screen_focus.highlighted_box = !tab;
            }
            Target::Book(Control::Tab(i)) if self.recipe_book.tab != i => {
                self.recipe_book.tab = i;
                self.recipe_book.page = 0;
                self.audio.ui_click();
            }
            Target::CreativeTab(i) if self.creative.tab() != i => {
                self.creative_select(i);
                self.search.focused = false;
                self.audio.ui_click();
            }
            _ => {}
        }
        // `RecipeBookComponent.nextFocusPath`: Tab out of the alternatives
        // closes them.
        if tab
            && matches!(previous, Some(Target::Book(Control::Overlay(_))))
            && !matches!(target, Target::Book(Control::Overlay(_)))
        {
            self.recipe_book.overlay = None;
        }
        self.scroll_to_focus();
        self.screen_focus_frame();
    }

    /// `ScrollableLayout.Container.setFocused`: a list scrolls to show the
    /// entry the keyboard focuses.
    fn scroll_to_focus(&mut self) {
        let Some(Target::Slot(slot)) = self.screen_focus.focus else { return };
        let (row, rows) = match slot {
            SlotRef::CutRecipe(i) | SlotRef::LoomChoice(i) => (i / super::workstations::COLS, self.work_list().1),
            SlotRef::Trade(i) => {
                let Some(v) = self.open_villager() else { return };
                let Some(k) = super::trading::offer_list(v).iter().position(|&o| o == i) else { return };
                (k, super::trading::BUTTONS)
            }
            _ => return,
        };
        if row < self.work_scroll {
            self.work_scroll = row;
        } else if rows > 0 && row >= self.work_scroll + rows {
            self.work_scroll = row + 1 - rows;
        }
    }

    /// A key on an open gameplay screen, before the edit boxes and the
    /// game's keys: Tab and the arrows move the focus, Enter and Space
    /// press it. True when the key was taken.
    pub(super) fn screen_key(&mut self, event: &KeyEvent) -> bool {
        if !self.inventory_open || self.session.vitals.is_dead() {
            return false;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return false };
        // VoxelCraft's own search bar keeps its keys while it has focus,
        // but for those an edit box gives the screen (v1.10 Track 2): Tab,
        // Up and Down move on from it, as from the anvil's name box.
        if self.shows_search() && self.search.focused {
            if !matches!(code, KeyCode::Tab | KeyCode::ArrowUp | KeyCode::ArrowDown) || self.modifiers.control_key() {
                return false;
            }
            self.screen_focus.focus = Some(Target::InventorySearch);
        }
        if event.state == ElementState::Released {
            return self.screen_key_released(code);
        }
        let shift = self.modifiers.shift_key();
        let control = self.modifiers.control_key();
        let editing = self.editing();
        match code {
            KeyCode::Tab if control => self.cycle_tab_bar(shift),
            KeyCode::Tab => {
                self.set_keyboard(true);
                self.navigate(Event::Tab(!shift));
                true
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                let dir = match code {
                    KeyCode::ArrowUp => Dir::Up,
                    KeyCode::ArrowDown => Dir::Down,
                    KeyCode::ArrowLeft => Dir::Left,
                    _ => Dir::Right,
                };
                // An edit box moves its caret with Left and Right.
                if editing && matches!(dir, Dir::Left | Dir::Right) {
                    return false;
                }
                if !editing && !event.repeat {
                    self.set_keyboard(true);
                }
                if self.creative_scroll_key(dir) {
                    return true;
                }
                self.navigate(Event::Arrow(dir, None));
                // `keyPressed` adds the newly focused slot to a held
                // keyboard drag.
                if self.screen_focus.held.is_some() {
                    self.screen_drag_moved();
                }
                true
            }
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space if !editing => {
                if event.repeat {
                    return true;
                }
                self.set_keyboard(true);
                self.press_focus(code, control);
                true
            }
            _ => false,
        }
    }

    fn navigate(&mut self, event: Event) {
        let tree = self.focus_tree();
        let (w, h) = self.gui_screen();
        let screen = Rect::new(0, 0, w as i32, h as i32);
        let focus = self.screen_focus.focus.filter(|_| self.screen_focus.rect.is_some());
        if let Some(next) = focus_nav::navigate(&tree, screen, focus.as_ref(), event) {
            self.focus(next, matches!(event, Event::Tab(_)));
        }
    }

    /// `tryScrollGrid`: Down on the grid's last two rows or Up on its first
    /// two scrolls a row instead of moving.
    fn creative_scroll_key(&mut self, dir: Dir) -> bool {
        let Some(Target::Cell(cell)) = self.screen_focus.focus else { return false };
        if !self.shows_palette() || !matches!(dir, Dir::Up | Dir::Down) {
            return false;
        }
        let Some(lines) = creative_scroll_lines(cell / 9, dir) else { return false };
        let before = self.creative.scroll;
        self.creative_wheel(lines);
        self.creative.scroll != before
    }

    /// Control+Tab on a focused tab bar selects the next active tab
    /// (`TabNavigationBar.keyPressed`).
    fn cycle_tab_bar(&mut self, back: bool) -> bool {
        let tree = self.focus_tree();
        let Some(focus) = self.screen_focus.focus else { return false };
        let Some(path) = focus_nav::path_to(&tree, &focus) else { return false };
        let bar = focus_nav::at(&tree, &path[..path.len() - 1]);
        let Some(focus_nav::Kind::Tabs { children, .. }) = bar.map(|b| &b.kind) else { return false };
        let n = children.len();
        let current = path[path.len() - 1];
        let next = (1..=n)
            .map(|k| if back { (current + n * k - k) % n } else { (current + k) % n })
            .find(|&i| children[i].active);
        if let Some(focus_nav::Kind::Leaf(t)) = next.map(|i| &children[i].kind) {
            let t = *t;
            self.set_keyboard(true);
            self.focus(t, false);
        }
        true
    }

    /// Enter or Space on the focused element.
    fn press_focus(&mut self, code: KeyCode, control: bool) {
        let Some(target) = self.screen_focus.focus.filter(|_| self.screen_focus.rect.is_some()) else { return };
        match target {
            // Enter or Space on a highlighted box starts editing (`EditBox.keyPressed`).
            Target::Book(Control::Search) | Target::CreativeSearch | Target::InventorySearch | Target::AnvilName => {
                self.screen_focus.highlighted_box = false;
                match target {
                    Target::Book(_) => self.recipe_book.search_focused = true,
                    Target::CreativeSearch | Target::InventorySearch => self.search.focused = true,
                    _ => self.anvil_name.focused = true,
                }
            }
            // `RecipeButton`: Control+Enter shows the alternatives
            // ("Control + Enter for More").
            Target::Book(Control::Button(_)) if control => {
                self.screen_button(MouseButton::Right, true);
                self.screen_button(MouseButton::Right, false);
                // `tryOpenOverlay` focuses the alternatives.
                if self.recipe_book.overlay.is_some() {
                    self.screen_focus.focus = Some(Target::Book(Control::Overlay(0)));
                    self.screen_focus_frame();
                }
            }
            Target::Book(_) | Target::CreativeTab(_) => {
                self.screen_button(MouseButton::Left, true);
                self.screen_button(MouseButton::Left, false);
                self.screen_focus_frame();
            }
            Target::Slot(slot) if !is_real_slot(slot) => {
                self.screen_button(MouseButton::Left, true);
                self.screen_button(MouseButton::Left, false);
                self.screen_focus_frame();
            }
            // A slot: a click whose release comes with the key's.
            Target::Slot(_) | Target::Cell(_) => {
                let button = if control { MouseButton::Right } else { MouseButton::Left };
                self.screen_focus.held = Some((code, button));
                self.screen_button(button, true);
            }
        }
    }

    fn screen_key_released(&mut self, code: KeyCode) -> bool {
        match self.screen_focus.held {
            Some((held, button)) if held == code => {
                self.screen_focus.held = None;
                self.screen_button(button, false);
                true
            }
            _ => false,
        }
    }

    /// v1.9 Track 8: the Repeat Recipe/Trade key (Java 26.4's
    /// `keyRepeatRecipeOrTrade`, R) on an open screen, ahead of the screen's
    /// other keys: the last recipe again on a recipe book screen with the
    /// book showing (Shift: as many as fit), or the selected offer again on
    /// the merchant's (`MerchantScreen.tryRepeatTrade`). Not while an edit
    /// box takes typing, nor for a spectator. True when it did either.
    pub(super) fn repeat_recipe_or_trade(&mut self, from_key: bool) -> bool {
        if !self.inventory_open || (from_key && self.editing()) || self.session.vitals.is_dead() {
            return false;
        }
        if self.book_menu().is_some() {
            return self.repeat_last_recipe(self.modifiers.shift_key());
        }
        let Container::Trading(_) = self.body.container else { return false };
        // `hasSelectedTrade`: an offer pressed since the screen opened.
        let Some(i) = self.session.work_choice.map(usize::from) else { return false };
        self.audio.ui_click();
        if self.lan.client.is_some() {
            if let Some(slot) = super::lan::encode_slot(SlotRef::Trade(i)) {
                self.lan_click(slot, false, false, None);
            }
        } else {
            self.with_screen(|s| s.click_slot(SlotRef::Trade(i), false));
        }
        true
    }

    /// Escape with the recipe book's alternatives open closes them and
    /// focuses the recipe they came from (`RecipeBookComponent.closeOverlay`).
    pub(super) fn close_book_overlay(&mut self) -> bool {
        let Some((index, ..)) = self.recipe_book.overlay.take() else { return false };
        if let Some(Target::Book(Control::Overlay(_))) = self.screen_focus.focus {
            let button = index.checked_sub(self.recipe_book.page * rb::PER_PAGE).filter(|&b| b < rb::PER_PAGE);
            self.screen_focus.focus = button.map(|b| Target::Book(Control::Button(b)));
        }
        self.screen_focus_frame();
        true
    }
}

/// Slots, as against the buttons the screens address through `SlotRef`.
/// Whether the mouse moved `dx`, `dy` GUI pixels from where the keyboard
/// took over is far enough for it to be the pointer again
/// (`hasMovedAwayFromInputTypeAnchor`: more than 7).
fn moved_away(dx: f32, dy: f32) -> bool {
    dx * dx + dy * dy > MOUSE_SWITCH * MOUSE_SWITCH
}

/// `BelowOrAboveWidgetTooltipPositioner`: a `w` x `h` tooltip for the
/// element `r` on a `screen`-sized GUI: 3 in from its left and 4 below it,
/// above it when it would come within 3 of the bottom, and shifted left to
/// end 3 inside its right edge (but no further than 4) when it would leave
/// the screen.
fn below_or_above(r: Rect, screen: (f32, f32), w: f32, h: f32) -> (f32, f32) {
    let mut x = r.x as f32 + 3.0;
    let mut y = (r.y + r.h) as f32 + 4.0;
    if y + h + 3.0 > screen.1 {
        y = r.y as f32 - h - 4.0;
    }
    if x + w > screen.0 {
        x = ((r.x + r.w) as f32 - w - 3.0).max(4.0);
    }
    (x, y)
}

/// The carried stack's step toward the keyboard focus after `dt` seconds
/// (`AbstractContainerScreen.extractCarriedItem`: `1 - exp(-dt / 50 ms)`
/// of the way).
fn ease_carried(from: (f32, f32), target: (f32, f32), dt: f32) -> (f32, f32) {
    let t = 1.0 - (-dt * 1000.0 / 50.0).exp();
    (from.0 + (target.0 - from.0) * t, from.1 + (target.1 - from.1) * t)
}

/// `CreativeModeInventoryScreen.tryScrollGrid`: the wheel lines an arrow
/// from a cell in grid row `row` scrolls by: Down from row 3 or more, or Up
/// from rows 0 and 1, scroll one row.
fn creative_scroll_lines(row: usize, dir: Dir) -> Option<f64> {
    match dir {
        Dir::Down if row >= 3 => Some(-1.0),
        Dir::Up if row < 2 => Some(1.0),
        _ => None,
    }
}

fn is_real_slot(slot: SlotRef) -> bool {
    !matches!(
        slot,
        SlotRef::Trade(_)
            | SlotRef::CutRecipe(_)
            | SlotRef::LoomChoice(_)
            | SlotRef::EnchantOffer(_)
            | SlotRef::BeaconPower(_)
            | SlotRef::BeaconDone
            | SlotRef::BeaconCancel
    )
}

/// One `SlotGroup` per section, in section order, each holding its slots
/// in the screen's slot order.
fn slot_groups(slots: impl Iterator<Item = (Section, SlotRef, f32, f32)>, brewing: bool) -> Vec<Node<Target>> {
    slot_groups_targets(slots.map(|(s, r, x, y)| (s, Target::Slot(r), x, y)).collect(), brewing)
}

fn slot_groups_targets(slots: Vec<(Section, Target, f32, f32)>, brewing: bool) -> Vec<Node<Target>> {
    let mut sections: Vec<Section> = slots.iter().map(|s| s.0).collect();
    sections.sort();
    sections.dedup();
    sections
        .into_iter()
        .map(|section| {
            let children = slots
                .iter()
                .filter(|s| s.0 == section)
                .map(|&(_, t, x, y)| Node::leaf(t, Rect::of(x, y, SLOT, SLOT), section.tab(brewing)))
                .collect();
            Node::slot_group(children, section.tab(brewing))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_follow_javas_menus() {
        let anvil = Container::Anvil(glam::IVec3::ZERO);
        let grindstone = Container::Grindstone(glam::IVec3::ZERO);
        let p = Chest::Plain;
        assert_eq!(section(SlotRef::AnvilRight, anvil, p), Some(Section::SecondInput));
        assert_eq!(section(SlotRef::AnvilRight, grindstone, p), Some(Section::Input));
        assert_eq!(section(SlotRef::Inventory(3), Container::Inventory, p), Some(Section::Hotbar));
        assert_eq!(section(SlotRef::Inventory(9), Container::Inventory, p), Some(Section::Inventory));
        let chest = Container::Chest(glam::IVec3::ZERO);
        assert_eq!(section(SlotRef::Chest(4), chest, Chest::Crafter), Some(Section::Input));
        assert_eq!(section(SlotRef::Chest(1), chest, p), Some(Section::Container));
        assert_eq!(section(SlotRef::Chest(1), Container::Minecart(7), Chest::Mount), Some(Section::Equipment));
        assert_eq!(section(SlotRef::Chest(2), Container::Minecart(7), Chest::Mount), Some(Section::Container));
        assert_eq!(section(SlotRef::Trade(0), Container::Trading(1), p), None);
        assert_eq!(Section::Fuel.tab(true), 3, "BrewingStandScreen");
        assert_eq!(Section::Fuel.tab(false), 6);
        assert_eq!(
            [Section::Equipment, Section::Container, Section::Input, Section::SecondInput, Section::Result]
                .map(|s| s.tab(false)),
            [1, 2, 4, 5, 8]
        );
        assert_eq!([Section::Inventory, Section::Hotbar, Section::DestroyItem].map(|s| s.tab(false)), [10, 11, 11]);
    }

    #[test]
    fn keyboard_tooltips_sit_below_or_above_the_focus() {
        let slot = Rect::new(100, 50, 18, 18);
        assert_eq!(below_or_above(slot, (400.0, 300.0), 60.0, 20.0), (103.0, 72.0));
        // No room below: above, 4 clear of the element.
        assert_eq!(below_or_above(slot, (400.0, 90.0), 60.0, 20.0), (103.0, 26.0));
        // No room to the right: ends 3 inside the element's right edge,
        // never closer than 4 to the screen's left.
        assert_eq!(below_or_above(slot, (150.0, 300.0), 60.0, 20.0), (55.0, 72.0));
        assert_eq!(below_or_above(slot, (150.0, 300.0), 200.0, 20.0), (4.0, 72.0));
    }

    #[test]
    fn the_carried_stack_eases_with_a_50_ms_time_constant() {
        assert_eq!(ease_carried((0.0, 0.0), (100.0, 40.0), 0.0), (0.0, 0.0));
        let (x, y) = ease_carried((0.0, 0.0), (100.0, 40.0), 0.05);
        let t = 1.0 - (-1.0f32).exp();
        assert!((x - 100.0 * t).abs() < 1e-4 && (y - 40.0 * t).abs() < 1e-4);
        let (x, _) = ease_carried((0.0, 0.0), (100.0, 40.0), 1.0);
        assert!((x - 100.0).abs() < 1e-3);
    }

    #[test]
    fn the_mouse_takes_over_past_seven_gui_pixels() {
        assert!(!moved_away(7.0, 0.0));
        assert!(!moved_away(4.0, 5.0));
        assert!(moved_away(7.01, 0.0));
        assert!(moved_away(5.0, 5.0));
    }

    #[test]
    fn creative_arrows_scroll_the_grid_at_its_edges() {
        assert_eq!(creative_scroll_lines(3, Dir::Down), Some(-1.0));
        assert_eq!(creative_scroll_lines(4, Dir::Down), Some(-1.0));
        assert_eq!(creative_scroll_lines(2, Dir::Down), None);
        assert_eq!(creative_scroll_lines(1, Dir::Up), Some(1.0));
        assert_eq!(creative_scroll_lines(2, Dir::Up), None);
        assert_eq!(creative_scroll_lines(0, Dir::Left), None);
    }

    /// v1.10 Track 2 (UX-03c): the inventory search bar is in the tree, after
    /// the slots: Tab still starts in the slots and reaches the bar last,
    /// Shift+Tab reaches it first, and Up from the top row moves onto it.
    #[test]
    fn the_inventory_search_bar_takes_the_keyboard_focus() {
        let mut slots = Vec::new();
        for i in 0..36 {
            let (x, y) = if i < 9 {
                (7.0 + i as f32 * 18.0, 141.0)
            } else {
                (7.0 + (i % 9) as f32 * 18.0, 83.0 + ((i - 9) / 9) as f32 * 18.0)
            };
            slots.push((if i < 9 { Section::Hotbar } else { Section::Inventory }, SlotRef::Inventory(i), x, y));
        }
        let mut tree = slot_groups(slots.into_iter(), false);
        tree.push(search_node((7.0, 60.0, 162.0)));
        let screen = Rect::new(0, 0, 400, 300);
        let go = |from: Option<Target>, event| focus_nav::navigate(&tree, screen, from.as_ref(), event);
        let slot = |i| Some(Target::Slot(SlotRef::Inventory(i)));
        assert_eq!(go(None, Event::Tab(true)), slot(9), "the slots come first");
        assert_eq!(go(slot(0), Event::Tab(true)), Some(Target::InventorySearch), "after the hotbar");
        assert_eq!(go(None, Event::Tab(false)), Some(Target::InventorySearch));
        assert_eq!(go(Some(Target::InventorySearch), Event::Tab(true)), slot(9), "wraps");
        assert_eq!(go(slot(11), Event::Arrow(Dir::Up, None)), Some(Target::InventorySearch));
        assert_eq!(
            go(Some(Target::InventorySearch), Event::Arrow(Dir::Down, None)).map(|t| t != Target::InventorySearch),
            Some(true)
        );
    }

    /// A furnace's groups in Java's order: input, fuel, result, inventory,
    /// hotbar; Tab walks them in that order.
    #[test]
    fn a_furnace_tabs_through_its_groups() {
        let mut slots = vec![
            (Section::Input, SlotRef::FurnaceInput, 55.0, 16.0),
            (Section::Fuel, SlotRef::FurnaceFuel, 55.0, 52.0),
            (Section::Result, SlotRef::FurnaceOutput, 115.0, 34.0),
        ];
        for i in 0..36 {
            let (x, y) = if i < 9 {
                (7.0 + i as f32 * 18.0, 141.0)
            } else {
                (7.0 + (i % 9) as f32 * 18.0, 83.0 + ((i - 9) / 9) as f32 * 18.0)
            };
            slots.push((if i < 9 { Section::Hotbar } else { Section::Inventory }, SlotRef::Inventory(i), x, y));
        }
        let tree = slot_groups(slots.into_iter(), false);
        let screen = Rect::new(0, 0, 400, 300);
        let mut at = None;
        let mut seen = Vec::new();
        for _ in 0..6 {
            at = focus_nav::navigate(&tree, screen, at.as_ref(), Event::Tab(true));
            seen.push(at);
        }
        let slot = |r| Some(Target::Slot(r));
        assert_eq!(
            seen,
            [
                slot(SlotRef::FurnaceInput),
                slot(SlotRef::FurnaceFuel),
                slot(SlotRef::FurnaceOutput),
                slot(SlotRef::Inventory(9)),
                slot(SlotRef::Inventory(0)),
                slot(SlotRef::FurnaceInput),
            ]
        );
        // Down from the input reaches the fuel below it.
        let down =
            focus_nav::navigate(&tree, screen, slot(SlotRef::FurnaceInput).as_ref(), Event::Arrow(Dir::Down, None));
        assert_eq!(down, slot(SlotRef::FurnaceFuel));
    }
}
