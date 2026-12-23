//! v1.14 Track 12: the sniffer on Java 26.4.1's `SnifferModel` (192 × 192)
//! and the snifflet on `SniffletModel`'s parts (128 × 128), textured: the
//! hide with its long red hair, the moss of its back a grown second box
//! hanging in ragged locks, and the wide yellow beak.
//! `adult_rigs::sniffer` and `baby_rigs::snifflet` pose them.

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::brush::{back_from_front, blotch, lock, pelt, round};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const BODY: usize = 1;
const HEAD: usize = 2;
const LEFT_EAR: usize = 3;
const RIGHT_EAR: usize = 4;
const NOSE: usize = 5;
const BEAK: usize = 6;

const LEG: [f32; 3] = [-3.5, -1.0, -4.0];
const LEG_SIZE: [f32; 3] = [7.0, 10.0, 8.0];

/// `SnifferModel.createBodyLayer`: the bone that carries everything, body,
/// head, left and right ears, nose, lower beak, right front, middle and
/// hind legs, then the left ones.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(&[], ROOT, [0.0, 5.0, 0.0], ZERO),
    bone(
        &[
            jtex([-12.5, -14.0, -20.0], [25.0, 29.0, 40.0], [62, 68]),
            jtexg([-12.5, -14.0, -20.0], [25.0, 24.0, 40.0], 0.5, [62, 0]),
            jtex([-12.5, 12.0, -20.0], [25.0, 0.0, 40.0], [87, 68]),
        ],
        0,
        ZERO,
        ZERO,
    ),
    bone(
        &[jtex([-6.5, -7.5, -11.5], [13.0, 18.0, 11.0], [8, 15]), jtex([-6.5, 7.5, -11.5], [13.0, 0.0, 11.0], [8, 4])],
        BODY as u8,
        [0.0, 6.5, -19.48],
        ZERO,
    ),
    bone(&[jtex([0.0, 0.0, -3.0], [1.0, 19.0, 7.0], [2, 0])], HEAD as u8, [6.51, -7.5, -4.51], ZERO),
    bone(&[jtex([-1.0, 0.0, -3.0], [1.0, 19.0, 7.0], [48, 0])], HEAD as u8, [-6.51, -7.5, -4.51], ZERO),
    bone(&[jtex([-6.5, -2.0, -9.0], [13.0, 2.0, 9.0], [10, 45])], HEAD as u8, [0.0, -4.5, -11.5], ZERO),
    bone(&[jtex([-6.5, -7.0, -8.0], [13.0, 12.0, 9.0], [10, 57])], HEAD as u8, [0.0, 2.5, -12.5], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [32, 87])], 0, [-7.5, 10.0, -15.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [32, 105])], 0, [-7.5, 10.0, 0.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [32, 123])], 0, [-7.5, 10.0, 15.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [0, 87])], 0, [7.5, 10.0, -15.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [0, 105])], 0, [7.5, 10.0, 0.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [0, 123])], 0, [7.5, 10.0, 15.0], ZERO),
];

const CUB_LEG: [f32; 3] = [-2.0, -1.0, -2.0];
const CUB_LEG_SIZE: [f32; 3] = [4.0, 5.0, 4.0];

/// `SniffletModel.createBodyLayer`, the same parts.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(&[], ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(
        &[
            jtex([-13.0, -14.0, -0.5], [14.0, 15.0, 20.0], [0, 0]),
            jtexg([-13.0, -14.0, -0.5], [14.0, 14.0, 20.0], 0.25, [0, 35]),
            jtex([-13.0, 0.0, -0.5], [14.0, 0.0, 20.0], [68, 0]),
        ],
        0,
        [6.0, -3.0, -9.5],
        ZERO,
    ),
    bone(
        &[jtex([-5.0, -4.25, -7.5], [10.0, 9.0, 9.0], [68, 20]), jtex([-5.0, 3.75, -7.5], [10.0, 0.0, 9.0], [88, 20])],
        BODY as u8,
        [-6.0, -4.75, 0.0],
        ZERO,
    ),
    bone(&[jtex([0.0, 0.0, -2.0], [1.0, 11.0, 3.0], [104, 38])], HEAD as u8, [5.0, -4.25, -1.5], ZERO),
    bone(&[jtex([-1.0, 0.0, -2.0], [1.0, 11.0, 3.0], [96, 38])], HEAD as u8, [-5.0, -4.25, -1.5], ZERO),
    bone(&[jtex([-5.0, -3.0, -2.0], [10.0, 3.0, 4.0], [68, 47])], HEAD as u8, [0.0, -1.25, -9.5], ZERO),
    bone(&[jtex([-5.0, -2.5, -2.0], [10.0, 5.0, 4.0], [68, 38])], HEAD as u8, [0.0, 1.25, -9.5], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [0, 69])], 0, [-4.0, -4.0, -7.0], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [0, 78])], 0, [-4.0, -4.0, 0.0], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [0, 87])], 0, [-4.0, -4.0, 7.0], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [16, 69])], 0, [4.0, -4.0, -7.0], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [16, 78])], 0, [4.0, -4.0, 0.0], ZERO),
    bone(&[jtex(CUB_LEG, CUB_LEG_SIZE, [16, 87])], 0, [4.0, -4.0, 7.0], ZERO),
];

