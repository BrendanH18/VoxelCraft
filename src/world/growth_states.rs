//! v1.14 Track 2: the block states Java's leaves, cacti and bamboo need
//! beyond the ones the game already had, from the row 32612–32699.
//!
//! | Ids | State |
//! |---|---|
//! | 32612..=32667 | leaves: `32612 + species * 4 + cut_off * 2 + wet`, species in [`LEAVES`] order |
//! | 32676..=32690 | cactus of age 1 to 15 |
//! | 32691..=32696 | bamboo with `stage=1`: `32691 + age * 3 + leaves` |
//!
//! Leaves have three kinds here ([`Leaf`]). The plain states every world
//! already holds are *natural*: they came from generation or from a tree, and
//! nothing says they are far from a log. *Persistent* leaves were placed by a
//! player (Java's `persistent=true`) and never decay. *Cut off* leaves are
//! Java's `distance=7` without `persistent`: the next random tick takes them.
//!
//! Every state here looks, sounds, drops and burns as the state it stands for
//! ([`canonical`]), so only the rules that care ask for the difference.

use super::block::Block;

pub const FIRST: u16 = 32612;
/// The first aged cactus state (`CACTUS_FIRST + age - 1`).
pub const CACTUS_FIRST: u16 = 32676;
/// The first `stage=1` bamboo state.
pub const BAMBOO_FIRST: u16 = 32691;
/// One past the last state of this module.
pub const END: u16 = BAMBOO_FIRST + 6;

/// The dry natural leaves of every kind. Saved states depend on the order:
/// append only (two more fit).
pub const LEAVES: [u16; 14] = [
    7,     // oak
    23,    // spruce
    73,    // birch
    74,    // jungle
    75,    // acacia
    1942,  // azalea
    1943,  // flowering azalea
    2010,  // dark oak
    2011,  // mangrove
    2012,  // cherry
    2013,  // pale oak
    19597, // orange poplar
    19598, // red poplar
    19599, // yellow poplar
];
const LEAVES_END: u16 = FIRST + LEAVES.len() as u16 * 4;
const _: () = assert!(LEAVES_END <= CACTUS_FIRST && END <= 32700);

/// What a leaf block knows of the logs around it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Leaf {
    /// Generated or grown, and not known to be cut off. Java's distance is
    /// worked out when something asks ([`super::leaves`]).
    Natural,
    /// `persistent=true`.
    Persistent,
    /// `persistent=false,distance=7`: decays on its next random tick.
    CutOff,
}

/// `CactusBlock.AGE`'s highest value (`AGE_15`).
pub const CACTUS_MAX_AGE: u8 = 15;

/// The registered state each state here stands for (0 for the unused ids).
static CANONICAL: [u16; (END - FIRST) as usize] = {
    let mut out = [0; (END - FIRST) as usize];
    let mut id = FIRST;
    while id < END {
        out[(id - FIRST) as usize] = if id < LEAVES_END {
            LEAVES[((id - FIRST) / 4) as usize]
        } else if id >= BAMBOO_FIRST {
            let i = id - BAMBOO_FIRST;
            super::overworld_blocks::bamboo((i / 3) as u8, (i % 3) as u8).0
        } else if id >= CACTUS_FIRST {
            Block::CACTUS.0
        } else {
            0
        };
        id += 1;
    }
    out
};

/// One of this module's states.
pub const fn owns(id: u16) -> bool {
    id >= FIRST && id < END && (id < LEAVES_END || id >= CACTUS_FIRST)
}

/// The state a state of this module answers as; the caller has checked
/// [`owns`].
#[inline]
pub const fn canonical(id: u16) -> u16 {
    CANONICAL[(id - FIRST) as usize]
}

/// The other half of a persistent or cut-off leaf's waterlogged pair.
pub const fn water_pair(id: u16) -> Option<(u16, bool)> {
    if id < FIRST || id >= LEAVES_END {
        return None;
    }
    let i = id - FIRST;
    Some((FIRST + (i ^ 1), i & 1 != 0))
}

/// A leaf block's kind; `None` for anything else.
pub fn leaf(b: Block) -> Option<Leaf> {
    if b.0 >= FIRST && b.0 < LEAVES_END {
        return Some(if (b.0 - FIRST) & 2 == 0 { Leaf::Persistent } else { Leaf::CutOff });
    }
    LEAVES.contains(&b.canonical().0).then_some(Leaf::Natural)
}

