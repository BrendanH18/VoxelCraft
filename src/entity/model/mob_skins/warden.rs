//! v1.14 Track 11: the warden on Java 26.4.1's `WardenModel` (128 × 128)
//! and `WardenRenderer`'s glowing layers, blended at full brightness over
//! it: the constant bioluminescence, two sets of spots that pulse in turn,
//! the tendrils as they twitch and the heart as it beats.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::keyframes::{Anim, Pos, Rot, c, ch, l};
use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;
use crate::entity::mob_anim::monsters::state;
use skins::blended::Blend;

const ZERO: [f32; 3] = [0.0; 3];
const BONE_ROOT: usize = 0;
const BODY: usize = 1;
const RIGHT_RIBCAGE: usize = 2;
const LEFT_RIBCAGE: usize = 3;
const HEAD: usize = 4;
const RIGHT_TENDRIL: usize = 5;
const LEFT_TENDRIL: usize = 6;
const RIGHT_ARM: usize = 7;
const LEFT_ARM: usize = 8;
const RIGHT_LEG: usize = 9;
const LEFT_LEG: usize = 10;

include!("../keyframe_defs/warden.rs");

static W_BODY: &[Cuboid] = &[jtex([-9.0, -13.0, -4.0], [18.0, 21.0, 11.0], [0, 0])];
static W_RIGHT_RIBS: &[Cuboid] = &[jtex([-2.0, -11.0, -0.1], [9.0, 21.0, 0.0], [90, 11])];
static W_LEFT_RIBS: &[Cuboid] = &[jtex([-7.0, -11.0, -0.1], [9.0, 21.0, 0.0], [90, 11]).mirrored()];
static W_HEAD: &[Cuboid] = &[jtex([-8.0, -16.0, -5.0], [16.0, 16.0, 10.0], [0, 32])];
static W_RIGHT_TENDRIL: &[Cuboid] = &[jtex([-16.0, -13.0, 0.0], [16.0, 16.0, 0.0], [52, 32])];
static W_LEFT_TENDRIL: &[Cuboid] = &[jtex([0.0, -13.0, 0.0], [16.0, 16.0, 0.0], [58, 0])];
static W_RIGHT_ARM: &[Cuboid] = &[jtex([-4.0, 0.0, -4.0], [8.0, 28.0, 8.0], [44, 50])];
static W_LEFT_ARM: &[Cuboid] = &[jtex([-4.0, 0.0, -4.0], [8.0, 28.0, 8.0], [0, 58])];
static W_RIGHT_LEG: &[Cuboid] = &[jtex([-3.1, 0.0, -3.0], [6.0, 13.0, 6.0], [76, 48])];
static W_LEFT_LEG: &[Cuboid] = &[jtex([-2.9, 0.0, -3.0], [6.0, 13.0, 6.0], [76, 76])];

pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[], ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(W_BODY, BONE_ROOT as u8, [0.0, -21.0, 0.0], ZERO),
    bone(W_RIGHT_RIBS, BODY as u8, [-7.0, -2.0, -4.0], ZERO),
    bone(W_LEFT_RIBS, BODY as u8, [7.0, -2.0, -4.0], ZERO),
    bone(W_HEAD, BODY as u8, [0.0, -13.0, 0.0], ZERO),
    bone(W_RIGHT_TENDRIL, HEAD as u8, [-8.0, -12.0, 0.0], ZERO),
    bone(W_LEFT_TENDRIL, HEAD as u8, [8.0, -12.0, 0.0], ZERO),
    bone(W_RIGHT_ARM, BODY as u8, [-13.0, -13.0, 1.0], ZERO),
    bone(W_LEFT_ARM, BODY as u8, [13.0, -13.0, 1.0], ZERO),
    bone(W_RIGHT_LEG, BONE_ROOT as u8, [-5.9, -13.0, 0.0], ZERO),
    bone(W_LEFT_LEG, BONE_ROOT as u8, [5.9, -13.0, 0.0], ZERO),
];

/// `Warden.getTendrilAnimation` or `getHeartAnimation`: a ten-tick count
/// down, as a fraction.
fn beat([before, now]: [u8; 2], alpha: f32) -> f32 {
    mob_anim_lerp(alpha, f32::from(before), f32::from(now)) / 10.0
}

