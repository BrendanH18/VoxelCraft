//! v1.13 Track 14: which Java block state each of the game's block states
//! is, both ways.
//!
//! Java's blocks, their properties, each property's values and the default
//! state come from the data generator's report
//! (`tests/fixtures/java/26.4.1/block_states.json`). `kept` says which of
//! a block's properties a game state holds, and their values; the table is
//! built from it once, so every question after that is a look-up.
//!
//! The game doesn't hold everything Java does. A fence's arms are worked
//! out from what stands beside it.
//! A property a state doesn't keep isn't shown by [`properties`], and asking
//! for a value of it changes nothing: `oak_fence[north=true]` is the oak
//! fence. A value of a property the block does keep is refused when no
//! state has it (`water[level=12]`).

use std::sync::OnceLock;

use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::Value;

use crate::world::block::{Block, Facing, RailShape, STATE_CAPACITY, Shaped};
use crate::world::redstone_blocks::Component;
use crate::world::slab_stair_states::{self, SlabType, StairShape};
use crate::world::wood::signs::{self, Mount};
use crate::world::{self};

/// A property's name and value.
pub(super) type Pair = (&'static str, &'static str);

struct Property {
    name: &'static str,
    values: Vec<&'static str>,
    default: u16,
    /// How far apart two states are that differ by one in this value.
    stride: u16,
}

/// The blocks of Java's that have the same properties.
struct Definition {
    properties: Vec<Property>,
    /// How many states each has, and the default one's number.
    states: u16,
    default: u16,
}

impl Definition {
    fn digit(&self, state: u16, i: usize) -> u16 {
        let p = &self.properties[i];
        state / p.stride % p.values.len() as u16
    }

    fn with_digit(&self, state: u16, i: usize, to: u16) -> u16 {
        let p = &self.properties[i];
        state - self.digit(state, i) * p.stride + to * p.stride
    }

    fn find(&self, key: &str) -> Option<usize> {
        self.properties.iter().position(|p| p.name == key)
    }
}

struct JavaBlock {
    definition: u16,
    /// Where its states begin in [`States::by_java`].
    first: u32,
    /// The game's state for the block without properties.
    default: Block,
}

/// What a game state is in Java.
#[derive(Clone, Copy)]
struct Shown {
    /// Its block, `u16::MAX` for none.
    block: u16,
    /// Its state, with a stand-in for each property it doesn't keep.
    state: u16,
    /// A bit for each property it keeps.
    kept: u8,
}

const NOT_JAVA: Shown = Shown { block: u16::MAX, state: 0, kept: 0 };
const NO_STATE: u16 = u16::MAX;

pub(super) struct States {
    definitions: Vec<Definition>,
    blocks: Vec<JavaBlock>,
    by_id: FxHashMap<&'static str, u16>,
    by_state: Vec<Shown>,
    /// The game's state for every state of every Java block.
    by_java: Vec<u16>,
}

fn definitions() -> &'static Value {
    static DEFINITIONS: OnceLock<Value> = OnceLock::new();
    DEFINITIONS.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/block_states.min.json"))).unwrap_or_default()
    })
}

fn read_definition(v: &'static Value) -> Definition {
    let mut out = Definition { properties: Vec::new(), states: 1, default: 0 };
    // `StateDefinition` sorts them by name.
    let mut properties: Vec<_> = v["properties"].as_object().into_iter().flatten().collect();
    properties.sort_by_key(|(name, _)| *name);
    for (name, p) in properties.into_iter().rev() {
        let values: Vec<&'static str> =
            p["values"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let default = values.iter().position(|v| Some(*v) == p["default"].as_str()).unwrap_or(0) as u16;
        let stride = out.states;
        out.states *= values.len() as u16;
        out.default += default * stride;
        out.properties.push(Property { name, values, default, stride });
    }
    out.properties.reverse();
    out
}

fn states() -> &'static States {
    static STATES: OnceLock<States> = OnceLock::new();
    STATES.get_or_init(|| build().0)
}

