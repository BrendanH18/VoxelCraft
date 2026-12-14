//! v1.12 Track 3: the End's mobs on Java 26.4's textured models.
//!
//! - The enderman on `EndermanModel` (64 × 32): `HumanoidModel.createMesh`
//!   lifted 14 pixels, 30-pixel limbs, the head's `hat` shrunk by 0.5 (the
//!   jaw left behind when an angry, "creepy", enderman's head lifts 5
//!   pixels) and `EnderEyesLayer`'s `enderman_eyes` drawn at full
//!   brightness, even while invisible. Its carried block is
//!   `CarriedBlockLayer` (`super::super::carried_block`).
//! - The endermite on `EndermiteModel` (64 × 32): four segments swaying.

use std::f32::consts::PI;

use super::super::rig::{Bone, ROOT, Rig, bone, jtex, jtexg};
use super::*;

// ---------------------------------------------------------------- enderman

const HEAD: usize = 5;
const HAT: usize = 6;
const EYES: usize = 7;
const ZERO: [f32; 3] = [0.0; 3];

static E_HEAD: &[Cuboid] = &[jtex([-4.0, -8.0, -4.0], [8.0; 3], [0, 0])];
static E_HAT: &[Cuboid] = &[jtexg([-4.0, -8.0, -4.0], [8.0; 3], -0.5, [0, 16])];
static E_BODY: &[Cuboid] = &[jtex([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [32, 16])];
static E_RIGHT_ARM: &[Cuboid] = &[jtex([-1.0, -2.0, -1.0], [2.0, 30.0, 2.0], [56, 0])];
static E_LEFT_ARM: &[Cuboid] = &[jtex([-1.0, -2.0, -1.0], [2.0, 30.0, 2.0], [56, 0]).mirrored()];
static E_RIGHT_LEG: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 30.0, 2.0], [56, 0])];
static E_LEFT_LEG: &[Cuboid] = &[jtex([-1.0, 0.0, -1.0], [2.0, 30.0, 2.0], [56, 0]).mirrored()];
/// `EnderEyesLayer`: the model again with `enderman_eyes`; here only the
/// head (the texture is clear everywhere else), a hair larger so the two
/// don't fight.
pub(in crate::entity::model) static ENDERMAN_EYE_BOXES: &[Cuboid] =
    &[jtexg([-4.0, -8.0, -4.0], [8.0; 3], 0.02, [0, 0])];

pub(in crate::entity::model) static ENDERMAN_BONES: &[Bone] = &[
    bone(E_BODY, ROOT, [0.0, -14.0, 0.0], ZERO),
    bone(E_LEFT_LEG, ROOT, [2.0, -5.0, 0.0], ZERO),
    bone(E_RIGHT_LEG, ROOT, [-2.0, -5.0, 0.0], ZERO),
    bone(E_LEFT_ARM, ROOT, [5.0, -12.0, 0.0], ZERO),
    bone(E_RIGHT_ARM, ROOT, [-5.0, -12.0, 0.0], ZERO),
    bone(E_HEAD, ROOT, [0.0, -13.0, 0.0], ZERO),
    bone(E_HAT, HEAD as u8, ZERO, ZERO),
    bone(ENDERMAN_EYE_BOXES, HEAD as u8, ZERO, ZERO),
];

/// `EndermanModel.setupAnim`: a humanoid's walk, swing and bob, then every
/// limb's x turn halved and held within 0.4; carrying a block, both arms
/// reach forward to hold it (-0.5, splayed 0.05); a creepy (angry) one
/// lifts its head 5 pixels off its jaw (`head.y -= 5`, `hat.y += 5`).
pub(in crate::entity::model) fn enderman(m: &Mob, time: f32) -> Parts {
    let mut h = Humanoid::walk(m, 1.0);
    h.attack(m.swing.anim, head_x(m));
    h.bob(age_ticks(time));
    let half = |x: f32| (x * 0.5).clamp(-0.4, 0.4);
    h.right_arm.x = half(h.right_arm.x);
    h.left_arm.x = half(h.left_arm.x);
    h.right_leg = half(h.right_leg);
    h.left_leg = half(h.left_leg);
    if m.carried_block.is_some() {
        h.right_arm.x = -0.5;
        h.left_arm.x = -0.5;
        h.right_arm.z = 0.05;
        h.left_arm.z = -0.05;
    }
    let mut r = Rig::new(ENDERMAN_BONES);
    r.look(HEAD, m);
    humanoid_limbs(&mut r, &h);
    if m.ai == Ai::Chase {
        r.at[HEAD][1] -= 5.0;
        r.at[HAT][1] += 5.0;
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::ENDERMAN));
    if let Some(i) = find(&p, ENDERMAN_EYE_BOXES) {
        p.data[i].skin = skins::Skin::one(skins::ENDERMAN_EYES);
    }
    p
}

