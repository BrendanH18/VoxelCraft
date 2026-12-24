//! v1.14 Track 13: the frog on Java 26.4's `FrogModel` (48 × 48), one
//! texture a climate. The head is a lid over the body: the body's open top
//! and the head's open underside show the mouth's two planes when it lifts,
//! and the tongue lies between them. [`super::super::water_mobs`] poses it.

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// `FrogModel`'s parts, by the names `FrogAnimation`'s keyframes use.
pub(in crate::entity::model) mod part {
    pub const BODY: usize = 1;
    pub const HEAD: usize = 2;
    pub const CROAKING_BODY: usize = 5;
    pub const TONGUE: usize = 6;
    pub const LEFT_ARM: usize = 7;
    pub const LEFT_HAND: usize = 8;
    pub const RIGHT_ARM: usize = 9;
    pub const RIGHT_HAND: usize = 10;
    pub const LEFT_LEG: usize = 11;
    pub const LEFT_FOOT: usize = 12;
    pub const RIGHT_LEG: usize = 13;
    pub const RIGHT_FOOT: usize = 14;
}
use part as b;

static BODY: &[Cuboid] =
    &[jtex([-3.5, -2.0, -8.0], [7.0, 3.0, 9.0], [3, 1]), jtex([-3.5, -1.0, -8.0], [7.0, 0.0, 9.0], [23, 22])];
static HEAD: &[Cuboid] =
    &[jtex([-3.5, -1.0, -7.0], [7.0, 0.0, 9.0], [23, 13]), jtex([-3.5, -2.0, -7.0], [7.0, 3.0, 9.0], [0, 13])];
static RIGHT_EYE: &[Cuboid] = &[jtex([-1.5, -1.0, -1.5], [3.0, 2.0, 3.0], [0, 0])];
static LEFT_EYE: &[Cuboid] = &[jtex([-1.5, -1.0, -1.5], [3.0, 2.0, 3.0], [0, 5])];
static CROAKING: &[Cuboid] = &[jtexg([-3.5, -0.1, -2.9], [7.0, 2.0, 3.0], -0.1, [26, 5])];
static TONGUE: &[Cuboid] = &[jtex([-2.0, 0.0, -7.1], [4.0, 0.0, 7.0], [17, 13])];
static LEFT_ARM: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 3.0, 3.0], [0, 32])];
static LEFT_HAND: &[Cuboid] = &[jtex([-4.0, 0.01, -4.0], [8.0, 0.0, 8.0], [18, 40])];
static RIGHT_ARM: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 3.0, 3.0], [0, 38])];
static RIGHT_HAND: &[Cuboid] = &[jtex([-4.0, 0.01, -5.0], [8.0, 0.0, 8.0], [2, 40])];
static LEFT_LEG: &[Cuboid] = &[jtex([-1.0, 0.0, -2.0], [3.0, 3.0, 4.0], [14, 25])];
static LEFT_FOOT: &[Cuboid] = &[jtex([-4.0, 0.01, -4.0], [8.0, 0.0, 8.0], [2, 32])];
static RIGHT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [3.0, 3.0, 4.0], [0, 25])];
static RIGHT_FOOT: &[Cuboid] = &[jtex([-4.0, 0.01, -4.0], [8.0, 0.0, 8.0], [18, 32])];

