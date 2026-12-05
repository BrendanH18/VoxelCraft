//! v1.5 Track 1: the wolf on Java 26.3's own models, textured with its
//! coat. `AdultWolfModel.createBodyLayer` (64 × 32) and
//! `BabyWolfModel.createBodyLayer` (32 × 32) give the part trees, boxes and
//! `texOffs`; `WolfModel.setupAnim` with `AdultWolfModel`'s and
//! `BabyWolfModel`'s `setSittingPose` and `shakeOffWater` pose them, from
//! `WolfRenderer.extractRenderState`'s `isAngry`, `isSitting`,
//! `getTailAngle`, `getHeadRollAngle` and `getBodyRollAngle`.
//!
//! `Wolf.getTexture` picks the coat's `tame`, `angry` or `wild` texture
//! (its `baby_assets` for a pup), and `WolfCollarLayer` draws the same
//! model again for a tame wolf with `wolf_collar` (`wolf_collar_baby`)
//! tinted by the collar's `getTextureDiffuseColor`: here a second, very
//! slightly larger copy of the one box the collar texture covers (the
//! adult's `upper_body`, the pup's `body`), tinted by the collar colour.
//! `WolfArmorLayer` is drawn as before, in its colours, on the adult's
//! body and upper body.
//!
//! Every texture is this game's own art, painted here procedurally onto
//! Java's nets ([`paint`]): each texel takes its colour from where it lies
//! on the posed model (which part, how high, how far forward, which way it
//! faces), so the markings follow the body across the nets. Only which
//! faces Java's textures leave transparent was measured (the adult body's
//! hidden front end; the collar's band on the upper body and the pup's
//! body), as per-face opaque fractions. No Mojang texture is used.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use super::rig::{Bone, ROOT, Rig, bone, jbox, jboxg, jtex, jtexg};
use super::skins::{self, Image, Rgba, Tex, hash, shade};
use super::*;
use crate::content::wolf_variant::WolfVariant;

// ---------------------------------------------------------------- adult

const HEAD_BOX: Cuboid = jtex([-2.0, -3.0, -2.0], [6.0, 6.0, 4.0], [0, 0]);
const RIGHT_EAR_BOX: Cuboid = jtex([-2.0, -5.0, 0.0], [2.0, 2.0, 1.0], [16, 14]);
const LEFT_EAR_BOX: Cuboid = jtex([2.0, -5.0, 0.0], [2.0, 2.0, 1.0], [16, 14]);
const MUZZLE_BOX: Cuboid = jtex([-0.5, -0.001, -5.0], [3.0, 3.0, 4.0], [0, 10]);
static REAL_HEAD_BOXES: &[Cuboid] = &[HEAD_BOX, RIGHT_EAR_BOX, LEFT_EAR_BOX, MUZZLE_BOX];
static BODY_BOXES: &[Cuboid] = &[jtex([-3.0, -2.0, -3.0], [6.0, 9.0, 6.0], [18, 14])];
static UPPER_BODY_BOXES: &[Cuboid] = &[jtex([-3.0, -3.0, -3.0], [8.0, 6.0, 7.0], [21, 0])];
const LEG_BOX: Cuboid = jtex([0.0, 0.0, -1.0], [2.0, 8.0, 2.0], [0, 18]);
static LEFT_LEG_BOXES: &[Cuboid] = &[LEG_BOX];
static RIGHT_LEG_BOXES: &[Cuboid] = &[LEG_BOX.mirrored()];
static TAIL_BOXES: &[Cuboid] = &[jtex([0.0, 0.0, -1.0], [2.0, 8.0, 2.0], [9, 18])];

/// `WolfCollarLayer`'s copy of the upper body, a hair larger so it draws
/// over the coat, in the collar's key colour (`animals::colour` tints it).
static UPPER_BODY_COLLAR: &[Cuboid] = &[collar(jtexg([-3.0, -3.0, -3.0], [8.0, 6.0, 7.0], 0.02, [21, 0]))];

const fn collar(mut c: Cuboid) -> Cuboid {
    c.color = super::animals::COLLAR;
    c
}

