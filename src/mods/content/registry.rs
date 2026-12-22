//! v1.13 Track 1: the blocks and items of the mods that loaded, their
//! numbers, and the one moment they are put into the block tables.
//!
//! Numbers are handed out in order of mod id, then name, then state, so the
//! same mods give the same numbers on every machine. They mean nothing
//! outside this run: saves use names ([`super::saved`]).

use std::collections::BTreeMap;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use rustc_hash::FxHashMap;
use serde_json::Value;

use super::define::{self, BlockDef, ItemDef, Problem, Shape};
use super::{
    FIRST_ITEM, FIRST_STATE, ITEMS, LAYERS, MISSING_LAYER, STATES, STATES_FOR_MISSING, owns_item, owns_state, shapes,
};
use crate::item::Item;
use crate::world::block::{self, Block, BlockInfo, RenderKind};
use crate::world::shape::Boxes;

/// One mod's definitions, as the package loader read them: names without
/// `.json`, and the files' text.
#[derive(Clone, Debug, Default)]
pub struct ContentPack {
    pub id: String,
    pub version: String,
    pub blocks: Vec<(String, String)>,
    pub items: Vec<(String, String)>,
}

/// What became of every mod given to [`register`], in order of id.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub mods: Vec<ModReport>,
}

#[derive(Clone, Debug)]
pub struct ModReport {
    pub id: String,
    /// Why the mod's content was refused; empty when it was taken.
    pub problems: Vec<Problem>,
    /// Fields that were ignored.
    pub warnings: Vec<Problem>,
}

impl ModReport {
    pub fn refused(&self) -> bool {
        !self.problems.is_empty()
    }
}

/// Why nothing could be registered at all: a mistake in the game, not in a
/// mod.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegisterError {
    /// [`register`] ran before in this process.
    Twice,
    /// Something had already read or built a table of every block or item.
    TooLate(&'static Location<'static>),
}

impl std::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Twice => f.write_str("mod content was already registered in this run"),
            Self::TooLate(at) => {
                write!(f, "mod content must be registered before {at} reads the block and item tables")
            }
        }
    }
}

impl std::error::Error for RegisterError {}

/// A registered block: its definition and where its states are.
#[derive(Debug)]
pub struct BlockType {
    /// `gems:ruby_ore`.
    pub id: &'static str,
    /// The English name shown to players.
    pub title: &'static str,
    pub def: BlockDef,
    /// Every property with its values, `facing` or `axis` first, then by
    /// name. The first value of each is the default.
    pub properties: Vec<(&'static str, Vec<&'static str>)>,
    first: u16,
    states: u16,
    /// The boxes of a `shape` list for each way the block can face.
    boxes: Vec<Boxes>,
}

impl BlockType {
    /// The state with every property at its default.
    pub fn default_state(&self) -> Block {
        Block(self.first)
    }

    /// Every state, in number order.
    pub fn states(&self) -> impl Iterator<Item = Block> + use<> {
        (self.first..self.first + self.states).map(Block)
    }

    /// The position in its list of the value property `i` has in `state`.
    fn value_index(&self, state: Block, i: usize) -> usize {
        let after: usize = self.properties[i + 1..].iter().map(|(_, v)| v.len()).product();
        usize::from(state.0 - self.first) / after % self.properties[i].1.len()
    }

    fn property_index(&self, name: &str) -> Option<usize> {
        self.properties.iter().position(|(n, _)| *n == name)
    }

    /// `state` with property `i` at its value `to`.
    fn with_index(&self, state: Block, i: usize, to: usize) -> Block {
        let after: usize = self.properties[i + 1..].iter().map(|(_, v)| v.len()).product();
        let from = self.value_index(state, i);
        Block((usize::from(state.0) + to * after - from * after) as u16)
    }

    /// Which way `state` faces, as an index into its facing's values.
    fn orientation(&self, state: Block) -> usize {
        if self.def.facing.property().is_some() { self.value_index(state, 0) } else { 0 }
    }

    /// The boxes of `state`: none for a cube, cross or `none`.
    pub(crate) fn boxes(&self, state: Block) -> Option<&Boxes> {
        self.boxes.get(self.orientation(state))
    }
}

