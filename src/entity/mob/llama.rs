//! v1.0 second gap round R11c: the llama's and trader llama's target
//! selectors, from Java 26.3's `Llama` and `TraderLlama`, on the shared
//! [`super::selector`] (`TARGET`). Their `RangedAttackGoal` spits at the
//! target they choose ([`crate::entity::mounts`]).
//!
//! `Llama.registerGoals`' target selector:
//!
//! 1. `LlamaHurtByTargetGoal` (`HurtByTargetGoal`, `mustSee`, unseen memory
//!    300): the last hurt, once per timestamp; `canContinueToUse` ends
//!    after a spit (`didSpit`, which it clears).
//! 2. `LlamaAttackWolfGoal` (`NearestAttackableTargetGoal<Wolf>(16, false,
//!    true, !isTame)`): one chance in `reducedTickDelay(16)`, the nearest
//!    wild wolf in sight within a quarter of the 40-block follow range (10)
//!    that it can reach.
//!
//! `TraderLlama.registerGoals` adds, after those:
//!
//! 1. `TraderLlamaDefendWanderingTraderGoal` (`TargetGoal`, not `mustSee`):
//!    led by its wandering trader, the trader's last attacker, once per the
//!    trader's hurt timestamp.
//! 2. `NearestAttackableTargetGoal<Zombie>(true, not zombified piglins)`.
//! 3. `NearestAttackableTargetGoal<AbstractIllager>(true)`.
//!
//! `TargetGoal.canContinueToUse`: the target (or the hurt goal's
//! `targetMob`) attackable within the follow range (10 for the wolf goal),
//! and for the `mustSee` goals seen within
//! `reducedTickDelay(unseenMemoryTicks)` full updates.
use glam::DVec3;

use super::goals::Foe;
use super::selector::{self, Host, Selector, Spec, TARGET, reduced};
use super::{Mob, MobKind, line_of_sight};
use crate::entity::allies::{Ally, allied, allied_for_target};
use crate::entity::{Ctx, MobWorld, Rng};

const LLAMA_SPECS: [Spec; 2] = [selector::spec(1, TARGET), selector::spec(2, TARGET)];
const TRADER_SPECS: [Spec; 5] = [
    selector::spec(1, TARGET),
    selector::spec(2, TARGET),
    selector::spec(1, TARGET),
    selector::spec(2, TARGET),
    selector::spec(2, TARGET),
];

/// `Llama.createAttributes`' `FOLLOW_RANGE`.
const FOLLOW_RANGE: f64 = 40.0;

/// What the llama's target goals know (never saved, as in Java).
#[derive(Clone, Debug, Default)]
pub(crate) struct LlamaAi {
    tsel: Selector,
    /// `Mob.target`.
    pub(crate) target: Option<Foe>,
    /// `getLastHurtByMob` and its timestamp; the one the hurt goal took.
    pub(crate) hurt: Option<(Foe, u32)>,
    hurt_seen: u32,
    /// The leading trader's last attacker and timestamp; the one the defend
    /// goal took.
    pub(crate) trader_hurt: Option<(Foe, u32)>,
    trader_seen: u32,
    found: Option<Foe>,
    goal_target: Option<Foe>,
    unseen: i32,
    memory: i32,
    /// `Llama.didSpit`.
    pub(crate) did_spit: bool,
}

/// What the entity pass saw of a mob the goals may pick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    pub uid: u32,
    pub kind: MobKind,
    pub pos: DVec3,
    pub eye: f64,
    pub alive: bool,
    pub tame: bool,
    pub ally: Ally,
}

/// `#zombie` class: `Zombie` and its subclasses but zombified piglins.
fn zombie(kind: MobKind) -> bool {
    kind.is_zombie() && kind != MobKind::ZombifiedPiglin
}

/// `AbstractIllager`: pillagers, vindicators, evokers and illusioners.
fn illager(kind: MobKind) -> bool {
    matches!(kind, MobKind::Pillager | MobKind::Vindicator | MobKind::Evoker | MobKind::Illusioner)
}

struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    ai: &'a mut LlamaAi,
    world: &'a W,
    ctx: &'a Ctx,
    seen: &'a [Seen],
    rng: &'a mut Rng,
    peaceful: bool,
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    /// Where `foe` is, with its eye height, if it can be attacked
    /// (`Mob.canAttack` and the goal's team check).
    fn view(&self, foe: Foe, continuing: bool) -> Option<(DVec3, f64)> {
        match foe {
            Foe::Player(id) => self
                .ctx
                .players
                .iter()
                .find(|t| t.id == id && t.alive && t.targetable && !self.peaceful && !self.m.allied_to(t))
                .map(|t| (t.pos, t.eye_height())),
            Foe::Mob(uid) => {
                let s = self.seen.iter().find(|s| s.uid == uid && s.alive && uid != self.m.uid)?;
                (!allied_for_target(self.m.ally(self.ctx), s.ally, continuing)).then_some((s.pos, s.eye))
            }
        }
    }

    fn sees(&self, at: (DVec3, f64)) -> bool {
        line_of_sight(self.world, self.m.look_eye(), at.0 + DVec3::Y * at.1)
    }

    /// `getNearestEntity` to the eye within `range` that it sees (and can
    /// reach, for `mustReach`).
    fn nearest(&mut self, range: f64, reach: bool, pick: impl Fn(&Seen) -> bool) -> Option<Foe> {
        let eye = self.m.look_eye();
        let side = self.m.ally(self.ctx);
        let best = self
            .seen
            .iter()
            .filter(|s| s.alive && s.uid != self.m.uid && pick(s) && !allied(side, s.ally))
            .filter(|s| self.m.pos.distance_squared(s.pos) <= range * range)
            .filter(|s| line_of_sight(self.world, eye, s.pos + DVec3::Y * s.eye))
            .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
            .copied()?;
        if reach {
            // `TargetGoal.canReach`: a path ending within 1.5 blocks.
            let speed = self.m.goal_speed(1.0);
            if !self.m.walk_to(self.world, best.pos.floor().as_ivec3(), 1, speed, true) {
                return None;
            }
            self.m.nav.stop();
        }
        Some(Foe::Mob(best.uid))
    }

    fn follow(&self, goal: usize) -> f64 {
        if goal == 1 { FOLLOW_RANGE * 0.25 } else { FOLLOW_RANGE }
    }

    fn must_see(goal: usize) -> bool {
        // `LlamaAttackWolfGoal` (`super(..., false, true, ...)`) and the
        // defend goal (`super(tameAnimal, false)`) are built without
        // `mustSee`.
        !matches!(goal, 1 | 2)
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let found = match goal {
            0 => {
                let Some((foe, stamp)) = self.ai.hurt else { return false };
                return stamp != self.ai.hurt_seen && self.view(foe, false).is_some();
            }
            1 => {
                if self.rng.next_int(reduced(16) as u32) != 0 {
                    return false;
                }
                let range = self.follow(1);
                self.nearest(range, true, |s| s.kind == MobKind::Wolf && !s.tame)
            }
            2 => {
                let Some((foe, stamp)) = self.ai.trader_hurt else { return false };
                return stamp != self.ai.trader_seen && self.view(foe, false).is_some();
            }
            _ => {
                if self.rng.next_int(reduced(10) as u32) != 0 {
                    return false;
                }
                if goal == 3 {
                    self.nearest(FOLLOW_RANGE, false, |s| zombie(s.kind))
                } else {
                    self.nearest(FOLLOW_RANGE, false, |s| illager(s.kind))
                }
            }
        };
        self.ai.found = found;
        found.is_some()
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        // `LlamaHurtByTargetGoal.canContinueToUse`: a spit ends it.
        if goal == 0 && self.ai.did_spit {
            self.ai.did_spit = false;
            return false;
        }
        let held = if goal == 0 { self.ai.goal_target } else { None };
        let Some(foe) = self.ai.target.or(held) else { return false };
        let Some(at) = self.view(foe, true) else { return false };
        let r = self.follow(goal);
        if self.m.pos.distance_squared(at.0) > r * r {
            return false;
        }
        if Self::must_see(goal) {
            if self.sees(at) {
                self.ai.unseen = 0;
            } else {
                self.ai.unseen += 1;
                if self.ai.unseen > reduced(self.ai.memory) {
                    return false;
                }
            }
        }
        self.ai.target = Some(foe);
        true
    }

    fn start(&mut self, goal: usize) {
        self.ai.unseen = 0;
        self.ai.memory = 60;
        let target = match goal {
            0 => {
                let (foe, stamp) = self.ai.hurt.expect("canUse saw it");
                self.ai.hurt_seen = stamp;
                self.ai.memory = 300;
                Some(foe)
            }
            2 => {
                let (foe, stamp) = self.ai.trader_hurt.expect("canUse saw it");
                self.ai.trader_seen = stamp;
                Some(foe)
            }
            _ => self.ai.found.take(),
        };
        self.ai.goal_target = target;
        self.ai.target = target;
    }

    fn stop(&mut self, _goal: usize) {
        self.ai.target = None;
        self.ai.goal_target = None;
    }

    fn tick(&mut self, _goal: usize) {}
}

impl Mob {
    pub(crate) fn llama_ai(&self) -> Option<&LlamaAi> {
        self.goals.llama.as_deref()
    }

    pub(crate) fn llama_ai_mut(&mut self) -> &mut LlamaAi {
        self.goals.llama.get_or_insert_with(Default::default)
    }

    /// `Mob.target` of a llama.
    pub(crate) fn llama_target(&self) -> Option<Foe> {
        self.llama_ai().and_then(|a| a.target)
    }

    /// `setLastHurtByMob`: `stamp` is a fresh hurt counter.
    pub(crate) fn llama_hurt_by(&mut self, by: Foe, stamp: u32) {
        if self.kind.is_llama() {
            self.llama_ai_mut().hurt = Some((by, stamp));
        }
    }

    /// One tick of the llama's target selector (`full` is its full
    /// update), with what the entity pass saw around it.
    pub(crate) fn llama_targets<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        seen: &[Seen],
        peaceful: bool,
        full: bool,
        rng: &mut Rng,
    ) {
        let mut ai = self.goals.llama.take().map(|b| *b).unwrap_or_default();
        let specs: &[Spec] = if self.kind == MobKind::TraderLlama { &TRADER_SPECS } else { &LLAMA_SPECS };
        let mut sel = ai.tsel;
        sel.tick(specs, full, &mut Targets { m: self, ai: &mut ai, world, ctx, seen, rng, peaceful });
        ai.tsel = sel;
        self.goals.llama = Some(Box::new(ai));
    }
}
