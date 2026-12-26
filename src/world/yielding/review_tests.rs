//! v1.14 leftovers, second review: what the first pass left out of Java
//! 26.4.1's fluids and falling blocks, each rule read in the class it names.
use std::sync::Arc;

use glam::{DVec3, IVec3};

use crate::commands::{
    blocks::{BlockArg, properties, state_java_id},
    reader::Reader,
};
use crate::content::advanced_tooltip::item_java_id;
use crate::world::{
    World,
    block::{Block, Fluid},
    chunk::ChunkData,
    falling::FallingBlock,
    terrain::Generator,
    vibration::GameEvent,
};

/// The stone floor's height.
const FLOOR: i32 = 130;
const AT: IVec3 = IVec3::new(8, FLOOR + 1, 8);

/// A stone floor in open air, y 128 to 159.
fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    for x in 0..32 {
        for z in 0..32 {
            w.edit(IVec3::new(x, FLOOR, z), Block::STONE, false);
        }
    }
    w
}

fn state(text: &str) -> Block {
    BlockArg::parse(&mut Reader::new(text, &[])).unwrap_or_else(|e| panic!("{text}: {}", e.message)).0
}

fn flow(w: &mut World, quarter_seconds: usize) {
    for _ in 0..quarter_seconds {
        w.tick_fluids(0.25);
    }
}

fn drops(w: &World) -> Vec<(String, u32)> {
    let mut out: std::collections::BTreeMap<String, u32> = Default::default();
    for (_, s) in &w.drops {
        *out.entry(item_java_id(s.item)).or_default() += u32::from(s.count);
    }
    out.into_iter().collect()
}

fn drop_from(w: &mut World, block: Block, cell: IVec3) {
    w.falling.push(FallingBlock::new(block, cell.as_dvec3(), 0.0));
}

fn fall(w: &mut World) {
    for _ in 0..200 {
        w.tick_falling(0.05);
    }
    assert!(w.falling.is_empty(), "it came down");
}

/// The fluid's level in each cell of the row through `AT`, from `xs`' start;
/// `None` where there is none.
fn row(w: &World, xs: std::ops::RangeInclusive<i32>) -> Vec<Option<u8>> {
    xs.map(|x| w.get_block(AT + IVec3::X * x).unwrap().fluid_level()).collect()
}

/// A corridor one block wide through stone, x −5 to 5 of `AT`.
fn corridor(w: &mut World) {
    for x in -6..=6 {
        for z in [-1, 1] {
            w.edit(AT + IVec3::new(x, 0, z), Block::STONE, false);
        }
    }
    for x in [-6, 6] {
        w.edit(AT + IVec3::X * x, Block::STONE, false);
    }
}

/// `FlowingFluid.getSpread` weighs every side it could take, the ones that
/// are wet already among them, so water that runs to a drop keeps to it.
#[test]
fn fluid_in_a_corridor_keeps_to_the_side_of_the_drop() {
    for (source, ticks) in [(Block::WATER, 12), (Block::LAVA, 60)] {
        let mut w = world();
        corridor(&mut w);
        w.set_block(AT + IVec3::new(-2, -1, 0), Block::AIR);
        w.set_block(AT, source);
        flow(&mut w, ticks);
        assert!(w.get_block(AT - IVec3::X).unwrap().is_fluid(), "{source:?} runs to the drop");
        assert_eq!(w.get_block(AT + IVec3::X), Some(Block::AIR), "{source:?} runs nowhere else");
    }
}

