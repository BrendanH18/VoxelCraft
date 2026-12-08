//! v1.1 Track 7 (owner decision 9, 2026-12-01): the 32 × 32 texture page,
//! for art that Java 26.3 lays out natively at 32 × 32, so its regions are
//! sampled at Java's density rather than at half of it in a 16 × 16 layer.
//! Renderers address the page's layer `index` as
//! [`tex::big_layer`](crate::world::block::tex::big_layer)`(index)`, from
//! [`tex::BIG_BASE`](crate::world::block::tex::BIG_BASE) on, past every
//! block layer and item icon; the block model pass (`block_model.wgsl`)
//! and the UI (`overlay.wgsl`) sample it.
//!
//! It holds the signs' and hanging signs' textures (`<wood>_sign`,
//! `<wood>_hanging_sign`, 32 × 32 in the jar) for the thirteen woods in
//! `world::wood::Kind` order, standing then hanging ([`sign_layer`]):
//! original art laid out where the jar's sign models
//! (`template_sign_rot_*`, `template_wall_sign`, `template_hanging_sign_*`,
//! `template_attached_hanging_sign_*`, `template_wall_hanging_sign`)
//! sample each texture, in texels of the 32 × 32 texture:
//!
//! - **Standing and wall signs:** the board's front `[0, 2, 24, 14]` and
//!   back `[0, 16, 24, 28]`, its east and west edges `[24, 2, 26, 14]` and
//!   `[24, 16, 26, 28]`, top `[0, 0, 24, 2]` and bottom `[0, 28, 24, 30]`;
//!   the post's four sides `[28, 0, 32, 14]` and `[28, 16, 32, 30]` and
//!   its foot `[28, 30, 30, 32]`.
//! - **Hanging signs:** the board's west, south, east and north faces
//!   along `[0, 16, 32, 26]`, its top `[2, 14, 16, 16]` and bottom
//!   `[2, 26, 16, 28]`; the attached sign's V of chains `[20, 0, 32, 6]`,
//!   the hanging chains' links `[22, 7, 25, 13]` and `[28, 8, 31, 12]`;
//!   the wall sign's bar `[0, 0, 20, 13]` (top, sides, ends, underside).

use crate::world::block::tex;

/// The page's texture size.
pub const SIZE: usize = 32;
/// Mip levels: 32, 16, 8, 4, 2, 1.
pub const MIP_LEVELS: u32 = 6;

/// The first sign texture: `<wood>_sign` then `<wood>_hanging_sign` for
/// each wood.
pub const SIGNS: u16 = 0;
pub const SIGNS_END: u16 = SIGNS + 26;
/// v1.7 Track 4 (DEF-05, reserved 2026-12-07): the resource packs'
/// high-resolution textures, 128 layers the game leaves clear and the
/// packs fill ([`crate::resource_pack::textures::Target::Big`]).
pub const PACK: u16 = 42;
pub const PACK_END: u16 = 170;
/// Layers in the page (26..42 are clear until something takes them).
pub const LAYERS: u32 = PACK_END as u32;

/// The page layer of a wood's sign texture (`hanging` for the hanging
/// sign's), as renderers address it.
pub const fn sign_layer(wood: u8, hanging: bool) -> u16 {
    tex::big_layer(SIGNS + wood as u16 * 2 + hanging as u16)
}

/// Bytes the page takes on the GPU, every mip level included.
pub const fn gpu_bytes() -> usize {
    let mut level = 0;
    let mut bytes = 0;
    while level < MIP_LEVELS {
        bytes += (SIZE >> level) * (SIZE >> level) * 4;
        level += 1;
    }
    bytes * LAYERS as usize
}

const CLEAR: [u8; 4] = [0; 4];

fn grain(index: u16, x: usize, y: usize, stream: u64) -> f32 {
    crate::world::noise::hash_f(x as i32, y as i32, index as i32, 0x5164 ^ stream)
}

fn shade(c: [u8; 3], f: f32) -> [u8; 4] {
    let c = c.map(|v| (f32::from(v) * f).clamp(0.0, 255.0) as u8);
    [c[0], c[1], c[2], 255]
}

/// A texel of the page's layer `index` (x across, y down, 0..32).
pub fn pixel(index: u16, x: usize, y: usize) -> [u8; 4] {
    if (SIGNS..SIGNS_END).contains(&index) {
        let i = usize::from(index - SIGNS);
        let (planks, stripped) = super::model_art::WOOD[i / 2];
        return if i.is_multiple_of(2) {
            standing_pixel(index, planks, x, y)
        } else {
            hanging_pixel(index, stripped, x, y)
        };
    }
    CLEAR
}

