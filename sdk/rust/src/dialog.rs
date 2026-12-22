//! Dialogs: screens with text, items, things to fill in and buttons. They
//! are Java's, so everyone sees them, also who doesn't have the mod. Server
//! code only.
//!
//! What a player does with one comes as
//! [`DialogAnswered`](crate::event::DialogAnswered), without anything else to
//! do.
//!
//! ```
//! use serde::Deserialize;
//! use voxelcraft_mod::dialog::{self, Button, Dialog, Slider, TextBox};
//! use voxelcraft_mod::event::{DialogAnswered, PlayerJoin};
//! use voxelcraft_mod::{Handlers, Result, info};
//!
//! #[derive(Deserialize)]
//! struct Pet {
//!     name: String,
//!     age: u32,
//! }
//!
//! fn start(on: &mut Handlers) -> Result {
//!     on.event(|_, e: PlayerJoin| -> Result {
//!         let form = Dialog::confirm("Your pet", Button::new("Save").answer("pet"), "Not now")
//!             .body("What is it called, and how old is it?")
//!             .input(TextBox::new("name", "Name").max_length(20))
//!             .input(Slider::new("age", "Age", 0..=30).step(1));
//!         dialog::show(e.player, form)?;
//!         Ok(())
//!     });
//!     on.event(|_, e: DialogAnswered| -> Result {
//!         let pet: Pet = e.read()?;
//!         info!("{} is {}", pet.name, pet.age);
//!         Ok(())
//!     });
//!     Ok(())
//! }
//! # let mut game = voxelcraft_mod::testing::Game::server(start);
//! # let player = "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0";
//! # game.send(serde_json::json!({"event": "player.join", "name": "Ada", "player": player,
//! #     "level": "minecraft:overworld", "pos": [0.5, 64.0, 0.5]}));
//! # game.send(serde_json::json!({"event": "dialog.answered", "player": player, "dialog": 1, "id": "minecraft:pet",
//! #     "payload": {"name": "Rex", "age": 4.0}}));
//! # assert_eq!(game.log(), ["Rex is 4"]);
//! ```
//!
//! A changed game can send anything as an answer, so check what matters:
//! look the price up again, and don't trust that a number is in the range of
//! its slider.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::player::Players;
use crate::text::{Action, Text};
use crate::{Item, Result, call_as};

/// One showing of a dialog. The mod counts its own from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DialogId(pub u32);

/// A [`Dialog`], or the id of one from a data pack.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum DialogRef {
    /// Its id, such as `my_pack:rules`.
    Named(String),
    /// The dialog itself.
    Own(Dialog),
}

impl From<&str> for DialogRef {
    fn from(id: &str) -> DialogRef {
        DialogRef::Named(id.to_owned())
    }
}

impl From<String> for DialogRef {
    fn from(id: String) -> DialogRef {
        DialogRef::Named(id)
    }
}

impl From<Dialog> for DialogRef {
    fn from(dialog: Dialog) -> DialogRef {
        DialogRef::Own(dialog)
    }
}

/// A dialog to [`show`]. It pauses a world nobody else is in.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Dialog(Map<String, Value>);

impl Dialog {
    fn new(kind: &str, title: Text) -> Dialog {
        Dialog(Map::new()).set("type", kind).set("title", title)
    }

    fn set(mut self, key: &str, value: impl Into<Value>) -> Dialog {
        self.0.insert(key.to_owned(), value.into());
        self
    }

    fn add(mut self, key: &str, value: Value) -> Dialog {
        if let Value::Array(list) = self.0.entry(key).or_insert_with(|| json!([])) {
            list.push(value);
        }
        self
    }

    /// One button, which Escape presses too.
    pub fn notice(title: impl Into<Text>, button: impl Into<Button>) -> Dialog {
        Dialog::new("notice", title.into()).set("action", json!(button.into()))
    }

