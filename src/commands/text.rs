//! v1.7 Track 6: Java 26.3's text components as `/tellraw` reads and sends
//! them (`ComponentSerialization`, `ComponentArgument`, `ComponentUtils
//! .resolve`).
//!
//! Every content type is read: `text`, `translatable`, `score`,
//! `selector`, `keybind`, `nbt` and `object`, with `extra` and the style
//! keys (`color`, `bold`, `italic`, `underlined`, `strikethrough`,
//! `obfuscated`, `font`, `insertion`, `shadow_color`, `click_event` and
//! `hover_event`). Resolving one turns it into the chat's text for one
//! player: scores, selectors and NBT are read from the server then,
//! translations from the resource packs' language (else the `fallback`,
//! else the key), and key binds name Java's default keys. The chat draws
//! plain text, so styles and events are checked and then dropped.

use serde_json::Value;

use super::data::DataTarget;
use super::nbt_path::NbtPath;
use super::reader::{Parse, Position, Reader};
use super::selector::{ENTITIES, Selector};
use super::{Server, Source, Target};
use crate::nbt::Tag;

/// `ResolutionContext`'s defaults: nesting resolved, and NBT values read.
const DEPTH_LIMIT: usize = 100;
const RESOLVED_LIMIT: usize = 65_536;
/// Past this the parse refuses (`ComponentSerialization`'s nesting is the
/// codec's stack in Java; this keeps ours bounded).
const PARSE_DEPTH: usize = 512;

/// Where an `nbt` component reads.
#[derive(Clone, Debug)]
pub enum NbtSource {
    Block(Position),
    Entity(Selector),
    Storage(String),
}

#[derive(Clone, Debug)]
pub enum Content {
    Text(String),
    Translate {
        key: String,
        fallback: Option<String>,
        with: Vec<Arg>,
    },
    /// `name` is `*` (the player it is for), a selector or a holder's name.
    Score {
        name: ScoreName,
        objective: String,
    },
    Selector {
        selector: Selector,
        source: String,
        separator: Option<Box<Component>>,
    },
    Keybind(String),
    Nbt {
        path: NbtPath,
        source: NbtSource,
        interpret: bool,
        separator: Option<Box<Component>>,
    },
    /// `object` (atlas sprites and player heads): drawn by Java as an
    /// image; the chat here shows its `fallback`, if any.
    Object(Option<Box<Component>>),
}

/// A `translatable`'s `with` entry: a component, or a number or boolean
/// shown as Java's `String.valueOf` shows it.
#[derive(Clone, Debug)]
pub enum Arg {
    Component(Box<Component>),
    Plain(String),
}

#[derive(Clone, Debug)]
pub enum ScoreName {
    Wildcard,
    Selector(Selector),
    Name(String),
}

/// What the chat would need to draw the style (kept for tests and for a
/// later chat that draws it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub color: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underlined: Option<bool>,
    pub strikethrough: Option<bool>,
    pub obfuscated: Option<bool>,
    pub click: Option<String>,
    pub hover: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Component {
    pub content: Content,
    pub style: Style,
    pub extra: Vec<Component>,
}

impl Component {
    pub fn text(s: impl Into<String>) -> Self {
        Self { content: Content::Text(s.into()), style: Style::default(), extra: Vec::new() }
    }
}

/// `ComponentArgument.textComponent`: SNBT (JSON is SNBT too).
pub fn parse_argument(r: &mut Reader) -> Parse<Component> {
    let start = r.at;
    if r.done() {
        return r.incomplete();
    }
    let (value, length) = match crate::agent::item_argument::snbt(r.rest()) {
        Ok(v) => v,
        Err(e) => return r.error_at(start, format!("Invalid chat component: {e}")),
    };
    match from_value(&value, r.players, 0) {
        Ok(c) => {
            r.at += length;
            Ok(c)
        }
        Err(e) => r.error_at(start, format!("Invalid chat component: {e}")),
    }
}

