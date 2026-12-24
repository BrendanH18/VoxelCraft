//! v1.14 Track 15: the shape of an Amplified Overworld, after Java 26.4.1's
//! `TerrainProvider`, `NoiseRouterData` and `BlendedNoise`.
//!
//! Java makes a block solid where its density is above 0. The density is
//! `4 * factor * depth` (a quarter of that where the depth is negative)
//! plus the 3D noise `base_3d_noise`, where the depth is how far the block
//! lies under the height the climate gives, 128 blocks to 1. Amplified
//! changes three things in it:
//!
//! - what the climate raises above y 63.5 counts twice (`AMPLIFIED_OFFSET`,
//!   and `AMPLIFIED_JAGGEDNESS` for the peaks' jags): [`height`];
//! - the factor falls to about a ninth ([`factor`], `AMPLIFIED_FACTOR`), so
//!   the same noise moves the surface nine times as far: [`reach`]. It moves
//!   four times as far up as down, which is what makes the land tower;
//! - the land may reach the top of the world: it fades out over the last 16
//!   blocks (`slideOverworld`), not from y 240: [`surface`].
//!
//! A Default world keeps this game's own shape (FE-01), in which the noise
//! reaches further down than up.

use glam::Vec3;

use super::{Climate, lerp, smoothstep};
use crate::world::chunk::WORLD_MAX_Y;
use crate::world::noise::Perlin;

/// The height Java's offset spline calls 0: what lies under it isn't doubled.
const LEVEL: f32 = 63.5;
/// From here up a doubled height is eased towards `EASED + EASE`. This game's
/// mountains are taller than Java's splines, and doubled ones would be cut
/// flat by the top of the world.
const EASED: f32 = 225.0;
const EASE: f32 = 85.0;
/// Blocks to a depth of 1 (`offsetToDepth`: 384 blocks from 1.5 to -1.5).
const DEPTH: f32 = 128.0;
/// The top 16 blocks, over which the land fades out.
const SLIDE: f32 = 16.0;
/// The density of open air at the top of the world (`slideOverworld`).
const AIR: f32 = -0.078125;
/// The most the noise is let reach either way, so that the heights it can
/// change have ends. Java's passes 0.59 one time in a hundred.
pub(in crate::world) const NOISE_LIMIT: f32 = 0.9;

/// The height an Amplified column stands at, from a Default world's `h`.
pub(super) fn height(h: f32) -> f32 {
    let h = if h > LEVEL { LEVEL + 2.0 * (h - LEVEL) } else { h };
    let h = if h > EASED { EASED + EASE * (1.0 - (-(h - EASED) / EASE).exp()) } else { h };
    h.max(-50.0)
}

/// How many blocks a noise of 1 lifts the surface of a column in climate `c`.
/// It lowers it a quarter as far.
pub(super) fn reach(c: &Climate) -> f32 {
    DEPTH / factor(c)
}

/// The height of a column's surface as seen at height `y`, where the noise is
/// `n`, from the column's `base` and [`reach`].
#[inline]
pub(in crate::world) fn surface(base: f32, reach: f32, n: f32, y: f32) -> f32 {
    let left = (WORLD_MAX_Y as f32 - y) / SLIDE;
    // `lerp(left, AIR, density) > 0`, as what the noise has to make up for.
    let n = if left < 1.0 { n + AIR * (1.0 - left) / left.max(1e-3) } else { n };
    base + reach * if n > 0.0 { n } else { n * 0.25 }
}

/// `AMPLIFIED_FACTOR`: `1.25 - 6.25 / (f + 5)`.
fn amplify(f: f32) -> f32 {
    1.25 - 6.25 / (f + 5.0)
}

/// A spline through two points, flat at both.
fn ramp(x: f32, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) -> f32 {
    lerp(y0, y1, smoothstep(x0, x1, x))
}

