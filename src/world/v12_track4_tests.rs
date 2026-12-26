//! v1.2 Track 4 (GEN-04c, PLY-02c, PRO-07): falling blocks' `Time` limit,
//! their collisions with entities and honey, and the heavy core in flowing
//! fluids, checked against Java 26.3's `FallingBlockEntity.tick`,
//! `Entity.collide`, `HoneyBlock.entityInside` and `FlowingFluid`.

use std::sync::Arc;

use glam::{DVec3, IVec3};

use super::falling::FallingBlock;
use super::{World, block::Block, chunk::ChunkData, terrain::Generator};
use crate::item::Item;

/// A loaded, empty column of chunks around (8, y, 8), y 128 to 159 and,
/// with `bottom`, the Overworld's bottom chunk too.
fn world(bottom: bool) -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    if bottom {
        w.insert_chunk(IVec3::new(0, -2, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    }
    w
}

fn sand_dropped(w: &World) -> bool {
    w.drops.iter().any(|(_, s)| s.item == Item::from(Block::SAND))
}

/// `FallingBlockEntity.tick`: `time++`, then, still in the air, past 600
/// ticks it leaves the world and drops its item (`entity_drops`), and
/// suspicious sand never drops (`disableDrop`).
#[test]
fn a_falling_block_still_in_the_air_after_600_ticks_drops() {
    for (time, block, drops, gone) in [
        (599, Block::SAND, true, false),
        (600, Block::SAND, true, true),
        (600, Block::SAND, false, true),
        (600, super::archaeology::SAND, true, true),
    ] {
        let mut w = world(false);
        w.rules.entity_drops = drops;
        let mut f = FallingBlock::new(block, DVec3::new(8.0, 150.0, 8.0), 0.0);
        f.time = time;
        w.falling.push(f);
        w.tick_falling(0.05);
        assert_eq!(w.falling.is_empty(), gone, "time {time}");
        if !gone {
            assert_eq!(w.falling[0].time, time + 1, "counted first");
        }
        let item = block == Block::SAND && drops && gone;
        assert_eq!(sand_dropped(&w), item, "time {time}, drops {drops}");
        assert!(w.drops.iter().all(|(_, s)| s.item != Item::from(super::archaeology::SAND)));
    }
}

/// Past 100 ticks, in or below the bottom row (`getMinY`) or above the top
/// one (`getMaxY`), it leaves at once; at 100 it falls on.
#[test]
fn a_falling_block_past_100_ticks_outside_the_world_leaves() {
    for (y, time, gone) in [(330.0, 100, false), (330.0, 101, true), (-63.5, 99, false), (-63.5, 101, true)] {
        let mut w = world(true);
        let mut f = FallingBlock::new(Block::SAND, DVec3::new(8.0, y, 8.0), 0.0);
        f.time = time - 1;
        w.falling.push(f);
        w.tick_falling(0.05);
        assert_eq!(w.falling.is_empty(), gone, "y {y}, time {time}");
        assert_eq!(sand_dropped(&w), gone);
    }
}

/// `Time` is saved (the fifth number of a `falling_motion` entry) and read
/// back; an older four-number entry loads at 0, and a block that hasn't
/// ticked keeps the empty entry.
#[test]
fn a_falling_blocks_time_survives_a_save() {
    let mut w = world(false);
    let mut f = FallingBlock::new(Block::GRAVEL, DVec3::new(8.0, 150.0, 8.0), 4.0);
    f.time = 437;
    w.falling.push(f);
    let (text, motion) = (w.falling_to_string(), w.falling_motion_to_string());
    assert!(motion.ends_with(",0,437"), "{motion}");
    let mut back = world(false);
    back.load_falling_with_motion(&text, &motion);
    assert_eq!(back.falling[0].time, 437);
    back.load_falling_with_motion(&text, "0,0,150,12");
    assert_eq!((back.falling[0].time, back.falling[0].portal_cooldown), (0, 12));
    let fresh = FallingBlock::new(Block::GRAVEL, DVec3::new(8.0, 150.0, 8.0), 0.0);
    assert_eq!(fresh.entry().1, "", "nothing to add for a fresh block");
}

/// `Entity.collide`: a falling block lands on a boat's box (any entity it
/// collides with), where the cell under it is free, so it drops as an
/// item (`wouldContinueFalling`); without the box it falls to the floor.
#[test]
fn a_falling_block_lands_on_a_boat_and_drops() {
    for boat in [true, false] {
        let mut w = world(false);
        w.edit(IVec3::new(8, 130, 8), Block::STONE, false);
        w.falling.push(FallingBlock::new(Block::SAND, DVec3::new(8.0, 140.0, 8.0), 0.0));
        let solids =
            if boat { vec![(DVec3::new(7.8, 134.4375, 7.8), DVec3::new(9.2, 135.0, 9.2))] } else { Vec::new() };
        for _ in 0..60 {
            w.set_falling_solids(solids.clone());
            w.tick_falling(0.05);
        }
        assert!(w.falling.is_empty());
        if boat {
            assert!(sand_dropped(&w), "it dropped on the boat");
            assert_eq!(w.get_block(IVec3::new(8, 131, 8)), Some(Block::AIR));
            assert_eq!(w.get_block(IVec3::new(8, 135, 8)), Some(Block::AIR));
        } else {
            assert_eq!(w.get_block(IVec3::new(8, 131, 8)), Some(Block::SAND), "it landed on the floor");
            assert!(!sand_dropped(&w));
        }
    }
}

/// v1.2 integration (review S3): a boat beside the column, not under it,
/// leaves a block falling straight down on the cell-by-cell path, so fast
/// concrete powder still hardens in a one-block water layer it would
/// otherwise cross in one tick.
#[test]
fn concrete_powder_hardens_in_water_beside_a_boat() {
    use crate::color::DyeColor;
    // Two blocks a tick (terminal speed): from 136.5 its next move ends at
    // 134.5, past the water cell, with the boat's box in reach.
    // Beside the column, and with its edge just inside it (review round 2:
    // then the entity-aware mover runs, and clips its move for water as
    // Java's `FallingBlockEntity.tick` does).
    for min_x in [9.2, 8.98] {
        let mut w = world(false);
        w.edit(IVec3::new(8, 130, 8), Block::STONE, false);
        w.set_block(IVec3::new(8, 135, 8), Block::WATER);
        w.falling.push(FallingBlock::new(Block::concrete_powder(DyeColor::Red), DVec3::new(8.0, 140.5, 8.0), 40.0));
        let beside = vec![(DVec3::new(min_x, 133.0, 7.8), DVec3::new(min_x + 1.4, 133.5625, 9.2))];
        for _ in 0..60 {
            w.set_falling_solids(beside.clone());
            w.tick_falling(0.05);
        }
        assert!(w.falling.is_empty());
        assert_eq!(w.get_block(IVec3::new(8, 135, 8)), Some(Block::concrete(DyeColor::Red)), "boat from x {min_x}");
    }
}

/// v1.2 integration (review S8): the clip takes sources only, so fast
/// powder crossing flowing water beside a boat's edge falls on through it.
#[test]
fn fast_concrete_powder_passes_flowing_water() {
    use crate::color::DyeColor;
    let mut w = world(false);
    w.edit(IVec3::new(8, 130, 8), Block::STONE, false);
    let flowing = (24..=31).map(Block).find(|b| b.water_level().is_some_and(|l| l > 0)).expect("a flowing water state");
    w.set_block(IVec3::new(8, 135, 8), flowing);
    w.falling.push(FallingBlock::new(Block::concrete_powder(DyeColor::Red), DVec3::new(8.0, 140.5, 8.0), 40.0));
    let edge = vec![(DVec3::new(8.98, 133.0, 7.8), DVec3::new(10.38, 133.5625, 9.2))];
    for _ in 0..60 {
        w.set_falling_solids(edge.clone());
        w.tick_falling(0.05);
    }
    assert_ne!(w.get_block(IVec3::new(8, 135, 8)), Some(Block::concrete(DyeColor::Red)));
}

/// `HoneyBlock.entityInside` for a falling block: one off the grid, its box
/// in the honey block's side gap and falling fast, slides at
/// `doSlideMovement`'s speed, less the tick's air drag, and its fall resets.
#[test]
fn a_falling_block_slides_down_honey() {
    for honey in [true, false] {
        let mut w = world(false);
        w.edit(IVec3::new(9, 140, 8), if honey { Block::HONEY_BLOCK } else { Block::AIR }, false);
        let mut f = FallingBlock::new(Block::SAND, DVec3::new(8.05, 140.5, 8.0), 10.0);
        f.from_y = 150.0;
        w.falling.push(f);
        w.tick_falling(0.05);
        let f = &w.falling[0];
        if honey {
            let slide = (0.05 + 0.08) * f64::from(0.98_f32) * 0.98 * 20.0;
            assert!((f.motion().y + slide).abs() < 1e-9, "{:?}", f.motion());
            assert_eq!(f.from_y, f.pos.y, "its fall resets");
        } else {
            assert!((f.motion().y + (10.0 + 0.04 * 20.0) * 0.98).abs() < 1e-9, "{:?}", f.motion());
            assert_eq!(f.from_y, 150.0);
        }
    }
}

/// `FlowingFluid`: the heavy core is a waterloggable block
/// (`LiquidBlockContainer`), so flowing water and lava never wash it away
/// (`canHoldSpecificFluid`: `canPlaceLiquid` takes source water only), and
/// a water source forming in its cell between two sources waterlogs it.
#[test]
fn flowing_fluids_leave_the_heavy_core_and_sources_waterlog_it() {
    use super::heavy_core::{HEAVY_CORE, WATERLOGGED};
    let floor = 140;
    let fresh = || {
        let mut w = world(false);
        for x in 0..16 {
            for z in 0..16 {
                w.edit(IVec3::new(x, floor, z), Block::STONE, false);
            }
        }
        w
    };
    let settle = |w: &mut World| {
        for _ in 0..80 {
            w.tick_fluids(0.25);
        }
    };
    let core = IVec3::new(8, floor + 1, 8);
    for fluid in [Block::WATER, Block::LAVA] {
        let mut w = fresh();
        w.set_block(core, HEAVY_CORE);
        // A source two blocks off: its flow reaches the core's cell.
        w.set_block(core - IVec3::X * 2, fluid);
        w.set_block(core + IVec3::Y * 2, fluid);
        settle(&mut w);
        assert!(w.get_block(core - IVec3::X).is_some_and(Block::is_fluid), "{fluid:?} flowed up to it");
        assert_eq!(w.get_block(core), Some(HEAVY_CORE), "{fluid:?} leaves it dry and in place");
    }
    let mut w = fresh();
    w.set_block(core, HEAVY_CORE);
    w.set_block(core - IVec3::X, Block::WATER);
    w.set_block(core + IVec3::X, Block::WATER);
    settle(&mut w);
    assert_eq!(w.get_block(core), Some(WATERLOGGED), "a new source waterlogs it");
}

/// v1.10 Track 5 (UX-02): fluid replacing fluid destroys nothing. In Java
/// 26.4 `FlowingFluid.spreadTo` calls `destroyBlock` only for a block that
/// isn't air, and `canBeReplacedWith` never lets water spread into water
/// (lava meeting water hardens first), so stronger flow reaching weaker
/// flow posts no `block_destroy` and plays no break effects; a torch in
/// the way does (v1.9 Track 6).
#[test]
fn fluid_reshaping_fluid_posts_no_block_destroy() {
    let floor = 140;
    let mut w = world(false);
    w.set_entity_listeners(true);
    for x in 0..16 {
        for z in 0..16 {
            w.edit(IVec3::new(x, floor, z), Block::STONE, false);
        }
    }
    let settle = |w: &mut World| {
        for _ in 0..80 {
            w.tick_fluids(0.25);
        }
    };
    let source = IVec3::new(4, floor + 1, 8);
    w.set_block(source, Block::WATER);
    settle(&mut w);
    let reach = source + IVec3::X * 4;
    assert!(w.get_block(reach).is_some_and(Block::is_water), "the flow spread");
    w.take_entity_game_events();
    w.take_break_sounds();
    // A second source beyond the flow's edge: its stronger flow reshapes
    // the weaker flowing water between them.
    w.set_block(source + IVec3::X * 6, Block::WATER);
    settle(&mut w);
    let destroyed = w
        .take_entity_game_events()
        .into_iter()
        .filter(|e| e.event == super::vibration::GameEvent::BlockDestroy)
        .count();
    assert_eq!(destroyed, 0, "no fluid destroyed fluid");
    assert!(w.take_break_sounds().is_empty());
    // A torch put in the flow's way breaks with `block_destroy` and its
    // effects.
    let torch = source - IVec3::X * 2;
    w.set_block(torch, Block::TORCH);
    w.take_entity_game_events();
    settle(&mut w);
    assert!(w.get_block(torch).is_some_and(Block::is_water));
    let events = w.take_entity_game_events();
    assert!(
        events
            .iter()
            .any(|e| e.event == super::vibration::GameEvent::BlockDestroy && e.pos.floor().as_ivec3() == torch)
    );
    assert_eq!(w.take_break_sounds(), [(torch, Block::TORCH)]);
}
