//! The menu toolkit shared by the title screen, the pause menu and the
//! Options screens.
//!
//! A [`Screen`] lists its widgets for the current state and size each frame,
//! and one list serves drawing, mouse hit-testing and navigation. A [`Stack`]
//! of screens does the rest the same way everywhere: hover, keyboard and
//! controller focus, Escape and the controller's back button, sliders that
//! follow the mouse or step with the arrow keys, editable text fields, a
//! scrolling list region and tooltips. Screens decide what their widgets do
//! and answer with a [`Step`]: stay, open another screen, go back, or ask
//! the app for something ([`Host::Out`]).
//!
//! Layout follows Java's GUI in UI pixels: 20-pixel buttons, option widgets
//! in two columns 10 apart on 25-pixel rows, a 33-pixel header with the title
//! and a 33-pixel footer with Done. The look is VoxelCraft's own, plainer
//! than Java's (owner, 2026-12-16; [`style`], and
//! [the guide](../../../docs/art-and-ui.md#menus)).

mod clipboard;
mod dialog;
mod layout;
pub(in crate::app) mod style;
mod text_field;
mod toast;

use std::time::Instant;

use winit::event::{KeyEvent, MouseButton};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

use super::tooltips::Tip;
use crate::render::ui::{Color, Ui, WHITE, rgb};

pub(super) use clipboard::{Clipboard, SystemClipboard};
pub(super) use dialog::{Confirm, Notice};
pub(super) use layout::{FOOTER, HEADER, OptionList, centred_rows, list_width};
pub(super) use text_field::TextField;
pub(super) use toast::SystemToast;

/// x, y, width, height in UI pixels.
pub(super) type Rect = [f32; 4];
/// Screen width and height in UI pixels.
pub(super) type Size = (f32, f32);

pub(super) const BUTTON_W: f32 = 200.0;
pub(super) const BUTTON_H: f32 = 20.0;
pub(super) const GAP: f32 = 4.0;
/// Width of a slider's handle.
pub(super) const HANDLE_W: f32 = 8.0;

/// Disabled text (Java's `#A0A0A0`), for text drawn outside a widget.
pub(super) const GREY: Color = rgb(0xA0A0A0);

/// What a widget is, which decides how it's drawn and what input it takes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Kind {
    Button(String),
    /// A slider with its label drawn on it, its position (0..1) and how many
    /// steps the arrow keys and controller move it across the whole range.
    Slider {
        label: String,
        value: f32,
        steps: u32,
    },
    /// A text field the screen owns ([`Screen::field`]).
    Field,
    /// Drawn by the screen ([`Screen::draw_custom`]); focused and clicked
    /// like a button. List rows use this.
    Custom,
    /// Centred text that takes no input.
    Label(String),
    /// A list section's heading, over the rows that follow it.
    Heading(String),
}

/// How a button or slider shows its label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Role {
    #[default]
    Plain,
    /// `name: value` apart, the name on the left and the value on the right.
    Option,
    /// The one button the screen is for, in green.
    Primary,
}

#[derive(Clone, Debug)]
pub(super) struct Widget<Id> {
    pub id: Id,
    pub rect: Rect,
    pub kind: Kind,
    pub enabled: bool,
    pub tooltip: Option<String>,
    /// Lies in the screen's scrolling list ([`Screen::list`]).
    pub scrolls: bool,
    pub role: Role,
}

impl<Id> Widget<Id> {
    pub fn new(id: Id, rect: Rect, kind: Kind) -> Self {
        Self { id, rect, kind, enabled: true, tooltip: None, scrolls: false, role: Role::Plain }
    }
    pub fn button(id: Id, rect: Rect, label: impl Into<String>) -> Self {
        Self::new(id, rect, Kind::Button(label.into()))
    }
    /// `steps` is the number of steps across the range: one per value for
    /// whole-number options, 100 for a percentage.
    pub fn slider(id: Id, rect: Rect, label: impl Into<String>, value: f32, steps: u32) -> Self {
        Self::new(id, rect, Kind::Slider { label: label.into(), value: value.clamp(0.0, 1.0), steps: steps.max(1) })
    }
    pub fn field(id: Id, rect: Rect) -> Self {
        Self::new(id, rect, Kind::Field)
    }
    pub fn custom(id: Id, rect: Rect) -> Self {
        Self::new(id, rect, Kind::Custom)
    }
    pub fn label(id: Id, rect: Rect, text: impl Into<String>) -> Self {
        Self::new(id, rect, Kind::Label(text.into()))
    }
    pub fn heading(id: Id, rect: Rect, text: impl Into<String>) -> Self {
        Self::new(id, rect, Kind::Heading(text.into()))
    }
    /// Shows a label `name: value` as a name and a value.
    pub fn option(mut self) -> Self {
        self.role = Role::Option;
        self
    }
    /// The one button the screen is for.
    pub fn primary(mut self) -> Self {
        self.role = Role::Primary;
        self
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    pub fn scrolling(mut self) -> Self {
        self.scrolls = true;
        self
    }
    fn focusable(&self) -> bool {
        self.enabled && !matches!(self.kind, Kind::Label(_) | Kind::Heading(_))
    }
}

/// How a widget should look this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Look {
    pub hovered: bool,
    /// Has keyboard or controller focus.
    pub focused: bool,
    pub enabled: bool,
    /// A focused slider the arrow keys adjust (Java's `canChangeValue`).
    pub editing: bool,
}

impl Look {
    pub fn hot(self) -> bool {
        self.enabled && (self.hovered || self.focused)
    }
}

/// The app side of a stack of screens: a game with a world open, or the
/// title screen.
pub(super) trait Host: 'static {
    /// What a screen can ask the app to do beyond changing screens.
    type Out;
    /// The UI click sound.
    fn click(&mut self);
}

/// What a screen asks the stack to do after an input.
pub(super) enum Step<H: Host> {
    Stay,
    Push(Box<dyn Dyn<H>>),
    /// Back to the screen below (closing the stack at its last screen).
    Pop,
    /// The top screen swapped for another.
    Replace(Box<dyn Dyn<H>>),
    /// Close every screen.
    Close,
    Out(H::Out),
    /// The first step, then the second.
    Then(Box<Step<H>>, Box<Step<H>>),
}

impl<H: Host> Step<H> {
    pub fn push(screen: impl Screen<H>) -> Self {
        Step::Push(Box::new(screen))
    }
    pub fn replace(screen: impl Screen<H>) -> Self {
        Step::Replace(Box::new(screen))
    }
    pub fn then(self, next: Step<H>) -> Self {
        Step::Then(Box::new(self), Box::new(next))
    }
}

/// A key or mouse press a screen can take before the stack does
/// ([`Screen::raw`]), as the key binding screen does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Raw {
    Key(KeyCode),
    Mouse(MouseButton),
}

/// Menu input from a controller (or a test): the D-pad or left stick, A and B.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Nav {
    Up,
    Down,
    Left,
    Right,
    Activate,
    Back,
}

impl Nav {
    /// A controller button's menu meaning.
    pub fn from_pad(button: gilrs::Button) -> Option<Self> {
        use gilrs::Button as B;
        Some(match button {
            B::DPadUp => Nav::Up,
            B::DPadDown => Nav::Down,
            B::DPadLeft => Nav::Left,
            B::DPadRight => Nav::Right,
            B::South => Nav::Activate,
            B::East => Nav::Back,
            _ => return None,
        })
    }
}

/// A key press as menus see it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Key {
    pub code: KeyCode,
    /// Printable text it types, if any (none while Ctrl or Cmd is held).
    pub text: Option<String>,
    pub repeat: bool,
    pub shift: bool,
    /// Ctrl, or Cmd on macOS: Java's "control" for shortcuts.
    pub command: bool,
    pub alt: bool,
}

