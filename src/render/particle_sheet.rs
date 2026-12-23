//! v1.14 Track 8: the art of the newer particles' sprites
//! (`particles::sheet`), all original drawings made here in code: puffs,
//! glints, flames, drips, rings and glyphs in Java's sprite sizes (8, 16
//! or 32 pixels), white or grey where the particle's colour tints them.

use crate::particles::sheet::{LAYER_SIZE, Set};

type Pixel = Option<[u8; 4]>;

/// Bytes of one layer of the sprite array.
const LAYER_BYTES: usize = LAYER_SIZE * LAYER_SIZE * 4;

/// The sprite array's texels: the older 16-pixel `sprites` at twice their
/// size, then the newer ones in the cells `Set::cell` gives them.
pub(super) fn array(sprites: &[u8], layers: usize) -> Vec<u8> {
    let mut data = vec![0; layers * LAYER_BYTES];
    let layer = 16 * 16 * 4;
    for (old, new) in sprites.chunks_exact(layer).zip(data.as_chunks_mut::<LAYER_BYTES>().0) {
        for y in 0..LAYER_SIZE {
            for x in 0..LAYER_SIZE {
                let from = (y / 2 * 16 + x / 2) * 4;
                let to = (y * LAYER_SIZE + x) * 4;
                new[to..to + 4].copy_from_slice(&old[from..from + 4]);
            }
        }
    }
    for set in Set::ALL {
        for n in 0..set.frames() {
            let (layer, left, top) = set.cell(n);
            for y in 0..set.size() {
                for x in 0..set.size() {
                    let Some(texel) = pixel(set, n, x, y) else { continue };
                    let at = layer * LAYER_BYTES + ((top + y) * LAYER_SIZE + left + x) * 4;
                    data[at..at + 4].copy_from_slice(&texel);
                }
            }
        }
    }
    data
}

