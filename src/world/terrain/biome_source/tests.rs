//! Custom definitions are parsed and held as level handles, never installed
//! as the active world. This also exercises two worlds with the same key.

use std::sync::Arc;

use glam::{IVec2, IVec3};
use serde_json::{Value, json};

use crate::world::block::Block;
use crate::world::chunk::{CHUNK_SIZE, ChunkData, chunk_of, index, local_of};
use crate::world::custom_dimension::Registry;
use crate::world::end::{EndBiome, SPAWN};
use crate::world::nether_biome::NetherBiome;
use crate::world::nether_complexes::{self, Complex};
use crate::world::stronghold::RingBiomes;
use crate::world::structure_search::{self, Target};
use crate::world::terrain::{Biome, Dimension, Generation, Generator};
use crate::world::village::Style;
use crate::world::world_type::{FlatSettings, StructureSet, WorldKind, WorldOptions};

const SEED: u64 = 12345;

fn registry(kind: &str, generator: Value) -> Registry {
    let text = json!({"maps:maze": {"type":kind, "generator":generator}}).to_string();
    Registry::from_text(&text).unwrap()
}

fn noise(settings: &str, source: Value) -> Registry {
    let kind = match settings {
        "nether" => "the_nether",
        "end" => "the_end",
        _ => "overworld",
    };
    registry(kind, json!({"type":"noise", "settings":settings, "biome_source":source}))
}

fn fixed(name: &str) -> Value {
    json!({"type":"fixed", "biome":name})
}

fn checker(names: &[&str]) -> Value {
    json!({"type":"checkerboard", "biomes":names, "scale":0})
}

fn split(axis: &str, split: f32, low: &str, high: &str) -> Value {
    let entry = |name: &str, edge: [f32; 2]| {
        let mut p = json!({"temperature":[-2,2],"humidity":[-2,2],"continentalness":[-2,2],
            "erosion":[-2,2],"depth":[-2,2],"weirdness":[-2,2],"offset":0});
        p[axis] = json!(edge);
        json!({"biome":name,"parameters":p})
    };
    json!({"type":"multi_noise", "biomes":[entry(low,[-2.,split]), entry(high,[split,2.])]})
}

fn make(r: &Registry, structures: bool) -> Generator {
    let root = WorldOptions { kind: WorldKind::SingleBiome(Biome::Forest.into()), structures };
    Generator::with_options(SEED, r.custom()[0], Generation::LATEST, Arc::new(root))
}

fn blocks(g: &Generator, chunk: IVec3) -> Vec<Block> {
    let mut out = Vec::new();
    g.generate(chunk).for_each_block(|b| out.push(b));
    out
}

fn block(g: &Generator, p: IVec3) -> Block {
    let l = local_of(p).as_usizevec3();
    g.generate(chunk_of(p)).get(l.x, l.y, l.z)
}

