//! v1.14 Track 15: Large Biomes, Amplified and Single Biome worlds from the
//! inside of the generator: pinned chunks, their shape and what a biome of
//! another dimension brings and leaves out. `tests/noise_world_types.rs` has
//! what a player meets.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::{IVec2, IVec3};

use super::*;
use crate::enchant::JavaRandom;
use crate::world::chunk::chunk_of;
use crate::world::dried_ghast::DRIED_GHAST;
use crate::world::end::java_spikes;
use crate::world::fortress::Feature;
use crate::world::world_type::{BiomeName, WorldKind};

const SEED: u64 = 12345;

pub(super) fn options(kind: WorldKind, structures: bool) -> Generator {
    let options = WorldOptions { structures, ..WorldOptions::new(kind) };
    Generator::with_options(SEED, Dimension::Overworld, Generation::LATEST, Arc::new(options))
}

/// A world of this type without structures.
pub(super) fn of(kind: WorldKind) -> Generator {
    options(kind, false)
}

fn single(biome: Biome) -> WorldKind {
    WorldKind::SingleBiome(BiomeName::from(biome))
}

/// A world of one biome, without structures.
pub(super) fn one(biome: Biome) -> Generator {
    of(single(biome))
}

/// A world of one biome, with structures.
pub(super) fn built(biome: Biome) -> Generator {
    options(single(biome), true)
}

pub(super) fn chunks_at(x: i32, z: i32) -> impl Iterator<Item = IVec3> {
    (Dimension::Overworld.min_y() / CHUNK_SIZE_I..Dimension::Overworld.max_y() / CHUNK_SIZE_I)
        .map(move |y| IVec3::new(x, y, z))
}

fn block(g: &Generator, p: IVec3) -> Block {
    let c = chunk_of(p);
    let l = (p - c * CHUNK_SIZE_I).as_usizevec3();
    g.generate(c).get(l.x, l.y, l.z)
}

/// Every block in `n` by `n` chunk columns round the origin.
pub(super) fn blocks_round(g: &Generator, n: i32) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    for (x, z) in (-n / 2..n - n / 2).flat_map(|x| (-n / 2..n - n / 2).map(move |z| (x, z))) {
        for c in chunks_at(x, z) {
            g.generate(c).for_each_block(|b| _ = out.insert(b.name()));
        }
    }
    out
}

fn fnv(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash = (*hash ^ u64::from(b)).wrapping_mul(0x100_0000_01B3);
    }
}

/// The blocks, the chests and spawners and the spawn of a world, hashed.
fn pin(g: &Generator) -> [u64; 2] {
    let (mut blocks, mut features) = (0xCBF2_9CE4_8422_2325, 0xCBF2_9CE4_8422_2325);
    for (x, z) in [(0, 0), (-7, 4), (30, 30), (2, 2), (-3, -8)] {
        for c in chunks_at(x, z) {
            g.generate(c).for_each_block(|b| fnv(&mut blocks, &b.0.to_le_bytes()));
            fnv(&mut features, format!("{c} {:?}", g.structure_features(c)).as_bytes());
        }
    }
    fnv(&mut features, format!("{}", g.find_spawn()).as_bytes());
    [blocks, features]
}

