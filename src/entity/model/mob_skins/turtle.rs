//! v1.14 Track 13: the turtle on Java 26.4's `AdultTurtleModel` (128 × 64),
//! with the belly a turtle carrying an egg swells to, and its young on
//! `BabyTurtleModel` (16 × 16). [`super::super::water_mobs`] poses the adult
//! and [`super::super::baby_rigs`] the young.

use std::f32::consts::FRAC_PI_2;

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// The bones both models start with, then the adult's `egg_belly`.
pub(in crate::entity::model) const HEAD_BONE: usize = 0;
pub(in crate::entity::model) const RIGHT_HIND_LEG: usize = 2;
pub(in crate::entity::model) const LEFT_HIND_LEG: usize = 3;
pub(in crate::entity::model) const RIGHT_FRONT_LEG: usize = 4;
pub(in crate::entity::model) const LEFT_FRONT_LEG: usize = 5;
pub(in crate::entity::model) const EGG_BELLY: usize = 6;

static HEAD: &[Cuboid] = &[jtex([-3.0, -1.0, -3.0], [6.0, 5.0, 6.0], [3, 0])];
static BODY: &[Cuboid] =
    &[jtex([-9.5, 3.0, -10.0], [19.0, 20.0, 6.0], [7, 37]), jtex([-5.5, 3.0, -13.0], [11.0, 18.0, 3.0], [31, 1])];
static EGG: &[Cuboid] = &[jtex([-4.5, 3.0, -14.0], [9.0, 18.0, 1.0], [70, 33])];
static RIGHT_HIND: &[Cuboid] = &[jtex([-2.0, 0.0, 0.0], [4.0, 1.0, 10.0], [1, 23])];
static LEFT_HIND: &[Cuboid] = &[jtex([-2.0, 0.0, 0.0], [4.0, 1.0, 10.0], [1, 12])];
static RIGHT_FRONT: &[Cuboid] = &[jtex([-13.0, 0.0, -2.0], [13.0, 1.0, 5.0], [27, 30])];
static LEFT_FRONT: &[Cuboid] = &[jtex([0.0, 0.0, -2.0], [13.0, 1.0, 5.0], [27, 24])];

