//! v1.14 Track 11: the breeze on Java 26.4.1's `BreezeModel`: a head with
//! three rods circling below it (32 × 32), `BreezeEyesLayer`'s eyes at full
//! brightness, and `BreezeWindLayer`'s funnel of wind (128 × 128), blended,
//! lit but unshaded, its texture sliding round.

use super::super::keyframes::{Anim, Pos, Rot, Scale, c, ch, l};
use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::entity::mob_anim::monsters::state;
use skins::blended::{Blend, Mode};

const ZERO: [f32; 3] = [0.0; 3];
const BODY: usize = 0;
const RODS: usize = 1;
const HEAD: usize = 5;
const EYES: usize = 6;
const WIND_BODY: usize = 7;
const WIND_BOTTOM: usize = 8;
const WIND_MID: usize = 9;
const WIND_TOP: usize = 10;

include!("../keyframe_defs/breeze.rs");

static B_ROD: &[Cuboid] = &[jtex([-1.0, 0.0, -3.0], [2.0, 8.0, 2.0], [0, 17])];
static B_HEAD: &[Cuboid] =
    &[jtex([-5.0, -5.0, -4.2], [10.0, 3.0, 4.0], [4, 24]), jtex([-4.0, -8.0, -4.0], [8.0; 3], [0, 0])];
/// `BreezeEyesLayer`: the head again with `breeze_eyes`, a hair larger.
pub(in crate::entity::model) static EYE_BOXES: &[Cuboid] =
    &[jtexg([-5.0, -5.0, -4.2], [10.0, 3.0, 4.0], 0.02, [4, 24]), jtexg([-4.0, -8.0, -4.0], [8.0; 3], 0.02, [0, 0])];
static B_WIND_BOTTOM: &[Cuboid] = &[jtex([-2.5, -7.0, -2.5], [5.0, 7.0, 5.0], [1, 83])];
static B_WIND_MID: &[Cuboid] = &[
    jtex([-6.0, -6.0, -6.0], [12.0, 6.0, 12.0], [74, 28]),
    jtex([-4.0, -6.0, -4.0], [8.0, 6.0, 8.0], [78, 32]),
    jtex([-2.5, -6.0, -2.5], [5.0, 6.0, 5.0], [49, 71]),
];
static B_WIND_TOP: &[Cuboid] = &[
    jtex([-9.0, -8.0, -9.0], [18.0, 8.0, 18.0], [0, 0]),
    jtex([-6.0, -8.0, -6.0], [12.0, 8.0, 12.0], [6, 6]),
    jtex([-2.5, -8.0, -2.5], [5.0, 8.0, 5.0], [105, 57]),
];

/// `createBaseMesh`: the body's parts, then the wind's (Java's own four
/// decimals).
#[allow(clippy::approx_constant)]
pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[], ROOT, ZERO, ZERO),
    bone(&[], 0, [0.0, 8.0, 0.0], ZERO),
    bone(B_ROD, 1, [2.5981, -3.0, 1.5], [-2.7489, -1.0472, 3.1416]),
    bone(B_ROD, 1, [-2.5981, -3.0, 1.5], [-2.7489, 1.0472, 3.1416]),
    bone(B_ROD, 1, [0.0, -3.0, -3.0], [0.3927, 0.0, 0.0]),
    bone(B_HEAD, 0, [0.0, 4.0, 0.0], ZERO),
    bone(EYE_BOXES, HEAD as u8, ZERO, ZERO),
    bone(&[], ROOT, ZERO, ZERO),
    bone(B_WIND_BOTTOM, WIND_BODY as u8, [0.0, 24.0, 0.0], ZERO),
    bone(B_WIND_MID, WIND_BOTTOM as u8, [0.0, -7.0, 0.0], ZERO),
    bone(B_WIND_TOP, WIND_MID as u8, [0.0, -6.0, 0.0], ZERO),
];

