//! v0.16 Track H: Java 26.3's shared `SpeleothemBlock` rules for pointed
//! dripstone and sulfur spikes (`#speleothems`), on top of the falling
//! stalactites in `utilities::dripstone`:
//!
//! - `updateShape`: when the cell above or below a speleothem changes, its
//!   `thickness` is recomputed (`calculateSpeleothemThickness`; a merged tip
//!   stays merged while it can); this is the shared code path, so pointed
//!   dripstone follows it too;
//! - `getStateForPlacement` for sulfur spikes: the thickness against the
//!   neighbours (tips merge unless sneaking) and the cell's water;
//! - `randomTick` growth for sulfur spikes (`SulfurSpikeBlock`,
//!   `getMaxGrowthLength` 2, growing on sulfur): a hanging run of at most
//!   two whose top is under sulfur grows its free tip down, or a stalagmite
//!   up from the floor within ten blocks, with Java's 0.011377778 chance a
//!   random tick and an even split.
//!
//! In 26.3 only `PointedDripstoneBlock` overrides `fallOn` (landing on an
//! upward tip doubles the fall and adds 2.5 blocks), so sulfur spikes hurt
//! nothing that lands on them, as in Java; [`stalagmite_tip`] tells the
//! player's and the mobs' landings (v1.0 gap Track 1).
//!
//! v1.9 Track 2: Java 26.4's icicles (`IcicleBlock`) are speleothems too:
//! they grow only down (`getNaturalGrowthDirections`), from under packed ice
//! (`blockToGrowOn`), up to four long (`getMaxGrowthLength`), never merge
//! their tips (`shouldMergeTips`) and stop growing where they would melt;
//! a random tick melts an icicle below the top of its run where block
//! light is above 4, the dimension evaporates water (the Nether) or magma
//! (`#melts_icicle_above`) lies one or two below: a hanging one falls, the
//! rest break with their drops. Landing on an upward icicle tip hurts as
//! landing on a dripstone tip does (`fallOnDamage`, which 26.4 moved into
//! `SpeleothemBlock`).

use glam::IVec3;

use super::World;
use super::block::Block;
use super::gen5_blocks as g;
use super::overworld_blocks::{self as ob, Thickness};

/// `GROWTH_PROBABILITY_PER_RANDOM_TICK`.
pub const GROWTH_CHANCE: f32 = 0.011_377_778;
/// `SulfurSpikeBlock.getMaxGrowthLength`.
pub const SPIKE_MAX_GROWTH_LENGTH: i32 = 2;
/// `MAX_STALAGMITE_SEARCH_RANGE_WHEN_GROWING`.
pub const STALAGMITE_SEARCH: i32 = 10;

/// Which speleothem block a state belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dripstone,
    SulfurSpike,
    /// v1.9 Track 2.
    Icicle,
}

impl Kind {
    /// `getMaxGrowthLength`, for the kinds this module grows.
    pub const fn max_growth_length(self) -> i32 {
        match self {
            Kind::SulfurSpike => SPIKE_MAX_GROWTH_LENGTH,
            Kind::Icicle => super::ice_blocks::MAX_GROWTH_LENGTH,
            Kind::Dripstone => 7,
        }
    }

    /// `shouldMergeTips`: an icicle growing onto an opposite tip doesn't
    /// merge with it.
    pub const fn merges_tips(self) -> bool {
        !matches!(self, Kind::Icicle)
    }
}

/// One speleothem state: its block, `vertical_direction` (down or up),
/// `thickness` and `waterlogged`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speleothem {
    pub kind: Kind,
    pub down: bool,
    pub thickness: Thickness,
    pub wet: bool,
}

