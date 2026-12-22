//! The function library: `.mcfunction` sources compiled into commands
//! (Java 26.3 `CommandFunction.fromLines`, `FunctionBuilder`,
//! `StringTemplate`, `MacroFunction`, `PlainTextFunction`) and the
//! function tags (`ServerFunctionLibrary` with `TagLoader`).
//!
//! The library is built from `(id, text)` pairs and `(id, json)` tag files;
//! finding them in data packs is the pack loader's work. A function that
//! doesn't compile is left out and its error kept in
//! [`FunctionLibrary::errors`], as Java logs "Failed to load function".

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use super::super::parse::{self, Cmd};
use super::super::reader::{Reader, SyntaxError};
use crate::agent::PermissionLevel;
use crate::mods::limits::{COMMAND_WORK_FUEL, LINE_FUEL};
use crate::nbt::{Compound, Tag};

/// `CommandFunction.checkCommandLineLength`'s limit.
const MOST_CHARS: usize = 2_000_000;

/// `MacroFunction.MAX_CACHE_ENTRIES`.
const MOST_CACHED: usize = 8;

/// The commands one call of a function runs, in order.
pub type Lines = Arc<[Arc<Cmd>]>;

/// `CommandSyntaxException.getMessage`: the message, then up to ten
/// characters before the cursor.
pub fn syntax_message(input: &str, e: &SyntaxError) -> String {
    let at = e.at.min(input.len());
    let cursor = input[..at].encode_utf16().count();
    let start = input[..at].char_indices().rev().nth(9).map_or(0, |(i, _)| i);
    let dots = if cursor > 10 { "..." } else { "" };
    format!("{} at position {cursor}: {dots}{}<--[HERE]", e.message, &input[start..at])
}

/// `CommandFunction.parseCommand` with the compilation context's
/// permission level (2, `functionCompilationPermissions`).
pub fn compile(line: &str) -> Result<Cmd, String> {
    let unknown = || {
        let e = SyntaxError { message: "Unknown or incomplete command. See below for error".into(), at: 0 };
        syntax_message(line, &e)
    };
    if !PermissionLevel::Gamemasters.allows(line) {
        return Err(unknown());
    }
    let cmd = parse::parse(&mut Reader::quiet(line)).map_err(|e| syntax_message(line, &e))?;
    if !cmd.allowed(PermissionLevel::Gamemasters) {
        return Err(unknown());
    }
    Ok(cmd)
}

/// `StringTemplate`: a macro line cut at its `$(name)` variables.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    segments: Vec<String>,
    variables: Vec<String>,
}

impl Template {
    /// `StringTemplate.fromString`.
    pub fn parse(input: &str) -> Result<Self, String> {
        let (mut segments, mut variables) = (Vec::new(), Vec::new());
        let mut start = 0;
        let mut index = input.find('$');
        while let Some(i) = index {
            if i != input.len() - 1 && input.as_bytes()[i + 1] == b'(' {
                segments.push(input[start..i].to_string());
                let Some(end) = input[i + 1..].find(')').map(|e| e + i + 1) else {
                    return Err("Unterminated macro variable".into());
                };
                let variable = &input[i + 2..end];
                if !variable.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    return Err(format!("Invalid macro variable name '{variable}'"));
                }
                variables.push(variable.to_string());
                start = end + 1;
                index = input[start..].find('$').map(|e| e + start);
            } else {
                index = input[i + 1..].find('$').map(|e| e + i + 1);
            }
        }
        if start == 0 {
            return Err("No variables in macro".into());
        }
        if start != input.len() {
            segments.push(input[start..].to_string());
        }
        Ok(Self { segments, variables })
    }

    pub fn variables(&self) -> &[String] {
        &self.variables
    }

    /// `StringTemplate.substitute`.
    pub fn substitute(&self, arguments: &[&str]) -> Result<String, String> {
        let mut out = String::new();
        for (segment, argument) in self.segments.iter().zip(arguments) {
            out.push_str(segment);
            out.push_str(argument);
            check_length(&out)?;
        }
        if self.segments.len() > self.variables.len()
            && let Some(last) = self.segments.last()
        {
            out.push_str(last);
        }
        check_length(&out)?;
        Ok(out)
    }
}

fn check_length(line: &str) -> Result<(), String> {
    let n = line.encode_utf16().count();
    if n > MOST_CHARS {
        let cut: String = line.chars().take(512).collect();
        return Err(format!("Command too long: {n} characters, contents: {cut}..."));
    }
    Ok(())
}