/// The table, and what [`kept`] says that Java's definitions don't have.
pub(super) fn build() -> (States, Vec<String>) {
    let mut out = States {
        definitions: Vec::new(),
        blocks: Vec::new(),
        by_id: FxHashMap::default(),
        by_state: vec![NOT_JAVA; STATE_CAPACITY],
        by_java: Vec::new(),
    };
    let mut wrong = Vec::new();
    for group in definitions()["definitions"].as_array().into_iter().flatten() {
        let definition = read_definition(group);
        for id in group["blocks"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            out.by_id.insert(id, out.blocks.len() as u16);
            out.blocks.push(JavaBlock {
                definition: out.definitions.len() as u16,
                first: out.by_java.len() as u32,
                default: Block::AIR,
            });
            out.by_java.resize(out.by_java.len() + usize::from(definition.states), NO_STATE);
        }
        out.definitions.push(definition);
    }
    let mut order: Vec<u16> = Vec::new();
    for (i, id) in super::ids().by_state.iter().enumerate() {
        let b = Block(i as u16);
        let Some(&block) = id.and_then(|id| out.by_id.get(id)) else { continue };
        let definition = &out.definitions[usize::from(out.blocks[usize::from(block)].definition)];
        let mut shown = Shown { block, state: definition.default, kept: 0 };
        let mut set = |(key, value): Pair, keep: bool| {
            let found = definition.find(key);
            let digit = found.and_then(|p| definition.properties[p].values.iter().position(|v| *v == value));
            let (Some(p), Some(digit)) = (found, digit) else {
                wrong.push(format!("{} ({}): {key}={value}", id.unwrap_or_default(), b.0));
                return;
            };
            shown.state = definition.with_digit(shown.state, p, digit as u16);
            shown.kept |= u8::from(keep) << p;
        };
        for pair in kept(b) {
            set(pair, true);
        }
        // Dust drawn as a cross has all four sides, which it doesn't keep.
        if matches!(component(b), Some(Component::Wire(_))) && !is_dot(b) {
            for f in Facing::ALL {
                set((facing_name(f), "side"), false);
            }
        }
        out.by_state[i] = shown;
        order.push(b.0);
    }
    // A state stands for every Java state that agrees with what it keeps.
    // Where two do, the one that keeps more is the better answer.
    order.sort_by_key(|&i| (std::cmp::Reverse(out.by_state[usize::from(i)].kept.count_ones()), i));
    for i in order {
        let Shown { block, state, kept } = out.by_state[usize::from(i)];
        let block = &out.blocks[usize::from(block)];
        let definition = &out.definitions[usize::from(block.definition)];
        let mut same = vec![state];
        for (p, property) in definition.properties.iter().enumerate().filter(|(p, _)| kept >> p & 1 == 0) {
            same = (0..property.values.len() as u16)
                .flat_map(|to| same.iter().map(move |&s| (s, to)))
                .map(|(s, to)| definition.with_digit(s, p, to))
                .collect();
        }
        for state in same {
            let slot = &mut out.by_java[block.first as usize + usize::from(state)];
            if *slot == NO_STATE {
                *slot = i;
            }
        }
    }
    // v1.14: a natural leaf stands for every distance of Java's but 7, and
    // shows the one it has at most, so what is read of it doesn't name the
    // leaf that is about to decay (a leaf's default in Java).
    for i in (0..out.by_state.len()).filter(|&i| is_natural_leaf(Block(i as u16))) {
        let Some(shown) = out.shown(Block(i as u16)) else { continue };
        let definition = out.definition(shown.block);
        let Some(p) = definition.find("distance") else { continue };
        let Some(digit) = definition.properties[p].values.iter().position(|v| *v == NATURAL_DISTANCE) else { continue };
        let state = definition.with_digit(shown.state, p, digit as u16);
        out.by_state[i] = Shown { state, kept: shown.kept | 1 << p, ..shown };
    }
    let names = crate::java_registry::registry_names()["blocks"].as_object();
    for (id, &i) in &out.by_id {
        let block = &out.blocks[usize::from(i)];
        let definition = &out.definitions[usize::from(block.definition)];
        let of = |state: u16| Some(out.by_java[block.first as usize + usize::from(state)]).filter(|&s| s != NO_STATE);
        let english = names.and_then(|n| n.get(*id)).and_then(Value::as_str).unwrap_or("");
        let default = match *id {
            "cave_air" | "void_air" => Some(Block::AIR),
            id => of(definition.default).map(Block).or_else(|| crate::java_registry::block(id, english)),
        };
        out.blocks[usize::from(i)].default =
            default.or_else(|| (0..definition.states).find_map(of).map(Block)).unwrap_or(UNKNOWN);
    }
    (out, wrong)
}

/// The `distance` a natural leaf shows where nobody works it out: the
/// farthest from a log that doesn't decay.
const NATURAL_DISTANCE: &str = "6";

pub(super) fn is_natural_leaf(b: Block) -> bool {
    world::growth_states::leaf(b) == Some(world::growth_states::Leaf::Natural)
}

/// Stands for a Java block the game doesn't have.
const UNKNOWN: Block = Block(u16::MAX);

impl States {
    fn definition(&self, block: u16) -> &Definition {
        &self.definitions[usize::from(self.blocks[usize::from(block)].definition)]
    }

    fn shown(&self, b: Block) -> Option<Shown> {
        self.by_state.get(usize::from(b.0)).copied().filter(|s| s.block != u16::MAX)
    }
}

/// The properties state `b` keeps, in Java's order.
pub(super) fn properties(b: Block) -> Vec<Pair> {
    let s = states();
    let Some(shown) = s.shown(b) else { return Vec::new() };
    let definition = s.definition(shown.block);
    let kept = (0..definition.properties.len()).filter(|p| shown.kept >> p & 1 != 0);
    kept.map(|p| {
        let property = &definition.properties[p];
        (property.name, property.values[usize::from(definition.digit(shown.state, p))])
    })
    .collect()
}

/// The value of one property that state `b` keeps.
pub(super) fn property(b: Block, key: &str) -> Option<&'static str> {
    let s = states();
    let shown = s.shown(b)?;
    let definition = s.definition(shown.block);
    let p = definition.find(key).filter(|p| shown.kept >> p & 1 != 0)?;
    Some(definition.properties[p].values[usize::from(definition.digit(shown.state, p))])
}

/// The values of the properties state `b` doesn't keep, as Java's default
/// state has them.
pub fn unkept_defaults(b: Block) -> Vec<Pair> {
    let s = states();
    let Some(shown) = s.shown(b) else { return Vec::new() };
    let definition = s.definition(shown.block);
    let unkept = definition.properties.iter().enumerate().filter(|(p, _)| shown.kept >> p & 1 == 0);
    unkept.map(|(_, p)| (p.name, p.values[usize::from(p.default)])).collect()
}

/// One of Java's blocks that the game has, with the properties asked of it
/// so far.
#[derive(Clone, Debug)]
pub(super) struct Asked {
    block: u16,
    /// Property and value numbers, in the order they were given.
    given: Vec<(u8, u16)>,
}

/// Why a property can't be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refused {
    Property,
    Value,
}

impl Asked {
    /// `None` for a block Java or the game doesn't have.
    pub fn new(id: &str) -> Option<Self> {
        let s = states();
        let block = *s.by_id.get(id)?;
        (s.blocks[usize::from(block)].default != UNKNOWN).then_some(Self { block, given: Vec::new() })
    }

    fn definition(&self) -> &'static Definition {
        states().definition(self.block)
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> + use<> {
        self.definition().properties.iter().map(|p| p.name)
    }

