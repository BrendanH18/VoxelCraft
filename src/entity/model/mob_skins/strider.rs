//! v1.12 Track 3: the strider on Java 26.4's `AdultStriderModel` (64 ×
//! 128), its six bristles flat planes along the body's sides, and the
//! strider calf on `BabyStriderModel` (32 × 32), with three bristles on
//! its back. Out of lava (`isSuffocating`) they wear `strider_cold` and
//! `strider_cold_baby` (and shake, `StriderRenderer.isShaking`). A saddled
//! adult wears `SimpleEquipmentLayer`'s `strider_saddle` over the same
//! model, here a second layer of the same parts. `StriderModel.setupAnim`:
//! the body looks where the strider looks unless ridden, rocks and bobs
//! at 1.5 times the walk position; the legs swing, splay and lift at half
//! that (speed capped at 0.25); the bristles flow with the walk and drift.

use std::f32::consts::PI;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;
use skins::Face;

const ZERO: [f32; 3] = [0.0; 3];

const RIGHT_LEG: usize = 0;
const LEFT_LEG: usize = 1;
const BODY: usize = 2;
/// The bristles: right bottom, middle and top, left top, middle and bottom.
const BRISTLES: [usize; 6] = [3, 4, 5, 6, 7, 8];

static S_RIGHT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 16.0, 4.0], [0, 32])];
static S_LEFT_LEG: &[Cuboid] = &[jtex([-2.0, 0.0, -2.0], [4.0, 16.0, 4.0], [0, 55])];
static S_BODY: &[Cuboid] = &[jtex([-8.0, -6.0, -8.0], [16.0, 14.0, 16.0], [0, 0])];
const fn right_bristle(uv: [i16; 2]) -> Cuboid {
    jtex([-12.0, 0.0, 0.0], [12.0, 0.0, 16.0], uv).mirrored()
}
const fn left_bristle(uv: [i16; 2]) -> Cuboid {
    jtex([0.0, 0.0, 0.0], [12.0, 0.0, 16.0], uv)
}
static RIGHT_BOTTOM: &[Cuboid] = &[right_bristle([16, 65])];
static RIGHT_MIDDLE: &[Cuboid] = &[right_bristle([16, 49])];
static RIGHT_TOP: &[Cuboid] = &[right_bristle([16, 33])];
static LEFT_TOP: &[Cuboid] = &[left_bristle([16, 33])];
static LEFT_MIDDLE: &[Cuboid] = &[left_bristle([16, 49])];
static LEFT_BOTTOM: &[Cuboid] = &[left_bristle([16, 65])];

/// The bristles' rest turns (`customAnimations` resets them each frame).
const BOTTOM: f32 = 1.221_730_5;
const MIDDLE: f32 = 1.134_464;
const TOP: f32 = 0.872_664_63;

pub(in crate::entity::model) static STRIDER_BONES: &[Bone] = &[
    bone(S_RIGHT_LEG, ROOT, [-4.0, 8.0, 0.0], ZERO),
    bone(S_LEFT_LEG, ROOT, [4.0, 8.0, 0.0], ZERO),
    bone(S_BODY, ROOT, [0.0, 1.0, 0.0], ZERO),
    bone(RIGHT_BOTTOM, BODY as u8, [-8.0, 4.0, -8.0], [0.0, 0.0, -BOTTOM]),
    bone(RIGHT_MIDDLE, BODY as u8, [-8.0, -1.0, -8.0], [0.0, 0.0, -MIDDLE]),
    bone(RIGHT_TOP, BODY as u8, [-8.0, -5.0, -8.0], [0.0, 0.0, -TOP]),
    bone(LEFT_TOP, BODY as u8, [8.0, -6.0, -8.0], [0.0, 0.0, TOP]),
    bone(LEFT_MIDDLE, BODY as u8, [8.0, -2.0, -8.0], [0.0, 0.0, MIDDLE]),
    bone(LEFT_BOTTOM, BODY as u8, [8.0, 3.0, -8.0], [0.0, 0.0, BOTTOM]),
];

const B_BODY: usize = 0;
const B_RIGHT_LEG: usize = 1;
const B_LEFT_LEG: usize = 2;
/// `bristle0` (the back one), `bristle1` and `bristle2` (the front one).
const B_BRISTLES: [usize; 3] = [3, 4, 5];

