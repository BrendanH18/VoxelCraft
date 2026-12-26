//! v1.5 Track 3: `/data` (`DataCommands`), command storage
//! (`CommandStorage`), and the data parts of `/execute`: `store … block|
//! entity|storage|bossbar` and `if|unless data` (`ExecuteCommand`).

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::IVec3;

use super::nbt_path::{self, NbtPath, TOO_DEEP};
use super::reader::{Parse, Position, Reader};
use super::selector::{ENTITY, Selector};
use super::{Server, Source, Target};
use crate::nbt::{self, Compound, Tag};

const UNCHANGED: &str = "Nothing changed. The specified properties already have these values";

/// `CommandStorage`: compounds by id, saved with the world. An id with
/// nothing in it isn't kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandStorage {
    // Gameplay loot can borrow the tick's storage while it mutates a
    // level. A read-only snapshot never copies the stored NBT.
    entries: Arc<BTreeMap<String, Compound>>,
}

impl CommandStorage {
    /// The compound at `id`, empty when there is none.
    pub fn get(&self, id: &str) -> Compound {
        self.entries.get(id).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, id: &str, data: Compound) {
        let entries = Arc::make_mut(&mut self.entries);
        if data.is_empty() {
            entries.remove(id);
        } else {
            entries.insert(id.to_string(), data);
        }
    }

    /// How much is stored, as [`Compound::weight`] has it.
    pub fn weight(&self) -> u64 {
        self.entries.values().map(Compound::weight).sum()
    }

    /// The ids, for suggestions.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// One line of SNBT: `{"minecraft:id":{…},…}`.
    pub fn serialize(&self) -> String {
        let all: Compound = self.entries.iter().map(|(k, v)| (k.clone(), Tag::Compound(v.clone()))).collect();
        Tag::Compound(all).to_snbt()
    }

    /// Reads [`CommandStorage::serialize`]; anything unreadable is empty.
    ///
    /// v1.6 Track 5: as Java reads its `command_storage_<namespace>.dat`
    /// files. Each namespace is one file, `{data:{contents:{path:{…}}}}`,
    /// read with `NbtAccounter`'s 512 nested compounds and lists, so an
    /// entry reloads with up to 509 levels of its own; a deeper one fails
    /// its whole file, which `SavedDataStorage.readSavedData` logs and
    /// replaces with an empty storage, while the other namespaces load.
    /// Non-finite floats and doubles read back as numbers
    /// ([`nbt::parse_saved`]).
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::default();
        let Some(entries) = split_entries(text) else { return out };
        let mut failed = std::collections::BTreeSet::new();
        let mut read = Vec::new();
        for (id, value) in entries {
            let namespace = id.split_once(':').map_or("minecraft", |(n, _)| n).to_string();
            match nbt::parse_saved(value, ENTRY_DEPTH) {
                Ok(Tag::Compound(c)) => read.push((namespace, id, c)),
                _ => {
                    failed.insert(namespace);
                }
            }
        }
        for (namespace, id, c) in read {
            if !failed.contains(&namespace) {
                out.set(&id, c);
            }
        }
        out
    }
}

/// The nesting an entry of command storage reloads with: `NbtAccounter`'s
/// 512, less the root, `data` and `contents` compounds around it in its
/// file.
pub const ENTRY_DEPTH: usize = nbt::MAX_DEPTH - 3;

