//! The Overworld's climate noise and terrain shape.
//!
//! Five 2D noise fields stand in for Java 1.18's climate parameters
//! (temperature, humidity, continentalness, erosion, weirdness), scaled so
//! their values spread over Java's `-1..1` bands the way the vanilla
//! noise does. The surface height comes from the same parameters, like
//! Java's terrain splines: continentalness lifts land out of the ocean,
//! low erosion and high peaks-and-valleys raise mountains, mid erosion
//! makes plateaus, valleys sink toward rivers and high erosion flattens
//! swamps. Heights are Java's: sea level 63, peaks above 200.
//!
//! Generation 2 worlds keep that height as the base of a 3D density field:
//! [`ClimateNoise::relief`] says how far 3D noise ([`ClimateNoise::relief_noise`])
//! may move the surface up or down, from the same parameters (see
//! `terrain::density`).

use glam::Vec4;

use super::biome::Climate;
use super::noise::Perlin;

pub(super) mod amplified;

pub const SEA_LEVEL: i32 = 63;

/// How the noise of an Overworld is made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Default,
    /// v1.14 Track 15, Java's `large_biomes` noise settings: temperature,
    /// humidity, continentalness and erosion are noises of their own, two
    /// octaves lower (`NoiseRouterData`, `..._large`). Weirdness, and so the
    /// rivers and ridges, stays as wide as ever.
    LargeBiomes,
    /// v1.14 Track 15, Java's `amplified` noise settings ([`amplified`]).
    Amplified,
}

/// How many blocks wide the climate's fields are.
struct Widths {
    temperature: f32,
    humidity: f32,
    continental: f32,
    erosion: f32,
}

pub struct ClimateNoise {
    widths: Widths,
    /// An Amplified world's 3D noise.
    amplified: Option<amplified::Blended>,
    temperature: Perlin,
    humidity: Perlin,
    continental: Perlin,
    erosion: Perlin,
    weirdness: Perlin,
    /// Warps sample positions a little so bands don't follow the lattice.
    shift: Perlin,
    detail: Perlin,
    jagged: Perlin,
    /// Generation 2's 3D relief noise: broad lobes and finer ledges.
    relief_broad: Perlin,
    relief_fine: Perlin,
}

/// GLSL's `smoothstep`. World generation depends on its exact bits, and on
/// [`lerp`]'s.
#[inline]
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `x` to `x + 3` as lanes.
fn four(x: i32) -> Vec4 {
    Vec4::from_array(std::array::from_fn(|i| (x + i as i32) as f32))
}

/// Piecewise-linear interpolation through `(x, y)` points sorted by x.
fn spline(points: &[(f32, f32)], x: f32) -> f32 {
    if x <= points[0].0 {
        return points[0].1;
    }
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        if x <= x1 {
            return lerp(y0, y1, (x - x0) / (x1 - x0));
        }
    }
    points[points.len() - 1].1
}

/// Ocean floors and coast heights by continentalness (Java's offset spline).
const CONTINENT: [(f32, f32); 10] = [
    (-1.2, 68.0),
    (-1.05, 64.0),
    (-1.0, 34.0),
    (-0.51, 32.0),
    (-0.44, 44.0),
    (-0.22, 49.0),
    (-0.13, 60.0),
    (-0.08, 65.0),
    (0.3, 70.0),
    (1.0, 78.0),
];

impl ClimateNoise {
    pub fn new(seed: u64) -> Self {
        Self::shaped(seed, Shape::Default)
    }

    pub fn shaped(seed: u64, shape: Shape) -> Self {
        let p = |salt: u64| Perlin::new(seed ^ salt.wrapping_mul(0x2545_F491_4F6C_DD1D));
        let large = shape == Shape::LargeBiomes;
        let width = if large { 4.0 } else { 1.0 };
        let field = |salt: u64| p(if large { salt + 50 } else { salt });
        Self {
            widths: Widths {
                temperature: 2200.0 * width,
                humidity: 1150.0 * width,
                continental: 1500.0 * width,
                erosion: 1150.0 * width,
            },
            amplified: (shape == Shape::Amplified).then(|| amplified::Blended::new(p)),
            temperature: field(21),
            humidity: field(22),
            continental: field(23),
            erosion: field(24),
            weirdness: p(25),
            shift: p(26),
            detail: p(27),
            jagged: p(28),
            relief_broad: p(61),
            relief_fine: p(62),
        }
    }

