use std::sync::Arc;

use glam::{DVec3, IVec3};

use super::*;
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::world::chunk::{ChunkData, chunk_of};
use crate::world::terrain::Generator;

const P: IVec3 = IVec3::new(4, 145, 8);

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    w
}

/// A pool: stone floor with `base` at `P` and `height` water sources above it.
fn pool(base: Block, height: i32) -> World {
    let mut w = world();
    for dx in -3..=3 {
        for dz in -3..=3 {
            w.edit(P + IVec3::new(dx, -1, dz), Block::STONE, false);
        }
    }
    w.edit(P, base, false);
    for y in 1..=height {
        w.edit(P + IVec3::Y * y, Block::WATER, false);
    }
    w
}

fn run(w: &mut World, ticks: usize) {
    for _ in 0..ticks {
        for _ in 0..5 {
            w.tick_redstone();
        }
        w.tick_fluids(0.25);
    }
}

#[test]
fn a_column_is_water_for_every_fluid_rule() {
    for b in [UP, DOWN] {
        assert!(b.is_water() && b.is_fluid() && !b.is_lava());
        assert_eq!(
            (b.fluid(), b.fluid_level(), b.water_level()),
            (Some(crate::world::block::Fluid::Water), Some(0), Some(0))
        );
        assert_eq!(b.fluid_drop(), Block::WATER.fluid_drop());
        assert!(b.holds_water() && b.is_replaceable() && !b.is_solid() && !b.is_targetable());
        assert_eq!(b.name(), "bubble column");
        assert_eq!(b.kind(), crate::world::block::RenderKind::Translucent);
    }
    assert_ne!(UP.info().tex[0], DOWN.info().tex[0]);
    assert!(drags(DOWN) && !drags(UP));
    assert_eq!(column_above(Block::SOUL_SAND), Some(UP));
    assert_eq!(column_above(Block::MAGMA), Some(DOWN));
    assert_eq!(column_above(Block::STONE), None);
}

#[test]
fn soul_sand_and_magma_start_columns_through_every_water_source_above() {
    for (base, column) in [(Block::SOUL_SAND, UP), (Block::MAGMA, DOWN)] {
        let mut w = pool(base, 5);
        w.edit(P + IVec3::Y * 6, Block::flowing_water(3), false);
        run(&mut w, 3);
        for _ in 0..4 {
            w.tick_redstone();
        }
        assert_eq!(w.get_block(P + IVec3::Y), Some(Block::WATER), "the column takes 20 block ticks");
        w.tick_redstone();
        for y in 1..=5 {
            assert_eq!(w.get_block(P + IVec3::Y * y), Some(column), "{base:?} y+{y}");
        }
        assert_eq!(w.get_block(P + IVec3::Y * 6), Some(Block::flowing_water(3)), "flowing water is no column");
        assert_eq!(w.get_block(P), Some(base));
    }
}

#[test]
fn water_that_is_not_a_source_over_the_base_makes_no_column() {
    let mut w = pool(Block::SOUL_SAND, 0);
    w.edit(P + IVec3::Y, Block::flowing_water(2), false);
    w.edit(P + IVec3::Y * 2, Block::AIR, false);
    run(&mut w, 3);
    assert_eq!(w.get_block(P + IVec3::Y), Some(Block::flowing_water(2)));
}

#[test]
fn water_checks_its_base_on_notifications_and_skips_non_sources_at_tick_time() {
    let p = P + IVec3::Y;
    let mut w = pool(Block::STONE, 1);
    w.place_by_command(P, Block::SOUL_SAND, true);
    run(&mut w, 5);
    assert_eq!(w.get_block(p), Some(Block::WATER));
    // A shape update from the side alone doesn't run LiquidBlock.neighborChanged.
    w.place_by_command(p + IVec3::X, Block::STONE, false);
    run(&mut w, 5);
    assert_eq!(w.get_block(p), Some(Block::WATER));
    w.edit(p + IVec3::X, Block::DIRT, false);
    run(&mut w, 4);
    assert_eq!(w.get_block(p), Some(UP));
    // A shape update from below suffices even with no notification.
    let mut w = pool(Block::STONE, 1);
    w.place_by_command(P, Block::MAGMA, false);
    run(&mut w, 4);
    assert_eq!(w.get_block(p), Some(DOWN));
    let mut w = pool(Block::SOUL_SAND, 1);
    w.place_by_command(p, Block::flowing_water(2), true);
    run(&mut w, 5);
    assert_eq!(w.get_block(p), Some(Block::flowing_water(2)));
}