/// The entries of [`CommandStorage::serialize`]'s compound, each id with
/// the text of its value, found without reading the values (which may be
/// nested past what a reader takes); `None` if it isn't such a compound.
fn split_entries(text: &str) -> Option<Vec<(String, &str)>> {
    let body = text.trim().strip_prefix('{')?.strip_suffix('}')?;
    let bytes = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let skip_ws = |i: &mut usize| {
        while *i < bytes.len() && bytes[*i].is_ascii_whitespace() {
            *i += 1;
        }
    };
    // A quoted string from `i` (at its quote): where it ends, after the quote.
    let quoted_end = |mut i: usize| -> Option<usize> {
        let q = bytes[i];
        i += 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                c if c == q => return Some(i + 1),
                _ => i += 1,
            }
        }
        None
    };
    loop {
        skip_ws(&mut i);
        if i >= bytes.len() {
            return Some(out);
        }
        let key = if matches!(bytes[i], b'"' | b'\'') {
            let end = quoted_end(i)?;
            let key = match nbt::parse(&body[i..end]).ok()? {
                Tag::String(k) => k,
                _ => return None,
            };
            i = end;
            key
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b':' {
                i += 1;
            }
            body[start..i].trim().to_string()
        };
        skip_ws(&mut i);
        if bytes.get(i) != Some(&b':') {
            return None;
        }
        i += 1;
        let start = i;
        let mut depth = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'"' | b'\'' => {
                    i = quoted_end(i)?;
                    continue;
                }
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth = depth.checked_sub(1)?,
                b',' if depth == 0 => break,
                _ => {}
            }
            i += 1;
        }
        out.push((key, body[start..i].trim()));
        if i < bytes.len() {
            i += 1;
        }
    }
}

/// `block <pos>`, `entity <target>` or `storage <id>`.
#[derive(Clone, Debug)]
pub enum DataTarget {
    Block(Position),
    Entity(Selector),
    Storage(String),
}

/// Where `/data modify` takes its values.
#[derive(Clone, Debug)]
pub enum ValueSource {
    From(DataTarget, Option<NbtPath>),
    String(DataTarget, Option<NbtPath>, Option<i32>, Option<i32>),
    Value(Tag),
}

/// `/data modify`'s operation.
#[derive(Clone, Copy, Debug)]
pub enum Modify {
    Set,
    Merge,
    /// `insert <index>`; `prepend` is 0 and `append` -1.
    Insert(i32),
}

#[derive(Clone, Debug)]
pub enum DataCmd {
    Get(DataTarget, Option<(NbtPath, Option<f64>)>),
    Merge(DataTarget, Compound),
    Modify(DataTarget, NbtPath, Modify, Box<ValueSource>),
    Remove(DataTarget, NbtPath),
}

/// The number type `/execute store` writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NumType {
    Byte,
    Short,
    Int,
    Long,
    Float,
    Double,
}

/// What `/execute store` writes into.
#[derive(Clone, Debug)]
pub enum StoreTarget {
    Data(Box<DataTarget>, NbtPath, NumType, f64),
    /// A boss bar's value (`true`) or maximum.
    BossBar(String, bool),
    /// v1.5 Track 2: `score <holders> <objective>`.
    Score(Box<super::scoreboard::Store>),
}

/// `execute store result|success …`.
#[derive(Clone, Debug)]
pub struct Store {
    pub result: bool,
    pub target: StoreTarget,
}

/// A store with its target found, for one source.
#[derive(Clone, Debug)]
pub enum Bound {
    /// v1.6 Track 5: with the command block entity found at bind time,
    /// for a block target holding one (`BlockDataAccessor` keeps its
    /// object, so a store never reaches a block entity that replaced it).
    Data(Accessor, NbtPath, NumType, f64, bool, Option<crate::world::command_block::Serial>),
    BossBar(String, bool, bool),
    /// v1.5 Track 2: the holders, found at this step.
    Score(super::scoreboard::StoreLink),
    /// v1.13 Track 7: the number a mod's `command.run` returns.
    Mod(std::rc::Rc<std::cell::Cell<i32>>),
}

/// `DataAccessor`: one entity's, block entity's or storage's data.
#[derive(Clone, Debug)]
pub enum Accessor {
    Entity(Target),
    Block(usize, IVec3),
    Storage(String),
}

