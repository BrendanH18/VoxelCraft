//! v1.12 Track 3: the piglins on Java 26.4's textured models.
//!
//! The piglin, piglin brute and zombified piglin share `AdultPiglinModel`
//! (and `AdultZombifiedPiglinModel`, the same layer): `PlayerModel`'s
//! body, limbs and outer layer (jacket, pants and sleeves, grown 0.25)
//! under a wide head with its snout and tusks and two flopping ears. The
//! babies are `BabyPiglinModel` and `BabyZombifiedPiglinModel` (64 × 64).
//! They animate as `PiglinModel` (the walk, `swingWeaponDown`, the weapon
//! held high, the crossbow held and drawn, gold admired in the off hand,
//! the dance) and `ZombifiedPiglinModel` (`animateZombieArms`) over
//! `AbstractPiglinModel`'s ears. Weapons are their items in the right
//! hand (`ItemInHandLayer`, drawn by `super::super::draw_held`).

use std::f32::consts::{FRAC_PI_2, PI};

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;
use crate::entity::nether::Weapon;
use crate::item::ToolKind;

const BODY: usize = 0;
const LEFT_LEG: usize = 1;
const RIGHT_LEG: usize = 2;
const LEFT_ARM: usize = 3;
const RIGHT_ARM: usize = 4;
pub(in crate::entity::model) const HEAD: usize = 5;
const LEFT_EAR: usize = 6;
const RIGHT_EAR: usize = 7;
const JACKET: usize = 8;
const LEFT_PANTS: usize = 9;
const RIGHT_PANTS: usize = 10;
const LEFT_SLEEVE: usize = 11;
const RIGHT_SLEEVE: usize = 12;
/// The baby's ear groups (the ear boxes hang from them).
const BABY_EARS: [usize; 2] = [6, 8];
const ZERO: [f32; 3] = [0.0; 3];
const EAR_REST: f32 = PI / 6.0;

const fn limb(o: [f32; 3], uv: [i16; 2]) -> Cuboid {
    jtex(o, [4.0, 12.0, 4.0], uv)
}
const fn layer(o: [f32; 3], uv: [i16; 2]) -> Cuboid {
    jtexg(o, [4.0, 12.0, 4.0], 0.25, uv)
}