#[test]
fn a_column_follows_its_base_and_the_water_above() {
    let mut w = pool(Block::SOUL_SAND, 3);
    run(&mut w, 4);
    assert_eq!(w.get_block(P + IVec3::Y * 3), Some(UP));
    // New water on top joins the column.
    w.edit(P + IVec3::Y * 4, Block::WATER, false);
    for _ in 0..4 {
        w.tick_redstone();
    }
    assert_eq!(w.get_block(P + IVec3::Y * 4), Some(Block::WATER));
    w.tick_redstone();
    assert_eq!(w.get_block(P + IVec3::Y * 4), Some(UP));
    // Swapping the base reverses it for the whole column.
    w.edit(P, Block::MAGMA, false);
    run(&mut w, 2);
    assert!((1..=4).all(|y| w.get_block(P + IVec3::Y * y) == Some(DOWN)));
    // A block in the middle cuts the column above it back to water.
    w.edit(P + IVec3::Y * 2, Block::STONE, false);
    run(&mut w, 2);
    assert_eq!(w.get_block(P + IVec3::Y), Some(DOWN));
    assert_eq!(w.get_block(P + IVec3::Y * 3), Some(Block::WATER));
    assert_eq!(w.get_block(P + IVec3::Y * 4), Some(Block::WATER));
    // Breaking the base turns the rest back into water.
    w.edit(P + IVec3::Y * 2, Block::WATER, false);
    w.edit(P, Block::STONE, false);
    run(&mut w, 2);
    assert!((1..=4).all(|y| w.get_block(P + IVec3::Y * y) == Some(Block::WATER)));
    assert_eq!(w.active_fluids(), 0, "the work queue drains");
}

#[test]
fn buckets_take_a_column_cell_as_water_and_the_rest_reverts() {
    let mut w = pool(Block::SOUL_SAND, 3);
    run(&mut w, 4);
    let taken = crate::survival_items::bucket::pick_up(&mut w, P + IVec3::Y).unwrap();
    assert_eq!(taken, (Item::WATER_BUCKET, Block::WATER));
    assert_eq!(w.get_block(P + IVec3::Y), Some(Block::AIR));
    run(&mut w, 2);
    assert_eq!(w.get_block(P + IVec3::Y * 2), Some(Block::WATER), "no base, no column");
}

#[test]
fn flow_treats_a_column_cell_as_a_source() {
    let mut w = pool(Block::SOUL_SAND, 1);
    run(&mut w, 4);
    assert_eq!(w.get_block(P + IVec3::Y), Some(UP));
    let beside = P + IVec3::Y + IVec3::X;
    // A floor on every side: with a drop at one, none would go to the others.
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        w.edit(P + d, Block::STONE, false);
    }
    w.wake_fluids(P + IVec3::Y);
    run(&mut w, 3);
    assert_eq!(w.get_block(beside), Some(Block::flowing_water(1)), "a column spreads like a source");
    assert_eq!(w.get_block(P + IVec3::Y), Some(UP), "and stays a column");
}

#[test]
fn lava_hardens_beside_a_column_like_any_water() {
    let mut w = pool(Block::SOUL_SAND, 1);
    run(&mut w, 4);
    w.edit(P + IVec3::Y + IVec3::X, Block::LAVA, false);
    w.wake_fluids(P + IVec3::Y + IVec3::X);
    run(&mut w, 8);
    assert_eq!(w.get_block(P + IVec3::Y + IVec3::X), Some(Block::OBSIDIAN));
}

#[test]
fn a_block_set_over_a_column_leaves_no_water() {
    let mut w = pool(Block::SOUL_SAND, 2);
    run(&mut w, 4);
    w.set_block(P + IVec3::Y, Block::STONE);
    assert_eq!(w.get_block(P + IVec3::Y), Some(Block::STONE));
    // A waterloggable block keeps the column's water (`waterlog::carried`).
    w.set_block(P + IVec3::Y, Block::AIR);
    w.edit(P + IVec3::Y, UP, false);
    let fence = Block::from_name("oak_fence").unwrap();
    w.edit(P + IVec3::Y, fence, false);
    assert!(w.get_block(P + IVec3::Y).unwrap().is_waterlogged());
}

