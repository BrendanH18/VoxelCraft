//! Tests of Superflat land. Where structures belong comes from Java's own
//! code (`tests/fixtures/java/26.4.1/flat_structures.json`, printed by
//! `tools/JavaFlatStructures.java`).

use std::sync::Arc;

use rustc_hash::FxHashSet;
use serde_json::Value;

use super::*;
use crate::commands::locate::{Locate, STRUCTURES, search};
use crate::physics::BlockSource;
use crate::world::java_feature;
use crate::world::structure::{Bounds, Rng};
use crate::world::temples::Kind;
use crate::world::terrain::Generation;
use crate::world::world_type::{BiomeName, StructureSet, StructureSets, WorldKind, flat as presets};
use crate::world::{biome_tint, snowy};

pub(super) const SEED: u64 = 12345;

pub(super) fn generator(seed: u64, settings: FlatSettings) -> Generator {
    let options = Arc::new(WorldOptions::new(WorldKind::Flat(settings)));
    Generator::with_options(seed, Dimension::Overworld, Generation::LATEST, options)
}

pub(super) fn preset(id: &str) -> FlatSettings {
    presets::preset(id).unwrap().settings.clone()
}

/// The land alone.
pub(super) fn bare(settings: FlatSettings) -> FlatSettings {
    FlatSettings { lakes: false, features: false, structures: Some(StructureSets::NONE), ..settings }
}

/// The blocks of a column from its layers, written without [`Flat`]: from
/// the bottom of the world up, no higher than it goes, and air over them.
pub(super) fn layers(settings: &FlatSettings) -> Vec<Block> {
    let mut out = Vec::new();
    for l in &settings.layers {
        out.resize((out.len() + usize::from(l.height)).min(384), l.block);
    }
    out.resize(384, Block::AIR);
    out
}

/// Every block of chunk column `c`.
pub(super) fn blocks_of(g: &Generator, c: IVec2) -> impl Iterator<Item = (IVec3, Block)> + '_ {
    Dimension::Overworld.chunk_rows().flat_map(move |y| {
        let at = IVec3::new(c.x, y, c.y);
        let chunk = g.generate(at);
        (0..CHUNK_VOLUME).map(move |i| {
            let l = IVec3::new((i % CHUNK_SIZE) as i32, (i / AREA) as i32, (i / CHUNK_SIZE % CHUNK_SIZE) as i32);
            (at * CHUNK_SIZE_I + l, chunk.get(l.x as usize, l.y as usize, l.z as usize))
        })
    })
}

/// What stands in chunk columns `lo` to `hi` that isn't the layers.
pub(super) fn changes(g: &Generator, settings: &FlatSettings, lo: IVec2, hi: IVec2) -> Vec<(IVec3, Block)> {
    let layers = layers(settings);
    let mut out = Vec::new();
    for z in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            out.extend(blocks_of(g, IVec2::new(x, z)).filter(|(p, b)| *b != layers[(p.y - WORLD_MIN_Y) as usize]));
        }
    }
    out
}

/// Columns either side of the origin's axes, and far out.
const COLUMNS: [IVec2; 6] = [
    IVec2::ZERO,
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(6, -31),
    IVec2::new(-900, 17),
    IVec2::new(900_000, -900_000),
];

fn check_layers(name: &str, settings: FlatSettings) {
    let settings = bare(settings);
    let g = generator(SEED, settings.clone());
    for c in COLUMNS {
        assert_eq!(changes(&g, &settings, c, c).first(), None, "{name} at {c}");
    }
}

#[test]
fn every_preset_is_its_layers_in_every_column() {
    for p in presets::presets() {
        check_layers(p.id, p.settings.clone());
    }
}

/// The default list up to the limit and over it, gaps, layers that let
/// things through between ones that don't, and none at all.
#[test]
fn custom_layers_are_laid_up_to_the_height_of_the_world() {
    for (text, n, top) in [
        ("minecraft:bedrock,383*minecraft:stone;minecraft:plains", 2, 319),
        ("300*minecraft:stone,300*minecraft:glass;minecraft:desert", 2, 319),
        ("10*minecraft:air,minecraft:grass_block;minecraft:swamp", 2, -54),
        (
            "minecraft:stone,minecraft:white_carpet,3*minecraft:air,minecraft:dirt,2*minecraft:snow,\
             minecraft:short_grass,40*minecraft:water,minecraft:oak_leaves,minecraft:torch;minecraft:jungle",
            9,
            -15,
        ),
    ] {
        let settings = FlatSettings::default().with_text(text);
        assert_eq!(settings.layers.len(), n, "{text}");
        let ground = generator(SEED, settings.clone()).column(0, 0).height;
        assert_eq!(ground, top, "{text}: the highest block that blocks motion");
        check_layers(text, settings);
    }
    let none = FlatSettings { layers: Vec::new(), ..Default::default() };
    assert_eq!(generator(SEED, none.clone()).column(0, 0).height, -65, "`getBaseHeight`: nothing to stand on");
    check_layers("no layers", none);
}

