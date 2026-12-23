//! v1.14 Track 12: the armadillo on Java 26.4.1's `AdultArmadilloModel` and
//! the young one on `BabyArmadilloModel` (64 × 64 each), textured: the
//! shell a grown second box over the soft body, and the ball
//! (`cube`) it rolls into. `adult_rigs::armadillo` and
//! `baby_rigs::armadillo` pose them.

use std::f32::consts::{FRAC_PI_3, FRAC_PI_8};

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::brush::{back_from_front, lock, pelt, round};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const LEG: [f32; 3] = [-1.0, 0.0, -1.0];
const LEG_SIZE: [f32; 3] = [2.0, 3.0, 2.0];

/// `AdultArmadilloModel.createBodyLayer`: body, tail, head, head cube,
/// right ear and its cube, left ear and its cube, right and left hind legs,
/// right and left front legs, the ball.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(
        &[
            jtexg([-4.0, -7.0, -10.0], [8.0, 8.0, 12.0], 0.3, [0, 20]),
            jtex([-4.0, -7.0, -10.0], [8.0, 8.0, 12.0], [0, 40]),
        ],
        ROOT,
        [0.0, 21.0, 4.0],
        ZERO,
    ),
    bone(&[jtex([-0.5, -0.0865, 0.0933], [1.0, 6.0, 1.0], [44, 53])], 0, [0.0, -3.0, 1.0], [0.5061, 0.0, 0.0]),
    bone(&[], 0, [0.0, -2.0, -11.0], ZERO),
    bone(&[jtex([-1.5, -1.0, -1.0], [3.0, 5.0, 2.0], [43, 15])], 2, ZERO, [-FRAC_PI_8, 0.0, 0.0]),
    bone(&[], 2, [-1.0, -1.0, 0.0], ZERO),
    bone(&[jtex([-2.0, -3.0, 0.0], [2.0, 5.0, 0.0], [43, 10])], 4, [-0.5, 0.0, -0.6], [0.1886, -0.3864, -0.0718]),
    bone(&[], 2, [1.0, -2.0, 0.0], ZERO),
    bone(&[jtex([0.0, -3.0, 0.0], [2.0, 5.0, 0.0], [47, 10])], 6, [0.5, 1.0, -0.6], [0.1886, 0.3864, 0.0718]),
    bone(&[jtex(LEG, LEG_SIZE, [51, 31])], ROOT, [-2.0, 21.0, 4.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [42, 31])], ROOT, [2.0, 21.0, 4.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [51, 43])], ROOT, [-2.0, 21.0, -4.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [42, 43])], ROOT, [2.0, 21.0, -4.0], ZERO),
    bone(&[jtex([-5.0, -10.0, -6.0], [10.0; 3], [0, 0])], ROOT, [0.0, 24.0, 0.0], ZERO),
];

const CUB_LEG: [f32; 3] = [2.0; 3];

/// `BabyArmadilloModel.createBodyLayer`: body, tail and its cube, head and
/// its cube, right and left ears, right and left hind legs, right and left
/// front legs (Java's names, which it puts on each other's sides), the
/// ball.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(
        &[jtexg([-2.5, -2.0, -3.5], [5.0, 4.0, 7.0], 0.3, [0, 0]), jtex([-2.5, -2.0, -3.0], [5.0, 4.0, 6.0], [0, 11])],
        ROOT,
        [0.0, 20.0, 0.5],
        ZERO,
    ),
    bone(&[], 0, [0.0, 0.0, 3.4], ZERO),
    bone(&[jtex([-0.5, -0.5, -2.0], [1.0, 1.0, 4.0], [22, 11])], 1, [0.0, 1.5, 1.0], [-FRAC_PI_3, 0.0, 0.0]),
    bone(&[], 0, [0.0, 0.0, -3.2], ZERO),
    bone(&[jtex([-1.0, -2.0, -4.0], [2.0, 2.0, 4.0], [20, 17])], 3, ZERO, [0.741_764_9, 0.0, 0.0]),
    bone(
        &[jtex([-1.8, -2.0, 0.0], [2.0, 3.0, 0.0], [28, 8]).mirrored()],
        4,
        [-1.0, -2.0, -0.3],
        [-0.4363, -0.1134, 0.0524],
    ),
    bone(&[jtex([-0.2, -2.0, 0.0], [2.0, 3.0, 0.0], [28, 8])], 4, [1.0, -2.0, -0.3], [-0.4363, 0.1134, -0.0524]),
    bone(&[jtex(LEG, CUB_LEG, [20, 27]).mirrored()], ROOT, [-1.5, 22.0, 2.5], ZERO),
    bone(&[jtex(LEG, CUB_LEG, [20, 27])], ROOT, [1.5, 22.0, 2.5], ZERO),
    bone(&[jtex(LEG, CUB_LEG, [20, 23])], ROOT, [1.5, 22.0, -1.5], ZERO),
    bone(&[jtex(LEG, CUB_LEG, [24, 0]).mirrored()], ROOT, [-1.5, 22.0, -1.5], ZERO),
    bone(&[jtexg([-3.0; 3], [6.0; 3], 0.3, [0, 25])], ROOT, [0.0, 20.7, 0.5], ZERO),
];

// ---------------------------------------------------------------- art