/// `ComponentSerialization.CODEC`: a string is text, a list is its first
/// entry with the rest appended, an object names its content by `type` or
/// by the key it has.
pub fn from_value(v: &Value, players: &[String], depth: usize) -> Result<Component, String> {
    if depth > PARSE_DEPTH {
        return Err("Too deeply nested".into());
    }
    match v {
        Value::String(s) => Ok(Component::text(s.clone())),
        Value::Array(parts) => {
            let mut parts = parts.iter();
            let first = parts.next().ok_or("List must have contents")?;
            let mut c = from_value(first, players, depth + 1)?;
            for p in parts {
                c.extra.push(from_value(p, players, depth + 1)?);
            }
            Ok(c)
        }
        Value::Object(o) => {
            let content = content(o, players, depth)?;
            let style = style(o, players, depth)?;
            let extra = match o.get("extra") {
                None => Vec::new(),
                Some(Value::Array(list)) if !list.is_empty() => {
                    list.iter().map(|e| from_value(e, players, depth + 1)).collect::<Result<_, _>>()?
                }
                Some(Value::Array(_)) => return Err("List must have contents".into()),
                Some(other) => vec![from_value(other, players, depth + 1)?],
            };
            Ok(Component { content, style, extra })
        }
        other => Err(format!("Not a string: {other}")),
    }
}

fn string<'a>(o: &'a serde_json::Map<String, Value>, key: &str) -> Result<Option<&'a str>, String> {
    match o.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(other) => Err(format!("Not a string: {other}")),
    }
}

fn need<'a>(o: &'a serde_json::Map<String, Value>, key: &str) -> Result<&'a str, String> {
    string(o, key)?.ok_or_else(|| format!("No key {key} in MapLike[{}]", Value::Object(o.clone())))
}

fn boolean(o: &serde_json::Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match o.get(key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        // SNBT's `1b` reaches here as a number.
        Some(Value::Number(n)) if n.as_i64().is_some() => Ok(Some(n.as_i64() != Some(0))),
        Some(other) => Err(format!("Not a boolean: {other}")),
    }
}

fn separator(
    o: &serde_json::Map<String, Value>,
    players: &[String],
    depth: usize,
) -> Result<Option<Box<Component>>, String> {
    o.get("separator").map(|s| from_value(s, players, depth + 1).map(Box::new)).transpose()
}

fn selector(text: &str, players: &[String]) -> Result<Selector, String> {
    let mut r = Reader::new(text, players);
    let s = Selector::parse(&mut r, ENTITIES).map_err(|e| e.message)?;
    if !r.done() {
        return Err(format!("Invalid selector: {text}"));
    }
    Ok(s)
}

const TYPES: [&str; 7] = ["text", "translatable", "score", "selector", "keybind", "nbt", "object"];

