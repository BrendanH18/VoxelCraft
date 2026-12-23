//! v1.14 Track 10: the ravager on Java 26.4.1's textured `RavagerModel`
//! (128 × 128): a great head hung low on its neck, horned and tusked, over
//! a deep chest, a rump and four long legs, saddled for the illagers that
//! ride it.
//!
//! `RavagerModel.setupAnim`: the legs swing at `0.4 * speed`; a bite
//! throws the neck forward by up to 12 pixels (a cubed triangle wave over
//! its 10 ticks) and snaps the jaw; stunned, the neck droops and sways; a
//! roar drops the jaw. The counters run down with the partial tick, as
//! `RavagerRenderer` reads them.

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex};
use super::*;

const NECK: usize = 0;
const HEAD: usize = 1;
const RIGHT_HORN: usize = 2;
const LEFT_HORN: usize = 3;
const MOUTH: usize = 4;
const BODY: usize = 5;
const RIGHT_HIND: usize = 6;
const LEFT_HIND: usize = 7;
const RIGHT_FRONT: usize = 8;
const LEFT_FRONT: usize = 9;
const ZERO: [f32; 3] = [0.0; 3];
/// The horns' lean (63 degrees).
const HORN: [f32; 3] = [1.099_557_4, 0.0, 0.0];

static R_NECK: &[Cuboid] = &[jtex([-5.0, -1.0, -18.0], [10.0, 10.0, 18.0], [68, 73])];
/// The head and the nose.
static R_HEAD: &[Cuboid] =
    &[jtex([-8.0, -20.0, -14.0], [16.0, 20.0, 16.0], [0, 0]), jtex([-2.0, -6.0, -18.0], [4.0, 8.0, 4.0], [0, 0])];
static R_RIGHT_HORN: &[Cuboid] = &[jtex([0.0, -14.0, -2.0], [2.0, 14.0, 4.0], [74, 55])];
static R_LEFT_HORN: &[Cuboid] = &[jtex([0.0, -14.0, -2.0], [2.0, 14.0, 4.0], [74, 55]).mirrored()];
static R_MOUTH: &[Cuboid] = &[jtex([-8.0, 0.0, -16.0], [16.0, 3.0, 16.0], [0, 36])];
/// The chest and the rump, laid on their fronts.
static R_BODY: &[Cuboid] =
    &[jtex([-7.0, -10.0, -7.0], [14.0, 16.0, 20.0], [0, 55]), jtex([-6.0, 6.0, -7.0], [12.0, 13.0, 18.0], [0, 91])];
static R_RIGHT_HIND: &[Cuboid] = &[jtex([-4.0, 0.0, -4.0], [8.0, 37.0, 8.0], [96, 0])];
static R_LEFT_HIND: &[Cuboid] = &[jtex([-4.0, 0.0, -4.0], [8.0, 37.0, 8.0], [96, 0]).mirrored()];
static R_RIGHT_FRONT: &[Cuboid] = &[jtex([-4.0, 0.0, -4.0], [8.0, 37.0, 8.0], [64, 0])];
static R_LEFT_FRONT: &[Cuboid] = &[jtex([-4.0, 0.0, -4.0], [8.0, 37.0, 8.0], [64, 0]).mirrored()];