// `AdultWolfModel`'s parts.
const HEAD: usize = 0;
const REAL_HEAD: usize = 1;
const BODY: usize = 2;
const UPPER_BODY: usize = 3;
const RIGHT_HIND_LEG: usize = 4;
const LEFT_HIND_LEG: usize = 5;
const RIGHT_FRONT_LEG: usize = 6;
const LEFT_FRONT_LEG: usize = 7;
const TAIL: usize = 8;
const REAL_TAIL: usize = 9;

static BONES: &[Bone] = &[
    bone(&[], ROOT, [-1.0, 13.5, -7.0], [0.0; 3]),
    bone(REAL_HEAD_BOXES, HEAD as u8, [0.0; 3], [0.0; 3]),
    bone(BODY_BOXES, ROOT, [0.0, 14.0, 2.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(UPPER_BODY_BOXES, ROOT, [-1.0, 14.0, -3.0], [FRAC_PI_2, 0.0, 0.0]),
    bone(RIGHT_LEG_BOXES, ROOT, [-2.5, 16.0, 7.0], [0.0; 3]),
    bone(LEFT_LEG_BOXES, ROOT, [0.5, 16.0, 7.0], [0.0; 3]),
    bone(RIGHT_LEG_BOXES, ROOT, [-2.5, 16.0, -4.0], [0.0; 3]),
    bone(LEFT_LEG_BOXES, ROOT, [0.5, 16.0, -4.0], [0.0; 3]),
    bone(&[], ROOT, [-1.0, 12.0, 8.0], [PI / 5.0, 0.0, 0.0]),
    bone(TAIL_BOXES, TAIL as u8, [0.0; 3], [0.0; 3]),
];

// ---------------------------------------------------------------- pup

static BABY_HEAD_BOXES: &[Cuboid] = &[
    jtexg([-2.99, -3.25, -3.0], [6.0, 5.0, 5.0], 0.025, [0, 12]),
    jtex([-1.5, -0.24, -5.0], [3.0, 2.0, 2.0], [17, 12]),
];
static BABY_RIGHT_EAR: &[Cuboid] = &[jtex([-1.0, -1.0, -0.5], [2.0, 2.0, 1.0], [0, 5])];
static BABY_LEFT_EAR: &[Cuboid] = &[jtex([-1.0, -1.0, -0.5], [2.0, 2.0, 1.0], [20, 5])];
static BABY_BODY_BOXES: &[Cuboid] = &[jtex([-3.0, -2.0, -4.0], [6.0, 4.0, 8.0], [0, 0])];
static BABY_BODY_COLLAR: &[Cuboid] = &[collar(jtexg([-3.0, -2.0, -4.0], [6.0, 4.0, 8.0], 0.02, [0, 0]))];
static BABY_RIGHT_HIND: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 3.0, 2.0], [0, 22])];
static BABY_LEFT_HIND: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 3.0, 2.0], [8, 22])];
static BABY_RIGHT_FRONT: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 3.0, 2.0], [0, 0])];
static BABY_LEFT_FRONT: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 3.0, 2.0], [20, 0])];
static BABY_TAIL: &[Cuboid] = &[jtex([-1.0, -5.7, -1.0], [2.0, 6.0, 2.0], [22, 16])];

// `BabyWolfModel`'s parts.
const B_HEAD: usize = 0;
const B_BODY: usize = 3;
const B_RIGHT_HIND_LEG: usize = 4;
const B_LEFT_HIND_LEG: usize = 5;
const B_RIGHT_FRONT_LEG: usize = 6;
const B_LEFT_FRONT_LEG: usize = 7;
const B_TAIL: usize = 8;