/// `FlowingFluid.getNewLiquid` counts what every neighbour holds, whether
/// it falls itself or not: a hole dug under a stream takes water from it and
/// leaves what lies beyond.
#[test]
fn a_stream_lies_on_past_a_hole_dug_under_it() {
    let mut w = world();
    corridor(&mut w);
    w.set_block(AT - IVec3::X * 5, Block::WATER);
    flow(&mut w, 12);
    let whole: Vec<_> = (0..=7).map(Some).collect();
    assert_eq!(row(&w, -5..=2), whole);
    w.set_block(AT + IVec3::new(-3, -1, 0), Block::AIR);
    flow(&mut w, 40);
    // A change beside the water has it look again.
    w.set_block(AT + IVec3::new(-2, 1, 0), Block::STONE);
    flow(&mut w, 40);
    assert_eq!(row(&w, -5..=2), whole);
    assert!(w.get_block(AT + IVec3::new(-3, -1, 0)).unwrap().is_water());
    // It still dries up once its source is gone.
    w.set_block(AT - IVec3::X * 5, Block::STONE);
    flow(&mut w, 40);
    assert_eq!(row(&w, -4..=2), vec![None; 7]);
}

/// `getNewLiquid` makes a source between two others before it looks at what
/// falls from above.
#[test]
fn two_sources_make_a_third_under_falling_water() {
    let mut w = world();
    corridor(&mut w);
    w.set_block(AT + IVec3::Y * 3, Block::WATER);
    flow(&mut w, 8);
    assert_eq!(w.get_block(AT), Some(Block::FALLING_WATER));
    w.set_block(AT + IVec3::X, Block::WATER);
    w.set_block(AT - IVec3::X, Block::WATER);
    flow(&mut w, 4);
    assert_eq!(w.get_block(AT), Some(Block::WATER));
}

/// `FlowingFluid.spread`: fluid that falls spreads sideways as well with
/// three sources beside it (`sourceNeighborCount`), and only then.
#[test]
fn fluid_beside_three_sources_falls_and_spreads() {
    for (sources, spreads) in [(3, true), (2, false)] {
        let mut w = world();
        // A ledge over the floor with a hole in it.
        let ledge = AT + IVec3::Y * 4;
        for x in -3..=3 {
            for z in -3..=3 {
                w.edit(ledge + IVec3::new(x, -1, z), Block::STONE, false);
            }
        }
        w.edit(ledge - IVec3::Y, Block::AIR, false);
        for d in [IVec3::X, IVec3::Z, IVec3::NEG_Z].into_iter().take(sources) {
            // Walled in, so that only the middle leads on.
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                if d + side != IVec3::ZERO && (d + side).x != -1 {
                    w.edit(ledge + d + side, Block::STONE, false);
                }
            }
            for x in [-1, 1] {
                if d.z != 0 {
                    w.edit(ledge + d + IVec3::X * x, Block::STONE, false);
                }
            }
            w.set_block(ledge + d, Block::WATER);
        }
        flow(&mut w, 12);
        assert!(w.get_block(ledge).unwrap().is_water(), "{sources} sources");
        assert!(w.get_block(ledge - IVec3::Y).unwrap().is_water(), "{sources} sources");
        assert_eq!(w.get_block(ledge - IVec3::X).unwrap().is_water(), spreads, "{sources} sources");
    }
}

/// `ConcretePowderBlock.updateShape`: two sources waterlog the rail between
/// them, and the powder beside the rail sets.
#[test]
fn powder_sets_beside_a_block_the_water_fills() {
    let mut w = world();
    corridor(&mut w);
    w.set_block(AT, state("rail"));
    w.set_block(AT + IVec3::Z, state("red_concrete_powder"));
    w.set_block(AT + IVec3::X, Block::WATER);
    w.set_block(AT - IVec3::X, Block::WATER);
    flow(&mut w, 4);
    assert!(w.get_block(AT).unwrap().is_waterlogged());
    assert_eq!(w.get_block(AT + IVec3::Z), Some(state("red_concrete")));
}