/// What the three types generate is as fixed as an ordinary world is: a save
/// keeps only the chunks a player changed. A change here needs a new
/// `Generation`, never a new number.
#[test]
fn pinned_worlds() {
    const PINS: &[(&str, [u64; 2])] = &[
        ("large_biomes", [0xF33F_961F_720E_F6DC, 0x19B4_423D_ED59_90B3]),
        ("amplified", [0x6540_FB2E_B105_D616, 0x1433_B004_E484_F294]),
        ("plains", [0x3909_4147_67E9_ECF4, 0x7563_CF7C_5D93_7B6A]),
        ("desert", [0x0E28_281C_E778_C58F, 0x33DA_15D5_C093_38D8]),
        ("ocean", [0x761A_865D_E0C4_B388, 0x33DA_15D5_C093_38D8]),
        ("eroded_badlands", [0xFE72_BC0E_456A_B979, 0x87AE_F9D8_C5F4_C0A9]),
        ("deep_dark", [0x4AB5_9B6B_8458_DE17, 0x33DA_15D5_C093_38D8]),
        ("lush_caves", [0x7B61_41A4_D408_D353, 0x7563_CF7C_5D93_7B6A]),
        ("dripstone_caves", [0x6153_C3AE_8063_1415, 0x7563_CF7C_5D93_7B6A]),
        ("sulfur_caves", [0x0B22_04F5_DCDA_55F3, 0x7563_CF7C_5D93_7B6A]),
        ("ice_caves", [0x532E_BE33_61EE_5C83, 0x7563_CF7C_5D93_7B6A]),
        ("crimson_forest", [0xD08B_633F_740D_6331, 0x33DA_15D5_C093_38D8]),
        ("soul_sand_valley", [0x6C0A_C616_F744_FA06, 0x33DA_15D5_C093_38D8]),
        ("basalt_deltas", [0x0DF2_D112_C190_2686, 0x33DA_15D5_C093_38D8]),
        ("the_end", [0x19F3_3CE5_1C1A_A64E, 0x33DA_15D5_C093_38D8]),
        ("end_highlands", [0xB292_72BC_C145_0636, 0x33DA_15D5_C093_38D8]),
        ("small_end_islands", [0x57B8_3B97_9087_E0F3, 0x33DA_15D5_C093_38D8]),
        ("the_void", [0xF13B_F457_4D43_9444, 0x33DA_15D5_C093_38D8]),
    ];
    let kinds = [("large_biomes", WorldKind::LargeBiomes), ("amplified", WorldKind::Amplified)].into_iter();
    let biomes = [
        Biome::Plains,
        Biome::Desert,
        Biome::Ocean,
        Biome::ErodedBadlands,
        Biome::DeepDark,
        Biome::LushCaves,
        Biome::DripstoneCaves,
        Biome::SulfurCaves,
        Biome::IceCaves,
        Biome::CrimsonForest,
        Biome::SoulSandValley,
        Biome::BasaltDeltas,
        Biome::TheEnd,
        Biome::EndHighlands,
        Biome::SmallEndIslands,
        Biome::TheVoid,
    ];
    let ours: Vec<(&str, [u64; 2])> = std::thread::scope(|s| {
        let runs: Vec<_> = kinds
            .chain(biomes.map(|b| (b.name(), single(b))))
            .map(|(name, kind)| s.spawn(move || (name, pin(&options(kind, true)))))
            .collect();
        runs.into_iter().map(|r| r.join().unwrap()).collect()
    });
    let table: String =
        ours.iter().map(|(n, p)| format!("        ({n:?}, [{:#018X}, {:#018X}]),\n", p[0], p[1])).collect();
    assert_eq!(ours, PINS, "\n{table}");
}

/// Java's `large_biomes` noise parameters start two octaves lower: four
/// times as far between the same values.
#[test]
fn large_biomes_are_four_times_as_wide() {
    let (small, large) = (of(WorldKind::Default), of(WorldKind::LargeBiomes));
    // Biomes along four lines, counted by where one ends.
    let ends = |g: &Generator| {
        let mut n = 0;
        for line in 0..4 {
            let at = |i: i32| g.surface_biome(i * 16 - 16_000, line * 9000 - 13_000);
            n += (1..2000).filter(|&i| at(i) != at(i - 1)).count();
        }
        n as f32
    };
    let ratio = ends(&small) / ends(&large);
    // Rivers and the bands of the peaks come with weirdness, which stays.
    assert!((1.7..4.5).contains(&ratio), "{ratio} times as many borders");
}

/// Java's Amplified doubles what rises over the sea and lets the noise carve
/// it: higher land, pieces over open air, and the sky left clear at the top.
/// Measured over the same places as `overworld_amplified/sloped_cheese` of
/// Java 26.4.1 was for seeds 12345, 1, 7 and 42: 26 to 31 of 100 columns of
/// land have open air under rock, 21 to 25 blocks of it, the highest rock is
/// at y 312 to 317, and an ordinary world has one to five such columns.
#[test]
fn amplified_land_towers_and_overhangs() {
    let measure = |kind: WorldKind, seed: u64| {
        let options = WorldOptions { structures: false, ..WorldOptions::new(kind.clone()) };
        let g = Generator::with_options(seed, Dimension::Overworld, Generation::LATEST, Arc::new(options));
        let (mut top, mut land, mut hills, mut overhangs, mut gaps) = (i32::MIN, 0, 0, 0, 0);
        for (x, z) in (-24..24).flat_map(|x| (-24..24).map(move |z| (x * 48, z * 48))) {
            let column = g.structure_column(x, z);
            let height = column.top(true);
            top = top.max(height);
            land += usize::from(height >= SEA_LEVEL);
            hills += usize::from(height > 130);
            let air = (SEA_LEVEL..height).filter(|&y| column.get(y) == Block::AIR).count();
            overhangs += usize::from(air > 0);
            gaps += air;
        }
        println!(
            "{} {seed}: highest {top}, {land} land, {hills} over y 130, {overhangs} overhanging by {}",
            kind.preset_name(),
            gaps / overhangs.max(1)
        );
        (top, land, hills, overhangs, gaps)
    };
    let seeds = [12345, 1, 7, 42];
    let of = |kind: WorldKind| {
        std::thread::scope(|s| {
            let runs = seeds.map(|seed| {
                let kind = kind.clone();
                s.spawn(move || measure(kind, seed))
            });
            runs.map(|r| r.join().unwrap())
        })
    };
    let sum = |m: &[(i32, usize, usize, usize, usize); 4]| {
        m.iter().fold([0; 4], |a, m| [a[0] + m.1, a[1] + m.2, a[2] + m.3, a[3] + m.4])
    };
    let (ordinary, amplified) = (of(WorldKind::Default), of(WorldKind::Amplified));
    let ([_, hills, few, _], [land, mountains, many, gaps]) = (sum(&ordinary), sum(&amplified));
    for (a, b) in ordinary.iter().zip(&amplified) {
        assert!(b.0 > a.0 + 30 && b.0 < 319, "{} and {}", b.0, a.0);
    }
    assert!(mountains > 2 * hills, "{mountains} and {hills}");
    let share = many as f32 / land as f32;
    assert!((0.2..0.4).contains(&share) && many > 5 * few, "{share} of the land, {few} in ordinary worlds");
    assert!((14..35).contains(&(gaps / many)), "{} blocks", gaps / many);
}

