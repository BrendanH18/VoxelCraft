//! v1.8 Track 7 (DEF-03): Java 26.3's dialogs (`net.minecraft.server.dialog`):
//! screens a server or data pack describes, with a title, a body of
//! messages and items, inputs, and buttons whose actions run commands,
//! open other dialogs or send a custom payload back.
//!
//! This module is the headless half: the model and its codec (read from
//! JSON, or SNBT turned to JSON, with Java's defaults and validation),
//! the action templates ([`template`]), the values inputs give
//! ([`Value`]), the registry with the built-in dialogs, data packs'
//! `dialog` folders and the `dialog` tags ([`registry`]), and the plain
//! text of components ([`text`]). The screens are the client's
//! (`app::dialogs`).
//!
//! Components (titles, labels, messages) are kept as their JSON, as the
//! client resolves them when it draws them.

// v1.13 Track 13.
pub mod answers;
pub mod registry;
pub mod template;
pub mod text;

use serde_json::{Map, Value as Json};

pub use registry::Registry;
pub use template::Template;

/// `Dialog.WIDTH_CODEC`'s range.
pub const MAX_WIDTH: u32 = 1024;

/// One dialog (`Dialog`): what every type shares and its own part.
#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub common: Common,
    pub kind: Kind,
}

/// `CommonDialogData`.
#[derive(Clone, Debug, PartialEq)]
pub struct Common {
    pub title: Json,
    pub external_title: Option<Json>,
    pub can_close_with_escape: bool,
    pub pause: bool,
    pub after_action: AfterAction,
    pub body: Vec<Body>,
    pub inputs: Vec<Input>,
}

/// `DialogAction`: what the screen does after a button's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterAction {
    Close,
    None,
    WaitForResponse,
}

impl AfterAction {
    pub fn name(self) -> &'static str {
        match self {
            AfterAction::Close => "close",
            AfterAction::None => "none",
            AfterAction::WaitForResponse => "wait_for_response",
        }
    }

    /// `willUnpause`.
    pub fn unpauses(self) -> bool {
        matches!(self, AfterAction::Close | AfterAction::WaitForResponse)
    }
}

/// The dialog types (`DialogTypes`).
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// `notice`: one button (Ok by default).
    Notice { action: Button },
    /// `confirmation`: yes and no.
    Confirmation { yes: Button, no: Button },
    /// `multi_action`: a grid of buttons.
    MultiAction { actions: Vec<Button>, exit_action: Option<Button>, columns: u32 },
    /// `server_links`: the server's links as buttons.
    ServerLinks { exit_action: Option<Button>, columns: u32, button_width: u32 },
    /// `dialog_list`: a button for each dialog of a set.
    DialogList { dialogs: DialogSet, exit_action: Option<Button>, columns: u32, button_width: u32 },
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Notice { .. } => "notice",
            Kind::Confirmation { .. } => "confirmation",
            Kind::MultiAction { .. } => "multi_action",
            Kind::ServerLinks { .. } => "server_links",
            Kind::DialogList { .. } => "dialog_list",
        }
    }
}

/// `ActionButton` (`CommonButtonData` and an optional action).
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub label: Json,
    pub tooltip: Option<Json>,
    pub width: u32,
    pub action: Option<Action>,
}

impl Button {
    /// A button with a translated label and no action (Java's defaults:
    /// Notice's Ok, the built-in lists' Back).
    pub fn plain(key: &str, width: u32) -> Self {
        Self { label: serde_json::json!({ "translate": key }), tooltip: None, width, action: None }
    }
}

/// A dialog named by id or given inline (`Holder<Dialog>`).
#[derive(Clone, Debug, PartialEq)]
pub enum DialogRef {
    Id(String),
    Inline(Box<Dialog>),
}

/// `HolderSet<Dialog>`: a tag, or a list of dialogs.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogSet {
    Tag(String),
    List(Vec<DialogRef>),
}