/// Planks laid across a board `w` by `h` texels, `(x, y)` inside it: a
/// darker frame, three boards split by seams, grain streaks along each
/// board and the odd knot.
fn board(index: u16, c: [u8; 3], x: usize, y: usize, w: usize, h: usize, stream: u64) -> [u8; 4] {
    if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
        let corner = (x == 0 || x + 1 == w) && (y == 0 || y + 1 == h);
        return shade(c, if corner { 0.66 } else { 0.74 } + grain(index, x, y, stream) * 0.06);
    }
    // Board rows inside the frame, three boards of near-equal height.
    let row = (y - 1) * 3 / (h - 2);
    let seam = y > 1 && (y - 2) * 3 / (h - 2) != row;
    if seam {
        return shade(c, 0.8 + grain(index, x, y, stream + 1) * 0.04);
    }
    // Streaks: runs along the board, offset per board.
    let run = grain(index, (x + row * 7) / 5, y, stream + 2);
    let streak = run > 0.72;
    let knot = {
        let kx = 4 + (grain(index, row, 0, stream + 3) * (w - 8) as f32) as usize;
        let ky = 1 + row * (h - 2) / 3 + (h - 2) / 6;
        y == ky && x.abs_diff(kx) <= 1 && grain(index, row, 1, stream + 4) > 0.45
    };
    let f = if knot {
        0.72
    } else if streak {
        0.88
    } else {
        0.95 + grain(index, x, y, stream + 5) * 0.08
    };
    shade(c, f)
}

/// Vertical grain down a post or a bar's end, `(x, y)` inside it.
fn post(index: u16, c: [u8; 3], x: usize, y: usize, stream: u64) -> [u8; 4] {
    let line = grain(index, x, y / 4, stream) > 0.7;
    shade(c, if line { 0.62 } else { 0.7 + grain(index, x, y, stream + 1) * 0.08 })
}

/// `<wood>_sign`.
fn standing_pixel(index: u16, planks: [u8; 3], x: usize, y: usize) -> [u8; 4] {
    match (x, y) {
        // The board's front and back, 24 × 12 each.
        (0..=23, 2..=13) => board(index, planks, x, y - 2, 24, 12, 0),
        (0..=23, 16..=27) => board(index, planks, x, y - 16, 24, 12, 10),
        // Its edges, top and bottom.
        (24..=25, 2..=13) | (24..=25, 16..=27) => shade(planks, 0.78 + grain(index, x, y / 3, 20) * 0.06),
        (0..=23, 0..=1) => shade(planks, if y == 0 { 0.92 } else { 0.84 } + grain(index, x / 3, y, 21) * 0.06),
        (0..=23, 28..=29) => shade(planks, if y == 28 { 0.7 } else { 0.64 } + grain(index, x / 3, y, 22) * 0.06),
        // The post: two sides a row, then its foot.
        (28..=31, 0..=13) | (28..=31, 16..=29) => {
            let side = if x < 30 { 1.0 } else { 0.9 };
            let p = post(index, planks, x, y, 30);
            let edge = x == 28 || x == 31;
            shade([p[0], p[1], p[2]], side * if edge { 0.9 } else { 1.0 })
        }
        (28..=29, 30..=31) => shade(planks, 0.6 + grain(index, x, y, 31) * 0.05),
        _ => CLEAR,
    }
}

/// An iron chain link texel, `(x, y)` inside a link `w` by `h`: a ring
/// round a dark middle.
fn link(x: usize, y: usize, w: usize, h: usize) -> [u8; 4] {
    let chain = [72, 76, 86];
    let ring = x == 0 || y == 0 || x + 1 == w || y + 1 == h;
    if ring { shade(chain, if x + y < (w + h) / 2 { 1.18 } else { 0.86 }) } else { shade(chain, 0.5) }
}