/// `WardenModel.setupAnim`: the head's look, `animateWalk` (everything
/// sways on `pos * 0.8662`, scaled by `min(0.5, 3 * speed)`, the body's and
/// head's nod by at most 0.35), `animateIdlePose`, the twitching tendrils,
/// then the keyframes of whatever it is doing.
pub(in crate::entity::model) fn pose(m: &Mob, time: f32, alpha: f32) -> Parts {
    let mut r = Rig::new(BONES);
    r.look(HEAD, m);
    let sway = (3.0 * m.limb_amp).min(0.5);
    let nod = sway.min(0.35);
    let (sin, cos) = (m.limb_phase * 0.8662).sin_cos();
    r.rot[HEAD][2] += 0.3 * sin * sway;
    r.rot[HEAD][0] += 1.2 * (m.limb_phase * 0.8662 + FRAC_PI_2).cos() * nod;
    r.rot[BODY] = [cos * nod, 0.0, 0.1 * sin * sway];
    r.x_rot(LEFT_LEG, cos * sway);
    r.x_rot(RIGHT_LEG, -cos * sway);
    r.x_rot(LEFT_ARM, -0.8 * cos * sway);
    r.x_rot(RIGHT_ARM, -0.8 * sin * sway);
    let age = age_ticks(time);
    let (sin, cos) = (age * 0.1).sin_cos();
    r.rot[HEAD][2] += 0.06 * cos;
    r.rot[HEAD][0] += 0.06 * sin;
    r.rot[BODY][2] += 0.025 * sin;
    r.rot[BODY][0] += 0.025 * cos;
    let twitch = beat(m.anim.monster.tendril, alpha) * (age * 2.25).cos() * PI * 0.1;
    r.x_rot(LEFT_TENDRIL, twitch);
    r.x_rot(RIGHT_TENDRIL, -twitch);
    for (i, anim) in [
        (state::WARDEN_ATTACK, &WARDEN_ATTACK),
        (state::WARDEN_SONIC_BOOM, &WARDEN_SONIC_BOOM),
        (state::WARDEN_DIG, &WARDEN_DIG),
        (state::WARDEN_EMERGE, &WARDEN_EMERGE),
        (state::WARDEN_ROAR, &WARDEN_ROAR),
        (state::WARDEN_SNIFF, &WARDEN_SNIFF),
    ] {
        if let Some(ticks) = m.animation_ticks(i, alpha) {
            anim.apply(&mut r, ticks);
        }
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::WARDEN));
    p
}

/// `WardenRenderer`'s five `LivingEntityEmissiveLayer`s, each over the
/// parts its model keeps.
pub(super) fn glow(m: &Mob, posed: &Parts, time: f32, alpha: f32, draw: &mut dyn FnMut(&Part, &Blend)) {
    let limbs = [W_HEAD, W_LEFT_ARM, W_RIGHT_ARM, W_LEFT_LEG, W_RIGHT_LEG];
    let trunk = [W_BODY, W_HEAD, W_LEFT_ARM, W_RIGHT_ARM, W_LEFT_LEG, W_RIGHT_LEG];
    let pulse = |phase: f32| ((age_ticks(time) * 0.045 + phase).cos() * 0.25).max(0.0);
    let layers: [(&[&[Cuboid]], Tex, f32); 5] = [
        (&limbs, skins::WARDEN_BIOLUMINESCENT, 1.0),
        (&trunk, skins::WARDEN_SPOTS, pulse(0.0)),
        (&trunk, skins::WARDEN_SPOTS + 1, pulse(PI)),
        (&[W_LEFT_TENDRIL, W_RIGHT_TENDRIL], skins::WARDEN, beat(m.anim.monster.tendril, alpha)),
        (&[W_BODY], skins::WARDEN_HEART, beat(m.anim.monster.heart, alpha)),
    ];
    for (parts, tex, strength) in layers {
        if strength <= 1e-3 {
            continue;
        }
        for p in posed.iter().filter(|p| parts.iter().any(|&b| std::ptr::eq(b, p.boxes))) {
            draw(p, &Blend::glow(tex, strength));
        }
    }
}

// ---------------------------------------------------------------- art

const HIDE: Rgb = [18, 54, 62];
const HIDE_DARK: Rgb = [10, 32, 40];
const HIDE_PALE: Rgb = [30, 80, 86];
const FROND: Rgb = [38, 116, 120];
const RIB: Rgb = [196, 188, 148];
const RIB_DARK: Rgb = [138, 130, 100];
const CAVITY: Rgb = [8, 18, 26];
const GLOW: Rgb = [70, 232, 226];
const GLOW_PALE: Rgb = [174, 255, 240];
const TOOTH: Rgb = [170, 178, 148];
const HEART: Rgb = [58, 196, 214];