/// `ClickEvent`: the static events a dialog may use (`StaticAction`;
/// `open_file` isn't allowed from a server).
#[derive(Clone, Debug, PartialEq)]
pub enum ClickEvent {
    OpenUrl(String),
    RunCommand(String),
    SuggestCommand(String),
    ShowDialog(DialogRef),
    ChangePage(i32),
    CopyToClipboard(String),
    Custom { id: String, payload: Option<Json> },
}

/// A button's action (`Action`).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Static(ClickEvent),
    /// `dynamic/run_command`: a command from a template.
    RunTemplate(Template),
    /// `dynamic/custom`: a custom payload of the inputs' values.
    Custom {
        id: String,
        additions: Option<Map<String, Json>>,
    },
}

/// A body element (`DialogBody`).
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// `plain_message`.
    Message(Message),
    /// `item`.
    Item {
        item: crate::inventory::Stack,
        description: Option<Message>,
        show_decorations: bool,
        show_tooltip: bool,
        width: u32,
        height: u32,
    },
}

/// `PlainMessage`.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub contents: Json,
    pub width: u32,
}

/// `Input`: a named control.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub key: String,
    pub control: Control,
}

/// `InputControl`.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Text {
        width: u32,
        label: Json,
        label_visible: bool,
        initial: String,
        max_length: u32,
        /// `max_lines` and `height`, for a multi-line box.
        multiline: Option<(Option<u32>, Option<u32>)>,
    },
    Boolean {
        label: Json,
        initial: bool,
        on_true: String,
        on_false: String,
    },
    SingleOption {
        width: u32,
        options: Vec<OptionEntry>,
        label: Json,
        label_visible: bool,
    },
    NumberRange {
        width: u32,
        label: Json,
        label_format: String,
        range: Range,
    },
}

/// `SingleOptionInput.Entry`.
#[derive(Clone, Debug, PartialEq)]
pub struct OptionEntry {
    pub id: String,
    pub display: Option<Json>,
    pub initial: bool,
}

/// `NumberRangeInput.RangeInfo`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub start: f32,
    pub end: f32,
    pub initial: Option<f32>,
    pub step: Option<f32>,
}

impl Range {
    fn initial_value(&self) -> f32 {
        self.initial.unwrap_or((self.start + self.end) / 2.0)
    }

    fn slider_of(&self, value: f32) -> f32 {
        if self.start == self.end { 0.5 } else { (value - self.start) / (self.end - self.start) }
    }

    /// `initialSliderValue`.
    pub fn initial_slider(&self) -> f32 {
        self.slider_of(self.initial_value())
    }

    /// `computeScaledValue`: the slider's value in the range, on a step
    /// from the initial value when there is a step.
    pub fn scaled(&self, slider: f32) -> f32 {
        let value = self.start + slider * (self.end - self.start);
        let Some(step) = self.step else { return value };
        let initial = self.initial_value();
        // `Math.round`: half up.
        let steps = ((value - initial) / step + 0.5).floor() as i32;
        let result = initial + steps as f32 * step;
        let at = self.slider_of(result);
        if !(at < 0.0 || at > 1.0) { result } else { initial + (steps - steps.signum()) as f32 * step }
    }
}

/// `valueToString`: a whole number without its fraction, else Java's
/// `Float.toString`.
pub fn number_text(v: f32) -> String {
    let int = v as i32;
    if int as f32 == v {
        return int.to_string();
    }
    let abs = v.abs();
    if (1e-3..1e7).contains(&abs) {
        let s = format!("{v}");
        if s.contains('.') { s } else { format!("{s}.0") }
    } else {
        // Java's computerized notation: `1.0E-4`.
        let s = format!("{v:e}");
        let (mantissa, exponent) = s.split_once('e').unwrap_or((&s, "0"));
        let mantissa = if mantissa.contains('.') { mantissa.to_string() } else { format!("{mantissa}.0") };
        format!("{mantissa}E{exponent}")
    }
}

/// What a control gives the actions (`Action.ValueGetter`): the text a
/// template substitutes and the tag a custom payload carries.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A text box: substituted escaped, sent as a string tag.
    Text(String),
    /// A checkbox: `on_true`/`on_false`, sent as a byte tag.
    Boolean { on: bool, text: String },
    /// A choice: the option's id, sent as a string tag.
    Choice(String),
    /// A slider: the number's text, sent as a float tag.
    Number(f32),
}

