use super::*;
use crate::item::Item;

const FAMILIES: [Block; 3] = [LEAF_LITTER, WILDFLOWERS, PINK_PETALS];

#[test]
fn every_facing_and_amount_has_one_state_and_the_old_ones_keep_theirs() {
    let mut seen = std::collections::HashSet::new();
    for family in FAMILIES {
        for facing in FACINGS {
            for amount in 1..=MAX {
                let b = block(family, facing, amount);
                assert_eq!(state(b), Some(Petals { family, facing, amount }), "{b:?}");
                assert!(seen.insert(b), "{b:?} twice");
                assert_eq!((b.base(), b.name()), (family, family.name()), "{b:?}");
                assert_eq!(b.with_facing(Facing::West), block(family, Facing::West, amount));
                assert_eq!((b.is_solid(), b.is_replaceable()), (family.is_solid(), family.is_replaceable()), "{b:?}");
            }
        }
    }
    assert_eq!(seen.len(), 48);
    for i in 0..4 {
        assert_eq!(block(LEAF_LITTER, Facing::North, i + 1), Block(LEAF_LITTER.0 + u16::from(i)));
        assert_eq!(block(WILDFLOWERS, Facing::North, i + 1), Block(WILDFLOWERS.0 + u16::from(i)));
    }
    // What generation places, and every world has: the full bed.
    assert_eq!(state(PINK_PETALS), Some(Petals { family: PINK_PETALS, facing: Facing::North, amount: 4 }));
    assert_eq!(state(Block::GRASS), None);
    // A command that names no properties means one flower.
    let typed = crate::agent::Command::parse("setblock 1 2 3 pink_petals").unwrap();
    let one = block(PINK_PETALS, Facing::North, 1);
    assert!(matches!(typed, crate::agent::Command::SetBlock(_, b) if b == one));
}

/// `SegmentableBlock.getShapeCalculator`: `box(0, 0, 0, 8, h, 8)` turned for
/// each segment, and a single box around two of them.
#[test]
fn the_outline_covers_the_quadrants_the_segments_stand_in() {
    let flat = |family, facing, amount| {
        let b = outline(block(family, facing, amount)).unwrap();
        let [one] = b.as_slice() else { panic!("one box") };
        (one.min, one.max)
    };
    assert_eq!(flat(PINK_PETALS, Facing::North, 1), ([0, 0, 0], [8, 3, 8]));
    assert_eq!(flat(PINK_PETALS, Facing::South, 1), ([8, 0, 8], [16, 3, 16]));
    assert_eq!(flat(WILDFLOWERS, Facing::East, 2), ([0, 0, 0], [16, 3, 8]));
    assert_eq!(flat(LEAF_LITTER, Facing::West, 4), ([0, 0, 0], [16, 1, 16]));
}

#[test]
fn segments_add_to_their_own_kind_until_the_bed_is_full() {
    let two = block(WILDFLOWERS, Facing::East, 2);
    assert!(stacks(WILDFLOWERS, two, false));
    assert!(!stacks(WILDFLOWERS, two, true), "holding sneak starts a new bed");
    assert!(!stacks(PINK_PETALS, two, false));
    assert!(!stacks(PINK_PETALS, PINK_PETALS, false), "four is full");
    // A segment keeps the bed's facing; a new bed faces the player.
    assert_eq!(placed(WILDFLOWERS, two, Facing::South), Some(block(WILDFLOWERS, Facing::East, 3)));
    assert_eq!(placed(PINK_PETALS, Block::AIR, Facing::South), Some(block(PINK_PETALS, Facing::South, 1)));
    assert_eq!(placed(Block::STONE, Block::AIR, Facing::South), None);
}

#[test]
fn flowers_need_soil_and_litter_a_full_top() {
    assert_eq!(may_place_on(PINK_PETALS, Block::GRASS), Some(true));
    assert_eq!(may_place_on(PINK_PETALS, Block::STONE), Some(false));
    assert_eq!(may_place_on(LEAF_LITTER, Block::STONE), Some(true));
    assert_eq!(may_place_on(LEAF_LITTER, Block::slab_of(Block::STONE).unwrap()), Some(false));
    assert_eq!(may_place_on(Block::STONE, Block::STONE), None);
    assert_eq!(Item::from_block(PINK_PETALS).places(), Some(PINK_PETALS));
}

/// `FlowerBedBlock` is a `BonemealableBlock`, which sheds particles; leaf
/// litter isn't one.
#[test]
fn a_flower_bed_sheds_particles_for_bone_meal() {
    use crate::world::growth::{BoneMealKind, bone_meal_kind};
    for facing in FACINGS {
        for amount in 1..=MAX {
            for family in [PINK_PETALS, WILDFLOWERS] {
                assert_eq!(bone_meal_kind(block(family, facing, amount)), Some(BoneMealKind::Grower));
            }
            assert_eq!(bone_meal_kind(block(LEAF_LITTER, facing, amount)), None);
        }
    }
}