/// What a wash breaks stays broken: a lantern that two sources would fill in
/// the same tick as the rod it hangs from is washed away isn't put back
/// after it dropped.
#[test]
fn a_lantern_that_fell_with_its_rod_does_not_come_back() {
    let mut w = world();
    let rows: Vec<IVec3> = (0..15).map(|i| IVec3::new(8, FLOOR + 1, 1 + i * 2)).collect();
    for x in 5..=11 {
        for z in 0..32 {
            for y in 1..=2 {
                w.edit(IVec3::new(x, FLOOR + y, z), Block::STONE, false);
            }
        }
    }
    let (rod, lantern) = (state("end_rod[facing=up]"), state("lantern[hanging=true]"));
    for &p in &rows {
        w.set_block(p + IVec3::Y, rod);
        w.set_block(p, lantern);
        w.set_block(p - IVec3::X, Block::WATER);
        w.set_block(p + IVec3::X, Block::WATER);
        w.set_block(p + IVec3::new(1, 1, 0), Block::WATER);
    }
    w.drops.clear();
    flow(&mut w, 6);
    for &p in &rows {
        assert!(w.get_block(p + IVec3::Y).unwrap().is_water(), "{p}");
        assert!(w.get_block(p).unwrap().is_water(), "{p}: {:?}", w.get_block(p));
    }
    assert_eq!(drops(&w), [("end_rod".to_owned(), 15), ("lantern".to_owned(), 15)]);
}

/// `FallingBlock.updateShape`: any change beside sand that hangs in the air
/// has it look below again, two ticks on. Generated caves hold such sand.
#[test]
fn hanging_sand_falls_when_something_changes_beside_it() {
    let step = |w: &mut World, ticks: usize| {
        for _ in 0..ticks {
            w.tick_redstone();
        }
    };
    for (id, wait) in [("sand", 2), ("gravel", 2), ("anvil", 2), ("dragon_egg", 5)] {
        for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y] {
            let mut w = world();
            let at = AT + IVec3::Y * 6;
            // As generation leaves it: nothing told it.
            w.edit_exact(at, state(id), false);
            step(&mut w, 10);
            assert_eq!(w.get_block(at), Some(state(id)), "{id} hangs until something changes");
            w.set_block(at + side, Block::STONE);
            step(&mut w, wait - 1);
            assert_eq!(w.get_block(at), Some(state(id)), "{id} {side}");
            step(&mut w, 1);
            assert_eq!((w.get_block(at), w.falling.len()), (Some(Block::AIR), 1), "{id} {side}");
        }
    }
    // One takes the next with it, and what rests on something stays.
    let mut w = world();
    for x in -4..=4 {
        w.edit_exact(AT + IVec3::new(x, 6, 0), Block::SAND, false);
    }
    w.edit_exact(AT + IVec3::new(2, 5, 0), Block::STONE, false);
    w.set_block(AT + IVec3::new(-5, 6, 0), Block::STONE);
    step(&mut w, 40);
    let left: Vec<i32> = (-4..=4).filter(|&x| w.get_block(AT + IVec3::new(x, 6, 0)) == Some(Block::SAND)).collect();
    assert_eq!(left, [2, 3, 4]);
    assert_eq!(w.falling.len(), 6);
    // Water that runs up to it is a change too.
    let mut w = world();
    w.edit_exact(AT + IVec3::Y, Block::SAND, false);
    w.set_block(AT + IVec3::X * 3, Block::WATER);
    flow(&mut w, 6);
    assert!(w.get_block(AT).unwrap().is_water());
    step(&mut w, 2);
    assert_eq!((w.get_block(AT + IVec3::Y), w.falling.len()), (Some(Block::AIR), 1));
}

/// `BrushableBlock.onBrokenAfterFall` and `FrogspawnBlock.entityInside`
/// both break a block for all to see and hear (`LevelEvent` 2001,
/// `block_destroy`).
#[test]
fn what_a_fall_breaks_is_seen_and_heard() {
    let mut w = world();
    w.set_entity_listeners(true);
    let sand = state("suspicious_sand");
    drop_from(&mut w, sand, AT + IVec3::Y * 4);
    fall(&mut w);
    assert_eq!((w.get_block(AT), drops(&w)), (Some(Block::AIR), vec![]));
    assert_eq!(w.take_break_sounds(), [(AT, sand)]);
    let destroyed =
        |w: &mut World| w.take_entity_game_events().iter().filter(|e| e.event == GameEvent::BlockDestroy).count();
    assert_eq!(destroyed(&mut w), 1);

    let mut w = world();
    w.set_block(AT - IVec3::Y, Block::WATER);
    let spawn = state("frogspawn");
    w.set_block(AT, spawn);
    assert_eq!(w.get_block(AT), Some(spawn));
    w.set_entity_listeners(true);
    drop_from(&mut w, Block::SAND, AT + IVec3::Y * 4);
    for _ in 0..200 {
        w.tick_falling(0.05);
    }
    assert_eq!(w.take_break_sounds(), [(AT, spawn)]);
    assert_eq!(destroyed(&mut w), 1);
}

