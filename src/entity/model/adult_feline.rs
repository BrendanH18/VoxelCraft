//! v1.0 second gap round R11f: the adult cat and ocelot on Java 26.3's own
//! part tree (`AdultFelineModel.createBodyMesh`, which `AdultCatModel` draws
//! through `CAT_TRANSFORMER`'s 0.8 scale and `AdultOcelotModel` as it is),
//! posed by `AdultFelineModel.setupAnim` and, for cats,
//! `CatRenderer.setupRotations`. Each is a [`Rig`]: Java's pivots,
//! rotations and box proportions, with this game's own colours and details
//! (eyes, noses, stripes, spots and the collar band) in the palettes the
//! adults had. No Mojang geometry file, texture or UV is used.

use super::rig::{Bone, ROOT, Rig, bone, face, jbox, jboxg};
use super::*;
use crate::entity::mob_anim::lerp;

pub const HEAD: usize = 0;
pub const BODY: usize = 1;
pub const TAIL1: usize = 2;
pub const TAIL2: usize = 3;
pub const LEFT_HIND_LEG: usize = 4;
pub const RIGHT_HIND_LEG: usize = 5;
pub const LEFT_FRONT_LEG: usize = 6;
pub const RIGHT_FRONT_LEG: usize = 7;
pub const COLLAR: usize = 8;

/// `MeshTransformer.scaling(0.8)`: the cat's model scaled about a point
/// 24.016 pixels above its feet, then moved down by the difference.
const CAT_SCALE: f32 = 0.8;

/// One feline's bones from its palette: the body, the legs and tail, the
/// head, the ears and tail tip, the muzzle, the eyes and nose, and the
/// head's and body's markings.
macro_rules! feline {
    (
        $bones:ident, $body:expr, $limbs:expr, $head:expr, $dark:expr, $muzzle:expr, $eye:expr, $nose:expr,
        [$($head_mark:expr),* $(,)?], [$($body_mark:expr),* $(,)?]
    ) => {
        static $bones: &[Bone] = &{
            const LIMBS: Rgb = $limbs;
            const HIND: &[Cuboid] = &[jbox([-1.0, 0.0, 1.0], [2.0, 6.0, 2.0], LIMBS, 16)];
            const FRONT: &[Cuboid] = &[jbox([-1.0, 0.0, 0.0], [2.0, 10.0, 2.0], LIMBS, 16)];
            [
                bone(
                    &[
                        jbox([-2.5, -2.0, -3.0], [5.0, 4.0, 5.0], $head, 15),
                        jbox([-1.5, -0.001, -4.0], [3.0, 2.0, 2.0], $muzzle, 10),
                        jbox([-2.0, -3.0, 0.0], [1.0, 1.0, 2.0], $dark, 12),
                        jbox([1.0, -3.0, 0.0], [1.0, 1.0, 2.0], $dark, 12),
                        // This game's eyes with slit pupils, and the nose.
                        face([-2.1, -0.8], [-1.3, -0.3], -3.0, 0.1, $eye),
                        face([0.8, 2.1], [-1.3, -0.3], -3.0, 0.1, $eye),
                        face([-1.6, -1.3], [-1.3, -0.3], -3.1, 0.05, [20, 22, 16]),
                        face([1.3, 1.6], [-1.3, -0.3], -3.1, 0.05, [20, 22, 16]),
                        face([-0.5, 0.5], [0.0, 0.6], -4.0, 0.05, $nose),
                        $($head_mark),*
                    ],
                    ROOT,
                    [0.0, 15.0, -9.0],
                    [0.0; 3],
                ),
                bone(
                    &[jbox([-2.0, 3.0, -8.0], [4.0, 16.0, 6.0], $body, 15), $($body_mark),*],
                    ROOT,
                    [0.0, 12.0, -10.0],
                    [FRAC_PI_2, 0.0, 0.0],
                ),
                bone(&[jbox([-0.5, 0.0, 0.0], [1.0, 8.0, 1.0], LIMBS, 18)], ROOT, [0.0, 15.0, 8.0], [0.9, 0.0, 0.0]),
                bone(
                    &[
                        jboxg([-0.5, 0.0, 0.0], [1.0, 8.0, 1.0], -0.02, LIMBS, 18),
                        jbox([-0.55, 6.5, -0.05], [1.1, 1.5, 1.1], $dark, 4),
                    ],
                    ROOT,
                    [0.0, 20.0, 14.0],
                    [0.0; 3],
                ),
                bone(HIND, ROOT, [1.1, 18.0, 5.0], [0.0; 3]),
                bone(HIND, ROOT, [-1.1, 18.0, 5.0], [0.0; 3]),
                bone(FRONT, ROOT, [1.2, 14.1, -5.0], [0.0; 3]),
                bone(FRONT, ROOT, [-1.2, 14.1, -5.0], [0.0; 3]),
                // `CatCollarLayer`'s collar, as this game's band round the
                // neck end of the body.
                bone(
                    &[jboxg([-2.0, 3.0, -8.0], [4.0, 1.5, 6.0], 0.2, super::animals::COLLAR, 0)],
                    BODY as u8,
                    [0.0; 3],
                    [0.0; 3],
                ),
            ]
        };
    };
}

