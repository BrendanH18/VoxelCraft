//! v1.0 second gap round R6b: block states for the model properties Java
//! keeps and the game didn't (states 14198-14210 of R6's reservation,
//! 14198-14213).
//!
//! - **Anvils' four facings** (`AnvilBlock.FACING`). The game's anvils
//!   215-220 (plain, chipped, damaged; each along z, then along x) are
//!   Java's `facing=south` and `facing=east`; 14198-14203 add `north` and
//!   `west` (plain, then chipped, then damaged, north before west). A
//!   north- or west-facing anvil answers every property question as the
//!   south or east one beside it (same shape, drops, wear), and only its
//!   model turns its top texture the other way.
//! - **Brewing stands' bottles** (`BrewingStandBlock.HAS_BOTTLE`):
//!   14204-14210 are the stand with bottles `bits` 1-7 (bit `i` for
//!   `has_bottle_i`); the stand 188 is the one with none, so a stand from
//!   a save older than these states shows its arms empty until its next
//!   tick sets them from its contents
//!   (`BrewingStandBlockEntity.serverTick`).
//!
//! v1.0 second gap round R6c: **dripleaves' facings**
//! (`BigDripleafStemBlock.FACING`, `SmallDripleafBlock.FACING`). The
//! game's stem (1951), small dripleaf halves (1952 lower, 1953 upper) and
//! their wet partners are Java's `facing=north`; the other three facings
//! (east, south, west, in that order) are new states, each with its wet
//! partner: dry stems 14211-14213 (the rest of R6's reservation), wet stems
//! 14302-14304 and small dripleaves 14305-14316
//! (`14305 + wet * 6 + upper * 3 + facing`). Each answers every property
//! question as the north state of its half and water, so only the model
//! (and the stem's outline) turns. A save from before these states keeps
//! its dripleaves facing north.
use super::block::{Block, Facing};

pub const FIRST: u16 = 14198;
/// The anvils facing north (even) and west (odd), plain, chipped, damaged.
pub const ANVIL_FIRST: u16 = FIRST;
pub const ANVIL_LAST: u16 = FIRST + 5;
/// Brewing stands with bottles 1-7.
pub const BREWING_FIRST: u16 = FIRST + 6;
pub const BREWING_LAST: u16 = BREWING_FIRST + 6;
pub const LAST: u16 = BREWING_LAST;
const _: () = assert!(LAST < STEM_DRY, "R6's reservation is 14198-14213");

/// R6c: dry big dripleaf stems facing east, south and west.
pub const STEM_DRY: u16 = 14211;
/// R6c: wet big dripleaf stems facing east, south and west.
pub const STEM_WET: u16 = 14302;
/// R6c: small dripleaves, `SMALL_FIRST + wet * 6 + upper * 3 + facing`
/// (east, south, west).
pub const SMALL_FIRST: u16 = 14305;
pub const SMALL_LAST: u16 = SMALL_FIRST + 11;
const _: () = assert!(STEM_DRY + 2 == 14213, "R6's reservation ends at 14213");
const _: () = assert!(STEM_WET == 14302 && SMALL_LAST <= 14317, "R6c's reservation is 14302-14317");

/// The north states (Java's default) of a stem and of each small dripleaf
/// half, dry and wet.
const STEM_NORTH: u16 = 1951;
const SMALL_NORTH: [u16; 2] = [1952, 1953];
const fn wet_partner(id: u16) -> u16 {
    match super::waterlog::family_pair(id) {
        Some((wet, false)) => wet,
        _ => panic!("dripleaves have wet partners"),
    }
}
const STEM_NORTH_WET: u16 = wet_partner(STEM_NORTH);
const SMALL_NORTH_WET: [u16; 2] = [wet_partner(SMALL_NORTH[0]), wet_partner(SMALL_NORTH[1])];

/// East, south and west: the new states' facing order.
const TURNED: [Facing; 3] = [Facing::East, Facing::South, Facing::West];
const fn turned_index(f: Facing) -> Option<u16> {
    match f {
        Facing::North => None,
        Facing::East => Some(0),
        Facing::South => Some(1),
        Facing::West => Some(2),
    }
}

