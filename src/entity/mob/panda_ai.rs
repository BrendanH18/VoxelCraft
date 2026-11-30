//! v1.0 second gap round R11e: pandas on the shared goal selector
//! ([`super::selector`]), from Java 26.3's `Panda.registerGoals`:
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 0 | `FloatGoal` | jump (every tick) |
//! | 2 | `PandaPanicGoal(2.0)` | move |
//! | 2 | `PandaBreedGoal(1.0)` | move, look |
//! | 3 | `PandaAttackGoal(1.2, true)` | move, look (every tick) |
//! | 4 | `TemptGoal(1.0, #panda_food)` | move, look |
//! | 6 | `PandaAvoidGoal<Player>(8, 2.0, 2.0)` | move |
//! | 6 | `PandaAvoidGoal<Monster>(4, 2.0, 2.0)` | move |
//! | 7 | `PandaSitGoal` | move |
//! | 8 | `PandaLieOnBackGoal` | none |
//! | 8 | `PandaSneezeGoal` | none |
//! | 9 | `PandaLookAtPlayerGoal(6)` | look |
//! | 10 | `RandomLookAroundGoal` | move, look (every tick) |
//! | 12 | `PandaRollGoal` (not interruptable) | move, look, jump |
//! | 13 | `FollowParentGoal(1.25)` | none |
//! | 14 | `WaterAvoidingRandomStrollGoal(1.0)` | move |
//!
//! The genes decide who acts: lazy pandas lie on their backs, weak cubs
//! sneeze more, playful pandas (and cubs) roll, worried ones flee and sit
//! out thunderstorms, aggressive ones join a fight. `Panda.tick`'s counters
//! (the sneeze, the roll, eating, the unhappy shake, the worried sit) stay
//! in [`crate::entity::panda`]'s upkeep, and so does the target selector's
//! `PandaHurtByTargetGoal`. `PandaMoveControl` holds the panda still while it
//! can't act ([`Mob::panda_think`]).
use glam::{DVec3, IVec3};

use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, Spec, every_tick, reduced, spec};
use super::{Mob, MobKind};
use crate::entity::panda::Gene;
use crate::entity::{MobWorld, Rng};
use crate::world::block::Block;

/// The panda's own goals ([`S::Own`]).
pub(crate) const ATTACK: u8 = 0;
pub(crate) const SIT: u8 = 1;
pub(super) const LIE: u8 = 2;
pub(super) const SNEEZE: u8 = 3;
pub(super) const ROLL: u8 = 4;

/// `Panda.registerGoals` (`goals::PANDA` is panic, breed, tempt, the two
/// avoid goals, follow parent, stroll).
pub(super) const PANDA: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(2, MOVE), S::Table(0)),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(every_tick(3, MOVE | LOOK), S::Own(ATTACK)),
    r(spec(4, MOVE | LOOK), S::Table(2)),
    r(spec(6, MOVE), S::Table(3)),
    r(spec(6, MOVE), S::Table(4)),
    r(spec(7, MOVE), S::Own(SIT)),
    r(spec(8, 0), S::Own(LIE)),
    r(spec(8, 0), S::Own(SNEEZE)),
    r(spec(9, LOOK), S::Look(0)),
    r(every_tick(10, MOVE | LOOK), S::Look(1)),
    r(Spec { priority: 12, flags: MOVE | LOOK | JUMP, interruptable: false, every_tick: false }, S::Own(ROLL)),
    r(spec(13, 0), S::Table(5)),
    r(spec(14, MOVE), S::Table(6)),
];

impl Mob {
    fn panda_can_act(&self) -> bool {
        self.panda.as_ref().is_some_and(|s| s.can_act())
    }

    fn panda_lazy(&self) -> bool {
        self.panda.as_ref().is_some_and(|s| s.variant() == Gene::Lazy)
    }

    fn panda_mouth(&self) -> bool {
        self.animal.as_ref().is_some_and(|a| a.mouth.is_some())
    }