/// 26.4 added brittle ice to both heightmap tags. A pre-1.15 world
/// places that layer after decoration and keeps its earlier ground level.
#[test]
fn generation_13_counts_brittle_ice_before_flat_decoration_and_keeps_thin_snow_late() {
    use crate::world::ice_blocks::BRITTLE_ICE;
    use crate::world::world_type::Layer;
    let settings = bare(FlatSettings {
        layers: vec![Layer::new(1, Block::STONE), Layer::new(1, BRITTLE_ICE), Layer::new(1, ob::SNOW_LAYER)],
        ..Default::default()
    });
    let options = Arc::new(WorldOptions::new(WorldKind::Flat(settings)));
    for (generation, height) in [(Generation::V12, -64), (Generation::V13, -63)] {
        let g = Generator::with_options(SEED, Dimension::Overworld, generation, options.clone());
        assert_eq!(g.column(0, 0).height, height);
        let flat = g.flat.as_ref().unwrap();
        assert_eq!(flat.surface, height);
        assert_eq!(flat.late.last(), Some(&(-62, ob::SNOW_LAYER)));
        let blocks = g.generate(IVec3::new(0, -2, 0));
        assert_eq!(blocks.get(0, 1, 0), BRITTLE_ICE);
        assert_eq!(blocks.get(0, 2, 0), ob::SNOW_LAYER);
    }
}

/// The layers `MOTION_BLOCKING` doesn't see lie over what features and
/// structures left, and only in the air (`FillLayerFeature`): the snow of
/// Snowy Kingdom goes round a village's houses, and doesn't turn the grass
/// snowy, since the grass was there first.
#[test]
fn thin_layers_are_laid_last_and_only_into_air() {
    let settings = preset("snowy_kingdom");
    let g = generator(SEED, settings.clone());
    assert_eq!(settings.layers.last().unwrap().block, ob::SNOW_LAYER);
    let village = search(&g, IVec3::ZERO, &Locate::Structure("village".into())).unwrap();
    let c = chunk_of(village);
    let (mut snow, mut houses) = (0, 0);
    for (p, b) in blocks_of(&g, IVec2::new(c.x, c.z)) {
        match p.y {
            -1 => assert!(snowy::with_snowy(b, false) == b, "{p}: {}", b.name()),
            0 if b == ob::SNOW_LAYER => snow += 1,
            0 => {
                assert_ne!(b, Block::AIR, "{p}");
                houses += 1;
            }
            _ => {}
        }
    }
    assert!(snow > 300 && houses > 30, "{snow} snow and {houses} built");
}

/// What others ask the generator, with one answer for every column.
#[test]
fn everything_asked_of_flat_land_has_one_answer() {
    for p in presets::presets() {
        let settings = p.settings.clone();
        let g = generator(SEED, settings.clone());
        let id = p.id;
        let blocks = layers(&settings);
        let layer = |y: i32| blocks[(y - WORLD_MIN_Y) as usize];
        // `#blocks_motion_in_heightmap`: no fluid, and no thin snow.
        let blocks_motion = |b: Block| !matches!(b, Block::AIR | Block::WATER) && b != ob::SNOW_LAYER;
        let find = |found: &dyn Fn(Block) -> bool| (-64..320).rev().find(|&y| found(layer(y))).unwrap_or(-65);
        let ground = find(&blocks_motion);
        let surface = find(&|b| b != Block::AIR && b != ob::SNOW_LAYER);
        let biome = settings.biome.overworld().unwrap();
        for (x, z) in [(0, 0), (-1, -1), (31, -33), (1_000_000, -999_999)] {
            let c = g.column(x, z);
            assert_eq!((c.height, c.biome, c.frozen), (ground, biome, false), "{id}");
            assert_eq!(g.surface_biome(x, z), biome, "{id}");
            assert_eq!(g.terrain_column(x, z).height, ground, "{id}");
            for y in [-64, -30, ground, 0, 100, 319] {
                let at = IVec3::new(x, y, z);
                assert_eq!(g.biome_at(at), biome, "{id} at {y}: no biome of caves");
                assert_eq!(g.biome_at_height(at, ground), biome, "{id} at {y}");
                assert_eq!(g.bedrock_at(at), layer(at.y.max(-64)) == Block::BEDROCK, "{id} at {y}");
            }
            let column = g.structure_column(x, z);
            assert_eq!(column.min_y, -64);
            for (y, &b) in (-64..).zip(&column.blocks) {
                let wanted = if layer(y) == ob::SNOW_LAYER { Block::AIR } else { layer(y) };
                assert_eq!(b, wanted, "{id} at {y}: `getBaseColumn`");
            }
            if ground > -64 {
                assert_eq!(g.ground_block(c, x, z), layer(ground), "{id}");
                assert_eq!(g.solid_below(x, z, 320), ground, "{id}");
            }
        }
        assert_eq!(g.sea_level(), -63, "{id}: `FlatLevelSource.getSeaLevel`");
        assert_eq!((g.sea_surface(), g.lowest_y()), (surface, 0), "{id}");
        assert!(g.tint_biomes(-3, 8).iter().all(|&t| t == biome_tint::overworld(biome)), "{id}");
        let lines = g.snow_lines(5, -5);
        assert!(lines.iter().all(|&l| l == lines[0]), "{id}");
        assert_eq!(lines[0] == i16::MIN, biome == Biome::SnowyPlains, "{id}");
        assert_eq!(lines[0] == i16::MAX, matches!(biome, Biome::Desert | Biome::TheVoid), "{id}");
        // `FixedBiomeSource.findClosestBiome3d`: right here, at a height the
        // world has (`getMinY() + 1` to `getMaxY() + 1`), or nowhere.
        let locate = |from: IVec3, biome| search(&g, from, &Locate::Biome(biome));
        for (y, told) in [(-60, -60), (71, 71), (-200, -63), (400, 320)] {
            let from = IVec3::new(-70, y, 900);
            assert_eq!(locate(from, biome), Some(from.with_y(told)), "{id}");
            let other = if biome == Biome::Forest { Biome::Plains } else { Biome::Forest };
            assert_eq!(locate(from, other), None, "{id}");
            assert_eq!(locate(from, Biome::DeepDark), None, "{id}");
        }
    }
}