/// The texel of `set`'s sprite `n` at (`x`, `y`), or `None` where it is
/// clear.
pub(super) fn pixel(set: Set, n: usize, x: usize, y: usize) -> Pixel {
    let middle = (set.size() as f32 - 1.0) / 2.0;
    let (dx, dy) = (x as f32 - middle, y as f32 - middle);
    let r = dx.hypot(dy);
    let grain = noise(x, y, n + set as usize * 31);
    match set {
        Set::Generic => {
            let reach = [4.3, 3.9, 3.4, 2.9, 2.4, 1.9, 1.3, 0.8][n];
            // The edge is ragged on the bigger ones.
            (r + grain * 0.9 - 0.45 < reach).then(|| grey(200.0 + 55.0 * (1.0 - r / 5.0) - grain * 26.0))
        }
        // A four-pointed glint.
        Set::Glow => {
            let (ax, ay) = (dx.abs(), dy.abs());
            let ray = (ax < 1.0 && ay < 4.0) || (ay < 1.0 && ax < 4.0);
            (ray || r < 2.3).then(|| grey(255.0 - r * 16.0))
        }
        // A spark of yellow-green in a dim halo.
        Set::Firefly => match r {
            r if r < 1.0 => Some([255, 255, 196, 255]),
            r if r < 1.7 => Some([226, 242, 98, 255]),
            r if r < 2.4 => Some([160, 196, 48, 120]),
            _ => None,
        },
        Set::Damage => art(DAMAGE[y], x, |c| match c {
            b'#' => [92, 8, 10, 255],
            b'o' => [146, 16, 18, 255],
            b'w' => [202, 62, 54, 255],
            _ => [46, 2, 6, 255],
        }),
        Set::Drip => art(DRIP[n][y], x, |c| if c == b'w' { [255; 4] } else { [206, 206, 206, 255] }),
        Set::CopperFlame => art(FLAME[y], x, |c| match c {
            b'w' => [236, 255, 226, 255],
            b'o' => [148, 244, 132, 255],
            b'#' => [64, 200, 96, 255],
            _ => [30, 138, 92, 255],
        }),
        Set::Vault => art(KEY[y], x, |c| if c == b'w' { [255, 252, 232, 255] } else { [214, 206, 176, 255] }),
        Set::Detection | Set::OminousDetection => {
            // A tongue of flame that shrinks and lifts.
            let up = n as f32 * 0.35;
            let (wide, tall) = (2.6 - n as f32 * 0.4, 3.7 - n as f32 * 0.55);
            let (u, v) = (dx / wide, (dy + up) / tall);
            // Pointed at the top, round below.
            let across = if v < 0.0 { 1.0 + v } else { (1.0 - v * v).max(0.0).sqrt() };
            if v.abs() > 1.0 || u.abs() > across || grain > 0.93 {
                return None;
            }
            let heat = (1.0 - r / 4.5).clamp(0.0, 1.0);
            let (hot, cool) = if set == Set::Detection {
                ([255.0, 244.0, 170.0], [240.0, 112.0, 26.0])
            } else {
                ([214.0, 250.0, 255.0], [36.0, 128.0, 214.0])
            };
            Some(blend(cool, hot, heat))
        }
        Set::Infested => art(BUG[y], x, |c| if c == b'w' { [214, 220, 222, 255] } else { [128, 138, 144, 255] }),
        Set::RaidOmen => art(HORN[y], x, |c| match c {
            b'w' => [255, 122, 108, 255],
            b'o' => [206, 40, 44, 255],
            _ => [112, 12, 26, 255],
        }),
        Set::TrialOmen => art(SKULL[y], x, |c| match c {
            b'w' => [190, 244, 255, 255],
            b'o' => [60, 164, 222, 255],
            _ => [18, 66, 128, 255],
        }),
        Set::Spell => {
            // A curl that winds up and goes out.
            let left = 1.0 - n as f32 / 8.0;
            let turn = (dy.atan2(dx) + n as f32 * 0.8).rem_euclid(std::f32::consts::TAU);
            let arm = 0.8 + turn * 0.5;
            let on = r < 4.2 * (0.35 + 0.65 * left) && ((r - arm).abs() < 0.75 || r < 0.8);
            on.then(|| grey(255.0 - turn * 9.0))
        }
        Set::Splash => art(SPLASH[n][y], x, |c| if c == b'w' { [236, 246, 255, 255] } else { [176, 206, 238, 255] }),
        Set::BigSmoke => {
            // A lumpy puff, lit from above; twelve lumps' worth.
            let angle = dy.atan2(dx);
            let turn = n as f32 * 1.7;
            let lump = 0.75 * (angle * 3.0 + turn).sin() + 0.55 * (angle * 5.0 - turn * 1.3).sin();
            let reach = 6.3 + lump - (n % 3) as f32 * 0.4;
            if r + grain * 0.8 > reach {
                return None;
            }
            let inner = 0.5 * ((dx * 0.9 + turn).sin() + (dy * 0.8 - turn).cos());
            let light = 176.0 - dy * 5.5 - dx * 2.0 + inner * 16.0 - grain * 14.0;
            Some(grey(light.clamp(112.0, 232.0)))
        }
        // A blot of sculk: a dark heart breaking out in blue motes.
        Set::SculkCharge => {
            let f = n as f32;
            let swell = if n < 3 { 3.0 + f * 1.3 } else { 7.0 - (f - 3.0) * 1.2 };
            let spike = (dy.atan2(dx) * 4.0 + f * 0.9).sin() * 1.3;
            if r > swell + spike || (r > 2.0 && grain > 1.0 - f * 0.06) {
                return None;
            }
            let edge = ((r / (swell + spike).max(1.0)) * 1.1).clamp(0.0, 1.0);
            Some(blend([12.0, 52.0, 74.0], [92.0, 238.0, 236.0], edge * (0.7 + grain * 0.3)))
        }
        // A lens of light with a tail either side.
        Set::OminousSpawning => {
            let streak = dy.abs() < 1.1 - dx.abs() * 0.12 || dx.abs() < 1.1 - dy.abs() * 0.12;
            (r < 3.4 + grain * 0.6 || (streak && r < 7.6)).then(|| grey(255.0 - r * 9.0))
        }
        // A bead opening into a broken ring.
        Set::SculkChargePop => {
            let ring = 1.4 + n as f32 * 1.7;
            let gone = grain > 1.0 - n as f32 * 0.16;
            ((r - ring).abs() < 1.05 && !gone).then(|| {
                blend([24.0, 120.0, 148.0], [150.0, 250.0, 242.0], (0.4 + grain * 0.6 - dy * 0.04).clamp(0.0, 1.0))
            })
        }
        Set::BubblePop => {
            let ring = 3.4 + n as f32 * 0.8;
            let gap = (dy.atan2(dx) * 5.0 + 0.6).sin() < n as f32 * 0.42 - 0.95;
            ((r - ring).abs() < 0.75 && !gap)
                .then(|| blend([96.0, 156.0, 226.0], [226.0, 242.0, 255.0], (4.0 - dx - dy) / 12.0))
        }
        // A flat ring, brighter outside.
        Set::Shriek => ((r - 6.2).abs() < 1.35 && grain < 0.94)
            .then(|| blend([30.0, 128.0, 150.0], [178.0, 250.0, 244.0], (r - 4.9) / 2.6)),
        // Three nested arcs, the way a sound is drawn.
        Set::Vibration => {
            let from = (dx, dy - 6.0);
            let reach = from.0.hypot(from.1);
            let ahead = from.1 < -from.0.abs() * 0.8;
            let arc = [3.0f32, 7.0, 11.0].iter().any(|a| (reach - a).abs() < 1.0);
            (ahead && arc).then(|| blend([40.0, 150.0, 190.0], [196.0, 250.0, 255.0], reach / 12.0))
        }
        // A shock ring spreading and thinning over a faint core.
        Set::SonicBoom => {
            let f = n as f32;
            let ring = 3.0 + f * 1.65;
            let thick = 2.6 - f * 0.22;
            let ripple = (dy.atan2(dx) * 9.0 + f).sin() * 0.5;
            let rim = (r + ripple - ring).abs() < thick;
            let second = n > 1 && (r - ring * 0.55 - ripple).abs() < 0.8 && grain > 0.25;
            if !(rim || second) || (n > 3 && grain > 1.25 - f * 0.1) {
                return None;
            }
            let bright = if rim { 1.0 - (r + ripple - ring).abs() / thick } else { 0.35 };
            Some(blend([22.0, 122.0, 146.0], [214.0, 255.0, 250.0], bright))
        }
        Set::Nautilus => art(SHELL[y], x, |c| match c {
            b'w' => [240, 226, 202, 255],
            b'o' => [204, 128, 88, 255],
            _ => [146, 82, 70, 255],
        }),
        // A bead with a gleam at its shoulder.
        Set::WhiteBubble => {
            let gleam = (x == 2 || x == 3) && y == 2;
            ((r - 3.0).abs() < 0.7 || gleam).then(|| grey(255.0 - (dx + dy).max(0.0) * 14.0))
        }
        // A sour yellow puff that comes apart as it thins.
        Set::NoxiousGas => {
            let turn = n as f32 * 1.3;
            let angle = dy.atan2(dx);
            let lump = 0.8 * (angle * 3.0 + turn).sin() + 0.6 * (angle * 5.0 - turn).cos();
            let reach = 6.4 + lump;
            let torn = noise(x / 2, y / 2, 900 + n) < n as f32 * 0.17;
            if r + grain * 0.8 > reach || torn && r > 2.0 {
                return None;
            }
            let light = (0.62 - dy * 0.045 + grain * 0.12 - r * 0.02).clamp(0.0, 1.0);
            let [r8, g8, b8, _] = blend([146.0, 150.0, 44.0], [232.0, 230.0, 128.0], light);
            Some([r8, g8, b8, (190.0 - n as f32 * 22.0 - r * 7.0) as u8])
        }
        // Water flung up: a knot of foam, then ever looser drops.
        Set::GeyserPlume => {
            let clump = noise(x / 2, y / 2, 700 + n * 17);
            let loose = n as f32 * 0.16;
            if r > 7.4 - grain || clump < loose + r * 0.045 {
                return None;
            }
            let foam = (0.75 - dy * 0.05 - loose * 0.4 + grain * 0.3).clamp(0.0, 1.0);
            Some(blend([120.0, 178.0, 196.0], [246.0, 252.0, 248.0], foam))
        }
        // Steam at its foot, billowing out and breaking up.
        Set::GeyserBase => {
            let turn = n as f32 * 2.1;
            let angle = dy.atan2(dx);
            let lump = 0.9 * (angle * 4.0 + turn).sin() + 0.4 * (angle * 7.0 - turn).sin();
            let torn = noise(x / 2, y / 2, 500 + n * 13) < n as f32 * 0.19;
            if r + grain * 0.7 > 6.2 + lump || torn {
                return None;
            }
            let light = (0.6 - dy * 0.06 - dx * 0.02 + grain * 0.14).clamp(0.0, 1.0);
            Some(blend([168.0, 182.0, 178.0], [252.0, 253.0, 244.0], light))
        }
        // A round glow, clear at its rim.
        Set::Flash => {
            let near = 1.0 - r / 16.0;
            (near > 0.0).then(|| [255, 255, 255, (near.powf(1.4) * 255.0) as u8])
        }
        // A star drawing in its points.
        Set::Spark => {
            let reach = [4.0, 3.9, 2.9, 2.8, 1.9, 1.8, 0.9, 0.8][n];
            let (ax, ay) = (dx.abs(), dy.abs());
            let ray = (ax < 1.0 && ay < reach) || (ay < 1.0 && ax < reach);
            let slant = n.is_multiple_of(2) && ax == ay && ax < reach * 0.7;
            (ray || slant).then(|| grey(255.0 - r * 18.0))
        }
    }
}