/// `TerrainProvider.overworldFactor` of an Amplified world. The sea and its
/// shore keep the factors of a Default one.
pub(super) fn factor(c: &Climate) -> f32 {
    const SEA: f32 = 3.95;
    let shore = || by_erosion(c, 6.25, true, |f| f);
    let coast = || by_erosion(c, 5.47, true, amplify);
    let near = || by_erosion(c, 5.08, true, amplify);
    let inland = || by_erosion(c, 4.69, false, amplify);
    let x = c.continentalness;
    if x <= -0.19 {
        SEA
    } else if x < -0.15 {
        ramp(x, (-0.19, SEA), (-0.15, shore()))
    } else if x < -0.1 {
        ramp(x, (-0.15, shore()), (-0.1, coast()))
    } else if x < 0.03 {
        ramp(x, (-0.1, coast()), (0.03, near()))
    } else if x < 0.06 {
        ramp(x, (0.03, near()), (0.06, inland()))
    } else {
        inland()
    }
}

/// `TerrainProvider.getErosionFactor`: the factor by erosion, `plain` where
/// nothing else is said. `shattered` is for the coasts, whose windswept
/// ground breaks up along the ridges.
fn by_erosion(c: &Climate, plain: f32, shattered: bool, amplify: impl Fn(f32) -> f32) -> f32 {
    let (w, ridges) = (c.weirdness, c.peaks_valleys());
    let f = |v: f32| amplify(v);
    let ground = ramp(w, (-0.2, f(6.3)), (0.2, f(plain)));
    let high = ramp(w, (-0.05, f(6.3)), (0.05, f(2.67)));
    let low = ramp(w, (-0.05, f(2.67)), (0.05, f(6.3)));
    let mut points = [(0.0, 0.0); 11];
    points[..6].copy_from_slice(&[
        (-0.6, ground),
        (-0.5, high),
        (-0.35, ground),
        (-0.25, ground),
        (-0.1, low),
        (0.03, ground),
    ]);
    let len = if shattered {
        let broken = ramp(ridges, (-0.9, f(plain)), (-0.69, ramp(w, (0.0, f(plain)), (0.1, f(0.625)))));
        points[6..10].copy_from_slice(&[(0.35, f(plain)), (0.45, broken), (0.55, broken), (0.62, f(plain))]);
        10
    } else {
        let peaks = ramp(ridges, (0.45, ground), (0.7, f(1.56)));
        let hills = ramp(ridges, (-0.7, ground), (-0.15, f(1.37)));
        points[6..].copy_from_slice(&[(0.05, peaks), (0.4, peaks), (0.45, hills), (0.55, hills), (0.58, f(plain))]);
        11
    };
    let points = &points[..len];
    let e = c.erosion;
    match points.iter().position(|p| e < p.0) {
        Some(0) => points[0].1,
        Some(i) => ramp(e, points[i - 1], points[i]),
        None => points[len - 1].1,
    }
}

/// `base_3d_noise`: two noises of the same size, and a third that says which
/// of them holds. Where it changes its mind the land breaks off in a cliff.
/// The widest octave is 191 blocks across and 383 high. Java's go down to a
/// block; the ones left out here are finer than the grid the density is
/// worked out on.
///
/// Every octave is smeared (`SmearedPerlinNoise`): its slope in height starts
/// again every 8 blocks, so that it hardly changes on the way up and then
/// jumps where one cell of the noise ends and the next begins. These level
/// breaks are the undersides of the ledges and floating pieces an Amplified
/// world is known for.
pub(super) struct Blended {
    low: Octaves,
    high: Octaves,
    which: Octaves,
}

/// `smear_scale_multiplier`, which comes out as this many blocks for every
/// octave.
const SMEAR: f32 = 8.0;

/// Smeared octaves of one noise, each half as strong and as wide as the last.
struct Octaves {
    noise: Perlin,
    /// Where each octave starts, so that they don't break at the same heights,
    /// or two worlds at the same ones.
    from: Vec<Vec3>,
}

