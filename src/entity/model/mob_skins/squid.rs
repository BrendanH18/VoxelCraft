//! v1.14 Track 13: the squid and the glow squid on Java 26.4's `SquidModel`
//! (64 × 32) and their young (32 × 32): a mantle and eight tentacles in a
//! ring, which `SquidRenderer.setupRotations` turns about the middle.
//! [`super::super::water_mobs`] poses them.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

/// The first of the eight tentacles, on both models.
pub(in crate::entity::model) const TENTACLE_BONE: usize = 1;

static BODY: &[Cuboid] = &[jtexg([-6.0, -8.0, -6.0], [12.0, 16.0, 12.0], 0.02, [0, 0])];
static TENTACLE: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 18.0, 2.0], [48, 0])];
static BABY_BODY: &[Cuboid] = &[jtex([-4.0, -5.0, -4.0], [8.0, 10.0, 8.0], [0, 0])];
static BABY_TENTACLE: &[Cuboid] = &[jtex([-1.0, -0.5, -1.0], [2.0, 6.0, 2.0], [0, 18])];

/// The cosines of the tentacles' places round the ring, an eighth of a turn
/// apart (`Math.cos(i * Math.PI * 2.0 / 8)`); their sines are the same row
/// two places back.
const RING: [f32; 8] = {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    [1.0, H, 0.0, -H, -1.0, -H, 0.0, H]
};

/// Tentacle `i` of a ring `r` wide at height `y`, its front face inward.
const fn tentacle(boxes: &'static [Cuboid], i: usize, r: f32, y: f32) -> Bone {
    let turn = FRAC_PI_2 - i as f32 * PI / 4.0;
    bone(boxes, ROOT, [RING[i] * r, y, RING[(i + 6) % 8] * r], [0.0, turn, 0.0])
}

macro_rules! ring {
    ($name:ident, $body:expr, $at:expr, $tentacle:expr, $r:expr, $y:expr) => {
        pub(in crate::entity::model) static $name: &[Bone] = &[
            bone($body, ROOT, $at, ZERO),
            tentacle($tentacle, 0, $r, $y),
            tentacle($tentacle, 1, $r, $y),
            tentacle($tentacle, 2, $r, $y),
            tentacle($tentacle, 3, $r, $y),
            tentacle($tentacle, 4, $r, $y),
            tentacle($tentacle, 5, $r, $y),
            tentacle($tentacle, 6, $r, $y),
            tentacle($tentacle, 7, $r, $y),
        ];
    };
}
ring!(SQUID_BONES, BODY, [0.0, 8.0, 0.0], TENTACLE, 5.0, 15.0);
ring!(SQUID_BABY_BONES, BABY_BODY, [0.0, 13.0, 0.0], BABY_TENTACLE, 3.0, 18.5);

// ---------------------------------------------------------------------- art

/// One kind's colours.
struct Ink {
    dark: Rgb,
    skin: Rgb,
    pale: Rgb,
    sucker: Rgb,
    white: Rgb,
    pupil: Rgb,
    /// The glow squid's lit flecks.
    fleck: Option<Rgb>,
}

const SQUID: Ink = Ink {
    dark: [44, 62, 80],
    skin: [70, 94, 114],
    pale: [126, 148, 160],
    sucker: [176, 188, 190],
    white: [226, 232, 230],
    pupil: [16, 20, 28],
    fleck: None,
};
const GLOW: Ink = Ink {
    dark: [20, 82, 92],
    skin: [38, 128, 128],
    pale: [104, 206, 186],
    sucker: [168, 240, 214],
    white: [224, 255, 240],
    pupil: [10, 40, 48],
    fleck: Some([164, 255, 222]),
};

/// The mantle, dark at its tip and pale round its mouth, blotched and with
/// two big eyes low on its front; the tentacles carry suckers on the side
/// that faces in.
fn texel(at: &At, ink: &Ink, baby: bool) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    if at.bone >= TENTACLE_BONE {
        let long = at.size.y.max(1.0);
        let down = y as f32 / long;
        let c = if at.on == FRONT {
            if (x + y) % 2 == 0 { ink.sucker } else { ink.pale }
        } else if at.on == BOTTOM {
            ink.pale
        } else {
            mix(ink.skin, ink.dark, if (y / 2) % 3 == 0 { 0.6 } else { 0.35 * (1.0 - down) })
        };
        let c = if at.on != FRONT && down > 0.8 { mix(c, ink.pale, 0.5) } else { c };
        return Some(speckle(c, at, 0.06));
    }
    let [w, h] = if baby { [8, 10] } else { [12, 16] };
    let eye_top = if baby { 6 } else { 10 };
    let eye = if baby { 2 } else { 3 };
    if at.on == FRONT {
        let inset = x.min(w - 1 - x);
        let (dx, dy) = (inset - 1, y - eye_top);
        if (0..eye).contains(&dx) && (0..eye).contains(&dy) {
            // The pupils look in and a little down.
            let pupil = dx >= 1 && (baby || dy >= 1);
            return Some(speckle(if pupil { ink.pupil } else { ink.white }, at, 0.03));
        }
        if (-1..=eye).contains(&dx) && (-1..=eye).contains(&dy) {
            // A plain ring round them, off the blotches.
            return Some(speckle(mix(ink.skin, ink.pale, 0.2), at, 0.04));
        }
    }
    let middle = [x.min(w - 1 - x), z.min(w - 1 - z)];
    if at.on == BOTTOM {
        let ring = w / 2 - 1 - middle[0].min(middle[1]);
        let c = match ring {
            0 => [58, 40, 34],
            1 => ink.dark,
            _ => ink.pale,
        };
        return Some(speckle(c, at, 0.06));
    }
    let up = if at.on == TOP { 1.0 } else { 1.0 - (y as f32 + 0.5) / h as f32 };
    let blotch = at.cloud(3.2, 0x5B1D);
    if let Some(fleck) = ink.fleck
        && at.noise(0xF1EC) > 0.93
    {
        return Some(shade(fleck, 1.0));
    }
    let mut c = mix(ink.skin, ink.dark, 0.75 * (up - 0.35).max(0.0));
    if blotch > 0.56 {
        c = mix(c, ink.dark, 0.6);
    } else if blotch < 0.36 {
        c = mix(c, ink.pale, 0.35);
    }
    if at.on != TOP && y >= h - 2 {
        c = mix(c, ink.pale, if y == h - 1 { 0.75 } else { 0.4 });
    }
    Some(speckle(c, at, 0.05))
}

/// Paints one of the squids' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::SQUID => paint_bones(img, SQUID_BONES, |at| texel(at, &SQUID, false)),
        skins::GLOW_SQUID => paint_bones(img, SQUID_BONES, |at| texel(at, &GLOW, false)),
        skins::SQUID_BABY => paint_bones(img, SQUID_BABY_BONES, |at| texel(at, &SQUID, true)),
        _ => paint_bones(img, SQUID_BABY_BONES, |at| texel(at, &GLOW, true)),
    }
}
