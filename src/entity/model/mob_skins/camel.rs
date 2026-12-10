//! v1.10 Track 4: the camel and camel husk on Java 26.4's `AdultCamelModel`
//! (128 × 128), the camel's keyframes (`CamelAnimation`, sampled by
//! [`super::super::camel_anim`]) driving its textured parts, and
//! `CamelSaddleModel`'s saddle, bridle and reins (`camel_saddle` and
//! `camel_husk_saddle`). The calf keeps its own rig
//! (`baby_rigs::camel`, `BabyCamelModel`), now textured (`camel_baby`).
//!
//! `CamelRenderer.getTextureLocation` picks `camel` (`camel_baby` for a
//! calf); `CamelHuskRenderer` draws the adult model with `camel_husk`.
//! `SimpleEquipmentLayer` draws the saddle model (only its `saddle`,
//! `bridle` and `reins` boxes carry anything in Java's saddle textures:
//! the body's, head's and legs' nets are clear) when saddled, and
//! `CamelSaddleModel.setupAnim` shows the reins only while it is ridden
//! (`isVehicle`).

use super::super::camel_anim::{self as anim, Offsets};
use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex, jtexg};
use super::*;

// `AdultCamelModel.createBodyMesh`'s parts.
pub(in crate::entity::model) const BODY: usize = 0;
const HUMP: usize = 1;
const TAIL: usize = 2;
pub(in crate::entity::model) const HEAD: usize = 3;
const LEFT_EAR: usize = 4;
const RIGHT_EAR: usize = 5;
const LEFT_HIND_LEG: usize = 6;
const RIGHT_HIND_LEG: usize = 7;
const LEFT_FRONT_LEG: usize = 8;
const RIGHT_FRONT_LEG: usize = 9;
// `CamelSaddleModel`'s.
const SADDLE: usize = 10;
const REINS: usize = 11;
const BRIDLE: usize = 12;

static BODY_BOXES: &[Cuboid] = &[jtex([-7.5, -12.0, -23.5], [15.0, 12.0, 27.0], [0, 25])];
static HUMP_BOXES: &[Cuboid] = &[jtex([-4.5, -5.0, -5.5], [9.0, 5.0, 11.0], [74, 0])];
static TAIL_BOXES: &[Cuboid] = &[jtex([-1.5, 0.0, 0.0], [3.0, 14.0, 0.0], [122, 0])];
static HEAD_BOXES: &[Cuboid] = &[
    jtex([-3.5, -7.0, -15.0], [7.0, 8.0, 19.0], [60, 24]),
    jtex([-3.5, -21.0, -15.0], [7.0, 14.0, 7.0], [21, 0]),
    jtex([-2.5, -21.0, -21.0], [5.0, 5.0, 6.0], [50, 0]),
];
static LEFT_EAR_BOXES: &[Cuboid] = &[jtex([-0.5, 0.5, -1.0], [3.0, 1.0, 2.0], [45, 0])];
static RIGHT_EAR_BOXES: &[Cuboid] = &[jtex([-2.5, 0.5, -1.0], [3.0, 1.0, 2.0], [67, 0])];
const LEG: [f32; 3] = [-2.5, 2.0, -2.5];
const LEG_SIZE: [f32; 3] = [5.0, 21.0, 5.0];
static LEFT_HIND_BOXES: &[Cuboid] = &[jtex(LEG, LEG_SIZE, [58, 16])];
static RIGHT_HIND_BOXES: &[Cuboid] = &[jtex(LEG, LEG_SIZE, [94, 16])];
static LEFT_FRONT_BOXES: &[Cuboid] = &[jtex(LEG, LEG_SIZE, [0, 0])];
static RIGHT_FRONT_BOXES: &[Cuboid] = &[jtex(LEG, LEG_SIZE, [0, 26])];
/// `CamelSaddleModel`'s `saddle` (on the body; `CubeDeformation(0.05)`):
/// over the hump, the seat on it, and round the body.
static SADDLE_BOXES: &[Cuboid] = &[
    jtexg([-4.5, -17.0, -15.5], [9.0, 5.0, 11.0], 0.05, [74, 64]),
    jtexg([-3.5, -20.0, -15.5], [7.0, 3.0, 11.0], 0.05, [92, 114]),
    jtexg([-7.5, -12.0, -23.5], [15.0, 12.0, 27.0], 0.05, [0, 89]),
];
/// `reins` (on the head): two side planes and one behind the neck.
static REINS_BOXES: &[Cuboid] = &[
    jtex([3.51, -18.0, -17.0], [0.0, 7.0, 15.0], [98, 42]),
    jtex([-3.5, -18.0, -2.0], [7.0, 7.0, 0.0], [84, 57]),
    jtex([-3.51, -18.0, -17.0], [0.0, 7.0, 15.0], [98, 42]),
];
/// `bridle` (on the head): the head's three boxes grown 0.05 and the two
/// bit rings, the right one mirrored.
static BRIDLE_BOXES: &[Cuboid] = &[
    jtexg([-3.5, -7.0, -15.0], [7.0, 8.0, 19.0], 0.05, [60, 87]),
    jtexg([-3.5, -21.0, -15.0], [7.0, 14.0, 7.0], 0.05, [21, 64]),
    jtexg([-2.5, -21.0, -21.0], [5.0, 5.0, 6.0], 0.05, [50, 64]),
    jtex([2.5, -19.0, -18.0], [1.0, 2.0, 2.0], [74, 70]),
    jtex([-3.5, -19.0, -18.0], [1.0, 2.0, 2.0], [74, 70]).mirrored(),
];

pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(BODY_BOXES, ROOT, [0.0, 4.0, 9.5], [0.0; 3]),
    bone(HUMP_BOXES, BODY as u8, [0.0, -12.0, -10.0], [0.0; 3]),
    bone(TAIL_BOXES, BODY as u8, [0.0, -9.0, 3.5], [0.0; 3]),
    bone(HEAD_BOXES, BODY as u8, [0.0, -3.0, -19.5], [0.0; 3]),
    bone(LEFT_EAR_BOXES, HEAD as u8, [2.5, -21.0, -9.5], [0.0; 3]),
    bone(RIGHT_EAR_BOXES, HEAD as u8, [-2.5, -21.0, -9.5], [0.0; 3]),
    bone(LEFT_HIND_BOXES, ROOT, [4.9, 1.0, 9.5], [0.0; 3]),
    bone(RIGHT_HIND_BOXES, ROOT, [-4.9, 1.0, 9.5], [0.0; 3]),
    bone(LEFT_FRONT_BOXES, ROOT, [4.9, 1.0, -10.5], [0.0; 3]),
    bone(RIGHT_FRONT_BOXES, ROOT, [-4.9, 1.0, -10.5], [0.0; 3]),
    bone(SADDLE_BOXES, BODY as u8, [0.0; 3], [0.0; 3]),
    bone(REINS_BOXES, HEAD as u8, [0.0; 3], [0.0; 3]),
    bone(BRIDLE_BOXES, HEAD as u8, [0.0; 3], [0.0; 3]),
];

/// Each animated part of `CamelAnimation` and its bone.
const ANIMATED: [(anim::Bone, usize); 10] = [
    (anim::Bone::Root, MODEL_ROOT),
    (anim::Bone::Body, BODY),
    (anim::Bone::Head, HEAD),
    (anim::Bone::Tail, TAIL),
    (anim::Bone::LeftEar, LEFT_EAR),
    (anim::Bone::RightEar, RIGHT_EAR),
    (anim::Bone::LeftFrontLeg, LEFT_FRONT_LEG),
    (anim::Bone::RightFrontLeg, RIGHT_FRONT_LEG),
    (anim::Bone::LeftHindLeg, LEFT_HIND_LEG),
    (anim::Bone::RightHindLeg, RIGHT_HIND_LEG),
];

