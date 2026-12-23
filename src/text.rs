//! v1.8 Track 5 (DEF-03): styled text, the game's one form of Java 26.3's
//! text components once they are resolved for a reader (`Component`,
//! `Style`, `TextColor`, `ClickEvent`, `HoverEvent`, `FormattedText`).
//!
//! A [`Text`] is its plain string and the styles of its runs. Text with no
//! style has no runs and costs what a `String` does, and a `Text` reads as
//! its plain string (`Deref<Target = str>`), so code that only wants the
//! words needs no change. Styles keep Java's "unset" (`None`) apart from
//! "off", so a parent style still applies under a child's
//! ([`Style::apply_to`], `Style.applyTo`).
//!
//! Legacy `§` codes become the same styles when a string turns into a
//! `Text` (`StringDecomposer.iterateFormatted`). Measuring and wrapping
//! follow Java's `StringSplitter` ([`width`], [`wrap`]); `render::ui`
//! draws the result. [`to_json`] writes Java's component JSON, which
//! [`from_json`] and `commands::text` read back, so saves and LAN packets
//! carry the same form.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::font;

/// `TextColor`'s named colours, in `ChatFormatting`'s order (codes `0` to `f`).
pub const NAMED_COLORS: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("dark_blue", 0x0000AA),
    ("dark_green", 0x00AA00),
    ("dark_aqua", 0x00AAAA),
    ("dark_red", 0xAA0000),
    ("dark_purple", 0xAA00AA),
    ("gold", 0xFFAA00),
    ("gray", 0xAAAAAA),
    ("dark_gray", 0x555555),
    ("blue", 0x5555FF),
    ("green", 0x55FF55),
    ("aqua", 0x55FFFF),
    ("red", 0xFF5555),
    ("light_purple", 0xFF55FF),
    ("yellow", 0xFFFF55),
    ("white", 0xFFFFFF),
];

pub const BLACK: u32 = 0x000000;
pub const DARK_GREEN: u32 = 0x00AA00;
pub const DARK_AQUA: u32 = 0x00AAAA;
pub const DARK_PURPLE: u32 = 0xAA00AA;
pub const GOLD: u32 = 0xFFAA00;
pub const GRAY: u32 = 0xAAAAAA;
pub const DARK_GRAY: u32 = 0x555555;
pub const BLUE: u32 = 0x5555FF;
pub const GREEN: u32 = 0x55FF55;
pub const AQUA: u32 = 0x55FFFF;
pub const RED: u32 = 0xFF5555;
pub const LIGHT_PURPLE: u32 = 0xFF55FF;
pub const YELLOW: u32 = 0xFFFF55;
pub const WHITE: u32 = 0xFFFFFF;

/// `TextColor.parseColor`: a `ChatFormatting` colour name or `#RRGGBB`
/// (Java's `Integer.parseInt(…, 16)`: one to eight hex digits, an optional
/// sign, at most `FFFFFF`).
pub fn parse_color(text: &str) -> Result<u32, String> {
    if let Some(hex) = text.strip_prefix('#') {
        let digits = hex.strip_prefix('+').unwrap_or(hex);
        let value = if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            None
        } else {
            u32::from_str_radix(digits, 16).ok().filter(|v| *v <= 0x7FFF_FFFF)
        };
        return match value {
            Some(v) if v <= 0xFF_FFFF => Ok(v),
            Some(_) => Err(format!("Color value out of range: {text}")),
            None => Err(format!("Invalid color value: {text}")),
        };
    }
    NAMED_COLORS.iter().find(|(n, _)| *n == text).map(|(_, c)| *c).ok_or_else(|| format!("Invalid color name: {text}"))
}

/// `TextColor.serialize`: the name of a named colour, else `#RRGGBB`.
pub fn color_name(rgb: u32) -> String {
    match NAMED_COLORS.iter().find(|(_, c)| *c == rgb) {
        Some((name, _)) => (*name).to_string(),
        None => format!("#{rgb:06X}"),
    }
}

/// `ChatFormatting.getByCode` for the sixteen colours.
pub fn legacy_color(code: char) -> Option<u32> {
    let i = code.to_ascii_lowercase().to_digit(16)?;
    Some(NAMED_COLORS[i as usize].1)
}

/// `ClickEvent`. `open_file` is never read (`isAllowedFromServer` is false).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClickEvent {
    OpenUrl(String),
    RunCommand(String),
    SuggestCommand(String),
    ChangePage(u32),
    CopyToClipboard(String),
    /// A dialog's id, or its definition as JSON text.
    ShowDialog(String),
    /// `custom`: the id and its payload as SNBT, if any.
    Custom(String, Option<String>),
    /// v1.14 Track 9: `open_file`, for the game's own lines about files it
    /// wrote. As in Java it is never read from text (`allowFromServer`), so
    /// no pack, command or host can make one.
    OpenFile(std::path::PathBuf),
}

impl ClickEvent {
    pub fn action(&self) -> &'static str {
        match self {
            Self::OpenUrl(_) => "open_url",
            Self::RunCommand(_) => "run_command",
            Self::SuggestCommand(_) => "suggest_command",
            Self::ChangePage(_) => "change_page",
            Self::CopyToClipboard(_) => "copy_to_clipboard",
            Self::ShowDialog(_) => "show_dialog",
            Self::Custom(..) => "custom",
            Self::OpenFile(_) => "open_file",
        }
    }

    /// `ClickEvent.CODEC`'s form.
    pub fn to_json(&self) -> Value {
        match self {
            Self::OpenUrl(url) => json!({"action": "open_url", "url": url}),
            Self::RunCommand(c) => json!({"action": "run_command", "command": c}),
            Self::SuggestCommand(c) => json!({"action": "suggest_command", "command": c}),
            Self::ChangePage(p) => json!({"action": "change_page", "page": p}),
            Self::CopyToClipboard(v) => json!({"action": "copy_to_clipboard", "value": v}),
            Self::ShowDialog(d) => {
                let dialog = serde_json::from_str::<Value>(d).ok().filter(Value::is_object);
                json!({"action": "show_dialog", "dialog": dialog.unwrap_or_else(|| json!(d))})
            }
            Self::Custom(id, payload) => {
                let mut o = json!({"action": "custom", "id": id});
                if let Some(p) = payload {
                    o["payload"] = json!(p);
                }
                o
            }
            Self::OpenFile(path) => json!({"action": "open_file", "path": path.to_string_lossy()}),
        }
    }

    /// Reads `ClickEvent.CODEC`: the action and its own key, with Java's
    /// checks (`UNTRUSTED_URI`'s http and https, `CHAT_STRING`'s characters,
    /// a positive page).
    pub fn from_json(e: &Map<String, Value>) -> Result<Self, String> {
        let action = match e.get("action") {
            Some(Value::String(a)) => a.as_str(),
            Some(other) => return Err(format!("Not a string: {other}")),
            None => return Err("No key action in click_event".into()),
        };
        let text = |key: &str| match e.get(key) {
            Some(Value::String(s)) => Ok(s.clone()),
            Some(other) => Err(format!("Not a string: {other}")),
            None => Err(format!("No key {key} in click_event")),
        };
        let chat_string = |key: &str| {
            let s = text(key)?;
            if s.chars().all(allowed_chat_character) {
                Ok(s)
            } else {
                Err(format!("Disallowed chat character in: {s}"))
            }
        };
        Ok(match action {
            "open_url" => {
                let url = text("url")?;
                let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
                match scheme.as_deref() {
                    Some("http" | "https") => Self::OpenUrl(url),
                    Some(other) => return Err(format!("Unsupported scheme '{other}'")),
                    None => return Err(format!("Missing protocol in URI: {url}")),
                }
            }
            "open_file" => return Err("Click event type not allowed: OPEN_FILE".into()),
            "run_command" => Self::RunCommand(chat_string("command")?),
            "suggest_command" => Self::SuggestCommand(chat_string("command")?),
            "change_page" => match e.get("page").and_then(Value::as_i64) {
                Some(p) if p > 0 && p <= i64::from(i32::MAX) => Self::ChangePage(p as u32),
                Some(p) => return Err(format!("Value must be positive: {p}")),
                None => return Err("No key page in click_event".into()),
            },
            "copy_to_clipboard" => Self::CopyToClipboard(text("value")?),
            "show_dialog" => match e.get("dialog") {
                Some(Value::String(id)) => Self::ShowDialog(id.clone()),
                Some(v @ Value::Object(_)) => Self::ShowDialog(v.to_string()),
                Some(other) => return Err(format!("Not a dialog: {other}")),
                None => return Err("No key dialog in click_event".into()),
            },
            "custom" => {
                let payload = e.get("payload").map(|p| match p {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                });
                Self::Custom(text("id")?, payload)
            }
            other => return Err(format!("Unknown click action: {other}")),
        })
    }
}