    pub fn values(&self, key: &str) -> Option<&'static [&'static str]> {
        let definition = self.definition();
        Some(&definition.properties[definition.find(key)?].values)
    }

    /// Asks for one more property. It is refused if Java's block doesn't have
    /// it or it never has that value.
    pub fn ask(&mut self, key: &str, value: &str) -> Result<(), Refused> {
        let definition = self.definition();
        let p = definition.find(key).ok_or(Refused::Property)?;
        let to = definition.properties[p].values.iter().position(|v| *v == value).ok_or(Refused::Value)?;
        self.given.push((p as u8, to as u16));
        Ok(())
    }

    fn from(&self, start: u16, given: &[(u8, u16)]) -> Option<Block> {
        let s = states();
        let definition = self.definition();
        let state = given.iter().fold(start, |state, &(p, to)| definition.with_digit(state, usize::from(p), to));
        let i = s.by_java[s.blocks[usize::from(self.block)].first as usize + usize::from(state)];
        (i != NO_STATE).then_some(Block(i))
    }

    fn found(&self, given: &[(u8, u16)]) -> Option<Block> {
        let s = states();
        let default = s.blocks[usize::from(self.block)].default;
        if given.is_empty() {
            return Some(default);
        }
        let from_java = self.from(self.definition().default, given);
        from_java.or_else(|| match s.shown(default) {
            // The default state isn't one of the game's (a vine on no side):
            // the properties change what the game has for it.
            Some(shown) if shown.block == self.block => self.from(shown.state, given),
            // A block the game has as another one (cave air) keeps none.
            _ => Some(default),
        })
    }

    /// The game's state with every property asked for and Java's default for
    /// the others, or which of those asked for no state has.
    pub fn block(&self) -> Result<Block, usize> {
        self.found(&self.given).ok_or_else(|| {
            let without = |i: &usize| {
                let mut rest = self.given.clone();
                rest.remove(*i);
                self.found(&rest).is_some()
            };
            (0..self.given.len()).rev().find(without).unwrap_or(self.given.len().saturating_sub(1))
        })
    }

    /// [`Self::block`] without the properties no state has.
    pub fn nearest(mut self) -> Block {
        loop {
            match self.block() {
                Ok(b) => return b,
                Err(i) => {
                    self.given.remove(i);
                }
            }
        }
    }
}

/// State `b` with one property changed. `b` itself where it doesn't keep the
/// property; `None` if Java's block doesn't have it or no state of the game's
/// has the value.
pub(super) fn with_property(b: Block, key: &str, value: &str) -> Option<Block> {
    let s = states();
    let shown = s.shown(b)?;
    let mut asked = Asked { block: shown.block, given: Vec::new() };
    asked.ask(key, value).ok()?;
    asked.from(shown.state, &asked.given)
}

fn component(b: Block) -> Option<Component> {
    world::redstone_blocks::component(b)
}

/// Redstone dust that points nowhere (Java's four sides `none`).
fn is_dot(b: Block) -> bool {
    matches!(component(b), Some(Component::Wire(power)) if b == world::redstone_blocks::dot(power))
}

pub(super) fn facing_name(f: Facing) -> &'static str {
    match f {
        Facing::South => "south",
        Facing::North => "north",
        Facing::East => "east",
        Facing::West => "west",
    }
}

fn direction_name(d: IVec3) -> &'static str {
    match (d.x, d.y, d.z) {
        (0, 1, 0) => "up",
        (0, -1, 0) => "down",
        _ => Facing::from_offset(d).map_or("", facing_name),
    }
}

fn flag(v: bool) -> &'static str {
    if v { "true" } else { "false" }
}

pub(super) fn number(n: impl Into<usize>) -> &'static str {
    const NUMBERS: [&str; 26] = [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19",
        "20", "21", "22", "23", "24", "25",
    ];
    NUMBERS.get(n.into()).copied().unwrap_or("")
}

/// The axis numbers of the game's pillars: y, x, z.
fn axis_name(axis: impl Into<usize>) -> &'static str {
    ["y", "x", "z"].get(axis.into()).copied().unwrap_or("")
}

fn thickness_name(t: world::overworld_blocks::Thickness) -> &'static str {
    use world::overworld_blocks::Thickness;
    match t {
        Thickness::Tip => "tip",
        Thickness::TipMerge => "tip_merge",
        Thickness::Frustum => "frustum",
        Thickness::Middle => "middle",
        Thickness::Base => "base",
    }
}

fn face_name(face: world::mount_states::AttachFace) -> &'static str {
    use world::mount_states::AttachFace;
    match face {
        AttachFace::Floor => "floor",
        AttachFace::Wall => "wall",
        AttachFace::Ceiling => "ceiling",
    }
}

fn rail_shape_name(shape: RailShape) -> &'static str {
    match shape {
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
    }
}

/// The axis of a pillar (0 y, 1 x, 2 z), of whichever family.
fn pillar_axis(d: Block) -> Option<usize> {
    let placed = |b: Block, axis: IVec3| {
        world::wood::axis_placed(b, axis)
            .or_else(|| world::stone_blocks::axis_placed(b, axis))
            .or_else(|| world::nether_biome_blocks::axis_placed(b, axis))
            .or_else(|| world::ice_calcite::axis_placed(b, axis))
    };
    [IVec3::Y, IVec3::X, IVec3::Z].into_iter().position(|axis| placed(d, axis) == Some(d)).or_else(|| {
        let axis = world::end_blocks::pillar_axis(d)
            .or_else(|| world::turned_blocks::axis(d))
            .or_else(|| world::infested::deepslate_axis(d))
            .or_else(|| world::frog_blocks::light_state(d).map(|(_, axis)| axis))
            .or_else(|| (901..=903).contains(&d.0).then(|| d.0 - 901))
            .or_else(|| (806..=811).contains(&d.0).then(|| (d.0 - 806) % 3));
        axis.map(usize::from)
    })
}

