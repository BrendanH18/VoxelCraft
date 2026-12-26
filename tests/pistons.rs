//! v0.17 Track B (AUT-02): pistons against Java 26.3. The fixture
//! `tests/fixtures/java/26.3/pistons.json` is extracted from the pinned jar by
//! `tools/extract_java_piston_fixtures.py`; the traces below follow
//! `PistonStructureResolver`, `PistonMovingBlockEntity` and `PistonBaseBlock`.
use glam::{DVec3, IVec3};
use serde_json::Value;
use std::sync::Arc;
use voxelcraft::{
    color::DyeColor,
    java_registry,
    physics::{self, Shape},
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        piston::{self, PistonClass, PushBody, Resolver},
        redstone_blocks as r,
        stone_blocks::SLIME_BLOCK,
        terrain::Generator,
    },
};

const SOUTH: u8 = 0;
const EAST: u8 = 2;
const UP: u8 = 4;
/// A corner of the loaded test chunk, high above the generated terrain.
const O: IVec3 = IVec3::new(8, 140, 8);

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/pistons.json")).unwrap()
}

fn world() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for c in [IVec3::new(0, 4, 0), IVec3::new(0, 3, 0)] {
        w.receive_chunk(c, Arc::new(ChunkData::Uniform(Block::AIR)));
    }
    w
}

fn put(w: &mut World, p: IVec3, b: Block) {
    assert!(w.set_block(p, b), "{p} not loaded");
}

fn ticks(w: &mut World, n: usize) {
    for _ in 0..n {
        w.tick_redstone();
    }
}

fn resolve(w: &World, piston: IVec3, facing: u8, extending: bool) -> Option<(Vec<IVec3>, Vec<IVec3>)> {
    let mut resolver = Resolver::new(piston, r::direction(facing), extending);
    resolver.resolve(w).then(|| (resolver.to_push.clone(), resolver.to_destroy.clone()))
}

#[test]
fn fixture_constants_and_adhesion_match_the_engine() {
    let f = fixture();
    let c = &f["constants"];
    assert_eq!(c["max_push"].as_u64().unwrap() as usize, piston::MAX_PUSH);
    assert_eq!(c["ticks_to_extend"].as_f64().unwrap(), f64::from(1.0 / piston::STEP));
    assert_eq!(c["progress_step"].as_f64().unwrap(), f64::from(piston::STEP));
    assert_eq!(c["push_offset"].as_f64().unwrap(), piston::PUSH_OFFSET);
    assert_eq!(c["tick_movement"].as_f64().unwrap(), piston::TICK_MOVEMENT);
    assert_eq!(c["entity_axis_limit"].as_f64().unwrap(), piston::TICK_MOVEMENT);
    assert_eq!(c["sticky_top"].as_f64().unwrap(), piston::STICKY_TOP);
    assert_eq!(c["short_head_progress"].as_f64().unwrap(), f64::from(piston::SHORT_HEAD));
    assert_eq!(c["spit_progress"].as_f64().unwrap(), f64::from(piston::SPIT_PROGRESS));
    let a = &f["adhesion"];
    let block = |name: &Value| java_registry::block(name.as_str().unwrap(), "").unwrap();
    let sticky: Vec<Block> = a["sticky"].as_array().unwrap().iter().map(block).collect();
    assert_eq!(sticky, [SLIME_BLOCK, Block::HONEY_BLOCK]);
    assert!(sticky.iter().all(|&b| piston::is_sticky(b)));
    for pair in a["never_stick"].as_array().unwrap() {
        let (x, y) = (block(&pair[0]), block(&pair[1]));
        assert!(!piston::stick_together(x, y) && !piston::stick_together(y, x));
    }
    assert!(piston::stick_together(SLIME_BLOCK, SLIME_BLOCK) && piston::stick_together(Block::STONE, SLIME_BLOCK));
    assert!(piston::stick_together(Block::HONEY_BLOCK, Block::HONEY_BLOCK));
    assert_eq!(block(&a["bounces_entities"]), SLIME_BLOCK);
    assert_eq!(block(&a["carries_entities"]), Block::HONEY_BLOCK);
    assert_eq!(java_registry::block("moving_piston", "Moving Piston"), Some(r::MOVING));
}

#[test]
fn every_registered_block_reacts_to_pistons_as_in_java() {
    let f = fixture();
    let names: Value = serde_json::from_str(include_str!("fixtures/java/26.3/registry_names.json")).unwrap();
    let listed = |key: &str, id: &str| f[key].as_array().unwrap().iter().any(|v| v.as_str() == Some(id));
    let mut checked = 0;
    let mut wrong = Vec::new();
    for (id, reaction) in f["block_push_reactions"].as_object().unwrap() {
        // Air is skipped before any reaction is read; pistons depend on their state.
        if matches!(id.as_str(), "air" | "cave_air" | "void_air" | "piston" | "sticky_piston") {
            continue;
        }
        let english = names["blocks"][id].as_str().unwrap_or("");
        let Some(b) = java_registry::block(id, english) else { continue };
        let destroy = if listed("unbreakable", id) { -1.0 } else { 1.0 };
        let java = PistonClass::of_java(reaction.as_str().unwrap(), listed("block_entities", id), destroy);
        let ours = piston::piston_class(b);
        checked += 1;
        if java != ours {
            wrong.push(format!("{id}: java {} ours {}", java.name(), ours.name()));
        }
    }
    println!("{checked} registered blocks compared");
    assert!(checked > 600, "only {checked} blocks resolved");
    assert!(wrong.is_empty(), "{} blocks differ:\n{}", wrong.len(), wrong.join("\n"));
    assert_eq!(piston::piston_class(r::piston(EAST, true, false)), PistonClass::Move);
    assert_eq!(piston::piston_class(r::piston(EAST, true, true)), PistonClass::Immovable);
}

