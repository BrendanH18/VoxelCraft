//! Overworld ore veins, following Minecraft 1.21's `ore` feature and the
//! vanilla placed-feature JSON (InventivetalentDev/minecraft-assets 1.21.4).
//!
//! Bands are Java Y, which is this world's Y since the Overworld became
//! y = -64..319 (v0.6); samples outside the world are dropped. Decorator seeds are a per-cell hash, not Java's
//! xoroshiro `RandomState`, so a vanilla seed will not reproduce the same
//! coordinates; blob shape, discard-on-air and the triangular height
//! providers match `OreFeature` and `TrapezoidHeight`.
//!
//! Attempt counts are Java's. Veins are painted per Java
//! 16×16 cell, including cells that only overlap this chunk, and only stone
//! or deepslate is replaced. A vein in deepslate writes the deepslate ore;
//! granite, diorite, andesite and tuff (the `ore_granite` family, size 64)
//! replace either. Tuff's range is Java y ≤ 0, the deepslate layer. Buried
//! variants skip blocks with an air neighbour inside the chunk. Calcite is
//! not a placed feature in 1.21 (it only occurs in amethyst geodes).
//!
//! Generation 2 (v0.13, GEN-02b) follows Java's biome rules for copper:
//! dripstone caves place `ore_copper_large` (size 20) instead of
//! `ore_copper` (size 10), judged by the cave biome at the vein's origin.
//! It also adds Java's large ore veins (`OreVeinifier`): copper veins
//! through granite at y 0..=50 and iron veins through tuff at y -60..=-8,
//! with a few raw ore blocks, shaped by this engine's noise.

use std::sync::{Arc, OnceLock};

use glam::IVec3;

use super::biome::Biome;
use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, index};
use super::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};

use super::noise::{Perlin, hash_f, hash3};
use super::structure::Rng;
use super::terrain::Generation;

const JAVA_CELL: i32 = 16;

#[derive(Clone, Copy)]
enum Tries {
    /// `count` placement.
    Count(u32),
    /// Inclusive uniform count (gold's lower band is 0 or 1).
    CountRange(u32, u32),
    /// `rarity_filter`: one attempt, kept with probability 1/n.
    Rarity(u32),
}

#[derive(Clone, Copy)]
enum Band {
    /// `uniform` height, inclusive, in Java Y.
    Uniform(i32, i32),
    /// `trapezoid` with plateau 0: Java's triangle distribution, in Java Y.
    Triangle(i32, i32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Overworld,
    Mountains,
    Badlands,
    /// Generation 2: only where the origin is in dripstone caves.
    Dripstone,
    /// Generation 2: anywhere but dripstone caves.
    NotDripstone,
    /// Not placed in this generation.
    Never,
    /// v1.9 Track 5 (generation 11): only where the origin is in the ice caves.
    IceCaves,
}

/// The large copper vein (`ore_copper_large`) and the plain one.
const COPPER_LARGE: u64 = 0xC0C1;
const COPPER_PLAIN: u64 = 0xC0C2;
/// v0.16 Track E: `ore_infested`, placed from generation 5.
const INFESTED: u64 = 0x1F57;

/// Where `feature` places in `generation`: generation 1 placed both copper
/// features everywhere.
fn where_in(feature: &Feature, generation: Generation) -> Where {
    match feature.salt {
        COPPER_LARGE if generation >= Generation::V2 => Where::Dripstone,
        COPPER_PLAIN if generation >= Generation::V2 => Where::NotDripstone,
        INFESTED if generation < Generation::V5 => Where::Never,
        _ => feature.where_,
    }
}

struct Feature {
    salt: u64,
    tries: Tries,
    band: Band,
    size: i32,
    /// `discard_chance_on_air_exposure`. 0 places every hit; 1 buries them.
    discard: f32,
    where_: Where,
    ore: Block,
    /// v1.9 Track 5: generation 11's ice-cave forms ([`Ice`]).
    ice: Ice,
}

/// v1.9 Track 5 (generation 11): how a feature belongs to Java 26.4's ice
/// caves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ice {
    /// An Overworld ore (the ice caves place only `ore_tuff` of them).
    No,
    /// An `ice_cave_ore_*` ore: a `sequence` of a size-20 stone or
    /// deepslate pocket ([`POCKET`]) and then the ore at the same origin,
    /// so the ore lands in rock rather than calcite or packed ice.
    Ore,
    /// An `ice_cave_ore_*` rock (andesite, diorite, gravel): its targets
    /// are `#base_stone_overworld` and `#ice_cave_ore_replaceables`.
    Rock,
    /// The pocket the ice-cave ores carve first.
    Pocket,
}

/// Vanilla placed features. Heights are Java Y; [`sample_world_y`] maps them.
const FEATURES: &[Feature] = &[
    Feature {
        salt: 0xC0A1,
        tries: Tries::Count(30),
        band: Band::Uniform(136, 319),
        size: 17,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::COAL_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xC0A2,
        tries: Tries::Count(20),
        band: Band::Triangle(0, 192),
        size: 17,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::COAL_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x1701,
        tries: Tries::Count(10),
        band: Band::Triangle(-24, 56),
        size: 9,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::IRON_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x1702,
        tries: Tries::Count(90),
        band: Band::Triangle(80, 384),
        size: 9,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::IRON_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x1703,
        tries: Tries::Count(10),
        band: Band::Uniform(-64, 72),
        size: 4,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::IRON_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xC0C1,
        tries: Tries::Count(16),
        band: Band::Triangle(-16, 112),
        size: 20,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::COPPER_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xC0C2,
        tries: Tries::Count(16),
        band: Band::Triangle(-16, 112),
        size: 10,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::COPPER_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xA01D,
        tries: Tries::Count(4),
        band: Band::Triangle(-64, 32),
        size: 9,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::GOLD_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xA01E,
        tries: Tries::CountRange(0, 1),
        band: Band::Uniform(-64, -48),
        size: 9,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::GOLD_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xA01F,
        tries: Tries::Count(50),
        band: Band::Uniform(32, 256),
        size: 9,
        discard: 0.0,
        where_: Where::Badlands,
        ore: Block::GOLD_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x4ED5,
        tries: Tries::Count(4),
        band: Band::Uniform(-64, 15),
        size: 8,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::REDSTONE_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x4ED6,
        tries: Tries::Count(8),
        band: Band::Triangle(-96, -32),
        size: 8,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::REDSTONE_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x1A91,
        tries: Tries::Count(2),
        band: Band::Triangle(-32, 32),
        size: 7,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::LAPIS_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x1A92,
        tries: Tries::Count(4),
        band: Band::Uniform(-64, 64),
        size: 7,
        discard: 1.0,
        where_: Where::Overworld,
        ore: Block::LAPIS_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xD1A1,
        tries: Tries::Count(7),
        band: Band::Triangle(-144, 16),
        size: 4,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xD1A2,
        tries: Tries::Rarity(9),
        band: Band::Triangle(-144, 16),
        size: 12,
        discard: 0.7,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xD1A3,
        tries: Tries::Count(2),
        band: Band::Uniform(-64, -4),
        size: 8,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xD1A4,
        tries: Tries::Count(4),
        band: Band::Triangle(-144, 16),
        size: 8,
        discard: 1.0,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xE3E1,
        tries: Tries::Count(100),
        band: Band::Triangle(-16, 480),
        size: 3,
        discard: 0.0,
        where_: Where::Mountains,
        ore: Block::EMERALD_ORE,
        ice: Ice::No,
    },
    // `ore_granite` / `ore_diorite` / `ore_andesite`: two blobs below the
    // old sea level, and a rare one above. Size 64, no air discard.
    Feature {
        salt: 0x6A01,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::GRANITE,
        ice: Ice::No,
    },
    Feature {
        salt: 0x6A02,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::GRANITE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xD101,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::DIORITE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xD102,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::DIORITE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xA401,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::ANDESITE,
        ice: Ice::No,
    },
    Feature {
        salt: 0xA402,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::ANDESITE,
        ice: Ice::No,
    },
    // `ore_dirt` and `ore_gravel`: big soft blobs through the stone.
    Feature {
        salt: 0xD127,
        tries: Tries::Count(7),
        band: Band::Uniform(0, 160),
        size: 33,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::DIRT,
        ice: Ice::No,
    },
    Feature {
        salt: 0x6AE1,
        tries: Tries::Count(14),
        band: Band::Uniform(-64, 319),
        size: 33,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::GRAVEL,
        ice: Ice::No,
    },
    // `ore_tuff`: two blobs from the bottom of the world up to Java y = 0.
    Feature {
        salt: 0x7F01,
        tries: Tries::Count(2),
        band: Band::Uniform(-64, 0),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::TUFF,
        ice: Ice::No,
    },
    // v0.16 Track E: `ore_infested` (count 14, `in_square`, uniform from
    // the bottom to y 63, size 9, no air discard) in the ten mountain
    // biomes whose feature lists carry it (`Biome::is_mountain`), from
    // generation 5. Infested stone in stone, infested deepslate in deepslate.
    Feature {
        salt: INFESTED,
        tries: Tries::Count(14),
        band: Band::Uniform(-64, 63),
        size: 9,
        discard: 0.0,
        where_: Where::Mountains,
        ore: super::infested::INFESTED_STONE,
        ice: Ice::No,
    },
];

/// v1.9 Track 5 (generation 11): the salts of Java 26.4's `ice_cave_ore_*`
/// placements.
const ICE_SALT: u64 = 0x1CE0_0000;