static P_BODY: &[Cuboid] = &[jtex([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [16, 16])];
static P_JACKET: &[Cuboid] = &[jtexg([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.25, [16, 32])];
static P_LEFT_LEG: &[Cuboid] = &[limb([-2.0, 0.0, -2.0], [16, 48])];
static P_LEFT_PANTS: &[Cuboid] = &[layer([-2.0, 0.0, -2.0], [0, 48])];
static P_RIGHT_LEG: &[Cuboid] = &[limb([-2.0, 0.0, -2.0], [0, 16])];
static P_RIGHT_PANTS: &[Cuboid] = &[layer([-2.0, 0.0, -2.0], [0, 32])];
static P_LEFT_ARM: &[Cuboid] = &[limb([-1.0, -2.0, -2.0], [32, 48])];
static P_LEFT_SLEEVE: &[Cuboid] = &[layer([-1.0, -2.0, -2.0], [48, 48])];
static P_RIGHT_ARM: &[Cuboid] = &[limb([-3.0, -2.0, -2.0], [40, 16])];
static P_RIGHT_SLEEVE: &[Cuboid] = &[layer([-3.0, -2.0, -2.0], [40, 32])];
/// The head, its snout and its two tusks.
static P_HEAD: &[Cuboid] = &[
    jtex([-5.0, -8.0, -4.0], [10.0, 8.0, 8.0], [0, 0]),
    jtex([-2.0, -4.0, -5.0], [4.0, 4.0, 1.0], [31, 1]),
    jtex([2.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2, 4]),
    jtex([-3.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2, 0]),
];
static P_LEFT_EAR: &[Cuboid] = &[jtex([0.0, 0.0, -2.0], [1.0, 5.0, 4.0], [51, 6])];
static P_RIGHT_EAR: &[Cuboid] = &[jtex([-1.0, 0.0, -2.0], [1.0, 5.0, 4.0], [39, 6])];

pub(in crate::entity::model) static PIGLIN_BONES: &[Bone] = &[
    bone(P_BODY, ROOT, ZERO, ZERO),
    bone(P_LEFT_LEG, ROOT, [1.9, 12.0, 0.0], ZERO),
    bone(P_RIGHT_LEG, ROOT, [-1.9, 12.0, 0.0], ZERO),
    bone(P_LEFT_ARM, ROOT, [5.0, 2.0, 0.0], ZERO),
    bone(P_RIGHT_ARM, ROOT, [-5.0, 2.0, 0.0], ZERO),
    bone(P_HEAD, ROOT, ZERO, ZERO),
    bone(P_LEFT_EAR, HEAD as u8, [4.5, -6.0, 0.0], [0.0, 0.0, -EAR_REST]),
    bone(P_RIGHT_EAR, HEAD as u8, [-4.5, -6.0, 0.0], [0.0, 0.0, EAR_REST]),
    bone(P_JACKET, BODY as u8, ZERO, ZERO),
    bone(P_LEFT_PANTS, LEFT_LEG as u8, ZERO, ZERO),
    bone(P_RIGHT_PANTS, RIGHT_LEG as u8, ZERO, ZERO),
    bone(P_LEFT_SLEEVE, LEFT_ARM as u8, ZERO, ZERO),
    bone(P_RIGHT_SLEEVE, RIGHT_ARM as u8, ZERO, ZERO),
];

static B_BODY: &[Cuboid] = &[jtex([-3.0, -3.0, -1.0], [6.0, 5.0, 3.0], [0, 13])];
static B_LEFT_LEG: &[Cuboid] = &[jtex([-1.5, 0.0, -1.5], [3.0, 4.0, 3.0], [10, 23])];
static B_RIGHT_LEG: &[Cuboid] = &[jtex([-1.5, 0.0, -1.5], [3.0, 4.0, 3.0], [22, 23])];
static B_LEFT_ARM: &[Cuboid] = &[jtex([-1.0, 0.0, -1.5], [2.0, 5.0, 3.0], [28, 13])];
static B_RIGHT_ARM: &[Cuboid] = &[jtex([-1.0, 0.0, -1.5], [2.0, 5.0, 3.0], [10, 30])];
/// The snout, then the head.
static B_HEAD: &[Cuboid] =
    &[jtex([-1.5, -3.0, -4.5], [3.0, 3.0, 1.0], [21, 30]), jtex([-4.5, -6.0, -3.5], [9.0, 6.0, 7.0], [0, 0])];
static B_LEFT_EAR: &[Cuboid] = &[jtex([-0.5, -3.0, -2.0], [1.0, 6.0, 4.0], [0, 21])];
static B_RIGHT_EAR: &[Cuboid] = &[jtex([-0.5, -3.0, -2.0], [1.0, 6.0, 4.0], [18, 13])];

/// `BabyPiglinModel`: body, legs and arms in the adult's order, the head,
/// then each ear's group and its box (`left_ear_r1`, `right_ear_r1`).
pub(in crate::entity::model) static BABY_PIGLIN_BONES: &[Bone] = &[
    bone(B_BODY, ROOT, [0.0, 18.0, -0.5], ZERO),
    bone(B_LEFT_LEG, ROOT, [1.5, 20.0, 0.0], ZERO),
    bone(B_RIGHT_LEG, ROOT, [-1.5, 20.0, 0.0], ZERO),
    bone(B_LEFT_ARM, ROOT, [4.0, 15.0, 0.0], ZERO),
    bone(B_RIGHT_ARM, ROOT, [-4.0, 15.0, 0.0], ZERO),
    bone(B_HEAD, ROOT, [0.0, 15.0, 0.0], ZERO),
    bone(&[], HEAD as u8, [4.2, -4.0, 0.0], ZERO),
    bone(B_LEFT_EAR, 6, [1.0, 1.75, 0.0], [0.0, 0.0, -0.6109]),
    bone(&[], HEAD as u8, [-4.2, -4.0, 0.0], ZERO),
    bone(B_RIGHT_EAR, 8, [-1.0, 1.75, 0.0], [0.0, 0.0, 0.6109]),
];

/// `PiglinArmPose`, as `Piglin.getArmPose` (and `PiglinBrute`'s) picks it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ArmPose {
    Default,
    Dancing,
    Admiring,
    Melee,
    CrossbowCharge(f32),
    CrossbowHold,
}

fn arm_pose(m: &Mob) -> ArmPose {
    let brute = m.kind == MobKind::PiglinBrute;
    let n = m.nether.as_deref();
    let weapon = m.nether_weapon();
    let fighting = m.ai == Ai::Chase;
    let melee = matches!(weapon, Weapon::GoldenSword | Weapon::GoldenAxe)
        || weapon == Weapon::Other
            && m.main_hand()
                .and_then(|s| s.item.as_tool())
                .is_some_and(|(k, _)| matches!(k, ToolKind::Sword | ToolKind::Axe));
    if !brute && n.is_some_and(|n| n.dancing) {
        ArmPose::Dancing
    } else if !brute && n.is_some_and(|n| n.is_admiring()) {
        ArmPose::Admiring
    } else if fighting && melee {
        ArmPose::Melee
    } else if let Some(used) = m.crossbow_draw().filter(|_| !brute) {
        ArmPose::CrossbowCharge(used)
    } else if !brute && weapon == Weapon::Crossbow && fighting {
        ArmPose::CrossbowHold
    } else {
        ArmPose::Default
    }
}

/// The texture a piglin wears.
fn skin(m: &Mob, baby: bool) -> Tex {
    match (m.kind, baby) {
        (MobKind::PiglinBrute, _) => skins::PIGLIN_BRUTE,
        (MobKind::ZombifiedPiglin, false) => skins::ZOMBIFIED_PIGLIN,
        (MobKind::ZombifiedPiglin, true) => skins::ZOMBIFIED_PIGLIN_BABY,
        (_, false) => skins::PIGLIN,
        (_, true) => skins::PIGLIN_BABY,
    }
}

/// The piglin, brute or zombified piglin (`baby`: its baby model) posed.
pub(in crate::entity::model) fn piglin(m: &Mob, time: f32, baby: bool) -> Parts {
    let age = age_ticks(time);
    let (bones, [left_ear, right_ear]) =
        if baby { (BABY_PIGLIN_BONES, BABY_EARS) } else { (PIGLIN_BONES, [LEFT_EAR, RIGHT_EAR]) };
    let mut r = Rig::new(bones);
    r.look(HEAD, m);
    let rest = if baby { 5f32 } else { 30.0 }.to_radians();
    let freq = age * 0.1 + m.limb_phase * 0.5;
    let amp = 0.08 + m.limb_amp * 0.4;
    r.z_rot(left_ear, -rest - (freq * 1.2).cos() * amp);
    r.z_rot(right_ear, rest + freq.cos() * amp);
    if m.kind == MobKind::ZombifiedPiglin {
        // A converted piglin keeps its weapon type; a charging spear is
        // couched level (v1.0 gap Track 2b).
        let held = m.held.unwrap_or(Weapon::GoldenSword);
        let mut h = zombie_limbs(m, time, held == Weapon::None);
        if held == Weapon::GoldenSpear && m.spear_use.is_some() {
            h.right_arm = Limb { x: -0.35 - m.head_pitch * 0.5, y: 0.0, z: h.right_arm.z };
        }
        humanoid_limbs(&mut r, &h);
    } else {
        let pose = arm_pose(m);
        let weapon = m.nether_weapon();
        let mut h = Humanoid::walk(m, 1.0);
        if weapon != Weapon::None {
            // `ArmPose.ITEM`.
            h.right_arm.x = h.right_arm.x * 0.5 - PI / 10.0;
            h.right_arm.y = 0.0;
        }
        if pose == ArmPose::Melee && m.swing.anim > 0.0 {
            let (weapon_x, other_x) = motion::weapon_down(m.swing.anim, age);
            h.right_arm = Limb { x: weapon_x, y: PI / 20.0, z: 0.0 };
            h.left_arm = Limb { x: other_x, y: -PI / 20.0, z: 0.0 };
        } else if !(weapon == Weapon::Crossbow && m.ai == Ai::Chase) {
            h.attack(m.swing.anim, head_x(m));
        }
        h.bob(age);
        let (hx, hy) = (head_x(m), m.head_yaw);
        match pose {
            ArmPose::Melee if m.swing.anim == 0.0 => h.right_arm.x = -1.8,
            ArmPose::CrossbowHold => {
                h.right_arm = Limb { x: -FRAC_PI_2 + hx + 0.1, y: -0.3 + hy, z: h.right_arm.z };
                h.left_arm = Limb { x: -1.5 + hx, y: 0.6 + hy, z: h.left_arm.z };
            }
            ArmPose::CrossbowCharge(used) => {
                // `animateCrossbowCharge` over the 25 ticks a crossbow loads.
                let used = (used / 25.0).clamp(0.0, 1.0);
                h.right_arm = Limb { x: -0.970_796_35, y: -0.8, z: h.right_arm.z };
                h.left_arm = Limb {
                    x: -0.970_796_35 + (-FRAC_PI_2 + 0.970_796_35) * used,
                    y: 0.4 + (0.85 - 0.4) * used,
                    z: h.left_arm.z,
                };
            }
            ArmPose::Admiring => {
                h.left_arm.y = 0.5;
                h.left_arm.x = -0.9;
            }
            _ => {}
        }
        if pose == ArmPose::Dancing {
            let d = age / 60.0;
            h.right_arm.z = (70.0 + (d * 40.0).cos() * 10.0f32).to_radians();
            h.left_arm.z = -h.right_arm.z;
        }
        // v1.0 gap Track 2b: a charging piglin couches its spear level
        // under the arm, pointing where it looks.
        if weapon == Weapon::GoldenSpear && m.spear_use.is_some() && pose != ArmPose::Dancing {
            h.right_arm = Limb { x: -0.35 - m.head_pitch * 0.5, y: 0.0, z: h.right_arm.z };
        }
        humanoid_limbs(&mut r, &h);
        match pose {
            ArmPose::Dancing => {
                let d = age / 60.0;
                r.z_rot(right_ear, EAR_REST + (d * 30.0).sin() * 10f32.to_radians());
                r.z_rot(left_ear, -EAR_REST - (d * 30.0).cos() * 10f32.to_radians());
                r.at[HEAD][0] += (d * 10.0).sin();
                r.at[HEAD][1] += (d * 40.0).sin() + 0.4;
                r.at[RIGHT_ARM][1] += (d * 40.0).sin() * 0.5 - 0.5;
                r.at[LEFT_ARM][1] += (d * 40.0).sin() * 0.5 + 0.5;
                r.at[BODY][1] += (d * 40.0).sin() * 0.35;
            }
            ArmPose::Admiring => r.rot[HEAD] = [0.5, 0.0, 0.0],
            _ => {}
        }
    }
    let t = skin(m, baby);
    if !baby {
        // The outer layer's clear parts (the piglin's whole layer, the
        // brute's sleeves, the zombified piglin's jacket and sleeves)
        // would draw nothing.
        let clear: &[usize] = match t {
            skins::PIGLIN => &[JACKET, LEFT_PANTS, RIGHT_PANTS, LEFT_SLEEVE, RIGHT_SLEEVE],
            skins::PIGLIN_BRUTE => &[LEFT_SLEEVE, RIGHT_SLEEVE],
            _ => &[JACKET, LEFT_SLEEVE, RIGHT_SLEEVE],
        };
        for &i in clear {
            r.shown[i] = false;
        }
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(t));
    p
}

// ---------------------------------------------------------------- art

/// What a texel of either model belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Piece {
    Body,
    Leg,
    Arm,
    Head,
    Snout,
    Tusk,
    LeftEar,
    RightEar,
    Jacket,
    Pants,
    Sleeve,
}

