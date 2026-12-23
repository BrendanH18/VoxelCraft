//! v1.14 Track 19: the paintings, 16 texels to the block as Java's are,
//! their back and the boards item frames hang their items on. The scenes
//! are this game's own compositions, one of four kinds in a palette of the
//! variant's own.

use super::*;

const FRAME: Rgb = [64, 48, 34];
const BOARD: Rgb = [124, 92, 58];
const BACKING: Rgb = [126, 92, 60];
const GLOW_BACKING: Rgb = [70, 142, 134];

/// Smooth noise in `0..1` over the canvas, `size` texels to a blotch.
fn cloud(x: f32, y: f32, size: f32, seed: u32) -> f32 {
    let (x, y) = (x / size, y / size);
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x - i), ease(y - j));
    let at = |dx: i32, dy: i32| hash(i as i32 + dx, j as i32 + dy, seed);
    let row = |dy: i32| at(0, dy) + (at(1, dy) - at(0, dy)) * fx;
    row(0) + (row(1) - row(0)) * fy
}

/// What painting `v` shows at a texel of its `w` × `h` canvas (`y` up): a
/// landscape, blocks of colour, a figure or waves, inside a moulded frame.
fn canvas(v: u8, w: i32, h: i32, x: i32, y: i32) -> Rgba {
    let seed = u32::from(v).wrapping_mul(2_654_435_761);
    let mixed = |a: u32| {
        let mut s = seed ^ a.wrapping_mul(0x9E37_79B9);
        s ^= s >> 15;
        s = s.wrapping_mul(0x85EB_CA6B);
        s ^= s >> 13;
        s
    };
    let palette = |i: u32| {
        let r = mixed(100 + i);
        [(r & 0xFF) as u8 / 2 + 60, (r >> 8 & 0xFF) as u8 / 2 + 50, (r >> 16 & 0xFF) as u8 / 2 + 40]
    };
    let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
    let grain = |c: Rgb, amount: f32| shade(c, 1.0 + (hash(x, y, seed ^ 0xCA7) - 0.5) * 2.0 * amount);
    match edge {
        0 => return grain(mix(FRAME, [20, 14, 10], 0.45), 0.08),
        1 => {
            // The moulding catches the light above and to the left.
            let lit = y == h - 2 || x == 1;
            return grain(mix(FRAME, if lit { [190, 150, 96] } else { [30, 22, 16] }, 0.45), 0.08);
        }
        _ => {}
    }
    let (cw, ch) = (w as f32 / 4.0, h as f32 / 4.0);
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let (fx, fy) = (px / w as f32, py / h as f32);
    let stroke = cloud(px + py * 0.35, py * 2.0, 3.0, seed ^ 0x57) - 0.5;
    let c = match v % 4 {
        0 => {
            // Landscape: sky with drifting cloud, a sun, two rows of hills.
            let hill = |k: f32, base: f32| base + 0.12 * (fx * 6.0 + f32::from(v) + k).sin();
            let (sx, sy) = (0.25 + (mixed(1) % 50) as f32 / 100.0, 0.75);
            let sun = ((fx - sx) * cw).hypot((fy - sy) * ch);
            let near = palette(1);
            if fy < hill(0.0, 0.35) {
                let depth = (hill(0.0, 0.35) - fy) * h as f32;
                if depth < 1.0 { mix(near, [250, 244, 200], 0.35) } else { mix(near, [20, 20, 16], depth * 0.012) }
            } else if fy < hill(2.1, 0.46) {
                mix(near, palette(2), 0.55)
            } else if sun < 1.0 {
                [246, 226, 148]
            } else if sun < 1.6 {
                [236, 210, 120]
            } else {
                let sky = palette(2).map(|c| (f32::from(c) * (0.8 + fy * 0.4)).min(255.0) as u8);
                let drift = cloud(px, py * 2.4, 6.0, seed ^ 0x1D);
                mix(sky, [244, 240, 232], ((drift - 0.62) * 2.0).max(0.0))
            }
        }
        1 => {
            // Blocks of colour divided by dark lines.
            let line = |i: u32, n: f32| (2 + mixed(i) as usize % (n as usize - 2).max(1)) as f32 * 4.0 + 2.0;
            let (lx, ly) = (px - line(3, cw), py - line(4, ch));
            if lx.abs() < 1.0 || ly.abs() < 1.0 {
                [40, 34, 30]
            } else {
                let block = palette(u32::from(lx > 0.0) + 2 * u32::from(ly > 0.0) + 5);
                let bevel = if lx.abs() < 2.0 || ly.abs() < 2.0 { 0.25 } else { 0.0 };
                mix(block, [250, 246, 236], bevel)
            }
        }
        2 => {
            // A figure against a dark ground, lit from the left, as large
            // as the canvas's shorter side lets it be.
            let r = w.min(h) as f32 * 0.17;
            let (dx, dy) = ((px - w as f32 * 0.5) / r, (py - h as f32 * 0.68) / r);
            let head = dx.hypot(dy * 0.82);
            let shoulder = (1.1 + (-1.4 - dy) * 1.9).min(2.4 + (-1.4 - dy) * 0.12);
            if head < 1.0 {
                let face = mix([214, 170, 140], [120, 80, 66], (dx * 0.4 + 0.25).clamp(0.0, 0.7));
                if dy > 0.42 - dx * 0.25 { mix(palette(12), [30, 22, 18], 0.4) } else { face }
            } else if dy < -1.4 && dx.abs() < shoulder {
                let cloth = mix(palette(9), [24, 20, 24], (dx * 0.22 + 0.2).clamp(0.0, 0.6));
                let collar = dx.abs() < 0.7 && dy > -2.0;
                if collar { mix(cloth, [240, 236, 224], 0.6) } else { cloth }
            } else if dy < 0.0 && dx.abs() < 0.45 {
                mix([190, 146, 118], [110, 72, 60], 0.35 + dx * 0.4)
            } else {
                let halo = (1.0 - head / 4.0).max(0.0) * 0.6;
                mix(palette(10).map(|c| c / 2), palette(10), halo)
            }
        }
        _ => {
            // Waves of two colours, each crest edged in foam.
            let phase = fy * 5.0 + (fx * 9.0 + f32::from(v)).sin() * 0.4;
            let (a, b) = (palette(11), palette(12));
            let band = (phase as i32).rem_euclid(2) == 0;
            let (own, other) = if band { (a, b) } else { (b, a) };
            let t = phase.fract();
            if t > 0.86 { mix(own, [250, 250, 244], 0.55) } else { mix(own, other, t * 0.3) }
        }
    };
    let lit = if stroke > 0.0 { [255, 252, 240] } else { [18, 16, 22] };
    grain(mix(c, lit, stroke.abs() * 0.22), 0.03)
}

