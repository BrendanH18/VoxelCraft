//! v1.2 Track 8 (owner decision 3; GEN-05d): beds that keep Java 26.3's
//! `BedBlock.FACING` (the way from the foot to the head) with `PART`.
//!
//! The game's original 32 bed states (each colour's foot and head: red
//! 98 and 99, the others 592–623) keep no facing: the game finds the
//! other half beside them and draws them facing it, as it has since
//! v1.0's R6b, so saved beds load and look as before. Beds placed from
//! now on, and generation 9's igloo bed, take one of 128 states with the
//! facing stored, `FIRST + colour * 8 + facing * 2 + head` (facing in
//! [`Facing::ALL`] order), states 31473–31600 from Track 8's reservation.
//!
//! Java's `BedBlock` also has `occupied`; the game keeps who sleeps where
//! with the sleepers (`app::bed`), so that property needs no state.
//! Every facing state answers as its colour's original half for its item,
//! drops, sounds and rules ([`Block::alias`]).

use super::block::{Block, Facing};
use crate::color::DyeColor;

pub const FIRST: u16 = 31473;
pub const LAST: u16 = FIRST + 16 * 8 - 1;
const _: () = assert!(LAST == 31600);

/// The half (`head` or foot) of a `colour` bed whose head lies `facing`
/// of its foot.
pub const fn bed(colour: DyeColor, head: bool, facing: Facing) -> Block {
    Block(FIRST + colour as u16 * 8 + facing as u16 * 2 + head as u16)
}

/// One of the facing states.
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// A facing state's colour, half and facing.
pub const fn decode(b: Block) -> Option<(DyeColor, bool, Facing)> {
    if !owns(b.0) {
        return None;
    }
    let i = b.0 - FIRST;
    Some((DyeColor::ALL[(i / 8) as usize], i % 2 == 1, Facing::ALL[((i % 8) / 2) as usize]))
}

/// The original (facing-less) half a facing state answers as.
pub const fn original(id: u16) -> Option<Block> {
    match decode(Block(id)) {
        Some((colour, head, _)) => Some(Block::colored_bed(colour, head)),
        None => None,
    }
}

/// The stored facing of a bed half (`None` for the original states,
/// whose facing is found from their other half).
pub const fn facing(b: Block) -> Option<Facing> {
    match decode(b) {
        Some((_, _, f)) => Some(f),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_half_and_facing_has_its_own_state() {
        let mut seen = std::collections::HashSet::new();
        for colour in DyeColor::ALL {
            for head in [false, true] {
                for f in Facing::ALL {
                    let b = bed(colour, head, f);
                    assert!(seen.insert(b));
                    assert_eq!(decode(b), Some((colour, head, f)));
                    assert_eq!(original(b.0), Some(Block::colored_bed(colour, head)));
                    assert_eq!(b.bed_color(), Some(colour));
                    assert_eq!(b.is_bed_head(), head);
                    assert!(b.is_bed());
                }
            }
        }
        assert_eq!(seen.len(), 128);
        assert!(seen.iter().all(|b| owns(b.0)));
        assert_eq!(facing(Block::BED_FOOT), None);
    }
}
