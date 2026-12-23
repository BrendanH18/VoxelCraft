//! v1.9 Track 2: Java 26.4's icicle, ice crystal and brittle ice
//! (`IcicleBlock`, `IceCrystalBlock`, `BrittleIceBlock`). Sources and every
//! difference from Java are in
//! `docs/verification/2026-12-08-v1.9-track-2-icicles-crystals-brittle-ice.md`.
//!
//! States 32452–32507 of Track 2's 32452–32547:
//!
//! | Ids | States |
//! | --- | --- |
//! | 32452..=32491 | icicle: `32452 + ((down * 5 + thickness) * 2 + attached) * 2 + wet` (thickness in [`Thickness`] order) |
//! | 32492..=32503 | ice crystal: `32492 + facing * 2 + wet` (`facing` in Java's `Direction` order: down, up, north, south, west, east) |
//! | 32504..=32507 | brittle ice: `age` 0 to 3 |
//!
//! Every other id in the range stays unregistered. Texture layers
//! 5553–5570 of 5553–5600 ([`t`]).
//!
//! An icicle is a `SpeleothemBlock` (`vertical_direction`, `thickness`,
//! `waterlogged`) with `attached`, which `getStateForPlacement` sets where
//! it starts a run (`isStalactiteStartPos` or `isStalagmiteStartPos`) and
//! nothing changes afterwards; its rules are [`super::speleothem`]'s. An ice
//! crystal is an `AbstractCrystalClusterBlock` (an amethyst cluster's shape,
//! placement and support) that gives light 4. Brittle ice is a
//! `CrackingIceBlock`: its behaviour is in [`brittle`].

use glam::IVec3;

use super::block::{Block, RenderKind, all};
use super::overworld_blocks::Thickness;
use super::shape::{Box16, Boxes};
use crate::item::{Item, ToolKind};

pub mod brittle;

pub const FIRST: u16 = 32452;
/// The end of Track 2's reservation.
pub const RESERVED_LAST: u16 = 32547;
pub const ICICLE_FIRST: u16 = FIRST;
pub const CRYSTAL_FIRST: u16 = ICICLE_FIRST + 40;
pub const BRITTLE_FIRST: u16 = CRYSTAL_FIRST + 12;
/// One past the last registered state.
pub const END: u16 = BRITTLE_FIRST + 4;
const _: () = assert!(END - 1 <= RESERVED_LAST);

/// Java's default icicle: pointing up, a tip, not attached, dry (its item).
pub const ICICLE: Block = icicle(false, Thickness::Tip, false, false);
/// Java's default ice crystal: facing up, dry (its item).
pub const ICE_CRYSTAL: Block = crystal(1, false);
/// Brittle ice of age 0 (its item).
pub const BRITTLE_ICE: Block = Block(BRITTLE_FIRST);

/// `IceCrystalBlock`'s `lightLevel(state -> 4)`.
pub const CRYSTAL_LIGHT: u8 = 4;
/// `CrackingIceBlock.MAX_AGE`.
pub const MAX_AGE: u8 = 3;

/// Java's `Direction` order, as offsets.
pub const DIRECTIONS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= RESERVED_LAST
}

/// Whether `id` is a registered state of this module.
pub const fn registered(id: u16) -> bool {
    id >= FIRST && id < END
}

const fn thickness_from(i: u16) -> Thickness {
    match i {
        0 => Thickness::Tip,
        1 => Thickness::TipMerge,
        2 => Thickness::Frustum,
        3 => Thickness::Middle,
        _ => Thickness::Base,
    }
}

// ---- Icicles ----------------------------------------------------------------

/// An icicle state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icicle {
    pub down: bool,
    pub thickness: Thickness,
    pub attached: bool,
    pub wet: bool,
}

pub const fn icicle(down: bool, thickness: Thickness, attached: bool, wet: bool) -> Block {
    Block(ICICLE_FIRST + ((down as u16 * 5 + thickness as u16) * 2 + attached as u16) * 2 + wet as u16)
}

pub const fn icicle_block(s: Icicle) -> Block {
    icicle(s.down, s.thickness, s.attached, s.wet)
}