fn content(o: &serde_json::Map<String, Value>, players: &[String], depth: usize) -> Result<Content, String> {
    // `createLegacyComponentMatcher`: `type` first, else the first key found.
    let kind = match string(o, "type")? {
        Some(t) if TYPES.contains(&t) => t,
        Some(t) => return Err(format!("Unknown content type: {t}")),
        None => {
            let keys = ["text", "translate", "score", "selector", "keybind", "nbt", "object"];
            let found = keys.into_iter().zip(TYPES).find(|(k, _)| o.contains_key(*k));
            found.map(|(_, t)| t).ok_or_else(|| format!("No content key in {}", Value::Object(o.clone())))?
        }
    };
    Ok(match kind {
        "text" => Content::Text(need(o, "text")?.to_string()),
        "translatable" => {
            let with = match o.get("with") {
                None => Vec::new(),
                Some(Value::Array(list)) => list
                    .iter()
                    .map(|a| match a {
                        Value::Number(n) => Ok(Arg::Plain(java_number(n))),
                        Value::Bool(b) => Ok(Arg::Plain(b.to_string())),
                        other => from_value(other, players, depth + 1).map(|c| Arg::Component(Box::new(c))),
                    })
                    .collect::<Result<_, String>>()?,
                Some(other) => return Err(format!("Not a list: {other}")),
            };
            let fallback = string(o, "fallback")?.map(str::to_string);
            Content::Translate { key: need(o, "translate")?.to_string(), fallback, with }
        }
        "score" => {
            let Some(Value::Object(score)) = o.get("score") else {
                return Err("No key score".into());
            };
            let name = need(score, "name")?;
            let name = match name {
                "*" => ScoreName::Wildcard,
                n if n.starts_with('@') => ScoreName::Selector(selector(n, players)?),
                n => ScoreName::Name(n.to_string()),
            };
            Content::Score { name, objective: need(score, "objective")?.to_string() }
        }
        "selector" => {
            let text = need(o, "selector")?;
            Content::Selector {
                selector: selector(text, players)?,
                source: text.to_string(),
                separator: separator(o, players, depth)?,
            }
        }
        "keybind" => Content::Keybind(need(o, "keybind")?.to_string()),
        "nbt" => {
            let text = need(o, "nbt")?;
            let mut r = Reader::new(text, players);
            let path = NbtPath::parse(&mut r).map_err(|e| e.message)?;
            let source = if let Some(pos) = string(o, "block")? {
                let mut r = Reader::new(pos, players);
                NbtSource::Block(Position::parse(&mut r, false, true).map_err(|e| e.message)?)
            } else if let Some(s) = string(o, "entity")? {
                NbtSource::Entity(selector(s, players)?)
            } else if let Some(id) = string(o, "storage")? {
                let id = super::function::identifier(id).ok_or("Invalid ID")?;
                NbtSource::Storage(id)
            } else {
                return Err("Need one of block, entity or storage".into());
            };
            Content::Nbt {
                path,
                source,
                interpret: boolean(o, "interpret")?.unwrap_or(false),
                separator: separator(o, players, depth)?,
            }
        }
        _ => Content::Object(o.get("fallback").map(|f| from_value(f, players, depth + 1).map(Box::new)).transpose()?),
    })
}

const CLICKS: [(&str, &str); 8] = [
    ("open_url", "url"),
    ("open_file", "path"),
    ("run_command", "command"),
    ("suggest_command", "command"),
    ("change_page", "page"),
    ("copy_to_clipboard", "value"),
    ("show_dialog", "dialog"),
    ("custom", "id"),
];

fn style(o: &serde_json::Map<String, Value>, players: &[String], depth: usize) -> Result<Style, String> {
    let color = match string(o, "color")? {
        Some(c) => Some(crate::scoreboard::parse_color(c).ok_or_else(|| format!("Invalid color name: {c}"))?),
        None => None,
    };
    let click = match o.get("click_event") {
        None => None,
        Some(Value::Object(e)) => {
            let action = need(e, "action")?;
            let (_, key) =
                CLICKS.iter().find(|(a, _)| *a == action).ok_or_else(|| format!("Unknown click action: {action}"))?;
            if !e.contains_key(*key) {
                return Err(format!("No key {key} in click_event"));
            }
            Some(action.to_string())
        }
        Some(other) => return Err(format!("Not a map: {other}")),
    };
    let hover = match o.get("hover_event") {
        None => None,
        Some(Value::Object(e)) => {
            let action = need(e, "action")?;
            match action {
                "show_text" => {
                    from_value(e.get("value").ok_or("No key value in hover_event")?, players, depth + 1)?;
                }
                "show_item" => {
                    need(e, "id")?;
                }
                "show_entity" => {
                    need(e, "id")?;
                    e.get("uuid").ok_or("No key uuid in hover_event")?;
                }
                _ => return Err(format!("Unknown hover action: {action}")),
            }
            Some(action.to_string())
        }
        Some(other) => return Err(format!("Not a map: {other}")),
    };
    string(o, "font")?;
    string(o, "insertion")?;
    Ok(Style {
        color,
        bold: boolean(o, "bold")?,
        italic: boolean(o, "italic")?,
        underlined: boolean(o, "underlined")?,
        strikethrough: boolean(o, "strikethrough")?,
        obfuscated: boolean(o, "obfuscated")?,
        click,
        hover,
    })
}

/// `String.valueOf` of a whole or decimal SNBT number.
fn java_number(n: &serde_json::Number) -> String {
    match n.as_i64() {
        Some(i) => i.to_string(),
        None => crate::nbt::java_double(n.as_f64().unwrap_or(0.0)),
    }
}