#[test]
fn flying_machine_core_drags_its_second_piston_and_observer_in_java_order() {
    let mut w = world();
    let p = O;
    put(&mut w, p, r::piston(EAST, true, false));
    put(&mut w, p + IVec3::X, SLIME_BLOCK);
    put(&mut w, p + IVec3::new(2, 0, 0), r::observer(EAST, false));
    put(&mut w, p + IVec3::new(1, 1, 0), SLIME_BLOCK);
    put(&mut w, p + IVec3::new(2, 1, 0), r::piston(3, true, false));
    // The base piston itself is never dragged, though it touches the slime.
    let (push, destroy) = resolve(&w, p, EAST, true).unwrap();
    assert_eq!(
        push,
        [IVec3::new(1, 0, 0), IVec3::new(2, 0, 0), IVec3::new(1, 1, 0), IVec3::new(2, 1, 0)].map(|d| p + d)
    );
    assert!(destroy.is_empty());
    // An immovable block under the slime is left behind rather than blocking.
    put(&mut w, p + IVec3::new(1, -1, 0), Block::OBSIDIAN);
    assert_eq!(resolve(&w, p, EAST, true).unwrap().0.len(), 4);
    // In front of the moving line it blocks the whole machine.
    put(&mut w, p + IVec3::new(3, 1, 0), Block::OBSIDIAN);
    assert!(resolve(&w, p, EAST, true).is_none());
}

#[test]
fn honey_and_slime_side_by_side_do_not_stick() {
    let mut w = world();
    let p = O;
    put(&mut w, p, r::piston(EAST, false, false));
    put(&mut w, p + IVec3::X, SLIME_BLOCK);
    put(&mut w, p + IVec3::new(1, 0, -1), Block::STONE);
    put(&mut w, p + IVec3::new(1, 0, 1), Block::HONEY_BLOCK);
    put(&mut w, p + IVec3::new(1, 0, 2), Block::STONE);
    let (push, _) = resolve(&w, p, EAST, true).unwrap();
    assert_eq!(push, [p + IVec3::X, p + IVec3::new(1, 0, -1)]);
    put(&mut w, p + IVec3::new(0, 0, -2), r::REDSTONE_BLOCK);
    put(&mut w, p - IVec3::X, r::REDSTONE_BLOCK);
    ticks(&mut w, 3);
    assert_eq!(w.get_block(p + IVec3::new(2, 0, 0)), Some(SLIME_BLOCK));
    assert_eq!(w.get_block(p + IVec3::new(2, 0, -1)), Some(Block::STONE));
    assert_eq!(w.get_block(p + IVec3::new(1, 0, 1)), Some(Block::HONEY_BLOCK), "honey stays");
    assert_eq!(w.get_block(p + IVec3::new(1, 0, 2)), Some(Block::STONE));
    // Honey drags honey, and sticky pistons cannot pull glazed terracotta.
    let mut w = world();
    put(&mut w, p, r::piston(EAST, true, false));
    put(&mut w, p + IVec3::X, Block::HONEY_BLOCK);
    put(&mut w, p + IVec3::new(1, 1, 0), Block::HONEY_BLOCK);
    put(&mut w, p + IVec3::new(1, 0, 1), Block::glazed(DyeColor::Red));
    let (push, _) = resolve(&w, p, EAST, true).unwrap();
    assert_eq!(push, [p + IVec3::X, p + IVec3::new(1, 1, 0)], "glazed terracotta is push-only");
}

#[test]
fn twelve_blocks_move_but_thirteen_fail_across_the_whole_assembly() {
    let mut w = world();
    let p = O;
    put(&mut w, p, r::piston(EAST, false, false));
    for i in 1..=12 {
        put(&mut w, p + IVec3::X * i, Block::STONE);
    }
    assert_eq!(resolve(&w, p, EAST, true).unwrap().0.len(), 12);
    put(&mut w, p + IVec3::X * 13, Block::STONE);
    assert!(resolve(&w, p, EAST, true).is_none());
    // Slime with a dragged row above: 1 + 6 below and 1 + 4 above is 12.
    let mut w = world();
    put(&mut w, p, r::piston(EAST, false, false));
    put(&mut w, p + IVec3::X, SLIME_BLOCK);
    put(&mut w, p + IVec3::new(1, 1, 0), SLIME_BLOCK);
    for i in 2..=7 {
        put(&mut w, p + IVec3::X * i, Block::STONE);
    }
    for i in 2..=5 {
        put(&mut w, p + IVec3::new(i, 1, 0), Block::STONE);
    }
    assert_eq!(resolve(&w, p, EAST, true).unwrap().0.len(), 12);
    put(&mut w, p + IVec3::new(6, 1, 0), Block::STONE);
    assert!(resolve(&w, p, EAST, true).is_none(), "13 over the assembly");
    // The failure is checked before any edit: power changes nothing.
    put(&mut w, p - IVec3::X, r::REDSTONE_BLOCK);
    ticks(&mut w, 4);
    assert_eq!(w.get_block(p), Some(r::piston(EAST, false, false)));
    assert_eq!(w.get_block(p + IVec3::X), Some(SLIME_BLOCK));
}

