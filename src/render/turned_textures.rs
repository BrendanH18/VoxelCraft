//! v1.14 Track 1's original art (`world::turned_blocks::t`, layers
//! 5670..5676): the green stems the petals' model stands on, deepslate's
//! cut end, and the sides of deepslate, muddy mangrove roots and barrels
//! with their grain turned to run across, for blocks lying on their side.

use super::{Rgba, SIZE, points, rnd, shade, voronoi};
use crate::world::block::tex;
use crate::world::overworld_blocks::t as ob;
use crate::world::turned_blocks::t;

pub(super) fn owns(layer: u16) -> bool {
    (t::FIRST..t::END).contains(&layer)
}

pub(super) fn pixel(layer: u16, x: usize, y: usize) -> Rgba {
    match layer {
        t::DEEPSLATE_TOP => deepslate_top(x, y),
        t::DEEPSLATE_TURNED => super::pixel(tex::DEEPSLATE, y, x),
        t::MUDDY_ROOTS_TURNED => muddy_roots_side(y, x),
        t::BARREL_TURNED => super::pixel(tex::VILLAGE + 3 * 3, y, x),
        _ => stem(layer, y),
    }
}

/// A stem: the model reads rows 4 to 7 of the first column, from under the
/// bloom down to the ground. The rest of the tile carries the same rows, so
/// a stem keeps its colour in every smaller mip.
fn stem(layer: u16, y: usize) -> Rgba {
    let light = match y {
        0..=4 => 1.12,
        5 => 0.98,
        _ => 0.82,
    };
    shade(if layer == t::PINK_PETALS_STEM { [84, 140, 56] } else { [92, 144, 54] }, light)
}

/// Deepslate's cut end: plates broken across the grain, each a shade of
/// its own and lit at its upper left, with dark seams between them.
fn deepslate_top(x: usize, y: usize) -> Rgba {
    const PLATES: [[u8; 3]; 4] = [[60, 60, 66], [68, 68, 75], [76, 76, 83], [70, 70, 77]];
    let pts = points(t::DEEPSLATE_TOP, 9);
    let (near, next, plate) = voronoi(x, y, &pts);
    if next - near < 0.75 {
        return shade([46, 46, 52], 0.95 + rnd(t::DEEPSLATE_TOP, x, y, 1) * 0.15);
    }
    let (px, py) = pts[plate];
    // Which side of its plate the texel is on, across the wrapped edges.
    let side = |a: usize, b: f32| (a as f32 + 0.5 - b + 1.5 * SIZE as f32) % SIZE as f32 - SIZE as f32 / 2.0;
    let light = if side(x, px) + side(y, py) < -1.5 { 1.12 } else { 1.0 };
    shade(PLATES[plate % PLATES.len()], light * (0.95 + rnd(t::DEEPSLATE_TOP, x, y, 2) * 0.1))
}

/// Mud, as the mud block's.
fn mud(layer: u16, x: usize, y: usize) -> Rgba {
    shade([60, 57, 60], 0.9 + rnd(layer, x, y, 0) * 0.2)
}

const ROOT: [u8; 3] = [104, 80, 54];

/// Muddy mangrove roots from the side: roots two texels thick running down
/// through the mud, swaying one texel and back within the tile, each lit on
/// its left, with a few thin ones crossing between them.
pub(super) fn muddy_roots_side(x: usize, y: usize) -> Rgba {
    const SWAY: [usize; SIZE] = [0, 0, 1, 1, 2, 2, 2, 1, 1, 0, 0, 0, 1, 1, 1, 0];
    // Where each root starts and how far down the sway it begins.
    const ROOTS: [(usize, usize); 4] = [(0, 0), (4, 6), (8, 11), (12, 3)];
    for (at, phase) in ROOTS {
        let left = (at + SWAY[(y + phase) % SIZE]) % SIZE;
        if x == left || x == (left + 1) % SIZE {
            let light = if x == left { 1.12 } else { 0.82 };
            return shade(ROOT, light * (0.93 + rnd(ob::MUDDY_ROOTS_SIDE, x, y, 3) * 0.14));
        }
    }
    // Thin roots slant from one thick root to the next.
    let crossing = |x0: usize, y0: usize| (0..4).any(|i| x == (x0 + i) % SIZE && y == (y0 + i / 2) % SIZE);
    if crossing(2, 3) || crossing(9, 8) || crossing(14, 12) {
        return shade(ROOT, 0.72);
    }
    mud(ob::MUDDY_ROOTS_SIDE, x, y)
}

