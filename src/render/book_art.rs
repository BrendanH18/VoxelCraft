//! v1.0 R17c: the open book's painted image for the book screens, in the
//! layout of Java's `textures/gui/book.png` (the cover from x 20 to 165 and
//! y 1 to 180, the page inside it) and in its colours, painted here: grained
//! leather with a dark rim, aged paper with a fibrous grain, a stitched
//! binding down the left of the page and the page's bottom right corner
//! curling up. Original art, not Mojang's.

use super::ui::ImageRect;

/// Where the book sits in the UI image atlas: the cover's 146 × 180.
pub const BOOK_RECT: ImageRect = ImageRect { x: 0, y: 512, w: 146, h: 180 };
/// The image's top left in `book.png`'s pixels.
pub const BOOK_ORIGIN: (f32, f32) = (20.0, 1.0);

/// A stable hash of a pixel and a channel, 0..1.
fn noise(x: i32, y: i32, stream: u32) -> f32 {
    let mut h =
        (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ stream.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Noise smoothed over `cell`-pixel blocks (bilinear), for broad patches.
fn smooth(x: i32, y: i32, cell: i32, stream: u32) -> f32 {
    let (cx, cy) = (x.div_euclid(cell), y.div_euclid(cell));
    let (fx, fy) = ((x.rem_euclid(cell)) as f32 / cell as f32, (y.rem_euclid(cell)) as f32 / cell as f32);
    let n = |dx, dy| noise(cx + dx, cy + dy, stream);
    let top = n(0, 0) * (1.0 - fx) + n(1, 0) * fx;
    let bottom = n(0, 1) * (1.0 - fx) + n(1, 1) * fx;
    top * (1.0 - fy) + bottom * fy
}

fn rgb(hex: u32) -> [f32; 3] {
    [(hex >> 16 & 0xFF) as f32, (hex >> 8 & 0xFF) as f32, (hex & 0xFF) as f32]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The painted book, `BOOK_RECT.w` × `BOOK_RECT.h` sRGB pixels with alpha
/// (rows top to bottom).
pub fn book() -> Vec<u8> {
    let (w, h) = (BOOK_RECT.w as i32, BOOK_RECT.h as i32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    // The page's box inside the cover, and the curl's size at its corner.
    let (px0, py0, px1, py1) = (6, 4, 141, 171);
    let curl = 13;
    for y in 0..h {
        for x in 0..w {
            let colour = pixel(x, y, (w, h), (px0, py0, px1, py1), curl);
            let i = ((y * w + x) * 4) as usize;
            if let Some(c) = colour {
                out[i..i + 3].copy_from_slice(&c.map(|v| v.round().clamp(0.0, 255.0) as u8));
                out[i + 3] = 255;
            }
        }
    }
    out
}

/// One pixel of the book, or `None` outside its rounded corners.
fn pixel(
    x: i32,
    y: i32,
    (w, h): (i32, i32),
    (px0, py0, px1, py1): (i32, i32, i32, i32),
    curl: i32,
) -> Option<[f32; 3]> {
    // The cover's corners are cut two pixels round, a pixel each side.
    let corner = |cx: i32, cy: i32| cx + cy < 2;
    if corner(x, y) || corner(w - 1 - x, y) || corner(x, h - 1 - y) || corner(w - 1 - x, h - 1 - y) {
        return None;
    }
    let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
    let inside_page = x >= px0 && x <= px1 && y >= py0 && y <= py1;
    if !inside_page {
        return Some(leather(x, y, edge, (w, h)));
    }
    // The curl: past the diagonal the cover shows; along it the folded
    // paper's back, shaded toward the crease.
    let (dx, dy) = (px1 - x, py1 - y);
    if dx + dy < curl {
        if dx + dy < curl - 5 {
            return Some(leather(x, y, edge, (w, h)));
        }
        let t = (curl - (dx + dy)) as f32 / 5.0;
        let fold = mix(rgb(0xE9DCBA), rgb(0xA68B6E), t * 0.8 + noise(x, y, 9) * 0.15);
        return Some(fold);
    }
    if dx + dy == curl || dx + dy == curl + 1 {
        // The crease's shadow on the page.
        return Some(mix(rgb(0xD0BE9D), rgb(0xC5B091), noise(x, y, 10)));
    }
    // The page's rim: a tan edge, a lighter line, then paper.
    let from_page_edge = (x - px0).min(y - py0).min(px1 - x).min(py1 - y);
    if from_page_edge == 0 {
        return Some(mix(rgb(0xD1BFA1), rgb(0xC2AD8D), noise(x, y, 3) * 0.6));
    }
    if from_page_edge == 1 {
        return Some(mix(rgb(0xF9EED0), rgb(0xECE0C0), noise(x, y, 4) * 0.7));
    }
    Some(paper(x, y, from_page_edge, x - px0))
}

/// The leather: three tones from the dark rim in, grained, a little
/// lighter where it is worn and darker toward the bottom and right.
fn leather(x: i32, y: i32, edge: i32, (w, h): (i32, i32)) -> [f32; 3] {
    if edge == 0 {
        return rgb(0x1C0F00);
    }
    let band = match edge {
        1 => rgb(0x4C1A0B),
        2 => rgb(0x652816),
        _ => rgb(0x75321E),
    };
    let grain = noise(x, y, 1) - 0.5;
    let patch = smooth(x, y, 5, 2) - 0.5;
    let worn = mix(band, rgb(0x7C3722), (patch * 1.6).max(0.0));
    let shade = if x > w - 5 || y > h - 5 { 0.88 } else { 1.0 };
    let c = mix(worn, rgb(0x4C1A0B), (-grain * 0.5).max(0.0));
    c.map(|v| (v * shade + grain * 10.0).clamp(0.0, 255.0))
}

/// The paper: warm off-white with fibres and patches, yellowing toward
/// its edges, the binding's fold and stitches down its left side.
fn paper(x: i32, y: i32, from_edge: i32, from_left: i32) -> [f32; 3] {
    // The stitches: red dashes 4 long every 8, two columns wide.
    if (2..4).contains(&from_left) && (6..160).contains(&y) && y % 8 < 4 {
        let dark = from_left == 3 || y % 8 == 3;
        return if dark { rgb(0xA11F18) } else { mix(rgb(0xC3251D), rgb(0xC83129), noise(x, y, 5)) };
    }
    let fibre = noise(x, y, 6);
    let patch = smooth(x, y, 6, 7) * 0.7 + smooth(x, y, 2, 11) * 0.3;
    let mut c = mix(rgb(0xFAF2E0), rgb(0xFFFBF1), patch);
    if fibre > 0.86 {
        c = mix(c, rgb(0xF1E6CC), 0.7);
    } else if fibre < 0.08 {
        c = mix(c, rgb(0xFFFDF6), 0.9);
    }
    // The binding's fold and the yellowing near the edges.
    if (4..7).contains(&from_left) {
        c = mix(c, rgb(0xF1E2B8), 0.55 - (from_left - 4) as f32 * 0.15);
    }
    let age = (1.0 - from_edge as f32 / 7.0).max(0.0);
    mix(c, rgb(0xF1E2B8), age * 0.5 * (0.6 + smooth(x, y, 3, 8) * 0.8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_book_is_painted_in_its_layout() {
        let img = book();
        let (w, h) = (BOOK_RECT.w as usize, BOOK_RECT.h as usize);
        assert_eq!(img.len(), w * h * 4);
        let at = |x: usize, y: usize| &img[(y * w + x) * 4..(y * w + x) * 4 + 4];
        // Cut corners, the dark rim, then leather and paper.
        assert_eq!(at(0, 0)[3], 0);
        assert_eq!(at(0, 50), [0x1C, 0x0F, 0x00, 255]);
        assert!(at(3, 50)[0] > at(3, 50)[2] && at(3, 50)[0] < 0xA0, "leather");
        let page = at(70, 90);
        assert!(page.iter().take(3).all(|&v| v > 0xC8), "paper: {page:?}");
        // The paper isn't one flat colour.
        let distinct: std::collections::BTreeSet<_> = (40..120).map(|x| at(x, 90)[..3].to_vec()).collect();
        assert!(distinct.len() > 8, "{}", distinct.len());
        // A stitch in red down the binding.
        let stitch = at(6 + 2, 8);
        assert!(stitch[0] > 0x90 && stitch[1] < 0x40, "{stitch:?}");
        // The curl at the page's bottom right shows the cover.
        assert!(at(141, 171)[0] < 0xA0);
    }
}
