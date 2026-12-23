//! v1.14 Track 13: the fish on Java 26.4's textured models, all 32 × 32.
//!
//! - The cod on `CodModel` and the salmon on `SalmonModel` (one model at
//!   three sizes, `MeshTransformer.scaling`).
//! - The tropical fish on `TropicalFishSmallModel` and
//!   `TropicalFishLargeModel`: a grey body texture tinted with the fish's
//!   body colour, and `TropicalFishPatternLayer`'s model, 0.008 larger, with
//!   one of six patterns a body, tinted with its pattern colour.
//! - The pufferfish on `PufferfishSmallModel`, `PufferfishMidModel` and
//!   `PufferfishBigModel`, three models sharing one texture.
//! - The tadpole on `TadpoleModel` (16 × 16).
//!
//! [`super::super::water_mobs`] poses them. A fin is a box without thickness:
//! like Java's, most of these textures paint one of its two faces and leave
//! the other clear, and the unculled draw shows the painted one from both
//! sides.

use std::f32::consts::FRAC_PI_4;

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];
/// The side fins' tilt, 45 degrees.
const TILT: f32 = FRAC_PI_4;

// ------------------------------------------------------------- cod, salmon

static COD_BODY: &[Cuboid] = &[jtex([-1.0, -2.0, 0.0], [2.0, 4.0, 7.0], [0, 0])];
static COD_HEAD: &[Cuboid] = &[jtex([-1.0, -2.0, -3.0], [2.0, 4.0, 3.0], [11, 0])];
static COD_NOSE: &[Cuboid] = &[jtex([-1.0, -2.0, -1.0], [2.0, 3.0, 1.0], [0, 0])];
static COD_RIGHT_FIN: &[Cuboid] = &[jtex([-2.0, 0.0, -1.0], [2.0, 0.0, 2.0], [22, 1])];
static COD_LEFT_FIN: &[Cuboid] = &[jtex([0.0, 0.0, -1.0], [2.0, 0.0, 2.0], [22, 4])];
static COD_TAIL: &[Cuboid] = &[jtex([0.0, -2.0, 0.0], [0.0, 4.0, 4.0], [22, 3])];
static COD_TOP_FIN: &[Cuboid] = &[jtex([0.0, -1.0, -1.0], [0.0, 1.0, 6.0], [20, -6])];

/// The bone that swings: the cod's and the tropical fishes' tail fin.
pub(in crate::entity::model) const COD_TAIL_BONE: usize = 5;

pub(in crate::entity::model) static COD_BONES: &[Bone] = &[
    bone(COD_BODY, ROOT, [0.0, 22.0, 0.0], ZERO),
    bone(COD_HEAD, ROOT, [0.0, 22.0, 0.0], ZERO),
    bone(COD_NOSE, ROOT, [0.0, 22.0, -3.0], ZERO),
    bone(COD_RIGHT_FIN, ROOT, [-1.0, 23.0, 0.0], [0.0, 0.0, -TILT]),
    bone(COD_LEFT_FIN, ROOT, [1.0, 23.0, 0.0], [0.0, 0.0, TILT]),
    bone(COD_TAIL, ROOT, [0.0, 22.0, 7.0], ZERO),
    bone(COD_TOP_FIN, ROOT, [0.0, 20.0, 0.0], ZERO),
];

static SALMON_FRONT: &[Cuboid] = &[jtex([-1.5, -2.5, 0.0], [3.0, 5.0, 8.0], [0, 0])];
static SALMON_BACK: &[Cuboid] = &[jtex([-1.5, -2.5, 0.0], [3.0, 5.0, 8.0], [0, 13])];
static SALMON_HEAD: &[Cuboid] = &[jtex([-1.0, -2.0, -3.0], [2.0, 4.0, 3.0], [22, 0])];
static SALMON_BACK_FIN: &[Cuboid] = &[jtex([0.0, -2.5, 0.0], [0.0, 5.0, 6.0], [20, 10])];
static SALMON_TOP_FRONT: &[Cuboid] = &[jtex([0.0; 3], [0.0, 2.0, 3.0], [2, 1])];
static SALMON_TOP_BACK: &[Cuboid] = &[jtex([0.0; 3], [0.0, 2.0, 4.0], [0, 2])];
/// Its net starts left of the texture (`texOffs(-4, 0)`), so it wraps.
static SALMON_RIGHT_FIN: &[Cuboid] = &[jtex([-2.0, 0.0, 0.0], [2.0, 0.0, 2.0], [-4, 0]).wrapped(32)];
static SALMON_LEFT_FIN: &[Cuboid] = &[jtex([0.0; 3], [2.0, 0.0, 2.0], [0, 0])];

/// The half that swings.
pub(in crate::entity::model) const SALMON_BACK_BONE: usize = 1;

