//! Components that outlive the command that created them. Keep translations,
//! key binds, styles and events in component form. Only contents that need
//! the server (selectors, scores and NBT) become fixed when resolved.

use serde_json::{Map, Value, json};

use super::{Content, DEPTH_LIMIT, NbtSource, RESOLVED_LIMIT, ScoreName};
use crate::agent::PermissionLevel;
use crate::commands::reader::Position;
use crate::commands::selector::Selector;
use crate::commands::{Server, Source, Target};
use crate::entity::Rng;
use crate::mods::limits::{COMMAND_WORK_FUEL, READ_FUEL};
use crate::nbt::{Compound, Tag};
use crate::text::Text;

pub(crate) fn formatted_score(board: &crate::scoreboard::Scoreboard, holder: &str, objective: &str) -> Text {
    let Some(o) = board.objective(objective) else { return Text::new() };
    let Some(score) = board.score(holder, objective) else { return Text::new() };
    let format = score.format.as_ref().unwrap_or(o.format_or(&crate::scoreboard::NO_STYLE));
    format.format_text(score.value)
}

/// The JSON reader accepts 127 compound/list levels, including the
/// fields around the component in a saved stack.
const STACK_DEPTH: u8 = 3;

/// Parse with the same codec as chat, without rendering the component.
/// Normalize the two shorthand forms and SNBT style bytes so a page or
/// lore line reads back the same through JSON, NBT and the save format.
pub(crate) fn component(value: Value) -> Result<Value, String> {
    component_at_depth(value, STACK_DEPTH)
}

/// Reserve the enclosing objects and lists of this component's save format.
pub(crate) fn component_at_depth(mut value: Value, depth: u8) -> Result<Value, String> {
    if !fits_json(&value, depth) {
        return Err("Too deeply nested for a saved component".into());
    }
    super::from_value(&value, &[], 0)?;
    normalize(&mut value)?;
    if !fits_json(&value, depth) {
        return Err("Too deeply nested for a saved component".into());
    }
    Ok(value)
}

// Normalizing arrays and inserting interpreted NBT can each add nesting
// to an otherwise legal input.
fn fits_json(value: &Value, depth: u8) -> bool {
    match value {
        Value::Array(a) => depth < 127 && a.iter().all(|v| fits_json(v, depth + 1)),
        Value::Object(o) => depth < 127 && o.values().all(|v| fits_json(v, depth + 1)),
        _ => true,
    }
}

fn normalize(value: &mut Value) -> Result<(), String> {
    match value {
        Value::String(_) => Ok(()),
        Value::Array(parts) => {
            for part in parts.iter_mut() {
                normalize(part)?;
            }
            let mut parts = std::mem::take(parts).into_iter();
            let mut root = parts.next().ok_or("List must have contents")?;
            append(&mut root, parts);
            *value = root;
            Ok(())
        }
        Value::Object(o) => {
            let kind = super::content_type(o)?;
            // Preserve an explicit type when several content keys compete.
            if o.contains_key("type") {
                let ty = o.remove("type").unwrap();
                if super::content_type(o).ok() != Some(kind) {
                    o.insert("type".into(), ty);
                }
            }
            for key in ["bold", "italic", "underlined", "strikethrough", "obfuscated"] {
                if let Some(b) = super::boolean(o, key)? {
                    o.insert(key.into(), Value::Bool(b));
                }
            }
            if let Some(extra) = o.get_mut("extra") {
                if !extra.is_array() {
                    *extra = Value::Array(vec![extra.take()]);
                }
                let parts = extra.as_array_mut().ok_or("extra must be a list")?;
                for part in parts {
                    normalize(part)?;
                }
            }
            if let Some(hover) = o.get_mut("hover_event")
                && hover["action"] == "show_text"
            {
                normalize(&mut hover["value"])?;
            }
            match kind {
                "translatable" => {
                    if let Some(args) = o.get_mut("with").and_then(Value::as_array_mut) {
                        for arg in args.iter_mut().filter(|a| !a.is_number() && !a.is_boolean()) {
                            normalize(arg)?;
                        }
                    }
                }
                "selector" | "nbt" => {
                    if let Some(separator) = o.get_mut("separator") {
                        normalize(separator)?;
                    }
                    if kind == "nbt" {
                        if let Some(source) = o.remove("source") {
                            let key = source.as_str().ok_or("Expected a data source")?;
                            if !matches!(key, "block" | "entity" | "storage") || !o.contains_key(key) {
                                return Err(format!("Invalid NBT data source: {key}"));
                            }
                            for other in ["block", "entity", "storage"] {
                                if key != other {
                                    o.remove(other);
                                }
                            }
                        }
                        for key in ["interpret", "plain"] {
                            if let Some(b) = super::boolean(o, key)? {
                                o.insert(key.into(), Value::Bool(b));
                            }
                        }
                        if o.get("interpret") == Some(&Value::Bool(true)) && o.get("plain") == Some(&Value::Bool(true))
                        {
                            return Err("'interpret' and 'plain' flags can't be both on".into());
                        }
                    }
                }
                "object" => {
                    if let Some(fallback) = o.get_mut("fallback") {
                        normalize(fallback)?;
                    }
                }
                "text" if o.len() == 1 => *value = o.remove("text").unwrap(),
                _ => {}
            }
            Ok(())
        }
        _ => Err("Not a text component".into()),
    }
}