/// `MinecraftServer.setInitialSpawn` over each preset: the corner of the
/// first Java chunk of the spiral where `PlayerSpawnFinder` finds dry ground,
/// and `getSpawnHeight` in its middle over a world of water.
#[test]
fn players_start_where_java_puts_them() {
    for (id, at) in [
        ("classic_flat", [0, -60, 0]),
        ("tunnelers_dream", [0, 173, 0]),
        ("water_world", [8, 106, 8]),
        ("overworld", [0, 0, 0]),
        ("snowy_kingdom", [0, 0, 0]),
        ("bottomless_pit", [0, -58, 0]),
        ("desert", [0, 0, 0]),
        ("redstone_ready", [0, 56, 0]),
        ("the_void", [0, -60, 0]),
    ] {
        assert_eq!(generator(SEED, preset(id)).find_spawn(), IVec3::from_array(at), "{id}");
    }
    // Nothing to stand on at all.
    let nothing = bare(preset("the_void"));
    assert_eq!(generator(SEED, nothing).find_spawn(), IVec3::new(8, -63, 8), "one layer of air");
}

/// `VoidStartPlatformFeature`: 33 by 33 blocks of stone, cobblestone in the
/// middle, and nothing else anywhere.
#[test]
fn the_void_has_its_platform_and_nothing_else() {
    let settings = preset("the_void");
    let g = generator(SEED, settings.clone());
    let built = changes(&g, &settings, IVec2::splat(-2), IVec2::splat(2));
    assert_eq!(built.len(), 33 * 33);
    for (p, b) in built {
        assert!((-8..=24).contains(&p.x) && (-8..=24).contains(&p.z) && p.y == -61, "{p}");
        assert_eq!(b, if (p.x, p.z) == (8, 8) { Block::COBBLESTONE } else { Block::STONE }, "{p}");
    }
    for biome in ["plains", "the_void"] {
        let biome = BiomeName::parse(biome).unwrap();
        // Another void has no features (`voidGen`), whatever it asks for.
        let settings = FlatSettings { biome, features: biome.name() == "plains", ..settings.clone() };
        let g = generator(SEED, settings.clone());
        assert_eq!(changes(&g, &settings, IVec2::splat(-1), IVec2::splat(1)).len(), 0, "{}", biome.name());
    }
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/java/26.4.1/flat_structures.json")).unwrap()
}

pub(super) fn seed_of(text: &str) -> u64 {
    text.parse::<i64>().unwrap() as u64
}

pub(super) fn vec2(v: &Value) -> IVec2 {
    IVec2::new(v[0].as_i64().unwrap() as i32, v[1].as_i64().unwrap() as i32)
}

fn vec3(v: &Value, from: usize) -> IVec3 {
    IVec3::from_array(std::array::from_fn(|i| v[from + i].as_i64().unwrap() as i32))
}

pub(super) fn bounds(v: &Value) -> Bounds {
    Bounds { min: vec3(v, 0), max: vec3(v, 3) }
}