pub(in crate::entity::model) static SALMON_BONES: &[Bone] = &[
    bone(SALMON_FRONT, ROOT, [0.0, 20.0, -7.2], ZERO),
    bone(SALMON_BACK, ROOT, [0.0, 20.0, 0.8], ZERO),
    bone(SALMON_HEAD, ROOT, [0.0, 20.0, -7.2], ZERO),
    bone(SALMON_BACK_FIN, SALMON_BACK_BONE as u8, [0.0, 0.0, 8.0], ZERO),
    bone(SALMON_TOP_FRONT, 0, [0.0, -4.5, 5.0], ZERO),
    bone(SALMON_TOP_BACK, SALMON_BACK_BONE as u8, [0.0, -4.5, -1.0], ZERO),
    bone(SALMON_RIGHT_FIN, ROOT, [-1.5, 21.5, -7.2], [0.0, 0.0, -TILT]),
    bone(SALMON_LEFT_FIN, ROOT, [1.5, 21.5, -7.2], [0.0, 0.0, TILT]),
];

// ------------------------------------------------------------ tropical fish

/// How much larger the pattern layer's model is (`CubeDeformation(0.008F)`).
const PATTERN: f32 = 0.008;

macro_rules! small_fish {
    ($body:ident, $tail:ident, $right:ident, $left:ident, $top:ident, $bones:ident, $g:expr) => {
        static $body: &[Cuboid] = &[jtexg([-1.0, -1.5, -3.0], [2.0, 3.0, 6.0], $g, [0, 0])];
        // The far half of its left face wraps round to the texture's left.
        static $tail: &[Cuboid] = &[jtexg([0.0, -1.5, 0.0], [0.0, 3.0, 6.0], $g, [22, -6]).wrapped(32)];
        static $right: &[Cuboid] = &[jtexg([-2.0, -1.0, 0.0], [2.0, 2.0, 0.0], $g, [2, 16])];
        static $left: &[Cuboid] = &[jtexg([0.0, -1.0, 0.0], [2.0, 2.0, 0.0], $g, [2, 12])];
        static $top: &[Cuboid] = &[jtexg([0.0, -3.0, 0.0], [0.0, 3.0, 6.0], $g, [10, -5])];
        pub(in crate::entity::model) static $bones: &[Bone] = &[
            bone($body, ROOT, [0.0, 22.0, 0.0], ZERO),
            bone($tail, ROOT, [0.0, 22.0, 3.0], ZERO),
            bone($right, ROOT, [-1.0, 22.5, 0.0], [0.0, TILT, 0.0]),
            bone($left, ROOT, [1.0, 22.5, 0.0], [0.0, -TILT, 0.0]),
            bone($top, ROOT, [0.0, 20.5, -3.0], ZERO),
        ];
    };
}
small_fish!(A_BODY, A_TAIL, A_RIGHT, A_LEFT, A_TOP, TROPICAL_A_BONES, 0.0);
small_fish!(AP_BODY, AP_TAIL, AP_RIGHT, AP_LEFT, AP_TOP, TROPICAL_A_PATTERN_BONES, PATTERN);

macro_rules! large_fish {
    ($body:ident, $tail:ident, $right:ident, $left:ident, $top:ident, $bottom:ident, $bones:ident, $g:expr) => {
        static $body: &[Cuboid] = &[jtexg([-1.0, -3.0, -3.0], [2.0, 6.0, 6.0], $g, [0, 20])];
        static $tail: &[Cuboid] = &[jtexg([0.0, -3.0, 0.0], [0.0, 6.0, 5.0], $g, [21, 16])];
        static $right: &[Cuboid] = &[jtexg([-2.0, 0.0, 0.0], [2.0, 2.0, 0.0], $g, [2, 16])];
        static $left: &[Cuboid] = &[jtexg([0.0; 3], [2.0, 2.0, 0.0], $g, [2, 12])];
        static $top: &[Cuboid] = &[jtexg([0.0, -4.0, 0.0], [0.0, 4.0, 6.0], $g, [20, 11])];
        static $bottom: &[Cuboid] = &[jtexg([0.0; 3], [0.0, 4.0, 6.0], $g, [20, 21])];
        pub(in crate::entity::model) static $bones: &[Bone] = &[
            bone($body, ROOT, [0.0, 19.0, 0.0], ZERO),
            bone($tail, ROOT, [0.0, 19.0, 3.0], ZERO),
            bone($right, ROOT, [-1.0, 20.0, 0.0], [0.0, TILT, 0.0]),
            bone($left, ROOT, [1.0, 20.0, 0.0], [0.0, -TILT, 0.0]),
            bone($top, ROOT, [0.0, 16.0, -3.0], ZERO),
            bone($bottom, ROOT, [0.0, 22.0, -3.0], ZERO),
        ];
    };
}
large_fish!(B_BODY, B_TAIL, B_RIGHT, B_LEFT, B_TOP, B_BOTTOM, TROPICAL_B_BONES, 0.0);
large_fish!(BP_BODY, BP_TAIL, BP_RIGHT, BP_LEFT, BP_TOP, BP_BOTTOM, TROPICAL_B_PATTERN_BONES, PATTERN);

/// The tropical fishes' tail fin.
pub(in crate::entity::model) const TROPICAL_TAIL_BONE: usize = 1;

// --------------------------------------------------------------- pufferfish

const fn fin(o: [f32; 3], s: [f32; 3], uv: [i16; 2]) -> Cuboid {
    jtex(o, s, uv)
}

