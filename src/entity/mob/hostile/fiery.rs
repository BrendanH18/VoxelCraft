//! v1.0 second gap round R12d: blazes' and ghasts' 26.3 goal and target
//! tables on the shared selector, their goals' bodies ported in ticks
//! (they ran outside a selector on seconds-based timers before):
//!
//! | Blaze | Ghast | Goal | Flags |
//! | --- | --- | --- | --- |
//! | 4 | – | `BlazeAttackGoal` (every tick) | `MOVE`, `LOOK` |
//! | 5 | – | `MoveTowardsRestrictionGoal(1.0)` | `MOVE` |
//! | 7 | – | `WaterAvoidingRandomStrollGoal(1.0, 0.0)` | `MOVE` |
//! | 8 | – | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 8 | – | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//! | – | 5 | `RandomFloatAroundGoal` | `MOVE` |
//! | – | 7 | `GhastLookGoal` (every tick) | `LOOK` |
//! | – | 7 | `GhastShootFireballGoal` (every tick) | – |
//!
//! Targets: the blaze's `HurtByTargetGoal().setAlertOthers()` (1) and
//! `NearestAttackableTargetGoal<Player>(mustSee)` (2); the ghast's
//! `NearestAttackableTargetGoal<Player>(10, mustSee)` within 4 blocks up or
//! down (1).
use glam::DVec3;

use super::{Foe, Mob, MobWorld, Rng};
use crate::entity::{Ctx, EntityEvent, MobSound};

/// The blaze's and ghast's goal state (never saved).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FieryGoals {
    /// `BlazeAttackGoal.attackStep`, `attackTime` and `lastSeen`.
    attack_step: i32,
    attack_time: i32,
    last_seen: i32,
    /// `Blaze.nextHeightOffsetChangeTick`.
    next_offset: i32,
    /// `GhastShootFireballGoal.chargeTime`.
    charge_time: i32,
}

impl Mob {
    fn fiery(&mut self) -> &mut FieryGoals {
        &mut self.hostile_goals_mut().fiery
    }

    /// `BlazeAttackGoal.canUse`: a living target it can attack.
    pub(super) fn blaze_attack_can_use(&self, ctx: &Ctx) -> bool {
        self.hostile_view(ctx).is_some_and(|(_, v)| v.alive)
    }

    /// `start`: `attackStep = 0`.
    pub(super) fn blaze_attack_start(&mut self) {
        self.fiery().attack_step = 0;
    }

    /// `stop`: no longer charged; `lastSeen = 0`.
    pub(super) fn blaze_attack_stop(&mut self) {
        self.charged = false;
        self.fiery().last_seen = 0;
    }