static B_BODY_BOX: &[Cuboid] = &[jtex([-3.5, -3.75, -4.0], [7.0, 7.0, 8.0], [0, 0])];
static B_RIGHT_LEG_BOX: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 4.0, 2.0], [0, 24])];
static B_LEFT_LEG_BOX: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 4.0, 2.0], [8, 24])];
const fn baby_bristle(uv: [i16; 2]) -> Cuboid {
    jtex([-3.5, -2.5, 0.0], [7.0, 3.0, 0.0], uv)
}
static BRISTLE_0: &[Cuboid] = &[baby_bristle([0, 21])];
static BRISTLE_1: &[Cuboid] = &[baby_bristle([0, 18])];
static BRISTLE_2: &[Cuboid] = &[baby_bristle([0, 15])];

pub(in crate::entity::model) static BABY_STRIDER_BONES: &[Bone] = &[
    bone(B_BODY_BOX, ROOT, [0.0, 16.75, 0.0], ZERO),
    bone(B_RIGHT_LEG_BOX, ROOT, [-1.5, 20.0, 0.0], ZERO),
    bone(B_LEFT_LEG_BOX, ROOT, [1.5, 20.0, 0.0], ZERO),
    bone(BRISTLE_0, B_BODY as u8, [0.0, -4.25, 2.0], ZERO),
    bone(BRISTLE_1, B_BODY as u8, [0.0, -4.25, 0.0], ZERO),
    bone(BRISTLE_2, B_BODY as u8, [0.0, -4.25, -2.0], ZERO),
];

/// `StriderModel.animateBristle`: the first, second and third bristle
/// take the walk's flow times 0.6, 1.2 and 1.3 and their own drift.
fn bristle_turns(age: f32, flow: f32) -> [f32; 3] {
    [flow * 0.6 + 0.1 * (age * 0.4).sin(), flow * 1.2 + 0.1 * (age * 0.2).sin(), flow * 1.3 + 0.05 * (age * -0.4).sin()]
}

/// The strider (`baby`: its calf), posed and dressed.
pub(in crate::entity::model) fn strider(m: &Mob, time: f32, baby: bool) -> Parts {
    let (bones, body, [right_leg, left_leg]) = if baby {
        (BABY_STRIDER_BONES, B_BODY, [B_RIGHT_LEG, B_LEFT_LEG])
    } else {
        (STRIDER_BONES, BODY, [RIGHT_LEG, LEFT_LEG])
    };
    let mut r = Rig::new(bones);
    let (pos, speed) = (m.limb_phase, m.limb_amp.min(0.25));
    let age = age_ticks(time);
    if !m.mount.as_ref().is_some_and(|s| s.ridden()) {
        r.x_rot(body, head_x(m));
        r.y_rot(body, m.head_yaw);
    }
    r.z_rot(body, 0.1 * (pos * 1.5).sin() * 4.0 * speed);
    let half = pos * 1.5 * 0.5;
    r.x_rot(left_leg, half.sin() * 2.0 * speed);
    r.x_rot(right_leg, (half + PI).sin() * 2.0 * speed);
    r.z_rot(left_leg, PI / 18.0 * half.cos() * speed);
    r.z_rot(right_leg, PI / 18.0 * (half + PI).cos() * speed);
    let flow = (pos * 1.5 + PI).cos() * speed;
    let [first, second, third] = bristle_turns(age, flow);
    if baby {
        // Front, middle, back (`bristle2`, `bristle1`, `bristle0`), on x.
        let [back, middle, front] = B_BRISTLES;
        r.rot[front][0] += first;
        r.rot[middle][0] += second;
        r.rot[back][0] += third;
        r.at[body][1] = 17.25 - (pos * 1.5).cos() * 2.0 * speed;
        r.at[left_leg][1] = 20.0 + 2.0 * (half + PI).sin() * 2.0 * speed;
        r.at[right_leg][1] = 20.0 + 2.0 * half.sin() * 2.0 * speed;
    } else {
        // Top, middle, bottom on each side, on z.
        let [rb, rm, rt, lt, lm, lb] = BRISTLES;
        for (i, turn) in [(rt, first), (rm, second), (rb, third), (lt, first), (lm, second), (lb, third)] {
            r.rot[i][2] += turn;
        }
        r.at[body][1] = 2.0 - 2.0 * (pos * 1.5).cos() * 2.0 * speed;
        r.at[left_leg][1] = 8.0 + 2.0 * (half + PI).sin() * 2.0 * speed;
        r.at[right_leg][1] = 8.0 + 2.0 * half.sin() * 2.0 * speed;
    }
    let mut p = r.parts();
    let cold = m.nether.as_ref().is_some_and(|n| n.cold);
    let base = match (cold, baby) {
        (false, false) => skins::STRIDER,
        (true, false) => skins::STRIDER_COLD,
        (false, true) => skins::STRIDER_BABY,
        (true, true) => skins::STRIDER_COLD_BABY,
    };
    let saddle = (!baby && m.mount.as_ref().is_some_and(|s| s.saddled())).then_some(skins::STRIDER_SADDLE);
    p.skin_all(skins::Skin::layers(&[Some(base), saddle]));
    p
}

