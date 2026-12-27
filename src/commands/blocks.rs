//! Block state and block predicate arguments (`BlockStateArgument`,
//! `BlockPredicateArgument`), and `/fill`, `/clone`, `/setblock` and
//! `execute if blocks` on them.

use std::collections::VecDeque;
use std::sync::OnceLock;

use glam::IVec3;
use rustc_hash::FxHashMap;

use super::parse::Cmd;
use super::reader::{Parse, Reader};
use super::{Server, Source};
use crate::java_registry::{self, registry_names};
use crate::loot_data::full_id;
use crate::resource_pack::models::state::Derived;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::slab_stair_states::{self, SlabType};
use crate::world::terrain::Dimension;
use crate::world::{self, java_feature};

#[cfg(test)]
mod facing_tests;
#[cfg(test)]
mod placing_tests;
mod states;
#[cfg(test)]
mod states_tests;
#[cfg(test)]
mod timing_tests;

pub(crate) use states::java_states;
pub use states::unkept_defaults;
use states::{Asked, Refused};

struct Ids {
    /// Java's id of each state.
    by_state: Vec<Option<&'static str>>,
}

fn ids() -> &'static Ids {
    static IDS: OnceLock<Ids> = OnceLock::new();
    IDS.get_or_init(|| {
        crate::mods::content::seal();
        let names = registry_names()["blocks"].as_object();
        let names = || names.into_iter().flatten().map(|(id, n)| (id.as_str(), n.as_str().unwrap_or("")));
        let by_name = java_registry::state_java_ids(names());
        let known: FxHashMap<&str, &'static str> = names().map(|(id, _)| (id, id)).collect();
        let by_state = (0..STATE_CAPACITY as u16)
            .map(|i| {
                use world::redstone_blocks::Component;
                match Block(i) {
                    Block::AIR => Some("air"),
                    // v1.13 Track 1: a mod's block has its whole id.
                    b if crate::mods::content::owns_state(i) => Some(crate::mods::content::block_type(b)?.id),
                    // Java's torch on a wall is a block of its own.
                    b if matches!(world::redstone_blocks::component(b), Some(Component::Torch { mount: 1.., .. })) => {
                        known.get("redstone_wall_torch").copied()
                    }
                    b => by_name.get(b.name()).and_then(|id| known.get(id.as_str())).copied(),
                }
            })
            .collect();
        Ids { by_state }
    })
}

/// Java's id of a block state, or `None` for a state that is no Java
/// block (unregistered states and VoxelCraft's own). A block whose mod is
/// missing has the id its mod gave it, so no command takes it for air.
pub fn state_java_id(b: Block) -> Option<&'static str> {
    ids().by_state.get(b.0 as usize).copied().flatten().or_else(|| crate::mods::content::saved::missing_id(b))
}

/// Java's id of a block, without its namespace; a mod's block's with it.
pub fn java_id(b: Block) -> &'static str {
    state_java_id(b).unwrap_or("air")
}

/// v1.13 Track 14: the id of a block's loot table. A torch, sign, banner,
/// head or coral fan on a wall has the one of the block it is on the floor
/// (`Properties.overrideLootTable` in `Blocks`).
pub fn loot_table(b: Block) -> String {
    format!("minecraft:blocks/{}", java_id(b).trim_start_matches("minecraft:").replace("wall_", ""))
}

/// The Java properties the game keeps for a block, by name. One it works out
/// from the blocks beside it, or doesn't keep at all, isn't among them.
pub fn properties(b: Block) -> Vec<(&'static str, &'static str)> {
    if crate::mods::content::owns_state(b.0) {
        return crate::mods::content::properties(b);
    }
    states::properties(b)
}

/// v1.13 Track 14: [`properties`] of a block in the world, with those the game
/// works out from the blocks beside it (`beside` gives them by their offset):
/// what a fence, pane, wall, redstone dust, string or chorus plant joins,
/// whether a gate is in a wall, what a door's upper half has of its lower,
/// the instrument of a note block and how far a natural leaf is from a log.
pub fn properties_at(b: Block, beside: &dyn Fn(IVec3) -> Block) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    if let Some(kind) = Derived::of(b) {
        kind.props(kind.combo(b, beside), &mut out);
    }
    if states::is_natural_leaf(b) {
        out.push(("distance", world::leaves::natural_distance(beside).to_string()));
    }
    for (key, value) in properties(b) {
        if !out.iter().any(|(k, _)| *k == key) {
            out.push((key, value.to_owned()));
        }
    }
    out.sort_by_key(|(key, _)| *key);
    out
}