/// `Entity.checkFallDamage` posts `hit_ground` for a falling block too, with
/// the block it lands on, and once.
#[test]
fn a_landing_block_is_heard_as_it_hits_the_ground() {
    for (ground, block, up) in [
        (Block::STONE, Block::SAND, 0.0),
        (state("white_wool"), Block::GRAVEL, 0.0),
        (state("oak_fence"), Block::ANVIL, 0.5),
    ] {
        let mut w = world();
        w.set_block(AT - IVec3::Y, ground);
        w.set_entity_listeners(true);
        drop_from(&mut w, block, AT + IVec3::Y * 4);
        fall(&mut w);
        let events = w.take_entity_game_events();
        let hits: Vec<_> = events.iter().filter(|e| e.event == GameEvent::HitGround).collect();
        assert_eq!(hits.len(), 1, "{ground:?}");
        assert_eq!((hits[0].pos, hits[0].affected), (AT.as_dvec3() + DVec3::new(0.5, up, 0.5), Some(ground)));
    }
}

const STALACTITES: [(&str, &str); 3] = [
    ("pointed_dripstone[vertical_direction=down]", "block.pointed_dripstone.land"),
    ("sulfur_spike[vertical_direction=down]", "block.sulfur_spike.land"),
    ("icicle[vertical_direction=down]", "block.icicle.land"),
];

/// `getStalactiteLandingSound`, level events 1045, 1052 and 1055: with the
/// item, so by `entity_drops`.
#[test]
fn a_fallen_stalactite_lands_with_its_sound() {
    for (id, sound) in STALACTITES {
        for entity_drops in [true, false] {
            let mut w = world();
            w.rules.entity_drops = entity_drops;
            drop_from(&mut w, state(id), AT + IVec3::Y * 5);
            fall(&mut w);
            let heard = w.take_cue_sounds().iter().filter(|(_, c)| c.event() == sound).count();
            assert_eq!(heard, usize::from(entity_drops), "{id}");
            let item = id.split('[').next().unwrap().to_owned();
            assert_eq!(drops(&w), if entity_drops { vec![(item, 1)] } else { vec![] });
        }
    }
}

/// Every kind of stalactite saved in its fall is there after it.
#[test]
fn a_falling_stalactite_survives_a_reload() {
    for (id, _) in STALACTITES {
        let mut w = world();
        drop_from(&mut w, state(id), AT + IVec3::Y * 9);
        for _ in 0..6 {
            w.tick_falling(0.05);
        }
        let mut again = world();
        again.load_falling_with_motion(&w.falling_to_string(), &w.falling_motion_to_string());
        assert_eq!(again.falling.len(), 1, "{id}");
        fall(&mut again);
        assert_eq!(drops(&again), [(id.split('[').next().unwrap().to_owned(), 1)]);
    }
}