// The cat's colours are the ones `passive::colour` repaints by variant, as
// on the model it had: the body 30, the head, legs and tail 27, the ears
// and tail tip 24.
feline!(
    CAT,
    [30, 29, 31],
    [27, 27, 29],
    [27, 27, 29],
    [24, 24, 26],
    [150, 140, 130],
    [167, 186, 62],
    [214, 140, 150],
    [
        // Forehead stripes.
        jbox([-1.5, -2.05, -2.5], [0.7, 0.05, 2.5], [20, 20, 22], 0),
        jbox([0.8, -2.05, -2.5], [0.7, 0.05, 2.5], [20, 20, 22], 0),
    ],
    []
);
feline!(
    OCELOT,
    [184, 139, 65],
    [184, 139, 65],
    [195, 151, 77],
    [61, 43, 30],
    [228, 213, 175],
    [101, 157, 65],
    [91, 56, 46],
    [],
    [
        // The pale belly and this game's dark spots along the flanks and back.
        jbox([-1.5, 4.0, -8.1], [3.0, 13.0, 0.1], [224, 204, 153], 12),
        jbox([2.0, 5.0, -5.5], [0.1, 1.4, 1.3], [53, 40, 29], 3),
        jbox([2.0, 9.0, -4.0], [0.1, 1.2, 1.2], [53, 40, 29], 3),
        jbox([2.0, 13.0, -6.0], [0.1, 1.4, 1.4], [53, 40, 29], 3),
        jbox([2.0, 16.0, -4.5], [0.1, 1.2, 1.3], [53, 40, 29], 3),
        jbox([-2.1, 6.5, -4.0], [0.1, 1.3, 1.2], [53, 40, 29], 3),
        jbox([-2.1, 10.5, -6.0], [0.1, 1.4, 1.4], [53, 40, 29], 3),
        jbox([-2.1, 14.0, -4.0], [0.1, 1.3, 1.3], [53, 40, 29], 3),
        jbox([-0.8, 7.0, -2.1], [1.3, 1.2, 0.1], [53, 40, 29], 3),
        jbox([-0.5, 12.5, -2.1], [1.3, 1.2, 0.1], [53, 40, 29], 3),
    ]
);