/// The names of the properties Java's block `id` has.
pub fn property_names(id: &str) -> Option<Vec<&'static str>> {
    Some(Asked::new(id)?.names().collect())
}

/// The values the debug stick steps through, in the block definition's
/// order. An id has the form returned by [`state_java_id`].
pub(crate) fn property_values(id: &str, key: &str) -> Option<&'static [&'static str]> {
    if id.contains(':') {
        let ty = crate::mods::content::find_block(id)?;
        return ty.properties.iter().find(|(k, _)| *k == key).map(|(_, v)| v.as_slice());
    }
    Asked::new(id)?.values(key)
}

/// v1.8 Track 6: `NbtUtils.readBlockState` for a Java id and its
/// properties: an unknown block is air, and a property or value the game's
/// block doesn't have leaves it as it is.
pub(super) fn from_java_state(id: &str, props: &[(String, String)]) -> Block {
    // Palette entries are complete ids. Avoid scanning the registry for
    // command suggestions once for every decoded template cell.
    let Ok((_, mut named)) = read_block(&mut Reader::quiet(id)) else { return Block::AIR };
    for (key, value) in props {
        let _ = named.ask(key, value);
    }
    named.nearest()
}

/// `b` with one property changed, if it takes the value. A property of its
/// Java block that the state doesn't keep takes any of its values and
/// changes nothing.
pub fn with_property(b: Block, key: &str, value: &str) -> Option<Block> {
    if crate::mods::content::owns_state(b.0) {
        return crate::mods::content::with_property(b, key, value);
    }
    states::with_property(b, key, value)
}

/// A block an argument names, taking its properties one at a time.
enum Named {
    Java(Asked),
    /// A mod's block, or one of the game's that Java doesn't have.
    Other(Block),
}

impl Named {
    fn names(&self) -> Vec<&'static str> {
        match self {
            Named::Java(asked) => asked.names().collect(),
            Named::Other(b) => properties(*b).into_iter().map(|(k, _)| k).collect(),
        }
    }

    fn ask(&mut self, key: &str, value: &str) -> Result<(), Refused> {
        match self {
            Named::Java(asked) => asked.ask(key, value),
            Named::Other(b) => {
                *b = with_property(*b, key, value).ok_or(Refused::Value)?;
                Ok(())
            }
        }
    }

    /// The game's state for it, or which of the properties has a value none
    /// of its states has.
    fn block(&self) -> Result<Block, usize> {
        match self {
            Named::Java(asked) => asked.block(),
            Named::Other(b) => Ok(*b),
        }
    }

    /// [`Self::block`] without the properties no state has.
    fn nearest(self) -> Block {
        match self {
            Named::Java(asked) => asked.nearest(),
            Named::Other(b) => b,
        }
    }
}

type Properties = Vec<(String, String)>;

/// `[key=value,…]` after a block id or tag.
fn read_properties(r: &mut Reader, block: &str, known: Option<&Named>) -> Parse<Properties> {
    let mut out: Properties = Vec::new();
    if !r.eat('[') {
        return Ok(out);
    }
    r.eat_spaces();
    let known = known.map(Named::names);
    while r.peek().is_some_and(|c| c != ']') {
        let at = r.at;
        if let Some(known) = &known {
            r.suggest(at, known.iter().map(|k| format!("{k}=")));
        }
        let key = r.string()?;
        if known.as_ref().is_some_and(|known| !known.contains(&key.as_str())) {
            return r.error_at(at, format!("Block {block} does not have property '{key}'"));
        }
        if out.iter().any(|(k, _)| *k == key) {
            return r.error_at(at, format!("Property '{key}' can only be set once for block {block}"));
        }
        r.eat_spaces();
        if !r.eat('=') {
            return r.error(format!("Expected value for property '{key}' on block {block}"));
        }
        r.eat_spaces();
        let value = r.string()?;
        out.push((key, value));
        r.eat_spaces();
        if !r.eat(',') {
            break;
        }
        r.eat_spaces();
    }
    if !r.eat(']') {
        return r.error("Expected closing ] for block state properties");
    }
    Ok(out)
}

