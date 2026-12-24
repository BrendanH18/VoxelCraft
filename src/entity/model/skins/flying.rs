//! v1.14 Track 19: the textures of what flies, one run after the last of
//! the rounds before ([`FIRST`]): the arrows, the trident, the llama's spit,
//! the fishing hook and the sheet of experience orbs, at Java's sizes and
//! paths, painted by [`paint`]. The models are in `entity::model::flying`;
//! the wind charge's sheet is [`super::projectiles`]'s.

use super::{Face, Image, Rgb, Rgba, Tex, TexBox, grain, hash, shade};

/// The first texture of this run, spelled out: a longer chain of numbers
/// each one more than the last is past what the compiler follows.
pub const FIRST: Tex = 538;
const _: () = assert!(FIRST == super::projectiles::LAST + 1);
pub const ARROW: Tex = FIRST;
pub const ARROW_TIPPED: Tex = ARROW + 1;
pub const ARROW_SPECTRAL: Tex = ARROW_TIPPED + 1;
pub const TRIDENT: Tex = ARROW_SPECTRAL + 1;
pub const LLAMA_SPIT: Tex = TRIDENT + 1;
pub const FISHING_HOOK: Tex = LLAMA_SPIT + 1;
pub const EXPERIENCE_ORB: Tex = FISHING_HOOK + 1;
/// The last texture of this run.
pub const LAST: Tex = EXPERIENCE_ORB;

/// Whether `t` is one of this run's.
pub const fn has(t: Tex) -> bool {
    t >= FIRST && t <= LAST
}

/// Each `LayerDefinition`'s size, and the pictures': the hook 8 × 8, the
/// orbs four rows of four 16 × 16 cells.
pub const fn size_of(t: Tex) -> [usize; 2] {
    match t {
        LLAMA_SPIT => [64, 32],
        FISHING_HOOK => [8, 8],
        EXPERIENCE_ORB => [64, 64],
        _ => [32, 32],
    }
}

/// Java's path of each, under `textures/entity/`.
pub fn path_of(t: Tex) -> String {
    match t {
        ARROW => "projectiles/arrow",
        ARROW_TIPPED => "projectiles/arrow_tipped",
        ARROW_SPECTRAL => "projectiles/arrow_spectral",
        TRIDENT => "trident/trident",
        LLAMA_SPIT => "llama/llama_spit",
        FISHING_HOOK => "fishing/fishing_hook",
        _ => "experience/experience_orb",
    }
    .into()
}

pub fn paint(t: Tex, img: &mut Image) {
    match t {
        ARROW => arrow(img, [WOOD, FEATHER, BAR, [142, 146, 156]]),
        ARROW_TIPPED => arrow(img, [WOOD, FEATHER, [120, 92, 158], [150, 98, 184]]),
        ARROW_SPECTRAL => arrow(img, [[158, 120, 58], [252, 236, 168], [226, 168, 40], [246, 206, 72]]),
        TRIDENT => trident(img),
        LLAMA_SPIT => spit(img),
        FISHING_HOOK => hook(img),
        _ => orbs(img),
    }
}

// --------------------------------------------------------------- arrows

const WOOD: Rgb = [140, 104, 64];
const FEATHER: Rgb = [236, 232, 220];
const BAR: Rgb = [178, 74, 60];

/// The arrow seen from its side, 16 × 5 with the tail at the left: the
/// fletching swept back with a bar across it, the shaft, a barbed head.
/// Both sides show it, the right half of the row the other way round, and
/// the back plane is the two feathers from behind.
fn arrow(img: &mut Image, [wood, feather, bar, head]: [Rgb; 4]) {
    let side = |x: i32, y: i32| -> Option<Rgba> {
        let off = (y - 2).abs();
        let lit = 1.08 - 0.07 * y as f32;
        Some(match (x, off) {
            // The feathers: longest next to the shaft, cut at a slant.
            (0..=4, 1 | 2) if x >= 2 - off && x <= 5 - off => {
                let c = if x == 4 - off { bar } else { feather };
                grain([c[0], c[1], c[2]].map(|v| (f32::from(v) * lit).min(255.0) as u8), x, y, 0x51, 0.05)
            }
            // The nock, then the shaft.
            (0, 0) => shade(feather, 0.72),
            (1..=12, 0) => grain(wood, x, y, 0x3C, 0.12),
            // The head: two barbs, then the point.
            (12 | 13, 1) => shade(head, lit * if x == 12 { 0.78 } else { 0.95 }),
            (13 | 14, 0) => shade(head, 1.12),
            (15, 0) => shade(head, 1.3),
            _ => return None,
        })
    };
    for y in 0..5i32 {
        for x in 0..16 {
            if let Some(c) = side(x, y) {
                img.set(x, y, c);
                img.set(31 - x, y, c);
            }
        }
        // `texOffs(0, 0)` of a 0 × 5 × 5 box: its west and east faces.
        for x in 0..5i32 {
            let (dx, dy) = ((x - 2).abs(), (y - 2).abs());
            let c = match (dx, dy) {
                (0, 0) => shade(wood, 0.7),
                (0, _) | (_, 0) => shade(if dx.max(dy) == 2 { bar } else { feather }, 0.9),
                _ => continue,
            };
            img.set(x, y + 5, c);
            img.set(x + 5, y + 5, c);
        }
    }
}

