//! v1.0 second gap round R11e: fish and squid on the shared goal selector
//! ([`super::selector`]), from Java 26.3's `AbstractFish`,
//! `AbstractSchoolingFish`, `Pufferfish` and `Squid`.
//!
//! `AbstractFish.registerGoals` (cod, salmon, tropical fish and
//! pufferfish), then `AbstractSchoolingFish`'s addition (cod, salmon and
//! tropical fish):
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 0 | `PanicGoal(1.25)` | move |
//! | 2 | `AvoidEntityGoal<Player>(8, 1.6, 1.4, NO_SPECTATORS)` | move |
//! | 4 | `FishSwimGoal` (`RandomSwimmingGoal(1.0, 40)`) | move |
//! | 5 | `FollowFlockLeaderGoal` (schooling fish) | none |
//!
//! `Pufferfish.registerGoals` adds `PufferfishPuffGoal` at 1 with no flags.
//! A goal without flags neither blocks nor is blocked by any other, so it
//! keeps running in R16b's `Entities::pufferfish_upkeep`, which owns the
//! puff state (`inflateCounter`, `deflateTimer`), beside this table.
//!
//! `FollowFlockLeaderGoal.canUse`'s search, which gathers the fish around a
//! leader (`addFollowers`), runs in `Entities::sense_schools` before the
//! fish think, on the fish's full updates; a fish it made a follower starts
//! the goal (`isFollower`) here.
//!
//! `Squid.registerGoals`: `SquidRandomMovementGoal` (0) and `SquidFleeGoal`
//! (1, every tick), neither with flags; both set `movementVector`, which the
//! squid's own travel applies, and the flee's runs after the random
//! movement's in the same tick.
use glam::{DVec3, IVec3};

use super::registered::{Reg, Slot as S, r};
use super::selector::{MOVE, every_tick, reduced, spec};
use super::{Ai, Mob, MobKind};
use crate::entity::{Ctx, MobWorld, Rng};
use crate::world::block::Block;

/// The fish's own goals ([`S::Own`]).
pub(super) const PANIC: u8 = 0;
pub(super) const SWIM: u8 = 1;
pub(super) const FLOCK: u8 = 2;
/// The squid's own goals.
pub(super) const SQUID_MOVE: u8 = 0;
pub(super) const SQUID_FLEE: u8 = 1;

/// `AbstractSchoolingFish.registerGoals` (`goals::FISH` is panic, avoid,
/// stroll; the avoid goal is the shared one).
pub(super) const SCHOOLING: &[Reg] = &[
    r(spec(0, MOVE), S::Own(PANIC)),
    r(spec(2, MOVE), S::Table(1)),
    r(spec(4, MOVE), S::Own(SWIM)),
    r(spec(5, 0), S::Own(FLOCK)),
];

/// `Pufferfish.registerGoals` without its flagless puff goal (above).
pub(super) const PUFFERFISH: &[Reg] =
    &[r(spec(0, MOVE), S::Own(PANIC)), r(spec(2, MOVE), S::Table(1)), r(spec(4, MOVE), S::Own(SWIM))];

/// `Squid.registerGoals` (glow squid too).
pub(super) const SQUID: &[Reg] = &[r(spec(0, 0), S::Own(SQUID_MOVE)), r(every_tick(1, 0), S::Own(SQUID_FLEE))];

/// Whether `kind` runs the fish's own panic ([`PANIC`]), which keeps trying
/// while the hit is fresh.
pub(crate) fn own_panic(kind: MobKind) -> bool {
    kind.is_fish()
}

/// What the fish goals keep between `canUse` and `start` (never saved).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Goals {
    /// `PanicGoal.posX/Y/Z`.
    panic_to: Option<IVec3>,
    /// `RandomStrollGoal.wantedX/Y/Z`.
    swim_to: Option<IVec3>,
}

impl Mob {
    fn following(&self) -> Option<(u32, DVec3)> {
        self.aquatic.as_ref().and_then(|a| a.leader)
    }

