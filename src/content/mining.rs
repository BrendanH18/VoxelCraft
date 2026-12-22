//! Reference-backed block tags used by the shared mining transaction.
use crate::datapack::active;
use crate::item::ToolKind;
use crate::world::block::{Block, STATE_CAPACITY};
use std::sync::OnceLock;
include!(concat!(env!("OUT_DIR"), "/mining_tags.rs"));

/// The reference name of an existing block, where VoxelCraft's display label
/// differs. Unlisted names are already the reference name or have no
/// reference counterpart.
pub(crate) fn reference_name(base: Block) -> &'static str {
    match base.name() {
        "grass" | "snowy grass" => "grass block",
        "snow" => "snow block",
        "snow layer" => "snow",
        "wool" => "white wool",
        "lit redstone ore" => "redstone ore",
        "lit furnace" => "furnace",
        "vines" => "vine",
        "hay bale" => "hay block",
        "wet farmland" => "farmland",
        "jack o'lantern" => "jack o lantern",
        "lapis lazuli ore" => "lapis ore",
        "deepslate lapis lazuli ore" => "deepslate lapis ore",
        "block of amethyst" => "amethyst block",
        "block of bamboo" => "bamboo block",
        "block of copper" => "copper block",
        "waxed block of copper" => "waxed copper block",
        "block of emerald" => "emerald block",
        "block of gold" => "gold block",
        "block of iron" => "iron block",
        "block of lapis lazuli" => "lapis block",
        "block of netherite" => "netherite block",
        "block of raw copper" => "raw copper block",
        "block of raw gold" => "raw gold block",
        "block of raw iron" => "raw iron block",
        "block of redstone" => "redstone block",
        name => name,
    }
}

/// Java's ice support tag or an actual liquid block. Waterlogged plants are
/// not liquids for this rule. Resolve names once; actions only read a bounded table.
pub fn ice_support(block: Block) -> bool {
    static SUPPORT: OnceLock<Box<[bool; STATE_CAPACITY]>> = OnceLock::new();
    let support = SUPPORT.get_or_init(|| {
        crate::mods::content::seal();
        let names: rustc_hash::FxHashSet<&str> = ICE_SUPPORT_NAMES.split('\0').collect();
        (0..STATE_CAPACITY)
            .map(|id| names.contains(reference_name(Block(id as u16).base())))
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .unwrap()
    });
    // v1.10 Track 7: `#ice_melts_when_destroyed_above` as a data pack
    // changes it.
    block.is_fluid()
        || crate::datapack::game_tags::block_or(
            crate::datapack::game_tags::BlockTag::IceMeltsWhenDestroyedAbove,
            block,
            || support.get(usize::from(block.0)).copied().unwrap_or(false),
        )
}

const KNOWN: u16 = 1 << 0;
const PICKAXE: u16 = 1 << 1;
const AXE: u16 = 1 << 2;
const SHOVEL: u16 = 1 << 3;
const HOE: u16 = 1 << 4;
const SWORD_EFFICIENT_BIT: u16 = 1 << 5;
const SWORD_INSTANT_BIT: u16 = 1 << 6;
const SHEARS_EXTREME_BIT: u16 = 1 << 7;
const SHEARS_MAJOR_BIT: u16 = 1 << 8;
const SHEARS_MINOR_BIT: u16 = 1 << 9;

/// Per-state Tool component inputs, resolved once from the reference tags,
/// or from a data pack's tags while one changes them (v1.7 Track 2).
fn tool_flags(block: Block) -> u16 {
    active::read(active::TOOLS, |a| Some(a.tools.as_ref()?.flags.get(usize::from(block.0)).copied().unwrap_or(0)))
        .unwrap_or_else(|| builtin_tool_flags(block))
}

/// Java 26.4 blocks in `#mineable/pickaxe` that the 26.3 tool-rule fixture
/// predates (v1.9 Track 2: icicles reach it through `#speleothems`).
const V26_4_PICKAXE: [&str; 3] = ["icicle", "ice crystal", "brittle ice"];