#[test]
fn presets_use_the_native_land_and_keep_root_options() {
    for kind in [
        WorldKind::Default,
        WorldKind::LargeBiomes,
        WorldKind::Amplified,
        WorldKind::SingleBiome(Biome::Desert.into()),
        WorldKind::Flat(Default::default()),
        WorldKind::Flat(FlatSettings { biome: Biome::Taiga.into(), features: true, lakes: true, ..Default::default() }),
        WorldKind::Debug,
    ] {
        let r = registry("overworld", kind.to_json());
        let g = make(&r, false);
        assert_eq!(g.terrain_options.kind, kind);
        assert_eq!(g.options().kind, WorldKind::SingleBiome(Biome::Forest.into()));
        let root = g.sibling(Dimension::Overworld);
        assert!(Arc::ptr_eq(g.options(), root.options()));
        assert_eq!(root.fixed_biome(), Some(Biome::Forest));
        let native = Generator::with_options(
            SEED,
            Dimension::Overworld,
            Generation::LATEST,
            Arc::new(WorldOptions { kind: kind.clone(), structures: false }),
        );
        assert_eq!(g.fixed_biome(), native.fixed_biome());
        assert_eq!(g.sea_level(), native.sea_level());
        let c = if kind == WorldKind::Debug {
            let grid = IVec3::new(1, 70, 3);
            assert_eq!(block(&g, grid), Block::STONE);
            chunk_of(grid)
        } else {
            chunk_of(IVec3::new(-12, g.column(-12, 7).height, 7))
        };
        assert!(blocks(&g, c) == blocks(&native, c), "{kind:?} at {c}");
    }
    for (settings, source, shape, c) in [
        ("nether", json!({"type":"multi_noise","preset":"minecraft:nether"}), Dimension::Nether, IVec3::Y),
        ("end", json!({"type":"the_end"}), Dimension::End, IVec3::new(1, 2, -1)),
    ] {
        let g = make(&noise(settings, source), false);
        assert_eq!(g.shape, shape);
        assert!(blocks(&g, c) == blocks(&g.sibling(shape), c), "{settings}");
        let p = IVec3::new(-34, 49, 12);
        let name = match shape {
            Dimension::Nether => g.nether_biome_at(p).unwrap().name(),
            Dimension::End => g.end().unwrap().biome_at(p).name(),
            _ => unreachable!(),
        };
        assert_eq!(g.biome_at(p).name(), name);
        assert_eq!(g.locate_biome(p, g.structure_biome(p), 0), Some(p));
        assert_eq!(g.locate_biome(p, Biome::Plains, 6400), None);
    }
}

#[test]
fn older_saves_apply_new_sources_to_their_own_terrain() {
    let past = |generation, settings: &str, source| {
        let r = noise(settings, source);
        Generator::with_options(
            SEED,
            r.custom()[0],
            generation,
            Arc::new(WorldOptions { kind: WorldKind::Default, structures: false }),
        )
    };
    for generation in [Generation::V1, Generation::V4, Generation::V6] {
        let source = json!({"type":"checkerboard","scale":30,"biomes":["plains","forest"]});
        let g = past(generation, "overworld", source);
        let mut crosses = false;
        for x in -16..16 {
            let col = g.terrain_column(x, 0);
            let ground = IVec3::new(x, col.height, 0);
            assert_eq!(g.biome_at(ground), col.biome);
            let above = g.legacy_feature_biome(x, 0);
            assert_eq!(g.biome_at(ground + IVec3::Y), above);
            crosses |= col.biome != above;
        }
        assert!(crosses, "{generation:?}");
        let c = chunk_of(IVec3::new(0, g.column(0, 0).height, 0));
        assert!(blocks(&g, c).iter().any(|b| *b != Block::AIR));
        let n = past(generation, "nether", checker(&["basalt_deltas", "warped_forest"]));
        assert!(blocks(&n, IVec3::Y).contains(&Block::NETHERRACK));
        let e = past(generation, "end", split("erosion", 0., "end_barrens", "end_highlands"));
        assert_eq!(e.structure_biome(IVec3::ZERO), Biome::EndHighlands);
        assert!(blocks(&e, IVec3::Y).contains(&Block::END_STONE));
    }
}

#[test]
fn fixed_sources_do_not_replace_large_or_amplified_terrain() {
    for (settings, kind) in [("large_biomes", WorldKind::LargeBiomes), ("amplified", WorldKind::Amplified)] {
        let g = make(&noise(settings, fixed("desert")), true);
        let native = make(&registry("overworld", kind.to_json()), true);
        assert_eq!(g.terrain_options.kind, kind);
        assert_eq!(g.fixed_biome(), Some(Biome::Desert));
        for (x, z) in [(0, 0), (-387, 172), (421, 245)] {
            assert_eq!(g.column(x, z).height, native.column(x, z).height);
            assert_eq!(g.biome_at(IVec3::new(x, -60, z)), Biome::Desert);
        }
        assert!(g.allows(StructureSet::DesertPyramids));
        assert!(!g.allows(StructureSet::Igloos));
    }
}

