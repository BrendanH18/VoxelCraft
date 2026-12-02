//! v1.2 Track 2b (MOB-02d): the guardian's and elder guardian's 26.3 goal
//! and target tables on the shared selector (`Guardian.registerGoals`),
//! replacing the older split AI (the aquatic upkeep's target, beam and
//! hold, and the swimmers' steering for its restriction and stroll):
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 4 | `GuardianAttackGoal` (every tick) | `MOVE`, `LOOK` |
//! | 5 | `MoveTowardsRestrictionGoal(1.0)` | `MOVE`, `LOOK` (set by the guardian) |
//! | 7 | `RandomStrollGoal(1.0, 80)` (the elder's interval 400) | `MOVE`, `LOOK` (set by the guardian) |
//! | 8 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 8 | `LookAtPlayerGoal(Guardian, 12, 0.01)` | `LOOK` |
//! | 9 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//!
//! Target: `NearestAttackableTargetGoal<LivingEntity>(10, mustSee,
//! mustReach false, GuardianAttackSelector)` (1): players, squid, glow
//! squid and axolotls more than 3 blocks away, within the 16-block follow
//! range and in sight. Java's `NearestAttackableTargetGoal` never reads
//! the home (`TargetGoal.canAttack`'s `isWithinHome` is only for the
//! hurt-by goal), so the elder's 16-block home no longer limits it.
//!
//! The attack charges from `attackTime` -10, shows the beam (Java's
//! `setActiveAttackTarget`) at 0 and fires at `getAttackDuration` (80, the
//! elder's 60): `indirectMagic` 1 (3 on Hard, 2 more from an elder), then
//! `doHurtTarget`, and drops the target. Losing sight of the target drops
//! it at once; the goal stops when it has none (or, for an ordinary
//! guardian, within 3 blocks), clearing the target and forcing the stroll
//! (`randomStrollGoal.trigger()`), which `hurtServer` forces too.
use glam::DVec3;

use super::{Foe, Mob, MobWorld, Rng, reduced};
use crate::entity::{Ctx, EntityEvent, MobKind};
use crate::simulation::difficulty::Difficulty;

/// The guardian's own goals ([`super::G::Guardian`]).
pub(super) const ATTACK: u8 = 0;
pub(super) const STROLL: u8 = 1;

/// `RandomStrollGoal(this, 1.0, 80)`, and `ElderGuardian`'s
/// `randomStrollGoal.setInterval(400)`.
pub(crate) fn stroll_interval(kind: MobKind) -> i32 {
    if kind == MobKind::ElderGuardian { 400 } else { 80 }
}

/// `getAttackDuration`: 80 ticks, the elder's 60.
pub(crate) fn attack_duration(kind: MobKind) -> i32 {
    if kind == MobKind::ElderGuardian { 60 } else { 80 }
}

/// `GuardianAttackGoal.start`'s `attackTime`.
const ATTACK_START: i32 = -10;

impl Mob {
    fn guardian_elder(&self) -> bool {
        self.kind == MobKind::ElderGuardian
    }

    /// `RandomStrollGoal.trigger()`: the stroll's next `canUse` skips its
    /// roll (`GuardianAttackGoal.stop`, `Guardian.hurtServer`).
    pub(crate) fn guardian_trigger_stroll(&mut self) {
        if let Some(a) = self.aquatic.as_mut() {
            a.force_stroll = true;
        }
    }

    /// `ElderGuardian.customServerAiStep` after the goals: once a minute
    /// at its own phase (`(tickCount + id) % 1200`, R8b) Mining Fatigue III
    /// for 6000 ticks to the players within 50 blocks, and a 16-block home
    /// where it first acts.
    pub(super) fn guardian_after_goals(&mut self, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        if !self.guardian_elder() {
            return;
        }
        if self.tick_count.wrapping_add(self.uid).is_multiple_of(1200) {
            for t in ctx.players.iter().filter(|t| t.targetable && t.alive && t.pos.distance_squared(self.pos) < 2500.0)
            {
                events.push(EntityEvent::PlayerEffect {
                    player: t.id,
                    effect: crate::simulation::effects::Effect::MiningFatigue,
                    amplifier: 2,
                    ticks: 6000,
                });
            }
        }
        if self.restrict.is_none() {
            self.restrict = Some((self.pos.floor().as_ivec3(), 16));
        }
    }