/// The Java properties the state `b` holds, with their values.
fn kept(b: Block) -> Vec<Pair> {
    let mut out: Vec<Pair> = Vec::new();
    if b.waterloggable() {
        out.push(("waterlogged", flag(b.is_waterlogged())));
    }
    if let Some(level) = b.light_level() {
        out.push(("level", number(level)));
        return out;
    }
    if let Some(pair) = world::technical_blocks::property(b) {
        out.push(pair);
        return out;
    }
    // A wet state is its dry one with water in it.
    let d = b.canonical();
    let more = redstone(b)
        .or_else(|| copper(b))
        .or_else(|| wood(b, d))
        .or_else(|| shapes(b, d))
        .or_else(|| containers(b))
        .or_else(|| plants(b, d))
        .or_else(|| stones(b, d))
        .or_else(|| fittings(b, d))
        .unwrap_or_else(|| match d.oriented() {
            Some((_, facing)) if !faceless(d) => vec![("facing", facing_name(facing))],
            _ => Vec::new(),
        });
    out.extend(more);
    out
}

/// The game turns these tables, which have no `facing` in Java.
fn faceless(d: Block) -> bool {
    matches!(d.base(), Block::CARTOGRAPHY_TABLE | Block::FLETCHING_TABLE)
}

fn redstone(b: Block) -> Option<Vec<Pair>> {
    use world::redstone_blocks::{direction, hopper_direction, is_locked};
    if let Some(pitch) = world::gadgets::pitch(b) {
        return Some(vec![("note", number(pitch)), ("powered", flag(world::gadgets::note_powered(b)))]);
    }
    if let Some((facing, attached, powered)) = world::gadgets::hook_state(b) {
        return Some(vec![("attached", flag(attached)), ("facing", facing_name(facing)), ("powered", flag(powered))]);
    }
    if let Some((powered, attached, disarmed)) = world::gadgets::wire_state(b) {
        return Some(vec![("attached", flag(attached)), ("disarmed", flag(disarmed)), ("powered", flag(powered))]);
    }
    if let Some(c) = world::crafter::decode(b) {
        return Some(vec![
            ("crafting", flag(c.crafting)),
            ("orientation", world::crafter::ORIENTATIONS[usize::from(c.orientation)]),
            ("triggered", flag(c.triggered)),
        ]);
    }
    if let Some(c) = world::command_block::decode(b) {
        return Some(vec![("conditional", flag(c.conditional)), ("facing", direction_name(c.front()))]);
    }
    let mounted = |mount: u8, on: bool| {
        let (face, facing) = world::mount_states::mount_attach(mount);
        vec![("face", face_name(face)), ("facing", facing_name(facing)), ("powered", flag(on))]
    };
    Some(match component(b)? {
        Component::Wire(power) => {
            let mut out = vec![("power", number(power))];
            if is_dot(b) {
                out.extend(Facing::ALL.map(|f| (facing_name(f), "none")));
            }
            out
        }
        Component::Lever { mount, on } | Component::Button { mount, on, .. } => mounted(mount, on),
        Component::Torch { mount, lit } => match mount.checked_sub(1).and_then(|i| Facing::ALL.get(usize::from(i))) {
            Some(&facing) => vec![("facing", facing_name(facing)), ("lit", flag(lit))],
            None => vec![("lit", flag(lit))],
        },
        // The game's facing is where the signal goes, Java's where it comes from.
        Component::Repeater { facing, delay, on } => vec![
            ("delay", number(delay)),
            ("facing", facing_name(facing.opposite())),
            ("locked", flag(is_locked(b))),
            ("powered", flag(on)),
        ],
        Component::Comparator { facing, subtract, on } => vec![
            ("facing", facing_name(facing.opposite())),
            ("mode", if subtract { "subtract" } else { "compare" }),
            ("powered", flag(on)),
        ],
        Component::Lamp(lit) => vec![("lit", flag(lit))],
        // Only the ores that glow are a component.
        Component::GlowingOre(_) => vec![("lit", "true")],
        Component::Source | Component::Moving => Vec::new(),
        Component::Plate { kind, power } if kind < 2 => vec![("powered", flag(power > 0))],
        Component::Plate { power, .. } | Component::Target(power) => vec![("power", number(power))],
        Component::Daylight { power, inverted } => vec![("inverted", flag(inverted)), ("power", number(power))],
        Component::Piston { facing, extended, .. } => {
            vec![("extended", flag(extended)), ("facing", direction_name(direction(facing)))]
        }
        Component::PistonHead { facing, sticky } => {
            vec![("facing", direction_name(direction(facing))), ("type", if sticky { "sticky" } else { "normal" })]
        }
        Component::Observer { facing, on } => {
            vec![("facing", direction_name(direction(facing))), ("powered", flag(on))]
        }
        Component::Dispenser { facing, .. } => vec![("facing", direction_name(direction(facing)))],
        Component::Hopper { facing, disabled } => {
            vec![("enabled", flag(!disabled)), ("facing", direction_name(hopper_direction(facing)))]
        }
        Component::Trapdoor { facing, open, top, .. } => {
            vec![("facing", facing_name(facing)), ("half", if top { "top" } else { "bottom" }), ("open", flag(open))]
        }
        Component::IronDoor { .. } => return None,
    })
}

fn chest(facing: Facing, ty: world::double_chest::ChestType) -> Vec<Pair> {
    use world::double_chest::ChestType;
    let ty = match ty {
        ChestType::Single => "single",
        ChestType::Left => "left",
        ChestType::Right => "right",
    };
    vec![("facing", facing_name(facing)), ("type", ty)]
}