#[test]
fn checkerboard_zoom_structure_quarts_and_locate_are_distinct() {
    let r = noise("overworld", checker(&["plains", "desert", "taiga"]));
    let g = make(&r, true);
    let p = IVec3::new(0, 64, 0);
    // At this seed BiomeManager picks quart (-1,16,-1), over the corner.
    assert_eq!(g.structure_biome(p), Biome::Plains);
    assert_eq!(g.biome_at(p), Biome::Desert);
    assert_eq!(g.biome_at_height(p, -61), Biome::Desert);
    assert_eq!(g.locate_biome(p, Biome::Plains, 0), Some(p));
    assert_eq!(g.locate_biome(p, Biome::Taiga, 31), None);
    assert_eq!(g.locate_biome(p, Biome::Taiga, 32), Some(p + 32 * IVec3::X));
    assert_eq!(g.locate_biome(p, Biome::Desert, 32), Some(p + IVec3::new(32, 0, 32)));
    assert_eq!(g.locate_biome(p, Biome::WoodedBadlands, 6400), None);
    for (x, z) in [(0, 0), (-1, 31), (32, 0), (-17, -20)] {
        let col = g.column(x, z);
        assert_eq!(g.surface_biome(x, z), col.biome);
        assert_eq!(col.biome, g.biome_at(IVec3::new(x, col.height, z)));
        assert_eq!(col.biome, g.terrain_column(x, z).biome);
    }
    assert!(g.allows(StructureSet::DesertPyramids));
    assert!(g.allows(StructureSet::AbandonedCamp));
    assert!(!g.allows(StructureSet::OceanRuins));
    assert!(RingBiomes::allowed(&g));
    assert!(!RingBiomes::allowed(&make(&r, false)));
    let dup = make(&noise("overworld", checker(&["plains", "plains", "desert"])), false);
    assert_eq!(dup.explicit_biomes().unwrap(), [Biome::Plains, Biome::Desert]);
    assert_eq!(dup.structure_biome(p + 16 * IVec3::X), Biome::Plains);
    assert_eq!(dup.structure_biome(p + 32 * IVec3::X), Biome::Desert);
}

#[test]
fn shipwrecks_strongholds_and_villages_test_the_start_quart() {
    // Java's 32-bit shift wraps at scale 30. Each tile then covers one
    // quart. Adjacent start-box centres and chunk corners can disagree.
    let source = json!({"type":"checkerboard","biomes":["plains","beach","ocean"],"scale":30});
    let g = make(&noise("overworld", source), true);
    assert!(g.allows(StructureSet::Shipwrecks));
    assert_eq!(crate::world::shipwreck::kind_at(&g, IVec2::NEG_X), None);
    assert_eq!(crate::world::shipwreck::kind_at(&g, IVec2::ZERO), Some(true));
    assert_eq!(crate::world::shipwreck::kind_at(&g, IVec2::X), Some(false));
    assert!(g.stronghold_biased(0, 0));
    assert!(!g.stronghold_biased(4, 0));
    let region = (-12..12)
        .map(|x| IVec2::new(x, -2))
        .find(|&r| {
            let p = g.villages.candidate(r);
            g.structure_biome(IVec3::new(p.x, 0, p.y)) != Biome::Plains
                && g.villages.start_in(&g, r, Some(Style::Plains)).is_some()
        })
        .expect("a village that would have been lost by testing the chunk corner");
    assert_eq!(g.villages.start_in(&g, region, Some(Style::Desert)), None);
    let village = g.villages.get(&g, region).unwrap();
    let b = village.placed[0].bounds;
    let centre = (b.min + b.max) / 2;
    assert_eq!(Style::of(g.projected_biome(centre.x, centre.z, 0)), Some(village.style));
}