/// `b` as `kind`, of the same tree and holding the same water. Blocks that
/// aren't leaves come back unchanged.
pub fn with_leaf(b: Block, kind: Leaf) -> Block {
    let dry = b.canonical();
    let Some(species) = LEAVES.iter().position(|&l| l == dry.0) else { return b };
    let to = FIRST + species as u16 * 4;
    match kind {
        Leaf::Natural => dry,
        Leaf::Persistent => Block(to),
        Leaf::CutOff => Block(to + 2),
    }
    .with_water(b.is_waterlogged())
}

/// The cactus of `age` (at most 15); age 0 is the block every world has.
pub const fn cactus(age: u8) -> Block {
    match age {
        0 => Block::CACTUS,
        a => Block(CACTUS_FIRST + if a > CACTUS_MAX_AGE { CACTUS_MAX_AGE } else { a } as u16 - 1),
    }
}

/// A cactus block's age; `None` for anything else.
pub const fn cactus_age(b: Block) -> Option<u8> {
    match b.0 {
        id if id == Block::CACTUS.0 => Some(0),
        id if id >= CACTUS_FIRST && id < BAMBOO_FIRST => Some((id - CACTUS_FIRST + 1) as u8),
        _ => None,
    }
}

/// A bamboo stalk's Java `age` (0 thin, 1 thick), `leaves` (0 none, 1 small,
/// 2 large) and `stage` (1: this stalk has stopped growing).
pub const fn bamboo(b: Block) -> Option<(u8, u8, u8)> {
    if b.0 >= BAMBOO_FIRST && b.0 < END {
        let i = b.0 - BAMBOO_FIRST;
        return Some(((i / 3) as u8, (i % 3) as u8, 1));
    }
    match super::overworld_blocks::bamboo_stalk(b) {
        Some((age, leaves)) => Some((age, leaves, 0)),
        None => None,
    }
}

