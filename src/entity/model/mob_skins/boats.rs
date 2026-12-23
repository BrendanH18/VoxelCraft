//! v1.14 Track 13: boats on Java 26.4's `BoatModel` (128 × 64) and rafts on
//! `RaftModel`, with their chest versions (128 × 128): one model each,
//! textured by the wood. The two paddles row on the oars' own time. The
//! boat's `water_patch` ([`WATER_PATCH_BONES`]) is never seen: it only
//! keeps the water's surface from showing inside the hull.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// The bones every one of these models has, in this order.
pub(in crate::entity::model) const LEFT_PADDLE: usize = 1;
pub(in crate::entity::model) const RIGHT_PADDLE: usize = 2;

/// `AbstractBoatRenderer.submit` sets the model 0.375 of a block up and a
/// quarter turn round, where a mob's stands 24 pixels up.
const HULL: Bone = bone(&[], ROOT, [0.0, 18.0, 0.0], [0.0, FRAC_PI_2, 0.0]);

static FLOOR: &[Cuboid] = &[jtex([-14.0, -9.0, -3.0], [28.0, 16.0, 3.0], [0, 0])];
static STERN: &[Cuboid] = &[jtex([-13.0, -7.0, -1.0], [18.0, 6.0, 2.0], [0, 19])];
static BOW: &[Cuboid] = &[jtex([-8.0, -7.0, -1.0], [16.0, 6.0, 2.0], [0, 27])];
static RIGHT_SIDE: &[Cuboid] = &[jtex([-14.0, -7.0, -1.0], [28.0, 6.0, 2.0], [0, 35])];
static LEFT_SIDE: &[Cuboid] = &[jtex([-14.0, -7.0, -1.0], [28.0, 6.0, 2.0], [0, 43])];
static LEFT_OAR: &[Cuboid] =
    &[jtex([-1.0, 0.0, -5.0], [2.0, 2.0, 18.0], [62, 0]), jtex([-1.001, -3.0, 8.0], [1.0, 6.0, 7.0], [62, 0])];
static RIGHT_OAR: &[Cuboid] =
    &[jtex([-1.0, 0.0, -5.0], [2.0, 2.0, 18.0], [62, 20]), jtex([0.001, -3.0, 8.0], [1.0, 6.0, 7.0], [62, 20])];
static CHEST_BOTTOM: &[Cuboid] = &[jtex([0.0; 3], [12.0, 8.0, 12.0], [0, 76])];
static CHEST_LID: &[Cuboid] = &[jtex([0.0; 3], [12.0, 4.0, 12.0], [0, 59])];
static CHEST_LOCK: &[Cuboid] = &[jtex([0.0; 3], [2.0, 4.0, 1.0], [0, 59])];
static RAFT_DECK: &[Cuboid] =
    &[jtex([-14.0, -11.0, -4.0], [28.0, 20.0, 4.0], [0, 0]), jtex([-14.0, -9.0, -8.0], [28.0, 16.0, 4.0], [0, 0])];
static RAFT_LEFT_OAR: &[Cuboid] =
    &[jtex([-1.0, 0.0, -5.0], [2.0, 2.0, 18.0], [0, 24]), jtex([-1.001, -3.0, 8.0], [1.0, 6.0, 7.0], [0, 24])];
static RAFT_RIGHT_OAR: &[Cuboid] =
    &[jtex([-1.0, 0.0, -5.0], [2.0, 2.0, 18.0], [40, 24]), jtex([0.001, -3.0, 8.0], [1.0, 6.0, 7.0], [40, 24])];

/// `PartPose.rotation`'s z turn of both paddles.
const OAR_TILT: f32 = PI / 16.0;

macro_rules! oars {
    ($left:expr, $right:expr, $y:expr) => {
        [bone($left, 0, [3.0, $y, 9.0], [0.0, 0.0, OAR_TILT]), bone($right, 0, [3.0, $y, -9.0], [0.0, PI, OAR_TILT])]
    };
}
const OARS: [Bone; 2] = oars!(LEFT_OAR, RIGHT_OAR, -5.0);
const RAFT_OARS: [Bone; 2] = oars!(RAFT_LEFT_OAR, RAFT_RIGHT_OAR, -4.0);

const fn chest(y: f32) -> [Bone; 3] {
    let turn = [0.0, -FRAC_PI_2, 0.0];
    [
        bone(CHEST_BOTTOM, 0, [-2.0, y, -6.0], turn),
        bone(CHEST_LID, 0, [-2.0, y - 4.0, -6.0], turn),
        bone(CHEST_LOCK, 0, [-1.0, y - 1.0, -1.0], turn),
    ]
}
const BOAT_CHEST: [Bone; 3] = chest(-5.0);
const RAFT_CHEST: [Bone; 3] = chest(-10.1);

