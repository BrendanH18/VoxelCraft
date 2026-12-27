//! v1.0 second gap round R12d: the witch's own 26.3 attack and drinking,
//! in ticks: `RangedAttackGoal(this, 1.0, 60, 10)`'s timing,
//! `Witch.performRangedAttack` (its aim, potion choice, power and
//! uncertainty) and `Witch.aiStep`'s potion rolls. R12e: its whole goal
//! and target tables on the shared selector (`hostile.rs`): the raider
//! goals it inherits (`LongDistancePatrolGoal`, `ObtainRaidLeaderBannerGoal`,
//! `PathfindToRaidGoal`, `RaiderMoveThroughVillageGoal`, run by R13b's
//! shared raider code, and `RaiderCelebration`), `FloatGoal`, the ranged
//! goal on any target (a raider it heals included), the stroll and looks;
//! targets `HurtByTargetGoal(Raider)`, `NearestHealableRaiderTargetGoal`
//! and `NearestAttackableWitchTargetGoal<Player>`, which can't attack
//! while the heal goal cools down (`Witch.aiStep`).
use glam::DVec3;

use super::{Foe, Mob, MobWorld, Rng, View};
use crate::entity::{Ctx, EntityEvent, MobSound};
use crate::simulation::effects::Effect;

/// `RangedAttackGoal`'s `attackRadius`.
const RADIUS: f64 = 10.0;
/// `attackIntervalMin` and `attackIntervalMax`.
const INTERVAL: i32 = 60;
/// `Witch.rangedAttackUncertainty`.
const UNCERTAINTY: f64 = 8.0;
/// A potion's use duration (`PotionItem.getUseDuration`): 32 ticks.
const DRINK_TICKS: f32 = 32.0 / 20.0;
/// `NearestHealableRaiderTargetGoal.start`: `reducedTickDelay(200)`.
pub(super) const HEAL_COOLDOWN: i32 = 100;

/// The witch's `RangedAttackGoal` and heal-goal state (never saved).
#[derive(Clone, Copy, Debug)]
pub(crate) struct WitchGoals {
    /// `attackTime` and `seeTime`.
    attack_time: i32,
    see_time: i32,
    /// Whether the goal runs (`start` keeps the fields, `stop` resets them).
    running: bool,
    /// `RangedAttackGoal.target`, which the goal keeps while its path runs
    /// after the target selector drops it.
    target: Option<Foe>,
    /// R12e: `NearestHealableRaiderTargetGoal.cooldown`, counted down every
    /// tick by `Witch.aiStep`.
    pub(crate) heal_cooldown: i32,
}

impl Default for WitchGoals {
    fn default() -> Self {
        Self { attack_time: -1, see_time: 0, running: false, target: None, heal_cooldown: 0 }
    }
}

/// What `performRangedAttack` reads of its target.
struct Aim {
    pos: DVec3,
    eye_y: f64,
    /// `getDeltaMovement`, blocks a tick.
    motion: DVec3,
    health: f32,
    slowed: bool,
    poisoned: bool,
    weak: bool,
    raider: bool,
}

impl Mob {
    fn witch_goals(&mut self) -> &mut WitchGoals {
        &mut self.hostile_goals_mut().witch
    }

    /// `RangedAttackGoal.stop`: `seeTime = 0`, `attackTime = -1`.
    pub(crate) fn witch_ranged_stop(&mut self) {
        if self.hostile_goals().is_some_and(|h| h.witch.running) {
            let w = self.witch_goals();
            (w.attack_time, w.see_time, w.running, w.target) = (-1, 0, false, None);
        }
    }