#[test]
fn entities_are_lifted_and_dragged_at_the_familiar_speeds() {
    assert_eq!(push(0.0, false, false), 0.06);
    assert_eq!(push(0.69, false, false), 0.7);
    assert_eq!(push(0.0, false, true), 0.1);
    assert_eq!(push(1.75, false, true), 1.8);
    assert_eq!(push(0.0, true, false), -0.03);
    assert_eq!(push(-0.29, true, false), -0.3);
    assert_eq!(push(-0.88, true, true), -0.9);

    let mut g = Grid::flat(0);
    g.set(IVec3::new(0, 0, 0), UP);
    g.set(IVec3::new(0, 1, 0), UP);
    let (min, max) = (DVec3::new(0.2, 0.0, 0.2), DVec3::new(0.8, 1.8, 0.8));
    // Two cells overlap the box; the top one has air above it.
    let dy = apply(|p| crate::physics::BlockSource::block(&g, p), min, max, 0.0).unwrap();
    assert!((dy - (0.06 + 0.1)).abs() < 1e-12);
    // Outside the column nothing happens.
    let (min, max) = (DVec3::new(3.2, 0.0, 0.2), DVec3::new(3.8, 1.8, 0.8));
    assert_eq!(apply(|p| crate::physics::BlockSource::block(&g, p), min, max, 0.0), None);
}

#[test]
fn a_player_rises_in_an_upward_column_and_sinks_in_a_downward_one() {
    for (column, rises) in [(UP, true), (DOWN, false)] {
        let mut g = Grid::flat(0);
        for y in -3..8 {
            g.set(IVec3::new(0, y, 0), column);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                g.set(IVec3::new(dx, y, dz), Block::WATER);
            }
        }
        let mut player = crate::player::Player::new(DVec3::new(0.5, 2.0, 0.5));
        player.flying = false;
        let start = player.pos.y;
        for _ in 0..20 {
            player.tick(crate::player::MoveInput::default(), &g);
        }
        assert_eq!(player.pos.y > start, rises, "{column:?}: {} from {start}", player.pos.y);
    }
}

#[test]
fn eyes_in_a_column_keep_their_air() {
    let mut g = Grid::flat(0);
    for y in 0..6 {
        g.set(IVec3::new(0, y, 0), UP);
    }
    let player = crate::player::Player::new(DVec3::new(0.5, 1.0, 0.5));
    assert!(player.head_in_water(&g), "still under water");
    assert!(player.eye_in_bubble_column(&g));
    let mut g = Grid::flat(0);
    for y in 0..6 {
        g.set(IVec3::new(0, y, 0), Block::WATER);
    }
    assert!(!player.eye_in_bubble_column(&g));
}

#[test]
fn generated_water_over_magma_and_soul_sand_seeds_columns() {
    let mut blocks = ChunkData::new_dense(Block::STONE);
    let at = |x: usize, y: usize, z: usize| crate::world::chunk::index(x, y, z);
    blocks[at(5, 10, 6)] = Block::MAGMA;
    blocks[at(5, 11, 6)] = Block::WATER;
    blocks[at(5, 12, 6)] = Block::WATER;
    blocks[at(9, 3, 9)] = Block::SOUL_SAND;
    blocks[at(9, 4, 9)] = Block::AIR;
    blocks[at(2, 20, 2)] = Block::MAGMA;
    blocks[at(2, 21, 2)] = Block::LAVA;
    let data = ChunkData::from_dense(blocks);
    let origin = IVec3::new(32, 64, 0);
    assert_eq!(seeds(&data, origin), vec![origin + IVec3::new(5, 11, 6)]);
    assert!(seeds(&ChunkData::Uniform(Block::WATER), origin).is_empty());

    // Installing the chunk queues the seed; the first tick builds the column.
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    let cpos = chunk_of(origin);
    w.insert_chunk(cpos, Arc::new(data), false);
    assert!(w.active_fluids() > 0);
    run(&mut w, 2);
    assert_eq!(w.get_block(origin + IVec3::new(5, 11, 6)), Some(DOWN));
    assert_eq!(w.get_block(origin + IVec3::new(5, 12, 6)), Some(DOWN));
}