/// The error for a value Java's block, or the game's, never has.
fn not_accepted<T>(r: &Reader, at: usize, block: &str, (key, value): &(String, String)) -> Parse<T> {
    r.error_at(at, format!("Block {block} does not accept '{value}' for {key} property"))
}

fn read_block(r: &mut Reader) -> Parse<(String, Named)> {
    let at = r.at;
    r.suggest(at, registry_names()["blocks"].as_object().into_iter().flat_map(|m| m.keys()));
    r.suggest(at, crate::mods::content::blocks().iter().map(|t| t.id));
    let id = r.id()?.trim_start_matches("minecraft:").to_string();
    if let Some(asked) = Asked::new(&id) {
        return Ok((id, Named::Java(asked)));
    }
    let english = registry_names()["blocks"][&id].as_str().unwrap_or("");
    match java_registry::block(&id, english) {
        // A name of the game's own for a block Java names otherwise.
        Some(b) => match state_java_id(b).and_then(Asked::new) {
            Some(asked) => Ok((id, Named::Java(asked))),
            None => Ok((id, Named::Other(b))),
        },
        None => r.error_at(at, format!("Unknown block type '{}'", full_id(&id))),
    }
}

fn refuse_nbt<T>(r: &Reader, out: T) -> Parse<T> {
    if r.peek() == Some('{') { r.error("Block data isn't supported yet") } else { Ok(out) }
}

/// `BlockStateArgument`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockArg(pub Block);

impl BlockArg {
    pub fn parse(r: &mut Reader) -> Parse<Self> {
        let state = Self::parse_state(r)?;
        refuse_nbt(r, state)
    }

    /// Inline data belongs to the operator's block input. Item placement
    /// and block predicates never take this path.
    pub(super) fn setblock(r: &mut Reader) -> Parse<(Self, Option<crate::nbt::Compound>)> {
        let state = Self::parse_state(r)?;
        if r.peek() == Some('{') && super::block_nbt::accepts_input(state.0) {
            return Ok((state, Some(super::nbt_path::compound(r)?)));
        }
        refuse_nbt(r, (state, None))
    }

    fn parse_state(r: &mut Reader) -> Parse<Self> {
        if r.peek() == Some('#') {
            return r.error("Tags aren't allowed here; only actual blocks are");
        }
        let (id, mut named) = read_block(r)?;
        let name = full_id(&id);
        let at = r.at;
        let given = read_properties(r, &name, Some(&named))?;
        for pair in &given {
            if named.ask(&pair.0, &pair.1).is_err() {
                return not_accepted(r, at, &name, pair);
            }
        }
        match named.block() {
            Ok(block) => Ok(Self(block)),
            Err(i) => not_accepted(r, at, &name, &given[i]),
        }
    }
}

/// v1.12 Track 6: Java 26.4's `BlockState.CODEC` as the block particle
/// options read it (`BlockParticleOption.codec`, with
/// `BLOCK.byNameCodec()` and `defaultBlockState` as the alternative): a
/// block id names its default state; `{id, properties}` sets each
/// property it names, and `StateHolder.codec`'s
/// `lenientOptionalFieldOf` keeps the default for a property that is
/// missing, isn't a string or isn't one of the block's values. Keys the
/// block hasn't are ignored.
pub fn state_codec(v: &serde_json::Value, key: &str) -> Result<Block, String> {
    let (id, properties) = match v {
        serde_json::Value::String(id) => (id.as_str(), None),
        serde_json::Value::Object(o) => match o.get("id").and_then(serde_json::Value::as_str) {
            Some(id) => (id, o.get("properties").and_then(serde_json::Value::as_object)),
            None => return Err(format!("No key id in MapLike[{v}]")),
        },
        _ => return Err(format!("No key {key}")),
    };
    let mut r = Reader::new(id, &[]);
    let (_, mut named) = read_block(&mut r).map_err(|e| e.message)?;
    if !r.rest().is_empty() {
        return Err(format!("Unknown block type '{}'", full_id(id)));
    }
    for (key, value) in properties.into_iter().flatten() {
        if let Some(value) = value.as_str() {
            let _ = named.ask(key, value);
        }
    }
    Ok(named.nearest())
}