static BABY_BONES: &[Bone] = &[
    bone(BABY_HEAD_BOXES, ROOT, [0.0, 18.25, -4.0], [0.0; 3]),
    bone(BABY_RIGHT_EAR, B_HEAD as u8, [-2.0, -4.25, -0.5], [0.0; 3]),
    bone(BABY_LEFT_EAR, B_HEAD as u8, [2.0, -4.25, -0.5], [0.0; 3]),
    bone(BABY_BODY_BOXES, ROOT, [0.0, 19.0, 0.0], [0.0; 3]),
    bone(BABY_RIGHT_HIND, ROOT, [-1.5, 21.0, 3.0], [0.0; 3]),
    bone(BABY_LEFT_HIND, ROOT, [1.5, 21.0, 3.0], [0.0; 3]),
    bone(BABY_RIGHT_FRONT, ROOT, [-1.5, 21.0, -3.0], [0.0; 3]),
    bone(BABY_LEFT_FRONT, ROOT, [1.5, 21.0, -3.0], [0.0; 3]),
    bone(&[], ROOT, [0.0, 19.0, 3.0], [-std::f32::consts::FRAC_PI_6, 0.0, 0.0]), // Java: -0.5236F
    bone(BABY_TAIL, B_TAIL as u8, [0.0, -0.6, 0.2], [-3.1, 0.0, 0.0]),
];

// ---------------------------------------------------------------- armor

/// `WolfArmorLayer`, in the plate's colours (`passive::colour` dyes it):
/// the body and upper body grown by Java's armor `CubeDeformation(0.2)`.
static BODY_ARMOR: &[Cuboid] = &[jboxg([-3.0, -2.0, -3.0], [6.0, 9.0, 6.0], 0.2, super::passive::WOLF_PLATE, 16)];
static UPPER_BODY_ARMOR: &[Cuboid] = &[
    jboxg([-3.0, -3.0, -3.0], [8.0, 6.0, 7.0], 0.2, super::passive::WOLF_PLATE, 16),
    // A darker band where the plates meet.
    jboxg([-3.0, -3.0, -3.0], [8.0, 1.0, 7.0], 0.3, [138, 98, 87], 8),
];
/// Cracks on the body plate's sides and back as it wears
/// (`Crackiness.Level`: none, low, medium, high).
static ARMOR_CRACKS: &[Cuboid] = &[
    jbox([-3.3, 0.0, -1.5], [0.1, 3.5, 0.5], [67, 44, 40], 0),
    jbox([3.2, 2.0, 0.5], [0.1, 3.5, 0.5], [67, 44, 40], 0),
    jbox([-1.0, 1.0, 3.2], [0.5, 4.5, 0.1], [67, 44, 40], 0),
];

// ---------------------------------------------------------------- posing

/// `Wolf.getTailAngle`: raised when angry, by health when tame, else π/5.
fn tail_angle(m: &Mob, tame: bool) -> f32 {
    if m.wolf_angry() {
        1.539_380_4
    } else if tame {
        let max = m.max_health();
        (0.55 - (max - m.health) / max * 0.4) * PI
    } else {
        PI / 5.0
    }
}

/// `Wolf.getHeadRollAngle`: `interestedAngle * 0.15π`, the head tilted
/// while it begs (the eased angle at its target).
fn head_roll(m: &Mob) -> f32 {
    if m.animal.as_ref().is_some_and(|a| a.begging) { 0.15 * PI } else { 0.0 }
}

/// `WolfModel.setupAnim`'s shared part: the tail's wag, the walk or
/// `setSittingPose` (with `ageScale`), the body's roll, the head's look
/// and the tail's angle. Returns whether it sits.
fn setup(m: &Mob, r: &mut Rig, head: usize, body: usize, legs: [usize; 4], tail: usize, age_scale: f32) -> bool {
    let tame = m.animal.as_ref().is_some_and(|a| a.owner.is_some());
    let sitting = m.animal.as_ref().is_some_and(|a| a.sit_pose);
    let swing = walk_cos(m) * motion::LEG_SWING;
    r.y_rot(tail, if m.wolf_angry() { 0.0 } else { swing });
    let [rh, lh, rf, lf] = legs;
    if sitting {
        r.at[body][1] += 4.0 * age_scale;
        r.at[body][2] -= 2.0 * age_scale;
        r.x_rot(body, FRAC_PI_4);
        r.at[tail][1] += 9.0 * age_scale;
        r.at[tail][2] -= 2.0 * age_scale;
        for leg in [rh, lh] {
            r.at[leg][1] += 6.7 * age_scale;
            r.at[leg][2] -= 5.0 * age_scale;
            r.x_rot(leg, PI * 3.0 / 2.0);
        }
        r.x_rot(rf, 5.811_947);
        r.at[rf][0] += 0.01 * age_scale;
        r.at[rf][1] += age_scale;
        r.x_rot(lf, 5.811_947);
        r.at[lf][0] -= 0.01 * age_scale;
        r.at[lf][1] += age_scale;
    } else {
        r.quadruped_walk(m, legs, motion::LEG_SWING);
    }
    r.z_rot(body, m.wolf_roll(-0.16));
    r.look(head, m);
    r.x_rot(tail, tail_angle(m, tame));
    sitting
}