#[test]
fn destroyable_blocks_in_the_path_break_and_drop() {
    let mut w = world();
    let p = O;
    put(&mut w, p, r::piston(EAST, false, false));
    put(&mut w, p + IVec3::X, Block::STONE);
    put(&mut w, p + IVec3::X * 2, Block::COBWEB);
    put(&mut w, p + IVec3::X * 3, Block::STONE);
    let (push, destroy) = resolve(&w, p, EAST, true).unwrap();
    assert_eq!(push, [p + IVec3::X]);
    assert_eq!(destroy, [p + IVec3::X * 2]);
    // A destroyable block right in front is broken on its own.
    let mut w2 = world();
    put(&mut w2, p, r::piston(EAST, false, false));
    put(&mut w2, p + IVec3::X, Block::COBWEB);
    assert_eq!(resolve(&w2, p, EAST, true).unwrap(), (vec![], vec![p + IVec3::X]));
    w.drops.clear();
    put(&mut w, p - IVec3::X, r::REDSTONE_BLOCK);
    ticks(&mut w, 3);
    assert_eq!(w.get_block(p + IVec3::X * 2), Some(Block::STONE));
    assert_eq!(w.get_block(p + IVec3::X * 3), Some(Block::STONE), "the far stone stays");
    assert!(!w.drops.is_empty(), "the cobweb dropped");
}

/// Slime drags the block at `q` sideways. No other moving block takes
/// its place. PistonBaseBlock writes air with flags 82, then sends its shapes.
fn side_push(block: Block) -> (World, IVec3) {
    let mut w = world();
    let q = O + IVec3::X + IVec3::Y;
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, O + IVec3::X, SLIME_BLOCK);
    if block != Block::AIR {
        put(&mut w, q, block);
    }
    (w, q)
}

fn start_side_push(w: &mut World, q: IVec3) {
    put(w, O - IVec3::X, r::REDSTONE_BLOCK);
    ticks(w, 1);
    assert_eq!(w.get_block(q), Some(Block::AIR));
    assert_eq!(w.get_block(q + IVec3::X), Some(r::MOVING));
}

#[test]
fn vacated_support_puts_out_fire_immediately() {
    let (mut w, q) = side_push(Block::STONE);
    put(&mut w, q + IVec3::Y, Block::FIRE);
    assert_eq!(w.get_block(q + IVec3::Y), Some(Block::FIRE));
    start_side_push(&mut w, q);
    assert_eq!(w.get_block(q + IVec3::Y), Some(Block::AIR));
}

#[test]
fn vacated_support_wakes_scaffolding_on_the_next_tick() {
    use voxelcraft::world::scaffolding;

    let (mut w, q) = side_push(Block::STONE);
    let supported = scaffolding::state(0, false, false);
    put(&mut w, q + IVec3::Y, supported);
    ticks(&mut w, 2); // Let the placement tick run while supported.
    start_side_push(&mut w, q);
    assert_eq!(w.get_block(q + IVec3::Y), Some(supported));
    ticks(&mut w, 1);
    assert_eq!(w.get_block(q + IVec3::Y), Some(Block::AIR));
}

#[test]
fn retracting_base_keeps_supporting_scaffolding() {
    use voxelcraft::world::scaffolding;

    let down = 5;
    for sticky in [false, true] {
        let mut w = world();
        let supported = scaffolding::state(0, false, false);
        put(&mut w, O, r::piston(down, sticky, false));
        put(&mut w, O + IVec3::Y, supported);
        put(&mut w, O + IVec3::Z, r::REDSTONE_BLOCK);
        ticks(&mut w, 5);
        assert_eq!(w.get_block(O), Some(r::piston(down, sticky, true)));
        assert_eq!(w.get_block(O + IVec3::Y), Some(supported));
        w.drops.clear();
        put(&mut w, O + IVec3::Z, Block::AIR);
        for tick in 1..=5 {
            w.tick_redstone();
            if tick == 1 {
                assert_eq!(w.get_block(O), Some(r::MOVING));
                // A second shape change must also see the base during the move.
                put(&mut w, O + IVec3::Y + IVec3::X, Block::STONE);
            }
            assert_eq!(w.get_block(O + IVec3::Y), Some(supported), "sticky={sticky} tick={tick}");
            assert!(w.drops.is_empty());
        }
        assert_eq!(w.get_block(O), Some(r::piston(down, sticky, false)));
    }
}

#[test]
fn retracting_base_only_keeps_fire_on_a_sturdy_top() {
    let down = 5;
    for facing in [down, EAST] {
        let mut w = world();
        put(&mut w, O, r::piston(facing, false, false));
        let top = O + IVec3::Y;
        assert!(w.ignite(top));
        put(&mut w, O + IVec3::Z, r::REDSTONE_BLOCK);
        ticks(&mut w, 4);
        assert_eq!(w.get_block(O), Some(r::piston(facing, false, true)));
        let expected = if facing == down { Block::FIRE } else { Block::AIR };
        assert_eq!(w.get_block(top), Some(expected));
        put(&mut w, O + IVec3::Z, Block::AIR);
        for _ in 0..4 {
            w.tick_redstone();
            assert_eq!(w.get_block(top), Some(expected));
        }
        assert_eq!(w.get_block(O), Some(r::piston(facing, false, false)));
    }
}

