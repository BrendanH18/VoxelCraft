//! v1.14 Track 12: the polar bear on Java 26.4.1's `PolarBearModel` (128 ×
//! 64, drawn at 1.2) and the cub on `BabyPolarBearModel` (64 × 64),
//! textured. `PolarBearModel.setupAnim` rears the bear up by the square of
//! its stand scale; only an adult ever stands.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex};
use super::brush::{blotch, ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const HEAD: usize = 0;
const BODY: usize = 1;
const RIGHT_FRONT_LEG: usize = 4;
const LEFT_FRONT_LEG: usize = 5;

/// `createBodyLayer`'s `MeshTransformer.scaling(1.2)`.
const SCALE: f32 = 1.2;

const HIND: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 10.0, 8.0], [50, 22])];
const FRONT: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 10.0, 6.0], [50, 40])];

/// `PolarBearModel.createBodyLayer`: head, body, right and left hind legs,
/// right and left front legs.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(
        &[
            jtex([-3.5, -3.0, -3.0], [7.0, 7.0, 7.0], [0, 0]),
            jtex([-2.5, 1.0, -6.0], [5.0, 3.0, 3.0], [0, 44]),
            jtex([-4.5, -4.0, -1.0], [2.0, 2.0, 1.0], [26, 0]),
            jtex([2.5, -4.0, -1.0], [2.0, 2.0, 1.0], [26, 0]).mirrored(),
        ],
        ROOT,
        [0.0, 10.0, -16.0],
        ZERO,
    ),
    bone(
        &[
            jtex([-5.0, -13.0, -7.0], [14.0, 14.0, 11.0], [0, 19]),
            jtex([-4.0, -25.0, -7.0], [12.0, 12.0, 10.0], [39, 0]),
        ],
        ROOT,
        [-2.0, 9.0, 12.0],
        [FRAC_PI_2, 0.0, 0.0],
    ),
    bone(HIND, ROOT, [-4.5, 14.0, 6.0], ZERO),
    bone(HIND, ROOT, [4.5, 14.0, 6.0], ZERO),
    bone(FRONT, ROOT, [-3.5, 14.0, -8.0], ZERO),
    bone(FRONT, ROOT, [3.5, 14.0, -8.0], ZERO),
];

const CUB_BODY: usize = 0;
const CUB_HEAD: usize = 1;
const LEG: [f32; 3] = [-1.5, -0.5, -1.5];

/// `BabyPolarBearModel.createBodyLayer`: body, head, right and left hind
/// legs, right and left front legs.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(&[jtex([-4.0, -3.5, -6.0], [8.0, 7.0, 12.0], [0, 9])], ROOT, [0.0, 17.5, 0.0], ZERO),
    bone(
        &[
            jtex([-3.0, -2.625, -4.25], [6.0, 5.0, 4.0], [0, 0]),
            jtex([-2.0, 0.375, -6.25], [4.0, 2.0, 2.0], [20, 3]),
            jtex([-4.0, -3.625, -2.75], [2.0, 2.0, 1.0], [20, 0]),
            jtex([2.0, -3.625, -2.75], [2.0, 2.0, 1.0], [26, 0]),
        ],
        ROOT,
        [0.0, 18.625, -5.75],
        ZERO,
    ),
    bone(&[jtex(LEG, [3.0; 3], [0, 34])], ROOT, [-2.5, 21.5, 4.5], ZERO),
    bone(&[jtex(LEG, [3.0; 3], [12, 34])], ROOT, [2.5, 21.5, 4.5], ZERO),
    bone(&[jtex(LEG, [3.0; 3], [0, 28])], ROOT, [-2.5, 21.5, -4.5], ZERO),
    bone(&[jtex(LEG, [3.0; 3], [12, 28])], ROOT, [2.5, 21.5, -4.5], ZERO),
];

/// `PolarBear.getStandingAnimationScale`: how far up it stands, 0 to 1.
fn stand_scale(m: &Mob, alpha: f32) -> f32 {
    let Some(s) = m.polar_bear.as_ref() else { return 0.0 };
    // Between the last two ticks', once the animation has followed it.
    let a = &m.anim;
    let old = if a.stand == s.animation { a.o_stand } else { s.animation };
    (crate::entity::mob_anim::lerp(alpha, old, s.animation) / 6.0).clamp(0.0, 1.0)
}

