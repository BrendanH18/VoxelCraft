//! GEN-07 (v0.16): golden block IDs and structure features of
//! [`Generation::V5`], and (v1.0 gap Track 5) of [`Generation::V6`] and
//! (v1.1 Track 6) of [`Generation::V7`] and (v1.2 Track 8) of
//! [`Generation::V8`] and (v1.4 Track 4) of [`Generation::V9`] and (v1.9
//! Track 5) of [`Generation::V10`] and (v1.9 integration) of
//! [`Generation::V11`], (v1.10 Track 8) of [`Generation::V12`] and
//! (v1.15) of [`Generation::V13`]. Every
//! later world change goes in a new generation, so these pins fail when one
//! leaks into generation 5 through 13 worlds.
//!
//! On two seeds (the M3 corpus's, whose structure positions the corpus
//! table pins), each dimension hashes its chunks' block IDs and, as their
//! `Debug` text, the structure features (block entities, loot seeds,
//! spawners) the chunks register, with the located positions:
//!
//! - Overworld: the chunks around spawn (every row: dungeons, caves and the
//!   surface), the nearest village, pillager outpost, trail ruins, ancient
//!   city, trial chamber, woodland mansion and mineshaft, and generation 5's
//!   own content: the nearest stronghold, ocean monument, shipwreck and
//!   abandoned camp whole (Java's piece rules), a mesa mineshaft, a
//!   dappled forest of poplars and a whole sulfur spring in its sulfur cave.
//! - Nether: around spawn (nether gold ore), the nearest fortress (Java's
//!   pieces) and bastion, and a Nether fossil.
//! - End: the central island out to the gateways, an outer-island stretch
//!   with chorus, the nearest End city and a sampled city with a ship,
//!   both whole.
//!
//! The test also checks for representative blocks and structure features in
//! each dimension. The hashes cover changes to the sampled chunks and their
//! located positions, including whether a location was found.

use std::collections::HashSet;

use glam::{IVec2, IVec3};

use super::m3_corpus::mesa_mineshaft;
use super::order_tests::{chunks_of, sulfur_spring};
use super::{Biome, CHUNK_SIZE_I, Dimension, Generation, Generator};
use crate::entity::MobKind;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::fortress::Feature;
use crate::world::gen5_blocks as g5;
use crate::world::temples::{Kind, LootTable};

const SEEDS: [u64; 2] = [12345, 42];

fn fnv(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    }
}

/// The chunks around block `p`, `r` chunk columns out, in `rows`.
fn around(p: IVec3, r: i32, rows: std::ops::Range<i32>) -> impl Iterator<Item = IVec3> {
    let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
    (-r..=r).flat_map(move |x| {
        let rows = rows.clone();
        (-r..=r).flat_map(move |z| rows.clone().map(move |y| IVec3::new(c.x + x, y, c.z + z)))
    })
}

/// The chunks around a located structure: `r` columns out and one row
/// above and below its anchor.
fn near(at: IVec3, r: i32) -> impl Iterator<Item = IVec3> {
    let y = at.y.div_euclid(CHUNK_SIZE_I);
    around(at, r, (y - 1)..(y + 2))
}