/// `FixedBiomeSource.getNoiseBiome`: the same biome at every place and
/// depth, for whatever asks, whichever of Java's biomes it is.
#[test]
fn a_single_biome_is_everywhere() {
    for biome in Biome::ALL {
        let g = one(biome);
        for p in [IVec3::new(0, 70, 0), IVec3::new(5000, -50, -900), IVec3::new(-31, 319, 12), IVec3::new(8, -64, 7)] {
            assert_eq!(g.biome_at(p), biome, "at {p}");
            assert_eq!(g.surface_biome(p.x, p.z), biome);
            assert_eq!(g.column(p.x, p.z).biome, biome);
            // `FixedBiomeSource.findClosestBiome3d`: right here, or nowhere.
            assert_eq!(g.locate_biome(p, biome, 6400), Some(p.with_y(p.y.max(-63))));
            assert_eq!(
                g.locate_biome(p, if biome == Biome::Plains { Biome::Desert } else { Biome::Plains }, 6400),
                None
            );
        }
        let tint = g.tint_biomes(3, -2);
        assert!(tint.iter().all(|&t| t == tint[0]), "{biome:?}");
        let snow = g.snow_lines(3, -2);
        assert!(snow.iter().all(|&y| y == snow[0]), "{biome:?}");
        // Its other dimensions are as in any world.
        assert_eq!(g.sibling(Dimension::Nether).fixed_biome(), None);
    }
}

/// `minecraft:overworld`'s noise settings stay whatever the biome is: the
/// land has the hills, seas and rivers of the same seed's ordinary world.
#[test]
fn a_single_biome_covers_the_ordinary_land() {
    let ordinary = of(WorldKind::Default);
    for biome in
        [Biome::Plains, Biome::Ocean, Biome::JaggedPeaks, Biome::MushroomFields, Biome::NetherWastes, Biome::TheVoid]
    {
        let g = one(biome);
        for (x, z) in (-12..12).flat_map(|x| (-12..12).map(move |z| (x * 97, z * 97))) {
            assert_eq!(g.column(x, z).height, ordinary.column(x, z).height, "{biome:?} at {x} {z}");
        }
    }
}