    /// The climate of column `(x, z)`.
    pub fn sample(&self, x: i32, z: i32) -> Climate {
        let (fx, fz) = (x as f32, z as f32);
        // Java shifts climate samples by up to four blocks.
        let sx = fx + self.shift.noise2(fx / 64.0, fz / 64.0) * 6.0;
        let sz = fz + self.shift.noise2(fz / 64.0 + 37.0, fx / 64.0 - 11.0) * 6.0;
        let w = &self.widths;
        Climate {
            temperature: self.temperature.fbm2(sx / w.temperature, sz / w.temperature, 3) * 2.6,
            humidity: self.humidity.fbm2(sx / w.humidity, sz / w.humidity, 3) * 2.45,
            continentalness: self.continental.fbm2(sx / w.continental, sz / w.continental, 6) * 3.0 + 0.05,
            erosion: self.erosion.fbm2(sx / w.erosion, sz / w.erosion, 4) * 2.9,
            weirdness: self.weirdness.fbm2(sx / 760.0, sz / 760.0, 4) * 2.7,
        }
    }

    /// [`ClimateNoise::sample`] of the columns `x` to `x + 3`.
    pub fn sample4(&self, x: i32, z: i32) -> [Climate; 4] {
        let (fx, fz) = (four(x), Vec4::splat(z as f32));
        let sx = fx + self.shift.noise2x4(fx / 64.0, fz / 64.0) * 6.0;
        let sz = fz + self.shift.noise2x4(fz / 64.0 + Vec4::splat(37.0), fx / 64.0 - Vec4::splat(11.0)) * 6.0;
        let field = |noise: &Perlin, size: f32, octaves: u32| noise.fbm2x4(sx / size, sz / size, octaves);
        let w = &self.widths;
        let temperature = field(&self.temperature, w.temperature, 3) * 2.6;
        let humidity = field(&self.humidity, w.humidity, 3) * 2.45;
        let continentalness = field(&self.continental, w.continental, 6) * 3.0 + Vec4::splat(0.05);
        let erosion = field(&self.erosion, w.erosion, 4) * 2.9;
        let weirdness = field(&self.weirdness, 760.0, 4) * 2.7;
        std::array::from_fn(|i| Climate {
            temperature: temperature[i],
            humidity: humidity[i],
            continentalness: continentalness[i],
            erosion: erosion[i],
            weirdness: weirdness[i],
        })
    }

    /// Surface height of a column with climate `c` (before biome rules).
    pub fn height(&self, c: &Climate, x: i32, z: i32) -> f32 {
        let (fx, fz) = (x as f32, z as f32);
        let detail = self.detail.fbm2(fx / 48.0, fz / 48.0, 3);
        self.within(Self::shape(c, detail, || self.jagged.fbm2(fx / 22.0, fz / 22.0, 3)))
    }

    /// [`ClimateNoise::height`] of the columns `x` to `x + 3`.
    pub fn height4(&self, c: &[Climate; 4], x: i32, z: i32) -> [f32; 4] {
        let (fx, fz) = (four(x), Vec4::splat(z as f32));
        let detail = self.detail.fbm2x4(fx / 48.0, fz / 48.0, 3);
        let jagged = std::cell::LazyCell::new(|| self.jagged.fbm2x4(fx / 22.0, fz / 22.0, 3));
        std::array::from_fn(|i| self.within(Self::shape(&c[i], detail[i], || jagged[i])))
    }

    /// A height as this world has it, inside the heights the land may have.
    #[inline]
    fn within(&self, h: f32) -> f32 {
        if self.amplified.is_some() { amplified::height(h) } else { h.clamp(-50.0, 300.0) }
    }

