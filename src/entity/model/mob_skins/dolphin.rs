//! v1.14 Track 13: the dolphin on Java 26.4's `DolphinModel` and its calf on
//! `BabyDolphinModel` (both 64 × 64). Everything hangs from the body, which
//! pitches and turns with where the dolphin looks. [`super::super::water_mobs`]
//! poses them.

use std::f32::consts::{FRAC_PI_3, PI};

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// The bones both models share, in this order; then the back fin and the two
/// flippers (left, right).
pub(in crate::entity::model) const BODY_BONE: usize = 0;
pub(in crate::entity::model) const TAIL_BONE: usize = 1;
pub(in crate::entity::model) const TAIL_FIN_BONE: usize = 2;

static BODY: &[Cuboid] = &[jtex([-4.0, -7.0, 0.0], [8.0, 7.0, 13.0], [22, 0])];
static BACK_FIN: &[Cuboid] = &[jtex([-0.5, 0.0, 8.0], [1.0, 4.0, 5.0], [51, 0])];
static LEFT_FIN: &[Cuboid] = &[jtex([-0.5, -4.0, 0.0], [1.0, 4.0, 7.0], [48, 20]).mirrored()];
static RIGHT_FIN: &[Cuboid] = &[jtex([-0.5, -4.0, 0.0], [1.0, 4.0, 7.0], [48, 20])];
static TAIL: &[Cuboid] = &[jtex([-2.0, -2.5, 0.0], [4.0, 5.0, 11.0], [0, 19])];
static TAIL_FIN: &[Cuboid] = &[jtex([-5.0, -0.5, 0.0], [10.0, 1.0, 6.0], [19, 20])];
static HEAD: &[Cuboid] = &[jtex([-4.0, -3.0, -3.0], [8.0, 7.0, 6.0], [0, 0])];
static NOSE: &[Cuboid] = &[jtex([-1.0, 2.0, -7.0], [2.0, 2.0, 4.0], [0, 13])];

pub(in crate::entity::model) static DOLPHIN_BONES: &[Bone] = &[
    bone(BODY, ROOT, [0.0, 22.0, -5.0], ZERO),
    bone(TAIL, 0, [0.0, -2.5, 11.0], [-0.104_719_76, 0.0, 0.0]),
    bone(TAIL_FIN, 1, [0.0, 0.0, 9.0], ZERO),
    bone(HEAD, 0, [0.0, -4.0, -3.0], ZERO),
    bone(NOSE, 3, ZERO, ZERO),
    bone(BACK_FIN, 0, ZERO, [FRAC_PI_3, 0.0, 0.0]),
    bone(LEFT_FIN, 0, [2.0, -2.0, 4.0], [FRAC_PI_3, 0.0, PI * 2.0 / 3.0]),
    bone(RIGHT_FIN, 0, [-2.0, -2.0, 4.0], [FRAC_PI_3, 0.0, -PI * 2.0 / 3.0]),
];

static BABY_BODY: &[Cuboid] = &[jtex([-3.0, -2.5, -4.0], [6.0, 5.0, 8.0], [20, 0])];
static BABY_HEAD: &[Cuboid] = &[jtex([-3.0, -3.5, -4.0], [6.0, 5.0, 4.0], [0, 0])];
static BABY_NOSE: &[Cuboid] = &[jtex([-1.0, -1.0, -2.0], [2.0; 3], [0, 9])];
static BABY_LEFT_FIN: &[Cuboid] = &[jtex([-0.5, -1.5, -0.5], [1.0, 3.0, 6.0], [34, 18])];
static BABY_RIGHT_FIN: &[Cuboid] = &[jtex([-0.5, -1.5, -0.5], [1.0, 3.0, 6.0], [48, 18]).mirrored()];
static BABY_TAIL: &[Cuboid] = &[jtex([-2.0, -1.5, 0.0], [4.0, 3.0, 7.0], [0, 13])];
static BABY_TAIL_FIN: &[Cuboid] = &[jtex([-4.0, -0.5, -1.0], [8.0, 1.0, 4.0], [22, 13])];
static BABY_BACK_FIN: &[Cuboid] = &[jtex([-0.5, -1.0, 1.0], [1.0, 3.0, 4.0], [42, 0])];

