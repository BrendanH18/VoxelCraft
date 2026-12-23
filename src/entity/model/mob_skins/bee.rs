//! v1.14 Track 12: the bee on Java 26.4.1's `AdultBeeModel` (64 × 64) and
//! `BabyBeeModel` (32 × 32), textured: plain, angry, carrying nectar and
//! both (`BeeRenderer.getTextureLocation`), posed by `BeeModel.setupAnim`,
//! and the stinger a bee leaves in a player (`BeeStingerModel`, 16 × 16).

use std::f32::consts::{FRAC_PI_4, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::brush::{ink, pelt};
use super::*;
use skins::{Face, land_air as la};

const ZERO: [f32; 3] = [0.0; 3];
const BONE: usize = 0;

/// The parts `setupAnim` moves.
struct Ids {
    stinger: usize,
    /// `AdultBeeModel`'s left and right antennae (the baby's don't move).
    antennae: Option<[usize; 2]>,
    /// Right, left.
    wings: [usize; 2],
    /// Front, middle, back.
    legs: [usize; 3],
}

/// `AdultBeeModel.createBodyLayer`: `bone`, the body with its stinger and
/// antennae, the right and left wing, and the three pairs of legs.
pub(in crate::entity::model) static ADULT: &[Bone] = &[
    bone(&[], ROOT, [0.0, 19.0, 0.0], ZERO),
    bone(&[jtex([-3.5, -4.0, -5.0], [7.0, 7.0, 10.0], [0, 0])], BONE as u8, ZERO, ZERO),
    bone(&[jtex([0.0, -1.0, 5.0], [0.0, 1.0, 2.0], [26, 7])], 1, ZERO, ZERO),
    bone(&[jtex([1.5, -2.0, -3.0], [1.0, 2.0, 3.0], [2, 0])], 1, [0.0, -2.0, -5.0], ZERO),
    bone(&[jtex([-2.5, -2.0, -3.0], [1.0, 2.0, 3.0], [2, 3])], 1, [0.0, -2.0, -5.0], ZERO),
    bone(
        &[jtexg([-9.0, 0.0, 0.0], [9.0, 0.0, 6.0], 0.001, [0, 18])],
        BONE as u8,
        [-1.5, -4.0, -3.0],
        [0.0, -0.2618, 0.0],
    ),
    bone(
        &[jtexg([0.0, 0.0, 0.0], [9.0, 0.0, 6.0], 0.001, [0, 18]).mirrored()],
        BONE as u8,
        [1.5, -4.0, -3.0],
        [0.0, 0.2618, 0.0],
    ),
    bone(&[jtex([-5.0, 0.0, 0.0], [7.0, 2.0, 0.0], [26, 1])], BONE as u8, [1.5, 3.0, -2.0], ZERO),
    bone(&[jtex([-5.0, 0.0, 0.0], [7.0, 2.0, 0.0], [26, 3])], BONE as u8, [1.5, 3.0, 0.0], ZERO),
    bone(&[jtex([-5.0, 0.0, 0.0], [7.0, 2.0, 0.0], [26, 5])], BONE as u8, [1.5, 3.0, 2.0], ZERO),
];
const ADULT_IDS: Ids = Ids { stinger: 2, antennae: Some([3, 4]), wings: [5, 6], legs: [7, 8, 9] };

/// `BabyBeeModel.createBodyLayer`: `bone` (which carries the two feelers),
/// the body and its stinger, the right and left wing, the three pairs of
/// legs.
pub(in crate::entity::model) static BABY: &[Bone] = &[
    bone(
        &[
            jtex([1.0, -1.6667, -2.1633], [1.0, 2.0, 2.0], [6, 12]),
            jtex([-2.0, -1.6667, -2.1933], [1.0, 2.0, 2.0], [0, 12]),
        ],
        ROOT,
        [0.0, 19.6667, -1.8567],
        ZERO,
    ),
    bone(&[jtex([-2.0, -2.0, -2.5], [4.0, 4.0, 5.0], [0, 0])], BONE as u8, [0.0, 1.3333, 2.3567], ZERO),
    bone(&[jtex([0.0, -0.5, 0.0], [0.0, 1.0, 1.0], [13, 2])], 1, [0.0, 0.5, 2.5], ZERO),
    bone(
        &[jtex([-3.0, 0.0, 0.0], [3.0, 0.0, 3.0], [3, 9])],
        BONE as u8,
        [-1.0, -0.6667, 0.8567],
        [0.2182, 0.3491, 0.0],
    ),
    bone(
        &[jtex([0.0, 0.0, 0.0], [3.0, 0.0, 3.0], [-3, 9]).mirrored()],
        BONE as u8,
        [1.0, -0.6667, 0.8567],
        [0.2182, -0.3491, 0.0],
    ),
    bone(&[jtex([-1.5, 0.0, 0.0], [3.0, 1.0, 0.0], [13, 0])], BONE as u8, [0.0, 3.3333, 1.8567], ZERO),
    bone(&[jtex([-1.5, 0.0, 0.0], [3.0, 1.0, 0.0], [13, 1])], BONE as u8, [0.0, 3.3333, 2.8567], ZERO),
    bone(&[jtex([-1.5, 0.0, 0.0], [3.0, 1.0, 0.0], [13, 2])], BONE as u8, [0.0, 3.3333, 3.8567], ZERO),
];
const BABY_IDS: Ids = Ids { stinger: 2, antennae: None, wings: [3, 4], legs: [5, 6, 7] };

/// `BeeRenderer.getTextureLocation`.
fn texture(m: &Mob, baby: bool) -> Tex {
    let s = m.bee.as_ref();
    let first = if baby { la::BEE_BABY } else { la::BEE };
    first + Tex::from(s.is_some_and(|s| s.anger > 0)) + 2 * Tex::from(s.is_some_and(|s| s.nectar))
}

/// `BeeModel.setupAnim` with `AdultBeeModel`'s antennae: in the air the
/// wings beat `cos(ageInTicks * 120.32 degrees) * 0.15 pi` and the legs
/// tuck; unless angry it bobs and pitches on `cos(ageInTicks * 0.18)`; an
/// angry bee at its target tumbles forward by `rollAmount`; the stinger
/// goes once used.
pub(in crate::entity::model) fn bee(m: &Mob, time: f32, alpha: f32, baby: bool) -> Parts {
    let (bones, ids) = if baby { (BABY, BABY_IDS) } else { (ADULT, ADULT_IDS) };
    let mut r = Rig::new(bones);
    let age = age_ticks(time);
    let flying = !(m.on_ground && m.limb_amp < 1e-3);
    let angry = m.bee.is_some_and(|s| s.anger > 0);
    let ([right, left], [front, middle, back]) = (ids.wings, ids.legs);
    r.shown[ids.stinger] = !m.bee.is_some_and(|s| s.stung);
    if flying {
        r.y_rot(right, 0.0);
        r.z_rot(right, (age * 120.321_13_f32.to_radians()).cos() * PI * 0.15);
        r.rot[left] = [r.rot[right][0], 0.0, -r.rot[right][2]];
        for legs in [front, middle, back] {
            r.x_rot(legs, FRAC_PI_4);
        }
    }
    if flying && !angry {
        let speed = (age * 0.18).cos();
        r.x_rot(BONE, 0.1 + speed * PI * 0.025);
        r.at[BONE][1] -= speed * 0.9;
        r.x_rot(front, -speed * PI * 0.1 + PI / 8.0);
        r.x_rot(back, -speed * PI * 0.05 + FRAC_PI_4);
        for i in ids.antennae.into_iter().flatten() {
            r.x_rot(i, speed * PI * 0.03);
        }
    }
    let roll = crate::entity::mob_anim::lerp(alpha, m.anim.o_roll, m.anim.roll);
    if roll > 0.0 {
        r.x_rot(BONE, rot_lerp(roll, r.rot[BONE][0], 3.091_592_8));
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(texture(m, baby)));
    p
}

/// `BeeStingerModel`: two planes crossed along the point, here turned so
/// the point runs along +Z, as `player_model`'s stuck things do.
pub(super) static STINGER: &[Bone] = &[
    bone(&[jtex([-1.0, -0.5, 0.0], [2.0, 1.0, 0.0], [0, 0])], ROOT, ZERO, [FRAC_PI_4, 0.0, 0.0]),
    bone(&[jtex([-1.0, -0.5, 0.0], [2.0, 1.0, 0.0], [0, 0])], ROOT, ZERO, [PI * 3.0 / 4.0, 0.0, 0.0]),
];

/// v1.14 Track 12: a stinger stuck in a player (`BeeStingerLayer`), its
/// middle at `at` and its point along `turn`'s +Z, `scale` blocks a pixel.
pub(crate) fn stinger(out: &mut EntityMesh, at: Vec3, turn: Quat, scale: f32, light: ([u8; 4], u8)) {
    for b in STINGER {
        // The model's x runs along the point.
        let rot = turn * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * super::super::rig::java_quat(b.rot);
        let xf = |v: Vec3| at + rot * v * scale;
        let frame = BoxFrame::new(&xf, rot);
        for c in b.boxes {
            let tex = c.tex.as_ref().expect("a textured stinger");
            skins::push(out, c, tex, (skins::Skin::one(la::BEE_STINGER), None), &frame, light, ([0.0; 3], 0.0));
        }
    }
}

// ---------------------------------------------------------------- art

const GOLD: Rgb = [246, 188, 54];
const FUZZ: Rgb = [255, 216, 106];
const STRIPE: Rgb = [84, 54, 36];
const REAR: Rgb = [58, 40, 34];
const EYE: Rgb = [34, 28, 46];
const SHINE: Rgb = [120, 208, 232];
const RAGE: Rgb = [226, 40, 34];
const POLLEN: Rgb = [255, 244, 190];
const LIMB: Rgb = [52, 38, 36];
const WING: Rgb = [222, 240, 248];

/// The face: big eyes with a shine at the top, and a small mouth; angry,
/// the brows come down over red eyes.
const FACE: [&str; 7] = ["       ", "       ", "se   es", "ee   ee", "ee   ee", "  m m  ", "   m   "];
const CROSS: [&str; 7] = ["       ", "bb   bb", "rbb bbr", "er   re", "ee   ee", "   m   ", "  m m  "];
const BABY_FACE: [&str; 4] = ["    ", "s  s", "e  e", " mm "];
const BABY_CROSS: [&str; 4] = ["b  b", "r  r", "e  e", " mm "];

/// The right wing from above, its tip to the left and its front edge
/// below: a rim with a vein across it.
const WINGS: [&str; 6] = ["  ####   ", " #    ## ", "#  #    #", "#   ##  #", " #    ###", "  ####   "];
const BABY_WINGS: [&str; 3] = [" ##", "# #", " ##"];

fn bee_texel(angry: bool, nectar: bool, baby: bool, at: &At, c: &Cuboid) -> Option<Rgba> {
    let (face, col, row) = net_face(c, at.texel);
    let ids = if baby { BABY_IDS } else { ADULT_IDS };
    let feeler = if baby { at.bone == BONE } else { at.bone == 3 || at.bone == 4 };
    if feeler {
        // One line of texels up and forward, on the plane nearer the
        // middle.
        let left = c.min[0] > 0.0;
        if face != if left { Face::West } else { Face::East } {
            return None;
        }
        let depth = at.size.z.round() as i32;
        let front = if left { depth - 1 - col } else { col };
        let line = if baby { row == front } else { row == 1 && front == depth - 1 || row == 0 && front < depth - 1 };
        return line.then(|| speckle(LIMB, at, 0.05));
    }
    if ids.wings.contains(&at.bone) {
        let art: &[&str] = if baby { &BABY_WINGS } else { &WINGS };
        return (face == Face::Down && ink(art, col, row) == b'#').then(|| speckle(WING, at, 0.04));
    }
    if ids.legs.contains(&at.bone) {
        let on = if baby { col != 1 } else { col == 1 || col == 5 };
        return (face == Face::North && on).then(|| speckle(LIMB, at, 0.05));
    }
    if at.bone == ids.stinger {
        return (face == Face::West).then(|| speckle([74, 60, 62], at, 0.03));
    }
    // The body.
    let depth = at.depth();
    let front = at.front();
    if front {
        let art: &[&str] = match (baby, angry) {
            (false, false) => &FACE,
            (false, true) => &CROSS,
            (true, false) => &BABY_FACE,
            (true, true) => &BABY_CROSS,
        };
        match ink(art, col, row) {
            b'e' => return Some(speckle(EYE, at, 0.0)),
            b's' => return Some(speckle(SHINE, at, 0.0)),
            b'r' => return Some(speckle(RAGE, at, 0.0)),
            b'b' => return Some(speckle(REAR, at, 0.0)),
            b'm' => return Some(speckle(mix(GOLD, STRIPE, 0.75), at, 0.0)),
            _ => {}
        }
    } else if at.side() && depth == 0 && (if baby { row == 1 || row == 2 } else { (2..=4).contains(&row) }) {
        // The eyes run round onto the sides.
        let red = angry && row <= 2;
        return Some(speckle(if red { RAGE } else { EYE }, at, 0.0));
    }
    let striped = if baby { matches!(depth, 2 | 4) } else { matches!(depth, 3 | 4 | 7 | 8) };
    let dusted = nectar
        && !front
        && (at.bottom() || row >= if baby { 2 } else { 4 })
        && depth >= if baby { 1 } else { 2 }
        && hash(at.texel[0], at.texel[1], 0xBEE) > 0.42;
    let colour = if dusted {
        POLLEN
    } else if at.back() {
        if at.inset() == 0 || row == 0 { STRIPE } else { REAR }
    } else if striped && !front {
        if at.bottom() { mix(STRIPE, GOLD, 0.25) } else { STRIPE }
    } else if depth <= if baby { 0 } else { 2 } {
        // The fuzz about its neck and brow.
        if front && row >= 5 || at.bottom() { GOLD } else { FUZZ }
    } else {
        GOLD
    };
    Some(pelt(colour, at, 0.12))
}

/// Paints a bee, a baby bee or the stinger.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == la::BEE_STINGER {
        for (x, c) in [[44, 34, 38], [92, 74, 78], [92, 74, 78], [44, 34, 38]].into_iter().enumerate() {
            img.set(x as i32, 0, [c[0], c[1], c[2], 255]);
        }
        return;
    }
    let baby = t >= la::BEE_BABY;
    let i = t - if baby { la::BEE_BABY } else { la::BEE };
    let (angry, nectar) = (i % 2 == 1, i >= 2);
    let bones = if baby { BABY } else { ADULT };
    paint_bones(img, bones, |at| bee_texel(angry, nectar, baby, at, &bones[at.bone].boxes[at.cube]));
}