/// The bamboo stalk of these properties ([`bamboo`]).
pub const fn bamboo_state(age: u8, leaves: u8, stage: u8) -> Block {
    if stage == 0 {
        super::overworld_blocks::bamboo(age, leaves)
    } else {
        Block(BAMBOO_FIRST + age as u16 * 3 + leaves as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::super::block::Facing;
    use super::*;
    use crate::item::Item;

    /// Everything but the rules that read the difference treats a new state
    /// as the block it stands for.
    #[test]
    fn new_states_answer_as_the_blocks_they_stand_for() {
        assert_eq!((LEAVES_END, CACTUS_FIRST, BAMBOO_FIRST, END), (32668, 32676, 32691, 32697));
        let mut seen = 0;
        for id in FIRST..END {
            let b = Block(id);
            if !owns(id) {
                assert_eq!(b.name(), "unknown", "{id}");
                continue;
            }
            seen += 1;
            let plain = b.canonical();
            assert!(!owns(plain.0), "{id}");
            assert_eq!(b.name(), plain.name(), "{id}");
            assert_eq!(b.kind(), plain.kind(), "{id}");
            assert_eq!(b.base(), plain.base(), "{id}");
            assert_eq!(b.drop(), plain.drop(), "{id}");
            assert_eq!(b.hardness(), plain.hardness(), "{id}");
            assert_eq!(b.is_leaves(), plain.is_leaves(), "{id}");
            assert_eq!(b.is_solid(), plain.is_solid(), "{id}");
            assert_eq!(b.info().tex, plain.info().tex, "{id}");
            assert_eq!(b.light_opacity(), plain.with_water(b.is_waterlogged()).light_opacity(), "{id}");
            assert_eq!(crate::session::interact::picked_item(b), Item::from_block(plain.base()), "{id}");
        }
        assert_eq!(seen, 56 + 15 + 6);
    }

    /// Every answer the game reads from a block's state alone is the plain
    /// block's: how it is mined, burnt, blown up, pushed, walked on, lit,
    /// heard, drawn, joined to and tagged.
    #[test]
    fn new_states_answer_every_question_as_the_plain_ones() {
        use crate::world::{explosion, light_shape, maps, mount_states, offset, piston, shape, solid, vibration};
        use Facing::{East, North, South, West};
        use glam::IVec3;
        let tags: Vec<&str> = crate::commands::tags::builtin_names("block").collect();
        assert!(tags.len() > 200);
        for id in (FIRST..END).filter(|&id| owns(id)) {
            let b = Block(id);
            let plain = b.canonical().with_water(b.is_waterlogged());
            macro_rules! same {
                ($($ask:expr),* $(,)?) => {$(
                    let ask = $ask;
                    assert_eq!(ask(b), ask(plain), "{} of {id}", stringify!($ask));
                )*};
            }
            same!(
                Block::blast_resistance,
                Block::best_tool,
                Block::harvest_level,
                Block::is_replaceable,
                Block::fluid_replaceable,
                Block::is_targetable,
                Block::has_gravity,
                Block::is_opaque,
                Block::is_log,
                Block::is_climbable,
                Block::can_glide_through,
                Block::ignited_by_lava,
                Block::supports_fire,
                Block::waterloggable,
                Block::holds_water,
                Block::emission,
                Block::uses_shape_for_light_occlusion,
                Block::item_translucent,
                Block::height,
                Block::top_drop,
                crate::commands::blocks::state_java_id,
                crate::entity::path::pathfindable_on_land,
                crate::mining::silk_drop,
                crate::world::growth::bone_meal_kind,
                crate::world::java_fire::odds,
                crate::world::redstone_blocks::conductor,
                explosion::resistance,
                maps::block_color,
                mount_states::collision_is_full,
                mount_states::supports_rigid,
                mount_states::stands_by_support,
                offset::kind,
                offset::moves_outline,
                offset::bamboo_outline,
                piston::push_reaction,
                piston::piston_class,
                shape::is_wall_tagged,
                shape::pane_connects,
                solid::is_solid,
                vibration::occludes,
                vibration::dampens,
            );
            same!(|b| crate::entity::path::state_type(Some(b)));
            same!(|b| crate::mesh::light_class(b));
            same!(|b| format!("{:?}", shape::collision(b, |_| Block::AIR, Block::AIR)));
            for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                same!(|b| mount_states::face_sturdy(b, d), |b| mount_states::supports_center(b, d));
            }
            for f in [North, East, South, West] {
                same!(|b| shape::face_sturdy(b, f), |b| shape::wall_connects(b, f), |b| shape::pane_connects_on(b, f));
            }
            for face in 0..6 {
                same!(|b| light_shape::full_face(b, face));
            }
            for tag in &tags {
                same!(|b| crate::commands::tags::block_tagged(tag, b));
            }
        }
    }

    #[test]
    fn every_leaf_has_three_kinds_in_and_out_of_water() {
        for id in LEAVES {
            let natural = Block(id);
            assert!(natural.is_leaves(), "{id}");
            for wet in [false, true] {
                let b = natural.with_water(wet);
                assert_eq!((leaf(b), b.is_waterlogged()), (Some(Leaf::Natural), wet));
                for kind in [Leaf::Persistent, Leaf::CutOff, Leaf::Natural] {
                    let k = with_leaf(b, kind);
                    assert_eq!((leaf(k), k.is_waterlogged(), k.canonical()), (Some(kind), wet, natural));
                    assert_eq!(leaf(k.with_water(!wet)), Some(kind), "water keeps the kind");
                    assert_eq!(with_leaf(k, Leaf::Natural), b);
                }
            }
        }
        // No leaf block is missing from the list.
        for b in (0..super::super::block::STATE_CAPACITY as u16).map(Block) {
            assert_eq!(b.is_leaves(), leaf(b).is_some(), "{}", b.0);
        }
    }

    #[test]
    fn cactus_and_bamboo_states_keep_their_properties() {
        for age in 0..=CACTUS_MAX_AGE {
            assert_eq!(cactus_age(cactus(age)), Some(age));
            assert_eq!(cactus(age).canonical(), Block::CACTUS);
        }
        assert_eq!((cactus(1).0, cactus(15).0), (32676, 32690));
        for age in 0..2 {
            for leaves in 0..3 {
                for stage in 0..2 {
                    let b = bamboo_state(age, leaves, stage);
                    assert_eq!(bamboo(b), Some((age, leaves, stage)));
                    assert_eq!(super::super::overworld_blocks::bamboo_stalk(b.canonical()), Some((age, leaves)));
                }
            }
        }
    }
}
