//! v1.14 Track 13: the axolotl on Java 26.4's `AdultAxolotlModel` (64 × 64)
//! and its young on `BabyAxolotlModel` (32 × 32), each in five colours.
//! The fins, gills and legs are boxes without thickness, cut out of the
//! texture. [`super::super::water_mobs`] poses the adult and
//! [`super::super::baby_rigs`] the young.

use std::f32::consts::FRAC_PI_2;

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];
/// `fudge`: how much the head and the legs are grown.
const FUDGE: f32 = 0.001;

pub(in crate::entity::model) mod adult {
    pub const BODY: usize = 0;
    pub const HEAD: usize = 1;
    pub const TOP_GILLS: usize = 2;
    pub const LEFT_GILLS: usize = 3;
    pub const RIGHT_GILLS: usize = 4;
    pub const RIGHT_HIND_LEG: usize = 5;
    pub const LEFT_HIND_LEG: usize = 6;
    pub const RIGHT_FRONT_LEG: usize = 7;
    pub const LEFT_FRONT_LEG: usize = 8;
    pub const TAIL: usize = 9;
}

static BODY: &[Cuboid] =
    &[jtex([-4.0, -2.0, -9.0], [8.0, 4.0, 10.0], [0, 11]), jtex([0.0, -3.0, -8.0], [0.0, 5.0, 9.0], [2, 17])];
static HEAD: &[Cuboid] = &[jtexg([-4.0, -3.0, -5.0], [8.0, 5.0, 5.0], FUDGE, [0, 1])];
static TOP_GILLS: &[Cuboid] = &[jtexg([-4.0, -3.0, 0.0], [8.0, 3.0, 0.0], FUDGE, [3, 37])];
static LEFT_GILLS: &[Cuboid] = &[jtexg([-3.0, -5.0, 0.0], [3.0, 7.0, 0.0], FUDGE, [0, 40])];
static RIGHT_GILLS: &[Cuboid] = &[jtexg([0.0, -5.0, 0.0], [3.0, 7.0, 0.0], FUDGE, [11, 40])];
static LEFT_LEG: &[Cuboid] = &[jtexg([-1.0, 0.0, 0.0], [3.0, 5.0, 0.0], FUDGE, [2, 13])];
static RIGHT_LEG: &[Cuboid] = &[jtexg([-2.0, 0.0, 0.0], [3.0, 5.0, 0.0], FUDGE, [2, 13])];
static TAIL: &[Cuboid] = &[jtex([0.0, -3.0, 0.0], [0.0, 5.0, 12.0], [2, 19])];

pub(in crate::entity::model) static AXOLOTL_BONES: &[Bone] = &[
    bone(BODY, ROOT, [0.0, 19.5, 5.0], ZERO),
    bone(HEAD, 0, [0.0, 0.0, -9.0], ZERO),
    bone(TOP_GILLS, 1, [0.0, -3.0, -1.0], ZERO),
    bone(LEFT_GILLS, 1, [-4.0, 0.0, -1.0], ZERO),
    bone(RIGHT_GILLS, 1, [4.0, 0.0, -1.0], ZERO),
    bone(RIGHT_LEG, 0, [-3.5, 1.0, -1.0], ZERO),
    bone(LEFT_LEG, 0, [3.5, 1.0, -1.0], ZERO),
    bone(RIGHT_LEG, 0, [-3.5, 1.0, -8.0], ZERO),
    bone(LEFT_LEG, 0, [3.5, 1.0, -8.0], ZERO),
    bone(TAIL, 0, [0.0, 0.0, 1.0], ZERO),
];

static BABY_BODY: &[Cuboid] =
    &[jtex([-2.0, -0.75, -2.75], [4.0, 2.0, 6.0], [0, 0]), jtex([0.0, -1.75, -2.75], [0.0, 3.0, 5.0], [0, 12])];
static BABY_RIGHT_FRONT: &[Cuboid] = &[jtex([-3.0, 0.0, -0.5], [3.0, 0.0, 1.0], [20, 16])];
static BABY_RIGHT_HIND: &[Cuboid] = &[jtex([0.0, 0.0, -0.5], [3.0, 0.0, 1.0], [20, 14])];
static BABY_LEFT_FRONT: &[Cuboid] = &[jtex([0.0, 0.0, -0.5], [3.0, 0.0, 1.0], [20, 13])];
static BABY_TAIL: &[Cuboid] = &[jtex([0.0, -1.5, -1.0], [0.0, 3.0, 8.0], [10, 9])];
static BABY_HEAD: &[Cuboid] = &[jtex([-3.0, -2.0, -4.0], [6.0, 3.0, 4.0], [0, 8])];
static BABY_LEFT_GILLS: &[Cuboid] = &[jtex([0.0, -3.5, 0.0], [3.0, 5.0, 0.0], [20, 8])];
static BABY_RIGHT_GILLS: &[Cuboid] = &[jtex([-3.0, -3.5, 0.0], [3.0, 5.0, 0.0], [20, 3])];
static BABY_TOP_GILLS: &[Cuboid] = &[jtex([-3.0, -3.0, 0.0], [6.0, 3.0, 0.0], [20, 0])];

