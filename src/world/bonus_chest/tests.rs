use std::sync::Arc;

use glam::IVec2;

use super::*;
use crate::item::Item;
use crate::world::terrain::Generator;

fn world(seed: u64) -> World {
    World::new_headless(Arc::new(Generator::new(seed)), Default::default(), 2)
}

fn chunk16(p: IVec3) -> IVec2 {
    IVec2::new(p.x, p.z).div_euclid(IVec2::splat(16))
}

/// Java 26.4.1's `Util.toShuffledList(IntStream.rangeClosed(..), random)`
/// twice and a `nextLong` of `RandomSource.create(seed)`, run from its jar.
#[test]
fn columns_and_seed_are_drawn_as_java_draws_them() {
    let cases: [(i64, [i32; 16], [i32; 16], i64); 3] = [
        (
            42,
            [-1, -12, -16, -15, -9, -6, -2, -7, -14, -11, -8, -3, -4, -10, -13, -5],
            [34, 36, 33, 45, 46, 39, 32, 41, 40, 35, 42, 37, 47, 44, 38, 43],
            -7_482_923_245_497_525_943,
        ),
        (
            12345,
            [-4, -12, -13, -10, -14, -7, -3, -15, -16, -1, -2, -9, -8, -5, -6, -11],
            [40, 44, 38, 42, 32, 43, 37, 36, 41, 45, 46, 35, 39, 47, 34, 33],
            -5_671_795_673_574_091_253,
        ),
        (
            -7,
            [-14, -9, -3, -2, -11, -6, -8, -16, -5, -15, -7, -10, -13, -1, -4, -12],
            [35, 41, 37, 42, 36, 32, 34, 46, 47, 39, 43, 33, 45, 38, 44, 40],
            3_675_442_807_801_244_372,
        ),
    ];
    for (seed, xs, zs, long) in cases {
        let mut random = JavaRandom::new(seed);
        assert_eq!(shuffled(-16, &mut random), xs, "seed {seed}");
        assert_eq!(shuffled(32, &mut random), zs, "seed {seed}");
        assert_eq!(random.next_long(), long, "seed {seed}");
    }
}

/// In the spawn's chunk, on the ground, with its loot still to roll and a
/// torch on every side that holds one.
#[test]
fn a_chest_and_torches_stand_in_the_spawns_chunk() {
    let mut torches = 0;
    for seed in [1, 7, 42, 12345] {
        let mut w = world(seed);
        let spawn = w.generator.find_spawn();
        let at = w.place_bonus_chest(spawn).unwrap_or_else(|| panic!("seed {seed}: no chest"));
        assert_eq!(chunk16(at), chunk16(spawn), "seed {seed}");
        assert_eq!(w.get_block(at), Some(Block::CHEST.with_facing(Facing::North)));
        let below = w.get_block(at - IVec3::Y).unwrap();
        assert!(!below.is_leaves() && (below.is_solid() || below.is_fluid()), "seed {seed}: on {}", below.name());
        let loot = w.container_loot(at).expect("loot to roll");
        assert_eq!(loot.loot_table, "minecraft:chests/spawn_bonus_chest");
        for side in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
            let below = w.get_block(at + side - IVec3::Y).unwrap();
            let torch = w.get_block(at + side) == Some(Block::TORCH);
            assert_eq!(torch, crate::world::mount_states::supports_center(below, IVec3::Y), "seed {seed}: {side}");
            torches += usize::from(torch);
        }
        // Asked again, as after a crash that lost the level file alone: the
        // same chest, and no other.
        assert_eq!(w.place_bonus_chest(spawn), Some(at), "seed {seed}");
        assert_eq!(w.container_loots().count(), 1, "seed {seed}");
    }
    assert!(torches >= 4, "{torches} torches");
}

