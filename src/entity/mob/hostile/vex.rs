//! v1.2 Track 2b (MOB-02d): the vex's 26.3 goal and target tables on the
//! shared selector (`Vex.registerGoals`), replacing its older selector in
//! `mob::illager` (`illager_think`, `vex_goals`) and the owner's-target
//! copy in the illagers' entity pass:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 0 | `FloatGoal` (every tick) | `JUMP` |
//! | 4 | `VexChargeAttackGoal` (every tick) | `MOVE` |
//! | 8 | `VexRandomMoveGoal` | `MOVE` |
//! | 9 | `LookAtPlayerGoal(Player, 3, 1.0)` | `LOOK` |
//! | 10 | `LookAtPlayerGoal(Mob, 8)` | `LOOK` |
//!
//! Targets: `HurtByTargetGoal(Raider).setAlertOthers()` (1),
//! `VexCopyOwnerTargetGoal` (2, its owner's `getTarget`) and
//! `NearestAttackableTargetGoal<Player>(mustSee)` (3).
//!
//! Both movement goals aim `VexMoveControl` (`illager::State::wanted`),
//! which [`crate::entity::illager::vex_travel`] flies through blocks; the
//! owner link, bound origin and limited life stay the illagers' entity
//! pass's and are saved as before.
use glam::{DVec3, IVec3};

use super::{Foe, Mob, Rng, reduced};
use crate::entity::illager::{self as il, Cue};
use crate::entity::{Ctx, EntityEvent, MobSound, MobWorld};

/// The vex's own goals ([`super::G::Vex`]).
pub(super) const CHARGE: u8 = 0;
pub(super) const RANDOM_MOVE: u8 = 1;

impl Mob {
    /// `getMoveControl().hasWanted()`: its move control has a spot to fly
    /// to (`vex_travel` lets go of it on arrival).
    fn vex_has_wanted(&self) -> bool {
        self.illager.as_ref().is_some_and(|s| s.wanted.is_some())
    }

    fn vex_charging(&self) -> bool {
        self.illager.as_ref().is_some_and(|s| s.charging)
    }

    pub(super) fn vex_can_use(&mut self, ctx: &Ctx, rng: &mut Rng, goal: u8) -> bool {
        match goal {
            // `VexChargeAttackGoal.canUse`: a living target, no wanted spot,
            // a one in `reducedTickDelay(7)` roll, then more than 2 blocks
            // away.
            CHARGE => {
                let Some((_, v)) = self.hostile_view(ctx).filter(|(_, v)| v.alive) else { return false };
                !self.vex_has_wanted()
                    && rng.next_int(reduced(il::VEX_CHARGE_ROLL as i32) as u32) == 0
                    && self.pos.distance_squared(v.pos) > il::VEX_CHARGE_MIN_SQR
            }
            // `VexRandomMoveGoal.canUse`: no wanted spot and the same roll.
            RANDOM_MOVE => !self.vex_has_wanted() && rng.next_int(reduced(7) as u32) == 0,
            _ => false,
        }
    }

