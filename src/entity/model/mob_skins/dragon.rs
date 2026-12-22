//! v1.14 Track 11: the Ender Dragon on Java 26.4.1's `EnderDragonModel`
//! (256 × 256): its body with wings and legs, and the head, five neck and
//! twelve tail segments that trail its flight; `dragon_eyes` at full
//! brightness; and its death, dissolving behind `dragon_exploding` under
//! rays of light. The model has 36 parts, more than a [`Rig`] holds, so it
//! is two rigs hung from the same root.

use std::f32::consts::PI;

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex, jtexg};
use super::*;

const ZERO: [f32; 3] = [0.0; 3];

// ---------------------------------------------------------------- torso

static D_BODY: &[Cuboid] = &[
    jtex([-12.0, -16.0, -16.0], [24.0, 24.0, 64.0], [0, 0]),
    jtex([-1.0, -22.0, -10.0], [2.0, 6.0, 12.0], [220, 53]),
    jtex([-1.0, -22.0, 10.0], [2.0, 6.0, 12.0], [220, 53]),
    jtex([-1.0, -22.0, 30.0], [2.0, 6.0, 12.0], [220, 53]),
];
static D_LEFT_WING: &[Cuboid] = &[
    jtex([0.0, -4.0, -4.0], [56.0, 8.0, 8.0], [112, 88]).mirrored(),
    jtex([0.0, 0.0, 2.0], [56.0, 0.0, 56.0], [-56, 88]).mirrored(),
];
static D_LEFT_TIP: &[Cuboid] = &[
    jtex([0.0, -2.0, -2.0], [56.0, 4.0, 4.0], [112, 136]).mirrored(),
    jtex([0.0, 0.0, 2.0], [56.0, 0.0, 56.0], [-56, 144]).mirrored(),
];
static D_RIGHT_WING: &[Cuboid] =
    &[jtex([-56.0, -4.0, -4.0], [56.0, 8.0, 8.0], [112, 88]), jtex([-56.0, 0.0, 2.0], [56.0, 0.0, 56.0], [-56, 88])];
static D_RIGHT_TIP: &[Cuboid] =
    &[jtex([-56.0, -2.0, -2.0], [56.0, 4.0, 4.0], [112, 136]), jtex([-56.0, 0.0, 2.0], [56.0, 0.0, 56.0], [-56, 144])];
static D_FRONT_LEG: &[Cuboid] = &[jtex([-4.0, -4.0, -4.0], [8.0, 24.0, 8.0], [112, 104])];
static D_FRONT_TIP: &[Cuboid] = &[jtex([-3.0, -1.0, -3.0], [6.0, 24.0, 6.0], [226, 138])];
static D_FRONT_FOOT: &[Cuboid] = &[jtex([-4.0, 0.0, -12.0], [8.0, 4.0, 16.0], [144, 104])];
static D_HIND_LEG: &[Cuboid] = &[jtex([-8.0, -4.0, -8.0], [16.0, 32.0, 16.0], [0, 0])];
static D_HIND_TIP: &[Cuboid] = &[jtex([-6.0, -2.0, 0.0], [12.0, 32.0, 12.0], [196, 0])];
static D_HIND_FOOT: &[Cuboid] = &[jtex([-9.0, 0.0, -20.0], [18.0, 6.0, 24.0], [112, 0])];

const BODY: usize = 0;
const LEFT_WING: usize = 1;
const RIGHT_WING: usize = 3;
/// The left legs' first bone (front leg, tip and foot, then the hind's),
/// and the right's six later.
const LEGS: usize = 5;

static TORSO: &[Bone] = &[
    bone(D_BODY, ROOT, [0.0, 20.0, 8.0], ZERO),
    bone(D_LEFT_WING, 0, [12.0, -15.0, -6.0], ZERO),
    bone(D_LEFT_TIP, 1, [56.0, 0.0, 0.0], ZERO),
    bone(D_RIGHT_WING, 0, [-12.0, -15.0, -6.0], ZERO),
    bone(D_RIGHT_TIP, 3, [-56.0, 0.0, 0.0], ZERO),
    bone(D_FRONT_LEG, 0, [12.0, 0.0, -6.0], [1.3, 0.0, 0.0]),
    bone(D_FRONT_TIP, 5, [0.0, 20.0, -1.0], [-0.5, 0.0, 0.0]),
    bone(D_FRONT_FOOT, 6, [0.0, 23.0, 0.0], [0.75, 0.0, 0.0]),
    bone(D_HIND_LEG, 0, [16.0, -4.0, 34.0], [1.0, 0.0, 0.0]),
    bone(D_HIND_TIP, 8, [0.0, 32.0, -4.0], [0.5, 0.0, 0.0]),
    bone(D_HIND_FOOT, 9, [0.0, 31.0, 4.0], [0.75, 0.0, 0.0]),
    bone(D_FRONT_LEG, 0, [-12.0, 0.0, -6.0], [1.3, 0.0, 0.0]),
    bone(D_FRONT_TIP, 11, [0.0, 20.0, -1.0], [-0.5, 0.0, 0.0]),
    bone(D_FRONT_FOOT, 12, [0.0, 23.0, 0.0], [0.75, 0.0, 0.0]),
    bone(D_HIND_LEG, 0, [-16.0, -4.0, 34.0], [1.0, 0.0, 0.0]),
    bone(D_HIND_TIP, 14, [0.0, 32.0, -4.0], [0.5, 0.0, 0.0]),
    bone(D_HIND_FOOT, 15, [0.0, 31.0, 4.0], [0.75, 0.0, 0.0]),
];