/// The coat texture `Wolf.getTexture` picks (adult or pup).
pub(super) fn texture(m: &Mob) -> Tex {
    let tame = m.animal.as_ref().is_some_and(|a| a.owner.is_some());
    let state = if tame {
        1
    } else if m.wolf_angry() {
        2
    } else {
        0
    };
    let base = if m.is_baby() { skins::WOLF_BABY } else { skins::WOLF };
    base + m.wolf_variant() as Tex * 3 + state
}

/// The part drawing `boxes`, by its boxes.
fn find(p: &Parts, boxes: &'static [Cuboid]) -> Option<Part> {
    p.iter().find(|q| std::ptr::eq(q.boxes, boxes)).copied()
}

/// The adult: `AdultWolfModel` posed, its coat, collar and armor.
pub(super) fn adult(m: &Mob) -> Parts {
    let mut r = Rig::new(BONES);
    let sitting =
        setup(m, &mut r, HEAD, BODY, [RIGHT_HIND_LEG, LEFT_HIND_LEG, RIGHT_FRONT_LEG, LEFT_FRONT_LEG], TAIL, 1.0);
    if sitting {
        // `AdultWolfModel.setSittingPose`.
        r.at[UPPER_BODY][1] += 2.0;
        r.x_rot(UPPER_BODY, PI * 2.0 / 5.0);
        r.y_rot(UPPER_BODY, 0.0);
    }
    // `AdultWolfModel.shakeOffWater`.
    r.z_rot(REAL_HEAD, head_roll(m) + m.wolf_roll(0.0));
    r.z_rot(UPPER_BODY, m.wolf_roll(-0.08));
    r.z_rot(REAL_TAIL, m.wolf_roll(-0.2));
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(texture(m)));
    let tame = m.animal.as_ref().is_some_and(|a| a.owner.is_some());
    if tame && let Some(upper) = find(&p, UPPER_BODY_BOXES) {
        p.push(Part { boxes: UPPER_BODY_COLLAR, skin: skins::Skin::one(skins::WOLF_COLLAR), ..upper });
    }
    if let Some(armor) = m.wolf_armor.as_ref().and_then(|s| s.armor) {
        if let Some(body) = find(&p, BODY_BOXES) {
            p.push(Part { boxes: BODY_ARMOR, skin: skins::Skin::NONE, ..body });
            let cracks = crate::entity::wolf_armor::cracks(armor.damage) as usize;
            if cracks > 0 {
                p.push(Part {
                    boxes: &ARMOR_CRACKS[..cracks.min(ARMOR_CRACKS.len())],
                    skin: skins::Skin::NONE,
                    ..body
                });
            }
        }
        if let Some(upper) = find(&p, UPPER_BODY_BOXES) {
            p.push(Part { boxes: UPPER_BODY_ARMOR, skin: skins::Skin::NONE, ..upper });
        }
    }
    p
}

/// The pup: `BabyWolfModel` posed, its coat and collar.
pub(super) fn baby(m: &Mob) -> Parts {
    let mut r = Rig::new(BABY_BONES);
    // `LivingEntity.getAgeScale`: 0.5 for a baby.
    let sitting = setup(
        m,
        &mut r,
        B_HEAD,
        B_BODY,
        [B_RIGHT_HIND_LEG, B_LEFT_HIND_LEG, B_RIGHT_FRONT_LEG, B_LEFT_FRONT_LEG],
        B_TAIL,
        0.5,
    );
    if sitting {
        // `BabyWolfModel.setSittingPose`: `body.xRot--`.
        r.rot[B_BODY][0] -= 1.0;
    }
    // `BabyWolfModel.shakeOffWater`.
    r.z_rot(B_HEAD, head_roll(m) + m.wolf_roll(0.0));
    r.z_rot(B_TAIL, m.wolf_roll(-0.2));
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(texture(m)));
    if m.animal.as_ref().is_some_and(|a| a.owner.is_some())
        && let Some(body) = find(&p, BABY_BODY_BOXES)
    {
        p.push(Part { boxes: BABY_BODY_COLLAR, skin: skins::Skin::one(skins::WOLF_COLLAR_BABY), ..body });
    }
    p
}