/// `material_rule/overworld/surface.json`: a biome no rule names has grass,
/// dirt under shallow water and gravel further down; `dripstone_caves`,
/// `sulfur_caves` and `ice_caves` have stone. `not_under_deep_water` is
/// `y + 1 >= 63 - 6 - surfaceDepth`: true at y 56 whatever the soil's depth,
/// true at y 54 for most, false at y 48 for all.
#[test]
fn the_ground_is_what_javas_surface_rules_give() {
    let top = |g: &Generator, height: i32| {
        let mut seen = BTreeSet::new();
        for (x, z) in (0..12).flat_map(|x| (0..12).map(move |z| (x * 131, z * 131))) {
            let col = Column { height, ..g.column(x, z) };
            seen.insert(g.surface_block(col, x, z, 0).name());
        }
        seen.into_iter().collect::<Vec<_>>().join(", ")
    };
    let [dry, stone, sand] = [["grass", "dirt"], ["stone", "stone"], ["sand", "sand"]];
    for (biome, [land, shallow], deep) in [
        (Biome::Plains, dry, "gravel"),
        (Biome::Ocean, dry, "gravel"),
        (Biome::River, dry, "gravel"),
        (Biome::LushCaves, dry, "gravel"),
        (Biome::DeepDark, dry, "gravel"),
        (Biome::CrimsonForest, dry, "gravel"),
        (Biome::EndBarrens, dry, "gravel"),
        (Biome::TheVoid, dry, "gravel"),
        (Biome::MushroomFields, ["mycelium", "dirt"], "gravel"),
        (Biome::DripstoneCaves, stone, "gravel"),
        (Biome::SulfurCaves, stone, "gravel"),
        (Biome::IceCaves, stone, "gravel"),
        (Biome::Desert, sand, "gravel"),
        (Biome::WarmOcean, sand, "sand"),
        (Biome::LukewarmOcean, dry, "sand"),
    ] {
        let g = one(biome);
        // The sea's top block is at y 62: ground there has air over it.
        assert_eq!([70, 63, 62].map(|y| top(&g, y)), [land; 3], "{biome:?}");
        assert_eq!([61, 56].map(|y| top(&g, y)), [shallow; 2], "{biome:?}");
        assert_eq!([48, 30].map(|y| top(&g, y)), [deep; 2], "{biome:?}");
        let both = BTreeSet::from([shallow, deep]).into_iter().collect::<Vec<_>>().join(", ");
        assert_eq!(top(&g, 53), both, "{biome:?}");
    }
    // The rules with a noise, a slope or no depth of their own.
    for (biome, shallow, deep) in [
        // `not hole`: orange terracotta however deep the water is.
        (Biome::Badlands, "orange terracotta", "orange terracotta"),
        (Biome::ErodedBadlands, "orange terracotta", "orange terracotta"),
        (Biome::JaggedPeaks, "stone", "stone"),
        (Biome::FrozenPeaks, "dirt, packed ice", "stone"),
        // `under_biome_surface/snowy_slopes` has snow for dry ground alone.
        (Biome::SnowySlopes, "dirt", "gravel"),
        (Biome::Grove, "dirt", "gravel"),
        (Biome::WindsweptHills, "dirt, stone", "gravel"),
        (Biome::WindsweptSavanna, "dirt, stone", "gravel"),
        (Biome::WindsweptGravellyHills, "dirt, gravel, stone", "gravel"),
        (Biome::StonyShore, "gravel, stone", "gravel"),
    ] {
        let g = one(biome);
        assert_eq!([top(&g, 57), top(&g, 40)], [shallow, deep], "{biome:?}");
    }
}

/// `ChunkGeneratorStructureState.hasBiomesForStructureSet`: the world's one
/// biome decides which sets it has, by Java's own tags.
#[test]
fn a_single_biome_has_the_structure_sets_of_its_tags() {
    use crate::world::world_type::StructureSet;
    let java: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4.1/structure_set_biomes.json")).unwrap();
    let java = java["structure_set_biomes"].as_object().unwrap();
    assert_eq!(java.len(), StructureSet::ALL.len());
    for biome in Biome::ALL {
        let options = WorldOptions::new(single(biome));
        for set in StructureSet::ALL {
            let theirs = java[set.name()].as_array().unwrap().iter().any(|b| b == biome.name());
            let ours = options::structure_sets(&options, Dimension::Overworld).contains(set);
            assert_eq!(ours, theirs, "{} in {}", set.name(), biome.name());
            // The Nether and the End keep all of theirs.
            assert!(options::structure_sets(&options, Dimension::Nether).contains(set));
        }
        let off = WorldOptions { structures: false, ..options };
        assert!(StructureSet::ALL.iter().all(|&s| !options::structure_sets(&off, Dimension::Overworld).contains(s)));
    }
}

