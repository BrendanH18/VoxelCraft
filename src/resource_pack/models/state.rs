//! v1.8 Track 3: the Java block state a pack's blockstate file sees.
//!
//! The game keeps some of Java's properties in its block states and works
//! the rest out from a block's neighbours while meshing (a fence's arms, a
//! wall's sides, redstone dust's lines). A pack's blockstate file names
//! both, so a state's model is found from:
//!
//! - [`stored`]: [`crate::commands::blocks::properties`] and the
//!   properties this module adds for the states whose models depend on
//!   them (a vine's faces, a wall's post, redstone power, a stem's age);
//! - [`Derived`]: the connection properties of the blocks listed there,
//!   one model per combination, picked by the mesher from the neighbours
//!   with the functions the game's own shapes use ([`Derived::combo`]);
//! - [`tint_sources`]: Java's `BlockColors` list for the block, which a
//!   face's `tintindex` indexes.

use glam::IVec3;

use crate::world::biome_tint::TintKind;
use crate::world::block::{Block, Facing, Shaped};
use crate::world::end_blocks::Dir;
use crate::world::shape;

/// A state's Java properties as `name=value` pairs.
pub type Props = Vec<(&'static str, String)>;

fn flag(v: bool) -> String {
    v.to_string()
}

/// Java's name of a horizontal direction.
pub const fn facing_name(f: Facing) -> &'static str {
    match f {
        Facing::South => "south",
        Facing::North => "north",
        Facing::East => "east",
        Facing::West => "west",
    }
}

const fn dir_name(d: Dir) -> &'static str {
    match d {
        Dir::Down => "down",
        Dir::Up => "up",
        Dir::North => "north",
        Dir::South => "south",
        Dir::West => "west",
        Dir::East => "east",
    }
}

/// The Java properties the game keeps in the state `b`.
pub fn stored(b: Block) -> Props {
    let mut out = crate::commands::blocks::properties(b);
    let d = b.canonical();
    let mut add = |k: &'static str, v: String| {
        if !out.iter().any(|(name, _)| *name == k) {
            out.push((k, v));
        }
    };
    // `VineBlock`: a face per wall and the ceiling.
    if let Some(mask) = crate::world::vines::faces(d) {
        for f in Facing::ALL {
            add(facing_name(f), flag(mask & crate::world::vines::bit(f) != 0));
        }
        add("up", flag(mask & crate::world::vines::UP != 0));
    }
    // `MultifaceBlock`: glow lichen, sculk veins and resin clumps.
    if let Some((_, faces, _)) = crate::world::cave_blocks::multiface_of(d) {
        for (bit, name) in ["down", "up", "north", "south", "west", "east"].into_iter().enumerate() {
            add(name, flag(faces & (1 << bit) != 0));
        }
    }
    if let Some(up) = crate::world::wall_states::up(d) {
        add("up", flag(up));
    }
    if let Some(crate::world::redstone_blocks::Component::Wire(power)) = crate::world::redstone_blocks::component(d) {
        add("power", power.to_string());
    }
    if let Some((powered, attached, disarmed)) = crate::world::gadgets::wire_state(d) {
        add("powered", flag(powered));
        add("attached", flag(attached));
        add("disarmed", flag(disarmed));
    }
    if let Some((_, age, attached)) = crate::world::crops::stem(d) {
        match attached {
            Some(facing) => add("facing", facing_name(facing).into()),
            None => add("age", age.to_string()),
        }
    }
    if let Some(bits) = crate::world::model_states::bottles(d) {
        for i in 0..3 {
            add(["has_bottle_0", "has_bottle_1", "has_bottle_2"][i], flag(bits & (1 << i) != 0));
        }
    }
    out
}

/// The blocks whose connection properties the game works out from their
/// neighbours while meshing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Derived {
    /// `FenceBlock`: `north`, `east`, `south`, `west`.
    Fence,
    /// `IronBarsBlock` (bars and panes): the same four.
    Pane,
    /// `WallBlock`: each side `none`, `low` or `tall` (`up` is stored).
    Wall,
    /// `RedstoneWireBlock`: each side `none`, `side` or `up`.
    Wire,
    /// `TripWireBlock`: the four sides.
    Tripwire,
    /// `FenceGateBlock`: `in_wall`.
    Gate,
    /// `ChorusPlantBlock`: all six directions.
    Chorus,
}