/// A registered item that isn't a block.
#[derive(Debug)]
pub struct ItemType {
    /// `gems:ruby`.
    pub id: &'static str,
    pub title: &'static str,
    pub def: ItemDef,
    pub item: Item,
    /// The texture layer of its icon.
    pub layer: u16,
}

/// A mod whose content was taken.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ContentMod {
    pub id: String,
    pub version: String,
    /// [`definitions_hash`] of its blocks and items.
    pub hash: String,
}

#[derive(Default)]
struct Registry {
    mods: Vec<ContentMod>,
    blocks: Vec<BlockType>,
    items: Vec<ItemType>,
    /// Per state from [`FIRST_STATE`], an index into `blocks`.
    by_state: Vec<u16>,
    names: FxHashMap<&'static str, Named>,
    /// Texture ids by layer, from the one after [`MISSING_LAYER`].
    textures: Vec<String>,
}

#[derive(Clone, Copy)]
enum Named {
    Block(u16),
    Item(u16),
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// Set once nothing more may be registered: by [`register`] itself, or by
/// the first reader of a whole table ([`seal`]).
static CLOSED: AtomicBool = AtomicBool::new(false);

/// Who closed it before [`register`] ran, and the lock that orders the two.
static READER: Mutex<Option<&'static Location<'static>>> = Mutex::new(None);

/// Every table built once over all block states or all items calls this
/// before it reads them. Built before [`register`] it would lack the mods'
/// content for the whole run, so the registration is refused instead, and
/// says which table it was.
#[track_caller]
#[inline]
pub fn seal() {
    if !CLOSED.load(Ordering::Acquire) {
        close(Location::caller());
    }
}

#[cold]
fn close(at: &'static Location<'static>) {
    let mut reader = READER.lock().unwrap_or_else(PoisonError::into_inner);
    // `register` holds the lock from its check to its last write, so a
    // reader on another thread waits here until the tables are whole.
    if !CLOSED.load(Ordering::Acquire) {
        *reader = Some(at);
        CLOSED.store(true, Ordering::Release);
    }
}

/// Reads the mods' definitions, numbers them and puts them into the block
/// tables. The game calls it once at launch, with an empty list when there
/// are no mods, before it starts a thread or reads a block or an item. A mod
/// with a wrong definition, or that doesn't fit, is refused in the report;
/// the others load.
pub fn register(packs: &[ContentPack]) -> Result<Report, RegisterError> {
    let mut reader = READER.lock().unwrap_or_else(PoisonError::into_inner);
    if CLOSED.load(Ordering::Acquire) {
        return Err(reader.map_or(RegisterError::Twice, RegisterError::TooLate));
    }
    let (registry, report) = build(packs);
    let states = table_entries(&registry);
    // SAFETY: `CLOSED` was false under the lock, so no table over all states
    // has been built and this is the first call. A state of the mods' range
    // can't be met before now either: none is generated, and `saved`'s
    // placeholders and lookups seal first. So nothing has a reference to
    // these entries, and nothing reads them until `CLOSED` is set below.
    unsafe { block::fill_mod_states(&states) };
    // Only this function sets it, and it runs once.
    let _ = REGISTRY.set(registry);
    *reader = None;
    CLOSED.store(true, Ordering::Release);
    Ok(report)
}

/// What [`register`] would say of `packs`, with nothing registered. A mod
/// that is refused takes the mods that need it along, and that has to be
/// settled before the one call that counts.
pub fn examine(packs: &[ContentPack]) -> Report {
    build(packs).1
}

/// Whether [`register`] ran. A game that forgot it can still keep modded
/// saves, but shows their blocks as nothing.
pub fn registered() -> bool {
    REGISTRY.get().is_some()
}

fn leak(text: &str) -> &'static str {
    Box::leak(text.to_owned().into_boxed_str())
}

/// The definitions of one mod that passed every check.
struct Checked<'a> {
    pack: &'a ContentPack,
    blocks: BTreeMap<&'a str, BlockDef>,
    items: BTreeMap<&'a str, ItemDef>,
}

impl Checked<'_> {
    fn states(&self) -> usize {
        self.blocks.values().map(state_count).sum()
    }

    fn textures(&self) -> impl Iterator<Item = &String> {
        let blocks = self.blocks.values().flat_map(|b| b.textures.iter());
        blocks.chain(self.items.values().map(|i| &i.texture)).filter(|t| !t.is_empty())
    }
}