    /// Two buttons. Escape presses the second.
    pub fn confirm(title: impl Into<Text>, yes: impl Into<Button>, no: impl Into<Button>) -> Dialog {
        Dialog::new("confirmation", title.into()).set("yes", json!(yes.into())).set("no", json!(no.into()))
    }

    /// Any number of buttons, at least one, in [`columns`](Dialog::columns).
    pub fn choices(title: impl Into<Text>, buttons: impl IntoIterator<Item = Button>) -> Dialog {
        let buttons: Vec<Button> = buttons.into_iter().collect();
        Dialog::new("multi_action", title.into()).set("actions", json!(buttons))
    }

    /// A button for each of these dialogs, which opens it.
    pub fn list(title: impl Into<Text>, dialogs: impl IntoIterator<Item = impl Into<DialogRef>>) -> Dialog {
        let dialogs: Vec<DialogRef> = dialogs.into_iter().map(Into::into).collect();
        Dialog::new("dialog_list", title.into()).set("dialogs", json!(dialogs))
    }

    /// A button for each dialog in a data pack's tag, such as
    /// `minecraft:quick_actions`.
    pub fn tag(title: impl Into<Text>, tag: &str) -> Dialog {
        Dialog::new("dialog_list", title.into()).set("dialogs", format!("#{tag}"))
    }

    /// The links the server shows in its pause menu.
    pub fn server_links(title: impl Into<Text>) -> Dialog {
        Dialog::new("server_links", title.into())
    }

    /// Adds a text or an item under the title.
    #[must_use]
    pub fn body(self, body: impl Into<Body>) -> Dialog {
        self.add("body", json!(body.into()))
    }

    /// Adds something to fill in: a [`TextBox`], [`Checkbox`], [`Choice`] or
    /// [`Slider`].
    #[must_use]
    pub fn input(self, input: impl Into<Input>) -> Dialog {
        self.add("inputs", json!(input.into()))
    }

    /// A button at the bottom, which Escape presses too, for
    /// [`choices`](Dialog::choices), lists and server links.
    #[must_use]
    pub fn exit(self, button: impl Into<Button>) -> Dialog {
        self.set("exit_action", json!(button.into()))
    }

    /// How many buttons are side by side, for [`choices`](Dialog::choices),
    /// lists and server links. Without it 2.
    #[must_use]
    pub fn columns(self, columns: u32) -> Dialog {
        self.set("columns", columns)
    }

    /// How wide the buttons of a list or of server links are, 1 to 1,024.
    /// Without it 150.
    #[must_use]
    pub fn button_width(self, width: u32) -> Dialog {
        self.set("button_width", width)
    }

    /// What a [`list`](Dialog::list) writes on the button for this dialog,
    /// in place of its title.
    #[must_use]
    pub fn external_title(self, title: impl Into<Text>) -> Dialog {
        self.set("external_title", title.into())
    }

    /// Whether Escape closes it. Without this it does.
    #[must_use]
    pub fn escape(self, closes: bool) -> Dialog {
        self.set("can_close_with_escape", closes)
    }

    /// Whether it pauses a world nobody else is in. Without this it does.
    #[must_use]
    pub fn pause(self, pause: bool) -> Dialog {
        self.set("pause", pause)
    }

    /// Stays open when a button is pressed, so the player can press more. It
    /// can't pause the world then, so this turns that off.
    #[must_use]
    pub fn stay(self) -> Dialog {
        self.set("after_action", "none").pause(false)
    }

    /// Lets the player wait when a button was pressed, until the mod shows
    /// another dialog or [`close`]s this one.
    #[must_use]
    pub fn wait(self) -> Dialog {
        self.set("after_action", "wait_for_response")
    }
}

/// A button of a dialog. A text is one too: a button that only closes the
/// dialog.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Button {
    label: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    tooltip: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    action: Option<Value>,
}

impl Button {
    /// A button that only closes the dialog.
    pub fn new(label: impl Into<Text>) -> Button {
        Button { label: label.into(), tooltip: None, width: None, action: None }
    }

