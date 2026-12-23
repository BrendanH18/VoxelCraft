//! v1.14 Track 12: the goat on Java 26.4.1's `GoatModel` (64 × 64) and the
//! kid on `BabyGoatModel` (64 × 64), textured, with each horn a goat still
//! has. `GoatModel.setupAnim` lowers the head as it readies a ram
//! (`getRammingXHeadRot`); a kid carries its head 22.5 degrees down.

use std::f32::consts::{FRAC_PI_6, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::brush::{ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const HEAD: usize = 0;
const LEFT_HORN: usize = 1;
const RIGHT_HORN: usize = 2;
const NOSE: usize = 3;
const BODY: usize = 4;

/// `GoatModel.createBodyLayer`: the head (ears and beard) with its horns
/// and nose, the body under its fleece, left and right hind legs, left and
/// right front legs.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(
        &[
            jtex([-6.0, -11.0, -10.0], [3.0, 2.0, 1.0], [2, 61]),
            jtex([2.0, -11.0, -10.0], [3.0, 2.0, 1.0], [2, 61]).mirrored(),
            jtex([-0.5, -3.0, -14.0], [0.0, 7.0, 5.0], [23, 52]).mirrored(),
        ],
        ROOT,
        [1.0, 14.0, 0.0],
        ZERO,
    ),
    bone(&[jtex([-0.01, -16.0, -10.0], [2.0, 7.0, 2.0], [12, 55])], HEAD as u8, ZERO, ZERO),
    bone(&[jtex([-2.99, -16.0, -10.0], [2.0, 7.0, 2.0], [12, 55])], HEAD as u8, ZERO, ZERO),
    bone(
        &[jtex([-3.0, -4.0, -8.0], [5.0, 7.0, 10.0], [34, 46])],
        HEAD as u8,
        [0.0, -8.0, -8.0],
        [0.959_931_1, 0.0, 0.0],
    ),
    bone(
        &[jtex([-4.0, -17.0, -7.0], [9.0, 11.0, 16.0], [1, 1]), jtex([-5.0, -18.0, -8.0], [11.0, 14.0, 11.0], [0, 28])],
        ROOT,
        [0.0, 24.0, 0.0],
        ZERO,
    ),
    bone(&[jtex([0.0, 4.0, 0.0], [3.0, 6.0, 3.0], [36, 29])], ROOT, [1.0, 14.0, 4.0], ZERO),
    bone(&[jtex([0.0, 4.0, 0.0], [3.0, 6.0, 3.0], [49, 29])], ROOT, [-3.0, 14.0, 4.0], ZERO),
    bone(&[jtex([0.0, 0.0, 0.0], [3.0, 10.0, 3.0], [49, 2])], ROOT, [1.0, 14.0, -6.0], ZERO),
    bone(&[jtex([0.0, 0.0, 0.0], [3.0, 10.0, 3.0], [35, 2])], ROOT, [-3.0, 14.0, -6.0], ZERO),
];
/// Right hind, left hind, right front, left front.
const LEGS: [usize; 4] = [6, 5, 8, 7];

const KID_LEGS: [usize; 4] = [1, 0, 2, 3];
const KID_BODY: usize = 4;
const KID_HEAD: usize = 5;
const KID_RIGHT_HORN: usize = 6;
const KID_LEFT_HORN: usize = 7;

const LEG: [f32; 3] = [-1.0, -0.5, -1.0];
const LEG_SIZE: [f32; 3] = [2.0, 5.0, 2.0];

/// `BabyGoatModel.createBodyLayer`: left and right hind legs, right and
/// left front legs, the body under its fleece, the head (`HeadMain` is the
/// same box again), right and left horns, right and left ears.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(&[jtex(LEG, LEG_SIZE, [29, 12])], ROOT, [1.5, 19.5, 3.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [21, 12])], ROOT, [-1.5, 19.5, 3.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [21, 5])], ROOT, [-1.5, 19.5, -2.0], ZERO),
    bone(&[jtex(LEG, LEG_SIZE, [29, 5])], ROOT, [1.5, 19.5, -2.0], ZERO),
    bone(
        &[jtex([-3.0, -2.3, -4.5], [6.0, 5.0, 9.0], [0, 10]), jtex([-2.5, -2.2, -4.0], [5.0, 4.0, 8.0], [0, 24])],
        ROOT,
        [0.0, 17.8, 0.0],
        ZERO,
    ),
    bone(&[jtex([-2.0, -3.8126, -5.1548], [4.0, 4.0, 6.0], [0, 0])], ROOT, [0.0, 15.5, -3.0], [0.4363, 0.0, 0.0]),
    bone(
        &[jtex([0.0, -4.5, 0.0], [1.0, 2.0, 1.0], [24, 0]).mirrored()],
        KID_HEAD as u8,
        [-1.5, -1.5, -1.0],
        [-PI / 8.0, 0.0, 0.0],
    ),
    bone(
        &[jtex([2.0, -4.5, 0.0], [1.0, 2.0, 1.0], [24, 0]).mirrored()],
        KID_HEAD as u8,
        [-1.5, -1.5, -1.0],
        [-PI / 8.0, 0.0, 0.0],
    ),
    bone(
        &[jtex([-2.0, -0.5, -0.5], [2.0, 1.0, 1.0], [0, 12]).mirrored()],
        KID_HEAD as u8,
        [-1.7, -2.3126, 0.1452],
        [0.0, -FRAC_PI_6, 0.0],
    ),
    bone(
        &[jtex([0.0, -0.5, -0.5], [2.0, 1.0, 1.0], [0, 12])],
        KID_HEAD as u8,
        [1.7, -2.3126, 0.1452],
        [0.0, FRAC_PI_6, 0.0],
    ),
];