/// Java's lists for the Nether's, the End's and The Void's biomes hold none
/// of the Overworld's features.
#[test]
fn foreign_biomes_bring_their_own_features_alone() {
    // The land of the noise settings, whatever the biome: its ore veins are
    // `overworld/copper_ore_vein` and `iron_ore_vein`, not features.
    const LAND: [&str; 15] = [
        "air",
        "bedrock",
        "block of raw copper",
        "block of raw iron",
        "copper ore",
        "deepslate",
        "deepslate iron ore",
        "dirt",
        "granite",
        "grass",
        "gravel",
        "lava",
        "stone",
        "tuff",
        "water",
    ];
    let own = |biome: Biome| -> &[&str] {
        match biome {
            Biome::NetherWastes => &["brown mushroom", "red mushroom"],
            Biome::BasaltDeltas => &["basalt", "magma block", "brown mushroom", "red mushroom"],
            Biome::SoulSandValley => &["basalt", "crimson roots"],
            Biome::TheEnd => &["obsidian", "iron bars"],
            Biome::SmallEndIslands => &["end stone"],
            _ => &[],
        }
    };
    let foreign = Biome::ALL.into_iter().filter(|b| !b.is_overworld());
    std::thread::scope(|s| {
        let runs: Vec<_> = foreign.map(|b| s.spawn(move || (b, blocks_round(&one(b), 7)))).collect();
        for run in runs {
            let (biome, blocks) = run.join().unwrap();
            for b in &blocks {
                assert!(LAND.contains(b) || own(biome).contains(b), "{b} in {biome:?}");
            }
            // The commonest of each is in any 49 chunks.
            assert!(own(biome).first().is_none_or(|b| blocks.contains(b) || b.contains("mushroom")), "{biome:?}");
        }
    });
    // `patch_crimson_roots`' height is any of the world's 384, so a patch
    // meets the ground in one Java chunk of fifty.
    let valley = one(Biome::SoulSandValley);
    let patches = (0..400)
        .filter(|i| {
            let built = valley.build_foreign(Biome::SoulSandValley, IVec2::new(i % 20 + 40, i / 20 - 60));
            built.iter().any(|(_, b)| b.name() == "crimson roots")
        })
        .count();
    assert!((1..40).contains(&patches), "{patches} patches of crimson roots");
}

/// The Nether's structures stand where its own do for the seed: a structure
/// set's places come from the seed and its salt, not the dimension.
#[test]
fn a_nether_biomes_overworld_has_the_nethers_structures() {
    let home = IVec2::ZERO;
    let wastes = built(Biome::NetherWastes);
    let nether = wastes.sibling(Dimension::Nether);
    let fortress = wastes.nearest_fortress(home).expect("a fortress");
    println!("fortress {fortress}");
    assert_eq!(Some(fortress), nether.nearest_fortress(home));
    // `NetherFortressPieces`' start is between y 48 and 70.
    assert!((40..=70).contains(&fortress.y), "{fortress}");
    let near = |at: IVec3, r: i32| {
        let c = chunk_of(at);
        (-r..=r).flat_map(move |x| (-r..=r).map(move |z| (c.x + x, c.z + z))).flat_map(|(x, z)| chunks_at(x, z))
    };
    let (mut bricks, mut features) = (0, Vec::new());
    for c in near(fortress, 3) {
        wastes.generate(c).for_each_block(|b| bricks += u32::from(b == Block::NETHER_BRICKS));
        features.extend(wastes.structure_features(c));
    }
    assert!(bricks > 2000, "{bricks} nether bricks");
    assert!(features.iter().any(|(_, f)| matches!(f, Feature::Spawner(crate::entity::MobKind::Blaze))), "{features:?}");
    let inside = near(fortress, 3).map(|c| c * CHUNK_SIZE_I + 16).filter(|&p| wastes.in_fortress_bounds(p.with_y(60)));
    assert!(inside.count() > 0);

    let bastion = wastes.nearest_bastion(home).expect("a bastion");
    println!("bastion {bastion}");
    let mut stone = 0;
    for c in near(bastion, 1) {
        wastes.generate(c).for_each_block(|b| stone += u32::from(b == Block::POLISHED_BLACKSTONE_BRICKS));
    }
    assert!(stone > 200, "{stone} polished blackstone bricks");
    assert!(!wastes.bastions_near(bastion, 32).is_empty());

    // `has_structure/bastion_remnant` leaves basalt deltas out, and the set
    // goes on to its fortress there.
    let deltas = built(Biome::BasaltDeltas);
    assert_eq!(deltas.nearest_bastion(home), None);
    let all = |g: &Generator| {
        let fortresses = g.fortresses().unwrap();
        (-4..4).flat_map(|x| (-4..4).map(move |z| IVec2::new(x, z))).filter(|&r| fortresses.get(r).is_some()).count()
    };
    assert_eq!(all(&deltas), 64);
    assert!((15..40).contains(&all(&wastes)), "{} of 64", all(&wastes));

    // `has_structure/ruined_portal_nether` is every Nether biome: blackstone
    // for stone bricks, and nothing of the other six.
    let portal = wastes.ruined_portals.nearest(&wastes, IVec3::ZERO, 10).expect("a ruined portal");
    println!("ruined portal {portal}");
    let mut seen = BTreeSet::new();
    for c in near(portal, 1) {
        wastes.generate(c).for_each_block(|b| _ = seen.insert(b.name()));
    }
    assert!(seen.contains("obsidian") || seen.contains("crying obsidian"), "{seen:?}");
    assert!(seen.contains("netherrack") && !seen.contains("stone bricks"), "{seen:?}");

    // Fossils, in a soul sand valley alone, lie on ground over the sea.
    assert_eq!(wastes.nearest_nether_fossil(home, 6400), None);
    let valley = built(Biome::SoulSandValley);
    let fossil = valley.nearest_nether_fossil(home, 6400).expect("a fossil");
    println!("fossil {fossil}");
    assert!(fossil.y > SEA_LEVEL, "{fossil}");
    let mut bones = 0;
    for c in near(fossil, 1) {
        valley.generate(c).for_each_block(|b| bones += u32::from(b.name().starts_with("bone block")));
    }
    assert!(bones >= 10, "{bones} bone blocks");
    // `placeDriedGhast`: beside some of them, where the slope leaves room.
    let mut ghasts = 0;
    for c in near(fossil, 5) {
        valley.generate(c).for_each_block(|b| ghasts += i32::from(b.canonical() == DRIED_GHAST));
    }
    println!("{ghasts} dried ghasts");
    assert!((3..100).contains(&ghasts), "{ghasts} dried ghasts");

    // With structures off, none.
    let off = one(Biome::SoulSandValley);
    assert_eq!((off.nearest_fortress(home), off.nearest_bastion(home)), (None, None));
    assert_eq!(off.nearest_nether_fossil(home, 6400), None);
    assert_eq!(off.ruined_portals.nearest(&off, IVec3::ZERO, 10), None);
}

