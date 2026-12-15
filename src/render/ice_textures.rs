//! Original procedural textures of v1.9 Track 2 (`world::ice_blocks::t`,
//! layers 5553..5571): icicles of each thickness pointing up and down, an
//! attached icicle's frost shell, the ice crystal standing and hanging, and
//! brittle ice's four crack ages. Every pattern is drawn here; nothing is
//! copied.

use super::{Rgba, rnd, shade};
use crate::world::ice_blocks::t;

const CLEAR: Rgba = [0, 0, 0, 0];
/// Pale, glassy ice; the core of an icicle is whiter than its rim.
const ICE_CORE: [u8; 3] = [236, 246, 255];
const ICE_RIM: [u8; 3] = [150, 194, 246];
const CRYSTAL: [u8; 3] = [178, 226, 255];
const CRYSTAL_EDGE: [u8; 3] = [112, 170, 238];
const BRITTLE: [u8; 3] = [196, 222, 252];
const BRITTLE_CRACK: [u8; 3] = [246, 252, 255];

/// Whether `layer` is one of Track 2's.
pub(super) fn owns(layer: u16) -> bool {
    (t::ICICLE_UP..t::END).contains(&layer)
}

pub(super) fn pixel(layer: u16, x: usize, y: usize) -> Rgba {
    let r = rnd(layer, x, y, 0);
    match layer {
        l if (t::ICICLE_UP..t::ICICLE_UP + 5).contains(&l) => icicle(l - t::ICICLE_UP, x, y, r),
        // Pointing down: the same drawing upside down.
        l if (t::ICICLE_DOWN..t::ICICLE_DOWN + 5).contains(&l) => icicle(l - t::ICICLE_DOWN, x, 15 - y, r),
        t::ICICLE_SIDE => frost(layer, x, y, r, true),
        t::ICICLE_TOP => frost(layer, x, y, r, false),
        t::CRYSTAL_UP => crystal(layer, x, y, r),
        t::CRYSTAL_DOWN => crystal(layer, x, 15 - y, r),
        l if (t::BRITTLE..t::BRITTLE + 4).contains(&l) => brittle(layer, l - t::BRITTLE, x, y, r),
        _ => [255, 0, 255, 255],
    }
}

/// An icicle pointing up (`y` 0 is the top), `thickness` in
/// `overworld_blocks::Thickness` order: 0 tip, 1 tip merge, 2 frustum,
/// 3 middle, 4 base. A narrow white core runs down a bluer, translucent rim,
/// with a few frozen ridges across it.
fn icicle(thickness: u16, x: usize, y: usize, r: f32) -> Rgba {
    let half = match thickness {
        0 if y < 5 => return CLEAR,
        0 => 0.6 + (y - 5) as f32 * 0.16,
        1 => 1.2,
        2 => 1.8 + y as f32 * 0.1,
        3 => 3.2,
        _ => 4.2 + y as f32 * 0.09,
    };
    let dx = (x as f32 - 7.5).abs();
    if dx > half {
        return CLEAR;
    }
    let edge = (dx / half.max(0.5)).min(1.0);
    let ridge = (y + x / 3).is_multiple_of(5) && edge < 0.9;
    let base = mix(ICE_CORE, ICE_RIM, edge * edge);
    let mut px = shade(base, if ridge { 0.9 } else { 0.95 + r * 0.08 });
    px[3] = (235.0 - edge * 70.0) as u8;
    px
}

/// The frost an attached icicle grows on: a ragged white crust at the top
/// edge of the side plates (`#side`), and a whole sheet of it for the plate
/// at the icicle's root (`#top`). v1.12 Track 7: every texel drawn is
/// opaque, as in Java's `icicle_side` (cut out) and `icicle_top` (solid,
/// which puts the root plate in the opaque pass, as
/// `ChunkSectionLayer.byTransparency` does Java's).
fn frost(layer: u16, x: usize, y: usize, r: f32, side: bool) -> Rgba {
    let lumps = rnd(layer, x / 2, y / 2, 3);
    if side {
        let depth = 2 + (rnd(layer, x, 0, 4) * 3.0) as usize;
        if y > depth {
            return CLEAR;
        }
    }
    let mut px = shade(mix(ICE_CORE, ICE_RIM, lumps * 0.5), 0.94 + r * 0.1);
    px[3] = 255;
    px
}