    /// What is shown while the mouse is over it.
    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<Text>) -> Button {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// How wide it is, 1 to 1,024. Without it 150.
    #[must_use]
    pub fn width(mut self, width: u32) -> Button {
        self.width = Some(width);
        self
    }

    /// Sends the mod what the player filled in. It comes as
    /// [`DialogAnswered`](crate::event::DialogAnswered) with this `id`, which
    /// has only `a` to `z`, `0` to `9` and `_.-/`.
    #[must_use]
    pub fn answer(self, id: impl Into<String>) -> Button {
        self.answer_with(id, json!({}))
    }

    /// Sends the mod what the player filled in, and the values of this
    /// object with it.
    ///
    /// ```
    /// use voxelcraft_mod::dialog::Button;
    /// use voxelcraft_mod::json;
    ///
    /// let buy = Button::new("Buy").answer_with("buy", json!({"item": "minecraft:cake"}));
    /// ```
    #[must_use]
    pub fn answer_with(self, id: impl Into<String>, values: impl Into<Value>) -> Button {
        let (id, values): (String, Value) = (id.into(), values.into());
        self.does(json!({"type": "dynamic/custom", "id": id, "additions": values}))
    }

    /// Runs a command as the player, who has to be allowed to use it, with
    /// what they filled in where it says `$(key)`.
    ///
    /// ```
    /// use voxelcraft_mod::dialog::Button;
    /// let teleport = Button::new("Go").command("teleport @s $(x) 100 $(z)");
    /// ```
    #[must_use]
    pub fn command(self, template: impl Into<String>) -> Button {
        self.does(json!({"type": "dynamic/run_command", "template": template.into()}))
    }

    /// Does something else, such as opening a page.
    #[must_use]
    pub fn action(self, action: Action) -> Button {
        self.does(action.under("type"))
    }

    fn does(mut self, action: Value) -> Button {
        self.action = Some(action);
        self
    }
}

impl<T: Into<Text>> From<T> for Button {
    fn from(label: T) -> Button {
        Button::new(label)
    }
}

/// Something to read or see in a dialog. A text and an [`Item`] are one.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    /// A text.
    PlainMessage(Message),
    /// An item.
    Item(Picture),
}

/// A text in a dialog. [`Dialog::body`] takes a plain [`Text`] too.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Message {
    contents: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
}

impl Message {
    /// This text.
    pub fn new(text: impl Into<Text>) -> Message {
        Message { contents: text.into(), width: None }
    }

    /// How wide a line gets, 1 to 1,024. Without it 200.
    #[must_use]
    pub fn width(mut self, width: u32) -> Message {
        self.width = Some(width);
        self
    }
}

/// An item in a dialog, with words beside it. [`Dialog::body`] takes a plain
/// [`Item`] too.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Picture {
    item: Item,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<Message>,
    show_decorations: bool,
    show_tooltip: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<u32>,
}

impl Picture {
    /// This item.
    pub fn new(item: Item) -> Picture {
        Picture { item, description: None, show_decorations: true, show_tooltip: true, width: None, height: None }
    }

    /// A text on its right.
    #[must_use]
    pub fn description(mut self, text: impl Into<Text>) -> Picture {
        self.description = Some(Message::new(text));
        self
    }

    /// Whether it has its count and how worn it is. Without this it has.
    #[must_use]
    pub fn decorations(mut self, show: bool) -> Picture {
        self.show_decorations = show;
        self
    }

    /// Whether the mouse over it shows what an item's slot does. Without this
    /// it does.
    #[must_use]
    pub fn tooltip(mut self, show: bool) -> Picture {
        self.show_tooltip = show;
        self
    }

    /// The room it gets, 1 to 256 each way. Without this 16 and 16.
    #[must_use]
    pub fn size(mut self, width: u32, height: u32) -> Picture {
        (self.width, self.height) = (Some(width), Some(height));
        self
    }
}

impl<T: Into<Text>> From<T> for Body {
    fn from(text: T) -> Body {
        Body::PlainMessage(Message::new(text))
    }
}