/// The camel's animations' offsets, as v1.0 gap Track 3b and R6 sample
/// them: `CAMEL_SIT` for its 40 ticks then `CAMEL_SIT_POSE`, `CAMEL_STANDUP`
/// for its 52, `CAMEL_DASH` while dashing, `CAMEL_WALK` by the walk
/// (`applyWalk(pos, speed, 2, 2.5)`) unless sitting or dashing, and
/// `CAMEL_IDLE` from its idle state.
fn offsets(m: &Mob, alpha: f32) -> Offsets {
    let s = m.mount.as_ref();
    let mut off = Offsets::default();
    let mut walking = true;
    if let Some(s) = s {
        // R11d: Java's `AnimationState` runs on `ageInTicks`, the partial
        // tick included.
        let t = s.pose_time as f32 + alpha;
        if s.camel_sitting {
            walking = false;
            if s.pose_time < crate::entity::mounts::camel::SITDOWN_TICKS {
                anim::SIT.apply(t, &mut off);
            } else {
                anim::SIT_POSE.apply(t, &mut off);
            }
        } else {
            if s.dashing {
                // `updateWalkAnimation`: no walk while the dash plays.
                walking = false;
                anim::DASH.apply(f32::from(s.dash_ticks) + alpha, &mut off);
            }
            if s.in_pose_transition() {
                anim::STAND_UP.apply(t, &mut off);
            }
        }
    }
    if walking {
        anim::WALK.apply_walk(m.limb_phase, m.limb_amp, motion::CAMEL_WALK, &mut off);
    }
    if let Some(start) = m.anim.idle_start {
        anim::IDLE.apply(m.age_in_ticks(alpha) - start as f32, &mut off);
    }
    off
}

/// The texture `CamelRenderer` or `CamelHuskRenderer` picks for an adult,
/// and its saddle's.
fn textures(m: &Mob) -> (Tex, Tex) {
    if m.kind == MobKind::CamelHusk {
        (skins::CAMEL_HUSK, skins::CAMEL_HUSK_SADDLE)
    } else {
        (skins::CAMEL, skins::CAMEL_SADDLE)
    }
}

/// `CamelModel.setupAnim` on `AdultCamelModel`'s parts: the head's turn
/// (`applyHeadRotation`: yaw within 30 degrees, pitch -25 to 45, tipped
/// down after a dash by 45 × cooldown / 55), then every keyframe animation
/// added to the parts (`offsetRotation`, `offsetPos`); the saddle model
/// when saddled, its reins while ridden.
pub(in crate::entity::model) fn adult(m: &Mob, alpha: f32) -> Parts {
    let s = m.mount.as_ref();
    let mut r = Rig::new(BONES);
    let mut pitch = (-m.head_pitch.to_degrees()).clamp(-25.0, 45.0);
    if let Some(cooldown) = s.map(|s| s.dash_cooldown).filter(|&c| c > 0) {
        pitch = (pitch + 45.0 * f32::from(cooldown) / 55.0).clamp(-25.0, 70.0);
    }
    r.x_rot(HEAD, pitch.to_radians());
    r.y_rot(HEAD, m.head_yaw.to_degrees().clamp(-30.0, 30.0).to_radians());
    let off = offsets(m, alpha);
    for (b, i) in ANIMATED {
        let (rot, pos) = (off.rot(b), off.pos(b));
        for k in 0..3 {
            r.rot[i][k] += rot[k].to_radians();
        }
        // `posVec`'s y is up; Java's part y is down.
        r.at[i][0] += pos[0];
        r.at[i][1] -= pos[1];
        r.at[i][2] += pos[2];
    }
    let saddled = s.is_some_and(|s| s.saddled());
    for i in [SADDLE, BRIDLE] {
        r.shown[i] = saddled;
    }
    r.shown[REINS] = saddled && s.is_some_and(|s| s.ridden());
    let mut p = r.parts();
    let (coat, saddle) = textures(m);
    p.skin_all(skins::Skin::one(coat));
    for boxes in [SADDLE_BOXES, REINS_BOXES, BRIDLE_BOXES] {
        if let Some(i) = find(&p, boxes) {
            p.data[i].skin = skins::Skin::one(saddle);
        }
    }
    p
}

// ---------------------------------------------------------------- art

const SAND: Rgb = [219, 169, 95];
const SAND_DARK: Rgb = [196, 146, 78];
const SHAG: Rgb = [170, 120, 62];
const BELLY: Rgb = [232, 196, 136];
const HOOF: Rgb = [112, 82, 50];
const SOLE: Rgb = [70, 52, 34];
const EYE: Rgb = [34, 28, 22];
const NOSTRIL: Rgb = [90, 62, 34];
const LIP: Rgb = [150, 108, 60];

/// A camel coat's colours: the camel's, or the husk's dried and rotted.
#[derive(Clone, Copy)]
struct Coat {
    husk: bool,
}