// ---------------------------------------------------------------- art

const MOSS: Rgb = [92, 132, 62];
const MOSS_LIGHT: Rgb = [138, 170, 82];
const MOSS_DEEP: Rgb = [52, 90, 58];
const TEAL: Rgb = [64, 142, 122];
const HIDE: Rgb = [140, 48, 40];
const HAIR: Rgb = [196, 80, 48];
const HAIR_DEEP: Rgb = [100, 34, 38];
const BEAK_TOP: Rgb = [238, 196, 92];
const BEAK_SIDE: Rgb = [218, 166, 74];
const BEAK_DEEP: Rgb = [168, 112, 58];
const NOSTRIL: Rgb = [92, 48, 44];
const EYE: Rgb = [26, 20, 26];
const GLINT: Rgb = [244, 240, 232];
const FOOT: Rgb = [74, 44, 66];

/// Long hair: `c` in strands down the face, dark where two locks meet and
/// toward its roots, light at its tips.
fn strand(c: Rgb, deep: Rgb, light: Rgb, col: i32, row: i32, end: i32, face: Face) -> Rgb {
    let tip = lock(col, round(face), 4, 0x5AF0, 0, 6);
    let strand = hash(col, round(face) as i32, 0x5AF1);
    let mut k = c;
    if tip <= 1 {
        k = mix(k, deep, 0.55);
    } else if strand > 0.72 {
        k = mix(k, light, 0.45);
    }
    if row >= end - 2 { mix(k, light, 0.35) } else { k }
}

/// The moss over the back: tufts of green with teal and pale flecks.
fn moss(at: &At) -> Rgb {
    let tuft = blotch(at.p, 4.2, 0x5AF2);
    let fine = at.noise(0x5AF3);
    if fine > 0.955 {
        TEAL
    } else if tuft > 0.62 {
        mix(MOSS, MOSS_LIGHT, 0.75)
    } else if tuft < 0.36 {
        mix(MOSS, MOSS_DEEP, 0.7)
    } else {
        MOSS
    }
}