impl Key {
    #[cfg(test)]
    pub fn new(code: KeyCode) -> Self {
        Self { code, text: None, repeat: false, shift: false, command: false, alt: false }
    }

    /// A press from winit; `None` for releases and keys without a code.
    pub fn from_event(event: &KeyEvent, mods: ModifiersState) -> Option<Self> {
        if !event.state.is_pressed() {
            return None;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return None };
        let command = if cfg!(target_os = "macos") { mods.super_key() } else { mods.control_key() };
        let text = event
            .text
            .as_ref()
            .filter(|_| !command && !mods.control_key())
            .map(|t| t.chars().filter(|c| text_field::allowed(*c)).collect::<String>())
            .filter(|t| !t.is_empty());
        Some(Self { code, text, repeat: event.repeat, shift: mods.shift_key(), command, alt: mods.alt_key() })
    }

    #[cfg(test)]
    pub fn typed(text: &str) -> Self {
        Self { text: Some(text.into()), ..Self::new(KeyCode::KeyA) }
    }
}

/// One menu screen. `H` is the app it runs in; screens shared by the title
/// screen and the game (Options) are generic over it.
pub(super) trait Screen<H: Host>: 'static {
    type Id: Copy + PartialEq + std::fmt::Debug;

    fn title(&self, host: &H) -> String;
    /// Every widget, in Tab order, for this state and screen size.
    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Self::Id>>;
    /// A button, custom widget or text field (Enter) was activated.
    fn activate(&mut self, host: &mut H, id: Self::Id) -> Step<H>;
    /// A widget was clicked with the mouse. List rows select on a click and
    /// act on Enter or a double click; everything else activates.
    fn click(&mut self, host: &mut H, id: Self::Id) -> Step<H> {
        self.activate(host, id)
    }
    /// v1.10 Track 6: [`Screen::click`] with where the mouse was, from the
    /// widget's top left, for a widget whose parts answer apart (a dialog
    /// message's clicked span, `AbstractStringWidget.onClick`).
    fn click_point(&mut self, host: &mut H, id: Self::Id, _at: (f32, f32)) -> Step<H> {
        self.click(host, id)
    }
    /// Keyboard, controller or mouse focus moved to a widget, as Java's
    /// lists select the focused row and tab bars show the focused tab.
    fn focus(&mut self, _host: &mut H, _id: Self::Id) {}
    /// R4: Enter in the text field `id` moves the focus to the field this
    /// returns instead of activating it (the sign editor's next line,
    /// `AbstractSignEditScreen.keyPressed`).
    fn enter_focus(&self, _id: Self::Id) -> Option<Self::Id> {
        None
    }
    /// A slider was moved to `t` (0..1).
    fn slide(&mut self, _host: &mut H, _id: Self::Id, _t: f32) {}
    fn field(&mut self, _id: Self::Id) -> Option<&mut TextField> {
        None
    }
    fn field_ref(&self, _id: Self::Id) -> Option<&TextField> {
        None
    }
    /// v1.13 Track 4: the text in a box `id` that takes typing.
    fn typed_text(&self, id: Self::Id) -> Option<&str> {
        self.field_ref(id).map(TextField::text)
    }
    /// Escape or the controller's back button.
    fn back(&mut self, _host: &mut H) -> Step<H> {
        Step::Pop
    }
    /// Every key and mouse press, before the stack handles it; `Some`
    /// consumes it.
    fn raw(&mut self, _host: &mut H, _input: Raw) -> Option<Step<H>> {
        None
    }
    /// Every key press (repeats included) with the text it types, before
    /// anything else; `true` consumes it. The book editor types its page
    /// here (v0.15 Track B).
    fn typed(&mut self, _host: &mut H, _key: &Key) -> bool {
        false
    }
    /// v1.4 Track 3: where the mouse is, as it moves and once a frame
    /// before [`Screen::tick`]; `held` while its left button is down.
    fn pointer(&mut self, _host: &mut H, _at: (f32, f32), _held: bool, _size: Size) {}
    /// v1.4 Track 3: the mouse wheel (lines right and up), before the list
    /// scrolls; `true` consumes it.
    fn wheel(&mut self, _host: &mut H, _lines: (f32, f32)) -> bool {
        false
    }
    /// v1.7 Track 4 (DEF-05): files dropped on the window while this
    /// screen is on top (Java's `Screen.onFilesDrop`).
    fn dropped(&mut self, _host: &mut H, _files: Vec<std::path::PathBuf>) -> Step<H> {
        Step::Stay
    }
    /// Once a frame while this screen is on top.
    fn tick(&mut self, _host: &mut H) -> Step<H> {
        Step::Stay
    }
    /// The region the scrolling widgets show in.
    fn list(&self, _host: &H, _size: Size) -> Option<Rect> {
        None
    }
    /// Whether a line marks the edge of the list that rows are scrolled
    /// past.
    fn list_edges(&self) -> bool {
        true
    }
    /// The row the keyboard and a controller enter the list at, in view from
    /// the start: Java's lists are one stop of the Tab key, entered at the
    /// selected row, or with none at the first, or `from_below` at the last
    /// (`ObjectSelectionList.nextFocusPath`), and the arrows move in them.
    /// `None`: every row is a stop.
    fn entry_row(&self, _from_below: bool) -> Option<Self::Id> {
        None
    }
    /// How far one mouse wheel notch scrolls the list.
    fn scroll_step(&self) -> f32 {
        layout::ROW
    }
    /// The widget focused when the screen opens (a text field, as in Java).
    fn initial_focus(&self) -> Option<Self::Id> {
        None
    }
    /// Where the title goes, given the top of the first widget.
    fn title_y(&self, _size: Size, _first_widget: f32) -> f32 {
        layout::TITLE_Y
    }
    fn background(&self, _host: &H, ui: &mut Ui, (sw, sh): Size) {
        ui.rect(0.0, 0.0, sw, sh, style::argb(style::MENU_VEIL));
    }
    /// Whether the world behind blurs (Menu Background Blur) while this
    /// screen is on top: Java's ordinary screens do; the death screen,
    /// which draws its own red backdrop, doesn't.
    fn blurs(&self) -> bool {
        true
    }
    /// v1.0 gap Track 8d: Java's `Screen.isPauseScreen` (true unless a
    /// screen says otherwise): a pause screen on top pauses an unshared
    /// world; the sign editor and a lectern's book don't.
    fn pauses(&self) -> bool {
        true
    }
    /// v1.0 gap Track 8c: Java's `Screen.isAllowedInPortal`, which is
    /// `isPauseScreen` unless a screen says otherwise: pause screens stay
    /// open in a Nether portal, and the rest (the sign editor, a lectern's
    /// book) close as the player stands in one.
    fn allowed_in_portal(&self) -> bool {
        self.pauses()
    }
    /// Anything the widgets don't draw, under them. `scroll` is how far the
    /// list is scrolled, in UI pixels.
    fn draw(&self, _host: &H, _ui: &mut Ui, _size: Size, _scroll: f32) {}
    fn draw_custom(&self, _host: &H, _ui: &mut Ui, _id: Self::Id, _rect: Rect, _look: Look) {}
    /// v1.8 Track 7: a dialog's screen or the screen waiting for the
    /// server's answer to one, which a new dialog takes the place of
    /// (`ClientCommonPacketListenerImpl.showDialog`).
    fn is_dialog(&self) -> bool {
        false
    }
    /// v1.14 Track 9: the Debug Options screen, which the debug text stays
    /// readable behind.
    fn is_debug_options(&self) -> bool {
        false
    }
    /// v1.14 Track 9: waiting for the next key, whichever it is, so no
    /// shortcut may take it.
    fn captures_key(&self) -> bool {
        false
    }
}

