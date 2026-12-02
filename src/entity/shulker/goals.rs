//! v1.2 Track 2b (MOB-02d): the shulker's 26.3 goal and target tables on
//! the shared selector (`Shulker.registerGoals`, listed in
//! `mob::hostile`), replacing the older `shulker_goals` pass:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 1 | `LookAtPlayerGoal(Player, 8, 0.02, onlyHorizontal)` | `LOOK` |
//! | 4 | `ShulkerAttackGoal` (every tick) | `MOVE`, `LOOK` |
//! | 7 | `ShulkerPeekGoal` | – |
//! | 8 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//!
//! Targets: `HurtByTargetGoal(this, getClass()).setAlertOthers()` (1, a
//! player or a mob; other shulkers' hits ignored), `ShulkerNearestAttackGoal`
//! (2, `<Player>(mustSee)`; Java's `findTarget` takes players through
//! `getNearestPlayer`, which never reads the goal's flattened search box)
//! and `ShulkerDefenseAttackGoal` (3, only on a scoreboard team, which the
//! game doesn't have).
//!
//! The shulker's selectors run in [`Entities::shulker_upkeep`]'s ticks,
//! which spawn the bullets the attack goal fires and post the lid's game
//! events.
use glam::DVec3;

use super::{Cue, State, can_stay_at, cell};
use crate::entity::mob::goals::Foe;
use crate::entity::{Ctx, EntityEvent, Mob, MobSound, MobWorld, Rng};
use crate::simulation::difficulty::Difficulty;
use crate::world::vibration::GameEvent;

/// The shulker's own goals (`mob::hostile::G::Shulker`).
pub(crate) const ATTACK_GOAL: u8 = 0;
pub(crate) const PEEK_GOAL: u8 = 1;

/// `Goal.reducedTickDelay`.
fn reduced(ticks: i32) -> i32 {
    crate::entity::mob::selector::reduced(ticks)
}

impl Mob {
    fn shulker_state(&mut self) -> &mut State {
        self.shulker.as_mut().expect("a shulker")
    }

    fn peaceful(&self) -> bool {
        self.difficulty == Difficulty::Peaceful
    }

    /// `setRawPeekAmount`: the open or close sound and game event every
    /// time it is called (the armor follows `peek`).
    pub(crate) fn shulker_set_raw_peek(&mut self, amount: u8, events: &mut Vec<EntityEvent>) {
        let at = self.pos + DVec3::Y * 0.5;
        let s = self.shulker_state();
        s.peek = amount;
        let (cue, event) =
            if amount == 0 { (Cue::Close, GameEvent::ContainerClose) } else { (Cue::Open, GameEvent::ContainerOpen) };
        s.lid_events.push(event);
        events.push(EntityEvent::Sound { sound: MobSound::Shulker(cue), pos: at });
    }

    pub(crate) fn shulker_goal_can_use<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        goal: u8,
    ) -> bool {
        match goal {
            // `ShulkerAttackGoal.canUse`: a living target, not Peaceful.
            ATTACK_GOAL => !self.peaceful() && self.hostile_view(ctx).is_some_and(|(_, v)| v.alive),
            // `ShulkerPeekGoal.canUse`: no target, a one in
            // `reducedTickDelay(40)` roll, and it can stay where it is.
            PEEK_GOAL => {
                let attach = self.shulker.as_ref().map(|s| s.attach);
                self.hostile_target().is_none()
                    && rng.next_int(reduced(40) as u32) == 0
                    && attach.is_some_and(|a| can_stay_at(world, cell(self.pos), a))
            }
            _ => false,
        }
    }

    pub(crate) fn shulker_goal_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            ATTACK_GOAL => self.shulker_goal_can_use_target(ctx),
            // `getTarget() == null && peekTime > 0`.
            PEEK_GOAL => self.hostile_target().is_none() && self.shulker.as_ref().is_some_and(|s| s.peek_time > 0),
            _ => false,
        }
    }

    fn shulker_goal_can_use_target(&self, ctx: &Ctx) -> bool {
        !self.peaceful() && self.hostile_view(ctx).is_some_and(|(_, v)| v.alive)
    }

    pub(crate) fn shulker_goal_start(&mut self, rng: &mut Rng, goal: u8, events: &mut Vec<EntityEvent>) {
        match goal {
            // `attackTime = 20`, `setRawPeekAmount(100)`.
            ATTACK_GOAL => {
                self.shulker_state().attack_time = 20;
                self.shulker_set_raw_peek(100, events);
            }
            // `peekTime = adjustedTickDelay(20 * (1 + nextInt(3)))` (full
            // updates, it doesn't tick every tick), `setRawPeekAmount(30)`.
            PEEK_GOAL => {
                let time = reduced(20 * (1 + rng.next_int(3) as i32));
                self.shulker_state().peek_time = time;
                self.shulker_set_raw_peek(30, events);
            }
            _ => {}
        }
    }

    pub(crate) fn shulker_goal_stop(&mut self, goal: u8, events: &mut Vec<EntityEvent>) {
        match goal {
            // `setRawPeekAmount(0)`.
            ATTACK_GOAL => self.shulker_set_raw_peek(0, events),
            // With no target, `setRawPeekAmount(0)`.
            PEEK_GOAL if self.hostile_target().is_none() => self.shulker_set_raw_peek(0, events),
            _ => {}
        }
    }

    pub(crate) fn shulker_goal_tick(&mut self, ctx: &Ctx, rng: &mut Rng, goal: u8) {
        match goal {
            // `ShulkerAttackGoal.tick`, every tick (not in Peaceful): count
            // down; look at the target (180, 180); within 20 blocks shoot
            // when the count runs out (20 + `nextInt(10) * 20 / 2` ticks to
            // the next), farther drop the target.
            ATTACK_GOAL => {
                if self.peaceful() {
                    return;
                }
                self.shulker_state().attack_time -= 1;
                let Some((foe, v)) = self.hostile_view(ctx) else { return };
                self.set_look_at(v.pos + DVec3::Y * v.eye, 180.0, 180.0);
                if self.pos.distance_squared(v.pos) < 400.0 {
                    let s = self.shulker_state();
                    if s.attack_time <= 0 {
                        s.attack_time = 20 + rng.next_int(10) as i32 * 20 / 2;
                        s.shot = Some((foe, v.pos, v.shape.height));
                    }
                } else {
                    self.set_hostile_target(None);
                }
            }
            // `peekTime--`.
            PEEK_GOAL => self.shulker_state().peek_time -= 1,
            _ => {}
        }
    }

    /// The bullet the attack goal fired this tick: its target, where it
    /// stands and its height.
    pub(crate) fn take_shulker_shot(&mut self) -> Option<(Foe, DVec3, f64)> {
        self.shulker.as_mut().and_then(|s| s.shot.take())
    }
}
