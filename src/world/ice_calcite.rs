//! v1.9 Track 1: Java 26.4's ice and calcite building blocks. Packed ice
//! bricks and chiseled packed ice, snow bricks, the calcite pillar,
//! polished calcite and polished calcite bricks, chiseled soulshale, and the
//! stairs, slabs and walls of the packed ice brick, snow brick, polished
//! calcite and polished calcite brick families. Ids 31972..=32451 (Track
//! 1's reservation in `docs/architecture.md`); the calcite stairs, slab and
//! wall keep their v0.7 ids (`forms` stone index 8).
//!
//! | Ids | States |
//! | --- | --- |
//! | 31972 | packed ice bricks |
//! | 31973 | chiseled packed ice |
//! | 31974 | snow bricks |
//! | 31975..=31977 | calcite pillar, axis y, x, z |
//! | 31978 | polished calcite |
//! | 31979 | polished calcite bricks |
//! | 31980 | chiseled soulshale |
//! | 31984..=32303 | stairs, 80 per family in [`SHAPE_BASES`] order (`slab_stair_states` locals) |
//! | 32304..=32323 | slabs, 5 per family (bottom, bottom wet, top, top wet, double) |
//! | 32324..=32339 | walls, 4 per family (UP, UP wet, no UP, no UP wet) |
//!
//! Every other id in the range stays unregistered. Facts are Java 26.4's
//! `Blocks` (`tests/fixtures/java/26.4/ice_calcite_blocks.json`).

use super::block::{Block, RenderKind, all, pillar_tex};
use super::slab_stair_states::Family;
use crate::item::{Item, ToolKind};

pub const FIRST: u16 = 31972;
pub const LAST: u16 = 32451;

pub const PACKED_ICE_BRICKS: Block = Block(31972);
pub const CHISELED_PACKED_ICE: Block = Block(31973);
pub const SNOW_BRICKS: Block = Block(31974);
/// The pillar standing up (`axis=y`); x and z follow.
pub const CALCITE_PILLAR: Block = Block(31975);
pub const POLISHED_CALCITE: Block = Block(31978);
pub const POLISHED_CALCITE_BRICKS: Block = Block(31979);
pub const CHISELED_SOULSHALE: Block = Block(31980);
/// One past the full blocks.
const FULL_END: u16 = 31981;

const STAIRS_FIRST: u16 = 31984;
const SLABS_FIRST: u16 = STAIRS_FIRST + 4 * 80;
const WALLS_FIRST: u16 = SLABS_FIRST + 4 * 5;
const SHAPES_END: u16 = WALLS_FIRST + 4 * 4;
const _: () = assert!(SHAPES_END - 1 <= LAST);

/// The four families with stairs, slabs and walls.
pub const SHAPE_BASES: [Block; 4] = [PACKED_ICE_BRICKS, SNOW_BRICKS, POLISHED_CALCITE, POLISHED_CALCITE_BRICKS];
const SHAPE_NAMES: [(&str, &str, &str); 4] = [
    ("packed ice brick stairs", "packed ice brick slab", "packed ice brick wall"),
    ("snow brick stairs", "snow brick slab", "snow brick wall"),
    ("polished calcite stairs", "polished calcite slab", "polished calcite wall"),
    ("polished calcite brick stairs", "polished calcite brick slab", "polished calcite brick wall"),
];

const fn shape(f: u16) -> Family {
    Family { base: SHAPE_BASES[f as usize], stairs: Block(STAIRS_FIRST + f * 80), slab: Block(SLABS_FIRST + f * 5) }
}

/// Track 1's `slab_stair_states` families, appended after Track D's, in
/// [`SHAPE_BASES`] order.
pub const SHAPES: [Family; 4] = [shape(0), shape(1), shape(2), shape(3)];

/// The south-facing bottom straight dry stairs of family `f`.
pub const fn stairs(f: u16) -> Block {
    shape(f).stairs
}

/// The bottom dry slab of family `f`.
pub const fn slab(f: u16) -> Block {
    shape(f).slab
}

/// The UP, dry state of wall `w`: its item and default state.
pub const fn wall(w: u16) -> Block {
    Block(WALLS_FIRST + w * 4)
}

/// Wall index and local state (UP dry, UP wet, no-UP dry, no-UP wet).
pub const fn wall_local(id: u16) -> Option<(u16, u16)> {
    if id >= WALLS_FIRST && id < SHAPES_END { Some(((id - WALLS_FIRST) / 4, (id - WALLS_FIRST) % 4)) } else { None }
}