/// A widget with its screen id erased, as the stack sees it.
#[derive(Clone, Debug)]
pub(super) struct Slot {
    pub rect: Rect,
    pub focusable: bool,
    /// On screen (not scrolled out of the list).
    pub shown: bool,
    /// In the scrolling list.
    pub scrolls: bool,
    /// Slider position and steps.
    pub slider: Option<(f32, u32)>,
    pub field: bool,
}

pub(super) struct Shape {
    pub slots: Vec<Slot>,
    pub list: Option<Rect>,
    pub max_scroll: f32,
}

/// What the stack tells a screen about drawing.
pub(super) struct Frame {
    pub hovered: Option<usize>,
    /// Keyboard or controller focus, or a focused text field.
    pub focus: Option<usize>,
    pub drag: Option<usize>,
    pub editing: bool,
    pub caret: bool,
    pub scroll: f32,
    /// The mouse is on the scroll bar or holds it.
    pub bar: bool,
    /// Whose tooltip to show, and where.
    pub tooltip: Option<(usize, (f32, f32))>,
}

/// A screen behind the stack's back: [`Screen`] with its ids turned into
/// widget indices. Every screen gets it from the blanket impl below.
pub(super) trait Dyn<H: Host> {
    fn shape(&self, host: &H, size: Size, scroll: f32) -> Shape;
    /// The step, and where the widget is among the others after it.
    fn activate_at(&mut self, host: &mut H, size: Size, index: usize) -> (Step<H>, usize);
    fn click_at(&mut self, host: &mut H, size: Size, index: usize, at: (f32, f32)) -> (Step<H>, usize);
    fn focus_at(&mut self, host: &mut H, size: Size, index: usize);
    fn enter_focus_at(&self, host: &H, size: Size, index: usize) -> Option<usize>;
    fn slide_at(&mut self, host: &mut H, size: Size, index: usize, t: f32);
    fn field_at(&mut self, host: &H, size: Size, index: usize) -> Option<&mut TextField>;
    fn back_dyn(&mut self, host: &mut H) -> Step<H>;
    fn raw_dyn(&mut self, host: &mut H, input: Raw) -> Option<Step<H>>;
    fn typed_dyn(&mut self, host: &mut H, key: &Key) -> bool;
    fn pointer_dyn(&mut self, host: &mut H, at: (f32, f32), held: bool, size: Size);
    fn wheel_dyn(&mut self, host: &mut H, lines: (f32, f32)) -> bool;
    fn dropped_dyn(&mut self, host: &mut H, files: Vec<std::path::PathBuf>) -> Step<H>;
    fn tick_dyn(&mut self, host: &mut H) -> Step<H>;
    fn scroll_step_dyn(&self) -> f32;
    fn initial_focus_at(&self, host: &H, size: Size) -> Option<usize>;
    fn entry_row_at(&self, host: &H, size: Size, from_below: bool) -> Option<usize>;
    fn typed_text_at(&self, host: &H, size: Size, index: usize) -> Option<&str>;
    fn draw_dyn(&self, host: &H, ui: &mut Ui, frame: &Frame);
    fn blurs_dyn(&self) -> bool;
    fn allowed_in_portal_dyn(&self) -> bool;
    fn pauses_dyn(&self) -> bool;
    fn is_dialog_dyn(&self) -> bool;
    fn is_debug_options_dyn(&self) -> bool;
    fn captures_key_dyn(&self) -> bool;
}

/// A list's rect within a window `sw` wide. In the narrowest windows the
/// room beside the rows for the scroll bar would be past the edge.
fn on_screen([x, y, w, h]: Rect, sw: f32) -> Rect {
    [x, y, w.min(sw - x), h]
}

/// Scrolling widgets moved by `scroll` and hidden outside the list.
fn place<Id>(widgets: &mut [Widget<Id>], list: Option<Rect>, scroll: f32) -> (Vec<bool>, f32) {
    let Some([_, top, _, h]) = list else { return (vec![true; widgets.len()], 0.0) };
    let bottom = widgets.iter().filter(|w| w.scrolls).map(|w| w.rect[1] + w.rect[3]).fold(top, f32::max);
    let max_scroll = (bottom + GAP - (top + h)).max(0.0);
    let scroll = scroll.clamp(0.0, max_scroll);
    let shown = widgets
        .iter_mut()
        .map(|w| {
            if !w.scrolls {
                return true;
            }
            w.rect[1] -= scroll;
            w.rect[1] >= top - 0.5 && w.rect[1] + w.rect[3] <= top + h + 0.5
        })
        .collect();
    (shown, max_scroll)
}

/// Where the widget `was` is once its press has changed the screen: a button
/// keeps the focus when rows before it come or go.
fn moved<H: Host, S: Screen<H>>(screen: &S, host: &H, size: Size, was: &Widget<S::Id>, index: usize) -> usize {
    if !matches!(was.kind, Kind::Button(_)) {
        return index;
    }
    let now = screen.widgets(host, size);
    match now.get(index) {
        Some(w) if w.id == was.id => index,
        _ => now.iter().position(|w| w.id == was.id).unwrap_or(index),
    }
}

impl<H: Host, S: Screen<H>> Dyn<H> for S {
    fn shape(&self, host: &H, size: Size, scroll: f32) -> Shape {
        let mut widgets = self.widgets(host, size);
        let list = self.list(host, size).map(|list| on_screen(list, size.0));
        let (shown, max_scroll) = place(&mut widgets, list, scroll);
        let slots = widgets
            .into_iter()
            .zip(shown)
            .map(|(w, shown)| Slot {
                rect: w.rect,
                focusable: w.focusable(),
                shown,
                scrolls: w.scrolls,
                slider: match w.kind {
                    Kind::Slider { value, steps, .. } => Some((value, steps)),
                    _ => None,
                },
                field: w.kind == Kind::Field,
            })
            .collect();
        Shape { slots, list, max_scroll }
    }

    fn activate_at(&mut self, host: &mut H, size: Size, index: usize) -> (Step<H>, usize) {
        match self.widgets(host, size).get(index) {
            Some(w) if w.focusable() => {
                let step = self.activate(host, w.id);
                (step, moved(self, host, size, w, index))
            }
            _ => (Step::Stay, index),
        }
    }

    fn click_at(&mut self, host: &mut H, size: Size, index: usize, at: (f32, f32)) -> (Step<H>, usize) {
        match self.widgets(host, size).get(index) {
            Some(w) if w.focusable() => {
                let step = self.click_point(host, w.id, at);
                (step, moved(self, host, size, w, index))
            }
            _ => (Step::Stay, index),
        }
    }

    fn focus_at(&mut self, host: &mut H, size: Size, index: usize) {
        if let Some(w) = self.widgets(host, size).get(index).filter(|w| w.focusable()) {
            self.focus(host, w.id);
        }
    }

    fn enter_focus_at(&self, host: &H, size: Size, index: usize) -> Option<usize> {
        let widgets = self.widgets(host, size);
        let next = self.enter_focus(widgets.get(index)?.id)?;
        widgets.iter().position(|w| w.id == next && w.focusable())
    }

    fn slide_at(&mut self, host: &mut H, size: Size, index: usize, t: f32) {
        if let Some(w) = self.widgets(host, size).get(index).filter(|w| w.enabled) {
            self.slide(host, w.id, t.clamp(0.0, 1.0));
        }
    }