    pub(super) fn vex_can_continue(&mut self, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            // A wanted spot, charging, and a living target.
            CHARGE => {
                self.vex_has_wanted() && self.vex_charging() && self.hostile_view(ctx).is_some_and(|(_, v)| v.alive)
            }
            // `VexRandomMoveGoal.canContinueToUse`: false (it runs one tick).
            _ => false,
        }
    }

    pub(super) fn vex_start(&mut self, ctx: &Ctx, goal: u8, events: &mut Vec<EntityEvent>) {
        if goal != CHARGE {
            return;
        }
        // `setWantedPosition(target's eyes, 1.0)`, `setIsCharging(true)`,
        // `VEX_CHARGE`.
        let eye = self.hostile_view(ctx).map(|(_, v)| v.pos + DVec3::Y * v.eye);
        let pos = self.pos;
        if let Some(s) = self.illager.as_mut() {
            if let Some(eye) = eye {
                s.wanted = Some((eye, 1.0));
            }
            s.charging = true;
        }
        events.push(EntityEvent::Sound { sound: MobSound::Illager(Cue::VexCharge), pos });
    }

    pub(super) fn vex_stop(&mut self, goal: u8) {
        // `VexChargeAttackGoal.stop`: `setIsCharging(false)`.
        if goal == CHARGE
            && let Some(s) = self.illager.as_mut()
        {
            s.charging = false;
        }
    }

    pub(super) fn vex_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        goal: u8,
        events: &mut Vec<EntityEvent>,
    ) {
        match goal {
            // `VexChargeAttackGoal.tick`: on touching boxes, `doHurtTarget`
            // and the charge ends; inside 3 blocks it aims at the eyes again.
            CHARGE => {
                let Some((foe, v)) = self.hostile_view(ctx) else { return };
                let (min, max) = self.shape().aabb(self.pos);
                let (tmin, tmax) = v.shape.aabb(v.pos);
                if min.cmplt(tmax).all() && max.cmpgt(tmin).all() {
                    let aim = match foe {
                        Foe::Player(id) => {
                            ctx.players.iter().find(|t| t.id == id).map(super::super::illager::Aim::Player)
                        }
                        Foe::Mob(uid) => Some(super::super::illager::Aim::Mob(uid, v.pos, v.shape, v.eye)),
                    };
                    if let Some(aim) = aim {
                        self.melee_hit(aim, rng, events);
                    }
                    if let Some(s) = self.illager.as_mut() {
                        s.charging = false;
                    }
                } else if self.pos.distance_squared(v.pos) < il::VEX_REAIM_SQR
                    && let Some(s) = self.illager.as_mut()
                {
                    s.wanted = Some((v.pos + DVec3::Y * v.eye, 1.0));
                }
            }
            // `VexRandomMoveGoal.tick`: up to three tries at an empty cell
            // within 7 x 5 x 7 of the bound origin (or its own block), flown
            // to at 0.25; with no target it looks there (180, 20).
            RANDOM_MOVE => {
                let origin = self.illager.as_ref().and_then(|s| s.bound).unwrap_or(self.pos.floor().as_ivec3());
                for _ in 0..3 {
                    let c = origin
                        + IVec3::new(
                            rng.next_int(15) as i32 - 7,
                            rng.next_int(11) as i32 - 5,
                            rng.next_int(15) as i32 - 7,
                        );
                    // `Level.isEmptyBlock` (`isAir`): v1.10 Track 3: outside
                    // the build height Java reads void air, which counts.
                    let outside = !(crate::world::chunk::WORLD_MIN_Y..=319).contains(&c.y);
                    if outside || world.block(c) == Some(crate::world::block::Block::AIR) {
                        let at = c.as_dvec3() + DVec3::splat(0.5);
                        if let Some(s) = self.illager.as_mut() {
                            s.wanted = Some((at, il::VEX_WANDER_SPEED));
                        }
                        if self.hostile_target().is_none() {
                            self.goal_look_at(at, 180.0, 20.0);
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    /// `VexMoveControl.tick`'s turn while it flies to a wanted spot: toward
    /// the target, or with no target along its motion
    /// ([`crate::entity::illager::vex_travel`] moves it). v1.10 Track 3:
    /// Java turns after this tick's acceleration (`setDeltaMovement(…add…)`
    /// first), and not on the tick it arrives (`WAIT`), so the motion read
    /// is the one `vex_travel` is about to give it.
    pub(super) fn vex_move_control(&mut self, ctx: &Ctx) {
        let Some((wanted, speed)) = self.illager.as_ref().and_then(|s| s.wanted) else { return };
        let d = wanted - self.pos;
        let len = d.length();
        if len < il::VEX_BOX_SIZE {
            return;
        }
        let toward = match self.hostile_view(ctx) {
            Some((_, v)) => v.pos - self.pos,
            None => self.vel * il::TICK + d * (speed * il::VEX_ACCELERATION / len),
        };
        if toward.x != 0.0 || toward.z != 0.0 {
            self.yaw = (toward.z as f32).atan2(toward.x as f32);
        }
    }
}
