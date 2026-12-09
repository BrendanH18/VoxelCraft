//! Generation 11 ice caves (v1.9 Track 5, Java 26.4 `ice_caves`), a child
//! module of `terrain` so it shares the generator's columns.
//!
//! `material_rule/overworld/underground` runs `overworld/ice_cave_bands`
//! in the biome, ahead of the deepslate gradient, and
//! `biome_surface/ice_caves` runs the same bands before stone: every stone
//! or deepslate block of the biome turns to calcite or packed ice where the
//! 3D `ice_cave_gradient` noise (first octave -4, amplitudes 1, 0, 1) lies
//! in a band, first match wins, and keeps its block elsewhere:
//!
//! | noise           | block      |
//! | --------------- | ---------- |
//! | -0.6 to -0.5    | calcite    |
//! | -0.5 to 0.2     | packed ice |
//! | 0.2 to 0.3      | calcite    |
//! | 0.3 to 0.5      | packed ice |
//! | 0.5 to 0.7      | calcite    |
//!
//! The thresholds are Java's floats widened to doubles, as the jar's JSON
//! holds them, and both ends count (`NoiseThresholdConditionSource`).
//! Under FE-01 the noise's permutations are VoxelCraft's, from the seed;
//! its octaves, amplitudes and normalisation are Java's `NormalNoise`. The
//! biome's features (`java_placed`) and ores (`ore`) grow from these
//! bands.

use glam::IVec3;

use super::{Biome, Block, CHUNK_SIZE, CHUNK_VOLUME, ChunkColumns, Generator, index};
use crate::world::gadgets::PACKED_ICE;

/// `ice_cave_gradient`'s seed salt.
pub(super) const NOISE_SALT: u64 = 0x0B1C_ECA7_E011;

/// `ice_cave_bands`: the block and its noise range (both ends included),
/// first match wins.
pub(crate) const BANDS: [(Block, f64, f64); 5] = [
    (Block::CALCITE, -0.6000000238418579, -0.5),
    (PACKED_ICE, -0.5, 0.20000000298023224),
    (Block::CALCITE, 0.20000000298023224, 0.30000001192092896),
    (PACKED_ICE, 0.30000001192092896, 0.5),
    (Block::CALCITE, 0.5, 0.699999988079071),
];

/// The `ice_cave_gradient` noise: first octave -4, amplitudes 1, 0, 1.
pub(super) fn gradient(seed: u64) -> crate::world::nether_biome::NormalNoise {
    crate::world::nether_biome::NormalNoise::new(seed ^ NOISE_SALT, -4, &[1.0, 0.0, 1.0])
}

/// The band block for a noise value, if any.
pub(crate) fn band_of(n: f64) -> Option<Block> {
    BANDS.iter().find(|&&(_, lo, hi)| n >= lo && n <= hi).map(|&(b, _, _)| b)
}

impl Generator {
    /// Whether the cell at height `y` of column `(x, z)` of this chunk lies
    /// in the ice caves.
    fn ice_cell(&self, columns: &ChunkColumns, x: usize, y: i32, z: usize) -> bool {
        let c = columns.at(x, z);
        crate::world::deep_dark::cave_biome(self.generation, &c.climate, c.height, y) == Some(Biome::IceCaves)
    }

    /// Whether any column of this chunk can hold ice caves (the climate
    /// test alone, before depths).
    fn any_ice_column(&self, columns: &ChunkColumns) -> bool {
        (0..CHUNK_SIZE).any(|z| (0..CHUNK_SIZE).any(|x| crate::world::biome::ice_cave(&columns.at(x, z).climate, 40)))
    }