/// The warden's sculk hide: blotches of deep teal, paler toward the
/// shoulders.
fn hide(at: &At) -> Rgb {
    let [x, y] = at.texel;
    let blotch = hash(x / 3, y / 3, 0x3A) * 0.6 + hash(x / 2 + 40, y / 2, 0x3B) * 0.4;
    if blotch > 0.68 {
        HIDE_PALE
    } else if blotch < 0.36 {
        HIDE_DARK
    } else {
        HIDE
    }
}

/// The chest's opening: an egg-shaped cavity down the body's front.
fn cavity(at: &At) -> bool {
    let (x, y) = (at.col() as f32 - 8.5, at.row() as f32 - 10.5);
    (x / 6.6).powi(2) + (y / 9.0).powi(2) < 1.0
}

/// Where the heart sits in the cavity (its row and column on the front).
fn heart(row: i32, col: i32) -> bool {
    let shape = ["..##.#..", ".######.", "########", ".#######", ".######.", "..####..", "...##..."];
    let (y, x) = (row - 6, col - 5);
    (0..7).contains(&y) && (0..8).contains(&x) && shape[y as usize].as_bytes()[x as usize] == b'#'
}

/// A tendril's fan of fronds, `out` texels from the head and `up` from the
/// lowest row.
fn frond(out: i32, up: i32) -> bool {
    let stalk = up == 3 + (out + 1) / 4 && out < 6 || up == 4 && out < 3;
    let blades = [(4, 5, 1), (7, 4, 1), (10, 4, 2)];
    stalk
        || out < 14 && up == 4 + out / 2 && out >= 5
        || blades.iter().any(|&(x, y, lean)| {
            let h = up - y - (x - 4) / 2;
            (0..7).contains(&h) && out == x + h * lean / 3
        })
}

fn texel(at: &At) -> Option<Rgba> {
    let (row, col, inset) = (at.row(), at.col(), at.inset());
    let c = match at.bone {
        BODY => {
            if at.front() && cavity(at) {
                if heart(row, col) { mix(HEART, CAVITY, 0.55) } else { CAVITY }
            } else if at.front() && row < 3 {
                mix(hide(at), HIDE_PALE, 0.4)
            } else {
                hide(at)
            }
        }
        RIGHT_RIBCAGE | LEFT_RIBCAGE => {
            // Ribs reaching in from either side over the open chest; the
            // left plane is the right's mirrored.
            if !at.front() {
                return None;
            }
            let x = if at.bone == RIGHT_RIBCAGE { col } else { 8 - col };
            let y = row - 2 - x / 3;
            if !(0..=14).contains(&(row - 2)) || y.rem_euclid(4) != 0 || x > 7 - (row - 2) / 5 {
                return None;
            }
            if x == 0 || (row + x) % 5 == 4 { RIB_DARK } else { RIB }
        }
        HEAD => {
            if at.front() {
                // No eyes: a broad maw with a ragged row of teeth.
                match (row, inset) {
                    (8, 1..=7) if (col * 5 + 1) % 4 != 0 => TOOTH,
                    (8, 1..=7) => CAVITY,
                    (9..=11, 1..=7) => CAVITY,
                    (12, 1..=7) if col % 3 == 1 => TOOTH,
                    (12, 1..=7) => CAVITY,
                    (7, 0..=7) => HIDE_DARK,
                    (0..=2, 6..=7) => HIDE_PALE,
                    _ => hide(at),
                }
            } else if at.side() && at.depth() <= 3 && row == 9 {
                CAVITY
            } else {
                hide(at)
            }
        }
        RIGHT_TENDRIL | LEFT_TENDRIL => {
            if !at.front() {
                return None;
            }
            let out = if at.bone == RIGHT_TENDRIL { 15 - col } else { col };
            let up = 15 - row;
            if !frond(out, up) {
                return None;
            }
            return Some(speckle(if out + up > 17 { mix(FROND, GLOW, 0.5) } else { FROND }, at, 0.08));
        }
        _ => {
            // Heavy limbs, darker toward hands and feet.
            let k = row as f32 / at.size.y;
            if at.bottom() { HIDE_DARK } else { mix(hide(at), HIDE_DARK, (k - 0.55).max(0.0)) }
        }
    };
    Some(speckle(c, at, 0.09))
}