impl Value {
    /// `asTemplateSubstitution`.
    pub fn substitution(&self) -> String {
        match self {
            Value::Text(t) => escape_without_quotes(t),
            Value::Boolean { text, .. } => text.clone(),
            Value::Choice(id) => id.clone(),
            Value::Number(v) => number_text(*v),
        }
    }

    /// `asTag`, as JSON (a byte is a boolean, a float a number).
    pub fn tag(&self) -> Json {
        match self {
            Value::Text(t) => Json::String(t.clone()),
            Value::Boolean { on, .. } => Json::Bool(*on),
            Value::Choice(id) => Json::String(id.clone()),
            Value::Number(v) => serde_json::Number::from_f64(f64::from(*v)).map_or(Json::Null, Json::Number),
        }
    }
}

/// `StringTag.escapeWithoutQuotes`.
pub fn escape_without_quotes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '"' | '\'' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

impl Action {
    /// `createAction`: the click event a button sends, given the inputs'
    /// values by key.
    pub fn click_event(&self, values: &[(String, Value)]) -> Option<ClickEvent> {
        match self {
            Action::Static(e) => Some(e.clone()),
            Action::RunTemplate(t) => {
                let args: Vec<(&str, String)> = values.iter().map(|(k, v)| (k.as_str(), v.substitution())).collect();
                Some(ClickEvent::RunCommand(t.instantiate(&args)))
            }
            Action::Custom { id, additions } => {
                let mut tag = additions.clone().unwrap_or_default();
                for (k, v) in values {
                    tag.insert(k.clone(), v.tag());
                }
                Some(ClickEvent::Custom { id: id.clone(), payload: Some(Json::Object(tag)) })
            }
        }
    }
}

impl Dialog {
    /// `onCancel`: the action Escape (or closing) takes.
    pub fn cancel_action(&self) -> Option<&Action> {
        match &self.kind {
            Kind::Notice { action } => action.action.as_ref(),
            Kind::Confirmation { no, .. } => no.action.as_ref(),
            Kind::MultiAction { exit_action, .. }
            | Kind::ServerLinks { exit_action, .. }
            | Kind::DialogList { exit_action, .. } => exit_action.as_ref().and_then(|b| b.action.as_ref()),
        }
    }

    /// `computeExternalTitle`: the external title, else the title.
    pub fn external_title(&self) -> &Json {
        self.common.external_title.as_ref().unwrap_or(&self.common.title)
    }
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// A codec error, with the path to the value that failed.
type Result<T> = std::result::Result<T, String>;

fn object<'a>(v: &'a Json, what: &str) -> Result<&'a Map<String, Json>> {
    v.as_object().ok_or_else(|| format!("Not a map: {what}"))
}

/// `Codec.BOOL`: a boolean, or a byte (SNBT's `1b`).
fn boolean(o: &Map<String, Json>, key: &str, default: bool) -> Result<bool> {
    match o.get(key) {
        None => Ok(default),
        Some(Json::Bool(b)) => Ok(*b),
        Some(Json::Number(n)) => Ok(n.as_f64().unwrap_or(0.0) != 0.0),
        Some(other) => Err(format!("Not a boolean: {other}")),
    }
}

fn int_in(o: &Map<String, Json>, key: &str, default: u32, min: u32, max: u32) -> Result<u32> {
    match o.get(key) {
        None => Ok(default),
        Some(v) => {
            let n = v.as_f64().filter(|n| n.fract() == 0.0).ok_or_else(|| format!("Not a number: {v}"))?;
            if n < f64::from(min) || n > f64::from(max) {
                return Err(format!("Value {n} outside of range [{min}:{max}]"));
            }
            Ok(n as u32)
        }
    }
}

fn positive(o: &Map<String, Json>, key: &str, default: u32) -> Result<u32> {
    match o.get(key) {
        None => Ok(default),
        Some(v) => {
            let n = v.as_i64().ok_or_else(|| format!("Not a number: {v}"))?;
            if n <= 0 {
                return Err(format!("Value must be positive: {n}"));
            }
            u32::try_from(n).map_err(|_| format!("Value must be positive: {n}"))
        }
    }
}