/// One line of a function.
#[derive(Clone, Debug)]
enum Entry {
    Plain(Arc<Cmd>),
    /// A `$` line, with the place of each of its variables among the
    /// function's parameters.
    Macro(Template, Vec<usize>),
}

/// A compiled `.mcfunction` (`PlainTextFunction` or `MacroFunction`).
#[derive(Debug)]
pub struct CommandFunction {
    pub id: String,
    entries: Vec<Entry>,
    /// A macro function's parameters, in the order its lines first name
    /// them; empty for a plain function.
    params: Vec<String>,
    /// A plain function's lines, ready to run.
    plain: Option<Lines>,
    /// A macro function's recent instantiations by their argument values, least recently used first (`MacroFunction`'s cache).
    cache: Mutex<Vec<(Vec<String>, Lines)>>,
}

impl Clone for CommandFunction {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            entries: self.entries.clone(),
            params: self.params.clone(),
            plain: self.plain.clone(),
            cache: Mutex::new(self.cache.lock().unwrap_or_else(PoisonError::into_inner).clone()),
        }
    }
}

/// `java.io.BufferedReader.lines`: lines end at `\n`, `\r` or `\r\n`.
fn split_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find(['\n', '\r']) {
            Some(i) => {
                out.push(&rest[..i]);
                let skip = if rest[i..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[i + skip..];
            }
            None => {
                out.push(rest);
                break;
            }
        }
    }
    out
}

/// `String.trim`: every character up to a space, from both ends.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// `StringReader.readUnquotedString`.
fn unquoted(s: &str) -> &str {
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))).unwrap_or(s.len());
    &s[..end]
}

impl CommandFunction {
    /// `CommandFunction.fromLines`.
    pub fn parse(id: &str, text: &str) -> Result<Self, String> {
        let lines = split_lines(text);
        let mut entries = Vec::new();
        let mut params: Vec<String> = Vec::new();
        let mut macros = false;
        let mut i = 0;
        while i < lines.len() {
            let number = i + 1;
            let mut line = java_trim(lines[i]).to_string();
            while line.ends_with('\\') {
                i += 1;
                let Some(next) = lines.get(i) else {
                    return Err("Line continuation at end of file".into());
                };
                line.pop();
                line.push_str(java_trim(next));
                check_length(&line)?;
            }
            i += 1;
            check_length(&line)?;
            match line.chars().next() {
                None | Some('#') => {}
                Some('/') => {
                    let rest = &line[1..];
                    if rest.starts_with('/') {
                        return Err(format!(
                            "Unknown or invalid command '{line}' on line {number} (if you intended to make a comment, use '#' not '//')"
                        ));
                    }
                    return Err(format!(
                        "Unknown or invalid command '{line}' on line {number} (did you mean '{}'? Do not use a preceding forwards slash.)",
                        unquoted(rest)
                    ));
                }
                Some('$') => {
                    let template = Template::parse(&line[1..])
                        .map_err(|e| format!("Can't parse function line {number}: '{}': {e}", &line[1..]))?;
                    let indices = template
                        .variables()
                        .iter()
                        .map(|v| match params.iter().position(|p| p == v) {
                            Some(i) => i,
                            None => {
                                params.push(v.clone());
                                params.len() - 1
                            }
                        })
                        .collect();
                    macros = true;
                    entries.push(Entry::Macro(template, indices));
                }
                Some(_) => {
                    let cmd = compile(&line).map_err(|e| format!("Whilst parsing command on line {number}: {e}"))?;
                    entries.push(Entry::Plain(Arc::new(cmd)));
                }
            }
        }
        let plain = (!macros).then(|| {
            entries.iter().filter_map(|e| if let Entry::Plain(c) = e { Some(c.clone()) } else { None }).collect()
        });
        Ok(Self { id: id.to_string(), entries, params, plain, cache: Mutex::new(Vec::new()) })
    }

    /// Whether this is a `MacroFunction`.
    pub fn is_macro(&self) -> bool {
        self.plain.is_none()
    }