// ---------------------------------------------------------------- endermite

/// `EndermiteModel`'s segments (width, height, depth), head first, their
/// `texOffs` and their pivots' z.
static MITE_0: &[Cuboid] = &[jtex([-2.0, 0.0, -1.0], [4.0, 3.0, 2.0], [0, 0])];
static MITE_1: &[Cuboid] = &[jtex([-3.0, 0.0, -2.5], [6.0, 4.0, 5.0], [0, 5])];
static MITE_2: &[Cuboid] = &[jtex([-1.5, 0.0, -0.5], [3.0, 3.0, 1.0], [0, 14])];
static MITE_3: &[Cuboid] = &[jtex([-0.5, 0.0, -0.5], [1.0, 2.0, 1.0], [0, 18])];

pub(in crate::entity::model) static ENDERMITE_BONES: &[Bone] = &[
    bone(MITE_0, ROOT, [0.0, 21.0, -3.5], ZERO),
    bone(MITE_1, ROOT, [0.0, 20.0, 0.0], ZERO),
    bone(MITE_2, ROOT, [0.0, 21.0, 3.0], ZERO),
    bone(MITE_3, ROOT, [0.0, 22.0, 4.0], ZERO),
];

/// `EndermiteModel.setupAnim`: segment i turns `cos(ageInTicks * 0.9 + i *
/// 0.15π) * π * 0.01 * (1 + |i - 2|)` and shifts `sin(..) * π * 0.1 * |i -
/// 2|` pixels sideways. It has no head of its own: every segment follows
/// the body's yaw.
pub(in crate::entity::model) fn endermite(time: f32) -> Parts {
    let mut r = Rig::new(ENDERMITE_BONES);
    let age = age_ticks(time);
    for i in 0..4 {
        let phase = age * 0.9 + i as f32 * 0.15 * PI;
        let k = (i as f32 - 2.0).abs();
        r.y_rot(i, phase.cos() * PI * 0.01 * (1.0 + k));
        r.at[i][0] = phase.sin() * PI * 0.1 * k;
    }
    let mut p = r.parts();
    p.skin_all(skins::Skin::one(skins::ENDERMITE));
    p
}

// ---------------------------------------------------------------- art

const HIDE: Rgb = [21, 18, 25];
const HIDE_LIGHT: Rgb = [38, 31, 46];
const HIDE_DARK: Rgb = [11, 9, 14];
/// The eyes on the base texture; `enderman_eyes` draws them lit.
const EYE: Rgb = [150, 58, 176];
const EYE_GLOW: Rgb = [226, 112, 255];
const EYE_CORE: Rgb = [250, 196, 255];

/// The eyes on the head's front: a slit three texels wide under each brow
/// (row and column from the top left).
fn ender_eye(row: i32, col: i32) -> bool {
    row == 4 && !(3..=4).contains(&col)
}

/// The enderman's hide: near-black with a faint violet glitter. The head
/// is open below and at the front's two lowest rows (the mouth, where the
/// jaw shows), the jaw only its lower half (a gap-toothed edge at the
/// front and sides, the back four rows) and its bottom.
fn enderman_texel(at: &At) -> Option<Rgba> {
    let (row, col, depth) = (at.row(), at.col(), at.depth());
    match at.bone {
        EYES => return None,
        HEAD => {
            if at.bottom() || at.front() && row >= 6 || at.side() && row >= 6 && depth < 2 {
                return None;
            }
            if at.front() && ender_eye(row, col) {
                return Some(shade(EYE, if col == 1 || col == 6 { 1.1 } else { 0.9 }));
            }
            if at.front() && row == 3 && !(3..=4).contains(&col) {
                // A heavy brow over each eye.
                return Some(speckle(HIDE_DARK, at, 0.1));
            }
        }
        HAT => {
            let lower = if at.front() {
                row >= 6 || row == 5 && (2..=5).contains(&col)
            } else if at.side() {
                row >= 6 || row == 5 && depth >= 1
            } else {
                at.bottom() || at.back() && row >= 4
            };
            if !lower {
                return None;
            }
            if (at.front() || at.side()) && row == 5 || at.front() && row == 6 && col % 3 == 1 {
                // Pale tooth tips along the jaw's edge.
                return Some(speckle([86, 72, 98], at, 0.1));
            }
            return Some(speckle(HIDE_DARK, at, 0.12));
        }
        _ => {}
    }
    let glint = at.noise(0xE4D);
    let base = if glint > 0.93 {
        HIDE_LIGHT
    } else if glint < 0.1 {
        HIDE_DARK
    } else {
        HIDE
    };
    // The limbs fade darker toward their ends.
    let low = matches!(at.bone, 1..=4) && at.row() >= 24;
    Some(speckle(if low { mix(base, HIDE_DARK, 0.5) } else { base }, at, 0.12))
}