pub(in crate::entity::model) static TURTLE_BONES: &[Bone] = &[
    bone(HEAD, ROOT, [0.0, 19.0, -10.0], ZERO),
    bone(BODY, ROOT, [0.0, 11.0, -10.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(RIGHT_HIND, ROOT, [-3.5, 22.0, 11.0], ZERO),
    bone(LEFT_HIND, ROOT, [3.5, 22.0, 11.0], ZERO),
    bone(RIGHT_FRONT, ROOT, [-5.0, 21.0, -4.0], ZERO),
    bone(LEFT_FRONT, ROOT, [5.0, 21.0, -4.0], ZERO),
    bone(EGG, ROOT, [0.0, 11.0, -10.0], [FRAC_PI_2, 0.0, 0.0]),
];

static BABY_HEAD: &[Cuboid] = &[jtex([-1.5, -2.0, -3.0], [3.0; 3], [0, 6])];
static BABY_BODY: &[Cuboid] = &[jtex([-2.0, -1.0, -2.0], [4.0, 2.0, 4.0], [0, 0])];
static BABY_RIGHT_HIND: &[Cuboid] = &[jtex([-2.0, 0.0, -0.5], [2.0, 0.0, 1.0], [-1, 0])];
static BABY_LEFT_HIND: &[Cuboid] = &[jtex([0.0, 0.0, -0.5], [2.0, 0.0, 1.0], [-1, 1])];
static BABY_RIGHT_FRONT: &[Cuboid] = &[jtex([-2.0, 0.0, -0.5], [2.0, 0.0, 1.0], [8, 6])];
static BABY_LEFT_FRONT: &[Cuboid] = &[jtex([0.0, 0.0, -0.5], [2.0, 0.0, 1.0], [8, 7])];

pub(in crate::entity::model) static TURTLE_BABY_BONES: &[Bone] = &[
    bone(BABY_HEAD, ROOT, [0.0, 22.9, -1.0], ZERO),
    bone(BABY_BODY, ROOT, [0.0, 22.9, 1.0], ZERO),
    bone(BABY_RIGHT_HIND, ROOT, [-2.0, 23.9, 2.5], ZERO),
    bone(BABY_LEFT_HIND, ROOT, [2.0, 23.9, 2.5], ZERO),
    bone(BABY_RIGHT_FRONT, ROOT, [-2.0, 23.9, -0.5], ZERO),
    bone(BABY_LEFT_FRONT, ROOT, [2.0, 23.9, -0.5], ZERO),
];

// ---------------------------------------------------------------------- art

const SKIN: Rgb = [98, 158, 88];
const SKIN_DARK: Rgb = [62, 112, 60];
const SKIN_PALE: Rgb = [176, 204, 132];
const SCUTE: Rgb = [92, 128, 58];
const SCUTE_LIGHT: Rgb = [132, 158, 74];
const SEAM: Rgb = [50, 74, 36];
const RIM: Rgb = [116, 128, 62];
const PLASTRON: Rgb = [226, 212, 158];
const PLASTRON_SEAM: Rgb = [186, 164, 108];
const EGG_WHITE: Rgb = [240, 234, 208];
const EYE: Rgb = [18, 20, 18];

/// The back of the shell from above, 19 wide and 20 long: five plates down
/// the middle, four a side between their seams, and a rim of small ones.
fn carapace(x: i32, row: i32) -> Rgb {
    let side = (x - 9).abs();
    let edge = (9 - side).min(row).min(19 - row);
    if edge == 0 || edge == 1 {
        let along = if 9 - side <= 1 { row } else { x };
        return if along % 4 == 2 { mix(RIM, SEAM, 0.55) } else { RIM };
    }
    if edge == 2 && side > 6 || row == 2 || row == 17 {
        return SEAM;
    }
    // Down the middle the plates are six-sided: widest half way along.
    let (n, t) = ((row - 3) / 5, (row - 3) % 5);
    let half = if t == 2 { 4 } else { 3 };
    let middle = side < half;
    if side == half {
        return SEAM;
    }
    if middle {
        if t == 4 && n < 2 {
            return SEAM;
        }
        let heart = side <= 1 && (1..=2).contains(&t);
        return if heart { SCUTE_LIGHT } else { SCUTE };
    }
    // The plates beside them break where those are widest.
    if t == 2 {
        return SEAM;
    }
    if side == 6 && (t == 0 || t == 4) { SCUTE_LIGHT } else { SCUTE }
}

fn scaly(at: &At) -> Rgb {
    let v = at.cloud(1.5, 0x7E7);
    if v > 0.62 {
        SKIN_DARK
    } else if v < 0.3 {
        mix(SKIN, SKIN_PALE, 0.45)
    } else {
        SKIN
    }
}

fn adult_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let c = match (at.bone, at.cube) {
        (HEAD_BONE, _) => {
            let inset = at.inset();
            match (at.on, y) {
                (FRONT, 1) if inset == 0 => EYE,
                (FRONT, 1) if inset == 1 => SKIN_PALE,
                (RIGHT | LEFT, 1) if z == 0 => EYE,
                (RIGHT | LEFT, 1) if z == 1 => SKIN_PALE,
                // The beak's edge, and the throat below it.
                (FRONT, 3) => SEAM,
                (RIGHT | LEFT, 3) if z < 3 => SEAM,
                (BOTTOM, _) | (FRONT | RIGHT | LEFT, 4) => SKIN_PALE,
                _ => scaly(at),
            }
        }
        // The body lies on its front: its back face is the top of the shell
        // and its own depth counts up from the belly.
        (1, 0) => match at.on {
            BACK => carapace(x, y),
            FRONT => PLASTRON_SEAM,
            _ => {
                let along = if at.on < 2 { y } else { x };
                match z {
                    5 if along % 4 == 2 => SEAM,
                    5 | 4 => RIM,
                    3 => SEAM,
                    2 => mix(PLASTRON_SEAM, RIM, 0.4),
                    _ => PLASTRON_SEAM,
                }
            }
        },
        (1, _) => {
            if at.on == FRONT && (x == 5 || y % 5 == 4) {
                PLASTRON_SEAM
            } else {
                PLASTRON
            }
        }
        (EGG_BELLY, _) => {
            if at.on == FRONT && (x == 4 || y % 5 == 4) {
                mix(EGG_WHITE, PLASTRON_SEAM, 0.45)
            } else {
                EGG_WHITE
            }
        }
        // Flippers: plates over their tops, pale beneath and at the edge.
        _ => {
            if at.on == BOTTOM {
                SKIN_PALE
            } else {
                let far = match at.bone {
                    RIGHT_FRONT_LEG => x == 0,
                    LEFT_FRONT_LEG => x == 12,
                    _ => z == 9,
                };
                if far { mix(SKIN, SKIN_PALE, 0.6) } else { scaly(at) }
            }
        }
    };
    Some(speckle(c, at, 0.05))
}

fn baby_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let c = match at.bone {
        HEAD_BONE => match (at.on, y) {
            (FRONT, 1) if x != 1 => EYE,
            (RIGHT | LEFT, 1) if z == 0 => SKIN_DARK,
            (BOTTOM, _) | (_, 2) => SKIN_PALE,
            _ => mix(SKIN, SKIN_PALE, 0.25),
        },
        1 => match at.on {
            TOP => match (at.inset(), z) {
                (1, 1 | 2) => SCUTE_LIGHT,
                (0, 0 | 3) => SEAM,
                _ => SCUTE,
            },
            BOTTOM => PLASTRON,
            _ if y == 0 => RIM,
            _ => PLASTRON_SEAM,
        },
        _ => mix(SKIN, SKIN_PALE, 0.15),
    };
    Some(speckle(c, at, 0.05))
}

/// Paints one of the turtles' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::TURTLE {
        paint_bones(img, TURTLE_BONES, adult_texel);
    } else {
        paint_bones(img, TURTLE_BABY_BONES, baby_texel);
    }
}
