//! v1.12 Track 4: the horse, donkey, mule, skeleton horse and zombie
//! horse on Java 26.4's textured models: `AbstractEquineModel`'s part tree
//! (`HorseModel`; `DonkeyModel` with its chests and long ears, scaled 0.87
//! for the donkey and 0.92 for the mule; the living horse scaled 1.1 by
//! `LayerDefinitions`' `MeshTransformer.scaling`), posed by
//! `AbstractEquineModel.setupAnim`; `EquineSaddleModel`'s saddle, bit
//! rings, headstall and reins (shown while ridden); the foals on
//! `BabyHorseModel` and `BabyDonkeyModel` with their overrides.
//!
//! `HorseRenderer`, `DonkeyRenderer` and `UndeadHorseRenderer` pick the
//! coat (`horse/horse_<variant>`, `donkey`, `mule`, `horse_skeleton`,
//! `horse_zombie`, each with a `_baby` foal's). `HorseMarkingLayer` draws
//! a horse's markings over its coat (the foal's too), and
//! `SimpleEquipmentLayer` the `horse_body` armor (`HORSE_ARMOR`, and
//! `UNDEAD_HORSE_ARMOR` on the undead horses) and the `*_saddle` saddle;
//! foals wear neither. Here the markings and armor are further layers of
//! the coat's own boxes ([`skins::Skin`]): Java draws them on copies of
//! the model grown 0.1 (armor) or as it is (markings, translucent), this
//! game on the coat's surface with cutouts. Leather armor's dyed layer
//! takes the stack's `dyed_color` (`#A06540` undyed) and its overlay
//! keeps its own colours.
//!
//! The art is this game's own, painted to Java's nets; only which faces
//! of Java's textures are see-through was measured (per-face opaque
//! fractions), as in round three.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, FRAC_PI_8, PI};