/// Whether a strider shakes: out of lava, cold (`isSuffocating`).
pub(in crate::entity::model) fn shaking(m: &Mob) -> bool {
    m.kind == MobKind::Strider && m.nether.as_ref().is_some_and(|n| n.cold)
}

// ---------------------------------------------------------------- art

struct Coat {
    hide: Rgb,
    dark: Rgb,
    light: Rgb,
    hair: Rgb,
}

const WARM: Coat = Coat { hide: [180, 54, 58], dark: [128, 34, 42], light: [208, 88, 82], hair: [104, 30, 44] };
const COLD: Coat = Coat { hide: [126, 98, 126], dark: [86, 64, 92], light: [156, 128, 154], hair: [74, 58, 84] };
const EYE: Rgb = [26, 18, 20];
const GLINT: Rgb = [236, 226, 214];

/// The bristles' strands: hairs every third texel along the plane, their
/// lengths out from the body (the adult's bottom, middle and top
/// bristles: 17, 21 and 30 texels of 192 painted, on one face).
const BRISTLE_HAIRS: [[i32; 5]; 3] = [[3, 4, 3, 4, 3], [4, 5, 4, 4, 4], [6, 6, 6, 6, 6]];
/// The calf's back, middle and front bristles: which columns of their
/// front face carry a hair (two texels tall).
const BABY_HAIRS: [&[i32]; 3] = [&[1, 5], &[3], &[1, 3, 5]];

/// A texel of the body or legs: the hide in blotches, a face on the front
/// (`eye_row` and the mouth below it), darker feet.
fn hide_texel(s: &Coat, at: &At, baby: bool) -> Rgb {
    let (row, col) = (at.row(), at.col());
    let w = at.size.x.round() as i32;
    let body_bone = if baby { B_BODY } else { BODY };
    let body = at.bone == body_bone;
    let feet = if baby { 1 } else { 2 };
    if body && at.front() {
        let (eye_row, eye_cols, mouth_row) = if baby { (2, [1, 2], 4) } else { (4, [3, 5], 9) };
        let mirrored = w - 1 - col;
        let eye = row == eye_row || !baby && row == eye_row + 1;
        if eye && ((eye_cols[0]..=eye_cols[1]).contains(&col) || (eye_cols[0]..=eye_cols[1]).contains(&mirrored)) {
            return if row == eye_row && (col == eye_cols[0] || mirrored == eye_cols[0]) { GLINT } else { EYE };
        }
        if row == mouth_row && (2..w - 2).contains(&col) {
            return s.dark;
        }
    }
    if !body && row >= at.size.y.round() as i32 - feet {
        return s.dark;
    }
    if body && at.bottom() {
        return s.light;
    }
    let blotch = hash(at.texel[0] / 2, at.texel[1] / 2, 0x57D);
    if blotch > 0.8 {
        s.dark
    } else if blotch < 0.12 {
        s.light
    } else {
        s.hide
    }
}