/// `AdultFelineModel.setupAnim` (`ageScale` 1) for an adult cat or ocelot,
/// and for a cat `CatRenderer.setupRotations`' lying down.
pub(super) fn pose(m: &Mob, alpha: f32) -> Parts {
    let cat = m.kind == MobKind::Cat;
    let mut r = Rig::new(if cat { CAT } else { OCELOT });
    if cat {
        // `CAT_TRANSFORMER`.
        r.scale[super::rig::MODEL_ROOT] = [CAT_SCALE; 3];
        r.at[super::rig::MODEL_ROOT][1] = 24.016 * (1.0 - CAT_SCALE);
    }
    let (crouching, sprinting) = match m.ocelot.as_ref() {
        Some(s) => (s.crouching, s.sprinting),
        None => m.feline_pose(),
    };
    let sitting = cat && m.animal.as_ref().is_some_and(|a| a.sit_pose);
    r.shown[COLLAR] = cat && m.animal.as_ref().is_some_and(|a| a.owner.is_some());
    if crouching {
        r.at[BODY][1] += 1.0;
        r.at[HEAD][1] += 2.0;
        r.at[TAIL1][1] += 1.0;
        r.at[TAIL2][1] += -4.0;
        r.at[TAIL2][2] += 2.0;
        r.x_rot(TAIL1, FRAC_PI_2);
        r.x_rot(TAIL2, FRAC_PI_2);
    } else if sprinting {
        r.at[TAIL2][1] = r.at[TAIL1][1];
        r.at[TAIL2][2] += 2.0;
        r.x_rot(TAIL1, FRAC_PI_2);
        r.x_rot(TAIL2, FRAC_PI_2);
    }
    r.look(HEAD, m);
    let (pos, speed) = (m.limb_phase, m.limb_amp);
    let a = pos * motion::WALK_FREQ;
    if !sitting {
        r.x_rot(BODY, FRAC_PI_2);
        let leg = |offset: f32| (a + offset).cos() * speed;
        if sprinting {
            r.x_rot(LEFT_HIND_LEG, leg(0.0));
            r.x_rot(RIGHT_HIND_LEG, leg(0.3));
            r.x_rot(LEFT_FRONT_LEG, leg(PI + 0.3));
            r.x_rot(RIGHT_FRONT_LEG, leg(PI));
            r.x_rot(TAIL2, 1.727_876_1 + PI / 10.0 * pos.cos() * speed);
        } else {
            r.x_rot(LEFT_HIND_LEG, leg(0.0));
            r.x_rot(RIGHT_HIND_LEG, leg(PI));
            r.x_rot(LEFT_FRONT_LEG, leg(PI));
            r.x_rot(RIGHT_FRONT_LEG, leg(0.0));
            let swing = if crouching { 0.471_238_94 } else { PI / 4.0 };
            r.x_rot(TAIL2, 1.727_876_1 + swing * pos.cos() * speed);
        }
    } else {
        r.x_rot(BODY, PI / 4.0);
        r.at[BODY][1] += -4.0;
        r.at[BODY][2] += 5.0;
        r.at[HEAD][1] += -3.3;
        r.at[HEAD][2] += 1.0;
        r.at[TAIL1][1] += 8.0;
        r.at[TAIL1][2] += -2.0;
        r.at[TAIL2][1] += 2.0;
        r.at[TAIL2][2] += -0.8;
        r.x_rot(TAIL1, 1.727_876_1);
        r.x_rot(TAIL2, 2.670_354);
        for leg in [LEFT_FRONT_LEG, RIGHT_FRONT_LEG] {
            r.x_rot(leg, -PI / 20.0);
            r.at[leg][1] += 2.0;
            r.at[leg][2] -= 2.0;
        }
        for leg in [LEFT_HIND_LEG, RIGHT_HIND_LEG] {
            r.x_rot(leg, -FRAC_PI_2);
            r.at[leg][1] += 3.0;
            r.at[leg][2] -= 4.0;
        }
    }
    let an = &m.anim;
    let lie = if cat { lerp(alpha, an.o_lie, an.lie) } else { 0.0 };
    if lie > 0.0 {
        let lie_tail = lerp(alpha, an.o_lie_tail, an.lie_tail);
        r.rot[HEAD][2] = rot_lerp(r.rot[HEAD][2], -1.270_796_3, lie);
        r.rot[HEAD][1] = rot_lerp(r.rot[HEAD][1], 1.270_796_3, lie);
        r.x_rot(LEFT_FRONT_LEG, -1.270_796_3);
        r.x_rot(RIGHT_FRONT_LEG, -0.470_796_35);
        r.z_rot(RIGHT_FRONT_LEG, -0.2);
        r.at[RIGHT_FRONT_LEG][0] += 1.0;
        r.x_rot(LEFT_HIND_LEG, -0.4);
        r.x_rot(RIGHT_HIND_LEG, 0.5);
        r.z_rot(RIGHT_HIND_LEG, -0.5);
        r.at[RIGHT_HIND_LEG][0] += 0.8;
        r.at[RIGHT_HIND_LEG][1] += 2.0;
        r.rot[TAIL1][0] = rot_lerp(r.rot[TAIL1][0], 0.8, lie_tail);
        r.rot[TAIL2][0] = rot_lerp(r.rot[TAIL2][0], -0.4, lie_tail);
    }
    if cat {
        let relax = lerp(alpha, an.o_relax, an.relax);
        if relax > 0.0 {
            r.rot[HEAD][0] = rot_lerp(r.rot[HEAD][0], -0.581_776_44, relax);
        }
    }
    let mut p = r.parts();
    lie_roll(m, lie, &mut p);
    p
}