fn object(value: &mut Value) -> &mut Map<String, Value> {
    if value.is_string() {
        let text = value.take();
        *value = json!({"text":text});
    }
    value.as_object_mut().expect("a normalized component")
}

fn append(root: &mut Value, parts: impl IntoIterator<Item = Value>) {
    let mut parts = parts.into_iter().peekable();
    if parts.peek().is_some() {
        let extra = object(root).entry("extra").or_insert_with(|| Value::Array(Vec::new()));
        extra.as_array_mut().expect("normalized extra").extend(parts);
    }
}

/// The renderer wraps styled spans in an empty root. For one span,
/// restore it as the component root so a selector's own click, hover or
/// colour can override the corresponding part of the display name.
fn rendered(text: &Text) -> Value {
    let mut value = crate::text::to_json(text);
    if let Some(parts) = value.get_mut("extra").and_then(Value::as_array_mut)
        && parts.len() == 1
    {
        return parts.remove(0);
    }
    value
}

/// The real command world and gameplay loot contexts share the component
/// walk. Each supplies the entities and data it can see, without executing
/// any command embedded in a style.
pub(crate) trait Lookup {
    type Entity: Copy;
    /// The work it may take.
    fn budget(&self) -> u64 {
        crate::commands::run::BUDGET
    }
    /// The work of reading the NBT of one thing, besides its size.
    fn read(&self) -> u64 {
        0
    }
    fn current(&self) -> Option<Self::Entity>;
    fn select(&mut self, selector: &Selector, work: &mut u64) -> Result<Vec<Self::Entity>, Failure>;
    fn display(&self, entity: Self::Entity) -> Text;
    fn holder(&self, entity: Self::Entity) -> Option<String>;
    fn score(&self, holder: &str, objective: &str) -> Text;
    fn entity(&self, entity: Self::Entity) -> Option<Compound>;
    fn block(&self, pos: Position) -> Option<Compound>;
    fn storage(&self, id: &str) -> Option<Compound>;
}

pub(crate) struct Live<'s, 'a> {
    server: &'s Server<'a>,
    source: Source,
    rng: Rng,
}

impl<'s, 'a> Live<'s, 'a> {
    pub(crate) fn new(server: &'s Server<'a>, source: Source) -> Self {
        Self { server, source, rng: server.rng.clone() }
    }
}

impl Lookup for Live<'_, '_> {
    type Entity = Target;

    fn budget(&self) -> u64 {
        self.server.within()
    }

    fn read(&self) -> u64 {
        if self.server.for_mod() { READ_FUEL / COMMAND_WORK_FUEL } else { 0 }
    }

    fn current(&self) -> Option<Target> {
        self.source.entity
    }

    fn select(&mut self, selector: &Selector, work: &mut u64) -> Result<Vec<Target>, Failure> {
        if selector.uses_selector() && self.source.level < PermissionLevel::Gamemasters {
            return Err(Failure::Syntax);
        }
        let mut spent = 0;
        let found = selector.find_with(self.server, &self.source, &mut self.rng, &mut spent);
        *work += spent;
        if self.server.for_mod() {
            *work += selector.slow() * spent;
        }
        Ok(found)
    }

    fn display(&self, entity: Target) -> Text {
        self.server.display_text(entity)
    }

    fn holder(&self, entity: Target) -> Option<String> {
        self.server.holder_name(entity)
    }

    fn score(&self, holder: &str, objective: &str) -> Text {
        self.server.score_text(holder, objective)
    }

    fn entity(&self, entity: Target) -> Option<Compound> {
        Some(self.server.entity_data(entity))
    }

