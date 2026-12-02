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

use glam::IVec3;

use super::biome::Biome;
use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, index};
use super::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use rustc_hash::FxHashSet;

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
    },
    Feature {
        salt: 0xC0A2,
        tries: Tries::Count(20),
        band: Band::Triangle(0, 192),
        size: 17,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::COAL_ORE,
    },
    Feature {
        salt: 0x1701,
        tries: Tries::Count(10),
        band: Band::Triangle(-24, 56),
        size: 9,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::IRON_ORE,
    },
    Feature {
        salt: 0x1702,
        tries: Tries::Count(90),
        band: Band::Triangle(80, 384),
        size: 9,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::IRON_ORE,
    },
    Feature {
        salt: 0x1703,
        tries: Tries::Count(10),
        band: Band::Uniform(-64, 72),
        size: 4,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::IRON_ORE,
    },
    Feature {
        salt: 0xC0C1,
        tries: Tries::Count(16),
        band: Band::Triangle(-16, 112),
        size: 20,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::COPPER_ORE,
    },
    Feature {
        salt: 0xC0C2,
        tries: Tries::Count(16),
        band: Band::Triangle(-16, 112),
        size: 10,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::COPPER_ORE,
    },
    Feature {
        salt: 0xA01D,
        tries: Tries::Count(4),
        band: Band::Triangle(-64, 32),
        size: 9,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::GOLD_ORE,
    },
    Feature {
        salt: 0xA01E,
        tries: Tries::CountRange(0, 1),
        band: Band::Uniform(-64, -48),
        size: 9,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::GOLD_ORE,
    },
    Feature {
        salt: 0xA01F,
        tries: Tries::Count(50),
        band: Band::Uniform(32, 256),
        size: 9,
        discard: 0.0,
        where_: Where::Badlands,
        ore: Block::GOLD_ORE,
    },
    Feature {
        salt: 0x4ED5,
        tries: Tries::Count(4),
        band: Band::Uniform(-64, 15),
        size: 8,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::REDSTONE_ORE,
    },
    Feature {
        salt: 0x4ED6,
        tries: Tries::Count(8),
        band: Band::Triangle(-96, -32),
        size: 8,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::REDSTONE_ORE,
    },
    Feature {
        salt: 0x1A91,
        tries: Tries::Count(2),
        band: Band::Triangle(-32, 32),
        size: 7,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::LAPIS_ORE,
    },
    Feature {
        salt: 0x1A92,
        tries: Tries::Count(4),
        band: Band::Uniform(-64, 64),
        size: 7,
        discard: 1.0,
        where_: Where::Overworld,
        ore: Block::LAPIS_ORE,
    },
    Feature {
        salt: 0xD1A1,
        tries: Tries::Count(7),
        band: Band::Triangle(-144, 16),
        size: 4,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
    },
    Feature {
        salt: 0xD1A2,
        tries: Tries::Rarity(9),
        band: Band::Triangle(-144, 16),
        size: 12,
        discard: 0.7,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
    },
    Feature {
        salt: 0xD1A3,
        tries: Tries::Count(2),
        band: Band::Uniform(-64, -4),
        size: 8,
        discard: 0.5,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
    },
    Feature {
        salt: 0xD1A4,
        tries: Tries::Count(4),
        band: Band::Triangle(-144, 16),
        size: 8,
        discard: 1.0,
        where_: Where::Overworld,
        ore: Block::DIAMOND_ORE,
    },
    Feature {
        salt: 0xE3E1,
        tries: Tries::Count(100),
        band: Band::Triangle(-16, 480),
        size: 3,
        discard: 0.0,
        where_: Where::Mountains,
        ore: Block::EMERALD_ORE,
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
    },
    Feature {
        salt: 0x6A02,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::GRANITE,
    },
    Feature {
        salt: 0xD101,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::DIORITE,
    },
    Feature {
        salt: 0xD102,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::DIORITE,
    },
    Feature {
        salt: 0xA401,
        tries: Tries::Count(2),
        band: Band::Uniform(0, 60),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::ANDESITE,
    },
    Feature {
        salt: 0xA402,
        tries: Tries::Rarity(6),
        band: Band::Uniform(64, 128),
        size: 64,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::ANDESITE,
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
    },
    Feature {
        salt: 0x6AE1,
        tries: Tries::Count(14),
        band: Band::Uniform(-64, 319),
        size: 33,
        discard: 0.0,
        where_: Where::Overworld,
        ore: Block::GRAVEL,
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
    },
];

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
/// chunk. `biome_at(x, z)` is the surface biome of a column and
/// `cave_at(x, y, z)` the biome at a block, cave biomes included (read
/// only in generation 2).
pub fn paint(
    seed: u64,
    generation: Generation,
    blocks: &mut [Block; CHUNK_VOLUME],
    base: IVec3,
    biome_at: impl Fn(i32, i32) -> Biome,
    cave_at: impl Fn(i32, i32, i32) -> Biome,
    outside: Option<&mut dyn FnMut(IVec3) -> Block>,
) {
    if generation >= Generation::V2 {
        paint_ore_veins(seed, blocks, base);
    }
    if generation >= Generation::V7 {
        let mut none = |_: IVec3| Block::STONE;
        let outside = outside.unwrap_or(&mut none);
        let mut java = Java { seed, blocks, base, outside, tested: FxHashSet::default() };
        for &salt in JAVA_ORDER {
            let feature = FEATURES.iter().find(|f| f.salt == salt).expect("every feature in Java's order");
            java.feature(feature, &cave_at);
        }
        return;
    }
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
                Where::Never => false,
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
    let size = feature.size;
    let angle = rng.unit() as f32 * std::f32::consts::PI;
    let spread = size as f32 / 8.0;
    let (sin, cos) = (f64::from(angle.sin()), f64::from(angle.cos()));
    let x0 = f64::from(origin.x) + sin * f64::from(spread);
    let x1 = f64::from(origin.x) - sin * f64::from(spread);
    let z0 = f64::from(origin.z) + cos * f64::from(spread);
    let z1 = f64::from(origin.z) - cos * f64::from(spread);
    let y0 = f64::from(origin.y + rng.below(3) as i32 - 2);
    let y1 = f64::from(origin.y + rng.below(3) as i32 - 2);

    // Centre xyz and radius. Size never exceeds 64 (granite); ores are smaller.
    let mut sphere = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 64];
    let n = size.min(64) as usize;
    for (i, s) in sphere.iter_mut().enumerate().take(n) {
        let t = i as f32 / size as f32;
        let radius_noise = rng.unit() * f64::from(size) / 16.0;
        let blob = (f64::from((std::f32::consts::PI * t).sin()) + 1.0) * radius_noise + 1.0;
        let radius = blob / 2.0;
        let lerp = |a: f64, b: f64| a + (b - a) * f64::from(t);
        *s = (lerp(x0, x1), lerp(y0, y1), lerp(z0, z1), radius);
    }
    // Drop a sphere completely inside a larger neighbour, as Java does.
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