/// Every structure set of every preset, in two worlds: the four starts
/// nearest the origin are where Java's own code has them, at Java's height,
/// and a preset has no set but its own.
#[test]
fn structures_start_where_java_starts_them() {
    let mut checked = 0;
    for (seed, presets) in fixture().as_object().unwrap() {
        for (id, sets) in presets.as_object().unwrap() {
            if id == "test_world" {
                continue;
            }
            let g = generator(seed_of(seed), preset(id));
            for set in StructureSet::ALL {
                let allowed = g.allows(set);
                assert!(!allowed || sets.get(set.name()).is_some(), "{id} has {}", set.name());
            }
            for (set, found) in sets.as_object().unwrap() {
                for (i, ring) in found["rings"].as_array().into_iter().flatten().enumerate() {
                    let start = g.strongholds.start(&g, i).div_euclid(IVec2::splat(16));
                    assert_eq!(start, vec2(ring), "{id}: ring position {i}, seeded by 0");
                }
                let starts = found["starts"].as_array().unwrap();
                assert!(!starts.is_empty(), "{id} {set}");
                for start in starts {
                    let chunk = vec2(&start["chunk"]);
                    let java = bounds(&start["box"]);
                    let name = start["structure"].as_str().unwrap();
                    let at = format!("{seed} {id} {name} at {chunk}");
                    checked += 1;
                    let kind = match set.as_str() {
                        "villages" => {
                            let region = chunk.div_euclid(IVec2::splat(34));
                            assert_eq!(g.villages.candidate(region), chunk * 16, "{at}");
                            let v = g.villages.get(&g, region).expect(&at);
                            assert_eq!(v.style.start_pool().split('/').nth(1), name.strip_prefix("village_"), "{at}");
                            // The game grows its own villages: only their
                            // ground is Java's.
                            assert!((v.bounds.min.y - java.min.y).abs() <= 3, "{at}: {:?} {java:?}", v.bounds);
                            continue;
                        }
                        "mineshafts" => {
                            let shaft = g.mineshafts.get(&g, chunk).expect(&at);
                            let own = shaft.pieces.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b)).unwrap();
                            assert_eq!(own, java, "{at}");
                            continue;
                        }
                        "strongholds" => {
                            let corner = chunk * 16;
                            let near = g.strongholds.near(&g, corner, corner + 15);
                            let own = near.iter().map(|s| s.pieces.iter().map(|p| p.bounds));
                            let own: Vec<_> = own.map(|p| p.reduce(|a, b| a.union(&b)).unwrap()).collect();
                            assert!(own.contains(&java), "{at}: {own:?} {java:?}");
                            continue;
                        }
                        "ruined_portals" => {
                            let region = chunk.div_euclid(IVec2::splat(40));
                            assert_eq!(g.ruined_portals.start(region), chunk, "{at}");
                            let p = g.ruined_portals.get(&g, region).expect(&at);
                            // The game's portals are their own shapes, so
                            // how deep a buried one lies differs; that it is
                            // buried doesn't.
                            let ground = g.column(0, 0).height;
                            assert_eq!(p.origin.y == ground, java.min.y == ground, "{at}: {}", p.origin);
                            assert!(p.origin.y <= ground, "{at}: {}", p.origin);
                            continue;
                        }
                        "pillager_outposts" => Kind::Outpost,
                        "desert_pyramids" => Kind::DesertPyramid,
                        "igloos" => Kind::Igloo,
                        "shipwrecks" => Kind::Shipwreck,
                        "ocean_ruins" => Kind::OceanRuin,
                        "ocean_monuments" => Kind::Monument,
                        other => panic!("{other}"),
                    };
                    let centre = IVec3::new(chunk.x * 16 + 8, 0, chunk.y * 16 + 8);
                    let near = g.temples.near(&g, centre, 8);
                    let built = near.iter().find(|b| b.kind == kind).unwrap_or_else(|| panic!("{at}"));
                    let own = built.bounds;
                    if matches!(kind, Kind::Outpost | Kind::Igloo) {
                        // Their own designs too: in the same place.
                        let lo = own.min.max(java.min - 3).with_y(0);
                        assert!(own.max.min(java.max + 3).cmpge(lo).all(), "{at}: {own:?} {java:?}");
                    } else {
                        let sides = |b: Bounds| (b.min.x, b.min.z, b.max.x, b.max.z);
                        assert_eq!(sides(own), sides(java), "{at}");
                    }
                }
            }
        }
    }
    assert!(checked > 100, "{checked}");
}

