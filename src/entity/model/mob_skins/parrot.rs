//! v1.14 Track 12: the parrot on Java 26.4.1's `ParrotModel` (32 × 32),
//! textured in its five colours, with `ParrotModel.setupAnim`'s poses:
//! standing, sitting, flying, dancing by a jukebox (`PARTY`) and riding a
//! shoulder (`ON_SHOULDER`, drawn by the player's shoulder layer).

use std::f32::consts::{FRAC_PI_6, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::brush::{ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const BODY: usize = 0;
const TAIL: usize = 1;
const LEFT_WING: usize = 2;
const RIGHT_WING: usize = 3;
const HEAD: usize = 4;
const LEFT_LEG: usize = 9;
const RIGHT_LEG: usize = 10;

const ZERO: [f32; 3] = [0.0; 3];
const WING: &[Cuboid] = &[jtex([-0.5, 0.0, -1.5], [1.0, 5.0, 3.0], [19, 8])];
const LEG: &[Cuboid] = &[jtex([-0.5, 0.0, -0.5], [1.0, 2.0, 1.0], [14, 18])];

/// `ParrotModel.createBodyLayer`: body, tail, left and right wing, head
/// with its crown, two beak halves and crest, left and right leg.
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[jtex([-1.5, 0.0, -1.5], [3.0, 6.0, 3.0], [2, 8])], ROOT, [0.0, 16.5, -3.0], [0.4937, 0.0, 0.0]),
    bone(&[jtex([-1.5, -1.0, -1.0], [3.0, 4.0, 1.0], [22, 1])], ROOT, [0.0, 21.07, 1.16], [1.015, 0.0, 0.0]),
    bone(WING, ROOT, [1.5, 16.94, -2.76], [-0.6981, -PI, 0.0]),
    bone(WING, ROOT, [-1.5, 16.94, -2.76], [-0.6981, -PI, 0.0]),
    bone(&[jtex([-1.0, -1.5, -1.0], [2.0, 3.0, 2.0], [2, 2])], ROOT, [0.0, 15.69, -2.76], ZERO),
    bone(&[jtex([-1.0, -0.5, -2.0], [2.0, 1.0, 4.0], [10, 0])], HEAD as u8, [0.0, -2.0, -1.0], ZERO),
    bone(&[jtex([-0.5, -1.0, -0.5], [1.0, 2.0, 1.0], [11, 7])], HEAD as u8, [0.0, -0.5, -1.5], ZERO),
    bone(&[jtex([-0.5, 0.0, -0.5], [1.0, 2.0, 1.0], [16, 7])], HEAD as u8, [0.0, -1.75, -2.45], ZERO),
    bone(&[jtex([0.0, -4.0, -2.0], [0.0, 5.0, 4.0], [2, 18])], HEAD as u8, [0.0, -2.15, 0.15], [-0.2214, 0.0, 0.0]),
    bone(LEG, ROOT, [1.0, 22.0, -1.05], [-0.0299, 0.0, 0.0]),
    bone(LEG, ROOT, [-1.0, 22.0, -1.05], [-0.0299, 0.0, 0.0]),
];

/// `ParrotModel.getPose` and `setupAnim`.
pub(in crate::entity::model) fn parrot(m: &Mob, time: f32, alpha: f32) -> Parts {
    let a = m.animal.as_deref();
    let mut r = Rig::new(BONES);
    let age = age_ticks(time);
    let flap = flap_angle(m, alpha);
    r.look(HEAD, m);
    let shoulder = a.is_some_and(|a| a.perched.is_some());
    let party = !shoulder && a.is_some_and(|a| a.dancing);
    let sitting = !party && !shoulder && a.is_some_and(|a| a.sit_pose);
    let flying = !party && !sitting && !shoulder && !m.on_ground;
    const UPPER: [usize; 5] = [HEAD, TAIL, BODY, LEFT_WING, RIGHT_WING];
    const LEGS: [usize; 2] = [LEFT_LEG, RIGHT_LEG];
    let mut open = 0.0873;
    if party {
        // `prepare(PARTY)`: the feet splayed 20 degrees; then everything
        // but the feet circles a pixel round.
        (r.rot[LEFT_LEG][2], r.rot[RIGHT_LEG][2]) = (-PI / 9.0, PI / 9.0);
        for i in UPPER {
            r.at[i][0] += age.cos();
            r.at[i][1] += age.sin();
        }
        r.rot[HEAD] = [0.0, 0.0, age.sin() * 0.4];
        open += flap;
    } else if sitting {
        for i in UPPER.into_iter().chain(LEGS) {
            r.at[i][1] += 1.0;
        }
        r.rot[TAIL][0] += FRAC_PI_6;
        for leg in LEGS {
            r.rot[leg][0] += 1.0;
        }
    } else {
        if flying {
            for leg in LEGS {
                r.rot[leg][0] += PI * 2.0 / 9.0;
            }
        } else if !shoulder {
            let step = walk_cos(m) * motion::LEG_SWING;
            r.rot[LEFT_LEG][0] += step;
            r.rot[RIGHT_LEG][0] -= step;
        }
        let bob = flap * 0.3;
        for i in UPPER.into_iter().chain(LEGS) {
            r.at[i][1] += bob;
        }
        r.rot[TAIL][0] += walk_cos(m) * 0.3;
        open += flap;
    }
    (r.rot[LEFT_WING][2], r.rot[RIGHT_WING][2]) = (-open, open);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(la::PARROT + Tex::from(a.map_or(0, |a| a.variant % 5))));
    p
}

