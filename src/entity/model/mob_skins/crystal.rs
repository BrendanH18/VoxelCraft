//! v1.14 Track 19: the end crystal on Java 26.4.1's `EndCrystalModel`
//! (64 × 32, its texture at twice that): the two cages of glass, the core
//! and the slab under them; and the beam a crystal sends out
//! (`end_crystal_beam`, 16 × 256). [`super::super::crystals`] turns and draws
//! them.

use super::super::rig::{Bone, ROOT, bone};
use super::brush::jtex2;
use super::*;
use std::f32::consts::TAU;

/// The bones, in this order.
pub(in crate::entity) const GLASS: usize = 0;
pub(in crate::entity) const INNER: usize = 1;
pub(in crate::entity) const CORE: usize = 2;
pub(in crate::entity) const BASE: usize = 3;

const CUBE: [f32; 3] = [8.0; 3];
static CAGE: &[Cuboid] = &[jtex2([-4.0; 3], CUBE, [0, 0])];
static HEART: &[Cuboid] = &[jtex2([-4.0; 3], CUBE, [32, 0])];
static SLAB: &[Cuboid] = &[jtex2([-6.0, 0.0, -6.0], [12.0, 4.0, 12.0], [0, 16])];

/// `EndCrystalModel.createBodyLayer`: the inner glass hangs from the outer
/// one and the core from that, each at its own [`SCALE`].
pub(in crate::entity) static BONES: &[Bone] = &[
    bone(CAGE, ROOT, [0.0, 24.0, 0.0], [0.0; 3]),
    bone(CAGE, GLASS as u8, [0.0; 3], [0.0; 3]),
    bone(HEART, INNER as u8, [0.0; 3], [0.0; 3]),
    bone(SLAB, ROOT, [0.0; 3], [0.0; 3]),
];
/// Each bone's `PartPose` scale.
pub(in crate::entity) const SCALE: [f32; 4] = [1.0, 0.875, 0.765625, 1.0];

const GLINT: Rgb = [255, 244, 255];
const EDGE: Rgb = [222, 190, 246];
const CORNER: Rgb = [248, 226, 255];
const DEEP: Rgb = [112, 30, 146];
const BRIGHT: Rgb = [246, 128, 232];
const STONE: Rgb = [66, 60, 76];
const SEAM: Rgb = [186, 96, 214];

/// How a face of a cube is seen: its texel from the left and from the top.
fn on_face(at: &At) -> (i32, i32) {
    let [x, y, z] = at.cell;
    match at.on {
        RIGHT | LEFT => (z, y),
        BOTTOM | TOP => (x, z),
        _ => (x, y),
    }
}

/// A pane: its frame, a bracket in each corner and one long glint.
fn glass(at: &At) -> Option<Rgba> {
    let (u, v) = on_face(at);
    let (du, dv) = (u.min(15 - u), v.min(15 - v));
    let c = match (du.min(dv), du.max(dv)) {
        (0, 0..=4) => CORNER,
        (0, _) => EDGE,
        (1, 1..=3) => mix(EDGE, CORNER, 0.4),
        _ if u + v == 9 && (3..=6).contains(&u) => GLINT,
        _ => return None,
    };
    Some(speckle(c, at, 0.04))
}

/// The core: a gem cut in steps, each a little brighter to its middle, with
/// its facets catching the light on two sides.
fn core(at: &At) -> Rgba {
    let (u, v) = on_face(at);
    let (du, dv) = (u.min(15 - u), v.min(15 - v));
    let step = du.min(dv);
    let lit = if du < dv { u < 8 } else { v < 8 };
    let k = 0.12 + step as f32 * 0.1 + if lit { 0.16 } else { 0.0 };
    let c = if step == 7 { GLINT } else { mix(DEEP, BRIGHT, k) };
    speckle(if du == dv && step < 7 { mix(c, GLINT, 0.3) } else { c }, at, 0.05)
}

/// The slab: dark stone, a glowing seam let into its top and sides.
fn slab(at: &At) -> Rgba {
    let [x, y, z] = at.cell;
    let edge = match at.on {
        TOP | BOTTOM => x.min(23 - x).min(z).min(23 - z),
        _ => -1,
    };
    let rough = at.cloud(3.0, 0x57B);
    let stone = mix(STONE, [34, 30, 42], rough);
    let c = match edge {
        0 => mix(stone, [140, 130, 156], 0.35),
        5 => mix(SEAM, stone, rough * 0.5),
        -1 if y == 0 => mix(stone, [140, 130, 156], 0.35),
        -1 if y == 3 && (x + z).rem_euclid(6) > 1 => mix(SEAM, stone, 0.3 + rough * 0.5),
        -1 if y == 7 => mix(stone, [16, 14, 22], 0.5),
        _ => stone,
    };
    speckle(c, at, 0.08)
}

/// Strands of light winding down the beam, the sheet's top meeting its
/// bottom and its sides each other, with sparks between them.
fn beam(img: &mut Image) {
    for y in 0..256 {
        let t = y as f32 / 256.0 * TAU;
        for (i, (turns, sway, bend)) in [(2.0f32, 3.1f32, 5.0f32), (-1.0, 4.3, 3.0), (3.0, 1.9, 7.0)].iter().enumerate()
        {
            let phase = i as f32 * 5.4;
            let x = phase + turns * t * 16.0 / TAU + sway * (bend * t + phase).sin();
            let x = (x.floor() as i32).rem_euclid(16);
            let k = 0.5 + 0.5 * (t * 9.0 + phase).sin();
            img.set(x, y, shade(mix([196, 150, 236], [255, 246, 255], k), 1.0));
        }
        for x in 0..16 {
            if img.get(x, y)[3] == 0 && hash(x, y, 0xBEA) > 0.985 {
                img.set(x, y, shade([232, 206, 255], 1.0));
            }
        }
    }
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::END_CRYSTAL_BEAM {
        return beam(img);
    }
    paint_bones(img, BONES, |at| match at.bone {
        GLASS | INNER => glass(at),
        CORE => Some(core(at)),
        _ => Some(slab(at)),
    });
}