/// The speleothem `b` is, if any (`#speleothems`).
pub fn of(b: Block) -> Option<Speleothem> {
    if let Some((down, thickness, wet)) = g::spike_of(b) {
        return Some(Speleothem { kind: Kind::SulfurSpike, down, thickness, wet });
    }
    if let Some(i) = super::ice_blocks::icicle_of(b) {
        return Some(Speleothem { kind: Kind::Icicle, down: i.down, thickness: i.thickness, wet: i.wet });
    }
    let (down, thickness) = ob::dripstone_of(b.canonical())?;
    Some(Speleothem { kind: Kind::Dripstone, down, thickness, wet: b.is_waterlogged() })
}

/// `SpeleothemBlock.fallOnDamage`: what lands on an upward dripstone or
/// icicle tip (`tip_direction` up, `thickness` tip) falls 2.5 blocks
/// further and takes twice the damage, as `stalagmite` damage. Sulfur
/// spikes don't (`PointedDripstoneBlock` and, in 26.4, `IcicleBlock` call
/// it from `fallOn`; `SulfurSpikeBlock` doesn't), nor do merged tips.
pub fn stalagmite_tip(b: Block) -> bool {
    of(b).is_some_and(|s| s.kind != Kind::SulfurSpike && !s.down && s.thickness == Thickness::Tip)
}
/// `SpeleothemBlock.getShape`, which is its collision shape too: a column
/// centred in the cell as (width, bottom, top) in sixteenths, by thickness
/// (`SHAPE_TIP_MERGE` 6 wide and full height, `SHAPE_TIP_UP` 6 by 11,
/// `SHAPE_TIP_DOWN` 6 from 5 up, `SHAPE_FRUSTUM` 8, `SHAPE_MIDDLE` 10,
/// `SHAPE_BASE` 12). Java moves it by the block's random XZ offset
/// (`OffsetType.XZ`, up to 2/16), which the game's drawing doesn't have
/// either, so here it stays centred.
pub fn column(s: Speleothem) -> (u8, u8, u8) {
    match s.thickness {
        Thickness::TipMerge => (6, 0, 16),
        Thickness::Tip if s.down => (6, 5, 16),
        Thickness::Tip => (6, 0, 11),
        Thickness::Frustum => (8, 0, 16),
        Thickness::Middle => (10, 0, 16),
        Thickness::Base => (12, 0, 16),
    }
}

/// The distance `PointedDripstoneBlock.fallOn` adds to the fall.
pub const STALAGMITE_FALL_EXTRA: f64 = 2.5;
/// The `damageModifier` it passes.
pub const STALAGMITE_FALL_MULTIPLIER: f32 = 2.0;

/// The block of a speleothem state (an icicle not `attached`).
pub fn block(s: Speleothem) -> Block {
    match s.kind {
        Kind::SulfurSpike => g::spike(s.down, s.thickness, s.wet),
        Kind::Dripstone => ob::pointed_dripstone(s.down, s.thickness).with_water(s.wet),
        Kind::Icicle => super::ice_blocks::icicle(s.down, s.thickness, false, s.wet),
    }
}

/// `b` with a new `thickness` and its other properties kept (an icicle's
/// `attached` too: `updateShape` sets only the thickness).
pub fn reshaped(b: Block, thickness: Thickness) -> Block {
    if let Some(i) = super::ice_blocks::icicle_of(b) {
        return super::ice_blocks::icicle_block(super::ice_blocks::Icicle { thickness, ..i });
    }
    match of(b) {
        Some(s) => block(Speleothem { thickness, ..s }),
        None => b,
    }
}

/// `isSpeleothemWithDirection`: any `#speleothems` block pointing `down`.
fn with_direction(b: Block, down: bool) -> bool {
    of(b).is_some_and(|s| s.down == down)
}

/// `calculateSpeleothemThickness` for a `kind` speleothem pointing `down`
/// at a cell with `front` in its tip's direction and `behind` at its base.
pub fn thickness(kind: Kind, down: bool, merge: bool, front: Block, behind: Block) -> Thickness {
    if let Some(f) = of(front).filter(|f| f.down != down && f.kind == kind) {
        return if !merge && f.thickness != Thickness::TipMerge { Thickness::Tip } else { Thickness::TipMerge };
    }
    match of(front).filter(|f| f.down == down) {
        None => Thickness::Tip,
        Some(f) if matches!(f.thickness, Thickness::Tip | Thickness::TipMerge) => Thickness::Frustum,
        Some(_) => {
            if with_direction(behind, down) {
                Thickness::Middle
            } else {
                Thickness::Base
            }
        }
    }
}