fn piece(baby: bool, at: &At) -> Piece {
    match (baby, at.bone, at.cube) {
        (_, BODY, _) => Piece::Body,
        (_, LEFT_LEG | RIGHT_LEG, _) => Piece::Leg,
        (_, LEFT_ARM | RIGHT_ARM, _) => Piece::Arm,
        (false, HEAD, 0) | (true, HEAD, 1) => Piece::Head,
        (false, HEAD, 1) | (true, HEAD, 0) => Piece::Snout,
        (_, HEAD, _) => Piece::Tusk,
        (false, LEFT_EAR, _) | (true, 7, _) => Piece::LeftEar,
        (false, RIGHT_EAR, _) | (true, 9, _) => Piece::RightEar,
        (false, JACKET, _) => Piece::Jacket,
        (false, LEFT_PANTS | RIGHT_PANTS, _) => Piece::Pants,
        _ => Piece::Sleeve,
    }
}

/// A piglin's palette.
struct Look {
    skin: Rgb,
    blotch: Rgb,
    snout: Rgb,
    cloth: Rgb,
    trim: Rgb,
    boot: Rgb,
}

const PIGLIN: Look = Look {
    skin: [228, 158, 146],
    blotch: [204, 128, 118],
    snout: [242, 184, 170],
    cloth: [122, 82, 46],
    trim: [244, 202, 58],
    boot: [80, 54, 32],
};
const BRUTE: Look = Look {
    skin: [214, 140, 126],
    blotch: [184, 112, 100],
    snout: [232, 166, 150],
    cloth: [40, 36, 44],
    trim: [236, 190, 52],
    boot: [58, 42, 30],
};
const ZOMBIFIED: Look = Look {
    skin: [222, 150, 138],
    blotch: [116, 150, 80],
    snout: [234, 170, 156],
    cloth: [110, 78, 48],
    trim: [196, 168, 88],
    boot: [70, 52, 36],
};
const EYE_WHITE: Rgb = [238, 234, 226];
const PUPIL: Rgb = [42, 26, 24];
const NOSTRIL: Rgb = [116, 58, 56];
const TUSK: Rgb = [240, 230, 204];
const BRISTLE: Rgb = [154, 98, 74];
const ROT_DARK: Rgb = [80, 108, 56];
const BONE: Rgb = [228, 216, 188];

