//! Text with colours, translations and things that happen when it is
//! clicked, for [`player`](crate::player), [`menu`](crate::menu),
//! [`dialog`](crate::dialog), [`hud`](crate::hud) and wherever else the game
//! shows words.
//!
//! What takes a [`Text`] takes a `&str` or a `String` too. The game has
//! letters of the Latin alphabet only; it draws any other as a box.
//!
//! ```
//! use voxelcraft_mod::json;
//! use voxelcraft_mod::text::{Action, Color, Text};
//!
//! let line = Text::new("The shop is ")
//!     .push(Text::new("open").color(Color::GREEN).bold())
//!     .hover("Until sunset")
//!     .click(Action::suggest_command("/shop"));
//! assert_eq!(line.words(), "The shop is open");
//! assert_eq!(json!(Text::new("plain")), json!("plain"));
//! ```

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::dialog::DialogRef;
use crate::{Item, Uuid};

/// A piece of text: words with their look, and more pieces after them.
///
/// It is one of Java's text components. `Text::from(json!({...}))` makes one
/// out of the JSON of `/tellraw`, for what has no function here, such as
/// `nbt`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Text(Value);

impl Text {
    /// These words, as they are.
    pub fn new(words: impl Into<String>) -> Text {
        Text(Value::String(words.into()))
    }

    /// The text the player's language and resource packs have for `key`,
    /// with `with` in its `%s` places.
    ///
    /// ```
    /// use voxelcraft_mod::text::Text;
    /// let title = Text::translate("options.generic_value", ["Price".into(), Text::new("5").bold()]);
    /// ```
    pub fn translate(key: impl Into<String>, with: impl IntoIterator<Item = Text>) -> Text {
        let with: Vec<Text> = with.into_iter().collect();
        let mut out = Map::from_iter([("translate".to_owned(), Value::String(key.into()))]);
        if !with.is_empty() {
            out.insert("with".into(), json!(with));
        }
        Text(Value::Object(out))
    }

    /// The name of the key a player has bound to `key`: one of the game's,
    /// such as `key.jump`, or a mod's own as `<mod id>:<key id>`. In a HUD it
    /// is the player's own; server code only knows the usual ones.
    pub fn keybind(key: impl Into<String>) -> Text {
        Text(json!({"keybind": key.into()}))
    }

    /// A score. `name` is whose: a player's name, or `*` for whoever reads
    /// it. Server code only.
    pub fn score(name: impl Into<String>, objective: impl Into<String>) -> Text {
        Text(json!({"score": {"name": name.into(), "objective": objective.into()}}))
    }

    /// The names of the entities a selector such as `@a` finds. Server code
    /// only.
    pub fn selector(selector: impl Into<String>) -> Text {
        Text(json!({"selector": selector.into()}))
    }

    /// Its first piece, with the others after it.
    fn piece(self) -> Map<String, Value> {
        match self.0 {
            Value::Object(piece) => piece,
            Value::Array(pieces) => {
                let mut pieces = pieces.into_iter().map(Text);
                let first = pieces.next().unwrap_or_default();
                pieces.fold(first, Text::push).piece()
            }
            Value::String(words) => Map::from_iter([("text".to_owned(), words.into())]),
            number => Map::from_iter([("text".to_owned(), number.to_string().into())]),
        }
    }

    fn set(self, key: &str, value: Value) -> Text {
        let mut piece = self.piece();
        piece.insert(key.to_owned(), value);
        Text(Value::Object(piece))
    }

    /// In this colour.
    #[must_use]
    pub fn color(self, color: Color) -> Text {
        // Text has no opacity of its own.
        self.set("color", json!(Color(color.0 | 0xFF00_0000)))
    }

    /// Bold.
    #[must_use]
    pub fn bold(self) -> Text {
        self.set("bold", true.into())
    }

    /// Italic.
    #[must_use]
    pub fn italic(self) -> Text {
        self.set("italic", true.into())
    }

    /// Underlined.
    #[must_use]
    pub fn underlined(self) -> Text {
        self.set("underlined", true.into())
    }

    /// Struck through.
    #[must_use]
    pub fn strikethrough(self) -> Text {
        self.set("strikethrough", true.into())
    }

    /// Letters that change all the time.
    #[must_use]
    pub fn obfuscated(self) -> Text {
        self.set("obfuscated", true.into())
    }

    /// Neither bold nor italic nor any other of these, also where the text
    /// it is part of is.
    #[must_use]
    pub fn plain(self) -> Text {
        ["bold", "italic", "underlined", "strikethrough", "obfuscated"]
            .into_iter()
            .fold(self, |text, format| text.set(format, false.into()))
    }