// -------------------------------------------------------------- trident

const SHAFT: Rgb = [58, 116, 108];
const COLLAR: Rgb = [96, 182, 168];
const PRONG: Rgb = [110, 200, 186];

const fn net(uv: [i16; 2], size: [f32; 3]) -> TexBox {
    TexBox { uv, size, mirror: false, wrap: 0 }
}

/// `TridentModel`'s nets: a dark teal shaft bound with paler rings, the
/// crossbar, and the prongs, brightest at their points. The two outer
/// prongs share one net, which the second mirrors.
fn trident(img: &mut Image) {
    let side = |face: Face| match face {
        Face::West | Face::Down => 0.82,
        Face::East => 0.9,
        _ => 1.0,
    };
    img.paint_box(&net([0, 6], [1.0, 25.0, 1.0]), |face, x, y, _, h| {
        // The butt is capped, and four rings bind the grip.
        let c = match y {
            _ if h == 1 => SHAFT,
            24 => COLLAR,
            4 | 9 | 14 | 19 => [82, 150, 140],
            _ => SHAFT,
        };
        Some(grain(c, x + face as i32 * 7, y, 0x77, 0.09)).map(|c| dim(c, side(face)))
    });
    img.paint_box(&net([4, 0], [3.0, 2.0, 1.0]), |face, x, y, w, _| {
        let k = if w == 3 && x == 1 { 1.12 } else { 1.0 } - 0.1 * y as f32;
        Some(shade(COLLAR, k * side(face)))
    });
    for uv in [[0, 0], [4, 3]] {
        img.paint_box(&net(uv, [1.0, 4.0, 1.0]), |face, _, y, _, _| {
            // Row 0 is the point.
            let k = [1.24, 1.08, 1.0, 0.9][y.min(3) as usize];
            Some(shade(PRONG, k * side(face)))
        });
    }
}

fn dim(c: Rgba, k: f32) -> Rgba {
    shade([c[0], c[1], c[2]], k)
}

// ---------------------------------------------------------- llama's spit

/// The one net all seven of `LlamaSpitModel`'s boxes share: pale, foamy and
/// a little green, with a few brighter bubbles.
fn spit(img: &mut Image) {
    img.paint_box(&net([0, 0], [2.0; 3]), |face, x, y, _, _| {
        let n = hash(x + face as i32 * 5, y, 0xA7);
        let c: Rgb = if n > 0.72 { [252, 254, 246] } else { [222, 230, 208] };
        Some(shade(c, 0.94 + 0.08 * hash(y, x, 0x2B)))
    });
}

// --------------------------------------------------------- fishing hook

/// The float and the hook under it, 8 × 8: a red cap, a white belly.
fn hook(img: &mut Image) {
    const ART: [&[u8; 8]; 8] =
        [b"...kk...", b"..rrRr..", b".rrrRRr.", b".DwwWWw.", b"..DwwW..", b"...gg...", b"....g.g.", b"....ggg."];
    for (y, row) in ART.iter().enumerate() {
        for (x, key) in row.iter().enumerate() {
            let c: Rgb = match key {
                b'k' => [64, 46, 40],
                b'r' => [184, 44, 40],
                b'R' => [226, 86, 74],
                b'w' => [226, 226, 218],
                b'W' => [250, 250, 246],
                b'D' => [178, 178, 178],
                b'g' => [138, 142, 150],
                _ => continue,
            };
            img.set(x as i32, y as i32, [c[0], c[1], c[2], 255]);
        }
    }
}

// ------------------------------------------------------- experience orbs

