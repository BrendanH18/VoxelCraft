//! What smothers and what hurts by touch, against Java 26.4.1.
use super::*;
use crate::physics::test_util::Grid;
use crate::world::{overworld_blocks as overworld, shulker_box, utilities};

const CELL: IVec3 = IVec3::new(4, 10, -3);

/// `b` alone in the air, a long way over the floor.
fn alone(b: Block) -> Grid {
    let mut world = Grid::flat(0);
    world.set(CELL, b);
    world
}

fn point(x: f64, y: f64, z: f64) -> DVec3 {
    CELL.as_dvec3() + DVec3::new(x, y, z)
}

#[test]
fn every_state_smothers_as_java_says() {
    // `tools/JavaSuffocation.java`: `BlockState.isSuffocating` of every
    // state Java has, in a world with nothing else.
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4.1/suffocation.json")).unwrap();
    let list = |v: &serde_json::Value| -> std::collections::HashSet<String> {
        v.as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_owned()).collect()
    };
    let every = list(&fixture["every_state"]);
    let some: Vec<(String, std::collections::HashSet<String>)> =
        fixture["states_with"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), list(v))).collect();
    let (mut wrong, mut seen, mut smother) = (Vec::new(), 0, 0);
    for id in 0..STATE_CAPACITY {
        let b = Block(id as u16);
        if b == Block::AIR || crate::mods::content::owns_state(b.0) {
            continue;
        }
        let Some(name) = crate::commands::blocks::state_java_id(b) else { continue };
        let has = |want: &str| {
            crate::commands::blocks::properties(b).iter().any(|(k, v)| want.split_once('=') == Some((*k, *v)))
        };
        let expected = every.contains(name) || some.iter().any(|(want, names)| names.contains(name) && has(want));
        let ours = suffocating(&alone(b), CELL, b);
        seen += 1;
        smother += u32::from(ours);
        if ours != expected {
            wrong.push(format!("{id} {name} {:?}: {ours}", crate::commands::blocks::properties(b)));
        }
    }
    assert!(wrong.is_empty(), "{} of {seen} differ:\n{}", wrong.len(), wrong[..wrong.len().min(60)].join("\n"));
    assert!(seen > 15_000 && smother > 1_000, "{seen} states, {smother} smother");
}

#[test]
fn a_shulker_box_smothers_while_its_lid_is_shut() {
    struct Lid(bool);
    impl BlockSource for Lid {
        fn block(&self, _: IVec3) -> Option<Block> {
            Some(shulker_box::item_state(None))
        }
        fn moving_boxes(&self, min: DVec3, _: DVec3, f: &mut dyn FnMut(IVec3, DVec3, DVec3)) {
            if self.0 {
                let cell = min.floor().as_ivec3();
                f(cell, cell.as_dvec3(), cell.as_dvec3() + DVec3::new(1.0, 1.5, 1.0));
            }
        }
    }
    let b = shulker_box::item_state(None);
    assert!(suffocating(&Lid(false), CELL, b));
    assert!(!suffocating(&Lid(true), CELL, b), "ShulkerBoxBlockEntity.isClosed");
}