/// `StructurePiece.fillColumnDown` over a cave: every chunk a fortress's
/// pillar passes through agrees on where it ends, on the basalt a soul sand
/// valley or basalt deltas put in the cave too. Each column is compared with
/// one painted in a single piece.
#[test]
fn a_fortress_pillar_ends_in_one_place_across_chunks() {
    // Up to y 127, over any fortress.
    let rows = -2..4;
    for biome in [Biome::SoulSandValley, Biome::BasaltDeltas] {
        let g = built(biome);
        let fortresses = g.fortresses().unwrap();
        let mut crossing = 0;
        let regions = (-2..2).flat_map(|z| (-2..2).map(move |x| IVec2::new(x, z)));
        for fortress in regions.filter_map(|r| fortresses.get(r)).take(3) {
            let (lo, hi) = (chunk_of(fortress.bounds.min), chunk_of(fortress.bounds.max));
            for (x, z) in (lo.z..=hi.z).flat_map(|z| (lo.x..=hi.x).map(move |x| (x, z))) {
                let mut whole = vec![Block::AIR; CHUNK_VOLUME * rows.len()];
                for (y, cells) in rows.clone().zip(whole.as_chunks_mut::<CHUNK_VOLUME>().0) {
                    let c = IVec3::new(x, y, z);
                    g.portal_terrain(c).copy_row(0, &mut cells[..]);
                    g.ruined_portals.paint(&g, cells, c * CHUNK_SIZE_I);
                }
                let base = IVec3::new(x, rows.start, z) * CHUNK_SIZE_I;
                let top = base + IVec3::new(CHUNK_SIZE_I, CHUNK_SIZE_I * rows.len() as i32, CHUNK_SIZE_I) - 1;
                fortresses.paint_box(&mut whole, base, top, &|_, _, _, _| unreachable!("the column is whole"));
                for (y, cells) in rows.clone().zip(whole.as_chunks::<CHUNK_VOLUME>().0) {
                    let c = IVec3::new(x, y, z);
                    let bricks = |b: Block| b == Block::NETHER_BRICKS;
                    // Fossils come after the fortresses.
                    let bones = |b: Block| b.name().starts_with("bone block");
                    let (mut i, mut wrong) = (0, Vec::new());
                    g.generate(c).for_each_block(|b| {
                        let l = IVec3::new(i as i32 % 32, i as i32 / 1024, i as i32 / 32 % 32);
                        if bricks(b) != bricks(cells[i]) && !bones(b) {
                            wrong.push((c * CHUNK_SIZE_I + l, b.name(), cells[i].name()));
                        }
                        crossing += u32::from(l.y == 31 && y < 1 && bricks(b));
                        i += 1;
                    });
                    assert!(wrong.is_empty(), "{biome:?}: {} in {c}: {:?}", wrong.len(), wrong.first());
                }
            }
        }
        println!("{biome:?}: {crossing} pillars cross a chunk border");
        assert!(crossing > 20, "{biome:?}: {crossing}");
    }
}

