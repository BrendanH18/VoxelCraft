//! Seeded Perlin noise and integer hashing used by world generation.

use glam::Vec4;

pub struct Perlin {
    perm: [u8; 512],
}

#[inline(always)]
pub fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The state after `n` calls of [`splitmix64`], whose numbers aren't wanted.
#[inline(always)]
pub fn splitmix64_skip(state: &mut u64, n: u64) {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15u64.wrapping_mul(n));
}

/// Deterministic hash of an integer coordinate, for placement decisions.
#[inline(always)]
pub fn hash3(x: i32, y: i32, z: i32, seed: u64) -> u64 {
    let mut h = seed
        ^ (x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u32 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as u32 as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^ (h >> 33)
}

/// Hash mapped to `[0, 1)`.
#[inline(always)]
pub fn hash_f(x: i32, y: i32, z: i32, seed: u64) -> f32 {
    (hash3(x, y, z, seed) >> 40) as f32 / (1u64 << 24) as f32
}

#[inline(always)]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline(always)]
fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + t * (b - a)
}

/// The 2D gradients, per axis. A table, as the corners' hashes make a branch
/// on them unpredictable.
const GRAD2: [[f32; 2]; 8] =
    [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]];

#[inline(always)]
fn grad2(h: u8, x: f32, y: f32) -> f32 {
    let g = &GRAD2[(h & 7) as usize];
    x * g[0] + y * g[1]
}

/// The twelve cube-edge gradients (four of them twice), per axis: a corner's
/// value is its offset times these, summed.
const GRAD3: [[f32; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, -1.0],
];

#[inline(always)]
fn grad3(h: u8, x: f32, y: f32, z: f32) -> f32 {
    let g = &GRAD3[(h & 15) as usize];
    x * g[0] + y * g[1] + z * g[2]
}

/// `v.floor()`, with the same number as an integer. Without SSE 4.1 (the
/// x86-64 baseline) `f32::floor` is a call; the noises' arguments fit an i32.
#[inline(always)]
fn floor(v: f32) -> (f32, i32) {
    let t = v as i32;
    let i = t - i32::from(t as f32 > v);
    (i as f32, i)
}

impl Perlin {
    pub fn new(seed: u64) -> Self {
        let mut p: [u8; 256] = core::array::from_fn(|i| i as u8);
        let mut s = seed;
        for i in (1..256).rev() {
            let j = (splitmix64(&mut s) % (i as u64 + 1)) as usize;
            p.swap(i, j);
        }
        let mut perm = [0u8; 512];
        for (i, v) in perm.iter_mut().enumerate() {
            *v = p[i & 255];
        }
        Self { perm }
    }

    #[inline(always)]
    fn p(&self, i: usize) -> usize {
        self.perm[i] as usize
    }

    /// 2D gradient noise, roughly in `[-1, 1]`.
    pub fn noise2(&self, x: f32, y: f32) -> f32 {
        let ((xf, xi), (yf, yi)) = (floor(x), floor(y));
        let (xi, yi) = ((xi & 255) as usize, (yi & 255) as usize);
        let (x, y) = (x - xf, y - yf);
        let (u, v) = (fade(x), fade(y));
        let a = self.p(xi) + yi;
        let b = self.p(xi + 1) + yi;
        let perm = &self.perm;
        lerp(
            v,
            lerp(u, grad2(perm[a], x, y), grad2(perm[b], x - 1.0, y)),
            lerp(u, grad2(perm[a + 1], x, y - 1.0), grad2(perm[b + 1], x - 1.0, y - 1.0)),
        )
    }

    /// [`Perlin::noise2`] at four points at once, to the bit. Points a few
    /// blocks apart mostly fall in one lattice cell, whose corners then
    /// serve all four.
    pub fn noise2x4(&self, x: Vec4, y: Vec4) -> Vec4 {
        let ((xf, xi), (yf, yi)) = (floor(x.x), floor(y.x));
        let (dx, dy) = (x - Vec4::splat(xf), y - Vec4::splat(yf));
        let inside = |d: Vec4| d.cmpge(Vec4::ZERO) & d.cmplt(Vec4::ONE);
        if !(inside(dx) & inside(dy)).all() {
            return Vec4::from_array(std::array::from_fn(|i| self.noise2(x[i], y[i])));
        }
        let (xi, yi) = ((xi & 255) as usize, (yi & 255) as usize);
        let fade = |t: Vec4| t * t * t * (t * (t * 6.0 - Vec4::splat(15.0)) + Vec4::splat(10.0));
        let lerp = |t: Vec4, a: Vec4, b: Vec4| a + t * (b - a);
        let (u, v) = (fade(dx), fade(dy));
        let grad = |h: u8, x: Vec4, y: Vec4| {
            let g = &GRAD2[(h & 7) as usize];
            x * g[0] + y * g[1]
        };
        let a = self.p(xi) + yi;
        let b = self.p(xi + 1) + yi;
        let (perm, one) = (&self.perm, Vec4::ONE);
        lerp(
            v,
            lerp(u, grad(perm[a], dx, dy), grad(perm[b], dx - one, dy)),
            lerp(u, grad(perm[a + 1], dx, dy - one), grad(perm[b + 1], dx - one, dy - one)),
        )
    }

    /// 3D gradient noise, roughly in `[-1, 1]`.
    pub fn noise3(&self, x: f32, y: f32, z: f32) -> f32 {
        self.noise3_along(x, y, z, |y| y)
    }