const WALL_SIDES: [&str; 3] = ["none", "low", "tall"];
const WIRE_SIDES: [&str; 3] = ["none", "side", "up"];

impl Derived {
    pub const ALL: [Derived; 7] = [
        Derived::Fence,
        Derived::Pane,
        Derived::Wall,
        Derived::Wire,
        Derived::Tripwire,
        Derived::Gate,
        Derived::Chorus,
    ];

    /// The kind of `b`, if its model depends on its neighbours.
    pub fn of(b: Block) -> Option<Derived> {
        let d = b.canonical();
        match d.shaped() {
            Some(Shaped::Fence) => return Some(Derived::Fence),
            Some(Shaped::Pane) => return Some(Derived::Pane),
            Some(Shaped::Wall) => return Some(Derived::Wall),
            Some(Shaped::Gate { .. }) => return Some(Derived::Gate),
            _ => {}
        }
        if matches!(
            crate::world::redstone_blocks::component(d),
            Some(crate::world::redstone_blocks::Component::Wire(_))
        ) {
            return Some(Derived::Wire);
        }
        if crate::world::gadgets::wire_state(d).is_some() {
            return Some(Derived::Tripwire);
        }
        (d == crate::world::end_blocks::CHORUS_PLANT).then_some(Derived::Chorus)
    }

    /// How many combinations of its properties there are.
    pub const fn combos(self) -> usize {
        match self {
            Derived::Fence | Derived::Pane | Derived::Tripwire => 16,
            Derived::Wall | Derived::Wire => 81,
            Derived::Gate => 2,
            Derived::Chorus => 64,
        }
    }

    /// The properties of combination `combo` (below [`Derived::combos`]).
    pub fn props(self, combo: usize, out: &mut Props) {
        match self {
            Derived::Fence | Derived::Pane | Derived::Tripwire => {
                for f in Facing::ALL {
                    out.push((facing_name(f), flag(combo >> f as usize & 1 != 0)));
                }
            }
            Derived::Wall | Derived::Wire => {
                let names = if self == Derived::Wall { WALL_SIDES } else { WIRE_SIDES };
                let mut c = combo;
                for f in Facing::ALL {
                    out.push((facing_name(f), names[c % 3].into()));
                    c /= 3;
                }
            }
            Derived::Gate => out.push(("in_wall", flag(combo != 0))),
            Derived::Chorus => {
                for (bit, d) in Dir::ALL.into_iter().enumerate() {
                    out.push((dir_name(d), flag(combo >> bit & 1 != 0)));
                }
            }
        }
    }

    /// The combination the block `b` shows with the neighbours `at` gives
    /// (offsets from its cell), by the rules the game's own shapes follow.
    pub fn combo(self, b: Block, at: &dyn Fn(IVec3) -> Block) -> usize {
        let b = b.canonical();
        let side = |f: Facing| at(f.offset()).canonical();
        let bits = |on: &dyn Fn(Facing) -> bool| {
            Facing::ALL.into_iter().fold(0, |acc, f| acc | usize::from(on(f)) << f as usize)
        };
        let base3 =
            |digit: &dyn Fn(Facing) -> usize| Facing::ALL.into_iter().rev().fold(0, |acc, f| acc * 3 + digit(f));
        match self {
            Derived::Fence => bits(&|f| shape::fence_connects(b, side(f), f)),
            Derived::Pane => bits(&|f| shape::pane_connects_on(side(f), f)),
            Derived::Wall => {
                let above = shape::Above::read(b, |d| at(d).canonical());
                let (sides, _) = shape::wall_state(&side, above);
                base3(&|f| match sides[f as usize] {
                    None => 0,
                    Some(false) => 1,
                    Some(true) => 2,
                })
            }
            Derived::Wire => {
                let c = crate::world::redstone_blocks::connections(|d| at(d).canonical());
                base3(&|f| usize::from(c[f as usize].min(2)))
            }
            Derived::Tripwire => {
                use crate::world::gadgets;
                bits(&|f| {
                    let n = side(f);
                    gadgets::is_tripwire(n)
                        || gadgets::hook_state(n).is_some_and(|(facing, _, _)| facing == f.opposite())
                })
            }
            Derived::Gate => {
                let Some(Shaped::Gate { facing, .. }) = b.shaped() else { return 0 };
                let wall = |f: Facing| matches!(side(f).shaped(), Some(Shaped::Wall));
                usize::from(wall(facing.clockwise()) || wall(facing.counter_clockwise()))
            }
            Derived::Chorus => Dir::ALL.into_iter().enumerate().fold(0, |acc, (bit, d)| {
                acc | usize::from(crate::world::end_blocks::chorus_connects(d, at(d.offset()).canonical())) << bit
            }),
        }
    }
}