fn enderman_eyes_texel(at: &At) -> Option<Rgba> {
    (at.bone == EYES && at.front() && ender_eye(at.row(), at.col()))
        .then(|| shade(if at.col() == 1 || at.col() == 6 { EYE_CORE } else { EYE_GLOW }, 1.0))
}

const MITE_SHELL: Rgb = [46, 33, 60];
const MITE_PLATE: Rgb = [74, 54, 96];
const MITE_GLOW: Rgb = [122, 72, 164];
const MITE_EYE: Rgb = [196, 128, 240];

/// The endermite's shell: dark violet plates with paler seams across the
/// back, glowing flecks, bright eyes on the head and a glowing tail tip.
fn endermite_texel(at: &At) -> Option<Rgba> {
    let (row, col) = (at.row(), at.col());
    if at.bone == 0 && at.front() {
        if row == 1 && matches!(col, 0 | 3) {
            return Some(shade(MITE_EYE, 1.0));
        }
        if row == 2 && matches!(col, 1 | 2) {
            // Small mandibles.
            return Some(speckle([28, 20, 38], at, 0.1));
        }
    }
    if at.bone == 3 {
        return Some(speckle(MITE_GLOW, at, 0.15));
    }
    if at.top() && at.depth() % 2 == 1 {
        return Some(speckle(MITE_PLATE, at, 0.1));
    }
    let fleck = at.noise(0x3173) > 0.9;
    Some(speckle(if fleck { MITE_GLOW } else { MITE_SHELL }, at, 0.12))
}