// ---------------------------------------------------------------- art

struct Plumage {
    chest: Rgb,
    back: Rgb,
    crown: Rgb,
    /// The wing's shoulder, middle and tip.
    wing: [Rgb; 3],
    /// The tail at its root and its end.
    tail: [Rgb; 2],
    /// The bare skin round the eye.
    face: Rgb,
    beak: Rgb,
}

/// `Parrot.Variant` order.
static PLUMAGE: [Plumage; 5] = [
    Plumage {
        chest: [226, 52, 40],
        back: [198, 38, 38],
        crown: [230, 58, 42],
        wing: [[206, 42, 38], [250, 196, 48], [44, 92, 206]],
        tail: [[206, 42, 38], [52, 104, 214]],
        face: [250, 240, 228],
        beak: [58, 52, 58],
    },
    Plumage {
        chest: [66, 134, 236],
        back: [36, 84, 204],
        crown: [54, 116, 230],
        wing: [[42, 96, 216], [32, 72, 188], [24, 44, 132]],
        tail: [[36, 84, 204], [26, 48, 144]],
        face: [250, 214, 78],
        beak: [48, 46, 58],
    },
    Plumage {
        chest: [142, 220, 66],
        back: [78, 176, 48],
        crown: [104, 200, 56],
        wing: [[88, 186, 50], [226, 66, 48], [42, 118, 60]],
        tail: [[78, 176, 48], [246, 206, 70]],
        face: [226, 246, 178],
        beak: [240, 190, 116],
    },
    Plumage {
        chest: [250, 188, 42],
        back: [38, 156, 220],
        crown: [44, 170, 232],
        wing: [[42, 164, 226], [30, 132, 206], [34, 82, 172]],
        tail: [[38, 156, 220], [28, 96, 184]],
        face: [250, 246, 238],
        beak: [48, 46, 56],
    },
    Plumage {
        chest: [184, 188, 198],
        back: [138, 142, 156],
        crown: [166, 170, 182],
        wing: [[142, 146, 160], [116, 120, 136], [82, 84, 100]],
        tail: [[214, 48, 56], [164, 30, 44]],
        face: [234, 236, 240],
        beak: [56, 54, 64],
    },
];
const EYE: Rgb = [26, 22, 26];
const FOOT: Rgb = [108, 98, 102];

/// The crest swept back off the brow, on one face of its plane (front to
/// the right).
const CREST: [&str; 5] = ["##  ", " ## ", " ###", "  ##", "   #"];

fn parrot_texel(s: &Plumage, at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let colour = match at.bone {
        BODY => match face {
            Face::North => {
                if row <= 1 && col == 1 {
                    mix(s.chest, s.crown, 0.4)
                } else if (row + col) % 2 == 1 && row > 1 {
                    mix(s.chest, s.back, 0.25)
                } else {
                    s.chest
                }
            }
            Face::Down => s.crown,
            // The front texel of each side is still chest.
            Face::West if col == 2 => s.chest,
            Face::East if col == 0 => s.chest,
            _ => s.back,
        },
        TAIL => {
            if row >= 2 && face != Face::Down {
                if col % 2 == 0 { s.tail[1] } else { mix(s.tail[1], s.tail[0], 0.4) }
            } else {
                s.tail[0]
            }
        }
        LEFT_WING | RIGHT_WING => {
            // Feathers in three bands, each row stepped back.
            let band = match face {
                Face::Down => 0,
                Face::Up => 2,
                _ => match row + i32::from(col == 0) {
                    0..=1 => 0,
                    2 => 1,
                    _ => 2,
                },
            };
            let c = s.wing[band];
            if band == 2 && (col + row) % 2 == 0 { mix(c, [0; 3], 0.16) } else { c }
        }
        HEAD => match face {
            // The eye at the front of each side, bare skin under it.
            Face::West | Face::East => {
                let front = if face == Face::West { 1 - col } else { col };
                match (front, row) {
                    (0, 0) => return Some(speckle(EYE, at, 0.0)),
                    (_, 2) if front == 1 => s.crown,
                    (0, _) | (1, 1) => s.face,
                    _ => s.crown,
                }
            }
            Face::North => s.face,
            Face::Up => s.chest,
            _ => s.crown,
        },
        5 => {
            if face == Face::North {
                mix(s.crown, s.face, 0.35)
            } else {
                s.crown
            }
        }
        6 => mix(s.beak, [255; 3], if at.front() { 0.10 } else { 0.2 }),
        7 => mix(s.beak, [255; 3], if row == 0 { 0.28 } else { 0.04 }),
        8 => {
            if face != Face::West || ink(&CREST, col, row) != b'#' {
                return None;
            }
            if row <= 1 { s.wing[1] } else { s.crown }
        }
        _ => FOOT,
    };
    Some(pelt(colour, at, 0.07))
}

/// Paints a parrot.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let s = &PLUMAGE[usize::from(t - la::PARROT)];
    paint_bones(img, BONES, |at| parrot_texel(s, at, &BONES[at.bone].boxes[at.cube]));
}