/// `RavagerModel.createBodyLayer`.
pub(in crate::entity::model) static RAVAGER_BONES: &[Bone] = &[
    bone(R_NECK, ROOT, [0.0, -7.0, 5.5], ZERO),
    bone(R_HEAD, NECK as u8, [0.0, 16.0, -17.0], ZERO),
    bone(R_RIGHT_HORN, HEAD as u8, [-10.0, -14.0, -8.0], HORN),
    bone(R_LEFT_HORN, HEAD as u8, [8.0, -14.0, -8.0], HORN),
    bone(R_MOUTH, HEAD as u8, [0.0, -2.0, 2.0], ZERO),
    bone(R_BODY, ROOT, [0.0, 1.0, 2.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(R_RIGHT_HIND, ROOT, [-8.0, -13.0, 18.0], ZERO),
    bone(R_LEFT_HIND, ROOT, [8.0, -13.0, 18.0], ZERO),
    bone(R_RIGHT_FRONT, ROOT, [-8.0, -13.0, -5.0], ZERO),
    bone(R_LEFT_FRONT, ROOT, [8.0, -13.0, -5.0], ZERO),
];

/// `RavagerModel.setupAnim`.
pub(in crate::entity::model) fn pose(m: &Mob, alpha: f32) -> Parts {
    let (attack, stun, roar) = m.illager.as_deref().map_or((0, 0, 0), |s| (s.attack_tick, s.stun_tick, s.roar_tick));
    let left = |t: i32| if t > 0 { t as f32 - alpha } else { 0.0 };
    let (attack, stun) = (left(attack), left(stun));
    let mut r = Rig::new(RAVAGER_BONES);
    let mouth = if attack > 0.0 {
        let scaled = (1.0 + motion::triangle_wave(attack, 10.0)) * 0.5;
        r.at[NECK][2] = -6.5 + scaled * scaled * scaled * 12.0;
        if attack > 5.0 { ((-4.0 + attack) / 4.0).sin() * PI * 0.4 } else { PI / 20.0 * (PI * attack / 10.0).sin() }
    } else if stun > 0.0 {
        r.x_rot(NECK, 0.219_911_49);
        r.at[NECK][0] = (stun / 40.0 * 10.0).sin() * 3.0;
        PI * 0.05
    } else if roar > 0 {
        let anim = (20.0 - roar as f32 + alpha) / 20.0;
        FRAC_PI_2 * (anim * PI * 0.25).sin()
    } else {
        PI * 0.01
    };
    r.x_rot(MOUTH, mouth);
    r.look(HEAD, m);
    let leg = walk_cos(m) * 0.4;
    r.x_rot(RIGHT_HIND, leg);
    r.x_rot(LEFT_HIND, -leg);
    r.x_rot(RIGHT_FRONT, -leg);
    r.x_rot(LEFT_FRONT, leg);
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::RAVAGER));
    p
}

// ------------------------------------------------------------------- art

const HIDE: Rgb = [98, 89, 83];
const HIDE_LIT: Rgb = [126, 117, 109];
const HIDE_DARK: Rgb = [68, 61, 58];
const FOLD: Rgb = [46, 41, 41];
const MANE: Rgb = [52, 46, 46];
const NOSE: Rgb = [50, 48, 45];
const HORN_BASE: Rgb = [92, 94, 84];
const HORN_TIP: Rgb = [186, 184, 166];
const TOOTH: Rgb = [222, 214, 190];
const EYE: Rgb = [232, 190, 78];
const PUPIL: Rgb = [38, 26, 20];
const LEATHER: Rgb = [134, 88, 56];
const LEATHER_DARK: Rgb = [88, 54, 34];
const STITCH: Rgb = [190, 150, 104];
const IRON: Rgb = [138, 146, 146];
const IRON_DARK: Rgb = [84, 90, 92];
const HOOF: Rgb = [58, 52, 48];

/// Thick hide: broad wrinkles across it, scars and a coarse grain.
fn hide(at: &At, seed: u32) -> Rgb {
    let [x, y] = at.texel;
    let broad = hash(x.div_euclid(4), y.div_euclid(3), seed);
    let c = if broad > 0.55 {
        mix(HIDE, HIDE_LIT, (broad - 0.55) * 0.9)
    } else {
        mix(HIDE, HIDE_DARK, (0.55 - broad) * 0.9)
    };
    // Wrinkles wander a texel up and down.
    let line = y + (hash(x.div_euclid(3), 0, seed ^ 9) * 3.0) as i32;
    if line.rem_euclid(7) == 0 && at.noise(seed ^ 0x5) > 0.35 { mix(c, FOLD, 0.35) } else { c }
}

