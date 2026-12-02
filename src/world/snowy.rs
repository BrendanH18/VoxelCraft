//! v1.2 Track 8 (owner decision 4): Java 26.3's `SnowyBlock.SNOWY` on
//! podzol and mycelium, beside the grass block's (which the game has kept
//! as its own state, 14, since v0.1). A snowy block is drawn as Java's
//! `grass_block_snow` model, the same for all three.
//!
//! Java sets `snowy` wherever the block above is in `#snow` (a snow
//! layer, a snow block or powder snow): when it is placed
//! (`getStateForPlacement`), when the block above changes (`updateShape`
//! from above), when grass or mycelium spreads (`SpreadingSnowyBlock`),
//! when an enderman puts one down (`updateFromNeighbourShapes`) and when
//! generation lays snow on it (`SnowAndFreezeFeature`, generation 9 here).
//!
//! States 31471 (snowy podzol) and 31472 (snowy mycelium), from Track 8's
//! reservation. Each answers as its plain block for its item, drops,
//! sounds and tool rules ([`Block::alias`]).

use super::block::Block;
use super::overworld_blocks as ob;

pub const SNOWY_PODZOL: Block = Block(31471);
pub const SNOWY_MYCELIUM: Block = Block(31472);
pub const FIRST: u16 = SNOWY_PODZOL.0;
pub const LAST: u16 = SNOWY_MYCELIUM.0;

/// One of the new snowy states.
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// The plain block a new snowy state answers as.
pub const fn original(id: u16) -> Option<Block> {
    match id {
        31471 => Some(ob::PODZOL),
        31472 => Some(ob::MYCELIUM),
        _ => None,
    }
}

/// A block with Java's `snowy` property (grass, podzol, mycelium), as
/// `(plain, snowy)`.
pub const fn snowy_of(b: Block) -> Option<(Block, bool)> {
    match b.0 {
        3 => Some((Block::GRASS, false)),
        14 => Some((Block::GRASS, true)),
        1900 => Some((ob::PODZOL, false)),
        1903 => Some((ob::MYCELIUM, false)),
        31471 => Some((ob::PODZOL, true)),
        31472 => Some((ob::MYCELIUM, true)),
        _ => None,
    }
}

/// `b` with `snowy` set as given; other blocks unchanged.
pub const fn with_snowy(b: Block, snowy: bool) -> Block {
    match snowy_of(b) {
        Some((plain, _)) if !snowy => plain,
        Some((plain, _)) => match plain.0 {
            3 => Block::SNOWY_GRASS,
            1900 => SNOWY_PODZOL,
            _ => SNOWY_MYCELIUM,
        },
        None => b,
    }
}

/// `SnowyBlock.isSnowySetting`: the block above is in `#snow`.
pub fn snow_above(above: Block) -> bool {
    above == Block::SNOW || ob::snow_layers(above).is_some() || above == super::scaffolding::POWDER_SNOW
}

impl super::World {
    /// `SnowyBlock.updateShape` from above: the block under `p`, whose
    /// block changed, takes `snowy` from it.
    pub(super) fn update_snowy_below(&mut self, p: glam::IVec3) {
        let below = p - glam::IVec3::Y;
        let (Some(b), Some(above)) = (self.get_block(below), self.get_block(p)) else { return };
        if snowy_of(b).is_none() {
            return;
        }
        let next = with_snowy(b, snow_above(above));
        if next != b {
            self.edit(below, next, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snowy_states_pair_with_their_plain_blocks() {
        for plain in [Block::GRASS, ob::PODZOL, ob::MYCELIUM] {
            let snowy = with_snowy(plain, true);
            assert_ne!(snowy, plain);
            assert_eq!(snowy_of(snowy), Some((plain, true)));
            assert_eq!(snowy_of(plain), Some((plain, false)));
            assert_eq!(with_snowy(snowy, false), plain);
            assert_eq!(with_snowy(snowy, true), snowy);
        }
        assert_eq!(with_snowy(Block::GRASS, true), Block::SNOWY_GRASS);
        assert_eq!(with_snowy(Block::STONE, true), Block::STONE);
        assert_eq!(original(SNOWY_PODZOL.0), Some(ob::PODZOL));
        assert!(snow_above(Block::SNOW) && snow_above(ob::SNOW_LAYER) && !snow_above(Block::AIR));
    }
}