fn width(o: &Map<String, Json>, key: &str, default: u32) -> Result<u32> {
    int_in(o, key, default, 1, MAX_WIDTH)
}

fn string(o: &Map<String, Json>, key: &str) -> Result<String> {
    match o.get(key) {
        Some(Json::String(s)) => Ok(s.clone()),
        Some(other) => Err(format!("Not a string: {other}")),
        None => Err(format!("No key {key} in MapLike")),
    }
}

fn string_or(o: &Map<String, Json>, key: &str, default: &str) -> Result<String> {
    if o.contains_key(key) { string(o, key) } else { Ok(default.to_string()) }
}

fn float(o: &Map<String, Json>, key: &str) -> Result<Option<f32>> {
    match o.get(key) {
        None => Ok(None),
        Some(v) => v.as_f64().map(|f| Some(f as f32)).ok_or_else(|| format!("Not a number: {v}")),
    }
}

/// `ComponentSerialization.CODEC`: checked by the game's component
/// reader, kept as JSON.
fn component(v: &Json) -> Result<Json> {
    crate::commands::text::from_value(v, &[], 0)?;
    Ok(v.clone())
}

fn required_component(o: &Map<String, Json>, key: &str) -> Result<Json> {
    component(o.get(key).ok_or_else(|| format!("No key {key} in MapLike"))?)
}

fn optional_component(o: &Map<String, Json>, key: &str) -> Result<Option<Json>> {
    o.get(key).map(component).transpose()
}

/// `Identifier.CODEC`, with `minecraft:` added.
pub fn identifier(text: &str) -> Result<String> {
    let (ns, path) = text.split_once(':').unwrap_or(("minecraft", text));
    let ns_ok = !ns.is_empty() && ns.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'));
    let path_ok =
        !path.is_empty() && path.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/'));
    if ns_ok && path_ok {
        Ok(format!("{ns}:{path}"))
    } else {
        Err(format!("Non [a-z0-9/._-] character in path of location: {text}"))
    }
}

fn type_of(o: &Map<String, Json>) -> Result<String> {
    identifier(&string(o, "type")?)
}

/// `Dialog.DIRECT_CODEC`: a dialog object.
pub fn parse(v: &Json) -> Result<Dialog> {
    parse_at(v, 0)
}

/// Dialogs nest (an inline dialog in a list or a button); Java's codec has
/// no limit but the stack, so this one stops well short of it.
const MOST_NESTED: usize = 32;

fn parse_at(v: &Json, depth: usize) -> Result<Dialog> {
    if depth > MOST_NESTED {
        return Err("Dialog nested too deeply".into());
    }
    let o = object(v, "dialog")?;
    let ty = type_of(o)?;
    let common = parse_common(o, depth)?;
    let exit = |o: &Map<String, Json>| -> Result<Option<Button>> {
        o.get("exit_action").map(|b| parse_button(b, depth)).transpose()
    };
    let kind = match ty.as_str() {
        "minecraft:notice" => Kind::Notice {
            action: match o.get("action") {
                Some(b) => parse_button(b, depth)?,
                None => Button::plain("gui.ok", 150),
            },
        },
        "minecraft:confirmation" => Kind::Confirmation {
            yes: parse_button(o.get("yes").ok_or("No key yes in MapLike")?, depth)?,
            no: parse_button(o.get("no").ok_or("No key no in MapLike")?, depth)?,
        },
        "minecraft:multi_action" => {
            let list = o.get("actions").ok_or("No key actions in MapLike")?;
            let actions = list
                .as_array()
                .ok_or("Not a list: actions")?
                .iter()
                .map(|b| parse_button(b, depth))
                .collect::<Result<Vec<_>>>()?;
            if actions.is_empty() {
                return Err("List must have contents".into());
            }
            Kind::MultiAction { actions, exit_action: exit(o)?, columns: positive(o, "columns", 2)? }
        }
        "minecraft:server_links" => Kind::ServerLinks {
            exit_action: exit(o)?,
            columns: positive(o, "columns", 2)?,
            button_width: width(o, "button_width", 150)?,
        },
        "minecraft:dialog_list" => Kind::DialogList {
            dialogs: parse_set(o.get("dialogs").ok_or("No key dialogs in MapLike")?, depth)?,
            exit_action: exit(o)?,
            columns: positive(o, "columns", 2)?,
            button_width: width(o, "button_width", 150)?,
        },
        other => {
            return Err(format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:dialog_type]: {other}"
            ));
        }
    };
    Ok(Dialog { common, kind })
}