pub const fn wall_water_pair(id: u16) -> Option<(u16, bool)> {
    match wall_local(id) {
        Some((_, local)) => Some((id ^ 1, local % 2 == 1)),
        None => None,
    }
}

pub const fn wall_base(id: u16) -> Option<Block> {
    match wall_local(id) {
        Some((w, _)) => Some(SHAPE_BASES[w as usize]),
        None => None,
    }
}

const fn slab_local(id: u16) -> Option<(u16, u16)> {
    if id >= SLABS_FIRST && id < WALLS_FIRST { Some(((id - SLABS_FIRST) / 5, (id - SLABS_FIRST) % 5)) } else { None }
}

const fn stairs_family(id: u16) -> Option<u16> {
    if id >= STAIRS_FIRST && id < SLABS_FIRST { Some((id - STAIRS_FIRST) / 80) } else { None }
}

/// The stairs and slab states of Track 1's families.
pub const fn owns_shape(id: u16) -> bool {
    id >= STAIRS_FIRST && id < WALLS_FIRST
}

/// A calcite pillar's axis: 0 y, 1 x, 2 z.
pub const fn pillar_axis(b: Block) -> Option<u16> {
    if b.0 >= CALCITE_PILLAR.0 && b.0 < CALCITE_PILLAR.0 + 3 { Some(b.0 - CALCITE_PILLAR.0) } else { None }
}

/// Whether the block has an axis that `Block::with_facing` must keep.
pub const fn is_pillar(b: Block) -> bool {
    pillar_axis(b).is_some()
}

/// `RotatedPillarBlock.getStateForPlacement`: the axis of the clicked face.
pub fn axis_placed(b: Block, normal: glam::IVec3) -> Option<Block> {
    is_pillar(b).then(|| Block(CALCITE_PILLAR.0 + axis_of(normal)))
}

fn axis_of(normal: glam::IVec3) -> u16 {
    if normal.x != 0 {
        1
    } else if normal.z != 0 {
        2
    } else {
        0
    }
}

/// The placed state of a held calcite pillar clicked on face `normal`;
/// every other block unchanged.
pub fn placed(raw: Block, normal: glam::IVec3) -> Block {
    axis_placed(raw, normal).unwrap_or(raw)
}

/// `Rotation.rotate` of a pillar: a quarter turn swaps the x and z axes.
pub fn rotated(b: Block, turns: u8) -> Block {
    match pillar_axis(b) {
        Some(axis @ 1..=2) if turns % 2 == 1 => Block(CALCITE_PILLAR.0 + 3 - axis),
        _ => b,
    }
}

// ---- Registry ---------------------------------------------------------------

/// Texture layers (Track 1 owns 5489..=5552), drawn by
/// `render::material_textures`' `ice_calcite` module.
pub mod t {
    pub const FIRST: u16 = 5489;
    pub const PACKED_ICE_BRICKS: u16 = FIRST;
    pub const CHISELED_PACKED_ICE: u16 = FIRST + 1;
    pub const SNOW_BRICKS: u16 = FIRST + 2;
    pub const CALCITE_PILLAR_SIDE: u16 = FIRST + 3;
    /// The side turned a quarter, for the faces a lying pillar's grain crosses.
    pub const CALCITE_PILLAR_SIDE_TURNED: u16 = FIRST + 4;
    pub const CALCITE_PILLAR_TOP: u16 = FIRST + 5;
    pub const POLISHED_CALCITE: u16 = FIRST + 6;
    /// `polished_calcite_slab_side`: the polished calcite slabs' sides.
    pub const POLISHED_CALCITE_SLAB_SIDE: u16 = FIRST + 7;
    pub const POLISHED_CALCITE_BRICKS: u16 = FIRST + 8;
    pub const CHISELED_SOULSHALE: u16 = FIRST + 9;
    pub const END: u16 = FIRST + 10;
    const _: () = assert!(END <= 5553, "Track 1 owns layers 5489..=5552");
}

/// One past Track 1's last texture layer.
pub const TEX_END: u16 = t::END;

const FULL_NAMES: [&str; 9] = [
    "packed ice bricks",
    "chiseled packed ice",
    "snow bricks",
    "calcite pillar",
    "calcite pillar",
    "calcite pillar",
    "polished calcite",
    "polished calcite bricks",
    "chiseled soulshale",
];