const PLANKS: [Bone; 5] = [
    bone(FLOOR, 0, [0.0, 3.0, 1.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(STERN, 0, [-15.0, 4.0, 4.0], [0.0, PI * 1.5, 0.0]),
    bone(BOW, 0, [15.0, 4.0, 0.0], [0.0, FRAC_PI_2, 0.0]),
    bone(RIGHT_SIDE, 0, [0.0, 4.0, -9.0], [0.0, PI, 0.0]),
    bone(LEFT_SIDE, 0, [0.0, 4.0, 9.0], ZERO),
];
const DECK: Bone = bone(RAFT_DECK, 0, [0.0, -2.1, 1.0], [FRAC_PI_2, 0.0, 0.0]);

pub(in crate::entity::model) static BOAT_BONES: &[Bone] =
    &[HULL, OARS[0], OARS[1], PLANKS[0], PLANKS[1], PLANKS[2], PLANKS[3], PLANKS[4]];
pub(in crate::entity::model) static CHEST_BOAT_BONES: &[Bone] = &[
    HULL,
    OARS[0],
    OARS[1],
    PLANKS[0],
    PLANKS[1],
    PLANKS[2],
    PLANKS[3],
    PLANKS[4],
    BOAT_CHEST[0],
    BOAT_CHEST[1],
    BOAT_CHEST[2],
];
pub(in crate::entity::model) static RAFT_BONES: &[Bone] = &[HULL, RAFT_OARS[0], RAFT_OARS[1], DECK];
pub(in crate::entity::model) static CHEST_RAFT_BONES: &[Bone] =
    &[HULL, RAFT_OARS[0], RAFT_OARS[1], DECK, RAFT_CHEST[0], RAFT_CHEST[1], RAFT_CHEST[2]];

/// `BoatModel.createWaterPatch`: the block of space over the boat's floor,
/// drawn only into the depth buffer.
static WATER_PATCH: &[Cuboid] = &[jtex([-14.0, -9.0, -3.0], [28.0, 16.0, 3.0], [0, 0])];
pub(in crate::entity::model) static WATER_PATCH_BONES: &[Bone] =
    &[HULL, bone(WATER_PATCH, 0, [0.0, -3.0, 1.0], [FRAC_PI_2, 0.0, 0.0])];

/// Bamboo's place in the woods' order: its boat is a raft.
pub(in crate::entity::model) const BAMBOO: u8 = 9;

/// The model of a boat of `wood`, with or without its chest.
pub(in crate::entity::model) const fn bones(wood: u8, chest: bool) -> &'static [Bone] {
    match (wood == BAMBOO, chest) {
        (false, false) => BOAT_BONES,
        (false, true) => CHEST_BOAT_BONES,
        (true, false) => RAFT_BONES,
        (true, true) => CHEST_RAFT_BONES,
    }
}

// ---------------------------------------------------------------------- art

/// A wood's boards and the dark of their seams.
struct Timber {
    board: Rgb,
    seam: Rgb,
}

/// The game's order of woods: oak, spruce, birch, jungle, acacia, dark oak,
/// mangrove, cherry, pale oak, bamboo and poplar.
const TIMBER: [Timber; 11] = [
    Timber { board: [168, 136, 84], seam: [112, 86, 48] },
    Timber { board: [118, 88, 52], seam: [74, 52, 30] },
    Timber { board: [208, 192, 138], seam: [152, 134, 88] },
    Timber { board: [168, 120, 84], seam: [112, 76, 50] },
    Timber { board: [178, 96, 54], seam: [120, 60, 34] },
    Timber { board: [76, 50, 28], seam: [44, 28, 16] },
    Timber { board: [124, 58, 52], seam: [80, 34, 34] },
    Timber { board: [226, 178, 172], seam: [172, 118, 118] },
    Timber { board: [230, 222, 216], seam: [172, 160, 156] },
    Timber { board: [204, 180, 92], seam: [138, 116, 50] },
    Timber { board: [204, 194, 166], seam: [150, 138, 108] },
];
const CHEST_WOOD: Rgb = [166, 118, 58];
const CHEST_RIM: Rgb = [84, 56, 30];
const LOCK: Rgb = [196, 198, 200];
const LASHING: Rgb = [104, 74, 42];

/// Planks `wide` texels wide running along `u`: a dark seam between each and
/// the next, a butt joint in every one with a nail beside it.
fn planks(u: i32, v: i32, wide: i32, t: &Timber, at: &At) -> Rgba {
    let (n, row) = (v.div_euclid(wide), v.rem_euclid(wide));
    let joint = (u + n * 11 + 5).rem_euclid(17);
    if row == wide - 1 || joint == 0 {
        return speckle(t.seam, at, 0.06);
    }
    if wide > 3 && joint == 2 && row == 1 {
        return speckle(mix(t.board, t.seam, 0.7), at, 0.05);
    }
    let streak = hash(u.div_euclid(5) + n * 31, v, 0xB0A) - 0.5;
    let lit = if row == 0 { 1.06 } else { 1.0 };
    speckle(t.board.map(|c| (f32::from(c) * (lit + streak * 0.16)).clamp(0.0, 255.0) as u8), at, 0.03)
}

/// The rail along the top of the hull, one pale strip a side.
fn rail(t: &Timber, at: &At) -> Rgba {
    speckle(mix(t.board, [255, 246, 226], 0.16), at, 0.04)
}

fn oar(at: &At, t: &Timber) -> Rgba {
    let [_, y, z] = at.cell;
    if at.cube == 1 {
        let edge = y == 0 || y == 5 || z == 6;
        return speckle(if edge { mix(t.board, t.seam, 0.55) } else { mix(t.board, [255, 246, 226], 0.1) }, at, 0.05);
    }
    if z < 3 {
        return speckle(mix(t.seam, [40, 28, 20], 0.35), at, 0.05);
    }
    speckle(if z % 5 == 0 { mix(t.board, t.seam, 0.35) } else { t.board }, at, 0.05)
}

/// The chest: boards in a dark frame, its lid's edge open above the box.
fn chest_texel(at: &At, lid: bool) -> Rgba {
    let [x, y, z] = at.cell;
    let (u, v, w, h) = match at.on {
        TOP | BOTTOM => (x, z, 12, 12),
        RIGHT | LEFT => (z, y, 12, if lid { 4 } else { 8 }),
        _ => (x, y, 12, if lid { 4 } else { 8 }),
    };
    let edge = u == 0 || v == 0 || u == w - 1 || v == h - 1;
    if edge {
        return speckle(CHEST_RIM, at, 0.08);
    }
    let c = if v % 4 == 3 { mix(CHEST_WOOD, CHEST_RIM, 0.45) } else { CHEST_WOOD };
    speckle(c, at, 0.07)
}

fn boat_texel(at: &At, t: &Timber) -> Option<Rgba> {
    let [x, y, _] = at.cell;
    Some(match at.bone {
        LEFT_PADDLE | RIGHT_PADDLE => oar(at, t),
        // The floor lies on its side: its front and back look up and down.
        3 => match at.on {
            FRONT | BACK => planks(x, y, 4, t, at),
            _ => speckle(t.seam, at, 0.06),
        },
        4..=7 => match at.on {
            TOP => rail(t, at),
            BOTTOM => speckle(t.seam, at, 0.06),
            RIGHT | LEFT => speckle(mix(t.board, t.seam, 0.4), at, 0.06),
            _ if y == 0 => rail(t, at),
            _ => planks(x, y + 2 + at.bone as i32 * 3, 3, t, at),
        },
        8 | 9 => chest_texel(at, at.bone == 9),
        _ => lock(at),
    })
}

fn lock(at: &At) -> Rgba {
    speckle(if at.on == FRONT && at.cell[1] == 2 && at.cell[0] == 0 { [90, 92, 96] } else { LOCK }, at, 0.05)
}

/// The raft: bamboo canes side by side, a knot across each now and then,
/// lashed together near both ends.
fn raft_texel(at: &At, t: &Timber) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    Some(match at.bone {
        LEFT_PADDLE | RIGHT_PADDLE => oar(at, t),
        3 => {
            let (u, v) = if at.on < 2 { (z, y) } else { (x, if at.on == FRONT || at.on == BACK { y } else { z }) };
            let (cane, across) = (v.div_euclid(4), v.rem_euclid(4));
            if at.on >= BACK && matches!(u, 3 | 4 | 23 | 24) {
                return Some(speckle(
                    if (u + v) % 3 == 0 { mix(LASHING, [40, 26, 14], 0.4) } else { LASHING },
                    at,
                    0.06,
                ));
            }
            if across == 3 {
                return Some(speckle(t.seam, at, 0.06));
            }
            let knot = (u + cane * 5) % 9;
            let c = match knot {
                0 => mix(t.board, t.seam, 0.7),
                1 => mix(t.board, [250, 240, 186], 0.5),
                _ if across == 1 => mix(t.board, [246, 232, 158], 0.4),
                _ => t.board,
            };
            speckle(c, at, 0.05)
        }
        4 | 5 => chest_texel(at, at.bone == 5),
        _ => lock(at),
    })
}

/// Paints one of the boats' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let chest = t >= skins::CHEST_BOAT;
    let wood = (t - if chest { skins::CHEST_BOAT } else { skins::BOAT }) as u8;
    let timber = &TIMBER[usize::from(wood)];
    paint_bones(
        img,
        bones(wood, chest),
        |at| {
            if wood == BAMBOO { raft_texel(at, timber) } else { boat_texel(at, timber) }
        },
    );
}