// ---------------------------------------------------------------- art

/// What a texel of the net belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Head,
    Ear,
    Muzzle,
    Body,
    /// The adult's mane (`upper_body`).
    Mane,
    Leg,
    Tail,
}

/// Each textured box's role, in the order [`Rig::parts`] lists the parts'
/// boxes.
fn roles(baby: bool) -> &'static [&'static [Role]] {
    use Role::*;
    if baby {
        &[&[Head, Muzzle], &[Ear], &[Ear], &[Body], &[Leg], &[Leg], &[Leg], &[Leg], &[Tail]]
    } else {
        &[&[Head, Ear, Ear, Muzzle], &[Body], &[Mane], &[Leg], &[Leg], &[Leg], &[Leg], &[Tail]]
    }
}

/// How the wolf looks out of its eyes: `wild`, `tame` or `angry`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mood {
    Wild,
    Tame,
    Angry,
}

/// A coat's colours (this game's own palette for each variant).
struct Coat {
    fur: Rgb,
    /// The saddle down the back, the top of the head and the ears.
    back: Rgb,
    /// Muzzle, chest, belly and paws.
    light: Rgb,
    eye: Rgb,
    nose: Rgb,
    inner_ear: Rgb,
    /// The tail's tip.
    tip: Rgb,
    spots: Option<Rgb>,
    stripes: Option<Rgb>,
}

fn coat(v: WolfVariant) -> Coat {
    let plain = |fur: Rgb, back: Rgb, light: Rgb| Coat {
        fur,
        back,
        light,
        eye: [38, 32, 28],
        nose: [36, 32, 32],
        inner_ear: [128, 98, 92],
        tip: light,
        spots: None,
        stripes: None,
    };
    match v {
        WolfVariant::Pale => plain([206, 204, 197], [166, 164, 158], [232, 230, 224]),
        WolfVariant::Woods => Coat { tip: [70, 54, 40], ..plain([126, 98, 72], [84, 64, 48], [194, 174, 146]) },
        WolfVariant::Snowy => Coat {
            inner_ear: [170, 150, 150],
            nose: [70, 64, 66],
            ..plain([236, 237, 240], [214, 218, 224], [248, 248, 250])
        },
        WolfVariant::Ashen => Coat { tip: [78, 80, 86], ..plain([148, 150, 156], [104, 106, 114], [206, 206, 208]) },
        WolfVariant::Black => Coat {
            eye: [198, 150, 62],
            nose: [16, 15, 15],
            inner_ear: [72, 58, 58],
            tip: [26, 25, 26],
            ..plain([46, 44, 45], [30, 29, 30], [98, 94, 92])
        },
        WolfVariant::Chestnut => plain([140, 88, 60], [100, 60, 40], [214, 186, 152]),
        WolfVariant::Rusty => Coat { tip: [72, 46, 32], ..plain([172, 96, 54], [124, 66, 38], [224, 198, 162]) },
        WolfVariant::Spotted => Coat {
            spots: Some([104, 72, 46]),
            tip: [104, 72, 46],
            ..plain([204, 174, 118], [188, 156, 104], [234, 218, 184])
        },
        WolfVariant::Striped => Coat {
            stripes: Some([94, 68, 48]),
            tip: [94, 68, 48],
            ..plain([196, 160, 110], [176, 140, 94], [228, 208, 170])
        },
    }
}

