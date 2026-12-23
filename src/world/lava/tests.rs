//! Lava's reach, speed, slope search and hardening against Java 26.4.1's
//! `LavaFluid`, `FlowingFluid` and `LiquidBlock`.
use super::*;
use crate::world::overworld_blocks::BLUE_ICE;
use crate::world::{chunk::ChunkData, nether_biome_blocks::SOUL_SOIL, terrain::Dimension, terrain::Generator};
use std::sync::Arc;

const FLOOR: i32 = 70;

/// Air with a netherrack floor over 48 blocks square around the origin.
fn plain(dimension: Dimension) -> World {
    let mut w = World::new_headless(Arc::new(Generator::for_dimension(5, dimension)), Default::default(), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            for y in w.generator.dimension.chunk_rows() {
                w.insert_chunk(IVec3::new(x, y, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
        }
    }
    for x in -20..=20 {
        for z in -20..=20 {
            w.edit(IVec3::new(x, FLOOR, z), Block::NETHERRACK, false);
        }
    }
    w
}

/// A block whose fluid is a water source.
fn wet_slab() -> Block {
    Block::slab_of(Block::STONE).unwrap().with_water(true)
}

fn at(w: &World, x: i32, z: i32) -> Block {
    w.get_block(IVec3::new(x, FLOOR + 1, z)).unwrap()
}

/// Runs `n` fluid ticks of five game ticks each.
fn run(w: &mut World, n: u32) {
    for _ in 0..n {
        w.tick_fluids(0.25);
    }
}

#[test]
fn every_level_is_a_state_and_old_states_keep_theirs() {
    // `LiquidBlock.LEVEL` 1..=7; worlds before v1.14 hold 38, 39 and 40 for
    // levels 2, 4 and 6.
    let ids: Vec<u16> = (1..=7).map(|l| Block::flowing_lava(l).0).collect();
    assert_eq!(ids, [32700, 38, 32701, 39, 32702, 40, 32703]);
    for l in 1..=7 {
        let b = Block::flowing_lava(l);
        assert_eq!((b.fluid(), b.fluid_level(), b.name()), (Some(Fluid::Lava), Some(l), "flowing lava"));
        assert!(b.is_lava() && b.is_replaceable() && !b.is_solid() && !b.is_targetable());
        assert_eq!((b.emission(), b.drop()), (15, None));
        // `FlowingFluid.getOwnHeight`: the amount over nine.
        let cell = crate::player::fluid::fluid_at(b).unwrap();
        assert_eq!((cell.amount, cell.source, cell.falling), (8 - l, false, false));
        assert_eq!(crate::commands::blocks::java_id(b), "lava");
        assert_eq!(
            crate::commands::blocks::properties(b),
            [("level", ["1", "2", "3", "4", "5", "6", "7"][l as usize - 1])]
        );
        let level = l.to_string();
        assert_eq!(crate::commands::blocks::with_property(Block::LAVA, "level", &level), Some(b));
    }
}

#[test]
fn nether_lava_runs_seven_blocks_one_every_ten_ticks() {
    let mut w = plain(Dimension::Nether);
    w.set_block(IVec3::new(0, FLOOR + 1, 0), Block::LAVA);
    let mut reached = Vec::new();
    for tick in 1..=40 {
        run(&mut w, 1);
        let far = (1..=10).take_while(|&x| at(&w, x, 0).is_lava()).count();
        if far > reached.len() {
            reached.push(tick);
        }
    }
    // `getTickDelay` 10 and `getDropOff` 1: seven blocks, two fluid ticks
    // (ten game ticks) each.
    assert_eq!(reached, [2, 4, 6, 8, 10, 12, 14]);
    for x in 1..=7 {
        assert_eq!(at(&w, x, 0), Block::flowing_lava(x as u8), "{x}");
    }
    assert_eq!(at(&w, 8, 0), Block::AIR);
    assert_eq!(at(&w, 3, 4), Block::flowing_lava(7), "a diamond");
    // Without its source it dries up.
    w.set_block(IVec3::new(0, FLOOR + 1, 0), Block::AIR);
    run(&mut w, 60);
    assert!((-10..=10).all(|x| (-10..=10).all(|z| at(&w, x, z) == Block::AIR)));
}

#[test]
fn overworld_lava_runs_three_blocks_one_every_thirty_ticks() {
    for dimension in [Dimension::Overworld, Dimension::End] {
        let mut w = plain(dimension);
        w.set_block(IVec3::new(0, FLOOR + 1, 0), Block::LAVA);
        let mut reached = Vec::new();
        for tick in 1..=40 {
            run(&mut w, 1);
            let far = (1..=10).take_while(|&x| at(&w, x, 0).is_lava()).count();
            if far > reached.len() {
                reached.push(tick);
            }
        }
        // `getTickDelay` 30 and `getDropOff` 2.
        assert_eq!(reached, [6, 12, 18], "{dimension:?}");
        assert_eq!([1, 2, 3].map(|x| at(&w, x, 0).fluid_level()), [Some(2), Some(4), Some(6)]);
        assert_eq!(at(&w, 4, 0), Block::AIR);
    }
}

/// Whether lava at the origin runs straight to a hole `far` blocks east.
fn seeks(dimension: Dimension, far: i32, fluid: Block) -> bool {
    let mut w = plain(dimension);
    w.edit(IVec3::new(far, FLOOR, 0), Block::AIR, false);
    w.set_block(IVec3::new(0, FLOOR + 1, 0), fluid);
    run(&mut w, 7);
    assert!(at(&w, 1, 0).is_fluid(), "it runs at all");
    let elsewhere = [(-1, 0), (0, 1), (0, -1)].iter().any(|&(x, z)| at(&w, x, z).is_fluid());
    !elsewhere
}

#[test]
fn fluid_looks_for_drops_as_far_as_java() {
    // `getSlopeFindDistance`: the pass that finds a hole beside the cell
    // next to the fluid is the first, so 2 reaches three blocks out and 4
    // reaches five.
    for (dimension, fluid, reach) in [
        (Dimension::Overworld, Block::LAVA, 3),
        (Dimension::End, Block::LAVA, 3),
        (Dimension::Nether, Block::LAVA, 5),
        (Dimension::Overworld, Block::WATER, 5),
    ] {
        for far in 1..=6 {
            assert_eq!(seeks(dimension, far, fluid), far <= reach, "{dimension:?} {} {far}", fluid.name());
        }
    }
}

#[test]
fn lava_over_soul_soil_beside_blue_ice_is_basalt() {
    let p = IVec3::new(0, FLOOR + 1, 0);
    let beside = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
    for lava in [Block::LAVA, Block::FALLING_LAVA, Block::flowing_lava(1), Block::flowing_lava(4)] {
        for ice in beside.into_iter().chain([IVec3::Y]) {
            let mut w = plain(Dimension::Overworld);
            w.set_block(p - IVec3::Y, SOUL_SOIL);
            w.set_block(p + ice, BLUE_ICE);
            w.set_block(p, lava);
            run(&mut w, 1);
            assert_eq!(w.get_block(p), Some(Block::BASALT), "{} beside {ice}", lava.name());
        }
    }
    // Neither half is enough on its own, and soul sand isn't soul soil.
    for (below, ice) in
        [(Block::NETHERRACK, BLUE_ICE), (Block::SOUL_SAND, BLUE_ICE), (SOUL_SOIL, crate::world::gadgets::PACKED_ICE)]
    {
        let mut w = plain(Dimension::Nether);
        w.set_block(p - IVec3::Y, below);
        w.set_block(p + IVec3::X, ice);
        w.set_block(p, Block::LAVA);
        run(&mut w, 4);
        assert_eq!(w.get_block(p), Some(Block::LAVA), "{} and {}", below.name(), ice.name());
    }
    // `POSSIBLE_FLOW_DIRECTIONS` looks up before north, and north before
    // south.
    for (ice, water, made) in [
        (IVec3::Y, IVec3::NEG_Z, Block::BASALT),
        (IVec3::NEG_Z, IVec3::Z, Block::BASALT),
        (IVec3::Z, IVec3::NEG_Z, Block::OBSIDIAN),
        (IVec3::X, IVec3::Y, Block::OBSIDIAN),
    ] {
        let mut w = plain(Dimension::Overworld);
        w.set_block(p - IVec3::Y, SOUL_SOIL);
        w.edit(p + ice, BLUE_ICE, false);
        w.edit(p + water, wet_slab(), false);
        w.set_block(p, Block::LAVA);
        run(&mut w, 1);
        assert_eq!(w.get_block(p), Some(made), "ice at {ice}, water at {water}");
    }
}

#[test]
fn a_basalt_generator_keeps_making_basalt() {
    // Lava beside a gap over soul soil, blue ice across it: each mined
    // block is replaced once the lava runs in again.
    let mut w = plain(Dimension::Nether);
    let gap = IVec3::new(0, FLOOR + 1, 0);
    for o in [IVec3::Z, IVec3::NEG_Z] {
        w.edit(gap + o, Block::STONE, false);
        w.edit(gap - IVec3::X + o, Block::STONE, false);
    }
    w.edit(gap - IVec3::X * 2, Block::STONE, false);
    w.edit(gap - IVec3::Y, SOUL_SOIL, false);
    w.edit(gap + IVec3::X, BLUE_ICE, false);
    w.set_block(gap - IVec3::X, Block::LAVA);
    for _ in 0..3 {
        run(&mut w, 4);
        assert_eq!(w.get_block(gap), Some(Block::BASALT));
        w.set_block(gap, Block::AIR);
        assert_eq!(w.get_block(gap), Some(Block::AIR));
    }
    assert_eq!(w.get_block(gap - IVec3::X), Some(Block::LAVA), "the source stays");
}

#[test]
fn lava_hardens_as_soon_as_it_reaches_water() {
    // `LiquidBlock.onPlace` and `neighborChanged`: not on lava's own tick.
    let mut w = plain(Dimension::Overworld);
    let p = IVec3::new(0, FLOOR + 1, 0);
    run(&mut w, 1);
    w.set_block(p, Block::LAVA);
    w.set_block(p + IVec3::X, wet_slab());
    run(&mut w, 1);
    assert_eq!(w.get_block(p), Some(Block::OBSIDIAN));
}

#[test]
fn loading_a_chunk_wakes_no_lava() {
    // Lava the generator or an older version left standing stays as it is
    // until something beside it changes.
    let mut w = plain(Dimension::Nether);
    let mut data = ChunkData::Uniform(Block::AIR);
    for x in 0..32 {
        for z in 0..32 {
            data.set(x, 3, z, Block::NETHERRACK);
        }
    }
    data.set(8, 4, 8, Block::LAVA);
    data.set(9, 4, 8, Block(38));
    data.set(10, 4, 8, Block(39));
    w.insert_chunk(IVec3::new(0, 1, 0), Arc::new(data), true);
    run(&mut w, 20);
    let row = |w: &World| (8..=16).map(|x| w.get_block(IVec3::new(x, 36, 8)).unwrap()).collect::<Vec<_>>();
    assert_eq!(row(&w)[..4], [Block::LAVA, Block(38), Block(39), Block::AIR]);
    // Woken, it runs as this Nether's lava does.
    w.set_block(IVec3::new(8, 36, 9), Block::STONE);
    run(&mut w, 30);
    let levels: Vec<_> = row(&w).iter().map(|b| b.fluid_level()).collect();
    assert_eq!(levels, [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), Some(7), None]);
}
