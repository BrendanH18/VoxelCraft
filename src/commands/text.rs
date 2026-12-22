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
//! else the key). v1.8 Track 5: a component resolves to styled
//! [`Text`](crate::text::Text) ([`Server::resolve_component`]), keeping
//! its colours, formats, events and key binds, which each reader's own
//! controls fill in when the text is shown.

use serde_json::Value;

use super::data::DataTarget;
use super::nbt_path::NbtPath;
use super::reader::{Parse, Position, Reader};
use super::selector::{ENTITIES, Selector};
use super::{Server, Source, Target};
use crate::nbt::Tag;
use crate::text::{HoverEvent, Text};

pub(crate) mod item;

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

/// A component's hover event before it is resolved.
#[derive(Clone, Debug)]
pub enum Hover {
    ShowText(Box<Component>),
    ShowItem { id: String, count: i32, components: Option<String> },
    ShowEntity { kind: String, uuid: String, name: Option<Box<Component>> },
}

/// A component's own style: Java's `Style`, with the hover event's text
/// still a component.
#[derive(Clone, Debug, Default)]
pub struct Style {
    /// Everything but the hover event.
    pub style: crate::text::Style,
    pub hover: Option<Hover>,
}

impl std::ops::Deref for Style {
    type Target = crate::text::Style;
    fn deref(&self) -> &crate::text::Style {
        &self.style
    }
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