/// Java's large ore veins in the stone and deepslate of this chunk: where
/// the low-frequency toggle noise is far from zero (positive copper,
/// negative iron) inside that kind's heights, and two ridge noises are both
/// near zero, the vein is its filler with ore through it.
fn paint_ore_veins(seed: u64, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
    let (lo, hi) = (IRON_VEIN.min_y, COPPER_VEIN.max_y);
    if base.y > hi || base.y + CHUNK_SIZE_I <= lo {
        return;
    }
    let toggle = Perlin::new(seed ^ TOGGLE_SALT);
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
    let ridge_a = Perlin::new(seed ^ RIDGE_A_SALT);
    let ridge_b = Perlin::new(seed ^ RIDGE_B_SALT);
    let gap = Perlin::new(seed ^ GAP_SALT);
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
            for x in 0..super::chunk::CHUNK_SIZE {
                let i = index(x, y, z);
                if !matches!(blocks[i], Block::STONE | Block::DEEPSLATE) {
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
/// and tuff at y <= 8 (so tuff below 0).
fn java_target(ore: Block, here: Block, y: i32) -> Option<Block> {
    if is_rock(ore) {
        return matches!(
            here,
            Block::STONE | Block::GRANITE | Block::DIORITE | Block::ANDESITE | Block::TUFF | Block::DEEPSLATE
        )
        .then_some(ore);
    }
    match here {
        Block::STONE | Block::GRANITE | Block::DIORITE | Block::ANDESITE => Some(ore),
        Block::TUFF if y >= 0 => Some(ore),
        Block::DEEPSLATE | Block::TUFF => Some(deepslate_variant(ore)),
        _ => None,
    }
}

/// `OreFeature.place` and `doPlace`'s shape: up to 64 spheres along a
/// random horizontal axis (`size` of them), with the spheres inside a
/// bigger one marked out (radius -1). Shared by generation 7's cube pass
/// and (v1.1 Track 6) generation 8's Java chunk ores, so both draw the same
/// veins.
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

/// Generation 7's ore pass over one chunk.
struct Java<'a> {
    seed: u64,
    blocks: &'a mut [Block; CHUNK_VOLUME],
    base: IVec3,
    /// The carved terrain outside the chunk, for air exposure.
    outside: &'a mut dyn FnMut(IVec3) -> Block,
    tested: FxHashSet<IVec3>,
}

impl Java<'_> {
    fn feature(&mut self, feature: &Feature, cave_at: &impl Fn(i32, i32, i32) -> Biome) {
        let reach = vein_reach(feature.size);
        if !overlaps_chunk(feature.band, reach, self.base.y) {
            return;
        }
        let base = self.base;
        let min_cx = (base.x - reach).div_euclid(JAVA_CELL);
        let max_cx = (base.x + CHUNK_SIZE_I - 1 + reach).div_euclid(JAVA_CELL);
        let min_cz = (base.z - reach).div_euclid(JAVA_CELL);
        let max_cz = (base.z + CHUNK_SIZE_I - 1 + reach).div_euclid(JAVA_CELL);
        for cz in min_cz..=max_cz {
            for cx in min_cx..=max_cx {
                // The same streams as earlier generations: one per Java
                // 16 × 16 chunk and feature, one per try for its shape.
                let mut rng = Rng(hash3(cx, cz, feature.salt as i32, self.seed ^ feature.salt));
                for t in 0..attempts(feature.tries, &mut rng) {
                    let mut vein_rng = Rng(rng.next_u64());
                    let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                    let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                    let Some(y) = sample_world_y(&mut rng, feature.band) else { continue };
                    let misses =
                        |origin: i32, chunk: i32| origin + reach < chunk || origin - reach >= chunk + CHUNK_SIZE_I;
                    if misses(x, base.x) || misses(y, base.y) || misses(z, base.z) {
                        continue;
                    }
                    // `BiomeFilter`: the biome at the origin, cave biomes included.
                    let ok = match feature.salt {
                        COPPER_LARGE => cave_at(x, y, z) == Biome::DripstoneCaves,
                        COPPER_PLAIN => cave_at(x, y, z) != Biome::DripstoneCaves,
                        _ => match feature.where_ {
                            Where::Mountains => cave_at(x, y, z).is_mountain(),
                            Where::Badlands => cave_at(x, y, z).is_badlands(),
                            _ => true,
                        },
                    };
                    if ok {
                        let vein = hash3(cx, cz, t as i32, self.seed ^ feature.salt ^ 0x0E7E_7007);
                        self.vein(&mut vein_rng, IVec3::new(x, y, z), feature, vein);
                    }
                }
            }
        }
    }

    /// `OreFeature.doPlace` in the chunk: the same spheres as
    /// [`place_vein`], each block tried once (Java's `tested` bits), the
    /// first target that matches placed, and air exposure judged against
    /// the blocks round it, across the chunk's border too. The discard roll
    /// is a hash of the block and the vein, so it is the same whichever
    /// chunk paints it.
    fn vein(&mut self, rng: &mut Rng, origin: IVec3, feature: &Feature, vein: u64) {
        let (sphere, n) = vein_spheres(rng, origin, feature.size);
        self.tested.clear();
        let base = self.base;
        let top = base + IVec3::splat(CHUNK_SIZE_I - 1);
        for s in sphere.iter().take(n) {
            let (cx, cy, cz, radius) = *s;
            if radius < 0.0 {
                continue;
            }
            let lo =
                IVec3::new((cx - radius).floor() as i32, (cy - radius).floor() as i32, (cz - radius).floor() as i32)
                    .max(base);
            let hi =
                IVec3::new((cx + radius).floor() as i32, (cy + radius).floor() as i32, (cz + radius).floor() as i32)
                    .min(top);
            for x in lo.x..=hi.x {
                let dx = (f64::from(x) + 0.5 - cx) / radius;
                if dx * dx >= 1.0 {
                    continue;
                }
                for y in lo.y..=hi.y {
                    let dy = (f64::from(y) + 0.5 - cy) / radius;
                    if dx * dx + dy * dy >= 1.0 || !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&y) {
                        continue;
                    }
                    for z in lo.z..=hi.z {
                        let dz = (f64::from(z) + 0.5 - cz) / radius;
                        let p = IVec3::new(x, y, z);
                        if dx * dx + dy * dy + dz * dz < 1.0 && self.tested.insert(p) {
                            self.try_place(feature, p, vein);
                        }
                    }
                }
            }
        }
    }

    /// `AbstractOreFeature.canPlaceOre` for each target in turn.
    fn try_place(&mut self, feature: &Feature, p: IVec3, vein: u64) {
        let l = p - self.base;
        let i = index(l.x as usize, l.y as usize, l.z as usize);
        let Some(placed) = java_target(feature.ore, self.blocks[i], p.y) else { return };
        // `shouldSkipAirCheck`: never for a chance of 1, always for 0.
        let skip_air_check =
            feature.discard <= 0.0 || (feature.discard < 1.0 && hash_f(p.x, p.y, p.z, vein) >= feature.discard);
        if skip_air_check || !self.exposed(p) {
            self.blocks[i] = placed;
        }
    }

    /// `isAdjacentToAir`.
    fn exposed(&mut self, p: IVec3) -> bool {
        const DIRS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
        DIRS.into_iter().any(|d| {
            let q = p + d;
            let l = q - self.base;
            let b = if l.cmpge(IVec3::ZERO).all() && l.cmplt(IVec3::splat(CHUNK_SIZE_I)).all() {
                self.blocks[index(l.x as usize, l.y as usize, l.z as usize)]
            } else {
                (self.outside)(q)
            };
            b == Block::AIR
        })
    }
}