#[test]
fn natural_underwater_magma_turns_all_five_sources_in_the_next_row_into_a_column() {
    use crate::world::terrain::{Dimension, Generation};
    let p = IVec3::new(108, 31, 68);
    let lower = chunk_of(p);
    let upper = lower + IVec3::Y;
    for generation in [Generation::V12, Generation::V13] {
        let g = Arc::new(Generator::with_generation(12345, Dimension::Overworld, generation));
        for [first, second] in [[lower, upper], [upper, lower]] {
            let mut w = World::new_headless(g.clone(), Default::default(), 2);
            assert!(w.load_chunk_now(first));
            assert!(!w.fluids.bubbles.contains(&(p + IVec3::Y)));
            assert!(w.load_chunk_now(second));
            assert_eq!(w.get_block(p), Some(Block::MAGMA));
            for i in 1..=5 {
                assert_eq!(w.get_block(p + IVec3::Y * i), Some(Block::WATER));
            }
            let cap = w.get_block(p + IVec3::Y * 6).unwrap();
            assert!(!can_exist_in(cap));
            assert!(w.fluids.bubbles.contains(&(p + IVec3::Y)));
            w.tick_fluids(0.25);
            for i in 1..=5 {
                assert_eq!(w.get_block(p + IVec3::Y * i), Some(DOWN));
            }
            assert_eq!(w.get_block(p + IVec3::Y * 6), Some(cap));
        }
    }
}

#[test]
fn generated_bases_on_the_last_layer_seed_the_row_above_in_either_order() {
    use crate::world::terrain::{Dimension, Generation};
    use crate::world::world_type::{FlatSettings, Layer, StructureSets, WorldKind, WorldOptions};

    let lower = IVec3::new(-2, -2, -1);
    let upper = lower + IVec3::Y;
    for (base, column) in [(Block::MAGMA, DOWN), (Block::SOUL_SAND, UP)] {
        let settings = FlatSettings {
            layers: vec![Layer::new(31, Block::STONE), Layer::new(1, base), Layer::new(2, Block::WATER)],
            structures: Some(StructureSets::NONE),
            ..Default::default()
        };
        let options = Arc::new(WorldOptions::new(WorldKind::Flat(settings)));
        let g = Arc::new(Generator::with_options(7, Dimension::Overworld, Generation::LATEST, options));
        for [first, second] in [[lower, upper], [upper, lower]] {
            let mut w = World::new_headless(g.clone(), Default::default(), 2);
            assert!(w.load_chunk_now(first));
            w.tick_fluids(0.25);
            assert!(w.fluids.bubbles.is_empty(), "no work queued for missing chunks");
            assert!(w.load_chunk_now(second));
            assert_eq!(w.fluids.bubbles.len(), 32 * 32);
            w.tick_fluids(0.25);
            for x in -64..-32 {
                for z in -32..0 {
                    let p = IVec3::new(x, -33, z);
                    assert_eq!(w.get_block(p), Some(base));
                    assert_eq!(w.get_block(p + IVec3::Y), Some(column));
                    assert_eq!(w.get_block(p + IVec3::Y * 2), Some(column));
                    assert_eq!(w.get_block(p + IVec3::Y * 3), Some(Block::AIR));
                }
            }
            assert!(w.fluids.bubbles.is_empty());
        }
    }
}

#[test]
fn a_column_reaching_a_late_row_only_continues_through_source_water() {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    let mut lower = ChunkData::Uniform(Block::STONE);
    lower.set(0, 30, 31, Block::MAGMA);
    lower.set(0, 31, 31, Block::WATER);
    lower.set(1, 31, 31, Block::SOUL_SAND);
    lower.set(2, 31, 31, Block::SOUL_SAND);
    w.insert_chunk(IVec3::NEG_Y, Arc::new(lower), false);
    w.tick_fluids(0.25);
    let p = IVec3::new(0, 0, 31);
    assert_eq!(w.get_block(p - IVec3::Y), Some(DOWN));
    let mut upper = ChunkData::Uniform(Block::STONE);
    upper.set(0, 0, 31, Block::WATER);
    upper.set(0, 1, 31, Block::flowing_water(3));
    upper.set(1, 0, 31, Block::flowing_water(2));
    upper.set(2, 0, 31, Block::WATER);
    w.insert_chunk(IVec3::ZERO, Arc::new(upper), false);
    assert_eq!(w.fluids.bubbles.len(), 2);
    w.tick_bubbles();
    assert_eq!(w.get_block(p), Some(DOWN));
    assert_eq!(w.get_block(p + IVec3::Y), Some(Block::flowing_water(3)));
    assert_eq!(w.get_block(p + IVec3::X), Some(Block::flowing_water(2)));
    assert_eq!(w.get_block(p + 2 * IVec3::X), Some(UP), "the unrelated base still seeds");
}