/// `BreezeModel.setupAnim`: its idle, shoot, slide, slide back, inhale and
/// long jump, each from its own start.
fn rig(m: &Mob, alpha: f32) -> Rig {
    let mut r = Rig::new(BONES);
    let idle = m.anim.idle_start.map(|start| (m.age_in_ticks(alpha) - start as f32).max(0.0));
    if let Some(ticks) = idle {
        IDLE.apply(&mut r, ticks);
    }
    for (i, anim) in [
        (state::BREEZE_SHOOT, &SHOOT),
        (state::BREEZE_SLIDE, &SLIDE),
        (state::BREEZE_SLIDE_BACK, &SLIDE_BACK),
        (state::BREEZE_INHALE, &INHALE),
        (state::BREEZE_JUMP, &JUMP),
    ] {
        if let Some(ticks) = m.animation_ticks(i, alpha) {
            anim.apply(&mut r, ticks);
        }
    }
    r
}

pub(in crate::entity::model) fn pose(m: &Mob, alpha: f32) -> Parts {
    let mut r = rig(m, alpha);
    r.shown[WIND_BODY] = false;
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::BREEZE));
    if let Some(i) = find(&p, EYE_BOXES) {
        p.data[i].skin = skins::Skin::one(skins::BREEZE_EYES);
    }
    p
}

/// `BreezeWindLayer`: the wind, its texture `ageInTicks * 0.02` of its
/// width round.
pub(super) fn wind(m: &Mob, time: f32, alpha: f32, draw: &mut dyn FnMut(&Part, &Blend)) {
    let mut r = rig(m, alpha);
    r.shown[BODY] = false;
    let slide = (age_ticks(time) * 0.02) % 1.0;
    let layer = Blend { shaded: false, scroll: [slide, 0.0], ..Blend::new(skins::BREEZE_WIND, Mode::Over) };
    for part in r.parts().iter() {
        draw(part, &layer);
    }
}

// ---------------------------------------------------------------- art

const FACE: Rgb = [136, 150, 214];
const FACE_DARK: Rgb = [96, 104, 178];
const FACE_PALE: Rgb = [188, 202, 240];
const BROW: Rgb = [74, 78, 150];
const ROD: Rgb = [116, 142, 214];
const ROD_LIGHT: Rgb = [206, 224, 248];
const ROD_DARK: Rgb = [72, 78, 156];
const EYE: Rgb = [196, 224, 255];
const EYE_CORE: Rgb = [255, 255, 255];

/// Two wide eyes slanting up from the nose, on the head's front.
fn eye(at: &At) -> bool {
    let (row, inset) = (at.row(), at.inset());
    at.cube == 1 && at.front() && (row == 3 && inset == 1 || row == 4 && (1..=2).contains(&inset))
}

/// The brow that sweeps round the head like a gust: its rows reach
/// further back the higher they are.
fn brow(at: &At) -> bool {
    let (row, depth, inset) = (at.row(), at.depth(), at.inset());
    if at.front() {
        return row == 0 && inset <= 3 || row == 1 && inset <= 2 && inset != 1 || row == 2 && inset == 0;
    }
    at.side() && (row == 0 && depth != 2 || row == 1 && depth <= 1)
}