/// How many pictures the sheet holds (`ExperienceOrb.getIcon`).
pub const ORBS: usize = 11;

/// How far from its cell's centre an orb's picture reaches, in texels.
fn orb_radius(icon: usize) -> f32 {
    1.6 + 0.57 * icon as f32
}

/// Eleven orbs, each a little wider than the last, in greys for the
/// shimmer to colour: a dark rim, a lit upper left, and from the fourth on
/// a bright ring within.
fn orbs(img: &mut Image) {
    for icon in 0..ORBS {
        let (ox, oy) = ((icon % 4 * 16) as i32, (icon / 4 * 16) as i32);
        let r = orb_radius(icon);
        for y in 0..16 {
            for x in 0..16 {
                let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
                let d = (dx * dx + dy * dy).sqrt();
                if d > r {
                    continue;
                }
                let toward = (dx + dy) / (r * 1.5);
                let mut v = 0.88 - 0.12 * toward;
                if d > r - 1.0 {
                    v = 0.56 - 0.12 * toward;
                } else if icon >= 3 && (d - r * 0.5).abs() < 0.55 {
                    v += 0.12;
                }
                let (sx, sy) = (dx + r * 0.36, dy + r * 0.36);
                if (sx * sx + sy * sy).sqrt() < 0.5 + r * 0.16 {
                    v = 1.0;
                }
                let v = (v.clamp(0.0, 1.0) * 255.0) as u8;
                img.set(ox + x, oy + y, [v, v, v, 255]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// Java 26.4.1's file names and sizes
    /// (`tests/fixtures/java/26.4.1/flying_sheets.txt`).
    #[test]
    fn flying_sheets_match_the_archive_metadata() {
        let mut ours = (FIRST..=LAST)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", java_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../../tests/fixtures/java/26.4.1/flying_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }

    /// The arrow is the same from both sides, tail to tail, and its head
    /// tells the three apart.
    #[test]
    fn arrows_are_the_same_from_either_side() {
        let sheets = [ARROW, ARROW_TIPPED, ARROW_SPECTRAL].map(super::super::paint);
        for img in &sheets {
            for y in 0..5i32 {
                for x in 0..16 {
                    assert_eq!(img.get(x, y), img.get(31 - x, y));
                }
            }
            assert!(img.get(15, 2)[3] == 255 && img.get(15, 0)[3] == 0, "a pointed head");
            assert!(img.get(0, 5)[3] == 0 && img.get(2, 5)[3] == 255, "a cross from behind");
            assert!((0..32).all(|x| (10..32).all(|y| img.get(x, y)[3] == 0)), "nothing past the nets");
        }
        let heads = sheets.each_ref().map(|i| i.get(14, 2));
        assert!(heads[0] != heads[1] && heads[1] != heads[2] && heads[0] != heads[2]);
    }

    /// Every face of the trident's nets is painted whole.
    #[test]
    fn the_trident_is_solid() {
        let img = super::super::paint(TRIDENT);
        for tex in [
            net([0, 6], [1.0, 25.0, 1.0]),
            net([4, 0], [3.0, 2.0, 1.0]),
            net([0, 0], [1.0, 4.0, 1.0]),
            net([4, 3], [1.0, 4.0, 1.0]),
        ] {
            for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
                let [x, y, w, h] = rect(face, &tex).map(|v| v as i32);
                for (x, y) in (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y))) {
                    assert_eq!(img.get(x, y)[3], 255, "{face:?} {x} {y}");
                }
            }
        }
    }

    /// Eleven orbs grow from the first to the last, each inside its cell,
    /// grey for the shimmer's colour; the sheet's last five cells are bare.
    #[test]
    fn orbs_grow_in_eleven_steps() {
        let img = super::super::paint(EXPERIENCE_ORB);
        let count = |icon: i32| {
            let texel = |i: i32| img.get(icon % 4 * 16 + i % 16, icon / 4 * 16 + i / 16);
            for i in 0..256 {
                let c = texel(i);
                assert!(c[0] == c[1] && c[1] == c[2]);
            }
            (0..256).filter(|&i| texel(i)[3] != 0).count()
        };
        let sizes: Vec<_> = (0..16).map(count).collect();
        assert!(sizes[..ORBS].windows(2).all(|w| w[0] < w[1]), "{sizes:?}");
        assert!(sizes[0] > 0 && sizes[ORBS..].iter().all(|&n| n == 0), "{sizes:?}");
    }
}
