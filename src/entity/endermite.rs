//! The endermite (Java 26.3 `Endermite`): a small monster a landed ender
//! pearl sometimes leaves behind, gone after two minutes unless something
//! makes it persistent, and hunted by endermen. Its goals run on the hostile
//! tables (`mob::hostile`); this module holds its numbers, its saved state
//! and the entity-level passes (lifetime and pearl spawns).
//!
//! Every number is checked against `tests/fixtures/java/26.3/small_mobs.json`.
use super::{Ctx, Entities, EntityEvent, Mob, MobKind};
use crate::physics::Shape;
use glam::DVec3;
use serde_json::Value;

/// `Endermite.createAttributes`: max health 8, movement speed 0.25 and
/// attack damage 2; the follow range is `Mob.createMobAttributes`' 16.
pub const MAX_HEALTH: f32 = 8.0;
pub const MOVEMENT_SPEED: f64 = 0.25;
pub const ATTACK_DAMAGE: f32 = 2.0;
pub const FOLLOW_RANGE: f64 = 16.0;
/// `EntityTypes.ENDERMITE.eyeHeight(0.13F)`.
pub const EYE_HEIGHT: f64 = 0.13;
/// `xpReward` set in the constructor.
pub const EXPERIENCE: u32 = 3;
/// `Endermite.MAX_LIFE`: discarded once `life` reaches it.
pub const MAX_LIFE: i32 = 2400;
/// `ThrownEnderpearl.onHit`: the chance a landing leaves an endermite.
pub const PEARL_CHANCE: f32 = 0.05;
/// Portal particles `aiStep` adds each tick.
pub const PORTAL_PARTICLES: u16 = 2;
/// `Mob.DEFAULT_ATTACK_REACH`: `Math.sqrt(2.04F) - 0.6F` (float literals
/// widened to double), the horizontal growth of the attack box
/// (`Mob.getAttackBoundingBox`).
pub const ATTACK_REACH: f64 = 0.828_285_648_512_600_4;
/// Seconds per game tick.
const TICK: f64 = 0.05;

/// An endermite's saved lifetime.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// `Endermite.life`: ticks lived, saved as `lifetime` (Java's `Lifetime`).
    pub life: i32,
    /// Seconds not yet counted as a tick of `life`.
    carry: f64,
}

impl State {
    /// The fields an endermite saves beside the shared mob record.
    pub fn save_into(&self, v: &mut Value) {
        v["lifetime"] = self.life.into();
    }

    /// Reads `lifetime` (0 when absent, as `getIntOr("Lifetime", 0)`).
    pub fn load(&mut self, v: &Value) {
        self.life = v["lifetime"].as_i64().map_or(0, |l| l.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
    }
}

/// `Mob.isWithinMeleeAttackRange`: the attacker's box grown by
/// [`ATTACK_REACH`] horizontally overlaps the target's box.
pub(super) fn within_melee(pos: DVec3, shape: Shape, other: DVec3, other_shape: Shape) -> bool {
    (pos.x - other.x).abs() < shape.half_width + other_shape.half_width + ATTACK_REACH
        && (pos.z - other.z).abs() < shape.half_width + other_shape.half_width + ATTACK_REACH
        && pos.y < other.y + other_shape.height
        && pos.y + shape.height > other.y
}

/// The body yaw (`(cos, 0, sin)` forward) of a view direction, or 0 for an
/// unknown one.
fn yaw_of(look: DVec3) -> f32 {
    if look.x == 0.0 && look.z == 0.0 { 0.0 } else { look.z.atan2(look.x) as f32 }
}

impl Entities {
    /// Each landed ender pearl of this update: `ThrownEnderpearl.onHit`
    /// rolls 5% for a living player thrower (before any other check, as Java
    /// does) and, when monsters may spawn (`spawn_mobs` and
    /// `spawn_monsters`) and the difficulty isn't Peaceful, puts an
    /// endermite where the thrower stood before teleporting, facing as they
    /// did.
    pub(super) fn pearl_endermites(&mut self, events: &[EntityEvent], ctx: &Ctx) {
        for e in events {
            let EntityEvent::PearlLanded { owner, .. } = *e else { continue };
            let Some(thrower) = ctx.players.iter().find(|t| t.id == owner && t.alive && !t.spectator) else {
                continue;
            };
            if self.rng.next_f32() < PEARL_CHANCE
                && ctx.spawning
                && self.monster_spawning
                && self.difficulty != crate::simulation::difficulty::Difficulty::Peaceful
            {
                self.mobs.push(Mob::new(MobKind::Endermite, thrower.pos, yaw_of(thrower.look)));
            }
        }
    }

    /// v1.0 second gap round R12: [`Entities::pearl_endermites`] for a pearl
    /// that landed in this level while its thrower is in another
    /// (`ThrownEnderpearl.onHit` on a trip across levels): the same 5% roll,
    /// and the endermite goes into the pearl's level at the thrower's
    /// coordinates in theirs, facing as they did, when this level spawns
    /// monsters (`ServerLevel.isSpawningMonsters`: `spawn_mobs` and
    /// `spawn_monsters`) and the difficulty isn't Peaceful.
    pub fn pearl_endermite_away(&mut self, at: DVec3, look: DVec3, spawn_mobs: bool) {
        if self.rng.next_f32() < PEARL_CHANCE
            && spawn_mobs
            && self.monster_spawning
            && self.difficulty != crate::simulation::difficulty::Difficulty::Peaceful
        {
            self.mobs.push(Mob::new(MobKind::Endermite, at, yaw_of(look)));
        }
    }

    /// Per tick, for every loaded endermite: `aiStep` counts its life unless
    /// it is persistent and discards it at [`MAX_LIFE`].
    pub(super) fn endermite_upkeep(&mut self, dt: f64) {
        if !self.mobs.iter().any(|m| m.kind == MobKind::Endermite) {
            return;
        }
        self.ensure_mob_ids();
        let mut i = 0;
        while i < self.mobs.len() {
            let m = &mut self.mobs[i];
            let (active, persistent) = (m.ticking() && m.alive(), m.persistent);
            let Some(s) = m.endermite.as_mut().filter(|_| active) else {
                i += 1;
                continue;
            };
            s.carry += dt.max(0.0);
            let ticks = ((s.carry + 1e-9) / TICK).floor();
            s.carry -= ticks * TICK;
            if !persistent {
                s.life = s.life.saturating_add(ticks as i32);
            }
            if s.life >= MAX_LIFE {
                // `discard`: no death, drops or experience.
                self.mobs.swap_remove(i);
                continue;
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests;