/// A storage or boss bar id (`ResourceLocationArgument`) with its
/// namespace.
pub fn resource_id(r: &mut Reader) -> Parse<String> {
    let id = r.id()?;
    Ok(if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") })
}

pub fn target(r: &mut Reader) -> Parse<DataTarget> {
    let word = r.literal(&["block", "entity", "storage"])?;
    r.space()?;
    Ok(match word {
        "block" => DataTarget::Block(Position::parse(r, false, true)?),
        "entity" => DataTarget::Entity(Selector::parse(r, ENTITY)?),
        _ => DataTarget::Storage(resource_id(r)?),
    })
}

/// `/data`, after its word.
pub fn parse(r: &mut Reader) -> Parse<DataCmd> {
    r.space()?;
    let what = r.literal(&["get", "merge", "modify", "remove"])?;
    r.space()?;
    let t = target(r)?;
    match what {
        "get" => {
            if !r.more()? {
                return Ok(DataCmd::Get(t, None));
            }
            let path = NbtPath::parse(r)?;
            let scale = if r.more()? { Some(r.double()?) } else { None };
            Ok(DataCmd::Get(t, Some((path, scale))))
        }
        "merge" => {
            r.space()?;
            Ok(DataCmd::Merge(t, nbt_path::compound(r)?))
        }
        "remove" => {
            r.space()?;
            Ok(DataCmd::Remove(t, NbtPath::parse(r)?))
        }
        _ => {
            r.space()?;
            let path = NbtPath::parse(r)?;
            r.space()?;
            let op = match r.literal(&["append", "insert", "merge", "prepend", "set"])? {
                "append" => Modify::Insert(-1),
                "prepend" => Modify::Insert(0),
                "insert" => {
                    r.space()?;
                    Modify::Insert(r.int(i32::MIN, i32::MAX)?)
                }
                "merge" => Modify::Merge,
                _ => Modify::Set,
            };
            r.space()?;
            let source = match r.literal(&["from", "string", "value"])? {
                "value" => {
                    r.space()?;
                    ValueSource::Value(nbt_path::value(r)?)
                }
                word => {
                    r.space()?;
                    let from = target(r)?;
                    let path = if r.more()? { Some(NbtPath::parse(r)?) } else { None };
                    if word == "from" {
                        ValueSource::From(from, path)
                    } else {
                        let start = if path.is_some() && r.more()? { Some(r.int(i32::MIN, i32::MAX)?) } else { None };
                        let end = if start.is_some() && r.more()? { Some(r.int(i32::MIN, i32::MAX)?) } else { None };
                        ValueSource::String(from, path, start, end)
                    }
                }
            };
            Ok(DataCmd::Modify(t, path, op, Box::new(source)))
        }
    }
}

/// `execute store result|success …`, after `store`.
pub fn store(r: &mut Reader) -> Parse<Store> {
    let begin = r.at;
    let result = r.literal(&["result", "success"])? == "result";
    r.space()?;
    let start = r.at;
    let target = match r.literal(&["block", "bossbar", "entity", "score", "storage"])? {
        "score" => {
            // v1.5 Track 2's `store … score`, which reads its own words.
            r.at = begin;
            return Ok(Store { result, target: StoreTarget::Score(Box::new(super::scoreboard::store(r)?)) });
        }
        "bossbar" => {
            r.space()?;
            let id = resource_id(r)?;
            r.space()?;
            StoreTarget::BossBar(id, r.literal(&["max", "value"])? == "value")
        }
        _ => {
            r.at = start;
            let t = target(r)?;
            r.space()?;
            let path = NbtPath::parse(r)?;
            r.space()?;
            let kind = match r.literal(&["byte", "double", "float", "int", "long", "short"])? {
                "byte" => NumType::Byte,
                "double" => NumType::Double,
                "float" => NumType::Float,
                "long" => NumType::Long,
                "short" => NumType::Short,
                _ => NumType::Int,
            };
            r.space()?;
            StoreTarget::Data(Box::new(t), path, kind, r.double()?)
        }
    };
    Ok(Store { result, target })
}

/// `ExecuteCommand`'s value conversion.
fn convert(kind: NumType, value: i32, scale: f64) -> Tag {
    let v = f64::from(value) * scale;
    match kind {
        NumType::Byte => Tag::Byte(v as i32 as i8),
        NumType::Short => Tag::Short(v as i32 as i16),
        NumType::Int => Tag::Int(v as i32),
        NumType::Long => Tag::Long(v as i64),
        NumType::Float => Tag::Float(v as f32),
        NumType::Double => Tag::Double(v),
    }
}

/// `String.length` and `substring`, in UTF-16 units.
fn substring(text: &str, start: Option<i32>, end: Option<i32>) -> Result<String, String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len() as i64;
    let offset = |i: i32| if i >= 0 { i64::from(i) } else { len + i64::from(i) };
    let (from, to) = match (start, end) {
        (None, _) => return Ok(text.to_string()),
        (Some(s), None) => (offset(s), len),
        (Some(s), Some(e)) => (offset(s), offset(e)),
    };
    if from < 0 || to > len || from > to {
        return Err(format!("Invalid substring indices: {from} to {to}"));
    }
    Ok(String::from_utf16_lossy(&units[from as usize..to as usize]))
}