/// One texel being painted, in the posed model's space at rest (pixels;
/// y up from the feet, z forward).
struct At {
    role: Role,
    /// The point and the face's outward normal.
    p: Vec3,
    n: Vec3,
    /// The point as fractions of the box's extent on each model axis.
    f: Vec3,
    /// The box's extent in pixels on each model axis.
    size: Vec3,
    /// The texel, for the grain.
    texel: [i32; 2],
    /// Where the part's pivot is (the tail's root).
    pivot: Vec3,
}

/// The coat at a texel.
fn coat_texel(c: &Coat, mood: Mood, at: &At) -> Rgba {
    let At { role, p, n, f, size, texel: [tx, ty], pivot } = *at;
    let fur_grain = |rgb: Rgb| shade(rgb, 0.93 + hash(tx, ty / 2 + tx * 7, 0x51F) * 0.13);
    let up = n.y > 0.5;
    let down = n.y < -0.5;
    let front = n.z > 0.5;
    let side = n.x.abs() > 0.5;
    // Rows and columns of a face seen from the front, from the top left.
    let row = ((1.0 - f.y) * size.y).floor() as i32;
    let col = (f.x * size.x).floor() as i32;
    let cols = size.x.round() as i32;
    let ragged = hash(tx, ty, 0xB0A) * 0.12;
    let base = match role {
        Role::Head => {
            if front && row == 2 && (col == 1 || col == cols - 2) {
                // The eyes.
                return match mood {
                    Mood::Angry => shade([196, 52, 40], 1.0),
                    _ => shade(c.eye, 1.0),
                };
            }
            if front && row == 1 && (col == 1 || col == cols - 2) {
                // Above the eyes: a calm brow, a lifted one when tame.
                return match mood {
                    Mood::Tame => fur_grain(c.light),
                    Mood::Wild => fur_grain(c.back),
                    Mood::Angry => fur_grain(c.back.map(|v| (f32::from(v) * 0.7) as u8)),
                };
            }
            if front && mood == Mood::Angry && row == 1 && (col == 2 || col == cols - 3) {
                // The frown's inner brows, drawn down.
                return shade(c.back, 0.55);
            }
            if up || f.y > 0.8 - ragged {
                c.back
            } else if down || (f.y < 0.35 && (side || front)) {
                c.light
            } else {
                c.fur
            }
        }
        Role::Ear => {
            if front && f.y < 0.55 {
                c.inner_ear
            } else {
                c.back
            }
        }
        Role::Muzzle => {
            let rows = size.y.round() as i32;
            if front && row == 0 && col == cols / 2 {
                return shade(c.nose, 1.0);
            }
            if up && f.z > 0.75 && col == cols / 2 {
                return shade(c.nose, 1.1);
            }
            if mood == Mood::Angry && front && row == rows - 1 {
                // Bared teeth.
                return if col == cols / 2 { shade([70, 36, 36], 1.0) } else { shade([236, 232, 220], 1.0) };
            }
            if mood == Mood::Angry && side && f.z > 0.6 && row == rows - 1 {
                return shade([236, 232, 220], 0.95);
            }
            if up && f.z < 0.5 { c.fur } else { c.light }
        }
        Role::Body | Role::Mane => {
            let saddle = if role == Role::Mane { 0.72 } else { 0.62 };
            if up || (side && f.y > saddle - ragged) {
                c.back
            } else if down || (side && f.y < 0.25 + ragged) || (front && f.y < 0.5) {
                c.light
            } else {
                c.fur
            }
        }
        Role::Leg => {
            if p.y < 1.5 || down {
                c.light
            } else if n.z < -0.5 && p.y > 4.0 {
                c.back
            } else {
                c.fur
            }
        }
        Role::Tail => {
            if (p - pivot).length() > size.max_element() * 0.7 {
                c.tip
            } else if up || n.z < -0.5 {
                c.back
            } else {
                c.fur
            }
        }
    };
    // Markings on the fur, not on the face or the paws.
    let marked = !matches!(role, Role::Muzzle | Role::Ear) && !(role == Role::Head && front) && p.y > 1.5;
    if marked
        && let Some(spot) = c.spots
        && hash((p.x * 0.5).floor() as i32 * 31 + (p.z * 0.5).floor() as i32, (p.y * 0.5).floor() as i32, 0x5A07) > 0.7
    {
        return fur_grain(spot);
    }
    if marked
        && let Some(stripe) = c.stripes
        && (up || side)
        && f.y > 0.4
        && matches!(role, Role::Body | Role::Mane | Role::Tail | Role::Head)
        && (p.z.floor() as i32).rem_euclid(3) == 0
    {
        return fur_grain(stripe);
    }
    fur_grain(base)
}

