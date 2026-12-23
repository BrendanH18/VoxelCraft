//! v1.14 Track 19: the armor stand on Java 26.4.1's `ArmorStandModel`
//! (64 × 64) and the lead's knot on `LeashKnotModel` (32 × 32).

use std::f32::consts::PI;

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// The bones, in this order.
pub(in crate::entity) const RIGHT_ARM: usize = 2;
pub(in crate::entity) const LEFT_ARM: usize = 3;
pub(in crate::entity) const RIGHT_LEG: usize = 4;
pub(in crate::entity) const LEFT_LEG: usize = 5;
pub(in crate::entity) const PLATE: usize = 9;

/// `ArmorStandModel.createBodyLayer`, without the hat the model hides.
pub(in crate::entity) static BONES: &[Bone] = &[
    bone(&[jtex([-1.0, -7.0, -1.0], [2.0, 7.0, 2.0], [0, 0])], ROOT, [0.0, 1.0, 0.0], ZERO),
    bone(&[jtex([-6.0, 0.0, -1.5], [12.0, 3.0, 3.0], [0, 26])], ROOT, ZERO, ZERO),
    bone(&[jtex([-2.0, -2.0, -1.0], [2.0, 12.0, 2.0], [24, 0])], ROOT, [-5.0, 2.0, 0.0], ZERO),
    bone(&[jtex([0.0, -2.0, -1.0], [2.0, 12.0, 2.0], [32, 16]).mirrored()], ROOT, [5.0, 2.0, 0.0], ZERO),
    bone(&[jtex([-1.0, 0.0, -1.0], [2.0, 11.0, 2.0], [8, 0])], ROOT, [-1.9, 12.0, 0.0], ZERO),
    bone(&[jtex([-1.0, 0.0, -1.0], [2.0, 11.0, 2.0], [40, 16]).mirrored()], ROOT, [1.9, 12.0, 0.0], ZERO),
    bone(&[jtex([-3.0, 3.0, -1.0], [2.0, 7.0, 2.0], [16, 0])], ROOT, ZERO, ZERO),
    bone(&[jtex([1.0, 3.0, -1.0], [2.0, 7.0, 2.0], [48, 16])], ROOT, ZERO, ZERO),
    bone(&[jtex([-4.0, 10.0, -1.0], [8.0, 2.0, 2.0], [0, 48])], ROOT, ZERO, ZERO),
    bone(&[jtex([-6.0, 11.0, -6.0], [12.0, 1.0, 12.0], [0, 32])], ROOT, [0.0, 12.0, 0.0], ZERO),
];

/// `LeashKnotModel.createBodyLayer`.
pub(in crate::entity) static KNOT: &[Bone] =
    &[bone(&[jtex([-3.0, -8.0, -3.0], [6.0, 8.0, 6.0], [0, 0])], ROOT, ZERO, ZERO)];

/// `ArmorStand`'s poses in degrees: the arms' and the legs' own.
pub(in crate::entity) const POSES: [(usize, [f32; 3]); 4] = [
    (RIGHT_ARM, [-15.0, 0.0, 10.0]),
    (LEFT_ARM, [-10.0, 0.0, -10.0]),
    (RIGHT_LEG, [1.0, 0.0, 1.0]),
    (LEFT_LEG, [-1.0, 0.0, -1.0]),
];

const TIMBER: Rgb = [178, 142, 92];
const GRAIN: Rgb = [132, 98, 58];
const PALE: Rgb = [206, 174, 122];
const SLAB: Rgb = [160, 160, 162];
const JOINT: Rgb = [104, 104, 110];
const ROPE: Rgb = [158, 120, 80];
const TWIST: Rgb = [98, 68, 42];

/// A turned stick: its grain along `down`, a peg ring at both ends.
fn stick(along: i32, across: i32, length: i32, at: &At) -> Rgba {
    let streak = hash(across + at.on as i32 * 5, along.div_euclid(3) + at.bone as i32 * 7, 0x57D);
    let c = if streak > 0.72 {
        mix(TIMBER, GRAIN, 0.7)
    } else if streak < 0.2 {
        mix(TIMBER, PALE, 0.6)
    } else {
        TIMBER
    };
    let ring = along == 1 || along == length - 2;
    speckle(if ring { mix(c, GRAIN, 0.55) } else { c }, at, 0.04)
}

fn stand(at: &At) -> Rgba {
    let [x, y, z] = at.cell;
    if at.bone == PLATE {
        // The foot: a stone slab with a worn rim and a socket for each leg.
        if at.on != TOP && at.on != BOTTOM {
            return speckle(mix(SLAB, JOINT, 0.35), at, 0.08);
        }
        let edge = x.min(11 - x).min(z).min(11 - z);
        let socket = at.on == TOP && (5..=6).contains(&z) && x.min(11 - x) >= 2 && x.min(11 - x) <= 4;
        let c = match edge {
            _ if socket => mix(JOINT, [60, 60, 66], 0.5),
            0 => mix(SLAB, [214, 214, 214], 0.5),
            1 => mix(SLAB, JOINT, 0.45),
            _ => mix(SLAB, JOINT, at.cloud(3.0, 0x1C4) * 0.4),
        };
        return speckle(c, at, 0.06);
    }
    let [w, h, _] = at.size.to_array().map(|v| v.round() as i32);
    if w > h {
        // The two bars across, sawn at their ends.
        if at.on <= LEFT {
            return speckle(mix(PALE, GRAIN, 0.25), at, 0.06);
        }
        let across = if at.on == TOP || at.on == BOTTOM { z } else { y };
        return stick(x, across, w, at);
    }
    if at.on == TOP || at.on == BOTTOM {
        return speckle(mix(PALE, GRAIN, if (x + z) % 2 == 0 { 0.1 } else { 0.4 }), at, 0.05);
    }
    stick(y, if at.on <= LEFT { z } else { x }, h, at)
}

/// Four turns of rope round the post, each strand twisted.
fn knot(at: &At) -> Rgba {
    let [x, y, z] = at.cell;
    if at.on == TOP || at.on == BOTTOM {
        let r = ((x as f32 - 2.5).hypot(z as f32 - 2.5)) as i32;
        return speckle(if r % 2 == 0 { mix(ROPE, TWIST, 0.6) } else { ROPE }, at, 0.06);
    }
    let along = match at.on {
        FRONT => x,
        LEFT => 6 + z,
        BACK => 12 + (5 - x),
        _ => 18 + (5 - z),
    };
    let (turn, half) = (y / 2, y % 2);
    let c = match (along + half + turn * 2).rem_euclid(3) {
        0 => TWIST,
        1 => mix(ROPE, TWIST, 0.25),
        _ => mix(ROPE, [232, 204, 160], 0.3),
    };
    speckle(if half == 1 { mix(c, TWIST, 0.3) } else { c }, at, 0.05)
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::LEAD_KNOT {
        paint_bones(img, KNOT, |at| Some(knot(at)));
    } else {
        paint_bones(img, BONES, |at| Some(stand(at)));
    }
}

/// `v` degrees as Java's part turns.
pub(in crate::entity) fn turn(v: [f32; 3]) -> [f32; 3] {
    v.map(|a| a / 180.0 * PI)
}