fn parse_common(o: &Map<String, Json>, depth: usize) -> Result<Common> {
    let after_action = match o.get("after_action") {
        None => AfterAction::Close,
        Some(v) => match v.as_str() {
            Some("close") => AfterAction::Close,
            Some("none") => AfterAction::None,
            Some("wait_for_response") => AfterAction::WaitForResponse,
            _ => return Err(format!("Unknown element name:{v}")),
        },
    };
    let body = match o.get("body") {
        None => Vec::new(),
        // `compactListCodec`: one element or a list.
        Some(Json::Array(list)) => list.iter().map(|b| parse_body(b, depth)).collect::<Result<_>>()?,
        Some(one) => vec![parse_body(one, depth)?],
    };
    let inputs = match o.get("inputs") {
        None => Vec::new(),
        Some(v) => v.as_array().ok_or("Not a list: inputs")?.iter().map(parse_input).collect::<Result<_>>()?,
    };
    let common = Common {
        title: required_component(o, "title")?,
        external_title: optional_component(o, "external_title")?,
        can_close_with_escape: boolean(o, "can_close_with_escape", true)?,
        pause: boolean(o, "pause", true)?,
        after_action,
        body,
        inputs,
    };
    if common.pause && !common.after_action.unpauses() {
        return Err(
            "Dialogs that pause the game must use after_action values that unpause it after user action!".into()
        );
    }
    Ok(common)
}

fn parse_button(v: &Json, depth: usize) -> Result<Button> {
    let o = object(v, "button")?;
    Ok(Button {
        label: required_component(o, "label")?,
        tooltip: optional_component(o, "tooltip")?,
        width: width(o, "width", 150)?,
        action: o.get("action").map(|a| parse_action(a, depth)).transpose()?,
    })
}

fn parse_action(v: &Json, depth: usize) -> Result<Action> {
    let o = object(v, "action")?;
    let ty = type_of(o)?;
    Ok(match ty.as_str() {
        "minecraft:dynamic/run_command" => Action::RunTemplate(
            Template::parse(&string(o, "template")?).map_err(|e| format!("Failed to parse template {e}"))?,
        ),
        "minecraft:dynamic/custom" => Action::Custom {
            id: identifier(&string(o, "id")?)?,
            additions: match o.get("additions") {
                None => None,
                Some(Json::Object(m)) => Some(m.clone()),
                Some(other) => return Err(format!("Not a compound: {other}")),
            },
        },
        _ => Action::Static(parse_click(o, &ty, depth)?),
    })
}

/// `ClickEvent.CODEC`'s fields for one action, given its `type`.
pub fn parse_click(o: &Map<String, Json>, ty: &str, depth: usize) -> Result<ClickEvent> {
    Ok(match ty {
        "minecraft:open_url" => {
            let url = string(o, "url")?;
            // `ExtraCodecs.UNTRUSTED_URI`: http or https only.
            let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
            if !matches!(scheme.as_deref(), Some("http" | "https")) {
                return Err(format!("Unsupported protocol in URI: {url}"));
            }
            ClickEvent::OpenUrl(url)
        }
        "minecraft:run_command" => ClickEvent::RunCommand(chat_string(o, "command")?),
        "minecraft:suggest_command" => ClickEvent::SuggestCommand(chat_string(o, "command")?),
        "minecraft:change_page" => ClickEvent::ChangePage(positive(o, "page", 0)? as i32),
        "minecraft:copy_to_clipboard" => ClickEvent::CopyToClipboard(string(o, "value")?),
        "minecraft:show_dialog" => {
            ClickEvent::ShowDialog(parse_ref(o.get("dialog").ok_or("No key dialog in MapLike")?, depth + 1)?)
        }
        "minecraft:custom" => {
            ClickEvent::Custom { id: identifier(&string(o, "id")?)?, payload: o.get("payload").cloned() }
        }
        "minecraft:open_file" => return Err("Click event type not allowed: OPEN_FILE".into()),
        other => {
            return Err(format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:dialog_action_type]: {other}"
            ));
        }
    })
}