/// Soft patches that always glow: streaks under the jaw, down the arms to
/// the palms and round the shins.
fn bioluminescent(at: &At) -> Option<Rgba> {
    let (row, inset) = (at.row(), at.inset());
    let n = at.noise(0xB10);
    let a = match at.bone {
        HEAD if at.front() => match row {
            13..=14 if inset >= 2 && n > 0.25 => 78,
            4..=5 if (5..=6).contains(&inset) => 64,
            _ => return None,
        },
        RIGHT_ARM | LEFT_ARM => {
            if at.bottom() {
                104
            } else if row >= 20 && n > 0.62 - (row - 20) as f32 * 0.03 {
                60 + (row - 20) * 5
            } else {
                return None;
            }
        }
        RIGHT_LEG | LEFT_LEG if !at.top() && !at.bottom() && row >= 8 && n > 0.5 => 58,
        RIGHT_LEG | LEFT_LEG if at.bottom() && n > 0.5 => 80,
        _ => return None,
    };
    let [r, g, b] = GLOW;
    Some([r, g, b, a as u8])
}

/// One of the two sets of spots that pulse in turn.
fn spots(set: u32, at: &At) -> Option<Rgba> {
    if !matches!(at.bone, BODY | HEAD | RIGHT_ARM..=LEFT_LEG) || at.bone == BODY && at.front() && cavity(at) {
        return None;
    }
    // One spot in some of the cells of a coarse grid, small and cross-shaped.
    let [x, y] = at.texel;
    let (cx, cy) = (x.div_euclid(8), y.div_euclid(8));
    if hash(cx, cy, 0x590 + set) > 0.34 {
        return None;
    }
    let mid = |s: u32| 2 + (hash(cx, cy, s + set) * 4.0) as i32;
    let d = (x.rem_euclid(8) - mid(0x5A0)).abs() + (y.rem_euclid(8) - mid(0x5B0)).abs();
    match d {
        0 => Some(shade(GLOW_PALE, 1.0)),
        1 => Some(shade(GLOW, 1.0)),
        _ => None,
    }
}