/// `has_structure/end_city` is `end_highlands` and `end_midlands`: cities of
/// the End's places, on the Overworld's ground.
#[test]
fn end_highlands_have_cities_in_the_overworld() {
    for biome in [Biome::EndHighlands, Biome::EndMidlands] {
        let g = built(biome);
        let city = g.nearest_end_city(IVec2::ZERO, 6400).expect("an End city");
        println!("{biome:?}: city {city}");
        // `EndCityStructure`: nothing lower than 60, which even the sea is over.
        assert!(city.y >= 60, "{city}");
        let c = chunk_of(city);
        let mut purpur = 0;
        for (x, z) in (-2..=2).flat_map(|x| (-2..=2).map(move |z| (c.x + x, c.z + z))) {
            for c in chunks_at(x, z) {
                g.generate(c).for_each_block(|b| purpur += u32::from(b.name().starts_with("purpur")));
            }
        }
        assert!(purpur > 300, "{purpur} purpur");
        let column = IVec2::new(city.x, city.z);
        assert!(!g.end_cities_near(column, column).is_empty());
        // Every chest of the cities round about is in its chunk's list.
        let mut chests = 0;
        for city in g.end_cities_near(IVec2::splat(-1500), IVec2::splat(1500)) {
            for (at, feature) in &city.features {
                assert!(g.structure_features(chunk_of(*at)).contains(&(*at, *feature)), "{at}");
                chests += 1;
            }
        }
        assert!(chests > 5, "{chests}");
    }
    for biome in [Biome::TheEnd, Biome::EndBarrens, Biome::SmallEndIslands, Biome::Plains] {
        assert_eq!(built(biome).nearest_end_city(IVec2::ZERO, 6400), None, "{biome:?}");
    }
    assert_eq!(one(Biome::EndHighlands).nearest_end_city(IVec2::ZERO, 6400), None);
}

/// `end_spike` and `end_platform` build at their fixed places, whatever is
/// there, and `end_island_decorated` its discs between y 55 and 70.
#[test]
fn the_ends_features_stand_in_the_overworld() {
    let g = one(Biome::TheEnd);
    for spike in java_spikes(SEED) {
        let at = |y: i32| block(&g, IVec3::new(spike.x, y, spike.z));
        assert_eq!(at(spike.top), Block::BEDROCK, "{spike:?}");
        assert_eq!([at(spike.top - 1), at(64), at(0), at(-60)], [Block::OBSIDIAN; 4], "{spike:?}");
        assert!(g.spike_crystals().contains(&spike.crystal()));
    }
    assert_eq!(g.spike_crystals().len(), 10);
    assert_eq!(block(&g, IVec3::new(100, 48, 0)), Block::OBSIDIAN);
    assert_eq!(block(&g, IVec3::new(98, 50, 2)), Block::AIR);
    assert!(one(Biome::EndBarrens).spike_crystals().is_empty());

    let islands = one(Biome::SmallEndIslands);
    let mut heights = BTreeSet::new();
    for (x, z) in (-6..6).flat_map(|x| (-6..6).map(move |z| (x, z))) {
        for c in chunks_at(x, z) {
            let chunk = islands.generate(c);
            for (y, lz, lx) in (0..32).flat_map(|y| (0..32).flat_map(move |z| (0..32).map(move |x| (y, z, x)))) {
                if chunk.get(lx, y, lz) == Block::END_STONE {
                    heights.insert(c.y * CHUNK_SIZE_I + y as i32);
                }
            }
        }
    }
    let (low, high) = (heights.first().unwrap(), heights.last().unwrap());
    // The top layer is the origin's, at 55 to 70; at most seven go under it.
    assert!((48..=70).contains(low) && (55..=70).contains(high), "{low} to {high}");
}

/// None of the Overworld's structures are where Java's tags leave them out:
/// `#is_overworld` holds none of the Nether's, the End's or The Void.
#[test]
fn foreign_biomes_have_no_overworld_structures() {
    use crate::commands::locate::{Locate, STRUCTURES, search};
    let found = |biome: Biome| -> Vec<&str> {
        let g = built(biome);
        let from = IVec3::new(0, 64, 0);
        STRUCTURES
            .into_iter()
            .filter(|&n| n != "nether_fortress")
            .filter(|n| search(&g, from, &Locate::Structure((*n).into())).is_some())
            .collect()
    };
    for (biome, expected) in [
        (Biome::CrimsonForest, "bastion_remnant fortress ruined_portal"),
        (Biome::BasaltDeltas, "fortress ruined_portal"),
        (Biome::SoulSandValley, "bastion_remnant fortress nether_fossil ruined_portal"),
        (Biome::EndMidlands, "end_city"),
        (Biome::TheEnd, ""),
        (Biome::TheVoid, ""),
    ] {
        let mut names = found(biome);
        names.sort_unstable();
        names.dedup();
        println!("{biome:?} {names:?}");
        assert_eq!(names.join(" "), expected, "{biome:?}");
    }
}