/// `TranslatableContents.decomposeTemplate`'s `%s`, `%n$s` and `%%`. A
/// template it can't read shows as itself (`TranslatableFormatException`
/// leaves the key's text).
pub fn format(template: &str, args: &[String]) -> String {
    let try_format = || -> Option<String> {
        let mut out = String::new();
        let mut next = 0;
        let mut chars = template.char_indices().peekable();
        while let Some((_, c)) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            let mut spec = String::new();
            loop {
                let (_, d) = chars.next()?;
                spec.push(d);
                if d == '%' || d == 's' {
                    break;
                }
                if !(d.is_ascii_digit() || d == '$') {
                    return None;
                }
            }
            match spec.as_str() {
                "%" => out.push('%'),
                "s" => {
                    out += args.get(next)?;
                    next += 1;
                }
                s => {
                    let n: usize = s.strip_suffix("$s")?.parse().ok()?;
                    out += args.get(n.checked_sub(1)?)?;
                }
            }
        }
        Some(out)
    };
    try_format().unwrap_or_else(|| template.to_string())
}

/// The en_us text of Java's default key binds (`KeybindResolver` reads the
/// player's own; this game's bindings live with the window).
pub fn keybind(key: &str) -> String {
    let name = match key {
        "key.attack" => "Left Button",
        "key.use" => "Right Button",
        "key.pickItem" => "Middle Button",
        "key.forward" => "W",
        "key.left" => "A",
        "key.back" => "S",
        "key.right" => "D",
        "key.jump" => "Space",
        "key.sneak" => "Left Shift",
        "key.sprint" => "Left Control",
        "key.drop" => "Q",
        "key.inventory" => "E",
        "key.chat" => "T",
        "key.playerlist" => "Tab",
        "key.command" => "/",
        "key.socialInteractions" => "P",
        "key.screenshot" => "F2",
        "key.togglePerspective" => "F5",
        "key.smoothCamera" => "Not Bound",
        "key.fullscreen" => "F11",
        "key.spectatorOutlines" => "Not Bound",
        "key.swapOffhand" => "F",
        "key.advancements" => "L",
        "key.quickActions" => "G",
        "key.saveToolbarActivator" => "C",
        "key.loadToolbarActivator" => "X",
        k if k.starts_with("key.hotbar.") => return k["key.hotbar.".len()..].to_string(),
        // Java shows an unknown bind's own name.
        k => return crate::resource_pack::lang::get(k).unwrap_or_else(|| k.to_string()),
    };
    name.to_string()
}

/// What one resolution has used of its limits.
#[derive(Default)]
struct Budget {
    nbt_values: usize,
}