fn copper(b: Block) -> Option<Vec<Pair>> {
    use world::copper::Family;
    if let Some(s) = world::copper_golem_statue::decode(b) {
        return Some(vec![("copper_golem_pose", s.pose.name()), ("facing", facing_name(s.facing))]);
    }
    let c = world::copper::state(b)?;
    let facing = |i: u16| facing_name(Facing::ALL[usize::from(i % 4)]);
    Some(match c.family {
        Family::Bulb => vec![("lit", flag(c.local & 1 != 0)), ("powered", flag(c.local & 2 != 0))],
        Family::Chain => vec![("axis", axis_name(c.local % 3))],
        Family::Lantern => vec![("hanging", flag(c.local & 2 != 0))],
        Family::Rod => {
            let to = match c.local % 6 {
                0 => "up",
                1 => "down",
                i => facing(i - 2),
            };
            vec![("facing", to), ("powered", flag(c.local >= 12))]
        }
        Family::Torch if c.local > 0 => vec![("facing", facing(c.local - 1))],
        Family::Block | Family::Cut | Family::Chiseled | Family::Grate | Family::Bars | Family::Torch => Vec::new(),
        // With the other doors, trapdoors, chests, stairs and slabs.
        Family::Door | Family::Trapdoor | Family::Chest | Family::Stairs | Family::Slab => return None,
    })
}

fn wood(b: Block, d: Block) -> Option<Vec<Pair>> {
    if let Some((_, facing)) = world::wall_torches::state(b) {
        return Some(vec![("facing", facing_name(facing))]);
    }
    if let Some(sign) = signs::sign(b) {
        return Some(match sign.mount {
            Mount::Standing { rotation } => vec![("rotation", number(rotation))],
            Mount::Hanging { rotation, attached } => {
                vec![("attached", flag(attached)), ("rotation", number(rotation))]
            }
            Mount::Wall { facing } | Mount::WallHanging { facing } => vec![("facing", facing_name(facing))],
        });
    }
    if let Some(s) = world::wood::shelves::shelf(b) {
        use world::wood::shelves::Chain;
        let chain = match s.chain {
            Chain::Unconnected => "unconnected",
            Chain::Right => "right",
            Chain::Centre => "center",
            Chain::Left => "left",
        };
        return Some(vec![("facing", facing_name(s.facing)), ("powered", flag(s.powered)), ("side_chain", chain)]);
    }
    if let Some((facing, slots)) = world::wood::bookshelf::shelf(b) {
        const SLOTS: [&str; 6] = [
            "slot_0_occupied",
            "slot_1_occupied",
            "slot_2_occupied",
            "slot_3_occupied",
            "slot_4_occupied",
            "slot_5_occupied",
        ];
        let mut out = vec![("facing", facing_name(facing))];
        out.extend(SLOTS.into_iter().enumerate().map(|(i, name)| (name, flag(slots >> i & 1 != 0))));
        return Some(out);
    }
    // A propagule keeps no stage, and its age only while it hangs.
    if d == world::overworld_blocks::MANGROVE_PROPAGULE {
        return Some(vec![("hanging", "false")]);
    }
    if d.is_sapling() {
        let second =
            world::overworld_blocks::sapling_stage_zero(d.0).is_some() || d == world::wood::poplar::SAPLING_STAGE_ONE;
        return Some(vec![("stage", number(second))]);
    }
    if let Some(age) = world::overworld_blocks::propagule_age(d) {
        return Some(vec![("age", number(age)), ("hanging", "true")]);
    }
    if let Some((age, leaves, stage)) = world::growth_states::bamboo(b) {
        let leaves = ["none", "small", "large"][usize::from(leaves.min(2))];
        return Some(vec![("age", number(age)), ("leaves", leaves), ("stage", number(stage))]);
    }
    // v1.14 Track 2: how far a leaf is from a log is known only of one that is
    // too far (`growth_states::Leaf`). `build` gives the natural ones a
    // distance to show.
    if let Some(kind) = world::growth_states::leaf(b) {
        use world::growth_states::Leaf;
        return Some(match kind {
            Leaf::Natural => vec![("persistent", "false")],
            Leaf::Persistent => vec![("persistent", "true")],
            Leaf::CutOff => vec![("distance", "7"), ("persistent", "false")],
        });
    }
    None
}

fn shapes(b: Block, d: Block) -> Option<Vec<Pair>> {
    if let Some(s) = slab_stair_states::stairs(d) {
        let shape = match s.shape {
            StairShape::Straight => "straight",
            StairShape::InnerLeft => "inner_left",
            StairShape::InnerRight => "inner_right",
            StairShape::OuterLeft => "outer_left",
            StairShape::OuterRight => "outer_right",
        };
        // The game's facing is the low step's side, Java's the tall one's.
        return Some(vec![
            ("facing", facing_name(s.facing.opposite())),
            ("half", if s.top { "top" } else { "bottom" }),
            ("shape", shape),
        ]);
    }
    if let Some(s) = slab_stair_states::slab(d) {
        let kind = match s.kind {
            SlabType::Top => "top",
            SlabType::Bottom => "bottom",
            SlabType::Double => "double",
        };
        return Some(vec![("type", kind)]);
    }
    if let Some(up) = world::wall_states::up(b) {
        return Some(vec![("up", flag(up))]);
    }
    if let Some(axis) = pillar_axis(d) {
        return Some(vec![("axis", axis_name(axis))]);
    }
    if let Some(shape) = d.rail_shape() {
        let mut out = vec![("shape", rail_shape_name(shape))];
        if world::rails::is_special(d) {
            out.push(("powered", flag(world::rails::is_powered(d))));
        }
        return Some(out);
    }
    match d.shaped()? {
        // The game's doors and gates face who placed them, Java's the way
        // that player looked.
        Shaped::Door { facing, open, upper } => {
            let half = ("half", if upper { "upper" } else { "lower" });
            if upper && world::forms::wood_form(d.0).is_some() {
                // One state for every way the lower half can be.
                return Some(vec![half]);
            }
            let mut out = vec![("facing", facing_name(facing.opposite())), half, ("open", flag(open))];
            if !upper {
                out.push(("hinge", if world::mount_states::is_right_hinge(d) { "right" } else { "left" }));
            }
            Some(out)
        }
        Shaped::Gate { facing, open } => Some(vec![("facing", facing_name(facing.opposite())), ("open", flag(open))]),
        Shaped::Chain(axis) => Some(vec![("axis", axis_name(axis))]),
        Shaped::Frame { facing, eye } => Some(vec![("eye", flag(eye)), ("facing", facing_name(facing))]),
        Shaped::Ladder(facing) => Some(vec![("facing", facing_name(facing))]),
        _ => None,
    }
}

