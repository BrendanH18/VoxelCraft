//! v1.14 Track 12: the fox on Java 26.4.1's `AdultFoxModel` (48 × 32) and
//! `BabyFoxModel` (32 × 32), textured: red and snow, and each asleep with
//! its eyes shut (`fox_sleep`, `fox_snow_sleep`). The poses are
//! `fox_model`'s and `baby_rigs::fox`'s.

use std::f32::consts::FRAC_PI_2;

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::brush::{ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const HEAD: usize = 0;

const LEG: [f32; 3] = [2.0, 0.5, -1.0];
const LEG_SIZE: [f32; 3] = [2.0, 6.0, 2.0];
const RIGHT: &[Cuboid] = &[jtexg(LEG, LEG_SIZE, 0.001, [13, 24])];
const LEFT: &[Cuboid] = &[jtexg(LEG, LEG_SIZE, 0.001, [4, 24])];

/// `AdultFoxModel.createBodyLayer`: head, body, right and left hind legs,
/// right and left front legs, tail.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(
        &[
            jtex([-3.0, -2.0, -5.0], [8.0, 6.0, 6.0], [1, 5]),
            jtex([-3.0, -4.0, -4.0], [2.0, 2.0, 1.0], [8, 1]),
            jtex([3.0, -4.0, -4.0], [2.0, 2.0, 1.0], [15, 1]),
            jtex([-1.0, 2.01, -8.0], [4.0, 2.0, 3.0], [6, 18]),
        ],
        ROOT,
        [-1.0, 16.5, -3.0],
        ZERO,
    ),
    bone(&[jtex([-3.0, 3.999, -3.5], [6.0, 11.0, 6.0], [24, 15])], ROOT, [0.0, 16.0, -6.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(RIGHT, ROOT, [-5.0, 17.5, 7.0], ZERO),
    bone(LEFT, ROOT, [-1.0, 17.5, 7.0], ZERO),
    bone(RIGHT, ROOT, [-5.0, 17.5, 0.0], ZERO),
    bone(LEFT, ROOT, [-1.0, 17.5, 0.0], ZERO),
    bone(&[jtex([2.0, 0.0, -1.0], [4.0, 9.0, 5.0], [30, 0])], 1, [-4.0, 15.0, -1.0], [-0.052_359_88, 0.0, 0.0]),
];

const KIT_LEG: [f32; 3] = [-1.0, 0.0, -1.0];
const KIT_RIGHT: &[Cuboid] = &[jtex(KIT_LEG, [2.0; 3], [22, 4])];
const KIT_LEFT: &[Cuboid] = &[jtex(KIT_LEG, [2.0; 3], [22, 0])];

/// `BabyFoxModel.createBodyLayer`: head, right and left hind legs, right
/// and left front legs, body, tail.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(
        &[
            jtex([-3.0, -2.125, -5.125], [6.0, 5.0, 5.0], [0, 0]),
            jtex([-3.0, -4.125, -4.125], [2.0, 2.0, 1.0], [22, 8]),
            jtex([1.0, -4.125, -4.125], [2.0, 2.0, 1.0], [22, 11]),
            jtex([-1.0, 0.875, -7.125], [2.0, 2.0, 2.0], [18, 20]),
        ],
        ROOT,
        [0.0, 18.125, 0.125],
        ZERO,
    ),
    bone(KIT_RIGHT, ROOT, [-1.5, 22.0, 4.0], ZERO),
    bone(KIT_LEFT, ROOT, [1.5, 22.0, 4.0], ZERO),
    bone(KIT_RIGHT, ROOT, [-1.5, 22.0, 0.0], ZERO),
    bone(KIT_LEFT, ROOT, [1.5, 22.0, 0.0], ZERO),
    bone(&[jtex([-2.5, -2.0, -3.0], [5.0, 4.0, 6.0], [0, 10])], ROOT, [0.0, 20.0, 2.0], ZERO),
    bone(&[jtex([-1.5, -1.48, -1.0], [3.0, 3.0, 6.0], [0, 20])], 5, [0.0, -0.5, 3.0], ZERO),
];

/// `FoxRenderer.getTextureLocation`: the variant's, asleep its sleeping one.
pub(in crate::entity::model) fn texture(m: &Mob, baby: bool) -> Tex {
    let a = m.animal.as_deref();
    let first = if baby { la::FOX_BABY } else { la::FOX };
    first + 2 * Tex::from(a.is_some_and(|a| a.variant == 1)) + Tex::from(a.is_some_and(|a| a.sleeping))
}

// ---------------------------------------------------------------- art

struct Coat {
    fur: Rgb,
    /// The streaks along the back and the brow.
    deep: Rgb,
    pale: Rgb,
    /// Socks and the backs of the ears.
    sock: Rgb,
    ear: Rgb,
    eye: Rgb,
    glint: Rgb,
}