/// A located place to pin: its name (hashed with its position) and chunks.
type Place = (&'static str, Option<IVec3>, Vec<IVec3>);

fn located(name: &'static str, at: Option<IVec3>, chunks: impl FnOnce(IVec3) -> Vec<IVec3>) -> Place {
    (name, at, at.map(chunks).unwrap_or_default())
}

fn overworld(g: &Generator) -> Vec<Place> {
    let temple = |name, kind, radius, whole: bool| {
        let at = g.temples.nearest(g, kind, IVec2::ZERO, radius);
        located(name, at, |at| {
            if !whole {
                return near(at, 1).collect();
            }
            let built = g.temples.near(g, at, 16).into_iter().find(|b| b.kind == kind).expect("the located build");
            chunks_of(built.bounds, 8).collect()
        })
    };
    let stronghold = g.strongholds.nearest(g, IVec3::ZERO);
    let (mesa, _, _) = mesa_mineshaft(g);
    let spring = sulfur_spring(g);
    vec![
        located("village", g.villages.nearest(g, IVec3::ZERO), |at| near(at, 2).collect()),
        temple("outpost", Kind::Outpost, 12_800, false),
        located("trail ruins", g.trail_ruins.nearest(g, IVec2::ZERO, 6400), |at| near(at, 1).collect()),
        located("ancient city", g.ancient_cities.nearest(g, IVec2::ZERO, 6400), |at| near(at, 1).collect()),
        located("trial chamber", g.trial_chambers.nearest(g, IVec2::ZERO, 6400), |at| near(at, 1).collect()),
        temple("mansion", Kind::Mansion, 25_600, false),
        located("mineshaft", g.mineshafts.nearest(g, IVec3::ZERO), |at| near(at, 1).collect()),
        located("stronghold", stronghold, |at| {
            let column = IVec2::new(at.x, at.z);
            let built = g.strongholds.near(g, column, column).into_iter().next().expect("the located stronghold");
            chunks_of(built.bounds, 4).collect()
        }),
        temple("monument", Kind::Monument, 12_800, true),
        temple("shipwreck", Kind::Shipwreck, 6400, true),
        temple("abandoned camp", Kind::AbandonedCamp, 6400, true),
        located("mesa mineshaft", Some(mesa), |at| near(at, 1).collect()),
        located("dappled forest", g.nearest_biome(IVec2::ZERO, Biome::DappledForest, 12_800), |at| {
            let y = g.column(at.x, at.z).height.div_euclid(CHUNK_SIZE_I);
            around(at, 1, (y - 1)..(y + 2)).collect()
        }),
        located("sulfur spring", Some(spring.origin), |_| chunks_of(spring.bounds, 8).collect()),
    ]
}

fn nether(g: &Generator) -> Vec<Place> {
    let bastion = g.nether.as_ref().and_then(|n| n.fortresses.bastions.nearest(IVec2::ZERO));
    vec![
        located("fortress", g.nearest_fortress(IVec2::ZERO), |at| near(at, 2).collect()),
        located("bastion", bastion, |at| near(at, 2).collect()),
        located("nether fossil", g.nearest_nether_fossil(IVec2::ZERO, 6400), |at| near(at, 1).collect()),
    ]
}

fn end(g: &Generator) -> Vec<Place> {
    let end = g.end().expect("an End generator");
    let city = end.nearest_city(IVec2::ZERO, 12_800);
    let whole = |at: IVec3| {
        let column = IVec2::new(at.x, at.z);
        let city = end.cities_near(column, column).into_iter().find(|c| c.start.origin == at).expect("the city");
        chunks_of(city.bounds, 0).collect::<Vec<_>>()
    };
    // Rings of 320 blocks, as the order test finds a city with a ship.
    let ship = (1..=40)
        .flat_map(|r| (-r..=r).flat_map(move |z| (-r..=r).map(move |x| IVec2::new(x, z) * 320)))
        .flat_map(|p| end.cities_near(p, p))
        .find(|c| c.elytra_frame.is_some())
        .map(|c| c.start.origin);
    vec![located("end city", city, whole), located("end city with a ship", ship, whole)]
}

/// What the set must hold, from its blocks and features, by dimension.
fn missing(dimension: Dimension, blocks: &[Block], features: &[Feature]) -> Vec<&'static str> {
    let has = |f: &dyn Fn(&Feature) -> bool| features.iter().any(f);
    let block = |p: &dyn Fn(Block) -> bool| blocks.iter().any(|&b| p(b));
    let checks: Vec<(&str, bool)> = match dimension {
        Dimension::Custom(_) => unreachable!("only the built-in dimensions have golden fixtures"),
        Dimension::Overworld => vec![
            (
                "village",
                has(&|f| matches!(f, Feature::VillageBed | Feature::VillageResident(_) | Feature::VillageChest(..))),
            ),
            ("outpost chest", has(&|f| matches!(f, Feature::TempleChest(_, LootTable::Outpost)))),
            ("dungeon chest", has(&|f| matches!(f, Feature::DungeonChest(_)))),
            // Generation 7's mineshafts hold chest minecarts (v1.0 final F5).
            ("mineshaft chest", has(&|f| matches!(f, Feature::MineshaftChest(_) | Feature::MineshaftCart(_)))),
            ("ancient city chest", has(&|f| matches!(f, Feature::AncientCityChest(..)))),
            ("trial spawner", has(&|f| matches!(f, Feature::TrialSpawner(_)))),
            ("stronghold chest", has(&|f| matches!(f, Feature::StrongholdChest(_)))),
            ("silverfish spawner", has(&|f| matches!(f, Feature::Spawner(MobKind::Silverfish)))),
            (
                "shipwreck chest",
                has(&|f| {
                    matches!(
                        f,
                        Feature::TempleChest(_, LootTable::ShipSupply | LootTable::ShipTreasure | LootTable::ShipMap)
                    )
                }),
            ),
            (
                "abandoned camp chest",
                has(&|f| matches!(f, Feature::StructureLoot(_, t) if t.starts_with("abandoned_camp"))),
            ),
            ("monument bricks", blocks.contains(&crate::world::overworld_blocks::PRISMARINE_BRICKS)),
            ("poplar logs", block(&crate::world::wood::poplar::is_log)),
            ("cinnabar", blocks.contains(&g5::CINNABAR)),
            ("sulfur", blocks.contains(&g5::SULFUR)),
            ("potent sulfur vents", block(&|b| g5::potent_state(b).is_some())),
        ],
        Dimension::Nether => vec![
            ("blaze spawner", has(&|f| matches!(f, Feature::Spawner(MobKind::Blaze)))),
            ("bastion chest", has(&|f| matches!(f, Feature::BastionChest(..)))),
            ("nether gold ore", blocks.contains(&g5::NETHER_GOLD_ORE)),
        ],
        Dimension::End => vec![
            ("end city chest", has(&|f| matches!(f, Feature::TempleChest(..)))),
            ("purpur", blocks.contains(&crate::world::end_blocks::PURPUR_BLOCK)),
            ("chorus", blocks.contains(&crate::world::end_blocks::CHORUS_PLANT)),
        ],
    };
    checks.into_iter().filter(|(_, ok)| !ok).map(|(name, _)| name).collect()
}