    /// Whether the land is an Amplified world's ([`amplified`]).
    pub fn is_amplified(&self) -> bool {
        self.amplified.is_some()
    }

    /// The height a climate gives, from the column's `detail` noise and, on
    /// mountains alone, its `jagged` one.
    fn shape(c: &Climate, detail: f32, jagged: impl FnOnce() -> f32) -> f32 {
        let cont = c.continentalness;
        let e = c.erosion;
        let pv = c.peaks_valleys();
        let mut h = spline(&CONTINENT, cont);
        // How much the column belongs to the land, and how far inland.
        let land = smoothstep(-0.2, -0.1, cont);
        let inland = smoothstep(-0.11, 0.55, cont);
        // Low erosion is rugged; high erosion is flat.
        let rugged = 1.0 - smoothstep(-0.78, 0.45, e);
        // Hills and valleys follow peaks-and-valleys.
        let hills = pv * (3.0 + 24.0 * rugged) * (0.45 + 0.55 * inland);
        // Mountains: high peaks-and-valleys on rugged ground inland.
        let peak = (smoothstep(-0.2, 1.0, pv)).powf(1.7);
        let mountain = if peak > 0.0 { peak * rugged.powf(1.4) * (0.55 + 0.45 * inland) } else { 0.0 };
        let jagged = if mountain > 0.0 {
            let jag = (1.0 - jagged().abs() * 2.2).max(0.0);
            mountain * (0.4 + 0.6 * smoothstep(0.0, -0.4, c.weirdness)) * jag * 26.0
        } else {
            0.0
        };
        // Plateaus: mid erosion far enough inland, flat on top.
        let plateau_band = smoothstep(-0.5, -0.375, e) * (1.0 - smoothstep(-0.2225, -0.05, e));
        let plateau = plateau_band * smoothstep(0.0, 0.3, cont) * (1.0 - mountain);
        h += land * (hills * (1.0 - plateau * 0.6) + mountain * 160.0 + jagged + plateau * (32.0 + 22.0 * inland));
        // Windswept ground (erosion 0.45..0.55) is broken and lumpy.
        let shatter = smoothstep(0.38, 0.45, e) * (1.0 - smoothstep(0.55, 0.62, e)) * smoothstep(-0.3, 0.3, pv);
        h += land * shatter * (detail.abs() * 34.0 + 6.0) * (0.4 + 0.6 * inland);
        h += detail * (2.0 + 4.0 * rugged) * land;
        // Rivers: valleys cut down to just under the sea, except through
        // rugged mountain ground away from the coast.
        let valley = smoothstep(-0.55, -0.95, pv);
        let carves = smoothstep(-0.45, -0.375, e).max(1.0 - smoothstep(0.0, 0.05, cont));
        let river = valley * carves * land * (1.0 - smoothstep(0.5, 0.56, e));
        if river > 0.0 {
            let bed = SEA_LEVEL as f32 - 2.0 - 3.0 * smoothstep(-0.9, -1.0, pv);
            h = lerp(h, bed.min(h), river);
        }
        // Swamps: very high erosion inland flattens to just about sea level.
        let swampy = smoothstep(0.5, 0.6, e) * land * (1.0 - mountain);
        if swampy > 0.0 {
            h = lerp(h, SEA_LEVEL as f32 - 0.2 + detail * 1.6, swampy);
        }
        h
    }