/// `isValidSpeleothemPlacement`: a sturdy face at the base, or a
/// speleothem of the same block pointing the same way.
fn valid_placement(kind: Kind, down: bool, behind: Block) -> bool {
    let face = if down { IVec3::NEG_Y } else { IVec3::Y };
    super::mount_states::face_sturdy(behind, face)
        || of(behind).is_some_and(|b| b.kind == kind && b.down == down)
        // The engine's dripstone support also counts these.
        || kind == Kind::Dripstone && behind.is_opaque()
}

/// The state a held sulfur spike places at `at` (`getStateForPlacement`),
/// or `None` where it can't stand or hang.
pub fn placed_spike(at: IVec3, look_up: bool, sneaking: bool, get: impl Fn(IVec3) -> Block) -> Option<Block> {
    placed(Kind::SulfurSpike, at, look_up, sneaking, get)
}

/// v1.9 Track 2: the state a held icicle places: `SpeleothemBlock`'s, with
/// `attached` where it starts a run (`IcicleBlock.getStateForPlacement`:
/// `isStalactiteStartPos` or `isStalagmiteStartPos`, no icicle at its base).
pub fn placed_icicle(at: IVec3, look_up: bool, sneaking: bool, get: impl Fn(IVec3) -> Block) -> Option<Block> {
    placed(Kind::Icicle, at, look_up, sneaking, get)
}

fn placed(kind: Kind, at: IVec3, look_up: bool, sneaking: bool, get: impl Fn(IVec3) -> Block) -> Option<Block> {
    // `getNearestLookingVerticalDirection().getOpposite()`.
    let first_down = look_up;
    for down in [first_down, !first_down] {
        let behind = if down { at + IVec3::Y } else { at - IVec3::Y };
        if valid_placement(kind, down, get(behind)) {
            let front = if down { at - IVec3::Y } else { at + IVec3::Y };
            let t = thickness(kind, down, !sneaking, get(front), get(behind));
            let wet = get(at) == Block::WATER;
            return Some(match kind {
                Kind::Icicle => {
                    let attached = !of(get(behind)).is_some_and(|b| b.kind == Kind::Icicle);
                    super::ice_blocks::icicle(down, t, attached, wet)
                }
                _ => block(Speleothem { kind, down, thickness: t, wet }),
            });
        }
    }
    None
}

impl World {
    /// `SpeleothemBlock.updateShape` for the speleothems above and below a
    /// changed cell: a new thickness for those whose support is still there
    /// (unsupported ones fall or break through the plant rules).
    pub(super) fn speleothem_neighbours(&mut self, p: IVec3) {
        for (q, from_above) in [(p - IVec3::Y, true), (p + IVec3::Y, false)] {
            let Some(b) = self.get_block(q) else { continue };
            let Some(s) = of(b) else { continue };
            let (front, behind) = if s.down { (q - IVec3::Y, q + IVec3::Y) } else { (q + IVec3::Y, q - IVec3::Y) };
            // The changed cell is at the base: the support check owns it.
            let base_changed = (from_above && s.down) || (!from_above && !s.down);
            let (Some(front_block), Some(behind_block)) = (self.get_block(front), self.get_block(behind)) else {
                continue;
            };
            if base_changed && !valid_placement(s.kind, s.down, behind_block) {
                continue;
            }
            let merge = s.thickness == Thickness::TipMerge;
            let t = thickness(s.kind, s.down, merge, front_block, behind_block);
            if t != s.thickness {
                self.edit_exact(q, reshaped(b, t), true);
            }
        }
    }