    fn field_at(&mut self, host: &H, size: Size, index: usize) -> Option<&mut TextField> {
        let w = self.widgets(host, size).into_iter().nth(index).filter(|w| w.kind == Kind::Field && w.enabled)?;
        self.field(w.id)
    }

    fn back_dyn(&mut self, host: &mut H) -> Step<H> {
        self.back(host)
    }

    fn raw_dyn(&mut self, host: &mut H, input: Raw) -> Option<Step<H>> {
        self.raw(host, input)
    }

    fn typed_dyn(&mut self, host: &mut H, key: &Key) -> bool {
        self.typed(host, key)
    }

    fn pointer_dyn(&mut self, host: &mut H, at: (f32, f32), held: bool, size: Size) {
        self.pointer(host, at, held, size);
    }

    fn wheel_dyn(&mut self, host: &mut H, lines: (f32, f32)) -> bool {
        self.wheel(host, lines)
    }

    fn dropped_dyn(&mut self, host: &mut H, files: Vec<std::path::PathBuf>) -> Step<H> {
        self.dropped(host, files)
    }

    fn tick_dyn(&mut self, host: &mut H) -> Step<H> {
        self.tick(host)
    }

    fn scroll_step_dyn(&self) -> f32 {
        self.scroll_step()
    }

    fn blurs_dyn(&self) -> bool {
        self.blurs()
    }

    fn allowed_in_portal_dyn(&self) -> bool {
        self.allowed_in_portal()
    }

    fn pauses_dyn(&self) -> bool {
        self.pauses()
    }

    fn is_dialog_dyn(&self) -> bool {
        self.is_dialog()
    }

    fn is_debug_options_dyn(&self) -> bool {
        self.is_debug_options()
    }

    fn captures_key_dyn(&self) -> bool {
        self.captures_key()
    }

    fn initial_focus_at(&self, host: &H, size: Size) -> Option<usize> {
        let id = self.initial_focus()?;
        self.widgets(host, size).iter().position(|w| w.id == id)
    }

    fn entry_row_at(&self, host: &H, size: Size, from_below: bool) -> Option<usize> {
        let id = self.entry_row(from_below)?;
        self.widgets(host, size).iter().position(|w| w.id == id && w.focusable())
    }

    fn typed_text_at(&self, host: &H, size: Size, index: usize) -> Option<&str> {
        self.typed_text(self.widgets(host, size).get(index)?.id)
    }

    fn draw_dyn(&self, host: &H, ui: &mut Ui, frame: &Frame) {
        let size = ui.size();
        let mut widgets = self.widgets(host, size);
        let list = self.list(host, size).map(|list| on_screen(list, size.0));
        let (shown, max_scroll) = place(&mut widgets, list, frame.scroll);
        self.background(host, ui, size);
        let scroll = frame.scroll.clamp(0.0, max_scroll);
        if let Some([x, y, w, h]) = list
            && self.list_edges()
        {
            // Only where rows are hidden past the edge, so a list that fits
            // has no lines at all.
            let line = style::srgba(style::token::TEXT, 0.16);
            if scroll > 0.0 {
                ui.rect(x, y - 1.0, w, 1.0, line);
            }
            if scroll < max_scroll {
                ui.rect(x, y + h, w, 1.0, line);
            }
        }
        let title = self.title(host);
        let first = widgets.iter().zip(&shown).find(|(_, s)| **s).map_or(size.1 / 2.0, |(w, _)| w.rect[1]);
        ui.text(((size.0 - Ui::text_width(&title)) / 2.0).floor(), self.title_y(size, first), &title, WHITE);
        self.draw(host, ui, size, scroll);
        for (i, w) in widgets.iter().enumerate().filter(|(i, _)| shown[*i]) {
            let look = Look {
                hovered: frame.hovered == Some(i) || frame.drag == Some(i),
                focused: frame.focus == Some(i),
                enabled: w.enabled,
                editing: frame.focus == Some(i) && frame.editing,
            };
            match &w.kind {
                Kind::Button(label) => draw_button_as(ui, w.rect, label, look, w.role),
                Kind::Slider { label, value, .. } => draw_slider(ui, w.rect, label, *value, look, w.role),
                Kind::Field => {
                    if let Some(field) = self.field_ref(w.id) {
                        field.draw(ui, w.rect, look.focused, frame.caret && look.focused, w.enabled);
                    }
                }
                Kind::Custom => self.draw_custom(host, ui, w.id, w.rect, look),
                Kind::Label(text) => label_text(ui, w.rect, text, 0.0, WHITE),
                Kind::Heading(text) => draw_heading(ui, w.rect, text),
            }
        }
        if let Some((bar, thumb)) = list.and_then(|list| scroll_bar(list, scroll, max_scroll)) {
            style::scroll_bar(ui, bar, thumb, frame.bar);
        }
        if let Some((i, at)) = frame.tooltip
            && let Some(text) = widgets.get(i).filter(|_| shown[i]).and_then(|w| w.tooltip.as_deref())
        {
            draw_tooltip(ui, text, at);
        }
    }
}

struct Entry<H: Host> {
    screen: Box<dyn Dyn<H>>,
    focus: Option<usize>,
    scroll: f32,
    /// The initial focus is looked up the first time the screen gets input
    /// or is drawn, when the size is known.
    fresh: bool,
}

/// The open screens, top last, with the pointer and focus state they share.
pub(super) struct Stack<H: Host> {
    entries: Vec<Entry<H>>,
    cursor: (f32, f32),
    /// A slider held down by the mouse.
    drag: Option<usize>,
    /// The scroll bar's thumb held down by the mouse, and how far down the
    /// thumb it is held.
    grab: Option<f32>,
    /// The left button is down, pressed on the top screen.
    held: bool,
    /// The last input came from the keyboard or a controller: show focus.
    keyboard: bool,
    /// Left and Right adjust the focused slider instead of moving focus, as
    /// in Java: on when the mouse or Tab focuses a slider, toggled by Enter,
    /// Space or A, and off when the arrow keys or D-pad move onto it.
    editing: bool,
    started: Instant,
    clipboard: Box<dyn Clipboard>,
}

impl<H: Host> Default for Stack<H> {
    fn default() -> Self {
        Self::with_clipboard(Box::new(SystemClipboard))
    }
}

impl<H: Host> Stack<H> {
    pub fn with_clipboard(clipboard: Box<dyn Clipboard>) -> Self {
        Self {
            entries: Vec::new(),
            cursor: (-1.0, -1.0),
            drag: None,
            grab: None,
            held: false,
            keyboard: false,
            editing: false,
            started: Instant::now(),
            clipboard,
        }
    }

    pub fn is_open(&self) -> bool {
        !self.entries.is_empty()
    }

    /// v1.5 Track 5: screens a controller player alone drives show the
    /// focused widget from the start, as after a D-pad press.
    pub fn show_focus(&mut self) {
        self.keyboard = true;
    }

    /// v1.0 gap Track 8d: whether the top screen is a pause screen
    /// (`Minecraft.isPaused` reads only the current screen).
    pub fn pauses(&self) -> bool {
        self.entries.last().is_some_and(|e| e.screen.pauses_dyn())
    }

    /// v1.8 Track 7: whether the top screen is a dialog's ([`Screen::is_dialog`]).
    pub fn top_is_dialog(&self) -> bool {
        self.entries.last().is_some_and(|e| e.screen.is_dialog_dyn())
    }

    pub fn top_is_debug_options(&self) -> bool {
        self.entries.last().is_some_and(|e| e.screen.is_debug_options_dyn())
    }

    /// Whether the top screen takes the next key ([`Screen::captures_key`]).
    pub fn captures_key(&self) -> bool {
        self.entries.last().is_some_and(|e| e.screen.captures_key_dyn())
    }