impl From<Message> for Body {
    fn from(message: Message) -> Body {
        Body::PlainMessage(message)
    }
}

impl From<Item> for Body {
    fn from(item: Item) -> Body {
        Body::Item(Picture::new(item))
    }
}

impl From<Picture> for Body {
    fn from(picture: Picture) -> Body {
        Body::Item(picture)
    }
}

/// Something to fill in. Each has a key, of letters, digits and `_`, under
/// which the answer has what was filled in.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Input {
    /// A line or more of text.
    Text(TextBox),
    /// Yes or no.
    Boolean(Checkbox),
    /// One of several.
    SingleOption(Choice),
    /// A number.
    NumberRange(Slider),
}

macro_rules! inputs {
    ($($kind:ident($input:ident),)*) => {$(
        impl From<$input> for Input {
            fn from(input: $input) -> Input {
                Input::$kind(input)
            }
        }
    )*};
}

inputs! {
    Text(TextBox),
    Boolean(Checkbox),
    SingleOption(Choice),
    NumberRange(Slider),
}

/// A box to type into. Its answer is a `String`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TextBox {
    key: String,
    label: Text,
    label_visible: bool,
    initial: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_length: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    multiline: Option<Lines>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Lines {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_lines: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<u32>,
}

impl TextBox {
    /// An empty box for a line of 32 characters.
    pub fn new(key: impl Into<String>, label: impl Into<Text>) -> TextBox {
        TextBox {
            key: key.into(),
            label: label.into(),
            label_visible: true,
            initial: String::new(),
            max_length: None,
            width: None,
            multiline: None,
        }
    }

    /// What is in it at first.
    #[must_use]
    pub fn initial(mut self, text: impl Into<String>) -> TextBox {
        self.initial = text.into();
        self
    }

    /// How many characters it takes.
    #[must_use]
    pub fn max_length(mut self, characters: u32) -> TextBox {
        self.max_length = Some(characters);
        self
    }

    /// Takes several lines: as many as given or as fit its length, in a box
    /// of this height, 1 to 512, or one that fits the lines.
    #[must_use]
    pub fn multiline(mut self, lines: impl Into<Option<u32>>, height: impl Into<Option<u32>>) -> TextBox {
        self.multiline = Some(Lines { max_lines: lines.into(), height: height.into() });
        self
    }

    /// Whether its label is over it. Without this it is.
    #[must_use]
    pub fn label_visible(mut self, show: bool) -> TextBox {
        self.label_visible = show;
        self
    }

    /// How wide it is, 1 to 1,024. Without it 200.
    #[must_use]
    pub fn width(mut self, width: u32) -> TextBox {
        self.width = Some(width);
        self
    }
}

/// A box to tick. Its answer is a `bool`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Checkbox {
    key: String,
    label: Text,
    initial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_true: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on_false: Option<String>,
}

impl Checkbox {
    /// A box without a tick.
    pub fn new(key: impl Into<String>, label: impl Into<Text>) -> Checkbox {
        Checkbox { key: key.into(), label: label.into(), initial: false, on_true: None, on_false: None }
    }

    /// Has a tick at first.
    #[must_use]
    pub fn ticked(mut self) -> Checkbox {
        self.initial = true;
        self
    }

    /// What a [`Button::command`] gets for it, in place of `true` and
    /// `false`.
    #[must_use]
    pub fn values(mut self, ticked: impl Into<String>, empty: impl Into<String>) -> Checkbox {
        (self.on_true, self.on_false) = (Some(ticked.into()), Some(empty.into()));
        self
    }
}

/// A button that goes through several options. Its answer is the `String`
/// that is the option's id.
///
/// ```
/// use voxelcraft_mod::dialog::Choice;
///
/// let size = Choice::new("size", "Size").option("s", "Small").option("l", "Large").initial("l");
/// ```
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    key: String,
    label: Text,
    label_visible: bool,
    options: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Entry {
    id: String,
    display: Text,
    initial: bool,
}

