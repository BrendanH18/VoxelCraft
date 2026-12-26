//! Java 26.4.1 `Mob.convertTo` and `ConversionType`. A replacement gets
//! a new scoreboard identity. The simulation's local uid still links the
//! vehicle and its passengers, including riders stored on other mobs.

use super::{
    Entities, Mob, MobKind, Rng,
    flags::Flag,
    holder::{Uuid, new_uuid},
    relations::RemovedMobs,
};
use crate::scoreboard::Scoreboard;

#[cfg(test)]
mod tests;

impl Mob {
    /// `ConversionType.convertCommon`, also used for every child of a split.
    /// Copy the explicit whitelist. Glowing and invisibility can come from
    /// copied effects, but their command bits and HasVisualFire do not move.
    pub(super) fn inherit_conversion(&mut self, old: &Mob) {
        let flags = old.saved_flags();
        for flag in
            [Flag::NoAi, Flag::Silent, Flag::NoGravity, Flag::Invulnerable, Flag::CustomNameVisible, Flag::LeftHanded]
        {
            self.flags.set(flag, flags.has(flag));
        }
        self.name = old.name;
        self.custom_data = old.custom_data.clone();
        self.tags = old.tags;
        self.persistent |= old.persistent;
        self.portal_cooldown = old.portal_cooldown;
        self.damage_cooldown = old.damage_cooldown;
        self.burning = old.burning;
        self.team = old.team;
        // Unobserved mobs keep the usual lazy UUID allocation.
        if old.uuid.is_some() {
            self.uuid = new_uuid();
        }
        // ConversionType.convertCommon sets absorption before effects,
        // when the replacement's cap is still zero. Starting Absorption
        // then grants its full amount. Copy only the visible instance
        // and respect the new kind's immunities.
        debug_assert_eq!(self.effects.max_absorption(), 0.);
        for effect in old.effects.iter() {
            if self.kind.accepts_potion_effect(effect.effect) {
                self.effects.add_lasting(*effect);
            }
        }
        if let (Some(from), Some(to)) = (&old.sulfur_cube, &mut self.sulfur_cube) {
            to.from_bucket = from.from_bucket;
        }
        // Mooshroom to cow and sulfur cube splits are AgeableMob pairs.
        // setUpSplitCube overrides the age of a child, never its lock.
        if matches!(
            (old.kind, self.kind),
            (MobKind::Mooshroom, MobKind::Cow) | (MobKind::SulfurCube, MobKind::SulfurCube)
        ) {
            self.age = old.age;
            self.forced_age = old.forced_age;
            self.forced_age_timer = old.forced_age_timer;
        }
    }

