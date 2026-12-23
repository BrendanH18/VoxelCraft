//! v1.14 Track 5: the riders and mounts Java 26.4.1's `finalizeSpawn` adds.
//!
//! - `Spider.finalizeSpawn` (not the cave spider's): one spider in a hundred
//!   carries a skeleton, and on Hard a pack may share one lasting effect.
//! - `Zombie.finalizeSpawn`: a baby of the zombie family rides a chicken:
//!   one time in twenty one that stands within 5 blocks (3 up or down) and
//!   neither rides nor is ridden, else one time in twenty a new one. The
//!   chicken is a jockey's from then on (`IsChickenJockey`): it lays no
//!   eggs, gives 10 experience and goes away far from players
//!   (`Chicken.removeWhenFarAway`), with its rider on it or not.
//!
//! These run for every spawn that Java finalizes: natural packs, both kinds
//! of spawner, spawn eggs, `/summon` without data, zombie reinforcements,
//! the zombified piglins of Nether portals, a village's zombie villagers
//! and an ocean ruin's drowned.
//!
//! The rolls come from a stream of their own, seeded by the spawn, so the
//! shared random stream and every seeded spawn stay as they were.

use super::monster_spawns::PackGroup;
use super::{Entities, Mob, MobKind, Rng, mounts::MOB_VEHICLE};
use crate::simulation::difficulty::{Difficulty, special_multiplier};
use crate::simulation::effects::{Effect, INFINITE};
use crate::world::terrain::Biome;
use glam::DVec3;

/// `Spider.finalizeSpawn`: `random.nextInt(100) == 0`.
pub const SPIDER_JOCKEY_ONE_IN: u32 = 100;
/// `Zombie.finalizeSpawn`: `random.nextFloat() < 0.05`, for a chicken
/// nearby and then for a new one.
pub const CHICKEN_JOCKEY_CHANCE: f64 = 0.05;
/// `Zombie.getSpawnAsBabyOdds`.
const ZOMBIE_BABY_CHANCE: f64 = 0.05;
/// `getBoundingBox().inflate(5.0, 3.0, 5.0)`.
pub const CHICKEN_REACH: DVec3 = DVec3::new(5.0, 3.0, 5.0);
/// `Chicken.getBaseExperienceReward` of a jockey's chicken.
pub const CHICKEN_JOCKEY_XP: u32 = 10;

/// `Spider.SpiderEffectsGroupData.setRandomEffect` on Hard, from two draws:
/// the effect the pack's spiders keep, if any.
pub(super) fn spider_effect(difficulty: Difficulty, special: f32, rng: &mut Rng) -> Option<Effect> {
    (difficulty == Difficulty::Hard && rng.next_f32() < 0.1 * special).then(|| match rng.next_int(5) {
        0 | 1 => Effect::Speed,
        2 => Effect::Strength,
        3 => Effect::Regeneration,
        _ => Effect::Invisibility,
    })
}

impl Mob {
    /// `Chicken.isChickenJockey`.
    pub fn chicken_jockey(&self) -> bool {
        self.kind == MobKind::Chicken && self.animal.as_ref().is_some_and(|a| a.chicken_jockey)
    }

    /// `Chicken.setChickenJockey`. Only a name keeps such a chicken from
    /// leaving: this game marks an animal persistent when it is made, which
    /// Java's `Animal.removeWhenFarAway` does for it instead.
    fn become_jockey_chicken(&mut self) {
        if let Some(a) = self.animal.as_mut() {
            a.chicken_jockey = true;
        }
        self.persistent &= self.name.as_str().is_some();
    }

    /// Keeps an animal a player led or fed, as this game does for all but
    /// the two that Java lets go anyway: a trader llama and a jockey's
    /// chicken.
    pub(super) fn keep(&mut self) {
        self.persistent |= self.kind != MobKind::TraderLlama && !self.chicken_jockey();
    }
}

impl Entities {
    /// The parts of `finalizeSpawn` that need company, for mob `idx` just
    /// spawned in `biome` by anything but the natural spawner.
    pub fn finalize_company(&mut self, biome: Option<Biome>, idx: usize) {
        if self.mobs[idx].kind == MobKind::Spider {
            let special = special_multiplier(self.local_difficulty_at(self.mobs[idx].pos));
            let mut roll = self.company_roll(idx, 0x5E1D);
            if let Some(effect) = spider_effect(self.difficulty, special, &mut roll) {
                self.mobs[idx].effects.add(effect, 0, INFINITE);
            }
        }
        self.share_babies(idx, &mut PackGroup::default());
        self.add_company(biome, idx);
    }