/// Whether `id` is one of R6c's dripleaf states.
#[inline]
pub const fn owns_dripleaf(id: u16) -> bool {
    (id >= STEM_DRY && id <= STEM_DRY + 2) || (id >= STEM_WET && id <= SMALL_LAST)
}

/// The game's anvils, plain, chipped and damaged, along z (Java's south).
const ANVIL_SOUTH: [u16; 3] = [215, 217, 219];

#[inline]
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

/// The state whose properties `id` shares: the south- or east-facing anvil
/// of its wear, or the stand without bottles.
pub const fn alias(id: u16) -> Option<u16> {
    if id >= ANVIL_FIRST && id <= ANVIL_LAST {
        let i = id - ANVIL_FIRST;
        // North shares the south anvil's shape (along z), west the east's.
        Some(ANVIL_SOUTH[(i / 2) as usize] + i % 2)
    } else if id >= BREWING_FIRST && id <= BREWING_LAST {
        Some(Block::BREWING_STAND.0)
    } else if let Some((_, wet)) = stem_of(Block(id)) {
        // R6c: a turned stem or small dripleaf answers as the north one of
        // its half and water.
        if owns_dripleaf(id) { Some(if wet { STEM_NORTH_WET } else { STEM_NORTH }) } else { None }
    } else if let Some((_, upper, wet)) = small_dripleaf_of(Block(id)) {
        let h = upper as usize;
        if owns_dripleaf(id) { Some(if wet { SMALL_NORTH_WET[h] } else { SMALL_NORTH[h] }) } else { None }
    } else {
        None
    }
}

/// R6c: the big dripleaf stem facing `facing`, dry or holding water.
pub const fn dripleaf_stem(facing: Facing, wet: bool) -> Block {
    Block(match turned_index(facing) {
        None if wet => STEM_NORTH_WET,
        None => STEM_NORTH,
        Some(i) => (if wet { STEM_WET } else { STEM_DRY }) + i,
    })
}

/// R6c: `(facing, wet)` of any big dripleaf stem.
pub const fn stem_of(b: Block) -> Option<(Facing, bool)> {
    match b.0 {
        STEM_NORTH => Some((Facing::North, false)),
        id if id == STEM_NORTH_WET => Some((Facing::North, true)),
        id if id >= STEM_DRY && id <= STEM_DRY + 2 => Some((TURNED[(id - STEM_DRY) as usize], false)),
        id if id >= STEM_WET && id <= STEM_WET + 2 => Some((TURNED[(id - STEM_WET) as usize], true)),
        _ => None,
    }
}

/// R6c: the small dripleaf half facing `facing`, dry or holding water.
pub const fn small_dripleaf(facing: Facing, upper: bool, wet: bool) -> Block {
    let h = upper as usize;
    Block(match turned_index(facing) {
        None if wet => SMALL_NORTH_WET[h],
        None => SMALL_NORTH[h],
        Some(i) => SMALL_FIRST + wet as u16 * 6 + upper as u16 * 3 + i,
    })
}

/// R6c: `(facing, upper, wet)` of any small dripleaf half.
pub const fn small_dripleaf_of(b: Block) -> Option<(Facing, bool, bool)> {
    let id = b.0;
    if id == SMALL_NORTH[0] || id == SMALL_NORTH[1] {
        return Some((Facing::North, id == SMALL_NORTH[1], false));
    }
    if id == SMALL_NORTH_WET[0] || id == SMALL_NORTH_WET[1] {
        return Some((Facing::North, id == SMALL_NORTH_WET[1], true));
    }
    if id < SMALL_FIRST || id > SMALL_LAST {
        return None;
    }
    let i = id - SMALL_FIRST;
    Some((TURNED[(i % 3) as usize], (i / 3) % 2 == 1, i >= 6))
}

/// R6c: the other state of a turned dripleaf's waterlogged pair, and
/// whether `id` is the wet one (`world::waterlog::pair`).
pub const fn water_pair(id: u16) -> Option<(u16, bool)> {
    if !owns_dripleaf(id) {
        return None;
    }
    if let Some((facing, wet)) = stem_of(Block(id)) {
        return Some((dripleaf_stem(facing, !wet).0, wet));
    }
    match small_dripleaf_of(Block(id)) {
        Some((facing, upper, wet)) => Some((small_dripleaf(facing, upper, !wet).0, wet)),
        None => None,
    }
}

