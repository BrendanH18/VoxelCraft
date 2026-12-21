//! v1.2 Track 2b (MOB-02d): the wither's 26.3 goal and target tables on
//! the shared selector (`WitherBoss.registerGoals`, listed in
//! `mob::hostile`), replacing the older `wither_select_goals`:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 0 | `WitherDoNothingGoal` (while it charges up) | `MOVE`, `JUMP`, `LOOK` |
//! | 2 | `RangedAttackGoal(1.0, 40, 20)` (every tick) | `MOVE`, `LOOK` |
//! | 5 | `WaterAvoidingRandomFlyingGoal(1.0)` | `MOVE` |
//! | 6 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 7 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//!
//! Targets: `HurtByTargetGoal` (1) and `NearestAttackableTargetGoal
//! <LivingEntity>(0, mustSee false, mustReach false,
//! LIVING_ENTITY_SELECTOR)` (2): no random interval, anything living but
//! `#wither_friends` (and, `Mob.canAttack`, ghasts) within the 40-block
//! follow range and in sight.
//!
//! Both selectors run while it charges up, as Java's `serverAiStep` does
//! (only `customServerAiStep` changes): `WitherDoNothingGoal` holds the
//! flags, so it picks a target it doesn't attack, chase or turn to until
//! the blast. The selectors run in [`Entities::wither_tick`], which fires
//! the skulls the ranged goal asks for.
use glam::DVec3;

use super::{ATTACK_INTERVAL, ATTACK_RADIUS, FLYING_SPEED, State};
use crate::entity::mob::goals::Foe;
use crate::entity::mob::hostile::View;
use crate::entity::{Ctx, Entities, Mob, MobWorld, Rng};

/// The wither's own goals (`mob::hostile::G::Wither`).
pub(crate) const DO_NOTHING_GOAL: u8 = 0;
pub(crate) const RANGED_GOAL: u8 = 1;
pub(crate) const FLY_GOAL: u8 = 2;

impl Entities {
    /// RangedAttackGoal can keep a living target after the target selector
    /// drops it, while the Wither still has a path. Refresh that independent
    /// reference by uid even on ticks between selector updates.
    pub(super) fn refresh_wither_ranged_target(&mut self, i: usize) {
        let m = &self.mobs[i];
        let Some((foe @ Foe::Mob(uid), _)) = m.wither.as_ref().and_then(|s| s.ranged_target) else { return };
        if m.hostile_target() == Some(foe) {
            return;
        }
        let target = self.mobs.iter().find(|t| t.uid == uid && t.simulation_active && t.alive());
        let view = target.map(|t| (foe, View { pos: t.pos, eye: t.eye_height(), shape: t.shape(), alive: true }));
        self.mobs[i].wither_state().ranged_target = view;
    }
}

impl Mob {
    fn wither_state(&mut self) -> &mut State {
        self.wither.as_mut().expect("a wither")
    }

    fn wither_invulnerable(&self) -> bool {
        self.wither.as_ref().is_some_and(|s| s.invul > 0)
    }

