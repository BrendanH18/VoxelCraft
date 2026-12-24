//! The blocks features change over a flat world's land, while they run.
//!
//! Features read many more blocks than they change: a blob of a basalt delta
//! looks at every block of a ball, most of which another blob has turned
//! already. So the changes lie in sections of the space a Java chunk's
//! features can reach, each made once something is in it.

use glam::{IVec2, IVec3};

use super::features::JAVA_CHUNK;
use crate::world::block::Block;
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};

/// How far the nine Java chunks a chunk's features may change lie from the
/// edge: what they read of the next ones.
const MARGIN: i32 = 8;
const ACROSS: i32 = 3 * JAVA_CHUNK + 2 * MARGIN;
const LEVELS: i32 = 8;
const CELLS: usize = (ACROSS * ACROSS * LEVELS) as usize;
const SECTIONS: usize = ((WORLD_MAX_Y - WORLD_MIN_Y) / LEVELS) as usize;
/// No block: past every state there is.
const UNSET: Block = Block(u16::MAX);

struct Section {
    blocks: Box<[Block; CELLS]>,
    /// The blocks of the step that is running, a bit each.
    fresh: Box<[u64; CELLS / 64]>,
}

impl Section {
    fn new() -> Self {
        Self {
            blocks: vec![UNSET; CELLS].into_boxed_slice().try_into().unwrap(),
            fresh: vec![0; CELLS / 64].into_boxed_slice().try_into().unwrap(),
        }
    }
}

/// The changes round one Java chunk.
pub(super) struct Overlay {
    corner: IVec3,
    sections: [Option<Section>; SECTIONS],
    /// The highest change of each block column, one under the world if none.
    tops: Box<[i16; (ACROSS * ACROSS) as usize]>,
}

impl Overlay {
    pub(super) fn new(chunk: IVec2) -> Self {
        let corner = (chunk - 1) * JAVA_CHUNK - MARGIN;
        Self {
            corner: IVec3::new(corner.x, WORLD_MIN_Y, corner.y),
            sections: [const { None }; SECTIONS],
            tops: vec![(WORLD_MIN_Y - 1) as i16; (ACROSS * ACROSS) as usize].into_boxed_slice().try_into().unwrap(),
        }
    }

    /// Its section and its place in it, if `p` is in reach.
    fn slot(&self, p: IVec3) -> Option<(usize, usize)> {
        let l = p - self.corner;
        let inside = |v: i32, n: i32| (0..n).contains(&v);
        (inside(l.x, ACROSS) && inside(l.z, ACROSS) && inside(l.y, WORLD_MAX_Y - WORLD_MIN_Y))
            .then(|| ((l.y / LEVELS) as usize, (l.x + ACROSS * (l.z + ACROSS * (l.y % LEVELS))) as usize))
    }

    /// The block `p` was changed to.
    pub(super) fn get(&self, p: IVec3) -> Option<Block> {
        let (section, i) = self.slot(p)?;
        self.sections[section].as_ref().map(|s| s.blocks[i]).filter(|&b| b != UNSET)
    }

    /// The highest change of column (`x`, `z`).
    pub(super) fn top(&self, x: i32, z: i32) -> i32 {
        self.slot(IVec3::new(x, WORLD_MIN_Y, z)).map_or(WORLD_MIN_Y - 1, |(_, i)| i32::from(self.tops[i]))
    }

    /// The section of `p` and its place there, to change it.
    fn cell(&mut self, p: IVec3) -> Option<(&mut Section, usize)> {
        let (section, i) = self.slot(p)?;
        let top = &mut self.tops[i % (ACROSS * ACROSS) as usize];
        *top = (*top).max(p.y as i16);
        Some((self.sections[section].get_or_insert_with(Section::new), i))
    }

    /// Puts what another chunk's features left at `p`: whether it is in reach.
    pub(super) fn show(&mut self, p: IVec3, b: Block) -> bool {
        let Some((section, i)) = self.cell(p) else { return false };
        section.blocks[i] = b;
        true
    }

    /// Changes `p` to `b`: whether it is the first change there since
    /// [`Overlay::settle`].
    pub(super) fn set(&mut self, p: IVec3, b: Block) -> bool {
        let Some((section, i)) = self.cell(p) else { return false };
        section.blocks[i] = b;
        let (word, bit) = (&mut section.fresh[i / 64], 1 << (i % 64));
        let first = *word & bit == 0;
        *word |= bit;
        first
    }

    /// What a step left at `p`, which the next one's changes start from.
    pub(super) fn settle(&mut self, p: IVec3) -> Option<Block> {
        let (section, i) = self.slot(p)?;
        let section = self.sections[section].as_mut()?;
        section.fresh[i / 64] &= !(1 << (i % 64));
        Some(section.blocks[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_kept_by_place_and_step() {
        let mut overlay = Overlay::new(IVec2::new(-1, 2));
        // The nine Java chunks run from (-32, 16) to (15, 63).
        let corners = [IVec3::new(-32, WORLD_MIN_Y, 16), IVec3::new(15, WORLD_MAX_Y - 1, 63)];
        for p in corners {
            assert_eq!((overlay.get(p), overlay.top(p.x, p.z)), (None, WORLD_MIN_Y - 1));
            assert!(overlay.set(p, Block::STONE) && !overlay.set(p, Block::AIR), "one first change");
            assert_eq!((overlay.get(p), overlay.top(p.x, p.z)), (Some(Block::AIR), p.y));
        }
        for p in corners {
            assert_eq!(overlay.settle(p), Some(Block::AIR));
            assert!(overlay.set(p, Block::DIRT), "the next step's first");
        }
        // Another chunk's is seen, and is no change of this one's.
        let beside = IVec3::new(-40, 0, 71);
        assert!(overlay.show(beside, Block::DIRT) && overlay.set(beside, Block::STONE));
        assert_eq!(overlay.get(beside), Some(Block::STONE));
        for out in [IVec3::new(-41, 0, 20), IVec3::new(24, 0, 20), IVec3::new(0, WORLD_MAX_Y, 20)] {
            assert!(!overlay.show(out, Block::STONE) && overlay.get(out).is_none(), "{out}");
        }
    }
}