fn heart_texel(at: &At) -> Option<Rgba> {
    if at.bone != BODY || !at.front() || !heart(at.row(), at.col()) {
        return None;
    }
    let core = (at.row() - 9).abs() + (at.col() - 9).abs() <= 2;
    Some(speckle(if core { GLOW_PALE } else { GLOW }, at, 0.06))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::WARDEN => paint_bones(img, BONES, texel),
        skins::WARDEN_BIOLUMINESCENT => paint_bones(img, BONES, bioluminescent),
        skins::WARDEN_HEART => paint_bones(img, BONES, heart_texel),
        _ => paint_bones(img, BONES, |at| spots(u32::from(t - skins::WARDEN_SPOTS), at)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use crate::entity::warden as w;
    use glam::DVec3;

    fn warden() -> Mob {
        let mut m = Mob::new(MobKind::Warden, DVec3::ZERO, 0.0);
        m.warden.as_deref_mut().unwrap().pose = w::STANDING;
        m.advance_walk(DVec3::ZERO);
        m
    }

    /// `WardenModel.createBodyLayer`'s numbers.
    #[test]
    fn the_warden_is_java_s_textured_model() {
        assert_nets(
            BONES,
            &[
                ([-9.0, -13.0, -4.0], [18.0, 21.0, 11.0], [0, 0]),
                ([-2.0, -11.0, -0.1], [9.0, 21.0, 0.0], [90, 11]),
                ([-7.0, -11.0, -0.1], [9.0, 21.0, 0.0], [90, 11]),
                ([-8.0, -16.0, -5.0], [16.0, 16.0, 10.0], [0, 32]),
                ([-16.0, -13.0, 0.0], [16.0, 16.0, 0.0], [52, 32]),
                ([0.0, -13.0, 0.0], [16.0, 16.0, 0.0], [58, 0]),
                ([-4.0, 0.0, -4.0], [8.0, 28.0, 8.0], [44, 50]),
                ([-4.0, 0.0, -4.0], [8.0, 28.0, 8.0], [0, 58]),
                ([-3.1, 0.0, -3.0], [6.0, 13.0, 6.0], [76, 48]),
                ([-2.9, 0.0, -3.0], [6.0, 13.0, 6.0], [76, 76]),
            ],
        );
        assert!(W_LEFT_RIBS[0].tex.unwrap().mirror && !W_RIGHT_RIBS[0].tex.unwrap().mirror);
    }

    /// Its layers: always the bioluminescence, one set of spots at a time,
    /// the tendrils and the heart only while they beat.
    #[test]
    fn its_glows_pulse_as_java_s() {
        let mut m = warden();
        let layers = |m: &Mob, time: f32| {
            let mut out: Vec<(Tex, usize, u8)> = Vec::new();
            glow(m, &pose(m, time, 1.0), time, 1.0, &mut |_, b| {
                assert!(b.emissive);
                match out.iter_mut().find(|l| l.0 == b.tex) {
                    Some(l) => l.1 += 1,
                    None => out.push((b.tex, 1, b.color[3])),
                }
            });
            out
        };
        // `cos(0) * 0.25` is 64 of 255; its opposite is clear.
        assert_eq!(layers(&m, 0.0), [(skins::WARDEN_BIOLUMINESCENT, 5, 255), (skins::WARDEN_SPOTS, 6, 64)]);
        let half = PI / 0.045 / 20.0;
        assert_eq!(layers(&m, half)[1], (skins::WARDEN_SPOTS + 1, 6, 64));
        let quarter = half / 2.0;
        assert_eq!(layers(&m, quarter).len(), 1, "both faded out between");
        m.anim.monster.tendril = [10, 9];
        m.anim.monster.heart = [6, 5];
        let beating = layers(&m, quarter);
        assert_eq!(beating[1], (skins::WARDEN, 2, 230), "the tendrils at 9 tenths");
        assert_eq!(beating[2], (skins::WARDEN_HEART, 1, 128), "the heart at half");
    }

    /// `animateWalk` and the tendrils' twitch, by hand, and each pose's own
    /// keyframes: an emerging warden starts underground.
    #[test]
    fn it_walks_twitches_and_rises() {
        let mut m = warden();
        let rest = pose(&m, 0.0, 1.0);
        let leg = |p: &Parts, b| (p[find(p, b).unwrap()].rot * Vec3::NEG_Y).z;
        (m.limb_phase, m.limb_amp) = (0.0, 1.0);
        let walk = pose(&m, 0.0, 1.0);
        // Java's +0.5 xRot swings the left leg's foot back.
        assert!((leg(&walk, W_LEFT_LEG) + 0.5f32.sin()).abs() < 1e-4, "{}", leg(&walk, W_LEFT_LEG));
        assert!((leg(&walk, W_RIGHT_LEG) - 0.5f32.sin()).abs() < 1e-4);
        m.limb_amp = 0.0;
        m.anim.monster.tendril = [10, 10];
        let twitching = pose(&m, 0.0, 1.0);
        let tendril = |p: &Parts| p[find(p, W_LEFT_TENDRIL).unwrap()].rot;
        assert!((tendril(&twitching).angle_between(tendril(&rest)) - PI * 0.1).abs() < 1e-3);
        for (state, down) in [(w::EMERGING, true), (w::ROARING, false), (w::SNIFFING, false)] {
            let mut m = warden();
            m.warden.as_deref_mut().unwrap().pose = state;
            for _ in 0..if down { 1 } else { 25 } {
                m.advance_walk(DVec3::ZERO);
            }
            let p = pose(&m, m.age_in_ticks(1.0) / 20.0, 1.0);
            let head = |p: &Parts| p[find(p, W_HEAD).unwrap()];
            if down {
                assert!(head(&p).pivot.y < 0.0, "{}", head(&p).pivot);
            } else {
                assert!(head(&p).rot.angle_between(head(&rest).rot) > 0.15, "{state}");
            }
        }
    }

    #[test]
    fn its_hide_is_solid_and_its_glow_is_not() {
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            for c in [W_BODY, W_HEAD, W_RIGHT_ARM, W_LEFT_ARM, W_RIGHT_LEG, W_LEFT_LEG] {
                assert_eq!(opaque(skins::WARDEN, &c[0], face), 1.0, "{face:?}");
                for t in [skins::WARDEN_SPOTS, skins::WARDEN_SPOTS + 1] {
                    assert!(opaque(t, &c[0], face) < 0.3, "spots, not a coat");
                }
            }
            for c in [W_RIGHT_RIBS, W_LEFT_RIBS, W_RIGHT_TENDRIL, W_LEFT_TENDRIL] {
                let k = opaque(skins::WARDEN, &c[0], face);
                if face == Face::North { assert!((0.1..0.35).contains(&k), "{k}") } else { assert_eq!(k, 0.0) }
            }
            let heart = opaque(skins::WARDEN_HEART, &W_BODY[0], face);
            if face == Face::North { assert!((0.05..0.15).contains(&heart), "{heart}") } else { assert_eq!(heart, 0.0) }
        }
        assert_eq!(opaque(skins::WARDEN_BIOLUMINESCENT, &W_LEFT_ARM[0], Face::Up), 1.0, "its palms");
        assert_eq!(opaque(skins::WARDEN_BIOLUMINESCENT, &W_BODY[0], Face::North), 0.0);
    }
}