    /// A missing current target has no fallback to a previous position.
    fn wither_ranged_view(&self, ctx: &Ctx) -> Option<(Foe, View)> {
        let (foe, view) = self.wither.as_ref()?.ranged_target?;
        if self.hostile_target() == Some(foe) {
            return self.hostile_view(ctx);
        }
        match foe {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| {
                (foe, View { pos: t.pos, eye: t.eye_height(), shape: t.shape, alive: t.alive && !t.spectator })
            }),
            Foe::Mob(_) => Some((foe, view)),
        }
    }

    pub(crate) fn wither_goal_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        goal: u8,
    ) -> bool {
        match goal {
            // `WitherDoNothingGoal.canUse`: while it charges up.
            DO_NOTHING_GOAL => self.wither_invulnerable(),
            // `RangedAttackGoal.canUse`: a living target, kept as its own.
            RANGED_GOAL => match self.hostile_view(ctx).filter(|(_, v)| v.alive) {
                Some((foe, v)) => {
                    self.wither_state().ranged_target = Some((foe, v));
                    true
                }
                None => false,
            },
            // `RandomStrollGoal.canUse` (no passenger; `noActionTime` stays 0,
            // `checkDespawn` resets it): a one in `reducedTickDelay(120)`
            // roll, then `WaterAvoidingRandomFlyingGoal.getPosition`.
            FLY_GOAL => {
                if self.head.carrying_mob || rng.next_int(super::STROLL_INTERVAL) != 0 {
                    return false;
                }
                let spot = self.hover_spot(world, ctx, rng);
                self.wither_state().fly_to = spot;
                spot.is_some()
            }
            _ => false,
        }
    }

    pub(crate) fn wither_goal_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            DO_NOTHING_GOAL => self.wither_invulnerable(),
            // `canUse() || target.isAlive() && !navigation.isDone()`.
            RANGED_GOAL => {
                if let Some((foe, v)) = self.hostile_view(ctx).filter(|(_, v)| v.alive) {
                    self.wither_state().ranged_target = Some((foe, v));
                    return true;
                }
                self.wither_ranged_view(ctx).is_some_and(|(_, v)| v.alive) && !self.nav.is_done()
            }
            // `RandomStrollGoal.canContinueToUse`.
            FLY_GOAL => !self.nav.is_done() && !self.head.carrying_mob,
            _ => false,
        }
    }

    pub(crate) fn wither_goal_start<W: MobWorld + ?Sized>(&mut self, world: &W, goal: u8) {
        // `RandomStrollGoal.start`: `navigation.moveTo(wanted, 1.0)` at its
        // flying speed.
        if goal == FLY_GOAL
            && let Some(spot) = self.wither_state().fly_to.take()
        {
            self.walk_to(world, spot, 1, crate::entity::path::ground_speed(FLYING_SPEED), false);
        }
    }

    pub(crate) fn wither_goal_stop(&mut self, goal: u8) {
        match goal {
            // `RangedAttackGoal.stop`.
            RANGED_GOAL => {
                let s = self.wither_state();
                s.ranged_target = None;
                s.see_time = 0;
                s.attack_time = -1;
            }
            // `RandomStrollGoal.stop`: the navigation stops.
            FLY_GOAL => self.nav.stop(),
            _ => {}
        }
    }

    /// `RangedAttackGoal.tick`, every tick: count the ticks it sees the
    /// target; within 20 blocks after 5 of them it holds still, else it
    /// flies a path to it; it looks at it (30, 30); every 40 ticks it
    /// shoots a skull from the main head if it sees it (0.1% of them
    /// dangerous).
    pub(crate) fn wither_goal_tick<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng, goal: u8) {
        if goal != RANGED_GOAL {
            return;
        }
        let Some((_, v)) = self.wither_ranged_view(ctx) else { return };
        if !v.alive || !world.entity_ticking(v.pos.floor().as_ivec3()) {
            return;
        }
        let d2 = self.pos.distance_squared(v.pos);
        let sees = self.sees_view(world, &v);
        let s = self.wither_state();
        s.see_time = if sees { s.see_time + 1 } else { 0 };
        // `moveTo(target, speedModifier)`; a target it has no path to
        // leaves it without one.
        let hold = d2 <= ATTACK_RADIUS * ATTACK_RADIUS && s.see_time >= 5;
        if hold
            || !self.walk_to(world, v.pos.floor().as_ivec3(), 1, crate::entity::path::ground_speed(FLYING_SPEED), true)
        {
            self.nav.stop();
        }
        let look = crate::entity::mob::head::ATTACK_LOOK;
        self.set_look_at(v.pos + DVec3::Y * v.eye, look, look);
        let s = self.wither_state();
        s.attack_time -= 1;
        if s.attack_time == 0 {
            if !sees {
                return;
            }
            // `performRangedAttack(0, target)`: at its eyes' half height.
            let dangerous = rng.next_f32() < 0.001;
            s.shots.push((0, v.pos + DVec3::Y * (v.eye * 0.5), dangerous));
            s.attack_time = ATTACK_INTERVAL;
        } else if s.attack_time < 0 {
            s.attack_time = ATTACK_INTERVAL;
        }
    }
}
