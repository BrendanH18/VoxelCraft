//! v1.14 Track 11: the creaking on Java 26.4.1's `CreakingModel` (64 × 64):
//! a lopsided figure of pale oak with a splintered crown and branching
//! twigs, its eyes a layer at full brightness while it is awake or
//! flickering as it tears apart.

use super::super::keyframes::{Anim, Pos, Rot, Scale, ch, l};
use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::entity::mob_anim::monsters::state;

const ZERO: [f32; 3] = [0.0; 3];
const BONE_ROOT: usize = 0;
const UPPER_BODY: usize = 1;
const HEAD: usize = 2;
const RIGHT_ARM: usize = 5;
const LEFT_ARM: usize = 6;
const LEFT_LEG: usize = 7;
const RIGHT_LEG: usize = 8;

include!("../keyframe_defs/creaking.rs");

static C_HEAD: &[Cuboid] = &[
    jtex([-3.0, -10.0, -3.0], [6.0, 10.0, 6.0], [0, 0]),
    jtex([-3.0, -13.0, -3.0], [6.0, 3.0, 6.0], [28, 31]),
    jtex([3.0, -13.0, 0.0], [9.0, 14.0, 0.0], [12, 40]),
    jtex([-12.0, -14.0, 0.0], [9.0, 14.0, 0.0], [34, 12]),
];
/// The eyes layer: the head again with `creaking_eyes`, a hair larger.
pub(in crate::entity::model) static EYE_BOXES: &[Cuboid] =
    &[jtexg([-3.0, -10.0, -3.0], [6.0, 10.0, 6.0], 0.02, [0, 0])];
static C_BODY: &[Cuboid] =
    &[jtex([0.0, -3.0, -3.0], [6.0, 13.0, 5.0], [0, 16]), jtex([-6.0, -4.0, -3.0], [6.0, 7.0, 5.0], [24, 0])];
static C_RIGHT_ARM: &[Cuboid] =
    &[jtex([-2.0, -1.5, -1.5], [3.0, 21.0, 3.0], [22, 13]), jtex([-2.0, 19.5, -1.5], [3.0, 4.0, 3.0], [46, 0])];
static C_LEFT_ARM: &[Cuboid] = &[
    jtex([0.0, -1.0, -1.5], [3.0, 16.0, 3.0], [30, 40]),
    jtex([0.0, -5.0, -1.5], [3.0, 4.0, 3.0], [52, 12]),
    jtex([0.0, 15.0, -1.5], [3.0, 4.0, 3.0], [52, 19]),
];
static C_LEFT_LEG: &[Cuboid] =
    &[jtex([-1.5, 0.0, -1.5], [3.0, 16.0, 3.0], [42, 40]), jtex([-1.5, 15.7, -4.5], [5.0, 0.0, 9.0], [45, 55])];
static C_RIGHT_LEG: &[Cuboid] = &[
    jtex([-3.0, -1.5, -1.5], [3.0, 19.0, 3.0], [0, 34]),
    jtex([-5.0, 17.2, -4.5], [5.0, 0.0, 9.0], [45, 46]),
    jtex([-3.0, -4.5, -1.5], [3.0, 3.0, 3.0], [12, 34]),
];

pub(in crate::entity::model) static BONES: &[Bone] = &[
    bone(&[], ROOT, [0.0, 24.0, 0.0], ZERO),
    bone(&[], BONE_ROOT as u8, [-1.0, -19.0, 0.0], ZERO),
    bone(C_HEAD, UPPER_BODY as u8, [-3.0, -11.0, 0.0], ZERO),
    bone(EYE_BOXES, HEAD as u8, ZERO, ZERO),
    bone(C_BODY, UPPER_BODY as u8, [0.0, -7.0, 1.0], ZERO),
    bone(C_RIGHT_ARM, UPPER_BODY as u8, [-7.0, -9.5, 1.5], ZERO),
    bone(C_LEFT_ARM, UPPER_BODY as u8, [6.0, -9.0, 0.5], ZERO),
    bone(C_LEFT_LEG, BONE_ROOT as u8, [1.5, -16.0, 0.5], ZERO),
    bone(C_RIGHT_LEG, BONE_ROOT as u8, [-1.0, -17.5, 0.5], ZERO),
];

