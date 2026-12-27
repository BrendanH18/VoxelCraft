//! v1.14 Track 3: the blocks that hurt whatever touches them, and the
//! blocks that smother whoever's head is in them. Players (`simulation`'s
//! `player_environment`), mobs (`entity::mob`'s tick), armor stands and
//! items all ask here, so a block hurts everything the same way (Java
//! 26.4.1).
//!
//! | Block | Java | Damage |
//! | --- | --- | --- |
//! | cactus | `CactusBlock.entityInside` | 1 `cactus`, any entity |
//! | sweet berry bush, not a seedling | `SweetBerryBushBlock.entityInside` | 1 `sweet_berry_bush`, the living while they move |
//! | lit campfire | `CampfireBlock.entityInside` | 1 `campfire`, 2 on soul fire, the living |
//! | magma block | `MagmaBlock.stepOn` | 1 `hot_floor`, the living that don't step carefully |
//! | a suffocating block | `Entity.isInWall` | 1 `in_wall`, the living |
//!
//! Every state's class is found once ([`table`]), so each entity's check
//! reads only the cells its box is in.

use std::sync::OnceLock;

use glam::{DVec3, IVec3};

use super::block::{Block, STATE_CAPACITY};
use crate::physics::BlockSource;

/// Hurts any entity in its cell.
const CACTUS: u8 = 1;
/// A berry bush past its seedling.
const BERRIES: u8 = 1 << 1;
const CAMPFIRE: u8 = 1 << 2;
const SOUL_CAMPFIRE: u8 = 1 << 3;
/// `isSuffocating` true whatever the shape.
const SMOTHERS: u8 = 1 << 4;
/// The default `isSuffocating`, for a full collision box: smothers while in
/// `#causes_suffocation`.
const FULL: u8 = 1 << 5;
/// [`FULL`], and in the built-in tag.
const TAGGED: u8 = 1 << 6;
/// Smothers only while its lid is shut.
const LID: u8 = 1 << 7;

const TOUCHED: u8 = CACTUS | BERRIES | CAMPFIRE | SOUL_CAMPFIRE;

/// `Blocks`' `isSuffocating(Blocks::never)`, besides leaves, stained glass
/// and copper grates.
const NEVER: [&str; 4] = ["mangrove_roots", "glass", "tinted_glass", "moving_piston"];
/// Blocks, besides chests, whose shape isn't a full block in Java, though
/// this game stops bodies at their whole cell.
const SMALLER: [&str; 3] = ["azalea", "flowering_azalea", "chorus_flower"];
/// `isSuffocating(Blocks::always)`.
const ALWAYS: [&str; 4] = ["farmland", "soul_sand", "dirt_path", "mud"];

fn class(b: Block) -> u8 {
    use super::utilities::campfire_of;
    let id = crate::commands::blocks::state_java_id(b);
    let is = |name: &str| id == Some(name);
    let mut out = 0;
    if is("cactus") {
        out |= CACTUS;
    }
    if super::overworld_blocks::berry_age(b).is_some_and(|age| age > 0) {
        out |= BERRIES;
    }
    if let Some(c) = campfire_of(b).filter(|c| c.lit) {
        out |= if c.soul { SOUL_CAMPFIRE } else { CAMPFIRE };
    }
    let never = id.is_some_and(|n| {
        NEVER.contains(&n)
            || SMALLER.contains(&n)
            || ["_leaves", "_stained_glass", "copper_grate", "chest"].iter().any(|end| n.ends_with(end))
    });
    if super::shulker_box::owns(b.0) {
        out |= LID;
    } else if id.is_some_and(|n| ALWAYS.contains(&n)) {
        out |= SMOTHERS;
    } else if !never && b.is_solid() && crate::physics::fills_cell(b) {
        out |= FULL;
        // `#causes_suffocation` is `#blocks_motion`, which holds every block
        // of the game's own with a full collision box. A mod's glass-like
        // block doesn't smother.
        if id.is_some() || b.is_opaque() {
            out |= TAGGED;
        }
    }
    out
}

fn table() -> &'static [u8; STATE_CAPACITY] {
    static TABLE: OnceLock<Box<[u8; STATE_CAPACITY]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        crate::mods::content::seal();
        let classes: Vec<u8> = (0..STATE_CAPACITY).map(|id| class(Block(id as u16))).collect();
        classes.into_boxed_slice().try_into().expect("one class a state")
    })
}

#[inline]
fn class_of(b: Block) -> u8 {
    table()[usize::from(b.0) % STATE_CAPACITY]
}