impl Coat {
    fn c(self, rgb: Rgb) -> Rgb {
        if !self.husk {
            return rgb;
        }
        // The husk: the same coat dried to grey-olive (the colours its
        // box model was drawn in), a little darker.
        let [r, g, b] = rgb;
        let f = |v: u8, k: f32, add: f32| (f32::from(v) * k + add).min(255.0) as u8;
        [f(r, 0.55, 30.0), f(g, 0.6, 32.0), f(b, 0.5, 22.0)]
    }
}

/// The camel's (or husk's) coat at a texel of `AdultCamelModel`.
fn adult_texel(coat: Coat, at: &At) -> Option<Rgba> {
    let c = |rgb| coat.c(rgb);
    let shaggy = |at: &At| fur(c(SHAG), at, 0.2);
    let hide = |at: &At, base: Rgb| {
        if coat.husk && at.noise(0xD1ED) > 0.86 {
            // Rot: dark, dry patches.
            return speckle(c(mix(base, [60, 54, 40], 0.45)), at, 0.08);
        }
        fur(c(base), at, 0.14)
    };
    Some(match (at.bone, at.cube) {
        (BODY, _) => {
            if coat.husk && at.side() && at.row() >= 3 && at.row() <= 9 && at.depth() % 4 == 1 {
                // The husk's ribs showing through its sides.
                return Some(speckle(c([226, 210, 168]), at, 0.06));
            }
            if coat.husk && (at.bottom() || at.side()) && at.noise(0x401E) > 0.965 {
                // Its torn hide, open here and there (Java's husk texture
                // is clear in places on the body's sides and underside).
                return None;
            }
            if at.top() || (at.side() && at.row() < 2) {
                if at.noise(0x5A6) > 0.55 { shaggy(at) } else { hide(at, SAND_DARK) }
            } else if at.bottom() || (at.side() && at.row() >= 10) {
                hide(at, BELLY)
            } else {
                hide(at, SAND)
            }
        }
        (HUMP, _) => {
            if at.bottom() {
                // Inside the body: clear, as Java's.
                return None;
            }
            if at.top() || at.row() < 2 { shaggy(at) } else { hide(at, SAND_DARK) }
        }
        (TAIL, _) => {
            // A flat strand with a tuft, on its front face only (Java's
            // tail is clear behind and half clear in front).
            if !at.front() {
                return None;
            }
            let row = at.row();
            let col = at.col();
            let tuft = row >= 10;
            if col == 1 || (tuft && (row + col) % 2 == 0) || (row >= 12) {
                shaggy(at)
            } else {
                return None;
            }
        }
        (HEAD, 0) => {
            // The neck's base, reaching forward from the body.
            if at.top() && at.inset() >= 2 {
                shaggy(at)
            } else if at.bottom() {
                hide(at, BELLY)
            } else {
                hide(at, SAND)
            }
        }
        (HEAD, 1) => {
            // The neck rising to the head: a mane down its back, the
            // throat paler, the eyes high on its sides.
            if at.bottom() {
                return None;
            }
            let (row, depth) = (at.row(), at.depth());
            if at.side() && row == 2 && depth == 1 {
                return Some(shade(if coat.husk { [150, 226, 196] } else { EYE }, 1.0));
            }
            if at.side() && row == 1 && depth <= 2 {
                // A heavy brow.
                return Some(shaggy(at));
            }
            if at.back() || (at.top() && at.depth() >= 3) || (at.side() && depth >= 6) {
                shaggy(at)
            } else if at.front() && row >= 6 {
                hide(at, BELLY)
            } else {
                hide(at, SAND)
            }
        }
        (HEAD, _) => {
            // The muzzle: nostrils, the split lip and the chin.
            if at.back() {
                return None;
            }
            let (row, col) = (at.row(), at.col());
            if at.front() {
                if row == 1 && (col == 1 || col == 3) {
                    return Some(shade(c(NOSTRIL), 1.0));
                }
                if row >= 3 && col == 2 {
                    return Some(shade(c(LIP), 0.9));
                }
                if row == 3 {
                    return Some(shade(c(LIP), 1.0));
                }
            }
            if at.bottom() { hide(at, BELLY) } else { hide(at, SAND) }
        }
        (LEFT_EAR | RIGHT_EAR, _) => {
            if at.front() || (at.top() && at.inset() == 0) {
                hide(at, [236, 196, 150])
            } else {
                shaggy(at)
            }
        }
        _ => {
            // The legs: knobbly knees, pale shins and broad hooves.
            let row = at.row();
            if at.bottom() {
                shade(c(SOLE), 1.0)
            } else if row >= 19 {
                speckle(c(HOOF), at, 0.06)
            } else if (9..=10).contains(&row) {
                hide(at, SAND_DARK)
            } else if row < 3 {
                if at.top() { hide(at, SAND_DARK) } else { shaggy(at) }
            } else {
                hide(at, if row > 12 { BELLY } else { SAND })
            }
        }
    })
}

