//! v1.14 Track 12: what the textured land and air mobs do within the second
//! between two full looks. Java's client gets such a state the tick it
//! changes and counts it itself; a guest's copy runs no mob code, so the
//! host sends the counts with every pose while something is going on:
//! `act`, a short list of the kind's own numbers, and `air` for a mob off
//! the ground. As with the other appearance fields, a pose without them
//! means that it is over, or that it stands.

use crate::entity::{Mob, MobKind, armadillo, fox, sniffer};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

/// Whether the kind's pose or its animations ask if it is on the ground:
/// wings that fold, legs that tuck, a hop, a turtle's walk.
fn asks_the_ground(kind: MobKind) -> bool {
    use MobKind as K;
    matches!(kind, K::Parrot | K::Bee | K::Chicken | K::Rabbit | K::Turtle | K::Axolotl)
}

/// A head tilt or crouch smaller than this is over: `interestedAngle` only
/// ever nears 0.
const STILL: f32 = 1e-3;

/// A list of flags as one number, and back.
fn bits(flags: &[bool]) -> u32 {
    flags.iter().enumerate().fold(0, |n, (i, &on)| n | u32::from(on) << i)
}

impl Mob {
    pub(super) fn write_acts(&self, v: &mut Value) {
        if asks_the_ground(self.kind) && !self.on_ground {
            v["air"] = json!(true);
        }
        if let Some(s) = &self.panda {
            let flags = bits(&[s.sitting, s.scared, s.on_back]);
            if flags != 0 || s.rolling > 0 || s.sneezing > 0 || s.eating > 0 || s.unhappy > 0 {
                v["act"] = json!([flags, s.rolling, s.sneezing, s.eating, s.unhappy]);
            }
        } else if let Some(s) = &self.polar_bear {
            if s.standing || s.animation > 0.0 {
                v["act"] = json!([bits(&[s.standing]), s.animation]);
            }
        } else if let Some(s) = &self.armadillo {
            if s.pose != armadillo::IDLE || s.peeking > 0 {
                v["act"] = json!([s.pose, s.pose_ticks, s.peeking]);
            }
        } else if let Some(s) = &self.sniffer {
            if s.pose != sniffer::IDLE {
                v["act"] = json!([s.pose, s.elapsed]);
            }
        } else if let Some(s) = &self.fox {
            let flags = bits(&[s.sitting, s.crouching, s.interested, s.pouncing, s.faceplanted, s.defending]);
            // The crouch and the head tilt with the tick before's, which
            // the frames between two ticks ease from.
            let eased = [s.crouch_amount_o, s.crouch_amount, s.interested_angle_o, s.interested_angle];
            if flags != 0 || eased.iter().any(|&e| e > STILL) {
                v["act"] = json!([flags, eased[0], eased[1], eased[2], eased[3]]);
            }
        } else if let Some(s) = self.animal.as_ref().filter(|s| self.kind == MobKind::Wolf && s.wet) {
            // Java's client wets and dries its own (`Wolf.tick`).
            v["act"] = json!([bits(&[s.wet, s.shaking]), s.shake]);
        } else if let Some(s) = self.animal.as_ref().filter(|s| self.kind == MobKind::Sheep && s.grazing > 0.0) {
            v["act"] = json!([0, s.grazing]);
        }
    }

    pub(super) fn apply_acts(&mut self, v: &Value) {
        if asks_the_ground(self.kind) {
            self.on_ground = v["air"] != true;
        }
        // Each number within what the host's own state can reach.
        let act = &v["act"];
        let count = |i: usize, max: u16| act[i].as_u64().unwrap_or(0).min(u64::from(max)) as u16;
        let eased = |i: usize, max: f32| act[i].as_f64().unwrap_or(0.0).clamp(0.0, f64::from(max)) as f32;
        let flag = |i: u16| count(0, u16::MAX) >> i & 1 != 0;
        if let Some(s) = &mut self.panda {
            (s.sitting, s.scared, s.on_back) = (flag(0), flag(1), flag(2));
            (s.rolling, s.sneezing) = (count(1, 32) as u8, count(2, 21) as u8);
            (s.eating, s.unhappy) = (count(3, u16::MAX), count(4, 32) as u8);
        } else if let Some(s) = &mut self.polar_bear {
            (s.standing, s.animation) = (flag(0), eased(1, 6.0));
        } else if let Some(s) = &mut self.armadillo {
            (s.pose, s.pose_ticks) = (count(0, armadillo::UNROLLING.into()) as u8, count(1, u16::MAX));
            s.peeking = count(2, 50) as u8;
        } else if let Some(s) = &mut self.sniffer {
            (s.pose, s.elapsed) = (count(0, sniffer::RISING.into()) as u8, count(1, 600));
        } else if let Some(s) = &mut self.fox {
            (s.sitting, s.crouching, s.interested) = (flag(0), flag(1), flag(2));
            (s.pouncing, s.faceplanted, s.defending) = (flag(3), flag(4), flag(5));
            let most = fox::MAX_CROUCH_AMOUNT;
            (s.crouch_amount_o, s.crouch_amount) = (eased(1, most), eased(2, most));
            (s.interested_angle_o, s.interested_angle) = (eased(3, 1.0), eased(4, 1.0));
        } else if let Some(s) = self.animal.as_mut().filter(|_| self.kind == MobKind::Wolf) {
            (s.wet, s.shaking, s.shake) = (flag(0), flag(1), eased(1, 2.0));
        } else if let Some(s) = self.animal.as_mut().filter(|_| self.kind == MobKind::Sheep) {
            s.grazing = eased(1, 2.0);
        }
    }
}
