//! v1.14 Track 13: the client animation state of the adult axolotl and the
//! frog, checked against Java 26.4.1: `Axolotl.tickAdultAnimations` (four
//! `BinaryAnimator`s of ten ticks, `IN_OUT_SINE`), `Frog.tick`'s and
//! `onSyncedDataUpdated`'s `AnimationState`s, and `GlowSquid.aiStep`'s dark
//! ticks.

use glam::DVec3;

use super::super::{Mob, MobKind};
use super::lerp;

/// `BinaryAnimator`: counts up to ten ticks while it is on and back down
/// while it is off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Animator {
    ticks: u8,
    old: u8,
}

impl Animator {
    const LENGTH: u8 = 10;

    fn tick(&mut self, on: bool) {
        self.old = self.ticks;
        self.ticks = if on { (self.ticks + 1).min(Self::LENGTH) } else { self.ticks.saturating_sub(1) };
    }

    /// `getFactor`, 0 to 1, eased by `EasingType.IN_OUT_SINE`.
    pub fn factor(&self, alpha: f32) -> f32 {
        let x = lerp(alpha, f32::from(self.old), f32::from(self.ticks)) / f32::from(Self::LENGTH);
        0.5 - 0.5 * (std::f32::consts::PI * x).cos()
    }
}

/// The water mobs' part of [`super::Anim`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterAnim {
    /// `Axolotl`: `playingDeadAnimator`, `inWaterAnimator`,
    /// `onGroundAnimator` and `movingAnimator`.
    pub playing_dead: Animator,
    pub in_water: Animator,
    pub on_ground: Animator,
    pub moving: Animator,
    /// The yaw and pitch of the tick before (`yRotO`, `xRotO`).
    turned: (f32, f32),
    /// `Frog`: when its jump, croak, tongue and idle swim started.
    pub jump: Option<u32>,
    pub croak: Option<u32>,
    pub tongue: Option<u32>,
    pub swim_idle: Option<u32>,
}

/// `AnimationState.animateWhen`, and `start` and `stop` as a pose comes and
/// goes.
fn animate_when(state: &mut Option<u32>, on: bool, tick: u32) {
    *state = on.then(|| state.unwrap_or(tick));
}

/// One tick, on the host and on each guest's copy of the mob.
pub(super) fn tick(m: &mut Mob) {
    let (tick, in_water) = (m.tick_count, m.in_water);
    let walking = m.limb_amp > 1e-5;
    match m.kind {
        MobKind::Axolotl => {
            let dead = m.aquatic.as_ref().is_some_and(|a| a.play_dead > 0.0);
            let turned = (m.yaw, m.move_ctl.pitch);
            let on_ground = m.on_ground;
            let w = &mut m.anim.water;
            // `isMoving`: walking, or turning on the spot.
            let moving = walking || turned != w.turned;
            w.turned = turned;
            w.playing_dead.tick(dead);
            w.in_water.tick(!dead && in_water);
            w.on_ground.tick(!dead && !in_water && on_ground);
            w.moving.tick(moving);
        }
        MobKind::Frog => {
            let pose = m.frog.as_ref().map_or(0, |s| s.pose);
            let w = &mut m.anim.water;
            animate_when(&mut w.jump, pose == 4, tick);
            animate_when(&mut w.croak, pose == 3, tick);
            animate_when(&mut w.tongue, matches!(pose, 1 | 2), tick);
            animate_when(&mut w.swim_idle, in_water && !walking, tick);
        }
        MobKind::GlowSquid => {
            if let Some(a) = &mut m.aquatic {
                a.dark = a.dark.saturating_sub(1);
            }
        }
        _ => {}
    }
}

/// A guest's dolphin or axolotl points the way it moves, as the host's
/// `SmoothSwimmingMoveControl` turns it: five degrees a tick, up to 85.
pub(in crate::entity) fn follow_pitch(m: &mut Mob, moved: DVec3) {
    if !matches!(m.kind, MobKind::Dolphin | MobKind::Axolotl) || !m.in_water || moved.length_squared() < 1e-5 {
        return;
    }
    let wanted = -(moved.y.atan2(moved.x.hypot(moved.z)).to_degrees() as f32).clamp(-85.0, 85.0);
    m.move_ctl.pitch += (wanted - m.move_ctl.pitch).clamp(-5.0, 5.0);
}