// ---------------------------------------------------------------- spine

static D_HEAD: &[Cuboid] = &[
    jtex([-6.0, -1.0, -24.0], [12.0, 5.0, 16.0], [176, 44]),
    jtex([-8.0, -8.0, -10.0], [16.0; 3], [112, 30]),
    jtex([-5.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0, 0]).mirrored(),
    jtex([-5.0, -3.0, -22.0], [2.0, 2.0, 4.0], [112, 0]).mirrored(),
    jtex([3.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0, 0]).mirrored(),
    jtex([3.0, -3.0, -22.0], [2.0, 2.0, 4.0], [112, 0]).mirrored(),
];
static D_JAW: &[Cuboid] = &[jtex([-6.0, 0.0, -16.0], [12.0, 4.0, 16.0], [176, 65])];
/// The model again with `dragon_eyes`, which is clear but on the head and
/// jaw; a hair larger so the two don't fight.
static D_EYES: &[Cuboid] = &[
    jtexg([-6.0, -1.0, -24.0], [12.0, 5.0, 16.0], 0.04, [176, 44]),
    jtexg([-8.0, -8.0, -10.0], [16.0; 3], 0.04, [112, 30]),
];
static D_JAW_EYES: &[Cuboid] = &[jtexg([-6.0, 0.0, -16.0], [12.0, 4.0, 16.0], 0.04, [176, 65])];
static D_SPINE: &[Cuboid] =
    &[jtex([-5.0; 3], [10.0; 3], [192, 104]), jtex([-1.0, -9.0, -3.0], [2.0, 4.0, 6.0], [48, 0])];

const HEAD: usize = 0;
const JAW: usize = 1;
const NECK: usize = 4;
const TAIL: usize = 9;
const NECKS: usize = 5;
const TAILS: usize = 12;

const fn neck(i: usize) -> Bone {
    bone(D_SPINE, ROOT, [0.0, 20.0, -12.0 - i as f32 * 10.0], ZERO)
}
const fn tail(i: usize) -> Bone {
    bone(D_SPINE, ROOT, [0.0, 10.0, 60.0 + i as f32 * 10.0], ZERO)
}
static SPINE: &[Bone] = &[
    bone(D_HEAD, ROOT, [0.0, 20.0, -62.0], ZERO),
    bone(D_JAW, HEAD as u8, [0.0, 4.0, -8.0], ZERO),
    bone(D_EYES, HEAD as u8, ZERO, ZERO),
    bone(D_JAW_EYES, JAW as u8, ZERO, ZERO),
    neck(0),
    neck(1),
    neck(2),
    neck(3),
    neck(4),
    tail(0),
    tail(1),
    tail(2),
    tail(3),
    tail(4),
    tail(5),
    tail(6),
    tail(7),
    tail(8),
    tail(9),
    tail(10),
    tail(11),
];

// ---------------------------------------------------------------- pose

/// The samples of `DragonFlightHistory` the model reads.
pub(in crate::entity) const HISTORY: usize = 24;

/// What the dragon's model is posed by (`EnderDragonRenderState`).
pub(in crate::entity) struct Flight {
    /// `flapTime`, in turns.
    pub flap: f32,
    /// `getHistoricalPos`: its yaw (degrees) and height each tick back,
    /// the partial tick taken.
    pub history: [(f32, f64); HISTORY],
    /// `isLandingOrTakingOff`, with the square of its distance from the
    /// podium's top.
    pub landing: Option<f32>,
    pub sitting: bool,
    pub hurt: bool,
    /// `deathTime / 200`: how far its death has gone, once it has begun.
    pub death: Option<f32>,
}

fn wrap(degrees: f32) -> f32 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

impl Flight {
    /// `getHeadPartYOffset`.
    fn head_y(&self, part: usize, from: (f32, f64), at: (f32, f64)) -> f32 {
        match self.landing {
            Some(egg) => part as f32 / (egg / 4.0).max(1.0),
            None if self.sitting => part as f32,
            None if part == 6 => 0.0,
            None => (at.1 - from.1) as f32,
        }
    }