    /// Whether the top screen wants the world behind it blurred.
    pub fn blurs(&self) -> bool {
        self.entries.last().is_some_and(|e| e.screen.blurs_dyn())
    }

    pub fn open(&mut self, screen: impl Screen<H>) {
        self.push(Box::new(screen));
    }

    pub fn close(&mut self) {
        self.entries.clear();
        self.let_go();
    }

    /// Nothing is held by the mouse any more.
    fn let_go(&mut self) {
        self.drag = None;
        self.grab = None;
        self.held = false;
    }

    fn push(&mut self, screen: Box<dyn Dyn<H>>) {
        self.entries.push(Entry { screen, focus: None, scroll: 0.0, fresh: true });
        self.let_go();
        self.editing = false;
    }

    /// The top screen, with its initial focus settled.
    fn top(&mut self, host: &H, size: Size) -> Option<&mut Entry<H>> {
        top(&mut self.entries, host, size)
    }

    /// v1.0 gap Track 8c: `LocalPlayer.handlePortalTransitionEffect`'s
    /// `setScreen(null)` for a screen that isn't
    /// [`Screen::allowed_in_portal`]: it closes as Escape would close it
    /// (the sign editor keeps its text, as `removed()` sends it), and
    /// every screen with it.
    pub fn close_for_portal(&mut self, host: &mut H) -> Option<H::Out> {
        let entry = self.entries.last_mut().filter(|e| !e.screen.allowed_in_portal_dyn())?;
        let step = entry.screen.back_dyn(host);
        let out = self.apply(step);
        self.close();
        out
    }

    /// Does what a screen would ask for, from outside the stack (the app
    /// opening a world or a connection on the player's behalf).
    pub fn run(&mut self, step: Step<H>) -> Option<H::Out> {
        self.apply(step)
    }

    fn apply(&mut self, step: Step<H>) -> Option<H::Out> {
        match step {
            Step::Stay => None,
            Step::Push(screen) => {
                self.push(screen);
                None
            }
            Step::Pop => {
                self.entries.pop();
                self.let_go();
                self.editing = false;
                None
            }
            Step::Replace(screen) => {
                self.entries.pop();
                self.push(screen);
                None
            }
            Step::Close => {
                self.close();
                None
            }
            Step::Out(out) => Some(out),
            Step::Then(first, next) => {
                let a = self.apply(*first);
                let b = self.apply(*next);
                a.or(b)
            }
        }
    }

    fn hovered(&self, shape: &Shape) -> Option<usize> {
        shape.slots.iter().position(|s| s.shown && inside(s.rect, self.cursor))
    }

    pub fn mouse_moved(&mut self, host: &mut H, pos: (f32, f32), size: Size) {
        if pos != self.cursor {
            self.keyboard = false;
        }
        self.cursor = pos;
        self.point(host, size);
        if let Some(grab) = self.grab {
            if let Some(entry) = self.top(host, size) {
                let shape = entry.screen.shape(host, size, entry.scroll);
                entry.scroll = scroll_at(&shape, pos.1 - grab);
            }
            return;
        }
        let Some(i) = self.drag else { return };
        let Some(entry) = self.top(host, size) else { return };
        let shape = entry.screen.shape(host, size, entry.scroll);
        if let Some(slot) = shape.slots.get(i) {
            let t = slider_t(slot.rect, pos.0);
            entry.screen.slide_at(host, size, i, t);
        }
    }

    fn point(&mut self, host: &mut H, size: Size) {
        let (at, held) = (self.cursor, self.held);
        if let Some(entry) = self.top(host, size) {
            entry.screen.pointer_dyn(host, at, held, size);
        }
    }

    pub fn mouse_button(&mut self, host: &mut H, button: MouseButton, pressed: bool, size: Size) -> Option<H::Out> {
        if button == MouseButton::Left {
            self.held = pressed;
        }
        if !pressed {
            if button == MouseButton::Left {
                self.drag = None;
                self.grab = None;
            }
            return None;
        }
        let cursor = self.cursor;
        let entry = self.top(host, size)?;
        if let Some(step) = entry.screen.raw_dyn(host, Raw::Mouse(button)) {
            return self.apply(step);
        }
        if button != MouseButton::Left {
            return None;
        }
        let shape = entry.screen.shape(host, size, entry.scroll);
        if let Some(thumb) = over_bar(&shape, entry.scroll, cursor) {
            // Beside the thumb, it comes to the mouse.
            let grab = if inside(thumb, (thumb[0], cursor.1)) { cursor.1 - thumb[1] } else { thumb[3] / 2.0 };
            self.grab = Some(grab);
            self.entries.last_mut()?.scroll = scroll_at(&shape, cursor.1 - grab);
            return None;
        }
        let i = self.hovered(&shape)?;
        let slot = &shape.slots[i];
        if !slot.focusable {
            return None;
        }
        self.keyboard = false;
        self.editing = true;
        let entry = self.entries.last_mut()?;
        if entry.focus != Some(i) {
            entry.focus = Some(i);
            entry.screen.focus_at(host, size, i);
        }
        if slot.field {
            let x = self.cursor.0 - slot.rect[0];
            if let Some(field) = entry.screen.field_at(host, size, i) {
                field.click(x);
            }
            return None;
        }
        host.click();
        if slot.slider.is_some() {
            self.drag = Some(i);
            entry.screen.slide_at(host, size, i, slider_t(slot.rect, self.cursor.0));
            return None;
        }
        let at = (self.cursor.0 - slot.rect[0], self.cursor.1 - slot.rect[1]);
        let (step, i) = entry.screen.click_at(host, size, i, at);
        entry.focus = Some(i);
        self.apply(step)
    }

    /// v1.7 Track 4: files dropped on the window go to the top screen.
    pub fn dropped(&mut self, host: &mut H, files: Vec<std::path::PathBuf>, size: Size) -> Option<H::Out> {
        let entry = self.top(host, size)?;
        let step = entry.screen.dropped_dyn(host, files);
        self.apply(step)
    }

    /// Mouse wheel: positive lines scroll right and up.
    pub fn wheel(&mut self, host: &mut H, (right, lines): (f32, f32), size: Size) {
        let Some(entry) = self.top(host, size) else { return };
        if entry.screen.wheel_dyn(host, (right, lines)) {
            return;
        }
        let shape = entry.screen.shape(host, size, entry.scroll);
        let step = entry.screen.scroll_step_dyn();
        // A search or a removed row can have left the list shorter.
        let scroll = entry.scroll.min(shape.max_scroll);
        entry.scroll = (scroll - lines * step).clamp(0.0, shape.max_scroll);
    }