/// `Entity.updateFallDistanceAndCheckFallDamage`: a fall comes to nothing in
/// water (`getFallDistanceMultiplier`), starts anew in what is climbed
/// (`#fall_damage_resetting`), and counts as the block landed on has it
/// (`Block.fallOn`).
#[test]
fn an_anvils_fall_counts_as_what_it_passes_and_lands_on_has_it() {
    let hit = |setup: &[(i32, &str)]| {
        let mut w = world();
        for &(y, id) in setup {
            w.edit_exact(AT + IVec3::Y * y, state(id), false);
        }
        w.set_entity_listeners(true);
        drop_from(&mut w, state("damaged_anvil"), AT + IVec3::Y * 26);
        let mut damage = 0.0;
        for _ in 0..400 {
            w.tick_falling(0.05);
            damage += w.anvil_hits().iter().map(|&(_, d)| d).sum::<f32>();
        }
        assert!(w.falling.is_empty());
        let heard = w.take_entity_game_events().iter().filter(|e| e.event == GameEvent::HitGround).count();
        // Whole, as an item, or worn out and gone.
        let left = match drops(&w).is_empty() {
            true => w.get_block(AT).and_then(state_java_id).unwrap_or("air").to_owned(),
            false => format!("a dropped {}", drops(&w)[0].0),
        };
        (damage, left, heard)
    };
    // From 26 up: two for each block past the first, and it wears for sure.
    assert_eq!(hit(&[]), (40.0, "air".to_owned(), 1));
    assert_eq!(hit(&[(0, "water")]), (0.0, "damaged_anvil".to_owned(), 0));
    assert_eq!(hit(&[(12, "water")]), (0.0, "damaged_anvil".to_owned(), 0), "nor any further");
    assert_eq!(hit(&[(0, "powder_snow")]), (0.0, "a dropped damaged_anvil".to_owned(), 1));
    // Only from there down, and the tick that took it past.
    for id in ["vine[north=true]", "sweet_berry_bush[age=3]"] {
        let (damage, ..) = hit(&[(3, id)]);
        assert!((4.0..=8.0).contains(&damage), "{id}: {damage}");
    }
    // A short fall, to see what is added and taken.
    let short = |id: &str| {
        let mut w = world();
        w.edit_exact(AT, state(id), false);
        drop_from(&mut w, state("anvil"), AT + IVec3::Y * 9);
        let mut damage = 0.0;
        for _ in 0..100 {
            w.tick_falling(0.05);
            damage += w.anvil_hits().iter().map(|&(_, d)| d).sum::<f32>();
        }
        damage
    };
    assert_eq!(short("air"), 16.0);
    assert_eq!(short("pointed_dripstone[vertical_direction=up,thickness=tip]"), 20.0);
    assert_eq!(short("red_bed"), 8.0);
}

/// `BasePressurePlateBlock` and `TripWireBlock.entityInside` count every
/// entity: a block falling through a string pulls it, however fast.
#[test]
fn a_falling_block_trips_a_string_and_presses_a_plate() {
    let powered = |w: &World, p: IVec3| properties(w.get_block(p).unwrap()).contains(&("powered", "true"));
    for up in [2, 20] {
        let mut w = world();
        let string = AT + IVec3::Y * 3;
        w.set_block(string, state("tripwire"));
        let entities = crate::entity::Entities::new(1);
        drop_from(&mut w, Block::SAND, string + IVec3::Y * up);
        let mut tripped = false;
        for _ in 0..60 {
            w.redstone_contacts([], &entities);
            tripped |= powered(&w, string);
            w.tick_redstone();
            w.tick_falling(0.05);
        }
        assert_eq!(w.get_block(AT), Some(Block::SAND), "from {up}");
        assert!(tripped, "from {up}");
        assert!(!powered(&w, string), "it is let go again");
    }
    for (plate, pressed) in [("oak_pressure_plate", true), ("stone_pressure_plate", false)] {
        let mut w = world();
        w.set_block(AT, state(plate));
        let entities = crate::entity::Entities::new(1);
        drop_from(&mut w, Block::SAND, AT + IVec3::Y * 3);
        for _ in 0..40 {
            w.redstone_contacts([], &entities);
            if powered(&w, AT) {
                break;
            }
            w.tick_redstone();
            w.tick_falling(0.05);
        }
        assert_eq!(powered(&w, AT), pressed, "{plate}");
    }
}

