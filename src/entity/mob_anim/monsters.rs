//! v1.14 Track 11: the client-side state of the monsters' and bosses'
//! models, as Java 26.4.1's client keeps it: `AbstractCubeMob`'s squash and
//! stretch, the `AnimationState`s of `Breeze`, `Creaking` and `Warden`, the
//! creaking's flickering eyes and the last tick's values of the warden's
//! tendrils and heart. A guest works all of it out from the poses and
//! counters its host sends, as Java's client does. Not saved.

use super::{Mob, MobKind, roll};
use crate::entity::breeze::Pose;

/// Which animation each of [`Monster::started`]'s ticks belongs to.
pub mod state {
    pub const BREEZE_SHOOT: usize = 0;
    pub const BREEZE_SLIDE: usize = 1;
    pub const BREEZE_SLIDE_BACK: usize = 2;
    pub const BREEZE_INHALE: usize = 3;
    pub const BREEZE_JUMP: usize = 4;

    pub const CREAKING_ATTACK: usize = 0;
    pub const CREAKING_INVULNERABLE: usize = 1;
    pub const CREAKING_DEATH: usize = 2;

    pub const WARDEN_ATTACK: usize = 0;
    pub const WARDEN_SONIC_BOOM: usize = 1;
    pub const WARDEN_DIG: usize = 2;
    pub const WARDEN_EMERGE: usize = 3;
    pub const WARDEN_ROAR: usize = 4;
    pub const WARDEN_SNIFF: usize = 5;
}
use state::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Monster {
    /// `AbstractCubeMob.squish`, `oSquish` and `targetSquish`: below 0 the
    /// cube is flattened, above it stretched.
    pub squish: f32,
    pub o_squish: f32,
    target_squish: f32,
    /// The tick each `AnimationState` started at ([`state`]).
    pub started: [Option<u32>; 6],
    /// The pose and attack countdown seen last tick.
    pose: u8,
    attack: f32,
    /// `Creaking.eyesGlowing`, which flickers while it tears apart, the
    /// tick of its death the next flicker is due after, and that death's
    /// count.
    pub eyes_glowing: bool,
    next_flicker: u8,
    dying: u8,
    /// Whether the warden was in its sonic boom last tick.
    booming: bool,
    /// `Warden.tendrilAnimationO` and `heartAnimationO` with this tick's
    /// values (0 to 10).
    pub tendril: [u8; 2],
    pub heart: [u8; 2],
    /// A capture scene's turn from the camera, degrees (`--still-mobs`).
    pub held_turn: f32,
}

impl Monster {
    /// `AnimationState.animateWhen`.
    fn animate_when(&mut self, i: usize, on: bool, tick: u32) {
        if on {
            self.started[i].get_or_insert(tick);
        } else {
            self.started[i] = None;
        }
    }

    /// `AbstractCubeMob.tick`: half way to the target each tick, the target
    /// -0.5 on landing and 1 on leaving the ground, then fading
    /// (`decreaseSquish`, `MagmaCube`'s slower).
    fn squash(&mut self, on_ground: bool, was_on_ground: bool, fade: f32) {
        self.o_squish = self.squish;
        self.squish += (self.target_squish - self.squish) * 0.5;
        if on_ground && !was_on_ground {
            self.target_squish = -0.5;
        } else if !on_ground && was_on_ground {
            self.target_squish = 1.0;
        }
        self.target_squish *= fade;
    }
}