/// `BlockPredicateArgument`.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockTest {
    id: String,
    tag: bool,
    properties: Properties,
}

impl BlockTest {
    pub fn parse(r: &mut Reader) -> Parse<Self> {
        let at = r.at;
        let out = if r.eat('#') {
            let id = r.id()?.trim_start_matches("minecraft:").to_string();
            if !super::tags::block_tag_known(&id) {
                return r.error_at(at, format!("Unknown block tag '{}'", full_id(&id)));
            }
            let properties = read_properties(r, &format!("#{}", full_id(&id)), None)?;
            Self { id, tag: true, properties }
        } else {
            let (id, mut named) = read_block(r)?;
            let name = full_id(&id);
            let at = r.at;
            let properties = read_properties(r, &name, Some(&named))?;
            for pair in &properties {
                if named.ask(&pair.0, &pair.1).is_err() {
                    return not_accepted(r, at, &name, pair);
                }
            }
            Self { id, tag: false, properties }
        };
        refuse_nbt(r, out)
    }

    fn has_properties(&self) -> bool {
        !self.properties.is_empty()
    }

    fn is_block(&self, b: Block) -> bool {
        if self.tag {
            return super::tags::block_tagged(&self.id, b);
        }
        java_id(b) == self.id
            // Blocks of Java's that the game has as another: a cave's air.
            || matches!(self.id.as_str(), "cave_air" | "void_air")
                && java_feature::is_block(&self.id, b)
    }

    /// v1.13 Track 14: what the test says of `b` before looking at the blocks
    /// beside it. A property the game doesn't keep, and can't work out, is no
    /// match whatever its value.
    pub fn answer(&self, b: Block) -> Answer {
        if !self.is_block(b) {
            return Answer::No;
        }
        let mut answer = Answer::Yes;
        for (key, value) in &self.properties {
            if Derived::of(b).is_some_and(|kind| kind.names().contains(&key.as_str())) {
                answer = Answer::AskNeighbours;
            } else if kept_value(b, key) != Some(value.as_str()) {
                return Answer::No;
            }
        }
        answer
    }

    /// Whether `b` matches where it is; `beside` gives the blocks around it by
    /// their offset.
    pub fn matches_at(&self, b: Block, beside: &dyn Fn(IVec3) -> Block) -> bool {
        match self.answer(b) {
            Answer::Yes => true,
            Answer::No => false,
            Answer::AskNeighbours => {
                let Some(kind) = Derived::of(b) else { return false };
                let mut has = Vec::new();
                kind.props(kind.combo(b, beside), &mut has);
                let of_kind = kind.names();
                let asked = self.properties.iter().filter(|(key, _)| of_kind.contains(&key.as_str()));
                asked.into_iter().all(|(key, value)| has.iter().any(|(k, v)| *k == key.as_str() && v == value))
            }
        }
    }

    /// [`Self::matches_at`] for the block at `p`.
    pub fn matches_in(&self, world: &world::World, p: IVec3) -> bool {
        world.get_block(p).is_some_and(|b| self.matches_at(b, &|d| world.get_block(p + d).unwrap_or(Block::AIR)))
    }
}

/// What a [`BlockTest`] says of a block state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// The blocks beside it decide ([`BlockTest::matches_at`]).
    AskNeighbours,
}