fn sniffer_texel(baby: bool, at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let upright = !matches!(face, Face::Down | Face::Up);
    let rows = at.size.y.round() as i32;
    let colour = match (at.bone, at.cube) {
        // The hide, its hair hanging past the belly.
        (BODY, 0) => {
            let end = match upright {
                // A snifflet's is short: only a notch here and there.
                true if baby => rows - i32::from(lock(col, round(face), 3, 0x5AF4, 0, 3) == 0),
                true => rows - 3 + lock(col, round(face), 3, 0x5AF4, 1, 3),
                false => rows,
            };
            if face == Face::Up || upright && row >= end {
                return None;
            }
            if upright {
                let k = strand(HIDE, HAIR_DEEP, HAIR, col, row, end, face);
                mix(k, HAIR, (row as f32 / rows as f32 - 0.55).max(0.0) * 1.2)
            } else {
                HIDE
            }
        }
        (BODY, 1) => {
            let long = lock(col, round(face), if baby { 4 } else { 5 }, 0x5AF5, rows * 5 / 12, rows);
            if face == Face::Up || upright && row >= long {
                return None;
            }
            let c = moss(at);
            if upright {
                let k = strand(c, MOSS_DEEP, MOSS_LIGHT, col, row, long, face);
                mix(k, MOSS_DEEP, (row as f32 / rows as f32) * 0.3)
            } else {
                c
            }
        }
        (BODY, _) => {
            if face == Face::Up || baby && face == Face::Down {
                mix(HIDE, HAIR_DEEP, 0.5)
            } else {
                return None;
            }
        }
        (HEAD, 0) => {
            // Its own hair hangs under the jaw; the beak covers most of
            // its front.
            let jaw = if baby { 8 } else { 15 };
            let end = if upright { jaw + lock(col, round(face), 3, 0x5AF6, 0, rows - jaw) } else { rows };
            if face == Face::Up || upright && row >= end || face == Face::North && row >= jaw {
                return None;
            }
            let back = back_from_front(c, face, col);
            let side = matches!(face, Face::West | Face::East);
            let (eye_row, eye_back) = if baby { (2, 2) } else { (4, 3) };
            if side && (eye_row..eye_row + 2).contains(&row) && (eye_back..eye_back + 2).contains(&back) {
                let glint = row == eye_row && back == eye_back;
                return Some(speckle(if glint { GLINT } else { EYE }, at, 0.0));
            }
            // A fringe of moss over the brow.
            let fringe = if upright { lock(col, round(face), 3, 0x5AF7, 1, if baby { 2 } else { 4 }) } else { rows };
            if at.top() || side && row < fringe && back > 1 {
                moss(at)
            } else if row >= jaw {
                strand(HAIR, HAIR_DEEP, HAIR, col, row, end, face)
            } else {
                strand(HIDE, HAIR_DEEP, HAIR, col, row, end, face)
            }
        }
        (HEAD, _) => {
            if face == Face::Up || baby && face == Face::Down {
                mix(HIDE, HAIR_DEEP, 0.5)
            } else {
                return None;
            }
        }
        (LEFT_EAR | RIGHT_EAR, _) => {
            let end = if upright { rows - 1 + lock(col, round(face), 2, 0x5AF8, 0, 1) } else { rows };
            if face == Face::Up || upright && row >= end {
                return None;
            }
            // Mossy at the tip, red above.
            if upright && row >= end - rows / 4 {
                strand(MOSS, MOSS_DEEP, MOSS_LIGHT, col, row, end, face)
            } else if at.top() {
                HIDE
            } else {
                strand(mix(HIDE, HAIR, 0.35), HAIR_DEEP, HAIR, col, row, end, face)
            }
        }
        (NOSE, _) => {
            if face == Face::Up {
                return None;
            }
            let wide = at.size.x.round() as i32;
            // Two nostrils on top, near its front.
            let inset = col.min(wide - 1 - col);
            let front = at.depth();
            if at.top() && (inset == 2 || inset == 3) && (1..=if baby { 1 } else { 2 }).contains(&front) {
                return Some(speckle(NOSTRIL, at, 0.03));
            }
            if at.top() {
                if front == 0 || inset == 0 { mix(BEAK_TOP, [255; 3], 0.25) } else { BEAK_TOP }
            } else if row == rows - 1 {
                BEAK_DEEP
            } else {
                BEAK_TOP
            }
        }
        (BEAK, _) => {
            if matches!(face, Face::Down | Face::South) {
                return None;
            }
            if face == Face::Up {
                mix(BEAK_SIDE, BEAK_DEEP, 0.55)
            } else {
                // The mouth: a wavering line two thirds of the way down,
                // the lower lip lighter under it.
                let mouth = rows * 2 / 3;
                let wave = i32::from(face == Face::North && (col == 0 || col == at.size.x.round() as i32 - 1));
                if row == mouth - wave {
                    BEAK_DEEP
                } else if row == mouth + 1 - wave {
                    mix(BEAK_SIDE, BEAK_TOP, 0.8)
                } else if row == 0 {
                    mix(BEAK_SIDE, BEAK_DEEP, 0.4)
                } else if blotch(at.p, 2.5, 0x5AF9) > 0.68 {
                    mix(BEAK_SIDE, BEAK_DEEP, 0.28)
                } else {
                    BEAK_SIDE
                }
            }
        }
        _ => {
            let sole = if baby { 1 } else { 2 };
            if at.bottom() || upright && row >= rows - sole {
                // Dark feet, a pale claw or two at the front.
                if at.front() && col % 2 == 1 { mix(FOOT, GLINT, 0.35) } else { FOOT }
            } else {
                strand(mix(HIDE, HAIR, 0.3), HAIR_DEEP, HAIR, col, row, rows - sole, face)
            }
        }
    };
    Some(pelt(colour, at, 0.10))
}

/// Paints the sniffer or the snifflet.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let baby = t == la::SNIFFLET;
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| sniffer_texel(baby, at, &bones[at.bone].boxes[at.cube]));
}