/// Three ice shards standing on the bottom edge (`y` 15), the middle one the
/// tallest, each with a bright face and a darker one.
fn crystal(layer: u16, x: usize, y: usize, r: f32) -> Rgba {
    let _ = layer;
    // (centre, height, half-width at the foot)
    const SHARDS: [(f32, f32, f32); 3] = [(4.0, 9.0, 2.2), (8.0, 14.0, 2.8), (12.0, 8.0, 2.0)];
    let fx = x as f32;
    let up = (15 - y) as f32;
    for &(centre, height, foot) in SHARDS.iter().rev() {
        if up > height {
            continue;
        }
        let half = foot * (1.0 - up / (height + 1.0)) + 0.3;
        let d = fx - centre;
        if d.abs() <= half {
            let lit = if d < 0.0 { 1.0 } else { 0.82 };
            let rim = d.abs() + 0.7 > half;
            let base = if rim { CRYSTAL_EDGE } else { CRYSTAL };
            let mut px = shade(base, lit * (0.94 + r * 0.1));
            px[3] = if rim { 240 } else { 215 };
            return px;
        }
    }
    CLEAR
}

/// Brittle ice at `age` 0 to 3: clear, pale ice whose white cracks spread
/// from the centre with each age.
fn brittle(layer: u16, age: u16, x: usize, y: usize, r: f32) -> Rgba {
    let cloud = rnd(layer - age, x / 3, y / 3, 7);
    let mut px = shade(BRITTLE, 0.9 + cloud * 0.1 + r * 0.04);
    px[3] = 150 + (cloud * 40.0) as u8;
    if crack(age, x, y) {
        px = shade(BRITTLE_CRACK, 0.96 + r * 0.04);
        px[3] = 230;
    }
    px
}

/// A crack line: its start, its step per texel and its length.
type Line = ((i32, i32), (i32, i32), i32);

/// Whether `(x, y)` lies on one of the cracks drawn by `age`: each age adds
/// a pair of jagged lines out from the centre.
fn crack(age: u16, x: usize, y: usize) -> bool {
    // Each line: a start, a step per texel and a length.
    const LINES: [Line; 8] = [
        ((7, 8), (1, -1), 6),
        ((8, 7), (-1, 1), 6),
        ((7, 7), (-1, -1), 7),
        ((8, 8), (1, 1), 6),
        ((4, 4), (1, 0), 3),
        ((11, 11), (0, 1), 4),
        ((7, 8), (-1, 0), 7),
        ((8, 8), (0, -1), 7),
    ];
    let count = 2 * age as usize;
    LINES[..count].iter().any(|&((sx, sy), (dx, dy), len)| {
        (0..len).any(|i| {
            // A one-texel jog every third step keeps the line jagged.
            let jog = if i % 3 == 2 { 1 } else { 0 };
            let (px, py) = (sx + dx * i + jog * dy.abs(), sy + dy * i + jog * dx.abs());
            px == x as i32 && py == y as i32
        })
    })
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layer_is_drawn_and_cracks_grow_with_age() {
        for layer in t::ICICLE_UP..t::END {
            let opaque = (0..16).flat_map(|y| (0..16).map(move |x| (x, y))).filter(|&(x, y)| pixel(layer, x, y)[3] > 0);
            assert!(opaque.count() > 4, "layer {layer} draws something");
            assert_ne!(pixel(layer, 0, 0), [255, 0, 255, 255]);
        }
        let cracked =
            |age| (0..16).flat_map(|y| (0..16).map(move |x| (x, y))).filter(|&(x, y)| crack(age, x, y)).count();
        assert_eq!(cracked(0), 0);
        assert!(cracked(1) < cracked(2) && cracked(2) < cracked(3));
    }

    /// v1.12 Track 7: the frost shell's textures have Java's alpha classes:
    /// the root plate's `#top` is solid (it draws in the opaque pass) and
    /// the side plates' `#side` cut out, with no texel in between.
    #[test]
    fn frost_is_solid_on_top_and_cut_out_on_the_sides() {
        let texels = |layer: u16| (0..16).flat_map(move |y| (0..16).map(move |x| pixel(layer, x, y)[3]));
        assert!(texels(t::ICICLE_TOP).all(|a| a == 255));
        assert!(texels(t::ICICLE_SIDE).all(|a| a == 0 || a == 255));
        assert!(texels(t::ICICLE_SIDE).any(|a| a == 0));
    }
}
