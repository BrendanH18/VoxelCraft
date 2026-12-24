use std::sync::Arc;

use super::*;
use crate::world::chunk::ChunkData;
use crate::world::growth_states::cactus;
use crate::world::terrain::Generator;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
    for y in w.generator.dimension.chunk_rows() {
        for x in -1..=1 {
            for z in -1..=1 {
                w.insert_chunk(IVec3::new(x, y, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
        }
    }
    w
}

const P: IVec3 = IVec3::new(10, 100, 10);

fn kind(w: &World, p: IVec3) -> Option<Leaf> {
    w.get_block(p).and_then(leaf)
}

/// A log and a row of `n` natural leaves east of it.
fn row(w: &mut World, n: i32) {
    w.set_block(P, Block::LOG);
    for x in 1..=n {
        w.set_block(P + IVec3::X * x, Block::LEAVES);
    }
}

/// `LeavesBlock.updateDistance`: six steps from a log is near enough, seven
/// isn't. The row's seventh leaf never reached the log, and nothing took its
/// log away, so it stays as it is.
#[test]
fn leaves_that_lose_their_way_to_a_log_are_cut_off() {
    let mut w = world();
    row(&mut w, 7);
    w.tick_leaves();
    assert!((1..=7).all(|x| kind(&w, P + IVec3::X * x) == Some(Leaf::Natural)));
    // A leaf goes: those beyond it have no other way.
    w.set_block(P + IVec3::X * 2, Block::AIR);
    w.tick_leaves();
    assert_eq!(kind(&w, P + IVec3::X), Some(Leaf::Natural), "still beside the log");
    for x in 3..=6 {
        assert_eq!(kind(&w, P + IVec3::X * x), Some(Leaf::CutOff), "{x}");
    }
    assert_eq!(kind(&w, P + IVec3::X * 7), Some(Leaf::Natural), "it never had a way");
    // Another log within reach takes them back.
    w.set_block(P + IVec3::new(4, 1, 0), Block::SPRUCE_LOG);
    w.tick_leaves();
    for x in 3..=6 {
        assert_eq!(kind(&w, P + IVec3::X * x), Some(Leaf::Natural), "{x}");
    }
    // So does a leaf that closes the gap.
    w.set_block(P + IVec3::new(4, 1, 0), Block::AIR);
    w.tick_leaves();
    assert_eq!(kind(&w, P + IVec3::X * 3), Some(Leaf::CutOff));
    w.set_block(P + IVec3::X * 2, Block::LEAVES);
    w.tick_leaves();
    for x in 3..=6 {
        assert_eq!(kind(&w, P + IVec3::X * x), Some(Leaf::Natural), "{x}");
    }
}

/// A gap that leaves another way of at most six steps cuts nothing off.
#[test]
fn a_longer_way_round_still_counts() {
    let mut w = world();
    row(&mut w, 3);
    for x in 0..=3 {
        w.set_block(P + IVec3::new(x, 1, 0), Block::LEAVES);
    }
    w.tick_leaves();
    w.set_block(P + IVec3::X, Block::AIR);
    w.tick_leaves();
    assert!((2..=3).all(|x| kind(&w, P + IVec3::X * x) == Some(Leaf::Natural)));
    w.set_block(P + IVec3::Y, Block::AIR);
    w.tick_leaves();
    assert!((2..=3).all(|x| kind(&w, P + IVec3::X * x) == Some(Leaf::CutOff)));
}

/// Leaves no log ever held up (a hedge, a roof, a build from before v1.14)
/// stay when one of them goes; a log that goes beside them takes those
/// within five blocks of it, as before v1.14.
#[test]
fn hedges_without_a_log_only_go_with_a_log() {
    let mut w = world();
    for x in 0..=12 {
        w.set_block(P + IVec3::X * x, Block::LEAVES);
    }
    w.tick_leaves();
    w.set_block(P + IVec3::X * 6, Block::AIR);
    w.tick_leaves();
    let natural = |w: &World, r: std::ops::RangeInclusive<i32>| {
        r.filter(|x| kind(w, P + IVec3::X * *x) == Some(Leaf::Natural)).count()
    };
    assert_eq!((natural(&w, 0..=5), natural(&w, 7..=12)), (6, 6));
    w.set_block(P + IVec3::Y, Block::LOG);
    w.tick_leaves();
    w.set_block(P + IVec3::Y, Block::AIR);
    w.tick_leaves();
    assert_eq!((natural(&w, 0..=5), natural(&w, 7..=12)), (0, 6));
}

/// `getStateForPlacement` sets `persistent`: those leaves stay without a log
/// and pass on the way to one.
#[test]
fn persistent_leaves_stay_and_pass_the_way_on() {
    let mut w = world();
    row(&mut w, 4);
    let kept = placed(Block::LEAVES);
    assert_eq!(leaf(kept), Some(Leaf::Persistent));
    assert_eq!(placed(Block::STONE), Block::STONE);
    w.set_block(P + IVec3::X * 2, kept);
    w.tick_leaves();
    assert_eq!(kind(&w, P + IVec3::X * 3), Some(Leaf::Natural));
    w.set_block(P, Block::AIR);
    w.tick_leaves();
    assert_eq!(w.get_block(P + IVec3::X * 2), Some(kept));
    for x in [1, 3, 4] {
        assert_eq!(kind(&w, P + IVec3::X * x), Some(Leaf::CutOff), "{x}");
    }
    for _ in 0..50 {
        w.random_tick(P + IVec3::X * 2);
    }
    assert_eq!(w.get_block(P + IVec3::X * 2), Some(kept));
}

/// `randomTick`: a cut-off leaf goes on its first one and drops what a broken
/// leaf does; its water stays. The others' never do anything.
#[test]
fn only_cut_off_leaves_go_by_random_ticks() {
    let mut w = world();
    let wet = with_leaf(Block::LEAVES.with_water(true), Leaf::CutOff);
    let mut drops = 0;
    for i in 0..400 {
        w.edit_exact(P, with_leaf(Block::LEAVES, Leaf::CutOff), false);
        w.drops.clear();
        w.random_tick(P);
        assert_eq!(w.get_block(P), Some(Block::AIR), "{i}");
        drops += usize::from(!w.drops.is_empty());
    }
    // A sapling 1 in 20, sticks 1 in 50, an apple 1 in 200: 7.4% have one.
    assert!((12..=55).contains(&drops), "{drops}");
    w.edit_exact(P, wet, false);
    w.random_tick(P);
    assert_eq!(w.get_block(P), Some(Block::WATER));
    w.edit_exact(P, Block::LEAVES, false);
    for _ in 0..50 {
        w.random_tick(P);
    }
    assert_eq!(w.get_block(P), Some(Block::LEAVES));
}

/// A cut-off leaf placed by a command stays only beside a log, as Java's
/// default `oak_leaves` does.
#[test]
fn a_leaf_placed_at_distance_seven_is_looked_at_again() {
    let mut w = world();
    let cut_off = with_leaf(Block::LEAVES, Leaf::CutOff);
    w.set_block(P, Block::LOG);
    w.set_block_by_command(P + IVec3::X, cut_off);
    w.set_block_by_command(P + IVec3::X * 9, cut_off);
    w.tick_leaves();
    assert_eq!(kind(&w, P + IVec3::X), Some(Leaf::Natural));
    assert_eq!(kind(&w, P + IVec3::X * 9), Some(Leaf::CutOff));
}

/// `#logs` holds the Nether's stems, wood and stripped logs too.
#[test]
fn every_log_of_javas_holds_leaves() {
    for id in ["oak_log", "crimson_stem", "warped_hyphae", "stripped_oak_wood", "stripped_warped_stem", "mangrove_log"]
    {
        assert!(prevents_decay(crate::java_registry::block(id, "").unwrap()), "{id}");
    }
    assert!(!prevents_decay(cactus(3)) && !prevents_decay(Block::PLANKS));
}

/// Felling a wood is spread over ticks, and a save settles what is left.
#[test]
fn a_large_change_is_spread_over_ticks() {
    let mut w = world();
    for x in 0..24 {
        for z in 0..24 {
            let log = x % 4 == 0 && z % 4 == 0;
            for y in 0..8 {
                w.edit_exact(P + IVec3::new(x - 12, y, z - 12), if log { Block::LOG } else { Block::LEAVES }, false);
            }
        }
    }
    w.finish_leaves();
    for x in (0..24).step_by(4) {
        for z in (0..24).step_by(4) {
            for y in 0..8 {
                w.edit_exact(P + IVec3::new(x - 12, y, z - 12), Block::AIR, false);
            }
        }
    }
    let waiting = w.leaves.len();
    assert_eq!(waiting, 6 * 6 * 8);
    w.tick_leaves();
    assert!((1..waiting).contains(&w.leaves.len()), "some are left for the next tick");
    w.finish_leaves();
    assert_eq!((w.leaves.len(), w.leaves.gone.len()), (0, 0));
    for x in 0..24 {
        for z in 0..24 {
            for y in 0..8 {
                let p = P + IVec3::new(x - 12, y, z - 12);
                assert_ne!(kind(&w, p), Some(Leaf::Natural), "{p}");
            }
        }
    }
}

/// Every tree a sapling grows holds its own leaves, but for those Java's
/// `updateLeaves` leaves at distance 7, which go at once.
#[test]
fn grown_trees_keep_their_leaves_until_their_logs_go() {
    use crate::world::overworld_blocks as ob;
    for sapling in [Block::OAK_SAPLING, Block::BIRCH_SAPLING, Block::ACACIA_SAPLING, ob::CHERRY_SAPLING] {
        let mut w = world();
        for x in -3..=3 {
            for z in -3..=3 {
                w.set_block(P + IVec3::new(x, -1, z), Block::GRASS);
            }
        }
        w.set_block(P, sapling);
        assert!((0..40).any(|_| w.grow_tree(P)), "{}", sapling.name());
        w.finish_leaves();
        let cells = |w: &World, f: &dyn Fn(Block) -> bool| -> Vec<IVec3> {
            let box_ = |r: i32| -r..=r;
            box_(9)
                .flat_map(|x| box_(9).flat_map(move |z| (0..20).map(move |y| P + IVec3::new(x, y, z))))
                .filter(|&p| w.get_block(p).is_some_and(f))
                .collect()
        };
        let natural = cells(&w, &|b| leaf(b) == Some(Leaf::Natural));
        assert!(natural.len() > 30, "{}: {}", sapling.name(), natural.len());
        for p in cells(&w, &Block::is_log) {
            w.set_block(p, Block::AIR);
        }
        w.finish_leaves();
        assert!(cells(&w, &|b| leaf(b) == Some(Leaf::Natural)).is_empty(), "{}", sapling.name());
        for p in cells(&w, &|b| leaf(b) == Some(Leaf::CutOff)) {
            w.random_tick(p);
        }
        assert!(cells(&w, &Block::is_leaves).is_empty(), "{}", sapling.name());
    }
}

/// Commands and packs name both properties, `distance` as far as it is known,
/// and `/setblock oak_leaves` gives Java's default leaf, which goes unless it
/// reaches a log.
#[test]
fn commands_place_and_name_every_kind_of_leaf() {
    use crate::commands::{blocks, reader::Reader};
    let named = |text: &str| blocks::BlockArg::parse(&mut Reader::new(text, &[])).unwrap_or_else(|e| panic!("{e:?}")).0;
    for (asked, kind, kept) in [
        ("oak_leaves", Leaf::CutOff, "distance=7,persistent=false,waterlogged=false"),
        ("oak_leaves[distance=3]", Leaf::Natural, "distance=6,persistent=false,waterlogged=false"),
        ("cherry_leaves[persistent=true]", Leaf::Persistent, "persistent=true,waterlogged=false"),
        ("cherry_leaves[persistent=true,distance=2]", Leaf::Persistent, "persistent=true,waterlogged=false"),
        ("mangrove_leaves[persistent=true,waterlogged=true]", Leaf::Persistent, "persistent=true,waterlogged=true"),
    ] {
        let b = named(asked);
        assert_eq!(leaf(b), Some(kind), "{asked}");
        let text: Vec<_> = blocks::properties(b).iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(text.join(","), kept, "{asked}");
    }
    let mut w = world();
    w.set_block(P, Block::LOG);
    for x in [1, 9] {
        w.set_block_by_command(P + IVec3::X * x, named("oak_leaves"));
    }
    w.tick_leaves();
    for x in [1, 9] {
        w.random_tick(P + IVec3::X * x);
    }
    assert_eq!(kind(&w, P + IVec3::X), Some(Leaf::Natural));
    assert_eq!(w.get_block(P + IVec3::X * 9), Some(Block::AIR));
}

/// Each group clears the blocks it may read, so single leaves going all over
/// the place are spread over ticks too.
#[test]
fn scattered_changes_are_spread_over_ticks() {
    let mut w = world();
    let cells: Vec<IVec3> = (0..10)
        .flat_map(|x| (0..10).flat_map(move |y| (0..10).map(move |z| P + IVec3::new(x - 4, y - 5, z - 4) * 8)))
        .collect();
    for &p in &cells {
        w.edit_exact(p, Block::LEAVES, false);
    }
    w.finish_leaves();
    for &p in &cells {
        w.edit_exact(p, Block::AIR, false);
    }
    assert_eq!(w.leaves.len(), cells.len());
    w.tick_leaves();
    assert!(w.leaves.len() > cells.len() / 2, "{} left", w.leaves.len());
    for _ in 0..cells.len() {
        w.tick_leaves();
    }
    assert_eq!((w.leaves.len(), w.leaves.gone.len()), (0, 0));
}

/// `/place feature` and `/fill` over the logs, wherever the tree stands in
/// the groups, with leaves going while other groups still wait.
#[test]
fn a_tree_that_lost_its_logs_keeps_no_leaf() {
    let mut left = Vec::new();
    for name in ["jungle_tree", "fancy_oak", "cherry", "mega_jungle_tree", "dark_oak", "mangrove", "azalea_tree"] {
        for at in 0..8 {
            let mut w = world();
            let foot = P + IVec3::new(at, at * 3 % 8, 7 - at);
            for x in -6..=6 {
                for z in -6..=6 {
                    w.edit_exact(foot + IVec3::new(x, -1, z), Block::GRASS, false);
                }
            }
            if !(0..40).any(|_| w.place_feature(name, foot) == Some(true)) {
                panic!("{name} didn't grow");
            }
            let cells: Vec<IVec3> = (0..45)
                .flat_map(|y| (-16..=16).flat_map(move |z| (-16..=16).map(move |x| foot + IVec3::new(x, y, z))))
                .filter(|&p| w.get_block(p).is_some_and(|b| is_leaf(b) || prevents_decay(b)))
                .collect();
            assert!(cells.len() > 30, "{name}: {}", cells.len());
            w.finish_leaves();
            for &p in &cells {
                if w.get_block(p).is_some_and(prevents_decay) {
                    w.place_by_command(p, Block::AIR, false);
                }
            }
            while w.leaves.len() > 0 {
                w.tick_leaves();
                for &p in &cells {
                    if kind(&w, p) == Some(Leaf::CutOff) {
                        w.random_tick(p);
                    }
                }
            }
            let n = cells.iter().filter(|&&p| kind(&w, p).is_some()).count();
            if n > 0 {
                left.push(format!("{name} {at}: {n}"));
            }
        }
    }
    assert!(left.is_empty(), "{left:?}");
}

/// A change whose leaves wait (a frozen game's, or one of the tick in which
/// the player left) is settled before the chunk of the change, or of the
/// leaves, goes. In Java their scheduled ticks are saved with the chunk.
#[test]
fn leaves_waiting_as_their_chunk_unloads_are_cut_off() {
    use crate::world::region::RegionStore;
    use glam::IVec2;
    let ground = 64;
    let (near, far) = (IVec2::ZERO, IVec2::X);
    // The log on one side of the chunks' border, two leaves on the other.
    let log = IVec3::new(31, 80, 10);
    for gone in [near, far] {
        for stored in [true, false] {
            let dir = std::env::temp_dir().join(format!(
                "voxelcraft-leaves-unload-{}-{}-{stored}",
                std::process::id(),
                gone.x
            ));
            let _ = std::fs::remove_dir_all(&dir);
            let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
            if stored {
                w.attach_regions(RegionStore::open(&dir, true).unwrap().0, Some(Default::default()), 0, true);
            }
            for c in [near, far] {
                w.load_test_column(c, ground);
            }
            w.set_block(log, Block::LOG);
            (1..=2).for_each(|x| _ = w.set_block(log + IVec3::X * x, Block::LEAVES));
            w.tick_leaves();
            // Far away another change waits, which the unloading leaves be.
            let other = IVec3::new(1, 80, 30) - IVec3::X * 64;
            w.load_test_column(IVec2::new(-2, 0), ground);
            w.set_block(other, Block::LOG);
            w.set_block(other, Block::AIR);
            w.set_block(log, Block::AIR);
            w.unload_test_column(gone);
            assert_eq!(w.leaves.len(), 1, "only the far one still waits");
            w.load_test_column(gone, ground);
            assert_eq!(w.get_block(log), Some(Block::AIR));
            for x in 1..=2 {
                assert_eq!(kind(&w, log + IVec3::X * x), Some(Leaf::CutOff), "{gone} {stored} {x}");
            }
            drop(w);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
