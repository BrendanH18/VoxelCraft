//! v1.9 Track 4: the frostbite's 26.4 goal and target tables on the shared
//! selector (`Zombie.registerGoals`, which calls
//! `Frostbite.addBehaviourGoals`):
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 4 | `ZombieAttackTurtleEggGoal(1.0, 3)` (every tick) | `MOVE`, `JUMP` |
//! | 8 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 8 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//! | 1 | `RangedZombieRangedAttackGoal(1.0, min, max, 16, false, false)` (every tick) | `MOVE`, `LOOK` |
//! | 2 | `RangedZombieMeleeAttackGoal(1.0, false, 30, false)` (every tick) | `MOVE`, `LOOK` |
//! | 3 | `RandomStrollGoal(1.0)` | `MOVE` |
//!
//! `BreakDoorGoal` (1, no flags) runs beside them on Hard for a frostbite
//! that can break doors, as for zombies.
//!
//! Targets: `HurtByTargetGoal.setAlertOthers(ZombifiedPiglin)` (1; it
//! alerts the other frostbites), `NearestAttackableTargetGoal<Player>(true,
//! false)` (2), `<AbstractVillager>(false)` (3), `<IronGolem>(true)` (3)
//! and `<Turtle>(10, true, false, BABY_ON_LAND_SELECTOR)` (5).
//!
//! The ranged goal runs while `RangedZombie.shouldDoRangedAttack` holds:
//! an ice ball in the main hand and a living target no more than 16 blocks
//! away, at least 5 blocks away (3 once the ranged goal runs, `isRanged`),
//! or closer but out of reach where its path to the target's block can't
//! get there. Its `RangedAttackGoal.tick` throws every `min`–`max` ticks
//! (scaled by the distance, [`frostbite::ranged_interval`]); the melee goal
//! hits every 30 ticks and gives Freezing for 60 ticks
//! (`Frostbite.doHurtTarget`).
use glam::DVec3;

use super::{Mob, MobWorld, Rng};
use crate::entity::frostbite;
use crate::entity::{Ctx, EntityEvent};

/// The frostbite's goal state (never saved; Java saves none of it).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrostbiteGoals {
    /// `RangedAttackGoal.attackTime` and `seeTime`.
    attack_time: i32,
    see_time: i32,
    /// `RangedZombie.isRanged`: the ranged goal runs.
    pub(crate) is_ranged: bool,
    /// The zombie's `ZombieAttackTurtleEggGoal` state.
    pub(crate) egg: crate::entity::mob::chase::zombie::Egg,
}

impl Default for FrostbiteGoals {
    fn default() -> Self {
        Self { attack_time: -1, see_time: 0, is_ranged: false, egg: Default::default() }
    }
}

/// `RangedAttackGoal`'s next `attackTime` after a throw:
/// `floor(dist × (max − min) + min)` in floats, `dist` the distance over
/// the 16-block radius.
pub(crate) fn next_attack_time(dist: f32, (min, max): (i32, i32)) -> i32 {
    (dist * (max - min) as f32 + min as f32).floor() as i32
}

/// `RangedAttackGoal`'s first `attackTime`: `floor(lerp(distance / radius,
/// min, max))` in doubles.
pub(crate) fn first_attack_time(d2: f64, (min, max): (i32, i32)) -> i32 {
    let t = d2.sqrt() / frostbite::MAX_RANGED_ATTACK_DISTANCE;
    (f64::from(min) + t * f64::from(max - min)).floor() as i32
}

impl Mob {
    pub(crate) fn frostbite_goals(&self) -> FrostbiteGoals {
        self.hostile_goals().map(|h| h.frostbite).unwrap_or_default()
    }

    fn frostbite_goals_mut(&mut self) -> &mut FrostbiteGoals {
        &mut self.hostile_goals_mut().frostbite
    }