/// A cell something fills is passed over, a leaf over the ground as well;
/// where every one is, there is no chest.
#[test]
fn filled_columns_are_passed_over() {
    let mut w = world(42);
    let spawn = w.generator.find_spawn();
    let corner = spawn.div_euclid(IVec3::splat(16)) * 16;
    w.load_column_now(corner);
    let columns = || (0..256).map(move |i| (corner.x + i % 16, corner.z + i / 16));
    let open = columns().nth(37).unwrap();
    let top = |w: &mut World, (x, z): (i32, i32)| Growing { world: w }.ground_top(x, z);
    for (x, z) in columns().filter(|&c| c != open) {
        let y = top(&mut w, (x, z));
        assert!(w.edit(IVec3::new(x, y, z), Block::LEAVES, false));
    }
    let y = top(&mut w, open);
    // Grass doesn't fill its cell: the chest replaces it.
    w.edit(IVec3::new(open.0, y, open.1), Block::TALL_GRASS, false);
    let mut full = world(42);
    assert_eq!(w.place_bonus_chest(spawn), Some(IVec3::new(open.0, y, open.1)));
    full.load_column_now(corner);
    for c in columns() {
        let y = top(&mut full, c);
        full.edit(IVec3::new(c.0, y, c.1), Block::LEAVES, false);
    }
    assert_eq!(full.place_bonus_chest(spawn), None);
    assert_eq!(full.container_loots().count(), 0);
}

/// The loot is Java's table: an axe, a pickaxe, food, wood and saplings.
#[test]
fn it_holds_the_bonus_chests_loot() {
    let mut w = world(42);
    let spawn = w.generator.find_spawn();
    let at = w.place_bonus_chest(spawn).unwrap();
    w.unpack_container_loot(at, None);
    let items: Vec<Item> = w.chest(at).unwrap().slots.iter().flatten().map(|s| s.item).collect();
    let any = |names: &[&str]| names.iter().any(|n| items.contains(&crate::java_registry::item(n, "").unwrap()));
    assert!(any(&["stone_axe", "wooden_axe"]), "{items:?}");
    assert!(any(&["stone_pickaxe", "wooden_pickaxe"]), "{items:?}");
    assert!(any(&["apple", "bread", "salmon"]), "{items:?}");
    assert!(!w.has_container_loot(at), "rolled once");
}

/// One layer of snow has no collision shape (`SnowLayerBlock
/// .getCollisionShape`, `SHAPES[0]`), so the chest takes its place, also
/// where all of the spawn's chunk is under snow.
#[test]
fn a_chest_replaces_a_layer_of_snow() {
    use crate::world::terrain::{Dimension, Generation};
    use crate::world::world_type::{BiomeName, WorldKind, WorldOptions, flat};
    let kinds = [
        WorldKind::Flat(flat::preset("snowy_kingdom").unwrap().settings.clone()),
        WorldKind::SingleBiome(BiomeName::parse("snowy_beach").unwrap()),
        WorldKind::SingleBiome(BiomeName::parse("ice_spikes").unwrap()),
        WorldKind::SingleBiome(BiomeName::parse("jagged_peaks").unwrap()),
        WorldKind::SingleBiome(BiomeName::parse("frozen_peaks").unwrap()),
    ];
    for kind in kinds {
        let options = Arc::new(WorldOptions::new(kind.clone()));
        let g = Generator::with_options(4, Dimension::Overworld, Generation::LATEST, options);
        let mut w = World::new_headless(Arc::new(g), Default::default(), 2);
        let spawn = w.generator.find_spawn();
        let at = w.place_bonus_chest(spawn).unwrap_or_else(|| panic!("{kind:?}: no chest"));
        assert_eq!(chunk16(at), chunk16(spawn), "{kind:?}");
        assert_eq!(w.get_block(at), Some(Block::CHEST.with_facing(Facing::North)), "{kind:?}");
        assert!(w.get_block(at - IVec3::Y).is_some_and(|b| b.is_solid() || b.is_fluid()), "{kind:?}");
    }
    // Two layers fill their cell.
    for (layers, taken) in [(1, true), (2, false)] {
        let mut w = world(42);
        let spawn = w.generator.find_spawn();
        let corner = spawn.div_euclid(IVec3::splat(16)) * 16;
        w.load_column_now(corner);
        for (x, z) in (0..256).map(|i| (corner.x + i % 16, corner.z + i / 16)) {
            let y = Growing { world: &mut w }.ground_top(x, z);
            w.edit(IVec3::new(x, y, z), crate::world::overworld_blocks::snow_layer(layers), false);
        }
        assert_eq!(w.place_bonus_chest(spawn).is_some(), taken, "{layers} layers");
    }
}