pub(in crate::entity::model) static FROG_BONES: &[Bone] = &[
    bone(&[], ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(BODY, 0, [0.0, -2.0, 4.0], ZERO),
    bone(HEAD, 1, [0.0, -2.0, -1.0], ZERO),
    bone(RIGHT_EYE, 2, [-2.0, -3.0, -4.5], ZERO),
    bone(LEFT_EYE, 2, [2.0, -3.0, -4.5], ZERO),
    bone(CROAKING, 1, [0.0, -1.0, -5.0], ZERO),
    bone(TONGUE, 1, [0.0, -1.01, 1.0], ZERO),
    bone(LEFT_ARM, 1, [4.0, -1.0, -6.5], ZERO),
    bone(LEFT_HAND, 7, [0.0, 3.0, -1.0], ZERO),
    bone(RIGHT_ARM, 1, [-4.0, -1.0, -6.5], ZERO),
    bone(RIGHT_HAND, 9, [0.0, 3.0, 0.0], ZERO),
    bone(LEFT_LEG, 0, [3.5, -3.0, 4.0], ZERO),
    bone(LEFT_FOOT, 11, [2.0, 3.0, 0.0], ZERO),
    bone(RIGHT_LEG, 0, [-3.5, -3.0, 4.0], ZERO),
    bone(RIGHT_FOOT, 13, [-2.0, 3.0, 0.0], ZERO),
];

// ---------------------------------------------------------------------- art

struct Coat {
    back: Rgb,
    spot: Rgb,
    flank: Rgb,
    belly: Rgb,
    foot: Rgb,
    ring: Rgb,
}

/// The game's order: temperate, cold, warm.
const COATS: [Coat; 3] = [
    Coat {
        back: [190, 108, 54],
        spot: [146, 76, 36],
        flank: [210, 136, 76],
        belly: [232, 206, 152],
        foot: [222, 158, 84],
        ring: [236, 196, 84],
    },
    Coat {
        back: [82, 128, 66],
        spot: [50, 90, 46],
        flank: [112, 152, 82],
        belly: [196, 206, 150],
        foot: [128, 168, 92],
        ring: [214, 170, 66],
    },
    Coat {
        back: [206, 200, 180],
        spot: [160, 150, 126],
        flank: [220, 214, 196],
        belly: [240, 236, 222],
        foot: [226, 206, 176],
        ring: [222, 148, 70],
    },
];
const PUPIL: Rgb = [20, 22, 20];
const MOUTH: Rgb = [150, 62, 70];
const MOUTH_DEEP: Rgb = [112, 42, 54];
const TONGUE_PINK: Rgb = [214, 108, 116];

/// Four toes on the ground plane under a limb, webbed where they meet.
fn toes(x: i32, z: i32) -> Option<bool> {
    let inset = x.min(7 - x);
    match (inset, z) {
        (1, 1) | (3, 0) => Some(true),
        (1, 2) | (3, 1) => Some(false),
        (2 | 3, 2) | (3, 3) => Some(false),
        _ => None,
    }
}

fn texel(at: &At, coat: &Coat) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let blotch = at.cloud(2.0, 0xF206) > 0.56;
    // The edge of the mouth across the front: the head's lip hangs lower in
    // the middle, and the body leaves room for it.
    let lip = (2..=4).contains(&x);
    let c = match (at.bone, at.cube) {
        (b::BODY, 0) => match (at.on, y) {
            (TOP, _) => return None,
            (FRONT, 0) if lip => return None,
            (BOTTOM, _) => coat.belly,
            // The wide line of its mouth, dipping under the lip.
            (FRONT, 1) if lip => mix(coat.flank, coat.spot, 0.75),
            (FRONT, 0) => mix(coat.flank, coat.spot, 0.75),
            (_, 0) => mix(coat.flank, coat.spot, 0.45),
            (_, 1) if at.on != FRONT => mix(coat.belly, coat.flank, 0.6),
            _ => coat.belly,
        },
        (b::BODY, _) => {
            if at.on != TOP {
                return None;
            }
            if z > 5 { MOUTH_DEEP } else { MOUTH }
        }
        (b::HEAD, 0) => {
            if at.on != TOP {
                return None;
            }
            MOUTH_DEEP
        }
        (b::HEAD, _) => match (at.on, y) {
            (BOTTOM, _) => return None,
            (FRONT, 2) if lip => mix(coat.flank, coat.belly, 0.3),
            (_, 2) => return None,
            // Nostrils.
            (FRONT, 0) if x == 2 || x == 4 => coat.spot,
            (TOP, _) if blotch => coat.spot,
            (TOP, _) => coat.back,
            (_, 0) if blotch => mix(coat.back, coat.spot, 0.6),
            (_, 0) => coat.back,
            _ => coat.flank,
        },
        (3 | 4, _) => match (at.on, y) {
            (BOTTOM, _) => return None,
            (TOP, _) => coat.back,
            (_, 0) if at.on == FRONT || at.on < 2 => {
                if at.on == FRONT && x == 1 || at.on < 2 && z == 1 {
                    PUPIL
                } else {
                    coat.ring
                }
            }
            (FRONT | RIGHT | LEFT, _) => {
                if at.on == FRONT && x == 1 || at.on < 2 && z == 1 {
                    PUPIL
                } else {
                    coat.ring
                }
            }
            _ => coat.back,
        },
        (b::CROAKING_BODY, _) => mix(coat.belly, [255, 250, 236], 0.35),
        (b::TONGUE, _) => {
            if at.on != TOP {
                return None;
            }
            if x == 0 || x == 3 { mix(TONGUE_PINK, MOUTH, 0.35) } else { TONGUE_PINK }
        }
        (b::LEFT_HAND | b::RIGHT_HAND | b::LEFT_FOOT | b::RIGHT_FOOT, _) => {
            if at.on != TOP {
                return None;
            }
            // The right hand's plane sits a texel further forward.
            let tip = toes(x, z - i32::from(at.bone == b::RIGHT_HAND))?;
            if tip { mix(coat.foot, coat.belly, 0.5) } else { coat.foot }
        }
        // Arms and legs, banded across.
        _ => match at.on {
            BOTTOM => coat.foot,
            _ if y == 2 => coat.foot,
            _ if blotch || at.on != FRONT && (y + z) % 3 == 0 => coat.spot,
            _ => mix(coat.back, coat.flank, 0.4),
        },
    };
    Some(speckle(c, at, 0.05))
}

/// Paints one of the frogs' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let coat = &COATS[usize::from(t - skins::FROG)];
    paint_bones(img, FROG_BONES, |at| texel(at, coat));
}