/// Faces of full block `id` (`cube_all`, or the pillar's `cube_column`).
const fn full_tex(id: u16) -> [u16; 6] {
    match id {
        31972 => all(t::PACKED_ICE_BRICKS),
        31973 => all(t::CHISELED_PACKED_ICE),
        31974 => all(t::SNOW_BRICKS),
        31975..=31977 => pillar_tex(
            id - CALCITE_PILLAR.0,
            t::CALCITE_PILLAR_SIDE,
            t::CALCITE_PILLAR_SIDE_TURNED,
            t::CALCITE_PILLAR_TOP,
        ),
        31978 => all(t::POLISHED_CALCITE),
        31979 => all(t::POLISHED_CALCITE_BRICKS),
        _ => all(t::CHISELED_SOULSHALE),
    }
}

/// Faces of family `f`'s stairs and walls (its full block's).
const fn family_tex(f: u16) -> [u16; 6] {
    full_tex(SHAPE_BASES[f as usize].0)
}

/// Faces of family `f`'s slabs: Java's `polished_calcite_slab` models
/// side the polished calcite slabs with `polished_calcite_slab_side` (the
/// double slab too, a `cube_column`); the others are their full block's.
const fn slab_tex(f: u16) -> [u16; 6] {
    if f == 2 {
        let (s, p) = (t::POLISHED_CALCITE_SLAB_SIDE, t::POLISHED_CALCITE);
        [s, s, p, p, s, s]
    } else {
        family_tex(f)
    }
}

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// Name, render kind and textures of this module's states.
pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    use RenderKind::*;
    if id >= FIRST && id < FULL_END {
        return Some((FULL_NAMES[(id - FIRST) as usize], Opaque, full_tex(id)));
    }
    if let Some(f) = stairs_family(id) {
        return Some((SHAPE_NAMES[f as usize].0, Shaped, family_tex(f)));
    }
    if let Some((f, local)) = slab_local(id) {
        let kind = match local {
            0 | 1 => Cutout,
            2 | 3 => Shaped,
            _ => Opaque,
        };
        return Some((SHAPE_NAMES[f as usize].1, kind, slab_tex(f)));
    }
    if let Some((w, _)) = wall_local(id) {
        return Some((SHAPE_NAMES[w as usize].2, Shaped, family_tex(w)));
    }
    None
}

/// Waterlogged pairs: stairs, slabs (not double) and walls.
pub const fn water_pair(id: u16) -> Option<(u16, bool)> {
    if owns_shape(id) {
        return super::slab_stair_states::water_pair(id);
    }
    wall_water_pair(id)
}

/// The dry state of a wet wall (`id` itself otherwise).
pub const fn canonical(id: u16) -> u16 {
    match wall_water_pair(id) {
        Some((dry, true)) => dry,
        _ => id,
    }
}

/// The block items and rules use: the upright pillar, the UP dry wall.
pub const fn base(id: u16) -> Option<Block> {
    if is_pillar(Block(id)) {
        return Some(CALCITE_PILLAR);
    }
    match wall_local(id) {
        Some((w, _)) => Some(wall(w)),
        None => None,
    }
}

/// Hardness, preferred tool and tool tier of the full blocks (Java 26.4
/// `Blocks`: `destroyTime`, `requiresCorrectToolForDrops` and the
/// `mineable/*` tags); stairs, slabs and walls ask with their
/// `Block::material`. A tier of `Some(0)` needs any tier of the tool for
/// drops; chiseled soulshale drops without one.
pub fn mining(b: Block) -> Option<(f32, Option<ToolKind>, Option<u8>)> {
    let pick = Some(ToolKind::Pickaxe);
    Some(match b {
        PACKED_ICE_BRICKS | CHISELED_PACKED_ICE => (0.5, pick, Some(0)),
        SNOW_BRICKS => (0.6, Some(ToolKind::Shovel), Some(0)),
        CALCITE_PILLAR | POLISHED_CALCITE | POLISHED_CALCITE_BRICKS => (0.75, pick, Some(0)),
        CHISELED_SOULSHALE => (2.0, pick, None),
        _ => return None,
    })
}

/// Java's explosion resistance where it differs from the hardness:
/// chiseled soulshale's 6.
pub fn resistance(b: Block) -> Option<f32> {
    (b.canonical() == CHISELED_SOULSHALE).then_some(6.0)
}

/// Whether an explosion decays the block's drops (`explosion_decay`): the
/// slabs.
pub fn explosion_decays(b: Block) -> bool {
    slab_local(b.canonical().0).is_some()
}