#[test]
fn mansion_stub_checks_the_first_occupied_height() {
    use crate::world::mansion;

    let g = make(&noise("overworld", checker(&["dark_forest"])), true);
    let old = make(&noise("overworld", fixed("dark_forest")), true);
    let start = mansion::start(&g, IVec2::ZERO).unwrap();
    let preserved = mansion::start(&old, IVec2::ZERO).unwrap();
    assert_eq!(start.origin + IVec3::Y, preserved.origin);
    let (x, z) = (start.origin.x, start.origin.z);
    let (dx, dz) = match start.rotation {
        mansion::Rotation::None => (5, 5),
        mansion::Rotation::Clockwise90 => (-5, 5),
        mansion::Rotation::Clockwise180 => (-5, -5),
        mansion::Rotation::Counterclockwise90 => (5, -5),
    };
    let corners = [(x, z), (x + dx, z), (x, z + dz), (x + dx, z + dz)];
    assert_eq!(start.origin.y, corners.map(|(x, z)| g.structure_column(x, z).top(false)).into_iter().min().unwrap());
}

#[test]
fn monuments_check_the_full_quart_cube_around_sea_level() {
    use crate::world::monument::biomes_allow;

    let native = Generator::new(SEED);
    let chunk = (-64..=64)
        .map(|i| IVec2::new(i * 7, i * 17))
        .find(|&c| native.structure_column(c.x * 16 + 8, c.y * 16 + 8).top(true) <= native.sea_level())
        .expect("a submerged centre");
    let (x, z) = (chunk.x * 16 + 9, chunk.y * 16 + 9);
    let rows = |v: i32| ((v - 29) >> 2)..=((v + 29) >> 2);
    let mut low = f32::INFINITY;
    for z in rows(z) {
        for x in rows(x) {
            let c = native.climate.sample(x * 4, z * 4);
            low = low.min(native.climate.height(&c, x * 4, z * 4));
        }
    }
    // All of the sea-level quarts and the floor are deep ocean. A band
    // of plains begins above y=76 over the lowest point.
    let source = split("depth", (low - 76.) / 128., "plains", "deep_ocean");
    let g = make(&noise("overworld", source), true);
    for z in rows(z) {
        for x in rows(x) {
            assert_eq!(g.structure_biome(IVec3::new(x * 4, g.sea_level(), z * 4)), Biome::DeepOcean);
        }
    }
    let y = g.structure_column(x - 1, z - 1).top(true);
    assert_eq!(g.structure_biome(IVec3::new(x - 1, y, z - 1)), Biome::DeepOcean);
    assert!(!biomes_allow(&g, chunk));
    let wet = split("depth", (low - 76.) / 128., "river", "deep_ocean");
    assert!(biomes_allow(&make(&noise("overworld", wet), true), chunk));
}

#[test]
fn nearest_ocean_ruin_and_its_template_use_the_same_start_quart() {
    use crate::world::temples::Kind;

    let source = json!({"type":"checkerboard","biomes":["ocean","warm_ocean"],"scale":30});
    let g = make(&noise("overworld", source), true);
    let start = (-20..20)
        .map(|i| g.temples.start_chunk(Kind::OceanRuin, IVec2::new(i, -1)))
        .find(|&chunk| g.column(chunk.x * 16 + 8, chunk.y * 16 + 8).biome == Biome::WarmOcean)
        .expect("warm surface over a cold start");
    let c = start * 16 + IVec2::splat(8);
    assert!(!g.temples.ocean_ruin_is_warm(&g, start));
    assert!(g.temples.nearest_ocean_ruin(&g, c, 0, false).is_some());
    assert!(g.temples.nearest_ocean_ruin(&g, c, 0, true).is_none());
}

#[test]
fn freezing_uses_the_biome_above_the_canopy() {
    let source = json!({"type":"checkerboard", "biomes":["snowy_plains","desert"], "scale":30});
    let g = make(&noise("overworld", source), false);
    let columns = g.chunk_columns(IVec2::ZERO);
    let base = IVec3::new(0, 160, 0);
    let mut blocks = ChunkData::new_dense(Block::AIR);
    for z in 0..CHUNK_SIZE {
        for x in 0..CHUNK_SIZE {
            blocks[index(x, 7, z)] = Block::LEAVES;
        }
    }
    g.freeze(&mut blocks, base, &columns);
    let mut different = 0;
    for z in 0..CHUNK_SIZE {
        for x in 0..CHUNK_SIZE {
            let col = columns.at(x, z);
            let p = base + IVec3::new(x as i32, 8, z as i32);
            let biome = g.biome_at(p);
            different += usize::from(col.biome != biome);
            assert_eq!(
                blocks[index(x, 8, z)] == crate::world::overworld_blocks::SNOW_LAYER,
                biome == Biome::SnowyPlains && p.y >= col.height,
                "{p}"
            );
        }
    }
    assert!(different > 0);
}