/// `StringUtil.isAllowedChatCharacter`.
pub fn allowed_chat_character(c: char) -> bool {
    c != '§' && c >= ' ' && c != '\u{7f}'
}

/// `HoverEvent`, with its texts resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoverEvent {
    ShowText(Text),
    /// `ItemStackTemplate`: the item's id, its count and its components
    /// as JSON text.
    ShowItem {
        id: String,
        count: i32,
        components: Option<String>,
    },
    /// `EntityTooltipInfo`: the entity type's id, the UUID as Java prints
    /// it, and the entity's name.
    ShowEntity {
        kind: String,
        uuid: String,
        name: Option<Text>,
    },
}

impl HoverEvent {
    /// `HoverEvent.CODEC`'s form.
    pub fn to_json(&self) -> Value {
        match self {
            Self::ShowText(t) => json!({"action": "show_text", "value": to_json(t)}),
            Self::ShowItem { id, count, components } => {
                let mut o = json!({"action": "show_item", "id": id});
                if *count != 1 {
                    o["count"] = json!(count);
                }
                if let Some(c) = components.as_deref().and_then(|c| serde_json::from_str::<Value>(c).ok()) {
                    o["components"] = c;
                }
                o
            }
            Self::ShowEntity { kind, uuid, name } => {
                let mut o = json!({"action": "show_entity", "id": kind, "uuid": uuid});
                if let Some(n) = name {
                    o["name"] = to_json(n);
                }
                o
            }
        }
    }
}

/// `UUIDUtil.LENIENT_CODEC` as `UUID.toString` prints it: a string in that
/// form, or four ints.
pub fn uuid_text(v: &Value) -> Result<String, String> {
    match v {
        Value::String(s) => {
            let hex: String = s.chars().filter(|c| *c != '-').collect();
            let parts: Vec<&str> = s.split('-').collect();
            let shaped = parts.len() == 5 && parts.iter().all(|p| !p.is_empty());
            if !shaped || hex.len() > 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(format!("Invalid UUID {s}"));
            }
            let widths = [8, 4, 4, 4, 12];
            let padded: Vec<String> = parts
                .iter()
                .zip(widths)
                .map(|(p, w)| {
                    let n = u64::from_str_radix(p, 16).unwrap_or(0);
                    let full = format!("{n:016x}");
                    full[16 - w..].to_string()
                })
                .collect();
            Ok(padded.join("-"))
        }
        Value::Array(ints) if ints.len() == 4 => {
            let mut words = [0u32; 4];
            for (w, i) in words.iter_mut().zip(ints) {
                *w = i.as_i64().ok_or("Not an int array")? as i32 as u32;
            }
            Ok(format!(
                "{:08x}-{:04x}-{:04x}-{:04x}-{:04x}{:08x}",
                words[0],
                words[1] >> 16,
                words[1] & 0xFFFF,
                words[2] >> 16,
                words[2] & 0xFFFF,
                words[3]
            ))
        }
        other => Err(format!("Invalid UUID {other}")),
    }
}

/// Java's `Style`: every part is unset (`None`) until a component or a
/// legacy code sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// `0xRRGGBB`.
    pub color: Option<u32>,
    /// `0xAARRGGBB`; 0 draws no shadow (`Style.NO_SHADOW`).
    pub shadow_color: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underlined: Option<bool>,
    pub strikethrough: Option<bool>,
    pub obfuscated: Option<bool>,
    pub click: Option<Arc<ClickEvent>>,
    pub hover: Option<Arc<HoverEvent>>,
    pub insertion: Option<Arc<str>>,
    /// The font's id. The game draws every font with its own.
    pub font: Option<Arc<str>>,
}

/// `Style.EMPTY`.
pub static EMPTY: Style = Style {
    color: None,
    shadow_color: None,
    bold: None,
    italic: None,
    underlined: None,
    strikethrough: None,
    obfuscated: None,
    click: None,
    hover: None,
    insertion: None,
    font: None,
};

/// Java's legacy formats that aren't colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Obfuscated,
    Bold,
    Strikethrough,
    Underline,
    Italic,
}

impl Style {
    pub fn color(rgb: u32) -> Self {
        Self { color: Some(rgb), ..Self::default() }
    }

    pub fn italic() -> Self {
        Self { italic: Some(true), ..Self::default() }
    }

    pub fn with_color(mut self, rgb: u32) -> Self {
        self.color = Some(rgb);
        self
    }

    pub fn with_bold(mut self, on: bool) -> Self {
        self.bold = Some(on);
        self
    }

    pub fn with_italic(mut self, on: bool) -> Self {
        self.italic = Some(on);
        self
    }

    pub fn with_underlined(mut self, on: bool) -> Self {
        self.underlined = Some(on);
        self
    }

    pub fn with_click(mut self, click: ClickEvent) -> Self {
        self.click = Some(Arc::new(click));
        self
    }

    pub fn with_hover(mut self, hover: HoverEvent) -> Self {
        self.hover = Some(Arc::new(hover));
        self
    }

    pub fn with_insertion(mut self, text: &str) -> Self {
        self.insertion = Some(Arc::from(text));
        self
    }

    pub fn is_empty(&self) -> bool {
        *self == EMPTY
    }

    pub fn is_bold(&self) -> bool {
        self.bold == Some(true)
    }

    pub fn is_italic(&self) -> bool {
        self.italic == Some(true)
    }

    pub fn is_underlined(&self) -> bool {
        self.underlined == Some(true)
    }

    pub fn is_strikethrough(&self) -> bool {
        self.strikethrough == Some(true)
    }