    /// The component's own style, even if it has no characters or the
    /// first visible character is in a child with a different style.
    pub(crate) fn root_style(&self) -> crate::text::Style {
        let mut style = self.style.style.clone();
        style.hover = self.style.hover.as_ref().map(|h| std::sync::Arc::new(hover_unresolved(h)));
        style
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

fn content_type(o: &serde_json::Map<String, Value>) -> Result<&'static str, String> {
    // `createLegacyComponentMatcher`: `type` first, else the first key found.
    match string(o, "type")? {
        Some(t) => TYPES.into_iter().find(|kind| *kind == t).ok_or_else(|| format!("Unknown content type: {t}")),
        None => {
            let keys = ["text", "translate", "score", "selector", "keybind", "nbt", "object"];
            let found = keys.into_iter().zip(TYPES).find(|(k, _)| o.contains_key(*k));
            found.map(|(_, t)| t).ok_or_else(|| format!("No content key in {}", Value::Object(o.clone())))
        }
    }
}

fn content(o: &serde_json::Map<String, Value>, players: &[String], depth: usize) -> Result<Content, String> {
    let kind = content_type(o)?;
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
                // ScoreContents uses either a compilable selector or a
                // literal holder. An unparseable selector can be a name.
                n if n.starts_with('@') => {
                    selector(n, players).map(ScoreName::Selector).unwrap_or_else(|_| ScoreName::Name(n.to_string()))
                }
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
            if !r.done() {
                return Err(format!("Invalid NBT path: {text}"));
            }
            let ty = string(o, "source")?
                .or_else(|| ["entity", "block", "storage"].into_iter().find(|k| o.contains_key(*k)));
            let source = match ty {
                Some("entity") => NbtSource::Entity(selector(need(o, "entity")?, players)?),
                Some("block") => {
                    let pos = need(o, "block")?;
                    let mut r = Reader::new(pos, players);
                    let block = Position::parse(&mut r, false, true).map_err(|e| e.message)?;
                    if !r.done() {
                        return Err(format!("Invalid block position: {pos}"));
                    }
                    NbtSource::Block(block)
                }
                Some("storage") => {
                    let id = super::function::identifier(need(o, "storage")?).ok_or("Invalid ID")?;
                    NbtSource::Storage(id)
                }
                _ => return Err("Need one of block, entity or storage".into()),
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

fn style(o: &serde_json::Map<String, Value>, players: &[String], depth: usize) -> Result<Style, String> {
    let color = string(o, "color")?.map(crate::text::parse_color).transpose()?;
    let shadow_color = o.get("shadow_color").map(crate::text::argb).transpose()?;
    let click = match o.get("click_event") {
        None => None,
        Some(Value::Object(e)) => Some(std::sync::Arc::new(crate::text::ClickEvent::from_json(e)?)),
        Some(other) => return Err(format!("Not a map: {other}")),
    };
    let hover = match o.get("hover_event") {
        None => None,
        Some(Value::Object(e)) => Some(match need(e, "action")? {
            "show_text" => {
                let value = e.get("value").ok_or("No key value in hover_event")?;
                Hover::ShowText(Box::new(from_value(value, players, depth + 1)?))
            }
            "show_item" => {
                let count = match e.get("count") {
                    None => 1,
                    Some(c) => {
                        c.as_i64().filter(|c| (1..=99).contains(c)).ok_or("Value must be within range [1;99]")? as i32
                    }
                };
                let components = e.get("components").filter(|c| c.is_object()).map(Value::to_string);
                Hover::ShowItem { id: namespaced(need(e, "id")?)?, count, components }
            }
            "show_entity" => {
                let uuid = crate::text::uuid_text(e.get("uuid").ok_or("No key uuid in hover_event")?)?;
                let name = e.get("name").map(|n| from_value(n, players, depth + 1).map(Box::new)).transpose()?;
                Hover::ShowEntity { kind: namespaced(need(e, "id")?)?, uuid, name }
            }
            action => return Err(format!("Unknown hover action: {action}")),
        }),
        Some(other) => return Err(format!("Not a map: {other}")),
    };
    let font = string(o, "font")?.map(namespaced).transpose()?;
    Ok(Style {
        style: crate::text::Style {
            color,
            shadow_color,
            bold: boolean(o, "bold")?,
            italic: boolean(o, "italic")?,
            underlined: boolean(o, "underlined")?,
            strikethrough: boolean(o, "strikethrough")?,
            obfuscated: boolean(o, "obfuscated")?,
            click,
            hover: None,
            insertion: string(o, "insertion")?.map(std::sync::Arc::from),
            font: font.as_deref().map(std::sync::Arc::from),
        },
        hover,
    })
}

/// `Style.Serializer.CODEC` alone (`StyleArgument`): the style keys of an
/// SNBT compound, its hover text unresolved.
pub fn style_of(v: &Value) -> Result<crate::text::Style, String> {
    let Value::Object(o) = v else { return Err("Not a compound".into()) };
    let parsed = style(o, &[], 0)?;
    let mut out = parsed.style;
    out.hover = parsed.hover.as_ref().map(|h| std::sync::Arc::new(hover_unresolved(h)));
    Ok(out)
}

/// `Identifier.CODEC`: an id with `minecraft:` when it names no namespace.
fn namespaced(id: &str) -> Result<String, String> {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let ok = |s: &str, extra: &str| {
        s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-.".contains(&b) || extra.as_bytes().contains(&b)
        })
    };
    if !ok(namespace, "") || !ok(path, "/") {
        return Err(format!("Non [a-z0-9/._-] character in path of location: {id}"));
    }
    Ok(format!("{}:{path}", if namespace.is_empty() { "minecraft" } else { namespace }))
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
            // A repeated argument can't grow the text without bound.
            if out.len() > crate::text::EXPANDED_LIMIT {
                return None;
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
pub(super) struct Budget {
    nbt_values: usize,
    /// v1.13 Track 13: the blocks, storages and entities whose NBT it may
    /// still read, and the bytes it may still make. Commands have no such
    /// limit, as in Java; a mod's text has.
    reads: usize,
    bytes: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self::new(usize::MAX, usize::MAX)
    }
}

impl Budget {
    pub(super) fn new(reads: usize, bytes: usize) -> Self {
        Self { nbt_values: 0, reads, bytes }
    }

    pub(super) fn reads_left(&self) -> usize {
        self.reads
    }

    fn read(&mut self, n: usize) -> Result<(), String> {
        self.reads = self.reads.checked_sub(n).ok_or("The text reads the NBT of too many things")?;
        Ok(())
    }

    /// Refuses a translation before it is made: a template can repeat an
    /// argument for every four bytes of its own.
    fn translates(&self, template: &str, args: &[Text]) -> Result<(), String> {
        let places = template.bytes().filter(|&b| b == b'%').count();
        let longest = args.iter().map(|a| a.len()).max().unwrap_or(0);
        if places.saturating_mul(longest) > self.bytes { Err("The text is too long".into()) } else { Ok(()) }
    }

    /// Counts text just made, which a component above may repeat.
    fn made(&mut self, text: &str) -> Result<(), String> {
        self.bytes = self.bytes.checked_sub(text.len()).ok_or("The text is too long")?;
        Ok(())
    }
}

impl Server<'_> {
    /// `ComponentUtils.resolve` for `player` (`withEntityOverride`), as plain
    /// text with Java's default key names.
    pub fn resolve_text(&mut self, c: &Component, source: &Source, player: Option<Target>) -> Result<String, String> {
        Ok(self.resolve_component(c, source, player)?.with_keys(keybind).into_owned().into_string())
    }

    /// v1.8 Track 5: `ComponentUtils.resolve` for `player`
    /// (`withEntityOverride`): the component as styled text, its scores,
    /// selectors and NBT read now, its key binds left for the reader.
    pub fn resolve_component(
        &mut self,
        c: &Component,
        source: &Source,
        player: Option<Target>,
    ) -> Result<Text, String> {
        self.resolve_within(c, source, player, &mut Budget::default())
    }

    /// v1.13 Track 13: [`Self::resolve_component`] with limits of its own.
    pub(super) fn resolve_within(
        &mut self,
        c: &Component,
        source: &Source,
        player: Option<Target>,
        budget: &mut Budget,
    ) -> Result<Text, String> {
        self.resolve_at(c, source, player, 0, budget)
    }

    fn resolve_at(
        &mut self,
        c: &Component,
        source: &Source,
        player: Option<Target>,
        depth: usize,
        budget: &mut Budget,
    ) -> Result<Text, String> {
        if depth > DEPTH_LIMIT {
            // `STOP_PROCESSING_AND_COPY_REMAINING`: the rest as it is.
            return Ok(unresolved(c));
        }
        self.spend(1)?;
        // `resolveStyle`: a hover text is resolved like the component.
        let mut style = c.style.style.clone();
        style.hover = match &c.style.hover {
            None => None,
            Some(Hover::ShowText(value)) => {
                let value = self.resolve_at(value, source, player, depth + 1, budget)?;
                Some(std::sync::Arc::new(HoverEvent::ShowText(value)))
            }
            Some(other) => Some(std::sync::Arc::new(hover_unresolved(other))),
        };
        let mut out = Text::new();
        match &c.content {
            Content::Text(t) => {
                budget.made(t)?;
                out.push(t, &style);
            }
            Content::Translate { key, fallback, with } => {
                let template =
                    crate::dialog::text::translation(key).or_else(|| fallback.clone()).unwrap_or_else(|| key.clone());
                let mut args = Vec::with_capacity(with.len());
                for a in with {
                    args.push(match a {
                        Arg::Plain(s) => Text::plain(s.as_str()),
                        Arg::Component(c) => self.resolve_at(c, source, player, depth + 1, budget)?,
                    });
                }
                budget.translates(&template, &args)?;
                out = Text::translate(&template, &args, &style);
                budget.made(&out)?;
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
                if let Some(h) = holder {
                    // `withStyle`: the component's style over the number
                    // format's.
                    for span in self.score_text(&h, objective).spans() {
                        out.push(span.text, &style.apply_to(span.style));
                    }
                }
            }
            Content::Selector { selector, separator, .. } => {
                let found = self.optional(selector, source)?;
                // v1.13 Track 7: a mod pays for the names.
                self.mod_pays(|| 6 * found.len() as u64)?;
                // `ComponentUtils.DEFAULT_SEPARATOR`: a grey comma.
                let sep = match separator {
                    Some(s) => self.resolve_at(s, source, player, depth + 1, budget)?,
                    None => Text::colored(", ", crate::text::GRAY),
                };
                for (n, t) in found.iter().enumerate() {
                    if n > 0 {
                        budget.made(&sep)?;
                        out.append_under(&sep, &style);
                    }
                    let shown = self.display_text(*t);
                    budget.made(&shown)?;
                    out.append_under(&shown, &style);
                }
            }
            Content::Keybind(k) => out.append(&Text::keybind(k, &style)),
            Content::Nbt { path, source: from, interpret, separator } => {
                if budget.nbt_values <= RESOLVED_LIMIT {
                    budget.nbt_values += 1;
                    let values = self.nbt_values(source, from, path, budget)?;
                    // v1.13 Track 7: a few short components can each show a
                    // whole storage. Reading it has counted already, so only
                    // a mod pays for this too.
                    self.mod_pays(|| values.iter().map(Tag::weight).sum::<u64>() + 12 * values.len() as u64)?;
                    // `ComponentUtils.DEFAULT_NO_STYLE_SEPARATOR`.
                    let sep = match separator {
                        Some(s) => self.resolve_at(s, source, player, depth + 1, budget)?,
                        None => Text::plain(", "),
                    };
                    let mut first = true;
                    for tag in values {
                        let part = if *interpret {
                            // A value that isn't a component is skipped.
                            let json = super::stack_nbt::tag_json(&tag);
                            let Ok(c) = from_value(&json, &[], 0) else { continue };
                            self.resolve_at(&c, source, player, depth, budget)?
                        } else {
                            let value = match &tag {
                                Tag::String(s) => s.clone(),
                                other => other.to_snbt(),
                            };
                            budget.made(&value)?;
                            Text::plain(value)
                        };
                        if !std::mem::take(&mut first) {
                            budget.made(&sep)?;
                            out.append_under(&sep, &style);
                        }
                        out.append_under(&part, &style);
                    }
                }
            }
            Content::Object(fallback) => {
                if let Some(f) = fallback {
                    out.append_under(&self.resolve_at(f, source, player, depth + 1, budget)?, &style);
                }
            }
        }
        for e in &c.extra {
            out.append_under(&self.resolve_at(e, source, player, depth + 1, budget)?, &style);
        }
        Ok(out)
    }

    /// `ScoreContents.getScore`: the objective's formatted value, or
    /// nothing when there is no score.
    pub(super) fn score_text(&self, holder: &str, objective: &str) -> Text {
        item::formatted_score(self.board(), holder, objective)
    }

    /// `DataSource.getData` and the path's matches; nothing on any failure.
    fn nbt_values(
        &mut self,
        source: &Source,
        from: &NbtSource,
        path: &NbtPath,
        budget: &mut Budget,
    ) -> Result<Vec<Tag>, String> {
        let targets: Vec<DataTarget> = match from {
            NbtSource::Block(p) => vec![DataTarget::Block(*p)],
            NbtSource::Storage(id) => vec![DataTarget::Storage(id.clone())],
            NbtSource::Entity(s) => match self.optional(s, source) {
                Ok(found) => {
                    budget.read(found.len())?;
                    let mut out = Vec::new();
                    for t in found {
                        let data = self.entity_data(t);
                        out.extend(path.get(&Tag::Compound(data)).unwrap_or_default());
                    }
                    return Ok(out);
                }
                Err(_) => return Ok(Vec::new()),
            },
        };
        budget.read(targets.len())?;
        let mut out = Vec::new();
        for t in targets {
            let Ok(a) = self.accessor(source, &t) else { continue };
            let Ok(data) = self.data_of(&a) else { continue };
            out.extend(path.get(&Tag::Compound(data)).unwrap_or_default());
        }
        Ok(out)
    }
}

/// A hover event whose texts nothing resolves.
fn hover_unresolved(h: &Hover) -> HoverEvent {
    match h {
        Hover::ShowText(value) => HoverEvent::ShowText(unresolved(value)),
        Hover::ShowItem { id, count, components } => {
            HoverEvent::ShowItem { id: id.clone(), count: *count, components: components.clone() }
        }
        Hover::ShowEntity { kind, uuid, name } => {
            HoverEvent::ShowEntity { kind: kind.clone(), uuid: uuid.clone(), name: name.as_deref().map(unresolved) }
        }
    }
}

/// v1.8 Track 5: a component as styled text where nothing can resolve it
/// (a saved name, a LAN packet, a copy past the depth limit): `text`,
/// `translate` (from the language table), `keybind`, `object`'s fallback
/// and `extra` with their styles; a `selector` shows its own text and a
/// `score` or `nbt` nothing, as Java shows them unresolved.
pub fn unresolved(c: &Component) -> Text {
    let style = c.root_style();
    let mut out = Text::new();
    match &c.content {
        Content::Text(t) => out.push(t, &style),
        Content::Translate { key, fallback, with } => {
            let template =
                crate::dialog::text::translation(key).or_else(|| fallback.clone()).unwrap_or_else(|| key.clone());
            let args: Vec<Text> = with
                .iter()
                .map(|a| match a {
                    Arg::Plain(s) => Text::plain(s.as_str()),
                    Arg::Component(c) => unresolved(c),
                })
                .collect();
            out = Text::translate(&template, &args, &style);
        }
        Content::Selector { source, .. } => out.push(source, &style),
        Content::Keybind(k) => out.append(&Text::keybind(k, &style)),
        Content::Object(Some(fallback)) => out.append_under(&unresolved(fallback), &style),
        Content::Score { .. } | Content::Nbt { .. } | Content::Object(None) => {}
    }
    for e in &c.extra {
        out.append_under(&unresolved(e), &style);
    }
    out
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