    /// `CommandFunction.instantiate`: a plain function's lines, or a macro
    /// function's with `arguments` put in.
    pub fn instantiate(&self, arguments: Option<&Compound>) -> Result<Lines, String> {
        if let Some(lines) = &self.plain {
            return Ok(lines.clone());
        }
        let id = &self.id;
        let Some(arguments) = arguments else {
            return Err(format!("Missing arguments to function {id}"));
        };
        let mut values = Vec::with_capacity(self.params.len());
        for p in &self.params {
            let Some(tag) = arguments.get(p) else {
                return Err(format!("Missing argument {p} to function {id}"));
            };
            values.push(stringify(tag));
        }
        {
            let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(index) = cache.iter().position(|(key, _)| key == &values) {
                let entry = cache.remove(index);
                let lines = entry.1.clone();
                cache.push(entry);
                return Ok(lines);
            }
        }
        let mut lines = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            match entry {
                Entry::Plain(c) => lines.push(c.clone()),
                Entry::Macro(template, indices) => {
                    let chosen: Vec<&str> = indices.iter().map(|&i| values[i].as_str()).collect();
                    let command = template.substitute(&chosen)?;
                    let cmd = compile(&command).map_err(|e| {
                        format!("While instantiating macro {id}: Command '{command}' caused error: {e}")
                    })?;
                    lines.push(Arc::new(cmd));
                }
            }
        }
        let lines: Lines = lines.into();
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        // Another thread may have compiled the same arguments meanwhile:
        // keep its entry rather than adding a duplicate key.
        if let Some(index) = cache.iter().position(|(key, _)| key == &values) {
            let entry = cache.remove(index);
            cache.push(entry);
        } else {
            if cache.len() >= MOST_CACHED {
                cache.remove(0);
            }
            cache.push((values, lines.clone()));
        }
        Ok(lines)
    }

    /// The work a mod pays for reading its macro lines for new arguments: 8
    /// for each, and for the bytes there will be.
    pub(super) fn reading(&self, arguments: Option<&Compound>) -> u64 {
        let given = |p: &String| arguments.and_then(|a| a.get(p)).map_or(0, |tag| stringify(tag).len());
        let given: Vec<usize> = self.params.iter().map(given).collect();
        let (mut lines, mut bytes) = (0, given.iter().sum::<usize>() as u64);
        for entry in &self.entries {
            if let Entry::Macro(template, indices) = entry {
                lines += 1;
                bytes += template.segments.iter().map(String::len).sum::<usize>() as u64;
                bytes += indices.iter().map(|&i| given[i] as u64).sum::<u64>();
            }
        }
        8 * lines + bytes * LINE_FUEL / COMMAND_WORK_FUEL
    }

    #[cfg(test)]
    pub(super) fn cached(&self) -> usize {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

/// `MacroFunction.stringify`: numbers without their suffixes (decimals in
/// plain notation with at most 15 places), strings as they are, anything
/// else as SNBT.
pub fn stringify(tag: &Tag) -> String {
    match tag {
        Tag::Float(f) => decimal(f64::from(*f)),
        Tag::Double(d) => decimal(*d),
        Tag::Byte(n) => n.to_string(),
        Tag::Short(n) => n.to_string(),
        Tag::Long(n) => n.to_string(),
        Tag::String(s) => s.clone(),
        other => other.to_snbt(),
    }
}

/// `new DecimalFormat("#")` with 15 fraction digits, `Locale.ROOT`:
/// Java's shortest digits of the double, rounded half-even to 15 places,
/// without an exponent or trailing zeros.
pub fn decimal(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "∞" } else { "-∞" }.into();
    }
    // The shortest round-trip digits and the decimal exponent.
    let sci = format!("{:e}", v.abs());
    let (mantissa, exp) = sci.split_once('e').expect("an exponent");
    let exp: i32 = exp.parse().expect("an exponent");
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    // digits[0] is the 10^exp place.
    let mut int: Vec<u8> = Vec::new();
    let mut frac: Vec<u8> = Vec::new();
    for (k, d) in digits.iter().enumerate() {
        let place = exp - k as i32;
        if place >= 0 {
            int.push(*d);
        } else {
            let at = (-place - 1) as usize;
            if frac.len() < at {
                frac.resize(at, 0);
            }
            frac.push(*d);
        }
    }
    if exp >= 0 {
        let width = exp as usize + 1;
        int.resize(width, 0);
    }
    if frac.len() > 15 {
        let rest = &frac[15..];
        let first = rest[0];
        let beyond = rest[1..].iter().any(|d| *d != 0);
        frac.truncate(15);
        let last = frac.last().copied().unwrap_or(0);
        let up = first > 5 || (first == 5 && (beyond || last % 2 == 1));
        if up {
            let mut carry = true;
            for d in frac.iter_mut().rev().chain(int.iter_mut().rev()) {
                if !carry {
                    break;
                }
                if *d == 9 {
                    *d = 0;
                } else {
                    *d += 1;
                    carry = false;
                }
            }
            if carry {
                int.insert(0, 1);
            }
        }
    }
    while frac.last() == Some(&0) {
        frac.pop();
    }
    while int.len() > 1 && int[0] == 0 {
        int.remove(0);
    }
    if int.is_empty() {
        int.push(0);
    }
    let mut out = String::new();
    if v.is_sign_negative() {
        out.push('-');
    }
    out.extend(int.iter().map(|d| char::from(b'0' + d)));
    if !frac.is_empty() {
        out.push('.');
        out.extend(frac.iter().map(|d| char::from(b'0' + d)));
    }
    out
}