/// Whether its eyes are lit: awake, or in a flicker of its death
/// (`CreakingRenderState.eyesGlowing`).
fn lit(m: &Mob) -> bool {
    m.creaking.as_ref().is_some_and(|s| if s.teardown > 0.0 { m.anim.monster.eyes_glowing } else { s.active })
}

/// `CreakingModel.setupAnim`: its head's look, its walk while nobody holds
/// it still, then its attack, its flinch from a blow it shrugs off and its
/// twitching as it tears apart.
pub(in crate::entity::model) fn pose(m: &Mob, alpha: f32) -> Parts {
    let mut r = Rig::new(BONES);
    r.look(HEAD, m);
    if m.creaking.as_ref().is_none_or(|s| s.can_move) {
        CREAKING_WALK.apply_walk(&mut r, m.limb_phase, m.limb_amp, 1.0, 1.0);
    }
    for (i, anim) in [
        (state::CREAKING_ATTACK, &CREAKING_ATTACK),
        (state::CREAKING_INVULNERABLE, &CREAKING_INVULNERABLE),
        (state::CREAKING_DEATH, &CREAKING_DEATH),
    ] {
        if let Some(ticks) = m.animation_ticks(i, alpha) {
            anim.apply(&mut r, ticks);
        }
    }
    r.shown[HEAD + 1] = lit(m);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::CREAKING));
    if let Some(i) = find(&p, EYE_BOXES) {
        p.data[i].skin = skins::Skin::one(skins::CREAKING_EYES);
    }
    p
}

// ---------------------------------------------------------------- art

const BARK: Rgb = [100, 88, 84];
const BARK_PALE: Rgb = [128, 115, 110];
const BARK_DARK: Rgb = [74, 63, 61];
const CRACK: Rgb = [42, 34, 35];
const HEARTWOOD: Rgb = [204, 182, 178];
const LICHEN: Rgb = [122, 134, 116];
const EYE_DULL: Rgb = [214, 104, 32];
const EYE_GLOW: Rgb = [255, 140, 28];
const EYE_CORE: Rgb = [255, 214, 110];
const TWIG: Rgb = [84, 73, 70];

/// Bark: long streaks down the grain with cracks between them, and lichen
/// in patches on all but its head.
fn bark(at: &At, across: i32, down: i32) -> Rgb {
    let [x, y] = at.texel;
    let patch = hash(x / 3, y / 3, 0xC50) + down as f32 * 0.012;
    if at.bone != HEAD && patch > 0.68 && at.noise(0xC51) < 0.55 {
        return if at.noise(0xC52) > 0.6 { mix(LICHEN, BARK, 0.4) } else { LICHEN };
    }
    let strand = hash(across, at.bone as i32 * 7 + at.cube as i32, 0xC4E);
    let streak = hash(across, down / 4 + at.bone as i32 * 5, 0xC4F);
    if strand < 0.3 && streak < 0.72 {
        if streak < 0.25 { CRACK } else { BARK_DARK }
    } else if streak > 0.74 {
        BARK_PALE
    } else {
        BARK
    }
}

/// One small eye and one wide one, at different heights on the head's
/// front, and a crooked slit of a mouth (ten texels in all).
fn eye(at: &At) -> bool {
    at.front() && matches!((at.row(), at.col()), (3, 0 | 1) | (4, 1) | (3, 5) | (4, 3..=5) | (8, 1 | 2) | (7, 3))
}