/// Paints the enderman, its eyes or the endermite.
pub(super) fn paint(t: Tex, img: &mut Image) {
    match t {
        skins::ENDERMAN => paint_bones(img, ENDERMAN_BONES, enderman_texel),
        skins::ENDERMAN_EYES => paint_bones(img, ENDERMAN_BONES, enderman_eyes_texel),
        _ => paint_bones(img, ENDERMITE_BONES, endermite_texel),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    const BODY: usize = 0;

    /// The enderman and endermite are Java's models box by box with their
    /// nets.
    #[test]
    fn enderman_and_endermite_are_java_s_textured_models() {
        let head = ([-4.0, -8.0, -4.0], [8.0; 3], [0, 0]);
        let limb = |y| ([-1.0, y, -1.0], [2.0, 30.0, 2.0], [56, 0]);
        assert_nets(
            ENDERMAN_BONES,
            &[
                ([-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], [32, 16]),
                limb(0.0),
                limb(0.0),
                limb(-2.0),
                limb(-2.0),
                head,
                ([-4.0, -8.0, -4.0], [8.0; 3], [0, 16]),
                head,
            ],
        );
        assert!(E_LEFT_ARM[0].tex.unwrap().mirror && E_LEFT_LEG[0].tex.unwrap().mirror);
        assert!(!E_RIGHT_ARM[0].tex.unwrap().mirror && !E_RIGHT_LEG[0].tex.unwrap().mirror);
        // The jaw is the head shrunk by half a pixel on every side.
        let hat = E_HAT[0];
        assert!((hat.max[0] - 3.5).abs() < 1e-6 && (hat.min[1] - 0.5).abs() < 1e-6 && (hat.max[1] - 7.5).abs() < 1e-6);
        assert_nets(
            ENDERMITE_BONES,
            &[
                ([-2.0, 0.0, -1.0], [4.0, 3.0, 2.0], [0, 0]),
                ([-3.0, 0.0, -2.5], [6.0, 4.0, 5.0], [0, 5]),
                ([-1.5, 0.0, -0.5], [3.0, 3.0, 1.0], [0, 14]),
                ([-0.5, 0.0, -0.5], [1.0, 2.0, 1.0], [0, 18]),
            ],
        );
    }

    /// An angry enderman's head rises 5 pixels off its jaw; the eyes ride
    /// with the head in their own texture; a carried block brings both
    /// arms forward.
    #[test]
    fn the_enderman_opens_its_jaw_and_carries_with_both_hands() {
        let mut m = Mob::new(MobKind::Enderman, DVec3::ZERO, 0.0);
        let calm = enderman(&m, 1.0);
        assert_eq!(calm.len(), 8);
        assert!(calm.iter().take(7).all(|p| p.skin == skins::Skin::one(skins::ENDERMAN)));
        let eyes = find(&calm, ENDERMAN_EYE_BOXES).unwrap();
        assert_eq!(calm[eyes].skin, skins::Skin::one(skins::ENDERMAN_EYES));
        assert!((calm[HEAD].pivot.y - 37.0).abs() < 1e-4, "{}", calm[HEAD].pivot.y);
        assert_eq!(calm[HAT].pivot, calm[HEAD].pivot);
        m.ai = Ai::Chase;
        let angry = enderman(&m, 1.0);
        assert!((angry[HEAD].pivot.y - 42.0).abs() < 1e-4);
        assert!((angry[HAT].pivot.y - 37.0).abs() < 1e-4, "the jaw stays");
        assert_eq!(angry[eyes].pivot, angry[HEAD].pivot);
        m.ai = Ai::Idle;
        m.carried_block = Some(crate::world::block::Block::GRASS);
        let carrying = enderman(&m, 1.0);
        for arm in [3, 4] {
            let reach = carrying[arm].rot * Vec3::NEG_Y;
            assert!(reach.z > 0.4, "arm {arm} reaches forward: {reach}");
        }
        // The body sits 14 pixels higher than a humanoid's.
        assert!((calm[BODY].pivot.y - 38.0).abs() < 1e-4);
    }

    /// The textures are clear where Java's are: the head open below and at
    /// its mouth, the jaw's upper half and top clear, the eyes texture
    /// only its six eye texels.
    #[test]
    fn enderman_textures_are_clear_where_java_s_are() {
        let o = |t, c, f| opaque(t, c, f);
        let head = &E_HEAD[0];
        assert_eq!(o(skins::ENDERMAN, head, Face::Down), 1.0);
        assert_eq!(o(skins::ENDERMAN, head, Face::Up), 0.0);
        assert_eq!(o(skins::ENDERMAN, head, Face::North), 0.75);
        assert_eq!(o(skins::ENDERMAN, head, Face::South), 1.0);
        assert_eq!(o(skins::ENDERMAN, head, Face::West), 0.9375);
        assert_eq!(o(skins::ENDERMAN, head, Face::East), 0.9375);
        let jaw = &E_HAT[0];
        assert_eq!(o(skins::ENDERMAN, jaw, Face::Down), 0.0);
        assert_eq!(o(skins::ENDERMAN, jaw, Face::Up), 1.0);
        assert_eq!(o(skins::ENDERMAN, jaw, Face::North), 20.0 / 64.0);
        assert_eq!(o(skins::ENDERMAN, jaw, Face::South), 0.5);
        assert_eq!(o(skins::ENDERMAN, jaw, Face::West), 23.0 / 64.0);
        assert_eq!(o(skins::ENDERMAN, jaw, Face::East), 23.0 / 64.0);
        for face in [Face::Down, Face::Up, Face::West, Face::North, Face::East, Face::South] {
            assert_eq!(o(skins::ENDERMAN, &E_BODY[0], face), 1.0, "{face:?}");
            assert_eq!(o(skins::ENDERMAN, &E_RIGHT_ARM[0], face), 1.0, "{face:?}");
            for c in [MITE_0, MITE_1, MITE_2, MITE_3] {
                assert_eq!(o(skins::ENDERMITE, &c[0], face), 1.0, "{face:?}");
            }
            let eyes = o(skins::ENDERMAN_EYES, &ENDERMAN_EYE_BOXES[0], face);
            assert_eq!(eyes, if face == Face::North { 6.0 / 64.0 } else { 0.0 }, "{face:?}");
            assert_eq!(o(skins::ENDERMAN_EYES, &E_BODY[0], face), 0.0);
        }
    }

    /// The endermite sways its segments, standing on the ground 4 pixels
    /// tall.
    #[test]
    fn the_endermite_sways_on_the_ground() {
        let a = endermite(1.0);
        let b = endermite(1.3);
        assert_ne!(a[0].pivot, b[0].pivot);
        assert_eq!(a[2].pivot.x, 0.0, "the middle segment doesn't shift");
        for p in a.iter() {
            assert_eq!(p.skin, skins::Skin::one(skins::ENDERMITE));
        }
        assert!((a[1].pivot.y - 4.0).abs() < 1e-4);
    }
}