/// A function tag's entry (`TagEntry`).
#[derive(Clone, Debug, PartialEq)]
struct TagEntry {
    id: String,
    tag: bool,
    required: bool,
}

impl std::fmt::Display for TagEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}{}", if self.tag { "#" } else { "" }, self.id, if self.required { "" } else { "?" })
    }
}

/// `Identifier.parse`: `minecraft` when no namespace is given, `None`
/// when a character isn't allowed.
pub fn identifier(text: &str) -> Option<String> {
    let (ns, path) = text.split_once(':').unwrap_or(("minecraft", text));
    let ns = if ns.is_empty() { "minecraft" } else { ns };
    let ns_ok = ns != ".." && ns.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '.' | '-'));
    let path_ok = path.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '.' | '-' | '/'));
    (ns_ok && path_ok).then(|| format!("{ns}:{path}"))
}

/// A tag file's entries (`TagFile`, as the pack loader merged them).
fn tag_entries(json: &str) -> Result<Vec<TagEntry>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let values = v.get("values").and_then(|v| v.as_array()).ok_or("No key values in MapLike")?;
    let element = |text: &str, required: bool| -> Result<TagEntry, String> {
        let (tag, id) = match text.strip_prefix('#') {
            Some(id) => (true, id),
            None => (false, text),
        };
        let id = identifier(id).ok_or_else(|| format!("Not a valid resource location: {text}"))?;
        Ok(TagEntry { id, tag, required })
    };
    values
        .iter()
        .map(|v| match v {
            serde_json::Value::String(s) => element(s, true),
            serde_json::Value::Object(o) => {
                let id = o.get("id").and_then(|v| v.as_str()).ok_or("No key id in MapLike")?;
                let required = o.get("required").map_or(Some(true), |r| r.as_bool()).ok_or("Not a boolean")?;
                element(id, required)
            }
            _ => Err(format!("Not a string: {v}")),
        })
        .collect()
}

/// The functions and function tags of the enabled data packs.
#[derive(Clone, Debug, Default)]
pub struct FunctionLibrary {
    functions: BTreeMap<String, Arc<CommandFunction>>,
    tags: BTreeMap<String, Vec<Arc<CommandFunction>>>,
    /// Functions and tags that didn't load, and why (Java's log).
    pub errors: Vec<String>,
}

impl FunctionLibrary {
    /// `ServerFunctionLibrary.reload`: compiles each `(id, text)` source and
    /// builds each `(id, json)` function tag. Ids may leave out
    /// `minecraft:`.
    pub fn from_sources<F, T>(functions: F, tags: T) -> Self
    where
        F: IntoIterator<Item = (String, String)>,
        T: IntoIterator<Item = (String, String)>,
    {
        let mut out = Self::default();
        for (id, text) in functions {
            let Some(id) = identifier(&id) else {
                out.errors.push(format!("Invalid function id {id}"));
                continue;
            };
            match CommandFunction::parse(&id, &text) {
                Ok(f) => {
                    out.functions.insert(id, Arc::new(f));
                }
                Err(e) => out.errors.push(format!("Failed to load function {id}: {e}")),
            }
        }
        let mut files = BTreeMap::new();
        for (id, json) in tags {
            let Some(id) = identifier(&id) else {
                out.errors.push(format!("Invalid tag id {id}"));
                continue;
            };
            match tag_entries(&json) {
                Ok(entries) => {
                    files.insert(id, entries);
                }
                Err(e) => out.errors.push(format!("Couldn't read tag list {id}: {e}")),
            }
        }
        out.build_tags(&files);
        out
    }