/// `FixedBiomeSource.findBiomeHorizontal`: a ring position moves by up to 112
/// blocks each way, x drawn first, in a biome strongholds lean to; where
/// they don't, as in an ocean, it stays.
#[test]
fn strongholds_of_one_biome_are_where_java_moves_them() {
    let corners = |g: &Generator| -> Vec<IVec2> { (0..128).map(|i| g.strongholds.start(g, i)).collect() };
    let rings = built(Biome::Ocean);
    let kept = corners(&rings);
    assert_eq!(kept, rings.strongholds.starts());
    let moved = corners(&built(Biome::Plains));
    assert_ne!(moved, kept);
    // The first ring position's fork, drawn as `generateRingPositions` does:
    // an angle and a distance of two `next` each, then `fork`'s `nextLong`.
    let mut random = JavaRandom::new(SEED as i64);
    let mut long = || crate::world::java_pieces::next_long(&mut random);
    let _ = (long(), long());
    let mut fork = JavaRandom::new(long());
    let (dx, dz) = (fork.next_bounded(225) - 112, fork.next_bounded(225) - 112);
    let centre = kept[0] - 2 + 8;
    assert_eq!(moved[0], ((centre + IVec2::new(dx, dz)) >> 4) * 16 + 2);
    for (a, b) in moved.iter().zip(&kept) {
        assert!((*a - *b).abs().max_element() <= 112, "{a} from {b}");
    }
}

/// `Climate.findSpawnPosition` looks for land by the climate alone: a world
/// starts on dry ground in every type and biome.
#[test]
fn a_world_starts_on_land() {
    let kinds = [WorldKind::LargeBiomes, WorldKind::Amplified].into_iter();
    let biomes = [Biome::Ocean, Biome::River, Biome::StonyPeaks, Biome::LushCaves, Biome::NetherWastes, Biome::TheEnd];
    for kind in kinds.chain(biomes.map(single)) {
        for seed in [1, 7, 12345, 987_654_321] {
            let options = Arc::new(WorldOptions::new(kind.clone()));
            let g = Generator::with_options(seed, Dimension::Overworld, Generation::LATEST, options);
            let at = g.find_spawn();
            // The ground as the carvers leave it, before trees and plants.
            let mut land = Carved::new(&g);
            let [under, feet, head] = [-1, 0, 1].map(|y| land.block(at + IVec3::Y * y));
            assert!(
                under.is_solid() && feet == Block::AIR && head == Block::AIR,
                "{kind:?} {seed}: {at} {under:?} {feet:?}"
            );
            assert!(at.y >= SEA_LEVEL, "{kind:?} {seed}: {at}");
        }
    }
}

/// What the seed's land looks like cut through, for tuning.
#[test]
#[ignore = "prints sections and timings; run on Boat with --ignored --nocapture"]
fn print_sections_and_speed() {
    for kind in [WorldKind::Default, WorldKind::Amplified, WorldKind::LargeBiomes] {
        let g = of(kind.clone());
        println!("== {} spawn {}", kind.preset_name(), g.find_spawn());
        let start = std::time::Instant::now();
        let mut chunks = 0;
        for x in -5..5 {
            for z in -5..5 {
                for y in g.dimension.min_y().div_euclid(32)..g.dimension.max_y().div_euclid(32) {
                    g.generate(IVec3::new(x, y, z));
                    chunks += 1;
                }
            }
        }
        println!("{chunks} chunks at {:.2} ms", start.elapsed().as_secs_f64() * 1000.0 / f64::from(chunks));
        for z in [0, 400] {
            let mut carved = Carved::new(&g);
            println!("z {z}");
            for y in (30..320).rev().step_by(5) {
                let row: String = (0..240)
                    .map(|i| match carved.block(IVec3::new(i * 4 - 480, y, z)) {
                        Block::AIR => ' ',
                        Block::WATER => '~',
                        _ => '#',
                    })
                    .collect();
                println!("{y:3} {row}");
            }
        }
        let mut heights: Vec<i32> = (-60..60)
            .flat_map(|x| (-60..60).map(move |z| (x, z)))
            .map(|(x, z)| g.terrain_column(x * 48, z * 48).height)
            .collect();
        heights.sort_unstable();
        let q = |p: f32| heights[((heights.len() - 1) as f32 * p) as usize];
        println!("heights: {:?}", [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 0.97, 1.0].map(q));
    }
}