impl Mob {
    /// One tick of [`Monster`], before `Anim` takes note of the ground.
    pub(super) fn tick_monster_anim(&mut self) {
        let tick = self.tick_count;
        let was_on_ground = self.anim.was_on_ground;
        let a = &mut self.anim.monster;
        match self.kind {
            MobKind::Slime | MobKind::SulfurCube => a.squash(self.on_ground, was_on_ground, 0.6),
            MobKind::MagmaCube => a.squash(self.on_ground, was_on_ground, 0.9),
            MobKind::Breeze => {
                // `Breeze.onSyncedDataUpdated` and `tick`.
                let pose = self.breeze.as_ref().map_or(Pose::Standing, |s| s.pose);
                if pose.index() != a.pose {
                    a.pose = pose.index();
                    for i in [BREEZE_SHOOT, BREEZE_INHALE, BREEZE_JUMP] {
                        a.started[i] = None;
                    }
                    self.anim.idle_start = None;
                }
                let start = match pose {
                    Pose::Standing => None,
                    Pose::Shooting => Some(BREEZE_SHOOT),
                    Pose::Inhaling => Some(BREEZE_INHALE),
                    Pose::Sliding => Some(BREEZE_SLIDE),
                    Pose::LongJumping => Some(BREEZE_JUMP),
                };
                if let Some(i) = start {
                    a.started[i].get_or_insert(tick);
                }
                if pose != Pose::Sliding && a.started[BREEZE_SLIDE].take().is_some() {
                    a.started[BREEZE_SLIDE_BACK] = Some(tick);
                }
            }
            MobKind::Creaking => {
                let Some(s) = &self.creaking else { return };
                // `Creaking.setupAnimationStates` and `checkEyeBlink`.
                a.animate_when(CREAKING_ATTACK, self.attack_anim > 0.0, tick);
                a.animate_when(CREAKING_INVULNERABLE, s.hit_cooldown > 0.0, tick);
                let dying = s.teardown > 0.0;
                a.animate_when(CREAKING_DEATH, dying, tick);
                if !dying {
                    (a.dying, a.next_flicker, a.eyes_glowing) = (0, 0, false);
                    return;
                }
                a.dying = a.dying.saturating_add(1);
                if a.dying > a.next_flicker {
                    let (lo, hi) = if a.eyes_glowing { (2, 8) } else { (a.dying / 4, a.dying / 2) };
                    let wait = lo + (roll(self.uid, tick, 5) * f32::from(hi - lo + 1)) as u8;
                    a.next_flicker = a.dying.saturating_add(wait);
                    a.eyes_glowing = !a.eyes_glowing;
                }
            }
            MobKind::Warden => {
                let Some(s) = &self.warden else { return };
                // `Warden.onSyncedDataUpdated` and `handleEntityEvent`.
                if s.pose != a.pose {
                    a.pose = s.pose;
                    let start = match s.pose {
                        crate::entity::warden::EMERGING => Some(WARDEN_EMERGE),
                        crate::entity::warden::DIGGING => Some(WARDEN_DIG),
                        crate::entity::warden::ROARING => Some(WARDEN_ROAR),
                        crate::entity::warden::SNIFFING => Some(WARDEN_SNIFF),
                        _ => None,
                    };
                    if let Some(i) = start {
                        a.started[i] = Some(tick);
                    }
                }
                if self.attack_anim > a.attack {
                    a.started[WARDEN_ROAR] = None;
                    a.started[WARDEN_ATTACK] = Some(tick);
                }
                a.attack = self.attack_anim;
                // The event comes once a boom.
                if s.sonic.is_some() && !a.booming {
                    a.started[WARDEN_SONIC_BOOM] = Some(tick);
                }
                a.booming = s.sonic.is_some();
                a.tendril = [a.tendril[1], s.tendril];
                a.heart = [a.heart[1], s.heart];
            }
            _ => {}
        }
    }

    /// Ticks since animation `i` of [`state`] started, if it runs
    /// (`AnimationState.getTimeInMillis`).
    pub fn animation_ticks(&self, i: usize, alpha: f32) -> Option<f32> {
        self.anim.monster.started[i].map(|start| (self.age_in_ticks(alpha) - start as f32).max(0.0))
    }