fn strider_texel(t: Tex, at: &At) -> Option<Rgba> {
    let (s, baby) = match t {
        skins::STRIDER => (&WARM, false),
        skins::STRIDER_COLD => (&COLD, false),
        skins::STRIDER_BABY => (&WARM, true),
        _ => (&COLD, true),
    };
    let bones = if baby { BABY_STRIDER_BONES } else { STRIDER_BONES };
    let c = &bones[at.bone].boxes[at.cube];
    let colour = if baby && B_BRISTLES.contains(&at.bone) {
        let (face, col, row) = net_face(c, at.texel);
        let hairs = BABY_HAIRS[at.bone - B_BRISTLES[0]];
        if face != Face::North || row == 0 || !hairs.contains(&col) {
            return None;
        }
        s.hair
    } else if !baby && BRISTLES.contains(&at.bone) {
        let (face, col, row) = net_face(c, at.texel);
        let which = match c.tex.unwrap().uv[1] {
            65 => 0,
            49 => 1,
            _ => 2,
        };
        if face != Face::Down || row % 3 != 1 || col >= BRISTLE_HAIRS[which][(row / 3) as usize] {
            return None;
        }
        mix(s.hair, s.light, col as f32 * 0.08)
    } else {
        hide_texel(s, at, baby)
    };
    Some(speckle(colour, at, 0.08))
}

/// The saddle over the strider's back: a seat with a pommel at the front
/// and a strap down each side (Java's opaque counts: 126 of the body's
/// top 256 texels, 8 of each side's 224).
fn saddle_texel(at: &At) -> Option<Rgba> {
    if at.bone != BODY {
        return None;
    }
    let (col, depth, row) = (at.col(), at.depth(), at.row());
    let c = if at.top() {
        if (2..=13).contains(&depth) && (3..=12).contains(&col) {
            if (3..=12).contains(&col) && (col == 3 || col == 12 || depth == 2 || depth == 13) {
                [74, 46, 32]
            } else {
                [120, 76, 50]
            }
        } else if depth == 1 && (5..=10).contains(&col) {
            [98, 62, 42]
        } else {
            return None;
        }
    } else if at.side() && depth == 7 && row <= 7 {
        if row == 6 { [176, 176, 184] } else { [70, 44, 30] }
    } else {
        return None;
    };
    Some(speckle(c, at, 0.06))
}