static PUFF_BIG: &[Cuboid] = &[jtex([-4.0, -8.0, -4.0], [8.0; 3], [0, 0])];
static PUFF_BIG_RIGHT: &[Cuboid] = &[jtex([-2.0, 0.0, -1.0], [2.0, 1.0, 2.0], [24, 0])];
static PUFF_BIG_LEFT: &[Cuboid] = &[jtex([0.0, 0.0, -1.0], [2.0, 1.0, 2.0], [24, 3])];
static PUFF_BIG_TOP_FRONT: &[Cuboid] = &[fin([-4.0, -1.0, 0.0], [8.0, 1.0, 0.0], [15, 17])];
static PUFF_BIG_TOP_MIDDLE: &[Cuboid] = &[fin([-4.0, -1.0, 0.0], [8.0, 1.0, 1.0], [14, 16])];
static PUFF_BIG_TOP_BACK: &[Cuboid] = &[fin([-4.0, -1.0, 0.0], [8.0, 1.0, 0.0], [23, 18]).wrapped(32)];
static PUFF_BIG_RIGHT_FRONT: &[Cuboid] = &[fin([-1.0, -8.0, 0.0], [1.0, 8.0, 0.0], [5, 17])];
static PUFF_BIG_LEFT_FRONT: &[Cuboid] = &[fin([0.0, -8.0, 0.0], [1.0, 8.0, 0.0], [1, 17])];
static PUFF_BIG_BOTTOM: &[Cuboid] = &[fin([-4.0, 0.0, 0.0], [8.0, 1.0, 0.0], [15, 20])];
static PUFF_BIG_RIGHT_BACK: &[Cuboid] = &[fin([-1.0, -8.0, 0.0], [1.0, 8.0, 0.0], [9, 17])];
static PUFF_BIG_LEFT_BACK: &[Cuboid] = &[fin([0.0, -8.0, 0.0], [1.0, 8.0, 0.0], [9, 17])];

/// The fins a pufferfish flaps, in each of its three models.
pub(in crate::entity::model) const PUFFER_RIGHT_FIN: usize = 1;
pub(in crate::entity::model) const PUFFER_LEFT_FIN: usize = 2;

/// `PufferfishBigModel`.
pub(in crate::entity::model) static PUFFER_BIG_BONES: &[Bone] = &[
    bone(PUFF_BIG, ROOT, [0.0, 22.0, 0.0], ZERO),
    bone(PUFF_BIG_RIGHT, ROOT, [-4.0, 15.0, -2.0], ZERO),
    bone(PUFF_BIG_LEFT, ROOT, [4.0, 15.0, -2.0], ZERO),
    bone(PUFF_BIG_TOP_FRONT, ROOT, [0.0, 14.0, -4.0], [TILT, 0.0, 0.0]),
    bone(PUFF_BIG_TOP_MIDDLE, ROOT, [0.0, 14.0, 0.0], ZERO),
    bone(PUFF_BIG_TOP_BACK, ROOT, [0.0, 14.0, 4.0], [-TILT, 0.0, 0.0]),
    bone(PUFF_BIG_RIGHT_FRONT, ROOT, [-4.0, 22.0, -4.0], [0.0, -TILT, 0.0]),
    bone(PUFF_BIG_LEFT_FRONT, ROOT, [4.0, 22.0, -4.0], [0.0, TILT, 0.0]),
    bone(PUFF_BIG_BOTTOM, ROOT, [0.0, 22.0, -4.0], [-TILT, 0.0, 0.0]),
    bone(PUFF_BIG_BOTTOM, ROOT, [0.0, 22.0, 0.0], ZERO),
    bone(PUFF_BIG_BOTTOM, ROOT, [0.0, 22.0, 4.0], [TILT, 0.0, 0.0]),
    bone(PUFF_BIG_RIGHT_BACK, ROOT, [-4.0, 22.0, 4.0], [0.0, TILT, 0.0]),
    bone(PUFF_BIG_LEFT_BACK, ROOT, [4.0, 22.0, 4.0], [0.0, -TILT, 0.0]),
];

static PUFF_MID: &[Cuboid] = &[jtex([-2.5, -5.0, -2.5], [5.0; 3], [12, 22])];
static PUFF_MID_RIGHT: &[Cuboid] = &[jtex([-2.0, 0.0, 0.0], [2.0, 0.0, 2.0], [24, 0])];
static PUFF_MID_LEFT: &[Cuboid] = &[jtex([0.0; 3], [2.0, 0.0, 2.0], [24, 3])];
static PUFF_MID_TOP_FRONT: &[Cuboid] = &[fin([-2.5, -1.0, 0.0], [5.0, 1.0, 0.0], [19, 17])];
static PUFF_MID_TOP_BACK: &[Cuboid] = &[fin([-2.5, -1.0, 0.0], [5.0, 1.0, 0.0], [11, 17])];
static PUFF_MID_RIGHT_FRONT: &[Cuboid] = &[fin([-1.0, -5.0, 0.0], [1.0, 5.0, 0.0], [5, 17])];
static PUFF_MID_RIGHT_BACK: &[Cuboid] = &[fin([-1.0, -5.0, 0.0], [1.0, 5.0, 0.0], [9, 17])];
static PUFF_MID_LEFT_SPINE: &[Cuboid] = &[fin([0.0, -5.0, 0.0], [1.0, 5.0, 0.0], [1, 17])];
static PUFF_MID_BOTTOM_BACK: &[Cuboid] = &[fin([0.0; 3], [5.0, 1.0, 0.0], [18, 20])];
static PUFF_MID_BOTTOM_FRONT: &[Cuboid] = &[fin([-2.5, 0.0, 0.0], [5.0, 1.0, 1.0], [17, 19])];