    /// `SpeleothemBlock.randomTick` for a sulfur spike or an icicle:
    /// growth from the top of a hanging run under its block; an icicle
    /// melts first where it would (`IcicleBlock.randomTick`).
    pub(super) fn speleothem_random_tick(&mut self, p: IVec3, b: Block) {
        let Some(s) = of(b).filter(|s| matches!(s.kind, Kind::SulfurSpike | Kind::Icicle)) else { return };
        if s.kind == Kind::Icicle {
            let start = self.get_block(if s.down { p + IVec3::Y } else { p - IVec3::Y }).and_then(of);
            let start = !start.is_some_and(|a| a.kind == Kind::Icicle);
            if !start && self.icicle_would_melt(p) {
                let below = self.get_block(p - IVec3::Y);
                if s.down && (!matches!(s.thickness, Thickness::Tip | Thickness::TipMerge) || below == Some(Block::AIR))
                {
                    self.drop_stalactite(p);
                } else {
                    self.destroy_with_drops(p, b);
                }
                return;
            }
        }
        if !self.loot_chance(GROWTH_CHANCE) || !s.down {
            return;
        }
        // `isStalactiteStartPos`, then `canGrow` (its block above; an icicle
        // only where it wouldn't melt).
        let above = self.get_block(p + IVec3::Y);
        if above.and_then(of).is_some_and(|a| a.kind == s.kind) {
            return;
        }
        let grows_on = match s.kind {
            Kind::Icicle => crate::world::gadgets::PACKED_ICE,
            _ => g::SULFUR,
        };
        if above != Some(grows_on) || (s.kind == Kind::Icicle && self.icicle_would_melt(p)) {
            return;
        }
        // `findTip(state, level, pos, getMaxGrowthLength(), false)`: the
        // start itself, then (`findBlockVertical`, steps 1 to length - 1)
        // down the run: the tip test (any `#speleothems` tip) comes before
        // the path test (this block, pointing down).
        let mut tip = (s.thickness == Thickness::Tip).then_some(p);
        let mut q = p;
        for _ in 1..s.kind.max_growth_length() {
            if tip.is_some() {
                break;
            }
            q -= IVec3::Y;
            let Some(next) = self.get_block(q).and_then(of) else { break };
            if next.thickness == Thickness::Tip {
                tip = Some(q);
            } else if next.kind != s.kind || !next.down {
                break;
            }
        }
        let Some(tip) = tip else { return };
        let Some(t) = self.get_block(tip).and_then(of) else { return };
        // `isFreeHangingStalactite` and `canTipGrow`.
        if !t.down || t.wet || !self.tip_can_grow(s.kind, tip, true) {
            return;
        }
        // `getNaturalGrowthDirections`: both for sulfur spikes, down only
        // for icicles (`random.nextInt(1)`).
        if s.kind == Kind::Icicle || self.roll() & 1 == 0 {
            self.grow_speleothem(s.kind, tip, true);
        } else {
            self.grow_stalagmite_below(s.kind, tip);
        }
    }

    /// `IcicleBlock.wouldMelt`: the dimension evaporates water (Java's
    /// `WATER_EVAPORATES` attribute, the Nether's), block light above 4
    /// (`isTooBright`), or `#melts_icicle_above` (magma) one or two below
    /// (`isAboveMeltingBlock`).
    pub(crate) fn icicle_would_melt(&mut self, p: IVec3) -> bool {
        if self.generator.dimension == super::terrain::Dimension::Nether {
            return true;
        }
        self.settle_light_at(p);
        if self.block_light(p) > super::ice_blocks::MELT_ABOVE_LIGHT {
            return true;
        }
        [p - IVec3::Y, p - IVec3::Y * 2].into_iter().any(|q| self.get_block(q).is_some_and(melts_icicle_above))
    }