/// Their cut end: the same roots end on, pale at the heart inside a dark
/// bark, packed in mud.
pub(super) fn muddy_roots_top(x: usize, y: usize) -> Rgba {
    const ENDS: [(i32, i32, i32); 7] =
        [(2, 2, 2), (8, 1, 1), (13, 4, 2), (6, 7, 2), (1, 11, 1), (11, 11, 2), (5, 14, 1)];
    for (cx, cy, r) in ENDS {
        // Wrapped, so ends on the tile's edge are whole across two blocks.
        let near = |a: usize, c: i32| (a as i32 - c + 24).rem_euclid(SIZE as i32) - 8;
        let (dx, dy) = (near(x, cx), near(y, cy));
        let d = dx * dx + dy * dy;
        if d <= r * r {
            let bark = r == 2 && d >= 4 || r == 1 && d == 1;
            let light = if dx + dy < 0 { 1.1 } else { 0.9 };
            return if bark { shade([84, 64, 44], light) } else { shade([146, 116, 78], light) };
        }
    }
    mud(ob::MUDDY_ROOTS_TOP, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(layer: u16) -> Vec<Rgba> {
        (0..SIZE * SIZE).map(|i| super::super::pixel(layer, i % SIZE, i / SIZE)).collect()
    }

    #[test]
    fn every_layer_is_drawn_solid_and_shaded() {
        for layer in t::FIRST..t::END {
            let px = tile(layer);
            assert!(px.iter().all(|p| p[3] == 255), "layer {layer} has holes");
            let shades: std::collections::BTreeSet<_> = px.iter().collect();
            assert!(shades.len() >= 3, "layer {layer} is flat");
            assert!(!px.contains(&[248, 0, 248, 255]), "layer {layer} is missing");
        }
    }

    /// Java turns the same texture on a block lying down
    /// (`cube_column_horizontal`), so the turned side is the side with its
    /// axes swapped.
    #[test]
    fn a_turned_side_is_the_upright_one_with_its_axes_swapped() {
        for (upright, turned) in [
            (tex::DEEPSLATE, t::DEEPSLATE_TURNED),
            (ob::MUDDY_ROOTS_SIDE, t::MUDDY_ROOTS_TURNED),
            (tex::VILLAGE + 9, t::BARREL_TURNED),
        ] {
            let (a, b) = (tile(upright), tile(turned));
            assert_ne!(a, b, "layer {upright} has a grain");
            for i in 0..SIZE * SIZE {
                assert_eq!(a[i], b[i % SIZE * SIZE + i / SIZE], "layer {turned} at {i}");
            }
        }
    }

    /// The petals' stems are green, so the biome's grass colour tints them
    /// (`shader mode 1` takes green texels alone).
    #[test]
    fn stems_are_green() {
        for layer in [t::PINK_PETALS_STEM, t::WILDFLOWERS_STEM] {
            assert!(tile(layer).iter().all(|p| p[1] > p[0] && p[1] > p[2]), "layer {layer}");
        }
    }

    /// A resource pack's picture is turned for each layer where the game's own
    /// is, and a texture's first layer, which pack models and mods' pictures
    /// take, has it upright.
    #[test]
    fn a_packs_picture_lies_as_the_games_own_does() {
        use crate::world::block::tex::ITEM_BASE;
        use voxelcraft::resource_pack::textures::{Lay, Target, map};
        let mut turned = 0;
        for (name, texture) in &map().textures {
            let block = |t: &Target| match *t {
                Target::Layer(layer) if u32::from(layer) < u32::from(ITEM_BASE) => Some(layer),
                _ => None,
            };
            let layers: Vec<u16> = texture.targets.iter().filter_map(block).collect();
            let Some((&first, rest)) = layers.split_first() else { continue };
            assert_eq!(Lay::of(first), Lay::Upright, "{name} on {first}");
            let upright = tile(first);
            for &layer in rest {
                let own = tile(layer);
                let swapped = (0..SIZE * SIZE).all(|i| own[i] == upright[i % SIZE * SIZE + i / SIZE]);
                let hanging = (0..SIZE * SIZE).all(|i| own[i] == upright[(SIZE - 1 - i / SIZE) * SIZE + i % SIZE]);
                if (swapped || hanging) && own != upright {
                    assert_ne!(Lay::of(layer), Lay::Upright, "{name} on {layer}");
                    turned += 1;
                }
            }
        }
        assert!(turned >= 25, "{turned} layers hold their picture turned");
    }
}