/// `PufferfishMidModel`.
pub(in crate::entity::model) static PUFFER_MID_BONES: &[Bone] = &[
    bone(PUFF_MID, ROOT, [0.0, 22.0, 0.0], ZERO),
    bone(PUFF_MID_RIGHT, ROOT, [-2.5, 18.0, -1.5], ZERO),
    bone(PUFF_MID_LEFT, ROOT, [2.5, 18.0, -1.5], ZERO),
    bone(PUFF_MID_TOP_FRONT, ROOT, [0.0, 17.0, -2.5], [TILT, 0.0, 0.0]),
    bone(PUFF_MID_TOP_BACK, ROOT, [0.0, 17.0, 2.5], [-TILT, 0.0, 0.0]),
    bone(PUFF_MID_RIGHT_FRONT, ROOT, [-2.5, 22.0, -2.5], [0.0, -TILT, 0.0]),
    bone(PUFF_MID_RIGHT_BACK, ROOT, [-2.5, 22.0, 2.5], [0.0, TILT, 0.0]),
    bone(PUFF_MID_LEFT_SPINE, ROOT, [2.5, 22.0, 2.5], [0.0, -TILT, 0.0]),
    bone(PUFF_MID_LEFT_SPINE, ROOT, [2.5, 22.0, -2.5], [0.0, TILT, 0.0]),
    bone(PUFF_MID_BOTTOM_BACK, ROOT, [-2.5, 22.0, 2.5], [TILT, 0.0, 0.0]),
    bone(PUFF_MID_BOTTOM_FRONT, ROOT, [0.0, 22.0, -2.5], [-TILT, 0.0, 0.0]),
];

static PUFF_SMALL: &[Cuboid] = &[jtex([-1.5, -2.0, -1.5], [3.0, 2.0, 3.0], [0, 27])];
static PUFF_SMALL_RIGHT: &[Cuboid] = &[jtex([-1.0, 0.0, 0.0], [1.0, 0.0, 2.0], [25, 0])];
static PUFF_SMALL_LEFT: &[Cuboid] = &[jtex([0.0; 3], [1.0, 0.0, 2.0], [25, 0])];
static PUFF_RIGHT_EYE: &[Cuboid] = &[jtex([-1.5, 0.0, -1.5], [1.0; 3], [24, 6])];
static PUFF_LEFT_EYE: &[Cuboid] = &[jtex([0.5, 0.0, -1.5], [1.0; 3], [28, 6])];
static PUFF_BACK_FIN: &[Cuboid] = &[jtex([-1.5, 0.0, 0.0], [3.0, 0.0, 3.0], [-3, 0])];

/// `PufferfishSmallModel`.
pub(in crate::entity::model) static PUFFER_SMALL_BONES: &[Bone] = &[
    bone(PUFF_SMALL, ROOT, [0.0, 23.0, 0.0], ZERO),
    bone(PUFF_SMALL_RIGHT, ROOT, [-1.5, 22.0, -1.5], ZERO),
    bone(PUFF_SMALL_LEFT, ROOT, [1.5, 22.0, -1.5], ZERO),
    bone(PUFF_RIGHT_EYE, ROOT, [0.0, 20.0, 0.0], ZERO),
    bone(PUFF_LEFT_EYE, ROOT, [0.0, 20.0, 0.0], ZERO),
    bone(PUFF_BACK_FIN, ROOT, [0.0, 22.0, 1.5], ZERO),
];

// ------------------------------------------------------------------ tadpole

static TADPOLE_BODY: &[Cuboid] = &[jtex([-1.5, -1.0, 0.0], [3.0, 2.0, 3.0], [0, 0])];
static TADPOLE_TAIL: &[Cuboid] = &[jtex([0.0, -1.0, 0.0], [0.0, 2.0, 7.0], [0, 0])];

pub(in crate::entity::model) const TADPOLE_TAIL_BONE: usize = 1;

pub(in crate::entity::model) static TADPOLE_BONES: &[Bone] =
    &[bone(TADPOLE_BODY, ROOT, [0.0, 22.0, -3.0], ZERO), bone(TADPOLE_TAIL, ROOT, [0.0, 22.0, 0.0], ZERO)];

// ---------------------------------------------------------------------- art

const EYE: Rgb = [18, 16, 18];

const COD_RIDGE: Rgb = [96, 78, 54];
const COD_BACK: Rgb = [132, 108, 74];
const COD_FLANK: Rgb = [166, 140, 100];
const COD_LINE: Rgb = [198, 176, 138];
const COD_BELLY: Rgb = [222, 208, 180];
const COD_FIN: Rgb = [150, 122, 80];