    /// What a click on it does, in chat and in a dialog's message.
    #[must_use]
    pub fn click(self, action: Action) -> Text {
        self.set("click_event", action.under("action"))
    }

    /// What is shown while the mouse is over it: a text or an [`Item`].
    #[must_use]
    pub fn hover(self, hover: impl Into<Hover>) -> Text {
        self.set("hover_event", json!(hover.into()))
    }

    /// The same text with another after it, which has this one's look where
    /// it has none of its own.
    #[must_use]
    pub fn push(self, more: impl Into<Text>) -> Text {
        let mut piece = self.piece();
        let mut pieces = match piece.remove("extra") {
            Some(Value::Array(pieces)) => pieces,
            one => Vec::from_iter(one),
        };
        pieces.push(more.into().0);
        piece.insert("extra".into(), Value::Array(pieces));
        Text(Value::Object(piece))
    }

    /// The words alone, for the log or to compare. What only the game can
    /// fill in, such as a translation, is left out.
    pub fn words(&self) -> String {
        fn collect(v: &Value, out: &mut String) {
            match v {
                Value::String(words) => out.push_str(words),
                Value::Array(pieces) => pieces.iter().for_each(|v| collect(v, out)),
                Value::Object(piece) => {
                    for key in ["text", "extra"] {
                        piece.get(key).into_iter().for_each(|v| collect(v, out));
                    }
                }
                _ => {}
            }
        }
        let mut out = String::new();
        collect(&self.0, &mut out);
        out
    }
}

impl Default for Text {
    /// No words.
    fn default() -> Text {
        Text::new("")
    }
}

impl From<&str> for Text {
    fn from(words: &str) -> Text {
        Text::new(words)
    }
}

impl From<String> for Text {
    fn from(words: String) -> Text {
        Text::new(words)
    }
}

impl From<&String> for Text {
    fn from(words: &String) -> Text {
        Text::new(words)
    }
}

impl From<Value> for Text {
    /// One of Java's text components as JSON.
    fn from(component: Value) -> Text {
        Text(component)
    }
}

impl From<Text> for Value {
    fn from(text: Text) -> Value {
        text.0
    }
}

/// A colour, with an opacity where it is for the [`hud`](crate::hud).
///
/// ```
/// use voxelcraft_mod::json;
/// use voxelcraft_mod::text::Color;
///
/// assert_eq!(json!(Color::GOLD), json!("#FFAA00"));
/// assert_eq!(json!(Color::rgb(0x3366FF)), json!("#3366FF"));
/// assert_eq!(json!(Color::BLACK.opacity(0.5)), json!("#80000000"));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color(u32);