/// A texel of a drawing: clear where the row has a dot.
fn art(row: &str, x: usize, color: impl Fn(u8) -> [u8; 4]) -> Pixel {
    let c = row.as_bytes()[x];
    (c != b'.').then(|| color(c))
}

fn grey(v: f32) -> [u8; 4] {
    let v = v.clamp(0.0, 255.0) as u8;
    [v, v, v, 255]
}

fn blend(from: [f32; 3], to: [f32; 3], t: f32) -> [u8; 4] {
    let t = t.clamp(0.0, 1.0);
    let c = |i: usize| (from[i] + (to[i] - from[i]) * t) as u8;
    [c(0), c(1), c(2), 255]
}

/// 0 to 1, the same for the same texel every time.
fn noise(x: usize, y: usize, seed: usize) -> f32 {
    let mut h =
        (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ (seed as u32 * 0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h & 0xFFFF) as f32 / 65535.0
}

/// A cracked heart.
const DAMAGE: [&str; 8] =
    ["........", ".##..##.", "#oo##ow#", "#ooo-oo#", "#oo-ooo#", ".#oo-o#.", "..#o-#..", "...##..."];

/// A drop hanging, falling, and flat on the ground.
const DRIP: [[&str; 8]; 3] = [
    ["...oo...", "...oo...", "...oo...", "...ww...", "..owwo..", "..owwo..", "...oo...", "........"],
    ["........", "...w....", "...wo...", "..wwoo..", "..wwoo..", "...oo...", "........", "........"],
    ["........", "........", "........", "........", "........", "...wo...", "..wwooo.", ".owwoooo"],
];

const FLAME: [&str; 8] =
    ["...-....", "...#-...", "..##....", "..#o#...", ".#oow#..", ".#owwo#.", ".-owwo-.", "..-##-.."];

/// A little key.
const KEY: [&str; 8] = ["...ww...", "..w..w..", "..w..w..", "...ww...", "...oo...", "...ooo..", "...oo...", "...ooo.."];

/// A wriggling mite.
const BUG: [&str; 8] = ["........", ".o....o.", "..owwo..", ".owwwwo.", "..owwo..", ".owwwwo.", "..o..o..", ".o....o."];

/// A pillager's horn.
const HORN: [&str; 8] =
    ["......-.", "-....-o-", "-o--ow-.", ".-owwo-.", ".-owwo-.", "-o--ow-.", "-....-o-", "......-."];

/// A masked face.
const SKULL: [&str; 8] =
    ["..-oo-..", ".-owwo-.", "-owwwwo-", "-w-ww-w-", "-ow--wo-", ".-owwo-.", "..-ow-..", "...--..."];

/// A coiled shell.
const SHELL: [&str; 8] =
    ["..oooo..", ".owwowo.", "owo--owo", "ow-ww-oo", "oo-w-ow-", ".ow-owo-", "..oooow.", "........"];

/// A drop's crown, falling back.
const SPLASH: [[&str; 8]; 4] = [
    ["........", "........", "........", "........", "...ww...", "..owwo..", "..oooo..", "........"],
    ["........", "........", "..w..w..", "........", "..w..w..", "..owwo..", "...oo...", "........"],
    ["........", ".w....w.", "........", "..o..o..", "........", ".o.ww.o.", "........", "........"],
    ["........", "........", ".o....o.", "........", "........", "o..ww..o", "........", "........"],
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every sprite has something to see, keeps inside its cell, and the
    /// older sprites stay on the layers they had.
    #[test]
    fn every_sprite_is_drawn() {
        for set in Set::ALL {
            for n in 0..set.frames() {
                let size = set.size();
                let drawn = (0..size * size).filter(|i| pixel(set, n, i % size, i / size).is_some()).count();
                assert!(drawn >= 3, "{set:?} {n}: {drawn} pixels");
                assert!(drawn < size * size, "{set:?} {n} fills its cell");
            }
        }
        let old = vec![7u8; 2 * 16 * 16 * 4];
        let data = array(&old, 256);
        assert_eq!(data.len(), 256 * LAYER_BYTES);
        assert!(data[..2 * LAYER_BYTES].iter().all(|&b| b == 7));
        assert!(data[2 * LAYER_BYTES..3 * LAYER_BYTES].iter().all(|&b| b == 0));
    }

    /// `cargo test --profile ci --bin voxelcraft particle_sheet_capture --
    /// --ignored` writes target/captures/particle_sheet.png: every sprite,
    /// a set a row, magnified on grey.
    #[test]
    #[ignore = "writes a picture"]
    fn particle_sheet_capture() {
        const K: usize = 72;
        let (w, h) = (12 * K, Set::ALL.len() * K);
        let mut img = vec![70u8; w * h * 4];
        for (row, set) in Set::ALL.into_iter().enumerate() {
            for n in 0..set.frames() {
                let scale = 64 / set.size();
                for y in 0..64 {
                    for x in 0..64 {
                        let at = ((row * K + 4 + y) * w + n * K + 4 + x) * 4;
                        let texel = pixel(set, n, x / scale, y / scale).unwrap_or([96, 104, 112, 255]);
                        img[at..at + 4].copy_from_slice(&texel);
                    }
                }
            }
        }
        std::fs::create_dir_all("target/captures").unwrap();
        let file = std::fs::File::create("target/captures/particle_sheet.png").unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&img).unwrap();
    }
}