    pub fn is_obfuscated(&self) -> bool {
        self.obfuscated == Some(true)
    }

    /// Whether drawing with this style differs from drawing with none
    /// (events and insertions don't show).
    pub fn draws_plain(&self) -> bool {
        self.color.is_none()
            && self.shadow_color.is_none()
            && !self.is_bold()
            && !self.is_italic()
            && !self.is_underlined()
            && !self.is_strikethrough()
            && !self.is_obfuscated()
    }

    /// `Style.applyTo`: this style over `parent`, whose parts show where
    /// this one's are unset.
    pub fn apply_to(&self, parent: &Style) -> Style {
        if self.is_empty() {
            return parent.clone();
        }
        if parent.is_empty() {
            return self.clone();
        }
        Style {
            color: self.color.or(parent.color),
            shadow_color: self.shadow_color.or(parent.shadow_color),
            bold: self.bold.or(parent.bold),
            italic: self.italic.or(parent.italic),
            underlined: self.underlined.or(parent.underlined),
            strikethrough: self.strikethrough.or(parent.strikethrough),
            obfuscated: self.obfuscated.or(parent.obfuscated),
            click: self.click.clone().or_else(|| parent.click.clone()),
            hover: self.hover.clone().or_else(|| parent.hover.clone()),
            insertion: self.insertion.clone().or_else(|| parent.insertion.clone()),
            font: self.font.clone().or_else(|| parent.font.clone()),
        }
    }

    /// `Style.applyLegacyFormat` for a colour code: the colour, and every
    /// format off.
    pub fn legacy_color(&self, rgb: u32) -> Style {
        Style {
            color: Some(rgb),
            bold: Some(false),
            italic: Some(false),
            underlined: Some(false),
            strikethrough: Some(false),
            obfuscated: Some(false),
            ..self.clone()
        }
    }

    /// `Style.applyFormat` and `applyLegacyFormat` for a format code.
    pub fn with_format(&self, format: Format) -> Style {
        let mut s = self.clone();
        match format {
            Format::Obfuscated => s.obfuscated = Some(true),
            Format::Bold => s.bold = Some(true),
            Format::Strikethrough => s.strikethrough = Some(true),
            Format::Underline => s.underlined = Some(true),
            Format::Italic => s.italic = Some(true),
        }
        s
    }

    /// `Style.Serializer.MAP_CODEC`'s keys, added to `o`.
    pub fn write_json(&self, o: &mut Map<String, Value>) {
        if let Some(c) = self.color {
            o.insert("color".into(), json!(color_name(c)));
        }
        if let Some(c) = self.shadow_color {
            o.insert("shadow_color".into(), json!(c as i32));
        }
        for (key, value) in [
            ("bold", self.bold),
            ("italic", self.italic),
            ("underlined", self.underlined),
            ("strikethrough", self.strikethrough),
            ("obfuscated", self.obfuscated),
        ] {
            if let Some(v) = value {
                o.insert(key.into(), json!(v));
            }
        }
        if let Some(c) = &self.click {
            o.insert("click_event".into(), c.to_json());
        }
        if let Some(h) = &self.hover {
            o.insert("hover_event".into(), h.to_json());
        }
        if let Some(i) = &self.insertion {
            o.insert("insertion".into(), json!(&**i));
        }
        if let Some(f) = &self.font {
            o.insert("font".into(), json!(&**f));
        }
    }
}

/// `ExtraCodecs.ARGB_COLOR_CODEC`: an int, or four floats (red, green,
/// blue, alpha).
pub fn argb(v: &Value) -> Result<u32, String> {
    match v {
        Value::Number(n) => match n.as_i64() {
            Some(i) if i >= i64::from(i32::MIN) && i <= i64::from(u32::MAX) => Ok(i as u32),
            _ => Err(format!("Not an int: {n}")),
        },
        Value::Array(parts) if parts.len() == 4 => {
            let mut c = [0u32; 4];
            for (c, p) in c.iter_mut().zip(parts) {
                let f = p.as_f64().ok_or_else(|| format!("Not a number: {p}"))? as f32;
                // `ARGB.as8BitChannel`: `Mth.floor(value * 255)`.
                *c = ((f * 255.0).floor() as i32 & 0xFF) as u32;
            }
            Ok(c[3] << 24 | c[0] << 16 | c[1] << 8 | c[2])
        }
        other => Err(format!("Not a colour: {other}")),
    }
}

/// One run of a [`Text`]: where it ends in the plain string, and its style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Byte offset one past the run's last character.
    pub end: usize,
    pub style: Style,
    /// A `keybind` component: the run's text is the key's name
    /// (`key.jump`) until [`Text::with_keys`] puts the reader's own key in.
    pub keybind: bool,
    /// The style the run had before a legacy `§` code changed it, which
    /// the chat shows instead with Chat Colors off (`ComponentRenderUtils
    /// .stripColor`).
    pub legacy: Option<Arc<Style>>,
}

/// Styled text: a plain string and the styles of its runs. No runs means
/// no style.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    plain: String,
    runs: Vec<Run>,
}

impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.plain
    }
}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.plain)
    }
}

impl AsRef<str> for Text {
    fn as_ref(&self) -> &str {
        &self.plain
    }
}

impl From<String> for Text {
    fn from(s: String) -> Self {
        if s.contains('§') { Text::legacy(&s) } else { Text { plain: s, runs: Vec::new() } }
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        if s.contains('§') { Text::legacy(s) } else { Text { plain: s.to_string(), runs: Vec::new() } }
    }
}

impl From<&String> for Text {
    fn from(s: &String) -> Self {
        Text::from(s.as_str())
    }
}

impl From<&Text> for Text {
    fn from(t: &Text) -> Self {
        t.clone()
    }
}

impl From<Text> for String {
    fn from(t: Text) -> String {
        t.plain
    }
}

impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool {
        self.plain == other
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        self.plain == *other
    }
}

impl PartialEq<String> for Text {
    fn eq(&self, other: &String) -> bool {
        self.plain == *other
    }
}

/// One stretch of a [`Text`] with one style.
#[derive(Clone, Copy, Debug)]
pub struct Span<'a> {
    pub text: &'a str,
    pub style: &'a Style,
    pub keybind: bool,
    /// [`Run::legacy`].
    pub legacy: Option<&'a Arc<Style>>,
    /// Where the span starts in the plain string.
    pub start: usize,
}

impl Text {
    pub const fn new() -> Self {
        Text { plain: String::new(), runs: Vec::new() }
    }

    /// Text with no style and no reading of `§` codes.
    pub fn plain(s: impl Into<String>) -> Self {
        Text { plain: s.into(), runs: Vec::new() }
    }

    /// `s` in one style. `§` codes in it apply over the style.
    pub fn styled(s: &str, style: Style) -> Self {
        let mut t = Text::new();
        t.push(s, &style);
        t
    }

    /// `s` in one colour.
    pub fn colored(s: &str, rgb: u32) -> Self {
        Text::styled(s, Style::color(rgb))
    }

    /// A string with legacy `§` codes (`StringDecomposer.iterateFormatted`
    /// from `Style.EMPTY`).
    pub fn legacy(s: &str) -> Self {
        let mut t = Text::new();
        t.push(s, &EMPTY);
        t
    }