/// The cod: an olive-brown back broken by darker blotches, the pale line
/// along its side, a cream belly.
fn cod_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    // Along the fish from its lips.
    let along = match at.bone {
        0 => z + 4,
        1 => z + 1,
        _ => z,
    };
    let blotch = hash(along / 2 + x * 5, y, 0xC0D) > 0.55;
    match at.bone {
        0..=2 => {
            if at.bone == 1 && at.on < 2 && y == 1 && z == 1 {
                return Some(shade(EYE, 1.0));
            }
            if at.bone == 1 && at.on < 2 && y == 1 && z == 2 {
                return Some(speckle(COD_LINE, at, 0.06));
            }
            if at.bone == 1 && at.on < 2 && z == 2 && y >= 2 {
                // The gill's edge.
                return Some(speckle(COD_RIDGE, at, 0.08));
            }
            if at.bone == 2 && y == 2 && (at.on == FRONT || at.on < 2) {
                // The lower lip.
                return Some(speckle([206, 178, 146], at, 0.05));
            }
            if at.bone == 2 && y == 1 && at.on == FRONT {
                return Some(speckle([112, 84, 62], at, 0.05));
            }
            if at.on == TOP {
                return Some(speckle(if blotch { COD_RIDGE } else { COD_BACK }, at, 0.1));
            }
            if at.on == BOTTOM {
                return Some(speckle(COD_BELLY, at, 0.05));
            }
            let c = match y {
                0 if blotch => COD_RIDGE,
                0 => COD_BACK,
                1 if blotch => COD_BACK,
                1 => COD_FLANK,
                2 => COD_LINE,
                _ => COD_BELLY,
            };
            Some(speckle(c, at, 0.08))
        }
        // The side fins: one face, a corner rounded off.
        3 | 4 => {
            let out = if at.bone == 3 { 1 - x } else { x };
            (at.on == BOTTOM && !(out == 1 && z == 0)).then(|| speckle(COD_FIN, at, 0.1))
        }
        5 => {
            let spread = [1, 1, 2, 2][z as usize];
            let from_middle = if y < 2 { 1 - y } else { y - 2 };
            let notch = z == 3 && from_middle == 0;
            (at.on == LEFT && from_middle < spread && !notch).then(|| {
                speckle(if z == 0 { COD_FLANK } else { mix(COD_FIN, COD_RIDGE, (z % 2) as f32 * 0.4) }, at, 0.08)
            })
        }
        _ => (at.on == LEFT && z != 5).then(|| speckle(if z % 2 == 0 { COD_FIN } else { COD_RIDGE }, at, 0.08)),
    }
}

const SALMON_RIDGE: Rgb = [108, 46, 42];
const SALMON_RED: Rgb = [178, 60, 50];
const SALMON_FLANK: Rgb = [204, 88, 70];
const SALMON_PALE: Rgb = [214, 134, 110];
const SALMON_BELLY: Rgb = [204, 184, 160];
const SALMON_GREEN: Rgb = [92, 104, 76];
const SALMON_JAW: Rgb = [150, 152, 120];
const SALMON_FIN: Rgb = [128, 62, 50];

/// The salmon: red flanks under a dark, spotted back, a green head with a
/// pale hooked jaw, the tail end turning green again.
fn salmon_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    match at.bone {
        0 | 1 => {
            let along = z + if at.bone == 1 { 8 } else { 0 };
            let spot = hash(along * 3 + x, y * 7, 0x5A1) > 0.7;
            let c = if at.on == TOP {
                if spot { [84, 38, 36] } else { SALMON_RIDGE }
            } else if at.on == BOTTOM {
                SALMON_BELLY
            } else {
                match y {
                    0 if spot => SALMON_RIDGE,
                    0 => mix(SALMON_RED, SALMON_RIDGE, 0.45),
                    1 if spot => mix(SALMON_RED, SALMON_RIDGE, 0.5),
                    1 => SALMON_RED,
                    2 => SALMON_FLANK,
                    3 => SALMON_PALE,
                    _ => SALMON_BELLY,
                }
            };
            // The head's green runs onto the shoulder, and back in before
            // the tail.
            let green = if along == 0 { 0.6 } else { ((along - 13) as f32 * 0.2).max(0.0) };
            let c = if at.on != BOTTOM && y < 4 { mix(c, SALMON_GREEN, green) } else { c };
            Some(speckle(c, at, 0.08))
        }
        2 => {
            if at.on < 2 && y == 1 && z == 1 {
                return Some(shade(EYE, 1.0));
            }
            if at.on < 2 && y == 1 && z == 0 {
                return Some(speckle([176, 170, 120], at, 0.05));
            }
            let c = match (at.on, y) {
                (TOP, _) => mix(SALMON_GREEN, [50, 58, 44], 0.4),
                (BOTTOM, _) => SALMON_JAW,
                (FRONT, 2) => [70, 54, 46],
                (_, 3) => SALMON_JAW,
                (_, 2) if at.on < 2 && z == 2 => mix(SALMON_GREEN, [50, 58, 44], 0.6),
                _ => SALMON_GREEN,
            };
            Some(speckle(c, at, 0.08))
        }
        3 => {
            let from_middle = (2 * y - 4).abs();
            let reach = [1, 2, 3, 4, 5, 5][z as usize];
            let notch = z >= 4 && from_middle < 2 * (z - 3);
            (at.on == LEFT && from_middle <= reach && !notch)
                .then(|| speckle(mix(SALMON_FIN, SALMON_GREEN, 0.25 + 0.3 * (y % 2) as f32), at, 0.08))
        }
        4 => (at.on == LEFT && (y == 1 || z >= 1))
            .then(|| speckle(mix(SALMON_FIN, SALMON_RIDGE, y as f32 * 0.5), at, 0.08)),
        5 => (at.on == LEFT && (y == 1 || z >= 2))
            .then(|| speckle(mix(SALMON_FIN, SALMON_RIDGE, y as f32 * 0.5), at, 0.08)),
        _ => {
            let out = if at.bone == 6 { 1 - x } else { x };
            (at.on == BOTTOM && !(out == 1 && z == 0)).then(|| speckle(mix(SALMON_FIN, SALMON_FLANK, 0.35), at, 0.08))
        }
    }
}