/// The blocks that tell a structure of `set`, how many of them the nearest
/// one has at least, and the heights they are at in land whose highest block
/// is at `ground`. A mineshaft and a stronghold are at their pieces' lowest
/// height, 2, however thin the land is (`FlatLevelSource` has its sea at the
/// bottom and `moveBelowSeaLevel` nowhere to move them). Over the land a
/// stronghold has only what `generateBox` sets in air, and a mineshaft
/// nothing (`isInterior`, `isSupportingBox`).
fn told_by(set: &str, ground: i32) -> (&'static [&'static str], usize, i32, i32) {
    match set {
        "villages" => (&["planks", "smooth sandstone", "cobblestone"], 40, ground - 3, ground + 30),
        "pillager_outposts" => (&["dark oak log"], 20, ground + 1, ground + 27),
        "strongholds" => (&["end portal frame"], 1, 2, 29),
        "mineshafts" => (&["rail", "cobweb", "oak planks"], 20, 2, 24),
        "ruined_portals" => (&["obsidian"], 4, -64, ground + 20),
        "desert_pyramids" => (&["tnt"], 9, ground - 15, ground - 10),
        "igloos" => (&["snow"], 30, ground + 1, ground + 6),
        "shipwrecks" => (&["chest"], 1, ground + 1, ground + 24),
        "ocean_ruins" => (&["stone bricks"], 5, ground + 1, ground + 12),
        "ocean_monuments" => (&["prismarine bricks"], 1000, ground + 1, 61),
        other => panic!("{other}"),
    }
}

/// Whether `/locate structure` finds the set whose nearest start is Java's
/// `structure` by `name`: that name, or the one for all of its kinds.
fn named(structure: &str, name: &str) -> bool {
    structure == name
        || match name {
            "abandoned_mineshaft" => structure == "mineshaft",
            "ocean_ruin" | "village" => structure.starts_with(name),
            _ => false,
        }
}

/// The nearest structure of every set of every preset stands in its land,
/// and `/locate` finds it and nothing the preset hasn't got.
#[test]
fn every_structure_of_every_preset_stands_in_its_land() {
    let java = fixture();
    for p in presets::presets() {
        let id = p.id;
        // Without what grows round them.
        let settings = FlatSettings { lakes: false, features: false, ..p.settings.clone() };
        let g = generator(SEED, settings.clone());
        let ground = g.column(0, 0).height;
        let sets = java[&SEED.to_string()][id].as_object().unwrap();
        for (set, found) in sets {
            let start = &found["starts"][0];
            let name = start["structure"].as_str().unwrap();
            let b = bounds(&start["box"]);
            let (lo, hi) = (b.min.div_euclid(IVec3::splat(32)), b.max.div_euclid(IVec3::splat(32)));
            let built = changes(&g, &settings, IVec2::new(lo.x, lo.z), IVec2::new(hi.x, hi.z));
            let (marks, least, low, high) = told_by(set, ground);
            let told = built
                .iter()
                .filter(|(p, b)| marks.iter().any(|m| b.name().ends_with(m)) && (low..=high).contains(&p.y))
                .count();
            if set == "mineshafts" && ground < low {
                let told = built.iter().filter(|(_, b)| marks.contains(&b.name())).count();
                assert_eq!(told, 0, "{id} {name}: nothing in the air over ground {ground}");
            } else {
                assert!(told >= least, "{id} {name}: {told} of {least} between {low} and {high}, ground {ground}");
            }
            assert!(built.iter().all(|(p, _)| p.y > -64), "{id} {name}: `getWritableArea` leaves the bottom alone");
        }
        for name in STRUCTURES {
            let found = search(&g, IVec3::ZERO, &Locate::Structure(name.into()));
            let has = sets.values().any(|set| named(set["starts"][0]["structure"].as_str().unwrap(), name));
            assert_eq!(found.is_some(), has, "{id} {name}: {found:?}");
        }
    }
}

/// Over thin land a stronghold's rooms have no walls (`generateBox` with
/// `skipAir`), its portal room is whole, and the water of its fountains is
/// set flowing (`placeBlock`), with no floor to keep it.
#[test]
fn strongholds_hang_over_thin_land() {
    use crate::world::stronghold::Kind;
    let settings = FlatSettings { lakes: false, features: false, ..preset("overworld") };
    let g = generator(SEED, settings.clone());
    let (mut open, mut fountains) = (0, 0);
    for i in 0..6 {
        let start = g.strongholds.start(&g, i);
        for s in g.strongholds.near(&g, start, start + 15) {
            let box_ = s.pieces.iter().map(|p| p.bounds).reduce(|a, b| a.union(&b)).unwrap();
            let (lo, hi) = (chunk_of(box_.min), chunk_of(box_.max));
            let built = changes(&g, &settings, IVec2::new(lo.x, lo.z), IVec2::new(hi.x, hi.z));
            let built: FxHashMap<IVec3, Block> = built.into_iter().collect();
            let at = |p: IVec3| built.get(&p).copied().unwrap_or(Block::AIR);
            for p in &s.pieces {
                let corners = [p.bounds.min, p.bounds.max].map(at);
                match p.kind {
                    Kind::PortalRoom => assert!(corners.iter().all(|&b| b != Block::AIR), "{:?}", p.bounds),
                    Kind::StairsDown => open += usize::from(corners == [Block::AIR; 2]),
                    _ => {}
                }
            }
            for x in lo.x..=hi.x {
                for (y, z) in (0..=1).flat_map(|y| (lo.z..=hi.z).map(move |z| (y, z))) {
                    for p in g.flat_ticks(IVec3::new(x, y, z)) {
                        assert_eq!((at(p), at(p + IVec3::X)), (Block::WATER, Block::AIR), "{p}");
                        fountains += 1;
                    }
                }
            }
        }
    }
    assert!(open > 0 && fountains > 0, "{open} open stairs and {fountains} fountains");
}