/// A pinned set: seed, dimension, block hash and feature hash.
pub(crate) type Pin = (u64, &'static str, u64, u64);

/// The block and feature hashes of every pinned set of `generation`, by
/// seed and dimension, and what any set lacks. See the module notes.
pub(crate) fn hashes(generation: Generation) -> (Vec<Pin>, Vec<String>) {
    let mut got = Vec::new();
    let mut failures = Vec::new();
    for seed in SEEDS {
        for dimension in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
            let g = Generator::with_generation(seed, dimension, generation);
            let rows = dimension.chunk_rows();
            let (mut blocks, mut features) = (0xcbf2_9ce4_8422_2325u64, 0xcbf2_9ce4_8422_2325u64);
            let mut positions: Vec<IVec3> = match dimension {
                // Out to the gateways (96 blocks), and an outer stretch.
                Dimension::End => around(IVec3::ZERO, 3, rows.clone())
                    .chain(around(IVec3::new(1200, 0, 300), 2, rows.clone()))
                    .collect(),
                _ => around(IVec3::ZERO, 2, rows.clone()).collect(),
            };
            let places = match dimension {
                Dimension::Custom(_) => unreachable!("only the built-in dimensions have golden fixtures"),
                Dimension::Overworld => overworld(&g),
                Dimension::Nether => nether(&g),
                Dimension::End => end(&g),
            };
            for (name, at, chunks) in places {
                // A place the seed lacks is pinned as missing.
                fnv(&mut features, format!("{name} {at:?}").as_bytes());
                positions.extend(chunks);
            }
            positions.retain(|p| rows.contains(&p.y));
            let mut seen = HashSet::new();
            positions.retain(|p| seen.insert(*p));

            // Record presence by state ID to avoid a hash table lookup per
            // cell. The digest still consumes every block in storage order.
            let mut present = [false; STATE_CAPACITY];
            let mut all = Vec::new();
            for &p in &positions {
                g.generate(p).for_each_block(|block| {
                    fnv(&mut blocks, &block.0.to_le_bytes());
                    present[usize::from(block.0)] = true;
                });
                let found = g.structure_features(p);
                fnv(&mut features, format!("{p:?} {found:?}").as_bytes());
                all.extend(found.into_iter().map(|(_, f)| f));
            }
            let present: Vec<_> =
                present.iter().enumerate().filter_map(|(id, &seen)| seen.then_some(Block(id as u16))).collect();
            for what in missing(dimension, &present, &all) {
                failures.push(format!("seed {seed} {}: no {what}", dimension.name()));
            }
            println!("seed {seed} {}: {} chunks", dimension.name(), positions.len());
            got.push((seed, dimension.name(), blocks, features));
        }
    }
    for got in &got {
        println!("PIN ({}, \"{}\", {:#x}, {:#x}),", got.0, got.1, got.2, got.3);
    }
    (got, failures)
}