fn builtin_tool_flags(block: Block) -> u16 {
    static FLAGS: OnceLock<Box<[u16; STATE_CAPACITY]>> = OnceLock::new();
    let flags = FLAGS.get_or_init(|| {
        crate::mods::content::seal();
        let tagged: Vec<(u16, rustc_hash::FxHashSet<&str>)> = [
            (PICKAXE, MINEABLE_PICKAXE),
            (AXE, MINEABLE_AXE),
            (SHOVEL, MINEABLE_SHOVEL),
            (HOE, MINEABLE_HOE),
            (SWORD_EFFICIENT_BIT, SWORD_EFFICIENT),
            (SWORD_INSTANT_BIT, SWORD_INSTANTLY_MINES),
            (SHEARS_EXTREME_BIT, SHEARS_EXTREME),
            (SHEARS_MAJOR_BIT, SHEARS_MAJOR),
            (SHEARS_MINOR_BIT, SHEARS_MINOR),
        ]
        .into_iter()
        .map(|(bit, names)| (bit, names.split('\0').filter(|s| !s.is_empty()).collect()))
        .collect();
        let all_blocks: rustc_hash::FxHashSet<&str> = TOOL_RULE_BLOCKS.split('\0').filter(|s| !s.is_empty()).collect();
        (0..STATE_CAPACITY)
            .map(|id| {
                let name = reference_name(Block(id as u16).base());
                let mut flags =
                    tagged.iter().filter(|(_, names)| names.contains(name)).fold(0, |all, (bit, _)| all | bit);
                // Java 26.4 blocks the 26.3 fixture doesn't name, with their
                // 26.4 `mineable/pickaxe` membership (v1.9 Track 2).
                if V26_4_PICKAXE.contains(&name) {
                    flags |= PICKAXE;
                }
                if flags != 0 || all_blocks.contains(name) {
                    flags |= KNOWN;
                }
                flags
            })
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .unwrap()
    });
    flags.get(usize::from(block.0)).copied().unwrap_or(0)
}

/// Whether Java's `mineable/<kind>` tag holds `block`, which is what makes a
/// tool of that kind dig it at tier speed. Blocks with no reference
/// counterpart (VoxelCraft-only variants) keep the engine's own table.
pub fn mineable_by(block: Block, kind: ToolKind) -> bool {
    let flags = tool_flags(block);
    if flags & KNOWN == 0 {
        return block.best_tool() == Some(kind);
    }
    flags
        & match kind {
            ToolKind::Pickaxe => PICKAXE,
            ToolKind::Axe => AXE,
            ToolKind::Shovel => SHOVEL,
            ToolKind::Hoe => HOE,
            ToolKind::Sword => 0,
        }
        != 0
}

/// The speed Java's sword Tool rules give `block`: cobweb 15 (and drops),
/// `sword_instantly_mines` is instant and `sword_efficient` is 1.5.
pub fn sword_speed(block: Block) -> Option<f32> {
    let flags = tool_flags(block);
    if block == Block::COBWEB {
        Some(15.0)
    } else if flags & SWORD_INSTANT_BIT != 0 {
        Some(f32::MAX)
    } else if flags & SWORD_EFFICIENT_BIT != 0 {
        Some(1.5)
    } else {
        None
    }
}

/// The speed Java's shears Tool rules give `block`: cobweb and leaves 15,
/// wool 5, vines and glow lichen 2.
pub fn shears_speed(block: Block) -> Option<f32> {
    let flags = tool_flags(block);
    if flags & KNOWN == 0 {
        // VoxelCraft-only variants: leaves and wool shapes follow their family.
        return if block.is_leaves() { Some(15.0) } else { block.wool_color().map(|_| 5.0) };
    }
    if block == Block::COBWEB || flags & SHEARS_EXTREME_BIT != 0 {
        Some(15.0)
    } else if flags & SHEARS_MAJOR_BIT != 0 {
        Some(5.0)
    } else if flags & SHEARS_MINOR_BIT != 0 {
        Some(2.0)
    } else {
        None
    }
}