/// `CatRenderer.setupRotations` (adults and kittens): shifted 0.4, 0.15
/// and 0.1 blocks by the lie amount and rolled onto its side; on a
/// sleeping player, 0.15 further along the roll's own x
/// (`isLyingOnTopOfSleepingPlayer`).
pub(super) fn lie_roll(m: &Mob, lie: f32, p: &mut Parts) {
    if lie <= 0.0 {
        return;
    }
    if m.feline().is_some_and(|f| f.on_sleeper) {
        p.transform(Vec3::X * 0.15 * 16.0 * lie, Quat::IDENTITY);
    }
    p.turn_about(Vec3::ZERO, Quat::from_rotation_z(lie * FRAC_PI_2));
    p.transform(Vec3::new(0.4, 0.15, 0.1) * 16.0 * lie, Quat::IDENTITY);
}

/// `Mth.rotLerp` of these radians: a plain lerp for turns this small.
fn rot_lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lowest and highest points of the posed model, in pixels.
    fn extent(p: &Parts) -> (f32, f32) {
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for part in p.iter() {
            for c in part.boxes {
                for corner in 0..8 {
                    let v = Vec3::new(
                        if corner & 1 == 0 { c.min[0] } else { c.max[0] },
                        if corner & 2 == 0 { c.min[1] } else { c.max[1] },
                        if corner & 4 == 0 { c.min[2] } else { c.max[2] },
                    );
                    let y = (part.pivot + part.rot * (part.stretch * v)).y;
                    lo = lo.min(y);
                    hi = hi.max(y);
                }
            }
        }
        (lo, hi)
    }

    /// Standing, both stand on their feet (Java's front legs reach 0.1
    /// pixel below); the cat is `CAT_TRANSFORMER`'s 0.8 of the ocelot,
    /// which keeps its feet on the ground. A tame cat wears the collar.
    #[test]
    fn adult_felines_stand_on_javas_part_tree_and_the_cat_is_four_fifths() {
        let ocelot = Mob::new(MobKind::Ocelot, DVec3::ZERO, 0.0);
        let mut cat = Mob::new(MobKind::Cat, DVec3::ZERO, 0.0);
        let (o_lo, o_hi) = extent(&pose(&ocelot, 0.0));
        let (c_lo, c_hi) = extent(&pose(&cat, 0.0));
        assert!((-0.2..=0.01).contains(&o_lo) && (-0.2..=0.01).contains(&c_lo), "{o_lo} {c_lo}");
        assert!(((c_hi - c_lo) / (o_hi - o_lo) - 0.8).abs() < 0.01, "{c_hi} {o_hi}");
        assert_eq!(pose(&cat, 0.0).len(), 8);
        cat.animal.as_mut().unwrap().owner = Some(crate::entity::PlayerId::HOST);
        assert_eq!(pose(&cat, 0.0).len(), 9, "the collar");
    }

    /// `CatRenderer.setupRotations`: lying on a sleeping player moves the
    /// rolled cat 0.15 blocks along its own x, which the roll turns up.
    #[test]
    fn a_cat_lying_on_a_sleeping_player_lies_higher() {
        let mut cat = Mob::new(MobKind::Cat, DVec3::ZERO, 0.0);
        cat.pose_cat_for_capture(true);
        let beside = pose(&cat, 1.0);
        cat.feline_mut().on_sleeper = true;
        let on_top = pose(&cat, 1.0);
        for (a, b) in beside.iter().zip(on_top.iter()) {
            let d = b.pivot - a.pivot;
            assert!((d - Vec3::new(0.0, 2.4, 0.0)).length() < 1e-3, "{d}");
        }
    }
}