#[test]
fn a_record_without_blocks_regenerates_but_strict_edits_before_the_next_row_stay_idle() {
    use crate::world::{GeneratedChunk, InstallLight, redstone_order::flags::STRICT, region::ChunkRecord};
    let p = IVec3::new(15, 0, 4);
    for order in [[IVec3::NEG_Y, IVec3::ZERO], [IVec3::ZERO, IVec3::NEG_Y]] {
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        for c in order {
            let mut data = ChunkData::Uniform(Block::STONE);
            let (y, b) = if c.y < 0 { (31, Block::MAGMA) } else { (0, Block::WATER) };
            data.set(15, y, 4, b);
            data.set(16, y, 4, b);
            data.set(17, y, 4, b);
            let generated = GeneratedChunk::new(&w.generator, c, data);
            w.insert_generated(c, generated, Some(ChunkRecord::default()), InstallLight::Now);
            assert_eq!(w.chunks[&c].record, crate::world::RecordStatus::Present);
            if c == order[0] {
                let touched = p + IVec3::X + c;
                assert!(w.edit_exact_flags(touched, Block::AIR, STRICT));
                assert!(w.edit_exact_flags(touched, b, STRICT));
            }
        }
        assert_eq!(w.fluids.bubbles.len(), 2);
        let late = p + IVec3::X * 2 + order[1];
        let previous = w.get_block(late).unwrap();
        assert!(w.edit_exact_flags(late, Block::AIR, STRICT));
        assert!(w.edit_exact_flags(late, previous, STRICT));
        assert_eq!(w.fluids.bubbles.iter().copied().collect::<Vec<_>>(), [p]);
        w.tick_bubbles();
        assert_eq!(w.get_block(p), Some(DOWN));
        assert_eq!(w.get_block(p + IVec3::X), Some(Block::WATER));
        assert_eq!(w.get_block(p + IVec3::X * 2), Some(Block::WATER));
    }
}

#[test]
fn generation_masks_only_belong_to_valid_lines_of_the_owning_row() {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.load_bubble_edges("0,0,3,1|32,0,3,1|0,32,3,1|0,31,32,1|0,2,3,4|1,31,2,3", IVec3::ZERO);
    w.load_bubble_edges("0,-64,0,3|0,319,0,1|0,0,2,0|0,31,2,-1|0,31,2,1,0", IVec3::ZERO);
    assert_eq!(w.bubble_edges_to_string(), "0,0,3,1");
    assert_eq!(w.active_fluids(), 0);
}

#[test]
fn columns_save_and_reload() {
    let mut w = pool(Block::SOUL_SAND, 2);
    w.edit(P + IVec3::X * 2, Block::MAGMA, false);
    w.edit(P + IVec3::X * 2 + IVec3::Y, Block::WATER, false);
    run(&mut w, 4);
    let dir = std::env::temp_dir().join(format!("voxelcraft-bubble-{}", std::process::id()));
    let store = crate::world::storage::Storage::new(&dir);
    let cpos = chunk_of(P);
    let data = w.chunks.get(&cpos).unwrap().data.clone();
    store
        .save(&crate::world::storage::LevelInfo { seed: 7, player: None, props: Default::default() }, &[(cpos, data)])
        .unwrap();
    let loaded = store.load_chunks().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let l = crate::world::chunk::local_of(P);
    let get = |d: &ChunkData, dx: i32, dy: i32| d.get((l.x + dx) as usize, (l.y + dy) as usize, l.z as usize);
    let d = &loaded[&cpos];
    assert_eq!((get(d, 0, 1), get(d, 0, 2)), (UP, UP));
    assert_eq!(get(d, 2, 1), DOWN);
}

/// `cargo test --release --lib bubble_seed_scan_cost -- --ignored --nocapture`:
/// what the seed scan adds to generating real chunks.
#[test]
#[ignore]
fn bubble_seed_scan_cost() {
    let generator = Generator::new(11);
    let mut generated = Vec::new();
    let t = std::time::Instant::now();
    for cx in -4..4 {
        for cz in -4..4 {
            for cy in -2..5 {
                let pos = IVec3::new(cx, cy, cz);
                generated.push((pos, generator.generate(pos)));
            }
        }
    }
    let gen_time = t.elapsed();
    let t = std::time::Instant::now();
    let mut found = 0;
    for (pos, data) in &generated {
        found += seeds(data, *pos * crate::world::chunk::CHUNK_SIZE_I).len();
    }
    let scan = t.elapsed();
    println!(
        "BUBBLE chunks={} generate={:?} scan={:?} ({:.1}% of generation) seeds={found}",
        generated.len(),
        gen_time,
        scan,
        100.0 * scan.as_secs_f64() / gen_time.as_secs_f64()
    );
}
