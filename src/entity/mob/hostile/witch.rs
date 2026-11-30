//! v1.0 second gap round R12d: the witch's own 26.3 attack and drinking,
//! in ticks: `RangedAttackGoal(this, 1.0, 60, 10)`'s timing,
//! `Witch.performRangedAttack` (its aim, potion choice, power and
//! uncertainty) and `Witch.aiStep`'s potion rolls. Its goal and target
//! tables keep their scheduling (the raider goals are R13's shared
//! raider code).
use glam::DVec3;

use super::{Mob, MobWorld, Rng};
use crate::entity::{EntityEvent, MobSound, Target};
use crate::simulation::effects::Effect;

/// `RangedAttackGoal`'s `attackRadius`.
const RADIUS: f64 = 10.0;
/// `attackIntervalMin` and `attackIntervalMax`.
const INTERVAL: i32 = 60;
/// `Witch.rangedAttackUncertainty`.
const UNCERTAINTY: f64 = 8.0;
/// A potion's use duration (`PotionItem.getUseDuration`): 32 ticks.
const DRINK_TICKS: f32 = 32.0 / 20.0;

/// The witch's `RangedAttackGoal` state (never saved).
#[derive(Clone, Copy, Debug)]
pub(crate) struct WitchGoals {
    /// `attackTime` and `seeTime`.
    attack_time: i32,
    see_time: i32,
    /// Whether the goal runs (`start` keeps the fields, `stop` resets them).
    running: bool,
}

impl Default for WitchGoals {
    fn default() -> Self {
        Self { attack_time: -1, see_time: 0, running: false }
    }
}

impl Mob {
    fn witch_goals(&mut self) -> &mut WitchGoals {
        &mut self.hostile_goals_mut().witch
    }

    /// `RangedAttackGoal.stop`: `seeTime = 0`, `attackTime = -1`.
    pub(crate) fn witch_ranged_stop(&mut self) {
        if self.hostile_goals().is_some_and(|h| h.witch.running) {
            *self.witch_goals() = WitchGoals::default();
        }
    }

    /// `RangedAttackGoal.tick`, every tick: in sight for 5 ticks within 10
    /// blocks it stops, else it walks at the target (1.0); it looks at the
    /// target; `attackTime` counts down from 60 (set on the first tick) and
    /// at 0, if it sees the target, the witch throws and waits 60 more
    /// (unseen, the count runs past 0 and is set again).
    pub(crate) fn witch_ranged_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        target: &Target,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        self.witch_goals().running = true;
        let d2 = target.pos.distance_squared(self.pos);
        let sees = super::super::line_of_sight(world, self.look_eye(), target.eye());
        let w = self.witch_goals();
        w.see_time = if sees { w.see_time + 1 } else { 0 };
        let stop = d2 <= RADIUS * RADIUS && w.see_time >= 5;
        let wish = if stop {
            self.stop_navigation();
            (None, 0.0)
        } else {
            let speed = self.goal_speed(1.0);
            (self.pursue(world, target.pos, speed, sees, true, rng), speed)
        };
        self.set_look_at(target.eye(), super::super::head::ATTACK_LOOK, super::super::head::ATTACK_LOOK);
        let w = self.witch_goals();
        w.attack_time -= 1;
        if w.attack_time == 0 {
            if sees {
                let dist = d2.sqrt() / RADIUS;
                self.witch_perform_ranged_attack(target, rng, events);
                self.witch_goals().attack_time = (dist * 0.0 + f64::from(INTERVAL)).floor() as i32;
            }
        } else if w.attack_time < 0 {
            w.attack_time = INTERVAL;
        }
        wish
    }

    /// `Witch.performRangedAttack` on a player: nothing while drinking;
    /// aimed at where the player will be (its position plus its motion), at
    /// its eyes less 1.1 from the witch's feet, lifted by a fifth of the
    /// horizontal distance; Slowness from 8 blocks on (unless it has it),
    /// else Poison at 8 health or more (unless poisoned), else Weakness a
    /// quarter of the time within 3 blocks (unless weak), else Harming;
    /// thrown from the witch's eyes less 0.1 at 0.75 blocks a tick (0.45
    /// within 2 blocks) with an uncertainty of 8, and the throw sound.
    fn witch_perform_ranged_attack(&mut self, target: &Target, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        if self.drinking_potion() {
            return;
        }
        let motion = target.vel / crate::knockback::TICK_RATE;
        let xd = target.pos.x + motion.x - self.pos.x;
        let yd = target.pos.y + target.eye_height() - f64::from(1.1_f32) - self.pos.y;
        let zd = target.pos.z + motion.z - self.pos.z;
        let dist = (xd * xd + zd * zd).sqrt();
        let id = if dist >= 8.0 && !target.has_effect(Effect::Slowness) {
            "slowness"
        } else if target.health >= 8.0 && !target.has_effect(Effect::Poison) {
            "poison"
        } else if dist <= 3.0 && !target.has_effect(Effect::Weakness) && rng.next_f32() < 0.25 {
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
                        self.health = (self.health + outcome.heal).min(self.kind.max_health());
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
        } else if rng.next_f32() < 0.05 && self.health < self.kind.max_health() {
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