    /// `EnderDragonModel.setupAnim`.
    fn rigs(&self) -> [Rig; 2] {
        let h = &self.history;
        let flap = self.flap * TAU;
        let mut torso = Rig::new(TORSO);
        let mut spine = Rig::new(SPINE);
        let bounce = (flap - 1.0).sin() + 1.0;
        let bounce = (bounce * bounce + bounce * 2.0) * 0.05;
        for r in [&mut torso, &mut spine] {
            r.at[MODEL_ROOT] = [0.0, (bounce - 2.0) * 16.0, -48.0];
            r.rot[MODEL_ROOT] = [(bounce * 2.0).to_radians(), 0.0, 0.0];
        }
        spine.x_rot(JAW, (flap.sin() + 1.0) * 0.2);
        let turn = wrap(h[5].0 - h[10].0);
        let heading = wrap(h[5].0 + turn / 2.0);

        // Each segment starts where the last one ends, ten pixels on.
        let along = |at: &mut [f32; 3], [x, y, _]: [f32; 3]| {
            at[0] -= y.sin() * x.cos() * 10.0;
            at[1] += x.sin() * 10.0;
            at[2] -= y.cos() * x.cos() * 10.0;
        };
        let start = h[6];
        let mut at = SPINE[NECK].at;
        for i in 0..NECKS {
            let p = h[5 - i];
            let rot = [
                (i as f32 * 0.45 + flap).cos() * 0.15 + (self.head_y(i, start, p) * 7.5).to_radians(),
                (wrap(p.0 - start.0) * 1.5).to_radians(),
                -(wrap(p.0 - heading) * 1.5).to_radians(),
            ];
            (spine.at[NECK + i], spine.rot[NECK + i]) = (at, rot);
            along(&mut at, rot);
        }
        spine.at[HEAD] = at;
        spine.rot[HEAD] = [
            (wrap(self.head_y(6, start, h[0])) * 7.5).to_radians(),
            wrap(h[0].0 - start.0).to_radians(),
            -wrap(h[0].0 - heading).to_radians(),
        ];

        torso.z_rot(BODY, -(turn * 1.5).to_radians());
        let wing = [0.125 - flap.cos() * 0.2, -0.25, -(flap.sin() + 0.125) * 0.8];
        let tip = ((flap + 2.0).sin() + 0.5) * 0.75;
        torso.rot[LEFT_WING] = wing;
        torso.rot[RIGHT_WING] = [wing[0], -wing[1], -wing[2]];
        torso.z_rot(LEFT_WING + 1, tip);
        torso.z_rot(RIGHT_WING + 1, -tip);
        let b = bounce * 0.1;
        for side in [LEGS, LEGS + 6] {
            for (i, x) in [1.3 + b, -0.5 - b, 0.75 + b, 1.0 + b, 0.5 + b, 0.75 + b].into_iter().enumerate() {
                torso.x_rot(side + i, x);
            }
        }

        let start = h[11];
        let mut at = SPINE[TAIL].at;
        let mut sway = 0.0;
        for i in 0..TAILS {
            let p = h[12 + i];
            sway += (i as f32 * 0.45 + flap).sin() * 0.05;
            let rot = [
                sway + ((p.1 - start.1) as f32 * 7.5).to_radians(),
                (wrap(p.0 - start.0) * 1.5 + 180.0).to_radians(),
                (wrap(p.0 - heading) * 1.5).to_radians(),
            ];
            (spine.at[TAIL + i], spine.rot[TAIL + i]) = (at, rot);
            along(&mut at, rot);
        }
        [torso, spine]
    }

    /// `EnderDragonRenderer.submit`'s placement: the whole model turned to
    /// the heading of seven ticks ago, tipped by how it climbs, a block
    /// back.
    fn body(&self) -> Quat {
        let h = &self.history;
        let climb = ((h[5].1 - h[10].1) as f32 * 10.0).to_radians();
        Quat::from_rotation_y(PI - h[7].0.to_radians()) * Quat::from_rotation_x(-climb)
    }
}

/// Draws the dragon at `rel` (camera-relative), lit by `light` and `torch`.
pub(in crate::entity) fn build_dragon(out: &mut EntityMesh, f: &Flight, rel: Vec3, (light, torch): (u8, u8)) {
    let body = f.body();
    let back = Vec3::new(0.0, 0.0, -16.0);
    let overlay = if f.hurt && f.death.is_none() { 255 } else { 0 };
    for rig in f.rigs() {
        for p in rig.parts().iter() {
            let rot = body * p.rot;
            let frame = BoxFrame::new(&|v: Vec3| rel + body * (back + p.pivot + p.rot * v) / 16.0, rot);
            let eyes = std::ptr::eq(p.boxes, D_EYES) || std::ptr::eq(p.boxes, D_JAW_EYES);
            let light = if eyes { [light, 0, 0, 255] } else { [light, 0, overlay, 0] };
            for c in p.boxes {
                let tex = c.tex.as_ref().expect("a textured box");
                let mut b = skins::instance(
                    c,
                    tex,
                    (skins::Skin::one(if eyes { skins::DRAGON_EYES } else { skins::DRAGON }), None),
                    &frame,
                    (light, torch),
                    ([0.0; 3], 0.0),
                );
                if let Some(death) = f.death.filter(|_| !eyes) {
                    b.dissolve(skins::DRAGON_EXPLODING, 1.0 - death);
                }
                skins::emit(out, b);
            }
        }
    }
    if let Some(death) = f.death {
        // `translate(0, -1, -2)` in the model's space.
        rays(out, death, &|v| {
            let v = v + Vec3::new(0.0, -1.0, -2.0);
            rel + body * (back / 16.0 + Vec3::new(0.0, 1.501, 0.0) + Vec3::new(v.x, -v.y, -v.z))
        });
    }
}