pub const fn icicle_of(b: Block) -> Option<Icicle> {
    if b.0 < ICICLE_FIRST || b.0 >= CRYSTAL_FIRST {
        return None;
    }
    let i = b.0 - ICICLE_FIRST;
    Some(Icicle { down: i >= 20, thickness: thickness_from(i / 4 % 5), attached: i / 2 % 2 == 1, wet: i % 2 == 1 })
}

/// `IcicleBlock.MAX_GROWING_LENGTH`.
pub const MAX_GROWTH_LENGTH: i32 = 4;
/// `isTooBright`: block light above `BREAKS_IF_ABOVE_LIGHT_LEVEL` (4).
pub const MELT_ABOVE_LIGHT: u8 = 4;
/// `DRIP_PROBABILITY_PER_ANIMATE_TICK`.
pub const DRIP_CHANCE: f32 = 0.02;

// ---- Ice crystals -----------------------------------------------------------

/// An ice crystal facing `DIRECTIONS[dir]` (away from its support).
pub const fn crystal(dir: u16, wet: bool) -> Block {
    Block(CRYSTAL_FIRST + dir * 2 + wet as u16)
}

/// The facing (an index into [`DIRECTIONS`]) and water of an ice crystal.
pub const fn crystal_of(b: Block) -> Option<(u16, bool)> {
    if b.0 < CRYSTAL_FIRST || b.0 >= BRITTLE_FIRST {
        return None;
    }
    let i = b.0 - CRYSTAL_FIRST;
    Some((i / 2, i % 2 == 1))
}

/// The ice crystal facing `dir` (a unit offset).
pub fn crystal_facing(dir: IVec3, wet: bool) -> Option<Block> {
    DIRECTIONS.iter().position(|&d| d == dir).map(|i| crystal(i as u16, wet))
}

/// `AbstractCrystalClusterBlock(7, 10)`: `Block.boxZ(10, 9, 16)` turned to
/// each facing (an amethyst cluster's shape), outline and collision alike.
pub fn crystal_boxes(b: Block) -> Option<Boxes> {
    let (dir, _) = crystal_of(b)?;
    let (h, lo, hi) = (7u8, 3u8, 13u8);
    let bx = match dir {
        0 => Box16 { min: [lo, 16 - h, lo], max: [hi, 16, hi] },
        1 => Box16 { min: [lo, 0, lo], max: [hi, h, hi] },
        2 => Box16 { min: [lo, lo, 16 - h], max: [hi, hi, 16] },
        3 => Box16 { min: [lo, lo, 0], max: [hi, hi, h] },
        4 => Box16 { min: [16 - h, lo, lo], max: [16, hi, hi] },
        _ => Box16 { min: [0, lo, lo], max: [h, hi, hi] },
    };
    Some(Boxes::from_box(bx))
}

/// Mesh bits of an ice crystal on a wall (`mesh::side_cross`): axis 1 x, 2
/// z, and bit 2 when it points the negative way.
pub fn crystal_side_cross(b: Block) -> Option<u32> {
    match crystal_of(b)?.0 {
        5 => Some(1),
        4 => Some(1 | 4),
        3 => Some(2),
        2 => Some(2 | 4),
        _ => None,
    }
}

/// `AbstractCrystalClusterBlock.canSurvive`: the block behind holds a
/// sturdy face toward the crystal.
pub fn crystal_supported(b: Block, behind: Block) -> Option<bool> {
    let (dir, _) = crystal_of(b.canonical())?;
    Some(super::mount_states::face_sturdy(behind, DIRECTIONS[dir as usize]))
}

// ---- Brittle ice ------------------------------------------------------------

pub const fn brittle(age: u8) -> Block {
    Block(BRITTLE_FIRST + if age > MAX_AGE { MAX_AGE } else { age } as u16)
}

pub const fn brittle_age(b: Block) -> Option<u8> {
    if b.0 >= BRITTLE_FIRST && b.0 < END { Some((b.0 - BRITTLE_FIRST) as u8) } else { None }
}

/// Java 26.4's `defaultMapColor`: icicles, ice crystals and brittle ice
/// all register with `MapColor.ICE` (id 5), like ice and packed ice.
pub const fn map_color(b: Block) -> Option<u8> {
    if registered(b.0) { Some(5) } else { None }
}

// ---- Registry ---------------------------------------------------------------