/// The head's front, by row and column from its top left: a low brow over
/// small eyes set wide, the muzzle, and the upper teeth.
fn face(at: &At, row: i32, col: i32) -> Option<Rgb> {
    let side = col.min(15 - col);
    let c = hide(at, 0x4A1);
    Some(match (row, side) {
        (0..=1, _) => mix(c, MANE, if row == 0 { 0.8 } else { 0.45 }),
        // The brow's ridge, heavier toward the nose.
        (6, 1..=5) | (7, 0..=1 | 5..=6) => mix(HIDE_LIT, c, 0.3),
        (7, 2..=4) => FOLD,
        (8 | 9, 1) => mix(c, FOLD, 0.6),
        (8, 2..=3) => {
            if side == 2 {
                EYE
            } else {
                PUPIL
            }
        }
        (9, 2..=3) => {
            if side == 2 {
                mix(EYE, PUPIL, 0.35)
            } else {
                PUPIL
            }
        }
        (8 | 9, 4) => mix(c, FOLD, 0.7),
        (10, 2..=4) => mix(c, FOLD, 0.45),
        (4 | 5, 7) | (8..=13, 7) => mix(c, FOLD, 0.35),
        // The muzzle: a paler lip round darker nostril folds.
        (13, 4..=6) => mix(c, FOLD, 0.45),
        (14..=16, 5) => mix(c, FOLD, 0.6),
        (17, _) => mix(c, HIDE_LIT, 0.5),
        (18, _) => mix(c, FOLD, 0.7),
        (19, _) => {
            // Teeth with gaps between them.
            if side % 3 == 2 { return None } else { TOOTH }
        }
        _ => c,
    })
}