/// Java's `LegacyRandomSource`, for the rays' own seed.
struct Legacy(u64);
impl Legacy {
    fn new(seed: u64) -> Self {
        Self((seed ^ 0x5_DEEC_E66D) & ((1 << 48) - 1))
    }
    fn next_f32(&mut self) -> f32 {
        self.0 = (self.0.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> 24) as f32 * 5.960_464_5e-8
    }
}

/// `EnderDragonRenderer.submitRays`: ever more rays from a random source
/// seeded 432, each turned on from the last, white at the middle and fading
/// into magenta; longer, wider and dimmer in the last fifth.
fn rays(out: &mut EntityMesh, death: f32, place: &dyn Fn(Vec3) -> Vec3) {
    let over = ((death - 0.8) / 0.2).clamp(0.0, 1.0);
    let inner = [255, 255, 255, ((1.0 - over) * 255.0).round() as u8];
    let outer = [255, 0, 255, 0];
    let mut random = Legacy::new(432);
    let mut turn = Quat::IDENTITY;
    let count = ((death + death * death) / 2.0 * 60.0) as i32;
    let half_sqrt_3 = 3f32.sqrt() / 2.0;
    for _ in 0..count {
        let mut angle = || random.next_f32() * TAU;
        let [a, b, c, d, e, f] = std::array::from_fn(|_| angle());
        // JOML's `rotationXYZ(..).rotateXYZ(..)`.
        let xyz =
            |x: f32, y: f32, z: f32| Quat::from_rotation_x(x) * Quat::from_rotation_y(y) * Quat::from_rotation_z(z);
        turn = (turn * xyz(a, b, c) * xyz(d, e, f + death * PI / 2.0)).normalize();
        let length = random.next_f32() * 20.0 + 5.0 + over * 10.0;
        let width = random.next_f32() * 2.0 + 1.0 + over * 2.0;
        let at = |v: Vec3| place(turn * v);
        let tip = at(Vec3::ZERO);
        let [left, right, bottom] = [
            at(Vec3::new(-half_sqrt_3 * width, length, -0.5 * width)),
            at(Vec3::new(half_sqrt_3 * width, length, -0.5 * width)),
            at(Vec3::new(0.0, length, width)),
        ];
        for (p, q) in [(left, right), (right, bottom), (bottom, left)] {
            skins::blended::ray(out, [(tip, inner), (p, outer), (q, outer)]);
        }
    }
}

// ---------------------------------------------------------------- art

const SCALE: Rgb = [37, 33, 44];
const SCALE_DARK: Rgb = [20, 17, 26];
const SCALE_LIGHT: Rgb = [66, 60, 76];
const PLATE: Rgb = [128, 122, 136];
const PLATE_DARK: Rgb = [84, 78, 92];
const HIDE: Rgb = [54, 47, 64];
const HIDE_DARK: Rgb = [36, 31, 46];
const FINGER: Rgb = [92, 85, 104];
const CLAW: Rgb = [168, 160, 150];
const FANG: Rgb = [198, 192, 180];
const GUM: Rgb = [70, 26, 66];
const EYE: Rgb = [204, 60, 250];
const EYE_CORE: Rgb = [255, 190, 255];

/// Overlapping scales four texels wide, `u` across and `v` along the way
/// they lie.
fn scales(u: i32, v: i32) -> Rgb {
    let row = v.div_euclid(4);
    let (x, y) = ((u + (row & 1) * 2).rem_euclid(4), v.rem_euclid(4));
    let own = hash(u.wrapping_add((row & 1) * 2).div_euclid(4), row, 0xD5A);
    let c = match (x, y) {
        (_, 3) if x == 0 || x == 3 => SCALE_DARK,
        (1 | 2, 3) => mix(SCALE, SCALE_DARK, 0.4),
        (1 | 2, 1) => SCALE_LIGHT,
        (0, _) => mix(SCALE, SCALE_DARK, 0.6),
        _ => SCALE,
    };
    mix(c, if own > 0.5 { SCALE_LIGHT } else { SCALE_DARK }, (own - 0.5).abs() * 0.5)
}

