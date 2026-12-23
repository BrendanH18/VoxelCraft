use std::sync::Arc;

use super::*;
use crate::item::Item;
use crate::world::biome_plants::CACTUS_FLOWER;
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
    for y in w.generator.dimension.chunk_rows() {
        w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    }
    w.set_block(P - IVec3::Y * 2, Block::STONE);
    w.set_block(P - IVec3::Y, Block::SAND);
    w
}

const P: IVec3 = IVec3::new(10, 100, 10);

fn column(w: &World) -> Vec<Option<u8>> {
    (0..4).map(|y| w.get_block(P + IVec3::Y * y).and_then(cactus_age)).collect()
}

/// `randomTick`: an age a tick, a new cactus after the sixteenth, and at
/// three high the top one stops at 15.
#[test]
fn a_cactus_grows_to_three_by_ages() {
    let mut w = world();
    w.set_block(P, Block::CACTUS);
    for age in 1..=15 {
        w.random_tick(P);
        if w.get_block(P + IVec3::Y) == Some(CACTUS_FLOWER) {
            // Flowers end the growth; this test is about the stalk.
            w.set_block(P + IVec3::Y, Block::AIR);
        }
        assert_eq!(column(&w), [Some(age), None, None, None]);
    }
    w.random_tick(P);
    assert_eq!(column(&w), [Some(0), Some(0), None, None]);
    // The lower one is covered now; only the top grows.
    w.random_tick(P);
    assert_eq!(column(&w), [Some(0), Some(0), None, None]);
    for _ in 0..16 {
        w.random_tick(P + IVec3::Y);
        if w.get_block(P + IVec3::Y * 2) == Some(CACTUS_FLOWER) {
            w.set_block(P + IVec3::Y * 2, Block::AIR);
        }
    }
    assert_eq!(column(&w), [Some(0), Some(0), Some(0), None]);
    for _ in 0..40 {
        w.random_tick(P + IVec3::Y * 2);
        if w.get_block(P + IVec3::Y * 3) == Some(CACTUS_FLOWER) {
            w.set_block(P + IVec3::Y * 3, Block::AIR);
        }
    }
    assert_eq!(column(&w), [Some(0), Some(0), Some(15), None], "three high is as high as it grows");
}

/// At age 8 a flower opens on one plant in ten, or one in four once it is
/// three high, and the age goes on.
#[test]
fn a_cactus_flowers_at_age_eight_with_javas_odds() {
    let mut w = world();
    for (height, chance) in [(1, 0.1), (3, 0.25)] {
        for y in 0..height {
            w.set_block(P + IVec3::Y * y, Block::CACTUS);
        }
        let top = P + IVec3::Y * (height - 1);
        let mut flowers = 0;
        for _ in 0..4000 {
            w.edit_exact(top + IVec3::Y, Block::AIR, false);
            w.edit_exact(top, cactus(8), false);
            w.random_tick(top);
            assert_eq!(w.get_block(top), Some(cactus(9)));
            flowers += i32::from(w.get_block(top + IVec3::Y) == Some(CACTUS_FLOWER));
        }
        let expected = 4000.0 * chance;
        assert!((f64::from(flowers) - expected).abs() < 110.0, "{height}: {flowers}, not about {expected}");
    }
    // Not where a cactus couldn't stand (`canSurvive` above).
    w.edit_exact(P + IVec3::Y, Block::AIR, false);
    w.edit_exact(P + IVec3::Y * 2, Block::AIR, false);
    w.edit_exact(P + IVec3::new(1, 1, 0), Block::STONE, false);
    for _ in 0..200 {
        w.edit_exact(P, cactus(8), false);
        w.random_tick(P);
        assert_eq!(w.get_block(P + IVec3::Y), Some(Block::AIR));
    }
}

/// `canSurvive`: sand of any kind or a cactus below; nothing solid or lava
/// on its sides; nothing liquid above.
#[test]
fn a_cactus_stands_only_in_the_open_on_sand() {
    let mut w = world();
    assert!(w.cactus_survives(P));
    for (below, ok) in [
        (Block::RED_SAND, true),
        (crate::world::archaeology::state(false, 0), true),
        (crate::world::archaeology::state(true, 0), false),
        (Block::CACTUS, true),
        (cactus(9), true),
        (Block::GRASS, false),
        (Block::DIRT, false),
        (Block::STONE, false),
        (Block::SAND, true),
    ] {
        w.edit_exact(P - IVec3::Y, below, false);
        assert_eq!(w.cactus_survives(P), ok, "on {}", below.name());
    }
    let named = |id: &str| crate::java_registry::block(id, "").unwrap();
    for (beside, ok) in [
        ("torch", true),
        ("white_carpet", true),
        ("short_grass", true),
        ("water", true),
        ("ladder", true),
        ("chest", false),
        ("oak_sign", false),
        ("glass", false),
        ("cactus", false),
        ("lava", false),
    ] {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            w.edit_exact(P + d, named(beside), false);
            assert_eq!(w.cactus_survives(P), ok, "beside {beside}");
            w.edit_exact(P + d, Block::AIR, false);
        }
    }
    for (above, ok) in [("stone", true), ("water", false), ("lava", false), ("bubble_column", false)] {
        w.edit_exact(P + IVec3::Y, named(above), false);
        assert_eq!(w.cactus_survives(P), ok, "under {above}");
    }
}