fn texel(at: &At) -> Option<Rgba> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let rows = at.size.y.round() as i32;
    let c = match (at.bone, at.cube) {
        (NECK, _) => {
            let c = hide(at, 0x4A0);
            // The mane runs down the neck; a collar of iron rings it.
            if at.top() && (3..=6).contains(&col) {
                mix(MANE, c, at.noise(0x4B0) * 0.4)
            } else if !at.front() && !at.back() && (8..=9).contains(&depth) {
                if (row + col) % 4 == 0 { IRON } else { IRON_DARK }
            } else if at.side() && depth % 5 == 1 {
                mix(c, FOLD, 0.4)
            } else {
                mix(c, HIDE_DARK, 0.35)
            }
        }
        (HEAD, 0) => {
            if at.front() {
                face(at, row, col)?
            } else if at.bottom() {
                // Open into the mouth.
                return None;
            } else if at.top() {
                let c = hide(at, 0x4A2);
                if (5..=10).contains(&col) { mix(MANE, c, at.noise(0x4B1) * 0.5) } else { mix(c, HIDE_LIT, 0.2) }
            } else if at.back() {
                mix(hide(at, 0x4A3), FOLD, 0.35)
            } else {
                let c = hide(at, 0x4A4);
                if row == rows - 1 {
                    // The upper teeth carry on back along the jaw.
                    if depth % 4 == 3 && depth < 12 {
                        return None;
                    }
                    if depth < 12 { TOOTH } else { c }
                } else if row == rows - 2 {
                    mix(c, FOLD, 0.7)
                } else if row == 7 && depth <= 2 {
                    mix(HIDE_LIT, c, 0.3)
                } else if (4..=8).contains(&row) && (10..=12).contains(&depth) {
                    // A torn ear lying flat.
                    if depth == 10 || row == 4 { HIDE_LIT } else { FOLD }
                } else {
                    c
                }
            }
        }
        (HEAD, _) => {
            if at.front() && matches!(row, 4 | 5) && matches!(col, 0 | 3) {
                [22, 20, 20]
            } else if at.front() {
                mix(NOSE, HIDE, if row < 2 { 0.5 } else { 0.12 })
            } else {
                mix(NOSE, FOLD, if at.top() { 0.0 } else { 0.5 })
            }
        }
        (RIGHT_HORN | LEFT_HORN, _) => {
            // Ringed from a dark root to a pale tip.
            let (face, _, y) = net_face(&R_RIGHT_HORN[0], at.texel);
            let up = match face {
                skins::Face::Down => 1.0,
                skins::Face::Up => 0.0,
                _ => 1.0 - y as f32 / 13.0,
            };
            let c = mix(HORN_BASE, HORN_TIP, up);
            if y % 3 == 2 && up < 0.8 && !matches!(face, skins::Face::Down | skins::Face::Up) {
                mix(c, FOLD, 0.35)
            } else {
                c
            }
        }
        (MOUTH, _) => {
            if at.top() {
                // Open to the roof of the mouth.
                return None;
            }
            let across = if at.side() { depth } else { col };
            if at.bottom() {
                mix(hide(at, 0x4A5), HIDE_DARK, 0.4)
            } else if row == 0 {
                // The lower teeth, a pair of tusks among them.
                if at.back() {
                    FOLD
                } else if at.front() && matches!(col, 2 | 3 | 12 | 13) || across % 3 == 1 && !(at.side() && depth > 11)
                {
                    TOOTH
                } else {
                    return None;
                }
            } else {
                mix(hide(at, 0x4A6), FOLD, if row == 1 { 0.5 } else { 0.3 })
            }
        }
        (BODY, 0) => {
            // `p` is in the model's space, as the box lies on its front:
            // the saddle over the back, its girth down the sides.
            let c = hide(at, 0x4A7);
            let along = (at.p.z + 4.0).floor() as i32;
            let saddle = (-7..5).contains(&along);
            let girth = (-2..1).contains(&along);
            if at.top() {
                let edge = along == -7 || along == 4 || at.p.x.abs() > 6.0;
                let ridge = at.p.x.abs() < 1.0;
                if !saddle {
                    if at.p.x.abs() < 2.0 { MANE } else { c }
                } else if edge {
                    LEATHER_DARK
                } else if (along == -6 || along == 3 || at.p.x.abs() > 5.0) && (along + at.p.x.floor() as i32) % 2 == 0
                {
                    STITCH
                } else {
                    mix(LEATHER, LEATHER_DARK, if ridge { 0.5 } else { at.noise(0x4B2) * 0.25 })
                }
            } else if at.bottom() {
                if girth { LEATHER_DARK } else { mix(c, HIDE_LIT, 0.12) }
            } else if at.side() {
                let high = 1.0 - at.f.y;
                if saddle && high < 0.2 {
                    if high > 0.15 { LEATHER_DARK } else { LEATHER }
                } else if girth {
                    // The girth, with an iron ring half way.
                    if (0.45..0.6).contains(&high) { IRON } else { LEATHER_DARK }
                } else if along % 4 == 0 && (0.3..0.85).contains(&high) {
                    // Ribs under the hide.
                    mix(c, FOLD, 0.35)
                } else {
                    c
                }
            } else {
                mix(c, FOLD, 0.3)
            }
        }
        (BODY, _) => {
            let c = hide(at, 0x4A8);
            if at.top() && at.p.x.abs() < 2.0 {
                mix(MANE, c, at.noise(0x4B3) * 0.4)
            } else if at.back() {
                // A stub of a tail.
                if at.p.x.abs() < 1.0 && at.f.y > 0.45 { MANE } else { mix(c, HIDE_DARK, 0.5) }
            } else if at.bottom() {
                mix(c, HIDE_LIT, 0.12)
            } else {
                mix(c, HIDE_DARK, 0.25)
            }
        }
        _ => {
            let c = hide(at, 0x4A9 + at.bone as u32);
            let front_leg = matches!(at.bone, RIGHT_FRONT | LEFT_FRONT);
            let across = if at.side() { depth } else { col };
            if at.top() {
                HIDE_LIT
            } else if at.bottom() {
                FOLD
            } else if row >= rows - 4 {
                // Split hooves.
                if !at.side() && (col == 3 || col == 4) && row > rows - 4 || row == rows - 4 { FOLD } else { HOOF }
            } else if front_leg && (24..=27).contains(&row) {
                // An iron shackle on each foreleg.
                match row {
                    24 | 27 => IRON_DARK,
                    _ if across % 4 == 1 => IRON_DARK,
                    _ => IRON,
                }
            } else if (17..=20).contains(&row) && (at.front() || at.back()) {
                // The knee.
                mix(c, if row == 20 { FOLD } else { HIDE_LIT }, 0.4)
            } else if row < 14 && across == 0 && at.side() {
                mix(c, FOLD, 0.3)
            } else if row > 28 {
                mix(c, HIDE_DARK, 0.5)
            } else {
                c
            }
        }
    };
    Some(speckle(c, at, 0.055))
}