/// R6c: the north, dry state (1951, 1952 or 1953) of any stem or small
/// dripleaf half: the block whose rules it follows.
pub const fn dripleaf_original(b: Block) -> Option<Block> {
    if stem_of(b).is_some() {
        return Some(Block(STEM_NORTH));
    }
    match small_dripleaf_of(b) {
        Some((_, upper, _)) => Some(Block(SMALL_NORTH[upper as usize])),
        None => None,
    }
}

/// R6c: a stem or small dripleaf turned to `facing`, keeping its half and
/// water (`None` for any other block).
pub const fn dripleaf_facing(b: Block, facing: Facing) -> Option<Block> {
    if let Some((_, wet)) = stem_of(b) {
        return Some(dripleaf_stem(facing, wet));
    }
    match small_dripleaf_of(b) {
        Some((_, upper, wet)) => Some(small_dripleaf(facing, upper, wet)),
        None => None,
    }
}

/// An anvil's wear (0 plain, 1 chipped, 2 damaged) and Java's facing.
pub fn anvil(b: Block) -> Option<(u8, Facing)> {
    match b.0 {
        215..=220 => {
            let i = b.0 - 215;
            Some(((i / 2) as u8, if i.is_multiple_of(2) { Facing::South } else { Facing::East }))
        }
        ANVIL_FIRST..=ANVIL_LAST => {
            let i = b.0 - ANVIL_FIRST;
            Some(((i / 2) as u8, if i.is_multiple_of(2) { Facing::North } else { Facing::West }))
        }
        _ => None,
    }
}

/// The anvil of `wear` facing `facing` (Java's).
pub const fn anvil_block(wear: u8, facing: Facing) -> Block {
    let w = wear as u16;
    Block(match facing {
        Facing::South => 215 + w * 2,
        Facing::East => 216 + w * 2,
        Facing::North => ANVIL_FIRST + w * 2,
        Facing::West => ANVIL_FIRST + 1 + w * 2,
    })
}

/// The stand showing the bottles in `bits` (bit `i` for `has_bottle_i`).
pub const fn brewing_stand(bits: u8) -> Block {
    if bits & 7 == 0 { Block::BREWING_STAND } else { Block(BREWING_FIRST + (bits & 7) as u16 - 1) }
}