const LEATHER: Rgb = [124, 70, 36];
const LEATHER_DARK: Rgb = [84, 46, 24];
const RUG: Rgb = [176, 46, 40];
const RUG_GOLD: Rgb = [226, 174, 62];
const RUG_TEAL: Rgb = [42, 120, 122];
const BRASS: Rgb = [214, 182, 98];

/// The woven rug's pattern at a texel: red with gold and teal bands (the
/// husk's faded and dusty).
fn rug(husk: bool, at: &At, edge: i32) -> Rgba {
    let band = match edge {
        0 => RUG_GOLD,
        1 => RUG_TEAL,
        _ if (at.texel[0] + at.texel[1]) % 4 == 0 => RUG_GOLD,
        _ => RUG,
    };
    let band = if husk { mix(band, [120, 110, 88], 0.5) } else { band };
    let weave = if (at.texel[0] + at.texel[1]) % 2 == 0 { 1.04 } else { 0.96 };
    shade(band, weave + (at.noise(0x8B6) - 0.5) * 0.06)
}

/// The saddle's texel (`camel_saddle`, or the husk's worn
/// `camel_husk_saddle`), on `CamelSaddleModel`'s saddle, reins and bridle;
/// `None` where Java's texture is clear (measured: the hump cover 58%
/// opaque on top and 62% on its sides, the seat 36%, the body wrap 58% on
/// top and 27% on its sides; the reins and bridle thin straps).
fn saddle_texel(husk: bool, at: &At) -> Option<Rgba> {
    let worn = |c: Rgb| if husk { mix(c, [96, 88, 70], 0.45) } else { c };
    let leather = |at: &At, c: Rgb| speckle(worn(c), at, 0.06);
    match (at.bone, at.cube) {
        (SADDLE, 0) => {
            // The rug over the hump: its top, its sides down to a fringe,
            // and its front and back.
            if at.bottom() {
                return None;
            }
            let row = at.row();
            if at.top() {
                if at.depth() < 1 || at.depth() >= 10 || at.inset() == 0 && at.depth() % 3 == 0 {
                    return None;
                }
                return Some(rug(husk, at, if at.inset() == 0 { 0 } else { 2 }));
            }
            if at.side() {
                if at.depth() < 2 || at.depth() > 8 {
                    return None;
                }
                return Some(if row == 4 {
                    if at.texel[0] % 2 == 0 { shade(worn(RUG_GOLD), 1.0) } else { return None }
                } else {
                    rug(husk, at, if row == 3 { 0 } else { 2 })
                });
            }
            Some(rug(husk, at, if row == 0 { 1 } else { 2 }))
        }
        (SADDLE, 1) => {
            // The seat: a leather rim round its top, pommel and cantle.
            if at.bottom() || at.front() || at.back() {
                return None;
            }
            let (row, depth) = (at.row(), at.depth());
            if at.top() {
                let rim = at.inset() == 0 || depth == 1 || depth == 9;
                return (rim && (1..=9).contains(&depth)).then(|| leather(at, LEATHER_DARK));
            }
            (row == 0 && (1..=9).contains(&depth) || (depth == 1 || depth == 9) && row <= 2)
                .then(|| leather(at, LEATHER))
        }
        (SADDLE, _) => {
            // Round the body: the rug's skirt over the back and two girth
            // straps down the sides and under the belly, with a buckle.
            let depth = at.depth();
            let strap = depth == 9 || depth == 10 || depth == 17 || depth == 18;
            if at.top() {
                let skirt = (6..=20).contains(&depth) && at.inset() >= 1;
                return if skirt {
                    Some(rug(
                        husk,
                        at,
                        if depth == 6 || depth == 20 {
                            0
                        } else if at.inset() == 1 {
                            1
                        } else {
                            2
                        },
                    ))
                } else if strap {
                    Some(leather(at, LEATHER))
                } else {
                    None
                };
            }
            if at.side() {
                let row = at.row();
                if row <= 1 && (7..=19).contains(&depth) {
                    return Some(rug(husk, at, if row == 1 { 0 } else { 2 }));
                }
                if strap {
                    return Some(if row == 6 && (depth == 10 || depth == 18) {
                        shade(worn(BRASS), 1.0)
                    } else {
                        leather(at, LEATHER)
                    });
                }
                return None;
            }
            if at.bottom() {
                return strap.then(|| leather(at, LEATHER_DARK));
            }
            // The breast strap across the front, the crupper behind.
            let row = at.row();
            if at.front() && row == 3 && at.inset() >= 1 {
                return Some(leather(at, LEATHER));
            }
            if at.back() && row == 2 && at.inset() >= 2 {
                return Some(leather(at, LEATHER));
            }
            None
        }
        (REINS, 1) => {
            // Behind the neck: the reins' loop.
            (at.back() && (at.row() == 3 || at.row() == 4 && at.inset() == 0)).then(|| leather(at, LEATHER))
        }
        (REINS, _) => {
            // Along each side, from the bit back to the rider.
            if !at.side() {
                return None;
            }
            let (row, depth) = (at.row(), at.depth());
            (row == 3 && depth >= 2 || row == 4 && depth == 1).then(|| leather(at, LEATHER))
        }
        (BRIDLE, 3 | 4) => Some(speckle(worn(BRASS), at, 0.08)),
        (BRIDLE, cube) => {
            // The headstall: a noseband round the muzzle, cheek straps up
            // the neck and a band behind the ears.
            let (row, depth) = (at.row(), at.depth());
            let on = match cube {
                // The muzzle: a band two texels back from the nose.
                2 => depth == 2 && !at.back() && !at.front(),
                // The neck: up its sides behind the eyes and over the poll.
                1 => !at.bottom() && (depth == 3 && !at.front() && row <= 6 || row == 0 && at.top() && depth == 3),
                // The neck's base: the throat latch.
                _ => depth == 14 && !at.front() && !at.back(),
            };
            on.then(|| leather(at, LEATHER_DARK))
        }
        _ => None,
    }
}