    /// Java's `SmearedPerlinNoise`: [`Perlin::noise3`] whose gradients start
    /// again every `smear` on the way up through a cell.
    pub fn noise3_smeared(&self, p: glam::Vec3, smear: f32) -> f32 {
        self.noise3_along(p.x, p.y, p.z, |y| y - floor(y / smear + 1e-7).0 * smear)
    }

    /// Where octave `i` of this noise starts: whole cells apart, so that no
    /// two see the same part of it, and somewhere inside a cell.
    pub fn offset(&self, i: u8) -> glam::Vec3 {
        let part = |n: u8| f32::from(i) * 17.0 + f32::from(self.perm[usize::from(i * 3 + n)]) / 256.0;
        glam::Vec3::new(part(0), part(1), part(2))
    }

    /// Gradient noise with `along` for the height the gradients see in a cell.
    #[inline(always)]
    fn noise3_along(&self, x: f32, y: f32, z: f32, along: impl Fn(f32) -> f32) -> f32 {
        let ((xf, xi), (yf, yi), (zf, zi)) = (floor(x), floor(y), floor(z));
        let (xi, yi, zi) = ((xi & 255) as usize, (yi & 255) as usize, (zi & 255) as usize);
        let (x, y, z) = (x - xf, y - yf, z - zf);
        let (u, v, w) = (fade(x), fade(y), fade(z));
        let y = along(y);
        let a = self.p(xi) + yi;
        let aa = self.p(a) + zi;
        let ab = self.p(a + 1) + zi;
        let b = self.p(xi + 1) + yi;
        let ba = self.p(b) + zi;
        let bb = self.p(b + 1) + zi;
        let perm = &self.perm;
        lerp(
            w,
            lerp(
                v,
                lerp(u, grad3(perm[aa], x, y, z), grad3(perm[ba], x - 1.0, y, z)),
                lerp(u, grad3(perm[ab], x, y - 1.0, z), grad3(perm[bb], x - 1.0, y - 1.0, z)),
            ),
            lerp(
                v,
                lerp(u, grad3(perm[aa + 1], x, y, z - 1.0), grad3(perm[ba + 1], x - 1.0, y, z - 1.0)),
                lerp(u, grad3(perm[ab + 1], x, y - 1.0, z - 1.0), grad3(perm[bb + 1], x - 1.0, y - 1.0, z - 1.0)),
            ),
        )
    }

    /// Fractal Brownian motion over `noise2`, normalised to roughly `[-1, 1]`.
    pub fn fbm2(&self, x: f32, y: f32, octaves: u32) -> f32 {
        let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
        for i in 0..octaves {
            // Offset each octave so lattice artefacts don't line up.
            let o = i as f32 * 17.31;
            sum += amp * self.noise2(x * freq + o, y * freq - o);
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }

    /// [`Perlin::fbm2`] at four points at once, to the bit.
    pub fn fbm2x4(&self, x: Vec4, y: Vec4, octaves: u32) -> Vec4 {
        let (mut sum, mut amp, mut freq, mut norm) = (Vec4::ZERO, 1.0f32, 1.0f32, 0.0f32);
        for i in 0..octaves {
            let o = Vec4::splat(i as f32 * 17.31);
            sum += amp * self.noise2x4(x * freq + o, y * freq - o);
            norm += amp;
            amp *= 0.5;
            freq *= 2.0;
        }
        sum / norm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_matches_the_standard_one() {
        for i in -4000..4000 {
            for v in [i as f32 * 0.125, i as f32 * 0.37, i as f32 * 5000.3] {
                assert_eq!(floor(v), (v.floor(), v.floor() as i32), "{v}");
            }
        }
    }

    #[test]
    fn four_points_at_once_match_one_at_a_time() {
        let n = Perlin::new(7);
        for i in 0..4000 {
            // Steps from well inside a lattice cell to over several.
            let step = [0.0007, 0.03, 0.4, 1.7][i % 4];
            let (x, y) = (i as f32 * 0.83 - 1600.0, 900.0 - i as f32 * 0.61);
            let xs: [f32; 4] = std::array::from_fn(|k| x + step * k as f32);
            let ys: [f32; 4] = std::array::from_fn(|k| y - step * (k * k) as f32 * 0.5);
            let (vx, vy) = (Vec4::from_array(xs), Vec4::from_array(ys));
            let bits = |v: [f32; 4]| v.map(f32::to_bits);
            let one = |f: &dyn Fn(f32, f32) -> f32| bits(std::array::from_fn(|k| f(xs[k], ys[k])));
            assert_eq!(bits(n.noise2x4(vx, vy).to_array()), one(&|x, y| n.noise2(x, y)), "{xs:?} {ys:?}");
            assert_eq!(bits(n.fbm2x4(vx, vy, 5).to_array()), one(&|x, y| n.fbm2(x, y, 5)), "{xs:?} {ys:?}");
        }
    }

    #[test]
    fn noise_is_deterministic_and_bounded() {
        let a = Perlin::new(42);
        let b = Perlin::new(42);
        for i in 0..1000 {
            let x = i as f32 * 0.37 - 150.0;
            let y = i as f32 * 0.11 + 3.0;
            let n = a.noise2(x, y);
            assert_eq!(n, b.noise2(x, y));
            assert!((-1.5..=1.5).contains(&n));
            assert!((-1.5..=1.5).contains(&a.noise3(x, y, -x)));
        }
    }
}