/// v1.9 Track 5 (generation 11): Java 26.4's `ice_cave_ore_*` placed
/// features, in the ice caves' `underground_ores` order (after `ore_tuff`,
/// which they share with the Overworld). Each places only where its origin
/// is in the ice caves; the Overworld's other ores no longer place there.
/// Counts, heights, sizes and discard chances are Java's
/// (`tests/fixtures/java/26.4/ice_caves.json`); heights are Java Y.
const ICE_FEATURES: &[Feature] = &[
    // ice_cave_ore_coal_upper
    Feature {
        salt: ICE_SALT | 0x01,
        tries: Tries::Count(30),
        band: Band::Uniform(136, 319),
        size: 17,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::COAL_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_coal_lower
    Feature {
        salt: ICE_SALT | 0x02,
        tries: Tries::Count(20),
        band: Band::Triangle(0, 192),
        size: 17,
        discard: 0.5,
        where_: Where::IceCaves,
        ore: Block::COAL_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_iron_upper
    Feature {
        salt: ICE_SALT | 0x03,
        tries: Tries::Count(90),
        band: Band::Triangle(80, 384),
        size: 9,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::IRON_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_iron_middle
    Feature {
        salt: ICE_SALT | 0x04,
        tries: Tries::Count(10),
        band: Band::Triangle(-24, 56),
        size: 9,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::IRON_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_iron_small
    Feature {
        salt: ICE_SALT | 0x05,
        tries: Tries::Count(10),
        band: Band::Uniform(-64, 72),
        size: 4,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::IRON_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_gold
    Feature {
        salt: ICE_SALT | 0x06,
        tries: Tries::Count(4),
        band: Band::Triangle(-64, 32),
        size: 9,
        discard: 0.5,
        where_: Where::IceCaves,
        ore: Block::GOLD_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_gold_lower
    Feature {
        salt: ICE_SALT | 0x07,
        tries: Tries::CountRange(0, 1),
        band: Band::Uniform(-64, -48),
        size: 9,
        discard: 0.5,
        where_: Where::IceCaves,
        ore: Block::GOLD_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_redstone
    Feature {
        salt: ICE_SALT | 0x08,
        tries: Tries::Count(4),
        band: Band::Uniform(-64, 15),
        size: 8,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::REDSTONE_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_redstone_lower
    Feature {
        salt: ICE_SALT | 0x09,
        tries: Tries::Count(8),
        band: Band::Triangle(-96, -32),
        size: 8,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::REDSTONE_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_diamond
    Feature {
        salt: ICE_SALT | 0x0A,
        tries: Tries::Count(7),
        band: Band::Triangle(-144, 16),
        size: 4,
        discard: 0.5,
        where_: Where::IceCaves,
        ore: Block::DIAMOND_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_diamond_medium
    Feature {
        salt: ICE_SALT | 0x0B,
        tries: Tries::Count(2),
        band: Band::Uniform(-64, -4),
        size: 8,
        discard: 0.5,
        where_: Where::IceCaves,
        ore: Block::DIAMOND_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_diamond_large
    Feature {
        salt: ICE_SALT | 0x0C,
        tries: Tries::Rarity(9),
        band: Band::Triangle(-144, 16),
        size: 12,
        discard: 0.7,
        where_: Where::IceCaves,
        ore: Block::DIAMOND_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_diamond_buried
    Feature {
        salt: ICE_SALT | 0x0D,
        tries: Tries::Count(4),
        band: Band::Triangle(-144, 16),
        size: 8,
        discard: 1.0,
        where_: Where::IceCaves,
        ore: Block::DIAMOND_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_lapis
    Feature {
        salt: ICE_SALT | 0x0E,
        tries: Tries::Count(2),
        band: Band::Triangle(-32, 32),
        size: 7,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::LAPIS_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_lapis_buried
    Feature {
        salt: ICE_SALT | 0x0F,
        tries: Tries::Count(4),
        band: Band::Uniform(-64, 64),
        size: 7,
        discard: 1.0,
        where_: Where::IceCaves,
        ore: Block::LAPIS_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_copper
    Feature {
        salt: ICE_SALT | 0x10,
        tries: Tries::Count(16),
        band: Band::Triangle(-16, 112),
        size: 10,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::COPPER_ORE,
        ice: Ice::Ore,
    },
    // ice_cave_ore_gravel
    Feature {
        salt: ICE_SALT | 0x11,
        tries: Tries::Count(14),
        band: Band::Uniform(-64, 319),
        size: 33,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::GRAVEL,
        ice: Ice::Rock,
    },
    // ice_cave_ore_diorite_upper
    Feature {
        salt: ICE_SALT | 0x12,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::DIORITE,
        ice: Ice::Rock,
    },
    // ice_cave_ore_diorite_lower
    Feature {
        salt: ICE_SALT | 0x13,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::DIORITE,
        ice: Ice::Rock,
    },
    // ice_cave_ore_andesite_upper
    Feature {
        salt: ICE_SALT | 0x14,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::ANDESITE,
        ice: Ice::Rock,
    },
    // ice_cave_ore_andesite_lower
    Feature {
        salt: ICE_SALT | 0x15,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::IceCaves,
        ore: Block::ANDESITE,
        ice: Ice::Rock,
    },
];

/// The `ice_cave_ore_*` ores' first part: a size-20 `ore` with no air
/// discard that turns `#stone_ore_replaceables` to stone,
/// `#deepslate_ore_replaceables` to deepslate, and tuff, calcite and packed
/// ice to stone from y 4 and to deepslate below ([`pocket_target`]).
static POCKET: Feature = Feature {
    salt: ICE_SALT,
    tries: Tries::Count(1),
    band: Band::Uniform(0, 0),
    size: 20,
    discard: 0.0,
    where_: Where::IceCaves,
    ore: Block::STONE,
    ice: Ice::Pocket,
};

fn band_limits(band: Band) -> (i32, i32) {
    match band {
        Band::Uniform(min, max) | Band::Triangle(min, max) => (min, max),
    }
}

/// Java's `TrapezoidHeight` with plateau 0, or `UniformHeight`, in Java Y.
fn sample_band(rng: &mut Rng, band: Band) -> i32 {
    let (min, max) = band_limits(band);
    if min > max {
        return min;
    }
    match band {
        Band::Uniform(_, _) => min + rng.below((max - min + 1) as u32) as i32,
        Band::Triangle(_, _) => {
            let span = max - min;
            let half = span / 2;
            let rest = span - half;
            min + rng.below(rest as u32 + 1) as i32 + rng.below(half as u32 + 1) as i32
        }
    }
}

/// A placed origin, or `None` when the sample falls outside the world.
fn sample_world_y(rng: &mut Rng, band: Band) -> Option<i32> {
    let y = sample_band(rng, band);
    (WORLD_MIN_Y..WORLD_MAX_Y).contains(&y).then_some(y)
}

fn attempts(tries: Tries, rng: &mut Rng) -> u32 {
    match tries {
        Tries::Count(n) => n,
        Tries::CountRange(lo, hi) => rng.range(lo, hi),
        Tries::Rarity(n) => (rng.unit() < 1.0 / f64::from(n)) as u32,
    }
}

/// How far a vein can stick out from its origin. The endpoint sits up to
/// `size/8 + size/16` away and the sphere radius adds `size/16`; `size/4 + 2`
/// also covers the two blocks of vertical jitter.
fn vein_reach(size: i32) -> i32 {
    size / 4 + 2
}

/// World-Y extent of origins this band can place, before the vein's reach.
fn world_limits(band: Band) -> (i32, i32) {
    let (min, max) = band_limits(band);
    (min.max(WORLD_MIN_Y), max.min(WORLD_MAX_Y - 1))
}

fn overlaps_chunk(band: Band, reach: i32, base_y: i32) -> bool {
    let (min, max) = world_limits(band);
    max + reach >= base_y && min - reach < base_y + CHUNK_SIZE_I
}

/// Replace stone and deepslate in `blocks` with veins that can reach this
/// chunk, before generation 7 ([`paint_java`]). `biome_at(x, z)` is the surface biome of a column and
/// `cave_at(x, y, z)` the biome at a block, cave biomes included (read
/// only in generation 2).
pub fn paint(
    seed: u64,
    generation: Generation,
    blocks: &mut [Block; CHUNK_VOLUME],
    base: IVec3,
    biome_at: impl Fn(i32, i32) -> Biome,
    cave_at: impl Fn(i32, i32, i32) -> Biome,
) {
    for feature in FEATURES {
        let where_ = where_in(feature, generation);
        let reach = vein_reach(feature.size);
        if where_ == Where::Never || !overlaps_chunk(feature.band, reach, base.y) {
            continue;
        }
        // Each feature scans only the cells its own blob can reach, so a
        // size-64 rock does not widen the search for a size-4 diamond vein.
        let min_cx = (base.x - reach).div_euclid(JAVA_CELL);
        let max_cx = (base.x + CHUNK_SIZE_I - 1 + reach).div_euclid(JAVA_CELL);
        let min_cz = (base.z - reach).div_euclid(JAVA_CELL);
        let max_cz = (base.z + CHUNK_SIZE_I - 1 + reach).div_euclid(JAVA_CELL);
        for cz in min_cz..=max_cz {
            for cx in min_cx..=max_cx {
                paint_cell(seed, feature, where_, cx, cz, blocks, base, &biome_at, &cave_at);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_cell(
    seed: u64,
    feature: &Feature,
    where_: Where,
    cx: i32,
    cz: i32,
    blocks: &mut [Block; CHUNK_VOLUME],
    base: IVec3,
    biome_at: &impl Fn(i32, i32) -> Biome,
    cave_at: &impl Fn(i32, i32, i32) -> Biome,
) {
    let mut rng = Rng(hash3(cx, cz, feature.salt as i32, seed ^ feature.salt));
    let tries = attempts(feature.tries, &mut rng);
    for _ in 0..tries {
        // Each try's vein shape draws from its own stream, so a chunk that
        // skips an out-of-reach vein still agrees with its neighbours on every
        // later try in the cell (no veins cut or shifted at chunk seams).
        let mut vein_rng = Rng(rng.next_u64());
        let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
        let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
        let Some(y) = sample_world_y(&mut rng, feature.band) else { continue };
        // Both filters only skip the try, so their order doesn't change
        // the output; the cheap one goes first.
        let reach = vein_reach(feature.size);
        let misses = |origin: i32, chunk: i32| origin + reach < chunk || origin - reach >= chunk + CHUNK_SIZE_I;
        if misses(x, base.x) || misses(y, base.y) || misses(z, base.z) {
            continue;
        }
        if where_ != Where::Overworld {
            let ok = match where_ {
                Where::Mountains => biome_at(x, z).is_mountain(),
                Where::Badlands => biome_at(x, z).is_badlands(),
                Where::Dripstone => cave_at(x, y, z) == Biome::DripstoneCaves,
                Where::NotDripstone => cave_at(x, y, z) != Biome::DripstoneCaves,
                Where::Overworld => true,
                Where::Never | Where::IceCaves => false,
            };
            if !ok {
                continue;
            }
        }
        place_vein(&mut vein_rng, IVec3::new(x, y, z), feature, blocks, base);
    }
}

/// `OreFeature.doPlace`: a chain of spheres along a random horizontal axis.
fn place_vein(rng: &mut Rng, origin: IVec3, feature: &Feature, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
    let (sphere, n) = vein_spheres(rng, origin, feature.size);

    for s in sphere.iter().take(n) {
        let (cx, cy, cz, radius) = *s;
        if radius < 0.0 {
            continue;
        }
        let mut y_lo = (cy - radius).floor() as i32;
        let mut y_hi = (cy + radius).floor() as i32;
        let mut x_lo = (cx - radius).floor() as i32;
        let mut x_hi = (cx + radius).floor() as i32;
        let mut z_lo = (cz - radius).floor() as i32;
        let mut z_hi = (cz + radius).floor() as i32;
        // Partial discard rolls once per ellipsoid cell, including cells
        // this chunk does not own. Solid blobs have no roll, so they can
        // be clipped to the chunk.
        if !(feature.discard > 0.0 && feature.discard < 1.0) {
            x_lo = x_lo.max(base.x);
            x_hi = x_hi.min(base.x + CHUNK_SIZE_I - 1);
            y_lo = y_lo.max(base.y);
            y_hi = y_hi.min(base.y + CHUNK_SIZE_I - 1);
            z_lo = z_lo.max(base.z);
            z_hi = z_hi.min(base.z + CHUNK_SIZE_I - 1);
            if x_lo > x_hi || y_lo > y_hi || z_lo > z_hi {
                continue;
            }
        }
        for y in y_lo..=y_hi {
            let dy = (f64::from(y) + 0.5 - cy) / radius;
            if dy * dy >= 1.0 || !(WORLD_MIN_Y + 1..WORLD_MAX_Y).contains(&y) {
                continue;
            }
            for x in x_lo..=x_hi {
                let dx = (f64::from(x) + 0.5 - cx) / radius;
                if dx * dx + dy * dy >= 1.0 {
                    continue;
                }
                for z in z_lo..=z_hi {
                    let dz = (f64::from(z) + 0.5 - cz) / radius;
                    if dx * dx + dy * dy + dz * dz >= 1.0 {
                        continue;
                    }
                    try_place(feature, blocks, base, IVec3::new(x, y, z), rng);
                }
            }
        }
    }
}

fn try_place(feature: &Feature, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, p: IVec3, rng: &mut Rng) {
    let local = p - base;
    let inside = local.cmpge(IVec3::ZERO).all() && local.cmplt(IVec3::splat(CHUNK_SIZE_I)).all();
    if !inside {
        // Partial discard still draws, so every chunk that shares the vein
        // consumes the same random stream. The block itself belongs to
        // whichever chunk contains it.
        if feature.discard > 0.0 && feature.discard < 1.0 {
            let _ = rng.unit();
        }
        return;
    }
    let i = index(local.x as usize, local.y as usize, local.z as usize);
    let placed = match blocks[i] {
        Block::STONE => feature.ore,
        Block::DEEPSLATE => deepslate_variant(feature.ore),
        _ => {
            if feature.discard > 0.0 && feature.discard < 1.0 {
                let _ = rng.unit();
            }
            return;
        }
    };
    if feature.discard > 0.0
        && feature.discard < 1.0
        && rng.unit() < f64::from(feature.discard)
        && exposed(blocks, base, p)
    {
        return;
    }
    if feature.discard >= 1.0 && exposed(blocks, base, p) {
        return;
    }
    blocks[i] = placed;
}

/// Deepslate ore for a stone ore. Rocks (granite and the rest) stay themselves.
fn deepslate_variant(ore: Block) -> Block {
    match ore {
        Block::COAL_ORE => Block::DEEPSLATE_COAL_ORE,
        Block::IRON_ORE => Block::DEEPSLATE_IRON_ORE,
        Block::COPPER_ORE => Block::DEEPSLATE_COPPER_ORE,
        Block::GOLD_ORE => Block::DEEPSLATE_GOLD_ORE,
        Block::REDSTONE_ORE => Block::DEEPSLATE_REDSTONE_ORE,
        Block::EMERALD_ORE => Block::DEEPSLATE_EMERALD_ORE,
        Block::LAPIS_ORE => Block::DEEPSLATE_LAPIS_ORE,
        Block::DIAMOND_ORE => Block::DEEPSLATE_DIAMOND_ORE,
        super::infested::INFESTED_STONE => super::infested::INFESTED_DEEPSLATE,
        other => other,
    }
}

// ---- Large ore veins (generation 2) -------------------------------------

/// One kind of Java ore vein (`OreVeinifier.VeinType`).
struct VeinKind {
    ore: Block,
    raw: Block,
    filler: Block,
    min_y: i32,
    max_y: i32,
}

const COPPER_VEIN: VeinKind =
    VeinKind { ore: Block::COPPER_ORE, raw: Block::RAW_COPPER_BLOCK, filler: Block::GRANITE, min_y: 0, max_y: 50 };
const IRON_VEIN: VeinKind =
    VeinKind { ore: Block::DEEPSLATE_IRON_ORE, raw: Block::RAW_IRON_BLOCK, filler: Block::TUFF, min_y: -60, max_y: -8 };
/// `OreVeinifier`'s constants.
const VEININESS_THRESHOLD: f32 = 0.4;
const EDGE_ROUNDOFF_BEGIN: f32 = 20.0;
const MAX_EDGE_ROUNDOFF: f32 = 0.2;
const VEIN_SOLIDNESS: f32 = 0.7;
const MIN_RICHNESS: f32 = 0.1;
const MAX_RICHNESS: f32 = 0.3;
const MAX_RICHNESS_THRESHOLD: f32 = 0.6;
const CHANCE_OF_RAW_ORE_BLOCK: f32 = 0.02;
const SKIP_ORE_IF_GAP_NOISE_IS_BELOW: f32 = -0.3;
/// Ridges where both vein noises are within this of zero.
const VEIN_RIDGE: f32 = 0.08;
const TOGGLE_SALT: u64 = 0x0E7E_1001;
const RIDGE_A_SALT: u64 = 0x0E7E_1002;
const RIDGE_B_SALT: u64 = 0x0E7E_1003;
const GAP_SALT: u64 = 0x0E7E_1004;
const CELL_SALT: u64 = 0x0E7E_1005;
/// The toggle noise is smooth (period ~170 blocks): sampled every
/// [`TOGGLE_STEP`] blocks and interpolated.
const TOGGLE_STEP: usize = 8;

/// Java's `Mth.clampedMap`.
fn clamped_map(v: f32, from0: f32, from1: f32, to0: f32, to1: f32) -> f32 {
    let t = ((v - from0) / (from1 - from0)).clamp(0.0, 1.0);
    to0 + (to1 - to0) * t
}

/// The noises that shape the large ore veins, made once a generator.
pub(super) struct VeinNoise {
    seed: u64,
    toggle: Perlin,
    ridge_a: Perlin,
    ridge_b: Perlin,
    gap: Perlin,
}

impl VeinNoise {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            seed,
            toggle: Perlin::new(seed ^ TOGGLE_SALT),
            ridge_a: Perlin::new(seed ^ RIDGE_A_SALT),
            ridge_b: Perlin::new(seed ^ RIDGE_B_SALT),
            gap: Perlin::new(seed ^ GAP_SALT),
        }
    }
}

/// Java's large ore veins in the stone and deepslate of this chunk: where
/// the low-frequency toggle noise is far from zero (positive copper,
/// negative iron) inside that kind's heights, and two ridge noises are both
/// near zero, the vein is its filler with ore through it.
pub(super) fn paint_ore_veins(noise: &VeinNoise, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
    let VeinNoise { seed, toggle, ridge_a, ridge_b, gap } = noise;
    let (lo, hi) = (IRON_VEIN.min_y, COPPER_VEIN.max_y);
    if base.y > hi || base.y + CHUNK_SIZE_I <= lo {
        return;
    }
    const N: usize = super::chunk::CHUNK_SIZE / TOGGLE_STEP + 1;
    let mut grid = [[[0f32; N]; N]; N];
    let mut strongest = 0f32;
    for (gy, plane) in grid.iter_mut().enumerate() {
        for (gz, row) in plane.iter_mut().enumerate() {
            for (gx, v) in row.iter_mut().enumerate() {
                let p = base + IVec3::new(gx as i32, gy as i32, gz as i32) * TOGGLE_STEP as i32;
                *v = toggle.noise3(p.x as f32 / 170.0, p.y as f32 / 170.0, p.z as f32 / 170.0) * 1.6;
                strongest = strongest.max(v.abs());
            }
        }
    }
    // The interpolated toggle never exceeds its corners.
    if strongest < VEININESS_THRESHOLD {
        return;
    }
    // Nor does it inside one grid cell (give or take its rounding), so a
    // cell with no strong corner has no vein.
    let weak = |x: usize, y: usize, z: usize| {
        let (gx, gy, gz) = (x / TOGGLE_STEP, y / TOGGLE_STEP, z / TOGGLE_STEP);
        (0..8).all(|i| grid[gy + (i >> 2)][gz + (i >> 1 & 1)][gx + (i & 1)].abs() < VEININESS_THRESHOLD - 1e-3)
    };
    let sample = |x: usize, y: usize, z: usize| {
        let (gx, gy, gz) = (x / TOGGLE_STEP, y / TOGGLE_STEP, z / TOGGLE_STEP);
        let s = TOGGLE_STEP as f32;
        let (fx, fy, fz) = ((x % TOGGLE_STEP) as f32 / s, (y % TOGGLE_STEP) as f32 / s, (z % TOGGLE_STEP) as f32 / s);
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let c = |dx: usize, dy: usize, dz: usize| grid[gy + dy][gz + dz][gx + dx];
        let x00 = lerp(c(0, 0, 0), c(1, 0, 0), fx);
        let x10 = lerp(c(0, 1, 0), c(1, 1, 0), fx);
        let x01 = lerp(c(0, 0, 1), c(1, 0, 1), fx);
        let x11 = lerp(c(0, 1, 1), c(1, 1, 1), fx);
        lerp(lerp(x00, x01, fz), lerp(x10, x11, fz), fy)
    };
    for y in 0..super::chunk::CHUNK_SIZE {
        let wy = base.y + y as i32;
        if !(lo..=hi).contains(&wy) {
            continue;
        }
        for z in 0..super::chunk::CHUNK_SIZE {
            let mut skip = false;
            for x in 0..super::chunk::CHUNK_SIZE {
                if x % TOGGLE_STEP == 0 {
                    skip = weak(x, y, z);
                }
                let i = index(x, y, z);
                if skip || !matches!(blocks[i], Block::STONE | Block::DEEPSLATE) {
                    continue;
                }
                let t = sample(x, y, z);
                let kind = if t > 0.0 { &COPPER_VEIN } else { &IRON_VEIN };
                if !(kind.min_y..=kind.max_y).contains(&wy) {
                    continue;
                }
                let edge = (kind.max_y - wy).min(wy - kind.min_y) as f32;
                let roundoff = clamped_map(edge, 0.0, EDGE_ROUNDOFF_BEGIN, -MAX_EDGE_ROUNDOFF, 0.0);
                if t.abs() + roundoff < VEININESS_THRESHOLD {
                    continue;
                }
                let (wx, wz) = (base.x + x as i32, base.z + z as i32);
                if hash_f(wx, wy, wz, seed ^ CELL_SALT) > VEIN_SOLIDNESS {
                    continue;
                }
                let (fx, fy, fz) = (wx as f32 / 24.0, wy as f32 / 24.0, wz as f32 / 24.0);
                let ridged = ridge_a.noise3(fx, fy, fz).abs().max(ridge_b.noise3(fx, fy, fz).abs()) - VEIN_RIDGE;
                if ridged >= 0.0 {
                    continue;
                }
                let richness =
                    clamped_map(t.abs(), VEININESS_THRESHOLD, MAX_RICHNESS_THRESHOLD, MIN_RICHNESS, MAX_RICHNESS);
                let roll = hash_f(wx, wy, wz, seed ^ CELL_SALT ^ 0x55);
                let open = gap.noise3(wx as f32 / 32.0, wy as f32 / 32.0, wz as f32 / 32.0) * 1.6;
                blocks[i] = if roll < richness && open > SKIP_ORE_IF_GAP_NOISE_IS_BELOW {
                    if hash_f(wx, wy, wz, seed ^ CELL_SALT ^ 0xAA) < CHANCE_OF_RAW_ORE_BLOCK {
                        kind.raw
                    } else {
                        kind.ore
                    }
                } else {
                    kind.filler
                };
            }
        }
    }
}

// ---- Generation 7: Java 26.3's rules ------------------------------------

/// Generation 7: the features in the order Java 26.3 places them in the
/// `underground_ores` step (the rocks, dirt and gravel first, so ores
/// replace them), then `ore_infested` (`underground_decoration`). Java
/// sorts every biome's features into one order (`FeatureSorter`); this is
/// it for the Overworld's ores.
const JAVA_ORDER: &[u64] = &[
    0xD127, // ore_dirt
    0x6AE1, // ore_gravel
    0x6A02, // ore_granite_upper
    0x6A01, // ore_granite_lower
    0xD102, // ore_diorite_upper
    0xD101, // ore_diorite_lower
    0xA402, // ore_andesite_upper
    0xA401, // ore_andesite_lower
    0x7F01, // ore_tuff
    0xC0A1, // ore_coal_upper
    0xC0A2, // ore_coal_lower
    0x1702, // ore_iron_upper
    0x1701, // ore_iron_middle
    0x1703, // ore_iron_small
    0xA01D, // ore_gold
    0xA01E, // ore_gold_lower
    0x4ED5, // ore_redstone
    0x4ED6, // ore_redstone_lower
    0xD1A1, // ore_diamond
    0xD1A3, // ore_diamond_medium
    0xD1A2, // ore_diamond_large
    0xD1A4, // ore_diamond_buried
    0x1A91, // ore_lapis
    0x1A92, // ore_lapis_buried
    COPPER_LARGE,
    COPPER_PLAIN,
    0xA01F, // ore_gold_extra
    0xE3E1, // ore_emerald
    INFESTED,
];

/// The pocket's discard-hash salt (its discard chance is 0, so the hash
/// only keeps the pocket's rolls apart from the ore's).
const POCKET_HASH: u64 = 0x1CE0_9C4E;

/// The size whose reach bounds a feature's blocks: an ice-cave ore's
/// pocket (size 20) can reach further than its ore.
fn reach_size(feature: &Feature) -> i32 {
    if feature.ice == Ice::Ore { feature.size.max(POCKET.size) } else { feature.size }
}

/// Whether `ore` is one of the rocks (`ore_granite` and the rest, dirt and
/// gravel), whose single target is `#base_stone_overworld`.
fn is_rock(ore: Block) -> bool {
    matches!(ore, Block::GRANITE | Block::DIORITE | Block::ANDESITE | Block::TUFF | Block::DIRT | Block::GRAVEL)
}

/// Java 26.3's `targets` of the ore features: what `ore` puts in place of
/// `here` at height `y`, if anything. The rocks replace
/// `#base_stone_overworld` (stone, granite, diorite, andesite, tuff,
/// deepslate). Every other ore has two targets tried in order: its stone
/// form replaces `#stone_ore_replaceables` (stone, granite, diorite,
/// andesite) and `#height_specific_ore_replaceables` (tuff) at y >= 0;
/// its deepslate form replaces `#deepslate_ore_replaceables` (deepslate)
/// and tuff at y <= 8 (so tuff below 0). Generation 11 takes Java 26.4's
/// targets, where the stone form takes tuff from y 4 (and the deepslate
/// form any tuff, so tuff below 4).
fn java_target(ore: Block, here: Block, y: i32, generation: Generation) -> Option<Block> {
    if is_rock(ore) {
        return matches!(
            here,
            Block::STONE | Block::GRANITE | Block::DIORITE | Block::ANDESITE | Block::TUFF | Block::DEEPSLATE
        )
        .then_some(ore);
    }
    match here {
        Block::STONE | Block::GRANITE | Block::DIORITE | Block::ANDESITE => Some(ore),
        Block::TUFF if y >= if generation >= Generation::V11 { 4 } else { 0 } => Some(ore),
        Block::DEEPSLATE | Block::TUFF => Some(deepslate_variant(ore)),
        _ => None,
    }
}

/// Whether `b` is in Java 26.4's `#ice_cave_ore_replaceables` (calcite and
/// packed ice).
fn ice_cave_replaceable(b: Block) -> bool {
    b == Block::CALCITE || b == super::gadgets::PACKED_ICE
}

/// [`POCKET`]'s targets, in Java 26.4's order: `#stone_ore_replaceables`
/// to stone, `#deepslate_ore_replaceables` to deepslate, tuff and
/// `#ice_cave_ore_replaceables` to stone from y 4, and the same to
/// deepslate anywhere (so below 4).
fn pocket_target(here: Block, y: i32) -> Option<Block> {
    match here {
        Block::STONE | Block::GRANITE | Block::DIORITE | Block::ANDESITE => Some(Block::STONE),
        Block::DEEPSLATE => Some(Block::DEEPSLATE),
        b if b == Block::TUFF || ice_cave_replaceable(b) => Some(if y >= 4 { Block::STONE } else { Block::DEEPSLATE }),
        _ => None,
    }
}

/// What `feature` puts in place of `here` at height `y`, if anything
/// (`OreConfiguration.targets`, the first that matches).
fn target(feature: &Feature, here: Block, y: i32, generation: Generation) -> Option<Block> {
    match feature.ice {
        Ice::Pocket => pocket_target(here, y),
        Ice::Rock => (java_target(feature.ore, here, y, generation).is_some() || ice_cave_replaceable(here))
            .then_some(feature.ore),
        Ice::No | Ice::Ore => java_target(feature.ore, here, y, generation),
    }
}

/// The features of the Java ore pass in `generation`, in Java's order:
/// generation 11 adds the ice caves' ores after the Overworld's
/// `underground_ores` and before `ore_infested`. (Java's `FeatureSorter`
/// orders the ice caves' list after `ore_tuff`; how it interleaves them
/// with the ores other biomes list after `ore_tuff` matters only where a
/// vein from each reaches the same block at an ice cave's edge.)
fn java_features(generation: Generation) -> impl Iterator<Item = &'static Feature> {
    let feature = |salt: &u64| FEATURES.iter().find(|f| f.salt == *salt).expect("every feature in Java's order");
    let (ores, decoration) = JAVA_ORDER.split_at(JAVA_ORDER.len() - 1);
    let ice = if generation >= Generation::V11 { ICE_FEATURES } else { &[] };
    ores.iter().map(feature).chain(ice).chain(decoration.iter().map(feature))
}

/// `BiomeFilter` at a Java ore placement's origin: `biome` is the biome
/// there, cave biomes included. Generation 11's ice caves list only
/// `ore_tuff` of the Overworld's ores, and their own ores place only there.
fn placed_at(feature: &Feature, generation: Generation, biome: Biome) -> bool {
    if feature.ice != Ice::No {
        return biome == Biome::IceCaves;
    }
    // A world of one of the Nether's or the End's biomes: they list no ore
    // that grows in the Overworld's stone.
    if !biome.is_overworld() {
        return false;
    }
    if generation >= Generation::V11 && biome == Biome::IceCaves && feature.ore != Block::TUFF {
        return false;
    }
    match feature.salt {
        COPPER_LARGE => biome == Biome::DripstoneCaves,
        COPPER_PLAIN => biome != Biome::DripstoneCaves,
        _ => match feature.where_ {
            Where::Mountains => biome.is_mountain(),
            Where::Badlands => biome.is_badlands(),
            _ => true,
        },
    }
}

/// `OreFeature.place` and `doPlace`'s shape: up to 64 spheres along a
/// random horizontal axis (`size` of them), with the spheres inside a
/// bigger one marked out (radius -1). Shared by [`place_vein`], generation
/// 7's cube pass and (v1.1 Track 6) generation 8's Java chunk ores, so all
/// draw the same veins.
fn vein_spheres(rng: &mut Rng, origin: IVec3, size: i32) -> ([(f64, f64, f64, f64); 64], usize) {
    let angle = rng.unit() as f32 * std::f32::consts::PI;
    let spread = size as f32 / 8.0;
    let (sin, cos) = (f64::from(angle.sin()), f64::from(angle.cos()));
    let x0 = f64::from(origin.x) + sin * f64::from(spread);
    let x1 = f64::from(origin.x) - sin * f64::from(spread);
    let z0 = f64::from(origin.z) + cos * f64::from(spread);
    let z1 = f64::from(origin.z) - cos * f64::from(spread);
    let y0 = f64::from(origin.y + rng.below(3) as i32 - 2);
    let y1 = f64::from(origin.y + rng.below(3) as i32 - 2);
    let mut sphere = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 64];
    let n = size.min(64) as usize;
    for (i, s) in sphere.iter_mut().enumerate().take(n) {
        let t = i as f32 / size as f32;
        let radius_noise = rng.unit() * f64::from(size) / 16.0;
        let blob = (f64::from((std::f32::consts::PI * t).sin()) + 1.0) * radius_noise + 1.0;
        let lerp = |a: f64, b: f64| a + (b - a) * f64::from(t);
        *s = (lerp(x0, x1), lerp(y0, y1), lerp(z0, z1), blob / 2.0);
    }
    for i in 0..n {
        if sphere[i].3 <= 0.0 {
            continue;
        }
        for j in (i + 1)..n {
            if sphere[j].3 <= 0.0 {
                continue;
            }
            let dx = sphere[i].0 - sphere[j].0;
            let dy = sphere[i].1 - sphere[j].1;
            let dz = sphere[i].2 - sphere[j].2;
            let dr = sphere[i].3 - sphere[j].3;
            if dr * dr > dx * dx + dy * dy + dz * dz {
                if dr > 0.0 { sphere[j].3 = -1.0 } else { sphere[i].3 = -1.0 }
            }
        }
    }
    (sphere, n)
}

/// v1.14 Track 14: `OreFeature.doPlace`'s cells for a vein, column by column
/// across and then along: each column's lowest cell and its highest y. A
/// column is filled between the two, as 26.4.1 does.
pub(in crate::world) fn vein_columns(rng: &mut Rng, origin: IVec3, size: i32) -> Vec<(IVec3, i32)> {
    let reach = vein_reach(size);
    let side = 2 * reach + 1;
    let mut spans = vec![(i32::MAX, i32::MIN); (side * side) as usize];
    let (spheres, n) = vein_spheres(rng, origin, size);
    for &(cx, cy, cz, r) in spheres.iter().take(n).filter(|s| s.3 >= 0.0) {
        for x in (cx - r).floor() as i32..=(cx + r).floor() as i32 {
            for z in (cz - r).floor() as i32..=(cz + r).floor() as i32 {
                let (dx, dz) = (f64::from(x) + 0.5 - cx, f64::from(z) + 0.5 - cz);
                let left = r * r - dx * dx - dz * dz;
                let (i, j) = (x - origin.x + reach, z - origin.z + reach);
                if left <= 0.0 || !(0..side).contains(&i) || !(0..side).contains(&j) {
                    continue;
                }
                let half = left.sqrt();
                let span = &mut spans[(i * side + j) as usize];
                span.0 = span.0.min((cy - 0.5 - half).floor() as i32 + 1);
                span.1 = span.1.max((cy - 0.5 + half).ceil() as i32 - 1);
            }
        }
    }
    let corner = origin - IVec3::new(reach, 0, reach);
    (0i32..)
        .zip(spans)
        .filter(|(_, (lo, hi))| lo <= hi)
        .map(|(i, (lo, hi))| (IVec3::new(corner.x + i / side, lo, corner.z + i % side), hi))
        .collect()
}

/// Every feature of the Java ore pass in `generation`, in Java's order.
fn java_list(generation: Generation) -> &'static [&'static Feature] {
    static LISTS: [OnceLock<Vec<&'static Feature>>; 2] = [const { OnceLock::new() }; 2];
    LISTS[usize::from(generation >= Generation::V11)].get_or_init(|| java_features(generation).collect())
}

/// The Java chunks whose veins can reach the chunk at `base`, in the order
/// they place them.
pub(super) fn java_chunks_near(base: IVec3) -> impl Iterator<Item = (i32, i32)> {
    /// The furthest a vein reaches: the size-64 rocks.
    const REACH: i32 = 64 / 4 + 2;
    let cells = |lo: i32| (lo - REACH).div_euclid(JAVA_CELL)..=(lo + CHUNK_SIZE_I - 1 + REACH).div_euclid(JAVA_CELL);
    cells(base.z).flat_map(move |cz| cells(base.x).map(move |cx| (cx, cz)))
}

/// Generation 7's ore pass over the chunk at `base`: `OreFeature.doPlace`
/// for every vein of `chunks` ([`java_chunks_near`]'s) that reaches it, the
/// first target that matches placed in each cell, and air exposure judged
/// against the blocks round it, across the chunk's border too (`outside`:
/// the carved terrain there). The discard roll is a hash of the block and
/// the vein, so it is the same whichever chunk paints it. Ores neither make
/// nor fill air, so a vein's cells can be taken in any order.
pub(super) fn paint_java(
    generation: Generation,
    blocks: &mut [Block; CHUNK_VOLUME],
    base: IVec3,
    chunks: &[Arc<ChunkVeins>],
    outside: &mut dyn FnMut(IVec3) -> Block,
) {
    for (order, feature) in java_list(generation).iter().enumerate() {
        let reach = vein_reach(reach_size(feature));
        if !overlaps_chunk(feature.band, reach, base.y) {
            continue;
        }
        let misses = |origin: i32, chunk: i32| origin + reach < chunk || origin - reach >= chunk + CHUNK_SIZE_I;
        for chunk in chunks {
            for vein in chunk.of(order) {
                let (o, (low, high)) = (vein.origin, vein.heights());
                if misses(o.x, base.x) || misses(o.z, base.z) || high < base.y || low >= base.y + CHUNK_SIZE_I {
                    continue;
                }
                // `BiomeFilter` inside the chunk reads its adapted terrain.
                let l = o - base;
                let here = (0..CHUNK_SIZE_I).contains(&l.x) && (0..CHUNK_SIZE_I).contains(&l.z);
                if vein.placed[usize::from(here)] {
                    vein.paint(generation, blocks, base, outside);
                }
            }
        }
    }
}

/// The ore veins one Java 16 × 16 chunk places (`underground_ores`, Java's
/// step 6, and `ore_infested`), in Java's order, wherever they reach.
/// Every chunk a vein reaches paints its own share of it ([`paint_java`]),
/// and (v1.1 Track 6, GEN-02c, generation 8) the Java chunk's cave features
/// (steps 7 and 9) see them, as Java's later features in a chunk see its
/// ores: a cell's ore is worked out when a feature first reads it
/// ([`ChunkVeins::at`]), from the block there before any ore and whether
/// air touched it then, which is all `OreFeature` reads (ores neither make
/// nor fill air).
pub(crate) struct ChunkVeins {
    generation: Generation,
    veins: Vec<Vein>,
    /// Where each feature's veins ([`java_list`]'s order) end in `veins`.
    ends: Vec<u32>,
    /// The veins (indices, in order) that may reach each 16-block slab of
    /// height.
    slabs: [Vec<u16>; ((WORLD_MAX_Y - WORLD_MIN_Y) >> 4) as usize],
}

/// Cells across the box of a vein's biggest sphere (size 64: radius 4.5),
/// rounded up to whole vector registers.
const SPHERE_CELLS: usize = 12;

/// One vein: its feature, its origin, the hash its discard rolls take and
/// the stream its shape is drawn from.
struct Vein {
    feature: &'static Feature,
    origin: IVec3,
    /// `BiomeFilter` at the origin: over the column's own terrain and over
    /// the terrain structures adapted.
    placed: [bool; 2],
    hash: u64,
    rng: Rng,
    /// Drawn when a chunk or a feature first asks for it: many veins start
    /// above the ground, where nothing does. `None` if it fills no cell.
    shape: OnceLock<Option<Box<Shape>>>,
}

/// The cells a vein fills: those whose centre lies inside a sphere.
struct Shape {
    /// The box round them.
    lo: IVec3,
    hi: IVec3,
    /// One bit each ([`Shape::row`]).
    cells: Vec<u8>,
}

impl ChunkVeins {
    /// The veins of Java chunk (`cx`, `cz`). `biomes_at` gives the biome at
    /// a block, cave biomes included, over the column's own terrain and over
    /// the terrain structures adapted.
    pub(crate) fn new(
        seed: u64,
        generation: Generation,
        cx: i32,
        cz: i32,
        biomes_at: impl Fn(IVec3) -> [Biome; 2],
    ) -> Self {
        let mut out = Self {
            generation,
            veins: Vec::new(),
            ends: Vec::new(),
            slabs: [const { Vec::new() }; ((WORLD_MAX_Y - WORLD_MIN_Y) >> 4) as usize],
        };
        for &feature in java_list(generation) {
            // The same streams as earlier generations: one per Java chunk
            // and feature, one per try for its shape.
            let mut rng = Rng(hash3(cx, cz, feature.salt as i32, seed ^ feature.salt));
            for t in 0..attempts(feature.tries, &mut rng) {
                let mut vein_rng = Rng(rng.next_u64());
                let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                let Some(y) = sample_world_y(&mut rng, feature.band) else { continue };
                let origin = IVec3::new(x, y, z);
                // `BiomeFilter`: the biome at the origin, cave biomes included.
                let placed = biomes_at(origin).map(|biome| placed_at(feature, generation, biome));
                if placed == [false; 2] {
                    continue;
                }
                let hash = hash3(cx, cz, t as i32, seed ^ feature.salt ^ 0x0E7E_7007);
                let mut push = |feature: &'static Feature, rng: Rng, hash: u64| {
                    out.veins.push(Vein { feature, origin, placed, hash, rng, shape: OnceLock::new() });
                };
                // An ice-cave ore's `sequence`: the pocket, then the ore,
                // from one random stream at one origin.
                if feature.ice == Ice::Ore {
                    push(&POCKET, Rng(vein_rng.0), hash ^ POCKET_HASH);
                    vein_spheres(&mut vein_rng, origin, POCKET.size);
                }
                push(feature, vein_rng, hash);
            }
            out.ends.push(out.veins.len() as u32);
        }
        for (i, v) in out.veins.iter().enumerate() {
            let (lo, hi) = v.heights();
            for slab in (lo.max(WORLD_MIN_Y) - WORLD_MIN_Y) >> 4..=(hi.min(WORLD_MAX_Y - 1) - WORLD_MIN_Y) >> 4 {
                out.slabs[slab as usize].push(i as u16);
            }
        }
        out
    }

    /// The veins of the `order`th feature.
    fn of(&self, order: usize) -> &[Vein] {
        let start = order.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.veins[start as usize..self.ends[order] as usize]
    }

    /// The veins of the slab `p` is in, in Java's order.
    fn near_cell(&self, p: IVec3) -> impl Iterator<Item = &Vein> + '_ {
        usize::try_from((p.y - WORLD_MIN_Y) >> 4)
            .ok()
            .and_then(|slab| self.slabs.get(slab))
            .into_iter()
            .flatten()
            .map(|&i| &self.veins[i as usize])
            .filter(|v| v.placed[0])
    }

    /// The block at `p` once this chunk's veins have run over `here`, the
    /// block there before any ore: each vein that reaches `p` tries it once
    /// (`doPlace`'s `tested` bits), placing its first matching target,
    /// unless the discard roll asks for the air check and `air_beside`
    /// (any neighbour air before the ores) says it is exposed.
    pub(crate) fn at(&self, p: IVec3, here: Block, mut air_beside: impl FnMut() -> bool) -> Block {
        // No vein fills open space, which is most of what a cave's features
        // look at.
        if here == Block::AIR || here.is_fluid() {
            return here;
        }
        let mut block = here;
        let mut exposed = None;
        for v in self.near_cell(p) {
            let Some(placed) = target(v.feature, block, p.y, self.generation) else { continue };
            if v.fills(p) && (v.skips_air_check(p) || !*exposed.get_or_insert_with(&mut air_beside)) {
                block = placed;
            }
        }
        block
    }
}

impl Shape {
    fn new(feature: &Feature, mut rng: Rng, origin: IVec3) -> Option<Box<Self>> {
        let (sphere, n) = vein_spheres(&mut rng, origin, feature.size);
        let spheres = || sphere.iter().take(n).filter(|s| s.3 >= 0.0);
        let cell = |v: f64| v.floor() as i32;
        let (mut lo, mut hi) = (IVec3::MAX, IVec3::MIN);
        for &(cx, cy, cz, r) in spheres() {
            lo = lo.min(IVec3::new(cell(cx - r), cell(cy - r), cell(cz - r)));
            hi = hi.max(IVec3::new(cell(cx + r), cell(cy + r), cell(cz + r)));
        }
        lo.y = lo.y.max(WORLD_MIN_Y);
        hi.y = hi.y.min(WORLD_MAX_Y - 1);
        if lo.cmpgt(hi).any() {
            return None;
        }
        let rows = ((hi.y - lo.y + 1) * (hi.z - lo.z + 1)) as usize;
        let mut out = Box::new(Self { lo, hi, cells: Vec::new() });
        out.cells = vec![0; rows * out.row_bytes()];
        // Java tests `dx² + dy² + dz² < 1` cell by cell; each axis's squares
        // are the same for a whole row, so a row of cells is an addition
        // each, and one whose nearest cell is outside has none inside.
        let squares = |centre: f64, radius: f64, from: i32| -> [f64; SPHERE_CELLS] {
            std::array::from_fn(|i| {
                let d = (f64::from(from + i as i32) + 0.5 - centre) / radius;
                d * d
            })
        };
        const BIT: [u64; SPHERE_CELLS] = {
            let mut bit = [1; SPHERE_CELLS];
            let mut i = 1;
            while i < SPHERE_CELLS {
                bit[i] = bit[i - 1] << 1;
                i += 1;
            }
            bit
        };
        let bytes = out.row_bytes();
        for &(cx, cy, cz, radius) in spheres() {
            let (x0, y0, z0) = (cell(cx - radius), cell(cy - radius), cell(cz - radius));
            debug_assert!(cell(cx + radius) - x0 < SPHERE_CELLS as i32);
            let (dx, dy, dz) = (squares(cx, radius, x0), squares(cy, radius, y0), squares(cz, radius, z0));
            let nearest = dx.iter().copied().fold(f64::MAX, f64::min);
            for y in y0.max(lo.y)..=cell(cy + radius).min(hi.y) {
                let dy = dy[(y - y0) as usize];
                let dxy = dx.map(|dx| dx + dy);
                for z in z0..=cell(cz + radius) {
                    let dz = dz[(z - z0) as usize];
                    if nearest + dy + dz >= 1.0 {
                        continue;
                    }
                    // A cell past the sphere's box is never inside it.
                    let inside: [u64; SPHERE_CELLS] =
                        std::array::from_fn(|i| if dxy[i] + dz < 1.0 { BIT[i] } else { 0 });
                    let bits = inside.iter().fold(0, |m, b| m | b) << (x0 - lo.x);
                    let row = out.row(y, z);
                    for (to, b) in out.cells[row..row + bytes].iter_mut().zip(bits.to_le_bytes()) {
                        *to |= b;
                    }
                }
            }
        }
        Some(out)
    }

    /// Bytes a row of cells along x takes.
    fn row_bytes(&self) -> usize {
        ((self.hi.x - self.lo.x) / 8 + 1) as usize
    }

    /// Where the cells at height `y` and `z` start, one bit each from
    /// `lo.x` on.
    fn row(&self, y: i32, z: i32) -> usize {
        let row = (y - self.lo.y) * (self.hi.z - self.lo.z + 1) + z - self.lo.z;
        row as usize * self.row_bytes()
    }

    fn holds(&self, p: IVec3) -> bool {
        let bit = (p.x - self.lo.x) as usize;
        p.cmpge(self.lo).all()
            && p.cmple(self.hi).all()
            && self.cells[self.row(p.y, p.z) + bit / 8] >> (bit % 8) & 1 == 1
    }
}

impl Vein {
    /// The lowest and highest blocks its spheres can reach: their centres
    /// lie up to 2 blocks under the origin and their radii go up to a
    /// sixteenth of the size and a half ([`vein_spheres`]).
    fn heights(&self) -> (i32, i32) {
        let radius = self.feature.size / 16 + 2;
        (self.origin.y - 2 - radius, self.origin.y + radius)
    }

    fn shape(&self) -> Option<&Shape> {
        self.shape.get_or_init(|| Shape::new(self.feature, Rng(self.rng.0), self.origin)).as_deref()
    }

    fn fills(&self, p: IVec3) -> bool {
        let reach = vein_reach(self.feature.size);
        let (d, (lo, hi)) = ((p - self.origin).abs(), self.heights());
        d.x <= reach && d.z <= reach && (lo..=hi).contains(&p.y) && self.shape().is_some_and(|s| s.holds(p))
    }

    /// `shouldSkipAirCheck`: never for a chance of 1, always for 0.
    fn skips_air_check(&self, p: IVec3) -> bool {
        let discard = self.feature.discard;
        discard <= 0.0 || (discard < 1.0 && hash_f(p.x, p.y, p.z, self.hash) >= discard)
    }

    /// `AbstractOreFeature.canPlaceOre` in the vein's cells inside the chunk
    /// at `base`.
    fn paint(
        &self,
        generation: Generation,
        blocks: &mut [Block; CHUNK_VOLUME],
        base: IVec3,
        outside: &mut dyn FnMut(IVec3) -> Block,
    ) {
        let Some(shape) = self.shape() else { return };
        let lo = shape.lo.max(base);
        let hi = shape.hi.min(base + IVec3::splat(CHUNK_SIZE_I - 1));
        if lo.x > hi.x {
            return;
        }
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let row = shape.row(y, z);
                for x in lo.x..=hi.x {
                    let bit = (x - shape.lo.x) as usize;
                    if shape.cells[row + bit / 8] >> (bit % 8) & 1 == 0 {
                        continue;
                    }
                    let p = IVec3::new(x, y, z);
                    let l = p - base;
                    let i = index(l.x as usize, l.y as usize, l.z as usize);
                    let Some(placed) = target(self.feature, blocks[i], y, generation) else { continue };
                    if self.skips_air_check(p) || !beside_air(blocks, base, p, outside) {
                        blocks[i] = placed;
                    }
                }
            }
        }
    }
}

/// `isAdjacentToAir`.
fn beside_air(blocks: &[Block; CHUNK_VOLUME], base: IVec3, p: IVec3, outside: &mut dyn FnMut(IVec3) -> Block) -> bool {
    const DIRS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
    DIRS.into_iter().any(|d| {
        let q = p + d;
        let l = q - base;
        let b = if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
            blocks[index(l.x as usize, l.y as usize, l.z as usize)]
        } else {
            outside(q)
        };
        b == Block::AIR
    })
}

fn exposed(blocks: &[Block; CHUNK_VOLUME], base: IVec3, p: IVec3) -> bool {
    const DIRS: [IVec3; 6] = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    DIRS.into_iter().any(|d| {
        let q = p + d;
        let local = q - base;
        if local.cmpge(IVec3::ZERO).all() && local.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
            blocks[index(local.x as usize, local.y as usize, local.z as usize)] == Block::AIR
        } else {
            false
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.0 second gap round R8c (GEN-05c): generation 7's `ore_infested`
    /// takes 26.3's targets (`worldgen/feature/ore_infested.json`):
    /// infested stone in stone, granite, diorite and andesite, and in tuff
    /// from y 0 up; infested deepslate in deepslate and in tuff up to y 8.
    #[test]
    fn generation_7_infested_ore_takes_javas_targets() {
        use super::super::infested::{INFESTED_DEEPSLATE, INFESTED_STONE};
        for host in [Block::STONE, Block::GRANITE, Block::DIORITE, Block::ANDESITE] {
            assert_eq!(java_target(INFESTED_STONE, host, 40, Generation::V7), Some(INFESTED_STONE), "{host:?}");
        }
        assert_eq!(java_target(INFESTED_STONE, Block::TUFF, 0, Generation::V7), Some(INFESTED_STONE));
        assert_eq!(java_target(INFESTED_STONE, Block::TUFF, -1, Generation::V7), Some(INFESTED_DEEPSLATE));
        assert_eq!(java_target(INFESTED_STONE, Block::DEEPSLATE, -30, Generation::V7), Some(INFESTED_DEEPSLATE));
        assert_eq!(java_target(INFESTED_STONE, Block::DIRT, 40, Generation::V7), None);
        assert!(JAVA_ORDER.contains(&INFESTED), "generation 7 places it in Java's order");
    }
    use crate::world::chunk::CHUNK_SIZE;
    use crate::world::terrain::Generator;

    #[test]
    fn triangle_peaks_between_its_ends() {
        let mut rng = Rng(0x1234_5678);
        let mut low = 0;
        let mut high = 0;
        for _ in 0..4000 {
            let y = sample_band(&mut rng, Band::Triangle(40, 120));
            assert!((40..=120).contains(&y));
            if (40..60).contains(&y) {
                low += 1;
            }
            if (70..90).contains(&y) {
                high += 1;
            }
        }
        assert!(high > low * 2, "the middle of a triangle is where the ore is ({high} vs {low})");
    }

    /// The ore passes of `generation` (before 7) over `blocks`, plains
    /// above the biome `cave`.
    fn paint_rock(seed: u64, generation: Generation, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, cave: Biome) {
        if generation >= Generation::V2 {
            paint_ore_veins(&VeinNoise::new(seed), blocks, base);
        }
        paint(seed, generation, blocks, base, |_, _| Biome::Plains, |_, _, _| cave);
    }

    /// Every chunk round one Java chunk paints its share of that chunk's
    /// veins, and [`ChunkVeins::at`] gives the same block cell by cell.
    #[test]
    fn a_java_chunks_veins_paint_as_they_read() {
        let generation = Generation::LATEST;
        let biomes = |p: IVec3| [if p.y < 0 { Biome::DripstoneCaves } else { Biome::WindsweptHills }; 2];
        let veins = Arc::new(ChunkVeins::new(9, generation, 1, -1, biomes));
        let rock = |p: IVec3| if p.y < 0 { Block::DEEPSLATE } else { Block::STONE };
        let mut ores = 0;
        for cy in -2..10 {
            for cz in -2..2 {
                for cx in -1..3 {
                    let base = IVec3::new(cx, cy, cz) * CHUNK_SIZE_I;
                    let mut blocks = Box::new([rock(base); CHUNK_VOLUME]);
                    paint_java(generation, &mut blocks, base, std::slice::from_ref(&veins), &mut |p| rock(p));
                    for (i, &b) in blocks.iter().enumerate() {
                        let (x, y, z) = (i % CHUNK_SIZE, i / (CHUNK_SIZE * CHUNK_SIZE), i / CHUNK_SIZE % CHUNK_SIZE);
                        let p = base + IVec3::new(x as i32, y as i32, z as i32);
                        assert_eq!(i, index(x, y, z));
                        assert_eq!(b, veins.at(p, rock(p), || false), "{p}");
                        ores += usize::from(b != rock(p));
                    }
                }
            }
        }
        assert!(ores > 1000, "{ores}");
    }

    #[test]
    fn veins_match_across_overlapping_chunk_bases() {
        // Painting is a pure function of world position: two bases that
        // overlap by half a chunk must paint the shared half identically,
        // even when one of them skips veins the other places.
        for generation in [Generation::V1, Generation::V2] {
            let paint_at = |base: IVec3| {
                let mut blocks = Box::new([Block::STONE; CHUNK_VOLUME]);
                paint_rock(11, generation, &mut blocks, base, Biome::Plains);
                blocks
            };
            for y in [-64, -32, 0, 32, 64] {
                let a = paint_at(IVec3::new(0, y, 0));
                let b = paint_at(IVec3::new(16, y + 16, 8));
                for z in 8..CHUNK_SIZE_I {
                    for yy in 16..CHUNK_SIZE_I {
                        for x in 16..CHUNK_SIZE_I {
                            let (ia, ib) = (
                                index(x as usize, yy as usize, z as usize),
                                index((x - 16) as usize, (yy - 16) as usize, (z - 8) as usize),
                            );
                            assert_eq!(a[ia], b[ib], "seam mismatch at {x},{},{z}", y + yy);
                        }
                    }
                }
            }
        }
    }

    /// Count of `ores` painted into all-stone chunks over a 4×4 area.
    fn painted(generation: Generation, cave: Biome, ys: &[i32], ores: &[Block]) -> usize {
        let mut n = 0;
        for &y in ys {
            for cz in -2..2 {
                for cx in -2..2 {
                    let base = IVec3::new(cx * CHUNK_SIZE_I, y, cz * CHUNK_SIZE_I);
                    let fill = if y < 0 { Block::DEEPSLATE } else { Block::STONE };
                    let mut blocks = Box::new([fill; CHUNK_VOLUME]);
                    paint_rock(5, generation, &mut blocks, base, cave);
                    n += blocks.iter().filter(|b| ores.contains(b)).count();
                }
            }
        }
        n
    }

    #[test]
    fn generation_2_copper_follows_dripstone_caves() {
        // Above the ore veins' heights, so only the placed features count.
        let copper = [Block::COPPER_ORE];
        let ys = [64, 96];
        let old = painted(Generation::V1, Biome::Plains, &ys, &copper);
        let plain = painted(Generation::V2, Biome::Plains, &ys, &copper);
        let dripstone = painted(Generation::V2, Biome::DripstoneCaves, &ys, &copper);
        assert_eq!(old, painted(Generation::V1, Biome::DripstoneCaves, &ys, &copper), "generation 1 ignores caves");
        assert!(plain < old && dripstone < old, "one copper feature each: {plain}, {dripstone} of {old}");
        assert!(dripstone > plain * 2, "dripstone caves' large copper veins: {dripstone} vs {plain}");
    }

    #[test]
    fn generation_2_adds_javas_large_ore_veins() {
        let ys = [-64, -32, 0, 32];
        let raw = [Block::RAW_COPPER_BLOCK, Block::RAW_IRON_BLOCK];
        assert_eq!(painted(Generation::V1, Biome::Plains, &ys, &raw), 0, "generation 1 has no ore veins");
        let mut found = [0usize; 4];
        for &y in &ys {
            for cz in -6..6 {
                for cx in -6..6 {
                    let base = IVec3::new(cx * CHUNK_SIZE_I, y, cz * CHUNK_SIZE_I);
                    let fill = if y < 0 { Block::DEEPSLATE } else { Block::STONE };
                    let mut blocks = Box::new([fill; CHUNK_VOLUME]);
                    paint_rock(21, Generation::V2, &mut blocks, base, Biome::Plains);
                    for (i, &b) in blocks.iter().enumerate() {
                        let wy = y + (i / (CHUNK_SIZE * CHUNK_SIZE)) as i32;
                        match b {
                            Block::RAW_COPPER_BLOCK => {
                                assert!((0..=50).contains(&wy), "raw copper at y={wy}");
                                found[0] += 1;
                            }
                            Block::RAW_IRON_BLOCK => {
                                assert!((-60..=-8).contains(&wy), "raw iron at y={wy}");
                                found[1] += 1;
                            }
                            Block::GRANITE if (0..=50).contains(&wy) => found[2] += 1,
                            Block::TUFF if (-60..=-8).contains(&wy) => found[3] += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
        eprintln!("raw copper {}, raw iron {}, granite {}, tuff {}", found[0], found[1], found[2], found[3]);
        assert!(found[0] > 0 && found[1] > 0, "{found:?}");
        // The filler dwarfs the raw blocks (2% of the ore, itself 10-30%).
        assert!(found[2] > found[0] * 20 && found[3] > found[1] * 20, "{found:?}");
    }

    #[test]
    fn veins_are_deterministic_and_sit_in_vanilla_bands() {
        let worldgen = Generator::new(7);
        let mut copper = 0;
        let mut iron = 0;
        let mut diamond = 0;
        let mut diamond_y = 0i64;
        let mut copper_y = 0i64;
        let mut stone_below = 0;
        let mut deepslate = 0;
        let mut granite = 0;
        // Histograms are offset by 64 so y = -64 is index 0.
        let mut diamond_hist = [0u32; 128];
        let mut iron_low = [0u32; 136];
        for cx in 0..3 {
            for cz in 0..3 {
                for cy in -2..2 {
                    let pos = IVec3::new(cx, cy, cz);
                    let blocks = worldgen.generate(pos);
                    let again = worldgen.generate(pos);
                    let base_y = cy * CHUNK_SIZE_I;
                    for y in 0..CHUNK_SIZE {
                        for z in 0..CHUNK_SIZE {
                            for x in 0..CHUNK_SIZE {
                                let b = blocks.get(x, y, z);
                                assert_eq!(b, again.get(x, y, z), "ore painting is a pure function of the seed");
                                let wy = base_y + y as i32;
                                match b {
                                    Block::COPPER_ORE | Block::DEEPSLATE_COPPER_ORE => {
                                        copper += 1;
                                        copper_y += i64::from(wy);
                                    }
                                    Block::IRON_ORE | Block::DEEPSLATE_IRON_ORE => {
                                        iron += 1;
                                        if wy < 72 {
                                            iron_low[(wy + 64) as usize] += 1;
                                        }
                                    }
                                    Block::DIAMOND_ORE | Block::DEEPSLATE_DIAMOND_ORE => {
                                        diamond += 1;
                                        diamond_y += i64::from(wy);
                                        assert!((-64..24).contains(&wy), "diamond stays in its band, y={wy}");
                                        diamond_hist[(wy + 64) as usize] += 1;
                                    }
                                    Block::REDSTONE_ORE | Block::DEEPSLATE_REDSTONE_ORE => {
                                        assert!(wy < 20, "redstone stays in the lower band, y={wy}");
                                    }
                                    Block::STONE if wy < 0 => stone_below += 1,
                                    Block::DEEPSLATE => {
                                        deepslate += 1;
                                        assert!(wy < 8, "deepslate at y={wy}");
                                    }
                                    Block::GRANITE => granite += 1,
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(copper > 20 && iron > 20, "copper {copper}, iron {iron}");
        assert!(diamond > 0, "diamond generates near bedrock");
        assert!(diamond_y / i64::from(diamond) < copper_y / i64::from(copper));
        assert_eq!(stone_below, 0, "stone below the deepslate line is replaced");
        assert!(deepslate > 100, "deepslate fills the bottom of the world");
        assert!(granite > 20, "granite blobs generate, got {granite}");
        let mode = |hist: &[u32]| hist.iter().enumerate().max_by_key(|(_, n)| *n).map(|(y, _)| y).unwrap() as i32 - 64;
        // Block positions spread a vein around the origin. The origin
        // distribution (below) is the peak; this only checks the blocks
        // stayed in the deep band.
        let diamond_peak = mode(&diamond_hist);
        assert!(diamond_peak < -20, "diamond blocks peak at y={diamond_peak}");
        let iron_peak = mode(&iron_low);
        assert!((iron_peak - 16).abs() <= 20, "iron peaks at y={iron_peak}, near 16");
    }

    /// Origin distribution, independent of terrain. Iron's middle triangle
    /// peaks at y = 16; diamond's triangle peaks on the bedrock floor once
    /// samples below y = -64 are dropped.
    #[test]
    fn distributions_keep_java_peaks() {
        let mode_of = |band: Band, draws: u32| {
            let mut hist = [0u32; 384];
            let mut rng = Rng(0x0E15);
            for _ in 0..draws {
                if let Some(y) = sample_world_y(&mut rng, band) {
                    hist[(y + 64) as usize] += 1;
                }
            }
            hist.iter().enumerate().max_by_key(|(_, n)| *n).map(|(y, _)| y).unwrap() as i32 - 64
        };
        let iron = mode_of(Band::Triangle(-24, 56), 8000);
        assert!((iron - 16).abs() <= 8, "iron middle peaks at {iron}");

        let mut hist = [0u32; 384];
        for feature in FEATURES.iter().filter(|f| f.ore == Block::DIAMOND_ORE) {
            let weight = match feature.tries {
                Tries::Count(n) => f64::from(n),
                Tries::CountRange(lo, hi) => f64::from(lo + hi) / 2.0,
                Tries::Rarity(n) => 1.0 / f64::from(n),
            };
            let draws = (weight * 2000.0).round() as u32;
            let mut rng = Rng(feature.salt);
            for _ in 0..draws.max(1) {
                if let Some(y) = sample_world_y(&mut rng, feature.band) {
                    hist[(y + 64) as usize] += 1;
                }
            }
        }
        let diamond = hist.iter().enumerate().max_by_key(|(_, n)| *n).map(|(y, _)| y).unwrap() as i32 - 64;
        assert!(diamond < -52, "diamonds peak at y={diamond}");
    }

    /// The cull distance has to cover every block `place_vein` can write,
    /// including the ±2 vertical jitter and the sphere radius.
    #[test]
    fn vein_reach_covers_every_placed_block() {
        for size in [3, 4, 7, 8, 9, 10, 12, 17, 20, 64] {
            let mut furthest = 0;
            for salt in 0..64u64 {
                let mut rng = Rng(hash3(size, 0, salt as i32, 0x0E));
                let origin = IVec3::new(100, 80, 100);
                let angle = rng.unit() as f32 * std::f32::consts::PI;
                let spread = size as f32 / 8.0;
                let (sin, cos) = (f64::from(angle.sin()), f64::from(angle.cos()));
                let x0 = f64::from(origin.x) + sin * f64::from(spread);
                let x1 = f64::from(origin.x) - sin * f64::from(spread);
                let z0 = f64::from(origin.z) + cos * f64::from(spread);
                let z1 = f64::from(origin.z) - cos * f64::from(spread);
                let y0 = f64::from(origin.y + rng.below(3) as i32 - 2);
                let y1 = f64::from(origin.y + rng.below(3) as i32 - 2);
                for i in 0..size {
                    let t = i as f32 / size as f32;
                    let radius_noise = rng.unit() * f64::from(size) / 16.0;
                    let radius = ((f64::from((std::f32::consts::PI * t).sin()) + 1.0) * radius_noise + 1.0) / 2.0;
                    let lerp = |a: f64, b: f64| a + (b - a) * f64::from(t);
                    let (cx, cy, cz) = (lerp(x0, x1), lerp(y0, y1), lerp(z0, z1));
                    let y_lo = (cy - radius).floor() as i32;
                    let y_hi = (cy + radius).floor() as i32;
                    let x_lo = (cx - radius).floor() as i32;
                    let x_hi = (cx + radius).floor() as i32;
                    let z_lo = (cz - radius).floor() as i32;
                    let z_hi = (cz + radius).floor() as i32;
                    for y in y_lo..=y_hi {
                        let dy = (f64::from(y) + 0.5 - cy) / radius;
                        if dy * dy >= 1.0 {
                            continue;
                        }
                        for x in x_lo..=x_hi {
                            let dx = (f64::from(x) + 0.5 - cx) / radius;
                            if dx * dx + dy * dy >= 1.0 {
                                continue;
                            }
                            for z in z_lo..=z_hi {
                                let dz = (f64::from(z) + 0.5 - cz) / radius;
                                if dx * dx + dy * dy + dz * dz >= 1.0 {
                                    continue;
                                }
                                let d = (x - origin.x).abs().max((y - origin.y).abs()).max((z - origin.z).abs());
                                furthest = furthest.max(d);
                            }
                        }
                    }
                }
            }
            assert!(furthest <= vein_reach(size), "size {size} reached {furthest}, cull is {}", vein_reach(size));
        }
    }

    /// v1.9 Track 5: generation 11's ice-cave ores are Java 26.4's
    /// placements and sequences, in the ice caves' order.
    #[test]
    fn ice_cave_ores_match_java_26_4() {
        let f: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/ice_caves.json")).unwrap();
        let names: Vec<&str> = f["steps"]["ice_caves"][6]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap())
            .filter(|n| n.starts_with("ice_cave_ore_"))
            .collect();
        assert_eq!(names.len(), ICE_FEATURES.len());
        assert_eq!(f["steps"]["ice_caves"][6][0], "ore_tuff", "the ice caves keep the Overworld's tuff");
        let y = |v: &serde_json::Value| -> i32 {
            if let Some(a) = v.get("absolute") {
                a.as_i64().unwrap() as i32
            } else if let Some(a) = v.get("above_bottom") {
                WORLD_MIN_Y + a.as_i64().unwrap() as i32
            } else {
                WORLD_MAX_Y - 1 - v["below_top"].as_i64().unwrap() as i32
            }
        };
        for (name, ours) in names.iter().zip(ICE_FEATURES) {
            let placed = &f["placed"][name];
            let mut tries = None;
            let mut band = None;
            for p in placed["placement"].as_array().unwrap() {
                match p["type"].as_str().unwrap() {
                    "count" => {
                        tries = Some(match &p["count"] {
                            serde_json::Value::Number(n) => Tries::Count(n.as_u64().unwrap() as u32),
                            c => Tries::CountRange(
                                c["min_inclusive"].as_u64().unwrap() as u32,
                                c["max_inclusive"].as_u64().unwrap() as u32,
                            ),
                        })
                    }
                    "rarity_filter" => tries = Some(Tries::Rarity(p["chance"].as_u64().unwrap() as u32)),
                    "height_range" => {
                        let h = &p["height"];
                        let (lo, hi) = (y(&h["min_inclusive"]), y(&h["max_inclusive"]));
                        band = Some(match h["type"].as_str().unwrap() {
                            "trapezoid" => Band::Triangle(lo, hi),
                            _ => Band::Uniform(lo, hi),
                        });
                    }
                    "in_square" | "biome" => {}
                    other => panic!("{name}: {other}"),
                }
            }
            let key = |t: Tries| match t {
                Tries::Count(n) => (0, n, 0),
                Tries::CountRange(a, b) => (1, a, b),
                Tries::Rarity(n) => (2, n, 0),
            };
            assert_eq!(key(tries.unwrap()), key(ours.tries), "{name}");
            assert_eq!(band_limits(band.unwrap()), band_limits(ours.band), "{name}");
            assert_eq!(matches!(band.unwrap(), Band::Triangle(..)), matches!(ours.band, Band::Triangle(..)), "{name}");
            assert!(ours.where_ == Where::IceCaves, "{name}");
            let config = &f["configured"][placed["feature"].as_str().unwrap()];
            let ore = match config["type"].as_str() {
                Some("sequence") => {
                    assert!(ours.ice == Ice::Ore, "{name}");
                    let parts = config["features"].as_array().unwrap();
                    assert_eq!(parts.len(), 2, "{name}");
                    let pocket = &parts[0]["feature"];
                    assert_eq!(pocket["size"].as_i64().unwrap() as i32, POCKET.size);
                    assert_eq!(pocket["discard_chance_on_air_exposure"], 0.0);
                    let states: Vec<&str> =
                        pocket["targets"].as_array().unwrap().iter().map(|t| t["state"].as_str().unwrap()).collect();
                    assert_eq!(states, ["stone", "deepslate", "stone", "deepslate"], "{name}");
                    parts[1]["feature"].clone()
                }
                _ => {
                    assert!(ours.ice == Ice::Rock, "{name}");
                    config.clone()
                }
            };
            assert_eq!(ore["size"].as_i64().unwrap() as i32, ours.size, "{name}");
            assert_eq!(ore["discard_chance_on_air_exposure"].as_f64().unwrap() as f32, ours.discard, "{name}");
            let state = ore["targets"][0]["state"].as_str().unwrap();
            let english = crate::java_registry::registry_names()["blocks"][state].as_str().unwrap_or("");
            assert_eq!(crate::java_registry::block(state, english), Some(ours.ore), "{name}");
        }
        let replaceable: Vec<&str> =
            f["tags"]["ice_cave_ore_replaceables"].as_array().unwrap().iter().map(|b| b.as_str().unwrap()).collect();
        assert_eq!(replaceable, ["calcite", "packed_ice"]);
    }

    /// v1.9 Track 5: Java 26.4's targets: ores' stone form takes tuff from
    /// y 4 (26.3: y 0), the pocket turns calcite and packed ice to stone or
    /// deepslate, and the ice-cave rocks take calcite and packed ice too.
    #[test]
    fn generation_11_targets_follow_java_26_4() {
        let ice = crate::world::gadgets::PACKED_ICE;
        assert_eq!(java_target(Block::COAL_ORE, Block::TUFF, 3, Generation::V11), Some(Block::DEEPSLATE_COAL_ORE));
        assert_eq!(java_target(Block::COAL_ORE, Block::TUFF, 4, Generation::V11), Some(Block::COAL_ORE));
        assert_eq!(java_target(Block::COAL_ORE, Block::TUFF, 3, Generation::V10), Some(Block::COAL_ORE));
        assert_eq!(java_target(Block::COAL_ORE, Block::CALCITE, 30, Generation::V11), None);
        assert_eq!(java_target(Block::COAL_ORE, ice, 30, Generation::V11), None);
        assert_eq!(pocket_target(ice, 4), Some(Block::STONE));
        assert_eq!(pocket_target(Block::CALCITE, 3), Some(Block::DEEPSLATE));
        assert_eq!(pocket_target(Block::GRANITE, -30), Some(Block::STONE));
        assert_eq!(pocket_target(Block::DEEPSLATE, 30), Some(Block::DEEPSLATE));
        assert_eq!(pocket_target(Block::DIRT, 30), None);
        let andesite = ICE_FEATURES.iter().find(|f| f.ore == Block::ANDESITE).unwrap();
        for host in [Block::STONE, Block::DEEPSLATE, Block::TUFF, Block::CALCITE, ice] {
            assert_eq!(target(andesite, host, 30, Generation::V11), Some(Block::ANDESITE), "{host:?}");
        }
        assert_eq!(target(andesite, Block::DIRT, 30, Generation::V11), None);
        // The Overworld's ores skip ice-cave origins in generation 11 (but
        // `ore_tuff`), and the ice caves' own place only there.
        let coal = FEATURES.iter().find(|f| f.salt == 0xC0A1).unwrap();
        let tuff = FEATURES.iter().find(|f| f.salt == 0x7F01).unwrap();
        assert!(!placed_at(coal, Generation::V11, Biome::IceCaves));
        assert!(placed_at(coal, Generation::V10, Biome::IceCaves));
        assert!(placed_at(tuff, Generation::V11, Biome::IceCaves));
        assert!(placed_at(&ICE_FEATURES[0], Generation::V11, Biome::IceCaves));
        assert!(!placed_at(&ICE_FEATURES[0], Generation::V11, Biome::Plains));
        assert_eq!(java_features(Generation::V10).count(), JAVA_ORDER.len());
        assert_eq!(java_features(Generation::V11).count(), JAVA_ORDER.len() + ICE_FEATURES.len());
        assert_eq!(java_features(Generation::V11).last().unwrap().salt, INFESTED);
    }
}