fn texel(at: &At) -> Option<Rgba> {
    if (RODS + 1..HEAD).contains(&at.bone) {
        // The rods are turned about: paint by their net.
        let (face, x, y) = net_face(&B_ROD[0], at.texel);
        let c = match (face, y) {
            (skins::Face::Down | skins::Face::Up, _) | (_, 0 | 7) => ROD_LIGHT,
            (_, 1 | 6) => ROD_DARK,
            _ if (x + y) % 3 == 0 => mix(ROD, ROD_LIGHT, 0.5),
            _ => ROD,
        };
        return Some(speckle(c, at, 0.05));
    }
    if at.bone != HEAD {
        return None;
    }
    if at.cube == 0 {
        return brow(at).then(|| speckle(if at.row() == 0 { FACE_PALE } else { BROW }, at, 0.06));
    }
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    // Bands of wind wound round the head.
    let around = if at.side() { depth } else { col };
    let c = if eye(at) {
        EYE
    } else if at.front() && row == 6 && (3..=4).contains(&col) {
        BROW
    } else if at.top() {
        let ring = at.inset().min(depth.min(7 - depth));
        if ring % 2 == 0 { FACE_PALE } else { FACE }
    } else if at.bottom() {
        FACE_DARK
    } else if (row * 3 + around).rem_euclid(9) < 2 {
        FACE_PALE
    } else {
        mix(FACE, FACE_DARK, row as f32 / 9.0)
    };
    Some(speckle(c, at, 0.05))
}

fn eyes_texel(at: &At) -> Option<Rgba> {
    (at.bone == EYES && eye(at)).then(|| shade(if at.row() == 4 && at.inset() == 2 { EYE_CORE } else { EYE }, 1.0))
}

/// The rows of `breeze_wind` the funnel's sides lie on: first row, rows,
/// and which box they belong to, for its strength.
const BANDS: [(i32, i32, f32); 5] = [(18, 8, 1.0), (40, 6, 1.0), (62, 8, 0.8), (76, 6, 0.8), (88, 7, 1.0)];