fn containers(b: Block) -> Option<Vec<Pair>> {
    use world::utilities;
    if let Some(s) = world::double_chest::state(b) {
        return Some(chest(s.facing, s.ty));
    }
    if let Some((facing, _)) = utilities::ender_chest_of(b) {
        return Some(vec![("facing", facing_name(facing))]);
    }
    if let Some(s) = world::shulker_box::decode(b) {
        return Some(vec![("facing", s.facing.name())]);
    }
    if let Some((facing, cracked, _)) = utilities::decorated_pot_of(b) {
        return Some(vec![("cracked", flag(cracked)), ("facing", facing_name(facing))]);
    }
    if let Some(contents) = utilities::cauldron_of(b) {
        use utilities::Contents;
        return Some(match contents {
            Contents::Empty | Contents::Lava => Vec::new(),
            Contents::Water(level) | Contents::PowderSnow(level) => vec![("level", number(level))],
        });
    }
    if let Some((open, facing)) = world::turned_blocks::barrel(b) {
        return Some(vec![("facing", direction_name(facing)), ("open", flag(open))]);
    }
    if let Some((facing, has_book, powered)) = world::workstations::lectern(b.0) {
        return Some(vec![("facing", facing_name(facing)), ("has_book", flag(has_book)), ("powered", flag(powered))]);
    }
    if let Some(level) = world::composter::level(b) {
        return Some(vec![("level", number(level))]);
    }
    if let Some((_, facing, honey)) = world::bees::hive(b) {
        return Some(vec![("facing", facing_name(facing)), ("honey_level", number(honey))]);
    }
    if world::jukebox::is_jukebox(b) {
        return Some(vec![
            ("has_record", flag(world::jukebox::has_record(b))),
            ("playlist_mode", flag(world::jukebox::playlist_mode(b))),
        ]);
    }
    if let Some(bits) = world::model_states::bottles(b) {
        const BOTTLES: [&str; 3] = ["has_bottle_0", "has_bottle_1", "has_bottle_2"];
        return Some(BOTTLES.into_iter().enumerate().map(|(i, name)| (name, flag(bits >> i & 1 != 0))).collect());
    }
    if let Some("furnace" | "smoker" | "blast_furnace") = super::ids().by_state[usize::from(b.0)] {
        let facing = b.oriented().map(|(_, facing)| ("facing", facing_name(facing)));
        let lit = ("lit", flag(b.emission() > 0));
        return Some(facing.into_iter().chain([lit]).collect());
    }
    None
}

fn plants(b: Block, d: Block) -> Option<Vec<Pair>> {
    use world::overworld_blocks as ob;
    if let Some((age, upper)) = world::sniffer_plants::pitcher_state(b) {
        return Some(vec![("age", number(age)), ("half", if upper { "upper" } else { "lower" })]);
    }
    if let Some((_, upper)) = ob::double_of(b).or_else(|| world::sniffer_plants::double(b)) {
        return Some(vec![("half", if upper { "upper" } else { "lower" })]);
    }
    if b == ob::TALL_SEAGRASS || b == ob::TALL_SEAGRASS_TOP {
        return Some(vec![("half", if b == ob::TALL_SEAGRASS_TOP { "upper" } else { "lower" })]);
    }
    if let Some((head, age)) = world::plant_ages::head(b) {
        use world::plant_ages::Head;
        let age = ("age", number(age));
        return Some(match head {
            Head::Kelp => vec![age],
            Head::CaveVines { berries } => vec![age, ("berries", flag(berries))],
        });
    }
    if b == ob::CAVE_VINES_PLANT || b == ob::CAVE_VINES_PLANT_LIT {
        return Some(vec![("berries", flag(b == ob::CAVE_VINES_PLANT_LIT))]);
    }
    if let Some(mask) = world::vines::faces(b) {
        let mut out: Vec<Pair> =
            Facing::ALL.into_iter().map(|f| (facing_name(f), flag(mask & world::vines::bit(f) != 0))).collect();
        out.push(("up", flag(mask & world::vines::UP != 0)));
        return Some(out);
    }
    if let Some((_, faces, _)) = world::cave_blocks::multiface_of(b) {
        const FACES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
        return Some(FACES.into_iter().enumerate().map(|(i, name)| (name, flag(faces >> i & 1 != 0))).collect());
    }
    if let Some((_, age, attached)) = world::crops::stem(b) {
        return Some(vec![match attached {
            Some(facing) => ("facing", facing_name(facing)),
            None => ("age", number(age)),
        }]);
    }
    if let Some((age, facing)) = ob::cocoa_of(b) {
        return Some(vec![("age", number(age)), ("facing", facing_name(facing))]);
    }
    if let Some((facing, tilt, _)) = world::utilities::dripleaf_of(b) {
        use world::utilities::Tilt;
        let tilt = match tilt {
            Tilt::None => "none",
            Tilt::Unstable => "unstable",
            Tilt::Partial => "partial",
            Tilt::Full => "full",
        };
        return Some(vec![("facing", facing_name(facing)), ("tilt", tilt)]);
    }
    if let Some((facing, _)) = world::model_states::stem_of(b) {
        return Some(vec![("facing", facing_name(facing))]);
    }
    if let Some((facing, upper, _)) = world::model_states::small_dripleaf_of(b) {
        return Some(vec![("facing", facing_name(facing)), ("half", if upper { "upper" } else { "lower" })]);
    }
    if let Some((facing, age)) = world::gen5_blocks::shelf_of(b) {
        return Some(vec![("age", number(age)), ("facing", facing_name(facing))]);
    }
    if let Some((_, _, facing, _)) = world::utilities::wall_fan_of(b) {
        return Some(vec![("facing", facing_name(facing))]);
    }
    if let Some(pickles) = ob::pickle_count(d) {
        return Some(vec![("pickles", number(pickles))]);
    }
    if let Some((eggs, hatch)) = ob::egg_count(b).zip(ob::egg_stage(b)) {
        return Some(vec![("eggs", number(eggs)), ("hatch", number(hatch))]);
    }
    if world::sniffer_egg::owns(b.0) {
        return Some(vec![("hatch", number(b.0 - world::sniffer_egg::EGG.0))]);
    }
    if let Some(p) = world::petals::state(b) {
        let name = if p.family == world::biome_plants::LEAF_LITTER { "segment_amount" } else { "flower_amount" };
        return Some(vec![("facing", facing_name(p.facing)), (name, number(p.amount))]);
    }
    if b == ob::PALE_HANGING_MOSS || b == ob::PALE_HANGING_MOSS_TIP {
        return Some(vec![("tip", flag(b == ob::PALE_HANGING_MOSS_TIP))]);
    }
    let age = d
        .crop_stage()
        .or_else(|| d.wart_age())
        .or_else(|| d.fire_age())
        .or_else(|| ob::berry_age(b))
        .or_else(|| world::sniffer_plants::torch_age(b))
        .or_else(|| world::sugar_cane::age(b))
        .or_else(|| world::growth_states::cactus_age(b))
        .or_else(|| world::end_blocks::flower_age(b))
        .or_else(|| world::nether_biome_blocks::Vine::of(b).and_then(|(_, age)| age));
    age.map(|age| vec![("age", number(age))])
}