/// The head's front, by row and column from its top left as the texture
/// shows it (columns from the mob's right): eyes and brows, and a
/// zombified adult's rotted cheek.
fn face(look: &Look, zombified: bool, baby: bool, row: i32, col: i32, w: i32) -> Option<Rgb> {
    let mirrored = w - 1 - col;
    let eye_row = if baby { 2 } else { 3 };
    if row == eye_row && (col == 1 || mirrored == 1) {
        // The mob's right eye is pale, the left dark.
        return Some(if col == 1 { EYE_WHITE } else { [70, 48, 40] });
    }
    if row == eye_row && (col == 2 || mirrored == 2) {
        return Some(PUPIL);
    }
    if row == eye_row - 1 && (1..=3).any(|k| col == k || mirrored == k) {
        return Some(mix(look.skin, [90, 50, 44], 0.45));
    }
    (zombified && !baby && col <= 2 && row >= 5).then_some(if (row + col) % 2 == 0 { BONE } else { ROT_DARK })
}

/// The see-through pattern of the brute's and zombified piglin's outer
/// layer (Java's opaque fractions per face; original shapes): `true` for
/// a painted texel.
fn outer_layer(t: Tex, piece: Piece, bone: usize, at: &At) -> bool {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    match (t, piece) {
        // The brute's tunic: seven rows round its sides, a tab hanging at
        // the front and a longer one behind.
        (skins::PIGLIN_BRUTE, Piece::Jacket) => {
            let tab = at.front() && (2..=5).contains(&col) || at.back() && (1..=6).contains(&col);
            !at.top() && !at.bottom() && (row <= 6 || row == 7 && tab)
        }
        // Its breeches: four rows, the fifth part way round.
        (skins::PIGLIN_BRUTE, Piece::Pants) => {
            let fifth = at.back() || at.front() && col <= 2 || at.side() && (1..=2).contains(&depth);
            at.top() || !at.bottom() && (row <= 3 || row == 4 && fifth)
        }
        // The zombified piglin's loincloth: front and back flaps, a strip
        // round the outer side.
        (skins::ZOMBIFIED_PIGLIN, Piece::Pants) => {
            let outer = bone == RIGHT_PANTS && at.n.x < -0.5 || bone == LEFT_PANTS && at.n.x > 0.5;
            (at.front() || at.back()) && row <= 3 || outer && row == 0
        }
        _ => false,
    }
}