const PLATE: Rgb = [178, 116, 98];
const PALE: Rgb = [206, 148, 124];
const SEAM: Rgb = [122, 72, 64];
const SKIN: Rgb = [222, 166, 146];
const BELLY: Rgb = [232, 188, 166];
const NOSE: Rgb = [116, 62, 62];
const EYE: Rgb = [26, 22, 24];
const EAR: Rgb = [196, 126, 112];
const EAR_IN: Rgb = [236, 170, 160];
const CLAW: Rgb = [240, 222, 196];

/// The shell across its length: `along` texels back from the front edge of
/// `length`. A shield over the shoulders, one over the rump, and bands
/// between that fold as it curls; each plate pale at its front edge.
fn shell(along: i32, across: i32, length: i32) -> Rgb {
    let (front, back) = (length / 4, length - length / 4);
    if along < front || along >= back {
        // The shields' round scutes.
        let k = (across + (along % 2)) % 2;
        if along == front - 1 || along == back {
            SEAM
        } else if k == 0 {
            mix(PLATE, PALE, 0.35)
        } else {
            mix(PLATE, SEAM, 0.22)
        }
    } else {
        match (along - front) % 2 {
            0 => PALE,
            _ => mix(PLATE, SEAM, 0.55),
        }
    }
}

/// The ball's plates: bands round it from front to back, their edges on
/// the sides closing on the middle.
fn ball(at: &At, half: f32) -> Rgb {
    let mid = at.f - Vec3::splat(0.5);
    let ring = if at.side() {
        // Nested arcs, open where the head and tail are tucked in below.
        let (y, z) = (mid.y * half * 2.0, mid.z * half * 2.0);
        ((y + half * 0.45).hypot(z) - 0.4).floor() as i32
    } else {
        // Across the back: a seam every other texel along the curl.
        let along = if at.n.y.abs() > 0.5 { at.depth() } else { at.row() };
        along + 1
    };
    let k = (at.col() + ring) % 2 == 0;
    if at.bottom() && at.inset() >= 2 {
        return mix(SKIN, SEAM, 0.35);
    }
    match ring.rem_euclid(3) {
        0 => mix(PLATE, SEAM, 0.75),
        1 => PALE,
        _ if k => mix(PLATE, PALE, 0.3),
        _ => PLATE,
    }
}

fn armadillo_texel(baby: bool, at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    // Both tables by the part, the baby's numbered as the adult's.
    let bone = if baby { [0, 13, 1, 13, 3, 5, 7, 8, 9, 10, 11, 12][at.bone] } else { at.bone };
    let colour = match (bone, at.cube) {
        (0, 0) => {
            // The shell stops in a hem over the flanks, open underneath.
            let rows = at.size.y.round() as i32;
            let hem = lock(col, round(face), 2, 0xA2D0, rows - 2, rows);
            if face == Face::Up || face != Face::Down && row >= hem {
                return None;
            }
            let length = at.size.z.round() as i32;
            if at.front() || at.back() {
                let ring = (at.inset() + row) % 2 == 0;
                if row == 0 {
                    PALE
                } else if ring {
                    mix(PLATE, PALE, 0.25)
                } else {
                    mix(PLATE, SEAM, 0.2)
                }
            } else {
                let c = shell(at.depth(), if at.top() { at.col() } else { row }, length);
                // Darker down the flanks, with a pale rim.
                if at.top() {
                    c
                } else if row == hem - 1 {
                    mix(c, PALE, 0.5)
                } else {
                    mix(c, SEAM, 0.05 * row as f32)
                }
            }
        }
        (0, _) => {
            if at.bottom() {
                BELLY
            } else {
                mix(SKIN, SEAM, 0.12)
            }
        }
        (1, _) => {
            if (at.row() + at.depth()) % 2 == 0 {
                PLATE
            } else {
                mix(PLATE, SEAM, 0.5)
            }
        }
        (3, _) => {
            // The adult's long nose hangs down its box's front, the young
            // one's runs along the box.
            let (side, back) = (matches!(face, Face::West | Face::East), back_from_front(c, face, col));
            let brow = face == Face::Down || !baby && row == 0;
            let eye = side && if baby { row == 0 && back == 2 } else { row == 1 && back == 0 };
            let nose = face == Face::North && if baby { row == 0 } else { row == 4 && col == 1 };
            if eye {
                return Some(speckle(EYE, at, 0.0));
            } else if nose {
                return Some(speckle(NOSE, at, 0.02));
            } else if brow {
                mix(PLATE, PALE, 0.3)
            } else {
                SKIN
            }
        }
        (5 | 7, _) => {
            // One plane each: a leaf with its edge folded over.
            let outer = if at.p.x < 0.0 { col == 0 } else { col == at.size.x.round() as i32 - 1 };
            let rows = at.size.y.round() as i32;
            if outer && (row == 0 || !baby && row >= rows - 1) || !baby && !outer && row == rows - 1 {
                return None;
            }
            if outer || row == 0 { EAR } else { EAR_IN }
        }
        (12, _) => ball(at, at.size.x * 0.5),
        _ => {
            let rows = at.size.y.round() as i32;
            if at.front() && at.row() == rows - 1 {
                CLAW
            } else if at.bottom() {
                mix(SKIN, SEAM, 0.3)
            } else if at.row() == 0 {
                mix(SKIN, PLATE, 0.6)
            } else {
                SKIN
            }
        }
    };
    Some(pelt(colour, at, 0.09))
}

/// Paints the armadillo or its young.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let baby = t == la::ARMADILLO_BABY;
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| armadillo_texel(baby, at, &bones[at.bone].boxes[at.cube]));
}
