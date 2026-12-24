use glam::IVec2;

use super::*;
use crate::item::Item;
use crate::world::lighting::flat_test_world;
use crate::world::overworld_blocks::BAMBOO;

const P: IVec3 = IVec3::new(6, 70, 6);

fn world() -> World {
    let mut w = flat_test_world((-1..=1).flat_map(|x| (-1..=1).map(move |z| IVec2::new(x, z))), P.y - 1);
    w.set_block(P - IVec3::Y, Block::GRASS);
    w.update_block_light();
    w
}

/// Nothing but a bare thin stalk on the grass.
fn start_again(w: &mut World) {
    for y in 0..20 {
        w.edit_exact(P + IVec3::Y * y, if y == 0 { bamboo_state(0, 0, 0) } else { Block::AIR }, false);
    }
}

/// Age and leaves from the ground up.
fn column(w: &World) -> Vec<(u8, u8)> {
    (0..20).map_while(|y| w.get_block(P + IVec3::Y * y).and_then(bamboo)).map(|(a, l, _)| (a, l)).collect()
}

/// `growBamboo` and `updateShape`, stalk by stalk.
#[test]
fn bamboo_thickens_to_the_ground_and_moves_its_leaves_up() {
    let mut w = world();
    w.set_block(P, BAMBOO_SAPLING);
    w.grow_shoot(P);
    assert_eq!(column(&w), [(0, 0), (0, 1)], "the shoot is a bare stalk");
    w.grow_stalk(P + IVec3::Y, 2);
    assert_eq!(column(&w), [(0, 0), (0, 1), (0, 1)], "nothing two below the top");
    w.grow_stalk(P + IVec3::Y * 2, 3);
    // Thick over two stalks, and each thinner one below follows.
    assert_eq!(column(&w), [(1, 0), (1, 1), (1, 1), (1, 2)]);
    w.grow_stalk(P + IVec3::Y * 3, 4);
    assert_eq!(column(&w), [(1, 0), (1, 0), (1, 1), (1, 2), (1, 2)]);
    w.grow_stalk(P + IVec3::Y * 4, 5);
    assert_eq!(column(&w), [(1, 0), (1, 0), (1, 0), (1, 1), (1, 2), (1, 2)]);
    // Without its ground the whole plant comes down as bamboo.
    w.drops.clear();
    w.set_block(P - IVec3::Y, Block::AIR);
    assert!(column(&w).is_empty());
    let bamboo: u32 =
        w.drops.iter().filter(|(_, s)| s.item == Item::from_block(BAMBOO)).map(|(_, s)| s.count as u32).sum();
    assert_eq!(bamboo, 6);
}

/// `stage`: a chance in four from the twelfth stalk on, always at the
/// sixteenth, and a finished plant takes neither ticks nor bone meal.
#[test]
fn bamboo_ends_at_twelve_to_sixteen() {
    let mut heights = [0; 17];
    let mut w = world();
    for _ in 0..300 {
        start_again(&mut w);
        loop {
            let height = column(&w).len();
            let top = P + IVec3::Y * (height as i32 - 1);
            if w.get_block(top).and_then(bamboo).is_some_and(|(.., stage)| stage == 1) {
                assert!(!w.bamboo_bone_meal(P, bamboo_state(1, 0, 0)));
                heights[height] += 1;
                break;
            }
            assert!(height < 16, "the sixteenth stalk is always the last");
            w.grow_stalk(top, height as i32);
        }
    }
    assert_eq!(heights[..12], [0; 12]);
    // 1/4, 3/16, 9/64, 27/256 and the rest.
    for (height, chance) in [(12, 0.25), (13, 0.1875), (14, 0.1406), (15, 0.1055), (16, 0.3164)] {
        let expected = 300. * chance;
        assert!((f64::from(heights[height]) - expected).abs() < 40., "{height}: {} of {expected}", heights[height]);
    }
}

/// `randomTick`: one in three, in light 9 with air above.
#[test]
fn bamboo_grows_one_tick_in_three_in_the_light() {
    let mut w = world();
    let mut grown = 0;
    for _ in 0..900 {
        w.edit_exact(P + IVec3::Y, Block::AIR, false);
        w.edit_exact(P, BAMBOO_SAPLING, false);
        w.random_tick(P);
        grown += i32::from(w.get_block(P + IVec3::Y) != Some(Block::AIR));
    }
    assert!((240..=360).contains(&grown), "{grown}");
    // Under a block it waits.
    w.edit_exact(P, BAMBOO_SAPLING, false);
    w.edit_exact(P + IVec3::Y, Block::STONE, false);
    for _ in 0..50 {
        w.random_tick(P);
    }
    assert_eq!(w.get_block(P), Some(BAMBOO_SAPLING));
}

/// `performBonemeal`: one or two stalks from anywhere on the plant, and not
/// under a block.
#[test]
fn bone_meal_adds_one_or_two_stalks() {
    let mut w = world();
    let mut added = [0; 3];
    for _ in 0..100 {
        for y in 0..20 {
            w.edit_exact(P + IVec3::Y * y, if y < 3 { bamboo_state(0, 0, 0) } else { Block::AIR }, false);
        }
        assert!(w.apply_bone_meal(P));
        added[column(&w).len() - 3] += 1;
    }
    assert!(added[0] == 0 && added[1] > 25 && added[2] > 25, "{added:?}");
    for y in 0..20 {
        w.edit_exact(P + IVec3::Y * y, if y < 3 { bamboo_state(0, 0, 0) } else { Block::STONE }, false);
    }
    assert!(!w.apply_bone_meal(P), "no room");
    start_again(&mut w);
    w.edit_exact(P, BAMBOO_SAPLING, false);
    assert!(w.apply_bone_meal(P));
    assert_eq!(column(&w), [(0, 0), (0, 1)]);
}