#[test]
fn biome_edits_overlay_the_level_source_without_changing_generation() {
    for (settings, source) in [
        ("overworld", checker(&["plains", "taiga", "desert"])),
        ("nether", checker(&["basalt_deltas", "soul_sand_valley"])),
        ("end", checker(&["the_end", "end_midlands"])),
    ] {
        let registry = noise(settings, source);
        let g = Arc::new(make(&registry, false));
        let p = IVec3::new(0, 64, 0);
        let original = g.biome_at(p);
        let mut w = crate::world::World::new_headless(g, Default::default(), 2);
        assert_eq!(w.biome_name_at(p), original.name());
        assert_eq!(w.fill_biome(p, p, "swamp", |name| name == original.name()), 1);
        assert_eq!(w.biome_name_at(p), "swamp");
        assert_eq!(w.generated_biome_name(p), original.name());
        assert_eq!(w.biome_name_at(p + IVec3::Y), w.generated_biome_name(p + IVec3::Y));
        let saved = w.biome_edits.save().unwrap();
        let definitions = Registry::from_text(registry.text()).unwrap();
        let mut restored =
            crate::world::World::new_headless(Arc::new(make(&definitions, false)), Default::default(), 2);
        restored.replace_biome_edits(crate::world::biome_edits::BiomeEdits::load(&saved));
        assert_eq!(restored.biome_name_at(p), "swamp");
        assert_eq!(restored.generated_biome_name(p), original.name());
    }
}

#[test]
fn multi_noise_uses_the_levels_climate_at_the_quart_corner() {
    for (settings, kind) in [
        ("overworld", WorldKind::Default),
        ("large_biomes", WorldKind::LargeBiomes),
        ("amplified", WorldKind::Amplified),
    ] {
        let native = make(&registry("overworld", kind.to_json()), false);
        for (axis, name) in
            ["temperature", "humidity", "continentalness", "erosion", "depth", "weirdness"].into_iter().enumerate()
        {
            let g = make(&noise(settings, split(name, 0., "taiga", "desert")), false);
            let mut found = [false; 2];
            for i in -20..20 {
                let (x, y, z) = (97 * 4 * i, 4 * i + 64, -133 * 4 * i);
                let c = native.climate.sample(x, z);
                let depth = (native.climate.height(&c, x, z) - y as f32) / 128.;
                let sample = [c.temperature, c.humidity, c.continentalness, c.erosion, depth, c.weirdness][axis];
                let lower = ((sample * 10_000.) as i32) < 0;
                found[usize::from(lower)] = true;
                let expected = if lower { Biome::Taiga } else { Biome::Desert };
                let p = IVec3::new(x, y, z);
                assert_eq!(g.structure_biome(p + IVec3::splat(3)), expected, "{settings} {name} at {p}");
            }
            assert_eq!(found, [true; 2], "{settings} {name}");
        }
    }
}