/// Whether `b` is a cactus, of whatever age.
#[inline]
pub fn is_cactus(b: Block) -> bool {
    class_of(b) & CACTUS != 0
}

/// `BlockState.isSuffocating` of the block `b` at `cell`.
pub fn suffocating<W: BlockSource + ?Sized>(world: &W, cell: IVec3, b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    let class = class_of(b);
    if class & (SMOTHERS | FULL | LID) == 0 {
        return false;
    }
    if class & LID != 0 {
        // `ShulkerBoxBlockEntity.isClosed`: a box with its lid up has its
        // own moving box.
        let lo = cell.as_dvec3();
        let mut open = false;
        world.moving_boxes(lo, lo + DVec3::ONE, &mut |at, _, _| open |= at == cell);
        return !open;
    }
    class & SMOTHERS != 0 || block_or(BlockTag::CausesSuffocation, b, || class & TAGGED != 0)
}

/// `Entity.isInWall`: a suffocating block's collision reaches the eyes, a
/// flat box eight tenths of the body's `width` across. A chunk that isn't
/// loaded smothers nobody.
pub fn in_wall<W: BlockSource + ?Sized>(world: &W, eye: DVec3, width: f64) -> bool {
    let half = DVec3::new(f64::from(width as f32 * 0.8), 1.0e-6, f64::from(width as f32 * 0.8)) * 0.5;
    let (min, max) = (eye - half, eye + half);
    cells(min, max).any(|cell| {
        world.block(cell).is_some_and(|b| {
            b != Block::AIR && suffocating(world, cell, b) && {
                let mut met = false;
                crate::physics::cell_boxes_context(world, cell, None, |lo, hi| {
                    met |= lo.cmplt(max).all() && hi.cmpgt(min).all();
                });
                met
            }
        })
    })
}

/// The cells a box is in.
pub(super) fn cells(min: DVec3, max: DVec3) -> impl Iterator<Item = IVec3> {
    let (lo, hi) = (min.floor().as_ivec3(), max.floor().as_ivec3());
    (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec3::new(x, y, z))))
}

/// Cells checked for block and fluid effects by `Entity.checkInsideBlocks`.
pub(crate) fn inside_cells(min: DVec3, max: DVec3) -> impl Iterator<Item = IVec3> {
    let e = DVec3::splat(f64::from(1.0e-5_f32));
    cells(min + e, max - e)
}

/// What a body's box is in (`Entity.checkInsideBlocks`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Contact {
    pub cactus: bool,
    /// A berry bush that pricks whoever moves.
    pub berries: bool,
    /// `CampfireBlock.fireDamage` of the hottest lit campfire.
    pub campfire: f32,
}

/// The hazards whose cells the box `min..max` is in. Java deflates the box
/// by 1.0E-5 and sweeps it along the tick's move; this looks where the move
/// ended.
pub fn touching<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3) -> Contact {
    touching_or_met(world, min, max, &[])
}

/// [`touching`], with the blocks `met` on the way there: a player's
/// `checkInsideBlocks` walks its whole move (`Player::swept_blocks`).
pub(crate) fn touching_or_met<W: BlockSource + ?Sized>(world: &W, min: DVec3, max: DVec3, met: &[Block]) -> Contact {
    let table = table();
    let mut seen = met.iter().fold(0, |seen, b| seen | table[usize::from(b.0) % STATE_CAPACITY]);
    for cell in inside_cells(min, max) {
        if let Some(b) = world.block(cell) {
            seen |= table[usize::from(b.0) % STATE_CAPACITY];
        }
    }
    if seen & TOUCHED == 0 {
        return Contact::default();
    }
    Contact {
        cactus: seen & CACTUS != 0,
        berries: seen & BERRIES != 0,
        campfire: if seen & SOUL_CAMPFIRE != 0 {
            2.0
        } else if seen & CAMPFIRE != 0 {
            1.0
        } else {
            0.0
        },
    }
}

/// `SweetBerryBushBlock.entityInside`: the bush pricks a body that moved at
/// least this far along X or Z this tick.
pub fn pricks(moved: f64) -> bool {
    moved >= f64::from(0.003_f32)
}

/// `MagmaBlock.stepOn` for a body on the ground at `on`, its
/// `Entity.getOnPosLegacy` ([`Player::on_pos_legacy`] and the mobs' own).
///
/// [`Player::on_pos_legacy`]: crate::player::Player::on_pos_legacy
pub fn hot_floor<W: BlockSource + ?Sized>(world: &W, on: IVec3) -> bool {
    world.block(on) == Some(Block::MAGMA)
}

#[cfg(test)]
mod tests;