/// Texture layers 5553..=5570 (Track 2 owns 5553..=5600).
pub mod t {
    /// Icicles pointing up, tip first in [`super::Thickness`] order.
    pub const ICICLE_UP: u16 = 5553;
    /// Icicles pointing down, likewise.
    pub const ICICLE_DOWN: u16 = ICICLE_UP + 5;
    /// The frost shell of an attached icicle (`icicle_side`, `icicle_top`).
    pub const ICICLE_SIDE: u16 = ICICLE_DOWN + 5;
    pub const ICICLE_TOP: u16 = ICICLE_SIDE + 1;
    /// The ice crystal standing up and hanging down.
    pub const CRYSTAL_UP: u16 = ICICLE_TOP + 1;
    pub const CRYSTAL_DOWN: u16 = CRYSTAL_UP + 1;
    /// Brittle ice ages 0 to 3.
    pub const BRITTLE: u16 = CRYSTAL_DOWN + 1;
    pub const END: u16 = BRITTLE + 4;
    const _: () = assert!(ICICLE_UP >= 5553 && END <= 5601, "Track 2 owns layers 5553..=5600");
}

/// Name, render kind and textures of this module's states.
pub const fn registry(id: u16) -> Option<(&'static str, RenderKind, [u16; 6])> {
    if let Some(s) = icicle_of(Block(id)) {
        let base = if s.down { t::ICICLE_DOWN } else { t::ICICLE_UP };
        return Some(("icicle", RenderKind::Cross, all(base + s.thickness as u16)));
    }
    if let Some((dir, _)) = crystal_of(Block(id)) {
        return Some(match dir {
            0 => ("ice crystal", RenderKind::Cross, all(t::CRYSTAL_DOWN)),
            1 => ("ice crystal", RenderKind::Cross, all(t::CRYSTAL_UP)),
            // On a wall: the standing cross turned onto its side
            // (`mesh::side_cross`), as wall amethyst buds are.
            _ => ("ice crystal", RenderKind::Shaped, all(t::CRYSTAL_UP)),
        });
    }
    if let Some(age) = brittle_age(Block(id)) {
        return Some(("brittle ice", RenderKind::Translucent, all(t::BRITTLE + age as u16)));
    }
    None
}

/// Waterlogged pairs: icicles and ice crystals.
pub const fn water_pair(id: u16) -> Option<(u16, bool)> {
    if icicle_of(Block(id)).is_some() || crystal_of(Block(id)).is_some() { Some((id ^ 1, id % 2 == 1)) } else { None }
}

/// The dry state of a wet icicle or crystal (`id` itself otherwise).
pub const fn canonical(id: u16) -> u16 {
    match water_pair(id) {
        Some((dry, true)) => dry,
        _ => id,
    }
}

/// Brittle ice collides and is targeted like ice (`Translucent` alone
/// isn't solid). v1.14 Track 3: so does frosted ice, which let whoever
/// froze it with Frost Walker fall through.
pub const fn translucent_solid(id: u16) -> bool {
    brittle_age(Block(id)).is_some() || super::frosted_ice::owns(id)
}

/// Light given off: an ice crystal's 4.
pub const fn emission(id: u16) -> u8 {
    if crystal_of(Block(id)).is_some() { CRYSTAL_LIGHT } else { 0 }
}

/// The block items and rules use: each block's default state.
pub const fn base(b: Block) -> Option<Block> {
    if icicle_of(b).is_some() {
        Some(ICICLE)
    } else if crystal_of(b).is_some() {
        Some(ICE_CRYSTAL)
    } else if brittle_age(b).is_some() {
        Some(BRITTLE_ICE)
    } else {
        None
    }
}

/// `Blocks`: `strength(0.5F, 0.5F)` for icicles, `strength(1.5F, 1.5F)`
/// for ice crystals and `strength(0.5F)` for brittle ice; all three are in
/// `#mineable/pickaxe` and none requires the tool for drops.
pub fn mining(b: Block) -> Option<(f32, Option<ToolKind>, Option<u8>)> {
    let b = b.canonical();
    let hardness = if icicle_of(b).is_some() || brittle_age(b).is_some() {
        0.5
    } else if crystal_of(b).is_some() {
        1.5
    } else {
        return None;
    };
    Some((hardness, Some(ToolKind::Pickaxe), None))
}

/// The explosion resistance (equal to the hardness for all three).
pub fn resistance(b: Block) -> Option<f32> {
    mining(b).map(|(h, ..)| h)
}