/// Streaks of air round the whole sheet, so that they meet themselves as it
/// slides past its edge: each a thin arc rising along its length.
fn paint_wind(img: &mut Image) {
    for (band, (top, rows, strength)) in BANDS.into_iter().enumerate() {
        for x in 0..128i32 {
            for y in 0..rows {
                let seed = 0xB3 + band as u32;
                // Streaks of 16 to 32 texels on slanting lines.
                let line = (y * 16 + x).div_euclid(16);
                let along = (y * 16 + x).rem_euclid(16);
                let wrap = line.rem_euclid(8 + rows);
                let gap = hash(wrap, y % 3, seed) < 0.42;
                let edge = if y == rows - 1 || y == 0 { 0.15 } else { 0.0 };
                let grain = hash((x / 3).rem_euclid(43), y, seed ^ 0x77);
                let on = !gap && grain > 0.3 + edge || grain > 0.93;
                if !on {
                    continue;
                }
                let fade = 1.0 - (along as f32 - 7.5).abs() / 24.0;
                let light = hash(x / 2, y, seed ^ 0x1D);
                let c = mix([176, 196, 240], [240, 246, 255], light);
                let a = (103.0 + 72.0 * fade * strength).min(175.0);
                img.set(x, top + y, [c[0], c[1], c[2], a as u8]);
            }
        }
    }
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::BREEZE => paint_bones(img, BONES, texel),
        skins::BREEZE_EYES => paint_bones(img, BONES, eyes_texel),
        _ => paint_wind(img),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::breeze::Pose;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// `BreezeModel.createBaseMesh`'s numbers.
    #[test]
    fn the_breeze_is_java_s_textured_model() {
        let rod = ([-1.0, 0.0, -3.0], [2.0, 8.0, 2.0], [0, 17]);
        let head = [([-5.0, -5.0, -4.2], [10.0, 3.0, 4.0], [4, 24]), ([-4.0, -8.0, -4.0], [8.0; 3], [0, 0])];
        assert_nets(
            BONES,
            &[
                rod,
                rod,
                rod,
                head[0],
                head[1],
                head[0],
                head[1],
                ([-2.5, -7.0, -2.5], [5.0, 7.0, 5.0], [1, 83]),
                ([-6.0, -6.0, -6.0], [12.0, 6.0, 12.0], [74, 28]),
                ([-4.0, -6.0, -4.0], [8.0, 6.0, 8.0], [78, 32]),
                ([-2.5, -6.0, -2.5], [5.0, 6.0, 5.0], [49, 71]),
                ([-9.0, -8.0, -9.0], [18.0, 8.0, 18.0], [0, 0]),
                ([-6.0, -8.0, -6.0], [12.0, 8.0, 12.0], [6, 6]),
                ([-2.5, -8.0, -2.5], [5.0, 8.0, 5.0], [105, 57]),
            ],
        );
        let p = pose(&Mob::new(MobKind::Breeze, DVec3::ZERO, 0.0), 1.0);
        // Its head's middle is 24 pixels up, over the 21 of wind.
        assert!((p[3].pivot.y - 20.0).abs() < 1e-4, "{}", p[3].pivot);
        assert_eq!(p[4].skin, skins::Skin::one(skins::BREEZE_EYES));
    }

    /// The wind is three nested tiers standing on the ground, blended,
    /// unshaded and sliding `ageInTicks * 0.02` round.
    #[test]
    fn the_wind_slides_round_three_tiers() {
        let m = Mob::new(MobKind::Breeze, DVec3::ZERO, 0.0);
        let mut drawn = Vec::new();
        wind(&m, 0.5, 1.0, &mut |p, b| drawn.push((p.pivot, p.boxes.len(), *b)));
        assert_eq!(drawn.iter().map(|d| (d.0.y.round(), d.1)).collect::<Vec<_>>(), [(0.0, 1), (7.0, 3), (13.0, 3)]);
        for (_, _, b) in &drawn {
            assert!((b.scroll[0] - 0.2).abs() < 1e-5 && b.scroll[1] == 0.0, "10 ticks in");
            assert!(!b.shaded && !b.emissive && b.tex == skins::BREEZE_WIND);
        }
    }

    /// Each pose runs its own keyframes from when it began: a jump's
    /// inhale draws the head down, a slide leans the body.
    #[test]
    fn its_poses_play_java_s_keyframes() {
        let at = |pose_: Pose, ticks: usize| {
            let mut m = Mob::new(MobKind::Breeze, DVec3::ZERO, 0.0);
            m.advance_walk(DVec3::ZERO);
            m.breeze.as_mut().unwrap().pose = pose_;
            for _ in 0..ticks {
                m.advance_walk(DVec3::ZERO);
            }
            pose(&m, 1.0)
        };
        let still = at(Pose::Standing, 8);
        for other in [Pose::Inhaling, Pose::Shooting, Pose::Sliding, Pose::LongJumping] {
            let p = at(other, 8);
            let moved = (0..4).map(|i| (p[i].pivot - still[i].pivot).length() + p[i].rot.angle_between(still[i].rot));
            assert!(moved.fold(0.0, f32::max) > 0.2, "{other:?} holds still");
        }
    }

    /// The head is solid, its brow a cut-out sweep; the wind's sides are
    /// streaks and its ends clear.
    #[test]
    fn the_wind_is_streaks() {
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            let flat = matches!(face, Face::Down | Face::Up);
            assert_eq!(opaque(skins::BREEZE, &B_HEAD[1], face), 1.0);
            assert_eq!(opaque(skins::BREEZE, &B_ROD[0], face), 1.0);
            let brow = opaque(skins::BREEZE, &B_HEAD[0], face);
            if matches!(face, Face::West | Face::North | Face::East) {
                assert!((0.25..0.6).contains(&brow), "{face:?} {brow}");
            } else {
                assert_eq!(brow, 0.0, "{face:?}");
            }
            for c in B_WIND_BOTTOM.iter().chain(B_WIND_MID).chain(B_WIND_TOP) {
                let k = opaque(skins::BREEZE_WIND, c, face);
                if flat { assert_eq!(k, 0.0) } else { assert!((0.1..0.9).contains(&k), "{face:?} {k}") }
            }
            let eyes = opaque(skins::BREEZE_EYES, &EYE_BOXES[1], face);
            assert_eq!(eyes, if face == Face::North { 6.0 / 64.0 } else { 0.0 });
        }
    }
}
