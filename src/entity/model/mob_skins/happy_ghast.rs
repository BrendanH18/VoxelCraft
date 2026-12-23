//! v1.14 Track 12: the happy ghast on Java 26.4.1's `HappyGhastModel`
//! (64 × 64, drawn at 4), its textures at twice that; the ghastling with
//! the `inner_body` inside its own; the 16 harnesses with their goggles
//! (`HappyGhastHarnessModel`), and the ropes round a harnessed ghast that
//! something is leashed to (`RopesLayer`).

use std::f32::consts::FRAC_PI_4;

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex, jtexg};
use super::brush::{blotch, ink, jtex2, jtex2g, lock, round};
use super::*;
use crate::color::DyeColor;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const BODY: usize = 0;
const HARNESS: usize = 10;
const GOGGLES: usize = 11;
const ROPES: usize = 12;
/// The first of nine tentacles, the ghastling's after its inner body.
const TENTACLE: usize = 1;
const BABY_TENTACLE: usize = 2;

const CUBE: [f32; 3] = [16.0; 3];

/// Each tentacle: `x`, `z` and length (`PartNames.tentacle(i)`, at y 7).
const fn tentacle(boxes: &'static [Cuboid], x: f32, z: f32) -> Bone {
    bone(boxes, BODY as u8, [x, 7.0, z], ZERO)
}
macro_rules! tentacle_boxes {
    ($tex:ident, $len:literal) => {
        &[$tex([-1.0, 0.0, -1.0], [2.0, $len, 2.0], [0, 0])]
    };
}

/// `HappyGhastModel.createBodyLayer(false)`, then `createHarnessLayer`'s
/// harness and goggles, then the ropes' copy of the body (deformed by 0.2;
/// their sheet leaves the tentacles bare).
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(&[jtex2([-8.0; 3], CUBE, [0, 0])], ROOT, [0.0, 16.0, 0.0], ZERO),
    tentacle(tentacle_boxes!(jtex2, 5.0), -3.75, -5.0),
    tentacle(tentacle_boxes!(jtex2, 7.0), 1.25, -5.0),
    tentacle(tentacle_boxes!(jtex2, 4.0), 6.25, -5.0),
    tentacle(tentacle_boxes!(jtex2, 5.0), -6.25, 0.0),
    tentacle(tentacle_boxes!(jtex2, 5.0), -1.25, 0.0),
    tentacle(tentacle_boxes!(jtex2, 7.0), 3.75, 0.0),
    tentacle(tentacle_boxes!(jtex2, 8.0), -3.75, 5.0),
    tentacle(tentacle_boxes!(jtex2, 8.0), 1.25, 5.0),
    tentacle(tentacle_boxes!(jtex2, 5.0), 6.25, 5.0),
    bone(&[jtex2([-8.0, -16.0, -8.0], CUBE, [0, 0])], ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(&[jtex2g([-8.0, -2.5, -2.5], [16.0, 5.0, 5.0], 0.15, [0, 32])], ROOT, [0.0, 14.0, -5.5], ZERO),
    bone(&[jtex2g([-8.0; 3], CUBE, 0.2, [0, 0])], BODY as u8, ZERO, ZERO),
];

/// `HappyGhastModel.createBodyLayer(true)`.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(&[jtex([-8.0; 3], CUBE, [0, 0])], ROOT, [0.0, 16.0, 0.0], ZERO),
    bone(&[jtexg([-8.0, -16.0, -8.0], CUBE, -0.5, [0, 32])], BODY as u8, [0.0, 8.0, 0.0], ZERO),
    tentacle(tentacle_boxes!(jtex, 5.0), -3.75, -5.0),
    tentacle(tentacle_boxes!(jtex, 7.0), 1.25, -5.0),
    tentacle(tentacle_boxes!(jtex, 4.0), 6.25, -5.0),
    tentacle(tentacle_boxes!(jtex, 5.0), -6.25, 0.0),
    tentacle(tentacle_boxes!(jtex, 5.0), -1.25, 0.0),
    tentacle(tentacle_boxes!(jtex, 7.0), 3.75, 0.0),
    tentacle(tentacle_boxes!(jtex, 8.0), -3.75, 5.0),
    tentacle(tentacle_boxes!(jtex, 8.0), 1.25, 5.0),
    tentacle(tentacle_boxes!(jtex, 5.0), 6.25, 5.0),
];