/// v1.7 Track 2: the block tags the tool rules read
/// (`ToolMaterial.applyToolProperties`, `applySwordProperties`,
/// `ShearsItem.createToolProperties`), the `incorrect_for_*` ones in
/// [`TIER_TAGS`] order.
pub const TOOL_TAGS: [&str; 9] = [
    "mineable/pickaxe",
    "mineable/axe",
    "mineable/shovel",
    "mineable/hoe",
    "sword_efficient",
    "sword_instantly_mines",
    "shears_extreme_breaking_speed",
    "shears_major_breaking_speed",
    "shears_minor_breaking_speed",
];

/// `ToolMaterial.incorrectBlocksForDrops` of each tier, in [`Tier::ALL`]
/// order's bit positions ([`tier_bit`]).
pub const TIER_TAGS: [(crate::item::Tier, &str); 7] = [
    (crate::item::Tier::Wood, "incorrect_for_wooden_tool"),
    (crate::item::Tier::Stone, "incorrect_for_stone_tool"),
    (crate::item::Tier::Iron, "incorrect_for_iron_tool"),
    (crate::item::Tier::Gold, "incorrect_for_gold_tool"),
    (crate::item::Tier::Diamond, "incorrect_for_diamond_tool"),
    (crate::item::Tier::Netherite, "incorrect_for_netherite_tool"),
    (crate::item::Tier::Copper, "incorrect_for_copper_tool"),
];

fn tier_bit(tier: crate::item::Tier) -> u8 {
    1 << TIER_TAGS.iter().position(|(t, _)| *t == tier).unwrap_or(0)
}

/// The tool rules' inputs per block state, from a data pack's tags.
pub struct PackTools {
    flags: Box<[u16]>,
    /// `incorrect_for_<tier>_tool` membership, a bit per tier.
    incorrect: Box<[u8]>,
}

impl PackTools {
    /// Unchanged tool tags keep the built-in fast path.
    pub(crate) fn for_packs(a: &active::Active) -> Option<Self> {
        TOOL_TAGS
            .iter()
            .copied()
            .chain(TIER_TAGS.iter().map(|(_, t)| *t))
            .any(|t| !a.tag_unchanged("block", t))
            .then(|| Self::build(|t| a.tag("block", t)))
    }

