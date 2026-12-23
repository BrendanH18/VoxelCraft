//! Java's `SpearAnimations`: how a spear moves in the hand while it is
//! charged (`KineticWeapon`) and while it jabs (the `STAB` swing), in first
//! and third person. The matrices here are for a right arm; a left one is
//! their mirror, which the caller makes.
//!
//! v1.14 Track 7: the first-person poses and the third-person item's own
//! movement. The arm's part (`thirdPersonHandUse`) came with v1.0.

use std::f32::consts::PI;

use glam::{Mat4, Vec3};

use crate::weapons::spear::Kinetic;

/// `KineticWeapon.forwardMovement` as `Item$Properties.spear` passes it.
const FORWARD: f32 = 0.38;

/// `SpearAnimations.progress`.
fn progress(time: f32, start: f32, end: f32) -> f32 {
    if end == start { if time >= end { 1.0 } else { 0.0 } } else { ((time - start) / (end - start)).clamp(0.0, 1.0) }
}

/// `util.Ease`'s curves.
mod ease {
    use std::f32::consts::PI;

    pub fn in_quad(x: f32) -> f32 {
        x * x
    }

    pub fn out_cubic(x: f32) -> f32 {
        1.0 - (1.0 - x).powi(3)
    }

    pub fn out_quart(x: f32) -> f32 {
        1.0 - (1.0 - x).powi(4)
    }

    pub fn in_out_sine(x: f32) -> f32 {
        -((PI * x).cos() - 1.0) / 2.0
    }

    pub fn out_circ(x: f32) -> f32 {
        (1.0 - (x - 1.0) * (x - 1.0)).sqrt()
    }

    pub fn in_circ(x: f32) -> f32 {
        -(1.0 - x * x).sqrt() + 1.0
    }

    pub fn out_back(x: f32) -> f32 {
        let d = x - 1.0;
        1.0 + 2.70158 * d * d * d + 1.70158 * d * d
    }

    pub fn in_out_back(x: f32) -> f32 {
        if x < 0.5 {
            4.0 * x * x * (7.189_819 * x - 2.594_909_4) / 2.0
        } else {
            let d = 2.0 * x - 2.0;
            (d * d * (3.594_909_4 * d + 2.594_909_4) + 2.0) / 2.0
        }
    }

    pub fn in_out_expo(x: f32) -> f32 {
        if x == 0.0 || x == 1.0 {
            x
        } else if x < 0.5 {
            2f32.powf(20.0 * x - 10.0) / 2.0
        } else {
            (2.0 - 2f32.powf(-20.0 * x + 10.0)) / 2.0
        }
    }

    pub fn in_out_elastic(x: f32) -> f32 {
        if x == 0.0 || x == 1.0 {
            return x;
        }
        let x = f64::from(x);
        let sin = ((20.0 * x - 11.125) * std::f64::consts::PI * 4.0 / 9.0).sin();
        if x < 0.5 {
            (-(2f64.powf(20.0 * x - 10.0) * sin) / 2.0) as f32
        } else {
            (2f64.powf(-20.0 * x + 10.0) * sin / 2.0 + 1.0) as f32
        }
    }
}

/// `SpearAnimations.UseParams`: how far a spear held `time` ticks has come
/// through raising, swaying, lowering and coming back up.
#[derive(Clone, Copy, Debug)]
pub struct UseParams {
    pub raise: f32,
    pub raise_start: f32,
    pub raise_middle: f32,
    pub raise_end: f32,
    pub sway: f32,
    pub lower: f32,
    pub back: f32,
    pub intensity: f32,
    pub slow: f32,
    pub fast: f32,
}

impl UseParams {
    pub fn new(k: Kinetic, time: f32) -> Self {
        let raising = k.delay_ticks as f32;
        let swayed = (k.dismount.max_ticks + k.delay_ticks) as f32;
        let lowered = (k.knockback.max_ticks + k.delay_ticks) as f32;
        let raised_back = (k.damage.max_ticks + k.delay_ticks) as f32;
        let raise = progress(time, 0.0, raising);
        let sway = progress(time, swayed - 20.0, swayed);
        let back = progress(time, raised_back - 5.0, raised_back);
        let intensity = 2.0 * ease::out_circ(sway) - 2.0 * ease::in_circ(back);
        let sin = |a: f32| crate::knockback::mth_sin(f64::from(a * (PI / 180.0)));
        Self {
            raise,
            raise_start: progress(raise, 0.0, 0.5),
            raise_middle: progress(raise, 0.5, 0.8),
            raise_end: progress(raise, 0.8, 1.0),
            sway,
            lower: ease::out_cubic(ease::in_out_elastic(progress(time - 20.0, lowered - 40.0, lowered))),
            back,
            intensity,
            slow: sin(time * 19.0) * intensity,
            fast: sin(time * 30.0) * intensity,
        }
    }
}

/// `hitFeedbackAmount`: the jolt `ticks` after a charged spear hit.
fn hit_feedback(ticks: Option<f32>) -> f32 {
    ticks.map_or(0.0, |t| 0.4 * (ease::out_quart(progress(t, 1.0, 3.0)) - ease::in_out_sine(progress(t, 3.0, 10.0))))
}