    /// `SlimeRenderState.squish` at the partial tick.
    pub fn squish(&self, alpha: f32) -> f32 {
        super::lerp(alpha, self.anim.monster.o_squish, self.anim.monster.squish)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    fn ticked(m: &mut Mob, n: usize) {
        for _ in 0..n {
            m.advance_walk(DVec3::ZERO);
        }
    }

    /// `AbstractCubeMob.tick` and `decreaseSquish`, by hand: a slime in the
    /// air stretches to 0.3 the tick after it leaves the ground (half of
    /// 1 * 0.6), then 0.33; landing flattens it to below zero. A magma
    /// cube's target fades by a tenth a tick instead of four tenths.
    #[test]
    fn cubes_squash_and_stretch_as_java_s() {
        for (kind, fade) in [(MobKind::Slime, 0.6f32), (MobKind::SulfurCube, 0.6), (MobKind::MagmaCube, 0.9)] {
            let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
            m.on_ground = true;
            ticked(&mut m, 3);
            assert_eq!(m.squish(1.0), 0.0, "{kind:?} at rest");
            m.on_ground = false;
            let (mut squish, mut target) = (0.0f32, 0.0f32);
            for tick in 0..6 {
                squish += (target - squish) * 0.5;
                if tick == 0 {
                    target = 1.0;
                }
                target *= fade;
                ticked(&mut m, 1);
                assert!((m.squish(1.0) - squish).abs() < 1e-6, "{kind:?} {tick}: {} not {squish}", m.squish(1.0));
            }
            assert!(m.squish(1.0) > 0.0, "{kind:?} stretches in the air");
            m.on_ground = true;
            ticked(&mut m, 2);
            let before = m.squish(1.0);
            ticked(&mut m, 1);
            assert!(m.squish(1.0) < before, "{kind:?} flattens on landing");
            // Between ticks it moves smoothly.
            let half = m.squish(0.5);
            assert!((half - (before + m.squish(1.0)) / 2.0).abs() < 1e-6);
            ticked(&mut m, 100);
            assert!(m.squish(1.0).abs() < 1e-3, "{kind:?} comes to rest");
        }
    }

    /// `Breeze`'s states: a pose starts its animation and stops the others;
    /// ending a slide slides back; the idle loop starts again.
    #[test]
    fn a_breeze_s_poses_start_their_animations() {
        let mut m = Mob::new(MobKind::Breeze, DVec3::ZERO, 0.0);
        ticked(&mut m, 5);
        assert_eq!(m.anim.idle_start, Some(1));
        let pose = |m: &mut Mob, p, n| {
            m.breeze.as_mut().unwrap().pose = p;
            ticked(m, n);
        };
        pose(&mut m, Pose::Inhaling, 4);
        assert_eq!(m.anim.monster.started[BREEZE_INHALE], Some(6));
        assert_eq!(m.anim.idle_start, Some(6), "the idle loop starts over with each pose");
        pose(&mut m, Pose::LongJumping, 1);
        assert_eq!(m.anim.monster.started[BREEZE_INHALE], None);
        assert_eq!(m.anim.monster.started[BREEZE_JUMP], Some(10));
        assert_eq!(m.animation_ticks(BREEZE_JUMP, 0.5), Some(m.age_in_ticks(0.5) - 10.0));
        pose(&mut m, Pose::Sliding, 3);
        assert_eq!(m.anim.monster.started[BREEZE_SLIDE], Some(11));
        assert_eq!(m.anim.monster.started[BREEZE_SLIDE_BACK], None);
        pose(&mut m, Pose::Shooting, 1);
        assert_eq!(m.anim.monster.started[BREEZE_SLIDE], None);
        assert_eq!(m.anim.monster.started[BREEZE_SLIDE_BACK], Some(14));
        assert_eq!(m.anim.monster.started[BREEZE_SHOOT], Some(14));
    }

    /// A creaking's blow and twitch animate while they last, and its eyes
    /// flicker while it tears apart.
    #[test]
    fn a_creaking_animates_its_blows_and_death() {
        let mut m = Mob::new(MobKind::Creaking, DVec3::ZERO, 0.0);
        m.attack_anim = 0.75;
        m.creaking.as_mut().unwrap().hit_cooldown = 0.4;
        ticked(&mut m, 2);
        assert_eq!(m.anim.monster.started[..3], [Some(1), Some(1), None]);
        m.attack_anim = 0.0;
        m.creaking.as_mut().unwrap().hit_cooldown = 0.0;
        m.creaking.as_mut().unwrap().teardown = 0.05;
        let mut flickers = 0;
        let mut lit = false;
        for _ in 0..45 {
            ticked(&mut m, 1);
            flickers += u32::from(m.anim.monster.eyes_glowing != lit);
            lit = m.anim.monster.eyes_glowing;
        }
        assert_eq!(m.anim.monster.started[..3], [None, None, Some(3)]);
        assert!((3..=20).contains(&flickers), "{flickers} flickers in 45 ticks");
    }

    /// A warden's roar stops for a blow, a boom starts once, and the last
    /// tick's tendril and heartbeat are kept to draw between.
    #[test]
    fn a_warden_s_poses_and_blows_start_their_animations() {
        let mut m = Mob::new(MobKind::Warden, DVec3::ZERO, 0.0);
        m.warden.as_mut().unwrap().pose = crate::entity::warden::ROARING;
        ticked(&mut m, 3);
        assert_eq!(m.anim.monster.started[WARDEN_ROAR], Some(1));
        m.attack_anim = 0.75;
        ticked(&mut m, 1);
        m.attack_anim = 0.7;
        ticked(&mut m, 1);
        assert_eq!(m.anim.monster.started[WARDEN_ROAR], None);
        assert_eq!(m.anim.monster.started[WARDEN_ATTACK], Some(4));
        let s = m.warden.as_mut().unwrap();
        (s.sonic, s.tendril, s.heart) = (Some(60), 10, 9);
        ticked(&mut m, 1);
        let s = m.warden.as_mut().unwrap();
        (s.sonic, s.tendril, s.heart) = (Some(59), 9, 8);
        ticked(&mut m, 1);
        assert_eq!(m.anim.monster.started[WARDEN_SONIC_BOOM], Some(6));
        assert_eq!((m.anim.monster.tendril, m.anim.monster.heart), ([10, 9], [9, 8]));
    }
}