    pub fn key(&mut self, host: &mut H, key: &Key, size: Size) -> Option<H::Out> {
        let entry = top(&mut self.entries, host, size)?;
        if entry.screen.typed_dyn(host, key) {
            return None;
        }
        if !key.repeat
            && let Some(step) = entry.screen.raw_dyn(host, Raw::Key(key.code))
        {
            return self.apply(step);
        }
        let shape = entry.screen.shape(host, size, entry.scroll);
        let focus = entry.focus.filter(|&i| shape.slots.get(i).is_some_and(|s| s.focusable));
        if let Some(i) = focus.filter(|&i| shape.slots[i].field)
            && !matches!(key.code, KeyCode::Escape | KeyCode::Tab | KeyCode::ArrowUp | KeyCode::ArrowDown)
            && let Some(field) = entry.screen.field_at(host, size, i)
        {
            if matches!(key.code, KeyCode::Enter | KeyCode::NumpadEnter) {
                if let Some(next) = entry.screen.enter_focus_at(host, size, i) {
                    entry.focus = Some(next);
                    notify_focus(entry, host, size, focus);
                    return None;
                }
                if key.repeat {
                    return None;
                }
                let (step, i) = entry.screen.activate_at(host, size, i);
                entry.focus = Some(i);
                return self.apply(step);
            }
            field.key(key, self.clipboard.as_mut());
            return None;
        }
        match key.code {
            KeyCode::Escape if !key.repeat => self.nav(host, Nav::Back, size),
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space if !key.repeat => {
                self.nav(host, Nav::Activate, size)
            }
            KeyCode::Tab => {
                self.keyboard = true;
                self.editing = true;
                let entry = self.entries.last_mut()?;
                let row = entry.screen.entry_row_at(host, size, key.shift);
                entry.focus = cycle(&shape, focus, if key.shift { -1 } else { 1 }, row);
                reveal(entry, &shape);
                notify_focus(entry, host, size, focus);
                None
            }
            KeyCode::ArrowUp => self.nav(host, Nav::Up, size),
            KeyCode::ArrowDown => self.nav(host, Nav::Down, size),
            KeyCode::ArrowLeft => self.nav(host, Nav::Left, size),
            KeyCode::ArrowRight => self.nav(host, Nav::Right, size),
            _ => None,
        }
    }

    /// Controller (or arrow key) navigation.
    pub fn nav(&mut self, host: &mut H, nav: Nav, size: Size) -> Option<H::Out> {
        self.keyboard = true;
        let entry = top(&mut self.entries, host, size)?;
        let shape = entry.screen.shape(host, size, entry.scroll);
        let focus = entry.focus.filter(|&i| shape.slots.get(i).is_some_and(|s| s.focusable));
        match nav {
            Nav::Back => {
                let step = entry.screen.back_dyn(host);
                self.apply(step)
            }
            // Java's sliders take Enter, Space or A as "adjust me" (or "stop").
            Nav::Activate if focus.is_some_and(|i| shape.slots[i].slider.is_some()) => {
                self.editing = !self.editing;
                None
            }
            Nav::Activate => {
                let i = focus?;
                host.click();
                let entry = self.entries.last_mut()?;
                let (step, i) = entry.screen.activate_at(host, size, i);
                entry.focus = Some(i);
                self.apply(step)
            }
            Nav::Left | Nav::Right if self.editing && focus.is_some_and(|i| shape.slots[i].slider.is_some()) => {
                let i = focus?;
                let (value, steps) = shape.slots[i].slider?;
                let dir = if nav == Nav::Left { -1.0 } else { 1.0 };
                let t = ((value * steps as f32).round() + dir) / steps as f32;
                entry.screen.slide_at(host, size, i, t);
                None
            }
            _ => {
                self.editing = false;
                let next = match focus {
                    None => first(&shape),
                    Some(i) => neighbour(&shape, i, nav).or(Some(i)),
                };
                let in_list = |i: usize| shape.slots[i].scrolls;
                let enters = next.is_some_and(in_list) && !focus.is_some_and(in_list);
                entry.focus = entry.screen.entry_row_at(host, size, nav == Nav::Up).filter(|_| enters).or(next);
                reveal(entry, &shape);
                notify_focus(entry, host, size, focus);
                None
            }
        }
    }

    /// v1.13 Track 4: the focused text box of the top screen and what is
    /// typed in it.
    pub fn typing(&self, host: &H, size: Size) -> Option<(Rect, &str)> {
        let entry = self.entries.last()?;
        let i = entry.focus?;
        let text = entry.screen.typed_text_at(host, size, i)?;
        Some((entry.screen.shape(host, size, entry.scroll).slots.get(i)?.rect, text))
    }

    /// How many screens are open (the title draws its panorama sharp only
    /// under the title menu alone).
    pub fn depth(&self) -> usize {
        self.entries.len()
    }

    /// The top screen's widgets and focus, for tests.
    #[cfg(test)]
    pub fn peek(&self, host: &H, size: Size) -> (Shape, Option<usize>) {
        let entry = self.entries.last().expect("a screen");
        (entry.screen.shape(host, size, entry.scroll), entry.focus)
    }

    pub fn tick(&mut self, host: &mut H, size: Size) -> Option<H::Out> {
        self.point(host, size);
        let entry = self.top(host, size)?;
        let step = entry.screen.tick_dyn(host);
        self.apply(step)
    }

    pub fn draw(&self, host: &H, ui: &mut Ui) {
        let size = ui.size();
        let (cursor, keyboard) = (self.cursor, self.keyboard);
        let caret = (self.started.elapsed().as_millis() / 300).is_multiple_of(2);
        let Some(entry) = self.entries.last() else { return };
        let shape = entry.screen.shape(host, size, entry.scroll);
        let focus = if entry.fresh { entry.screen.initial_focus_at(host, size) } else { entry.focus };
        let hovered = shape.slots.iter().position(|s| s.shown && inside(s.rect, cursor));
        let focus = focus.filter(|&i| shape.slots.get(i).is_some_and(|s| s.focusable && s.shown));
        let field_focus = focus.filter(|&i| shape.slots[i].field);
        let tooltip = match (keyboard, focus, hovered) {
            (true, Some(i), _) => {
                let [x, y, _, h] = shape.slots[i].rect;
                Some((i, (x, y + h + 2.0)))
            }
            (false, _, Some(i)) => Some((i, (cursor.0 + 10.0, cursor.1 - 14.0))),
            _ => None,
        };
        let frame = Frame {
            hovered: if keyboard { None } else { hovered },
            focus: if keyboard { focus } else { field_focus },
            drag: self.drag,
            editing: self.editing,
            caret,
            bar: self.grab.is_some() || (!keyboard && over_bar(&shape, entry.scroll, cursor).is_some()),
            scroll: entry.scroll,
            tooltip,
        };
        entry.screen.draw_dyn(host, ui, &frame);
    }
}

/// The top screen, with its initial focus settled.
fn top<'a, H: Host>(entries: &'a mut [Entry<H>], host: &H, size: Size) -> Option<&'a mut Entry<H>> {
    let entry = entries.last_mut()?;
    if std::mem::take(&mut entry.fresh) {
        entry.focus = entry.screen.initial_focus_at(host, size);
        if let Some(row) = entry.screen.entry_row_at(host, size, false) {
            let shape = entry.screen.shape(host, size, entry.scroll);
            scroll_to(entry, row, &shape);
        }
    }
    Some(entry)
}

/// Tells the screen its focus moved away from `before`.
fn notify_focus<H: Host>(entry: &mut Entry<H>, host: &mut H, size: Size, before: Option<usize>) {
    if let Some(i) = entry.focus.filter(|&i| Some(i) != before) {
        entry.screen.focus_at(host, size, i);
    }
}

/// Moves the list so the focused widget shows.
fn reveal<H: Host>(entry: &mut Entry<H>, shape: &Shape) {
    if let Some(i) = entry.focus {
        scroll_to(entry, i, shape);
    }
}

fn scroll_to<H: Host>(entry: &mut Entry<H>, i: usize, shape: &Shape) {
    let Some([_, top, _, h]) = shape.list else { return };
    let slot = &shape.slots[i];
    // Rects are already scrolled by `entry.scroll`, as far as the list goes:
    // a search can have left it shorter.
    entry.scroll = entry.scroll.min(shape.max_scroll);
    let [_, y, _, sh] = slot.rect;
    if y < top {
        entry.scroll = (entry.scroll - (top - y)).max(0.0);
    } else if y + sh > top + h {
        entry.scroll = (entry.scroll + (y + sh - top - h)).min(shape.max_scroll);
    }
}

fn first(shape: &Shape) -> Option<usize> {
    shape.slots.iter().position(|s| s.focusable)
}