/// The bottles a brewing stand shows, or `None` for any other block.
pub fn bottles(b: Block) -> Option<u8> {
    match b.0 {
        188 => Some(0),
        BREWING_FIRST..=BREWING_LAST => Some((b.0 - BREWING_FIRST + 1) as u8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anvils_and_stands_answer_as_their_originals() {
        for wear in 0..3 {
            for facing in Facing::ALL {
                let b = anvil_block(wear, facing);
                assert_eq!(anvil(b), Some((wear, facing)), "{b:?}");
                let along_x = facing.along_x();
                assert_eq!(b.shaped(), Some(crate::world::block::Shaped::Anvil { along_x }), "{b:?}");
                assert!(b.is_anvil() && b.has_gravity());
                assert_eq!(b.base(), anvil_block(wear, Facing::South).base());
                assert_eq!(b.drop(), anvil_block(wear, Facing::South).drop());
                assert_eq!(b.info().name, anvil_block(wear, Facing::South).info().name);
                // Wear keeps the facing; a damaged anvil breaks.
                let worse = b.anvil_damaged();
                assert_eq!(worse.map(anvil), if wear < 2 { Some(Some((wear + 1, facing))) } else { None });
            }
        }
        for bits in 0..8 {
            let b = brewing_stand(bits);
            assert_eq!(bottles(b), Some(bits));
            assert!(b.is_brewing_stand());
            assert_eq!(b.base(), Block::BREWING_STAND);
            assert_eq!(b.drop(), Block::BREWING_STAND.drop());
            assert_eq!(b.shaped(), Block::BREWING_STAND.shaped());
            assert_eq!(b.info().name, Block::BREWING_STAND.info().name);
            assert_eq!(b.hardness(), Block::BREWING_STAND.hardness());
        }
        assert_eq!(bottles(Block::STONE), None);
        assert_eq!(anvil(Block::STONE), None);
    }

    /// R6c: every stem and small dripleaf half of every facing, dry and
    /// wet, reads back as built, pairs with its other water state and
    /// answers every property as the north one of its half and water.
    #[test]
    fn dripleaves_keep_their_facing_half_and_water() {
        use crate::world::overworld_blocks as ob;
        let mut ids = Vec::new();
        for facing in Facing::ALL {
            for wet in [false, true] {
                let stem = dripleaf_stem(facing, wet);
                assert_eq!(stem_of(stem), Some((facing, wet)), "{stem:?}");
                assert_eq!(small_dripleaf_of(stem), None);
                assert_eq!(dripleaf_original(stem), Some(ob::BIG_DRIPLEAF_STEM));
                assert_eq!(stem.is_waterlogged(), wet, "{stem:?}");
                assert_eq!(stem.with_water(!wet), dripleaf_stem(facing, !wet));
                let north = dripleaf_stem(Facing::North, wet);
                for (b, n) in [(stem, north)] {
                    assert_eq!(b.info().name, n.info().name);
                    assert_eq!(b.kind(), n.kind());
                    assert_eq!(b.drop(), n.drop());
                    assert_eq!(b.base(), n.base());
                    assert_eq!(b.hardness(), n.hardness());
                }
                ids.push(stem.0);
                for upper in [false, true] {
                    let b = small_dripleaf(facing, upper, wet);
                    assert_eq!(small_dripleaf_of(b), Some((facing, upper, wet)), "{b:?}");
                    assert_eq!(stem_of(b), None);
                    assert_eq!(b.is_waterlogged(), wet, "{b:?}");
                    assert_eq!(b.with_water(!wet), small_dripleaf(facing, upper, !wet));
                    let n = small_dripleaf(Facing::North, upper, wet);
                    assert_eq!(
                        dripleaf_original(b),
                        Some(if upper { ob::SMALL_DRIPLEAF_TOP } else { ob::SMALL_DRIPLEAF })
                    );
                    assert_eq!(b.info().name, n.info().name);
                    assert_eq!(b.kind(), n.kind());
                    assert_eq!(b.drop(), n.drop());
                    assert_eq!(b.base(), n.base());
                    ids.push(b.0);
                }
                // Turning keeps the half and water.
                for to in Facing::ALL {
                    assert_eq!(stem.with_facing(to), dripleaf_stem(to, wet));
                    assert_eq!(small_dripleaf(facing, true, wet).with_facing(to), small_dripleaf(to, true, wet));
                }
            }
        }
        // The north states are the game's; the 18 others are R6c's ids.
        assert_eq!(dripleaf_stem(Facing::North, false), ob::BIG_DRIPLEAF_STEM);
        assert_eq!(small_dripleaf(Facing::North, false, false), ob::SMALL_DRIPLEAF);
        assert_eq!(small_dripleaf(Facing::North, true, false), ob::SMALL_DRIPLEAF_TOP);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 24);
        let new: Vec<u16> = ids.iter().copied().filter(|&id| owns_dripleaf(id)).collect();
        let expected: Vec<u16> = (14211..=14213).chain(14302..=14316).collect();
        assert_eq!(new, expected);
        assert!(!owns_dripleaf(14317) && !owns(14211));
        // Big dripleaves on dirt; small dripleaves' upper halves on any lower.
        let east = small_dripleaf(Facing::East, false, true);
        assert!(small_dripleaf(Facing::West, true, false).can_stay_on(east));
        assert!(dripleaf_stem(Facing::South, false).can_stay_on(dripleaf_stem(Facing::West, true)));
        assert!(east.can_stay_on(Block::DIRT));
    }

    /// Java's `AnvilBlock.getStateForPlacement`: facing the placer's
    /// horizontal direction turned clockwise. The game's placement passes
    /// the side toward the placer.
    #[test]
    fn anvils_face_the_placers_clockwise() {
        for toward in Facing::ALL {
            let look = toward.opposite();
            let placed = Block::ANVIL.with_facing(toward);
            assert_eq!(anvil(placed), Some((0, look.clockwise())), "placed looking {look:?}");
            let chipped = Block::CHIPPED_ANVIL.with_facing(toward);
            assert_eq!(anvil(chipped), Some((1, look.clockwise())));
            // Turning an anvil keeps its wear.
            assert_eq!(anvil(placed.with_facing(Facing::South)), anvil(Block::ANVIL.with_facing(Facing::South)));
        }
    }
}