/// A grey of the tropical fishes' textures, which the game tints.
fn grey(v: i32, at: &At, amount: f32) -> Rgba {
    speckle([v.clamp(0, 255) as u8; 3], at, amount)
}

/// The outline of the small tropical fish's tail and top fin, for its body
/// and its patterns alike: a sail behind the head and a forked tail on a
/// narrow stalk. `y` counts from the back down and `z` from the lips to the
/// tail's end.
fn tropical_a_shape(at: &At) -> bool {
    let [_, y, z] = at.cell;
    match at.bone {
        1 => {
            if z < 2 {
                y == 1
            } else {
                z < 5 || y != 1
            }
        }
        4 => z + y >= 2 && (z < 5 || y > 0),
        _ => true,
    }
}

/// The large body's: tall fins swept back above and below, and a fan of a
/// tail.
fn tropical_b_shape(at: &At) -> bool {
    let [_, y, z] = at.cell;
    match at.bone {
        1 => {
            let from_middle = (2 * y - 5).abs();
            from_middle <= [1, 3, 5, 5, 5][z as usize] && (z < 4 || from_middle > 1)
        }
        4 => z + y >= 3,
        5 => z >= y,
        _ => true,
    }
}

fn tropical_a_texel(at: &At) -> Option<Rgba> {
    if !tropical_a_shape(at) {
        return None;
    }
    let [x, y, z] = at.cell;
    Some(match at.bone {
        0 => {
            if at.on < 2 && y == 1 && z == 1 {
                return Some(shade(EYE, 1.0));
            }
            if at.on < 2 && y == 1 && z == 0 {
                return Some(shade([255; 3], 1.0));
            }
            if at.on == FRONT && y == 2 {
                return Some(grey(150, at, 0.03));
            }
            let v = match (at.on, y) {
                (TOP, _) => 226,
                (BOTTOM, _) => 206,
                (_, 0) => 240,
                (_, 1) => 250,
                _ => 218,
            };
            // Scales: every other texel a touch darker.
            grey(v - if (y + z) % 2 == 0 && z > 1 { 12 } else { 0 }, at, 0.03)
        }
        // Fins thin out from the body, with faint rays along them.
        1 => grey(236 - z * 5 - if y == 1 { 0 } else { 12 }, at, 0.03),
        4 => grey(202 + y * 13 - if z % 2 == 0 { 8 } else { 0 }, at, 0.03),
        _ => grey(232 - 14 * if at.bone == 2 { 1 - x } else { x } - 6 * y, at, 0.03),
    })
}

/// The small body's six patterns, by the texel's place.
fn tropical_a_pattern(n: u8, at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let (body, side) = (at.bone == 0, at.bone == 0 && at.on < 2);
    let eye = side && y == 1 && z <= 1;
    let (tail, top, fin) = (at.bone == 1, at.bone == 4, at.bone == 2 || at.bone == 3);
    let on = match n {
        // Kob: a band behind the head, one before the tail, and tipped fins.
        0 => body && matches!(z, 2 | 5) && at.on != FRONT || tail && z >= 4 || top && matches!(z, 2 | 5),
        // Sunstreak: the back and its fin, and one streak down the side.
        1 => body && at.on == TOP || side && (y == 0 && z > 1 || y == 1 && z >= 3) || top && y >= 1 || tail && y == 1,
        // Snooper: a mask, with the side fins to match.
        2 => body && (at.on == FRONT || z <= 1 && !eye) || fin || top && z <= 2 && y == 2,
        // Dasher: dashes down the side and stripes along the tail.
        3 => {
            side && y == 1 && matches!(z, 2 | 4)
                || side && y == 2 && matches!(z, 1 | 3 | 5)
                || tail && y != 1
                || top && y == 0
        }
        // Brinely: thin bars, and the edges of its fins.
        4 => {
            body && (side || at.on == TOP) && z % 2 == 1 && !eye
                || top && (y == 0 || z == 5 || z + y == 2)
                || tail && z >= 4
        }
        // Spotty: spots all over.
        _ => {
            let spot = hash(z * 3 + x, y * 5 + i32::from(at.bone as u8), 0x590) > 0.62;
            (side && z > 1 || body && at.on == TOP || tail || top) && spot
        }
    };
    (on && tropical_a_shape(at)).then(|| grey(if body { 250 } else { 238 }, at, 0.03))
}