/// One entry of Java's `BlockColors` list for a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TintSource {
    /// `BLANK_LAYER`: white.
    Blank,
    /// A biome colour (`BiomeColors`).
    Biome(TintKind),
    /// A fixed colour (`0xRRGGBB`).
    Constant(u32),
}

/// `RedstoneWireBlock.COLORS[power]`.
pub fn redstone_colour(power: u8) -> u32 {
    let p = f32::from(power.min(15)) / 15.0;
    let red = p * 0.6 + if p > 0.0 { 0.4 } else { 0.3 };
    let green = (p * p * 0.7 - 0.5).clamp(0.0, 1.0);
    let blue = (p * p * 0.6 - 0.7).clamp(0.0, 1.0);
    // `ARGB.colorFromFloat`: `Mth.floor(v * 255)`.
    let c = |v: f32| (v * 255.0).floor() as u32;
    c(red) << 16 | c(green) << 8 | c(blue)
}

/// `BlockColors.createDefault`'s tint sources for the block with Java id
/// `id` in state `b`, in world (`colorInWorld`): what a face's `tintindex`
/// indexes. Empty for a block Java doesn't tint.
pub fn tint_sources(id: &str, b: Block) -> Vec<TintSource> {
    use TintSource::{Biome, Blank, Constant};
    let d = b.canonical();
    match id {
        "large_fern" | "tall_grass" | "fern" | "short_grass" | "potted_fern" | "bush" | "grass_block"
        | "sugar_cane" => vec![Biome(TintKind::Grass)],
        "pink_petals" | "wildflowers" => vec![Blank, Biome(TintKind::Grass)],
        "spruce_leaves" => vec![Constant(0x619961)],
        "birch_leaves" => vec![Constant(0x80A755)],
        "oak_leaves" | "jungle_leaves" | "acacia_leaves" | "dark_oak_leaves" | "vine" | "mangrove_leaves" => {
            vec![Biome(TintKind::Foliage)]
        }
        "leaf_litter" => vec![Biome(TintKind::DryFoliage)],
        "water_cauldron" => vec![Biome(TintKind::Water)],
        // `waterParticles`: white in the world (the fluid renderer tints water).
        "water" | "bubble_column" => vec![Blank],
        "redstone_wire" => {
            let power = match crate::world::redstone_blocks::component(d) {
                Some(crate::world::redstone_blocks::Component::Wire(p)) => p,
                _ => 0,
            };
            vec![Constant(redstone_colour(power))]
        }
        "attached_melon_stem" | "attached_pumpkin_stem" => vec![Constant(0xE0C71C)],
        "melon_stem" | "pumpkin_stem" => {
            let age = u32::from(crate::world::crops::stem(d).map_or(0, |(_, age, _)| age.min(7)));
            vec![Constant((age * 32) << 16 | (255 - age * 8) << 8 | (age * 4))]
        }
        // `constant(colorInHand, colorInWorld)`.
        "lily_pad" => vec![Constant(0x208030)],
        _ => Vec::new(),
    }
}