    /// A `keybind` component's run.
    pub fn keybind(key: &str, style: &Style) -> Self {
        let mut t = Text::new();
        t.push_run(key, style, true);
        t
    }

    pub fn as_str(&self) -> &str {
        &self.plain
    }

    pub fn into_string(self) -> String {
        self.plain
    }

    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// Whether any run has a style or is a key bind.
    pub fn is_styled(&self) -> bool {
        !self.runs.is_empty()
    }

    /// Whether some run has a click event, a hover event or an insertion.
    pub fn is_active(&self) -> bool {
        self.runs.iter().any(|r| r.style.click.is_some() || r.style.hover.is_some() || r.style.insertion.is_some())
    }

    pub fn has_keybinds(&self) -> bool {
        self.runs.iter().any(|r| r.keybind)
    }

    /// The text's stretches of one style, in order.
    pub fn spans(&self) -> impl Iterator<Item = Span<'_>> {
        let whole = self.runs.is_empty().then_some(Span {
            text: &self.plain,
            style: &EMPTY,
            keybind: false,
            legacy: None,
            start: 0,
        });
        let mut start = 0;
        let runs = self.runs.iter().map(move |r| {
            let span = Span {
                text: &self.plain[start..r.end],
                style: &r.style,
                keybind: r.keybind,
                legacy: r.legacy.as_ref(),
                start,
            };
            start = r.end;
            span
        });
        whole.into_iter().filter(|s| !s.text.is_empty()).chain(runs)
    }

    /// The style of the character at byte `index` of the plain string.
    pub fn style_at(&self, index: usize) -> &Style {
        self.runs.iter().find(|r| index < r.end).map_or(&EMPTY, |r| &r.style)
    }

    /// Adds `s` in `style`, reading legacy `§` codes: a colour code sets
    /// the colour and turns every format off, a format code turns its
    /// format on, `§r` goes back to `style`, and any other code is dropped
    /// with its `§` (`iterateFormatted`).
    pub fn push(&mut self, s: &str, style: &Style) {
        if !s.contains('§') {
            self.push_run(s, style, false);
            return;
        }
        let base = Arc::new(style.clone());
        let mut current = std::borrow::Cow::Borrowed(style);
        let mut rest = s;
        while let Some(at) = rest.find('§') {
            let legacy = matches!(current, std::borrow::Cow::Owned(_)).then(|| base.clone());
            self.push_full(&rest[..at], &current, false, legacy);
            let mut after = rest[at + '§'.len_utf8()..].chars();
            let Some(code) = after.next() else {
                // A lone `§` at the end ends the text.
                return;
            };
            rest = after.as_str();
            let format = match code.to_ascii_lowercase() {
                'k' => Some(Format::Obfuscated),
                'l' => Some(Format::Bold),
                'm' => Some(Format::Strikethrough),
                'n' => Some(Format::Underline),
                'o' => Some(Format::Italic),
                _ => None,
            };
            if let Some(f) = format {
                current = std::borrow::Cow::Owned(current.with_format(f));
            } else if code.eq_ignore_ascii_case(&'r') {
                current = std::borrow::Cow::Borrowed(style);
            } else if let Some(rgb) = legacy_color(code) {
                current = std::borrow::Cow::Owned(current.legacy_color(rgb));
            }
        }
        let legacy = matches!(current, std::borrow::Cow::Owned(_)).then(|| base.clone());
        self.push_full(rest, &current, false, legacy);
    }

    /// Adds another text after this one, with its own styles.
    pub fn append(&mut self, other: &Text) {
        for span in other.spans() {
            self.push_full(span.text, span.style, span.keybind, span.legacy.cloned());
        }
    }

    /// Adds `other` with `parent` under its styles (a child component of a
    /// styled parent).
    pub fn append_under(&mut self, other: &Text, parent: &Style) {
        for span in other.spans() {
            let style = span.style.apply_to(parent);
            let legacy = span.legacy.map(|base| Arc::new(base.apply_to(parent)));
            self.push_full(span.text, &style, span.keybind, legacy);
        }
    }

    fn push_run(&mut self, s: &str, style: &Style, keybind: bool) {
        self.push_full(s, style, keybind, None);
    }

    fn push_full(&mut self, s: &str, style: &Style, keybind: bool, legacy: Option<Arc<Style>>) {
        if s.is_empty() {
            return;
        }
        let plain_run = style.is_empty() && !keybind && legacy.is_none();
        if self.runs.is_empty() {
            if plain_run {
                self.plain.push_str(s);
                return;
            }
            if !self.plain.is_empty() {
                self.runs.push(Run { end: self.plain.len(), style: Style::default(), keybind: false, legacy: None });
            }
        }
        self.plain.push_str(s);
        match self.runs.last_mut() {
            // Key binds never join: each is one key.
            Some(last) if !keybind && !last.keybind && last.style == *style && last.legacy == legacy => {
                last.end = self.plain.len()
            }
            _ => self.runs.push(Run { end: self.plain.len(), style: style.clone(), keybind, legacy }),
        }
    }

    /// This text with `parent` under every style: what a component with
    /// that style shows with this text as its content (`Style.applyTo`).
    pub fn under(&self, parent: &Style) -> Text {
        if parent.is_empty() {
            return self.clone();
        }
        let mut out = Text::new();
        out.append_under(self, parent);
        out
    }

    /// This text in `rgb` wherever it has no colour of its own.
    pub fn in_color(&self, rgb: u32) -> Text {
        self.under(&Style::color(rgb))
    }

    /// The text with each key bind's name replaced by what `key` gives for
    /// it (`KeybindContents`: the reader's own key). Text without key
    /// binds is returned as it is.
    pub fn with_keys(&self, key: impl Fn(&str) -> String) -> std::borrow::Cow<'_, Text> {
        if !self.has_keybinds() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut out = Text::new();
        for span in self.spans() {
            if span.keybind {
                // Java nests the key's name as a component under the style.
                out.push(&key(span.text), span.style);
            } else {
                out.push_full(span.text, span.style, false, span.legacy.cloned());
            }
        }
        std::borrow::Cow::Owned(out)
    }

    /// The words a reader without styles sees (the CLI agent, a plain
    /// LAN line, a test): the plain string with each key bind's name
    /// shown as [`key_name`] gives it.
    pub fn words(&self) -> std::borrow::Cow<'_, str> {
        if !self.has_keybinds() {
            return std::borrow::Cow::Borrowed(&self.plain);
        }
        std::borrow::Cow::Owned(self.with_keys(key_name).into_owned().plain)
    }

    /// The part of the text between two byte offsets of the plain string,
    /// with its styles.
    pub fn slice(&self, from: usize, to: usize) -> Text {
        let mut out = Text::new();
        for span in self.spans() {
            let (a, b) = (span.start.max(from), (span.start + span.text.len()).min(to));
            if a < b {
                out.push_full(&self.plain[a..b], span.style, span.keybind, span.legacy.cloned());
            }
        }
        out
    }

    /// The text as the chat shows it with Chat Colors off: what legacy `§`
    /// codes changed goes back to the style around them
    /// (`ChatFormatting.stripFormatting` on each string,
    /// `ComponentRenderUtils.stripColor`); component styles stay.
    pub fn strip_legacy(&self) -> std::borrow::Cow<'_, Text> {
        if self.runs.iter().all(|r| r.legacy.is_none()) {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut out = Text::new();
        for span in self.spans() {
            out.push_run(span.text, span.legacy.map_or(span.style, |b| &**b), span.keybind);
        }
        std::borrow::Cow::Owned(out)
    }

    /// `TranslatableContents`: `template`'s `%s`, `%n$s` and `%%` filled
    /// from `args`, each argument keeping its own styles over `style`. A
    /// template Java can't read shows as itself, and so does one whose
    /// text would pass [`EXPANDED_LIMIT`].
    pub fn translate(template: &str, args: &[Text], style: &Style) -> Text {
        let build = || -> Option<Text> {
            let mut out = Text::new();
            let mut next = 0;
            let mut literal = String::new();
            let mut chars = template.chars();
            while let Some(c) = chars.next() {
                if c != '%' {
                    literal.push(c);
                    continue;
                }
                let mut spec = String::new();
                loop {
                    let d = chars.next()?;
                    spec.push(d);
                    if d == '%' || d == 's' {
                        break;
                    }
                    if !(d.is_ascii_digit() || d == '$') {
                        return None;
                    }
                }
                let arg = match spec.as_str() {
                    "%" => {
                        literal.push('%');
                        continue;
                    }
                    "s" => {
                        next += 1;
                        args.get(next - 1)?
                    }
                    s => args.get(s.strip_suffix("$s")?.parse::<usize>().ok()?.checked_sub(1)?)?,
                };
                out.push(&std::mem::take(&mut literal), style);
                if out.plain.len() + arg.plain.len() > EXPANDED_LIMIT {
                    return None;
                }
                out.append_under(arg, style);
            }
            out.push(&literal, style);
            Some(out)
        };
        build().unwrap_or_else(|| Text::styled(template, style.clone()))
    }
}