    fn block(&self, pos: Position) -> Option<Compound> {
        let l = self.server.level_of(self.source.dimension)?;
        let p = pos.block(&self.server.at(&self.source));
        crate::commands::block_nbt::block_data(self.server.levels[l].world, p)
    }

    fn storage(&self, id: &str) -> Option<Compound> {
        self.server.storage.as_ref().map(|s| s.get(id))
    }
}

/// A syntax error keeps just the affected component. An expansion that
/// exceeds a book limit discards the whole attempted rewrite.
#[derive(Debug)]
pub(crate) enum Failure {
    Syntax,
    TooLarge,
}

pub(crate) struct Resolver<L> {
    lookup: L,
    nbt_count: usize,
    work: u64,
    budget: u64,
    // Bound intermediate output as well as the final saved field, e.g.
    // when a large separator is repeated once per selected entity.
    expanded: usize,
}

impl<L: Lookup> Resolver<L> {
    pub(crate) fn new(lookup: L) -> Self {
        let budget = lookup.budget();
        Self { lookup, nbt_count: 0, work: 0, budget, expanded: 0 }
    }

    /// What it did so far.
    pub(crate) fn work(&self) -> u64 {
        self.work
    }

    pub(crate) fn resolve(&mut self, v: Value) -> Result<Value, Failure> {
        self.expanded = 0;
        let resolved = self.visit(v, 0)?;
        fits_json(&resolved, STACK_DEPTH).then_some(resolved).ok_or(Failure::TooLarge)
    }

    pub(crate) fn lines(&mut self, lines: &[Value]) -> Vec<String> {
        let mut bytes = 0usize;
        lines
            .iter()
            .map(|line| {
                let result = if bytes < crate::inventory::components::MAX_FIELD {
                    self.resolve(line.clone()).unwrap_or_else(|_| line.clone())
                } else {
                    line.clone()
                };
                let json = result.to_string();
                bytes = bytes.saturating_add(json.len());
                json
            })
            .collect()
    }

    fn spend(&mut self, amount: u64) -> Result<(), Failure> {
        self.work = self.work.saturating_add(amount);
        if self.work > self.budget {
            return Err(Failure::TooLarge);
        }
        Ok(())
    }

    fn expand(&mut self, bytes: usize) -> Result<(), Failure> {
        self.expanded = self.expanded.saturating_add(bytes);
        if self.expanded > crate::text::EXPANDED_LIMIT {
            return Err(Failure::TooLarge);
        }
        Ok(())
    }

    fn select(&mut self, selector: &Selector) -> Result<Vec<L::Entity>, Failure> {
        let found = self.lookup.select(selector, &mut self.work)?;
        self.spend(0)?;
        Ok(found)
    }