/// The calf's coat at a texel of `BabyCamelModel` (`baby_rigs::camel`):
/// paler and fluffier than its parents.
fn calf_texel(at: &At) -> Option<Rgba> {
    use super::super::baby_rigs::camel as b;
    let soft = |at: &At, c: Rgb| fur(c, at, 0.18);
    let base = [228, 186, 120];
    let fluff = [210, 162, 98];
    Some(match (at.bone, at.cube) {
        (b::BODY, _) => {
            if at.top() {
                // A soft, small hump.
                let middle = (5..=10).contains(&at.depth()) && at.inset() >= 2;
                soft(at, if middle { SHAG } else { fluff })
            } else if at.bottom() || (at.side() && at.row() >= 6) {
                soft(at, BELLY)
            } else {
                soft(at, base)
            }
        }
        (b::TAIL, _) => {
            if !at.back() {
                return None;
            }
            let (row, col) = (at.row(), at.col());
            if col == 1 || row >= 6 { soft(at, fluff) } else { return None }
        }
        (b::HEAD, 1) => {
            let (row, depth) = (at.row(), at.depth());
            if at.side() && row == 2 && depth == 1 {
                return Some(shade(EYE, 1.0));
            }
            if at.side() && row == 2 && depth == 2 {
                return Some(shade([250, 240, 226], 1.0));
            }
            if at.back() || at.top() { soft(at, fluff) } else { soft(at, base) }
        }
        (b::HEAD, 2) => {
            let (row, col) = (at.row(), at.col());
            if at.front() && row == 1 && (col == 1 || col == 3) {
                return Some(shade(NOSTRIL, 1.0));
            }
            if at.front() && row == 3 && col != 2 {
                return Some(shade(LIP, 1.0));
            }
            soft(at, base)
        }
        (b::HEAD, _) => {
            if at.bottom() {
                soft(at, BELLY)
            } else {
                soft(at, base)
            }
        }
        (b::RIGHT_EAR | b::LEFT_EAR, _) => {
            if at.front() {
                soft(at, [240, 206, 168])
            } else {
                soft(at, fluff)
            }
        }
        _ => {
            let row = at.row();
            if at.bottom() {
                shade(SOLE, 1.0)
            } else if row >= 11 {
                speckle(HOOF, at, 0.06)
            } else if row == 5 {
                soft(at, fluff)
            } else {
                soft(at, base)
            }
        }
    })
}