macro_rules! colors {
    ($($(#[$doc:meta])* $name:ident $rgb:literal)*) => {
        /// Java's sixteen.
        impl Color {
            $($(#[$doc])* pub const $name: Color = Color::rgb($rgb);)*
        }
    };
}

colors! {
    /// `black`
    BLACK 0x000000
    /// `dark_blue`
    DARK_BLUE 0x0000AA
    /// `dark_green`
    DARK_GREEN 0x00AA00
    /// `dark_aqua`
    DARK_AQUA 0x00AAAA
    /// `dark_red`
    DARK_RED 0xAA0000
    /// `dark_purple`
    DARK_PURPLE 0xAA00AA
    /// `gold`
    GOLD 0xFFAA00
    /// `gray`
    GRAY 0xAAAAAA
    /// `dark_gray`
    DARK_GRAY 0x555555
    /// `blue`
    BLUE 0x5555FF
    /// `green`
    GREEN 0x55FF55
    /// `aqua`
    AQUA 0x55FFFF
    /// `red`
    RED 0xFF5555
    /// `light_purple`
    LIGHT_PURPLE 0xFF55FF
    /// `yellow`
    YELLOW 0xFFFF55
    /// `white`
    WHITE 0xFFFFFF
}

impl Color {
    /// The colour `0xRRGGBB`.
    pub const fn rgb(rgb: u32) -> Color {
        Color(0xFF00_0000 | rgb)
    }

    /// The same colour, from 0 for one that can't be seen to 1. Only a HUD
    /// has colours one can see through.
    #[must_use]
    pub const fn opacity(self, opacity: f64) -> Color {
        // Rounded, and what is outside becomes 0 or 255.
        let alpha = (opacity * 255.0 + 0.5) as u8;
        Color(self.0 & 0x00FF_FFFF | (alpha as u32) << 24)
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 >> 24 {
            0xFF => s.collect_str(&format_args!("#{:06X}", self.0 & 0x00FF_FFFF)),
            _ => s.collect_str(&format_args!("#{:08X}", self.0)),
        }
    }
}

/// What a click on a [`Text`] or on a dialog's
/// [`Button`](crate::dialog::Button) does.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    kind: &'static str,
    fields: Map<String, Value>,
}

impl Action {
    pub(crate) fn new(kind: &'static str, key: &str, value: impl Into<Value>) -> Action {
        Action { kind, fields: Map::from_iter([(key.to_owned(), value.into())]) }
    }

    /// Opens a page, after the game asked the player. `http` and `https`
    /// only.
    pub fn open_url(url: impl Into<String>) -> Action {
        Action::new("open_url", "url", url.into())
    }

    /// Runs a command as the player, who has to be allowed to use it.
    pub fn run_command(command: impl Into<String>) -> Action {
        Action::new("run_command", "command", command.into())
    }

    /// Puts a line into the player's chat box.
    pub fn suggest_command(line: impl Into<String>) -> Action {
        Action::new("suggest_command", "command", line.into())
    }

    /// Copies something to the clipboard.
    pub fn copy(text: impl Into<String>) -> Action {
        Action::new("copy_to_clipboard", "value", text.into())
    }

    /// Turns to a page of the book the text is in, from 1.
    pub fn change_page(page: u32) -> Action {
        Action::new("change_page", "page", page)
    }

    /// Opens a dialog, or one from a data pack by its id.
    pub fn show_dialog(dialog: impl Into<DialogRef>) -> Action {
        Action::new("show_dialog", "dialog", json!(dialog.into()))
    }

    /// Answers the mod's dialog this is in, with `payload` as it is
    /// (`Value::Null` for none). It comes as
    /// [`DialogAnswered`](crate::event::DialogAnswered). A button that should
    /// send what the player typed has
    /// [`Button::answer`](crate::dialog::Button::answer) for it. In chat this
    /// does nothing: no mod is told.
    pub fn answer(id: impl Into<String>, payload: impl Into<Value>) -> Action {
        let mut action = Action::new("custom", "id", id.into());
        match payload.into() {
            Value::Null => {}
            payload => _ = action.fields.insert("payload".into(), payload),
        }
        action
    }

    /// Its JSON. A text's click has its kind under `action` and a dialog's
    /// button under `type`.
    pub(crate) fn under(self, key: &str) -> Value {
        let mut out = self.fields;
        out.insert(key.to_owned(), self.kind.into());
        Value::Object(out)
    }
}

/// What a [`Text`] shows under the mouse.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Hover {
    /// A text.
    ShowText {
        /// The text.
        value: Text,
    },
    /// What an item's slot shows.
    ShowItem(Item),
    /// An entity's name, kind and UUID, for players who have advanced
    /// tooltips on.
    ShowEntity {
        /// Its type, such as `minecraft:pig`.
        id: String,
        /// The entity.
        uuid: Uuid,
        /// Its name.
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<Text>,
    },
}

impl From<Text> for Hover {
    fn from(text: Text) -> Hover {
        Hover::ShowText { value: text }
    }
}

impl From<&str> for Hover {
    fn from(text: &str) -> Hover {
        Text::new(text).into()
    }
}

impl From<String> for Hover {
    fn from(text: String) -> Hover {
        Text::new(text).into()
    }
}

impl From<Item> for Hover {
    fn from(item: Item) -> Hover {
        Hover::ShowItem(item)
    }
}

/// The words on an item.
impl Item {
    /// The same item with a name of its own. It is upright unless the text
    /// says otherwise, not italic as a name from an anvil.
    ///
    /// ```
    /// use voxelcraft_mod::Item;
    /// use voxelcraft_mod::text::{Color, Text};
    ///
    /// let buy = Item::new("minecraft:emerald").named(Text::new("Buy").color(Color::GREEN)).lore(["Costs 5"]);
    /// ```
    #[must_use]
    pub fn named(self, name: impl Into<Text>) -> Item {
        self.with("minecraft:custom_name", own_look(name.into(), None))
    }

    /// The same item with these lines under its name, upright and gray
    /// unless they say otherwise.
    #[must_use]
    pub fn lore(self, lines: impl IntoIterator<Item = impl Into<Text>>) -> Item {
        let lines: Vec<Text> = lines.into_iter().map(|line| own_look(line.into(), Some(Color::GRAY))).collect();
        self.with("minecraft:lore", json!(lines))
    }
}

/// Apply defaults to the root. For a list that's the first piece, with
/// the others appended to its existing `extra` (Java's `createFromList`).
fn own_look(text: Text, color: Option<Color>) -> Text {
    let mut piece = text.piece();
    piece.entry("italic").or_insert(false.into());
    if let Some(color) = color {
        piece.entry("color").or_insert_with(|| json!(color));
    }
    Text(Value::Object(piece))
}