/// Survival drops: each block drops its own item (slabs are rolled by the
/// slab rules).
pub fn drop(b: Block) -> Option<Option<Item>> {
    if !owns(b.0) || owns_shape(b.0) {
        return None;
    }
    Some(Some(Item::from_block(base(b.0).unwrap_or(b))))
}

/// The full block whose material (map colour, note-block instrument) a
/// block of this track has, or calcite for calcite and its stairs, slab and
/// wall.
fn material(b: Block) -> Option<Block> {
    let b = b.canonical();
    if !owns(b.0) {
        let calcite = b == Block::CALCITE
            || b.stairs_base() == Some(Block::CALCITE)
            || b.slab_base() == Some(Block::CALCITE)
            || b.wall_base() == Some(Block::CALCITE);
        return calcite.then_some(Block::CALCITE);
    }
    if b.0 < FULL_END {
        return Some(base(b.0).unwrap_or(b));
    }
    let f = match (stairs_family(b.0), slab_local(b.0), wall_local(b.0)) {
        (Some(f), _, _) | (_, Some((f, _)), _) | (_, _, Some((f, _))) => f,
        _ => return None,
    };
    Some(SHAPE_BASES[f as usize])
}

/// Java 26.4's `MapColor` id: `ICE` (5) for the packed ice bricks, `SNOW`
/// (8) for the snow bricks, `TERRACOTTA_WHITE` (36) for calcite and
/// `WARPED_STEM` (56) for chiseled soulshale.
pub fn map_color(b: Block) -> Option<u8> {
    Some(match material(b)? {
        PACKED_ICE_BRICKS | CHISELED_PACKED_ICE => 5,
        SNOW_BRICKS => 8,
        CHISELED_SOULSHALE => 56,
        _ => 36,
    })
}

/// Java 26.4's note-block instrument: chime under packed ice bricks,
/// bass drum under calcite, harp (the default) under the rest.
pub fn instrument(b: Block) -> Option<super::gadgets::Instrument> {
    use super::gadgets::Instrument;
    Some(match material(b)? {
        PACKED_ICE_BRICKS | CHISELED_PACKED_ICE => Instrument::Chime,
        SNOW_BRICKS | CHISELED_SOULSHALE => Instrument::Harp,
        _ => Instrument::BassDrum,
    })
}

/// Java's slipperiness: none of these is slippery. Packed ice bricks and
/// snow bricks keep `BlockBehaviour.Properties`' default friction 0.6,
/// unlike packed ice's 0.98.
pub const FRICTION: f32 = 0.6;

/// The game's calcite stairs, slab and wall (`forms::stone_id(8, _)`),
/// which Java 26.4 added as `calcite_stairs`, `calcite_slab` and
/// `calcite_wall`.
pub const CALCITE_FORMS: [Block; 3] =
    [super::forms::stone_id(8, 0), super::forms::stone_id(8, 4), super::forms::stone_id(8, 5)];

/// Default states for the creative palette, after calcite's forms
/// ([`Block::appended_palette`]).
pub fn palette_ids() -> impl Iterator<Item = u16> {
    CALCITE_FORMS
        .into_iter()
        .map(|b| b.0)
        .chain((FIRST..FULL_END).filter(|&id| !matches!(pillar_axis(Block(id)), Some(1 | 2))))
        .chain((0..4u16).flat_map(|f| [stairs(f).0, slab(f).0, wall(f).0]))
}