/// `updateShape` and `tick`: a block set beside a cactus breaks it a tick
/// later, with its drop, and those on top a tick later each.
#[test]
fn a_cactus_breaks_from_the_block_that_lost_its_place() {
    let mut w = world();
    for y in 0..3 {
        w.set_block(P + IVec3::Y * y, Block::CACTUS);
    }
    w.set_block(P + IVec3::Y * 3, CACTUS_FLOWER);
    w.drops.clear();
    w.set_block(P + IVec3::new(1, 1, 0), Block::STONE);
    assert_eq!(column(&w)[..3], [Some(0); 3], "not at once");
    w.tick_redstone();
    assert_eq!(column(&w), [Some(0), None, Some(0), None]);
    w.tick_redstone();
    assert_eq!(column(&w), [Some(0), None, None, None]);
    assert_eq!(w.get_block(P + IVec3::Y * 3), Some(Block::AIR), "the flower went with its cactus");
    let count = |i: Item| w.drops.iter().filter(|(_, s)| s.item == i).count();
    assert_eq!((count(Block::CACTUS.into()), count(CACTUS_FLOWER.into())), (2, 1));
    // Without its sand the last one goes too, and one that stands again by
    // the time its tick comes stays.
    w.set_block(P - IVec3::Y, Block::AIR);
    w.set_block(P - IVec3::Y, Block::SAND);
    w.tick_redstone();
    assert_eq!(column(&w)[0], Some(0));
    w.set_block(P - IVec3::Y, Block::AIR);
    w.tick_redstone();
    assert_eq!(column(&w)[0], None);
}

/// A waiting break is saved with the other scheduled ticks.
#[test]
fn a_break_about_to_happen_survives_a_save() {
    let mut w = world();
    w.set_block(P, cactus(4));
    w.set_block(P + IVec3::X, Block::STONE);
    let saved = w.redstone_to_string();
    let mut again = world();
    again.edit_exact(P, cactus(4), false);
    again.edit_exact(P + IVec3::X, Block::STONE, false);
    again.load_redstone(&saved);
    again.tick_redstone();
    again.tick_redstone();
    assert_eq!(again.get_block(P), Some(Block::AIR));
}

/// `CactusFlowerBlock.mayPlaceOn`.
#[test]
fn a_cactus_flower_stands_on_cactus_farmland_and_any_firm_centre() {
    let named = |id: &str| crate::java_registry::block(id, "").unwrap();
    for (below, ok) in [
        (Block::CACTUS, true),
        (cactus(15), true),
        (Block::FARMLAND, true),
        (Block::STONE, true),
        (named("oak_fence"), true),
        (named("glass"), true),
        (Block::AIR, false),
        (named("short_grass"), false),
        (named("torch"), false),
    ] {
        assert_eq!(CACTUS_FLOWER.can_stay_on(below), ok, "{}", below.name());
    }
}

/// `CactusBlock.SHAPE`, a pixel in and as high as the block: what the
/// crosshair meets, at every age. As a block that doesn't fill its cell it
/// lets light by, conducts no redstone and holds no snow.
#[test]
fn the_crosshair_meets_a_cactus_a_pixel_in() {
    use glam::DVec3;
    let mut w = world();
    for age in 0..=CACTUS_MAX_AGE {
        let b = cactus(age);
        w.set_block(P, b);
        assert_eq!(w.outline(P), ([1.0 / 16.0, 0.0, 1.0 / 16.0], [15.0 / 16.0, 1.0, 15.0 / 16.0]), "age {age}");
        let look = |x: f64, y: f64| w.raycast(P.as_dvec3() + DVec3::new(x, y, 4.0), -DVec3::Z, 8.0);
        let hit = Some((P, IVec3::Z));
        assert_eq!([look(0.5, 0.5), look(0.07, 0.5), look(0.93, 0.97)], [hit; 3], "age {age}");
        assert_eq!([look(0.05, 0.5), look(0.95, 0.5)], [None; 2], "past its side, age {age}");
        let at = w.raycast_hit(P.as_dvec3() + DVec3::new(0.5, 0.5, 4.0), -DVec3::Z, 8.0).unwrap().point;
        assert!((at.z - P.z as f64 - 15.0 / 16.0).abs() < 1e-6, "{at}");
        assert!(!b.is_opaque() && b.is_solid() && b.light_opacity() == 0, "age {age}");
        assert!(!crate::world::redstone_blocks::conductor(b), "age {age}");
        assert!(!crate::world::overworld_blocks::snow_layer(1).can_stay_on(b), "age {age}");
    }
}

/// `CakeBlock.canSurvive`: `BlockState.isSolid()` below, which a cactus is
/// and a carpet isn't. A torch and a rail need a full face or its middle.
#[test]
fn a_cake_stands_on_a_cactus() {
    let named = |id: &str| crate::java_registry::block(id, "").unwrap();
    for (below, ok) in [
        (Block::CACTUS, true),
        (cactus(15), true),
        (Block::STONE, true),
        (named("glass"), true),
        (Block::FARMLAND, true),
        (named("chest"), true),
        (named("white_carpet"), false),
        (named("torch"), false),
        (Block::AIR, false),
    ] {
        assert_eq!(Block::cake(0).can_stay_on(below), ok, "{}", below.name());
    }
    assert!(!Block::TORCH.can_stay_on(Block::CACTUS));
    // One that stood there before v1.14 stays when something moves by it.
    let mut w = world();
    w.set_block(P, Block::CACTUS);
    w.set_block(P + IVec3::Y, Block::cake(0));
    w.set_block(P, cactus(3));
    assert_eq!(w.get_block(P + IVec3::Y), Some(Block::cake(0)));
}