#[test]
fn retracting_base_does_not_pulse_a_wall_observer() {
    use voxelcraft::world::wall_states;

    for sticky in [false, true] {
        let mut w = world();
        let wall = O - IVec3::X;
        let eye = wall - IVec3::Y;
        put(&mut w, O, r::piston(EAST, sticky, false));
        put(&mut w, wall - IVec3::X, Block::STONE);
        put(&mut w, wall, Block::COBBLESTONE_WALL);
        put(&mut w, eye, r::observer(UP, false));
        put(&mut w, O + IVec3::Z, r::REDSTONE_BLOCK);
        ticks(&mut w, 6);
        assert_eq!(w.get_block(O), Some(r::piston(EAST, sticky, true)));
        assert_eq!(w.get_block(wall).and_then(wall_states::up), Some(false));
        put(&mut w, O + IVec3::Z, Block::AIR);
        for tick in 1..=7 {
            w.tick_redstone();
            if tick == 1 {
                assert_eq!(w.get_block(O), Some(r::MOVING));
                // Force the wall to check both ends again before the head lands.
                put(&mut w, wall - IVec3::X, Block::OBSIDIAN);
            }
            assert_eq!(w.get_block(wall).and_then(wall_states::up), Some(false), "sticky={sticky} tick={tick}");
            assert_eq!(w.get_block(eye), Some(r::observer(UP, false)), "sticky={sticky} tick={tick}");
        }
        assert_eq!(w.get_block(O), Some(r::piston(EAST, sticky, false)));
    }
}

#[test]
fn retracting_base_keeps_the_back_connection_solid_and_targetable() {
    for block in [Block::COBBLESTONE_WALL, Block::OAK_FENCE, Block::GLASS_PANE, Block::IRON_BARS] {
        for facing in 0..4 {
            let mut w = world();
            let front = r::direction(facing);
            let back = O - front;
            let power = O + IVec3::Y;
            put(&mut w, O, r::piston(facing, false, false));
            put(&mut w, back - front, Block::STONE);
            put(&mut w, back, block);
            put(&mut w, power, r::REDSTONE_BLOCK);
            ticks(&mut w, 4);
            assert_eq!(w.get_block(O), Some(r::piston(facing, false, true)));
            // Aim at the arm one eighth of a block from the piston, clear of the post.
            let eye = back.as_dvec3() + DVec3::new(0.5, 2.5, 0.5) + front.as_dvec3() * 0.375;
            let sample = |world: &World| {
                (
                    physics::ray_collision(world, back, eye, DVec3::NEG_Y),
                    world.raycast_hit(eye, DVec3::NEG_Y, 3.0),
                    world.outline(back),
                )
            };
            let expected = sample(&w);
            assert!(expected.0.is_some());
            assert_eq!(expected.1.map(|h| h.cell), Some(back));
            put(&mut w, power, Block::AIR);
            for tick in 1..=4 {
                w.tick_redstone();
                if tick == 1 {
                    assert_eq!(w.get_block(O), Some(r::MOVING));
                }
                assert_eq!(sample(&w), expected, "{block:?} facing={facing} tick={tick}");
            }
            assert_eq!(w.get_block(O), Some(r::piston(facing, false, false)));
        }
    }
}

#[test]
fn retracting_base_keeps_the_back_face_when_a_second_support_is_removed() {
    use voxelcraft::world::{block::Facing, cave_blocks as cave, vines};

    let east = vines::bit(Facing::East);
    let mut cases = vec![(vines::vine(east | vines::UP).unwrap(), vines::vine(east).unwrap())];
    for kind in [cave::Multiface::GlowLichen, cave::Multiface::SculkVein, cave::Multiface::ResinClump] {
        let mask = |dir| 1 << cave::DIRS.iter().position(|&d| d == dir).unwrap();
        let attached = |mask| cave::multiface(kind, mask, false);
        cases.push((attached(mask(IVec3::X) | mask(IVec3::Y)), attached(mask(IVec3::X))));
    }
    for (both, side) in cases {
        let mut w = world();
        let back = O - IVec3::X;
        put(&mut w, O, r::piston(EAST, false, false));
        put(&mut w, back + IVec3::Y, Block::STONE);
        put(&mut w, back, both);
        put(&mut w, O + IVec3::Z, r::REDSTONE_BLOCK);
        ticks(&mut w, 4);
        assert_eq!(w.get_block(back), Some(both));
        put(&mut w, O + IVec3::Z, Block::AIR);
        ticks(&mut w, 1);
        assert_eq!(w.get_block(O), Some(r::MOVING));
        put(&mut w, back + IVec3::Y, Block::AIR);
        assert_eq!(w.get_block(back), Some(side), "{both:?}");
        ticks(&mut w, 3);
        assert_eq!(w.get_block(back), Some(side));
        put(&mut w, O, Block::AIR);
        assert_eq!(w.get_block(back), Some(Block::AIR));
    }
}

#[test]
fn vacated_stairs_straighten_a_corner() {
    use voxelcraft::world::{block::Facing, slab_stair_states as steps};

    let stairs = |f| steps::with_facing(Block::STONE_STAIRS, f).unwrap();
    let (mut w, q) = side_push(Block::AIR);
    let corner = q + IVec3::Z;
    put(&mut w, corner, stairs(Facing::South));
    put(&mut w, q, stairs(Facing::East));
    let shape = |w: &World| w.get_block(corner).and_then(steps::stairs).unwrap().shape;
    assert_eq!(shape(&w), steps::StairShape::OuterLeft);
    start_side_push(&mut w, q);
    assert_eq!(shape(&w), steps::StairShape::Straight);
}

#[test]
fn vacated_stone_restores_the_adjacent_wall_post() {
    use voxelcraft::world::wall_states;

    let (mut w, q) = side_push(Block::STONE);
    let wall = q + IVec3::Z;
    put(&mut w, wall + IVec3::Z, Block::STONE);
    put(&mut w, wall, Block::COBBLESTONE_WALL);
    assert_eq!(w.get_block(wall).and_then(wall_states::up), Some(false));
    start_side_push(&mut w, q);
    assert_eq!(w.get_block(wall).and_then(wall_states::up), Some(true));
}