/// Every registered state of the module, for tests.
pub fn states() -> impl Iterator<Item = u16> {
    (FIRST..=LAST).filter(|&id| registry(id).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_fits_the_reservation() {
        assert_eq!(states().count(), 9 + 4 * (80 + 5 + 4));
        assert_eq!(SHAPES_END, 32340);
        for axis in 0..3u16 {
            let b = Block(CALCITE_PILLAR.0 + axis);
            assert_eq!(pillar_axis(b), Some(axis));
            assert_eq!(base(b.0), Some(CALCITE_PILLAR));
        }
        for w in 0..4 {
            for local in 0..4 {
                assert_eq!(wall_local(wall(w).0 + local), Some((w, local)));
            }
        }
        assert_eq!(registry(FULL_END), None);
        assert_eq!(registry(SHAPES_END), None);
    }

    #[test]
    fn pillars_take_the_clicked_axis_and_turn() {
        use glam::IVec3;
        assert_eq!(placed(CALCITE_PILLAR, IVec3::Y), CALCITE_PILLAR);
        assert_eq!(placed(CALCITE_PILLAR, IVec3::NEG_X), Block(CALCITE_PILLAR.0 + 1));
        assert_eq!(placed(CALCITE_PILLAR, IVec3::Z), Block(CALCITE_PILLAR.0 + 2));
        assert_eq!(placed(POLISHED_CALCITE, IVec3::X), POLISHED_CALCITE);
        assert_eq!(rotated(Block(CALCITE_PILLAR.0 + 1), 1), Block(CALCITE_PILLAR.0 + 2));
        assert_eq!(rotated(Block(CALCITE_PILLAR.0 + 1), 2), Block(CALCITE_PILLAR.0 + 1));
        assert_eq!(rotated(CALCITE_PILLAR, 1), CALCITE_PILLAR);
    }

    fn fixture() -> serde_json::Value {
        serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/ice_calcite_blocks.json")).unwrap()
    }

    /// Every state of each fixture block (the new ones, calcite's forms and
    /// the reference blocks), by Java id.
    fn java_blocks(facts: &serde_json::Value) -> Vec<(String, Vec<Block>)> {
        facts["blocks"]
            .as_object()
            .unwrap()
            .keys()
            .map(|id| {
                let b = crate::java_registry::block(id, "").unwrap_or_else(|| panic!("{id} is registered"));
                let states: Vec<Block> = (0..super::super::block::STATE_CAPACITY as u16)
                    .map(Block)
                    .filter(|s| s.name() == b.name())
                    .collect();
                (id.clone(), states)
            })
            .collect()
    }

    #[test]
    fn slipperiness_map_colours_and_instruments_match_java() {
        use crate::player::travel::{friction, jump_factor, speed_factor};
        use crate::world::gadgets::{Instrument, instrument};
        let facts = fixture();
        for (id, states) in java_blocks(&facts) {
            let java = &facts["blocks"][&id];
            let f = |k: &str| java[k].as_f64().unwrap() as f32;
            let wanted = match java["instrument"].as_str().unwrap() {
                "harp" => Instrument::Harp,
                "chime" => Instrument::Chime,
                "basedrum" => Instrument::BassDrum,
                other => panic!("{id}: {other}"),
            };
            for s in states {
                assert_eq!(friction(Some(s)), f("friction"), "{id} #{}", s.0);
                assert_eq!(speed_factor(Some(s)), f("speed_factor"), "{id} #{}", s.0);
                assert_eq!(jump_factor(Some(s)), f("jump_factor"), "{id} #{}", s.0);
                assert_eq!(u64::from(crate::world::maps::block_color(s)), java["map_color"], "{id} #{}", s.0);
                // The reference blocks besides calcite are the older ones'
                // business; ice is a harp in Java and here.
                if owns(s.0) || material(s).is_some() {
                    assert_eq!(instrument(s), wanted, "{id} #{}", s.0);
                }
            }
        }
    }

    #[test]
    fn the_built_in_tags_hold_javas_26_4_values() {
        use std::collections::BTreeSet;
        // `tags.json` keeps Java's `#tag` entries; the fixture expands them.
        fn expand(kind: &str, tag: &str, out: &mut BTreeSet<&'static str>) {
            for v in crate::commands::tags::builtin_values(kind, tag) {
                match v.strip_prefix('#') {
                    Some(nested) => expand(kind, nested, out),
                    None => {
                        out.insert(v);
                    }
                }
            }
        }
        let facts = fixture();
        // Another track's 26.4 blocks (the icicle, through the 26.3
        // `speleothems` tag) join these tags when that track lands.
        let gaps: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/registry_gaps.json")).unwrap();
        for (kind, tags) in facts["tags"].as_object().unwrap() {
            for (tag, values) in tags.as_object().unwrap() {
                let wanted: BTreeSet<&str> = values
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .filter(|v| gaps[if kind == "block" { "blocks" } else { "items" }].get(*v).is_none())
                    .collect();
                let mut ours = BTreeSet::new();
                expand(kind, tag, &mut ours);
                // `tags.json` names them directly where 26.4's file does.
                ours.retain(|v| gaps[if kind == "block" { "blocks" } else { "items" }].get(*v).is_none());
                assert_eq!(ours, wanted, "{kind} tag {tag}");
            }
        }
        // Every new block's block tags come from those lists.
        for (id, tags) in facts["block_tags"].as_object().unwrap() {
            for tag in tags.as_array().unwrap() {
                let tag = tag.as_str().unwrap();
                assert!(crate::commands::tags::tagged("block", tag, id), "{id} in #{tag}");
            }
        }
    }
}