impl Mob {
    /// `GlowSquidRenderer.getBlockLightLevel`: full light, or none for the
    /// first ninety of the hundred ticks after a hit, coming back over the
    /// last ten. `None` for everything else, which has the light it is in.
    pub(crate) fn own_light(&self) -> Option<f32> {
        let a = self.aquatic.as_ref().filter(|_| self.kind == MobKind::GlowSquid)?;
        Some((1.0 - f32::from(a.dark) / 10.0).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `BinaryAnimator` over its ten ticks, and which of the axolotl's runs.
    #[test]
    fn the_axolotl_eases_from_one_pose_to_the_next() {
        let mut m = Mob::new(MobKind::Axolotl, DVec3::ZERO, 0.0);
        (m.in_water, m.on_ground) = (true, false);
        for _ in 0..5 {
            m.tick_anim(DVec3::ZERO);
        }
        let w = m.anim.water;
        assert!((w.in_water.factor(1.0) - 0.5).abs() < 1e-6, "half way");
        // `IN_OUT_SINE` at 0.4: (1 - cos(0.4 pi)) / 2.
        assert!((w.in_water.factor(0.0) - 0.345_491_5).abs() < 1e-5);
        assert_eq!((w.on_ground.factor(1.0), w.playing_dead.factor(1.0)), (0.0, 0.0));
        assert_eq!(w.moving.factor(1.0), 0.0, "still");
        m.aquatic.as_mut().unwrap().play_dead = 5.0;
        m.yaw += 0.1;
        for _ in 0..12 {
            m.tick_anim(DVec3::ZERO);
        }
        let w = m.anim.water;
        assert_eq!((w.playing_dead.factor(1.0), w.in_water.factor(1.0)), (1.0, 0.0), "dead comes before wet");
        assert_eq!(w.moving.factor(1.0), 0.0, "one turn is one tick of moving");
    }

    /// `Frog`: each state starts with its pose and stops with it.
    #[test]
    fn frog_states_start_and_stop_with_the_pose() {
        let mut m = Mob::new(MobKind::Frog, DVec3::ZERO, 0.0);
        m.tick_count = 40;
        m.frog.as_mut().unwrap().pose = 3;
        m.tick_anim(DVec3::ZERO);
        m.tick_count += 1;
        m.tick_anim(DVec3::ZERO);
        assert_eq!((m.anim.water.croak, m.anim.water.jump), (Some(40), None));
        for (pose, tongue) in [(1, Some(41)), (2, Some(41)), (4, None)] {
            m.frog.as_mut().unwrap().pose = pose;
            m.tick_anim(DVec3::ZERO);
            assert_eq!((m.anim.water.tongue, m.anim.water.croak), (tongue, None), "pose {pose}");
        }
        assert!(m.anim.water.jump.is_some());
        m.in_water = true;
        m.tick_anim(DVec3::ZERO);
        assert!(m.anim.water.swim_idle.is_some());
        m.limb_amp = 0.5;
        m.tick_anim(DVec3::ZERO);
        assert_eq!(m.anim.water.swim_idle, None);
    }

    /// A guest's dolphin noses down as it dives and up as it climbs.
    #[test]
    fn a_guest_s_dolphin_pitches_the_way_it_swims() {
        let mut m = Mob::new(MobKind::Dolphin, DVec3::ZERO, 0.0);
        m.in_water = true;
        for _ in 0..20 {
            follow_pitch(&mut m, DVec3::new(0.2, -0.2, 0.0));
        }
        assert!((m.move_ctl.pitch - 45.0).abs() < 1e-3, "{}", m.move_ctl.pitch);
        follow_pitch(&mut m, DVec3::new(0.0, 0.4, 0.0));
        assert!((m.move_ctl.pitch - 40.0).abs() < 1e-3);
        follow_pitch(&mut m, DVec3::ZERO);
        assert!((m.move_ctl.pitch - 40.0).abs() < 1e-3, "still: as it was");
    }

    /// `GlowSquidRenderer.getBlockLightLevel` after `hurtServer`.
    #[test]
    fn a_hurt_glow_squid_goes_dark_for_a_while() {
        let mut m = Mob::new(MobKind::GlowSquid, DVec3::ZERO, 0.0);
        assert_eq!(m.own_light(), Some(1.0));
        let mut rng = crate::entity::Rng::new(1);
        m.damage_from(1.0, crate::simulation::damage::Cause::DRY_OUT, &mut rng);
        assert_eq!(m.own_light(), Some(0.0));
        for _ in 0..95 {
            m.tick_anim(DVec3::ZERO);
        }
        assert_eq!(m.own_light(), Some(0.5));
        for _ in 0..5 {
            m.tick_anim(DVec3::ZERO);
        }
        assert_eq!(m.own_light(), Some(1.0));
        assert_eq!(Mob::new(MobKind::Squid, DVec3::ZERO, 0.0).own_light(), None);
    }
}