/// `GoatModel.setupAnim` (`QuadrupedModel`'s walk and look): the head goes
/// down by `getRammingXHeadRot` while the goat readies its ram
/// (`lowerHeadTick` of 20 ticks, here `ramming` of 1; to 30 degrees, a
/// kid's to 52.5), and a horn shows while the goat has it.
pub(in crate::entity::model) fn goat(m: &Mob, baby: bool) -> Parts {
    let mut r = Rig::new(if baby { BABY } else { ADULT });
    let (head, legs, right, left) =
        if baby { (KID_HEAD, KID_LEGS, KID_RIGHT_HORN, KID_LEFT_HORN) } else { (HEAD, LEGS, RIGHT_HORN, LEFT_HORN) };
    r.look(head, m);
    r.quadruped_walk(m, legs, motion::LEG_SWING);
    let a = m.animal.as_deref();
    let ramming = a.map_or(0.0, |a| a.ramming).min(1.0);
    if ramming > 0.0 {
        r.x_rot(head, ramming * if baby { 52.5f32 } else { 30.0 }.to_radians());
    } else if baby {
        r.x_rot(head, PI / 8.0);
    }
    let (horns, one_left) = a.map_or((2, false), |a| (a.horns, a.left_horn));
    r.shown[right] = horns == 2 || horns == 1 && !one_left;
    r.shown[left] = horns == 2 || horns == 1 && one_left;
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(if baby { la::GOAT_BABY } else { la::GOAT }));
    p
}

// ---------------------------------------------------------------- art

const FLEECE: Rgb = [242, 237, 226];
const SHADE: Rgb = [218, 208, 192];
/// The short hair under the fleece, on the legs and down the nose.
const TAN: Rgb = [190, 164, 134];
const UNDER: Rgb = [214, 192, 164];
const HOOF: Rgb = [64, 56, 56];
const HORN: Rgb = [122, 112, 104];
const HORN_RING: Rgb = [90, 82, 78];
const BEARD: Rgb = [206, 186, 156];
const EYE: Rgb = [218, 160, 52];
const SLOT: Rgb = [30, 24, 26];
const PINK: Rgb = [206, 146, 136];

/// The left side of the nose, front to the right: an amber eye with its
/// bar pupil, a nostril at the end and the line of the mouth.
const NOSE_SIDE: [&str; 7] =
    ["          ", "   aaaa   ", "   appa   ", "          ", "         n", "      mmmm", "          "];

/// Locks of fleece hanging to different lengths, cut from its hem.
fn hem(at: &At, face: Face, col: i32, row: i32, rows: i32, longest: i32) -> bool {
    let side = match face {
        Face::West => 0,
        Face::North => 1,
        Face::East => 2,
        _ => 3,
    };
    let lock = hash((col + 1) / 2, side, 0x60A7);
    let cut = (lock * (longest as f32 + 0.99)) as i32 - i32::from(hash(at.texel[0], side, 0x60A8) > 0.6);
    row >= rows - cut
}