/// Tab order, wrapping around. With a `row` the list is entered at, the
/// other rows are passed over, as all are on the way out.
fn cycle(shape: &Shape, from: Option<usize>, dir: isize, row: Option<usize>) -> Option<usize> {
    let n = shape.slots.len() as isize;
    let start = from.map_or(if dir > 0 { -1 } else { n }, |i| i as isize);
    let leaving = from.is_some_and(|i| shape.slots[i].scrolls);
    let stop = |i: usize| row.is_none() || !shape.slots[i].scrolls || (!leaving && row == Some(i));
    (1..=n).map(|k| (start + k * dir).rem_euclid(n) as usize).find(|&i| shape.slots[i].focusable && stop(i))
}

/// The nearest focusable widget in a direction: one overlapping this one
/// across the direction if any, else the closest by distance. Within a
/// scrolling list, rows scrolled out of view count too, so they're reached
/// in order; between the list and the rest of the screen only rows on screen
/// count.
fn neighbour(shape: &Shape, from: usize, nav: Nav) -> Option<usize> {
    let f = &shape.slots[from];
    let vertical = matches!(nav, Nav::Up | Nav::Down);
    shape
        .slots
        .iter()
        .enumerate()
        .filter(|&(i, s)| i != from && s.focusable && (s.shown || (f.scrolls && s.scrolls)))
        .filter_map(|(i, s)| {
            let [fx, fy, fw, fh] = f.rect;
            let [x, y, w, h] = s.rect;
            let (fcx, fcy, cx, cy) = (fx + fw / 2.0, fy + fh / 2.0, x + w / 2.0, y + h / 2.0);
            let ahead = match nav {
                Nav::Up => fcy - cy,
                Nav::Down => cy - fcy,
                Nav::Left => fcx - cx,
                Nav::Right => cx - fcx,
                _ => return None,
            };
            if ahead < 1.0 {
                return None;
            }
            let overlaps = if vertical { x < fx + fw && fx < x + w } else { y < fy + fh && fy < y + h };
            let across = if vertical { (cx - fcx).abs() } else { (cy - fcy).abs() };
            // Rows ahead in the list come before anything outside it, so Down
            // from a wide row doesn't skip to a centred Done below the list.
            let leaves_list = f.scrolls && !s.scrolls;
            // v1.0 R17b: up or down onto widgets overlapping this one, the
            // nearest row comes first, then the nearest in it, so Down from
            // a full-width row reaches the half-width one under it before a
            // centred one further down (Java's `nextFocusPathInDirection`
            // takes the closest child that way).
            let score = if vertical && overlaps { (ahead.round(), across) } else { (ahead + across * 2.0, 0.0) };
            Some((i, ((leaves_list, !overlaps), score)))
        })
        .min_by(|a, b| {
            let ((ka, (a0, a1)), (kb, (b0, b1))) = (a.1, b.1);
            ka.cmp(&kb).then(a0.total_cmp(&b0)).then(a1.total_cmp(&b1))
        })
        .map(|(i, _)| i)
}

pub(super) fn inside([x, y, w, h]: Rect, (mx, my): (f32, f32)) -> bool {
    mx >= x && mx < x + w && my >= y && my < y + h
}

/// Slider position for a mouse x over a slider.
fn slider_t([x, _, w, _]: Rect, mx: f32) -> f32 {
    ((mx - x - HANDLE_W / 2.0) / (w - HANDLE_W)).clamp(0.0, 1.0)
}

/// The scroll bar at the right edge of a list scrolled by `scroll` of
/// `max`, and its thumb, sized to the part of the list that shows; `None`
/// when all of it does.
fn scroll_bar([x, y, w, h]: Rect, scroll: f32, max: f32) -> Option<(Rect, Rect)> {
    if max <= 0.0 {
        return None;
    }
    let bar = [x + w - 5.0, y, 4.0, h];
    let thumb = (h * h / (h + max)).clamp(24.0_f32.min(h), h).floor();
    let top = (y + (h - thumb) * (scroll.clamp(0.0, max) / max)).floor();
    Some((bar, [bar[0], top, bar[2], thumb]))
}

/// The scroll bar's thumb, if `at` is on the bar or just right of it: in a
/// narrow window the rows reach up to its left.
fn over_bar(shape: &Shape, scroll: f32, at: (f32, f32)) -> Option<Rect> {
    let ([x, y, w, h], thumb) = scroll_bar(shape.list?, scroll, shape.max_scroll)?;
    inside([x, y, w + 4.0, h], at).then_some(thumb)
}

/// How far the list is scrolled with the top of its thumb at `top`.
fn scroll_at(shape: &Shape, top: f32) -> f32 {
    let bar = shape.list.and_then(|list| scroll_bar(list, 0.0, shape.max_scroll));
    let Some((bar, thumb)) = bar.filter(|(bar, thumb)| bar[3] > thumb[3]) else { return 0.0 };
    ((top - bar[1]) / (bar[3] - thumb[3])).clamp(0.0, 1.0) * shape.max_scroll
}

/// A filled box with a black outline and (if `raised`) light top-left and
/// dark bottom-right edges.
pub(super) fn bevel(ui: &mut Ui, [x, y, w, h]: Rect, fill: Color, raised: bool) {
    ui.rect(x, y, w, h, [0.0, 0.0, 0.0, 1.0]);
    ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, fill);
    if raised {
        let light = [fill[0] + 0.25, fill[1] + 0.25, fill[2] + 0.25, 1.0];
        let dark = [fill[0] * 0.55, fill[1] * 0.55, fill[2] * 0.55, 1.0];
        ui.rect(x + 1.0, y + 1.0, w - 2.0, 1.0, light);
        ui.rect(x + 1.0, y + 1.0, 1.0, h - 2.0, light);
        ui.rect(x + 1.0, y + h - 3.0, w - 2.0, 2.0, dark);
        ui.rect(x + w - 2.0, y + 1.0, 1.0, h - 2.0, dark);
    }
}

/// A white frame around a focused widget, as Java draws keyboard focus.
pub(super) fn focus_frame(ui: &mut Ui, rect: Rect) {
    style::outline(ui, rect, WHITE);
}

/// A tab in a tab bar, as Create New World and Statistics have: the
/// selected one is underlined.
pub(super) fn draw_tab(ui: &mut Ui, [x, y, w, h]: Rect, title: &str, selected: bool, look: Look) {
    use style::token;
    if selected {
        ui.rect(x, y, w, h, style::srgba(token::TEXT, 0.1));
        ui.rect(x, y + h - 2.0, w, 2.0, style::srgb(token::MENU_LINE_FILL));
    } else if look.hot() {
        ui.rect(x, y, w, h, style::srgba(token::TEXT, 0.06));
    }
    if look.focused {
        focus_frame(ui, [x, y, w, h]);
    }
    let color = match look.enabled {
        true if selected || look.hot() => WHITE,
        true => style::srgb(token::MENU_DIM),
        false => style::srgba(token::MENU_DIM, 0.45),
    };
    label_text(ui, [x, y, w, h - 1.0], title, 4.0, color);
}

/// The strip behind a tab bar `h` high, with a line under it.
pub(super) fn tab_bar(ui: &mut Ui, h: f32) {
    let (sw, _) = ui.size();
    ui.rect(0.0, 0.0, sw, h, style::srgba(style::token::MENU_LINE, 0.5));
    ui.rect(0.0, h - 1.0, sw, 1.0, style::srgba(style::token::TEXT, 0.16));
}