/// `LakeFeature`: lava lakes, in a world that asks for them alone.
#[test]
fn lava_lakes_come_with_their_switch() {
    let settings = FlatSettings { lakes: true, ..bare(preset("tunnelers_dream")) };
    let g = generator(SEED, settings.clone());
    let built = changes(&g, &settings, IVec2::splat(-2), IVec2::splat(2));
    let lava = built.iter().filter(|(_, b)| *b == Block::LAVA).count();
    assert!(lava > 100, "{lava}");
    for (p, b) in &built {
        assert!(matches!(*b, Block::LAVA | Block::AIR | Block::STONE), "{p}: {}", b.name());
    }
    // Over thin land only the ones on the surface fit.
    let settings = FlatSettings { lakes: true, ..bare(preset("overworld")) };
    let g = generator(SEED, settings.clone());
    let built = changes(&g, &settings, IVec2::splat(-12), IVec2::splat(12));
    let lava: Vec<_> = built.iter().filter(|(_, b)| *b == Block::LAVA).collect();
    assert!(!lava.is_empty());
    assert!(lava.iter().all(|(p, _)| p.y < 0), "none stands over the land");
}

/// The biomes' own features on flat land: in every biome a flat world can
/// have, everything stands on what holds it up and no plant is cut in half,
/// whichever chunk is made first.
#[test]
fn every_biomes_features_grow_on_flat_land() {
    let (lo, hi) = (IVec2::new(-1, -1), IVec2::new(1, 1));
    let mut floating = std::collections::BTreeMap::new();
    let of_flat_land = |b: &BiomeName| b.overworld().is_some_and(|b| b.is_overworld() || b == Biome::TheVoid);
    for biome in BiomeName::all().filter(of_flat_land) {
        let settings = FlatSettings { biome, features: true, ..bare(preset("overworld")) };
        let g = generator(SEED, settings.clone());
        let grown = changes(&g, &settings, lo, hi);
        assert!(!grown.is_empty(), "{}", biome.name());
        // The same land made from the other end.
        let again = generator(SEED, settings.clone());
        for z in (lo.y..=hi.y).rev() {
            for x in (lo.x..=hi.x).rev() {
                let c = IVec2::new(x, z);
                for (a, b) in blocks_of(&g, c).zip(blocks_of(&again, c)) {
                    assert_eq!(a, b, "{}", biome.name());
                }
            }
        }
        let land = Land { g: &g, chunks: Default::default() };
        for (p, b) in grown {
            let below = land.block(p - IVec3::Y).unwrap();
            if !b.is_opaque() && !features::stays(g.generation, b, below) {
                floating.entry((biome.name(), b.name(), below.name())).or_insert(p);
            }
            if let Some((kind, upper)) = ob::generated_double_of(b) {
                let other = land.block(if upper { p - IVec3::Y } else { p + IVec3::Y }).unwrap();
                assert_eq!(ob::generated_double_of(other), Some((kind, !upper)), "{} at {p}", biome.name());
            }
        }
    }
    assert!(floating.is_empty(), "{floating:#?}");
}

/// Whether what `b` at `p` hangs from or clings to is there, by the rules a
/// change beside it asks (`canSurvive` and `updateShape`).
pub(super) fn held(land: &Land, p: IVec3, b: Block) -> bool {
    use crate::world::nether_biome_blocks::{Vine, hangs_from};
    use crate::world::{cave_blocks, ice_blocks, plant_ages::plain, vines};
    let at = |d: IVec3| land.block(p + d);
    if let Some(faces) = vines::faces(b) {
        return vines::updated(faces, &at) == faces;
    }
    if let Some(kept) = cave_blocks::supported_faces(b, |i| at(cave_blocks::DIRS[i])) {
        return kept == Some(b);
    }
    let b = plain(b.canonical());
    let clings = ob::wall_of(b).and_then(|wall| ob::wall_ok(b, at(wall.offset())?)).or_else(|| {
        let (way, _) = ice_blocks::crystal_of(b)?;
        ice_blocks::crystal_supported(b, at(-ice_blocks::DIRECTIONS[way as usize])?.canonical())
    });
    let weeps = matches!(Vine::of(b), Some((Vine::Weeping, _)));
    at(IVec3::Y).and_then(|above| ob::hangs_from(b, plain(above.canonical()))) != Some(false)
        && clings != Some(false)
        && (!weeps || at(IVec3::Y).is_some_and(hangs_from))
}