    fn visit(&mut self, mut value: Value, depth: usize) -> Result<Value, Failure> {
        self.spend(1)?;
        if depth > DEPTH_LIMIT {
            return Ok(value);
        }
        let Value::Object(o) = &mut value else { return Ok(value) };
        let kind = super::content_type(o).map_err(|_| Failure::Syntax)?;
        let mut result = match kind {
            "selector" | "score" | "nbt" => {
                let separator = o.remove("separator").map(|v| self.visit(v, depth + 1)).transpose()?;
                let dynamic = super::content(o, &[], 0).map_err(|_| Failure::Syntax)?;
                let mut result = match dynamic {
                    Content::Selector { selector, .. } => {
                        let found = self.select(&selector)?;
                        let separator = separator.unwrap_or_else(|| json!({"text":", ", "color":"gray"}));
                        let mut parts = Vec::new();
                        for target in found {
                            let name = rendered(&self.lookup.display(target));
                            self.expand(name.to_string().len())?;
                            parts.push(name);
                        }
                        self.join(parts, separator, true)?
                    }
                    Content::Score { name, objective } => {
                        let fallback = o["score"]["name"].as_str().ok_or(Failure::Syntax)?;
                        let holder = match name {
                            ScoreName::Wildcard => self.lookup.current().and_then(|t| self.lookup.holder(t)),
                            ScoreName::Name(n) => {
                                // A literal can name an online player (whose
                                // canonical case supplies the score holder).
                                // Otherwise keep the literal fake holder.
                                if let Ok(s) = super::selector(&n, &[])
                                    && let [target] = self.select(&s)?[..]
                                {
                                    self.lookup.holder(target)
                                } else {
                                    Some(n)
                                }
                            }
                            ScoreName::Selector(s) => match self.select(&s)?[..] {
                                [] => None,
                                [t] => self.lookup.holder(t),
                                _ => return Err(Failure::Syntax),
                            },
                        };
                        let text = self.lookup.score(holder.as_deref().unwrap_or(fallback), &objective);
                        let value = rendered(&text);
                        self.expand(value.to_string().len())?;
                        value
                    }
                    Content::Nbt { source, path, interpret, .. } => {
                        let plain = o.get("plain").and_then(Value::as_bool).unwrap_or(false);
                        let parts = self.nbt(source, path, interpret, plain, depth + 1)?;
                        self.join(parts, separator.unwrap_or_else(|| json!(", ")), false)?
                    }
                    _ => unreachable!(),
                };
                let mut extra = o.remove("extra");
                let style = super::style(o, &[], 0).map_err(|_| Failure::Syntax)?;
                if !style.style.is_empty() {
                    style.style.write_json(object(&mut result));
                }
                if let Some(hover) = o.remove("hover_event") {
                    object(&mut result).insert("hover_event".into(), hover);
                }
                if let Some(Value::Array(parts)) = extra.as_mut() {
                    self.children(parts, depth)?;
                    append(&mut result, std::mem::take(parts));
                }
                result
            }
            _ => {
                if kind == "translatable"
                    && let Some(args) = o.get_mut("with").and_then(Value::as_array_mut)
                {
                    self.children(args, depth)?;
                }
                if kind == "object"
                    && let Some(fallback) = o.get_mut("fallback")
                {
                    *fallback = self.visit(fallback.take(), depth + 1)?;
                }
                if let Some(parts) = o.get_mut("extra").and_then(Value::as_array_mut) {
                    self.children(parts, depth)?;
                }
                value
            }
        };
        if let Some(hover) = result.get_mut("hover_event")
            && hover["action"] == "show_text"
        {
            hover["value"] = self.visit(hover["value"].take(), depth + 1)?;
        }
        Ok(result)
    }

    fn children(&mut self, parts: &mut [Value], depth: usize) -> Result<(), Failure> {
        for part in parts {
            *part = self.visit(part.take(), depth + 1)?;
        }
        Ok(())
    }

    fn join(&mut self, parts: Vec<Value>, separator: Value, selector: bool) -> Result<Value, Failure> {
        let size = parts.len();
        if size == 0 {
            return Ok(json!(""));
        }
        self.expand(separator.to_string().len().saturating_mul(size - 1))?;
        let mut parts = parts.into_iter();
        let mut result = parts.next().unwrap();
        if size > 1 {
            // formatList starts with an empty root. NBT instead appends
            // each separator and value to the first resolved component.
            if selector {
                result = json!({"text":"", "extra":[result]});
            }
            append(&mut result, parts.flat_map(|p| [separator.clone(), p]));
        }
        Ok(result)
    }

    fn nbt(
        &mut self,
        source: NbtSource,
        path: super::NbtPath,
        interpret: bool,
        plain: bool,
        depth: usize,
    ) -> Result<Vec<Value>, Failure> {
        let mut parts = Vec::new();
        if self.nbt_count > RESOLVED_LIMIT {
            return Ok(parts);
        }
        self.nbt_count += 1;
        let mut read = |resolver: &mut Self, data: Option<Compound>| -> Result<(), Failure> {
            let Some(data) = data else { return Ok(()) };
            resolver.spend(resolver.lookup.read() + data.weight())?;
            let values = path.get(&Tag::Compound(data)).unwrap_or_default();
            for tag in values {
                let part = if interpret {
                    let Ok(c) = component(crate::commands::stack_nbt::tag_json(&tag)) else { continue };
                    match resolver.visit(c, depth) {
                        Ok(part) => part,
                        Err(Failure::Syntax) => continue,
                        Err(e) => return Err(e),
                    }
                } else if plain {
                    Value::String(tag.pretty())
                } else {
                    rendered(&tag.pretty_text())
                };
                resolver.expand(part.to_string().len())?;
                parts.push(part);
            }
            Ok(())
        };
        match source {
            NbtSource::Entity(selector) => {
                for t in self.select(&selector)? {
                    read(self, self.lookup.entity(t))?;
                }
            }
            NbtSource::Storage(id) => read(self, self.lookup.storage(&id))?,
            NbtSource::Block(pos) => read(self, self.lookup.block(pos))?,
        }
        Ok(parts)
    }
}