    /// `ice_cave_bands`: calcite and packed ice strata in the biome's stone
    /// and deepslate. Generation 11 only.
    pub(super) fn ice_cave_bands(&self, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3, columns: &ChunkColumns) {
        if self.generation < super::Generation::V11 || !self.any_ice_column(columns) {
            return;
        }
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                for y in 0..CHUNK_SIZE {
                    let i = index(x, y, z);
                    if !matches!(blocks[i], Block::STONE | Block::DEEPSLATE) {
                        continue;
                    }
                    let wy = base.y + y as i32;
                    if !self.ice_cell(columns, x, wy, z) {
                        continue;
                    }
                    if let Some(band) = self.ice_band_at(base + IVec3::new(x as i32, y as i32, z as i32)) {
                        blocks[i] = band;
                    }
                }
            }
        }
    }

    /// The band the `ice_cave_gradient` noise gives at block `p` (3D), if any.
    pub(super) fn ice_band_at(&self, p: IVec3) -> Option<Block> {
        band_of(self.ice_cave_gradient.sample(f64::from(p.x), f64::from(p.y), f64::from(p.z)))
    }

    /// [`Generator::ice_cave_bands`] at one block of stone or deepslate in
    /// column `col`: what the biome's features see of the strata.
    pub(super) fn ice_band(&self, col: &super::Column, p: IVec3) -> Option<Block> {
        if self.generation < super::Generation::V11
            || crate::world::deep_dark::cave_biome(self.generation, &col.climate, col.height, p.y)
                != Some(Biome::IceCaves)
        {
            return None;
        }
        self.ice_band_at(p)
    }
}

#[cfg(test)]
mod tests {
    use glam::{IVec2, IVec3};

    use super::super::{CHUNK_SIZE_I, Dimension, Generation, Generator};
    use super::*;

    fn fixture() -> serde_json::Value {
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4/ice_caves.json")).unwrap()
    }

    /// The bands, their order and the noise's octaves are Java 26.4's.
    #[test]
    fn bands_and_noise_match_java() {
        let f = fixture();
        let java = f["ice_cave_bands"].as_array().unwrap();
        assert_eq!(java.len(), BANDS.len());
        for (j, &(block, lo, hi)) in java.iter().zip(&BANDS) {
            let name = j["block"].as_str().unwrap();
            assert_eq!(Some(block), crate::java_registry::block(name, ""), "{name}");
            assert_eq!(j["min"].as_f64().unwrap(), lo, "{name}");
            assert_eq!(j["max"].as_f64().unwrap(), hi, "{name}");
            assert_eq!(j["noise"], "ice_cave_gradient");
        }
        let noise = &f["noise"]["ice_cave_gradient"];
        assert_eq!(noise["base_octave"], -4);
        assert_eq!(noise["amplitude_modifiers"], serde_json::json!([1.0, 0.0, 1.0]));
        assert_eq!(f["biome_surface"]["sequence"][0], "overworld/ice_cave_bands");
        assert_eq!(f["biome_surface"]["sequence"][1]["result_state"], "stone");
        // First match wins, and both ends count.
        assert_eq!(band_of(-0.5), Some(Block::CALCITE));
        assert_eq!(band_of(0.2), Some(PACKED_ICE));
        assert_eq!(band_of(0.5), Some(PACKED_ICE));
        assert_eq!(band_of(0.7), None);
        assert_eq!(band_of(-0.61), None);
        assert_eq!(band_of(0.0), Some(PACKED_ICE));
    }

    /// The biome's climate is Java 26.4's `biome_parameters` box (depth
    /// 0.2 to 0.9: twenty blocks down here, as the other cave biomes).
    #[test]
    fn placement_follows_javas_parameters() {
        let f = fixture();
        let p = &f["biome_parameters"]["ice_caves"];
        let range = |k: &str| (p[k][0].as_f64().unwrap() as f32, p[k][1].as_f64().unwrap() as f32);
        let mid = |k: &str| {
            let (a, b) = range(k);
            (a + b) / 2.0
        };
        let c = crate::world::biome::Climate {
            temperature: mid("temperature"),
            humidity: mid("humidity"),
            continentalness: mid("continentalness"),
            erosion: mid("erosion"),
            weirdness: mid("weirdness"),
        };
        assert!(crate::world::biome::ice_cave(&c, 40));
        assert!(!crate::world::biome::ice_cave(&c, 19), "depth 0.2 starts twenty blocks down");
        for (k, outside) in [
            ("temperature", range("temperature").1 + 0.01),
            ("humidity", range("humidity").1 + 0.01),
            ("continentalness", range("continentalness").1 + 0.01),
            ("weirdness", range("weirdness").0 - 0.01),
        ] {
            let mut d = c;
            match k {
                "temperature" => d.temperature = outside,
                "humidity" => d.humidity = outside,
                "continentalness" => d.continentalness = outside,
                _ => d.weirdness = outside,
            }
            assert!(!crate::world::biome::ice_cave(&d, 40), "{k} {outside}");
        }
        // Only generation 11 has them.
        assert_eq!(crate::world::biome::cave_for(&c, 40, Generation::V11), Some(Biome::IceCaves));
        assert_ne!(crate::world::biome::cave_for(&c, 40, Generation::V10), Some(Biome::IceCaves));
    }