/// Generation 5 (v0.16) must never change: every later world change goes
/// in a new generation. See the module notes for what the set covers.
#[test]
fn generation_5_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V5);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0x741c_0fc3_eb2c_9335, 0x0bc1_396f_498c_75f7),
        (12345, "nether", 0x5724_95a5_1925_c9df, 0x032a_89dd_4274_d036),
        (12345, "end", 0x1e25_f271_38e6_1cc6, 0x53b5_ed1f_fed3_fac9),
        (42, "overworld", 0xe511_7a57_e998_ec3b, 0xbd63_5b22_a998_d05e),
        (42, "nether", 0x5d16_5681_bc8a_e36f, 0xcd54_3cb0_7702_2693),
        (42, "end", 0x360b_40d6_6887_c9ad, 0x14ce_6254_3838_2d7a),
    ];
    for (got, expected) in got.iter().zip(expected) {
        assert_eq!(*got, expected, "generation 5 changed: {got:#x?}");
    }
}

/// Generation 6 (v1.0) must never change either (v1.0 gap Track 5, which
/// put its Nether changes in generation 7): the same sets as generation
/// 5's, pinned at `53505dd`.
#[test]
fn generation_6_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V6);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0x18df_bde6_d0bc_1fc5, 0x394d_f80a_1ffd_08cc),
        (12345, "nether", 0xb0a0_e507_4c97_54aa, 0x45cf_f51d_8015_3972),
        (12345, "end", 0x1e25_f271_38e6_1cc6, 0x53b5_ed1f_fed3_fac9),
        (42, "overworld", 0x4687_72c6_6d42_f99e, 0xde4b_a576_3388_1552),
        (42, "nether", 0x2297_bb69_e728_f2ec, 0x514b_0c73_e7a1_f87e),
        (42, "end", 0x360b_40d6_6887_c9ad, 0x14ce_6254_3838_2d7a),
    ];
    for (got, expected) in got.iter().zip(expected) {
        assert_eq!(*got, expected, "generation 6 changed: {got:#x?}");
    }
}

/// Generation 7 (`1.0`) must never change either (v1.1 Track 6, which put
/// its cave change in generation 8): the same sets, pinned on Track 6's
/// branch from `d356a018` (`1.0`'s generator), whose generation 7 path it
/// leaves as it was.
#[test]
fn generation_7_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V7);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0xf361_4820_dcfb_cdb8, 0xb8a0_bf37_1df2_d2a2),
        (12345, "nether", 0xf009_3116_573e_f475, 0x64bd_9c43_5afa_d8ba),
        (12345, "end", 0x5d6f_8847_1517_27d2, 0x22a4_b41c_4f48_7407),
        (42, "overworld", 0x1b7f_2c57_d589_b0ef, 0x2125_0295_af32_efe0),
        (42, "nether", 0x3f03_03ef_05d9_de29, 0x77b2_fbea_3edb_0a6f),
        (42, "end", 0x3b07_ee1e_4e28_aea5, 0xcd61_374f_9d8e_ba09),
    ];
    for (got, expected) in got.iter().zip(expected) {
        assert_eq!(*got, expected, "generation 7 changed: {got:#x?}");
    }
}

/// Generation 8 (v1.1) must never change either (v1.2 Track 8, which put
/// its vine, kelp, cave vine and igloo bed changes in generation 9): the
/// same sets, pinned at `3182a090` (v1.1's generator plus the v1.2 plan).
#[test]
fn generation_8_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V8);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0x7585_b2af_9b26_c7ab, 0xb8a0_bf37_1df2_d2a2),
        (12345, "nether", 0xf009_3116_573e_f475, 0x64bd_9c43_5afa_d8ba),
        (12345, "end", 0x5d6f_8847_1517_27d2, 0x22a4_b41c_4f48_7407),
        (42, "overworld", 0x321e_ac6d_b3b6_cd18, 0x2125_0295_af32_efe0),
        (42, "nether", 0x3f03_03ef_05d9_de29, 0x77b2_fbea_3edb_0a6f),
        (42, "end", 0x3b07_ee1e_4e28_aea5, 0xcd61_374f_9d8e_ba09),
    ];
    for (got, expected) in got.iter().zip(expected) {
        assert_eq!(*got, expected, "generation 8 changed: {got:#x?}");
    }
}

/// Generation 9 (v1.2 and v1.3) must never change either (v1.4 Track 4,
/// which put its archaeology in generation 10): the same sets, pinned at
/// `502d6899` (v1.3's generator plus the v1.4 plan).
#[test]
fn generation_9_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V9);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0xd2f3_6979_35ed_63f0, 0xb8a0_bf37_1df2_d2a2),
        (12345, "nether", 0xf009_3116_573e_f475, 0x64bd_9c43_5afa_d8ba),
        (12345, "end", 0x5d6f_8847_1517_27d2, 0x22a4_b41c_4f48_7407),
        (42, "overworld", 0x8d10_5e58_1a7b_a463, 0x2125_0295_af32_efe0),
        (42, "nether", 0x3f03_03ef_05d9_de29, 0x77b2_fbea_3edb_0a6f),
        (42, "end", 0x3b07_ee1e_4e28_aea5, 0xcd61_374f_9d8e_ba09),
    ];
    for (got, expected) in got.iter().zip(expected) {
        assert_eq!(*got, expected, "generation 9 changed: {got:#x?}");
    }
}