fn state_count(def: &BlockDef) -> usize {
    let facing = def.facing.property().map_or(1, |(_, v)| v.len());
    facing * def.properties.iter().map(|(_, v)| v.len()).product::<usize>()
}

fn check<'a>(pack: &'a ContentPack, warnings: &mut Vec<Problem>) -> Result<Checked<'a>, Vec<Problem>> {
    let mut problems = Vec::new();
    let whole = |text: &str| Problem { file: String::new(), field: String::new(), text: text.to_owned() };
    if !define::valid_mod_id(&pack.id) {
        return Err(vec![whole(
            "the mod's id must be 2 to 32 of a-z, 0-9 and _, start with a letter and not be reserved",
        )]);
    }
    let mut out = Checked { pack, blocks: BTreeMap::new(), items: BTreeMap::new() };
    // Nothing past the ranges' ends can load, so nothing past them is read.
    if pack.blocks.len() > STATES || pack.items.len() > ITEMS {
        return Err(vec![whole(&format!("a mod may have {STATES} blocks and {ITEMS} items at most"))]);
    }
    for (kind, list) in [("blocks", &pack.blocks), ("items", &pack.items)] {
        for (name, json) in list {
            let refuse = |text: &str| {
                let shown: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
                Problem { file: format!("content/{kind}/{shown}.json"), field: String::new(), text: text.to_owned() }
            };
            if problems.len() >= define::MAX_PROBLEMS {
                break;
            }
            if !define::valid_name(name) {
                problems.push(refuse("a file name must be 1 to 64 of a-z, 0-9 and _"));
            } else if out.blocks.contains_key(name.as_str()) || out.items.contains_key(name.as_str()) {
                problems.push(refuse("the mod already has a block or item of this name (a block brings its own item)"));
            } else if kind == "blocks" {
                if let Some(def) = define::block(name, json, &mut problems, warnings) {
                    out.blocks.insert(name, def);
                }
            } else if let Some(def) = define::item(name, json, &mut problems, warnings) {
                out.items.insert(name, def);
            }
        }
    }
    if problems.is_empty() { Ok(out) } else { Err(problems) }
}

fn build(packs: &[ContentPack]) -> (Registry, Report) {
    let mut order: Vec<&ContentPack> = packs.iter().collect();
    order.sort_by(|a, b| a.id.cmp(&b.id));
    let mut reg = Registry::default();
    let mut report = Report::default();
    // Layers are numbered once everything that fits is known.
    let mut taken: Vec<Checked> = Vec::new();
    let mut textures: Vec<String> = Vec::new();
    let (mut states, mut items) = (0, 0);
    for pack in order {
        let mut warnings = Vec::new();
        let again = taken.iter().any(|c| c.pack.id == pack.id);
        let result = check(pack, &mut warnings).and_then(|checked| {
            let mut new: Vec<&String> = checked.textures().filter(|t| !textures.contains(t)).collect();
            new.sort();
            new.dedup();
            let over = |what: &str, wants: usize, left: usize| Problem {
                file: String::new(),
                field: String::new(),
                text: format!("needs {wants} {what}, but {left} are left for it"),
            };
            let left = [STATES - STATES_FOR_MISSING - states, ITEMS - 1 - items, LAYERS - 1 - textures.len()];
            let wants = [checked.states(), checked.items.len(), new.len()];
            let mut problems = Vec::new();
            for ((what, wants), left) in ["block states", "items", "textures"].iter().zip(wants).zip(left) {
                if wants > left {
                    problems.push(over(what, wants, left));
                }
            }
            if again {
                problems.push(Problem {
                    file: String::new(),
                    field: String::new(),
                    text: "another mod has the same id".into(),
                });
            }
            if !problems.is_empty() {
                return Err(problems);
            }
            states += wants[0];
            items += wants[1];
            let new: Vec<String> = new.into_iter().cloned().collect();
            textures.extend(new);
            Ok(checked)
        });
        let problems = match result {
            Ok(checked) => {
                taken.push(checked);
                Vec::new()
            }
            Err(problems) => problems,
        };
        report.mods.push(ModReport { id: pack.id.clone(), problems, warnings });
    }
    reg.textures = textures;
    for checked in taken {
        reg.mods.push(ContentMod {
            id: checked.pack.id.clone(),
            version: checked.pack.version.clone(),
            hash: definitions_hash(checked.pack),
        });
        for (name, def) in checked.blocks {
            let id = leak(&format!("{}:{name}", checked.pack.id));
            reg.add_block(id, def);
        }
        for (name, def) in checked.items {
            let id = leak(&format!("{}:{name}", checked.pack.id));
            let item = Item(FIRST_ITEM + reg.items.len() as u16);
            reg.names.insert(id, Named::Item(reg.items.len() as u16));
            let layer = reg.layer(&def.texture);
            reg.items.push(ItemType { id, title: leak(&def.title), def, item, layer });
        }
    }
    (reg, report)
}