#[test]
fn vacated_magma_stops_the_geyser_above_it() {
    use voxelcraft::world::gen5_blocks::{Potent, potent};

    let (mut w, q) = side_push(Block::MAGMA);
    put(&mut w, q + IVec3::Y, potent(Potent::Dry));
    put(&mut w, q + IVec3::Y * 2, Block::WATER);
    assert_eq!(w.get_block(q + IVec3::Y), Some(potent(Potent::Dormant)));
    start_side_push(&mut w, q);
    assert_eq!(w.get_block(q + IVec3::Y), Some(potent(Potent::Wet)));
}

#[test]
fn coral_losing_water_to_a_piston_has_a_death_tick() {
    use voxelcraft::world::overworld_blocks::coral;

    let live = coral(2, 0, false).with_water(false);
    for vacated in [false, true] {
        let (mut w, q) = if vacated {
            side_push(Block::STONE_STAIRS.with_water(true))
        } else {
            let mut w = world();
            put(&mut w, O, r::piston(EAST, false, false));
            put(&mut w, O + IVec3::X, Block::WATER);
            (w, O + IVec3::X)
        };
        let fan = q + IVec3::Z;
        // Slime would drag a stone support away and break the fan
        // immediately. Isolate the loss of water from loss of support.
        put(&mut w, fan - IVec3::Y, Block::OBSIDIAN);
        put(&mut w, fan, live);
        assert!(w.get_block(q).unwrap().holds_water());
        put(&mut w, O - IVec3::X, r::REDSTONE_BLOCK);
        ticks(&mut w, 59);
        assert_eq!(w.get_block(fan - IVec3::Y), Some(Block::OBSIDIAN));
        assert_eq!(w.get_block(q), Some(if vacated { Block::AIR } else { r::piston_head(EAST, false) }));
        assert_eq!(w.get_block(fan), Some(live), "vacated={vacated}");
        ticks(&mut w, 42);
        assert_eq!(w.get_block(fan), Some(coral(2, 0, true)), "vacated={vacated}");
    }
}

#[test]
fn vacated_log_cuts_off_leaves() {
    use voxelcraft::world::growth_states::{Leaf, leaf};

    let (mut w, q) = side_push(Block::LOG);
    put(&mut w, q + IVec3::Y, Block::LEAVES);
    w.finish_leaves();
    assert_eq!(w.get_block(q + IVec3::Y).and_then(leaf), Some(Leaf::Natural));
    start_side_push(&mut w, q);
    ticks(&mut w, 2);
    assert_eq!(w.get_block(q + IVec3::X), Some(Block::LOG));
    w.finish_leaves();
    assert_eq!(w.get_block(q + IVec3::Y).and_then(leaf), Some(Leaf::CutOff));
}

#[test]
fn a_leaf_destroyed_in_a_pistons_path_cuts_off_the_far_leaves() {
    use voxelcraft::world::growth_states::{Leaf, leaf};

    let mut w = world();
    let q = O + IVec3::X;
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, q - IVec3::Z, Block::LOG);
    put(&mut w, q, Block::LEAVES);
    put(&mut w, q + IVec3::Z, Block::LEAVES);
    w.finish_leaves();
    assert_eq!(w.get_block(q + IVec3::Z).and_then(leaf), Some(Leaf::Natural));
    put(&mut w, O - IVec3::X, r::REDSTONE_BLOCK);
    ticks(&mut w, 1);
    assert_eq!(w.get_block(q), Some(r::MOVING));
    w.finish_leaves();
    assert_eq!(w.get_block(q + IVec3::Z).and_then(leaf), Some(Leaf::CutOff));
}

/// A standing body for traces: a player-sized box with no gravity of its
/// own, so only pistons move it.
struct Body {
    pos: DVec3,
    vel: DVec3,
    on_ground: bool,
    /// `maxUpStep`: a player's 0.6.
    step: f64,
}

impl Body {
    fn push(&mut self, w: &World) {
        piston::push_body(
            w,
            PushBody {
                pos: &mut self.pos,
                vel: &mut self.vel,
                vel_per_tick: 20.0,
                shape: Shape::new(0.3, 1.8),
                on_ground: Some(self.on_ground),
                noclip: false,
                step: self.step,
            },
        );
    }
}