fn tropical_b_texel(at: &At) -> Option<Rgba> {
    if !tropical_b_shape(at) {
        return None;
    }
    let [x, y, z] = at.cell;
    Some(match at.bone {
        0 => {
            if at.on < 2 && y == 2 && z == 1 {
                return Some(shade(EYE, 1.0));
            }
            if at.on < 2 && y == 2 && z == 0 {
                return Some(shade([255; 3], 1.0));
            }
            if at.on == FRONT && y == 3 {
                return Some(grey(140, at, 0.03));
            }
            let v = match (at.on, y) {
                (TOP, _) => 222,
                (BOTTOM, _) => 200,
                (_, 0) => 226,
                (_, 1..=3) => 248,
                (_, 4) => 228,
                _ => 208,
            };
            grey(v - if (y + z) % 2 == 0 && z > 1 { 12 } else { 0 }, at, 0.03)
        }
        1 => grey(236 - z * 6 - if y % 2 == 0 { 0 } else { 12 }, at, 0.03),
        4 => grey(196 + y * 11 - if z % 2 == 0 { 8 } else { 0 }, at, 0.03),
        5 => grey(196 + (3 - y) * 11 - if z % 2 == 0 { 8 } else { 0 }, at, 0.03),
        _ => grey(232 - 14 * if at.bone == 2 { 1 - x } else { x } - 6 * y, at, 0.03),
    })
}

/// The large body's six patterns.
fn tropical_b_pattern(n: u8, at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let (body, side) = (at.bone == 0, at.bone == 0 && at.on < 2);
    let eye = side && y == 2 && z <= 1;
    let (tail, top, bottom, fin) = (at.bone == 1, at.bone == 4, at.bone == 5, at.bone == 2 || at.bone == 3);
    // Out along the fins above and below, from the body.
    let out = if top { 3 - y } else { y };
    let on = match n {
        // Flopper: the hind half cut off on a slant, and the fins' tips.
        0 => {
            side && z + y >= 7
                || body && at.on == BOTTOM && z >= 2
                || (top || bottom) && (out >= 2 || z == 5)
                || tail && z >= 3
        }
        // Stripey: bars from back to belly, carried up into the fins.
        1 => {
            body && at.on != FRONT && matches!(z, 0 | 2 | 4) && !eye
                || (top || bottom) && matches!(z, 2 | 4)
                || tail && z == 1
        }
        // Glitter: flecks thickest on the back.
        2 => {
            let fleck = hash(z * 7 + x, y * 3 + i32::from(at.bone as u8), 0x617);
            (side && !eye && fleck > 0.45 + 0.07 * y as f32) || (top || tail || body && at.on == TOP) && fleck > 0.6
        }
        // Blockfish: a block at the tail end, one under the chin.
        3 => body && z >= 4 || side && y >= 4 && z <= 2 || body && at.on == BOTTOM && z <= 2 || tail && z <= 2,
        // Betty: every fin, and the edges they grow from.
        4 => top || bottom || tail || fin || body && matches!(at.on, TOP | BOTTOM) || side && matches!(y, 0 | 5),
        // Clayfish: saddles over the head and the back, ragged below.
        _ => {
            let edge = 3 + i32::from(hash(z, 1, 0xC1A) > 0.5);
            (side && !eye && (z == 0 || z == 1 || z >= 4) && y < edge)
                || body && at.on == TOP && matches!(z, 0 | 1 | 4 | 5)
                || body && at.on == FRONT && y < 2
                || top && (z <= 1 || z >= 4)
                || tail && z <= 1
        }
    };
    (on && tropical_b_shape(at)).then(|| grey(if body { 250 } else { 238 }, at, 0.03))
}

const PUFF_BACK: Rgb = [186, 124, 42];
const PUFF_FLANK: Rgb = [230, 172, 62];
const PUFF_LOW: Rgb = [242, 214, 140];
const PUFF_BELLY: Rgb = [240, 232, 210];
const PUFF_SPOT: Rgb = [120, 74, 28];
const PUFF_SPINE: Rgb = [250, 238, 196];
const PUFF_FIN: Rgb = [226, 154, 48];
const PUFF_EYE: Rgb = [62, 132, 176];

/// A puffer's skin at `down` of its height (0 the back, 1 the belly).
fn puffer_hide(at: &At, down: f32) -> Rgba {
    // (None on the face, where they would read as features.)
    let spots = at.on != FRONT && at.noise(0x9FF) > 0.8 && down < 0.5;
    let c = if spots {
        PUFF_SPOT
    } else if down < 0.2 {
        PUFF_BACK
    } else if down < 0.55 {
        PUFF_FLANK
    } else if down < 0.72 {
        PUFF_LOW
    } else {
        PUFF_BELLY
    };
    speckle(c, at, 0.07)
}

/// The spines along an edge: every other texel, only on the front face.
/// The three puffs' spine nets lie over one another, so each keeps to the
/// same texels of the texture.
fn spine(at: &At, along: i32) -> Option<Rgba> {
    (at.on == FRONT && along % 2 == 0).then(|| speckle(PUFF_SPINE, at, 0.06))
}