/// The longest text one `translate` component fills in, in bytes. A
/// template may repeat an argument (`%1$s%1$s`), so nested components
/// from a pack, a command or a LAN peer could otherwise grow without
/// bound. Java has no such limit; 262,144 is the longest component string
/// its network code reads (`FriendlyByteBuf.MAX_COMPONENT_STRING_LENGTH`).
pub const EXPANDED_LIMIT: usize = 262_144;

/// The player's key for each of Java's key names, which `keybind`
/// components show (`KeybindContents`'s resolver, which `KeyMapping` sets).
static KEY_NAMES: std::sync::RwLock<Option<std::collections::HashMap<String, String>>> = std::sync::RwLock::new(None);

/// Sets the keys [`key_name`] gives: the client's bindings, by Java's key
/// name (`key.jump`).
pub fn set_key_names(names: std::collections::HashMap<String, String>) {
    *KEY_NAMES.write().unwrap_or_else(|e| e.into_inner()) = Some(names);
}

/// What a `keybind` component shows for `key`: the bound key's name, or
/// for a key the game doesn't bind, Java's default.
pub fn key_name(key: &str) -> String {
    let names = KEY_NAMES.read().unwrap_or_else(|e| e.into_inner());
    match names.as_ref().and_then(|n| n.get(key)) {
        Some(name) => name.clone(),
        None => crate::commands::text::keybind(key),
    }
}

/// `GlyphInfo.getAdvance(bold)` in the game's font: bold adds Java's
/// `getBoldOffset`, one pixel.
pub fn advance(c: char, bold: bool) -> i32 {
    font::advance(c) + i32::from(bold)
}

/// Java's `Font.width` of styled text: every character's advance, bold
/// ones a pixel wider.
pub fn width(text: &Text) -> i32 {
    if text.runs.is_empty() {
        return font::width(&text.plain);
    }
    text.spans()
        .map(|s| {
            let bold = s.style.is_bold();
            s.text.chars().map(|c| advance(c, bold)).sum::<i32>()
        })
        .sum()
}

/// [`width`] without the last character's 1-pixel gap, as `font::ink_width`.
pub fn ink_width(text: &Text) -> i32 {
    (width(text) - 1).max(0)
}

/// `StringSplitter.splitLines(FormattedText, maxWidth, Style.EMPTY)`: the
/// text in lines at most `max` pixels wide (at least 1), each keeping its
/// styles. A line breaks at a newline, else at the last space before the
/// first character that overflows (the space dropped), else before that
/// character; a line always takes at least one character with a width.
/// Empty text has no lines, and a newline at the end opens an empty one.
pub fn wrap(text: &Text, max: i32) -> Vec<Text> {
    wrap_marked(text, max).into_iter().map(|(line, _)| line).collect()
}

/// [`wrap`] with Java's `isWrapped` for each line: whether it continues
/// the line before it after a break that wasn't a newline (the chat indents
/// those, `ComponentRenderUtils.wrapComponents`).
pub fn wrap_marked(text: &Text, max: i32) -> Vec<(Text, bool)> {
    let max = max.max(1) as f32;
    let plain = text.as_str();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut force_new_line = false;
    let mut wrapped = false;
    'lines: while start < plain.len() {
        let mut width = 0.0f32;
        let mut had_width = false;
        let mut last_space = None;
        // Runs after `start` only; a run's style is fixed, so bold is too.
        for span in text.spans() {
            let span_end = span.start + span.text.len();
            if span_end <= start {
                continue;
            }
            let from = start.max(span.start);
            let bold = span.style.is_bold();
            for (offset, c) in plain[from..span_end].char_indices() {
                let at = from + offset;
                let cut = if c == '\n' {
                    Some(at)
                } else {
                    if c == ' ' {
                        last_space = Some(at);
                    }
                    let w = advance(c, bold) as f32;
                    width += w;
                    if had_width && width > max {
                        Some(last_space.unwrap_or(at))
                    } else {
                        had_width |= w != 0.0;
                        None
                    }
                };
                if let Some(cut) = cut {
                    let first = plain[cut..].chars().next().unwrap_or(' ');
                    let newline = first == '\n';
                    let skip = if newline || first == ' ' { first.len_utf8() } else { 0 };
                    lines.push((text.slice(start, cut), wrapped));
                    wrapped = !newline;
                    start = cut + skip;
                    force_new_line = newline;
                    continue 'lines;
                }
            }
        }
        lines.push((text.slice(start, plain.len()), wrapped));
        return lines;
    }
    if force_new_line {
        lines.push((Text::new(), false));
    }
    lines
}

/// `StringSplitter.headByWidth`: the longest start of the text at most
/// `max` pixels wide.
pub fn head_by_width(text: &Text, max: i32) -> Text {
    let mut left = max as f32;
    for span in text.spans() {
        let bold = span.style.is_bold();
        for (offset, c) in span.text.char_indices() {
            left -= advance(c, bold) as f32;
            if left < 0.0 {
                return text.slice(0, span.start + offset);
            }
        }
    }
    text.clone()
}

/// Characters of Java's `accented.png`, whose glyphs are 12 pixels tall
/// with 10 above the baseline; every other glyph of the default font is 8
/// tall with 7 above. The split decides where a glyph can be clicked.
fn tall_glyph(c: char) -> bool {
    let u = c as u32;
    (0xC0..0x180).contains(&u)
        && !matches!(u, 0xD7 | 0xD8 | 0xDE | 0xDF | 0xF0 | 0xF7 | 0xF8 | 0xFE | 0x132 | 0x133 | 0x138 | 0x17F)
}