    /// R12e: `Witch.aiStep` before the goals: the heal goal's cooldown
    /// counts down (unbounded, as Java's), then the drinking.
    pub(super) fn witch_ai_step<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) {
        self.witch_goals().heal_cooldown -= 1;
        let target = self.hostile_view(ctx).map(|(_, v)| v.pos);
        self.witch_drink_tick(world, target, rng);
    }

    /// `NearestAttackableWitchTargetGoal.canAttack`: the heal goal's
    /// cooldown is over.
    pub(super) fn witch_can_attack(&self) -> bool {
        self.hostile_goals().is_none_or(|h| h.witch.heal_cooldown <= 0)
    }

    /// `RangedAttackGoal.canUse`: a living target.
    pub(super) fn witch_ranged_can_use(&self, ctx: &Ctx) -> bool {
        self.hostile_view(ctx).is_some_and(|(_, v)| v.alive)
    }

    /// `RangedAttackGoal.canContinueToUse`:
    /// `canUse() || target.isAlive() && !navigation.isDone()`.
    pub(super) fn witch_ranged_can_continue(&self, ctx: &Ctx) -> bool {
        self.witch_ranged_can_use(ctx)
            || self.witch_ranged_view(ctx).is_some_and(|(_, v)| v.alive) && !self.nav.is_done()
    }

    /// The goal's own target: the mob's, or else the player it last was. A
    /// mob it healed or fought is gone from view once it is dropped, which
    /// ends the goal.
    fn witch_ranged_view(&self, ctx: &Ctx) -> Option<(Foe, View)> {
        self.hostile_view(ctx).or_else(|| {
            let Some(foe @ Foe::Player(id)) = self.hostile_goals()?.witch.target else { return None };
            ctx.players.iter().find(|t| t.id == id).map(|t| (foe, super::player_view(t)))
        })
    }

    /// `RangedAttackGoal.tick`, every tick: in sight for 5 ticks within 10
    /// blocks it stops, else it walks at the target (1.0); it looks at the
    /// target; `attackTime` counts down from 60 (set on the first tick) and
    /// at 0, if it sees the target, the witch throws and waits 60 more
    /// (unseen, the count runs past 0 and is set again). R12e: on any
    /// target, a player or a mob.
    pub(super) fn witch_ranged_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((foe, v)) = self.witch_ranged_view(ctx) else { return (None, 0.0) };
        let w = self.witch_goals();
        (w.running, w.target) = (true, Some(foe));
        let d2 = v.pos.distance_squared(self.pos);
        let sees = self.sees_view(world, &v);
        let w = self.witch_goals();
        w.see_time = if sees { w.see_time + 1 } else { 0 };
        let stop = d2 <= RADIUS * RADIUS && w.see_time >= 5;
        let wish = if stop {
            self.stop_navigation();
            (None, 0.0)
        } else {
            let speed = self.goal_speed(1.0);
            (self.pursue(world, v.pos, speed, sees, true, rng), speed)
        };
        let eye = v.pos + DVec3::Y * v.eye;
        self.set_look_at(eye, super::super::head::ATTACK_LOOK, super::super::head::ATTACK_LOOK);
        let w = self.witch_goals();
        w.attack_time -= 1;
        if w.attack_time == 0 {
            if sees {
                let dist = d2.sqrt() / RADIUS;
                let aim = match foe {
                    Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| Aim {
                        pos: t.pos,
                        eye_y: t.pos.y + t.eye_height(),
                        motion: t.vel / crate::knockback::TICK_RATE,
                        health: t.health,
                        slowed: t.has_effect(Effect::Slowness),
                        poisoned: t.has_effect(Effect::Poison),
                        weak: t.has_effect(Effect::Weakness),
                        raider: false,
                    }),
                    Foe::Mob(_) => self.hostile_goals().map(|h| h.extra).map(|x| Aim {
                        pos: v.pos,
                        eye_y: eye.y,
                        motion: x.vel,
                        health: x.health,
                        slowed: x.slowed,
                        poisoned: x.poisoned,
                        weak: x.weak,
                        raider: x.raider,
                    }),
                };
                if let Some(aim) = aim {
                    self.witch_perform_ranged_attack(&aim, rng, events);
                }
                self.witch_goals().attack_time = (dist * 0.0 + f64::from(INTERVAL)).floor() as i32;
            }
        } else if w.attack_time < 0 {
            w.attack_time = INTERVAL;
        }
        wish
    }

    /// `Witch.performRangedAttack`: nothing while drinking; aimed at where
    /// the target will be (its position plus its motion), at its eyes less
    /// 1.1 from the witch's feet, lifted by a fifth of the horizontal
    /// distance. At a raider (R12e) Healing at 4 health or less, else
    /// Regeneration, and the witch drops the target; otherwise Slowness
    /// from 8 blocks on (unless it has it), else Poison at 8 health or more
    /// (unless poisoned), else Weakness a quarter of the time within 3
    /// blocks (unless weak), else Harming; thrown from the witch's eyes
    /// less 0.1 at 0.75 blocks a tick (0.45 within 2 blocks) with an
    /// uncertainty of 8, and the throw sound.
    fn witch_perform_ranged_attack(&mut self, target: &Aim, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        if self.drinking_potion() {
            return;
        }
        let xd = target.pos.x + target.motion.x - self.pos.x;
        let yd = target.eye_y - f64::from(1.1_f32) - self.pos.y;
        let zd = target.pos.z + target.motion.z - self.pos.z;
        let dist = (xd * xd + zd * zd).sqrt();
        let id = if target.raider {
            self.set_hostile_target(None);
            if target.health <= 4.0 { "healing" } else { "regeneration" }
        } else if dist >= 8.0 && !target.slowed {
            "slowness"
        } else if target.health >= 8.0 && !target.poisoned {
            "poison"
        } else if dist <= 3.0 && !target.weak && rng.next_f32() < 0.25 {
            "weakness"
        } else {
            "harming"
        };
        let power = if dist <= 2.0 { f64::from(0.45_f32) } else { f64::from(0.75_f32) };
        let aim = DVec3::new(xd, yd + dist * 0.2, zd).normalize_or(DVec3::X);
        let spread = 0.0172275 * UNCERTAINTY;
        let noisy = aim + DVec3::new(rng.triangle(0.0, spread), rng.triangle(0.0, spread), rng.triangle(0.0, spread));
        let from = DVec3::new(self.pos.x, self.look_eye().y - 0.1, self.pos.z);
        if let Some(potion) = crate::potion::Potion::from_id(id) {
            events.push(EntityEvent::ThrowPotion {
                from,
                vel: noisy * power * crate::knockback::TICK_RATE,
                potion,
                thrower: self.uid,
            });
            // R16c: `performRangedAttack`'s `WITCH_THROW` (1, `0.8 + r × 0.4`).
            let sound = MobSound::Event(crate::event_cues::Cue::WitchThrow);
            events.push(EntityEvent::Sound { sound, pos: self.pos });
        }
        self.attack_anim = 0.35;
    }

    // ------------------------------------------------------------ raider goals

    /// A raider's state, when it has one (illagers, ravagers, raid witches).
    fn raider_state(&self) -> Option<&crate::entity::illager::Raider> {
        self.illager.as_ref().map(|s| &s.raider)
    }

    /// `ObtainRaidLeaderBannerGoal.canUse`: no controlling passenger, and the
    /// banner the raid tick found.
    pub(super) fn raid_banner_can_use(&self) -> bool {
        !self.head.carrying_mob && self.raider_state().is_some_and(|r| r.banner_target.is_some())
    }

    /// `PathfindToRaidGoal.canUse`: no target, no controlling passenger, in a
    /// raid, away from its village.
    pub(super) fn raid_pathfind_can_use(&self) -> bool {
        !self.head.carrying_mob
            && self.hostile_target().is_none()
            && self.raider_state().is_some_and(|r| r.raid_center.is_some() && !r.in_village)
    }

    /// `RaiderMoveThroughVillageGoal.canUse` as R13b's raid tick offers it:
    /// no target, no controlling passenger, a home to walk to or homes to
    /// draw from.
    pub(super) fn raid_village_can_use(&self) -> bool {
        !self.head.carrying_mob
            && self.hostile_target().is_none()
            && self.raider_state().is_some_and(|r| r.village_target.is_some() || !r.village_near.is_empty())
    }

    /// `LongDistancePatrolGoal.canUse`: no controlling passenger, patrolling
    /// with a target, no cooldown, outside a raid, nothing targeted.
    pub(super) fn patrol_can_use(&self) -> bool {
        !self.head.carrying_mob
            && self.hostile_target().is_none()
            && self
                .raider_state()
                .is_some_and(|r| r.patrolling && r.patrol_target.is_some() && r.patrol_cooldown == 0 && !r.raid_active)
    }

    /// `RaiderCelebration.canUse`: alive, no target, its raid lost.
    pub(super) fn celebrate_can_use(&self) -> bool {
        self.alive() && self.hostile_target().is_none() && self.raider_state().is_some_and(|r| r.raid_lost)
    }

    /// Follow the active navigation path on non-full ticks for a running
    /// raider movement goal (`requiresUpdateEveryTick == false`).
    pub(super) fn raider_move_walk<W: MobWorld + ?Sized>(&mut self, world: &W, g: super::G) -> (Option<DVec3>, f64) {
        if self.nav.is_done() {
            return (None, 0.0);
        }
        let speed_mod = match g {
            super::G::RaidBanner => crate::entity::raid::BANNER_WALK_SPEED,
            super::G::RaidPathfind => 1.0,
            super::G::RaidVillage => crate::entity::raid::VILLAGE_WALK_SPEED,
            super::G::Patrol => {
                if self.raider_state().is_some_and(|r| r.patrol_leader) {
                    crate::entity::raid::PATROL_LEADER_SPEED
                } else {
                    crate::entity::raid::PATROL_SPEED
                }
            }
            _ => return (None, 0.0),
        };
        let speed = self.goal_speed(speed_mod);
        (self.follow_path(world, speed, false), speed)
    }

    /// The raider goals' ticks, through R13b's shared raider code.
    pub(super) fn raid_banner_tick<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) -> (Option<DVec3>, f64) {
        let Some(banner) = self.raider_state().and_then(|r| r.banner_target) else { return (None, 0.0) };
        self.stop_village_walk();
        let speed = self.goal_speed(crate::entity::raid::BANNER_WALK_SPEED);
        (self.pursue(world, banner, speed, true, false, rng), speed)
    }

    pub(super) fn raid_pathfind_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> (Option<DVec3>, f64) {
        let Some(center) = self.raider_state().and_then(|r| r.raid_center) else { return (None, 0.0) };
        self.stop_village_walk();
        let speed = self.goal_speed(1.0);
        match self.raid_step_toward(world, ctx, center, rng) {
            Some(goal) => (self.pursue(world, goal, speed, true, false, rng), speed),
            None => (None, 0.0),
        }
    }

    pub(super) fn raid_village_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> (Option<DVec3>, f64) {
        self.village_walk(world, ctx, rng).unwrap_or((None, 0.0))
    }

    pub(super) fn patrol_tick<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) -> (Option<DVec3>, f64) {
        self.patrol_goal(world, rng).unwrap_or((None, 0.0))
    }

    /// `RaiderCelebration.tick` on the selector's full updates: its
    /// `getCelebrateSound` one time in `adjustedTickDelay(100)`, a jump one
    /// time in `adjustedTickDelay(50)` when not riding. v1.2 Track 1: each
    /// raider kind's own sound.
    pub(super) fn celebrate_tick(&mut self, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        if rng.next_int(super::reduced(100) as u32) == 0 {
            let sound = self.celebrate_sound();
            events.push(EntityEvent::Sound { sound, pos: self.pos });
        }
        if self.riding.is_none() && rng.next_int(super::reduced(50) as u32) == 0 {
            self.jump = true;
        }
    }

    /// `Witch.aiStep`'s drinking, each tick: a drink finishes after the
    /// potion's 32 ticks and applies its effects; otherwise, in order, each
    /// with its own roll: Water Breathing (15%) with its eyes in water,
    /// Fire Resistance (15%) while burning, Healing (5%) while hurt,
    /// Swiftness (half the time) with a target more than 11 blocks away.
    /// Returns whether it is drinking (`SPEED_MODIFIER_DRINKING`, -0.25,
    /// takes its whole 0.25 speed).
    pub(crate) fn witch_drink_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        target: Option<DVec3>,
        rng: &mut Rng,
    ) -> bool {
        if self.drink_left > 0.0 {
            self.drink_left -= 0.05;
            if self.drink_left <= 1e-6 {
                self.drink_left = 0.0;
                if let Some(potion) = crate::potion::Potion::from_id(self.drinking) {
                    for (effect, amplifier, ticks) in potion.effects() {
                        let outcome = self.effects.add(effect, amplifier, ticks);
                        self.health = (self.health + outcome.heal).min(self.own_max_health());
                    }
                }
            }
            return self.drink_left > 0.0;
        }
        let eye_in_water = world.block(self.look_eye().floor().as_ivec3()).is_some_and(|b| b.holds_water());
        let drink = if rng.next_f32() < 0.15 && eye_in_water && !self.effects.has(Effect::WaterBreathing) {
            "water_breathing"
        } else if rng.next_f32() < 0.15 && self.burning && !self.effects.has(Effect::FireResistance) {
            "fire_resistance"
        } else if rng.next_f32() < 0.05 && self.health < self.own_max_health() {
            "healing"
        } else if rng.next_f32() < 0.5
            && target.is_some_and(|t| t.distance_squared(self.pos) > 121.0)
            && !self.effects.has(Effect::Speed)
        {
            "swiftness"
        } else {
            return false;
        };
        self.drink_left = DRINK_TICKS;
        self.drinking = drink;
        // R16c: `Witch.aiStep`'s `WITCH_DRINK` (1, `0.8 + r × 0.4`) as it starts.
        self.cry_after = Some(MobSound::Event(crate::event_cues::Cue::WitchDrink));
        true
    }
}