    /// SINGLE. Start with the new kind's health, goals and attributes.
    /// Callers handle species-specific callbacks such as a cure's equipment.
    pub(super) fn convert_to(&mut self, kind: MobKind) {
        use MobKind::*;
        let mut next = Mob::new(kind, self.pos, self.yaw);
        next.inherit_conversion(self);
        next.uid = self.uid;
        next.previous_pos = self.previous_pos;
        next.vel = self.vel;
        next.head_pitch = self.head_pitch;
        next.body_yaw = self.body_yaw;
        next.fall_distance = self.fall_distance;
        next.on_ground = self.on_ground;
        next.hurt = self.hurt;
        next.player_hit_left = self.player_hit_left;
        next.riding = self.riding;
        next.player_passenger = self.player_riders().next();
        next.leash = self.leash;
        next.leash_pos = self.leash_pos;

        // ConversionParams.single(source, keepEquipment, preserveCanPickUpLoot).
        let (equipment, pickup) = match (self.kind, kind) {
            (Hoglin, Zoglin) => (true, false),
            (Pig, ZombifiedPiglin) => (false, true),
            (Tadpole, Frog) | (Mooshroom, Cow) | (Villager, Witch) | (ZombieVillager, Villager) => (false, false),
            // Piglins, infection and both ConversionTrackers.
            _ => (true, true),
        };
        if equipment {
            // Mob::new includes some natural spawn gear (skeleton bows).
            // A conversion has only the occupied slots of the source.
            next.equipment = Default::default();
            next.equipment.carry_from(&mut self.equipment);
        }
        if pickup {
            next.can_pick_up_loot = self.can_pick_up_loot;
        }
        if kind.is_zombie() || matches!(kind, Zoglin | ZombifiedPiglin | Villager | Cow) {
            next.baby = self.is_baby();
        }
        if matches!(kind, Villager | ZombieVillager) {
            next.villager = self.villager.take();
            if let Some(v) = &mut next.villager {
                v.reset_for_conversion();
            }
            next.age = if next.baby { -24000 } else { 0 };
            // Villager's constructor sets this before finalizeSpawn.
            next.can_pick_up_loot |= kind == Villager;
        }
        if self.kind.is_zombie() && kind.is_zombie() {
            // drowning_converted reads the old door permission, then rolls
            // the new kind's attributes.
            next.attrs = self.attrs;
        }

        // Context of the current simulation pass and any undelivered events.
        next.section = self.section;
        next.simulation_active = self.simulation_active;
        next.no_ai_tick = self.no_ai_tick;
        next.difficulty = self.difficulty;
        next.local_difficulty = self.local_difficulty;
        next.griefing = self.griefing;
        next.fast_lava = self.fast_lava;
        next.solid_entities = std::mem::take(&mut self.solid_entities);
        next.reports = std::mem::take(&mut self.reports);
        next.gate = self.gate.take();
        *self = next;
    }

    /// `Mob.finalizeSpawn` rolls this again after convertCommon for frogs,
    /// witches, infected and cured villagers. Most buckets also run it.
    pub(super) fn roll_handedness(&mut self, rng: &mut Rng) {
        self.flags.set(Flag::LeftHanded, rng.chance(0.05));
    }
}

/// Only UUIDs already used by commands or mods need a record. Bucketing
/// discards the old holder without giving anyone its team.
#[derive(Default)]
pub(super) struct Conversions(Vec<(Uuid, Uuid)>);

impl Conversions {
    /// A kind change catches even an unobserved replacement, where both
    /// UUIDs are still zero. A mooshroom's coat change keeps its identity.
    pub(super) fn replaced(&mut self, (kind, id): (MobKind, Uuid), new: &Mob, removed: &mut RemovedMobs) {
        if kind != new.kind {
            removed.record(new.uid, id);
            self.record(id, new.uuid);
        }
    }

    pub(super) fn record(&mut self, from: Uuid, to: Uuid) {
        if from.is_some() && from != to {
            self.0.push((from, to));
        }
    }
}

impl Entities {
    pub(super) fn convert_mob(&mut self, index: usize, kind: MobKind) {
        let mut removed = RemovedMobs::default();
        self.convert_mob_in_batch(index, kind, &mut removed);
        removed.detach(self);
    }

    pub(super) fn convert_mob_in_batch(&mut self, index: usize, kind: MobKind, removed: &mut RemovedMobs) {
        let m = &mut self.mobs[index];
        let old = (m.kind, m.uuid);
        m.convert_to(kind);
        self.conversions.replaced(old, m, removed);
    }

    /// Settle changes before the next commands and before saving. Use the
    /// live scoreboard, even for a mob added and removed between two ticks.
    /// Every split child takes the team before the parent is forgotten.
    pub fn apply_conversion_scores(&mut self, board: &mut Scoreboard) {
        for &(from, to) in &self.conversions.0 {
            if to.is_some()
                && let Some(team) = board.team_of(&from.to_string()).map(|t| t.name.clone())
            {
                board.join(&to.to_string(), &team);
            }
        }
        for (from, _) in self.conversions.0.drain(..) {
            board.entity_removed(&from.to_string());
        }
    }
}