/// `cancelDrop` stays with the entity: an anvil its landing wore out is gone,
/// even if a moving piston holds the cell when it lands.
#[test]
fn a_worn_out_anvil_is_gone_after_it_waited_for_a_piston() {
    let mut w = world();
    w.edit_exact(AT, crate::world::redstone_blocks::MOVING, false);
    drop_from(&mut w, state("damaged_anvil"), AT + IVec3::Y * 26);
    for _ in 0..200 {
        w.tick_falling(0.05);
    }
    assert_eq!(w.falling.len(), 1, "it waits");
    w.edit_exact(AT, Block::AIR, false);
    fall(&mut w);
    assert_eq!((w.get_block(AT), drops(&w)), (Some(Block::AIR), vec![]));
    let broke = crate::env_cues::Cue::AnvilDestroy;
    assert!(w.take_env_cues().iter().any(|c| c.1 == broke));
}

/// A block on its way up keeps going: through a portal and through a save.
#[test]
fn a_block_going_up_goes_on_up() {
    let mut w = world();
    let pos = (AT + IVec3::Y * 4).as_dvec3();
    let f = FallingBlock::new(Block::SAND, pos, 0.0);
    w.arrive_falling(f, pos + DVec3::new(0.5, 0.0, 0.5), DVec3::new(0.0, 9.0, 0.0), 300);
    assert_eq!(w.falling[0].motion().y, 9.0);

    // A bubble column over soul sand sends gravel up and out.
    let mut w = world();
    w.set_block(AT - IVec3::Y, state("soul_sand"));
    corridor(&mut w);
    for y in 0..6 {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            w.edit(AT + IVec3::Y * y + d, Block::STONE, false);
        }
        w.set_block(AT + IVec3::Y * y, Block::WATER);
    }
    for _ in 0..20 {
        w.tick_block_ticks();
        w.tick_fluids(0.05);
    }
    assert!(w.get_block(AT).is_some_and(crate::world::bubble::is_column));
    drop_from(&mut w, Block::GRAVEL, AT + IVec3::Y * 8);
    let rising = (0..200).any(|_| {
        w.tick_falling(0.05);
        w.falling.first().is_some_and(|f| f.motion().y > 1.0)
    });
    assert!(rising, "{:?}", w.falling);
    let (blocks, motion) = (w.falling_to_string(), w.falling_motion_to_string());
    let mut again = world();
    again.load_falling_with_motion(&blocks, &motion);
    let (a, b) = (&w.falling[0], again.falling.first().expect("it is still there"));
    assert_eq!((a.pos, a.motion()), (b.pos, b.motion()));
}

/// `PowderSnowBlock.getCollisionShape`: whole to a falling block, and nine
/// tenths high after a fall of more than two and a half.
#[test]
fn powder_snow_holds_a_block_up_after_a_short_fall_only() {
    for (up, stays) in [(2, true), (9, false)] {
        let mut w = world();
        let snow = state("powder_snow");
        w.set_block(AT, snow);
        drop_from(&mut w, Block::SAND, AT + IVec3::Y * (1 + up));
        fall(&mut w);
        let top = if stays { Block::SAND } else { Block::AIR };
        assert_eq!((w.get_block(AT), w.get_block(AT + IVec3::Y)), (Some(snow), Some(top)), "from {up}");
        assert_eq!(drops(&w), if stays { vec![] } else { vec![("sand".to_owned(), 1)] });
    }
}

/// Whichever half the water reaches first, a tall flower gives one item.
#[test]
fn a_sunflower_washed_from_above_gives_one_item() {
    let mut w = world();
    w.set_block(AT - IVec3::Y, Block::DIRT);
    w.set_block(AT, state("sunflower[half=lower]"));
    w.set_block(AT + IVec3::Y, state("sunflower[half=upper]"));
    w.set_block(AT + IVec3::X, Block::STONE);
    w.set_block(AT + IVec3::new(1, 1, 0), Block::WATER);
    flow(&mut w, 8);
    assert_eq!(state_java_id(w.get_block(AT + IVec3::Y).unwrap()), Some("water"));
    assert_eq!(w.get_block(AT).unwrap().fluid(), Some(Fluid::Water));
    assert_eq!(drops(&w), [("sunflower".to_owned(), 1)]);
}