    /// `Zombie.ZombieGroupData`: the first of a pack decides whether all of
    /// it are babies ([`Entities::spawn`] rolled the 5% for each; a
    /// zombified piglin's is rolled here).
    pub(super) fn share_babies(&mut self, idx: usize, group: &mut PackGroup) {
        let kind = self.mobs[idx].kind;
        if !super::zombie::calls_reinforcements(kind) {
            return;
        }
        let own = if kind == MobKind::ZombifiedPiglin {
            f64::from(self.company_roll(idx, 0xBABE).next_f32()) < ZOMBIE_BABY_CHANCE
        } else {
            self.mobs[idx].baby
        };
        let baby = *group.baby.get_or_insert(own);
        let m = &mut self.mobs[idx];
        m.baby = baby;
        if kind == MobKind::ZombieVillager {
            m.age = if baby { super::animals::BABY_AGE } else { 0 };
        }
    }

    fn company_roll(&self, idx: usize, stream: u64) -> Rng {
        let m = &self.mobs[idx];
        Rng::new(m.pos.x.to_bits().rotate_left(29) ^ m.pos.z.to_bits() ^ u64::from(m.yaw.to_bits()) ^ stream)
    }

    /// The jockeys. New mobs go to the end, so `idx` stays the mob's.
    pub(super) fn add_company(&mut self, biome: Option<Biome>, idx: usize) {
        let m = &self.mobs[idx];
        let (kind, pos, yaw) = (m.kind, m.pos, m.yaw);
        if kind == MobKind::Spider {
            if self.company_roll(idx, 0x10C4).next_int(SPIDER_JOCKEY_ONE_IN) == 0 {
                self.ensure_mob_ids();
                let spider = MOB_VEHICLE | self.mobs[idx].uid;
                self.spawn(MobKind::Skeleton, pos);
                let skeleton = self.mobs.len() - 1;
                self.mobs[skeleton].yaw = yaw;
                self.mobs[skeleton].riding = Some(spider);
                self.position_mob_riders();
            }
        } else if m.baby && super::zombie::calls_reinforcements(kind) && m.riding.is_none() {
            let mut roll = self.company_roll(idx, 0xC41C);
            let chicken = if f64::from(roll.next_f32()) < CHICKEN_JOCKEY_CHANCE {
                self.free_chicken_near(idx)
            } else if f64::from(roll.next_f32()) < CHICKEN_JOCKEY_CHANCE {
                self.spawn(MobKind::Chicken, pos);
                let i = self.mobs.len() - 1;
                self.mobs[i].yaw = yaw;
                if let Some(biome) = biome {
                    self.mobs[i].set_farm_variant(crate::content::farm_variant::for_biome(biome.name()));
                }
                Some(i)
            } else {
                None
            };
            if let Some(i) = chicken {
                self.mobs[i].become_jockey_chicken();
                self.ensure_mob_ids();
                self.mobs[idx].riding = Some(MOB_VEHICLE | self.mobs[i].uid);
                self.position_mob_riders();
            }
        }
    }

    /// `EntitySelector.ENTITY_NOT_BEING_RIDDEN` among the chickens whose
    /// boxes touch mob `idx`'s, grown by [`CHICKEN_REACH`].
    fn free_chicken_near(&self, idx: usize) -> Option<usize> {
        let (lo, hi) = self.mobs[idx].aabb();
        let (lo, hi) = (lo - CHICKEN_REACH, hi + CHICKEN_REACH);
        self.mobs.iter().position(|c| {
            let (a, b) = c.aabb();
            c.kind == MobKind::Chicken
                && c.alive()
                && a.cmplt(hi).all()
                && lo.cmplt(b).all()
                && c.riding.is_none()
                && c.player_riders().next().is_none()
                && !self.mobs.iter().any(|r| r.uid != 0 && r.riding == Some(MOB_VEHICLE | c.uid))
        })
    }

    /// Hands what each driving passenger asked for last tick to its mount
    /// ([`super::mob::steering`]).
    pub(super) fn steer_jockeys(&mut self) {
        for i in 0..self.mobs.len() {
            let Some(vehicle) = self.mobs[i].riding else { continue };
            let Some(steer) = self.mobs[i].steer.take() else { continue };
            // `canControlVehicle` and the vehicle's control flags.
            let Some(v) = self.mount_mut(vehicle).filter(|v| v.head.carrying_mob) else { continue };
            // The first passenger drives (`getControllingPassenger`).
            v.steer.get_or_insert(steer);
        }
    }
}

#[cfg(test)]
mod tests;