/// A section's heading: its text, then a line across the rest of the list.
fn draw_heading(ui: &mut Ui, [x, y, w, h]: Rect, text: &str) {
    let ty = y + ((h - 8.0) / 2.0).floor();
    ui.text(x + 1.0, ty, text, style::srgb(style::token::MENU_DIM));
    let from = (x + Ui::text_width(text) + 8.0).floor();
    if from < x + w {
        ui.rect(from, ty + 4.0, x + w - from, 1.0, style::srgba(style::token::TEXT, 0.16));
    }
}

/// v0.18 Track 2: Java's widget text, white, or `#A0A0A0` when disabled;
/// hover and focus show in the widget's white outline, not the text.
pub(super) fn text_color(look: Look) -> Color {
    style::text_colour(look.state())
}

impl Look {
    /// The guide's component state.
    pub fn state(self) -> style::State {
        match (self.enabled, self.hot()) {
            (false, _) => style::State::Disabled,
            (true, true) => style::State::Hot,
            (true, false) => style::State::Normal,
        }
    }
}

pub(super) fn draw_button(ui: &mut Ui, rect: Rect, label: &str, look: Look) {
    draw_button_as(ui, rect, label, look, Role::Plain);
}

fn draw_button_as(ui: &mut Ui, rect: Rect, label: &str, look: Look, role: Role) {
    style::menu_button(ui, rect, look.state(), role == Role::Primary);
    widget_text(ui, rect, label, look, role);
}

/// An option's name and value from either side of its widget.
const OPTION_PAD: f32 = 6.0;

/// An option's label `name: value` in its two parts, if a widget `w` wide
/// has room for them apart.
fn name_and_value(label: &str, w: f32) -> Option<(&str, &str)> {
    let parts = label.split_once(": ")?;
    let room = w - 2.0 * OPTION_PAD - 8.0;
    (Ui::text_width(parts.0) + Ui::text_width(parts.1) <= room).then_some(parts)
}

/// A button's or slider's label in `rect`: in two parts for an option with
/// the room for it, else centred.
fn widget_text(ui: &mut Ui, rect: Rect, label: &str, look: Look, role: Role) {
    use style::token;
    let [x, y, w, h] = rect;
    if role == Role::Option
        && let Some((name, value)) = name_and_value(label, w)
    {
        let ty = y + ((h - 8.0) / 2.0).floor();
        let (dim, bright) = match (look.enabled, value) {
            (false, _) => (token::DISABLED_TEXT, token::DISABLED_TEXT),
            (true, "ON") => (token::MENU_NAME, token::MENU_ON),
            (true, "OFF" | "Off") => (token::MENU_NAME, token::MENU_DIM),
            (true, _) => (token::MENU_NAME, token::TEXT),
        };
        ui.text(x + OPTION_PAD, ty, name, style::srgb(dim));
        ui.text((x + w - OPTION_PAD - Ui::text_width(value)).floor(), ty, value, style::srgb(bright));
        return;
    }
    label_text(ui, rect, label, TEXT_MARGIN, text_color(look));
}

/// Java's `AbstractButton.TEXT_MARGIN` and `AbstractSliderButton`'s: the
/// label's room is the widget less 2 pixels each side.
pub(super) const TEXT_MARGIN: f32 = 2.0;

/// A widget's label, centred, or scrolling back and forth when it's wider
/// than the room inside `margin` (Java's `defaultScrollingHelper`, which
/// compares `Font.width`, the trailing gap included).
pub(super) fn label_text(ui: &mut Ui, [x, y, w, h]: Rect, label: &str, margin: f32, color: Color) {
    let ty = y + ((h - 8.0) / 2.0).floor();
    let (min_x, max_x) = (x + margin, x + w - margin);
    let width = Ui::text_width(label);
    let overflow = voxelcraft::font::width(label) as f32 - (max_x - min_x);
    if overflow <= 0.0 {
        ui.text((x + (w - width) / 2.0).floor(), ty, label, color);
        return;
    }
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    let period = (overflow as f64 * 0.5).max(3.0);
    let phase = (std::f64::consts::FRAC_PI_2 * (std::f64::consts::TAU * t / period).cos()).sin() / 2.0 + 0.5;
    let offset = (phase * overflow as f64) as f32;
    crate::app::pacing::moving();
    ui.text_clipped((min_x - offset).floor(), ty, label, color, (min_x, max_x));
}

pub(super) fn draw_slider(ui: &mut Ui, rect: Rect, label: &str, value: f32, look: Look, role: Role) {
    let [x, y, w, h] = rect;
    // Where [`slider_t`] puts the mouse for `value`.
    let at = HANDLE_W / 2.0 + (w - HANDLE_W) * value.clamp(0.0, 1.0);
    style::menu_slider(ui, rect, look.state(), at, look.hovered || look.editing);
    // The label clears the line along the bottom.
    widget_text(ui, [x, y, w, h - 2.0], label, look, role);
}

/// A tooltip box near `at`, kept on screen, its text wrapped like Java's.
pub(super) fn draw_tooltip(ui: &mut Ui, text: &str, (ax, ay): (f32, f32)) {
    let (sw, sh) = ui.size();
    // v1.14 Track 6: an item's lines (a dialog's) come with their colours,
    // and wrap and leave a gap under the title as elsewhere.
    let mut tip = Tip { lines: Vec::new(), title: 0 };
    for l in text.lines() {
        match voxelcraft::text::read_styled_line(l) {
            Some(line) => {
                let title = tip.lines.is_empty();
                tip.lines.extend(super::tooltips::split(line));
                tip.title = if title { tip.lines.len() } else { tip.title };
            }
            None => tip.lines.extend(wrap(l, 200.0).into_iter().map(voxelcraft::text::Text::plain)),
        }
    }
    let (w, h) = tip.size();
    let (w, h) = (w + 8.0, h + 8.0);
    let x = ax.min(sw - w - 2.0).max(2.0).floor();
    let y = if ay + h > sh - 2.0 { (ay - h - 24.0).max(2.0) } else { ay.max(2.0) }.floor();
    tip.draw(ui, (x + 4.0, y + 4.0));
}

/// `text`, cut short with "..." if it's wider than `width` UI pixels.
pub(super) fn fit(text: &str, width: f32) -> String {
    if Ui::text_width(text) <= width {
        return text.to_string();
    }
    let mut cut = text.to_string();
    while !cut.is_empty() && Ui::text_width(&format!("{cut}...")) > width {
        cut.pop();
    }
    format!("{}...", cut.trim_end())
}

/// v1.13 Track 4: the end of `text`'s last line, as much as fits `width`.
pub(super) fn fit_end(text: &str, width: f32) -> &str {
    let line = text.rsplit('\n').next().unwrap_or_default();
    let mut starts = line.char_indices().map(|(i, _)| &line[i..]);
    starts.find(|end| Ui::text_width(end) <= width).unwrap_or_default()
}

/// `text` broken into lines no wider than `width` UI pixels, at spaces
/// where possible. Leading spaces (list indentation) are kept.
pub(super) fn wrap(text: &str, width: f32) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    let indent: String = text.chars().take_while(|c| *c == ' ').collect();
    let mut lines = Vec::new();
    let mut line = indent.clone();
    for word in text.split_whitespace() {
        let candidate = if line.trim().is_empty() { format!("{line}{word}") } else { format!("{line} {word}") };
        if Ui::text_width(&candidate) <= width || line.trim().is_empty() {
            line = candidate;
        } else {
            lines.push(fit(&line, width));
            line = format!("{indent}  {word}");
        }
    }
    lines.push(fit(&line, width));
    lines
}

/// "ON" or "OFF", as Java labels its toggles.
pub(super) fn on_off(on: bool) -> &'static str {
    if on { "ON" } else { "OFF" }
}

#[cfg(test)]
pub(super) mod tests;