    /// Generation 2: how many blocks the 3D relief noise may move the
    /// surface of a column with climate `c` and base height `h` (from
    /// [`ClimateNoise::height`]). Rugged inland ground, mountains and
    /// windswept hills get tens of blocks, enough for overhangs and arches;
    /// oceans, plains, swamps, rivers and the ground near sea level stay
    /// within a block or two of the base, so shores and rivers keep their
    /// levels. An Amplified world's is [`amplified::reach`].
    pub fn relief(&self, c: &Climate, h: f32) -> f32 {
        if self.amplified.is_some() {
            return amplified::reach(c);
        }
        let cont = c.continentalness;
        let e = c.erosion;
        let pv = c.peaks_valleys();
        let land = smoothstep(-0.2, -0.1, cont);
        let inland = smoothstep(-0.11, 0.55, cont);
        let rugged = 1.0 - smoothstep(-0.78, 0.45, e);
        let peak = smoothstep(-0.2, 1.0, pv).powf(1.7);
        let mountain = peak * rugged.powf(1.4) * (0.55 + 0.45 * inland);
        let shatter = smoothstep(0.38, 0.45, e) * (1.0 - smoothstep(0.55, 0.62, e)) * smoothstep(-0.3, 0.3, pv);
        let plateau_band = smoothstep(-0.5, -0.375, e) * (1.0 - smoothstep(-0.2225, -0.05, e));
        let plateau = plateau_band * smoothstep(0.0, 0.3, cont) * (1.0 - mountain);
        let valley = smoothstep(-0.55, -0.95, pv);
        let carves = smoothstep(-0.45, -0.375, e).max(1.0 - smoothstep(0.0, 0.05, cont));
        let river = valley * carves * land * (1.0 - smoothstep(0.5, 0.56, e));
        let swampy = smoothstep(0.5, 0.6, e) * land * (1.0 - mountain);
        // Rivers, swamps and the ground just above the sea stay calm.
        let calm = (1.0 - river.max(swampy)) * smoothstep(SEA_LEVEL as f32 - 1.0, SEA_LEVEL as f32 + 9.0, h);
        let rough = 1.5 + 10.0 * rugged * inland + 42.0 * mountain + 20.0 * shatter + 6.0 * plateau;
        1.0 + land * calm * rough
    }