    /// `level.destroyBlock(pos, true)`: the block breaks with its drops and
    /// its break event, leaving its water.
    fn destroy_with_drops(&mut self, p: IVec3, b: Block) {
        if !self.set_block(p, Block::AIR) {
            return;
        }
        if self.tile_drops {
            self.spill_block(p, b);
        }
        self.post_destroyed(p, b);
        // v1.10 Track 5 (UX-02): `destroyBlock`'s level event 2001.
        self.queue_break_sound(p, b);
    }

    /// `canTipGrow`: the cell past the tip holds no fluid and is air or an
    /// unmerged sulfur tip pointing back.
    fn tip_can_grow(&self, kind: Kind, tip: IVec3, down: bool) -> bool {
        let next = if down { tip - IVec3::Y } else { tip + IVec3::Y };
        let Some(b) = self.get_block(next) else { return false };
        if b.is_fluid() || b.is_waterlogged() {
            return false;
        }
        b == Block::AIR || unmerged_tip(kind, b, !down)
    }

    /// `grow(level, from, direction)`: a new tip past `from`, or merged tips
    /// where an opposite tip waits.
    fn grow_speleothem(&mut self, kind: Kind, from: IVec3, down: bool) {
        let target = if down { from - IVec3::Y } else { from + IVec3::Y };
        let Some(existing) = self.get_block(target) else { return };
        if unmerged_tip(kind, existing, !down) && kind.merges_tips() {
            // `createMergedTips`.
            let (stalactite, stalagmite) = if down { (target + IVec3::Y, target) } else { (target, target - IVec3::Y) };
            let wet = |w: &World, p: IVec3| w.get_block(p).is_some_and(Block::holds_water);
            let (a, b) = (wet(self, stalactite), wet(self, stalagmite));
            self.edit_exact(
                stalactite,
                block(Speleothem { kind, down: true, thickness: Thickness::TipMerge, wet: a }),
                true,
            );
            self.edit_exact(
                stalagmite,
                block(Speleothem { kind, down: false, thickness: Thickness::TipMerge, wet: b }),
                true,
            );
        } else if existing == Block::AIR || existing.is_water() {
            // `getFluidState(pos).is(Fluids.WATER)`: a source.
            let wet = existing == Block::WATER;
            self.edit_exact(target, block(Speleothem { kind, down, thickness: Thickness::Tip, wet }), true);
        }
    }

    /// `growStalagmiteBelow`: the first floor within ten blocks under the
    /// tip grows a stalagmite (or an upward tip there grows on).
    fn grow_stalagmite_below(&mut self, kind: Kind, above: IVec3) {
        let mut p = above;
        for _ in 0..STALAGMITE_SEARCH {
            p -= IVec3::Y;
            let Some(b) = self.get_block(p) else { return };
            if b.is_fluid() || b.is_waterlogged() {
                return;
            }
            if unmerged_tip(kind, b, false) && self.tip_can_grow(kind, p, false) {
                self.grow_speleothem(kind, p, false);
                return;
            }
            let below = self.get_block(p - IVec3::Y);
            if below.is_some_and(|under| valid_placement(kind, false, under)) && !below.is_some_and(Block::holds_water)
            {
                self.grow_speleothem(kind, p - IVec3::Y, false);
                return;
            }
            // `canDripThrough`: a solid block ends the search.
            if b != Block::AIR && b.is_solid() {
                return;
            }
        }
    }
}

/// `isUnmergedTipWithDirection`: an unmerged tip of `kind` pointing `down`.
fn unmerged_tip(kind: Kind, b: Block, down: bool) -> bool {
    of(b).is_some_and(|s| s.kind == kind && s.down == down && s.thickness == Thickness::Tip)
}

/// `#melts_icicle_above` (magma blocks; a pack may change it).
pub fn melts_icicle_above(b: Block) -> bool {
    use crate::datapack::game_tags::{self, BlockTag};
    game_tags::block(BlockTag::MeltsIcicleAbove, b).unwrap_or(b == Block::MAGMA)
}

#[cfg(test)]
mod tests;