/// Generation 10 (v1.4 to v1.8) must never change either (v1.9 Track 5,
/// which put Java 26.4's world generation in generation 11): the same
/// sets, pinned at `b92e0e65` (v1.8's generator plus the v1.9 plan).
#[test]
fn generation_10_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V10);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0x6d562db17a6096ec, 0x32ddf30924b8edf3),
        (12345, "nether", 0xf0093116573ef475, 0x64bd9c435afad8ba),
        (12345, "end", 0x5d6f8847151727d2, 0x22a4b41c4f487407),
        (42, "overworld", 0xfcdbbd4db2faefe, 0x4fcae219258b7dc7),
        (42, "nether", 0x3f0303ef05d9de29, 0x77b2fbea3edb0a6f),
        (42, "end", 0x3b07ee1e4e28aea5, 0xcd61374f9d8eba09),
    ];
    for (got, expected) in got.iter().zip(expected) {
        assert_eq!(*got, expected, "generation 10 changed: {got:#x?}");
    }
}

/// Generation 11 (v1.9: Java 26.4's world generation, the ice caves with
/// Track 2's icicles, ice crystals and brittle ice) must never change once
/// it ships: the same sets, pinned at v1.9's integration. The Nether and
/// the End generate as in generation 10, and so do the pinned sets'
/// structures; the Overworld's blocks differ.
#[test]
fn generation_11_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V11);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0x71fce1b667785ed1, 0x32ddf30924b8edf3),
        (12345, "nether", 0xf0093116573ef475, 0x64bd9c435afad8ba),
        (12345, "end", 0x5d6f8847151727d2, 0x22a4b41c4f487407),
        (42, "overworld", 0x1aa23e0b6392d206, 0x4fcae219258b7dc7),
        (42, "nether", 0x3f0303ef05d9de29, 0x77b2fbea3edb0a6f),
        (42, "end", 0x3b07ee1e4e28aea5, 0xcd61374f9d8eba09),
    ];
    assert_eq!(got, expected.to_vec(), "generation 11 changed: {got:#x?}");
}

/// Generation 12 (v1.10 Track 8: vegetation tested against decorated
/// terrain, spring templates over bedrock, fourteen Nether fossils,
/// ancient city skulls and the full camp catalogue with cushions) must
/// never change once it ships: the same sets, pinned at Track 8's branch.
/// The End generates as in generation 11; the Overworld's and Nether's
/// blocks differ.
#[test]
fn generation_12_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V12);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0xa02761f62ed2d529, 0xf59e9b29b6bd0286),
        (12345, "nether", 0x3b337a20f75093d5, 0x64bd9c435afad8ba),
        (12345, "end", 0x5d6f8847151727d2, 0x22a4b41c4f487407),
        (42, "overworld", 0x4ddc17b29325c320, 0xdc33c6f89d62f706),
        (42, "nether", 0x86c72edc63cb901, 0x77b2fbea3edb0a6f),
        (42, "end", 0x3b07ee1e4e28aea5, 0xcd61374f9d8eba09),
    ];
    assert_eq!(got, expected.to_vec(), "generation 12 changed: {got:#x?}");
}

/// Generation 13 (v1.15) restores the mansion stairs on both seeds. The
/// feature lists and both other dimensions keep their generation 12 pins.
#[test]
fn generation_13_chunk_hashes_stay_identical() {
    let (got, failures) = hashes(Generation::V13);
    assert!(failures.is_empty(), "the pinned set lacks content:\n{}", failures.join("\n"));
    let expected: [(u64, &str, u64, u64); 6] = [
        (12345, "overworld", 0xe118f9159927bb9f, 0xf59e9b29b6bd0286),
        (12345, "nether", 0x3b337a20f75093d5, 0x64bd9c435afad8ba),
        (12345, "end", 0x5d6f8847151727d2, 0x22a4b41c4f487407),
        (42, "overworld", 0x5b279792740e661f, 0xdc33c6f89d62f706),
        (42, "nether", 0x86c72edc63cb901, 0x77b2fbea3edb0a6f),
        (42, "end", 0x3b07ee1e4e28aea5, 0xcd61374f9d8eba09),
    ];
    assert_eq!(got, expected.to_vec(), "generation 13 changed: {got:#x?}");
}