fn goat_texel(at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let colour = match (at.bone, at.cube) {
        // The beard: one plane of long hair, ragged at its end.
        (HEAD, 2) => {
            let long = [5, 7, 6, 4, 3][if face == Face::West { 4 - col } else { col }.clamp(0, 4) as usize];
            if row >= long {
                return None;
            }
            if (col + row) % 3 == 0 { mix(BEARD, TAN, 0.5) } else { BEARD }
        }
        (HEAD, _) => {
            if at.front() {
                if row == 1 { PINK } else { mix(TAN, PINK, 0.4) }
            } else {
                TAN
            }
        }
        (LEFT_HORN | RIGHT_HORN, _) => {
            if face == Face::Down || row % 2 == 1 {
                HORN_RING
            } else {
                mix(HORN, [255; 3], 0.06 * row as f32)
            }
        }
        (NOSE, _) => match face {
            Face::West | Face::East => {
                let x = if face == Face::East { 9 - col } else { col };
                match ink(&NOSE_SIDE, x, row) {
                    b'a' => return Some(speckle(EYE, at, 0.03)),
                    b'p' => return Some(speckle(SLOT, at, 0.0)),
                    b'n' => return Some(speckle(SLOT, at, 0.0)),
                    b'm' => TAN,
                    _ if x >= 8 => UNDER,
                    _ => FLEECE,
                }
            }
            Face::North => {
                // The muzzle's end.
                if row == 0 {
                    mix(TAN, PINK, 0.35)
                } else if row == 4 && (1..=3).contains(&col) {
                    TAN
                } else if row == 1 && (col == 1 || col == 3) {
                    SLOT
                } else {
                    UNDER
                }
            }
            // The brow and the tan blaze down to the muzzle.
            Face::Down if (1..=3).contains(&col) && (row >= 4 || col == 2 && row >= 2) => TAN,
            Face::Down => FLEECE,
            Face::Up => UNDER,
            Face::South => FLEECE,
        },
        (BODY, 1) => {
            // The fleece: a mantle over the shoulders, open underneath.
            if face == Face::Up || face != Face::Down && hem(at, face, col, row, 14, 4) {
                return None;
            }
            if face != Face::Down && row >= 10 - i32::from(col % 3 == 0) {
                SHADE
            } else if (col / 2 + row / 3) % 3 == 0 {
                mix(FLEECE, SHADE, 0.45)
            } else {
                FLEECE
            }
        }
        (BODY, _) => {
            if at.bottom() {
                UNDER
            } else if at.back() && (4..=5).contains(&col) && row <= 3 {
                // The tail.
                if row == 3 { TAN } else { [252, 249, 242] }
            } else if at.n.y.abs() < 0.5 && row >= 8 {
                if row >= 9 + i32::from(hash(at.texel[0], 3, 0x60A9) > 0.5) { UNDER } else { SHADE }
            } else {
                FLEECE
            }
        }
        _ => {
            let rows = at.size.y.round() as i32;
            if at.bottom() || !at.top() && row >= rows - 2 {
                HOOF
            } else if row >= rows - 5 || at.top() {
                mix(TAN, SHADE, 0.35)
            } else {
                SHADE
            }
        }
    };
    Some(pelt(colour, at, 0.10))
}

/// The kid's face: the same eyes, set lower and wider.
const KID_SIDE: [&str; 4] = ["      ", "  aa  ", "  pp n", "    mm"];

fn kid_texel(at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let colour = match (at.bone, at.cube) {
        (KID_BODY, 0) => {
            if face == Face::Up || face != Face::Down && hem(at, face, col, row, 5, 2) {
                return None;
            }
            if face != Face::Down && row >= 3 || (col + row) % 4 == 0 { mix(FLEECE, SHADE, 0.6) } else { FLEECE }
        }
        (KID_BODY, _) => UNDER,
        (KID_HEAD, _) => match face {
            Face::West | Face::East => {
                let x = if face == Face::East { 5 - col } else { col };
                match ink(&KID_SIDE, x, row) {
                    b'a' => return Some(speckle(EYE, at, 0.03)),
                    b'p' => return Some(speckle(SLOT, at, 0.0)),
                    b'n' => mix(TAN, SLOT, 0.4),
                    b'm' => UNDER,
                    _ => FLEECE,
                }
            }
            Face::North => match (row, col) {
                (0, _) => FLEECE,
                (1, 1 | 2) => TAN,
                (2, 0 | 3) => SLOT,
                (2, _) => mix(TAN, PINK, 0.6),
                _ => UNDER,
            },
            Face::Down if row >= 3 && (1..=2).contains(&col) => TAN,
            Face::Up => UNDER,
            _ => FLEECE,
        },
        (KID_RIGHT_HORN | KID_LEFT_HORN, _) => {
            if row == 0 {
                HORN
            } else {
                HORN_RING
            }
        }
        (8 | 9, _) => {
            if at.front() {
                PINK
            } else {
                TAN
            }
        }
        _ => {
            if at.bottom() || row >= 4 && !at.top() {
                HOOF
            } else if row >= 2 {
                mix(TAN, SHADE, 0.4)
            } else {
                SHADE
            }
        }
    };
    Some(pelt(colour, at, 0.10))
}

/// Paints the goat or the kid.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == la::GOAT {
        paint_bones(img, ADULT, |at| goat_texel(at, &ADULT[at.bone].boxes[at.cube]));
    } else {
        paint_bones(img, BABY, |at| kid_texel(at, &BABY[at.bone].boxes[at.cube]));
    }
}