impl Octaves {
    fn new(noise: Perlin, count: u8) -> Self {
        Self { from: (0..count).map(|i| noise.offset(i)).collect(), noise }
    }

    /// The octaves at a block, the widest `across` and `up` blocks to a cycle.
    fn sample(&self, p: Vec3, across: f32, up: f32) -> f32 {
        let (mut sum, mut weight) = (0.0, 0.5);
        let mut scale = Vec3::new(across, up, across).recip();
        for from in &self.from {
            sum += weight * self.noise.noise3_smeared(p * scale + *from, SMEAR * scale.y);
            weight *= 0.5;
            scale *= 2.0;
        }
        sum
    }
}

/// Blocks to a cycle of the widest octave, across and up: `2^15` over 684.412
/// times the noise's scale (0.25 and 0.125).
const ACROSS: f32 = 191.5;
const UP: f32 = 383.0;
/// The third noise's, which has 7 octaves and is 80 times as wide and 160
/// times as high for its place in them.
const WHICH_ACROSS: f32 = 59.8;
const WHICH_UP: f32 = 239.4;

impl Blended {
    pub(super) fn new(noise: impl Fn(u64) -> Perlin) -> Self {
        Self { low: Octaves::new(noise(63), 6), high: Octaves::new(noise(64), 6), which: Octaves::new(noise(65), 5) }
    }