    /// `PanicGoal.canUse`: while the hit is fresh (`shouldPanic`), water
    /// within 5 for a burning fish, else `DefaultRandomPos.getPos(5, 4)`.
    fn fish_panic_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if self.ai != Ai::Panic || self.ai_timer <= 0.0 {
            return false;
        }
        let feet = self.pos.floor().as_ivec3();
        let water = (self.burning && crate::physics::collision_top(w, feet).is_none())
            .then(|| {
                super::navigate::manhattan_box(5, 1, 5)
                    .map(|d| feet + d)
                    .find(|&p| w.block(p).is_some_and(Block::holds_water))
            })
            .flatten();
        let to = water.or_else(|| self.default_random_pos(w, ctx, rng, 5, 4));
        self.goals.fish.panic_to = to;
        to.is_some()
    }

    /// `FishSwimGoal.canUse`: not a follower (`canRandomSwim`), then
    /// `RandomStrollGoal.canUse` with `RandomSwimmingGoal.getPosition`
    /// (`BehaviorUtils.getRandomSwimmablePos(10, 7)`).
    fn fish_swim_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        let to = (self.following().is_none()
            && !self.head.carrying_mob
            && self.idle < 5.0
            && rng.next_int(reduced(40) as u32) == 0)
            .then(|| self.swimmable_pos(w, ctx, rng, 10, 7))
            .flatten();
        self.goals.fish.swim_to = to;
        to.is_some()
    }

    /// `SquidFleeGoal.canUse`: in water, and `getLastHurtByMob` within 10
    /// blocks.
    fn squid_flee_from(&self, ctx: &Ctx) -> Option<DVec3> {
        if !self.in_water {
            return None;
        }
        let from = self.squid_attacker(ctx)?;
        (self.pos.distance_squared(from) < 100.0).then_some(from)
    }

    /// `getLastHurtByMob` (forgotten 100 ticks after the hurt): a player
    /// from `ctx`, a mob from the entity pass.
    fn squid_attacker(&self, ctx: &Ctx) -> Option<DVec3> {
        use super::goals::Foe;
        if self.hurt_by_mob_ticks > 100 {
            return None;
        }
        match self.hurt_by?.0 {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id && t.alive).map(|t| t.pos),
            Foe::Mob(_) => self.aquatic.as_ref()?.attacker_at,
        }
    }

    pub(super) fn fish_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        if matches!(self.kind, MobKind::Squid | MobKind::GlowSquid) {
            return match i {
                SQUID_MOVE => true,
                _ => self.squid_flee_from(ctx).is_some(),
            };
        }
        match i {
            PANIC => self.fish_panic_can_use(w, ctx, rng),
            SWIM => self.fish_swim_can_use(w, ctx, rng),
            // `FollowFlockLeaderGoal.canUse`: not a leader, and a follower.
            _ => self.aquatic.as_ref().is_some_and(|a| a.school <= 1 && a.leader.is_some()),
        }
    }

    pub(super) fn fish_can_continue(&mut self, ctx: &Ctx, i: u8) -> bool {
        if matches!(self.kind, MobKind::Squid | MobKind::GlowSquid) {
            // `Goal.canContinueToUse` is `canUse`.
            return match i {
                SQUID_MOVE => true,
                _ => self.squid_flee_from(ctx).is_some(),
            };
        }
        match i {
            // `PanicGoal`/`RandomStrollGoal.canContinueToUse`.
            PANIC => !self.nav.is_done(),
            SWIM => !self.nav.is_done() && !self.head.carrying_mob,
            // `isFollower() && inRangeOfLeader()` (`sense_schools` drops a
            // leader that died or swam past 11 blocks).
            _ => self.following().is_some(),
        }
    }

    pub(super) fn fish_start<W: MobWorld + ?Sized>(&mut self, w: &W, i: u8) {
        if matches!(self.kind, MobKind::Squid | MobKind::GlowSquid) {
            if i == SQUID_FLEE
                && let Some(a) = self.aquatic.as_mut()
            {
                a.flee_ticks = 0;
            }
            return;
        }
        match i {
            // `PanicGoal.start`: `moveTo(pos, 1.25)`.
            PANIC => {
                if let Some(p) = self.goals.fish.panic_to.take() {
                    let s = self.panic_speed();
                    self.walk_to(w, p, 1, s, false);
                }
            }
            SWIM => {
                if let Some(p) = self.goals.fish.swim_to.take() {
                    let s = self.stroll_speed();
                    self.walk_to(w, p, 1, s, false);
                }
            }
            // `timeToRecalcPath = 0`.
            _ => {
                if let Some(a) = self.aquatic.as_mut() {
                    a.flock_recalc = 0;
                }
            }
        }
    }

    pub(super) fn fish_stop(&mut self, i: u8) {
        // `FollowFlockLeaderGoal.stop`: `stopFollowing` (the leader's school
        // is recounted by `sense_schools`).
        if self.kind.is_fish()
            && i == FLOCK
            && let Some(a) = self.aquatic.as_mut()
        {
            a.leader = None;
        }
    }

    pub(super) fn fish_goal_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) {
        if matches!(self.kind, MobKind::Squid | MobKind::GlowSquid) {
            match i {
                SQUID_MOVE => self.squid_random_movement(rng),
                _ => self.squid_flee_tick(w, ctx),
            }
            return;
        }
        // `FollowFlockLeaderGoal.tick`: `pathToLeader` every
        // `adjustedTickDelay(10)`.
        if i == FLOCK
            && let Some((_, leader)) = self.following()
        {
            let a = self.aquatic.as_mut().unwrap();
            a.flock_recalc -= 1;
            if a.flock_recalc <= 0 {
                a.flock_recalc = reduced(10);
                let s = self.goal_speed(1.0);
                self.walk_to(w, leader.floor().as_ivec3(), 1, s, false);
            }
        }
    }

    /// `SquidRandomMovementGoal.tick`: still after 100 idle ticks; else, one
    /// time in `reducedTickDelay(50)`, out of water or without a vector, a
    /// random direction 0.2 across and -0.1 to 0.1 up.
    fn squid_random_movement(&mut self, rng: &mut Rng) {
        let (idle, in_water) = (self.idle, self.in_water);
        let Some(a) = self.aquatic.as_mut() else { return };
        if idle > 5.0 {
            a.vector = DVec3::ZERO;
        } else if rng.next_int(reduced(50) as u32) == 0 || !in_water || a.vector.length_squared() <= 1e-5 {
            let angle = rng.next_f32() * std::f32::consts::TAU;
            a.vector = DVec3::new(
                f64::from(angle.cos() * 0.2),
                f64::from(-0.1 + rng.next_f32() * 0.2),
                f64::from(angle.sin() * 0.2),
            );
        }
    }

    /// `SquidFleeGoal.tick` (every tick): away from the attacker at up to 3
    /// blocks a second (less beyond 5 blocks), level where the cell that
    /// far away is air. Its bubble every tenth tick (`fleeTicks % 10 == 5`)
    /// is `level().addParticle` on the server level, an empty method there
    /// (R11f): Java draws none.
    fn squid_flee_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) {
        let from = self.squid_attacker(ctx);
        let pos = self.pos;
        let Some(a) = self.aquatic.as_mut() else { return };
        a.flee_ticks += 1;
        let Some(from) = from else { return };
        let mut flee = pos - from;
        let probe = (pos + flee).floor().as_ivec3();
        let block = w.block(probe);
        let air = block == Some(Block::AIR);
        if air || block.is_some_and(Block::holds_water) {
            let len = flee.length();
            if len > 0.0 {
                // Java normalizes into a discarded vector: only the scale applies.
                let mut avoid = 3.0;
                if len > 5.0 {
                    avoid -= (len - 5.0) / 5.0;
                }
                if avoid > 0.0 {
                    flee *= avoid;
                }
            }
            if air {
                flee.y = 0.0;
            }
            a.vector = flee / 20.0;
        }
    }

    /// The fish's movement: the panic's or swim's path while it holds
    /// `MOVE`, or the path to its leader while nothing holds `MOVE`
    /// (`None` leaves the avoid goal's walk to the selector).
    pub(super) fn fish_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        if !self.kind.is_fish() {
            return None;
        }
        let table = super::registered::table(self.kind)?;
        let speed = match self.goals.sel.holder(MOVE).map(|g| table[g].slot) {
            Some(S::Own(PANIC)) => self.panic_speed(),
            Some(S::Own(SWIM)) => self.stroll_speed(),
            Some(_) => return None,
            None if self.following().is_some() && !self.nav.is_done() => self.nav.speed,
            None => return None,
        };
        Some((self.follow_path(w, speed, false), speed))
    }

    /// After the goals: the hit's panic wears off (`getLastDamageSource`
    /// forgets it).
    pub(super) fn fish_after_goals(&mut self, dt: f32) {
        if self.kind.is_fish() && self.ai == Ai::Panic {
            self.ai_timer -= dt;
            if self.ai_timer <= 0.0 && !self.slot_running(S::Own(PANIC)) {
                self.ai = Ai::Idle;
                self.path_move = false;
            }
        }
    }
}