    /// `RangedZombie.shouldDoRangedAttack`.
    pub(super) fn should_do_ranged<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        if !self.equipment.main_hand().is_some_and(|s| frostbite::is_ice_ball(s.item)) {
            return false;
        }
        let Some((_, v)) = self.hostile_view(ctx) else { return false };
        if !v.alive {
            return false;
        }
        let d2 = self.pos.distance_squared(v.pos);
        let max = frostbite::MAX_RANGED_ATTACK_DISTANCE;
        if d2 > max * max {
            return false;
        }
        let threshold = if self.frostbite_goals().is_ranged {
            frostbite::MELEE_MODE_DISTANCE_SQR
        } else {
            frostbite::RANGED_MODE_DISTANCE_SQR
        };
        if d2 >= threshold {
            return true;
        }
        if crate::entity::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape) {
            return false;
        }
        // `navigation.getPath()`, else `createPath(target, 0)`: true only
        // when it heads for the target's block and can't reach it.
        let target = v.pos.floor().as_ivec3();
        let check = |p: &crate::entity::path::Path| p.target == target && !p.reached;
        match self.nav.path.as_ref() {
            Some(p) => check(p),
            None => {
                let caps = self.caps(true);
                let mover = self.mover(self.zombie_goal_speed());
                self.nav.create_path(world, &caps, &mover, target, 0).as_ref().is_some_and(check)
            }
        }
    }

    /// `RangedZombieRangedAttackGoal.canUse`: `RangedAttackGoal.canUse` (a
    /// living target), then `shouldDoRangedAttack`.
    pub(super) fn ice_ball_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        self.hostile_view(ctx).is_some_and(|(_, v)| v.alive) && self.should_do_ranged(world, ctx)
    }

    /// `canContinueToUse`: `RangedAttackGoal.canContinueToUse` (`canUse()`,
    /// or the target alive and the path running), then
    /// `shouldDoRangedAttack`.
    pub(super) fn ice_ball_can_continue<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        // `shouldDoRangedAttack` needs the living target `canUse` checks,
        // so the running path alone never keeps the goal.
        self.ice_ball_can_use(world, ctx)
    }

    /// `start`: `isRanged` (and `setAggressive(true)`, which the model
    /// reads as the mob having a target, as for every zombie).
    pub(super) fn ice_ball_start(&mut self) {
        self.frostbite_goals_mut().is_ranged = true;
    }

    /// `stop`: `seeTime = 0`, `attackTime = -1`, no longer ranged.
    pub(super) fn ice_ball_stop(&mut self) {
        let f = self.frostbite_goals_mut();
        f.see_time = 0;
        f.attack_time = -1;
        f.is_ranged = false;
    }

    /// `RangedAttackGoal.tick` with the frostbite's interval and a 16-block
    /// radius (never stopping in range), then
    /// `Frostbite.performRangedAttack`.
    pub(super) fn ice_ball_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((_, v)) = self.hostile_view(ctx) else { return (None, 0.0) };
        let d2 = self.pos.distance_squared(v.pos);
        let sees = self.sees_view(world, &v);
        let f = self.frostbite_goals_mut();
        f.see_time = if sees { f.see_time + 1 } else { 0 };
        // `stopWhenInRange()` is false: it always moves to the target.
        let speed = self.zombie_goal_speed();
        let wish = (self.pursue(world, v.pos, speed, sees, true, rng), speed);
        self.set_look_at(v.pos + DVec3::Y * v.eye, super::super::head::ATTACK_LOOK, super::super::head::ATTACK_LOOK);
        let interval = frostbite::ranged_interval(self.difficulty);
        let f = self.frostbite_goals_mut();
        f.attack_time -= 1;
        if f.attack_time == 0 {
            if !sees {
                return wish;
            }
            let dist = (d2.sqrt() as f32) / frostbite::MAX_RANGED_ATTACK_DISTANCE as f32;
            self.throw_ice_ball(&v, events);
            self.frostbite_goals_mut().attack_time = next_attack_time(dist, interval);
        } else if f.attack_time < 0 {
            f.attack_time = first_attack_time(d2, interval);
        }
        wish
    }

    /// `RangedZombie.performRangedAttack`: an ice ball (the one in its
    /// hand, never used up) from its eyes less 0.1, toward the target's
    /// `getY(1/3)` lifted by the distance times the ball's trajectory
    /// correction (its gravity × 4), at 1.6 with `14 − 4 × difficulty`
    /// spread; `FROSTBITE_THROW` at volume 1 and pitch `0.4 / (r × 0.4 +
    /// 0.8)`; then `Frostbite.performRangedAttack` swings its main hand.
    fn throw_ice_ball(&mut self, v: &super::View, events: &mut Vec<EntityEvent>) {
        let eye = self.look_eye();
        let from = DVec3::new(self.pos.x, eye.y - f64::from(0.1_f32), self.pos.z);
        let xd = v.pos.x - self.pos.x;
        let yd = v.pos.y + v.shape.height / 3.0 - from.y;
        let zd = v.pos.z - self.pos.z;
        let dist = (xd * xd + zd * zd).sqrt();
        let dir = DVec3::new(xd, yd + dist * frostbite::TRAJECTORY_CORRECTION, zd);
        let uncertainty = frostbite::throw_uncertainty(self.difficulty);
        events.push(EntityEvent::ThrowIceBall { from, dir, uncertainty, shooter: self.uid });
        let sound = crate::entity::MobSound::Event(crate::event_cues::Cue::FrostbiteThrow);
        events.push(EntityEvent::Sound { sound, pos: eye });
        self.attack_anim = 0.35;
    }
}