/// A piston facing `facing` at `O`, `front` in front of it, and a body
/// standing at `at`; then the piston is powered and `n` ticks traced.
fn trace(facing: u8, front: Block, at: DVec3, n: usize) -> (World, Vec<DVec3>, Vec<DVec3>) {
    let mut w = world();
    put(&mut w, O, r::piston(facing, false, false));
    put(&mut w, O + r::direction(facing), front);
    let mut body = Body { pos: at, vel: DVec3::ZERO, on_ground: true, step: 0.6 };
    put(&mut w, O - IVec3::new(0, 0, 1), r::REDSTONE_BLOCK);
    let (mut pos, mut vel) = (Vec::new(), Vec::new());
    for _ in 0..n {
        w.tick_redstone();
        body.push(&w);
        pos.push(body.pos);
        vel.push(body.vel);
    }
    (w, pos, vel)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn rising_blocks_push_entities_and_slime_launches_them() {
    // `moveCollidedEntities`: 0.5 + 0.01, then up to the block's new top + 0.01.
    let top = O.as_dvec3() + DVec3::new(0.5, 2.0, 0.5);
    let (w, pos, vel) = trace(UP, Block::STONE, top, 4);
    let ys: Vec<f64> = pos.iter().map(|p| p.y - top.y).collect();
    assert!(close(ys[0], 0.51) && close(ys[1], 1.01) && close(ys[2], 1.01) && close(ys[3], 1.01), "{ys:?}");
    assert!(vel.iter().all(|v| *v == DVec3::ZERO), "stone does not launch");
    assert_eq!(w.get_block(O + IVec3::Y * 2), Some(Block::STONE));
    // Slime sets the vertical velocity to one block per tick, every push tick.
    let (_, pos, vel) = trace(UP, SLIME_BLOCK, top, 3);
    assert!(close(pos[0].y - top.y, 0.51), "{pos:?}");
    assert_eq!(vel[0].y, 20.0);
    assert_eq!(vel[1].y, 20.0);
}

#[test]
fn honey_drags_entities_standing_on_it_without_the_push_offset() {
    let top = O.as_dvec3() + DVec3::new(1.5, 15.0 / 16.0, 0.5);
    let (w, pos, _) = trace(EAST, Block::HONEY_BLOCK, top, 3);
    let xs: Vec<f64> = pos.iter().map(|p| p.x - top.x).collect();
    assert!(close(xs[0], 0.5) && close(xs[1], 1.0) && close(xs[2], 1.0), "{xs:?}");
    assert!(pos.iter().all(|p| p.y == top.y));
    assert_eq!(w.get_block(O + IVec3::X * 2), Some(Block::HONEY_BLOCK));
    // A stone carries nobody.
    let (_, pos, _) = trace(EAST, Block::STONE, top + DVec3::new(0.0, 1.0 / 16.0, 0.0), 3);
    assert!(pos.iter().all(|p| p.x == top.x), "{pos:?}");
}

#[test]
fn entities_pushed_into_blocks_stop_against_them() {
    // A body in front of the pushed stone, a wall just past it: Java's
    // `Entity.move(PISTON)` collides, so the body ends against the wall.
    let at = O.as_dvec3() + DVec3::new(2.5, 0.0, 0.5);
    let mut w = world();
    put(&mut w, O + IVec3::new(3, 0, 0), Block::STONE);
    put(&mut w, O + IVec3::new(3, 1, 0), Block::STONE);
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, O + IVec3::X, Block::STONE);
    let mut body = Body { pos: at, vel: DVec3::ZERO, on_ground: true, step: 0.6 };
    put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
    let mut xs = Vec::new();
    for _ in 0..3 {
        w.tick_redstone();
        body.push(&w);
        xs.push(body.pos.x - at.x);
    }
    // 0.2 to the wall (2.5 + 0.3 = 2.8 against 3.0), then nothing more.
    assert!(xs.iter().all(|&x| close(x, 0.2)), "{xs:?}");
    // The per-axis limit holds while two moving blocks push at once.
    assert!(xs[0] <= piston::TICK_MOVEMENT);
}

/// v1.0 second gap round R15 (AUT-02): `Entity.move(PISTON)` runs
/// `collide`, so a grounded body pushed into something no taller than its
/// step height (a daylight detector, 0.375) steps up onto it, where a body
/// that can't step (an item's 0) stops against it.
#[test]
fn pushed_bodies_step_up_like_javas_collide() {
    let at = O.as_dvec3() + DVec3::new(2.5, 0.0, 0.5);
    for (step, climbs) in [(0.6, true), (0.0, false)] {
        let mut w = world();
        put(&mut w, O + IVec3::new(3, 0, 0), r::daylight(0, false));
        put(&mut w, O, r::piston(EAST, false, false));
        put(&mut w, O + IVec3::X, Block::STONE);
        let mut body = Body { pos: at, vel: DVec3::ZERO, on_ground: true, step };
        put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
        for _ in 0..3 {
            w.tick_redstone();
            body.push(&w);
        }
        if climbs {
            // On top, within the game's collision skin (1e-5).
            assert!((body.pos.y - at.y - 0.375).abs() < 1e-4, "stepped onto the detector: {:?}", body.pos);
            assert!(body.pos.x - at.x > 0.2 + 1e-6, "and on past its edge: {:?}", body.pos);
        } else {
            assert!(close(body.pos.y, at.y) && close(body.pos.x - at.x, 0.2), "{:?}", body.pos);
        }
    }
}

#[test]
fn moving_blocks_collide_with_their_shape_offset_by_progress() {
    let mut w = world();
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, O + IVec3::X, Block::STONE);
    put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
    w.tick_redstone();
    // After one tick the stone moving into x + 2 sits half-way, crossing cells.
    let to = O + IVec3::X * 2;
    let m = w.moving_piston(to).unwrap();
    assert_eq!((m.moved, m.facing, m.extending, m.source, m.progress), (Block::STONE, EAST, true, false, 0.5));
    assert_eq!(w.moving_piston_state(to), Some((EAST, false)));
    assert_eq!(w.moving_piston_state(O + IVec3::X), Some((EAST, false)), "a plain piston's arm");
    let mut out = Vec::new();
    let lo = O.as_dvec3() + DVec3::new(1.2, 0.2, 0.2);
    physics::colliders(&w, lo, lo + DVec3::splat(0.4), &mut out);
    let stone = out.iter().find(|c| c.cell == to).expect("the moving stone reaches back into x + 1");
    assert!(close(stone.min.x, f64::from(O.x) + 1.5) && close(stone.max.x, f64::from(O.x) + 2.5));
}