fn texel(at: &At) -> Option<Rgba> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let across = if at.side() { depth } else { col };
    let torn = |keep: f32| {
        // Splinters: each column stands to its own height.
        hash(across, i32::from(at.side()) + i32::from(at.back()) * 2, 0x5B1 + at.bone as u32 * 8 + at.cube as u32)
            < keep
    };
    let c = match (at.bone, at.cube) {
        (HEAD, 0) => {
            if eye(at) {
                EYE_DULL
            } else if at.front() && (row == 2 && col != 2 || row == 5 && col > 2 || row == 9 && (1..=4).contains(&col))
            {
                // Splits in the bark over its eyes and under its mouth.
                CRACK
            } else {
                bark(at, across, row)
            }
        }
        (HEAD, 1) => {
            // The crown's broken splinters.
            if at.top() || at.bottom() {
                return None;
            }
            let tall = (hash(across, i32::from(at.side()) * 3 + i32::from(at.back()), 0x5B0) * 4.4) as i32;
            if row < 3 - tall {
                return None;
            }
            if row == 3 - tall { HEARTWOOD } else { bark(at, across, row) }
        }
        (HEAD, side) => {
            // Bare twigs growing out of either side of the crown.
            if !at.front() {
                return None;
            }
            let out = if side == 2 { col } else { 8 - col };
            let low = 13 - row;
            let stem = out == (low - 3).max(0) / 2 + 1 && (3..=11).contains(&low) || low == 3 && out <= 1;
            let fork = low == 6 && (3..=5).contains(&out)
                || low == 7 && out == 6
                || low == 9 && (5..=6).contains(&out)
                || low == 10 && out == 7;
            if !(stem || fork) {
                return None;
            }
            TWIG
        }
        (RIGHT_LEG, 1) | (LEFT_LEG, 1) => {
            // Roots spread flat on the ground.
            if !at.top() {
                return None;
            }
            let toe = [0, 2, 4].contains(&col) && depth != 8 || (3..=6).contains(&depth) && col != 4;
            let short = col == 2 && depth == 0 || col == 0 && depth < 2;
            if !toe || short {
                return None;
            }
            BARK_DARK
        }
        (RIGHT_ARM, 1) | (LEFT_ARM, 2) => {
            // Splintered fingers.
            if at.top() || at.bottom() || row > 0 && !torn(if row < 3 { 0.7 } else { 0.4 }) {
                return None;
            }
            if row == 3 { HEARTWOOD } else { bark(at, across, row) }
        }
        (LEFT_ARM, 1) | (RIGHT_LEG, 2) => {
            // Snapped ends over the shoulder and the hip.
            let rows = at.size.y.round() as i32;
            if at.top() || at.bottom() || row < rows - 1 && !torn(if row == 0 { 0.35 } else { 0.7 }) {
                return None;
            }
            if row == 0 { HEARTWOOD } else { bark(at, across, row) }
        }
        _ => {
            if at.top() || at.bottom() {
                // Growth rings where the wood is cut through.
                let ring = at.inset().min(depth.min(at.size.z.round() as i32 - 1 - depth));
                if ring == 0 { BARK } else { mix(HEARTWOOD, BARK, if ring % 2 == 0 { 0.4 } else { 0.0 }) }
            } else {
                bark(at, across, row)
            }
        }
    };
    Some(speckle(c, at, 0.07))
}

fn eyes_texel(at: &At) -> Option<Rgba> {
    (at.bone == HEAD + 1 && eye(at))
        .then(|| shade(if matches!((at.row(), at.col()), (3, 1) | (4, 4)) { EYE_CORE } else { EYE_GLOW }, 1.0))
}

pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::CREAKING_EYES {
        paint_bones(img, BONES, eyes_texel);
    } else {
        paint_bones(img, BONES, texel);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// `CreakingModel.createBodyLayer`'s numbers.
    #[test]
    fn the_creaking_is_java_s_textured_model() {
        assert_nets(
            BONES,
            &[
                ([-3.0, -10.0, -3.0], [6.0, 10.0, 6.0], [0, 0]),
                ([-3.0, -13.0, -3.0], [6.0, 3.0, 6.0], [28, 31]),
                ([3.0, -13.0, 0.0], [9.0, 14.0, 0.0], [12, 40]),
                ([-12.0, -14.0, 0.0], [9.0, 14.0, 0.0], [34, 12]),
                ([-3.0, -10.0, -3.0], [6.0, 10.0, 6.0], [0, 0]),
                ([0.0, -3.0, -3.0], [6.0, 13.0, 5.0], [0, 16]),
                ([-6.0, -4.0, -3.0], [6.0, 7.0, 5.0], [24, 0]),
                ([-2.0, -1.5, -1.5], [3.0, 21.0, 3.0], [22, 13]),
                ([-2.0, 19.5, -1.5], [3.0, 4.0, 3.0], [46, 0]),
                ([0.0, -1.0, -1.5], [3.0, 16.0, 3.0], [30, 40]),
                ([0.0, -5.0, -1.5], [3.0, 4.0, 3.0], [52, 12]),
                ([0.0, 15.0, -1.5], [3.0, 4.0, 3.0], [52, 19]),
                ([-1.5, 0.0, -1.5], [3.0, 16.0, 3.0], [42, 40]),
                ([-1.5, 15.7, -4.5], [5.0, 0.0, 9.0], [45, 55]),
                ([-3.0, -1.5, -1.5], [3.0, 19.0, 3.0], [0, 34]),
                ([-5.0, 17.2, -4.5], [5.0, 0.0, 9.0], [45, 46]),
                ([-3.0, -4.5, -1.5], [3.0, 3.0, 3.0], [12, 34]),
            ],
        );
    }

    /// Asleep its eyes are dark, awake they glow, and torn down they
    /// flicker while it twitches and sags forward.
    #[test]
    fn its_eyes_glow_awake_and_flicker_as_it_falls() {
        let mut m = Mob::new(MobKind::Creaking, DVec3::ZERO, 0.0);
        let glows = |m: &Mob| find(&pose(m, 1.0), EYE_BOXES).is_some();
        assert!(!glows(&m));
        m.creaking.as_mut().unwrap().active = true;
        assert!(glows(&m));
        let whole = pose(&m, 1.0);
        m.creaking.as_mut().unwrap().teardown = 2.0;
        let mut seen = [false; 2];
        for _ in 0..40 {
            m.advance_walk(DVec3::ZERO);
            seen[usize::from(glows(&m))] = true;
        }
        assert_eq!(seen, [true, true], "lit and dark by turns");
        let fallen = pose(&m, 1.0);
        let arm = |p: &Parts| p[find(p, C_RIGHT_ARM).unwrap()].pivot;
        assert!((arm(&fallen) - arm(&whole)).length() > 1.5, "{} {}", arm(&fallen), arm(&whole));
    }

    /// Watched, it stops mid-stride.
    #[test]
    fn a_watched_creaking_holds_still() {
        let mut m = Mob::new(MobKind::Creaking, DVec3::ZERO, 0.0);
        let rest = pose(&m, 1.0);
        (m.limb_phase, m.limb_amp) = (9.0, 0.6);
        m.creaking.as_mut().unwrap().can_move = false;
        let leg = |p: &Parts| p[find(p, C_LEFT_LEG).unwrap()].rot;
        assert_eq!(leg(&pose(&m, 1.0)), leg(&rest));
        m.creaking.as_mut().unwrap().can_move = true;
        assert!(leg(&pose(&m, 1.0)).angle_between(leg(&rest)) > 0.05);
    }

    #[test]
    fn its_limbs_are_solid_and_its_ends_torn() {
        let t = skins::CREAKING;
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            for c in
                [&C_HEAD[0], &C_BODY[0], &C_BODY[1], &C_RIGHT_ARM[0], &C_LEFT_ARM[0], &C_LEFT_LEG[0], &C_RIGHT_LEG[0]]
            {
                assert_eq!(opaque(t, c, face), 1.0, "{face:?}");
            }
            let flat = matches!(face, Face::Down | Face::Up);
            for c in [&C_HEAD[1], &C_RIGHT_ARM[1], &C_LEFT_ARM[1], &C_LEFT_ARM[2], &C_RIGHT_LEG[2]] {
                let k = opaque(t, c, face);
                if flat { assert_eq!(k, 0.0) } else { assert!((0.2..0.95).contains(&k), "{face:?} {k}") }
            }
            for c in [&C_HEAD[2], &C_HEAD[3]] {
                let k = opaque(t, c, face);
                if face == Face::North { assert!((0.08..0.2).contains(&k), "{k}") } else { assert_eq!(k, 0.0) }
            }
            for c in [&C_LEFT_LEG[1], &C_RIGHT_LEG[1]] {
                let k = opaque(t, c, face);
                if face == Face::Down {
                    assert!((0.3..0.8).contains(&k), "{k}")
                } else {
                    assert_eq!(k, 0.0, "{face:?}")
                }
            }
            let eyes = opaque(skins::CREAKING_EYES, &EYE_BOXES[0], face);
            assert_eq!(eyes, if face == Face::North { 10.0 / 60.0 } else { 0.0 });
        }
    }
}