/// The colour of the harness it wears (its body slot).
fn harness(m: &Mob) -> Option<DyeColor> {
    let stack = m.mount.as_ref()?.slots[1]?;
    crate::content::harness::colour(stack.item).filter(|_| !m.is_baby())
}

/// `HappyGhastModel.setupAnim`: `GhastModel.animateTentacles`, and the
/// body drawn in to 0.9375 under a harness; `HappyGhastHarnessModel`'s
/// goggles go down over the eyes while someone rides it and rest on its
/// brow otherwise.
pub(in crate::entity::model) fn happy_ghast(m: &Mob, time: f32, baby: bool) -> Parts {
    let mut r = Rig::new(if baby { BABY } else { ADULT });
    let age = age_ticks(time);
    r.scale[MODEL_ROOT] = [4.0; 3];
    r.at[MODEL_ROOT][1] = 24.016 * (1.0 - 4.0);
    let first = if baby { BABY_TENTACLE } else { TENTACLE };
    for i in 0..9 {
        r.x_rot(first + i, 0.2 * (age * 0.3 + i as f32).sin() + 0.4);
    }
    let coat = skins::Skin::one(if baby { la::HAPPY_GHAST_BABY } else { la::HAPPY_GHAST });
    if baby {
        let mut p = r.parts();
        p.skin_all(coat);
        return p;
    }
    let worn = harness(m);
    let roped = worn.is_some() && m.happy_ghast.as_ref().is_some_and(|h| h.ropes);
    if worn.is_some() {
        r.scale[BODY] = [0.9375; 3];
        if m.mount.as_ref().is_some_and(|s| s.ridden()) {
            r.x_rot(GOGGLES, 0.0);
            r.at[GOGGLES][1] = 14.0;
        } else {
            r.x_rot(GOGGLES, -FRAC_PI_4);
            r.at[GOGGLES][1] = 9.0;
        }
    }
    r.shown[HARNESS] = worn.is_some();
    r.shown[GOGGLES] = worn.is_some();
    r.shown[ROPES] = roped;
    let mut p = r.parts();
    p.skin_all(coat);
    if let Some(colour) = worn {
        let own = skins::Skin::one(la::HARNESS + colour as Tex);
        p.data[HARNESS].skin = own;
        p.data[GOGGLES].skin = own;
        if roped {
            p.data[ROPES].skin = skins::Skin::one(la::HAPPY_GHAST_ROPES);
        }
    }
    p
}

// ---------------------------------------------------------------- art

const WHITE: Rgb = [246, 244, 242];
const CLOUD: Rgb = [226, 224, 228];
const UNDER: Rgb = [232, 206, 212];
const LID: Rgb = [86, 84, 100];
const LASH: Rgb = [150, 146, 160];
const BLUSH: Rgb = [246, 190, 198];
const TEAR: Rgb = [216, 210, 224];
const CORAL: Rgb = [240, 138, 128];
const CORAL_DEEP: Rgb = [214, 100, 104];

/// The left half of the ghast's face (its right half mirrors it), 16 × 32:
/// `#` a closed lid curved up in a smile, `-` its softer end, `b` a
/// blush, `t` an old tear's track, `m` the mouth.
const FACE: [&str; 32] = [
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "      ----",
    "     ######",
    "    ##----##",
    "    #      #",
    "",
    "     t   t",
    "     t   t",
    "   bbt   t",
    "  bbbb   t   m",
    "  bbbb       mm",
    "   bb         m",
    "              mm",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
];
/// The ghastling's, at half the grain: 8 × 16.
const BABY_FACE: [&str; 16] =
    ["", "", "", "", "", "   ##", "  #  #", "", " bb", " bb   m", "      mm", "", "", "", "", ""];