impl Registry {
    fn layer(&self, texture: &str) -> u16 {
        let index = self.textures.iter().position(|t| t == texture);
        index.map_or(MISSING_LAYER, |i| MISSING_LAYER + 1 + i as u16)
    }

    fn add_block(&mut self, id: &'static str, def: BlockDef) {
        let facing = def.facing.property().map(|(name, values)| (name, values.to_vec()));
        let named = def.properties.iter().map(|(name, values)| (leak(name), values.iter().map(|v| leak(v)).collect()));
        let properties: Vec<(&'static str, Vec<&'static str>)> = facing.into_iter().chain(named).collect();
        let boxes = match &def.shape {
            Shape::Boxes(list) => (0..def.facing.property().map_or(1, |(_, v)| v.len()))
                .map(|way| shapes::boxes(list, shapes::Turn::of(def.facing, way)))
                .collect(),
            _ => Vec::new(),
        };
        let states = state_count(&def) as u16;
        let first = FIRST_STATE + self.by_state.len() as u16;
        self.names.insert(id, Named::Block(self.blocks.len() as u16));
        self.by_state.extend(std::iter::repeat_n(self.blocks.len() as u16, usize::from(states)));
        self.blocks.push(BlockType { id, title: leak(&def.title), def, properties, first, states, boxes });
    }
}

/// What the block tables hold for the mods' range, from [`FIRST_STATE`]:
/// the registered states, then the placeholder's look for all the rest.
fn table_entries(reg: &Registry) -> Vec<block::ModState> {
    let missing = block::ModState {
        info: BlockInfo {
            kind: RenderKind::Opaque,
            solid: true,
            self_cull: false,
            tex: [MISSING_LAYER; 6],
            waterlogged: false,
        },
        emission: 0,
        opacity: 15,
        shape_light: false,
    };
    let mut out = Vec::with_capacity(STATES);
    for b in &reg.blocks {
        let layers: [u16; 6] = std::array::from_fn(|face| reg.layer(&b.def.textures[face]));
        for state in b.states() {
            let turn = shapes::Turn::of(b.def.facing, b.orientation(state));
            let (kind, solid) = match (&b.def.shape, b.def.render) {
                (Shape::Cube, define::Render::Opaque) => (RenderKind::Opaque, true),
                (Shape::Cube, define::Render::Cutout) => (RenderKind::Cutout, true),
                (Shape::Cube, define::Render::Translucent) => (RenderKind::Translucent, true),
                (Shape::Cross, _) => (RenderKind::Cross, false),
                (Shape::Boxes(_), _) => (RenderKind::Shaped, true),
                (Shape::None, _) => (RenderKind::Shaped, false),
            };
            let mut tex = [0; 6];
            for (face, layer) in layers.into_iter().enumerate() {
                tex[turn.face(face)] = layer;
            }
            // Java's `useShapeForLightOcclusion`: only the faces a shape
            // covers whole stop light, as with slabs.
            let covers = b.boxes(state).is_some_and(shapes::covers_a_face);
            out.push(block::ModState {
                info: BlockInfo {
                    kind,
                    solid,
                    self_cull: matches!(kind, RenderKind::Cutout | RenderKind::Translucent),
                    tex,
                    waterlogged: false,
                },
                emission: b.def.light,
                opacity: b.def.opacity,
                shape_light: covers && b.def.opacity == 0,
            });
        }
    }
    out.resize(STATES, missing);
    out
}