impl Server<'_> {
    /// `ArgProvider<DataAccessor>`: the accessor a target names, here.
    pub(super) fn accessor(&mut self, source: &Source, target: &DataTarget) -> Result<Accessor, String> {
        match target {
            DataTarget::Entity(selector) => Ok(Accessor::Entity(self.target(selector, source)?)),
            DataTarget::Block(pos) => {
                let level = self.source_level(source)?;
                let p = self.loaded_block(source, level, *pos)?;
                if super::block_nbt::block_data(self.levels[level].world, p).is_none() {
                    return Err("The target block is not a block entity".into());
                }
                Ok(Accessor::Block(level, p))
            }
            DataTarget::Storage(id) => {
                if self.storage.is_none() {
                    return Err("Command storage isn't available here".into());
                }
                Ok(Accessor::Storage(id.clone()))
            }
        }
    }

    /// `DataAccessor.getData`.
    pub(super) fn data_of(&mut self, a: &Accessor) -> Result<Compound, String> {
        let data = match a {
            Accessor::Entity(t) => {
                // An entity's data includes its UUID even if no earlier command
                // has named it. Copying that field can set a projectile owner.
                if let Target::Entity(l, key) = *t {
                    if let Some(id) = self.levels[l].target_uuid_mut(key)
                        && !id.is_some()
                    {
                        *id = crate::entity::holder::new_uuid();
                    }
                    self.ensure_reference_uuids(l, key);
                }
                self.entity_data(*t)
            }
            Accessor::Block(l, p) => super::block_nbt::block_data(self.levels[*l].world, *p).unwrap_or_default(),
            Accessor::Storage(id) => self.storage.as_ref().map(|s| s.get(id)).unwrap_or_default(),
        };
        self.spend(data.weight())?;
        Ok(data)
    }

    /// `DataAccessor.setData`, the data having been `old`.
    pub(super) fn set_data(&mut self, a: &Accessor, old: &Compound, new: Compound) -> Result<(), String> {
        self.spend(new.weight())?;
        match a {
            Accessor::Entity(t) => self.set_entity_data(*t, old, &new),
            Accessor::Block(l, p) => {
                if let Some(block) = self.levels[*l].world.get_block(*p) {
                    super::block_nbt::check_input(block, &new)?;
                }
                self.load_block_data(*l, *p, &new);
                Ok(())
            }
            Accessor::Storage(id) => {
                self.storage_room(id, old, &new)?;
                if let Some(s) = self.storage.as_deref_mut() {
                    s.set(id, new);
                }
                Ok(())
            }
        }
    }

    fn block_words(&self, p: IVec3) -> String {
        format!("{}, {}, {}", p.x, p.y, p.z)
    }

    fn modified(&self, a: &Accessor) -> String {
        match a {
            Accessor::Entity(t) => format!("Modified entity data of {}", self.name(*t)),
            Accessor::Block(_, p) => format!("Modified block data of {}", self.block_words(*p)),
            Accessor::Storage(id) => format!("Modified storage {id}"),
        }
    }

    /// v1.12 Track 6: with the data in `NbtUtils.toPrettyComponent`'s
    /// colours ([`Tag::pretty_text`]).
    fn query(&self, a: &Accessor, tag: &Tag) -> crate::text::Text {
        use crate::text::{Style, Text};
        let data = tag.pretty_text();
        let plain = Style::default();
        match a {
            Accessor::Entity(t) => {
                Text::translate("%s has the following entity data: %s", &[self.display_text(*t), data], &plain)
            }
            Accessor::Block(_, p) => Text::translate(
                "%s has the following block data: %s",
                &[Text::plain(self.block_words(*p)), data],
                &plain,
            ),
            Accessor::Storage(id) => Text::translate(
                "Storage %s has the following contents: %s",
                &[Text::plain(id.to_string()), data],
                &plain,
            ),
        }
    }

    /// `getSingleTag`.
    fn single(&mut self, a: &Accessor, path: &NbtPath) -> Result<Tag, String> {
        let data = self.data_of(a)?;
        let mut found = path.get(&Tag::Compound(data))?;
        if found.len() > 1 {
            return Err("This argument accepts a single NBT value".into());
        }
        Ok(found.remove(0))
    }

    pub(super) fn data(&mut self, source: &Source, cmd: &DataCmd) -> Result<i32, String> {
        match cmd {
            DataCmd::Get(t, None) => {
                let a = self.accessor(source, t)?;
                let data = Tag::Compound(self.data_of(&a)?);
                // v1.13 Track 7: a mod pays for the text, colours and all.
                self.mod_pays(|| 3 * data.weight())?;
                self.say_text(self.query(&a, &data), false);
                Ok(1)
            }
            DataCmd::Get(t, Some((path, None))) => {
                let a = self.accessor(source, t)?;
                let tag = self.single(&a, path)?;
                let result = match &tag {
                    Tag::String(s) => s.encode_utf16().count() as i32,
                    Tag::Compound(c) => c.len() as i32,
                    t if t.is_numeric() => t.as_f64().map_or(0, |v| v.floor() as i32),
                    t => t.collection_len().unwrap_or(0) as i32,
                };
                // v1.13 Track 7: a mod pays for the text, colours and all.
                self.mod_pays(|| 3 * tag.weight())?;
                self.say_text(self.query(&a, &tag), false);
                Ok(result)
            }
            DataCmd::Get(t, Some((path, Some(scale)))) => {
                let a = self.accessor(source, t)?;
                let tag = self.single(&a, path)?;
                let Some(v) = tag.as_f64() else {
                    return Err(format!("Can't get {}; only numeric tags are allowed", path.text));
                };
                let result = (v * scale).floor() as i32;
                let scale = format!("{scale:.2}");
                let p = &path.text;
                self.answer(match &a {
                    Accessor::Entity(t) => {
                        format!("{p} on {} after scale factor of {scale} is {result}", self.name(*t))
                    }
                    Accessor::Block(_, b) => {
                        format!("{p} on block {} after scale factor of {scale} is {result}", self.block_words(*b))
                    }
                    Accessor::Storage(id) => format!("{p} in storage {id} after scale factor of {scale} is {result}"),
                });
                Ok(result)
            }
            DataCmd::Merge(t, with) => {
                let a = self.accessor(source, t)?;
                let old = self.data_of(&a)?;
                if Tag::Compound(with.clone()).too_deep(0) {
                    return Err(TOO_DEEP.into());
                }
                let mut new = old.clone();
                new.merge(with);
                if new == old {
                    return Err(UNCHANGED.into());
                }
                self.set_data(&a, &old, new)?;
                self.say(self.modified(&a));
                Ok(1)
            }
            DataCmd::Modify(t, path, op, from) => {
                let a = self.accessor(source, t)?;
                let values = self.values(source, from)?;
                let old = self.data_of(&a)?;
                let mut data = Tag::Compound(old.clone());
                let changed = match op {
                    Modify::Set => path.set(&mut data, values.last().expect("a value"))?,
                    Modify::Insert(i) => path.insert(*i, &mut data, &values)?,
                    Modify::Merge => {
                        let mut all = Compound::new();
                        for v in &values {
                            if v.too_deep(0) {
                                return Err(TOO_DEEP.into());
                            }
                            let Tag::Compound(c) = v else {
                                return Err(format!("Expected an object: got {}", v.to_snbt()));
                            };
                            all.merge(c);
                        }
                        path.merge(&mut data, &all)?
                    }
                };
                if changed == 0 {
                    return Err(UNCHANGED.into());
                }
                let Tag::Compound(new) = data else { unreachable!("a compound") };
                self.set_data(&a, &old, new)?;
                self.say(self.modified(&a));
                Ok(changed as i32)
            }
            DataCmd::Remove(t, path) => {
                let a = self.accessor(source, t)?;
                let old = self.data_of(&a)?;
                let mut data = Tag::Compound(old.clone());
                let count = path.remove(&mut data);
                if count == 0 {
                    return Err(UNCHANGED.into());
                }
                let Tag::Compound(new) = data else { unreachable!("a compound") };
                self.set_data(&a, &old, new)?;
                self.say(self.modified(&a));
                Ok(count as i32)
            }
        }
    }

    /// The values `/data modify` takes.
    fn values(&mut self, source: &Source, from: &ValueSource) -> Result<Vec<Tag>, String> {
        let read = |s: &mut Self, t: &DataTarget, path: &Option<NbtPath>| -> Result<Vec<Tag>, String> {
            let a = s.accessor(source, t)?;
            let data = Tag::Compound(s.data_of(&a)?);
            match path {
                Some(p) => p.get(&data),
                None => Ok(vec![data]),
            }
        };
        match from {
            ValueSource::Value(v) => Ok(vec![v.clone()]),
            ValueSource::From(t, path) => read(self, t, path),
            ValueSource::String(t, path, start, end) => {
                let found = read(self, t, path)?;
                found
                    .into_iter()
                    .map(|tag| {
                        let text = match &tag {
                            Tag::String(s) => s.clone(),
                            t if t.is_numeric() => t.to_snbt(),
                            t => return Err(format!("Expected a value: got {}", t.to_snbt())),
                        };
                        substring(&text, *start, *end).map(Tag::String)
                    })
                    .collect()
            }
        }
    }

    /// `execute store`'s redirect: the target found for `source`.
    pub(super) fn bind(&mut self, source: &Source, store: &Store) -> Result<Bound, String> {
        Ok(match &store.target {
            StoreTarget::Data(t, path, kind, scale) => {
                let a = self.accessor(source, t)?;
                let serial = match a {
                    Accessor::Block(l, p) => self.levels[l].world.command_block(p).map(|e| e.serial),
                    _ => None,
                };
                Bound::Data(a, path.clone(), *kind, *scale, store.result, serial)
            }
            StoreTarget::BossBar(id, value) => {
                if self.bossbars.as_ref().is_none_or(|b| b.get(id).is_none()) {
                    return Err(format!("No bossbar exists with the ID '{id}'"));
                }
                Bound::BossBar(id.clone(), *value, store.result)
            }
            StoreTarget::Score(score) => Bound::Score(self.store_link(source, score)?),
        })
    }

    /// `execute store`'s callback, with a command's success and result.
    /// Errors are dropped, as Java drops them.
    pub(super) fn stored(&mut self, bound: &Bound, success: bool, result: i32) {
        match bound {
            Bound::Data(a, path, kind, scale, use_result, serial) => {
                if let (Accessor::Block(l, p), Some(serial)) = (a, serial)
                    && !self.levels[*l].world.command_block(*p).is_some_and(|e| e.serial.is(*serial))
                {
                    return;
                }
                let value = if *use_result { result } else { i32::from(success) };
                let Ok(old) = self.data_of(a) else { return };
                let mut data = Tag::Compound(old.clone());
                if path.set(&mut data, &convert(*kind, value, *scale)).is_err() {
                    return;
                }
                let Tag::Compound(new) = data else { return };
                let _ = self.set_data(a, &old, new);
            }
            Bound::BossBar(id, value, use_result) => {
                let n = if *use_result { result } else { i32::from(success) };
                if let Some(bar) = self.bossbars.as_deref_mut().and_then(|b| b.get_mut(id)) {
                    if *value { bar.set_value(n) } else { bar.set_max(n) }
                }
            }
            Bound::Score(link) => self.store(link, success, result),
            Bound::Mod(number) => number.set(result),
        }
    }

    /// `execute if data`: how many tags the path finds.
    pub(super) fn data_count(&mut self, source: &Source, t: &DataTarget, path: &NbtPath) -> Result<i32, String> {
        let a = self.accessor(source, t)?;
        let data = Tag::Compound(self.data_of(&a)?);
        Ok(path.count(&data) as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.6 Track 5: `NaNf` and the infinities are floats and doubles in
    /// Java's binary save; they reload as numbers, not strings (and
    /// `-Infinityf` no longer loses the whole storage).
    #[test]
    fn non_finite_numbers_reload_as_numbers() {
        let mut s = CommandStorage::default();
        let mut c = Compound::new();
        c.put("nan", Tag::Float(f32::NAN));
        c.put("up", Tag::Double(f64::INFINITY));
        c.put("down", Tag::Float(f32::NEG_INFINITY));
        c.put("list", Tag::List(vec![Tag::Double(f64::NAN), Tag::Double(f64::NEG_INFINITY)]));
        c.put("text", Tag::string("NaNf"));
        s.set("minecraft:a", c);
        let back = CommandStorage::deserialize(&s.serialize()).get("minecraft:a");
        assert!(matches!(back.get("nan"), Some(Tag::Float(n)) if n.is_nan()));
        assert!(matches!(back.get("up"), Some(Tag::Double(n)) if *n == f64::INFINITY));
        assert!(matches!(back.get("down"), Some(Tag::Float(n)) if *n == f32::NEG_INFINITY));
        assert!(
            matches!(back.list("list"), Some([Tag::Double(a), Tag::Double(b)]) if a.is_nan() && *b == f64::NEG_INFINITY)
        );
        assert_eq!(back.string("text"), Some("NaNf"));
    }

    /// Nested `levels` compounds deep, a number at the bottom.
    fn nested(levels: usize) -> Compound {
        let mut c = Compound::new();
        c.put("v", Tag::Int(1));
        for _ in 1..levels {
            let mut outer = Compound::new();
            outer.put("a", Tag::Compound(c));
            c = outer;
        }
        c
    }

    /// v1.6 Track 5: Java's `NbtAccounter` (512 nested compounds and lists
    /// a file, three of them the file's own) decides what reloads, and a
    /// namespace too deep to read leaves the others.
    #[test]
    fn deep_storage_reloads_as_javas_files_do() {
        let mut s = CommandStorage::default();
        s.set("deep:fits", nested(ENTRY_DEPTH));
        s.set("other:x", nested(3));
        let back = CommandStorage::deserialize(&s.serialize());
        assert_eq!(back, s, "509 levels of its own reload");
        s.set("deep:past", nested(ENTRY_DEPTH + 1));
        s.set("deep:small", nested(2));
        let back = CommandStorage::deserialize(&s.serialize());
        assert_eq!(back.ids().collect::<Vec<_>>(), ["other:x"], "the too-deep file is empty, the other loads");
        assert_eq!(back.get("other:x"), nested(3));
        // Far past any reader's depth, without running out of stack.
        s.set("deep:past", nested(1500));
        assert_eq!(CommandStorage::deserialize(&s.serialize()).ids().collect::<Vec<_>>(), ["other:x"]);
    }

    #[test]
    fn storage_round_trips_and_drops_empty_ids() {
        let mut s = CommandStorage::default();
        s.set("minecraft:a", nbt::parse("{x:[1,2],y:\"t\\nu\"}").unwrap().as_compound().unwrap().clone());
        s.set("minecraft:empty", Compound::new());
        let text = s.serialize();
        assert!(!text.contains('\n'));
        assert_eq!(CommandStorage::deserialize(&text), s);
        assert_eq!(s.ids().collect::<Vec<_>>(), ["minecraft:a"]);
        assert!(s.get("minecraft:none").is_empty());
    }

    #[test]
    fn substrings_count_from_either_end() {
        assert_eq!(substring("hello", Some(1), Some(-1)).unwrap(), "ell");
        assert_eq!(substring("hello", Some(-2), None).unwrap(), "lo");
        assert_eq!(substring("hello", Some(3), Some(2)).unwrap_err(), "Invalid substring indices: 3 to 2");
    }

    #[test]
    fn stored_numbers_cast_as_java_casts() {
        assert_eq!(convert(NumType::Byte, 300, 1.0), Tag::Byte(44));
        assert_eq!(convert(NumType::Int, 3, 0.5), Tag::Int(1));
        assert_eq!(convert(NumType::Double, 3, 0.5), Tag::Double(1.5));
        assert_eq!(convert(NumType::Short, -1, 2.5), Tag::Short(-2));
    }
}