/// `ExtraCodecs.CHAT_STRING`: no `§` and no control characters.
fn chat_string(o: &Map<String, Json>, key: &str) -> Result<String> {
    let s = string(o, key)?;
    if s.chars().any(|c| c == '§' || (c as u32) < 0x20 || c == '\u{7f}') {
        return Err("Disallowed chat characters".into());
    }
    Ok(s)
}

/// `RegistryCodecs.holder`: an id, or a dialog inline.
pub fn parse_ref(v: &Json, depth: usize) -> Result<DialogRef> {
    match v {
        Json::String(id) => Ok(DialogRef::Id(identifier(id)?)),
        other => Ok(DialogRef::Inline(Box::new(parse_at(other, depth + 1)?))),
    }
}

/// `RegistryCodecs.holderSet`: `#tag`, an id, a dialog, or a list of ids
/// and dialogs.
fn parse_set(v: &Json, depth: usize) -> Result<DialogSet> {
    match v {
        Json::String(s) if s.starts_with('#') => Ok(DialogSet::Tag(identifier(&s[1..])?)),
        Json::Array(list) => Ok(DialogSet::List(list.iter().map(|d| parse_ref(d, depth)).collect::<Result<_>>()?)),
        other => Ok(DialogSet::List(vec![parse_ref(other, depth)?])),
    }
}

fn parse_message(v: &Json) -> Result<Message> {
    // `PlainMessage.CODEC`: the map form, or a bare component.
    if let Json::Object(o) = v
        && o.contains_key("contents")
        && !o.contains_key("text")
        && !o.contains_key("translate")
    {
        return Ok(Message { contents: required_component(o, "contents")?, width: width(o, "width", 200)? });
    }
    Ok(Message { contents: component(v)?, width: 200 })
}

fn parse_body(v: &Json, _depth: usize) -> Result<Body> {
    let o = object(v, "body")?;
    let ty = type_of(o)?;
    match ty.as_str() {
        "minecraft:plain_message" => {
            Ok(Body::Message(Message { contents: required_component(o, "contents")?, width: width(o, "width", 200)? }))
        }
        "minecraft:item" => Ok(Body::Item {
            item: parse_item(o.get("item").ok_or("No key item in MapLike")?)?,
            description: o.get("description").map(parse_message).transpose()?,
            show_decorations: boolean(o, "show_decorations", true)?,
            show_tooltip: boolean(o, "show_tooltip", true)?,
            width: int_in(o, "width", 16, 1, 256)?,
            height: int_in(o, "height", 16, 1, 256)?,
        }),
        other => {
            Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:dialog_body_type]: {other}"))
        }
    }
}

/// `ItemStackTemplate.CODEC`: an id, or `{id, count, components}`. The
/// components the game's item argument knows are kept.
fn parse_item(v: &Json) -> Result<crate::inventory::Stack> {
    let (id, count, components) = match v {
        Json::String(id) => (id.clone(), 1, None),
        Json::Object(o) => (string(o, "id")?, int_in(o, "count", 1, 1, 99)?, o.get("components")),
        other => return Err(format!("Not a string or a map: {other}")),
    };
    let plain = crate::agent::item_argument::parse(&id).map_err(|e| format!("Unknown item {id}: {e}"))?;
    let mut stack = match components.and_then(Json::as_object).filter(|c| !c.is_empty()) {
        Some(c) => {
            let list: Vec<String> = c.iter().map(|(k, v)| format!("{k}={v}")).collect();
            crate::agent::item_argument::parse(&format!("{id}[{}]", list.join(","))).unwrap_or(plain)
        }
        None => plain,
    };
    stack.count = count.min(u32::from(stack.item.max_stack().max(1))) as u8;
    Ok(stack)
}