/// A hash of what a mod's block and item files say, the same on every
/// platform and however the files are spaced or their keys ordered. A host
/// and a guest compare it (Track 11). It finds differences, and is no
/// defence against someone who makes two mods with one hash.
pub fn definitions_hash(pack: &ContentPack) -> String {
    let mut text = String::new();
    for (kind, list) in [("block", &pack.blocks), ("item", &pack.items)] {
        let mut list: Vec<&(String, String)> = list.iter().collect();
        list.sort();
        for (name, json) in list {
            text.push_str(&format!("{kind} {}:{} ", pack.id, name));
            match serde_json::from_str::<Value>(json) {
                Ok(value) => canonical(&value, &mut text),
                Err(_) => text.push_str(json),
            }
            text.push('\n');
        }
    }
    format!("{:032x}", hash(&text))
}

/// FNV-1a, 128 bits: the same on every platform.
pub(crate) fn hash(text: &str) -> u128 {
    text.bytes().fold(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128, |hash, byte| {
        (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
    })
}

/// A hash of the numbers the registered states and items have, in order,
/// and 0 when nothing is registered. Chunks and inventories travel as these
/// numbers, so a host and a guest compare it besides the mods themselves.
pub fn numbering_hash() -> u128 {
    REGISTRY.get().map_or(0, numbering)
}

fn numbering(reg: &Registry) -> u128 {
    if reg.blocks.is_empty() && reg.items.is_empty() {
        return 0;
    }
    let mut text = String::new();
    for b in &reg.blocks {
        text.push_str(&format!("{} {}+{} {:?}\n", b.id, b.first, b.states, b.properties));
    }
    for i in &reg.items {
        text.push_str(&format!("{} {}\n", i.id, i.item.0));
    }
    hash(&text)
}

/// JSON with its keys sorted and no spaces.
fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by_key(|(k, _)| *k);
            out.push('{');
            for (key, value) in entries {
                canonical(&Value::String(key.clone()), out);
                out.push(':');
                canonical(value, out);
                out.push(',');
            }
            out.push('}');
        }
        Value::Array(list) => {
            out.push('[');
            for value in list {
                canonical(value, out);
                out.push(',');
            }
            out.push(']');
        }
        plain => out.push_str(&plain.to_string()),
    }
}

/// The registered block `b` is a state of. `None` for the game's own blocks
/// and for placeholders.
#[inline]
pub fn block_type(b: Block) -> Option<&'static BlockType> {
    if !owns_state(b.0) {
        return None;
    }
    let reg = REGISTRY.get()?;
    reg.by_state.get(usize::from(b.0 - FIRST_STATE)).map(|&i| &reg.blocks[usize::from(i)])
}

/// The registered item `item` is. `None` for the game's own items, for
/// block items and for the placeholder.
#[inline]
pub fn item_type(item: Item) -> Option<&'static ItemType> {
    if !owns_item(item.0) {
        return None;
    }
    REGISTRY.get()?.items.get(usize::from(item.0 - FIRST_ITEM))
}

/// The registered block with id `gems:ruby_ore`.
pub fn find_block(id: &str) -> Option<&'static BlockType> {
    seal();
    let reg = REGISTRY.get()?;
    match reg.names.get(id)? {
        Named::Block(i) => reg.blocks.get(usize::from(*i)),
        Named::Item(_) => None,
    }
}

/// The registered item, or a registered block's item, with id `gems:ruby`.
pub fn find_item(id: &str) -> Option<Item> {
    seal();
    let reg = REGISTRY.get()?;
    match reg.names.get(id)? {
        Named::Block(i) => reg.blocks.get(usize::from(*i)).map(|b| Item::from_block(b.default_state())),
        Named::Item(i) => reg.items.get(usize::from(*i)).map(|i| i.item),
    }
}

/// The properties of a registered block's state, `facing` or `axis` first.
/// Empty for any other block.
pub fn properties(b: Block) -> Vec<(&'static str, &'static str)> {
    let Some(ty) = block_type(b) else { return Vec::new() };
    ty.properties.iter().enumerate().map(|(i, (name, values))| (*name, values[ty.value_index(b, i)])).collect()
}

/// The value of one property of a registered block's state.
pub fn property(b: Block, name: &str) -> Option<&'static str> {
    let ty = block_type(b)?;
    let i = ty.property_index(name)?;
    Some(ty.properties[i].1[ty.value_index(b, i)])
}

