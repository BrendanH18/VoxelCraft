//! Block state and block predicate arguments (`BlockStateArgument`,
//! `BlockPredicateArgument`), and `/fill`, `/clone`, `/setblock` and
//! `execute if blocks` on them.

use std::sync::OnceLock;

use glam::IVec3;
use rustc_hash::FxHashMap;

use super::parse::Cmd;
use super::reader::{Parse, Reader};
use super::{Server, Source};
use crate::java_registry::{self, registry_names};
use crate::loot_data::full_id;
use crate::world::block::{Block, Facing, RailShape, STATE_CAPACITY, Shaped};
use crate::world::slab_stair_states::{self, SlabType, StairShape};
use crate::world::terrain::Dimension;
use crate::world::wood::signs::{self, Mount};
use crate::world::{self, java_feature};

struct Ids {
    /// Java's id of each state.
    by_state: Vec<Option<&'static str>>,
    states: FxHashMap<&'static str, Vec<u16>>,
}

fn ids() -> &'static Ids {
    static IDS: OnceLock<Ids> = OnceLock::new();
    IDS.get_or_init(|| {
        crate::mods::content::seal();
        let names = registry_names()["blocks"].as_object();
        let names = || names.into_iter().flatten().map(|(id, n)| (id.as_str(), n.as_str().unwrap_or("")));
        let by_name = java_registry::state_java_ids(names());
        let known: FxHashMap<&str, &'static str> = names().map(|(id, _)| (id, id)).collect();
        let mut states: FxHashMap<&'static str, Vec<u16>> = FxHashMap::default();
        let by_state = (0..STATE_CAPACITY as u16)
            .map(|i| {
                let id = match Block(i) {
                    Block::AIR => "air",
                    // v1.13 Track 1: a mod's block has its whole id.
                    b if crate::mods::content::owns_state(i) => crate::mods::content::block_type(b)?.id,
                    b => by_name.get(b.name()).and_then(|id| known.get(id.as_str())).copied()?,
                };
                states.entry(id).or_default().push(i);
                Some(id)
            })
            .collect();
        Ids { by_state, states }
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

fn pillar(b: Block, axis: IVec3) -> Option<Block> {
    world::wood::axis_placed(b, axis)
        .or_else(|| world::stone_blocks::axis_placed(b, axis))
        .or_else(|| world::nether_biome_blocks::axis_placed(b, axis))
        .or_else(|| world::ice_calcite::axis_placed(b, axis))
}

fn facing_name(f: Facing) -> &'static str {
    match f {
        Facing::South => "south",
        Facing::North => "north",
        Facing::East => "east",
        Facing::West => "west",
    }
}

/// The Java properties the game keeps for a block.
pub fn properties(b: Block) -> Vec<(&'static str, String)> {
    if crate::mods::content::owns_state(b.0) {
        return crate::mods::content::properties(b).into_iter().map(|(k, v)| (k, v.to_string())).collect();
    }
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let flag = |v: bool| v.to_string();
    if b.waterloggable() {
        out.push(("waterlogged", flag(b.is_waterlogged())));
    }
    if let Some((facing, has_book, powered)) = world::workstations::lectern(b.0) {
        out.push(("facing", facing_name(facing).into()));
        out.push(("has_book", flag(has_book)));
        out.push(("powered", flag(powered)));
        return out;
    }
    if let Some(sign) = signs::sign(b) {
        match sign.mount {
            Mount::Standing { rotation } => out.push(("rotation", rotation.to_string())),
            Mount::Hanging { rotation, attached } => {
                out.push(("rotation", rotation.to_string()));
                out.push(("attached", flag(attached)));
            }
            Mount::Wall { facing } | Mount::WallHanging { facing } => {
                out.push(("facing", facing_name(facing).into()));
            }
        }
        return out;
    }
    let d = b.canonical();
    let id = java_id(b);
    if let Some(s) = slab_stair_states::stairs(d) {
        let shape = match s.shape {
            StairShape::Straight => "straight",
            StairShape::InnerLeft => "inner_left",
            StairShape::InnerRight => "inner_right",
            StairShape::OuterLeft => "outer_left",
            StairShape::OuterRight => "outer_right",
        };
        // The game's facing is the low step's side, Java's the tall one's.
        out.push(("facing", facing_name(s.facing.opposite()).into()));
        out.push(("half", if s.top { "top" } else { "bottom" }.into()));
        out.push(("shape", shape.into()));
        return out;
    }
    if let Some(s) = slab_stair_states::slab(d) {
        let kind = match s.kind {
            SlabType::Top => "top",
            SlabType::Bottom => "bottom",
            SlabType::Double => "double",
        };
        out.push(("type", kind.into()));
        return out;
    }
    if let Some(axis) =
        [(IVec3::X, "x"), (IVec3::Y, "y"), (IVec3::Z, "z")].into_iter().find(|a| pillar(d, a.0) == Some(d))
    {
        out.push(("axis", axis.1.into()));
        return out;
    }
    match d.shaped() {
        Some(Shaped::Door { facing, open, upper }) => {
            out.push(("facing", facing_name(facing.opposite()).into()));
            out.push(("half", if upper { "upper" } else { "lower" }.into()));
            out.push(("open", flag(open)));
        }
        Some(Shaped::Gate { facing, open }) => {
            out.push(("facing", facing_name(facing.opposite()).into()));
            out.push(("open", flag(open)));
        }
        _ if id.ends_with("anvil") => {
            if let Some((_, facing)) = world::model_states::anvil(d) {
                out.push(("facing", facing_name(facing).into()));
            }
        }
        _ => {
            if let Some((_, facing)) = d.oriented() {
                out.push(("facing", facing_name(facing).into()));
            }
        }
    }
    let name = d.name();
    if ["furnace", "smoker", "blast_furnace", "redstone_ore", "deepslate_redstone_ore"].contains(&id) {
        out.push(("lit", flag(name.starts_with("lit "))));
    }
    if let Some(world::redstone_blocks::Component::Lamp(lit)) = world::redstone_blocks::component(d) {
        out.push(("lit", flag(lit)));
    }
    if id == "grass_block" {
        out.push(("snowy", flag(name == "snowy grass")));
    }
    // v1.9 Track 6: Java 26.4's jukebox states.
    if world::jukebox::is_jukebox(b) {
        out.push(("has_record", flag(world::jukebox::has_record(b))));
        out.push(("playlist_mode", flag(world::jukebox::playlist_mode(b))));
    }
    let numbers = [
        ("age", d.crop_stage().or_else(|| d.wart_age()).or_else(|| d.fire_age())),
        ("bites", d.cake_bites()),
        ("layers", world::overworld_blocks::snow_layers(d)),
        ("moisture", world::farmland::moisture(d)),
        ("level", world::composter::level(d).or_else(|| d.fluid_level())),
        // v1.8 Track 1: a beehive's or bee nest's honey (`copy_state`,
        // `block_state_property`).
        ("honey_level", world::bees::hive(b).map(|(_, _, honey)| honey)),
    ];
    out.extend(numbers.into_iter().filter_map(|(k, v)| Some((k, v?.to_string()))));
    if let Some(shape) = d.rail_shape() {
        let shape = match shape {
            RailShape::NorthSouth => "north_south",
            RailShape::EastWest => "east_west",
            RailShape::AscendingEast => "ascending_east",
            RailShape::AscendingWest => "ascending_west",
            RailShape::AscendingNorth => "ascending_north",
            RailShape::AscendingSouth => "ascending_south",
            RailShape::SouthEast => "south_east",
            RailShape::SouthWest => "south_west",
            RailShape::NorthWest => "north_west",
            RailShape::NorthEast => "north_east",
        };
        out.push(("shape", shape.into()));
    }
    out
}

/// v1.8 Track 6: `NbtUtils.readBlockState` for a Java id and its
/// properties: an unknown block is air, and a property or value the game's
/// block doesn't keep leaves it as it is.
pub(super) fn from_java_state(id: &str, props: &[(String, String)]) -> Block {
    let Ok((_, mut block)) = read_block(&mut Reader::new(id, &[])) else { return Block::AIR };
    for (key, value) in props {
        if let Some(next) = with_property(block, key, value) {
            block = next;
        }
    }
    block
}

/// `b` with one property changed, if it takes the value.
fn with_property(b: Block, key: &str, value: &str) -> Option<Block> {
    if crate::mods::content::owns_state(b.0) {
        return crate::mods::content::with_property(b, key, value);
    }
    let mut want = properties(b);
    let slot = want.iter_mut().find(|(k, _)| *k == key)?;
    if slot.1 == value {
        return Some(b);
    }
    slot.1 = value.to_string();
    ids().states.get(java_id(b))?.iter().map(|&i| Block(i)).find(|s| properties(*s) == want)
}

type Properties = Vec<(String, String)>;

/// `[key=value,…]` after a block id or tag.
fn read_properties(r: &mut Reader, block: &str, known: Option<Block>) -> Parse<Properties> {
    let mut out: Properties = Vec::new();
    if !r.eat('[') {
        return Ok(out);
    }
    r.eat_spaces();
    let known = known.map(properties);
    while r.peek().is_some_and(|c| c != ']') {
        let at = r.at;
        if let Some(known) = &known {
            r.suggest(at, known.iter().map(|(k, _)| format!("{k}=")));
        }
        let key = r.string()?;
        if known.as_ref().is_some_and(|k| !k.iter().any(|(k, _)| **k == *key)) {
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

fn read_block(r: &mut Reader) -> Parse<(String, Block)> {
    let at = r.at;
    r.suggest(at, registry_names()["blocks"].as_object().into_iter().flat_map(|m| m.keys()));
    r.suggest(at, crate::mods::content::blocks().iter().map(|t| t.id));
    let id = r.id()?.trim_start_matches("minecraft:").to_string();
    let english = registry_names()["blocks"][&id].as_str().unwrap_or("");
    let found = match id.as_str() {
        "air" | "cave_air" | "void_air" => Some(Block::AIR),
        "lectern" => Some(world::workstations::lectern_state(Facing::North, false, false)),
        _ => java_registry::block(&id, english)
            .or_else(|| ids().states.get(id.as_str()).and_then(|s| s.first()).map(|&i| Block(i))),
    };
    match found {
        Some(b) => Ok((id, signs::command_default(b))),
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
        let (id, mut block) = read_block(r)?;
        let name = full_id(&id);
        let at = r.at;
        for (key, value) in read_properties(r, &name, Some(block))? {
            let Some(next) = with_property(block, &key, &value) else {
                return r.error_at(at, format!("Block {name} does not accept '{value}' for {key} property"));
            };
            block = next;
        }
        Ok(Self(block))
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
    let (_, mut block) = read_block(&mut r).map_err(|e| e.message)?;
    if !r.rest().is_empty() {
        return Err(format!("Unknown block type '{}'", full_id(id)));
    }
    for (key, value) in properties.into_iter().flatten() {
        if let Some(next) = value.as_str().and_then(|value| with_property(block, key, value)) {
            block = next;
        }
    }
    Ok(block)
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
            let (id, block) = read_block(r)?;
            let name = full_id(&id);
            let at = r.at;
            let properties = read_properties(r, &name, Some(block))?;
            for (key, value) in &properties {
                if with_property(block, key, value).is_none() {
                    return r.error_at(at, format!("Block {name} does not accept '{value}' for {key} property"));
                }
            }
            Self { id, tag: false, properties }
        };
        refuse_nbt(r, out)
    }

    pub fn matches(&self, b: Block) -> bool {
        let block = if self.tag {
            super::tags::block_tagged(&self.id, b)
        } else {
            java_id(b) == self.id
                || (self.id.contains("wall_") || self.id.ends_with("_air")) && java_feature::is_block(&self.id, b)
        };
        if !block || self.properties.is_empty() {
            return block;
        }
        let has = properties(b);
        self.properties.iter().all(|(k, v)| has.iter().any(|(hk, hv)| *hk == k.as_str() && hv == v))
    }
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
        // Ordinary command writes already defer their meshes. The destroy
        // mode uses the synchronous break path for particles, drops and
        // neighbours, so also group any immediate meshes it requests.
        let count = world.with_deferred_meshing(|world| {
            let mut changed = Vec::new();
            let mut count = 0;
            for p in area.cells() {
                let Some(old) = world.get_block(p) else { continue };
                if mode == FillMode::Keep && old != Block::AIR || filter.is_some_and(|f| !f.matches(old)) {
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
        let mut changed = if world.get_block(p) == Some(block) {
            false
        } else if strict {
            world.place_by_command(p, block, true)
        } else {
            world.set_block_by_command(p, block)
        };
        if let Some(data) = data
            // Placement can waterlog the block or join a chest to its neighbour.
            && world.get_block(p).is_some_and(|placed| java_id(placed) == java_id(block))
        {
            changed |= self.place_block_data(level, p, data);
        }
        // Breaking a block to leave air counts (`destroy` with air).
        changed || broke && block == Block::AIR
    }

    pub(super) fn clone_blocks(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let Cmd::Clone { from, to, corners, mask, mode, strict } = cmd else { unreachable!("a clone") };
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
        let world = &mut *self.levels[from].world;
        for p in area.cells() {
            let Some(b) = world.get_block(p) else { continue };
            let copied = match mask {
                Mask::All => true,
                Mask::NotAir => b != Block::AIR,
                Mask::Matching(test) => test.matches(b),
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
            let order = match contents.is_empty() {
                false => 1,
                true if b.is_solid() => 0,
                true => 2,
            };
            copies[order].push((p, b, contents));
        }
        if *mode == CloneMode::Move {
            let mut cleared = Vec::new();
            // Attached blocks first, so nothing pops off what it stood on.
            for (p, b, _) in copies.iter().rev().flatten() {
                if world.place_by_command(*p, Block::AIR, true) {
                    cleared.push((*p, *b));
                }
            }
            if !strict {
                for (p, b) in cleared {
                    world.updated_by_command(p, b);
                }
            }
        }
        let dimension = self.levels[to].dimension;
        let mut count = 0;
        let mut changed = Vec::new();
        for (p, b, contents) in copies.iter().flatten() {
            let world = &mut *self.levels[to].world;
            let q = *p - area.min + dest.min;
            // Past the build limit a block is lost, moved or not, as in Java.
            let Some(old) = world.get_block(q).filter(|_| world.contains_y(q.y)) else { continue };
            // Java puts barriers there first, so every cell counts, changed or not.
            if world.place_by_command(q, *b, *strict) {
                changed.push((q, old));
            }
            count += 1;
            world.set_contents(q, contents);
            if world::workstations::is_lectern(*b) {
                self.resolve_lectern_book(dimension, q);
            }
        }
        if !strict {
            for (p, old) in changed.into_iter().rev() {
                self.levels[to].world.updated_by_command(p, old);
            }
        }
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
            if !BlockTest::parse(&mut Reader::new(id, &[])).is_ok_and(|t| t.matches(b)) {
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
        assert!(air.matches(Block::AIR));
        assert!(!air.matches(lamp) && !air.matches(saved::UNNAMED));
    }
}