/// A body's texel, its face `art` mirrored about the middle.
fn skin_texel(at: &At, c: &Cuboid, art: &[&str], half: i32) -> Rgba {
    let (face, col, row) = net_face(c, at.texel);
    let rows = half * 2;
    if face == Face::North {
        let x = if col < half { col } else { rows - 1 - col };
        let ink = match ink(art, x, row) {
            b'#' | b'm' => Some(LID),
            b'-' => Some(LASH),
            b'b' => Some(BLUSH),
            b't' => Some(TEAR),
            _ => None,
        };
        if let Some(c) = ink {
            return speckle(c, at, 0.015);
        }
    }
    // Soft cloud shadows, gathering toward its feet.
    let puff = blotch(at.p, 3.4, 0x6A57);
    let mut colour = if puff > 0.6 { mix(WHITE, CLOUD, 0.8) } else { WHITE };
    if at.bottom() {
        colour = mix(UNDER, CLOUD, puff * 0.6);
    } else if !at.top() {
        let low = (row - rows * 11 / 16) as f32 / (rows as f32 * 5.0 / 16.0);
        let edge = blotch(at.p, 2.0, 0x6A58) * 0.5;
        colour = mix(colour, UNDER, (low - edge).clamp(0.0, 0.8));
    }
    speckle(colour, at, 0.012)
}

fn tentacle_texel(at: &At, rows: i32) -> Rgba {
    // One net for all nine, so each is shaded by how far down it hangs.
    let row = at.texel[1];
    let k = (row as f32 / rows as f32).clamp(0.0, 1.0);
    let ring = if row % (rows / 5).max(2) == 0 { 0.25 } else { 0.0 };
    speckle(mix(mix(WHITE, CLOUD, 0.5), UNDER, k * 0.8 + ring), at, 0.02)
}

const LEATHER: Rgb = [140, 88, 54];
const LEATHER_DARK: Rgb = [98, 60, 42];
const LEATHER_LIGHT: Rgb = [178, 122, 78];
const GOLD: Rgb = [242, 198, 84];
const LENS: Rgb = [142, 212, 236];
const LENS_LIGHT: Rgb = [218, 244, 252];
const FRAME: Rgb = [90, 72, 66];

/// The goggles from the front, 32 × 10: `f` a lens's rim, `l` glass, `w`
/// the light on it, `s` strap.
const GOGGLE: [&str; 10] = [
    "    ffffffff",
    "   fwwlllllff",
    "  ffwwllllllf",
    "ssffwllllllff",
    "ssffllllllllfss",
    "ssffllllllllfss",
    "ssfflllllllff",
    "  fflllllllwf",
    "   fllllllwff",
    "    ffffffff",
];

fn harness_texel(dye: Rgb, at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    if at.bone == GOGGLES {
        let colour = match face {
            Face::North => {
                let x = if col < 16 { col } else { 31 - col };
                match ink(&GOGGLE, x, row) {
                    b'f' => FRAME,
                    b'l' => LENS,
                    b'w' => LENS_LIGHT,
                    b's' => LEATHER,
                    _ => return None,
                }
            }
            Face::West | Face::East if (4..=5).contains(&row) => LEATHER_DARK,
            _ => return None,
        };
        return Some(speckle(colour, at, 0.03));
    }
    let edge = col.min(31 - col);
    let colour = match face {
        Face::Up => return None,
        Face::Down => {
            // The top: cloth with a gold line inside its edge, and four
            // stitched leather seats between the straps.
            let (x, y) = (col, row);
            let inset = edge.min(y.min(31 - y));
            let seat = |v: i32| match v {
                4..=14 => Some(v - 4),
                17..=27 => Some(v - 17),
                _ => None,
            };
            match (inset, seat(x), seat(y)) {
                (0..=1, ..) => dye,
                (2, ..) => GOLD,
                (_, Some(a), Some(b)) => {
                    let rim = a.min(10 - a).min(b.min(10 - b));
                    match rim {
                        0 => LEATHER_DARK,
                        1 => LEATHER_LIGHT,
                        _ if (a + b) % 5 == 0 && rim == 3 => LEATHER_DARK,
                        _ => LEATHER,
                    }
                }
                _ => mix(dye, [0; 3], 0.18),
            }
        }
        Face::North => {
            // Just a brow band in front, clear of the face.
            match row {
                0..=2 => dye,
                3 => GOLD,
                4 if edge % 6 < 3 => dye,
                _ => return None,
            }
        }
        _ => {
            // The blanket hangs to a scalloped hem, with a leather girth
            // strap down each side of it.
            let hem = 19 + [0, 1, 2, 2, 2, 2, 1, 0][(col % 8) as usize];
            let strap = matches!(edge, 5..=7);
            if strap && row <= 26 {
                match (edge, row) {
                    (6, 23) | (5 | 7, 24) => GOLD,
                    (5 | 7, _) => LEATHER_DARK,
                    _ => LEATHER,
                }
            } else if row < hem - 2 {
                // A woven stripe across it.
                match row {
                    8 | 10 => mix(dye, [255; 3], 0.35),
                    9 => mix(dye, [0; 3], 0.25),
                    _ => dye,
                }
            } else if row < hem {
                GOLD
            } else if row < hem + 2 && col % 8 == 3 {
                // A tassel at each scallop.
                mix(GOLD, LEATHER, 0.35)
            } else {
                return None;
            }
        }
    };
    Some(speckle(colour, at, 0.05))
}