#[test]
fn block_zoom_repeats_the_last_stored_quart_at_build_height() {
    // Separate the climate at y=316 from the unstored corner at y=320.
    // Only the raw biome resolver may use the latter.
    let native = Generator::new(SEED);
    let zoom = crate::world::biome_zoom::BiomeZoom::new(SEED as i64);
    let (p, corner, threshold) = (0..2048)
        .find_map(|i| {
            let p = IVec3::new(i * 43, 319, i * 59);
            let (x, y, z) = zoom.quart(p.x, p.y, p.z);
            let corner = IVec3::new(x, y, z) * 4;
            let c = native.climate.sample(corner.x, corner.z);
            let h = native.climate.height(&c, corner.x, corner.z);
            (corner.y == 320 && h > 64.).then_some((p, corner, (h - 318.) / 128.))
        })
        .expect("top boundary over land");
    let g = make(&noise("overworld", split("depth", threshold, "taiga", "desert")), false);
    assert_eq!(g.structure_biome(corner), Biome::Taiga);
    assert_eq!(g.structure_biome(corner - IVec3::Y), Biome::Desert);
    assert_eq!(g.biome_at(p), Biome::Desert);
    assert_eq!(g.biome_at(p.with_y(600)), Biome::Desert);
    assert_eq!(g.locate_biome(corner, Biome::Taiga, 0), Some(corner));

    for (settings, names) in [
        ("overworld", ["plains", "taiga"]),
        ("nether", ["basalt_deltas", "nether_wastes"]),
        ("end", ["the_end", "end_highlands"]),
    ] {
        let g = make(&noise(settings, checker(&names)), false);
        for y in [g.dimension.min_y(), g.dimension.max_y() - 1] {
            for x in -16..16 {
                let p = IVec3::new(x, y, 0);
                let outside = p.with_y(if y <= 0 { -500 } else { 500 });
                assert_eq!(g.biome_at(p), g.biome_at(outside));
                if let Some(e) = g.end() {
                    assert_eq!(e.biome_at(outside).name(), g.biome_at(p).name());
                }
                assert_eq!(g.nether_biome_at(outside), g.biome_at(p).nether());
            }
        }
    }
}

#[test]
fn climate_lists_replace_natural_caves_and_survive_definition_replay() {
    let r = noise("overworld", split("depth", 0.35, "plains", "ice_caves"));
    let g = make(&r, false);
    let other = make(&noise("overworld", split("depth", 0.35, "desert", "deep_dark")), false);
    assert_ne!(g.dimension, other.dimension);
    let below = IVec3::new(3, -55, 7);
    let above = below.with_y(294);
    for _ in 0..3 {
        assert_eq!(g.biome_at(below), Biome::IceCaves);
        assert_eq!(other.biome_at(below), Biome::DeepDark);
        assert_eq!(g.biome_at(above), Biome::Plains);
        assert_eq!(other.biome_at(above), Biome::Desert);
    }
    let c = g.column(3, 7);
    assert!(g.ice_band(&c, above).is_none());
    let columns = g.chunk_columns(IVec2::ZERO);
    let mut rock = ChunkData::new_dense(Block::STONE);
    g.ice_cave_bands(&mut rock, IVec3::new(0, -64, 0), &columns);
    assert!(rock.iter().any(|b| *b != Block::STONE));
    let loc = g.locate_biome(above, Biome::IceCaves, 0).unwrap();
    assert_eq!(loc.x, above.x);
    assert_eq!((above.y - loc.y) % 64, 0);
    assert_eq!(g.structure_biome(loc), Biome::IceCaves);
    assert_eq!(g.structure_biome(loc + 64 * IVec3::Y), Biome::Plains);
    let restored = Registry::from_text(r.text()).unwrap();
    let rebuilt = other.sibling(restored.custom()[0]);
    assert_eq!(g.dimension, rebuilt.dimension);
    let a = blocks(&g, IVec3::NEG_Y);
    let b = blocks(&g, IVec3::Y);
    assert!(b == blocks(&rebuilt, IVec3::Y));
    assert!(a == blocks(&rebuilt, IVec3::NEG_Y));
}