fn piglin_texel(t: Tex, at: &At) -> Option<Rgba> {
    let baby = matches!(t, skins::PIGLIN_BABY | skins::ZOMBIFIED_PIGLIN_BABY);
    let zombified = matches!(t, skins::ZOMBIFIED_PIGLIN | skins::ZOMBIFIED_PIGLIN_BABY);
    let look = match t {
        skins::PIGLIN_BRUTE => &BRUTE,
        _ if zombified => &ZOMBIFIED,
        _ => &PIGLIN,
    };
    let piece = piece(baby, at);
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    let w = at.size.x.round() as i32;
    let h = at.size.y.round() as i32;
    // Rot spreads in blotches over a zombified piglin; others have faint
    // freckles.
    let blotchy = at.noise(0x9A1) > if zombified { 0.62 } else { 0.9 };
    let flesh = if blotchy { look.blotch } else { look.skin };
    let c = match piece {
        Piece::Jacket | Piece::Pants | Piece::Sleeve => {
            if !outer_layer(t, piece, at.bone, at) {
                return None;
            }
            if zombified {
                mix(look.cloth, [60, 44, 30], at.noise(0x2F1) * 0.5)
            } else if piece == Piece::Jacket && row >= 6 {
                // The tunic's gold hem.
                look.trim
            } else {
                look.cloth
            }
        }
        Piece::RightEar if zombified => return None,
        Piece::LeftEar | Piece::RightEar => {
            if zombified {
                mix(look.blotch, ROT_DARK, at.noise(0x5E) * 0.6)
            } else if row >= h - 1 {
                look.blotch
            } else {
                flesh
            }
        }
        Piece::Tusk => TUSK,
        Piece::Snout => {
            if at.front() && (if baby { row == 1 } else { (1..=2).contains(&row) }) && (col == 1 || w - 1 - col == 1) {
                NOSTRIL
            } else {
                look.snout
            }
        }
        Piece::Head => {
            if zombified && !baby && at.bottom() && depth == 3 && (4..=5).contains(&col) {
                // A hole worn through under the jaw.
                return None;
            }
            if at.front() {
                face(look, zombified, baby, row, col, w).unwrap_or(flesh)
            } else if at.top() && (w / 2 - 1..=w / 2).contains(&col) {
                // A bristly crest over the crown.
                BRISTLE
            } else if zombified && !baby && at.side() && at.n.x < 0.0 && row >= 3 && depth <= 3 {
                // Bone showing through the right cheek.
                if (row + depth) % 2 == 0 { BONE } else { ROT_DARK }
            } else {
                flesh
            }
        }
        Piece::Body => {
            let rows = h;
            if t == skins::PIGLIN_BRUTE {
                // Scarred skin under the tunic; a belt with a gold buckle.
                if row == rows - 3 {
                    if at.front() && (3..=4).contains(&col) { look.trim } else { look.boot }
                } else if at.front() && row == 3 && col == 5 {
                    look.blotch
                } else {
                    flesh
                }
            } else if baby {
                if row == rows - 1 {
                    if at.front() && col == w / 2 { look.trim } else { look.cloth }
                } else if row >= 1 {
                    look.cloth
                } else {
                    flesh
                }
            } else if zombified {
                // Ribs showing through the rotted chest; a rope belt.
                if row == 8 {
                    look.cloth
                } else if at.front() && (2..=6).contains(&row) && (1..=3).contains(&col) {
                    if row % 2 == 0 { BONE } else { ROT_DARK }
                } else if row >= 9 && (at.front() || at.back()) && (1..w - 1).contains(&col) {
                    look.cloth
                } else {
                    flesh
                }
            } else if row == 8 {
                // A belt with a gold buckle, a jerkin above, a loincloth
                // below.
                if at.front() && (3..=4).contains(&col) { look.trim } else { look.boot }
            } else if (2..=7).contains(&row) {
                if at.front() && (row + col) % 7 == 0 { mix(look.cloth, look.trim, 0.5) } else { look.cloth }
            } else if row >= 9 && at.front() && (1..w - 1).contains(&col) {
                look.cloth
            } else {
                flesh
            }
        }
        Piece::Arm => {
            let rows = h;
            if zombified && at.bone == LEFT_ARM && row >= 2 && row <= rows - 3 {
                // The rotted forearm.
                mix(look.blotch, ROT_DARK, at.noise(0x71) * 0.5)
            } else if row >= rows - 2 {
                mix(flesh, [120, 70, 60], 0.2)
            } else if !baby && t == skins::PIGLIN && (rows - 4..rows - 2).contains(&row) {
                // A golden bracer.
                if row == rows - 4 { look.trim } else { look.boot }
            } else {
                flesh
            }
        }
        Piece::Leg => {
            let rows = h;
            if row >= rows - if baby { 1 } else { 3 } {
                look.boot
            } else if zombified && at.bone == RIGHT_LEG && (3..=6).contains(&row) && !at.back() {
                mix(look.blotch, ROT_DARK, 0.3)
            } else {
                flesh
            }
        }
    };
    Some(speckle(c, at, 0.07))
}