const ROPE: Rgb = [156, 112, 68];
const ROPE_DARK: Rgb = [108, 72, 46];
const ROPE_LIGHT: Rgb = [200, 158, 104];

/// Two ropes over the top and down each flank, one round the middle where
/// they cross, a knot at each crossing.
fn rope_texel(at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let twist = |along: i32, across: i32| match (along + across * 2).rem_euclid(4) {
        0 => ROPE_DARK,
        1 => ROPE_LIGHT,
        _ => ROPE,
    };
    let edge = col.min(31 - col);
    let colour = match face {
        Face::North => return None,
        Face::Up => {
            if !matches!(row, 9 | 10 | 21 | 22) || edge > 3 {
                return None;
            }
            twist(col, row % 2)
        }
        Face::Down => {
            let (across, along) = (matches!(row, 9 | 10 | 21 | 22), matches!(col, 15 | 16));
            if across && (14..=17).contains(&col) {
                GOLD
            } else if across {
                twist(col, row % 2)
            } else if along {
                twist(row, col % 2)
            } else {
                return None;
            }
        }
        _ => {
            let (down, girth) = (matches!(edge, 9 | 10), matches!(row, 25 | 26));
            if (8..=11).contains(&edge) && (24..=27).contains(&row) {
                GOLD
            } else if down {
                twist(row, col % 2)
            } else if girth {
                twist(col, row % 2)
            } else {
                return None;
            }
        }
    };
    Some(speckle(colour, at, 0.04))
}

/// Paints the happy ghast, the ghastling, the ropes or a harness.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        la::HAPPY_GHAST => {
            paint_bones(img, &ADULT[..HARNESS], |at| {
                let c = &ADULT[at.bone].boxes[at.cube];
                Some(if at.bone == BODY { skin_texel(at, c, &FACE, 16) } else { tentacle_texel(at, 20) })
            });
        }
        la::HAPPY_GHAST_BABY => paint_bones(img, BABY, |at| {
            let c = &BABY[at.bone].boxes[at.cube];
            let (face, col, row) = net_face(c, at.texel);
            match at.bone {
                BODY => {
                    // Its soft shell doesn't quite close: ragged gaps at the
                    // bottom of its sides show the coral inside.
                    let side = matches!(face, Face::West | Face::East);
                    if side && row >= 19 - lock(col, round(face), 3, 0x6A59, 2, 5) && col % 3 == 1 {
                        return None;
                    }
                    Some(skin_texel(at, c, &BABY_FACE, 8))
                }
                1 => {
                    let k = blotch(at.p, 2.5, 0x6A5A);
                    Some(speckle(mix(CORAL, CORAL_DEEP, k), at, 0.03))
                }
                _ => Some(tentacle_texel(at, 10)),
            }
        }),
        la::HAPPY_GHAST_ROPES => {
            paint_bones(img, ADULT, |at| {
                if at.bone == ROPES { rope_texel(at, &ADULT[at.bone].boxes[at.cube]) } else { None }
            });
        }
        _ => {
            let dye = DyeColor::ALL[usize::from(t - la::HARNESS)].sheep_rgb();
            paint_bones(img, ADULT, |at| match at.bone {
                HARNESS | GOGGLES => harness_texel(dye, at, &ADULT[at.bone].boxes[at.cube]),
                _ => None,
            });
        }
    }
}