#[test]
fn nether_fields_match_the_26_4_1_server_and_do_not_leak_between_levels() {
    let r = noise("nether", split("temperature", 0., "soul_sand_valley", "warped_forest"));
    let g = make(&r, true);
    let n = g.nether.as_ref().unwrap();
    let other = make(&noise("nether", checker(&["nether_wastes", "basalt_deltas"])), true);
    assert!(g.allows(StructureSet::NetherFossils));
    assert!(!other.allows(StructureSet::NetherFossils));
    // NormalNoise.createParity(-7, 1, 1).createForLegacyNetherBiome,
    // seeds 12345 and 12346. Values are the float bits at these quarts.
    for (x, z, t, h) in [
        (0, 0, 0x3d7e0004, 0xbdbfb92e),
        (1, -1, 0x3d3fa526, 0xbda21daa),
        (-104, 127, 0xbe461b27, 0xbdbaecb0),
        (1000, 290, 0xbf0a1c21, 0x3da34ae5),
        (7_499_800, -7_499_781, 0xbe2437fd, 0x3ead5af6),
    ] {
        let (temp, humidity) = n.biomes.climate(x * 4, z * 4);
        assert_eq!((temp.to_bits(), humidity.to_bits()), (t, h), "quart {x},{z}");
        let raw = if temp < 0. { NetherBiome::SoulSandValley } else { NetherBiome::WarpedForest };
        assert_eq!(n.biomes.quart(x, z), raw);
        let p = IVec3::new(x * 4, 60, z * 4);
        assert_eq!(g.structure_biome(p).nether(), Some(raw));
        assert_ne!(other.nether_biome_at(p), g.nether_biome_at(p));
        assert_eq!(g.nether_biome_at(p), g.biome_at(p).nether());
        assert_eq!(n.fortresses.bastions.biomes.quart(x, z), raw);
    }
    let at = IVec3::new(0, 65, 0);
    assert_eq!(g.locate_biome(at, Biome::WarpedForest, 0), Some(at));
    assert!(!RingBiomes::allowed(&g));
}

#[test]
fn forbidden_bastion_retries_the_shared_fortress_placement() {
    let g = make(&noise("nether", fixed("basalt_deltas")), true);
    let regions = g.fortresses().unwrap();
    let r = (0..64)
        .map(|x| IVec2::new(x, -1))
        .find(|r| nether_complexes::placement(SEED, *r).1 == Complex::Bastion)
        .unwrap();
    assert!(regions.bastions.get(r).is_none());
    assert!(regions.start_in(r).is_some());
    assert!(regions.get(r).is_some());
    assert_eq!(structure_search::find(&g, &[Target::Bastion], IVec3::ZERO, 100, &|_| false), None);
    let p = IVec3::new(-10, -123, 100);
    assert_eq!(g.locate_biome(p, Biome::BasaltDeltas, 0), Some(p.with_y(1)));
    assert_eq!(g.locate_biome(p, Biome::NetherWastes, 40), None);
}

#[test]
fn end_erosion_and_initial_features_use_the_selected_source() {
    let g = make(&noise("end", split("erosion", 0., "end_barrens", "end_highlands")), true);
    let e = g.end().unwrap();
    assert_eq!(g.structure_biome(IVec3::ZERO), Biome::EndHighlands);
    assert_eq!(e.biome_at(IVec3::new(400, 60, 0)), EndBiome::Barrens);
    assert_eq!(e.initial_pillar_mask(), 0);
    assert!(g.allows(StructureSet::EndCities));
    assert_ne!(block(&g, SPAWN - IVec3::Y), Block::OBSIDIAN);
    let original = make(&noise("end", fixed("the_end")), true);
    assert!(!original.allows(StructureSet::EndCities));
    assert_eq!(original.end().unwrap().initial_pillar_mask(), 1023);
    assert_eq!(block(&original, SPAWN - IVec3::Y), Block::OBSIDIAN);
    let mixed = make(&noise("end", checker(&["the_end", "small_end_islands"])), false);
    let e = mixed.end().unwrap();
    let mask = e.initial_pillar_mask();
    assert!((1..1023).contains(&mask));
    assert_eq!(crate::entity::dragon::Fight::new(e).legacy_crystals, Some(u32::from(mask)));
    for (i, p) in e.pillars().iter().enumerate() {
        let cap = IVec3::new(p.x, p.top, p.z);
        assert_eq!(block(&mixed, cap) == Block::BEDROCK, mask & (1 << i) != 0);
    }
}