const RED: Coat = Coat {
    fur: [224, 122, 46],
    deep: [190, 92, 32],
    pale: [250, 238, 222],
    sock: [54, 40, 40],
    ear: [122, 66, 54],
    eye: [34, 26, 26],
    glint: [255, 252, 244],
};
const SNOW: Coat = Coat {
    fur: [238, 242, 247],
    deep: [208, 220, 233],
    pale: [252, 253, 255],
    sock: [112, 126, 148],
    ear: [198, 172, 178],
    eye: [40, 44, 58],
    glint: [255, 255, 255],
};
const NOSE: Rgb = [36, 28, 32];

/// The adult's face: eyes two texels tall with a glint, white cheeks up
/// beside them; asleep the lids are one dark line.
const FACE: [&str; 6] = ["f      f", "fdd  ddf", " eg  ge ", "wee  eew", "wwwwwwww", "wwwwwwww"];
const ASLEEP: [&str; 6] = ["f      f", "fdd  ddf", "        ", "wee  eew", "wwwwwwww", "wwwwwwww"];
const KIT: [&str; 5] = ["      ", " g  g ", "we  ew", "wwwwww", "wwwwww"];
const KIT_ASLEEP: [&str; 5] = ["      ", "      ", "ee  ee", "wwwwww", "wwwwww"];

fn fox_texel(s: &Coat, sleeping: bool, baby: bool, at: &At, c: &Cuboid) -> Rgba {
    let (face, col, row) = net_face(c, at.texel);
    let ragged = |seed: u32| hash(at.texel[0] * 3 + at.depth(), 7, seed) > 0.5;
    let (body, tail) = if baby { (5, 6) } else { (1, 6) };
    let colour = if at.bone == HEAD {
        match at.cube {
            0 if face == Face::North => {
                let art: &[&str] = match (baby, sleeping) {
                    (false, false) => &FACE,
                    (false, true) => &ASLEEP,
                    (true, false) => &KIT,
                    (true, true) => &KIT_ASLEEP,
                };
                match ink(art, col, row) {
                    // A shut lid is hair, not an eye's black.
                    b'e' if sleeping => return speckle(mix(s.eye, s.deep, 0.35), at, 0.02),
                    b'e' => return speckle(s.eye, at, 0.02),
                    b'g' => return speckle(s.glint, at, 0.0),
                    b'w' => s.pale,
                    b'd' => s.deep,
                    _ => s.fur,
                }
            }
            0 => {
                let cheek = at.bottom() || !at.top() && row >= if baby { 3 } else { 4 } && at.depth() < 3 + row % 2;
                if cheek {
                    s.pale
                } else if at.top() && at.inset() >= if baby { 2 } else { 3 } {
                    s.deep
                } else {
                    s.fur
                }
            }
            1 | 2 => {
                if at.front() && !(row == 0 && at.inset() == 0 && at.col() % 2 == 1) {
                    if row == 1 { s.ear } else { s.sock }
                } else {
                    s.sock
                }
            }
            // The snout: the nose at its end, white along the jaw.
            _ => {
                let nose = at.front() && row == 0 && (baby || at.inset() == 1)
                    || at.top() && at.depth() == 0 && !baby && at.inset() == 1;
                if nose {
                    return speckle(NOSE, at, 0.03);
                }
                if at.top() && (baby || at.inset() == 1) { s.fur } else { s.pale }
            }
        }
    } else if at.bone == body {
        let rows = at.size.y.round() as i32;
        // A white bib below the neck, which the head only half covers.
        let bib = at.front() && at.row() >= 2;
        if at.bottom() || bib || at.n.y.abs() < 0.5 && at.row() >= rows - 1 - i32::from(ragged(0xF0)) {
            s.pale
        } else if at.top() && (at.inset() >= 2 || at.inset() == 1 && ragged(0xF1)) {
            s.deep
        } else {
            s.fur
        }
    } else if at.bone == tail {
        // Along the tail, root to tip.
        let (along, tip) = if baby { (5 - at.depth().min(5), 2) } else { (8 - row.min(8), 3) };
        let along = match (baby, face) {
            (false, Face::Up) | (true, Face::South) => 0,
            (false, Face::Down) | (true, Face::North) => 8,
            _ => along,
        };
        if along < tip + i32::from(ragged(0xF2)) {
            s.pale
        } else if hash(at.texel[0], at.texel[1], 0xF3) > 0.8 {
            s.deep
        } else {
            s.fur
        }
    } else {
        // Socks, the coat's colour running a little way down into them.
        let top = if baby { 0 } else { 1 + i32::from(ragged(0xF4)) };
        if at.top() || at.row() < top { s.fur } else { s.sock }
    };
    pelt(colour, at, 0.10)
}

/// Paints a fox or a kit.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let baby = t >= la::FOX_BABY;
    let i = t - if baby { la::FOX_BABY } else { la::FOX };
    let (s, sleeping) = (if i >= 2 { &SNOW } else { &RED }, i % 2 == 1);
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| Some(fox_texel(s, sleeping, baby, at, &bones[at.bone].boxes[at.cube])));
}