/// The young's bones, in the order [`super::super::baby_rigs::axolotl`]
/// names them.
pub(in crate::entity::model) static AXOLOTL_BABY_BONES: &[Bone] = &[
    bone(&[], ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(BABY_BODY, 0, [0.0, -1.25, 1.75], ZERO),
    bone(BABY_RIGHT_FRONT, 1, [-2.0, 0.25, -1.25], ZERO),
    bone(&[], 1, [-2.0, 0.25, 1.75], [0.0, FRAC_PI_2, FRAC_PI_2]),
    bone(BABY_RIGHT_HIND, 3, ZERO, [-FRAC_PI_2, 0.0, FRAC_PI_2]),
    bone(BABY_LEFT_FRONT, 1, [2.0, 0.25, -1.25], ZERO),
    bone(BABY_RIGHT_HIND, 1, [2.0, 0.25, 1.75], ZERO),
    bone(BABY_TAIL, 1, [0.0, -0.25, 3.25], ZERO),
    bone(BABY_HEAD, 1, [0.0, 0.25, -2.75], ZERO),
    bone(BABY_LEFT_GILLS, 8, [3.0, -0.5, -2.0], ZERO),
    bone(BABY_RIGHT_GILLS, 8, [-3.0, -0.5, -2.0], ZERO),
    bone(BABY_TOP_GILLS, 8, [0.0, -2.0, -2.0], ZERO),
];

// ---------------------------------------------------------------------- art

struct Coat {
    skin: Rgb,
    /// Its spots, and how thickly they lie (0 for none).
    spot: Rgb,
    spots: f32,
    belly: Rgb,
    fin: Rgb,
    gill: Rgb,
    tip: Rgb,
    mouth: Rgb,
}

/// Java's order: lucy, wild, gold, cyan and blue (`Axolotl.Variant`).
const COATS: [Coat; 5] = [
    Coat {
        skin: [244, 178, 200],
        spot: [232, 154, 182],
        spots: 0.3,
        belly: [252, 208, 222],
        fin: [250, 196, 214],
        gill: [214, 72, 132],
        tip: [240, 118, 168],
        mouth: [198, 98, 134],
    },
    Coat {
        skin: [122, 90, 70],
        spot: [80, 58, 46],
        spots: 0.42,
        belly: [168, 134, 104],
        fin: [142, 106, 82],
        gill: [138, 58, 78],
        tip: [196, 100, 116],
        mouth: [66, 44, 36],
    },
    Coat {
        skin: [240, 200, 78],
        spot: [222, 170, 48],
        spots: 0.34,
        belly: [252, 228, 146],
        fin: [250, 216, 112],
        gill: [214, 112, 34],
        tip: [248, 160, 58],
        mouth: [176, 112, 34],
    },
    Coat {
        skin: [206, 226, 232],
        spot: [150, 196, 212],
        spots: 0.32,
        belly: [236, 244, 246],
        fin: [184, 216, 226],
        gill: [206, 98, 158],
        tip: [236, 152, 196],
        mouth: [128, 156, 172],
    },
    Coat {
        skin: [96, 108, 200],
        spot: [66, 72, 158],
        spots: 0.4,
        belly: [140, 152, 226],
        fin: [122, 130, 214],
        gill: [214, 122, 42],
        tip: [246, 172, 84],
        mouth: [50, 52, 116],
    },
];
const EYE: Rgb = [22, 18, 26];

/// The skin of a body or head box: smooth, a paler belly, small spots over
/// its back.
fn hide(at: &At, coat: &Coat) -> Rgba {
    let rows = at.size.y.round() as i32;
    let y = at.cell[1];
    let c = if at.on == BOTTOM {
        coat.belly
    } else if at.on != TOP && y == rows - 1 {
        mix(coat.skin, coat.belly, 0.7)
    } else if at.cloud(1.7, 0xA01) > 1.0 - coat.spots {
        coat.spot
    } else {
        coat.skin
    };
    speckle(c, at, 0.035)
}

/// Gill fronds: branches off a stem along `stem` texels out, the ends lit.
fn gill(out: i32, along: i32, reach: i32, at: &At, coat: &Coat) -> Option<Rgba> {
    let branch = along % 2 == 0;
    (out == 0 || branch && out < reach)
        .then(|| speckle(if branch && out == reach - 1 { coat.tip } else { coat.gill }, at, 0.05))
}

fn adult_texel(at: &At, coat: &Coat) -> Option<Rgba> {
    use adult as b;
    let [x, y, z] = at.cell;
    match at.bone {
        b::BODY if at.cube == 1 => {
            // The low fin along the back, its edge scalloped.
            (at.on == RIGHT && (y > 0 || z > 0 && z % 3 != 2)).then(|| speckle(coat.fin, at, 0.05))
        }
        b::HEAD => {
            let inset = at.inset();
            if at.on == FRONT {
                match (y, inset) {
                    (2, 1) => return Some(shade(EYE, 1.0)),
                    (3, 2 | 3) => return Some(speckle(coat.mouth, at, 0.04)),
                    // A pale rim outside each eye, a blush below it.
                    (2, 0) => return Some(speckle(mix(coat.belly, [255; 3], 0.45), at, 0.03)),
                    (3, 1) => return Some(speckle(mix(coat.skin, coat.tip, 0.35), at, 0.03)),
                    _ => {}
                }
            }
            Some(hide(at, coat))
        }
        b::BODY => Some(hide(at, coat)),
        b::TOP_GILLS => (at.on == FRONT).then(|| gill(2 - y, x + i32::from(x >= 4), 3, at, coat)).flatten(),
        // (Java names the gills on the mob's right side left.)
        b::LEFT_GILLS => (at.on == FRONT).then(|| gill(2 - x, y, 3, at, coat)).flatten(),
        b::RIGHT_GILLS => (at.on == FRONT).then(|| gill(x, y, 3, at, coat)).flatten(),
        b::TAIL => {
            // A muscle to near its end within a fin that rounds off.
            let cut = match z {
                0 => 0,
                1..=8 => -1,
                9 | 10 => 0,
                _ => 1,
            };
            let from_edge = y.min(4 - y);
            (at.on == RIGHT && from_edge > cut)
                .then(|| speckle(if y == 3 && z < 9 || y == 2 && z < 6 { coat.skin } else { coat.fin }, at, 0.04))
        }
        // A thin leg spread into toes.
        _ => {
            let toe = y == 4 && x != 1 || y == 3;
            (at.on >= BACK && (x == 1 && y < 4 || toe)).then(|| {
                speckle(if y == 4 { mix(coat.skin, coat.tip, 0.4) } else { mix(coat.skin, coat.spot, 0.4) }, at, 0.04)
            })
        }
    }
}

fn baby_texel(at: &At, coat: &Coat) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    match at.bone {
        1 if at.cube == 1 => (y > 0 || (1..4).contains(&z)).then(|| speckle(coat.fin, at, 0.05)),
        1 => Some(hide(at, coat)),
        7 => {
            let from_edge = y.min(2 - y);
            (!(z == 7 && from_edge == 0) && !(z == 0 && from_edge == 0))
                .then(|| speckle(if y == 1 && z < 5 { coat.skin } else { coat.fin }, at, 0.04))
        }
        8 => {
            let inset = at.inset();
            if at.on == FRONT {
                match (y, inset) {
                    (1, 0) => return Some(shade(EYE, 1.0)),
                    (2, 0) => return Some(speckle(mix(coat.skin, coat.tip, 0.4), at, 0.03)),
                    (2, 2) => return Some(speckle(coat.mouth, at, 0.04)),
                    _ => {}
                }
            }
            if at.on < 2 && y == 1 && z == 0 {
                return Some(shade(EYE, 1.0));
            }
            Some(hide(at, coat))
        }
        9 => (at.on == FRONT).then(|| gill(x, y, 2 + i32::from(y == 0), at, coat)).flatten(),
        10 => (at.on == FRONT).then(|| gill(2 - x, y, 2 + i32::from(y == 0), at, coat)).flatten(),
        11 => (at.on == BACK).then(|| gill(2 - y, x + i32::from(x >= 3), 2, at, coat)).flatten(),
        _ => Some(speckle(mix(coat.skin, coat.spot, 0.5), at, 0.04)),
    }
}

/// Paints one of the axolotls' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t < skins::AXOLOTL_BABY {
        let coat = &COATS[usize::from(t - skins::AXOLOTL)];
        paint_bones(img, AXOLOTL_BONES, |at| adult_texel(at, coat));
    } else {
        let coat = &COATS[usize::from(t - skins::AXOLOTL_BABY)];
        paint_bones(img, AXOLOTL_BABY_BONES, |at| baby_texel(at, coat));
    }
}