/// Survival drops (`blocks/icicle`, `blocks/ice_crystal`: themselves when
/// they survive an explosion; `blocks/brittle_ice`: itself with Silk
/// Touch only, which `World::spill_mined` decides).
pub fn drop(b: Block) -> Option<Option<Item>> {
    let base = base(b.canonical())?;
    Some(if base == BRITTLE_ICE { None } else { Some(Item::from_block(base)) })
}

/// Friction (`friction(0.98F)` for brittle ice, as ice).
pub fn friction(b: Block) -> Option<f32> {
    brittle_age(b).map(|_| 0.98)
}

/// Java 26.4's `IceBlock` and its subclasses: ice, frosted ice and brittle
/// ice (packed and blue ice are other classes).
#[inline]
pub const fn is_ice_block(b: Block) -> bool {
    b.0 == Block::ICE.0 || super::frosted_ice::owns(b.0) || (b.0 >= BRITTLE_FIRST && b.0 < END)
}

/// `IceBlock.skipRendering`: an ice block's face against a neighbour in
/// `#face_occluding_ice_blocks` (ice, brittle ice, frosted ice) is hidden;
/// otherwise `HalfTransparentBlock`'s same-block rule applies (the mesher's
/// own check).
#[inline]
pub fn ice_face_hidden(b: Block, n: Block) -> bool {
    is_ice_block(b)
        && crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::FaceOccludingIceBlocks, n)
            .unwrap_or(is_ice_block(n))
}

/// `#triggers_ambient_ice_block_sounds` (ice), or a pack's change to it.
pub fn triggers_ice_sounds(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block};
    block(BlockTag::TriggersAmbientIceBlockSounds, b).unwrap_or(b == Block::ICE)
}

/// `#triggers_ambient_ice_crystal_sounds` (packed ice), or a pack's change.
pub fn triggers_crystal_sounds(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block};
    block(BlockTag::TriggersAmbientIceCrystalSounds, b).unwrap_or(b == super::gadgets::PACKED_ICE)
}

/// Default states for the creative palette.
pub fn palette_ids() -> impl Iterator<Item = u16> {
    [ICICLE.0, ICE_CRYSTAL.0, BRITTLE_ICE.0].into_iter()
}

/// The ice crystal placed against the clicked face `face` (outward normal)
/// at `at` (`AbstractCrystalClusterBlock.getStateForPlacement`; the item
/// places only where it can survive). `None` where it can't.
pub fn placed_crystal(at: IVec3, face: IVec3, get: impl Fn(IVec3) -> Block) -> Option<Block> {
    let wet = get(at) == Block::WATER;
    let b = crystal_facing(face, wet)?;
    crystal_supported(b, get(at - face)).unwrap_or(false).then_some(b)
}

/// The state a held icicle or ice crystal places (`Some(None)`: nowhere
/// fits); `None` for other blocks.
pub fn placed(
    raw: Block,
    ctx: &crate::session::placement::PlaceContext,
    get: impl Fn(IVec3) -> Option<Block>,
) -> Option<Option<Block>> {
    let block = |p: IVec3| get(p).unwrap_or(Block::AIR);
    if raw == ICICLE {
        return Some(super::speleothem::placed_icicle(ctx.at, ctx.look.y > 0.0, ctx.sneaking, block));
    }
    if raw == ICE_CRYSTAL {
        return Some(placed_crystal(ctx.at, ctx.face, block));
    }
    None
}

/// `SpeleothemBlock.canSurvive` for an icicle standing up: a sturdy face
/// or an upward icicle under it (`None` for other blocks).
pub fn icicle_stands(b: Block, below: Block) -> Option<bool> {
    let s = icicle_of(b.canonical())?;
    Some(s.down || stands_on(below, false))
}

/// The same for a hanging icicle and the block above it.
pub fn icicle_hangs(b: Block, above: Block) -> Option<bool> {
    let s = icicle_of(b.canonical())?;
    s.down.then(|| stands_on(above, true))
}

fn stands_on(behind: Block, down: bool) -> bool {
    let face = if down { IVec3::NEG_Y } else { IVec3::Y };
    super::mount_states::face_sturdy(behind, face) || icicle_of(behind.canonical()).is_some_and(|i| i.down == down)
}

#[cfg(test)]
mod tests;