fn stones(b: Block, d: Block) -> Option<Vec<Pair>> {
    let speleothem = |down: bool, thickness| {
        vec![("thickness", thickness_name(thickness)), ("vertical_direction", if down { "down" } else { "up" })]
    };
    if let Some((down, thickness)) = world::overworld_blocks::dripstone_of(d) {
        return Some(speleothem(down, thickness));
    }
    if let Some((down, thickness, _)) = world::gen5_blocks::spike_of(b) {
        return Some(speleothem(down, thickness));
    }
    if let Some(s) = world::ice_blocks::icicle_of(b) {
        let mut out = speleothem(s.down, s.thickness);
        out.push(("attached", flag(s.attached)));
        return Some(out);
    }
    if let Some((_, facing)) = world::overworld_blocks::bud_facing(d) {
        return Some(vec![("facing", direction_name(facing))]);
    }
    if let Some((facing, _)) = world::ice_blocks::crystal_of(b) {
        return Some(vec![("facing", direction_name(world::command_block::DIRECTIONS[usize::from(facing)]))]);
    }
    if let Some(age) = world::ice_blocks::brittle_age(b).or_else(|| world::frosted_ice::age(b)) {
        return Some(vec![("age", number(age))]);
    }
    if let Some((_, dusted)) = world::archaeology::decode(b) {
        return Some(vec![("dusted", number(dusted))]);
    }
    if let Some(state) = world::gen5_blocks::potent_state(b) {
        use world::gen5_blocks::Potent;
        let state = match state {
            Potent::Dry => "dry",
            Potent::Wet => "wet",
            Potent::Dormant => "dormant",
            Potent::Erupting => "erupting",
            Potent::Continuous => "continuous",
        };
        return Some(vec![("potent_sulfur_state", state)]);
    }
    if let Some((_, snowy)) = world::snowy::snowy_of(b) {
        return Some(vec![("snowy", flag(snowy))]);
    }
    if let Some(layers) = world::overworld_blocks::snow_layers(b) {
        return Some(vec![("layers", number(layers))]);
    }
    if let Some(moisture) = world::farmland::moisture(b) {
        return Some(vec![("moisture", number(moisture))]);
    }
    if b == Block::REDSTONE_ORE || b == Block::DEEPSLATE_REDSTONE_ORE {
        return Some(vec![("lit", "false")]);
    }
    None
}