fn parse_input(v: &Json) -> Result<Input> {
    let o = object(v, "input")?;
    let key = string(o, "key")?;
    if !template::valid_variable(&key) {
        return Err(format!("{key} is not a valid input name"));
    }
    let ty = type_of(o)?;
    let control = match ty.as_str() {
        "minecraft:text" => {
            let initial = string_or(o, "initial", "")?;
            let max_length = positive(o, "max_length", 32)?;
            if initial.chars().count() > max_length as usize {
                return Err("Default text length exceeds allowed size".into());
            }
            let multiline = match o.get("multiline") {
                None => None,
                Some(m) => {
                    let m = object(m, "multiline")?;
                    let max_lines = m.contains_key("max_lines").then(|| positive(m, "max_lines", 1)).transpose()?;
                    let height = m.contains_key("height").then(|| int_in(m, "height", 1, 1, 512)).transpose()?;
                    Some((max_lines, height))
                }
            };
            Control::Text {
                width: width(o, "width", 200)?,
                label: required_component(o, "label")?,
                label_visible: boolean(o, "label_visible", true)?,
                initial,
                max_length,
                multiline,
            }
        }
        "minecraft:boolean" => Control::Boolean {
            label: required_component(o, "label")?,
            initial: boolean(o, "initial", false)?,
            on_true: string_or(o, "on_true", "true")?,
            on_false: string_or(o, "on_false", "false")?,
        },
        "minecraft:single_option" => {
            let list = o.get("options").ok_or("No key options in MapLike")?.as_array().ok_or("Not a list: options")?;
            let options = list
                .iter()
                .map(|e| match e {
                    Json::String(id) => Ok(OptionEntry { id: id.clone(), display: None, initial: false }),
                    Json::Object(e) => Ok(OptionEntry {
                        id: string(e, "id")?,
                        display: optional_component(e, "display")?,
                        initial: boolean(e, "initial", false)?,
                    }),
                    other => Err(format!("Not a string or map: {other}")),
                })
                .collect::<Result<Vec<_>>>()?;
            if options.is_empty() {
                return Err("List must have contents".into());
            }
            if options.iter().filter(|e| e.initial).count() > 1 {
                return Err("Multiple initial values".into());
            }
            Control::SingleOption {
                width: width(o, "width", 200)?,
                options,
                label: required_component(o, "label")?,
                label_visible: boolean(o, "label_visible", true)?,
            }
        }
        "minecraft:number_range" => {
            let start = float(o, "start")?.ok_or("No key start in MapLike")?;
            let end = float(o, "end")?.ok_or("No key end in MapLike")?;
            let initial = float(o, "initial")?;
            let step = float(o, "step")?;
            if let Some(s) = step
                && s <= 0.0
            {
                return Err(format!("Value must be positive: {s}"));
            }
            if let Some(i) = initial {
                let (i, min, max) = (f64::from(i), f64::from(start.min(end)), f64::from(start.max(end)));
                if i < min || i > max {
                    return Err(format!("Initial value {i} is outside of range [{min}, {max}]"));
                }
            }
            Control::NumberRange {
                width: width(o, "width", 200)?,
                label: required_component(o, "label")?,
                label_format: string_or(o, "label_format", "options.generic_value")?,
                range: Range { start, end, initial, step },
            }
        }
        other => {
            return Err(format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:input_control_type]: {other}"
            ));
        }
    };
    Ok(Input { key, control })
}

impl Control {
    /// The value a control starts with.
    pub fn initial_value(&self) -> Value {
        match self {
            Control::Text { initial, .. } => Value::Text(initial.clone()),
            Control::Boolean { initial, on_true, on_false, .. } => {
                Value::Boolean { on: *initial, text: if *initial { on_true } else { on_false }.clone() }
            }
            Control::SingleOption { options, .. } => {
                Value::Choice(options.iter().find(|e| e.initial).unwrap_or(&options[0]).id.clone())
            }
            Control::NumberRange { range, .. } => Value::Number(range.scaled(range.initial_slider())),
        }
    }
}

#[cfg(test)]
mod tests;