    /// `BlazeAttackGoal.tick`: within 2 blocks and in sight it hits every
    /// 20 ticks and heads for the target; within its follow range and in
    /// sight it charges for 60 ticks, fires three small fireballs 6 ticks
    /// apart with Java's spread, rests 100 ticks, and looks at the target;
    /// otherwise, seen within the last 5 ticks, it heads for the target.
    pub(super) fn blaze_attack_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        self.fiery().attack_time -= 1;
        let Some((foe, v)) = self.hostile_view(ctx) else { return (None, 0.0) };
        let sees = self.sees_view(world, &v);
        let f = self.fiery();
        f.last_seen = if sees { 0 } else { f.last_seen + 1 };
        let to = v.pos - self.pos;
        let d2 = to.length_squared();
        // `MoveControl.setWantedPosition(target, 1.0)`: straight at it.
        let toward = |m: &Mob| (Some(to.with_y(0.0).normalize_or(DVec3::X)), m.goal_speed(1.0));
        if d2 < 4.0 {
            if !sees {
                return (None, 0.0);
            }
            if self.fiery().attack_time <= 0 {
                self.fiery().attack_time = 20;
                self.attack_cooldown = 1.0;
                let dir = to.with_y(0.0).normalize_or(DVec3::X);
                match foe {
                    Foe::Player(id) => {
                        if let Some(t) = ctx.players.iter().find(|t| t.id == id) {
                            self.hostile_melee_hit(t, dir, rng, events);
                        }
                    }
                    Foe::Mob(target) => {
                        self.attack_anim = 0.35;
                        let (damage, _) = self.melee_attack();
                        events.push(EntityEvent::MobHit {
                            target,
                            attacker: self.uid,
                            damage,
                            knockback: dir * 4.0 + DVec3::Y * 2.0,
                            melee: true,
                        });
                    }
                }
            }
            return toward(self);
        }
        let range = self.follow_range();
        if d2 < range * range && sees {
            if self.fiery().attack_time <= 0 {
                let f = self.fiery();
                f.attack_step += 1;
                match f.attack_step {
                    1 => {
                        f.attack_time = 60;
                        self.charged = true;
                    }
                    2..=4 => f.attack_time = 6,
                    _ => {
                        f.attack_time = 100;
                        f.attack_step = 0;
                        self.charged = false;
                    }
                }
                if self.fiery().attack_step > 1 {
                    let mid = self.pos.y + self.shape().height * 0.5;
                    let (xd, yd, zd) = (to.x, v.pos.y + v.shape.height * 0.5 - mid, to.z);
                    let sqd = d2.sqrt().sqrt() * 0.5;
                    let dir = DVec3::new(rng.triangle(xd, 2.297 * sqd), yd, rng.triangle(zd, 2.297 * sqd))
                        .normalize_or(DVec3::X);
                    // Level event 1018 (the blaze's shoot sound).
                    events.push(EntityEvent::Sound { sound: MobSound::Fireball, pos: self.look_eye() });
                    let from = DVec3::new(self.pos.x, mid + 0.5, self.pos.z);
                    events.push(EntityEvent::Fireball { from, dir, large: false, shooter: self.uid });
                }
            }
            self.set_look_at(v.pos + DVec3::Y * v.eye, 10.0, 10.0);
            return (None, 0.0);
        }
        if self.fiery().last_seen < 5 {
            return toward(self);
        }
        (None, 0.0)
    }

    /// `Blaze.customServerAiStep` after the goals: a new
    /// `allowedHeightOffset` (`triangle(0.5, 6.891)`) every 100 ticks, and
    /// it rises while its target's eyes are higher than its own by more
    /// than that.
    pub(super) fn blaze_custom_ai(&mut self, ctx: &Ctx, rng: &mut Rng) {
        let f = self.fiery();
        f.next_offset -= 1;
        if f.next_offset <= 0 {
            f.next_offset = 100;
            self.height_offset = rng.triangle(0.5, 6.891) as f32;
        }
        let eye = self.look_eye().y;
        self.lift = self
            .hostile_view(ctx)
            .is_some_and(|(_, v)| v.alive && v.pos.y + v.eye > eye + f64::from(self.height_offset));
    }

    /// `Blaze.aiStep`: one tick in 24 the client plays `BLAZE_BURN` half a
    /// block off its feet (`1 + r`, `0.3 + r × 0.7`), from its own sound
    /// stream.
    pub(super) fn blaze_burn_sound(&mut self, events: &mut Vec<EntityEvent>) {
        if self.sound_roll(24) == 0 {
            let sound = MobSound::Event(crate::event_cues::Cue::BlazeBurn);
            events.push(EntityEvent::Sound { sound, pos: self.pos + DVec3::splat(0.5) });
        }
    }

    /// `MoveTowardsRestrictionGoal.canUse`: outside its home, a
    /// `DefaultRandomPos.getPosTowards(16, 7, home's bottom centre, PI/2)`
    /// spot it can path to (`start` walks it at 1.0). A blaze has a home
    /// only if something restricted it.
    pub(super) fn towards_home_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        let Some((home, _)) = self.restrict else { return false };
        if self.within_home(self.pos.floor().as_ivec3()) {
            return false;
        }
        let toward = home.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let speed = self.goal_speed(1.0);
        self.pos_towards(world, ctx, rng, 16, 7, toward, std::f64::consts::FRAC_PI_2)
            .is_some_and(|goal| self.walk_to(world, goal, 1, speed, false))
    }

    /// `RandomFloatAroundGoal.canUse`: no wanted position, or one within a
    /// block or past 60.
    pub(super) fn ghast_float_can_use(&self) -> bool {
        self.move_ctl.wanted.is_none_or(|w| {
            let dd = w.distance_squared(self.pos);
            !(1.0..=3600.0).contains(&dd)
        })
    }

    /// `GhastLookGoal.tick` (`Ghast.faceMovementDirection`): toward a
    /// target within 64 blocks, else along its movement (the move tick
    /// turns it).
    pub(super) fn ghast_look_tick(&mut self, ctx: &Ctx) {
        let target = self.hostile_view(ctx).map(|(_, v)| v.pos);
        match target {
            Some(at) if at.distance_squared(self.pos) < 4096.0 => {
                let to = at - self.pos;
                self.yaw = (to.z as f32).atan2(to.x as f32);
                self.move_ctl.look = Some(at);
            }
            Some(_) => {}
            None => self.move_ctl.look = None,
        }
    }

    /// `GhastShootFireballGoal.start`: `chargeTime = 0`.
    pub(super) fn ghast_shoot_start(&mut self) {
        self.fiery().charge_time = 0;
    }

    /// `stop`: no longer charging.
    pub(super) fn ghast_shoot_stop(&mut self) {
        self.charged = false;
        self.move_ctl.look = None;
    }

    /// `GhastShootFireballGoal.tick`: in sight within 64 blocks it charges,
    /// warns at 10 ticks (level event 1015) and fires at 20 from 4 blocks in
    /// front of it (1016), then waits 40 ticks; out of sight the charge
    /// drains.
    pub(super) fn ghast_shoot_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        let Some((_, v)) = self.hostile_view(ctx) else { return };
        let mid = self.pos + DVec3::Y * (self.shape().height * 0.5);
        let target_mid = v.pos + DVec3::Y * (v.shape.height * 0.5);
        let close = v.pos.distance_squared(self.pos) < 4096.0;
        if close && super::super::line_of_sight(world, self.look_eye(), v.pos + DVec3::Y * v.eye) {
            let f = self.fiery();
            f.charge_time += 1;
            let charge = f.charge_time;
            // R16c: level events 1015 (`GHAST_WARN`) and 1016 (`GHAST_SHOOT`)
            // at the ghast's block, volume 10.
            let block = self.pos.floor() + DVec3::splat(0.5);
            if charge == 10 {
                let sound = MobSound::Event(crate::event_cues::Cue::GhastWarn);
                events.push(EntityEvent::Sound { sound, pos: block });
            }
            if charge == 20 {
                let view = super::super::yaw_dir(self.yaw);
                let from = DVec3::new(self.pos.x + view.x * 4.0, mid.y + 0.5, self.pos.z + view.z * 4.0);
                let aim = DVec3::new(v.pos.x - from.x, target_mid.y - (0.5 + mid.y), v.pos.z - from.z);
                let sound = MobSound::Event(crate::event_cues::Cue::GhastShoot);
                events.push(EntityEvent::Sound { sound, pos: block });
                events.push(EntityEvent::Fireball {
                    from,
                    dir: aim.normalize_or(view),
                    large: true,
                    shooter: self.uid,
                });
                self.fiery().charge_time = -40;
            }
        } else if self.fiery().charge_time > 0 {
            self.fiery().charge_time -= 1;
        }
        self.charged = self.fiery().charge_time > 10;
    }
}