/// Paints a piglin texture.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let bones =
        if matches!(t, skins::PIGLIN_BABY | skins::ZOMBIFIED_PIGLIN_BABY) { BABY_PIGLIN_BONES } else { PIGLIN_BONES };
    paint_bones(img, bones, |at| piglin_texel(t, at));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    const ALL: [Face; 6] = [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South];

    /// The adult and baby piglins are Java's models box by box with their
    /// nets.
    #[test]
    fn piglins_are_java_s_textured_models() {
        let l = [4.0, 12.0, 4.0];
        assert_nets(
            PIGLIN_BONES,
            &[
                ([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [16, 16]),
                ([-2.0, 0.0, -2.0], l, [16, 48]),
                ([-2.0, 0.0, -2.0], l, [0, 16]),
                ([-1.0, -2.0, -2.0], l, [32, 48]),
                ([-3.0, -2.0, -2.0], l, [40, 16]),
                ([-5.0, -8.0, -4.0], [10.0, 8.0, 8.0], [0, 0]),
                ([-2.0, -4.0, -5.0], [4.0, 4.0, 1.0], [31, 1]),
                ([2.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2, 4]),
                ([-3.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2, 0]),
                ([0.0, 0.0, -2.0], [1.0, 5.0, 4.0], [51, 6]),
                ([-1.0, 0.0, -2.0], [1.0, 5.0, 4.0], [39, 6]),
                ([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [16, 32]),
                ([-2.0, 0.0, -2.0], l, [0, 48]),
                ([-2.0, 0.0, -2.0], l, [0, 32]),
                ([-1.0, -2.0, -2.0], l, [48, 48]),
                ([-3.0, -2.0, -2.0], l, [40, 32]),
            ],
        );
        assert_nets(
            BABY_PIGLIN_BONES,
            &[
                ([-3.0, -3.0, -1.0], [6.0, 5.0, 3.0], [0, 13]),
                ([-1.5, 0.0, -1.5], [3.0, 4.0, 3.0], [10, 23]),
                ([-1.5, 0.0, -1.5], [3.0, 4.0, 3.0], [22, 23]),
                ([-1.0, 0.0, -1.5], [2.0, 5.0, 3.0], [28, 13]),
                ([-1.0, 0.0, -1.5], [2.0, 5.0, 3.0], [10, 30]),
                ([-1.5, -3.0, -4.5], [3.0, 3.0, 1.0], [21, 30]),
                ([-4.5, -6.0, -3.5], [9.0, 6.0, 7.0], [0, 0]),
                ([-0.5, -3.0, -2.0], [1.0, 6.0, 4.0], [0, 21]),
                ([-0.5, -3.0, -2.0], [1.0, 6.0, 4.0], [18, 13]),
            ],
        );
    }

    /// Each kind wears its own texture; only the outer layer's painted
    /// parts are drawn; the ears flop out from Java's 30 degrees (5 for
    /// babies); the parts sit on Java's pivots in the armor's order.
    #[test]
    fn piglins_wear_their_textures_and_layers() {
        let mob = |kind| Mob::new(kind, DVec3::ZERO, 0.0);
        let piglin_parts = piglin(&mob(MobKind::Piglin), 1.0, false);
        assert_eq!(piglin_parts.len(), 8);
        assert!(piglin_parts.iter().all(|p| p.skin == skins::Skin::one(skins::PIGLIN)));
        assert_eq!(piglin(&mob(MobKind::PiglinBrute), 1.0, false).len(), 11, "the tunic and breeches");
        let zombified = piglin(&mob(MobKind::ZombifiedPiglin), 1.0, false);
        assert_eq!(zombified.len(), 10, "the loincloth");
        assert_eq!(zombified[0].skin, skins::Skin::one(skins::ZOMBIFIED_PIGLIN));
        let baby = piglin(&mob(MobKind::ZombifiedPiglin), 1.0, true);
        assert_eq!(baby.len(), 8);
        assert_eq!(baby[0].skin, skins::Skin::one(skins::ZOMBIFIED_PIGLIN_BABY));
        assert_eq!(piglin(&mob(MobKind::Piglin), 1.0, true)[5].skin, skins::Skin::one(skins::PIGLIN_BABY));
        // The ears hang out from the head (the mob's right ear on -x).
        let (left, right) = (piglin_parts[LEFT_EAR], piglin_parts[RIGHT_EAR]);
        assert!(left.pivot.x > 4.0 && right.pivot.x < -4.0);
        let tip = |p: &Part| p.rot * Vec3::NEG_Y;
        assert!(tip(&left).x > 0.3 && tip(&right).x < -0.3, "{} {}", tip(&left), tip(&right));
        let baby_left = tip(&baby[6]);
        assert!(baby_left.x > 0.3, "the baby's ear box keeps its own 35-degree turn: {baby_left}");
        // Body, left and right leg, left and right arm, head.
        for (i, x) in [(1, 1.9), (2, -1.9), (3, 5.0), (4, -5.0)] {
            assert!((piglin_parts[i].pivot.x - x).abs() < 1e-4, "{i}");
        }
    }

    /// Admiring tips the head down and raises the off hand; a fighting
    /// piglin holds its golden sword high; dancing sways the head.
    #[test]
    fn piglins_admire_fight_and_dance() {
        let mut m = Mob::new(MobKind::Piglin, DVec3::ZERO, 0.0);
        m.set_nether_weapon(Weapon::GoldenSword);
        let calm = piglin(&m, 1.0, false);
        m.ai = Ai::Chase;
        let fighting = piglin(&m, 1.0, false);
        assert!((fighting[RIGHT_ARM].rot * Vec3::NEG_Y).y > 0.0, "held high");
        assert!((calm[RIGHT_ARM].rot * Vec3::NEG_Y).y < 0.0);
        m.ai = Ai::Idle;
        let n = m.nether.as_mut().unwrap();
        n.offhand = Some(crate::inventory::Stack::new(crate::item::Item::GOLD_INGOT, 1));
        let admiring = piglin(&m, 1.0, false);
        assert!((admiring[HEAD].rot * Vec3::Z).y < -0.4, "looking down at the gold");
        assert!((admiring[LEFT_ARM].rot * Vec3::NEG_Y).z > 0.5);
        let n = m.nether.as_mut().unwrap();
        n.offhand = None;
        n.dancing = true;
        assert_ne!(piglin(&m, 1.0, false)[HEAD].pivot, piglin(&m, 1.7, false)[HEAD].pivot);
    }

    /// The textures are clear where Java's are: the piglin's whole outer
    /// layer, the brute's sleeves and the shape of its tunic and breeches,
    /// the zombified piglin's missing ear, worn-through jaw and loincloth.
    #[test]
    fn piglin_textures_are_clear_where_java_s_are() {
        let o = opaque;
        for face in ALL {
            for c in [P_HEAD, P_BODY, P_LEFT_ARM, P_RIGHT_ARM, P_LEFT_LEG, P_RIGHT_LEG, P_LEFT_EAR, P_RIGHT_EAR] {
                for cube in c {
                    assert_eq!(o(skins::PIGLIN, cube, face), 1.0, "{face:?}");
                    assert_eq!(o(skins::PIGLIN_BRUTE, cube, face), 1.0, "{face:?}");
                }
            }
            for c in [P_JACKET, P_LEFT_PANTS, P_RIGHT_PANTS, P_LEFT_SLEEVE, P_RIGHT_SLEEVE] {
                assert_eq!(o(skins::PIGLIN, &c[0], face), 0.0, "{face:?}");
            }
            for c in [P_LEFT_SLEEVE, P_RIGHT_SLEEVE, P_JACKET] {
                assert_eq!(o(skins::ZOMBIFIED_PIGLIN, &c[0], face), 0.0, "{face:?}");
            }
            assert_eq!(o(skins::PIGLIN_BRUTE, &P_LEFT_SLEEVE[0], face), 0.0);
            assert_eq!(o(skins::ZOMBIFIED_PIGLIN, &P_RIGHT_EAR[0], face), 0.0);
            assert_eq!(o(skins::ZOMBIFIED_PIGLIN, &P_LEFT_EAR[0], face), 1.0);
            for c in [B_HEAD, B_BODY, B_LEFT_ARM, B_RIGHT_ARM, B_LEFT_LEG, B_RIGHT_LEG, B_LEFT_EAR, B_RIGHT_EAR] {
                for cube in c {
                    assert_eq!(o(skins::PIGLIN_BABY, cube, face), 1.0, "{face:?}");
                }
            }
            assert_eq!(o(skins::ZOMBIFIED_PIGLIN_BABY, &B_RIGHT_EAR[0], face), 0.0);
            assert_eq!(o(skins::ZOMBIFIED_PIGLIN_BABY, &B_LEFT_EAR[0], face), 1.0);
        }
        // Java's fractions, face by face (texels of 96, 48 and 80).
        let jacket = [(Face::Down, 0.0), (Face::Up, 0.0), (Face::West, 28.0 / 48.0), (Face::North, 60.0 / 96.0)];
        let jacket = jacket.into_iter().chain([(Face::East, 28.0 / 48.0), (Face::South, 62.0 / 96.0)]);
        for (face, want) in jacket {
            assert_eq!(o(skins::PIGLIN_BRUTE, &P_JACKET[0], face), want, "jacket {face:?}");
        }
        for c in [P_LEFT_PANTS, P_RIGHT_PANTS] {
            for (face, want) in [
                (Face::Down, 1.0),
                (Face::Up, 0.0),
                (Face::West, 18.0 / 48.0),
                (Face::North, 19.0 / 48.0),
                (Face::East, 18.0 / 48.0),
                (Face::South, 20.0 / 48.0),
            ] {
                assert_eq!(o(skins::PIGLIN_BRUTE, &c[0], face), want, "brute pants {face:?}");
            }
        }
        for (c, west, east) in [(P_RIGHT_PANTS, 4.0, 0.0), (P_LEFT_PANTS, 0.0, 4.0)] {
            for (face, want) in [
                (Face::Down, 0.0),
                (Face::Up, 0.0),
                (Face::West, west / 48.0),
                (Face::North, 16.0 / 48.0),
                (Face::East, east / 48.0),
                (Face::South, 16.0 / 48.0),
            ] {
                assert_eq!(o(skins::ZOMBIFIED_PIGLIN, &c[0], face), want, "zombified pants {face:?}");
            }
        }
        assert_eq!(o(skins::ZOMBIFIED_PIGLIN, &P_HEAD[0], Face::Up), 78.0 / 80.0);
        assert_eq!(o(skins::ZOMBIFIED_PIGLIN, &P_HEAD[0], Face::Down), 1.0);
    }
}
