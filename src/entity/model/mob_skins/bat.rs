//! v1.14 Track 12: the bat on Java 26.4.1's `BatModel` (32 × 32), textured:
//! ears, wings and feet are flat planes cut to shape. The pose is
//! `rigged::bat`'s.

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::brush::{ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];

/// `BatModel.createBodyLayer`: body, head, right and left ear, right wing
/// and its tip, left wing and its tip, feet.
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[jtex([-1.5, 0.0, -1.0], [3.0, 5.0, 2.0], [0, 0])], ROOT, [0.0, 17.0, 0.0], ZERO),
    bone(&[jtex([-2.0, -3.0, -1.0], [4.0, 3.0, 2.0], [0, 7])], ROOT, [0.0, 17.0, 0.0], ZERO),
    bone(&[jtex([-2.5, -4.0, 0.0], [3.0, 5.0, 0.0], [1, 15])], 1, [-1.5, -2.0, 0.0], ZERO),
    bone(&[jtex([-0.1, -3.0, 0.0], [3.0, 5.0, 0.0], [8, 15])], 1, [1.1, -3.0, 0.0], ZERO),
    bone(&[jtex([-2.0, -2.0, 0.0], [2.0, 7.0, 0.0], [12, 0])], 0, [-1.5, 0.0, 0.0], ZERO),
    bone(&[jtex([-6.0, -2.0, 0.0], [6.0, 8.0, 0.0], [16, 0])], 4, [-2.0, 0.0, 0.0], ZERO),
    bone(&[jtex([0.0, -2.0, 0.0], [2.0, 7.0, 0.0], [12, 7])], 0, [1.5, 0.0, 0.0], ZERO),
    bone(&[jtex([0.0, -2.0, 0.0], [6.0, 8.0, 0.0], [16, 8])], 6, [2.0, 0.0, 0.0], ZERO),
    bone(&[jtex([-1.5, 0.0, 0.0], [3.0, 2.0, 0.0], [16, 16])], 0, [0.0, 5.0, 0.0], ZERO),
];

// ---------------------------------------------------------------- art

const FUR: Rgb = [112, 82, 68];
const DARK: Rgb = [76, 54, 48];
const RUFF: Rgb = [148, 114, 92];
const EYE: Rgb = [20, 16, 20];
const GLINT: Rgb = [250, 240, 220];
const EAR: Rgb = [196, 126, 124];
const SKIN: Rgb = [78, 52, 56];
const FINGER: Rgb = [128, 90, 80];
const SNOUT: Rgb = [178, 120, 112];

/// Planes drawn from the middle of the bat outward, `f` a finger or rim,
/// `s` the skin between them, a space cut away.
const EAR_SHAPE: [&str; 5] = [" f ", "fpf", "fpf", "fpf", "ff "];
const WING_SHAPE: [&str; 7] = ["ff", "sf", "ss", "ss", "s ", "s ", "  "];
const TIP_SHAPE: [&str; 8] = ["ff    ", "sfff  ", "sfssff", "ssfssf", "ssfssf", "s sfsf", "  ssf ", "   s  "];
const FEET_SHAPE: [&str; 2] = ["f f", "f f"];

fn bat_texel(at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let plane: Option<&[&str]> = match at.bone {
        2 | 3 => Some(&EAR_SHAPE),
        4 | 6 => Some(&WING_SHAPE),
        5 | 7 => Some(&TIP_SHAPE),
        8 => Some(&FEET_SHAPE),
        _ => None,
    };
    if let Some(art) = plane {
        // Both faces of the plane carry the same shape: columns count out
        // from the body.
        let w = at.size.x.round() as i32;
        let out = if at.p.x > 0.0 && at.bone != 8 { at.col() } else { w - 1 - at.col() };
        let colour = match ink(art, out, row) {
            b'f' if matches!(at.bone, 2 | 3) => DARK,
            b'f' if at.bone == 8 => SKIN,
            b'f' => FINGER,
            b'p' => {
                if at.front() {
                    EAR
                } else {
                    DARK
                }
            }
            b's' => SKIN,
            _ => return None,
        };
        return Some(speckle(colour, at, 0.06));
    }
    let colour = if at.bone == 1 {
        match (face, row, col) {
            (Face::North, 1, 0 | 3) => return Some(speckle(EYE, at, 0.0)),
            (Face::North, 0, 0 | 3) => return Some(speckle(GLINT, at, 0.0)),
            (Face::North, 1 | 2, 1 | 2) => {
                if row == 1 {
                    SNOUT
                } else {
                    mix(SNOUT, DARK, 0.5)
                }
            }
            (Face::North, 2, _) => RUFF,
            (Face::Down, ..) => DARK,
            _ => FUR,
        }
    } else if at.front() {
        // A paler ruff down the chest.
        if row <= 1 || col == 1 && row <= 3 { RUFF } else { FUR }
    } else if at.back() {
        DARK
    } else {
        FUR
    };
    Some(pelt(colour, at, 0.14))
}

/// Paints the bat.
pub(super) fn paint(t: Tex, img: &mut Image) {
    debug_assert_eq!(t, la::BAT);
    paint_bones(img, BONES, |at| bat_texel(at, &BONES[at.bone].boxes[at.cube]));
}
