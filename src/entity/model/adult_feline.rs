//! v1.0 second gap round R11f: the adult cat and ocelot on Java 26.3's own
//! part tree (`AdultFelineModel.createBodyMesh`, which `AdultCatModel` draws
//! through `CAT_TRANSFORMER`'s 0.8 scale and `AdultOcelotModel` as it is),
//! posed by `AdultFelineModel.setupAnim` and, for cats,
//! `CatRenderer.setupRotations`. The boxes, their nets and the coats
//! painted on them are `mob_skins::feline`'s (v1.14 Track 12).

use super::mob_skins::feline as art;
use super::rig::Rig;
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

/// `MeshTransformer.scaling(0.8)`: the cat's model scaled about a point
/// 24.016 pixels above its feet, then moved down by the difference.
const CAT_SCALE: f32 = 0.8;

/// `AdultFelineModel.setupAnim` (`ageScale` 1) for an adult cat or ocelot,
/// and for a cat `CatRenderer.setupRotations`' lying down.
pub(super) fn pose(m: &Mob, alpha: f32) -> Parts {
    let cat = m.kind == MobKind::Cat;
    let mut r = Rig::new(art::ADULT);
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
    p.skin_all(art::skin(m, false));
    lie_roll(m, lie, &mut p);
    p
}

/// `CatRenderer.setupRotations` (adults and kittens): shifted 0.4, 0.15
/// and 0.1 blocks by the lie amount and rolled onto its left side; on a
/// sleeping player, 0.15 further along the roll's own x
/// (`isLyingOnTopOfSleepingPlayer`). Java's axes there have x to the mob's
/// right and z behind it, so both change sign here, and the turn about z
/// with them.
pub(super) fn lie_roll(m: &Mob, lie: f32, p: &mut Parts) {
    if lie <= 0.0 {
        return;
    }
    if m.feline().is_some_and(|f| f.on_sleeper) {
        p.transform(Vec3::NEG_X * 0.15 * 16.0 * lie, Quat::IDENTITY);
    }
    p.turn_about(Vec3::ZERO, Quat::from_rotation_z(-lie * FRAC_PI_2));
    p.transform(Vec3::new(-0.4, 0.15, -0.1) * 16.0 * lie, Quat::IDENTITY);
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
        use super::skins::{Skin, land_air as la};
        assert!(pose(&cat, 0.0).iter().all(|p| p.skin == Skin::one(la::CAT)));
        cat.animal.as_mut().unwrap().owner = Some(crate::entity::PlayerId::HOST);
        let collared = Skin::layers(&[Some(la::CAT), Some(la::CAT_COLLAR)]);
        assert!(pose(&cat, 0.0).iter().all(|p| p.skin == collared), "the collar over the coat");
        assert!(pose(&ocelot, 0.0).iter().all(|p| p.skin == Skin::one(la::OCELOT)));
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