/// A texel's bounds on its face: column, row and the face's size.
fn place(c: &Cuboid, at: &At) -> (skins::Face, i32, i32, i32, i32) {
    let (face, x, y) = net_face(c, at.texel);
    let [.., w, h] = skins::rect(face, &c.tex.expect("a textured box")).map(|v| v as i32);
    (face, x, y, w, h)
}

/// The skin stretched from a wing's joint back over its fingers: `out`
/// texels along the bone from the joint and `down` behind it. Its edge
/// hangs in scallops between the finger ends.
fn membrane(fingers: &[(f32, f32)], out: f32, down: f32) -> Option<Rgb> {
    let (angle, r) = (out.atan2(down), out.hypot(down));
    let i = fingers.windows(2).position(|w| (w[0].0..=w[1].0).contains(&angle))?;
    let [(a0, r0), (a1, r1)] = [fingers[i], fingers[i + 1]];
    let s = (angle - a0) / (a1 - a0);
    let reach = (r0 + (r1 - r0) * s) * (1.0 - 0.2 * (s * PI).sin());
    if r > reach {
        return None;
    }
    let near = ((angle - a0).abs() * r).min((a1 - angle).abs() * r);
    if near < 1.1 {
        return Some(FINGER);
    }
    let vein = ((r * 0.35).sin() * 0.5 + 0.5) * 0.35;
    Some(mix(HIDE, HIDE_DARK, vein + (r / reach - 0.8).max(0.0) * 2.0))
}

/// The inner wing's fingers from its outer joint, by angle from straight
/// back toward the body, and the outer wing's toward its point.
const INNER: &[(f32, f32)] = &[(0.0, 54.0), (0.42, 50.0), (0.86, 56.0), (1.2, 57.0), (1.6, 57.0)];
const OUTER: &[(f32, f32)] = &[(0.0, 54.0), (0.5, 53.0), (0.98, 55.0), (1.34, 56.0), (1.6, 57.0)];

fn torso_texel(at: &At) -> Option<Rgba> {
    use skins::Face;
    let c = &TORSO[at.bone].boxes[at.cube];
    let (face, x, y, w, h) = place(c, at);
    let limb_end = |c: Rgb| (y >= h - 2 && !matches!(face, Face::Down | Face::Up)).then_some(c);
    let color = match (at.bone, at.cube) {
        (BODY, 0) => match face {
            // A paler ridge down the back, plates across the belly.
            Face::Down if (10..=13).contains(&x) => mix(scales(x, y), PLATE_DARK, 0.45),
            Face::Up => {
                if y % 6 == 5 {
                    SCALE_DARK
                } else {
                    mix(HIDE, SCALE, if (6..18).contains(&x) { 0.0 } else { 0.7 })
                }
            }
            Face::West | Face::East => scales(y, x),
            _ => scales(x, y),
        },
        // The plates along the spine: pale at the edge.
        (BODY, _) => {
            if matches!(face, Face::Down) || y == 0 {
                PLATE
            } else {
                mix(PLATE, PLATE_DARK, y as f32 / h as f32)
            }
        }
        (LEFT_WING..=4, cube) => {
            let outer = at.bone == LEFT_WING + 1 || at.bone == RIGHT_WING + 1;
            // `x` runs from the wing's far end in to the body on both sides
            // (the left's net is mirrored).
            if cube == 1 {
                if face != Face::Down {
                    return None;
                }
                // Its rows run from the back edge up to the bone.
                let down = (h - y) as f32 - 0.5;
                let out = if outer { 55.5 - x as f32 } else { x as f32 + 0.5 };
                membrane(if outer { OUTER } else { INNER }, out, down)?
            } else if matches!(face, Face::West | Face::East) {
                PLATE_DARK
            } else {
                // The arm bone: ringed scales, knuckled at the joint.
                let joint = if outer { w - 1 - x } else { x };
                if joint < 4 { mix(PLATE_DARK, SCALE_LIGHT, 0.5) } else { scales(y, x) }
            }
        }
        (bone, _) => match (bone - LEGS) % 6 {
            2 | 5 => {
                // Feet: scaled above, with three pale claws at the front.
                if face == Face::North || matches!(face, Face::Down) && y >= h - 4 {
                    let toe = x * 6 / w;
                    if toe % 2 == 0 { CLAW } else { SCALE_DARK }
                } else if face == Face::Up {
                    HIDE_DARK
                } else {
                    scales(x, y)
                }
            }
            _ => limb_end(SCALE_DARK).unwrap_or_else(|| scales(x, y)),
        },
    };
    Some(speckle(color, at, 0.07))
}

/// The slit eyes on the head's front, wide and slanted under the brow.
fn eye(x: i32, y: i32) -> bool {
    let inset = x.min(15 - x);
    y == 5 && (1..=3).contains(&inset) || y == 6 && (1..=5).contains(&inset) || y == 7 && (2..=5).contains(&inset)
}