/// v1.1 Track 6 (GEN-02c, generation 8): one Java 16 × 16 chunk's own ore
/// features (`underground_ores`, Java's step 6), for that chunk's cave
/// features (steps 7 and 9) to see, as Java's later features in a chunk
/// see its ores. The veins are the cube pass's ([`Java`]: the same streams,
/// shapes and discard rolls); a cell's ore is worked out when a feature
/// first reads it ([`JavaChunkOres::at`]), from the block there before any
/// ore and whether air touched it then, which is all `OreFeature` reads
/// (ores neither make nor fill air).
pub(crate) struct JavaChunkOres {
    veins: Vec<Vein>,
    /// The veins (indices, in order) reaching each 16-block slab of height.
    slabs: rustc_hash::FxHashMap<i32, Vec<u32>>,
}

/// One placed vein: its feature, live spheres, the box they fill and the
/// hash its discard rolls take.
struct Vein {
    feature: &'static Feature,
    spheres: Vec<(f64, f64, f64, f64)>,
    lo: IVec3,
    hi: IVec3,
    hash: u64,
}

impl JavaChunkOres {
    /// The veins Java chunk (`cx`, `cz`) places, in Java's order
    /// (`JAVA_ORDER`, then each feature's tries), wherever they reach;
    /// `cave_at` is the biome at a block, cave biomes included.
    pub(crate) fn new(seed: u64, cx: i32, cz: i32, cave_at: impl Fn(i32, i32, i32) -> Biome) -> Self {
        let mut veins = Vec::new();
        for &salt in JAVA_ORDER {
            let feature = FEATURES.iter().find(|f| f.salt == salt).expect("every feature in Java's order");
            let mut rng = Rng(hash3(cx, cz, feature.salt as i32, seed ^ feature.salt));
            for t in 0..attempts(feature.tries, &mut rng) {
                let mut vein_rng = Rng(rng.next_u64());
                let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                let Some(y) = sample_world_y(&mut rng, feature.band) else { continue };
                // `BiomeFilter`, as [`Java::feature`].
                let ok = match feature.salt {
                    COPPER_LARGE => cave_at(x, y, z) == Biome::DripstoneCaves,
                    COPPER_PLAIN => cave_at(x, y, z) != Biome::DripstoneCaves,
                    _ => match feature.where_ {
                        Where::Mountains => cave_at(x, y, z).is_mountain(),
                        Where::Badlands => cave_at(x, y, z).is_badlands(),
                        _ => true,
                    },
                };
                if !ok {
                    continue;
                }
                let hash = hash3(cx, cz, t as i32, seed ^ feature.salt ^ 0x0E7E_7007);
                let (sphere, n) = vein_spheres(&mut vein_rng, IVec3::new(x, y, z), feature.size);
                let spheres: Vec<_> = sphere.iter().take(n).copied().filter(|s| s.3 >= 0.0).collect();
                let (mut lo, mut hi) = (IVec3::MAX, IVec3::MIN);
                for &(sx, sy, sz, r) in &spheres {
                    let a = IVec3::new((sx - r).floor() as i32, (sy - r).floor() as i32, (sz - r).floor() as i32);
                    let b = IVec3::new((sx + r).floor() as i32, (sy + r).floor() as i32, (sz + r).floor() as i32);
                    (lo, hi) = (lo.min(a), hi.max(b));
                }
                if !spheres.is_empty() {
                    veins.push(Vein { feature, spheres, lo, hi, hash });
                }
            }
        }
        let mut slabs: rustc_hash::FxHashMap<i32, Vec<u32>> = rustc_hash::FxHashMap::default();
        for (i, v) in veins.iter().enumerate() {
            for slab in (v.lo.y >> 4)..=(v.hi.y >> 4) {
                slabs.entry(slab).or_default().push(i as u32);
            }
        }
        Self { veins, slabs }
    }