    /// A generation 11 world has ice caves, their stone in Java's bands;
    /// a generation 10 world of the same seed has none at that spot.
    #[test]
    fn generation_11_ice_caves_carry_the_bands() {
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V11);
        let at = g.nearest_biome(IVec2::ZERO, Biome::IceCaves, 12_000).expect("an ice cave within 12,000 blocks");
        let old = Generator::with_generation(42, Dimension::Overworld, Generation::V10);
        assert!(old.nearest_biome(IVec2::ZERO, Biome::IceCaves, 12_000).is_none());
        assert_ne!(old.biome_at(at), Biome::IceCaves);
        let chunk = at.div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let (mut ice, mut calcite, mut stone, mut checked) = (0, 0, 0, 0);
        for dy in -1..=1 {
            let c = chunk + IVec3::new(0, dy, 0);
            let data = g.generate(c);
            for i in 0..CHUNK_VOLUME {
                let (x, y, z) = (i % CHUNK_SIZE, i / (CHUNK_SIZE * CHUNK_SIZE), (i / CHUNK_SIZE) % CHUNK_SIZE);
                let p = c * CHUNK_SIZE_I + IVec3::new(x as i32, y as i32, z as i32);
                if g.biome_at(p) != Biome::IceCaves {
                    continue;
                }
                let b = data.get(x, y, z);
                checked += 1;
                if b == PACKED_ICE {
                    ice += 1;
                    assert_eq!(g.ice_band_at(p), Some(PACKED_ICE), "{p}");
                } else if b == Block::CALCITE {
                    calcite += 1;
                } else if matches!(b, Block::STONE | Block::DEEPSLATE) {
                    stone += 1;
                    // Stone left in the biome lies outside every band
                    // (features and ores may set stone over a band too).
                }
            }
        }
        assert!(checked > 0 && ice > 0, "{checked} ice-cave cells, {ice} packed ice");
        println!("{checked} ice-cave cells: {ice} packed ice, {calcite} calcite, {stone} stone or deepslate");
    }
    /// The bands a chunk paints agree with what a feature reads at the same
    /// block ([`Generator::ice_band`], from the column alone), on both
    /// sides of a chunk border, at negative coordinates: an ice cave west
    /// and north of the origin on seed 12345.
    #[test]
    fn bands_agree_across_chunk_borders_at_negative_coordinates() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V11);
        let at = [IVec2::new(-3000, -3000), IVec2::new(-8000, -2000), IVec2::new(-2000, -8000)]
            .into_iter()
            .filter_map(|o| g.nearest_biome(o, Biome::IceCaves, 6000))
            .find(|p| p.x < 0 && p.z < 0)
            .expect("an ice cave at negative x and z");
        let chunk = at.div_euclid(IVec3::splat(CHUNK_SIZE_I));
        let (mut banded, mut cells) = (0, 0);
        // The chunk holding it and its western neighbour, across x's border.
        for c in [chunk, chunk - IVec3::X] {
            let base = c * CHUNK_SIZE_I;
            let columns = g.terrain_columns(IVec2::new(c.x, c.z));
            let mut blocks = [Block::STONE; CHUNK_VOLUME];
            g.ice_cave_bands(&mut blocks, base, &columns);
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    let col = g.terrain_column(base.x + x as i32, base.z + z as i32);
                    for y in 0..CHUNK_SIZE {
                        let p = base + IVec3::new(x as i32, y as i32, z as i32);
                        let painted = blocks[index(x, y, z)];
                        let read = g.ice_band(&col, p).unwrap_or(Block::STONE);
                        assert_eq!(painted, read, "{p}");
                        cells += 1;
                        banded += usize::from(painted != Block::STONE);
                    }
                }
            }
        }
        assert!(banded > 0, "{banded} of {cells} cells banded near {at}");
    }

    /// Prints a capture pose for the v1.9 record (run with `--ignored
    /// --nocapture`): a cave-air cell in seed 42's ice caves, round the
    /// column deepest inside their climate box within 16,000 blocks, that
    /// looks along a horizontal axis across the most open air at the most
    /// icicles, ice crystals and brittle ice (then packed ice, calcite and
    /// snow), with no moss, as `x,y,z,yaw,pitch` for `--pose` (yaw 0
    /// faces east, 90 south, 180 west and 270 north).
    #[test]
    #[ignore]
    fn print_ice_cave_capture_pose() {
        use crate::world::ice_blocks;
        let g = Generator::with_generation(42, Dimension::Overworld, Generation::V11);
        // The nearest ice caves can be a thin edge of the climate box,
        // where few features land; this column has room round it.
        let mut deepest = (f32::MIN, IVec2::ZERO);
        for z in (-16_000..16_000).step_by(32) {
            for x in (-16_000..16_000).step_by(32) {
                let c = g.climate.sample(x, z);
                let margin = [
                    c.temperature + 1.0,
                    -0.8 - c.temperature,
                    0.7 - c.humidity,
                    c.continentalness + 1.05,
                    -0.19 - c.continentalness,
                    c.weirdness - 0.5,
                    1.1 - c.weirdness,
                ]
                .into_iter()
                .fold(f32::MAX, f32::min);
                if margin > deepest.0 {
                    deepest = (margin, IVec2::new(x, z));
                }
            }
        }
        let column = deepest.1;
        let height = g.column(column.x, column.y).height;
        let at = IVec3::new(column.x, height - 48, column.y);
        let mut chunks = std::collections::HashMap::new();
        let mut block = |p: IVec3| {
            let c = p.div_euclid(IVec3::splat(CHUNK_SIZE_I));
            let l = p - c * CHUNK_SIZE_I;
            chunks.entry(c).or_insert_with(|| g.generate(c)).get(l.x as usize, l.y as usize, l.z as usize)
        };
        let icy = |b: Block| b == PACKED_ICE || b == Block::CALCITE || b == Block::SNOW || ice_blocks::owns(b.0);
        let feature = |b: Block| ice_blocks::owns(b.0);
        let dirs = [(90, IVec3::Z), (180, IVec3::NEG_X), (270, IVec3::NEG_Z), (0, IVec3::X)];
        let mut best: Option<(usize, IVec3, i32)> = None;
        for dy in -40..=24 {
            for dz in (-48..=48).step_by(4) {
                for dx in (-48..=48).step_by(4) {
                    let p = at + IVec3::new(dx, dy, dz);
                    if block(p) != Block::AIR || block(p + IVec3::Y) != Block::AIR || g.biome_at(p) != Biome::IceCaves {
                        continue;
                    }
                    for (yaw, d) in dirs {
                        // A 13 wide, 9 high, 12 deep box in front of the camera.
                        let (mut score, mut moss) = (0, false);
                        for n in 2..=13 {
                            for u in -6..=6 {
                                for v in -4..=4 {
                                    let q = p + d * n + IVec3::new(d.z * u, v, d.x * u);
                                    let b = block(q);
                                    moss |= b == crate::world::overworld_blocks::MOSS_BLOCK;
                                    // Open air to see across, icicles and
                                    // crystals in it, ice round it.
                                    score += usize::from(b == Block::AIR)
                                        + usize::from(icy(b))
                                        + 40 * usize::from(feature(b));
                                }
                            }
                        }
                        if !moss && best.is_none_or(|b| score > b.0) {
                            best = Some((score, p, yaw));
                        }
                    }
                }
            }
        }
        let (score, p, yaw) = best.expect("a view of the ice caves");
        let (x, y, z) = (f64::from(p.x) + 0.5, f64::from(p.y) + 0.6, f64::from(p.z) + 0.5);
        println!("ICE CAVE at {at}; pose {x},{y},{z},{yaw},0 (score {score})");
    }
}