/// Paints one camel texture.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::CAMEL | skins::CAMEL_HUSK => {
            let coat = Coat { husk: t == skins::CAMEL_HUSK };
            paint_bones(img, BONES, |at| if at.bone >= SADDLE { None } else { adult_texel(coat, at) });
        }
        skins::CAMEL_SADDLE | skins::CAMEL_HUSK_SADDLE => {
            let husk = t == skins::CAMEL_HUSK_SADDLE;
            paint_bones(img, BONES, |at| if at.bone >= SADDLE { saddle_texel(husk, at) } else { None });
        }
        _ => paint_bones(img, super::super::baby_rigs::camel::BONES, calf_texel),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    fn camel(kind: MobKind) -> Mob {
        let m = Mob::new(kind, DVec3::ZERO, 0.0);
        assert!(m.mount.is_some());
        m
    }

    /// The parts are `AdultCamelModel.createBodyMesh`'s and
    /// `CamelSaddleModel.createSaddleLayer`'s, box by box with their nets.
    #[test]
    fn the_camel_is_java_s_textured_model() {
        assert_nets(
            BONES,
            &[
                ([-7.5, -12.0, -23.5], [15.0, 12.0, 27.0], [0, 25]),
                ([-4.5, -5.0, -5.5], [9.0, 5.0, 11.0], [74, 0]),
                ([-1.5, 0.0, 0.0], [3.0, 14.0, 0.0], [122, 0]),
                ([-3.5, -7.0, -15.0], [7.0, 8.0, 19.0], [60, 24]),
                ([-3.5, -21.0, -15.0], [7.0, 14.0, 7.0], [21, 0]),
                ([-2.5, -21.0, -21.0], [5.0, 5.0, 6.0], [50, 0]),
                ([-0.5, 0.5, -1.0], [3.0, 1.0, 2.0], [45, 0]),
                ([-2.5, 0.5, -1.0], [3.0, 1.0, 2.0], [67, 0]),
                (LEG, LEG_SIZE, [58, 16]),
                (LEG, LEG_SIZE, [94, 16]),
                (LEG, LEG_SIZE, [0, 0]),
                (LEG, LEG_SIZE, [0, 26]),
                ([-4.5, -17.0, -15.5], [9.0, 5.0, 11.0], [74, 64]),
                ([-3.5, -20.0, -15.5], [7.0, 3.0, 11.0], [92, 114]),
                ([-7.5, -12.0, -23.5], [15.0, 12.0, 27.0], [0, 89]),
                ([3.51, -18.0, -17.0], [0.0, 7.0, 15.0], [98, 42]),
                ([-3.5, -18.0, -2.0], [7.0, 7.0, 0.0], [84, 57]),
                ([-3.51, -18.0, -17.0], [0.0, 7.0, 15.0], [98, 42]),
                ([-3.5, -7.0, -15.0], [7.0, 8.0, 19.0], [60, 87]),
                ([-3.5, -21.0, -15.0], [7.0, 14.0, 7.0], [21, 64]),
                ([-2.5, -21.0, -21.0], [5.0, 5.0, 6.0], [50, 64]),
                ([2.5, -19.0, -18.0], [1.0, 2.0, 2.0], [74, 70]),
                ([-3.5, -19.0, -18.0], [1.0, 2.0, 2.0], [74, 70]),
            ],
        );
        assert!(BRIDLE_BOXES[4].tex.unwrap().mirror);
        // Standing at rest the feet are on the ground.
        let p = adult(&camel(MobKind::Camel), 0.0);
        assert_eq!(p.len(), 10, "no saddle unsaddled");
        assert!(p.iter().all(|q| q.skin == skins::Skin::one(skins::CAMEL)));
        let lowest = p.iter().flat_map(|q| q.boxes.iter().map(move |c| (q.pivot + q.rot * Vec3::from(c.min)).y));
        assert!(lowest.fold(f32::MAX, f32::min).abs() < 1e-3);
    }

    /// The keyframes move the textured parts: sitting lowers the body
    /// 19.9 pixels (`CAMEL_SIT_POSE`) and folds the legs; walking swings
    /// them.
    #[test]
    fn camel_keyframes_move_the_textured_model() {
        let mut m = camel(MobKind::Camel);
        let rest = adult(&m, 0.0);
        let s = m.mount.as_mut().unwrap();
        (s.camel_sitting, s.pose_time) = (true, 200);
        let sat = adult(&m, 0.0);
        assert!((rest[0].pivot.y - sat[0].pivot.y - 19.9).abs() < 1e-3, "{} {}", rest[0].pivot.y, sat[0].pivot.y);
        let leg = find(&sat, LEFT_HIND_BOXES).unwrap();
        assert_ne!(sat[leg].rot, rest[leg].rot, "the hind legs fold");
        let mut w = camel(MobKind::Camel);
        (w.limb_phase, w.limb_amp) = (3.0, 1.0);
        let walk = adult(&w, 0.0);
        let leg = find(&walk, LEFT_FRONT_BOXES).unwrap();
        assert_ne!(walk[leg].rot, rest[leg].rot, "the walk swings the legs");
        // The head follows the body (it hangs from it).
        assert_ne!(sat[find(&sat, HEAD_BOXES).unwrap()].pivot, rest[find(&rest, HEAD_BOXES).unwrap()].pivot);
    }

    /// A saddled camel wears `CamelSaddleModel` with its saddle texture
    /// (the husk's own), the reins only while ridden.
    #[test]
    fn a_saddled_camel_wears_the_textured_saddle() {
        for (kind, coat, saddle) in [
            (MobKind::Camel, skins::CAMEL, skins::CAMEL_SADDLE),
            (MobKind::CamelHusk, skins::CAMEL_HUSK, skins::CAMEL_HUSK_SADDLE),
        ] {
            let mut m = camel(kind);
            m.mount.as_mut().unwrap().slots[0] = Some(crate::inventory::Stack::new(crate::item::Item::SADDLE, 1));
            let p = adult(&m, 0.0);
            assert_eq!(p[find(&p, BODY_BOXES).unwrap()].skin, skins::Skin::one(coat));
            for boxes in [SADDLE_BOXES, BRIDLE_BOXES] {
                assert_eq!(p[find(&p, boxes).unwrap()].skin, skins::Skin::one(saddle), "{kind:?}");
            }
            assert!(find(&p, REINS_BOXES).is_none(), "no reins unridden");
            m.mount.as_mut().unwrap().rider = Some(crate::entity::PlayerId::default());
            assert!(find(&adult(&m, 0.0), REINS_BOXES).is_some(), "reins while ridden");
        }
    }

    /// The cut-outs sit where Java's do: the tail drawn on its front only,
    /// about half of it; the hump's and neck's hidden undersides clear;
    /// the saddle textures clear on the body's own nets, partly opaque on
    /// the saddle's (Java: the rug on the hump 58% on top, the seat 36%,
    /// the wrap 27% on its sides).
    #[test]
    fn camel_textures_are_clear_where_java_s_are() {
        let tail = TAIL_BOXES[0];
        let front = opaque(skins::CAMEL, &tail, Face::North);
        assert!((0.3..0.7).contains(&front), "{front}");
        assert_eq!(opaque(skins::CAMEL, &tail, Face::South), 0.0);
        assert_eq!(opaque(skins::CAMEL, &HUMP_BOXES[0], Face::Up), 0.0);
        assert_eq!(opaque(skins::CAMEL, &BODY_BOXES[0], Face::North), 1.0);
        let husk_side = opaque(skins::CAMEL_HUSK, &BODY_BOXES[0], Face::West);
        assert!((0.9..1.0).contains(&husk_side), "{husk_side}");
        for t in [skins::CAMEL_SADDLE, skins::CAMEL_HUSK_SADDLE] {
            assert_eq!(opaque(t, &BODY_BOXES[0], Face::West), 0.0);
            let rug = opaque(t, &SADDLE_BOXES[0], Face::Down);
            assert!((0.4..0.8).contains(&rug), "{rug}");
            let wrap = opaque(t, &SADDLE_BOXES[2], Face::West);
            assert!((0.1..0.45).contains(&wrap), "{wrap}");
            assert!(opaque(t, &BRIDLE_BOXES[3], Face::North) > 0.9);
        }
    }
}