    pub(super) fn guardian_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        goal: u8,
    ) -> bool {
        match goal {
            // `GuardianAttackGoal.canUse`: a living target.
            ATTACK => self.hostile_view(ctx).is_some_and(|(_, v)| v.alive),
            // `RandomStrollGoal.canUse`: no controlling passenger; unless
            // forced, `noActionTime < 100` and a one in
            // `reducedTickDelay(interval)` roll; then `DefaultRandomPos
            // .getPos(mob, 10, 7)` (the guardian's walk target value favours
            // water).
            STROLL => {
                if self.head.carrying_mob {
                    return false;
                }
                let forced = self.aquatic.as_ref().is_some_and(|a| a.force_stroll);
                if !forced && (self.idle >= 5.0 || rng.next_int(reduced(stroll_interval(self.kind)) as u32) != 0) {
                    return false;
                }
                let Some(p) = self.default_random_pos(world, ctx, rng, 10, 7) else { return false };
                if let Some(a) = self.aquatic.as_mut() {
                    a.force_stroll = false;
                    a.stroll_to = Some(p);
                }
                true
            }
            _ => false,
        }
    }

    pub(super) fn guardian_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            // `super.canContinueToUse()` (`canUse`), and an elder, or a
            // target more than 3 blocks away.
            ATTACK => self
                .hostile_view(ctx)
                .is_some_and(|(_, v)| v.alive && (self.guardian_elder() || self.pos.distance_squared(v.pos) > 9.0)),
            // `RandomStrollGoal.canContinueToUse`.
            STROLL => !self.nav.is_done() && !self.head.carrying_mob,
            _ => false,
        }
    }

    pub(super) fn guardian_start<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, goal: u8) {
        match goal {
            // `attackTime = -10`, the navigation stops, look at the target.
            ATTACK => {
                if let Some(a) = self.aquatic.as_mut() {
                    a.attack_time = ATTACK_START;
                    a.charge = ATTACK_START as f32 * 0.05;
                }
                self.stop_navigation();
                if let Some((_, v)) = self.hostile_view(ctx) {
                    self.set_look_at(v.pos + DVec3::Y * v.eye, 90.0, 90.0);
                }
            }
            // `navigation.moveTo(wanted, 1.0)`.
            STROLL => {
                let Some(p) = self.aquatic.as_mut().and_then(|a| a.stroll_to.take()) else { return };
                let speed = self.goal_speed(1.0);
                if self.walk_to(world, p, 1, speed, false) {
                    self.path_move = true;
                }
            }
            _ => {}
        }
    }

    pub(super) fn guardian_stop(&mut self, goal: u8) {
        match goal {
            // `setActiveAttackTarget(0)`, `setTarget(null)`,
            // `randomStrollGoal.trigger()`.
            ATTACK => {
                if let Some(a) = self.aquatic.as_mut() {
                    a.beam = None;
                    a.charge = 0.0;
                    a.attack_time = 0;
                }
                self.set_hostile_target(None);
                self.guardian_trigger_stroll();
            }
            // `RandomStrollGoal.stop`: the navigation stops.
            STROLL => {
                self.path_move = false;
                self.nav.stop();
            }
            _ => {}
        }
    }

    /// `GuardianAttackGoal.tick`, every tick; returns the steering while it
    /// holds the guardian still.
    pub(super) fn guardian_goal_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        goal: u8,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        if goal != ATTACK {
            return None;
        }
        let (foe, v) = self.hostile_view(ctx)?;
        self.stop_navigation();
        let eye = self.look_eye();
        let to = v.pos + DVec3::Y * (v.shape.height * 0.5);
        self.set_look_at(v.pos + DVec3::Y * v.eye, 90.0, 90.0);
        if !self.sees_view(world, &v) {
            self.set_hostile_target(None);
            if let Some(a) = self.aquatic.as_mut() {
                a.beam = None;
            }
            return Some((None, 0.0));
        }
        let duration = attack_duration(self.kind);
        let a = self.aquatic.as_mut()?;
        a.attack_time += 1;
        a.charge = a.attack_time as f32 * 0.05;
        // `setActiveAttackTarget` from `attackTime` 0: the beam shows, and
        // `Guardian.aiStep` turns the body to the head.
        if a.attack_time >= 0 {
            a.beam = Some(to);
            self.yaw = ((to.z - eye.z) as f32).atan2((to.x - eye.x) as f32);
        }
        if a.attack_time >= duration {
            self.guardian_fire(foe, &v, events);
            self.set_hostile_target(None);
        }
        Some((None, 0.0))
    }

    /// The beam's two hits: `indirectMagic` (1, 2 more on Hard, 2 more
    /// from an elder, whatever it hits; the elder's 2 used to reach only
    /// mobs), then `doHurtTarget` (6, an elder's 8). A player takes both in
    /// one event; a mob takes the magic with `hurtServer`'s push away from
    /// the guardian, then the melee hit (v1.0 gap Track 3b).
    pub(super) fn guardian_fire(&mut self, foe: Foe, v: &super::View, events: &mut Vec<EntityEvent>) {
        let elder = self.guardian_elder();
        let magic = 1.0 + if self.difficulty == Difficulty::Hard { 2.0 } else { 0.0 } + if elder { 2.0 } else { 0.0 };
        let physical = if elder { 8.0 } else { 6.0 };
        match foe {
            Foe::Player(player) => events.push(EntityEvent::PlayerBeam { player, physical, magic, guardian: self.uid }),
            Foe::Mob(target) => {
                let away = (v.pos - self.pos).with_y(0.0).normalize_or_zero();
                events.push(EntityEvent::MobHit {
                    target,
                    attacker: self.uid,
                    damage: magic,
                    knockback: away * 8.0,
                    melee: false,
                });
                if physical > magic {
                    events.push(EntityEvent::MobHit {
                        target,
                        attacker: self.uid,
                        damage: physical,
                        knockback: DVec3::ZERO,
                        // A guardian holds no weapon, so no Smite or Bane
                        // applies.
                        melee: true,
                    });
                }
            }
        }
        if let Some(a) = self.aquatic.as_mut() {
            a.beam = None;
        }
    }
}