#[test]
fn a_one_tick_pulse_makes_a_sticky_piston_spit_its_block() {
    for (pulse, pulled) in [(1, false), (3, true)] {
        let mut w = world();
        put(&mut w, O, r::piston(EAST, true, false));
        put(&mut w, O + IVec3::X, Block::IRON_BLOCK);
        put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
        ticks(&mut w, pulse);
        w.set_block(O - IVec3::Z, Block::AIR);
        ticks(&mut w, 5);
        assert_eq!(w.get_block(O), Some(r::piston(EAST, true, false)), "pulse {pulse}");
        let (near, far) = (w.get_block(O + IVec3::X), w.get_block(O + IVec3::X * 2));
        if pulled {
            assert_eq!((near, far), (Some(Block::IRON_BLOCK), Some(Block::AIR)), "pulse {pulse}: pulled back");
        } else {
            assert_eq!((near, far), (Some(Block::AIR), Some(Block::IRON_BLOCK)), "pulse {pulse}: dropped");
        }
    }
}

#[test]
fn observers_see_cells_turn_into_moving_pistons_and_land_unpowered() {
    let mut w = world();
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, O + IVec3::X, Block::STONE);
    // Watching the cell in front of the piston from above.
    put(&mut w, O + IVec3::new(1, 1, 0), r::observer(5, false));
    put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
    let mut lit = Vec::new();
    for _ in 0..4 {
        w.tick_redstone();
        lit.push(w.get_block(O + IVec3::new(1, 1, 0)) == Some(r::observer(5, true)));
    }
    assert!(lit.contains(&true), "{lit:?}");
    // `ObserverBlock.onPlace`: a powered observer arriving with no pending tick turns off.
    let mut w = world();
    put(&mut w, O, r::observer(SOUTH, true));
    assert_eq!(w.get_block(O), Some(r::observer(SOUTH, false)));
}

/// v1.12 Track 8 (owner decision 6): a save taken mid-move loads as Java's
/// `PistonMovingBlockEntity.loadAdditional` reads one, with the saved
/// `progressO` as both values, so the copy repeats the step the save came
/// after: each tick it holds what the running world held a tick before.
#[test]
fn saves_taken_mid_motion_repeat_their_last_step_and_v1_records_migrate() {
    let mut w = world();
    put(&mut w, O, r::piston(EAST, true, false));
    put(&mut w, O + IVec3::X, Block::GOLD_BLOCK);
    put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
    w.tick_redstone();
    let saved = w.automation_to_string();
    assert!(saved.starts_with("v2|M,"), "{saved}");
    let mut copy = world();
    for x in -1..=3 {
        for z in -1..=1 {
            let p = O + IVec3::new(x, 0, z);
            copy.set_block(p, w.get_block(p).unwrap());
        }
    }
    copy.load_automation(&saved);
    for p in [O + IVec3::X, O + IVec3::X * 2] {
        let (running, loaded) = (w.moving_piston(p).unwrap(), copy.moving_piston(p).unwrap());
        assert_eq!((running.progress_o, running.progress), (0.0, 0.5));
        assert_eq!((loaded.moved, loaded.progress_o, loaded.progress), (running.moved, 0.0, 0.0));
    }
    let row = |w: &World| (0..=3).map(|x| w.get_block(O + IVec3::X * x)).collect::<Vec<_>>();
    let mut running = vec![row(&w)];
    for _ in 0..3 {
        w.tick_redstone();
        running.push(row(&w));
    }
    for (tick, before) in running.iter().enumerate() {
        copy.tick_redstone();
        assert_eq!(&row(&copy), before, "tick {} after the load", tick + 1);
    }
    assert_eq!(copy.get_block(O + IVec3::X * 2), Some(Block::GOLD_BLOCK));
    // A v1 record (`to, block, from, base, age, install`) becomes a block entity.
    let mut old = world();
    put(&mut old, O, r::piston(EAST, true, true));
    let (to, from) = (O + IVec3::X * 2, O + IVec3::X);
    old.set_block(to, r::MOVING);
    old.load_automation(&format!(
        "v1|m,{},{},{},{},{},{},{},{},{},{},1,1",
        to.x,
        to.y,
        to.z,
        Block::GOLD_BLOCK.0,
        from.x,
        from.y,
        from.z,
        O.x,
        O.y,
        O.z
    ));
    // Age 1 was progress 0.5 after a step from 0; loaded as Java loads a
    // save, it repeats that step.
    let m = old.moving_piston(to).unwrap();
    assert_eq!(
        (m.moved, m.facing, m.extending, m.source, m.progress_o, m.progress),
        (Block::GOLD_BLOCK, EAST, true, false, 0.0, 0.0)
    );
    // The base, unpowered, retracts and completes the move (`finalTick`).
    ticks(&mut old, 2);
    assert_eq!(old.get_block(to), Some(Block::GOLD_BLOCK));
}

#[test]
fn breaking_a_moving_cell_drops_its_moved_block() {
    let mut w = world();
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, O + IVec3::X, Block::GOLD_BLOCK);
    put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
    w.tick_redstone();
    let to = O + IVec3::X * 2;
    assert_eq!(w.get_block(to), Some(r::MOVING));
    w.drops.clear();
    w.detonate(&[to], 4.0, true, false, false);
    assert_eq!(w.get_block(to), Some(Block::AIR));
    assert!(w.moving_piston(to).is_none());
    assert!(w.drops.iter().any(|(_, s)| s.item == voxelcraft::item::Item::from(Block::GOLD_BLOCK)), "{:?}", w.drops);
    ticks(&mut w, 3);
    assert_eq!(w.get_block(to), Some(Block::AIR), "nothing lands later");
}