    /// `PandaSitGoal`'s and `PandaLieOnBackGoal`'s `canContinueToUse`: out
    /// of water, then (unless lazy) one chance in `reducedTickDelay(600)` to
    /// stop, then one in `reducedTickDelay(2000)`.
    fn panda_keeps_on(&self, rng: &mut Rng) -> bool {
        if self.in_water {
            return false;
        }
        if !self.panda_lazy() && rng.next_int(reduced(600) as u32) == 1 {
            return false;
        }
        rng.next_int(reduced(2000) as u32) != 1
    }

    /// `Panda.tryToSit`: out of water, stop and sit.
    fn panda_try_to_sit(&mut self) {
        if !self.in_water {
            self.stop_navigation();
            if let Some(s) = self.panda.as_mut() {
                s.sitting = true;
            }
        }
    }

    pub(super) fn panda_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, i: u8) -> bool {
        let can_act = self.panda_can_act();
        let Some(s) = self.panda.as_deref() else { return false };
        let (ticks, variant) = (s.ticks, s.variant());
        match i {
            // `PandaAttackGoal.canUse`: `canPerformAction`, then
            // `MeleeAttackGoal.canUse` (at most every 20 ticks: a living
            // target it has a path to or is within reach of).
            ATTACK => {
                if !can_act || s.melee_check.is_some_and(|t| ticks.wrapping_sub(t) < 20) {
                    return false;
                }
                self.panda.as_mut().unwrap().melee_check = Some(ticks);
                let Some(a) = self.panda.as_ref().unwrap().target else { return false };
                let speed = self.goal_speed(f64::from(1.2_f32));
                let reaches = self.walk_to(w, a.pos.floor().as_ivec3(), 0, speed, true);
                reaches || self.panda_in_reach(a.pos, a.shape)
            }
            // `PandaSitGoal.canUse`: past its cooldown, an adult out of water
            // that can act and isn't unhappy, holding food or near some
            // (an edible item in its box grown by 6).
            SIT => {
                ticks >= s.sit_cooldown
                    && !self.baby
                    && !self.in_water
                    && can_act
                    && s.unhappy == 0
                    && (self.panda_mouth() || s.food_near)
            }
            // `PandaLieOnBackGoal.canUse`.
            LIE => {
                s.back_cooldown < ticks
                    && variant == Gene::Lazy
                    && can_act
                    && rng.next_int(reduced(400) as u32) == 1
            }
            // `PandaSneezeGoal.canUse`.
            SNEEZE => {
                self.baby
                    && can_act
                    && (variant == Gene::Weak && rng.next_int(reduced(500) as u32) == 1
                        || rng.next_int(reduced(6000) as u32) == 1)
            }
            // `PandaRollGoal.canUse`: a cub or playful panda on the ground
            // that can act, at an edge ahead, or one chance in
            // `reducedTickDelay(60)` (playful) or `reducedTickDelay(500)`.
            ROLL => {
                if !(self.baby || variant == Gene::Playful) || !self.on_ground || !can_act {
                    return false;
                }
                let d = DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin()));
                let edge = IVec3::new(
                    if d.x.abs() > 0.5 { d.x.signum() as i32 } else { 0 },
                    -1,
                    if d.z.abs() > 0.5 { d.z.signum() as i32 } else { 0 },
                );
                w.block(self.pos.floor().as_ivec3() + edge) == Some(Block::AIR)
                    || variant == Gene::Playful && rng.next_int(reduced(60) as u32) == 1
                    || rng.next_int(reduced(500) as u32) == 1
            }
            _ => false,
        }
    }

    pub(super) fn panda_can_continue(&mut self, rng: &mut Rng, i: u8) -> bool {
        match i {
            // `MeleeAttackGoal.canContinueToUse` (`followingTargetEvenIfNotSeen`):
            // a living target in its home (the upkeep drops one that died,
            // left or can't be attacked).
            ATTACK => self.panda.as_ref().is_some_and(|s| s.target.is_some()),
            SIT | LIE => self.panda_keeps_on(rng),
            // `PandaSneezeGoal` and `PandaRollGoal` run for one update.
            _ => false,
        }
    }

    pub(super) fn panda_start<W: MobWorld + ?Sized>(&mut self, w: &W, i: u8) {
        match i {
            ATTACK => {
                // `MeleeAttackGoal.start`: the path `canUse` found, attack at once.
                self.attack_cooldown = 0.0;
            }
            // `PandaSitGoal.start`: walk to the first edible item in its box
            // grown by 8 at 1.2, or sit with what it holds.
            SIT => {
                if self.panda_mouth() {
                    self.panda_try_to_sit();
                } else if let Some(at) = self.panda.as_ref().and_then(|s| s.food_at) {
                    let speed = self.goal_speed(f64::from(1.2_f32));
                    self.walk_to(w, at.floor().as_ivec3(), 0, speed, false);
                }
                // `cooldown = 0`.
                if let Some(s) = self.panda.as_mut() {
                    s.sit_cooldown = 0;
                }
            }
            LIE => {
                if let Some(s) = self.panda.as_mut() {
                    s.on_back = true;
                    s.back_cooldown = 0;
                }
            }
            // `sneeze(true)`: `Panda.tick` counts it on (a sneeze under way
            // keeps its count).
            SNEEZE => {
                if let Some(s) = self.panda.as_mut().filter(|s| s.sneezing == 0) {
                    s.sneezing = 1;
                }
            }
            // `roll(true)`: `handleRoll`'s first tick pushes it forward and up.
            ROLL => {
                let d = DVec3::new(f64::from(self.yaw.cos()), 0.0, f64::from(self.yaw.sin()));
                let push = if self.baby { 2.0 } else { 4.0 };
                let delta = self.vel.with_y(0.0) + d * push;
                if let Some(s) = self.panda.as_mut() {
                    s.rolling = 1;
                    s.roll_delta = delta;
                }
                self.vel = delta + DVec3::Y * 5.4;
            }
            _ => {}
        }
    }

    pub(super) fn panda_stop(&mut self, rng: &mut Rng, i: u8) {
        match i {
            // `MeleeAttackGoal.stop`.
            ATTACK => self.stop_navigation(),
            // `PandaSitGoal.stop`: drop what it holds and wait 10 to 59
            // seconds (lazy) or 10 to 159; stand up.
            SIT => {
                let lazy = self.panda_lazy();
                let held = self.animal.as_mut().and_then(|a| a.mouth.take());
                let Some(s) = self.panda.as_mut() else { return };
                if let Some(h) = held {
                    s.spit = Some(h);
                    let secs = rng.next_int(if lazy { 50 } else { 150 }) + 10;
                    s.sit_cooldown = s.ticks.saturating_add(secs * 20);
                }
                s.sitting = false;
                s.eating = 0;
            }
            LIE => {
                if let Some(s) = self.panda.as_mut() {
                    s.on_back = false;
                    s.back_cooldown = s.ticks.saturating_add(200);
                }
            }
            _ => {}
        }
    }

    /// `PandaSitGoal.tick`: sit once it holds food.
    pub(super) fn panda_goal_tick(&mut self, i: u8) {
        if i == SIT && !self.panda.as_ref().is_some_and(|s| s.sitting) && self.panda_mouth() {
            self.panda_try_to_sit();
        }
    }

    pub(crate) fn panda_in_reach(&self, pos: DVec3, shape: crate::physics::Shape) -> bool {
        // `Mob.isWithinMeleeAttackRange`: the box grown by
        // `DEFAULT_ATTACK_REACH` (sqrt(2.04) - 0.6) across.
        let reach = 2.0399999618530273_f64.sqrt() - 0.6000000238418579;
        crate::entity::panda::in_box(self.pos, self.shape(), pos, shape, reach, 0.0)
    }

    /// Which own goal holds `MOVE`, if one does.
    pub(crate) fn panda_move_goal(&self) -> Option<u8> {
        let table = super::registered::table(MobKind::Panda)?;
        match table[self.goals.sel.holder(MOVE)?].slot {
            S::Own(i) => Some(i),
            _ => None,
        }
    }
}