/// The style under the point (`x`, `y`) of a line drawn with its top left
/// at the origin, as `ActiveTextCollector.findElementUnderCursor` finds
/// it for shadowed text: a glyph is active over its cell and its shadow
/// (its advance wide; rows 0 to 8, or -3 to 9 for the tall accented
/// glyphs), a space over its advance and rows 0 to 8. Where active areas
/// overlap (bold, italic), the later glyph wins, as Java's scan does.
///
/// Only styles that pass `want` count (Java's finders: one with a click
/// event, one with a hover event).
pub fn style_at_point(text: &Text, x: f32, y: f32, want: impl Fn(&Style) -> bool) -> Option<&Style> {
    let mut pen = 0.0f32;
    let mut found = None;
    for span in text.spans() {
        let bold = span.style.is_bold();
        let italic = span.style.is_italic();
        for c in span.text.chars() {
            let adv = advance(c, bold) as f32;
            let g = font::glyph(c);
            let (left, right, top, bottom) = if g.width() == 0 {
                (pen, pen + adv, 0.0, 9.0)
            } else {
                let (up, down): (f32, f32) = if tall_glyph(c) { (-3.0, 9.0) } else { (0.0, 8.0) };
                // `BakedSheetGlyph.left`, `right`, `top` and `bottom` with a
                // shadow: the cell, the shadow's pixel, the italic shear
                // (`1 - 0.25 * row`) and bold's 0.1 of thickness.
                let (shear_top, shear_bottom) = (1.0 - 0.25 * up, 1.0 - 0.25 * down);
                let thick = if bold { 0.1 } else { 0.0 };
                let shear =
                    if italic { (shear_top.min(shear_bottom), shear_top.max(shear_bottom)) } else { (0.0, 0.0) };
                (pen + shear.0 - thick, pen + g.width() as f32 + 1.0 + shear.1 + thick, up - thick, down + 1.0 + thick)
            };
            if x >= left && x < right && y >= top && y < bottom && want(span.style) {
                found = Some(span.style);
            }
            pen += adv;
        }
    }
    found
}

/// Java's component JSON for a text (`ComponentSerialization.CODEC`'s
/// output form): a string when it has no style, else an empty root with
/// one `extra` entry per run.
pub fn to_json(text: &Text) -> Value {
    if !text.is_styled() {
        return Value::String(text.plain.clone());
    }
    let extra: Vec<Value> = text
        .spans()
        .map(|s| {
            let mut o = Map::new();
            if s.keybind {
                o.insert("keybind".into(), json!(s.text));
            } else {
                o.insert("text".into(), json!(s.text));
            }
            s.style.write_json(&mut o);
            if o.len() == 1 && !s.keybind { json!(s.text) } else { Value::Object(o) }
        })
        .collect();
    json!({"text": "", "extra": extra})
}

/// Reads component JSON where nothing can resolve it (a save, a LAN
/// packet, an item's name): `text`, `translate`, `keybind`, `extra` and
/// the styles become text; a `score`, `selector` or `nbt` component, which
/// needs the server, shows what Java shows unresolved. `§` codes in a
/// plain string apply. What doesn't parse is `None`.
pub fn from_json(v: &Value) -> Option<Text> {
    if let Value::String(s) = v {
        return Some(Text::from(s.as_str()));
    }
    let component = crate::commands::text::from_value(v, &[], 0).ok()?;
    Some(crate::commands::text::unresolved(&component))
}

/// [`from_json`] for a saved value that may be missing or unreadable:
/// empty text then.
pub fn from_saved(v: &Value) -> Text {
    from_json(v).unwrap_or_default()
}

/// The text as NBT (`ComponentSerialization.CODEC` over NBT): a string
/// when it has no style, else the compound [`to_json`] gives.
pub fn to_tag(text: &Text) -> crate::nbt::Tag {
    if text.is_styled() {
        crate::commands::stack_nbt::json_tag(&to_json(text))
    } else {
        crate::nbt::Tag::string(text.plain.clone())
    }
}

/// Reads a component saved as NBT.
pub fn from_tag(tag: &crate::nbt::Tag) -> Option<Text> {
    match tag {
        crate::nbt::Tag::String(s) => Some(Text::from(s.as_str())),
        other => from_json(&crate::commands::stack_nbt::tag_json(other)),
    }
}

/// v1.12 Track 6: what starts a line of styled text carried where plain
/// lines go (a tooltip's lore among its other lines): its [`encode`]d JSON
/// follows. Typed text never holds it ([`crate::font::allowed`]).
pub const STYLED_LINE: char = '\u{1}';

/// v1.12 Track 6: `text` as a [`STYLED_LINE`] line.
pub fn styled_line(text: &Text) -> String {
    format!("{STYLED_LINE}{}", encode(text))
}

/// v1.12 Track 6: the text of a [`styled_line`]; `None` for a plain line
/// (one that doesn't start with the marker and a component's JSON object
/// or list, so plain text that happens to start with U+0001 stays plain).
pub fn read_styled_line(line: &str) -> Option<Text> {
    from_json(&line_component(line)?)
}

/// Keep components intact while moving pages through inventory, NBT and
/// saves. Reading them as display text here would lose unresolved contents.
pub(crate) fn line_component(line: &str) -> Option<Value> {
    let json = line.strip_prefix(STYLED_LINE).filter(|j| j.starts_with('{') || j.starts_with('['))?;
    serde_json::from_str(json).ok()
}

/// The JSON text of [`to_json`].
pub fn encode(text: &Text) -> String {
    to_json(text).to_string()
}