use super::super::rig::{Bone, MODEL_ROOT, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::entity::model::skins::{Face, Skin};

// `AbstractEquineModel.createBodyMesh`'s parts.
const BODY: usize = 0;
const TAIL: usize = 1;
const HEAD_PARTS: usize = 2;
const HEAD: usize = 3;
const MANE: usize = 4;
const UPPER_MOUTH: usize = 5;
const LEFT_EAR: usize = 6;
const RIGHT_EAR: usize = 7;
const LEFT_HIND_LEG: usize = 8;
const RIGHT_HIND_LEG: usize = 9;
const LEFT_FRONT_LEG: usize = 10;
const RIGHT_FRONT_LEG: usize = 11;
// `EquineSaddleModel.createSaddleLayer`'s.
const SADDLE: usize = 12;
const LEFT_SADDLE_MOUTH: usize = 13;
const RIGHT_SADDLE_MOUTH: usize = 14;
const LEFT_SADDLE_LINE: usize = 15;
const RIGHT_SADDLE_LINE: usize = 16;
const HEAD_SADDLE: usize = 17;
const MOUTH_SADDLE_WRAP: usize = 18;
// `DonkeyModel.modifyMesh`'s chests.
const LEFT_CHEST: usize = 19;
const RIGHT_CHEST: usize = 20;

static BODY_BOXES: &[Cuboid] = &[jtexg([-5.0, -8.0, -17.0], [10.0, 10.0, 22.0], 0.05, [0, 32])];
static TAIL_BOXES: &[Cuboid] = &[jtex([-1.5, 0.0, 0.0], [3.0, 14.0, 4.0], [42, 36])];
static NECK_BOXES: &[Cuboid] = &[jtex([-2.05, -6.0, -2.0], [4.0, 12.0, 7.0], [0, 35])];
static HEAD_BOXES: &[Cuboid] = &[jtex([-3.0, -11.0, -2.0], [6.0, 5.0, 7.0], [0, 13])];
static MANE_BOXES: &[Cuboid] = &[jtex([-1.0, -11.0, 5.01], [2.0, 16.0, 2.0], [56, 36])];
static MOUTH_BOXES: &[Cuboid] = &[jtex([-2.0, -11.0, -7.0], [4.0, 5.0, 5.0], [0, 25])];
static LEFT_EAR_BOXES: &[Cuboid] = &[jtexg([0.55, -13.0, 4.0], [2.0, 3.0, 1.0], -0.001, [19, 16])];
static RIGHT_EAR_BOXES: &[Cuboid] = &[jtexg([-2.55, -13.0, 4.0], [2.0, 3.0, 1.0], -0.001, [19, 16])];
const LEG: [f32; 3] = [4.0, 11.0, 4.0];
static LEFT_HIND_BOXES: &[Cuboid] = &[jtex([-3.0, -1.01, -1.0], LEG, [48, 21]).mirrored()];
static RIGHT_HIND_BOXES: &[Cuboid] = &[jtex([-1.0, -1.01, -1.0], LEG, [48, 21])];
static LEFT_FRONT_BOXES: &[Cuboid] = &[jtex([-3.0, -1.01, -1.9], LEG, [48, 21]).mirrored()];
static RIGHT_FRONT_BOXES: &[Cuboid] = &[jtex([-1.0, -1.01, -1.9], LEG, [48, 21])];
static SADDLE_BOXES: &[Cuboid] = &[jtexg([-5.0, -8.0, -9.0], [10.0, 9.0, 9.0], 0.5, [26, 0])];
static LEFT_SADDLE_MOUTH_BOXES: &[Cuboid] = &[jtex([2.0, -9.0, -6.0], [1.0, 2.0, 2.0], [29, 5])];
static RIGHT_SADDLE_MOUTH_BOXES: &[Cuboid] = &[jtex([-3.0, -9.0, -6.0], [1.0, 2.0, 2.0], [29, 5])];
static LEFT_SADDLE_LINE_BOXES: &[Cuboid] = &[jtex([3.1, -6.0, -8.0], [0.0, 3.0, 16.0], [32, 2])];
static RIGHT_SADDLE_LINE_BOXES: &[Cuboid] = &[jtex([-3.1, -6.0, -8.0], [0.0, 3.0, 16.0], [32, 2])];
static HEAD_SADDLE_BOXES: &[Cuboid] = &[jtexg([-3.0, -11.0, -1.9], [6.0, 5.0, 6.0], 0.22, [1, 1])];
static MOUTH_SADDLE_WRAP_BOXES: &[Cuboid] = &[jtexg([-2.0, -11.0, -4.0], [4.0, 5.0, 2.0], 0.2, [19, 0])];
/// `DonkeyModel`'s ears (one `CubeListBuilder` for both).
static DONKEY_LEFT_EAR_BOXES: &[Cuboid] = &[jtex([-1.0, -7.0, 0.0], [2.0, 7.0, 1.0], [0, 12])];
static DONKEY_RIGHT_EAR_BOXES: &[Cuboid] = &[jtex([-1.0, -7.0, 0.0], [2.0, 7.0, 1.0], [0, 12])];
static LEFT_CHEST_BOXES: &[Cuboid] = &[jtex([-4.0, 0.0, -2.0], [8.0, 8.0, 3.0], [26, 21])];
static RIGHT_CHEST_BOXES: &[Cuboid] = &[jtex([-4.0, 0.0, -2.0], [8.0, 8.0, 3.0], [26, 21])];

/// The parts `EquineSaddleModel` adds, in bone order.
static SADDLE_PARTS: [&[Cuboid]; 7] = [
    SADDLE_BOXES,
    LEFT_SADDLE_MOUTH_BOXES,
    RIGHT_SADDLE_MOUTH_BOXES,
    LEFT_SADDLE_LINE_BOXES,
    RIGHT_SADDLE_LINE_BOXES,
    HEAD_SADDLE_BOXES,
    MOUTH_SADDLE_WRAP_BOXES,
];

/// `HorseModel` (`createBodyMesh`) with `EquineSaddleModel`'s parts.
static HORSE_BONES: &[Bone] = &[
    bone(BODY_BOXES, ROOT, [0.0, 11.0, 5.0], [0.0; 3]),
    bone(TAIL_BOXES, BODY as u8, [0.0, -5.0, 2.0], [FRAC_PI_6, 0.0, 0.0]),
    bone(NECK_BOXES, ROOT, [0.0, 4.0, -12.0], [FRAC_PI_6, 0.0, 0.0]),
    bone(HEAD_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
    bone(MANE_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
    bone(MOUTH_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
    bone(LEFT_EAR_BOXES, HEAD as u8, [0.0; 3], [0.0; 3]),
    bone(RIGHT_EAR_BOXES, HEAD as u8, [0.0; 3], [0.0; 3]),
    bone(LEFT_HIND_BOXES, ROOT, [4.0, 14.0, 7.0], [0.0; 3]),
    bone(RIGHT_HIND_BOXES, ROOT, [-4.0, 14.0, 7.0], [0.0; 3]),
    bone(LEFT_FRONT_BOXES, ROOT, [4.0, 14.0, -10.0], [0.0; 3]),
    bone(RIGHT_FRONT_BOXES, ROOT, [-4.0, 14.0, -10.0], [0.0; 3]),
    bone(SADDLE_BOXES, BODY as u8, [0.0; 3], [0.0; 3]),
    bone(LEFT_SADDLE_MOUTH_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
    bone(RIGHT_SADDLE_MOUTH_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
    bone(LEFT_SADDLE_LINE_BOXES, HEAD_PARTS as u8, [0.0; 3], [-FRAC_PI_6, 0.0, 0.0]),
    bone(RIGHT_SADDLE_LINE_BOXES, HEAD_PARTS as u8, [0.0; 3], [-FRAC_PI_6, 0.0, 0.0]),
    bone(HEAD_SADDLE_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
    bone(MOUTH_SADDLE_WRAP_BOXES, HEAD_PARTS as u8, [0.0; 3], [0.0; 3]),
];

/// `DonkeyModel` (the donkey's and mule's): the horse's parts with
/// `modifyMesh`'s ears and chests, and the saddle's.
static DONKEY_BONES: &[Bone] = &[
    HORSE_BONES[0],
    HORSE_BONES[1],
    HORSE_BONES[2],
    HORSE_BONES[3],
    HORSE_BONES[4],
    HORSE_BONES[5],
    bone(DONKEY_LEFT_EAR_BOXES, HEAD as u8, [1.25, -10.0, 4.0], [PI / 12.0, 0.0, PI / 12.0]),
    bone(DONKEY_RIGHT_EAR_BOXES, HEAD as u8, [-1.25, -10.0, 4.0], [PI / 12.0, 0.0, -PI / 12.0]),
    HORSE_BONES[8],
    HORSE_BONES[9],
    HORSE_BONES[10],
    HORSE_BONES[11],
    HORSE_BONES[12],
    HORSE_BONES[13],
    HORSE_BONES[14],
    HORSE_BONES[15],
    HORSE_BONES[16],
    HORSE_BONES[17],
    HORSE_BONES[18],
    bone(LEFT_CHEST_BOXES, BODY as u8, [6.0, -8.0, 0.0], [0.0, -FRAC_PI_2, 0.0]),
    bone(RIGHT_CHEST_BOXES, BODY as u8, [-6.0, -8.0, 0.0], [0.0, FRAC_PI_2, 0.0]),
];

// `BabyHorseModel.createBabyMesh`'s parts (the horse's, skeleton horse's
// and zombie horse's foals).
const FOAL_BODY: usize = 0;
const FOAL_TAIL: usize = 1;
const FOAL_HEAD_PARTS: usize = 6;
const FOAL_HEAD: usize = 7;
const FOAL_LEG: [f32; 3] = [3.0, 9.0, 3.0];
static FOAL_BODY_BOXES: &[Cuboid] = &[jtex([-4.0, -3.5, -7.0], [8.0, 7.0, 14.0], [0, 13])];
static FOAL_TAIL_BOXES: &[Cuboid] = &[jtex([-1.5, -1.5, -1.0], [3.0, 3.0, 8.0], [24, 34])];
static FOAL_LEFT_HIND_BOXES: &[Cuboid] = &[jtex([-1.5, -1.0, -1.5], FOAL_LEG, [12, 46])];
static FOAL_RIGHT_HIND_BOXES: &[Cuboid] = &[jtex([-1.5, -1.0, -1.5], FOAL_LEG, [0, 46])];
static FOAL_LEFT_FRONT_BOXES: &[Cuboid] = &[jtex([-1.5, -1.0, -1.5], FOAL_LEG, [12, 34])];
static FOAL_RIGHT_FRONT_BOXES: &[Cuboid] = &[jtex([-1.5, -1.0, -1.5], FOAL_LEG, [0, 34])];
static FOAL_NECK_BOXES: &[Cuboid] = &[jtex([-2.0, -6.0, -2.0], [4.0, 8.0, 4.0], [30, 0])];
static FOAL_HEAD_BOXES: &[Cuboid] = &[jtex([-3.0, -3.9484, -6.705], [6.0, 4.0, 9.0], [0, 0])];
static FOAL_LEFT_EAR_BOXES: &[Cuboid] = &[jtex([-1.0, -2.5, -0.8], [2.0, 3.0, 1.0], [0, 4])];
static FOAL_RIGHT_EAR_BOXES: &[Cuboid] = &[jtex([-1.0, -2.5, -0.5], [2.0, 3.0, 1.0], [0, 0])];
static FOAL_BONES: &[Bone] = &[
    bone(FOAL_BODY_BOXES, ROOT, [0.0, 12.5, 0.0], [0.0; 3]),
    bone(FOAL_TAIL_BOXES, FOAL_BODY as u8, [0.0, -1.0, 7.0], [-0.7418, 0.0, 0.0]),
    bone(FOAL_LEFT_HIND_BOXES, ROOT, [2.4, 16.0, 5.4], [0.0; 3]),
    bone(FOAL_RIGHT_HIND_BOXES, ROOT, [-2.4, 16.0, 5.4], [0.0; 3]),
    bone(FOAL_LEFT_FRONT_BOXES, ROOT, [2.4, 16.0, -5.4], [0.0; 3]),
    bone(FOAL_RIGHT_FRONT_BOXES, ROOT, [-2.4, 16.0, -5.4], [0.0; 3]),
    bone(FOAL_NECK_BOXES, ROOT, [0.0, 10.0, -6.0], [0.6109, 0.0, 0.0]),
    bone(FOAL_HEAD_BOXES, FOAL_HEAD_PARTS as u8, [0.0, -6.0516, -0.2951], [0.0; 3]),
    bone(FOAL_LEFT_EAR_BOXES, FOAL_HEAD as u8, [2.0, -4.2484, 1.9451], [0.0, 0.0, 0.2618]),
    bone(FOAL_RIGHT_EAR_BOXES, FOAL_HEAD as u8, [-2.0, -4.2484, 1.645], [0.0, 0.0, -0.2618]),
];

// `BabyDonkeyModel.createBabyLayer`'s parts (the donkey's and mule's
// foals): the legs and head hang from the body, and the tail, neck and
// head turn on empty parts.
const DONKEY_FOAL_BODY: usize = 0;
const DONKEY_FOAL_TAIL: usize = 1;
const DONKEY_FOAL_HEAD_PARTS: usize = 7;
const DONKEY_FOAL_HEAD: usize = 9;
const DONKEY_FOAL_LEG: [f32; 3] = [3.0, 8.0, 3.0];
const DONKEY_FOAL_EAR: [f32; 3] = [-2.0, -6.5, -0.3];
static DONKEY_FOAL_BODY_BOXES: &[Cuboid] = &[jtex([-5.0, -3.0, -7.0], [8.0, 6.0, 14.0], [0, 13])];
static DONKEY_FOAL_TAIL_BOXES: &[Cuboid] = &[jtex([-2.5, -1.0, -0.5], [3.0, 3.0, 8.0], [24, 33])];
static DONKEY_FOAL_LEFT_HIND_BOXES: &[Cuboid] = &[jtex([-2.5, -1.5, -1.5], DONKEY_FOAL_LEG, [12, 44])];
static DONKEY_FOAL_RIGHT_HIND_BOXES: &[Cuboid] = &[jtex([-2.5, -1.5, -1.5], DONKEY_FOAL_LEG, [0, 44])];
static DONKEY_FOAL_LEFT_FRONT_BOXES: &[Cuboid] = &[jtex([-2.5, -1.5, -1.5], DONKEY_FOAL_LEG, [12, 33])];
static DONKEY_FOAL_RIGHT_FRONT_BOXES: &[Cuboid] = &[jtex([-2.5, -1.5, -1.5], DONKEY_FOAL_LEG, [0, 33])];
static DONKEY_FOAL_NECK_BOXES: &[Cuboid] = &[jtex([-3.0, -6.0, -3.0], [4.0, 8.0, 4.0], [30, 9])];
static DONKEY_FOAL_HEAD_BOXES: &[Cuboid] = &[jtex([-4.0, -3.6, -8.4], [6.0, 4.0, 9.0], [0, 0])];
static DONKEY_FOAL_LEFT_EAR_BOXES: &[Cuboid] = &[jtex(DONKEY_FOAL_EAR, [2.0, 7.0, 1.0], [0, 0])];
static DONKEY_FOAL_RIGHT_EAR_BOXES: &[Cuboid] = &[jtex(DONKEY_FOAL_EAR, [2.0, 7.0, 1.0], [22, 0]).mirrored()];
static DONKEY_FOAL_BONES: &[Bone] = &[
    bone(DONKEY_FOAL_BODY_BOXES, ROOT, [1.0, 14.0, 0.0], [0.0; 3]),
    bone(&[], DONKEY_FOAL_BODY as u8, [0.0, -1.5, 6.5], [0.0; 3]),
    bone(DONKEY_FOAL_TAIL_BOXES, DONKEY_FOAL_TAIL as u8, [0.0; 3], [-0.7418, 0.0, 0.0]),
    bone(DONKEY_FOAL_LEFT_HIND_BOXES, DONKEY_FOAL_BODY as u8, [2.25, 3.5, 5.25], [0.0; 3]),
    bone(DONKEY_FOAL_RIGHT_HIND_BOXES, DONKEY_FOAL_BODY as u8, [-2.4, 3.5, 5.4], [0.0; 3]),
    bone(DONKEY_FOAL_LEFT_FRONT_BOXES, DONKEY_FOAL_BODY as u8, [2.4, 3.5, -5.3], [0.0; 3]),
    bone(DONKEY_FOAL_RIGHT_FRONT_BOXES, DONKEY_FOAL_BODY as u8, [-2.4, 3.5, -5.4], [0.0; 3]),
    bone(&[], DONKEY_FOAL_BODY as u8, [0.0, -3.0, -5.0], [0.0; 3]),
    bone(DONKEY_FOAL_NECK_BOXES, DONKEY_FOAL_HEAD_PARTS as u8, [0.0; 3], [FRAC_PI_8, 0.0, 0.0]),
    bone(&[], DONKEY_FOAL_HEAD_PARTS as u8, [0.0, -5.0, -3.0], [0.0; 3]),
    bone(DONKEY_FOAL_HEAD_BOXES, DONKEY_FOAL_HEAD as u8, [0.0, -1.0, 1.0], [FRAC_PI_8, 0.0, 0.0]),
    bone(DONKEY_FOAL_LEFT_EAR_BOXES, DONKEY_FOAL_HEAD as u8, [2.0, -3.5, -1.0], [0.48, 0.0, 0.48]),
    bone(DONKEY_FOAL_RIGHT_EAR_BOXES, DONKEY_FOAL_HEAD as u8, [-2.0, -3.5, -1.0], [0.48, 0.0, -0.48]),
];

// ---------------------------------------------------------------- posing

/// How `animateHeadPartsPlacement` places the head: `AbstractEquineModel`'s,
/// `BabyHorseModel`'s or `BabyDonkeyModel`'s.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    Adult,
    Foal,
    DonkeyFoal,
}

/// The parts `AbstractEquineModel.setupAnim` moves and each model's
/// overrides: `getLegStandingYOffset`, `getLegStandingZOffset`,
/// `getLegStandAngle`, `getLegStandingXRotOffset`, `getTailXRotOffset`
/// and `ageScale`.
#[derive(Clone, Copy)]
struct Equine {
    body: usize,
    tail: usize,
    head_parts: usize,
    /// Left hind, right hind, left front, right front.
    legs: [usize; 4],
    stand_y: f32,
    stand_z: f32,
    stand_angle: f32,
    stand_x_rot: f32,
    tail_x: f32,
    age_scale: f32,
    placement: Placement,
}

const ADULT: Equine = Equine {
    body: BODY,
    tail: TAIL,
    head_parts: HEAD_PARTS,
    legs: [LEFT_HIND_LEG, RIGHT_HIND_LEG, LEFT_FRONT_LEG, RIGHT_FRONT_LEG],
    stand_y: 12.0,
    stand_z: 4.0,
    stand_angle: PI / 12.0,
    stand_x_rot: -PI / 3.0,
    tail_x: 0.0,
    age_scale: 1.0,
    placement: Placement::Adult,
};
const FOAL: Equine = Equine {
    body: FOAL_BODY,
    tail: FOAL_TAIL,
    head_parts: FOAL_HEAD_PARTS,
    legs: [2, 3, 4, 5],
    stand_y: 4.0,
    stand_z: 0.0,
    stand_angle: PI / 12.0,
    stand_x_rot: -PI / 3.0,
    tail_x: -FRAC_PI_2,
    age_scale: 0.5,
    placement: Placement::Foal,
};
const DONKEY_FOAL: Equine = Equine {
    body: DONKEY_FOAL_BODY,
    tail: DONKEY_FOAL_TAIL,
    head_parts: DONKEY_FOAL_HEAD_PARTS,
    legs: [3, 4, 5, 6],
    stand_y: 1.0,
    stand_z: 0.5,
    stand_angle: PI / 3.0,
    stand_x_rot: 0.0,
    tail_x: -FRAC_PI_4,
    age_scale: 0.5,
    placement: Placement::DonkeyFoal,
};

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + (b - a) * t
}

/// `AbstractEquineModel.setupAnim` with the model's overrides: the head
/// (turned within 20 degrees) nods with a fast walk, lowers to graze
/// (`eatAnim`), shakes as it chews (`mouthAnim`) and lifts as it rears
/// (`standAnim`); rearing tips the body up 45 degrees, lifts the front
/// legs pawing on `cos(ageInTicks * 0.6 + pi)` and angles the hind legs;
/// the legs walk (a fifth as fast in water) and the tail lifts with the
/// walk and swishes while `tailCounter` runs. `BabyDonkeyModel` holds the
/// head 30 degrees up and lowers it only to 90 degrees to graze.
fn animate(r: &mut Rig, m: &Mob, time: f32, alpha: f32, e: Equine) {
    let age = age_ticks(time);
    let s = m.mount.as_ref();
    let (eating, standing, feeding) = s.map_or((0.0, 0.0, 0.0), |s| {
        (s.eat_anim(alpha), s.stand_anim(alpha), lerp(alpha, s.mouth_anim_o, s.mouth_anim))
    });
    let yaw = m.head_yaw.to_degrees().clamp(-20.0, 20.0).to_radians();
    let (pos, speed) = (m.limb_phase, m.limb_amp);
    let mut look = head_x(m);
    if speed > 0.2 {
        look += (pos * 0.8).cos() * 0.15 * speed;
    }
    let (look, grazing) = if e.placement == Placement::DonkeyFoal {
        // `BabyDonkeyModel.setupAnim` sets the head's pitch again.
        ((-30f32).to_radians(), FRAC_PI_2)
    } else {
        (look, 2.181_661_6)
    };
    let i_standing = 1.0 - standing;
    let rest = 1.0 - standing.max(eating);
    let hp = e.head_parts;
    let base = rest * (FRAC_PI_6 + look + feeding * age.sin() * 0.05);
    r.x_rot(hp, standing * (PI / 12.0 + look) + eating * (grazing + age.sin() * 0.05) + base);
    r.y_rot(hp, standing * yaw + rest * yaw);
    let [y, z] = [r.at[hp][1], r.at[hp][2]];
    r.at[hp][1] = match e.placement {
        Placement::Adult => y + lerp(eating, lerp(standing, 0.0, -8.0), 7.0),
        Placement::Foal => y + lerp(eating, lerp(standing, 0.0, -2.0), 2.0),
        Placement::DonkeyFoal => lerp(eating, y, -1.2),
    };
    r.at[hp][2] = lerp(standing, z, if e.placement == Placement::DonkeyFoal { -3.6 } else { -4.0 });
    r.x_rot(e.body, standing * -FRAC_PI_4 + i_standing * r.rot[e.body][0]);
    let [lh, rh, lf, rf] = e.legs;
    r.at[lf][1] -= e.stand_y * standing;
    r.at[lf][2] += e.stand_z * standing;
    r.at[rf][1] = r.at[lf][1];
    r.at[rf][2] = r.at[lf][2];
    let water = if m.in_water { 0.2 } else { 1.0 };
    let leg = (water * pos * motion::WALK_FREQ + PI).cos();
    let leg_x = leg * 0.8 * speed;
    let stand_angle = e.stand_angle * standing;
    let bob = (age * 0.6 + PI).cos();
    r.x_rot(lh, stand_angle - leg * 0.5 * speed * i_standing);
    r.x_rot(rh, stand_angle + leg * 0.5 * speed * i_standing);
    r.x_rot(lf, (e.stand_x_rot + bob) * standing + leg_x * i_standing);
    r.x_rot(rf, (e.stand_x_rot - bob) * standing - leg_x * i_standing);
    if e.placement == Placement::DonkeyFoal {
        // `offsetLegPositionWhenStanding`, as Java writes it (the right
        // hind leg follows the left's lifted height).
        r.at[lh][1] = lerp(standing, r.at[lh][1], -0.3);
        r.at[rh][1] = lerp(standing, r.at[lh][1], -0.3);
    }
    r.x_rot(e.tail, e.tail_x + FRAC_PI_6 + speed * 0.75);
    r.at[e.tail][1] += speed * e.age_scale;
    r.at[e.tail][2] += speed * 2.0 * e.age_scale;
    r.y_rot(e.tail, if m.anim.tail_counter > 0 { (age * 0.7).cos() } else { 0.0 });
}

/// `LayerDefinitions`' `MeshTransformer.scaling` of each adult model: the
/// living horse's 1.1 (its body, armor and saddle layers), `DonkeyModel`'s
/// 0.87 and 0.92; the undead horses' are unscaled.
pub(in crate::entity::model) fn model_scale(kind: MobKind) -> f32 {
    match kind {
        MobKind::Horse => 1.1,
        MobKind::Donkey => 0.87,
        MobKind::Mule => 0.92,
        _ => 1.0,
    }
}

/// An adult horse, donkey, mule, skeleton horse or zombie horse: its coat
/// with the horse's markings and armor as further layers, the saddle model
/// when saddled (its reins only while ridden), a donkey's or mule's chests
/// when it carries them.
pub(in crate::entity::model) fn adult(m: &Mob, time: f32, alpha: f32) -> Parts {
    let donkey = matches!(m.kind, MobKind::Donkey | MobKind::Mule);
    let mut r = Rig::new(if donkey { DONKEY_BONES } else { HORSE_BONES });
    // `scaling(f)`: the root part scaled by f, 24.016 * (1 - f) lower.
    let f = model_scale(m.kind);
    r.at[MODEL_ROOT][1] = 24.016 * (1.0 - f);
    r.scale[MODEL_ROOT] = [f; 3];
    animate(&mut r, m, time, alpha, ADULT);
    let s = m.mount.as_ref();
    let saddled = s.is_some_and(|s| s.saddled());
    for i in [SADDLE, LEFT_SADDLE_MOUTH, RIGHT_SADDLE_MOUTH, HEAD_SADDLE, MOUTH_SADDLE_WRAP] {
        r.shown[i] = saddled;
    }
    // `EquineSaddleModel.setupAnim`: the reins only while ridden.
    let ridden = saddled && s.is_some_and(|s| s.ridden());
    r.shown[LEFT_SADDLE_LINE] = ridden;
    r.shown[RIGHT_SADDLE_LINE] = ridden;
    if donkey {
        // `DonkeyModel.setupAnim`.
        let chest = s.is_some_and(|s| s.chest);
        r.shown[LEFT_CHEST] = chest;
        r.shown[RIGHT_CHEST] = chest;
    }
    let mut p = r.parts();
    p.skin_all(coat_skin(m));
    let saddle = Skin::one(saddle_texture(m.kind));
    for boxes in SADDLE_PARTS {
        if let Some(i) = find(&p, boxes) {
            p.data[i].skin = saddle;
        }
    }
    p
}

/// A foal (`BabyHorseModel` or `BabyDonkeyModel`): its coat, and a horse
/// foal's markings (`HorseMarkingLayer`'s `*_baby` textures). Foals wear
/// no saddle, armor or chest.
pub(in crate::entity::model) fn baby(m: &Mob, time: f32, alpha: f32) -> Parts {
    let donkey = matches!(m.kind, MobKind::Donkey | MobKind::Mule);
    let (bones, e) = if donkey { (DONKEY_FOAL_BONES, DONKEY_FOAL) } else { (FOAL_BONES, FOAL) };
    let mut r = Rig::new(bones);
    animate(&mut r, m, time, alpha, e);
    let mut p = r.parts();
    p.skin_all(coat_skin(m));
    p
}

/// The coat's layers, bottom first: the renderer's coat, then
/// `HorseMarkingLayer`'s markings (a horse's), then the `horse_body`
/// armor's layers (an adult horse's or undead horse's).
fn coat_skin(m: &Mob) -> Skin {
    let s = m.mount.as_ref();
    let baby = m.is_baby();
    let coat = match (m.kind, baby) {
        (MobKind::Donkey, false) => skins::DONKEY,
        (MobKind::Donkey, true) => skins::DONKEY_BABY,
        (MobKind::Mule, false) => skins::MULE,
        (MobKind::Mule, true) => skins::MULE_BABY,
        (MobKind::SkeletonHorse, false) => skins::SKELETON_HORSE,
        (MobKind::SkeletonHorse, true) => skins::SKELETON_HORSE_BABY,
        (MobKind::ZombieHorse, false) => skins::ZOMBIE_HORSE,
        (MobKind::ZombieHorse, true) => skins::ZOMBIE_HORSE_BABY,
        (_, baby) => {
            let first = if baby { skins::HORSE_BABY } else { skins::HORSE };
            first + Tex::from(s.map_or(0, |s| s.variant).min(6))
        }
    };
    let marking = s.filter(|s| m.kind == MobKind::Horse && s.marking > 0).map(|s| {
        (if baby { skins::HORSE_MARKINGS_BABY } else { skins::HORSE_MARKINGS }) + Tex::from(s.marking.min(4) - 1)
    });
    let armored = !baby && matches!(m.kind, MobKind::Horse | MobKind::SkeletonHorse | MobKind::ZombieHorse);
    let [armor, overlay] = if armored { armor_textures(m) } else { [None, None] };
    Skin::layers(&[Some(coat), marking, armor, overlay])
}

/// The `horse_body` textures of the armor in the body slot: leather's
/// dyed layer and its overlay, or the metal's one.
fn armor_textures(m: &Mob) -> [Option<Tex>; 2] {
    use crate::item::ArmorMaterial;
    let material = m.mount.as_ref().and_then(|s| s.slots[1]).and_then(|stack| match stack.item.body_armor() {
        Some((crate::equipment::BodyArmor::Horse, material)) => Some(material),
        _ => None,
    });
    let one = |i: Tex| [Some(skins::HORSE_ARMOR + i), None];
    match material {
        Some(ArmorMaterial::Leather) => [Some(skins::HORSE_LEATHER_ARMOR), Some(skins::HORSE_ARMOR + 1)],
        Some(ArmorMaterial::Copper) => one(2),
        Some(ArmorMaterial::Iron) => one(3),
        Some(ArmorMaterial::Gold) => one(4),
        Some(ArmorMaterial::Diamond) => one(5),
        Some(ArmorMaterial::Netherite) => one(6),
        _ => [None, None],
    }
}

/// The colour leather horse armor's dyed layer takes: the stack's
/// `dyed_color`, or `DyedItemColor.LEATHER_COLOR` undyed.
pub(in crate::entity::model) fn leather_dye(m: &Mob) -> Rgb {
    m.mount
        .as_ref()
        .and_then(|s| s.slots[1])
        .and_then(|stack| crate::inventory::components::dye_tint(&stack))
        .unwrap_or(crate::inventory::components::LEATHER_COLOR)
}

/// The saddle texture each kind's `SimpleEquipmentLayer` draws.
fn saddle_texture(kind: MobKind) -> Tex {
    skins::EQUINE_SADDLE
        + match kind {
            MobKind::Donkey => 1,
            MobKind::Mule => 2,
            MobKind::SkeletonHorse => 3,
            MobKind::ZombieHorse => 4,
            _ => 0,
        }
}

// ---------------------------------------------------------------- art

/// Which rig a texture is painted on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shape {
    Horse,
    Donkey,
    Foal,
    DonkeyFoal,
}

/// What a box is, for painting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Body,
    Tail,
    Neck,
    Head,
    Mane,
    Muzzle,
    Ear,
    Leg,
    Chest,
    /// The saddle model's own parts.
    Gear,
}

impl Shape {
    fn bones(self) -> &'static [Bone] {
        match self {
            Shape::Horse => HORSE_BONES,
            Shape::Donkey => DONKEY_BONES,
            Shape::Foal => FOAL_BONES,
            Shape::DonkeyFoal => DONKEY_FOAL_BONES,
        }
    }

    fn foal(self) -> bool {
        matches!(self, Shape::Foal | Shape::DonkeyFoal)
    }

    fn role(self, bone: usize) -> Role {
        match (self, bone) {
            (Shape::Horse | Shape::Donkey, BODY) => Role::Body,
            (Shape::Horse | Shape::Donkey, TAIL) => Role::Tail,
            (Shape::Horse | Shape::Donkey, HEAD_PARTS) => Role::Neck,
            (Shape::Horse | Shape::Donkey, HEAD) => Role::Head,
            (Shape::Horse | Shape::Donkey, MANE) => Role::Mane,
            (Shape::Horse | Shape::Donkey, UPPER_MOUTH) => Role::Muzzle,
            (Shape::Horse | Shape::Donkey, LEFT_EAR | RIGHT_EAR) => Role::Ear,
            (Shape::Horse | Shape::Donkey, LEFT_HIND_LEG..=RIGHT_FRONT_LEG) => Role::Leg,
            (Shape::Horse | Shape::Donkey, LEFT_CHEST | RIGHT_CHEST) => Role::Chest,
            (Shape::Horse | Shape::Donkey, _) => Role::Gear,
            (Shape::Foal, 0) | (Shape::DonkeyFoal, 0) => Role::Body,
            (Shape::Foal, 1) | (Shape::DonkeyFoal, 2) => Role::Tail,
            (Shape::Foal, 2..=5) | (Shape::DonkeyFoal, 3..=6) => Role::Leg,
            (Shape::Foal, 6) | (Shape::DonkeyFoal, 8) => Role::Neck,
            (Shape::Foal, 7) | (Shape::DonkeyFoal, 10) => Role::Head,
            _ => Role::Ear,
        }
    }
}

/// A texel's place on its face of the net (`ModelPart.Cube`'s polygons):
/// Java's face, x from the face's left and y from its top, as
/// [`Image::paint_box`] gives them, and the face's size. On the top and
/// bottom the last row is at the box's front; on the right side (`West`)
/// the last column, on the left (`East`) the first; the front's first
/// column is on the mob's right, the back's on its left.
#[derive(Clone, Copy, Debug)]
pub(super) struct OnFace {
    pub face: Face,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl OnFace {
    pub fn of(bones: &[Bone], at: &At) -> OnFace {
        let tex = bones[at.bone].boxes[at.cube].tex.expect("a textured box");
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            let [x0, y0, w, h] = skins::rect(face, &tex).map(|v| v as i32);
            let [tx, ty] = at.texel;
            if (x0..x0 + w).contains(&tx) && (y0..y0 + h).contains(&ty) {
                return OnFace { face, x: tx - x0, y: ty - y0, w, h };
            }
        }
        unreachable!("a texel off its box's net")
    }
    pub fn side(self) -> bool {
        matches!(self.face, Face::West | Face::East)
    }
    pub fn top(self) -> bool {
        self.face == Face::Down
    }
    pub fn bottom(self) -> bool {
        self.face == Face::Up
    }
    pub fn front(self) -> bool {
        self.face == Face::North
    }
    pub fn back(self) -> bool {
        self.face == Face::South
    }
    /// Texels back from the box's front edge, on its sides, top and
    /// bottom.
    pub fn depth(self) -> i32 {
        match self.face {
            Face::West => self.w - 1 - self.x,
            Face::East => self.x,
            Face::Down | Face::Up => self.h - 1 - self.y,
            _ => 0,
        }
    }
    /// Texels in from the nearer side edge, on the top, bottom, front and
    /// back.
    pub fn inset(self) -> i32 {
        self.x.min(self.w - 1 - self.x)
    }
}

/// Paints every box of `shape`'s rig at rest that `f` paints.
fn paint_shape(img: &mut Image, shape: Shape, mut f: impl FnMut(Role, OnFace, &At) -> Option<Rgba>) {
    let bones = shape.bones();
    paint_bones(img, bones, |at| f(shape.role(at.bone), OnFace::of(bones, at), at));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Breed {
    Horse,
    Donkey,
    Mule,
    Skeleton,
    Zombie,
}

/// A coat's colours: the body's, the belly's, the mane's and tail's, the
/// muzzle's, the lower legs', the hooves'.
#[derive(Clone, Copy)]
struct Coat {
    breed: Breed,
    base: Rgb,
    belly: Rgb,
    mane: Rgb,
    muzzle: Rgb,
    sock: Rgb,
    hoof: Rgb,
    /// A grey's dapples.
    dapple: bool,
}

const fn horse(base: Rgb, belly: Rgb, mane: Rgb, muzzle: Rgb, sock: Rgb, hoof: Rgb) -> Coat {
    Coat { breed: Breed::Horse, base, belly, mane, muzzle, sock, hoof, dapple: false }
}

/// `Horse.Variant`'s coats: white, creamy, chestnut, brown (a bay, with
/// black points), black, gray (dappled) and dark brown.
const COATS: [Coat; 7] = [
    horse([226, 222, 210], [240, 238, 230], [206, 200, 188], [176, 164, 156], [222, 218, 206], [112, 104, 96]),
    horse([200, 164, 106], [222, 196, 146], [238, 224, 188], [150, 118, 84], [184, 146, 94], [98, 76, 54]),
    horse([158, 92, 46], [182, 120, 72], [124, 66, 32], [112, 70, 46], [132, 74, 38], [72, 52, 38]),
    horse([116, 72, 42], [140, 98, 64], [40, 31, 26], [70, 52, 42], [46, 36, 30], [44, 36, 30]),
    horse([46, 42, 40], [64, 58, 54], [28, 26, 26], [58, 52, 50], [40, 37, 35], [34, 31, 29]),
    Coat {
        dapple: true,
        ..horse([142, 138, 132], [176, 172, 166], [92, 88, 86], [84, 80, 78], [104, 100, 96], [62, 60, 58])
    },
    horse([76, 54, 38], [98, 74, 54], [38, 28, 22], [60, 46, 38], [56, 40, 30], [40, 32, 26]),
];
const DONKEY_COAT: Coat = Coat {
    breed: Breed::Donkey,
    base: [138, 128, 114],
    belly: [212, 204, 190],
    mane: [70, 62, 54],
    muzzle: [214, 206, 194],
    sock: [120, 110, 98],
    hoof: [62, 56, 50],
    dapple: false,
};
const MULE_COAT: Coat = Coat {
    breed: Breed::Mule,
    base: [104, 68, 44],
    belly: [150, 116, 86],
    mane: [56, 38, 28],
    muzzle: [176, 146, 116],
    sock: [86, 56, 36],
    hoof: [52, 40, 32],
    dapple: false,
};
const SKELETON_COAT: Coat = Coat {
    breed: Breed::Skeleton,
    base: [222, 218, 200],
    belly: [178, 172, 152],
    mane: [196, 190, 170],
    muzzle: [236, 232, 216],
    sock: [204, 198, 178],
    hoof: [150, 144, 126],
    dapple: false,
};
const ZOMBIE_COAT: Coat = Coat {
    breed: Breed::Zombie,
    base: [100, 126, 78],
    belly: [126, 150, 98],
    mane: [52, 64, 40],
    muzzle: [82, 104, 64],
    sock: [86, 110, 66],
    hoof: [56, 60, 44],
    dapple: false,
};

const EYE: Rgb = [24, 20, 18];
const IRIS: Rgb = [62, 40, 28];
const GLINT: Rgb = [236, 232, 224];
const NOSTRIL: Rgb = [30, 24, 22];

/// A coat's texel on the horse's or donkey's rig or a foal's.
fn coat_texel(c: &Coat, foal: bool, role: Role, o: OnFace, at: &At) -> Option<Rgba> {
    match c.breed {
        Breed::Skeleton => bones_texel(c, foal, role, o, at),
        Breed::Zombie => zombie_texel(c, foal, role, o, at),
        _ => hide_texel(c, foal, role, o, at),
    }
}

/// A living coat: fur, a paler belly, a darker mane and tail, eyes,
/// nostrils and hooves; a donkey's dorsal stripe and shoulder cross, pale
/// muzzle and belly and long dark-tipped ears, its mane on its neck (Java's
/// donkey and mule textures leave the mane box clear).
fn hide_texel(c: &Coat, foal: bool, role: Role, o: OnFace, at: &At) -> Option<Rgba> {
    let asinine = matches!(c.breed, Breed::Donkey | Breed::Mule);
    let hair = |rgb: Rgb| fur(rgb, at, 0.16);
    let mane = |at: &At| fur(c.mane, at, 0.34);
    let dappled = |rgb: Rgb| {
        let [x, y] = at.texel;
        if c.dapple && hash(x / 2, y / 2, 0xDA7) > 0.62 && (x + y) % 2 == 0 {
            hair(mix(rgb, c.belly, 0.7))
        } else {
            hair(rgb)
        }
    };
    Some(match role {
        Role::Body => match o.face {
            Face::Down => {
                if asinine && o.inset() >= o.w / 2 - 1 {
                    // The dorsal stripe.
                    hair(c.mane)
                } else {
                    dappled(mix(c.base, c.mane, 0.1))
                }
            }
            Face::Up => hair(c.belly),
            Face::North => hair(mix(c.base, c.belly, 0.15)),
            Face::South => {
                if o.inset() >= o.w / 2 - 1 && o.y <= 1 {
                    hair(mix(c.base, c.mane, 0.5))
                } else {
                    dappled(c.base)
                }
            }
            _ => {
                let low = o.y as f32 - o.h as f32 * 0.55;
                let rgb = if low > 0.0 { mix(c.base, c.belly, low / (o.h as f32 * 0.45)) } else { c.base };
                if c.breed == Breed::Donkey && !foal && (4..=5).contains(&o.depth()) && o.y < 4 {
                    // The cross over the shoulders.
                    hair(c.mane)
                } else {
                    dappled(rgb)
                }
            }
        },
        Role::Tail => {
            if (foal && o.back()) || (!foal && o.bottom()) {
                // The tip's end face is clear, as Java's.
                return None;
            }
            if foal && c.breed != Breed::Horse && (o.top() || o.bottom()) && (o.x + o.y) % 8 == 0 {
                return None;
            }
            if !foal && o.y >= o.h - 2 && (o.x + o.y) % 2 == 1 && !o.top() {
                // A ragged tip.
                return None;
            }
            if asinine && !foal && o.y < o.h - 5 {
                // A thin tail with a dark tuft.
                hair(c.base)
            } else {
                mane(at)
            }
        }
        Role::Neck => {
            let back = o.back() || (o.side() && o.depth() >= o.w - 2) || o.top();
            if back && (asinine || foal) {
                // A donkey's (and a foal's short) mane, on the neck.
                mane(at)
            } else if o.front() {
                hair(mix(c.base, c.belly, 0.35))
            } else {
                dappled(c.base)
            }
        }
        Role::Mane => {
            if asinine {
                return None;
            }
            mane(at)
        }
        Role::Head => head_texel(c, foal, o, at),
        Role::Muzzle => muzzle_texel(c, o, at),
        Role::Ear => {
            if o.front() && o.y > 0 {
                hair(mix(c.base, [90, 64, 56], 0.45))
            } else if asinine && o.y < 2 {
                hair(c.mane)
            } else {
                hair(c.base)
            }
        }
        Role::Leg => {
            if o.bottom() {
                return Some(shade(c.hoof, 0.72));
            }
            if o.top() {
                return Some(hair(c.base));
            }
            let rows = o.h;
            if o.y >= rows - 2 {
                speckle(c.hoof, at, 0.06)
            } else if o.y as f32 >= rows as f32 * 0.45 {
                hair(c.sock)
            } else if o.y == rows / 3 {
                hair(mix(c.base, c.sock, 0.4))
            } else {
                hair(c.base)
            }
        }
        Role::Chest => chest_texel(o, at),
        Role::Gear => return None,
    })
}

/// The cranium (an adult's) or the whole head (a foal's, its muzzle in
/// front): eyes on the sides, a forelock, a foal's nostrils.
fn head_texel(c: &Coat, foal: bool, o: OnFace, at: &At) -> Rgba {
    let hair = |rgb: Rgb| fur(rgb, at, 0.16);
    let muzzle = foal && (o.front() || o.depth() < 3 && !o.back());
    if o.side() {
        let eye = if foal { 4 } else { 1 };
        let f = o.depth();
        if (o.y == 1 || o.y == 2) && (f == eye || foal && f == eye + 1) {
            let glint = foal && o.y == 1 && f == eye;
            return shade(
                if glint {
                    GLINT
                } else if o.y == 1 {
                    EYE
                } else {
                    IRIS
                },
                1.0,
            );
        }
    }
    if o.front() && foal {
        if o.y == 1 && (o.x == 1 || o.x == o.w - 2) {
            return shade(NOSTRIL, 1.0);
        }
        if o.y == o.h - 1 {
            return hair(mix(c.muzzle, NOSTRIL, 0.3));
        }
    }
    if o.top() && !muzzle && o.inset() >= o.w / 2 - 1 && o.y < 3 {
        // The forelock, between the ears.
        return fur(c.mane, at, 0.3);
    }
    if muzzle {
        hair(c.muzzle)
    } else if o.bottom() {
        hair(mix(c.base, c.belly, 0.3))
    } else {
        hair(c.base)
    }
}

/// An adult's muzzle (`upper_mouth`): nostrils, the lip line and a paler
/// or darker nose.
fn muzzle_texel(c: &Coat, o: OnFace, at: &At) -> Rgba {
    let hair = |rgb: Rgb| fur(rgb, at, 0.12);
    if o.front() {
        if o.y == 1 && (o.x == 0 || o.x == o.w - 1) {
            return shade(NOSTRIL, 1.0);
        }
        if o.y == o.h - 1 {
            return hair(mix(c.muzzle, NOSTRIL, 0.35));
        }
        return hair(c.muzzle);
    }
    if o.side() && o.y == o.h - 1 && o.depth() <= 1 {
        return hair(mix(c.muzzle, NOSTRIL, 0.4));
    }
    let k = if o.side() || o.top() { 1.0 - o.depth() as f32 / 4.0 } else { 1.0 };
    hair(mix(c.base, c.muzzle, k))
}

/// A donkey's or mule's pack: a plank box with a lid and an iron latch.
pub(super) fn chest_texel(o: OnFace, at: &At) -> Rgba {
    const WOOD: Rgb = [134, 94, 54];
    const FRAME: Rgb = [88, 58, 32];
    const LATCH: Rgb = [178, 178, 184];
    let rim = o.x == 0 || o.y == 0 || o.x == o.w - 1 || o.y == o.h - 1;
    if (o.front() || o.back()) && (3..=4).contains(&o.x) && (2..=3).contains(&o.y) {
        return speckle(LATCH, at, 0.08);
    }
    if rim || (!o.top() && !o.bottom() && o.y == 2) {
        speckle(FRAME, at, 0.06)
    } else {
        let plank = if o.y % 3 == 1 { 0.9 } else { 1.0 };
        shade(WOOD, plank + (at.noise(0x9A7) - 0.5) * 0.1)
    }
}

/// The skeleton horse's bones: an open rib cage, a vertebral column up
/// the neck's back, the skull with empty sockets, bare leg bones; no tail
/// or ears (Java's are clear: the cage 55 to 63% opaque on top and the
/// sides, the neck only its back and a third of its sides).
fn bones_texel(c: &Coat, foal: bool, role: Role, o: OnFace, at: &At) -> Option<Rgba> {
    let bone = |rgb: Rgb| speckle(rgb, at, 0.07);
    let lit = bone(c.base);
    let dim = bone(c.belly);
    let f = o.depth();
    let on = match role {
        Role::Tail | Role::Ear | Role::Gear | Role::Chest => false,
        Role::Body => {
            let spine = o.inset() >= o.w / 2 - 1;
            let hips = o.h.max(o.w) / 4 + 1;
            match o.face {
                // The spine, the ribs' tops, the pelvis and shoulders.
                Face::Down => {
                    spine
                        || (3..o.h - hips).contains(&f) && f % 3 == 0
                        || o.y < hips && o.inset() >= 1
                        || f < 3 && o.inset() >= 2
                }
                // The sternum and the ribs' ends.
                Face::Up => spine && f < o.h * 3 / 4 || f % 3 == 0 && (3..o.h - 3).contains(&f) && o.inset() <= 1,
                Face::North => o.y == 0 || spine,
                Face::South => o.y < o.h / 2 || spine && o.y < o.h * 7 / 10,
                // The ribs down the sides, the shoulder blade and hip.
                _ => {
                    o.y == 0
                        || (4..o.w - 6).contains(&f) && f % 3 != 2 && o.y < o.h * 8 / 10
                        || f < 4 && o.y < o.h / 2 + 1
                        || f >= o.w - 5 && o.y < o.h * 7 / 10
                }
            }
        }
        Role::Neck => o.back() || o.side() && (f >= o.w - 2 || f >= o.w - 4 && o.y % 3 == 0),
        Role::Mane => o.side() && o.y % 4 == 0,
        Role::Head => {
            let socket = if foal { 4 } else { 1 };
            match o.face {
                Face::Down => !(foal && f <= 1 && (2..=3).contains(&o.x)),
                Face::Up => o.inset() == 0 || o.y == 0,
                Face::North => o.y <= if foal { 2 } else { 1 },
                Face::South => !(o.y == o.h - 1 && o.inset() >= o.w / 2 - 1),
                _ => !((1..=2).contains(&o.y) && (f == socket || foal && f == socket + 1)),
            }
        }
        Role::Muzzle => match o.face {
            Face::Down => !(f <= 1 && o.inset() >= 1),
            Face::Up => o.inset() == 0 || o.y == 0,
            Face::North => o.y <= 2,
            Face::South => true,
            _ => !(o.y >= 3 && (1..=3).contains(&f)),
        },
        Role::Leg => match o.face {
            Face::Down => (o.x + o.y) % 2 == 0,
            Face::Up => true,
            // The outer side: the cannon bone and its joints.
            Face::West => !((4..=5).contains(&o.y) && o.inset() >= 1),
            Face::East => o.y >= o.h - 2,
            Face::North => o.inset() >= 1 || o.y >= o.h - 2,
            _ => (o.inset() >= 1 && o.x == o.w / 2) || o.y >= o.h - 2,
        },
    };
    if !on {
        return None;
    }
    Some(match role {
        Role::Leg if o.y >= o.h - 2 => bone(c.hoof),
        Role::Muzzle if o.front() && o.y == 2 => bone(if o.x % 2 == 0 { c.muzzle } else { c.belly }),
        Role::Head if o.side() && o.y == 3 => dim,
        Role::Body if o.side() && o.y > 0 && o.y % 3 == 0 => dim,
        _ => lit,
    })
}

/// The zombie horse: rotten hide with bare bone and wounds, its mane and
/// tail torn (Java's mane is clear behind and below and about half clear
/// on its sides; its tail a quarter clear).
fn zombie_texel(c: &Coat, foal: bool, role: Role, o: OnFace, at: &At) -> Option<Rgba> {
    let torn = |keep: f32| at.noise(0x2B1E) < keep;
    match role {
        Role::Mane => {
            let keep = match o.face {
                Face::Up | Face::South => 0.0,
                Face::West => 0.38,
                Face::East => 0.84,
                Face::Down => 0.75,
                _ => 1.0,
            };
            return torn(keep).then(|| fur(c.mane, at, 0.4));
        }
        Role::Tail if !foal => {
            if o.bottom() || (!o.top() && !torn(0.8)) {
                return None;
            }
            return Some(fur(c.mane, at, 0.4));
        }
        _ => {}
    }
    let rot = at.noise(0x207);
    if matches!(role, Role::Body | Role::Neck | Role::Leg) && !o.top() && !o.bottom() {
        if rot > 0.93 {
            // Bare bone.
            return Some(speckle([210, 204, 180], at, 0.08));
        }
        if rot > 0.88 {
            // A wound.
            return Some(speckle([104, 44, 38], at, 0.1));
        }
    }
    let out = hide_texel(c, foal, role, o, at)?;
    let eye = if foal { 4 } else { 1 };
    if role == Role::Head && o.side() && o.y == 1 && o.depth() == eye {
        // Pale, dead eyes.
        return Some(shade([190, 210, 160], 1.0));
    }
    let blotch = if at.noise(0x8107) > 0.7 { 0.82 } else { 1.0 };
    Some([
        (f32::from(out[0]) * blotch) as u8,
        (f32::from(out[1]) * blotch) as u8,
        (f32::from(out[2]) * blotch) as u8,
        255,
    ])
}

const MARK_WHITE: Rgb = [238, 236, 230];
const MARK_BLACK: Rgb = [34, 28, 24];

/// `HorseMarkingLayer`'s markings, over the coat: white (stockings and a
/// blaze), white field (a white rump and spots), white dots and black
/// dots. Clear everywhere else.
fn marking_texel(k: usize, foal: bool, role: Role, o: OnFace, at: &At) -> Option<Rgba> {
    let white = || speckle(MARK_WHITE, at, 0.04);
    let dots = |density: f32, seed: u32| at.noise(seed) < density;
    let f = o.depth();
    let leg_band = |above: i32| o.y >= o.h - 2 - above && o.y < o.h - 2 && !o.top() && !o.bottom();
    let blaze = |len: i32| o.top() && (o.w / 2 - 1..=o.w / 2).contains(&o.x) && f >= i32::from(foal) && f < len;
    match k {
        0 => {
            let on = match role {
                Role::Leg => leg_band(if foal { 2 } else { 4 }),
                Role::Head => blaze(if foal { 6 } else { 5 }),
                Role::Muzzle => o.top() && (1..=2).contains(&o.x) && f == o.h - 1,
                _ => false,
            };
            on.then(white)
        }
        1 => {
            let jitter = (hash(at.texel[0], 0, 0x3F1) * 3.0) as i32 - 1;
            let on = match (role, o.face) {
                (Role::Body, Face::Down) => o.y + jitter < o.h * 4 / 10,
                (Role::Body, Face::Up) => o.y + jitter < o.h / 5,
                (Role::Body, Face::South) => o.y + jitter < o.h * 3 / 10,
                (Role::Body, Face::North) => dots(0.15, 0x3F2),
                (Role::Body, _) => f + jitter >= o.w * 2 / 3 && o.y < o.h * 7 / 10 || dots(0.06, 0x3F3),
                (Role::Head, _) => blaze(6),
                (Role::Muzzle, Face::Down) => (1..=2).contains(&o.x) && f >= 2,
                (Role::Leg, _) => leg_band(2),
                _ => false,
            };
            on.then(white)
        }
        2 => {
            let density = match (role, o.face) {
                (Role::Body, Face::Down) => 0.36,
                (Role::Body, Face::Up) => 0.0,
                (Role::Body, Face::North) => 0.18,
                (Role::Body, Face::South) => 0.08,
                (Role::Body, _) => 0.28,
                (Role::Neck, Face::South) => 0.35,
                (Role::Neck, _) if o.side() => 0.27,
                (Role::Head | Role::Muzzle, Face::Down) => 0.36,
                (Role::Leg, _) => 0.05,
                _ => 0.0,
            };
            dots(density, 0x0D07).then(white)
        }
        _ => {
            let density = match (role, o.face) {
                (Role::Body, Face::Up) => 0.05,
                (Role::Body, Face::North) => 0.16,
                (Role::Body, _) => 0.55,
                (Role::Leg, Face::Down | Face::Up) => 0.0,
                (Role::Leg, _) => 0.17,
                (Role::Neck, _) => 0.2,
                _ => 0.0,
            };
            // Spots two texels wide.
            (hash(at.texel[0] / 2, at.texel[1], 0xB1AC) < density).then(|| speckle(MARK_BLACK, at, 0.1))
        }
    }
}

/// One saddle's leathers and metal.
#[derive(Clone, Copy)]
struct Tack {
    seat: Rgb,
    rim: Rgb,
    cloth: Rgb,
    trim: Rgb,
    metal: Rgb,
}

/// The five saddles: the horse's brown leather over a red cloth, the
/// donkey's tan over blue, the mule's dark over green, the skeleton
/// horse's bleached and the zombie horse's mouldy.
const TACK: [Tack; 5] = [
    Tack { seat: [124, 72, 40], rim: [78, 44, 24], cloth: [150, 40, 36], trim: [214, 176, 76], metal: [178, 178, 186] },
    Tack {
        seat: [164, 118, 70],
        rim: [108, 74, 42],
        cloth: [58, 84, 140],
        trim: [220, 206, 168],
        metal: [150, 150, 158],
    },
    Tack { seat: [88, 56, 36], rim: [56, 34, 22], cloth: [62, 112, 64], trim: [196, 160, 74], metal: [164, 164, 170] },
    Tack {
        seat: [150, 132, 108],
        rim: [104, 90, 72],
        cloth: [110, 104, 96],
        trim: [222, 216, 196],
        metal: [134, 136, 140],
    },
    Tack { seat: [96, 84, 56], rim: [62, 56, 36], cloth: [70, 92, 56], trim: [140, 128, 88], metal: [118, 112, 96] },
];

/// The saddle model's parts (Java's saddle textures are clear on the
/// horse's own boxes): the saddle's seat and cloth over the top, flaps and
/// stirrups down its sides (37% opaque, its front and back clear); the
/// bit rings; the headstall (a band over the poll and under the jaw, the
/// cheek straps, a browband) and noseband; the reins down one face of
/// their planes.
fn saddle_texel(t: &Tack, bone: usize, o: OnFace, at: &At) -> Option<Rgba> {
    let leather = |rgb: Rgb| speckle(rgb, at, 0.06);
    let f = o.depth();
    let on = match bone {
        SADDLE => match o.face {
            Face::Down => {
                return Some(if o.inset() == 0 {
                    // The cloth's edge.
                    if o.y % 2 == 0 { leather(t.trim) } else { leather(t.cloth) }
                } else if o.inset() == 1 {
                    leather(t.cloth)
                } else if f <= 1 || f >= o.h - 2 {
                    // The pommel and cantle.
                    leather(t.rim)
                } else {
                    shade(t.seat, 1.0 + (at.noise(0x5ED) - 0.5) * 0.08 + if o.inset() == 2 { -0.08 } else { 0.0 })
                });
            }
            Face::West | Face::East => {
                if o.y <= 2 {
                    return Some(if o.y == 2 { leather(t.trim) } else { leather(t.cloth) });
                }
                // The stirrup leather and its iron.
                (f == 4 && o.y <= 6) || (o.y == 7 && (3..=5).contains(&f))
            }
            _ => false,
        },
        LEFT_SADDLE_MOUTH | RIGHT_SADDLE_MOUTH => return Some(speckle(t.metal, at, 0.1)),
        LEFT_SADDLE_LINE | RIGHT_SADDLE_LINE => o.face == Face::West && o.y == 1,
        HEAD_SADDLE => match o.face {
            Face::Down | Face::Up => o.depth() == 3,
            Face::North => o.y == 1,
            Face::South => false,
            _ => f == 3 || o.y == 3 && f < 3,
        },
        MOUTH_SADDLE_WRAP => match o.face {
            Face::Down | Face::Up => o.y == 1,
            Face::North => false,
            Face::South => o.y == 3,
            _ => o.y >= 2,
        },
        _ => false,
    };
    on.then(|| leather(t.rim))
}

/// One horse armor's look: leather's dyed layer (pale grey, so the dye
/// shows) and its overlay, or a metal's plates.
#[derive(Clone, Copy)]
struct Plate {
    face: Rgb,
    edge: Rgb,
    shine: Rgb,
    stud: Rgb,
}

/// Copper, iron, gold, diamond, netherite.
const METALS: [Plate; 5] = [
    Plate { face: [196, 114, 72], edge: [146, 76, 46], shine: [236, 156, 106], stud: [92, 160, 128] },
    Plate { face: [202, 204, 210], edge: [128, 130, 138], shine: [238, 240, 244], stud: [94, 96, 104] },
    Plate { face: [240, 196, 62], edge: [180, 128, 30], shine: [255, 238, 146], stud: [204, 150, 40] },
    Plate { face: [92, 218, 210], edge: [38, 146, 148], shine: [196, 250, 246], stud: [24, 104, 108] },
    Plate { face: [78, 70, 74], edge: [44, 38, 42], shine: [116, 104, 108], stud: [150, 122, 70] },
];
const LEATHER_BASE: Rgb = [214, 214, 214];
const LEATHER_SEAM: Rgb = [168, 168, 168];

/// Where a metal barding covers a box: a peytral, flank and crupper plates
/// round the body with a gap under the saddle (larger on all but iron's,
/// as Java's), a crinet down the neck's crest, a chanfron over the face
/// with eye holes, greaves on the upper legs, guards on the ears.
fn plate_cover(iron: bool, role: Role, o: OnFace) -> bool {
    let f = o.depth();
    match (role, o.face) {
        (Role::Tail, _) | (_, Face::Up) => false,
        (Role::Body, Face::Down) => {
            let gap = if iron { 7..10 } else { 5..12 };
            !(gap.contains(&o.y) && o.inset() >= 1)
        }
        (Role::Body, Face::North) => o.y < o.h * 6 / 10,
        (Role::Body, Face::South) => o.y < o.h * 8 / 10 && !(o.y <= 1 && o.inset() >= o.w / 2 - 1),
        (Role::Body, _) => o.y < o.h - 1 && !((6..=7).contains(&f) && o.y <= 2),
        (Role::Neck, Face::North) => false,
        (Role::Neck, Face::Down) => true,
        (Role::Neck, Face::South) => o.y < o.h - 2,
        (Role::Neck, _) => f >= o.w - 3,
        (Role::Head, Face::Down | Face::South) => true,
        (Role::Head, Face::North) => o.y <= 2,
        (Role::Head, _) => o.y <= 3 && !((1..=2).contains(&o.y) && f == 1),
        (Role::Mane, Face::Down) => true,
        (Role::Mane, _) => o.y <= 6,
        (Role::Muzzle, Face::Down) => true,
        (Role::Muzzle, Face::North) => false,
        (Role::Muzzle, _) => o.side() && (o.y <= 1 || o.y == 2 && f >= 3),
        (Role::Leg, Face::Down) => true,
        (Role::Leg, Face::South) => o.y <= 4,
        (Role::Leg, _) => o.y <= 5,
        (Role::Ear, Face::Down) => true,
        (Role::Ear, _) => o.y <= 1,
        _ => false,
    }
}

/// Leather barding's dyed layer: a blanket over the back and flanks, a
/// breast strap and crupper, a crinet and headpiece, leg wraps. Its
/// overlay (undyed) adds the brass buckles and studs, the dark stitching
/// round its edges and the blanket's fringe.
fn leather_cover(role: Role, o: OnFace) -> bool {
    let f = o.depth();
    match (role, o.face) {
        (Role::Tail, _) | (_, Face::Up) => false,
        (Role::Body, Face::Down) => (3..=15).contains(&o.y),
        (Role::Body, Face::North) => o.y <= 3,
        (Role::Body, Face::South) => o.y <= 6 && !(o.y <= 1 && o.inset() >= o.w / 2 - 1),
        (Role::Body, _) => o.y <= 5 && (3..=20).contains(&f),
        (Role::Neck, Face::Down) => true,
        (Role::Neck, Face::South) => o.y <= 6,
        (Role::Neck, _) => o.side() && f >= o.w - 2,
        (Role::Head, Face::Down | Face::South) => true,
        (Role::Head, Face::North) => o.y <= 1,
        (Role::Head, _) => (o.y <= 2 && !(o.y >= 1 && f == 1)) || o.y == 3 && f >= o.w - 2,
        (Role::Mane, _) => o.side() && o.y <= 3,
        (Role::Muzzle, Face::Down) => (1..=2).contains(&o.x) && f >= 2,
        (Role::Muzzle, _) => o.side() && o.y == 0 && f >= 1,
        (Role::Leg, Face::Down) => true,
        (Role::Leg, Face::South) => o.y <= 3,
        (Role::Leg, _) => o.y <= 4,
        (Role::Ear, Face::Down) => true,
        (Role::Ear, _) => o.y <= 1,
        _ => false,
    }
}

/// A `horse_body` texture's texel: 0 leather, 1 its overlay, 2.. the
/// metals.
fn armor_texel(i: usize, role: Role, o: OnFace, at: &At) -> Option<Rgba> {
    let f = o.depth();
    match i {
        0 => leather_cover(role, o).then(|| {
            let seam = (o.top() || o.bottom()) && (o.y == 3 || o.y == 15) && role == Role::Body;
            if seam {
                speckle(LEATHER_SEAM, at, 0.04)
            } else {
                skins::grain(LEATHER_BASE, at.texel[0], at.texel[1], 0x1EA7, 0.06)
            }
        }),
        1 => {
            const BRASS: Rgb = [206, 168, 82];
            const STITCH: Rgb = [92, 64, 44];
            let stud = match (role, o.face) {
                (Role::Body, Face::Down) => (o.y == 4 || o.y == 14) && o.inset() == 1,
                (Role::Body, Face::North) => o.y == 2 && o.x == o.w / 2,
                (Role::Body, Face::West | Face::East) => o.y == 3 && (f == 6 || f == 15),
                (Role::Head, Face::North) => o.y == 0 && o.inset() == 0,
                (Role::Leg, Face::North) => o.y == 2 && o.inset() >= 1,
                _ => false,
            };
            if stud {
                return Some(speckle(BRASS, at, 0.08));
            }
            let stitch = match (role, o.face) {
                // The blanket's fringe along its hem and the stitching
                // round it.
                (Role::Body, Face::West | Face::East) => o.y == 5 && (3..=20).contains(&f) && f % 2 == 0,
                (Role::Body, Face::Down) => (o.y == 3 || o.y == 15) && o.inset() >= 1 && o.x % 2 == 0,
                (Role::Body, Face::South) => o.y == 6 && o.x % 2 == 1,
                (Role::Neck, Face::South) => o.y == 6,
                (Role::Head, Face::West | Face::East) => o.y == 2 && f >= 2,
                (Role::Leg, _) => o.y == 4 && !o.top() && !o.bottom(),
                _ => false,
            };
            stitch.then(|| speckle(STITCH, at, 0.06))
        }
        _ => {
            let p = &METALS[i - 2];
            plate_cover(i == 3, role, o).then(|| {
                let edge = match o.face {
                    Face::Down => o.inset() == 0,
                    Face::Up => false,
                    _ => !plate_cover(i == 3, role, OnFace { y: o.y + 1, ..o }) || o.y == o.h - 1,
                };
                let stud = !o.top() && o.y == 1 && f % 4 == 1 && role == Role::Body;
                if stud {
                    speckle(p.stud, at, 0.08)
                } else if edge {
                    speckle(p.edge, at, 0.05)
                } else if o.y == 0 || o.top() && o.inset() == 1 {
                    speckle(p.shine, at, 0.05)
                } else {
                    let facet = if i == 5 && (at.texel[0] + at.texel[1]) % 3 == 0 { 1.06 } else { 1.0 };
                    shade(p.face, facet + (at.noise(0xA4) - 0.5) * 0.08)
                }
            })
        }
    }
}

/// Paints one horse, donkey, mule, undead horse, marking, saddle or armor
/// texture.
pub(super) fn paint(t: Tex, img: &mut Image) {
    use skins::{
        DONKEY, DONKEY_BABY, EQUINE_SADDLE, HORSE, HORSE_ARMOR, HORSE_BABY, HORSE_MARKINGS, HORSE_MARKINGS_BABY, MULE,
        MULE_BABY, SKELETON_HORSE, SKELETON_HORSE_BABY, ZOMBIE_HORSE,
    };
    match t {
        t if t < HORSE_BABY => {
            let c = COATS[usize::from(t - HORSE)];
            paint_shape(img, Shape::Horse, |role, o, at| coat_texel(&c, false, role, o, at));
        }
        t if t < HORSE_MARKINGS => {
            let c = COATS[usize::from(t - HORSE_BABY)];
            paint_shape(img, Shape::Foal, |role, o, at| coat_texel(&c, true, role, o, at));
        }
        t if t < HORSE_MARKINGS_BABY => {
            let k = usize::from(t - HORSE_MARKINGS);
            paint_shape(img, Shape::Horse, |role, o, at| marking_texel(k, false, role, o, at));
        }
        t if t < DONKEY => {
            let k = usize::from(t - HORSE_MARKINGS_BABY);
            paint_shape(img, Shape::Foal, |role, o, at| marking_texel(k, true, role, o, at));
        }
        t if t < EQUINE_SADDLE => {
            let (c, shape) = match t {
                DONKEY => (DONKEY_COAT, Shape::Donkey),
                DONKEY_BABY => (DONKEY_COAT, Shape::DonkeyFoal),
                MULE => (MULE_COAT, Shape::Donkey),
                MULE_BABY => (MULE_COAT, Shape::DonkeyFoal),
                SKELETON_HORSE => (SKELETON_COAT, Shape::Horse),
                SKELETON_HORSE_BABY => (SKELETON_COAT, Shape::Foal),
                ZOMBIE_HORSE => (ZOMBIE_COAT, Shape::Horse),
                _ => (ZOMBIE_COAT, Shape::Foal),
            };
            paint_shape(img, shape, |role, o, at| coat_texel(&c, shape.foal(), role, o, at));
        }
        t if t < HORSE_ARMOR => {
            let tack = TACK[usize::from(t - EQUINE_SADDLE)];
            paint_bones(img, HORSE_BONES, |at| {
                (at.bone >= SADDLE).then(|| saddle_texel(&tack, at.bone, OnFace::of(HORSE_BONES, at), at)).flatten()
            });
        }
        _ => {
            let i = usize::from(t - HORSE_ARMOR);
            paint_shape(img, Shape::Horse, |role, o, at| armor_texel(i, role, o, at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::inventory::Stack;
    use crate::item::Item;
    use glam::DVec3;

    fn mount(kind: MobKind) -> Mob {
        let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
        let s = m.mount.as_mut().expect("a mount");
        (s.variant, s.marking) = (0, 0);
        m
    }

    fn lowest(p: &Parts) -> f32 {
        p.iter()
            .flat_map(|q| {
                q.boxes.iter().flat_map(move |c| {
                    (0..8).map(move |i| {
                        let v = Vec3::new(
                            if i & 1 == 0 { c.min[0] } else { c.max[0] },
                            if i & 2 == 0 { c.min[1] } else { c.max[1] },
                            if i & 4 == 0 { c.min[2] } else { c.max[2] },
                        );
                        (q.pivot + q.rot * (q.stretch * v)).y
                    })
                })
            })
            .fold(f32::MAX, f32::min)
    }

    /// The horse's parts are `AbstractEquineModel.createBodyMesh`'s and
    /// `EquineSaddleModel.createSaddleLayer`'s, box by box with their nets;
    /// the donkey's have `DonkeyModel.modifyMesh`'s ears and chests.
    #[test]
    fn horses_and_donkeys_are_java_s_textured_models() {
        let horse: [([f32; 3], [f32; 3], [i16; 2]); 19] = [
            ([-5.0, -8.0, -17.0], [10.0, 10.0, 22.0], [0, 32]),
            ([-1.5, 0.0, 0.0], [3.0, 14.0, 4.0], [42, 36]),
            ([-2.05, -6.0, -2.0], [4.0, 12.0, 7.0], [0, 35]),
            ([-3.0, -11.0, -2.0], [6.0, 5.0, 7.0], [0, 13]),
            ([-1.0, -11.0, 5.01], [2.0, 16.0, 2.0], [56, 36]),
            ([-2.0, -11.0, -7.0], [4.0, 5.0, 5.0], [0, 25]),
            ([0.55, -13.0, 4.0], [2.0, 3.0, 1.0], [19, 16]),
            ([-2.55, -13.0, 4.0], [2.0, 3.0, 1.0], [19, 16]),
            ([-3.0, -1.01, -1.0], LEG, [48, 21]),
            ([-1.0, -1.01, -1.0], LEG, [48, 21]),
            ([-3.0, -1.01, -1.9], LEG, [48, 21]),
            ([-1.0, -1.01, -1.9], LEG, [48, 21]),
            ([-5.0, -8.0, -9.0], [10.0, 9.0, 9.0], [26, 0]),
            ([2.0, -9.0, -6.0], [1.0, 2.0, 2.0], [29, 5]),
            ([-3.0, -9.0, -6.0], [1.0, 2.0, 2.0], [29, 5]),
            ([3.1, -6.0, -8.0], [0.0, 3.0, 16.0], [32, 2]),
            ([-3.1, -6.0, -8.0], [0.0, 3.0, 16.0], [32, 2]),
            ([-3.0, -11.0, -1.9], [6.0, 5.0, 6.0], [1, 1]),
            ([-2.0, -11.0, -4.0], [4.0, 5.0, 2.0], [19, 0]),
        ];
        assert_nets(HORSE_BONES, &horse);
        let mut donkey = horse.to_vec();
        donkey[6] = ([-1.0, -7.0, 0.0], [2.0, 7.0, 1.0], [0, 12]);
        donkey[7] = donkey[6];
        donkey.extend([([-4.0, 0.0, -2.0], [8.0, 8.0, 3.0], [26, 21]); 2]);
        assert_nets(DONKEY_BONES, &donkey);
        // `mirror()` on the left legs only.
        let mirrored: Vec<bool> = HORSE_BONES[8..12].iter().map(|b| b.boxes[0].tex.unwrap().mirror).collect();
        assert_eq!(mirrored, [true, false, true, false]);
    }

    /// The foals' parts are `BabyHorseModel.createBabyMesh`'s and
    /// `BabyDonkeyModel.createBabyLayer`'s (its empty chests left out).
    #[test]
    fn foals_are_java_s_textured_models() {
        let leg = |uv| ([-1.5, -1.0, -1.5], FOAL_LEG, uv);
        assert_nets(
            FOAL_BONES,
            &[
                ([-4.0, -3.5, -7.0], [8.0, 7.0, 14.0], [0, 13]),
                ([-1.5, -1.5, -1.0], [3.0, 3.0, 8.0], [24, 34]),
                leg([12, 46]),
                leg([0, 46]),
                leg([12, 34]),
                leg([0, 34]),
                ([-2.0, -6.0, -2.0], [4.0, 8.0, 4.0], [30, 0]),
                ([-3.0, -3.9484, -6.705], [6.0, 4.0, 9.0], [0, 0]),
                ([-1.0, -2.5, -0.8], [2.0, 3.0, 1.0], [0, 4]),
                ([-1.0, -2.5, -0.5], [2.0, 3.0, 1.0], [0, 0]),
            ],
        );
        let leg = |uv| ([-2.5, -1.5, -1.5], DONKEY_FOAL_LEG, uv);
        assert_nets(
            DONKEY_FOAL_BONES,
            &[
                ([-5.0, -3.0, -7.0], [8.0, 6.0, 14.0], [0, 13]),
                ([-2.5, -1.0, -0.5], [3.0, 3.0, 8.0], [24, 33]),
                leg([12, 44]),
                leg([0, 44]),
                leg([12, 33]),
                leg([0, 33]),
                ([-3.0, -6.0, -3.0], [4.0, 8.0, 4.0], [30, 9]),
                ([-4.0, -3.6, -8.4], [6.0, 4.0, 9.0], [0, 0]),
                (DONKEY_FOAL_EAR, [2.0, 7.0, 1.0], [0, 0]),
                (DONKEY_FOAL_EAR, [2.0, 7.0, 1.0], [22, 0]),
            ],
        );
        assert!(DONKEY_FOAL_RIGHT_EAR_BOXES[0].tex.unwrap().mirror);
    }

    /// Standing at rest every kind's hooves meet the ground (Java's legs
    /// start 1.01 pixels above their pivots, so they stop a hundredth of a
    /// pixel short), the horse 1.1 times its model, the donkey 0.87 and the
    /// mule 0.92; the foals stand on their own legs.
    #[test]
    fn every_equine_stands_on_its_hooves() {
        for kind in [MobKind::Horse, MobKind::Donkey, MobKind::Mule, MobKind::SkeletonHorse, MobKind::ZombieHorse] {
            let m = mount(kind);
            let p = adult(&m, 0.0, 0.0);
            let low = lowest(&p);
            assert!((0.0..0.02).contains(&low), "{kind:?} {low}");
            let f = model_scale(kind);
            assert!(p.iter().all(|q| (q.stretch.x_axis.x - f).abs() < 1e-5), "{kind:?}");
            let mut foal = m;
            foal.baby = true;
            foal.age = -24000;
            assert!(lowest(&baby(&foal, 0.0, 0.0)).abs() < 1e-3, "{kind:?} foal");
        }
    }

    /// A saddled horse wears `EquineSaddleModel` with its kind's saddle
    /// texture, the reins only while ridden; a donkey's chests show when it
    /// carries them.
    #[test]
    fn saddles_reins_and_chests_show_as_java_s() {
        for (kind, saddle) in [
            (MobKind::Horse, skins::EQUINE_SADDLE),
            (MobKind::Donkey, skins::EQUINE_SADDLE + 1),
            (MobKind::Mule, skins::EQUINE_SADDLE + 2),
            (MobKind::SkeletonHorse, skins::EQUINE_SADDLE + 3),
            (MobKind::ZombieHorse, skins::EQUINE_SADDLE + 4),
        ] {
            let mut m = mount(kind);
            let bare = adult(&m, 0.0, 0.0);
            assert_eq!(bare.len(), 12, "{kind:?}");
            m.mount.as_mut().unwrap().slots[0] = Some(Stack::new(Item::SADDLE, 1));
            let p = adult(&m, 0.0, 0.0);
            assert_eq!(p.len(), 17, "{kind:?}");
            for boxes in [SADDLE_BOXES, HEAD_SADDLE_BOXES, LEFT_SADDLE_MOUTH_BOXES, MOUTH_SADDLE_WRAP_BOXES] {
                assert_eq!(p[find(&p, boxes).unwrap()].skin, Skin::one(saddle), "{kind:?}");
            }
            assert!(find(&p, LEFT_SADDLE_LINE_BOXES).is_none(), "no reins unridden");
            m.mount.as_mut().unwrap().rider = Some(crate::entity::PlayerId::default());
            let ridden = adult(&m, 0.0, 0.0);
            assert!(
                find(&ridden, LEFT_SADDLE_LINE_BOXES).is_some() && find(&ridden, RIGHT_SADDLE_LINE_BOXES).is_some()
            );
        }
        let mut donkey = mount(MobKind::Donkey);
        assert!(find(&adult(&donkey, 0.0, 0.0), LEFT_CHEST_BOXES).is_none());
        donkey.mount.as_mut().unwrap().chest = true;
        let p = adult(&donkey, 0.0, 0.0);
        assert_eq!(p[find(&p, RIGHT_CHEST_BOXES).unwrap()].skin, Skin::one(skins::DONKEY));
    }

    /// The coat by variant, then the markings, then the armor's layers;
    /// foals keep their markings but wear no armor; donkeys none either.
    #[test]
    fn markings_and_armor_layer_over_the_coat() {
        let mut m = mount(MobKind::Horse);
        let s = m.mount.as_mut().unwrap();
        (s.variant, s.marking) = (2, 3);
        s.slots[1] = Some(Stack::new(Item::LEATHER_HORSE_ARMOR, 1));
        let p = adult(&m, 0.0, 0.0);
        let want =
            Skin([skins::HORSE + 2, skins::HORSE_MARKINGS + 2, skins::HORSE_LEATHER_ARMOR, skins::HORSE_ARMOR + 1]);
        assert!(p.iter().all(|q| q.skin == want));
        m.mount.as_mut().unwrap().slots[1] = Some(Stack::new(Item::DIAMOND_HORSE_ARMOR, 1));
        let p = adult(&m, 0.0, 0.0);
        assert_eq!(
            p[0].skin,
            Skin::layers(&[Some(skins::HORSE + 2), Some(skins::HORSE_MARKINGS + 2), Some(skins::HORSE_ARMOR + 5)])
        );
        let mut foal = m;
        (foal.baby, foal.age) = (true, -24000);
        let p = baby(&foal, 0.0, 0.0);
        assert!(
            p.iter()
                .all(|q| q.skin == Skin::layers(&[Some(skins::HORSE_BABY + 2), Some(skins::HORSE_MARKINGS_BABY + 2)]))
        );
        let mut zombie = mount(MobKind::ZombieHorse);
        zombie.mount.as_mut().unwrap().slots[1] = Some(Stack::new(Item::IRON_HORSE_ARMOR, 1));
        assert_eq!(
            adult(&zombie, 0.0, 0.0)[0].skin,
            Skin::layers(&[Some(skins::ZOMBIE_HORSE), Some(skins::HORSE_ARMOR + 3)])
        );
        let mut donkey = mount(MobKind::Donkey);
        donkey.mount.as_mut().unwrap().slots[1] = Some(Stack::new(Item::IRON_HORSE_ARMOR, 1));
        assert_eq!(adult(&donkey, 0.0, 0.0)[0].skin, Skin::one(skins::DONKEY));
    }

    /// Leather horse armor's dyed layer takes the stack's `dyed_color`,
    /// `#A06540` undyed, after a save and load of the horse's slots.
    #[test]
    fn leather_horse_armor_takes_its_dye() {
        use crate::color::DyeColor;
        use crate::inventory::components::{LEATHER_COLOR, apply_dyes};
        let mut m = mount(MobKind::Horse);
        m.mount.as_mut().unwrap().tame = true;
        let plain = Stack::new(Item::LEATHER_HORSE_ARMOR, 1);
        for (stack, want) in [
            (plain, LEATHER_COLOR),
            (apply_dyes(plain, &[DyeColor::Lime]).unwrap(), DyeColor::Lime.rgb()),
            (apply_dyes(plain, &[DyeColor::Red, DyeColor::Blue]).unwrap(), [173, 83, 152]),
        ] {
            m.mount.as_mut().unwrap().slots[1] = Some(stack);
            let saved = m.mount.as_ref().unwrap().save();
            m.mount = Some(crate::entity::mounts::State::load(MobKind::Horse, &saved).unwrap().into());
            assert_eq!(leather_dye(&m), want);
        }
    }

    /// `AbstractEquineModel.setupAnim`: grazing lowers the head's pivot 7
    /// pixels (times the horse's 1.1) and points the muzzle down; rearing
    /// lifts it 8 and carries it to 4 behind the model's origin, tips the
    /// body up 45 degrees and lifts the front legs 12 pixels.
    #[test]
    fn a_horse_grazes_and_rears_as_java_places_its_parts() {
        let mut m = mount(MobKind::Horse);
        let neck = |m: &Mob| {
            let p = adult(m, 0.0, 1.0);
            p[find(&p, NECK_BOXES).unwrap()]
        };
        let rest = neck(&m);
        let s = m.mount.as_mut().unwrap();
        (s.eat_anim, s.eat_anim_o) = (1.0, 1.0);
        let grazing = neck(&m);
        assert!((rest.pivot.y - grazing.pivot.y - 7.7).abs() < 1e-3, "{} {}", rest.pivot, grazing.pivot);
        // The neck (its box runs up Java's -y) leans forward and down.
        let (up, down) = ((rest.rot * Vec3::Y).y, (grazing.rot * Vec3::Y).y);
        assert!(up > 0.8 && down < -0.5, "the neck lowers: {up} {down}");
        let s = m.mount.as_mut().unwrap();
        (s.eat_anim, s.eat_anim_o, s.stand_anim, s.stand_anim_o) = (0.0, 0.0, 1.0, 1.0);
        let reared = adult(&m, 0.0, 1.0);
        let root = 24.0 + 2.4016;
        let at = |boxes| reared[find(&reared, boxes).unwrap()].pivot;
        assert!((at(NECK_BOXES) - Vec3::new(0.0, root + 4.4, 4.4)).length() < 1e-3, "{}", at(NECK_BOXES));
        assert!((at(LEFT_FRONT_BOXES) - Vec3::new(4.4, root - 2.2, 6.6)).length() < 1e-3);
        let body = reared[find(&reared, BODY_BOXES).unwrap()].rot * Vec3::Z;
        assert!((body.y - FRAC_PI_4.sin()).abs() < 1e-3, "the body rears 45 degrees: {body}");
    }

    /// The cut-outs sit where Java's do: the tail's tip and a donkey's
    /// mane clear, the skeleton horse's cage and neck open, the saddle and
    /// armor covering the faces they cover in Java (within a margin of the
    /// measured fractions).
    #[test]
    fn equine_textures_are_clear_where_java_s_are() {
        let misses = std::cell::RefCell::new(Vec::new());
        let near = |t: Tex, c: &Cuboid, face: Face, want: f32| {
            let got = opaque(t, c, face);
            if (got - want).abs() > 0.15 {
                misses.borrow_mut().push(format!(
                    "{} {:?} {face:?}: {got:.2} vs {want}",
                    skins::java_path(t),
                    c.tex.unwrap().uv
                ));
            }
        };
        let tail = &TAIL_BOXES[0];
        assert_eq!(opaque(skins::HORSE, tail, Face::Up), 0.0);
        near(skins::HORSE, tail, Face::West, 0.91);
        assert_eq!(opaque(skins::HORSE + 3, &BODY_BOXES[0], Face::West), 1.0);
        assert_eq!(opaque(skins::DONKEY, &MANE_BOXES[0], Face::West), 0.0);
        assert_eq!(opaque(skins::MULE, &MANE_BOXES[0], Face::North), 0.0);
        assert_eq!(opaque(skins::HORSE_BABY, &FOAL_TAIL_BOXES[0], Face::South), 0.0);
        // The skeleton horse (measured: the body 55 / 31 / 63 / 30 / 52%
        // top, bottom, sides, front, back; the neck its back and a third
        // of its sides; no tail or ears).
        let sk = skins::SKELETON_HORSE;
        let body = &BODY_BOXES[0];
        for (face, want) in
            [(Face::Down, 0.55), (Face::Up, 0.31), (Face::West, 0.63), (Face::North, 0.30), (Face::South, 0.52)]
        {
            near(sk, body, face, want);
        }
        near(sk, &NECK_BOXES[0], Face::West, 0.32);
        assert_eq!(opaque(sk, &NECK_BOXES[0], Face::South), 1.0);
        assert_eq!(opaque(sk, &NECK_BOXES[0], Face::North), 0.0);
        assert_eq!(opaque(sk, tail, Face::West), 0.0);
        assert_eq!(opaque(sk, &LEFT_EAR_BOXES[0], Face::North), 0.0);
        near(sk, &RIGHT_HIND_BOXES[0], Face::West, 0.89);
        near(sk, &RIGHT_HIND_BOXES[0], Face::East, 0.18);
        // The zombie horse's torn mane.
        assert_eq!(opaque(skins::ZOMBIE_HORSE, &MANE_BOXES[0], Face::South), 0.0);
        near(skins::ZOMBIE_HORSE, &MANE_BOXES[0], Face::West, 0.38);
        // The saddles (each the same layout): the seat over the top, a
        // third of the sides, nothing on the horse's own boxes.
        for t in skins::EQUINE_SADDLE..skins::HORSE_ARMOR {
            let saddle = &SADDLE_BOXES[0];
            assert_eq!(opaque(t, saddle, Face::Down), 1.0);
            near(t, saddle, Face::West, 0.37);
            assert_eq!(opaque(t, saddle, Face::North), 0.0);
            assert_eq!(opaque(t, body, Face::Down), 0.0);
            assert_eq!(opaque(t, &LEFT_SADDLE_MOUTH_BOXES[0], Face::West), 1.0);
            near(t, &LEFT_SADDLE_LINE_BOXES[0], Face::West, 0.33);
            near(t, &HEAD_SADDLE_BOXES[0], Face::Down, 0.17);
            near(t, &MOUTH_SADDLE_WRAP_BOXES[0], Face::West, 0.6);
        }
        // Iron armor (measured 86 / 27 / 84 / 60 / 80% on the body, the
        // neck's crest 83%, the legs' sides 55%; the tail clear).
        let iron = skins::HORSE_ARMOR + 3;
        for (face, want) in
            [(Face::Down, 0.86), (Face::Up, 0.0), (Face::West, 0.84), (Face::North, 0.6), (Face::South, 0.8)]
        {
            near(iron, body, face, want);
        }
        near(iron, &NECK_BOXES[0], Face::South, 0.83);
        near(iron, &RIGHT_FRONT_BOXES[0], Face::West, 0.55);
        assert_eq!(opaque(iron, tail, Face::West), 0.0);
        near(skins::HORSE_ARMOR + 4, body, Face::Down, 0.73);
        // Leather's dyed blanket and its overlay together cover about what
        // Java's two layers do.
        near(skins::HORSE_LEATHER_ARMOR, body, Face::Down, 0.59);
        near(skins::HORSE_LEATHER_ARMOR, body, Face::South, 0.64);
        // The markings: white stockings a third up the legs, a blaze; the
        // spotted coats' rumps.
        let m = skins::HORSE_MARKINGS;
        near(m, &RIGHT_HIND_BOXES[0], Face::North, 0.36);
        near(m, &HEAD_BOXES[0], Face::Down, 0.24);
        assert_eq!(opaque(m, body, Face::West), 0.0);
        near(m + 1, body, Face::Down, 0.37);
        near(m + 2, body, Face::Down, 0.36);
        near(m + 3, body, Face::West, 0.55);
        near(skins::HORSE_MARKINGS_BABY + 3, &FOAL_BODY_BOXES[0], Face::Down, 0.59);
        let misses = misses.into_inner();
        assert!(misses.is_empty(), "{misses:#?}");
    }
}