/// The back of every painting: bare boards on a stretcher.
fn back(x: i32, y: i32) -> Rgba {
    let edge = x.min(y).min(15 - x).min(15 - y);
    let c = if edge < 2 {
        mix(BOARD, [214, 178, 124], if edge == 0 { 0.1 } else { 0.35 })
    } else if x.rem_euclid(5) == 1 {
        mix(BOARD, [40, 28, 18], 0.55)
    } else {
        mix(BOARD, [60, 42, 26], hash(x / 5, y / 4, 0xB4C) * 0.3)
    };
    shade(c, 1.0 + (hash(x, y / 2, 0x3E) - 0.5) * 0.14)
}

/// A frame's board, a hide stretched on it; the glow frame's in glow ink.
fn backing(c: Rgb, x: i32, y: i32) -> Rgba {
    let blotch = cloud(x as f32, y as f32, 4.0, 0x1F2);
    let stitch = (x == 3 || x == 12 || y == 3 || y == 12) && (x + y) % 3 == 0;
    let c = mix(c, [30, 24, 20], blotch * 0.3);
    shade(if stitch { mix(c, [236, 220, 190], 0.3) } else { c }, 1.0 + (hash(x, y, 0x61) - 0.5) * 0.14)
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    let (w, h) = (img.w as i32, img.h as i32);
    for y in 0..h {
        for x in 0..w {
            let c = match t {
                skins::ITEM_FRAME => backing(BACKING, x, y),
                skins::GLOW_ITEM_FRAME => backing(GLOW_BACKING, x, y),
                skins::PAINTING_BACK => back(x, y),
                _ => canvas((t - skins::PAINTING) as u8, w, h, x, h - 1 - y),
            };
            img.set(x, y, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::decor::PAINTINGS;

    /// Every variant's picture is more than its frame, and its own.
    #[test]
    fn every_painting_has_a_picture() {
        for (v, (name, w, h, _)) in PAINTINGS.iter().enumerate() {
            let img = &skins::textures()[usize::from(skins::PAINTING) + v];
            assert_eq!((img.w, img.h), (usize::from(*w) * 16, usize::from(*h) * 16), "{name}");
            let inside = (2..img.h as i32 - 2).flat_map(|y| (2..img.w as i32 - 2).map(move |x| (x, y)));
            let colours: std::collections::HashSet<Rgba> = inside.map(|(x, y)| img.get(x, y)).collect();
            assert!(colours.len() > 40, "{name}: {} colours", colours.len());
            assert!(img.px.iter().all(|p| p[3] == 255), "{name} has a hole");
        }
    }
}
