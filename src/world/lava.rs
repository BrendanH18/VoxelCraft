//! v1.14 Track 3: lava's seven flowing levels, how fast it runs in each
//! dimension, and what it hardens into (`LavaFluid`, `LiquidBlock`; Java
//! 26.4.1).
//!
//! `LiquidBlock.LEVEL` 0 is a source, 1..=7 flowing lava holding `8 - level`
//! eighths and 8 falling lava. Where lava isn't fast it loses two eighths a
//! block, so only levels 2, 4 and 6 exist there: the flowing states 38..=40
//! every world saved before v1.14 holds. The Nether's lava loses one, which
//! needs the odd levels too:
//!
//! | Ids | States |
//! | --- | --- |
//! | 32700..=32703 | flowing lava of level 1, 3, 5 and 7 |

use glam::IVec3;

use super::World;
use super::block::{Block, Fluid};

pub const FIRST: u16 = 32700;
pub const LAST: u16 = 32703;
const _: () = assert!((LAST as usize) < super::block::STATE_CAPACITY);

#[inline(always)]
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// Flowing lava of Java's `level` 1..=7.
pub const fn flowing(level: u8) -> Block {
    if level.is_multiple_of(2) { Block(37 + level as u16 / 2) } else { Block(FIRST + level as u16 / 2) }
}

/// Java's level of flowing lava, 1..=7.
pub const fn level(id: u16) -> Option<u8> {
    match id {
        38..=40 => Some((id - 37) as u8 * 2),
        FIRST..=LAST => Some((id - FIRST) as u8 * 2 + 1),
        _ => None,
    }
}

/// How a fluid runs: `FlowingFluid.getDropOff`, `getSlopeFindDistance` and
/// `getTickDelay`, the last in fluid ticks of a quarter second.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Flow {
    pub drop_off: u8,
    pub slope: i32,
    pub every: u32,
}

const WATER: Flow = Flow { drop_off: 1, slope: 4, every: 1 };
/// 30 game ticks.
const LAVA: Flow = Flow { drop_off: 2, slope: 2, every: 6 };
/// The `gameplay/fast_lava` attribute (the Nether): 10 game ticks.
const FAST_LAVA: Flow = Flow { drop_off: 1, slope: 4, every: 2 };

/// The furthest [`Flow::slope`].
pub(super) const MAX_SLOPE: i32 = 4;

impl World {
    pub(super) fn flow_of(&self, fluid: Fluid) -> Flow {
        match fluid {
            Fluid::Water => WATER,
            Fluid::Lava if crate::physics::BlockSource::fast_lava(self) => FAST_LAVA,
            Fluid::Lava => LAVA,
        }
    }

    /// `LiquidBlock.shouldSpreadLiquid` for lava: what the lava `b` at `p`
    /// hardens into. Beside or under water a source becomes obsidian and
    /// flowing lava cobblestone; over soul soil and beside or under blue ice
    /// either becomes basalt. The first neighbour in Java's order that does
    /// either decides.
    pub(super) fn hardened_lava(&self, p: IVec3, b: Block) -> Option<Block> {
        // `POSSIBLE_FLOW_DIRECTIONS`, each reversed.
        const SIDES: [IVec3; 5] = [IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
        let over_soul_soil = self.get_block(p - IVec3::Y) == Some(super::nether_biome_blocks::SOUL_SOIL);
        SIDES.iter().find_map(|&o| match self.get_block(p + o)? {
            n if n.holds_water() => Some(if b == Block::LAVA { Block::OBSIDIAN } else { Block::COBBLESTONE }),
            super::overworld_blocks::BLUE_ICE if over_soul_soil => Some(Block::BASALT),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests;