impl Server<'_> {
    /// `ComponentUtils.resolve` for `player` (`withEntityOverride`), as plain
    /// text.
    pub fn resolve_text(&mut self, c: &Component, source: &Source, player: Option<Target>) -> Result<String, String> {
        let mut budget = Budget::default();
        self.resolve_at(c, source, player, 0, &mut budget)
    }

    fn resolve_at(
        &mut self,
        c: &Component,
        source: &Source,
        player: Option<Target>,
        depth: usize,
        budget: &mut Budget,
    ) -> Result<String, String> {
        if depth > DEPTH_LIMIT {
            // `STOP_PROCESSING_AND_COPY_REMAINING`: the rest as it is.
            return Ok(plain(c));
        }
        self.spend(1)?;
        let mut out = match &c.content {
            Content::Text(t) => t.clone(),
            Content::Translate { key, fallback, with } => {
                let template =
                    crate::resource_pack::lang::get(key).or_else(|| fallback.clone()).unwrap_or_else(|| key.clone());
                let mut args = Vec::with_capacity(with.len());
                for a in with {
                    args.push(match a {
                        Arg::Plain(s) => s.clone(),
                        Arg::Component(c) => self.resolve_at(c, source, player, depth + 1, budget)?,
                    });
                }
                format(&template, &args)
            }
            Content::Score { name, objective } => {
                let holder = match name {
                    ScoreName::Wildcard => player.and_then(|t| self.holder_name(t)),
                    ScoreName::Selector(s) => {
                        let found = self.optional(s, source)?;
                        match found[..] {
                            [] => None,
                            [one] => self.holder_name(one),
                            _ => {
                                return Err(
                                    "Only one entity is allowed, but the provided selector allows more than one".into(),
                                );
                            }
                        }
                    }
                    ScoreName::Name(n) => Some(n.clone()),
                };
                match holder {
                    Some(h) => self.score_text(&h, objective),
                    None => String::new(),
                }
            }
            Content::Selector { selector, separator, .. } => {
                let found = self.optional(selector, source)?;
                let sep = match separator {
                    Some(s) => self.resolve_at(s, source, player, depth + 1, budget)?,
                    None => ", ".into(),
                };
                found.iter().map(|t| self.name(*t)).collect::<Vec<_>>().join(&sep)
            }
            Content::Keybind(k) => keybind(k),
            Content::Nbt { path, source: from, interpret, separator } => {
                if budget.nbt_values > RESOLVED_LIMIT {
                    String::new()
                } else {
                    budget.nbt_values += 1;
                    let values = self.nbt_values(source, from, path);
                    let sep = match separator {
                        Some(s) => self.resolve_at(s, source, player, depth + 1, budget)?,
                        None => ", ".into(),
                    };
                    let mut parts = Vec::new();
                    for tag in values {
                        if *interpret {
                            // A value that isn't a component is skipped.
                            let json = super::stack_nbt::tag_json(&tag);
                            if let Ok(c) = from_value(&json, &[], 0) {
                                parts.push(self.resolve_at(&c, source, player, depth, budget)?);
                            }
                        } else {
                            parts.push(match &tag {
                                Tag::String(s) => s.clone(),
                                other => other.to_snbt(),
                            });
                        }
                    }
                    parts.join(&sep)
                }
            }
            Content::Object(fallback) => match fallback {
                Some(f) => self.resolve_at(f, source, player, depth + 1, budget)?,
                None => String::new(),
            },
        };
        for e in &c.extra {
            out += &self.resolve_at(e, source, player, depth + 1, budget)?;
        }
        Ok(out)
    }

    /// `ScoreContents.getScore`: the objective's formatted value, or
    /// nothing when there is no score.
    fn score_text(&self, holder: &str, objective: &str) -> String {
        let board = self.board();
        let Some(o) = board.objective(objective) else { return String::new() };
        let Some(score) = board.score(holder, objective) else { return String::new() };
        let format = score.format.as_ref().unwrap_or(o.format_or(&crate::scoreboard::NO_STYLE));
        format.format(score.value).0
    }

    /// `DataSource.getData` and the path's matches; nothing on any failure.
    fn nbt_values(&mut self, source: &Source, from: &NbtSource, path: &NbtPath) -> Vec<Tag> {
        let targets: Vec<DataTarget> = match from {
            NbtSource::Block(p) => vec![DataTarget::Block(*p)],
            NbtSource::Storage(id) => vec![DataTarget::Storage(id.clone())],
            NbtSource::Entity(s) => match self.optional(s, source) {
                Ok(found) => {
                    let mut out = Vec::new();
                    for t in found {
                        let data = self.entity_data(t);
                        out.extend(path.get(&Tag::Compound(data)).unwrap_or_default());
                    }
                    return out;
                }
                Err(_) => return Vec::new(),
            },
        };
        let mut out = Vec::new();
        for t in targets {
            let Ok(a) = self.accessor(source, &t) else { continue };
            let Ok(data) = self.data_of(&a) else { continue };
            out.extend(path.get(&Tag::Compound(data)).unwrap_or_default());
        }
        out
    }
}

/// A component's literal text, unresolved (`copy()` past the depth limit).
pub fn plain(c: &Component) -> String {
    let mut out = match &c.content {
        Content::Text(t) => t.clone(),
        Content::Translate { key, fallback, .. } => fallback.clone().unwrap_or_else(|| key.clone()),
        Content::Selector { source, .. } => source.clone(),
        Content::Keybind(k) => k.clone(),
        _ => String::new(),
    };
    for e in &c.extra {
        out += &plain(e);
    }
    out
}