    /// The veins whose box holds `p`, in Java's order.
    fn at_cell(&self, p: IVec3) -> impl Iterator<Item = &Vein> + '_ {
        self.slabs
            .get(&(p.y >> 4))
            .into_iter()
            .flatten()
            .map(|&i| &self.veins[i as usize])
            .filter(move |v| p.cmpge(v.lo).all() && p.cmple(v.hi).all())
    }

    /// The block at `p` once this chunk's veins have run over `here`, the
    /// block there before any ore: each vein that reaches `p` tries it once
    /// (`doPlace`'s `tested` bits), placing its first matching target,
    /// unless the discard roll asks for the air check and `air_beside`
    /// (any neighbour air before the ores) says it is exposed.
    pub(crate) fn at(&self, p: IVec3, here: Block, mut air_beside: impl FnMut() -> bool) -> Block {
        if !(WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y) {
            return here;
        }
        let mut block = here;
        let mut exposed = None;
        for v in self.at_cell(p) {
            if !v.reaches(p) {
                continue;
            }
            let f = v.feature;
            let Some(placed) = java_target(f.ore, block, p.y) else { continue };
            let skip_air_check = f.discard <= 0.0 || (f.discard < 1.0 && hash_f(p.x, p.y, p.z, v.hash) >= f.discard);
            if skip_air_check || !*exposed.get_or_insert_with(&mut air_beside) {
                block = placed;
            }
        }
        block
    }

    /// Whether any vein of this chunk reaches `p`.
    pub(crate) fn reaches(&self, p: IVec3) -> bool {
        self.at_cell(p).any(|v| v.reaches(p))
    }
}