fn spine_texel(at: &At) -> Option<Rgba> {
    use skins::Face;
    if at.bone == HEAD + 2 || at.bone == JAW + 2 {
        return None;
    }
    let c = &SPINE[at.bone].boxes[at.cube];
    let (face, x, y, w, h) = place(c, at);
    let side = matches!(face, Face::West | Face::North | Face::East | Face::South);
    let color = match (at.bone, at.cube) {
        (HEAD, 0) => {
            // The snout, fanged along its lower edge.
            if side && y == h - 1 {
                if x % 3 == 1 { FANG } else { SCALE_DARK }
            } else if face == Face::Up {
                GUM
            } else if side && y == 0 {
                SCALE_LIGHT
            } else {
                scales(x, y)
            }
        }
        (HEAD, 1) => {
            if face == Face::North && eye(x, y) {
                mix(EYE, SCALE_DARK, 0.5)
            } else if face == Face::North
                && (y == 4 && (1..=14).contains(&x) && !(6..=9).contains(&x) || y == 5 && x.min(15 - x) == 4)
            {
                // Heavy brows.
                PLATE_DARK
            } else if matches!(face, Face::West | Face::East) && y <= 1 {
                SCALE_LIGHT
            } else {
                scales(x, y)
            }
        }
        // Horns and nostrils.
        (HEAD, 2 | 4) => {
            if y == 0 && side || face == Face::Down {
                PLATE
            } else {
                PLATE_DARK
            }
        }
        (HEAD, _) => {
            if face == Face::North {
                SCALE_DARK
            } else {
                SCALE_LIGHT
            }
        }
        (JAW, _) => {
            if side && y == 0 {
                if x % 3 == 0 { FANG } else { SCALE_DARK }
            } else if face == Face::Down {
                GUM
            } else if face == Face::Up {
                if y % 5 == 4 { SCALE_DARK } else { HIDE }
            } else {
                scales(x, y)
            }
        }
        // One neck or tail segment and its fin.
        (_, 0) => {
            if side && (x == 0 || x == w - 1) || !side && (y == 0 || y == h - 1) {
                SCALE_DARK
            } else if face == Face::Up {
                HIDE
            } else {
                scales(x, y)
            }
        }
        _ => {
            if face == Face::Down || y == 0 {
                PLATE
            } else {
                PLATE_DARK
            }
        }
    };
    Some(speckle(color, at, 0.07))
}

/// `dragon_eyes`: the eyes, and a glow in the throat behind the tongue.
fn eyes_texel(at: &At) -> Option<Rgba> {
    use skins::Face;
    let c = &SPINE[at.bone].boxes[at.cube];
    if at.bone != HEAD + 2 && at.bone != JAW + 2 {
        return None;
    }
    let (face, x, y, _, _) = place(c, at);
    if at.bone == HEAD + 2 && at.cube == 1 {
        let inset = x.min(15 - x);
        return (face == Face::North && eye(x, y))
            .then(|| shade(if inset == 3 && y >= 6 { EYE_CORE } else { EYE }, 1.0));
    }
    // Mouth: the snout's underside and the jaw's top, deep in.
    let throat = if at.bone == JAW + 2 { face == Face::Down } else { face == Face::Up };
    if !throat || !(4..=7).contains(&x) || at.depth() < 9 {
        return None;
    }
    Some(speckle(mix([120, 30, 150], EYE, at.noise(0xE1E)), at, 0.1))
}

