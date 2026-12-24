//! Original 16-pixel art for the map-making tools. Barrier, light and
//! structure void use their own silhouettes. Structure and jigsaw plates
//! are opaque on every face, with matching rivets at the corners.

use super::{Rgba, rnd, shade};
use crate::world::technical_blocks::t;

pub(super) fn pixel(layer: u16, x: usize, y: usize) -> Rgba {
    let (u, v) = (x.min(15 - x), y.min(15 - y));
    match layer {
        t::BARRIER => {
            // A striped diagonal beam across a red octagonal frame.
            let rim = u.min(v).min((u + v).saturating_sub(4) / 2);
            if u + v < 4 {
                return [0; 4];
            }
            let stripe = x.abs_diff(y);
            if rim >= 3 && stripe > 2 {
                return [0; 4];
            }
            if rim == 0 || (rim >= 3 && stripe == 2) {
                return [108, 28, 52, 255];
            }
            if stripe <= 1 && (x + y) % 10 < 4 {
                return [255, 230, 192, 255];
            }
            if x + y < 15 { [255, 85, 67, 255] } else { [226, 43, 60, 255] }
        }
        t::VOID => {
            // Four open corners and an empty diamond at the cursor.
            if u.max(v) < 6 && u.min(v) < 3 {
                return match u.min(v) {
                    0 => [71, 33, 90, 255],
                    1 => [255, 181, 236, 255],
                    _ => [196, 75, 171, 255],
                };
            }
            match u + v {
                10 => [83, 39, 111, 255],
                11 => [248, 121, 202, 255],
                _ => [0; 4],
            }
        }
        t::LIGHT..t::STRUCTURE => light((layer - t::LIGHT) as usize, x, y, u, v),
        _ => {
            let frame = if layer < t::FRONT { [121, 105, 155] } else { [68, 123, 136] };
            if u == 1 && v == 1 {
                return [226, 223, 201, 255];
            }
            let grain = 0.94 + rnd(layer, x, y, 0) * 0.12;
            match u.min(v) {
                0 => shade(frame, 0.46 * grain),
                1 => shade(frame, if x + y < 15 { 1.4 } else { 0.85 }),
                2 => shade(frame, grain),
                3 => shade(frame, 0.38 * grain),
                _ if layer < t::FRONT => structure(layer, x - 4, y - 4, grain),
                _ => connector(layer, u - 4, v - 4, grain),
            }
        }
    }
}

// The five rows of each numeral, three bits across.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

fn light(level: usize, x: usize, y: usize, u: usize, v: usize) -> Rgba {
    // A numbered lamp, with a dark glass face and a brass base.
    let lit = level != 0;
    if y >= 13 {
        return match (u, y) {
            (0..=4, _) | (5, 15) => [0; 4],
            (_, 13) => [240, 184, 86, 255],
            (_, 14) => [151, 100, 64, 255],
            _ => [75, 54, 54, 255],
        };
    }
    if u == 0 || u + v < 5 {
        return [0; 4];
    }
    if u == 1 || y == 0 || y == 12 || u + v == 5 {
        return if lit { [189, 110, 44, 255] } else { [56, 69, 94, 255] };
    }
    if u == 2 || y == 1 || y == 11 || u + v == 6 {
        return if lit { [255, 224, 108, 255] } else { [158, 182, 199, 255] };
    }
    if (4..=8).contains(&y) {
        let digit = |n: usize, left| (left..left + 3).contains(&x) && DIGITS[n][y - 4] & (4 >> (x - left)) != 0;
        if (level >= 10 && digit(1, 4)) || digit(level % 10, if level >= 10 { 8 } else { 6 }) {
            return [255, 255, 224, 255];
        }
    }
    if u == 4 && y == 3 { [77, 129, 154, 255] } else { [31, 48, 78, 255] }
}

fn structure(layer: u16, x: usize, y: usize, grain: f32) -> Rgba {
    // An arrow into a tray, an arrow out, corner marks, data columns.
    const GLYPHS: [[u8; 8]; 4] = [
        [24, 24, 90, 60, 24, 0, 129, 255],
        [24, 60, 90, 24, 24, 0, 129, 255],
        [231, 129, 129, 0, 0, 129, 129, 231],
        [0, 6, 6, 54, 54, 246, 246, 0],
    ];
    let mode = (layer - t::STRUCTURE) as usize;
    let light = [[108, 245, 210], [255, 203, 95], [246, 132, 178], [158, 182, 255]][mode];
    if GLYPHS[mode][y] & (128 >> x) != 0 { shade(light, grain) } else { shade([47, 38, 75], grain) }
}

fn connector(layer: u16, u: usize, v: usize, grain: f32) -> Rgba {
    let accent = match layer {
        t::FRONT => (u == 3 || v == 3).then_some([119, 248, 221]),
        t::BACK => (u.min(v) == 1).then_some([209, 133, 74]),
        t::TOP => (u + v == 3 || u + v == 4).then_some([255, 215, 122]),
        _ => (u == v).then_some([98, 150, 160]),
    };
    shade(accent.unwrap_or([36, 62, 80]), grain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_blocks_have_distinct_sprites_with_the_right_coverage() {
        let mut seen = std::collections::HashSet::new();
        for layer in t::BARRIER..t::END {
            let pixels: Vec<_> = (0..256).map(|i| super::super::pixel(layer, i % 16, i / 16)).collect();
            assert!(pixels.iter().any(|p| p[3] == 255));
            assert_eq!(pixels.iter().any(|p| p[3] == 0), layer < t::STRUCTURE, "layer {layer}");
            assert!(seen.insert(pixels), "duplicate layer {layer}");
        }
    }
}