/// R15c (AUT-02): `Entity.move(PISTON)` sets `onGround` as any move does
/// (`verticalCollisionBelow`): a sideways push, a step up included, leaves
/// the body off the ground.
#[test]
fn a_sideways_push_leaves_the_body_off_the_ground() {
    for step in [0.6, 0.0] {
        let mut w = world();
        put(&mut w, O, r::piston(EAST, false, false));
        put(&mut w, O + IVec3::X, Block::STONE);
        put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
        let mut pos = O.as_dvec3() + DVec3::new(2.5, 0.0, 0.5);
        let mut vel = DVec3::ZERO;
        let mut grounds = Vec::new();
        for _ in 0..3 {
            w.tick_redstone();
            let body = PushBody {
                pos: &mut pos,
                vel: &mut vel,
                vel_per_tick: 20.0,
                shape: Shape::new(0.3, 1.8),
                on_ground: Some(true),
                noclip: false,
                step,
            };
            grounds.push(piston::push_body_grounded(&w, body).1);
        }
        assert!(grounds.contains(&Some(false)) && !grounds.contains(&Some(true)), "{grounds:?}");
    }
}

/// R15c (AUT-02): `PistonMovingBlockEntity.getCollisionShape`: a moving
/// head is `SHORT` (a 12-pixel arm) while `extending != (1 - progress <
/// 0.25)`, otherwise its 16-pixel arm reaches 4 pixels into the cell
/// behind; a retracting base pushes with a head that turns `SHORT` past
/// progress 0.25 (`getCollisionRelatedBlockState`).
#[test]
fn moving_heads_take_javas_short_and_long_arms() {
    let moving = |moved: Block, extending: bool, progress: f32| piston::Moving {
        moved,
        facing: EAST,
        extending,
        source: true,
        progress,
        progress_o: progress,
        last_ticked: 0,
        order: 0,
    };
    // The back of the 4 × 4 arm, from the head's own (shifted) cell.
    let arm = |m: piston::Moving, push: bool| {
        let mut back = f64::INFINITY;
        let mut f = |a: DVec3, b: DVec3| {
            if b.y - a.y < 0.5 {
                back = back.min(a.x);
            }
        };
        if push {
            m.push_boxes(&mut f);
            back
        } else {
            m.collision(IVec3::ZERO, None, &mut f);
            back - f64::from(m.extended_progress(m.progress))
        }
    };
    let head = r::piston_head(EAST, false);
    for (extending, progress, back) in [(true, 0.0, 0.0), (true, 0.5, 0.0), (true, 1.0, -0.25), (false, 0.0, -0.25)] {
        assert!(close(arm(moving(head, extending, progress), false), back), "{extending} {progress}");
    }
    let base = r::piston(EAST, false, false);
    assert!(close(arm(moving(base, false, 0.0), true), -0.25), "a long arm at first");
    assert!(close(arm(moving(base, false, 0.5), true), 0.0), "short past 0.25");
}

/// R15d (AUT-02): a static head's long arm (`PistonHeadBlock.SHAPES`)
/// reaches 4 pixels into its base's cell: a small box in the base's gap
/// collides with it there and not beside it, the head's outline takes it
/// in, and a ray tested against the head's shape meets it in the base's cell.
#[test]
fn the_static_heads_long_arm_reaches_into_the_base() {
    let mut w = world();
    put(&mut w, O, r::piston(UP, false, true));
    put(&mut w, O + IVec3::Y, r::piston_head(UP, false));
    let shape = Shape::new(0.05, 0.1);
    let in_gap = O.as_dvec3() + DVec3::new(0.5, 0.8, 0.5);
    assert!(physics::overlaps_solid(&w, in_gap, shape), "the arm, in the base's cell");
    assert!(!physics::overlaps_solid(&w, in_gap + DVec3::new(0.3, 0.0, 0.0), shape), "beside it the gap is open");
    let (min, max) = w.outline(O + IVec3::Y);
    assert!(close(f64::from(min[1]), -0.25) && close(f64::from(max[1]), 1.0), "{min:?} {max:?}");
    let origin = O.as_dvec3() + DVec3::new(-1.0, 0.875, 0.5);
    let hit = physics::ray_shape(&w, O + IVec3::Y, origin, DVec3::X).map(|(t, _)| t);
    assert!(hit.is_some_and(|t| close(t, 1.375)), "{hit:?}");
}

/// R15c (AUT-02): a LAN guest receives the host's moving blocks
/// (`World::moving_pistons_near`) and holds the same block entities to
/// draw and collide with; an older host's snapshot leaves them.
#[test]
fn lan_guests_receive_the_hosts_moving_blocks() {
    let mut w = world();
    put(&mut w, O, r::piston(EAST, false, false));
    put(&mut w, O + IVec3::X, Block::STONE);
    put(&mut w, O - IVec3::Z, r::REDSTONE_BLOCK);
    w.tick_redstone();
    let sent: Value = serde_json::from_str(&w.moving_pistons_near(O.as_dvec3(), 160.0).to_string()).unwrap();
    let mut guest = world();
    guest.apply_moving_pistons(&sent);
    for p in [O + IVec3::X, O + IVec3::X * 2] {
        let (host, copy) = (w.moving_piston(p).unwrap(), guest.moving_piston(p).unwrap());
        let key = |m: piston::Moving| (m.moved, m.facing, m.extending, m.source, m.progress, m.progress_o);
        assert_eq!(key(copy), key(host));
    }
    guest.apply_moving_pistons(&Value::Null);
    assert!(guest.moving_piston(O + IVec3::X * 2).is_some());
}