/// Reads [`encode`]'s output; a string that isn't JSON is plain text.
pub fn decode(s: &str) -> Text {
    serde_json::from_str::<Value>(s).ok().and_then(|v| from_json(&v)).unwrap_or_else(|| Text::from(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> Style {
        Style::color(RED)
    }

    /// A template may repeat its argument, and the argument may be another
    /// such component: the text stops growing at the limit.
    #[test]
    fn nested_translations_that_repeat_an_argument_stay_bounded() {
        let mut v = serde_json::json!("0123456789");
        for _ in 0..12 {
            v = serde_json::json!({"translate": "%1$s%1$s%1$s%1$s%1$s%1$s%1$s%1$s%1$s%1$s", "with": [v]});
        }
        let text = from_json(&v).expect("a component");
        assert!(text.as_str().len() <= EXPANDED_LIMIT, "{} bytes", text.as_str().len());
        // One level fills in as before.
        let once = from_json(&serde_json::json!({"translate": "%1$s-%1$s", "with": ["a"]})).unwrap();
        assert_eq!(once.as_str(), "a-a");
    }

    /// The game's own English shows for a key no pack supplies (a dialog's
    /// built-in titles and buttons, drawn as styled text).
    #[test]
    fn a_translate_component_reads_the_games_english() {
        let title = from_json(&serde_json::json!({"translate": "menu.quick_actions.title"})).unwrap();
        assert_eq!(title.as_str(), crate::dialog::text::tr("menu.quick_actions.title"));
        assert_ne!(title.as_str(), "menu.quick_actions.title");
    }

    #[test]
    fn plain_text_has_no_runs_and_reads_as_its_string() {
        let t = Text::from("Hello");
        assert!(!t.is_styled());
        assert_eq!(t, "Hello");
        assert_eq!(t.len(), 5);
        assert_eq!(format!("[{t}]"), "[Hello]");
        assert_eq!(to_json(&t), json!("Hello"));
        assert_eq!(width(&t), font::width("Hello"));
        let spans: Vec<_> = t.spans().map(|s| s.text).collect();
        assert_eq!(spans, ["Hello"]);
    }

    #[test]
    fn runs_join_and_keep_the_unstyled_start() {
        let mut t = Text::from("a");
        t.push("b", &EMPTY);
        assert!(!t.is_styled());
        t.push("c", &red());
        t.push("d", &red());
        t.push("e", &EMPTY);
        assert_eq!(t, "abcde");
        let spans: Vec<_> = t.spans().map(|s| (s.text, s.style.color)).collect();
        assert_eq!(spans, [("ab", None), ("cd", Some(RED)), ("e", None)]);
        assert_eq!(t.style_at(2).color, Some(RED));
        assert_eq!(t.style_at(4).color, None);
        assert_eq!(t.slice(1, 3), {
            let mut s = Text::from("b");
            s.push("c", &red());
            s
        });
    }

    #[test]
    fn legacy_codes_follow_javas_decomposer() {
        // A colour turns the formats off; a format keeps the colour.
        let t = Text::legacy("§lB§cR§oI§rN");
        assert_eq!(t, "BRIN");
        let s: Vec<_> = t.spans().map(|s| (s.text, s.style.clone())).collect();
        assert_eq!(s[0].1, EMPTY.with_format(Format::Bold));
        assert_eq!(s[1].1.color, Some(RED));
        assert_eq!(s[1].1.bold, Some(false), "applyLegacyFormat clears bold");
        assert_eq!((s[2].1.color, s[2].1.italic), (Some(RED), Some(true)));
        assert_eq!(s[3].1, EMPTY, "§r is the component's own style");
        // Upper case codes, unknown codes and a trailing § are dropped.
        let t = Text::legacy("§Cx§zy§");
        assert_eq!((t.as_str(), t.runs().len(), t.style_at(0)), ("xy", 1, &EMPTY.legacy_color(RED)));
        // §r returns to the style the text was pushed with.
        let mut under = Text::new();
        under.push("a§cb§rc", &Style::italic());
        let s: Vec<_> = under.spans().map(|s| (s.text, s.style.italic, s.style.color)).collect();
        assert_eq!(s, [("a", Some(true), None), ("b", Some(false), Some(RED)), ("c", Some(true), None)]);
        // A string becomes styled text through `From`.
        assert_eq!(Text::from("§aok".to_string()).style_at(0).color, Some(GREEN));
        assert_eq!(Text::plain("§aok"), "§aok");
        // Chat Colors off: the codes' styles go, a component's stay.
        let mut t = Text::styled("x", Style::italic());
        t.push("§cred§lbold", &Style::color(GOLD));
        let stripped = t.strip_legacy();
        let s: Vec<_> = stripped.spans().map(|s| (s.text, s.style.clone())).collect();
        assert_eq!(s, [("x", Style::italic()), ("redbold", Style::color(GOLD))]);
        assert!(matches!(Text::styled("x", red()).strip_legacy(), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn a_parent_style_shows_where_the_child_has_none() {
        let child = Style { bold: Some(false), ..Style::default() };
        let parent = Style { bold: Some(true), italic: Some(true), color: Some(GOLD), ..Style::default() };
        let merged = child.apply_to(&parent);
        assert_eq!((merged.bold, merged.italic, merged.color), (Some(false), Some(true), Some(GOLD)));
        assert_eq!(EMPTY.apply_to(&parent), parent);
        let mut t = Text::from("plain ");
        t.push("red", &red());
        let under = t.under(&Style::italic());
        let s: Vec<_> = under.spans().map(|s| (s.text, s.style.italic, s.style.color)).collect();
        assert_eq!(s, [("plain ", Some(true), None), ("red", Some(true), Some(RED))]);
        assert_eq!(t.in_color(AQUA).style_at(0).color, Some(AQUA));
        assert_eq!(t.in_color(AQUA).style_at(7).color, Some(RED));
    }

    #[test]
    fn colours_parse_as_textcolor_does() {
        assert_eq!(parse_color("red"), Ok(0xFF5555));
        assert_eq!(parse_color("#12aB3f"), Ok(0x12AB3F));
        assert_eq!(parse_color("#F"), Ok(0xF), "parseInt takes any length");
        assert!(parse_color("#1000000").unwrap_err().contains("out of range"));
        assert!(parse_color("#xyz").unwrap_err().contains("Invalid color value"));
        assert!(parse_color("Red").unwrap_err().contains("Invalid color name"));
        assert_eq!(color_name(0xFF5555), "red");
        assert_eq!(color_name(0x12AB3F), "#12AB3F");
        assert_eq!(argb(&json!(-65536)), Ok(0xFFFF_0000));
        assert_eq!(argb(&json!([1.0, 0.0, 0.5, 1.0])), Ok(0xFFFF_007F));
    }

    #[test]
    fn bold_is_a_pixel_wider_per_character() {
        let plain = Text::from("Hello");
        let bold = Text::styled("Hello", Style::default().with_bold(true));
        assert_eq!(width(&plain), 24, "H6 e6 l3 l3 o6, as Java's Font.width");
        assert_eq!(width(&bold), 24 + 5);
        let mut mixed = Text::from("He");
        mixed.push("llo", &Style::default().with_bold(true));
        assert_eq!(width(&mixed), 24 + 3);
        assert_eq!(ink_width(&mixed), 26);
        // Italic, underline and the rest change no width.
        assert_eq!(width(&Text::styled("Hello", Style::italic())), 24);
    }

    #[test]
    fn wrapping_follows_stringsplitter() {
        let lines = |t: &Text, max| wrap(t, max).iter().map(|l| l.to_string()).collect::<Vec<_>>();
        let t = Text::from("Hello world");
        assert_eq!(lines(&t, 1000), ["Hello world"]);
        assert_eq!(lines(&t, 40), ["Hello", "world"], "the space is dropped");
        assert_eq!(lines(&Text::from("Helloworld"), 20), ["Hell", "owo", "rld"], "by character without a space");
        assert_eq!(lines(&Text::from("WW"), 1), ["W", "W"], "a line keeps one character");
        assert_eq!(lines(&Text::from("a\nb"), 1000), ["a", "b"]);
        assert_eq!(lines(&Text::from("a\n"), 1000), ["a", ""], "a newline at the end opens a line");
        assert_eq!(lines(&Text::from("a\n\nb"), 1000), ["a", "", "b"]);
        assert!(lines(&Text::new(), 100).is_empty(), "splitLines gives empty text no line");
        let marked: Vec<bool> = wrap_marked(&Text::from("Hello world\nab"), 40).iter().map(|l| l.1).collect();
        assert_eq!(marked, [false, true, false], "a line after a break that isn't a newline is wrapped");
        assert_eq!(lines(&Text::from("ab  cd"), 16), ["ab ", "cd"], "one space is skipped");
        assert_eq!(
            lines(&Text::from("ab  cd"), 15),
            ["ab", "", "cd"],
            "a line that breaks at its first space is empty"
        );
        // Bold text wraps sooner: "Hello world" is 55 wide, 66 in bold.
        let bold = Text::styled("Hello world", Style::default().with_bold(true));
        assert_eq!(width(&t), 55);
        assert_eq!(lines(&t, 55), ["Hello world"]);
        assert_eq!(lines(&bold, 55), ["Hello", "world"]);
        assert_eq!(lines(&bold, 66), ["Hello world"]);
    }

    #[test]
    fn wrapped_lines_keep_their_styles() {
        let mut t = Text::from("one ");
        t.push("two three", &red().with_click(ClickEvent::RunCommand("/x".into())));
        t.push(" four", &EMPTY);
        let lines = wrap(&t, 40);
        let shown: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        assert_eq!(shown, ["one two", "three", "four"]);
        assert_eq!(lines[0].style_at(0), &EMPTY);
        assert_eq!(lines[0].style_at(4).color, Some(RED));
        assert_eq!(lines[1].style_at(0).click.as_deref(), Some(&ClickEvent::RunCommand("/x".into())));
        assert!(!lines[2].is_styled());
        assert_eq!(head_by_width(&t, 30).to_string(), "one t");
        assert_eq!(head_by_width(&t, 30).style_at(4).color, Some(RED));
    }

    #[test]
    fn the_point_under_the_cursor_finds_its_style() {
        let mut t = Text::from("ab ");
        t.push("cd", &red());
        // a 6, b 6, space 4, then c at 16 and d at 22.
        assert_eq!(style_at_point(&t, 0.0, 0.0, |_| true), Some(&EMPTY));
        assert_eq!(style_at_point(&t, 15.9, 4.0, |_| true), Some(&EMPTY), "the space");
        assert_eq!(style_at_point(&t, 16.0, 4.0, |_| true).and_then(|s| s.color), Some(RED));
        assert_eq!(style_at_point(&t, 27.9, 8.9, |_| true).and_then(|s| s.color), Some(RED));
        assert_eq!(style_at_point(&t, 28.0, 4.0, |_| true), None, "past the end");
        assert_eq!(style_at_point(&t, 4.0, 9.0, |_| true), None, "under the line");
        assert_eq!(style_at_point(&t, 4.0, -0.5, |_| true), None, "over an 8-row glyph");
        assert!(style_at_point(&Text::from("É"), 1.0, -2.0, |_| true).is_some(), "accented glyphs start 3 rows up");
    }

    #[test]
    fn translations_keep_argument_styles() {
        let name = Text::styled("Ada", red());
        let t = Text::translate("%s has %2$s%%", &[name.clone(), Text::from("5")], &Style::italic());
        assert_eq!(t, "Ada has 5%");
        assert_eq!((t.style_at(0).color, t.style_at(0).italic), (Some(RED), Some(true)));
        assert_eq!((t.style_at(4).color, t.style_at(4).italic), (None, Some(true)));
        assert_eq!(Text::translate("%s and %s", &[name], &EMPTY), "%s and %s", "too few arguments");
        assert_eq!(Text::translate("100%", &[], &EMPTY), "100%");
    }

    #[test]
    fn key_binds_take_the_readers_keys() {
        let mut t = Text::from("Press ");
        t.append(&Text::keybind("key.jump", &red()));
        t.push(" now", &EMPTY);
        assert!(t.has_keybinds());
        assert_eq!(t, "Press key.jump now");
        let shown = t.with_keys(|k| if k == "key.jump" { "Space".into() } else { k.into() });
        assert_eq!(*shown, *"Press Space now");
        assert_eq!(shown.style_at(6).color, Some(RED));
        assert!(!shown.has_keybinds());
        assert!(matches!(Text::from("x").with_keys(|k| k.into()), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn json_round_trips_styles_and_events() {
        let hover = HoverEvent::ShowText(Text::styled("tip", Style::color(GOLD)));
        let style = Style {
            color: Some(0x12AB3F),
            shadow_color: Some(0x80FF_0000),
            bold: Some(true),
            italic: Some(false),
            underlined: Some(true),
            strikethrough: Some(true),
            obfuscated: Some(true),
            click: Some(Arc::new(ClickEvent::RunCommand("/say hi".into()))),
            hover: Some(Arc::new(hover)),
            insertion: Some(Arc::from("ins")),
            font: Some(Arc::from("minecraft:alt")),
        };
        let mut t = Text::from("start ");
        t.push("styled", &style);
        t.append(&Text::keybind("key.jump", &red()));
        let v = to_json(&t);
        assert_eq!(v["extra"][0], json!("start "));
        assert_eq!(v["extra"][1]["color"], json!("#12AB3F"));
        assert_eq!(v["extra"][1]["click_event"], json!({"action": "run_command", "command": "/say hi"}));
        assert_eq!(v["extra"][2], json!({"keybind": "key.jump", "color": "red"}));
        assert_eq!(from_json(&v), Some(t.clone()));
        assert_eq!(decode(&encode(&t)), t);
        assert_eq!(decode("not json"), "not json");
        assert_eq!(from_saved(&Value::Null), Text::new());
        for click in [
            ClickEvent::OpenUrl("https://example.org/a?b=c".into()),
            ClickEvent::SuggestCommand("/tell Ada ".into()),
            ClickEvent::ChangePage(3),
            ClickEvent::CopyToClipboard("copied".into()),
            ClickEvent::ShowDialog("minecraft:quick_actions".into()),
            ClickEvent::Custom("my:id".into(), Some("{a:1}".into())),
        ] {
            let Value::Object(o) = click.to_json() else { panic!() };
            assert_eq!(ClickEvent::from_json(&o), Ok(click));
        }
    }

    #[test]
    fn click_events_refuse_what_javas_codec_refuses() {
        let read = |v: Value| ClickEvent::from_json(v.as_object().unwrap());
        assert!(read(json!({"action": "open_url", "url": "ftp://x"})).unwrap_err().contains("Unsupported scheme"));
        assert!(read(json!({"action": "open_url", "url": "example.org"})).is_err());
        assert!(read(json!({"action": "open_file", "path": "/etc"})).unwrap_err().contains("not allowed"));
        assert!(read(json!({"action": "run_command", "command": "a§b"})).is_err());
        assert!(read(json!({"action": "change_page", "page": 0})).is_err());
        assert!(read(json!({"action": "run_command"})).unwrap_err().contains("No key command"));
        assert!(read(json!({"action": "dance"})).unwrap_err().contains("Unknown click action"));
    }

    #[test]
    fn uuids_print_as_javas() {
        assert_eq!(
            uuid_text(&json!("1-2-3-4-5")).as_deref(),
            Ok("00000001-0002-0003-0004-000000000005"),
            "UUID.fromString pads each part"
        );
        assert_eq!(uuid_text(&json!([1, -1, 0x7FFF_0000, 5])).as_deref(), Ok("00000001-ffff-ffff-7fff-000000000005"));
        assert!(uuid_text(&json!("nope")).is_err());
    }
}