/// `PolarBearModel.setupAnim` (a `QuadrupedModel`).
pub(in crate::entity::model) fn polar_bear(m: &Mob, alpha: f32, baby: bool) -> Parts {
    let mut r = Rig::new(if baby { BABY } else { ADULT });
    let (head, body) = if baby { (CUB_HEAD, CUB_BODY) } else { (HEAD, BODY) };
    if !baby {
        r.scale[MODEL_ROOT] = [SCALE; 3];
        r.at[MODEL_ROOT][1] = 24.016 * (1.0 - SCALE);
    }
    r.look(head, m);
    r.quadruped_walk(m, [2, 3, 4, 5], motion::LEG_SWING);
    let s = stand_scale(m, alpha).powi(2);
    if s > 0.0 {
        let age = if baby { 0.5 } else { 1.0 };
        r.rot[body][0] -= s * PI * 0.35;
        r.at[body][1] += s * age * 2.0;
        for leg in [RIGHT_FRONT_LEG, LEFT_FRONT_LEG] {
            r.at[leg][1] -= s * age * 20.0;
            r.at[leg][2] += s * age * 4.0;
            r.rot[leg][0] -= s * PI * 0.45;
        }
        r.at[head][1] -= s * 24.0;
        r.at[head][2] += s * 13.0;
        r.rot[head][0] += s * PI * 0.15;
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(if baby { la::POLAR_BEAR_BABY } else { la::POLAR_BEAR }));
    p
}

// ---------------------------------------------------------------- art

const FUR: Rgb = [244, 243, 236];
const SHADE: Rgb = [216, 218, 216];
const DEEP: Rgb = [190, 196, 200];
const MUZZLE: Rgb = [226, 222, 210];
const NOSE: Rgb = [38, 36, 42];
const EYE: Rgb = [30, 28, 34];
const GLINT: Rgb = [255, 255, 255];
const EAR: Rgb = [176, 160, 158];
const CLAW: Rgb = [70, 66, 72];

/// The face over the muzzle (which covers the lower three rows of the
/// middle five columns).
const FACE: [&str; 7] = ["       ", "       ", "  . .  ", " g   g ", " e   e ", ".     .", ".     ."];
const CUB_FACE: [&str; 5] = ["      ", "  ..  ", "g    g", "e    e", "      "];
/// The muzzle's end: the nose, and the mouth under it.
const SNOUT: [&str; 3] = [" nnn ", "  n  ", " mmm "];
const CUB_SNOUT: [&str; 2] = [" nn ", " mm "];

fn bear_texel(baby: bool, at: &At, c: &Cuboid) -> Rgba {
    let (face, col, row) = net_face(c, at.texel);
    let (head, body) = if baby { (CUB_HEAD, CUB_BODY) } else { (HEAD, BODY) };
    // Long hair in loose shadowed locks.
    let lock = blotch(at.p, 2.6, 0xBEA2);
    let mut colour = if lock > 0.64 { mix(FUR, SHADE, 0.7) } else { FUR };
    if at.bone == head {
        match at.cube {
            0 if face == Face::North => {
                let art: &[&str] = if baby { &CUB_FACE } else { &FACE };
                match ink(art, col, row) {
                    b'e' => return speckle(EYE, at, 0.0),
                    b'g' => return speckle(if baby { GLINT } else { mix(EYE, GLINT, 0.12) }, at, 0.0),
                    b'.' => colour = SHADE,
                    _ => {}
                }
            }
            1 => {
                colour = MUZZLE;
                if face == Face::North {
                    let art: &[&str] = if baby { &CUB_SNOUT } else { &SNOUT };
                    match ink(art, col, row) {
                        b'n' => return speckle(NOSE, at, 0.03),
                        b'm' => colour = mix(MUZZLE, NOSE, 0.45),
                        _ => {}
                    }
                } else if at.top() && at.depth() == 0 && at.inset() >= 1 {
                    return speckle(NOSE, at, 0.03);
                }
            }
            2 | 3 if at.front() && row == 1 => colour = EAR,
            _ => {}
        }
    } else if at.bone == body {
        let tail = at.back() && !baby && at.cube == 0 && (6..=7).contains(&at.col()) && (1..=3).contains(&at.row());
        if tail {
            colour = if at.row() == 3 { DEEP } else { GLINT };
        } else if at.bottom() {
            colour = SHADE;
        } else if at.n.y.abs() < 0.5 {
            // The belly's shade creeps up the flanks in locks, not a line.
            let up = at.size.y.round() as i32 - 1 - at.row();
            let lock = hash(at.texel[0] / 2, 2, 0xBEA3) * 3.0;
            if (up as f32) < lock {
                colour = if up == 0 { DEEP } else { SHADE };
            }
        }
    } else {
        let rows = at.size.y.round() as i32;
        if at.bottom() {
            colour = mix(DEEP, NOSE, 0.35);
        } else if at.front() && at.row() == rows - 1 && (baby || at.col() % 2 == 0 || at.inset() == 0) {
            colour = if baby { DEEP } else { CLAW };
        } else if at.row() >= rows - 2 {
            colour = SHADE;
        }
    }
    pelt(colour, at, 0.06)
}

/// Paints the polar bear or its cub.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let baby = t == la::POLAR_BEAR_BABY;
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| Some(bear_texel(baby, at, &bones[at.bone].boxes[at.cube])));
}