fn fittings(b: Block, d: Block) -> Option<Vec<Pair>> {
    use world::cave_blocks::{self, Phase};
    let phase = |p: Phase| {
        let name = match p {
            Phase::Inactive => "inactive",
            Phase::Active => "active",
            Phase::Cooldown => "cooldown",
        };
        ("sculk_sensor_phase", name)
    };
    if let Some((p, _)) = cave_blocks::sensor_of(b) {
        return Some(vec![phase(p)]);
    }
    if let Some((facing, p, _)) = cave_blocks::calibrated_of(b) {
        return Some(vec![("facing", facing_name(facing)), phase(p)]);
    }
    if let Some((shrieking, can_summon, _)) = cave_blocks::shrieker_of(b) {
        return Some(vec![("can_summon", flag(can_summon)), ("shrieking", flag(shrieking))]);
    }
    if let Some(bloom) = cave_blocks::catalyst_bloom(b) {
        return Some(vec![("bloom", flag(bloom))]);
    }
    if let Some((axis, activity, natural)) = world::creaking::heart(b) {
        use world::creaking::Activity;
        let state = match activity {
            Activity::Uprooted => "uprooted",
            Activity::Dormant => "dormant",
            Activity::Awake => "awake",
        };
        return Some(vec![("axis", axis_name(axis)), ("creaking_heart_state", state), ("natural", flag(natural))]);
    }
    if let Some((state, ominous)) = world::trial::spawner(b) {
        return Some(vec![("ominous", flag(ominous)), ("trial_spawner_state", state.name())]);
    }
    if let Some((facing, state, ominous)) = world::trial::vault(b) {
        use world::trial::VaultState;
        let state = match state {
            VaultState::Inactive => "inactive",
            VaultState::Active => "active",
            VaultState::Unlocking => "unlocking",
            VaultState::Ejecting => "ejecting",
        };
        return Some(vec![("facing", facing_name(facing)), ("ominous", flag(ominous)), ("vault_state", state)]);
    }
    if let Some(s) = world::skulls::decode(b) {
        let mount = match s.mount {
            world::skulls::Mount::Floor(rotation) => ("rotation", number(rotation)),
            world::skulls::Mount::Wall(facing) => ("facing", facing_name(facing)),
        };
        return Some(vec![("powered", flag(s.powered)), mount]);
    }
    if let Some(s) = world::dried_ghast::decode(b) {
        return Some(vec![("facing", facing_name(s.facing)), ("hydration", number(s.hydration))]);
    }
    if let Some(dir) = world::end_blocks::rod_facing(b) {
        return Some(vec![("facing", direction_name(dir.offset()))]);
    }
    if let Some((attach, facing)) = world::bell_states::decode(b) {
        use world::bell_states::Attach;
        let attach = match attach {
            Attach::Floor => "floor",
            Attach::Ceiling => "ceiling",
            Attach::SingleWall => "single_wall",
            Attach::DoubleWall => "double_wall",
        };
        return Some(vec![("attachment", attach), ("facing", facing_name(facing))]);
    }
    if let Some((face, facing)) = world::mount_states::grindstone_state(b.0) {
        return Some(vec![("face", face_name(face)), ("facing", facing_name(facing))]);
    }
    if let Some(lantern) = world::mount_states::lantern_of(b) {
        return Some(vec![("hanging", flag(lantern.hanging))]);
    }
    if let Some((_, facing)) = world::model_states::anvil(b) {
        return Some(vec![("facing", facing_name(facing))]);
    }
    if let Some(c) = world::utilities::campfire_of(b) {
        return Some(vec![("facing", facing_name(c.facing)), ("lit", flag(c.lit)), ("signal_fire", flag(c.signal))]);
    }
    if let Some(charges) = world::utilities::anchor_charges(b) {
        return Some(vec![("charges", number(charges))]);
    }
    if let Some((distance, bottom, _)) = world::scaffolding::properties(b) {
        return Some(vec![("bottom", flag(bottom)), ("distance", number(distance))]);
    }
    if let Some(c) = world::colour_blocks::candle::decode(b.0) {
        return Some(vec![("candles", number(c.candles)), ("lit", flag(c.lit))]);
    }
    if let Some((_, lit)) = world::colour_blocks::candle::decode_cake(b.0) {
        return Some(vec![("lit", flag(lit))]);
    }
    if let Some(banner) = world::colour_blocks::banner::decode(b.0) {
        use world::colour_blocks::banner::BannerMount;
        return Some(vec![match banner.mount {
            BannerMount::Ground(rotation) => ("rotation", number(rotation)),
            BannerMount::Wall(facing) => ("facing", facing_name(facing)),
        }]);
    }
    let part = |head: bool| ("part", if head { "head" } else { "foot" });
    if let Some((facing, head)) = world::colour_blocks::straw_bed::decode(b.0) {
        return Some(vec![("facing", facing_name(facing)), part(head)]);
    }
    if b.is_bed() {
        let facing = world::bed_facing::facing(b).map(|f| ("facing", facing_name(f)));
        return Some(facing.into_iter().chain([part(b.is_bed_head())]).collect());
    }
    if let Some(along_x) = world::portal::axis(b) {
        return Some(vec![("axis", if along_x { "x" } else { "z" })]);
    }
    if world::bubble::is_column(b) {
        return Some(vec![("drag", flag(world::bubble::drags(b)))]);
    }
    if let Some(bites) = d.cake_bites() {
        return Some(vec![("bites", number(bites))]);
    }
    match (b.name(), b.fluid_level()) {
        // `LiquidBlock.LEVEL`: 8 is falling.
        ("falling water" | "falling lava", _) => Some(vec![("level", "8")]),
        ("water" | "flowing water" | "lava" | "flowing lava", Some(level)) => Some(vec![("level", number(level))]),
        _ => None,
    }
}

/// The game's state for each state of Java's block `id`, in the order of its
/// `StateDefinition`; `None` where it has none.
pub(crate) fn java_states(id: &str) -> impl Iterator<Item = Option<Block>> + use<> {
    let s = states();
    let range = s.by_id.get(id).map_or(0..0, |&i| {
        let first = s.blocks[usize::from(i)].first as usize;
        first..first + usize::from(s.definition(i).states)
    });
    s.by_java[range].iter().map(|&b| (b != NO_STATE).then_some(Block(b)))
}

/// The ids of all of Java's blocks.
#[cfg(test)]
pub(super) fn java_blocks() -> Vec<&'static str> {
    let mut out: Vec<_> = states().by_id.keys().copied().collect();
    out.sort_unstable();
    out
}

/// The properties Java's block `id` has, each with its values.
#[cfg(test)]
pub(super) fn java_properties(id: &str) -> Vec<(&'static str, &'static [&'static str])> {
    let s = states();
    s.definition(s.by_id[id]).properties.iter().map(|p| (p.name, &p.values[..])).collect()
}

/// The properties of the default state of Java's block `id`.
#[cfg(test)]
pub(super) fn java_default(id: &str) -> Vec<Pair> {
    let s = states();
    s.definition(s.by_id[id]).properties.iter().map(|p| (p.name, p.values[usize::from(p.default)])).collect()
}