pub(in crate::entity::model) static DOLPHIN_BABY_BONES: &[Bone] = &[
    bone(BABY_BODY, ROOT, [0.0, 21.5, 0.0], ZERO),
    bone(BABY_TAIL, 0, [0.0, 1.0, 4.0], ZERO),
    bone(BABY_TAIL_FIN, 1, [0.0, 0.0, 6.0], ZERO),
    bone(BABY_HEAD, 0, [0.0, 1.0, -4.0], ZERO),
    bone(BABY_NOSE, 3, [0.0, 0.5, -4.0], ZERO),
    bone(BABY_BACK_FIN, 0, [0.0, -1.0, -2.7], [0.8727, 0.0, 0.0]),
    bone(BABY_LEFT_FIN, 0, [1.8, 0.85, -2.6], [0.8727, 0.0, 1.7017]),
    bone(BABY_RIGHT_FIN, 0, [-1.8, 0.85, -2.6], [0.8727, 0.0, -1.7017]),
];

// ---------------------------------------------------------------------- art

/// The cape over the back, the flank, the pale belly, and the lines on them.
struct Coat {
    cape: Rgb,
    flank: Rgb,
    belly: Rgb,
    fin: Rgb,
    line: Rgb,
}

const ADULT: Coat = Coat {
    cape: [98, 118, 140],
    flank: [146, 166, 182],
    belly: [214, 222, 224],
    fin: [84, 102, 124],
    line: [62, 74, 92],
};
const CALF: Coat = Coat {
    cape: [116, 138, 158],
    flank: [164, 184, 198],
    belly: [224, 230, 230],
    fin: [100, 120, 142],
    line: [72, 86, 104],
};
const EYE: Rgb = [16, 18, 24];

/// Slate over the back, shaded down a grey flank to a white belly, the edge
/// between them dipping behind the flippers; an eye behind the end of the
/// mouth.
fn texel(at: &At, coat: &Coat, baby: bool) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let grain = |c: Rgb| Some(speckle(c, at, 0.035));
    match at.bone {
        0 | 1 | 3 => {
            let rows = at.size.y.round() as i32;
            if at.bone == 3 {
                let eye = if baby { [2, 1] } else { [3, 2] };
                if at.on < 2 && [y, z] == eye {
                    return Some(shade(EYE, 1.0));
                }
                if at.on < 2 && !baby && y == eye[0] && z == eye[1] + 1 {
                    return grain(coat.line);
                }
                // The blowhole.
                if at.on == TOP && at.inset() == at.size.x.round() as i32 / 2 - 1 && z == at.size.z.round() as i32 - 2 {
                    return grain(coat.line);
                }
            }
            let down = match at.on {
                TOP => 0.0,
                BOTTOM => 1.0,
                _ => (y as f32 + 0.5) / rows as f32,
            };
            // How far down the cape and the flank reach here.
            let dip = 0.05 * (at.p.z * 0.45).sin() + 0.06 * (at.cloud(3.0, 0xD01) - 0.5);
            let tail = if at.bone == 1 { 0.18 } else { 0.0 };
            let c = if down < 0.3 + dip + tail {
                coat.cape
            } else if down < 0.44 + dip + tail {
                mix(coat.cape, coat.flank, 0.55)
            } else if down < 0.68 + dip {
                coat.flank
            } else if down < 0.8 + dip * 0.5 {
                mix(coat.flank, coat.belly, 0.55)
            } else {
                coat.belly
            };
            grain(c)
        }
        // The beak: dark above, white below, the mouth between them.
        4 => {
            let c = match at.on {
                TOP => coat.cape,
                BOTTOM => coat.belly,
                _ if y == 0 => mix(coat.cape, coat.flank, 0.5),
                _ => coat.belly,
            };
            if at.on < 2 && y == 1 && z >= at.size.z.round() as i32 - 1 {
                return grain(coat.line);
            }
            grain(c)
        }
        // Fluke and fins, darker to their trailing edges, paler beneath.
        2 => {
            let deep = at.size.z.round() as i32;
            let c = if at.on == BOTTOM { mix(coat.fin, coat.flank, 0.55) } else { coat.fin };
            let edge = z == deep - 1 || z == 0 || x == 0 || x == at.size.x.round() as i32 - 1;
            grain(if edge { mix(c, coat.line, 0.45) } else { c })
        }
        _ => {
            let edge = y == 0 || at.on < 2 && z == [5, 7, 7][at.bone - 5] - 1 - i32::from(baby);
            grain(if edge { mix(coat.fin, coat.line, 0.45) } else { coat.fin })
        }
    }
}

/// Paints one of the dolphins' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::DOLPHIN {
        paint_bones(img, DOLPHIN_BONES, |at| texel(at, &ADULT, false));
    } else {
        paint_bones(img, DOLPHIN_BABY_BONES, |at| texel(at, &CALF, true));
    }
}