/// Paints a strider texture or the saddle.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::STRIDER_SADDLE => paint_bones(img, STRIDER_BONES, saddle_texel),
        skins::STRIDER_BABY | skins::STRIDER_COLD_BABY => {
            paint_bones(img, BABY_STRIDER_BONES, |at| strider_texel(t, at))
        }
        _ => paint_bones(img, STRIDER_BONES, |at| strider_texel(t, at)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use glam::DVec3;

    /// The strider and its calf are Java's models box by box with their
    /// nets.
    #[test]
    fn striders_are_java_s_textured_models() {
        let (r, l) = ([-12.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        let plane = [12.0, 0.0, 16.0];
        assert_nets(
            STRIDER_BONES,
            &[
                ([-2.0, 0.0, -2.0], [4.0, 16.0, 4.0], [0, 32]),
                ([-2.0, 0.0, -2.0], [4.0, 16.0, 4.0], [0, 55]),
                ([-8.0, -6.0, -8.0], [16.0, 14.0, 16.0], [0, 0]),
                (r, plane, [16, 65]),
                (r, plane, [16, 49]),
                (r, plane, [16, 33]),
                (l, plane, [16, 33]),
                (l, plane, [16, 49]),
                (l, plane, [16, 65]),
            ],
        );
        assert!(RIGHT_TOP[0].tex.unwrap().mirror && !LEFT_TOP[0].tex.unwrap().mirror);
        let bristle = ([-3.5, -2.5, 0.0], [7.0, 3.0, 0.0]);
        assert_nets(
            BABY_STRIDER_BONES,
            &[
                ([-3.5, -3.75, -4.0], [7.0, 7.0, 8.0], [0, 0]),
                ([-1.0, 0.0, -1.0], [2.0, 4.0, 2.0], [0, 24]),
                ([-1.0, 0.0, -1.0], [2.0, 4.0, 2.0], [8, 24]),
                (bristle.0, bristle.1, [0, 21]),
                (bristle.0, bristle.1, [0, 18]),
                (bristle.0, bristle.1, [0, 15]),
            ],
        );
    }

    /// Cold striders wear their cold textures; a saddled adult the saddle
    /// over every part; the body looks unless ridden; the bristles drift.
    #[test]
    fn striders_wear_cold_coats_and_saddles() {
        let mut m = Mob::new(MobKind::Strider, DVec3::ZERO, 0.0);
        let warm = strider(&m, 1.0, false);
        assert!(warm.iter().all(|p| p.skin == skins::Skin::one(skins::STRIDER)));
        assert!(!shaking(&m));
        m.nether.as_mut().unwrap().cold = true;
        assert!(shaking(&m));
        assert_eq!(strider(&m, 1.0, false)[BODY].skin, skins::Skin::one(skins::STRIDER_COLD));
        assert_eq!(strider(&m, 1.0, true)[B_BODY].skin, skins::Skin::one(skins::STRIDER_COLD_BABY));
        m.nether.as_mut().unwrap().cold = false;
        assert_eq!(strider(&m, 1.0, true)[B_BODY].skin, skins::Skin::one(skins::STRIDER_BABY));
        m.mount.as_mut().unwrap().slots[0] = Some(crate::inventory::Stack::new(crate::item::Item::SADDLE, 1));
        let saddled = strider(&m, 1.0, false);
        let both = skins::Skin::layers(&[Some(skins::STRIDER), Some(skins::STRIDER_SADDLE)]);
        assert!(saddled.iter().all(|p| p.skin == both));
        assert_eq!(strider(&m, 1.0, true)[B_BODY].skin, skins::Skin::one(skins::STRIDER_BABY), "no calf saddle");
        m.head_yaw = 0.6;
        let looking = strider(&m, 1.0, false);
        assert_ne!(looking[BODY].rot, saddled[BODY].rot);
        assert_ne!(strider(&m, 1.0, false)[3].rot, strider(&m, 1.4, false)[3].rot, "the bristles drift");
        // The feet reach the ground at rest.
        assert!((warm[RIGHT_LEG].pivot.y - 16.0).abs() < 1e-4);
        let calf = strider(&Mob::new(MobKind::Strider, DVec3::ZERO, 0.0), 1.0, true);
        assert!((calf[B_RIGHT_LEG].pivot.y - 4.0).abs() < 1e-4);
    }

    /// The textures are clear where Java's are: the bristles but for their
    /// hairs on one face, the saddle but for its seat and straps.
    #[test]
    fn strider_textures_are_clear_where_java_s_are() {
        let all = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];
        for t in [skins::STRIDER, skins::STRIDER_COLD] {
            for face in all {
                for c in [S_BODY, S_RIGHT_LEG, S_LEFT_LEG] {
                    assert_eq!(opaque(t, &c[0], face), 1.0, "{face:?}");
                }
            }
            for (c, want) in [(RIGHT_BOTTOM, 17.0), (RIGHT_MIDDLE, 21.0), (LEFT_TOP, 30.0)] {
                assert_eq!(opaque(t, &c[0], Face::Down), want / 192.0);
                assert_eq!(opaque(t, &c[0], Face::Up), 0.0);
            }
        }
        for t in [skins::STRIDER_BABY, skins::STRIDER_COLD_BABY] {
            for face in all {
                assert_eq!(opaque(t, &B_BODY_BOX[0], face), 1.0, "{face:?}");
                assert_eq!(opaque(t, &B_LEFT_LEG_BOX[0], face), 1.0, "{face:?}");
            }
            for (c, want) in [(BRISTLE_0, 4.0), (BRISTLE_1, 2.0), (BRISTLE_2, 6.0)] {
                assert_eq!(opaque(t, &c[0], Face::North), want / 21.0);
                assert_eq!(opaque(t, &c[0], Face::South), 0.0);
            }
        }
        let s = skins::STRIDER_SADDLE;
        assert_eq!(opaque(s, &S_BODY[0], Face::Down), 126.0 / 256.0);
        assert_eq!(opaque(s, &S_BODY[0], Face::West), 8.0 / 224.0);
        assert_eq!(opaque(s, &S_BODY[0], Face::East), 8.0 / 224.0);
        for face in [Face::Up, Face::North, Face::South] {
            assert_eq!(opaque(s, &S_BODY[0], face), 0.0, "{face:?}");
        }
        for face in all {
            assert_eq!(opaque(s, &S_RIGHT_LEG[0], face), 0.0);
            assert_eq!(opaque(s, &LEFT_TOP[0], face), 0.0);
        }
    }
}