    /// [`FunctionLibrary::from_sources`] for files as a pack holds them:
    /// UTF-8 bytes, which a function or tag must be.
    pub fn from_files(functions: Vec<(String, Vec<u8>)>, tags: Vec<(String, Vec<u8>)>) -> Self {
        let mut errors = Vec::new();
        let mut text = |list: Vec<(String, Vec<u8>)>, what: &str| -> Vec<(String, String)> {
            list.into_iter()
                .filter_map(|(id, bytes)| match String::from_utf8(bytes) {
                    Ok(s) => Some((id, s)),
                    Err(_) => {
                        errors.push(format!("Failed to load {what} {id}: Input length = 1"));
                        None
                    }
                })
                .collect()
        };
        let (functions, tags) = (text(functions, "function"), text(tags, "tag"));
        let mut out = Self::from_sources(functions, tags);
        out.errors.extend(errors);
        out
    }

    /// v1.6 integration: the functions and function tags of the enabled
    /// data packs (`function/` and `tags/function/`), top pack winning, each
    /// load error logged as Java's `ServerFunctionLibrary` does.
    pub fn from_packs(packs: &crate::datapack::DataPacks) -> Self {
        let out = Self::from_files(packs.files("function"), packs.files("tags/function"));
        for e in &out.errors {
            log::error!("{e}");
        }
        out
    }

    /// `TagLoader.build`: each tag after the tags it names; a tag missing
    /// a required entry is left out.
    fn build_tags(&mut self, files: &BTreeMap<String, Vec<TagEntry>>) {
        let mut built: HashMap<String, Option<Vec<Arc<CommandFunction>>>> = HashMap::new();
        for id in files.keys() {
            self.build_tag(id, files, &mut built, &mut Vec::new());
        }
        for (id, list) in built {
            if let Some(list) = list {
                self.tags.insert(id, list);
            }
        }
    }

    fn build_tag(
        &mut self,
        id: &str,
        files: &BTreeMap<String, Vec<TagEntry>>,
        built: &mut HashMap<String, Option<Vec<Arc<CommandFunction>>>>,
        visiting: &mut Vec<String>,
    ) {
        if built.contains_key(id) || visiting.iter().any(|v| v == id) {
            return;
        }
        let Some(entries) = files.get(id) else { return };
        visiting.push(id.to_string());
        // Dependencies first (`DependencySorter`); one that leads back here
        // is skipped, so the reference finds nothing.
        for e in entries.iter().filter(|e| e.tag) {
            self.build_tag(&e.id, files, built, visiting);
        }
        visiting.pop();
        let mut values: Vec<Arc<CommandFunction>> = Vec::new();
        let mut missing = Vec::new();
        let mut add = |f: &Arc<CommandFunction>| {
            if !values.iter().any(|v| Arc::ptr_eq(v, f)) {
                values.push(f.clone());
            }
        };
        for e in entries {
            let found = if e.tag {
                built.get(&e.id).and_then(|t| t.as_ref()).map(|list| list.iter().for_each(&mut add))
            } else {
                self.functions.get(&e.id).map(&mut add)
            };
            if found.is_none() && e.required {
                missing.push(e.to_string());
            }
        }
        if missing.is_empty() {
            built.insert(id.to_string(), Some(values));
        } else {
            self.errors
                .push(format!("Couldn't load tag {id} as it is missing following references: {}", missing.join(", ")));
            built.insert(id.to_string(), None);
        }
    }

    pub fn function(&self, id: &str) -> Option<&Arc<CommandFunction>> {
        self.functions.get(id)
    }

    /// `getTag`: an unknown tag is empty.
    pub fn tag(&self, id: &str) -> &[Arc<CommandFunction>] {
        self.tags.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn function_ids(&self) -> impl Iterator<Item = &str> {
        self.functions.keys().map(String::as_str)
    }

    pub fn tag_ids(&self) -> impl Iterator<Item = &str> {
        self.tags.keys().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.functions.is_empty() && self.tags.is_empty()
    }
}

/// An SNBT compound for macro arguments in tests.
#[cfg(test)]
pub fn compound(snbt: &str) -> Option<Compound> {
    crate::nbt::parse(snbt).ok()?.as_compound().cloned()
}