/// Paints the ravager's texture.
pub(super) fn paint(img: &mut Image) {
    paint_bones(img, RAVAGER_BONES, texel);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_model, assert_painted, assert_turn, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    fn ravager(change: impl FnOnce(&mut crate::entity::illager::State)) -> Mob {
        let mut m = Mob::new(MobKind::Ravager, DVec3::ZERO, 0.0);
        change(m.illager.as_mut().unwrap());
        m
    }

    /// `RavagerModel.createBodyLayer`.
    #[test]
    fn the_ravager_is_java_s_textured_model() {
        let horn = |mirror| ([0.0, -14.0, -2.0], [2.0, 14.0, 4.0], [74, 55], 0.0, mirror);
        let leg = |uv, mirror| ([-4.0, 0.0, -4.0], [8.0, 37.0, 8.0], uv, 0.0, mirror);
        assert_model(
            RAVAGER_BONES,
            &[
                (ROOT, [0.0, -7.0, 5.5], ZERO, &[([-5.0, -1.0, -18.0], [10.0, 10.0, 18.0], [68, 73], 0.0, false)]),
                (
                    0,
                    [0.0, 16.0, -17.0],
                    ZERO,
                    &[
                        ([-8.0, -20.0, -14.0], [16.0, 20.0, 16.0], [0, 0], 0.0, false),
                        ([-2.0, -6.0, -18.0], [4.0, 8.0, 4.0], [0, 0], 0.0, false),
                    ],
                ),
                (1, [-10.0, -14.0, -8.0], [1.099_557_4, 0.0, 0.0], &[horn(false)]),
                (1, [8.0, -14.0, -8.0], [1.099_557_4, 0.0, 0.0], &[horn(true)]),
                (1, [0.0, -2.0, 2.0], ZERO, &[([-8.0, 0.0, -16.0], [16.0, 3.0, 16.0], [0, 36], 0.0, false)]),
                (
                    ROOT,
                    [0.0, 1.0, 2.0],
                    [FRAC_PI_2, 0.0, 0.0],
                    &[
                        ([-7.0, -10.0, -7.0], [14.0, 16.0, 20.0], [0, 55], 0.0, false),
                        ([-6.0, 6.0, -7.0], [12.0, 13.0, 18.0], [0, 91], 0.0, false),
                    ],
                ),
                (ROOT, [-8.0, -13.0, 18.0], ZERO, &[leg([96, 0], false)]),
                (ROOT, [8.0, -13.0, 18.0], ZERO, &[leg([96, 0], true)]),
                (ROOT, [-8.0, -13.0, -5.0], ZERO, &[leg([64, 0], false)]),
                (ROOT, [8.0, -13.0, -5.0], ZERO, &[leg([64, 0], true)]),
            ],
        );
    }

    /// The texture is whole but for the mouth: the head is open below and
    /// between its teeth, the jaw above and between its own (this game's
    /// has more teeth in front than Java's).
    #[test]
    fn the_ravager_s_mouth_is_open_where_java_s_is() {
        assert_painted(skins::RAVAGER, RAVAGER_BONES, &[(HEAD, 0, Face::Up), (MOUTH, 0, Face::Down)]);
        for (c, face, want) in [
            (&R_HEAD[0], Face::West, 0.96),
            (&R_HEAD[0], Face::North, 0.95),
            (&R_HEAD[0], Face::Down, 1.0),
            (&R_HEAD[0], Face::South, 1.0),
            (&R_MOUTH[0], Face::Up, 1.0),
            (&R_MOUTH[0], Face::West, 0.77),
            (&R_MOUTH[0], Face::South, 1.0),
        ] {
            let got = opaque(skins::RAVAGER, c, face);
            assert!((got - want).abs() < 0.1, "{face:?}: {got}, Java {want}");
        }
        for (i, b) in RAVAGER_BONES.iter().enumerate().filter(|(i, _)| ![HEAD, MOUTH].contains(i)) {
            for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
                assert!(b.boxes.iter().all(|c| opaque(skins::RAVAGER, c, face) == 1.0), "part {i} {face:?}");
            }
        }
    }

    /// `RavagerModel.setupAnim`: the bite's lunge and snap, the stunned
    /// droop and sway, the roar's dropped jaw, and the short stride.
    #[test]
    fn a_ravager_bites_reels_roars_and_walks() {
        let rest = pose(&ravager(|_| {}), 0.0);
        assert_eq!(rest.len(), RAVAGER_BONES.len());
        assert!(rest.iter().all(|p| p.skin == skins::Skin::one(skins::RAVAGER)));
        let jaw = |p: &Parts| Part { rot: p[HEAD].rot.inverse() * p[MOUTH].rot, ..p[MOUTH] };
        assert_turn(&jaw(&rest), [PI * 0.01, 0.0, 0.0]);
        assert!(rest[NECK].pivot.distance(Vec3::new(0.0, 31.0, -5.5)) < 1e-4);
        // Ten ticks left: the neck 12 pixels back from the lunge's reach.
        for (left, z, open) in [
            (10, 5.5, 1.5f32.sin() * PI * 0.4),
            (6, -6.5 + 0.2f32.powi(3) * 12.0, 0.5f32.sin() * PI * 0.4),
            (5, -6.5, PI / 20.0),
        ] {
            let p = pose(&ravager(|s| s.attack_tick = left), 0.0);
            assert!((p[NECK].pivot.z + z).abs() < 1e-3, "{left} left: {}", p[NECK].pivot.z);
            assert_turn(&jaw(&p), [open, 0.0, 0.0]);
        }
        let stunned = pose(&ravager(|s| s.stun_tick = 20), 0.0);
        assert_turn(&stunned[NECK], [0.219_911_49, 0.0, 0.0]);
        assert!((stunned[NECK].pivot.x - 5f32.sin() * 3.0).abs() < 1e-4);
        assert_turn(&jaw(&stunned), [PI * 0.05, 0.0, 0.0]);
        // Half way through, the jaw is `sin(pi / 8)` of a right angle open.
        let roaring = pose(&ravager(|s| s.roar_tick = 10), 0.0);
        assert_turn(&jaw(&roaring), [FRAC_PI_2 * (PI / 8.0).sin(), 0.0, 0.0]);
        let mut m = ravager(|_| {});
        (m.limb_phase, m.limb_amp, m.head_yaw) = (0.0, 1.0, 0.5);
        let p = pose(&m, 0.0);
        for (i, x) in [(RIGHT_HIND, 0.4), (LEFT_HIND, -0.4), (RIGHT_FRONT, -0.4), (LEFT_FRONT, 0.4)] {
            assert_turn(&p[i], [x, 0.0, 0.0]);
        }
        assert_turn(&p[HEAD], [0.0, 0.5, 0.0]);
        assert_turn(&p[NECK], ZERO);
    }
}