/// The state of the same block with `name` set to `value`. `None` when the
/// block has no such property or value.
pub fn with_property(b: Block, name: &str, value: &str) -> Option<Block> {
    let ty = block_type(b)?;
    let i = ty.property_index(name)?;
    let to = ty.properties[i].1.iter().position(|v| *v == value)?;
    Some(ty.with_index(b, i, to))
}

/// Every registered block, in number order.
pub fn blocks() -> &'static [BlockType] {
    seal();
    REGISTRY.get().map_or(&[], |r| &r.blocks)
}

/// Every registered item that isn't a block, in number order.
pub fn items() -> &'static [ItemType] {
    seal();
    REGISTRY.get().map_or(&[], |r| &r.items)
}

/// The mods whose content is registered, in order of id.
pub fn mods() -> &'static [ContentMod] {
    REGISTRY.get().map_or(&[], |r| &r.mods)
}

/// Each texture the registered content names, with the layer to paint it on
/// (Track 8). A layer nobody paints shows the missing texture.
pub fn textures() -> impl Iterator<Item = (u16, &'static str)> {
    let list: &'static [String] = REGISTRY.get().map_or(&[], |r| &r.textures);
    list.iter().enumerate().map(|(i, t)| (MISSING_LAYER + 1 + i as u16, t.as_str()))
}

/// The layers no registered content has. The mods' models use them for
/// textures their definitions don't name.
pub fn spare_layers() -> std::ops::Range<u16> {
    let used = REGISTRY.get().map_or(0, |r| r.textures.len()) as u16;
    MISSING_LAYER + 1 + used..MISSING_LAYER + LAYERS as u16
}