#[test]
fn a_wall_reaches_eight_tenths_of_the_body_round_the_eyes() {
    let sand = alone(Block::SAND);
    // A player's half width is 0.3: the box reaches 0.24 from the eyes.
    assert!(in_wall(&sand, point(0.5, 0.5, 0.5), 0.6));
    assert!(in_wall(&sand, point(-0.23, 0.5, 0.5), 0.6));
    assert!(!in_wall(&sand, point(-0.25, 0.5, 0.5), 0.6), "standing beside it");
    assert!(!in_wall(&sand, point(0.5, 1.01, 0.5), 0.6), "eyes over it");
    assert!(!in_wall(&sand, point(0.5, -0.01, 0.5), 0.6), "eyes under it");
    // A wide mob is caught from further away.
    assert!(in_wall(&sand, point(-0.5, 0.5, 0.5), 1.4));
    // Farmland smothers up to its own top, 15 sixteenths.
    let farmland = Block::FARMLAND;
    assert!(in_wall(&alone(farmland), point(0.5, 0.93, 0.5), 0.6));
    assert!(!in_wall(&alone(farmland), point(0.5, 0.95, 0.5), 0.6));
    for b in [Block::GLASS, Block::LEAVES, Block::WATER, Block::LAVA, Block::TORCH, Block::CACTUS, Block::ICE] {
        let ours = in_wall(&alone(b), point(0.5, 0.5, 0.5), 0.6);
        // Ice is transparent, not see-through to `isSuffocating`.
        assert_eq!(ours, b == Block::ICE, "{}", b.name());
    }
    // A single slab never does; a double one always.
    let slab = Block::slab_of(Block::STONE).unwrap();
    assert!(!in_wall(&alone(slab), point(0.5, 0.3, 0.5), 0.6));
    /// A world still loading.
    struct Nowhere;
    impl BlockSource for Nowhere {
        fn block(&self, _: IVec3) -> Option<Block> {
            None
        }
    }
    assert!(!in_wall(&Nowhere, point(0.5, 0.5, 0.5), 0.6));
    assert_eq!(touching(&Nowhere, point(0.0, 0.0, 0.0), point(1.0, 1.0, 1.0)), Contact::default());
}

#[test]
fn a_cactus_stops_a_body_a_sixteenth_inside_its_cell() {
    // `CactusBlock.SHAPE_COLLISION`: 14 across, 15 high; the outline is 16
    // high. A body pressed against it is in its cell, so it's hurt.
    let world = alone(Block::CACTUS);
    let mut boxes = Vec::new();
    crate::physics::cell_boxes_context(&world, CELL, None, |lo, hi| boxes.push((lo, hi)));
    assert_eq!(boxes, [(point(0.0625, 0.0, 0.0625), point(0.9375, 0.9375, 0.9375))]);
    let body = |x: f64, y: f64| touching(&world, point(x - 0.3, y, 0.2), point(x + 0.3, y + 1.8, 0.8)).cactus;
    assert!(body(0.0625 - 0.3, 0.0), "against its side");
    assert!(body(0.5, 0.9375), "on its top");
    assert!(!body(-0.3, 0.0), "beside its cell");
    assert!(!body(0.5, 1.0), "over its cell");
    // Each step of growth is one.
    for id in 0..STATE_CAPACITY {
        let b = Block(id as u16);
        assert_eq!(is_cactus(b), crate::commands::blocks::state_java_id(b) == Some("cactus"), "{id}");
    }
}

#[test]
fn touching_a_plant_or_a_fire_names_it() {
    let inside = |b: Block| touching(&alone(b), point(0.2, 0.0, 0.2), point(0.8, 1.8, 0.8));
    // `SweetBerryBushBlock`: the seedling (age 0) only slows.
    assert!(!inside(overworld::berry_bush(0)).berries);
    for age in 1..=3 {
        assert_eq!(inside(overworld::berry_bush(age)), Contact { berries: true, ..Contact::default() });
    }
    let states: Vec<Block> = (0..STATE_CAPACITY).map(|id| Block(id as u16)).collect();
    let mut fires = [0; 3];
    for b in states {
        let Some(c) = utilities::campfire_of(b) else { continue };
        // `CampfireBlock.fireDamage`: 1, 2 on soul fire, and none unlit.
        let damage = if !c.lit {
            0.0
        } else if c.soul {
            2.0
        } else {
            1.0
        };
        assert_eq!(inside(b).campfire, damage, "{b:?}");
        fires[damage as usize] += 1;
    }
    assert!(fires.iter().all(|n| *n > 0));
    assert_eq!(inside(Block::STONE), Contact::default());
    // `0.003F` along an axis is the least that pricks.
    assert!(pricks(0.0031) && !pricks(0.0029) && !pricks(0.0));
}

#[test]
fn a_magma_block_is_hot_two_tenths_under_the_feet() {
    let world = alone(Block::MAGMA);
    assert!(hot_floor(&world, point(0.5, 1.0, 0.5)));
    assert!(hot_floor(&world, point(0.5, 1.19, 0.5)), "a carpet over it");
    assert!(!hot_floor(&world, point(0.5, 1.21, 0.5)));
    assert!(!hot_floor(&world, point(1.1, 1.0, 0.5)), "only the block under the middle");
}