impl Vein {
    /// [`Java::vein`]'s test of a cell against the spheres.
    fn reaches(&self, p: IVec3) -> bool {
        self.spheres.iter().any(|&(cx, cy, cz, radius)| {
            let in_box = |v: i32, c: f64| (c - radius).floor() as i32 <= v && v <= (c + radius).floor() as i32;
            if !(in_box(p.x, cx) && in_box(p.y, cy) && in_box(p.z, cz)) {
                return false;
            }
            let dx = (f64::from(p.x) + 0.5 - cx) / radius;
            let dy = (f64::from(p.y) + 0.5 - cy) / radius;
            let dz = (f64::from(p.z) + 0.5 - cz) / radius;
            dx * dx < 1.0 && dx * dx + dy * dy < 1.0 && dx * dx + dy * dy + dz * dz < 1.0
        })
    }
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
            assert_eq!(java_target(INFESTED_STONE, host, 40), Some(INFESTED_STONE), "{host:?}");
        }
        assert_eq!(java_target(INFESTED_STONE, Block::TUFF, 0), Some(INFESTED_STONE));
        assert_eq!(java_target(INFESTED_STONE, Block::TUFF, -1), Some(INFESTED_DEEPSLATE));
        assert_eq!(java_target(INFESTED_STONE, Block::DEEPSLATE, -30), Some(INFESTED_DEEPSLATE));
        assert_eq!(java_target(INFESTED_STONE, Block::DIRT, 40), None);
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

    #[test]
    fn veins_match_across_overlapping_chunk_bases() {
        // Painting is a pure function of world position: two bases that
        // overlap by half a chunk must paint the shared half identically,
        // even when one of them skips veins the other places.
        for generation in [Generation::V1, Generation::V2] {
            let paint_at = |base: IVec3| {
                let mut blocks = Box::new([Block::STONE; CHUNK_VOLUME]);
                paint(11, generation, &mut blocks, base, |_, _| Biome::Plains, |_, _, _| Biome::Plains, None);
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
                    paint(5, generation, &mut blocks, base, |_, _| Biome::Plains, |_, _, _| cave, None);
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
                    paint(21, Generation::V2, &mut blocks, base, |_, _| Biome::Plains, |_, _, _| Biome::Plains, None);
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
}