/// Whether `b` at `p`, if it is of a plant that grows on, is its tip at its
/// end and nowhere else.
pub(super) fn ends_right(land: &Land, p: IVec3, b: Block) -> bool {
    use crate::world::nether_biome_blocks::Vine;
    use crate::world::plant_ages::{head, is_cave_vines, is_kelp};
    let moss = |b: Block| matches!(b, ob::PALE_HANGING_MOSS | ob::PALE_HANGING_MOSS_TIP);
    let at = |d: IVec3| land.block(p + d).unwrap();
    let (tip, runs_on) = if is_kelp(b) {
        (head(b).is_some(), is_kelp(at(IVec3::Y)))
    } else if is_cave_vines(b) {
        (head(b).is_some(), is_cave_vines(at(IVec3::NEG_Y)))
    } else if moss(b) {
        (b == ob::PALE_HANGING_MOSS_TIP, moss(at(IVec3::NEG_Y)))
    } else if let Some((vine, age)) = Vine::of(b) {
        (age.is_some(), Vine::of(at(vine.grows())).is_some_and(|(v, _)| v == vine))
    } else {
        return true;
    };
    tip != runs_on
}

/// What hangs or clings (vines, moss, roots, spikes, lichen) has its hold
/// too, over open land and in a cave between two layers, and a plant that
/// grows on has its tip at its end alone.
#[test]
fn nothing_hangs_from_nothing_on_flat_land() {
    const OPEN: &str = "minecraft:bedrock,60*minecraft:stone,3*minecraft:dirt,minecraft:grass_block";
    const SEA: &str = "minecraft:bedrock,20*minecraft:stone,3*minecraft:sand,30*minecraft:water";
    const CAVE: &str = "minecraft:bedrock,40*minecraft:stone,2*minecraft:moss_block,30*minecraft:air,\
                        20*minecraft:stone,2*minecraft:dirt,minecraft:grass_block";
    let (mut loose, mut tips) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
    for (land, biomes) in [
        (OPEN, &["swamp", "mangrove_swamp", "jungle", "bamboo_jungle", "pale_garden", "deep_dark"][..]),
        (SEA, &["lukewarm_ocean", "cold_ocean", "warm_ocean"]),
        (CAVE, &["lush_caves", "dripstone_caves", "sulfur_caves", "ice_caves", "deep_dark"]),
    ] {
        for name in biomes {
            let settings =
                FlatSettings { features: true, ..bare(preset("overworld").with_text(&format!("{land};{name}"))) };
            assert_eq!(settings.biome.name(), *name);
            let g = generator(SEED, settings.clone());
            let land = Land { g: &g, chunks: Default::default() };
            for (p, b) in changes(&g, &settings, IVec2::splat(-1), IVec2::splat(1)) {
                if !held(&land, p, b) {
                    let above = land.block(p + IVec3::Y).unwrap().name();
                    loose.entry((*name, b.name(), above)).or_insert((0, p)).0 += 1;
                }
                if !ends_right(&land, p, b) {
                    tips.entry((*name, b.name())).or_insert((0, p)).0 += 1;
                }
            }
        }
    }
    assert!(loose.is_empty() && tips.is_empty(), "held by nothing: {loose:#?}\nbroken off or run on: {tips:#?}");
}

/// `MultifaceGrowthFeature.place` sets out from its origin at every step of
/// its search (`pos.setWithOffset(origin, searchDirection)`), so a sculk
/// vein grows on a floor one or two blocks under the origin and on none
/// further down, for all its `search_range` of 20. The Deep Dark tries it
/// 227 times a chunk, nearly all of them in the air over flat land.
#[test]
fn sculk_veins_grow_no_further_down_than_javas() {
    let land = FlatSettings::default().with_text("64*minecraft:stone;minecraft:deep_dark");
    let g = generator(SEED, bare(land));
    let flat = g.flat.as_ref().unwrap();
    let (_, vein) = java_feature::flat_placed("sculk_vein").unwrap();
    let grows = |up: i32| {
        let from = IVec3::new(8, flat.ground + up, 8);
        let tries = (0..16).filter(|&n| {
            let mut level = features::FlatLevel::new(&g, flat, IVec2::ZERO, Vec::new());
            java_feature::place(vein, &mut level, &mut Rng(n), from)
        });
        tries.count()
    };
    let grown: Vec<_> = (1..=24).filter(|&up| grows(up) > 0).collect();
    assert_eq!((grown, grows(1), grows(2)), (vec![1, 2], 16, 16));
}

