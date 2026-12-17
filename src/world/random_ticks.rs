//! Which cells of a chunk random ticks can change. Each tick picks three
//! cells in every section near a player, thousands in all, and nearly all
//! of them hold stone, air or another block without a random tick. A chunk
//! keeps a coarse map of the rest, so most picks end before they reach the
//! chunk's blocks.

use super::block::Block;
use super::chunk::{CHUNK_SIZE, CHUNK_VOLUME, ChunkData};
use super::growth::ticks_randomly;

/// One bit per 4³ cells of a 16³ section.
type Section = u64;

/// What a chunk's random ticks have to look at.
#[derive(Debug, Default, PartialEq)]
pub(super) enum Ticking {
    /// Not worked out yet.
    #[default]
    Unknown,
    /// One block throughout and it doesn't tick, so the chunk makes no picks.
    Still,
    /// Nothing ticks, but every section makes its picks.
    Picks,
    /// The places that may hold a ticking block, by [`section_of`].
    Cells(Box<[Section; 8]>),
}

/// Which of a chunk's eight 16³ sections holds a local cell, in the order
/// [`super::World::tick_random_rules`] walks them.
pub(super) fn section_of(x: usize, y: usize, z: usize) -> usize {
    (y >> 4) << 2 | (z >> 4) << 1 | x >> 4
}

/// The bit of a local cell in its section's map.
fn place_of(x: usize, y: usize, z: usize) -> Section {
    1 << ((y & 12) << 2 | z & 12 | x >> 2 & 3)
}

/// Java's `LevelChunkSection.isRandomlyTickingBlocks`, for a chunk of one block.
fn uniform_ticks(b: Block) -> bool {
    b.is_lava() || b.fire_age().is_some() || super::copper::ages(b) || super::copper_golem_statue::ages(b)
}

impl Ticking {
    /// Works a chunk's map out. This reads every block, unless the chunk
    /// names the few kinds it holds.
    pub fn of(data: &ChunkData) -> Self {
        fn scan<T: Copy>(cells: &[T; CHUNK_VOLUME], ticks: impl Fn(T) -> bool) -> Ticking {
            let mut map = [0; 8];
            for (i, four) in cells.as_chunks::<4>().0.iter().enumerate() {
                if four.iter().fold(false, |any, &c| any | ticks(c)) {
                    let (x, y, z) =
                        (i * 4 % CHUNK_SIZE, i * 4 / (CHUNK_SIZE * CHUNK_SIZE), i * 4 / CHUNK_SIZE % CHUNK_SIZE);
                    map[section_of(x, y, z)] |= place_of(x, y, z);
                }
            }
            if map == [0; 8] { Ticking::Picks } else { Ticking::Cells(Box::new(map)) }
        }
        let table =
            |block: &dyn Fn(u8) -> Block| -> [bool; 256] { std::array::from_fn(|i| ticks_randomly(block(i as u8))) };
        match data {
            ChunkData::Uniform(b) if !uniform_ticks(*b) => Self::Still,
            ChunkData::Uniform(_) => Self::Cells(Box::new([Section::MAX; 8])),
            ChunkData::Bytes(cells) => {
                let ticks = table(&|i| Block(u16::from(i)));
                scan(cells, |c| ticks[usize::from(c)])
            }
            ChunkData::Paletted { palette, len, .. }
                if !palette[..usize::from(*len)].iter().any(|&b| ticks_randomly(b)) =>
            {
                Self::Picks
            }
            ChunkData::Paletted { indices, palette, .. } => {
                let ticks = table(&|i| palette[usize::from(i)]);
                scan(indices, |c| ticks[usize::from(c)])
            }
            ChunkData::Dense(cells) => scan(cells, ticks_randomly),
        }
    }

    /// Follows an edit: `block` was put at a local cell. A place losing its
    /// last ticking block stays marked, which only costs a look.
    pub fn placed(&mut self, x: usize, y: usize, z: usize, block: Block) {
        match self {
            Self::Unknown => {}
            // The chunk may not be one block any more.
            Self::Still => *self = Self::Unknown,
            Self::Picks | Self::Cells(_) if !ticks_randomly(block) => {}
            Self::Picks => {
                let mut map = [0; 8];
                map[section_of(x, y, z)] = place_of(x, y, z);
                *self = Self::Cells(Box::new(map));
            }
            Self::Cells(map) => map[section_of(x, y, z)] |= place_of(x, y, z),
        }
    }

    /// The places of one section that may hold a ticking block.
    pub fn section(&self, section: usize) -> Section {
        match self {
            Self::Unknown => Section::MAX,
            Self::Still | Self::Picks => 0,
            Self::Cells(map) => map[section],
        }
    }
}

/// Whether a section's map marks a local cell.
pub(super) fn marked(section: Section, x: usize, y: usize, z: usize) -> bool {
    section & place_of(x, y, z) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::chunk::index;

    /// Every storage kind marks the place of a ticking block, whether the
    /// chunk is read with it or it is placed later.
    #[test]
    fn each_storage_marks_the_places_of_ticking_blocks() {
        let (plain, high) = (Block::STONE, Block(u16::MAX >> 2));
        assert!(!ticks_randomly(plain) && !ticks_randomly(high) && ticks_randomly(Block::GRASS));
        for fill in [plain, high] {
            for (x, y, z, section, place) in [
                (0, 0, 0, 0, 0),
                (31, 0, 0, 1, 3),
                (3, 15, 16, 2, 3 * 16),
                (16, 16, 15, 5, 3 * 4),
                (31, 31, 31, 7, 63),
                (9, 22, 7, 4, 16 + 4 + 2),
            ] {
                let mut map = [0; 8];
                map[section] = 1 << place;
                let expected = Ticking::Cells(Box::new(map));
                let mut data = ChunkData::Uniform(fill);
                assert_eq!(Ticking::of(&data), Ticking::Still);
                data.set(x, y, z, Block::GRASS);
                assert_eq!(Ticking::of(&data), expected, "{fill:?} at {x} {y} {z}");
                let mut dense = ChunkData::new_dense(fill);
                assert_eq!(Ticking::of(&ChunkData::Dense(dense.clone())), Ticking::Picks);
                dense[index(x, y, z)] = Block::GRASS;
                assert_eq!(Ticking::of(&ChunkData::Dense(dense)), expected);

                let mut edited = Ticking::Picks;
                edited.placed(5, 5, 5, fill);
                assert_eq!(edited, Ticking::Picks);
                edited.placed(x, y, z, Block::GRASS);
                edited.placed(x, y, z, fill);
                assert_eq!(edited, expected);
                assert!(marked(edited.section(section), x, y, z) && !marked(edited.section(section), x ^ 4, y, z));
            }
        }
    }

    #[test]
    fn chunks_of_one_block_pick_only_if_it_ticks_by_itself() {
        assert_eq!(Ticking::of(&ChunkData::Uniform(Block::AIR)), Ticking::Still);
        // A solid chunk of grass never reaches the light it needs.
        assert_eq!(Ticking::of(&ChunkData::Uniform(Block::GRASS)), Ticking::Still);
        assert_eq!(Ticking::of(&ChunkData::Uniform(Block::LAVA)), Ticking::Cells(Box::new([u64::MAX; 8])));
        let mut ticking = Ticking::Still;
        ticking.placed(1, 2, 3, Block::STONE);
        assert_eq!(ticking, Ticking::Unknown);
        assert_eq!(ticking.section(3), u64::MAX);
    }
}