/// The value of a property `b` keeps, or that all blocks like it have.
fn kept_value(b: Block, key: &str) -> Option<&'static str> {
    if crate::mods::content::owns_state(b.0) {
        return crate::mods::content::property(b, key);
    }
    states::property(b, key).or_else(|| {
        // `SlabBlock.canPlaceLiquid`: a double slab takes no water.
        let double = key == "waterlogged" && slab_stair_states::slab_type(b) == Some(SlabType::Double);
        double.then_some("false")
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FillMode {
    Replace,
    Outline,
    Hollow,
    Destroy,
    Keep,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CloneMode {
    Force,
    Move,
    Normal,
}

/// Which source blocks `/clone` copies.
#[derive(Clone, Debug)]
pub enum Mask {
    All,
    NotAir,
    Matching(BlockTest),
}

/// `BoundingBox.fromCorners`.
#[derive(Clone, Copy)]
struct Area {
    min: IVec3,
    max: IVec3,
}

impl Area {
    fn new(a: IVec3, b: IVec3) -> Self {
        Self { min: a.min(b), max: a.max(b) }
    }

    fn volume(self) -> i64 {
        let d = self.max.as_i64vec3() - self.min.as_i64vec3() + 1;
        // Coordinates reach i32's ends, so a product can pass i64's.
        d.x.saturating_mul(d.y).saturating_mul(d.z)
    }

    fn check(self, most: i64) -> Result<(), String> {
        let n = self.volume();
        if n > most {
            return Err(format!("Too many blocks in the specified area (maximum {most}, but specified {n})"));
        }
        Ok(())
    }

    fn overlaps(self, o: Area) -> bool {
        self.min.cmple(o.max).all() && self.max.cmpge(o.min).all()
    }

    fn at(self, min: IVec3) -> Area {
        Area { min, max: min.saturating_add(self.max - self.min) }
    }

    /// Every cell, x first, then y, then z (`BlockPos.betweenClosed`).
    fn cells(self) -> impl Iterator<Item = IVec3> {
        let Area { min, max } = self;
        (min.z..=max.z)
            .flat_map(move |z| (min.y..=max.y).flat_map(move |y| (min.x..=max.x).map(move |x| IVec3::new(x, y, z))))
    }

    /// `hasChunksAt`, for terrain that loads in layers too.
    fn loaded(self, world: &world::World) -> bool {
        let (min, max) = (self.min >> 4, self.max >> 4);
        Area { min, max }.cells().all(|c| chunk_loaded(world, c << 4))
    }
}

const NOT_LOADED: &str = "That position is not loaded";

/// Whether the terrain at a column is in, at `p`'s height.
pub(super) fn chunk_loaded(world: &world::World, p: IVec3) -> bool {
    world.is_loaded(p.with_y(p.y.clamp(world.min_y(), world.max_y() - 1)))
}

/// v1.13 Track 6: [`Area::loaded`] for the box between two corners.
pub(super) fn area_loaded(world: &world::World, a: IVec3, b: IVec3) -> bool {
    Area::new(a, b).loaded(world)
}

impl Server<'_> {
    /// `BlockPosArgument.getLoadedBlockPos`.
    pub(super) fn loaded_block(
        &self,
        source: &Source,
        level: usize,
        pos: super::reader::Position,
    ) -> Result<IVec3, String> {
        self.loaded_cell(level, pos.block(&self.at(source)))
    }

    /// v1.13 Track 6: [`Self::loaded_block`] for a cell.
    pub(super) fn loaded_cell(&self, level: usize, p: IVec3) -> Result<IVec3, String> {
        let world = &self.levels[level].world;
        // `isInWorldBounds`: the world border's furthest reach.
        let inside = p.x.unsigned_abs().max(p.z.unsigned_abs()) <= 30_000_000;
        if inside && world.contains_y(p.y) && !chunk_loaded(world, p) {
            return Err(NOT_LOADED.into());
        }
        if !inside || !world.contains_y(p.y) {
            return Err("That position is out of this world!".into());
        }
        Ok(p)
    }

    fn most_blocks(&self) -> i64 {
        i64::from(self.rules.int("max_block_modifications"))
    }

    /// A selector in the next command can already target a golem built
    /// by this one. Adding it only appends to the list of command targets.
    fn finish_golems(&mut self, level: usize) {
        let level = &mut self.levels[level];
        crate::entity::golem::finish_golems(level.world, level.entities);
    }

    pub(super) fn fill(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let Cmd::Fill { corners, block, mode, filter, strict } = cmd else { unreachable!("a fill") };
        let level = self.source_level(source)?;
        let corners = [self.loaded_block(source, level, corners[0])?, self.loaded_block(source, level, corners[1])?];
        let count = self.fill_blocks(level, corners, block.0, *mode, filter.as_ref(), *strict)?;
        if count == 0 {
            return Err("No blocks were filled".into());
        }
        self.say(format!("Successfully filled {count} block(s)"));
        Ok(count)
    }

    /// v1.13 Track 6: `/fill` between two loaded corners: how many blocks
    /// it changed.
    pub(super) fn fill_blocks(
        &mut self,
        level: usize,
        corners: [IVec3; 2],
        block: Block,
        mode: FillMode,
        filter: Option<&BlockTest>,
        strict: bool,
    ) -> Result<i32, String> {
        let area = Area::new(corners[0], corners[1]);
        area.check(self.most_blocks())?;
        self.spend(super::run::block_cost(area.volume()))?;
        let world = &mut *self.levels[level].world;
        // Java loads what lies between the corners.
        if !area.loaded(world) {
            return Err(NOT_LOADED.into());
        }
        // `BlockState.updateNeighbourShapes`: in Java too a fence lets go of
        // the one before it as soon as that is filled, but not in strict
        // mode, so there the filter sees them all first.
        let before: Option<Vec<bool>> = filter
            .filter(|f| strict && f.has_properties())
            .map(|f| area.cells().map(|p| f.matches_in(world, p)).collect());
        // Ordinary command writes already defer their meshes. The destroy
        // mode uses the synchronous break path for particles, drops and
        // neighbours, so also group any immediate meshes it requests.
        let count = world.with_deferred_meshing(|world| {
            let mut changed = Vec::new();
            let mut count = 0;
            for (i, p) in area.cells().enumerate() {
                let Some(old) = world.before_command(p) else { continue };
                let wanted = match (&before, filter) {
                    (Some(before), _) => before[i],
                    (None, Some(f)) => f.matches_in(world, p),
                    (None, None) => true,
                };
                if mode == FillMode::Keep && old.block != Block::AIR || !wanted {
                    continue;
                }
                let shell = p.cmpeq(area.min).any() || p.cmpeq(area.max).any();
                let block = match mode {
                    FillMode::Outline if !shell => continue,
                    FillMode::Hollow if !shell => Block::AIR,
                    _ => block,
                };
                let broke = mode == FillMode::Destroy && world.destroy_block(p, true);
                let placed = world.place_by_command(p, block, strict);
                if placed {
                    changed.push((p, old));
                }
                count += i32::from(placed || broke);
            }
            if !strict {
                for (p, old) in changed {
                    world.updated_by_command(p, old);
                }
            }
            count
        });
        self.finish_golems(level);
        Ok(count)
    }

    pub(super) fn set_block(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let Cmd::SetBlock { pos, block, data, mode, strict } = cmd else { unreachable!("a setblock") };
        if let Some(data) = data {
            self.spend(data.weight())?;
            super::block_nbt::check_input(block.0, data)?;
        }
        let level = self.source_level(source)?;
        let p = self.loaded_block(source, level, *pos)?;
        // v1.13 Track 7: a mod pays for the change, and for a light's, which
        // is worked out at once.
        let light = |b: Block| b.emission();
        let lit = self.levels[level].world.get_block(p).is_some_and(|old| light(old) != light(block.0));
        self.mod_pays(|| if lit { super::run::block_cost(200) } else { super::run::block_cost(1) })?;
        if !self.change_block(level, p, block.0, data.as_ref(), *mode, *strict) {
            return Err("Could not set the block".into());
        }
        self.say(format!("Changed the block at {}, {}, {}", p.x, p.y, p.z));
        Ok(1)
    }

    /// v1.13 Track 6: `/setblock` at a loaded cell, with data that
    /// [`super::block_nbt::check_input`] took: whether anything changed.
    pub(super) fn change_block(
        &mut self,
        level: usize,
        p: IVec3,
        block: Block,
        data: Option<&crate::nbt::Compound>,
        mode: FillMode,
        strict: bool,
    ) -> bool {
        let world = &mut *self.levels[level].world;
        let broke = match mode {
            FillMode::Keep if world.get_block(p) != Some(Block::AIR) => return false,
            FillMode::Destroy => world.destroy_block(p, true),
            _ => false,
        };
        let Some(old) = world.before_command(p) else { return false };
        let mut changed =
            if strict { world.place_by_command(p, block, true) } else { world.place_block_input(p, old.block, block) };
        if let Some(data) = data
            // Placement can waterlog the block or join a chest to its neighbour.
            && world.get_block(p).is_some_and(|placed| java_id(placed) == java_id(block))
        {
            changed |= self.place_block_data(level, p, data);
        }
        // Breaking a block to leave air counts (`destroy` with air).
        changed |= broke && block == Block::AIR;
        if changed && !strict {
            let world = &mut *self.levels[level].world;
            world.updated_by_command(p, old);
            world.update_block_light();
            self.finish_golems(level);
        }
        changed
    }

    pub(super) fn clone_blocks(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let Cmd::Clone { from, to, corners, mask, mode, strict } = cmd else { unreachable!("a clone") };
        for d in [from, to].into_iter().flatten() {
            self.prepare_level(*d);
        }
        let level = |d: &Option<Dimension>| self.loaded_level(d.unwrap_or(source.dimension));
        let (from, to) = (level(from)?, level(to)?);
        let area =
            Area::new(self.loaded_block(source, from, corners[0])?, self.loaded_block(source, from, corners[1])?);
        let dest = area.at(self.loaded_block(source, to, corners[2])?);
        if *mode == CloneMode::Normal && from == to && area.overlaps(dest) {
            return Err("The source and destination areas cannot overlap".into());
        }
        area.check(self.most_blocks())?;
        self.spend(super::run::block_cost(area.volume()))?;
        if !area.loaded(self.levels[from].world) || !dest.loaded(self.levels[to].world) {
            return Err(NOT_LOADED.into());
        }
        // Solid blocks, then those with contents, then the rest.
        let mut copies: [Vec<_>; 3] = Default::default();
        let mut sources = VecDeque::new();
        let mut ticks = world::redstone::CopiedTicks::default();
        let world = &*self.levels[from].world;
        let target = &*self.levels[to].world;
        for p in area.cells() {
            let Some(b) = world.get_block(p) else { continue };
            let q = p - area.min + dest.min;
            ticks.capture(world, p, q, b);
            let copied = match mask {
                Mask::All => true,
                Mask::NotAir => b != Block::AIR,
                Mask::Matching(test) => test.matches_in(world, p),
            };
            if !copied {
                continue;
            }
            let contents = world.contents(p);
            // v1.13: a mod also pays for what is in them, before the next.
            if self.allowance.is_some() && !contents.is_empty() {
                super::run::pay(&mut self.allowance, super::run::copy_work(contents.saved_bytes()));
                if self.allowance == Some(0) {
                    return Err(super::run::TOO_MUCH.into());
                }
            }
            let order = if !contents.is_empty() || super::block_nbt::accepts_input(b) {
                1
            } else if b.is_opaque() || world::mount_states::collision_is_full(b) {
                0
            } else {
                2
            };
            // CloneCommands.clearBlocksList pushes attachments to the
            // front and interleaves solids and block entities at the back.
            if *mode == CloneMode::Move {
                if order == 2 {
                    sources.push_front(p);
                } else {
                    sources.push_back(p);
                }
            }
            // Snapshot before move clears an overlapping source. Past the
            // build limit a block is lost, moved or not, as in Java.
            let previous = target.before_command(q).filter(|_| target.contains_y(q.y));
            if *mode == CloneMode::Move && from == to && area.min.cmple(q).all() && area.max.cmpge(q).all() {
                ticks.keep_destination(target, q, b);
            }
            copies[order].push((p, b, contents, previous));
        }
        if *mode == CloneMode::Move {
            let world = &mut *self.levels[from].world;
            for &p in &sources {
                world.place_copy_barrier(p, Block::AIR, *strict);
            }
            for p in sources {
                world.remove_move_barrier(p, *strict);
            }
        }
        let dimension = self.levels[to].dimension;
        let destinations = || {
            copies
                .iter()
                .flatten()
                .filter_map(|&(p, b, ref contents, old)| Some((p - area.min + dest.min, b, contents, old?)))
        };
        // CloneCommands clears in reverse order, installs every state,
        // then loads the block entities. Even identical states receive
        // fresh data and the final non-strict neighbour notification.
        let world = &mut *self.levels[to].world;
        for (q, b, ..) in destinations().rev() {
            world.place_copy_barrier(q, b, *strict);
        }
        ticks.restore_destinations(world);
        let mut count = 0;
        for (q, b, ..) in destinations() {
            count += i32::from(world.place_cloned_state(q, b, *strict));
        }
        for (p, b, contents, old) in &copies[1] {
            if old.is_none() {
                continue;
            }
            let q = *p - area.min + dest.min;
            let world = &mut *self.levels[to].world;
            world.set_contents(q, contents);
            world.container_changed(q);
            // CloneCommands writes the captured state again after
            // setChanged, even if onPlace changed one of its properties.
            world.place_cloned_state(q, *b, *strict);
            if world::workstations::is_lectern(*b) {
                self.resolve_lectern_book(dimension, q);
            }
        }
        let world = &mut *self.levels[to].world;
        if !strict {
            for (p, _, _, old) in destinations().rev() {
                world.updated_by_command(p, old);
            }
        }
        // CloneCommands checks the write count last, even when the
        // filter matched nothing or only barriers were moved.
        ticks.apply(world);
        self.finish_golems(to);
        if count == 0 {
            return Err("No blocks were cloned".into());
        }
        self.say(format!("Successfully cloned {count} block(s)"));
        Ok(count)
    }

    /// `ExecuteCommand.checkRegions`: how many cells match, or `None` when
    /// one differs.
    pub(super) fn same_blocks(
        &mut self,
        level: usize,
        [start, end, dest]: [IVec3; 3],
        masked: bool,
    ) -> Result<Option<i32>, String> {
        let area = Area::new(start, end);
        area.check(32_768)?;
        self.spend(area.volume() as u64)?;
        let world = &*self.levels[level].world;
        let mut count = 0;
        for p in area.cells() {
            let b = world.get_block(p);
            if masked && b == Some(Block::AIR) {
                continue;
            }
            let q = p - area.min + dest;
            if b != world.get_block(q) || !world.same_contents(p, q) {
                return Ok(None);
            }
            count += 1;
        }
        Ok(Some(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every block a command can place reads back as the block it named.
    #[test]
    fn block_ids_survive_the_round_trip() {
        let mut wrong = Vec::new();
        for id in registry_names()["blocks"].as_object().unwrap().keys() {
            let mut r = Reader::new(id, &[]);
            let Ok(BlockArg(b)) = BlockArg::parse(&mut r) else { continue };
            if !BlockTest::parse(&mut Reader::new(id, &[])).is_ok_and(|t| t.answer(b) == Answer::Yes) {
                wrong.push(format!("{id} -> {} ({})", b.name(), java_id(b)));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(java_id(world::stone_blocks::DIAMOND_BLOCK), "diamond_block");
        let mut r = Reader::new("diamond_block", &[]);
        assert_eq!(BlockArg::parse(&mut r).ok().map(|b| b.0), Some(world::stone_blocks::DIAMOND_BLOCK));
    }

    /// `/fill ... replace air` must not take a missing mod's block for air.
    #[test]
    fn a_missing_mods_block_is_not_air() {
        use crate::mods::content::saved::{self, Keep};
        let lamp = saved::state_from_name("away_mod:lamp[lit=true]", Keep::Loose).unwrap();
        assert!(saved::is_missing(lamp));
        assert_eq!(java_id(lamp), "away_mod:lamp");
        assert_eq!(java_id(saved::UNNAMED), "voxelcraft:unknown_block");
        let air = BlockTest::parse(&mut Reader::new("air", &[])).ok().unwrap();
        assert!(air.answer(Block::AIR) == Answer::Yes);
        assert!(air.answer(lamp) == Answer::No && air.answer(saved::UNNAMED) == Answer::No);
    }
}