/// The collar's texel: a band round the front of the mane (the pup's
/// body), light so the collar colour tints it; `None` elsewhere.
fn collar_texel(baby: bool, at: &At) -> Option<Rgba> {
    let target = if baby { Role::Body } else { Role::Mane };
    if at.role != target {
        return None;
    }
    let At { n, f, size, texel: [tx, ty], .. } = *at;
    let band = 1.0 - 1.0 / size.z;
    let grain = |k: f32| Some(shade([236, 236, 236], k + hash(tx, ty, 0xC01) * 0.05));
    if n.z > 0.5 {
        // The front face: a ring round the edge (the head covers the rest),
        // the pup's along its top.
        let (col, row) = ((f.x * size.x).floor(), ((1.0 - f.y) * size.y).floor());
        let edge = col == 0.0 || col == size.x - 1.0 || row == 0.0 || row == size.y - 1.0;
        return if (baby && row == 0.0) || (!baby && edge) { grain(0.9) } else { None };
    }
    if n.z < -0.5 || f.z < band {
        return None;
    }
    // The band's top and sides; the underside too on the adult.
    if n.y > 0.5 || n.x.abs() > 0.5 || (!baby && n.y < -0.5) { grain(if n.y > 0.5 { 1.0 } else { 0.92 }) } else { None }
}