fn translate(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// `PoseStack.rotateAround`.
fn around(turn: Mat4, x: f32, y: f32, z: f32) -> Mat4 {
    translate(x, y, z) * turn * translate(-x, -y, -z)
}

fn rot_x(degrees: f32) -> Mat4 {
    Mat4::from_rotation_x(degrees.to_radians())
}

fn rot_y(degrees: f32) -> Mat4 {
    Mat4::from_rotation_y(degrees.to_radians())
}

/// `firstPersonUse`: a spear charged for `held` ticks, `since_hit` ticks
/// after it last hit something.
pub fn first_person_use(k: Kinetic, held: f32, since_hit: Option<f32>) -> Mat4 {
    let p = UseParams::new(k, held);
    translate(
        p.raise * 0.15 + p.raise_end * -0.05 + p.sway * -0.1 + p.slow * 0.005,
        p.raise * -0.075 + p.raise_middle * 0.075 + p.fast * 0.01,
        p.raise_start * 0.05 + p.raise_end * -0.05 + p.slow * 0.005,
    ) * around(
        rot_x(-65.0 * ease::in_out_back(p.raise) - 35.0 * p.lower + 100.0 * p.back - 0.5 * p.fast),
        0.0,
        0.1,
        0.0,
    ) * around(rot_y(-(-90.0 * progress(p.raise, 0.5, 0.55) + 90.0 * p.sway + 2.0 * p.slow)), 0.15, 0.0, 0.0)
        * translate(0.0, -hit_feedback(since_hit), 0.0)
}

/// `firstPersonAttack`: a jab `attack` (0 to 1) of the way through.
pub fn first_person_attack(attack: f32) -> Mat4 {
    let start = ease::in_out_sine(progress(attack, 0.0, 0.05));
    let middle = ease::out_back(progress(attack, 0.05, 0.2));
    let end = ease::in_out_expo(progress(attack, 0.4, 1.0));
    translate(0.1 * (start - middle), -0.075 * (start - end), 0.65 * (start - middle))
        * rot_x(-70.0 * (start - end))
        * translate(0.0, 0.0, -0.25 * (end - middle))
}

/// `thirdPersonUseItem`: the charged spear in the hand of the model.
pub fn third_person_use(k: Kinetic, held: f32, swing: f32, since_hit: Option<f32>) -> Mat4 {
    if held == 0.0 {
        return Mat4::IDENTITY;
    }
    let attack = ease::in_quad(progress(swing, 0.05, 0.2));
    let retract = ease::in_out_expo(progress(swing, 0.4, 1.0));
    let p = UseParams::new(k, held);
    let raised = 1.0 - ease::out_back(1.0 - p.raise);
    let jolt = hit_feedback(since_hit);
    translate(0.0, -jolt * 0.4, -FORWARD * (raised - p.back) + jolt)
        * around(rot_x(-(70.0 * (p.raise - p.back) - 40.0 * (attack - retract))), 0.0, -0.03125, 0.125)
        * around(rot_y(90.0 * (p.raise - p.sway + 3.0 * retract + attack)), 0.0, 0.0, 0.125)
}

/// `thirdPersonAttackItem`: the jabbing spear in the hand of the model.
pub fn third_person_attack(swing: f32) -> Mat4 {
    if swing <= 0.0 {
        return Mat4::IDENTITY;
    }
    let attack = ease::in_quad(progress(swing, 0.05, 0.2));
    let retract = ease::in_out_expo(progress(swing, 0.4, 1.0));
    around(rot_x(-70.0 * (attack - retract)), 0.0, -0.125, 0.125) * translate(0.0, FORWARD * (attack - retract), 0.0)
}

/// `thirdPersonAttackHand`: what a jab adds to the arm's pitch, in radians.
pub fn third_person_attack_arm(swing: f32) -> f32 {
    let prepare = ease::in_out_sine(progress(swing, 0.0, 0.05));
    let attack = ease::in_quad(progress(swing, 0.05, 0.2));
    let retract = ease::in_out_expo(progress(swing, 0.4, 1.0));
    (90.0 * prepare - 120.0 * attack + 30.0 * retract).to_radians()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Tier;

    /// `SpearAnimations` at the ends of a jab: it starts and finishes at
    /// rest, and in between the spear goes ahead of the hand.
    #[test]
    fn a_jab_goes_out_and_comes_back() {
        for t in [0.0, 1.0] {
            assert!(first_person_attack(t).abs_diff_eq(Mat4::IDENTITY, 1e-5), "{t}");
            assert!(third_person_attack(t).abs_diff_eq(Mat4::IDENTITY, 1e-5), "{t}");
            assert!(third_person_attack_arm(t).abs() < 1e-5);
        }
        // At 0.2 of the way the spear points ahead, turned 70 degrees down.
        let m = first_person_attack(0.2);
        let at = m.transform_point3(Vec3::ZERO);
        assert!((at - Vec3::new(0.0, -0.075, 0.0) - rot_x(-70.0).transform_vector3(Vec3::Z * 0.25)).length() < 1e-4);
    }

    /// A diamond spear's `KineticWeapon`: 10 ticks to raise, turned across
    /// at half way, held level (65 degrees down) once raised.
    #[test]
    fn a_charged_spear_is_lowered_to_point_ahead() {
        let k = crate::weapons::spear::kinetic(Tier::Diamond);
        assert!(first_person_use(k, 0.0, None).abs_diff_eq(Mat4::IDENTITY, 1e-5));
        let raised = first_person_use(k, 10.0, None);
        let up = raised.transform_vector3(Vec3::Y);
        assert!((up.y - 65f32.to_radians().cos()).abs() < 1e-4 && up.z < -0.9, "{up}");
        // A hit pulls it back along its length and lets it go again.
        let jolt = |t| (first_person_use(k, 10.0, Some(t)).w_axis - raised.w_axis).truncate().length();
        assert!((jolt(3.0) - 0.4).abs() < 1e-4 && jolt(0.0) < 1e-6 && jolt(10.0) < 1e-4);
        assert!(third_person_use(k, 0.0, 0.0, None).abs_diff_eq(Mat4::IDENTITY, 1e-6));
        assert!(!third_person_use(k, 10.0, 0.0, None).abs_diff_eq(Mat4::IDENTITY, 1e-2));
    }
}