/// States the registered blocks take, from [`FIRST_STATE`].
pub(super) fn states_used() -> usize {
    REGISTRY.get().map_or(0, |r| r.by_state.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(id: &str, blocks: &[(&str, &str)], items: &[(&str, &str)]) -> ContentPack {
        let own = |list: &[(&str, &str)]| list.iter().map(|(n, j)| (n.to_string(), j.to_string())).collect();
        ContentPack { id: id.into(), version: "1.0.0".into(), blocks: own(blocks), items: own(items) }
    }

    fn problems(report: &Report) -> Vec<String> {
        report.mods.iter().flat_map(|m| m.problems.iter().map(|p| format!("{}: {p}", m.id))).collect()
    }

    // `register` itself is once a process: `tests/mod_content.rs` runs it.
    // These check what it would register.

    #[test]
    fn numbers_follow_mod_id_then_name_then_state_whatever_the_order_given() {
        let gems = pack(
            "gems",
            &[("ruby_ore", "{}"), ("lamp", r#"{"facing": "horizontal", "properties": {"lit": ["false", "true"]}}"#)],
            &[("ruby", r#"{"texture": "gems:item/ruby"}"#), ("amber", "{}")],
        );
        let alloys = pack("alloys", &[("bronze", r#"{"textures": {"all": "alloys:block/bronze"}}"#)], &[("tin", "{}")]);
        for order in [vec![gems.clone(), alloys.clone()], vec![alloys, gems]] {
            let (reg, report) = build(&order);
            assert_eq!(problems(&report), Vec::<String>::new());
            let blocks: Vec<_> = reg.blocks.iter().map(|b| (b.id, b.first, b.states)).collect();
            assert_eq!(blocks, [("alloys:bronze", 23373, 1), ("gems:lamp", 23374, 8), ("gems:ruby_ore", 23382, 1)]);
            let items: Vec<_> = reg.items.iter().map(|i| (i.id, i.item.0, i.layer)).collect();
            assert_eq!(items, [("alloys:tin", 4096, 5747), ("gems:amber", 4097, 5747), ("gems:ruby", 4098, 5749)]);
            assert_eq!(reg.textures, ["alloys:block/bronze", "gems:item/ruby"]);
        }
    }

    #[test]
    fn states_are_their_properties_in_mixed_radix_with_the_defaults_first() {
        let json = r#"{"facing": "all", "properties": {"b": ["x", "y"], "a": ["0", "1", "2"]}}"#;
        let (reg, report) = build(&[pack("gems", &[("thing", json)], &[])]);
        assert_eq!(problems(&report), Vec::<String>::new());
        let ty = &reg.blocks[0];
        assert_eq!(ty.states, 36);
        assert_eq!(ty.properties.iter().map(|(n, _)| *n).collect::<Vec<_>>(), ["facing", "a", "b"]);
        let mut seen = std::collections::BTreeSet::new();
        for state in ty.states() {
            let values: Vec<usize> = (0..3).map(|i| ty.value_index(state, i)).collect();
            assert!(seen.insert(values.clone()));
            // Setting every property from the default state gets here.
            let set = (0..3).fold(ty.default_state(), |b, i| ty.with_index(b, i, values[i]));
            assert_eq!(set, state);
        }
        assert!((0..3).all(|i| ty.value_index(ty.default_state(), i) == 0));
    }

    #[test]
    fn a_mod_that_does_not_fit_is_refused_and_the_next_one_still_loads() {
        let wide = r#"{"facing": "horizontal", "properties": {"n": ["0","1","2","3","4","5","6","7","8","9","a","b","c","d","e","f"]}}"#;
        let names: Vec<String> = (0..18).map(|i| format!("b{i:02}")).collect();
        let many: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), wide)).collect();
        // 18 x 64 = 1152 states, over the 1139 mods may take.
        let (reg, report) = build(&[pack("aa", &many, &[]), pack("bb", &many[..17], &[]), pack("cc", &many[..1], &[])]);
        assert_eq!(
            problems(&report),
            [
                "aa: needs 1152 block states, but 1139 are left for it",
                // `bb` took 1088 of them.
                "cc: needs 64 block states, but 51 are left for it",
            ]
        );
        assert_eq!(reg.blocks.len(), 17);
        assert_eq!(table_entries(&reg).len(), STATES);
        let (_, report) = build(&[pack("aa", &many[..1], &[]), pack("bb", &many[..1], &[]), pack("bb", &[], &[])]);
        assert_eq!(problems(&report), ["bb: another mod has the same id"]);
    }

    #[test]
    fn too_many_items_or_textures_are_refused() {
        let names: Vec<String> = (0..ITEMS).map(|i| format!("i{i}")).collect();
        let textures: Vec<String> = (0..LAYERS).map(|i| format!(r#"{{"texture": "gems:item/t{i}"}}"#)).collect();
        let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "{}")).collect();
        let (_, report) = build(&[pack("gems", &[], &items)]);
        assert_eq!(problems(&report), ["gems: needs 4096 items, but 4095 are left for it"]);
        let (reg, report) = build(&[pack("gems", &[], &items[..ITEMS - 1])]);
        assert_eq!((problems(&report).len(), reg.items.len()), (0, ITEMS - 1));
        let items: Vec<(&str, &str)> = names.iter().zip(&textures).map(|(n, t)| (n.as_str(), t.as_str())).collect();
        let (_, report) = build(&[pack("gems", &[], &items)]);
        assert_eq!(problems(&report), ["gems: needs 1024 textures, but 1023 are left for it"]);
    }

    #[test]
    fn the_hash_sees_content_and_not_spelling() {
        let a = pack("gems", &[("ore", r#"{"light": 3, "hardness": 2.5}"#), ("lamp", "{}")], &[]);
        let same = pack("gems", &[("lamp", " {\n} "), ("ore", r#"{ "hardness":2.5,"light":3 }"#)], &[]);
        assert_eq!(definitions_hash(&a), definitions_hash(&same));
        // Pinned, so that it can't differ between builds or platforms.
        assert_eq!(definitions_hash(&pack("gems", &[], &[])), "6c62272e07bb014262b821756295c58d");
        for other in [
            pack("gems", &[("ore", r#"{"light": 4, "hardness": 2.5}"#), ("lamp", "{}")], &[]),
            pack("gems", &[("ore", r#"{"light": 3, "hardness": 2.5}"#)], &[("lamp", "{}")]),
            pack("jems", &[("ore", r#"{"light": 3, "hardness": 2.5}"#), ("lamp", "{}")], &[]),
        ] {
            assert_ne!(definitions_hash(&a), definitions_hash(&other));
        }
    }

    #[test]
    fn the_numbering_hash_sees_every_number_and_not_the_order_given() {
        let gems = pack("gems", &[("lamp", r#"{"properties": {"lit": ["false", "true"]}}"#)], &[("ruby", "{}")]);
        let alloys = pack("alloys", &[("bronze", "{}")], &[]);
        let of = |packs: &[ContentPack]| numbering(&build(packs).0);
        assert_eq!(of(&[]), 0);
        assert_eq!(of(&[pack("gems", &[], &[])]), 0);
        let both = of(&[gems.clone(), alloys.clone()]);
        assert_ne!(both, 0);
        assert_eq!(both, of(&[alloys.clone(), gems.clone()]));
        // What a block looks like moves no number.
        assert_eq!(both, of(&[gems.clone(), pack("alloys", &[("bronze", r#"{"light": 3}"#)], &[])]));
        for other in [
            vec![gems.clone()],
            vec![gems.clone(), alloys.clone(), pack("tin", &[], &[("tin", "{}")])],
            vec![gems.clone(), pack("alloys", &[("bronzf", "{}")], &[])],
            vec![pack("gems", &[("lamp", r#"{"properties": {"lit": ["true", "false"]}}"#)], &[("ruby", "{}")]), alloys],
        ] {
            assert_ne!(both, of(&other));
        }
    }

    /// Whatever a definition holds, it is refused or its tables can be
    /// built; nothing panics.
    #[test]
    fn any_value_in_any_field_is_refused_or_registers() {
        let junk = [
            "null",
            "true",
            "0",
            "1",
            "-1",
            "16",
            "64",
            "255",
            "256",
            "0.5",
            "1e30",
            "-1e30",
            "18446744073709551615",
            "\"\"",
            "\"none\"",
            "\"all\"",
            "\"cross\"",
            "\"loot\"",
            "\"\\u0000\"",
            "\"a:b\"",
            "[]",
            "[null]",
            "{}",
            "[[0,0,0,1,1,1]]",
            "[[0,0,0,0,0,0]]",
            "[[]]",
            "[\"a\"]",
            "{\"\": 1}",
            "{\"all\": \"a:b\"}",
            "{\"a\": [\"b\"]}",
            "{\"kind\": \"axe\", \"level\": \"gold\", \"speed\": 0}",
            "{\"nutrition\": 0}",
        ];
        let blocks = [
            "name",
            "textures",
            "shape",
            "render",
            "hardness",
            "resistance",
            "tool",
            "level",
            "requires_tool",
            "sound",
            "light",
            "opacity",
            "facing",
            "properties",
            "drops",
            "flammable",
            "gravity",
            "random_ticks",
            "item",
        ];
        let items = [
            "name",
            "texture",
            "max_stack",
            "durability",
            "rarity",
            "tool",
            "food",
            "fuel_ticks",
            "glint",
            "lore",
            "tab",
        ];
        let mut registered = 0;
        for value in junk {
            for field in blocks {
                let json = format!("{{\"{field}\": {value}}}");
                let pack = pack("gems", &[("thing", &json)], &[]);
                let (reg, report) = build(std::slice::from_ref(&pack));
                assert_eq!(reg.blocks.is_empty(), !problems(&report).is_empty(), "{json}");
                assert_eq!(table_entries(&reg).len(), STATES);
                assert_eq!(definitions_hash(&pack).len(), 32);
                registered += reg.blocks.len();
            }
            for field in items {
                let json = format!("{{\"{field}\": {value}}}");
                let (reg, report) = build(&[pack("gems", &[], &[("thing", &json)])]);
                assert_eq!(reg.items.is_empty(), !problems(&report).is_empty(), "{json}");
                registered += reg.items.len();
            }
        }
        assert!(registered > 60, "{registered}");
        // Names that aren't, and a mod with more files than there are numbers.
        for name in ["", "../up", "A", "a b", "a.b", "a:b", "\u{e9}", &"x".repeat(65)] {
            let (reg, report) = build(&[pack("gems", &[(name, "{}")], &[(name, "{}")])]);
            assert_eq!((reg.blocks.len(), problems(&report).len()), (0, 2), "{name}");
        }
        for id in ["", "a", "Gems", "9gems", "minecraft", "voxelcraft", "a:b", "../gems", &"x".repeat(33)] {
            let (reg, report) = build(&[pack(id, &[("thing", "{}")], &[])]);
            assert_eq!((reg.blocks.len(), problems(&report).len()), (0, 1), "{id}");
        }
    }
}