/// Paints one wolf texture (any index from [`skins::WOLF`] on).
pub(super) fn paint(t: Tex, img: &mut Image) {
    let baby = t >= skins::WOLF_BABY;
    let first = if baby { skins::WOLF_BABY } else { skins::WOLF };
    let collar = t == skins::WOLF_COLLAR || t == skins::WOLF_COLLAR_BABY;
    let (variant, mood) = if collar {
        (WolfVariant::Pale, Mood::Wild)
    } else {
        let i = t - first;
        (WolfVariant::from_index((i / 3) as u8), [Mood::Wild, Mood::Tame, Mood::Angry][usize::from(i % 3)])
    };
    let c = coat(variant);
    let parts = Rig::new(if baby { BABY_BONES } else { BONES }).parts();
    for (part, roles) in parts.iter().zip(roles(baby)) {
        for (cuboid, &role) in part.boxes.iter().zip(roles.iter()) {
            let Some(tex) = cuboid.tex else { continue };
            let to_model = |v: Vec3| part.pivot + part.rot * (part.stretch * v);
            let (min, max) = (Vec3::from_array(cuboid.min), Vec3::from_array(cuboid.max));
            let corners = (0..8).map(|i| {
                to_model(Vec3::new(
                    if i & 1 == 0 { min.x } else { max.x },
                    if i & 2 == 0 { min.y } else { max.y },
                    if i & 4 == 0 { min.z } else { max.z },
                ))
            });
            let (lo, hi) =
                corners.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), q| (lo.min(q), hi.max(q)));
            let size = (hi - lo).max(Vec3::splat(1e-3));
            for (face, texel, q) in skins::texels(cuboid, &tex) {
                if img.get(texel[0], texel[1])[3] != 0 {
                    continue;
                }
                let mut axis = Vec3::ZERO;
                axis[face / 2] = if face % 2 == 1 { 1.0 } else { -1.0 };
                let p = to_model(q);
                let at = At {
                    role,
                    p,
                    n: (part.rot * axis).normalize(),
                    f: ((p - lo) / size).clamp(Vec3::ZERO, Vec3::ONE),
                    size: size.round(),
                    texel,
                    pivot: part.pivot,
                };
                // Java's adult body leaves its hidden front end (inside the
                // mane) transparent.
                if !baby && role == Role::Body && at.n.z > 0.5 {
                    continue;
                }
                let colour = if collar { collar_texel(baby, &at) } else { Some(coat_texel(&c, mood, &at)) };
                if let Some(colour) = colour {
                    img.set(texel[0], texel[1], colour);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::MobKind;
    use glam::DVec3;

    fn wolf(baby: bool) -> Mob {
        let mut m = Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0);
        if baby {
            m.baby = true;
            m.age = -24000;
        }
        m
    }

    /// `Wolf.getTexture`: each coat's wild, tame and angry texture, the
    /// pup's from `baby_assets`, named as Java names them.
    #[test]
    fn each_coat_picks_its_wild_tame_and_angry_texture() {
        for baby in [false, true] {
            for v in WolfVariant::ALL {
                let mut m = wolf(baby);
                m.set_wolf_variant(v);
                let suffix = if baby { "_baby" } else { "" };
                assert_eq!(skins::java_path(texture(&m)), format!("wolf/{}{suffix}", v.texture_stem()));
                m.provoked = 10.0;
                assert!(m.wolf_angry());
                assert_eq!(skins::java_path(texture(&m)), format!("wolf/{}_angry{suffix}", v.texture_stem()));
                m.animal.as_mut().unwrap().owner = Some(crate::entity::PlayerId::HOST);
                assert_eq!(skins::java_path(texture(&m)), format!("wolf/{}_tame{suffix}", v.texture_stem()));
            }
        }
        assert_eq!(skins::java_path(skins::WOLF_COLLAR), "wolf/wolf_collar");
        assert_eq!(skins::java_path(skins::WOLF_COLLAR_BABY), "wolf/wolf_collar_baby");
    }

    /// Every box of both models is textured from its net, a tame wolf adds
    /// the collar over the mane (the pup's body) and no other part, and
    /// the coats differ.
    #[test]
    fn models_draw_their_coat_and_the_collar_only_when_tame() {
        for baby in [false, true] {
            let mut m = wolf(baby);
            let p = if baby { super::baby(&m) } else { adult(&m) };
            assert!(p.iter().all(|q| q.skin == skins::Skin::one(texture(&m))), "baby {baby}");
            assert!(p.iter().flat_map(|q| q.boxes).all(|c| c.tex.is_some()));
            let plain = p.len();
            m.animal.as_mut().unwrap().owner = Some(crate::entity::PlayerId::HOST);
            let p = if baby { super::baby(&m) } else { adult(&m) };
            assert_eq!(p.len(), plain + 1);
            let collar = p.last().unwrap();
            let target = if baby { BABY_BODY_BOXES } else { UPPER_BODY_BOXES };
            assert_eq!(collar.pivot, find(&p, target).unwrap().pivot);
            assert_eq!(collar.boxes[0].color, super::super::animals::COLLAR);
        }
        let textures = skins::textures();
        let coats: Vec<_> =
            WolfVariant::ALL.iter().map(|&v| &textures[(skins::WOLF + v as Tex * 3) as usize].px).collect();
        for (i, a) in coats.iter().enumerate() {
            for b in &coats[i + 1..] {
                assert_ne!(a, b, "two coats alike");
            }
        }
        // The collar covers only part of the mane's net.
        let collar = &textures[skins::WOLF_COLLAR as usize];
        let opaque = collar.px.iter().filter(|p| p[3] != 0).count();
        assert!(opaque > 20 && opaque < 120, "{opaque}");
    }

    /// `WolfModel.setSittingPose`: the sitting adult's hind legs fold
    /// forward under it and its body tips up; standing, the walk swings
    /// the legs.
    #[test]
    fn sitting_folds_the_legs() {
        let mut m = wolf(false);
        let standing = adult(&m);
        m.animal.as_mut().unwrap().sit_pose = true;
        let sitting = adult(&m);
        let hind = |p: &Parts| find(p, RIGHT_LEG_BOXES).unwrap().pivot;
        // The right hind leg is the first `RIGHT_LEG_BOXES` part.
        assert!(hind(&sitting).y < hind(&standing).y, "{} {}", hind(&sitting), hind(&standing));
        let body = |p: &Parts| find(p, BODY_BOXES).unwrap().rot;
        assert_ne!(body(&sitting), body(&standing));
    }
}