    /// The tables from resolved block tags (`tag` gives a tag's ids without
    /// `minecraft:`). A state whose block is in no tool rule tag keeps the
    /// engine's own family table, as the built-in one does.
    pub fn build<'t>(tag: impl Fn(&str) -> Option<&'t [String]>) -> Self {
        let set = |name: &str| -> rustc_hash::FxHashSet<String> {
            // v1.13 Track 8: a mod's block is named by its id.
            let named = |id: &String| if id.contains(':') { id.clone() } else { id.replace('_', " ") };
            tag(name).unwrap_or(&[]).iter().map(named).collect()
        };
        let bits = [
            PICKAXE,
            AXE,
            SHOVEL,
            HOE,
            SWORD_EFFICIENT_BIT,
            SWORD_INSTANT_BIT,
            SHEARS_EXTREME_BIT,
            SHEARS_MAJOR_BIT,
            SHEARS_MINOR_BIT,
        ];
        let tagged: Vec<(u16, rustc_hash::FxHashSet<String>)> =
            bits.into_iter().zip(TOOL_TAGS).map(|(bit, name)| (bit, set(name))).collect();
        let tiers: Vec<(u8, rustc_hash::FxHashSet<String>)> =
            TIER_TAGS.iter().map(|&(tier, name)| (tier_bit(tier), set(name))).collect();
        crate::mods::content::seal();
        let mut flags = vec![0u16; STATE_CAPACITY];
        let mut incorrect = vec![0u8; STATE_CAPACITY];
        for id in 0..STATE_CAPACITY {
            let block = Block(id as u16);
            let name = reference_name(block.base());
            let mut f = tagged.iter().filter(|(_, n)| n.contains(name)).fold(0, |all, (bit, _)| all | bit);
            let mut wrong = tiers.iter().filter(|(_, n)| n.contains(name)).fold(0, |all, (bit, _)| all | bit);
            // v1.13 Track 8: what a mod's block says of itself stands, and
            // the tags add to it.
            if (f != 0 || wrong != 0) && crate::mods::content::owns_state(block.0) {
                f |= match block.best_tool() {
                    Some(ToolKind::Pickaxe) => PICKAXE,
                    Some(ToolKind::Axe) => AXE,
                    Some(ToolKind::Shovel) => SHOVEL,
                    Some(ToolKind::Hoe) => HOE,
                    Some(ToolKind::Sword) | None => 0,
                };
                let level = block.harvest_level().unwrap_or(0);
                wrong |= TIER_TAGS.iter().filter(|(t, _)| t.level() < level).fold(0, |all, (t, _)| all | tier_bit(*t));
            }
            if f != 0 || wrong != 0 || builtin_tool_flags(block) & KNOWN != 0 {
                f |= KNOWN;
            }
            flags[id] = f;
            incorrect[id] = wrong;
        }
        Self { flags: flags.into_boxed_slice(), incorrect: incorrect.into_boxed_slice() }
    }

    /// Whether a tier's tool is right for the block's drops by the tags
    /// (`Tool.Rule.deniesDrops`), for a block with a reference counterpart.
    fn tier_ok(&self, block: Block, tier: crate::item::Tier) -> Option<bool> {
        let i = usize::from(block.0);
        (self.flags.get(i).copied().unwrap_or(0) & KNOWN != 0)
            .then(|| self.incorrect.get(i).copied().unwrap_or(0) & tier_bit(tier) == 0)
    }
}

/// Whether a tool of `tier` is good enough for `block`'s drops: the
/// block's harvest level, or a data pack's `incorrect_for_<tier>_tool`
/// tags while a pack changes the tool tags (v1.7 Track 2).
pub fn tier_harvests(block: Block, tier: crate::item::Tier, level: u8) -> bool {
    if let Some(ok) = active::read(active::TOOLS, |a| a.tools.as_ref()?.tier_ok(block, tier)) {
        return ok;
    }
    tier.level() >= level
}

#[cfg(test)]
mod pack_tests {
    use super::*;
    use crate::item::{Tier, ToolKind};

    /// v1.7 Track 2: Java 26.3's own tags, read as a pack's would be, give
    /// back the built-in tool tables for every block state, so a pack that
    /// changes one tag changes only what that tag says.
    #[test]
    fn vanilla_tags_build_the_built_in_tool_tables() {
        let tools = PackTools::build(|t| crate::datapack::active::builtin_tag("block", t));
        let mut wrong = Vec::new();
        for id in 0..STATE_CAPACITY {
            let block = Block(id as u16);
            let flags = builtin_tool_flags(block);
            if tools.flags[id] != flags {
                wrong.push(format!("{id} {}: flags {:#x} != {flags:#x}", block.name(), tools.flags[id]));
                continue;
            }
            let Some(level) = block.harvest_level().filter(|&l| l < u8::MAX) else { continue };
            let kinds = [ToolKind::Pickaxe, ToolKind::Axe, ToolKind::Shovel, ToolKind::Hoe];
            if flags & KNOWN == 0 || !kinds.iter().any(|&k| mineable_by(block, k)) {
                continue;
            }
            for tier in Tier::ALL {
                if tools.tier_ok(block, tier) != Some(tier.level() >= level) {
                    wrong.push(format!("{id} {}: {tier:?} against level {level}", block.name()));
                }
            }
        }
        assert!(wrong.is_empty(), "{} states differ: {:?}", wrong.len(), &wrong[..wrong.len().min(40)]);
    }
}