    /// The noise at a block, usually within a quarter of 0.
    pub(super) fn sample(&self, x: f32, y: f32, z: f32) -> f32 {
        let p = Vec3::new(x, y, z);
        // The third is so strong that it is nearly always at an end.
        let which = self.which.sample(p, WHICH_ACROSS, WHICH_UP) * 12.75 + 0.5;
        let limit = |octaves: &Octaves| octaves.sample(p, ACROSS, UP);
        let n = if which <= 0.0 {
            limit(&self.low)
        } else if which >= 1.0 {
            limit(&self.high)
        } else {
            lerp(limit(&self.low), limit(&self.high), which)
        };
        n.clamp(-NOISE_LIMIT, NOISE_LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn climate(continentalness: f32, erosion: f32, weirdness: f32) -> Climate {
        Climate { continentalness, erosion, weirdness, ..Default::default() }
    }

    /// Java's `AMPLIFIED_OFFSET` leaves what is below 0 alone and doubles the
    /// rest; `y = 63.5 + 128 * offset`.
    #[test]
    fn heights_over_the_sea_are_doubled() {
        assert_eq!(height(40.0), 40.0);
        assert_eq!(height(63.5), 63.5);
        assert_eq!(height(70.0), 76.5);
        assert_eq!(height(140.0), 216.5);
        assert_eq!(height(-90.0), -50.0);
        // Higher ones still rise, and stop short of the top of the world.
        let tall: Vec<f32> = (150..320).map(|h| height(h as f32)).collect();
        assert!(tall.windows(2).all(|w| w[0] < w[1]) && tall[tall.len() - 1] < 310.0, "{tall:?}");
    }

    /// The factors Java's `overworld_amplified/factor` holds at its points.
    #[test]
    fn factors_are_javas() {
        // `AMPLIFIED_FACTOR` of 6.3, 2.67, 0.625, 1.37 and 1.56.
        for (f, amplified) in [(6.3, 0.69690), (2.67, 0.43514), (0.625, 0.13889), (1.37, 0.26884), (1.56, 0.29726)] {
            assert!((amplify(f) - amplified).abs() < 1e-4, "{f}: {}", amplify(f));
        }
        let near = |c: Climate, f: f32| assert!((factor(&c) - f).abs() < 1e-4, "{c:?}: {} is not {f}", factor(&c));
        // The sea and its shore are a Default world's.
        near(climate(-0.6, 0.0, 0.0), 3.95);
        near(climate(-0.15, -0.8, 0.5), 6.25);
        // Inland: plain ground, a high ridge, and windswept hills.
        near(climate(0.5, -0.8, -0.5), amplify(6.3));
        near(climate(0.5, -0.5, 0.5), amplify(2.67));
        near(climate(0.5, 0.5, 2.0 / 3.0), amplify(1.37));
        near(climate(0.5, 0.2, 2.0 / 3.0), amplify(1.56));
        near(climate(0.5, 0.9, 0.0), amplify(4.69));
        // A shattered coast.
        near(climate(0.03, 0.5, 0.5), amplify(0.625));
        // So the noise lifts plain ground nine times as far as in a Default
        // world, whose factor is 6.3.
        assert!((reach(&climate(0.5, -0.8, -0.5)) / (DEPTH / 6.3) - 9.04).abs() < 0.01);
    }

    /// The land fades out over the top 16 blocks: `slideOverworld` gives a
    /// density of `lerp((320 - y) / 16, -0.078125, density)`.
    #[test]
    fn the_top_of_the_world_is_open() {
        let (base, reach) = (200.0, 300.0);
        for n in [-0.4f32, -0.1, 0.2, 0.45] {
            for y in 250..WORLD_MAX_Y {
                let up = (base - y as f32) / reach;
                let density = n + if up > 0.0 { 4.0 * up } else { up };
                let left = ((WORLD_MAX_Y - y) as f32 / 16.0).min(1.0);
                let java = AIR + (density - AIR) * left;
                if java.abs() > 1e-3 {
                    assert_eq!(y as f32 <= surface(base, reach, n, y as f32), java > 0.0, "{n} at y {y}");
                }
            }
        }
        assert!(surface(310.0, 900.0, NOISE_LIMIT, 319.0) < 319.0);
    }

    /// `overworld/base_3d_noise` of Java 26.4.1, seed 12345, at 40,000 places:
    /// how strong it is, and how much it changes over a number of blocks up
    /// and across. The change up is the smear's: without it a step of 8
    /// blocks changes the noise by a third as much.
    #[test]
    fn the_noise_spreads_like_javas() {
        const JAVA: [(f32, f32, f32); 5] = [
            (8.0, 0.0939, 0.1136),
            (16.0, 0.1310, 0.1609),
            (32.0, 0.1785, 0.2180),
            (64.0, 0.2357, 0.2701),
            (128.0, 0.2912, 0.3069),
        ];
        let noise = Blended::new(|n| Perlin::new(12345 ^ n));
        let places: Vec<Vec3> = (0..40_000i64)
            .map(|i| Vec3::new((i * 7919 % 40_009) as f32, (i * 101 % 256 - 64) as f32, (i * 6101 % 39_989) as f32))
            .collect();
        let at = |p: Vec3| noise.sample(p.x, p.y, p.z);
        let mut v: Vec<f32> = places.iter().map(|&p| at(p)).collect();
        let rms = |sum: f32| (sum / places.len() as f32).sqrt();
        let near = |ours: f32, java: f32, what: &str| {
            println!("{what}: {ours:.4}, Java's {java:.4}");
            assert!((ours / java - 1.0).abs() < 0.2, "{what}: {ours} is not {java}");
        };
        near(rms(v.iter().map(|n| n * n).sum()), 0.230, "strength");
        for (d, up, across) in JAVA {
            let change = |by: Vec3| rms(places.iter().zip(&v).map(|(&p, n)| (at(p + by) - n).powi(2)).sum());
            near(change(Vec3::Y * d), up, &format!("{d} up"));
            near(change(Vec3::X * d), across, &format!("{d} across"));
        }
        v.sort_by(f32::total_cmp);
        let q = |p: f32| v[(v.len() as f32 * p) as usize];
        near(q(0.1), -0.278, "one in ten under");
        near(q(0.9), 0.281, "one in ten over");
        assert!(q(0.001) > -NOISE_LIMIT && q(0.999) < NOISE_LIMIT, "{} {}", q(0.001), q(0.999));
    }
}