/// Which land a structure takes, where the biome would have it: a pyramid
/// and a jungle temple stand where the ground isn't under the sea level, -63
/// (`SinglePieceStructure`), and a mansion where it is 60 at least
/// (`WoodlandMansionStructure`). Villages and strongholds take any. Read
/// from the jar too, for eight kinds of land in every biome.
#[test]
fn custom_land_decides_which_structures_fit() {
    let land = |layers: &str, biome: &str| {
        let settings = FlatSettings { structures: None, ..bare(FlatSettings::default()) }
            .with_text(&format!("{layers};minecraft:{biome}"));
        assert_eq!((settings.structures.as_ref(), settings.biome.name()), (None, biome));
        settings
    };
    let nearest = |layers: &str, biome: &str, name: &str| {
        let what = Locate::Structure(name.into());
        search(&generator(SEED, land(layers, biome)), IVec3::ZERO, &what)
    };
    let has = |layers: &str, biome: &str, name: &str| nearest(layers, biome, name).is_some();
    for (layers, low, high) in [
        ("minecraft:bedrock", false, false),
        ("3*minecraft:air", false, false),
        ("2*minecraft:bedrock", true, false),
        ("124*minecraft:stone", true, false),
        ("125*minecraft:stone", true, true),
        ("384*minecraft:stone", true, true),
    ] {
        assert_eq!(has(layers, "desert", "desert_pyramid"), low, "{layers}");
        assert_eq!(has(layers, "jungle", "jungle_pyramid"), low, "{layers}");
        assert_eq!(has(layers, "dark_forest", "mansion"), high, "{layers}");
        assert!(has(layers, "plains", "village") && has(layers, "plains", "stronghold"), "{layers}");
        assert!(!has(layers, "plains", "desert_pyramid"), "{layers}");
    }
    // Its lowest floor takes the place of the ground's top block.
    let at = nearest("125*minecraft:stone", "dark_forest", "mansion").unwrap();
    let settings = FlatSettings { structures: None, ..bare(FlatSettings::default()) }
        .with_text("125*minecraft:stone;minecraft:dark_forest");
    let chunk = IVec2::new(at.x, at.z).div_euclid(IVec2::splat(16));
    assert_eq!(crate::world::mansion::start(&generator(SEED, settings), chunk).unwrap().origin.y, 60);
}

/// The worlds of the game's own fixtures keep their features: nothing in
/// the older two files names what only the flat worlds' file has.
#[test]
fn older_features_reach_nothing_of_the_flat_worlds_file() {
    let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let older = [
        read(include_str!("../../../../tests/fixtures/java/26.3/features.json")),
        read(include_str!("../../../../tests/fixtures/java/26.4/ice_caves.json")),
    ];
    let flat = read(include_str!("../../../../tests/fixtures/java/26.4.1/flat_features.json"));
    fn strings<'v>(v: &'v Value, out: &mut FxHashSet<&'v str>) {
        match v {
            Value::String(s) => {
                out.insert(s.trim_start_matches('#').trim_start_matches("minecraft:"));
            }
            Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
            Value::Object(o) => o.values().for_each(|v| strings(v, out)),
            _ => {}
        }
    }
    let mut named = FxHashSet::default();
    for file in &older {
        for table in ["placed", "configured", "providers"] {
            strings(&file[table], &mut named);
        }
    }
    named.extend(crate::world::terrain::java_placed::ENTRIES.iter().map(|e| e.name));
    let mut own = 0;
    for table in ["placed", "configured", "providers", "tags"] {
        for name in flat[table].as_object().unwrap().keys() {
            if older.iter().all(|f| f[table].get(name).is_none()) {
                own += 1;
                assert!(!named.contains(name.as_str()), "{table} {name}");
            }
        }
    }
    assert!(own > 100, "{own}");
}

/// What each preset makes, so that a later change to it is seen: worlds
/// people have made have to go on as they began.
#[test]
fn generated_flat_chunks_stay_identical() {
    let mut made = Vec::new();
    for p in presets::presets() {
        let g = generator(SEED, p.settings.clone());
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        // The last two hold a mineshaft and a stronghold.
        for (x, z) in [(0, 0), (-1, -1), (10, 2), (2, -8), (2, -1), (-10, -54)] {
            let c = IVec2::new(x, z);
            for (_, b) in blocks_of(&g, c) {
                hash = (hash ^ u64::from(b.0)).wrapping_mul(0x100_0000_01b3);
            }
        }
        made.push((p.id, hash));
    }
    assert_eq!(
        made,
        [
            ("classic_flat", 0xb01f_c93e_d809_82ec),
            ("tunnelers_dream", 0xb080_c20b_3ef5_fa5e),
            ("water_world", 0x27f3_81ad_d85c_2f0f),
            ("overworld", 0x731e_7250_ac27_1444),
            ("snowy_kingdom", 0x5f5d_e097_db7d_68a8),
            ("bottomless_pit", 0x01da_92ec_8ccc_72db),
            ("desert", 0xa96d_70f5_6c30_5f6e),
            ("redstone_ready", 0x786f_7b36_a9f5_a325),
            ("the_void", 0x8db7_3c4a_07c3_a6d4),
        ],
        "{made:x?}"
    );
}