fn puffer_big_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    match at.bone {
        0 => {
            if at.on == FRONT {
                let inset = x.min(7 - x);
                match (y, inset) {
                    (1, 0 | 1) | (2, 0) => return Some(speckle(PUFF_EYE, at, 0.05)),
                    (2, 1) => return Some(shade(EYE, 1.0)),
                    (4, 3) => return Some(speckle([112, 62, 46], at, 0.05)),
                    (3 | 5, 3) | (4, 2) => return Some(speckle([252, 226, 164], at, 0.05)),
                    _ => {}
                }
            }
            if at.on < 2 && z == 0 && (1..=2).contains(&y) {
                return Some(speckle(PUFF_EYE, at, 0.05));
            }
            let down = match at.on {
                TOP => 0.0,
                BOTTOM => 1.0,
                _ => (y as f32 + 0.5) / 8.0,
            };
            Some(puffer_hide(at, down))
        }
        // The one fin with a thickness: its edges and underside a shade darker.
        1 | 2 => Some(speckle(if at.on == TOP { PUFF_FIN } else { mix(PUFF_FIN, PUFF_BACK, 0.5) }, at, 0.1)),
        3 | 4 | 5 | 8 | 9 | 10 => spine(at, x + 1),
        6 | 7 => spine(at, y),
        _ => spine(at, y + 1),
    }
}

fn puffer_mid_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    match at.bone {
        0 => {
            if at.on == FRONT {
                match (y, x) {
                    (1, 0 | 4) => return Some(speckle(PUFF_EYE, at, 0.05)),
                    (1, 1 | 3) => return Some(shade(EYE, 1.0)),
                    (3, 2) => return Some(speckle([112, 62, 46], at, 0.05)),
                    _ => {}
                }
            }
            if at.on < 2 && z == 0 && y == 1 {
                return Some(speckle(PUFF_EYE, at, 0.05));
            }
            let down = match at.on {
                TOP => 0.0,
                BOTTOM => 1.0,
                _ => (y as f32 + 0.5) / 5.0,
            };
            Some(puffer_hide(at, down))
        }
        1 | 2 => (at.on == TOP).then(|| speckle(PUFF_FIN, at, 0.1)),
        3 => spine(at, x + 1),
        // (Its other face shows the row above's texels between these.)
        4 if x == 4 => None,
        4 | 9 | 10 => spine(at, x),
        6 => spine(at, y + 1),
        _ => spine(at, y),
    }
}

fn puffer_small_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    match at.bone {
        0 => {
            if at.on == FRONT && y == 1 && x == 1 {
                return Some(speckle([112, 62, 46], at, 0.05));
            }
            let down = match at.on {
                TOP => 0.1,
                BOTTOM => 1.0,
                _ => 0.35 + 0.4 * y as f32,
            };
            Some(puffer_hide(at, down))
        }
        3 | 4 => Some(match at.on {
            FRONT => shade(EYE, 1.0),
            TOP | BACK => speckle(PUFF_BACK, at, 0.05),
            _ => speckle(PUFF_EYE, at, 0.05),
        }),
        5 => (at.on == TOP && !(z == 2 && x == 1)).then(|| speckle(PUFF_FIN, at, 0.1)),
        _ => (at.on == TOP).then(|| speckle(PUFF_FIN, at, 0.1)),
    }
}

const TADPOLE: Rgb = [94, 70, 50];
const TADPOLE_DARK: Rgb = [62, 46, 34];
const TADPOLE_BELLY: Rgb = [140, 116, 88];
const TADPOLE_TAIL_FRILL: Rgb = [122, 98, 72];

fn tadpole_texel(at: &At) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    if at.bone == TADPOLE_TAIL_BONE {
        // A muscle along the middle with a thinner frill, cut to a point.
        let clear = at.on != RIGHT || y == 0 && (z == 0 || z == 6);
        return (!clear).then(|| speckle(if y == 1 && z < 5 { TADPOLE } else { TADPOLE_TAIL_FRILL }, at, 0.08));
    }
    if at.on == FRONT && y == 0 && x != 1 {
        return Some(shade(EYE, 1.0));
    }
    if at.on < 2 && y == 0 && z == 0 {
        return Some(shade(EYE, 1.0));
    }
    let c = match (at.on, y) {
        (BOTTOM, _) | (_, 1) => TADPOLE_BELLY,
        _ if at.noise(0x7AD) > 0.7 => TADPOLE_DARK,
        _ => TADPOLE,
    };
    Some(speckle(c, at, 0.1))
}

/// Paints one of the fishes' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::COD => paint_bones(img, COD_BONES, cod_texel),
        skins::SALMON => paint_bones(img, SALMON_BONES, salmon_texel),
        skins::PUFFERFISH => {
            paint_bones(img, PUFFER_BIG_BONES, puffer_big_texel);
            paint_bones(img, PUFFER_MID_BONES, puffer_mid_texel);
            paint_bones(img, PUFFER_SMALL_BONES, puffer_small_texel);
        }
        skins::TROPICAL_A => paint_bones(img, TROPICAL_A_BONES, tropical_a_texel),
        skins::TROPICAL_B => paint_bones(img, TROPICAL_B_BONES, tropical_b_texel),
        skins::TROPICAL_A_PATTERN..skins::TROPICAL_B_PATTERN => {
            let n = (t - skins::TROPICAL_A_PATTERN) as u8;
            paint_bones(img, TROPICAL_A_BONES, |at| tropical_a_pattern(n, at));
        }
        skins::TROPICAL_B_PATTERN..skins::TADPOLE => {
            let n = (t - skins::TROPICAL_B_PATTERN) as u8;
            paint_bones(img, TROPICAL_B_BONES, |at| tropical_b_pattern(n, at));
        }
        _ => paint_bones(img, TADPOLE_BONES, tadpole_texel),
    }
}