    /// Generation 2's relief noise at a block, in `[-1, 1]`.
    pub fn relief_noise(&self, x: f32, y: f32, z: f32) -> f32 {
        if let Some(blended) = &self.amplified {
            return blended.sample(x, y, z);
        }
        let broad = self.relief_broad.noise3(x / 64.0, y / 30.0, z / 64.0);
        let fine = self.relief_fine.noise3(x / 24.0, y / 13.0, z / 24.0);
        ((broad + 0.55 * fine) * 1.3).clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::biome::{self, Biome};
    use super::*;

    #[test]
    fn four_columns_at_once_match_one_at_a_time() {
        for shape in [Shape::Default, Shape::LargeBiomes, Shape::Amplified] {
            let n = ClimateNoise::shaped(42, shape);
            for i in 0..3000 {
                let (x, z) = (i * 97 - 150_000, 80_000 - i * 61);
                let climates = n.sample4(x, z);
                let heights = n.height4(&climates, x, z);
                for k in 0..4 {
                    let c = n.sample(x + k as i32, z);
                    let h = n.height(&c, x + k as i32, z);
                    assert_eq!(climates[k], c, "{shape:?} {x}+{k}, {z}");
                    assert_eq!(heights[k].to_bits(), h.to_bits(), "{shape:?} {x}+{k}, {z}");
                }
            }
        }
    }

    /// v1.14 Track 15: in Java's `large_biomes` settings four noises are four
    /// times as wide (first octaves two lower: temperature -12, vegetation -9,
    /// continentalness and erosion -11), and weirdness is the Default
    /// world's. How wide a noise is shows in how often it changes sign.
    #[test]
    fn large_biomes_are_four_times_as_wide() {
        let (default, large) = (ClimateNoise::new(7), ClimateNoise::shaped(7, Shape::LargeBiomes));
        type Field = fn(&Climate) -> f32;
        let fields: [(&str, Field); 4] = [
            ("temperature", |c| c.temperature),
            ("humidity", |c| c.humidity),
            ("continentalness", |c| c.continentalness - 0.05),
            ("erosion", |c| c.erosion),
        ];
        let changes = |n: &ClimateNoise, f: Field| {
            let mut changes = 0;
            for line in 0..60 {
                let mut last = f(&n.sample(-200_000, line * 7919));
                for x in (-200_000..200_000).step_by(100) {
                    let v = f(&n.sample(x, line * 7919));
                    changes += (v > 0.0 && last < 0.0 || v < 0.0 && last > 0.0) as i32;
                    last = v;
                }
            }
            changes as f32
        };
        for (name, f) in fields {
            let ratio = changes(&default, f) / changes(&large, f);
            assert!((3.4..4.6).contains(&ratio), "{name}: {ratio} times as wide");
        }
        for i in 0..500 {
            let (x, z) = (i * 613 - 90_000, i * -271);
            assert_eq!(default.sample(x, z).weirdness, large.sample(x, z).weirdness, "{x}, {z}");
        }
    }

    /// Spot check that the climate spread gives Java-like proportions:
    /// some ocean, mostly land, a mix of every temperature.
    #[test]
    fn climate_bands_have_javas_proportions() {
        let n = ClimateNoise::new(99);
        let mut ocean = 0;
        let mut cold = 0;
        let mut hot = 0;
        let mut total = 0;
        for i in -80..80 {
            for j in -80..80 {
                let c = n.sample(i * 97, j * 97);
                total += 1;
                ocean += (c.continentalness < -0.19) as i32;
                cold += (c.temperature < -0.45) as i32;
                hot += (c.temperature > 0.55) as i32;
            }
        }
        let share = |v: i32| v as f32 / total as f32;
        assert!((0.2..0.5).contains(&share(ocean)), "ocean {}", share(ocean));
        assert!((0.05..0.3).contains(&share(cold)), "cold {}", share(cold));
        assert!((0.05..0.3).contains(&share(hot)), "hot {}", share(hot));
    }

    /// Prints percentiles of every parameter and the biome mix (run with
    /// `--ignored --nocapture` when tuning).
    #[test]
    #[ignore]
    fn print_distributions() {
        let n = ClimateNoise::new(12345);
        let mut v: [Vec<f32>; 6] = Default::default();
        let mut counts = std::collections::HashMap::new();
        for i in -150..150 {
            for j in -150..150 {
                let (x, z) = (i * 61, j * 61);
                let c = n.sample(x, z);
                for (k, val) in
                    [c.temperature, c.humidity, c.continentalness, c.erosion, c.weirdness, n.height(&c, x, z)]
                        .into_iter()
                        .enumerate()
                {
                    v[k].push(val);
                }
                *counts.entry(biome::pick(&c)).or_insert(0) += 1;
            }
        }
        for (name, mut vals) in ["temp", "humid", "cont", "erosion", "weird", "height"].into_iter().zip(v) {
            vals.sort_by(f32::total_cmp);
            let q = |p: f32| vals[((vals.len() - 1) as f32 * p) as usize];
            println!(
                "{name:8} p1 {:7.2} p10 {:7.2} p50 {:7.2} p90 {:7.2} p99 {:7.2}",
                q(0.01),
                q(0.1),
                q(0.5),
                q(0.9),
                q(0.99)
            );
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
        for (b, c) in counts {
            println!("{:28} {:5.2}%", b.name(), c as f32 / 900.0);
        }
    }

    #[test]
    fn heights_span_deep_ocean_to_high_peaks() {
        let n = ClimateNoise::new(99);
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        let mut biomes = std::collections::HashSet::new();
        for i in -60..60 {
            for j in -60..60 {
                let (x, z) = (i * 131, j * 131);
                let c = n.sample(x, z);
                let h = n.height(&c, x, z) as i32;
                lo = lo.min(h);
                hi = hi.max(h);
                biomes.insert(biome::pick(&c));
            }
        }
        assert!(lo < 40 && hi > 180, "heights {lo}..{hi}");
        assert!(biomes.len() >= 35, "{} biomes: {biomes:?}", biomes.len());
        assert!(biomes.contains(&Biome::CherryGrove) || biomes.contains(&Biome::Meadow));
    }
}
