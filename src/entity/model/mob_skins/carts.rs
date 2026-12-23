//! v1.14 Track 19: the minecart on Java 26.4.1's `MinecartModel`
//! (64 × 32): a floor and four sides that share one net. Every kind of
//! cart is this model with its own block set in it (`super::super::carts`).

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, bone, jtex};
use super::*;

static FLOOR: &[Cuboid] = &[jtex([-10.0, -8.0, -1.0], [20.0, 16.0, 2.0], [0, 10])];
static SIDE: &[Cuboid] = &[jtex([-8.0, -9.0, -1.0], [16.0, 8.0, 2.0], [0, 0])];

/// `MinecartModel.createBodyLayer`: the bottom, the front and back, the
/// left and right.
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(FLOOR, ROOT, [0.0, 4.0, 0.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(SIDE, ROOT, [-9.0, 4.0, 0.0], [0.0, PI * 1.5, 0.0]),
    bone(SIDE, ROOT, [9.0, 4.0, 0.0], [0.0, FRAC_PI_2, 0.0]),
    bone(SIDE, ROOT, [0.0, 4.0, -7.0], [0.0, PI, 0.0]),
    bone(SIDE, ROOT, [0.0, 4.0, 7.0], [0.0; 3]),
];

const PLATE: Rgb = [134, 138, 146];
const STRAP: Rgb = [98, 102, 112];
const LIP: Rgb = [190, 194, 198];
const SHADOW: Rgb = [58, 61, 70];
const RUST: Rgb = [132, 96, 74];

/// The outside of a side: a riveted plate between two straps, its lip
/// rolled over at the top.
fn outside(x: i32, y: i32, at: &At) -> Rgba {
    let inset = x.min(15 - x);
    let c = match y {
        0 => LIP,
        1 => mix(PLATE, SHADOW, 0.35),
        7 => mix(STRAP, SHADOW, 0.6),
        _ if inset <= 1 => {
            if inset == 1 && matches!(y, 2 | 6) {
                LIP
            } else {
                STRAP
            }
        }
        _ if inset == 2 => mix(PLATE, SHADOW, 0.3),
        // The seam of the plate's two halves, with its rivets.
        _ if inset == 7 && y % 2 == 0 => mix(PLATE, LIP, 0.6),
        _ if inset == 7 => mix(PLATE, SHADOW, 0.25),
        _ => mix(PLATE, SHADOW, (y - 2) as f32 * 0.06),
    };
    let worn = y == 6 && inset > 2 && at.noise(0x3A7) > 0.6;
    speckle(if worn { mix(c, RUST, 0.45) } else { c }, at, 0.05)
}

/// The inside: the plate's darker back, scraped by what it has carried.
fn inside(x: i32, y: i32, at: &At) -> Rgba {
    let c = match y {
        0 => LIP,
        1 => mix(PLATE, SHADOW, 0.6),
        _ => mix(STRAP, SHADOW, 0.25 + (y - 2) as f32 * 0.07),
    };
    let scraped = y > 1 && hash(x / 2 + y * 3, y, 0x9D1) > 0.86;
    speckle(if scraped { mix(c, PLATE, 0.6) } else { c }, at, 0.05)
}

/// The floor from above: a tread of raised bars.
fn floor(x: i32, y: i32, at: &At) -> Rgba {
    let c = match ((x + y).rem_euclid(4), (x - y).rem_euclid(4)) {
        (0, 1 | 2) => mix(PLATE, STRAP, 0.3),
        (1, 1 | 2) => mix(STRAP, SHADOW, 0.75),
        _ => mix(STRAP, SHADOW, 0.4),
    };
    let worn = at.cloud(5.0, 0x71C) > 0.68;
    speckle(if worn { mix(c, RUST, 0.3) } else { c }, at, 0.05)
}

/// The floor from below: two axles, a wheel at each end of both.
fn underside(x: i32, y: i32, at: &At) -> Rgba {
    let axle = if x < 10 { x - 4 } else { 15 - x };
    let wheel = |v: i32| (0..5).contains(&v) && (-2..=3).contains(&axle);
    let end = if wheel(y) { Some(y) } else { wheel(15 - y).then_some(15 - y) };
    let c = match end {
        Some(v) if v == 2 && (0..=1).contains(&axle) => LIP,
        Some(v) if v == 0 || v == 4 || axle == -2 || axle == 3 => mix(STRAP, SHADOW, 0.5),
        Some(_) => STRAP,
        None if (0..=1).contains(&axle) => mix(PLATE, SHADOW, 0.4),
        None => SHADOW,
    };
    speckle(c, at, 0.06)
}

pub(super) fn paint(img: &mut Image) {
    paint_bones(img, BONES, |at| {
        let [x, y, _] = at.cell;
        if at.bone == 0 {
            return Some(match at.on {
                BACK => floor(x, y, at),
                FRONT => underside(x, y, at),
                _ => speckle(mix(STRAP, SHADOW, 0.5), at, 0.06),
            });
        }
        // Java leaves the sides' own undersides, on the floor, clear.
        Some(match at.on {
            BOTTOM => return None,
            BACK => outside(x, y, at),
            FRONT => inside(x, y, at),
            TOP => speckle(LIP, at, 0.05),
            _ if y == 0 => speckle(LIP, at, 0.05),
            _ => speckle(mix(STRAP, SHADOW, 0.2), at, 0.06),
        })
    });
}