/// `dragon_exploding`: the order its texels go in, patches first at their
/// middles, as alpha (the colour shows nowhere).
fn paint_exploding(img: &mut Image) {
    let smooth = |x: f32, y: f32, cell: f32, seed: u32| {
        let (gx, gy) = (x / cell, y / cell);
        let (x0, y0) = (gx.floor(), gy.floor());
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (sx, sy) = (ease(gx - x0), ease(gy - y0));
        let h = |dx: f32, dy: f32| hash((x0 + dx) as i32, (y0 + dy) as i32, seed);
        let top = h(0.0, 0.0) + (h(1.0, 0.0) - h(0.0, 0.0)) * sx;
        let low = h(0.0, 1.0) + (h(1.0, 1.0) - h(0.0, 1.0)) * sx;
        top + (low - top) * sy
    };
    for y in 0..256 {
        for x in 0..256 {
            let (fx, fy) = (x as f32, y as f32);
            let v = smooth(fx, fy, 9.0, 0xE0) * 0.5 + smooth(fx, fy, 4.0, 0xE1) * 0.3 + hash(x, y, 0xE2) * 0.2;
            // Spread over the whole range, so it goes steadily.
            let v = ((v - 0.2) / 0.6).clamp(0.004, 1.0);
            img.set(x, y, [190, 170, 200, (v * 255.0) as u8]);
        }
    }
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::DRAGON => {
            paint_bones(img, TORSO, torso_texel);
            paint_bones(img, SPINE, spine_texel);
        }
        skins::DRAGON_EYES => paint_bones(img, SPINE, eyes_texel),
        _ => paint_exploding(img),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;

    fn level() -> Flight {
        Flight { flap: 0.0, history: [(0.0, 80.0); HISTORY], landing: None, sitting: false, hurt: false, death: None }
    }

    /// `EnderDragonModel.createBodyLayer`'s numbers, box by box.
    #[test]
    fn the_dragon_is_java_s_textured_model() {
        let wing =
            |x: f32| [([x, -4.0, -4.0], [56.0, 8.0, 8.0], [112, 88]), ([x, 0.0, 2.0], [56.0, 0.0, 56.0], [-56, 88])];
        let tip =
            |x: f32| [([x, -2.0, -2.0], [56.0, 4.0, 4.0], [112, 136]), ([x, 0.0, 2.0], [56.0, 0.0, 56.0], [-56, 144])];
        let legs = [
            ([-4.0, -4.0, -4.0], [8.0, 24.0, 8.0], [112, 104]),
            ([-3.0, -1.0, -3.0], [6.0, 24.0, 6.0], [226, 138]),
            ([-4.0, 0.0, -12.0], [8.0, 4.0, 16.0], [144, 104]),
            ([-8.0, -4.0, -8.0], [16.0, 32.0, 16.0], [0, 0]),
            ([-6.0, -2.0, 0.0], [12.0, 32.0, 12.0], [196, 0]),
            ([-9.0, 0.0, -20.0], [18.0, 6.0, 24.0], [112, 0]),
        ];
        let mut java = vec![([-12.0, -16.0, -16.0], [24.0, 24.0, 64.0], [0, 0])];
        java.extend([-10.0, 10.0, 30.0].map(|z| ([-1.0, -22.0, z], [2.0, 6.0, 12.0], [220, 53])));
        java.extend([wing(0.0), tip(0.0), wing(-56.0), tip(-56.0)].concat());
        java.extend([legs, legs].concat());
        assert_nets(TORSO, &java);
        let (lip, crown) =
            (([-6.0, -1.0, -24.0], [12.0, 5.0, 16.0], [176, 44]), ([-8.0, -8.0, -10.0], [16.0; 3], [112, 30]));
        let jaw = ([-6.0, 0.0, -16.0], [12.0, 4.0, 16.0], [176, 65]);
        let mut java = vec![
            lip,
            crown,
            ([-5.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0, 0]),
            ([-5.0, -3.0, -22.0], [2.0, 2.0, 4.0], [112, 0]),
            ([3.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0, 0]),
            ([3.0, -3.0, -22.0], [2.0, 2.0, 4.0], [112, 0]),
            jaw,
            lip,
            crown,
            jaw,
        ];
        java.extend(
            [[([-5.0; 3], [10.0; 3], [192, 104]), ([-1.0, -9.0, -3.0], [2.0, 4.0, 6.0], [48, 0])]; 17].concat(),
        );
        assert_nets(SPINE, &java);
        for c in D_LEFT_WING.iter().chain(D_LEFT_TIP).chain(&D_HEAD[2..]) {
            assert!(c.tex.unwrap().mirror);
        }
        for c in D_RIGHT_WING.iter().chain(D_RIGHT_TIP).chain(&D_HEAD[..2]) {
            assert!(!c.tex.unwrap().mirror);
        }
    }

    /// In level flight the chain runs straight: the necks reach forward
    /// from the chest to the head, the tail back, each ten pixels on; the
    /// wings beat as mirror images.
    #[test]
    fn it_flies_with_its_neck_ahead_and_its_tail_behind() {
        let f = level();
        let [torso, spine] = f.rigs().map(|r| r.parts());
        assert_eq!((torso.len(), spine.len()), (17, 21));
        let gap = |a: usize, b: usize| (spine[a].pivot - spine[b].pivot).length();
        for i in 0..4 {
            assert!((gap(NECK + i, NECK + i + 1) - 10.0).abs() < 1e-3);
        }
        assert!((gap(NECK + 4, HEAD) - 10.0).abs() < 1e-3);
        for i in 0..11 {
            assert!((gap(TAIL + i, TAIL + i + 1) - 10.0).abs() < 1e-3);
        }
        let z = |i: usize| spine[i].pivot.z;
        assert!(z(HEAD) > z(NECK) && z(NECK) > z(TAIL) && z(TAIL) > z(TAIL + 11), "{} {}", z(HEAD), z(TAIL + 11));
        let mirror = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
        for (l, r) in
            [(LEFT_WING, RIGHT_WING), (LEFT_WING + 1, RIGHT_WING + 1), (LEGS, LEGS + 6), (LEGS + 5, LEGS + 11)]
        {
            assert!((torso[l].pivot - mirror(torso[r].pivot)).length() < 1e-3, "{l}");
            assert!((torso[l].rot * Vec3::X - mirror(torso[r].rot * Vec3::NEG_X)).length() < 1e-4, "{l}");
        }
        // Yaw 0 faces north (-z): the dragon's own forward is Java's back.
        assert!((f.body() * Vec3::Z - Vec3::NEG_Z).length() < 1e-5);
    }

    /// Turning, its head leads the way the body follows; perched, its neck
    /// bends down in steps of 7.5 degrees.
    #[test]
    fn its_neck_and_tail_bend_with_its_flight() {
        let straight = level().rigs()[1].parts();
        let mut f = level();
        for (i, h) in f.history.iter_mut().enumerate() {
            h.0 = -3.0 * i as f32;
        }
        let turning = f.rigs()[1].parts();
        assert!((turning[HEAD].pivot.x - straight[HEAD].pivot.x).abs() > 5.0);
        assert!((turning[TAIL + 11].pivot.x - straight[TAIL + 11].pivot.x).abs() > 5.0);
        let mut f = level();
        f.sitting = true;
        let [_, rig] = f.rigs();
        for i in 0..NECKS {
            let x = rig.rot[NECK + i][0] - (i as f32 * 0.45).cos() * 0.15;
            assert!((x - (i as f32 * 7.5).to_radians()).abs() < 1e-5, "neck {i}");
        }
        assert!((rig.rot[HEAD][0] - 45f32.to_radians()).abs() < 1e-5);
        // 8 blocks off the podium a landing one bends a sixteenth as far.
        f.landing = Some(64.0);
        assert!((f.rigs()[1].rot[HEAD][0] - 45f32.to_radians() / 16.0).abs() < 1e-5);
    }

    /// Dying it dissolves: every box carries the mask and what is left, its
    /// eyes stay whole, and the rays multiply (`floor((t + t²) / 2 * 60)`).
    #[test]
    fn a_dying_dragon_dissolves_in_rays_of_light() {
        let draw = |f: &Flight| {
            let mut out = EntityMesh::default();
            build_dragon(&mut out, f, Vec3::new(0.0, 0.0, 30.0), (230, 0));
            out
        };
        let whole = draw(&Flight { hurt: true, ..level() });
        assert!(whole.translucent().is_empty());
        let mask = skins::Skin::one(skins::DRAGON_EXPLODING).origins()[0];
        assert!(whole.skinned().iter().all(|b| b.color[3] & skins::DISSOLVE == 0));
        assert_eq!(whole.skinned().iter().filter(|b| b.light[2] == 255).count(), 24 + 7 + 34, "all but its eyes");
        let dying = draw(&Flight { hurt: true, death: Some(0.5), ..level() });
        assert_eq!(dying.skinned().len(), whole.skinned().len());
        let (eyes, body): (Vec<&skins::SkinnedBox>, Vec<&skins::SkinnedBox>) =
            dying.skinned().iter().partition(|b| b.light[3] == 255);
        assert_eq!(eyes.len(), 3);
        assert!(eyes.iter().all(|b| b.color[3] & skins::DISSOLVE == 0));
        assert!(body.iter().all(|b| b.color[3] & skins::DISSOLVE != 0 && b.skins[3] == mask && b.color[0] == 128));
        assert!(body.iter().all(|b| b.light[2] == 0), "no red while it dies");
        // (0.5 + 0.25) / 2 * 60 = 22 rays of three triangles.
        assert_eq!(dying.translucent().len(), 22 * 9);
        let last = draw(&Flight { death: Some(1.0), ..level() });
        assert_eq!(last.translucent().len(), 60 * 9);
        assert!(last.translucent().iter().all(|v| v.color[3] == 0), "faded out");
    }

    #[test]
    fn its_wings_are_scalloped_and_its_eyes_alone_glow() {
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            for (bones, skip) in [(TORSO, 0), (SPINE, 2)] {
                for (i, b) in bones.iter().enumerate() {
                    if skip != 0 && (i == HEAD + 2 || i == JAW + 2) {
                        continue;
                    }
                    for c in b.boxes.iter().filter(|c| c.tex.unwrap().size[1] > 0.0) {
                        assert_eq!(opaque(skins::DRAGON, c, face), 1.0, "bone {i} {face:?}");
                    }
                }
            }
            let crown = opaque(skins::DRAGON_EYES, &D_HEAD[1], face);
            if face == Face::North { assert!((0.05..0.2).contains(&crown), "{crown}") } else { assert_eq!(crown, 0.0) }
        }
        for c in [&D_LEFT_WING[1], &D_LEFT_TIP[1]] {
            let k = opaque(skins::DRAGON, c, Face::Down);
            assert!((0.45..0.85).contains(&k), "{k}");
            assert_eq!(opaque(skins::DRAGON, c, Face::Up), 0.0, "one side holds the skin");
        }
        // The mask's alphas run the whole range, so it goes evenly.
        let img = &skins::textures()[usize::from(skins::DRAGON_EXPLODING)];
        for q in [0.25f32, 0.5, 0.75] {
            let below = img.px.iter().filter(|p| f32::from(p[3]) < q * 255.0).count() as f32 / img.px.len() as f32;
            assert!((below - q).abs() < 0.2, "{q}: {below}");
        }
    }
}
