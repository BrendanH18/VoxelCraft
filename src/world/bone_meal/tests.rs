use std::sync::Arc;

use rustc_hash::FxHashMap;

use super::*;
use crate::world::biome_edits::intern;
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;

/// The top of a floor of `floor`, 32 blocks across.
const P: IVec3 = IVec3::new(8, 100, 8);

fn field(floor: Block, biome: &str) -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
    for y in w.generator.dimension.chunk_rows() {
        for x in -1..=1 {
            for z in -1..=1 {
                w.insert_chunk(IVec3::new(x, y, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
        }
    }
    let half = IVec3::new(12, 0, 12);
    w.fill_biome(P - half - IVec3::Y * 4, P + half + IVec3::Y * 6, intern(biome).unwrap(), |_| true);
    for x in -12..=12 {
        for z in -12..=12 {
            w.edit_exact(P + IVec3::new(x, 0, z), floor, false);
        }
    }
    w
}

/// What stands on the floor, by Java's names.
fn plants(w: &World) -> FxHashMap<&'static str, usize> {
    let mut out = FxHashMap::default();
    for x in -12..=12 {
        for z in -12..=12 {
            for y in 1..=2 {
                let b = w.get_block(P + IVec3::new(x, y, z)).unwrap();
                if b != Block::AIR {
                    *out.entry(crate::commands::blocks::state_java_id(b).unwrap()).or_default() += 1;
                }
            }
        }
    }
    out
}

fn clear(w: &mut World) {
    for x in -12..=12 {
        for z in -12..=12 {
            for y in 1..=2 {
                w.edit_exact(P + IVec3::new(x, y, z), Block::AIR, false);
            }
        }
    }
}

/// `GrassBlock.performBonemeal`: 128 walks of up to seven steps, seven in
/// eight ending in short grass, and one in ten that meet short grass making
/// it tall.
#[test]
fn grass_gets_short_grass_tall_grass_and_the_biomes_flowers() {
    // Each biome's `getBoneMealFeatures` and what those place, from
    // `data/minecraft/worldgen` of 26.4.1.
    let default: &[&str] = &["dandelion", "poppy"];
    for (biome, flowers) in [
        ("forest", default),
        ("jungle", default),
        ("swamp", &["blue_orchid"][..]),
        (
            "plains",
            &[
                "dandelion",
                "poppy",
                "azure_bluet",
                "oxeye_daisy",
                "cornflower",
                "orange_tulip",
                "red_tulip",
                "pink_tulip",
                "white_tulip",
            ],
        ),
        (
            "flower_forest",
            &[
                "dandelion",
                "poppy",
                "allium",
                "azure_bluet",
                "red_tulip",
                "orange_tulip",
                "white_tulip",
                "pink_tulip",
                "oxeye_daisy",
                "cornflower",
                "lily_of_the_valley",
            ],
        ),
        ("cherry_grove", &["pink_petals"]),
        ("pale_garden", &["closed_eyeblossom"]),
        ("birch_forest", &["dandelion", "poppy", "wildflowers"]),
        ("badlands", &[]),
        ("mushroom_fields", &[]),
    ] {
        let mut w = field(Block::GRASS, biome);
        let mut seen: FxHashMap<&str, usize> = FxHashMap::default();
        for _ in 0..40 {
            clear(&mut w);
            assert!(w.apply_bone_meal(P), "{biome}");
            for (id, n) in plants(&w) {
                *seen.entry(id).or_default() += n;
            }
        }
        let (short, tall) = (seen.remove("short_grass").unwrap_or(0), seen.remove("tall_grass").unwrap_or(0));
        // Java's rule played out 2,000 times on a flat field: 17.7 short
        // grass, 2.4 tall (two blocks each) and 2.9 flowers a use.
        assert!((590..=830).contains(&short), "{biome}: {short} short grass in 40 uses");
        assert!((110..=280).contains(&tall), "{biome}: {tall} halves of tall grass");
        let mut found: Vec<&str> = seen.keys().copied().collect();
        for id in &found {
            assert!(flowers.contains(id), "{biome}: {id}");
        }
        found.sort_unstable();
        assert_eq!(found.is_empty(), flowers.is_empty(), "{biome}");
        let total: usize = seen.values().sum();
        assert!(flowers.is_empty() || (55..=175).contains(&total), "{biome}: {total} flowers");
        if default == flowers {
            assert_eq!(found, default, "{biome}");
            assert!(seen["poppy"] > seen["dandelion"], "{biome}: weights 2 and 1");
        }
    }
}

/// `isValidBonemealTarget`: only under air; and the walk stays on grass.
#[test]
fn grass_bone_meal_needs_air_above_and_stays_on_grass() {
    let mut w = field(Block::STONE, "plains");
    w.edit_exact(P, Block::GRASS, false);
    assert!(w.apply_bone_meal(P));
    let found = plants(&w);
    // Every walk ends at once, so only the sixteen tries without steps count.
    assert!(found.values().sum::<usize>() <= 2, "{found:?}");
    let grown = (-12..=12).any(|x| w.get_block(P + IVec3::new(x, 1, 1)) != Some(Block::AIR));
    assert!(!grown, "nothing on stone");
    w.edit_exact(P + IVec3::Y, Block::STONE, false);
    assert!(!w.apply_bone_meal(P));
    w.edit_exact(P + IVec3::Y, Block::TALL_GRASS, false);
    assert!(!w.apply_bone_meal(P), "a plant on it is in the way");
}

/// `BonemealableFeaturePlacerBlock`: `moss_patch_bonemeal` and
/// `pale_moss_patch_bonemeal`, a radius of one or two and an edge column in
/// four left out, on what moss may replace.
#[test]
fn moss_spreads_with_its_own_plants() {
    let moss_plants = ["flowering_azalea", "azalea", "moss_carpet", "short_grass", "tall_grass"];
    let pale_plants = ["pale_moss_carpet", "short_grass", "tall_grass"];
    for (moss, name, allowed) in
        [(ob::MOSS_BLOCK, "moss_block", &moss_plants[..]), (ob::PALE_MOSS_BLOCK, "pale_moss_block", &pale_plants[..])]
    {
        let mut most = 0;
        let mut seen: FxHashMap<&str, usize> = FxHashMap::default();
        let mut w = field(Block::STONE, "plains");
        for _ in 0..60 {
            clear(&mut w);
            for x in -4..=4 {
                for z in -4..=4 {
                    w.edit_exact(P + IVec3::new(x, 0, z), Block::STONE, false);
                }
            }
            w.edit_exact(P, moss, false);
            assert!(w.apply_bone_meal(P));
            let spread: Vec<IVec3> = (-12..=12)
                .flat_map(|x| (-12..=12).map(move |z| IVec3::new(x, 0, z)))
                .filter(|&d| w.get_block(P + d) == Some(moss))
                .collect();
            assert!(spread.iter().all(|d| d.abs().max_element() <= 3), "{name}: {spread:?}");
            most = most.max(spread.len());
            for (id, n) in plants(&w) {
                *seen.entry(id).or_default() += n;
            }
            w.edit_exact(P + IVec3::Y, Block::STONE, false);
            assert!(!w.apply_bone_meal(P), "covered");
        }
        assert!(most > 15, "{name}: at most {most}");
        for id in seen.keys() {
            assert!(allowed.contains(id), "{name}: {id}");
        }
        assert_eq!(seen.len(), allowed.len(), "{name}: {seen:?}");
    }
    // Planks aren't `#moss_replaceable`.
    let mut w = field(Block::PLANKS, "plains");
    w.edit_exact(P, ob::MOSS_BLOCK, false);
    assert!(w.apply_bone_meal(P));
    assert_eq!(w.get_block(P + IVec3::X), Some(Block::PLANKS));
}

/// `TallGrassBlock`, `BushBlock`, `FireflyBushBlock`, `TallDryGrassBlock`,
/// `RootedDirtBlock` and `HangingMossBlock`.
#[test]
fn plants_grow_taller_or_spread_to_a_free_side() {
    let mut w = field(Block::GRASS, "plains");
    let top = P + IVec3::Y;
    for (plant, tall) in [(Block::TALL_GRASS, ob::DOUBLE_TALL_GRASS), (Block::FERN, ob::LARGE_FERN)] {
        w.edit_exact(top, plant, false);
        assert!(w.apply_bone_meal(top));
        assert_eq!((w.get_block(top), w.get_block(top + IVec3::Y)), (Some(tall), Some(Block(tall.0 + 1))));
        clear(&mut w);
        w.edit_exact(top, plant, false);
        w.edit_exact(top + IVec3::Y, Block::STONE, false);
        assert!(!w.apply_bone_meal(top), "no room");
        clear(&mut w);
    }
    let shrub = crate::java_registry::block("red_shrub", "").unwrap();
    for (plant, grown) in [
        (bp::BUSH, bp::BUSH),
        (bp::FIREFLY_BUSH, bp::FIREFLY_BUSH),
        (bp::TALL_DRY_GRASS, bp::SHORT_DRY_GRASS),
        // `Blocks.RED_SHRUB` is a `BushBlock` too.
        (shrub, shrub),
    ] {
        w.edit_exact(top, plant, false);
        for n in 1..=4 {
            assert!(w.apply_bone_meal(top));
            let beside = HORIZONTAL.iter().filter(|&&d| w.get_block(top + d) == Some(grown)).count();
            assert_eq!(beside, n, "{}", plant.name());
        }
        assert!(!w.apply_bone_meal(top), "no side left");
        clear(&mut w);
    }
    w.edit_exact(P, ob::ROOTED_DIRT, false);
    assert!(w.apply_bone_meal(P));
    assert_eq!(w.get_block(P - IVec3::Y), Some(ob::HANGING_ROOTS));
    assert!(!w.apply_bone_meal(P));

    let hang = P + IVec3::Y * 20;
    w.edit_exact(hang + IVec3::Y, Block::STONE, false);
    w.edit_exact(hang, ob::PALE_HANGING_MOSS_TIP, false);
    assert!(w.apply_bone_meal(hang));
    assert!(w.apply_bone_meal(hang), "from any part of it");
    let moss: Vec<_> = (0..4).map(|y| w.get_block(hang - IVec3::Y * y).unwrap()).collect();
    assert_eq!(moss, [ob::PALE_HANGING_MOSS, ob::PALE_HANGING_MOSS, ob::PALE_HANGING_MOSS_TIP, Block::AIR]);
}

/// `SeaPickleBlock.performBonemeal`.
#[test]
fn sea_pickles_fill_up_and_scatter_over_coral() {
    let coral = crate::java_registry::block("tube_coral_block", "").unwrap();
    let mut spread = 0;
    let mut w = field(coral, "warm_ocean");
    for _ in 0..60 {
        for x in -4..=4 {
            for z in -4..=4 {
                w.edit_exact(P + IVec3::new(x, 1, z), Block::WATER, false);
            }
        }
        let top = P + IVec3::Y;
        w.edit_exact(top, ob::sea_pickles(1).with_water(true), false);
        assert!(w.apply_bone_meal(top));
        assert_eq!(w.get_block(top), Some(ob::sea_pickles(4).with_water(true)));
        for x in -4..=4i32 {
            for z in -4..=4i32 {
                let b = w.get_block(top + IVec3::new(x, 0, z)).unwrap();
                if (x, z) != (0, 0) && ob::pickle_count(b.canonical()).is_some() {
                    assert!(x.abs() + z.abs() <= 2 && b.is_waterlogged(), "{x} {z}");
                    spread += 1;
                }
            }
        }
    }
    // Twelve cells, one in six each: two a use.
    assert!((80..=160).contains(&spread), "{spread}");
    let mut w = field(Block::SAND, "warm_ocean");
    w.edit_exact(P + IVec3::Y, ob::sea_pickles(1).with_water(true), false);
    assert!(!w.apply_bone_meal(P + IVec3::Y), "only on coral blocks");
}

/// Level event 1505 goes out before the block's change does, so its particles
/// are the old block's: a plant that turns into one bone meal does nothing
/// for still shows them in its cell.
#[test]
fn a_plant_that_turns_into_another_still_sparkles() {
    use crate::particles::{Setting, System};
    for plant in [Block::TALL_GRASS, Block::FERN, Block::RED_MUSHROOM, Block::BIRCH_SAPLING] {
        let mut w = field(Block::GRASS, "plains");
        let top = P + IVec3::Y;
        w.edit_exact(top, plant, false);
        w.particles.drain().for_each(drop);
        for _ in 0..200 {
            if w.get_block(top) == Some(plant) {
                w.particles.drain().for_each(drop);
                assert!(w.use_bone_meal(top), "{}", plant.name());
            }
        }
        assert_ne!(w.get_block(top), Some(plant), "{}", plant.name());
        let mut system = System::new(9);
        for r in w.particles.drain().collect::<Vec<_>>() {
            system.request(r, Setting::All, &w);
        }
        assert_eq!(system.pool.iter().count(), 15, "{}", plant.name());
        assert!(system.pool.iter().all(|p| p.pos.floor().as_ivec3() == top), "{}", plant.name());
    }
}