impl Choice {
    /// No options yet. It needs at least one.
    pub fn new(key: impl Into<String>, label: impl Into<Text>) -> Choice {
        Choice { key: key.into(), label: label.into(), label_visible: true, options: Vec::new(), width: None }
    }

    /// Adds an option.
    #[must_use]
    pub fn option(mut self, id: impl Into<String>, display: impl Into<Text>) -> Choice {
        self.options.push(Entry { id: id.into(), display: display.into(), initial: false });
        self
    }

    /// Which of the options added so far is there at first. Without it the
    /// first is.
    #[must_use]
    pub fn initial(mut self, id: &str) -> Choice {
        for option in &mut self.options {
            option.initial = option.id == id;
        }
        self
    }

    /// Whether its label is on it, in front of the option. Without this it
    /// is.
    #[must_use]
    pub fn label_visible(mut self, show: bool) -> Choice {
        self.label_visible = show;
        self
    }

    /// How wide it is, 1 to 1,024. Without it 200.
    #[must_use]
    pub fn width(mut self, width: u32) -> Choice {
        self.width = Some(width);
        self
    }
}

/// A number to pick by sliding. Its answer is an `f32`, or a whole number if
/// its [`step`](Slider::step) only allows those.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Slider {
    key: String,
    label: Text,
    start: f64,
    end: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    initial: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
}

impl Slider {
    /// Any number in this range, also a broken one.
    pub fn new(key: impl Into<String>, label: impl Into<Text>, range: RangeInclusive<impl Into<f64>>) -> Slider {
        let (start, end) = range.into_inner();
        Slider {
            key: key.into(),
            label: label.into(),
            start: start.into(),
            end: end.into(),
            initial: None,
            step: None,
            label_format: None,
            width: None,
        }
    }

    /// Only every so many, such as 1 for whole numbers.
    #[must_use]
    pub fn step(mut self, step: impl Into<f64>) -> Slider {
        self.step = Some(step.into());
        self
    }

    /// Where it is at first. Without it in the middle.
    #[must_use]
    pub fn initial(mut self, value: impl Into<f64>) -> Slider {
        self.initial = Some(value.into());
        self
    }

    /// How the label and the number are written: a translation with two
    /// places, or its key. Without it `Label: 5`.
    #[must_use]
    pub fn label_format(mut self, format: impl Into<String>) -> Slider {
        self.label_format = Some(format.into());
        self
    }

    /// How wide it is, 1 to 1,024. Without it 200.
    #[must_use]
    pub fn width(mut self, width: u32) -> Slider {
        self.width = Some(width);
        self
    }
}

/// Shows a dialog to a player or a list of players, in place of one they
/// have open. Either all of them get it or it is an error. An agent has no
/// screen for it.
///
/// ```no_run
/// use voxelcraft_mod::dialog::{self, Dialog};
/// # fn f(player: voxelcraft_mod::Uuid) -> voxelcraft_mod::Result {
/// dialog::show(player, Dialog::notice("Rules", "I see").body("Don't open the gate at night."))?;
/// dialog::show(player, "my_pack:rules")?;
/// # Ok(()) }
/// ```
pub fn show(to: impl Players, dialog: impl Into<DialogRef>) -> Result<DialogId> {
    #[derive(Deserialize)]
    struct Shown {
        dialog: DialogId,
    }
    call_as("dialog.show", to.and(json!({"dialog": dialog.into()}))).map(|shown: Shown| shown.dialog)
}

/// Closes the mod's dialog for a player or a list of players, whichever it
/// is. Returns how many it was closed for. One who closed it already counts
/// too: their game doesn't say so.
pub fn close(who: impl Players) -> Result<usize> {
    call_as("dialog.close", who.and(json!({})))
}

/// Closes this dialog, if it is still the last one they were shown.
pub fn close_one(who: impl Players, dialog: DialogId) -> Result<usize> {
    call_as("dialog.close", who.and(json!({"dialog": dialog})))
}