/// `<wood>_hanging_sign`.
fn hanging_pixel(index: u16, stripped: [u8; 3], x: usize, y: usize) -> [u8; 4] {
    match (x, y) {
        // The board: its south face (2-15) and north face (18-31), 14 × 10
        // each, the 2-texel ends between, then its top and bottom.
        (2..=15, 16..=25) => board(index, stripped, x - 2, y - 16, 14, 10, 40),
        (18..=31, 16..=25) => board(index, stripped, x - 18, y - 16, 14, 10, 50),
        (0..=1, 16..=25) | (16..=17, 16..=25) => post(index, stripped, x, y, 60),
        (2..=15, 14..=15) => shade(stripped, if y == 14 { 0.9 } else { 0.82 } + grain(index, x / 2, y, 61) * 0.06),
        (2..=15, 26..=27) => shade(stripped, if y == 26 { 0.7 } else { 0.64 } + grain(index, x / 2, y, 62) * 0.06),
        // The attached sign's chains: two runs of links across.
        (20..=31, 0..=5) => {
            let (u, v) = (x - 20, y);
            let k = u / 3;
            let (lu, lv) = (u % 3, if k.is_multiple_of(2) { v } else { (v + 3) % 6 });
            if lv < 4 { link(lu, lv, 3, 4) } else { CLEAR }
        }
        // The hanging chains' two links (front, then side-on).
        (22..=24, 7..=12) => link(x - 22, y - 7, 3, 6),
        (28..=30, 8..=11) => link(x - 28, y - 8, 3, 4),
        // The wall sign's bar: its top (0-15 by 0-3), front and back
        // (rows 4-5 and 7-8), ends (16-19) and underside (rows 9-12).
        (0..=15, 0..=3) => shade(stripped, 1.0 + grain(index, x / 3, y, 70) * 0.08 - if y == 0 { 0.0 } else { 0.04 }),
        (0..=15, 4..=5) | (0..=15, 7..=8) => post(index, stripped, y, x, 71),
        (16..=19, 4..=5) | (16..=19, 7..=8) => {
            let ring = x == 16 || x == 19 || y == 4 || y == 8;
            shade(stripped, if ring { 0.66 } else { 0.8 })
        }
        (0..=15, 9..=12) => shade(stripped, 0.62 + grain(index, x / 3, y, 72) * 0.06),
        _ => CLEAR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque(index: u16, x0: usize, y0: usize, x1: usize, y1: usize) -> bool {
        (y0..y1).all(|y| (x0..x1).all(|x| pixel(index, x, y)[3] == 255))
    }

    /// Every region the jar's sign models sample is drawn, opaque, for
    /// every wood; the hanging chain regions draw their links.
    #[test]
    fn sign_textures_fill_the_regions_javas_models_sample() {
        for wood in 0..13u8 {
            let s = SIGNS + u16::from(wood) * 2;
            for (x0, y0, x1, y1) in [
                (0, 2, 24, 14),
                (0, 16, 24, 28),
                (24, 2, 26, 14),
                (24, 16, 26, 28),
                (0, 0, 24, 2),
                (0, 28, 24, 30),
                (28, 0, 32, 14),
                (28, 16, 32, 30),
                (28, 30, 30, 32),
            ] {
                assert!(opaque(s, x0, y0, x1, y1), "sign {wood} [{x0}, {y0}, {x1}, {y1}]");
            }
            let h = s + 1;
            for (x0, y0, x1, y1) in [
                (0, 16, 32, 26),
                (2, 14, 16, 16),
                (2, 26, 16, 28),
                (0, 0, 16, 6),
                (0, 7, 16, 13),
                (16, 4, 20, 6),
                (16, 7, 20, 9),
            ] {
                assert!(opaque(h, x0, y0, x1, y1), "hanging sign {wood} [{x0}, {y0}, {x1}, {y1}]");
            }
            // The chains are cut out between their links.
            for (x0, y0, x1, y1) in [(20, 0, 32, 6), (22, 7, 25, 13), (28, 8, 31, 12)] {
                let drawn =
                    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| pixel(h, x, y)[3] == 255);
                assert!(
                    drawn.count() * 2 >= (x1 - x0) * (y1 - y0),
                    "hanging sign {wood} chain [{x0}, {y0}, {x1}, {y1}]"
                );
            }
            // Nothing is drawn where no model samples.
            assert_eq!(pixel(s, 27, 5)[3], 0);
            assert_eq!(pixel(h, 1, 30)[3], 0);
        }
        // Each wood's board is its own colour.
        assert_ne!(pixel(SIGNS, 5, 6), pixel(SIGNS + 2, 5, 6));
    }

    /// The page holds the 26 sign textures and v1.7 Track 4's 128 pack
    /// layers (42..170), past every item icon in the addresses renderers
    /// use, and costs 5,460 bytes a layer with its mips.
    #[test]
    fn the_page_is_addressed_past_the_item_icons() {
        assert_eq!(LAYERS, 170);
        assert_eq!(gpu_bytes(), 170 * 5460);
        assert_eq!(pixel(PACK, 5, 5), CLEAR);
        assert_eq!(sign_layer(0, false), tex::BIG_BASE);
        assert_eq!(tex::big_index(sign_layer(12, true)), Some(25));
        assert_eq!(tex::item_index(tex::BIG_BASE), None);
        assert_eq!(tex::big_index(tex::ITEM_BASE), None);
    }
}
