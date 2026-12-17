//! v1.9 Track 3: a mob's freeze (Java 26.4's `Entity.ticksFrozen`).
//!
//! Sources, the 26.4 server jar: `Entity.freezeForTicks`, `canFreeze`,
//! `isFullyFrozen` and `getPercentFrozen`; `LivingEntity.canFreeze`, `aiStep`
//! (the thaw, `updateFrozenEffectMovementSpeedPenalty` and the damage every
//! 40 ticks) and `hurtServer` (`#freeze_hurts_extra_types` take five times);
//! `InsideBlockEffectType.FREEZE` (powder snow) and `CLEAR_FREEZE` (fire and
//! lava); `FreezingMobEffect` (a tick of freeze every tick, 1.5 damage).
//! A player's freeze stays in [`crate::simulation::survival`].
use super::{Mob, MobKind, MobWorld, Rng};
use crate::simulation::{damage::Cause, effects::Effect};

/// `Entity.getTicksRequiredToFreeze`.
pub const TICKS_TO_FREEZE: u16 = 140;

impl MobKind {
    /// `#freeze_hurts_extra_types`: a pack's, else striders, blazes and
    /// magma cubes.
    pub fn freeze_hurts_extra(self) -> bool {
        use crate::datapack::game_tags::{EntityTag, entity};
        entity(EntityTag::FreezeHurtsExtraTypes, self)
            .unwrap_or(matches!(self, Self::Strider | Self::Blaze | Self::MagmaCube))
    }
}

impl Mob {
    /// `isFullyFrozen`: what shakes the model (`LivingEntityRenderer.isShaking`).
    pub fn fully_frozen(&self) -> bool {
        self.ticks_frozen >= TICKS_TO_FREEZE
    }

    /// `getPercentFrozen`.
    pub fn frozen_fraction(&self) -> f32 {
        f32::from(self.ticks_frozen.min(TICKS_TO_FREEZE)) / f32::from(TICKS_TO_FREEZE)
    }

    /// The `movement_speed` add-value modifiers on the mob: Soul Speed's
    /// and the freeze's (`-0.05 × getPercentFrozen`, applied in Java 26.4
    /// wherever the mob stands).
    pub(crate) fn speed_add(&self) -> f32 {
        self.soul.speed_add() - 0.05 * self.frozen_fraction()
    }

    /// `LivingEntity.canFreeze`: not `#immune_to_freezing`, not on fire and
    /// wearing no `#freeze_immune_wearables` (leather armor, a horse's
    /// leather horse armor).
    pub fn can_freeze(&self) -> bool {
        use crate::item::ArmorPiece;
        let leather = ArmorPiece::ALL
            .iter()
            .any(|&p| self.equipment.armor_kind(p) == Some(crate::entity::armor::ArmorKind::Leather))
            || self
                .mount
                .as_ref()
                .is_some_and(|s| s.slots[1].is_some_and(|st| st.item == crate::item::Item::LEATHER_HORSE_ARMOR));
        !self.kind.immune_to_freezing() && !self.on_fire() && !leather
    }

    /// `Entity.isOnFire` on the server: fire time left (a fire-immune mob
    /// never has any; a charging blaze's flames don't count).
    pub(crate) fn on_fire(&self) -> bool {
        self.fire_left > 0.0
    }

    /// `CLEAR_FREEZE` and `igniteForTicks`'s `clearFreeze`.
    pub(crate) fn clear_freeze(&mut self) {
        self.ticks_frozen = 0;
    }

    /// One update's freezing, a tick at a time: powder snow and the
    /// Freezing effect each add a tick (`freezeForTicks(1)`) while the mob
    /// can freeze, it thaws two a tick otherwise, and a fully frozen mob
    /// that can freeze takes `freeze` damage on every 40th `tickCount`.
    pub(crate) fn tick_freezing<W: MobWorld + ?Sized>(&mut self, dt: f32, world: &W, rng: &mut Rng) {
        self.freeze_clock += dt * 20.0;
        let ticks = (self.freeze_clock + 1e-4).floor();
        self.freeze_clock = (self.freeze_clock - ticks).max(0.0);
        if ticks < 1.0 || !self.alive() {
            return;
        }
        let snow = crate::physics::touches_block(world, self.pos, self.shape(), |b| {
            b == crate::world::scaffolding::POWDER_SNOW
        });
        let effect = self.effects.has(Effect::Freezing);
        for _ in 0..ticks as u32 {
            // A mob that is thawing, or that never froze, has no use for the
            // answer, which reads its armor.
            let can = (snow || effect || self.fully_frozen()) && self.can_freeze();
            if can && (snow || effect) {
                let n = u16::from(snow) + u16::from(effect);
                self.ticks_frozen = (self.ticks_frozen + n).min(TICKS_TO_FREEZE);
            } else {
                self.ticks_frozen = self.ticks_frozen.saturating_sub(2);
            }
            if self.tick_count.is_multiple_of(40) && self.fully_frozen() && can && self.alive() {
                let base = if effect { crate::simulation::effects::FREEZING_DAMAGE } else { 1.0 };
                let times = if self.kind.freeze_hurts_extra() { 5.0 } else { 1.0 };
                self.damage_from(base * times, Cause::FREEZE, rng);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    use glam::{DVec3, IVec3};

    fn run(mob: &mut Mob, world: &Grid, ticks: u32, rng: &mut Rng) -> f32 {
        let before = mob.health;
        for _ in 0..ticks {
            mob.tick_count = mob.tick_count.wrapping_add(1);
            mob.effects.tick(0.05);
            mob.tick_freezing(0.05, world, rng);
            mob.damage_cooldown = 0;
        }
        before - mob.health
    }

    #[test]
    fn the_freezing_effect_freezes_a_mob_out_of_powder_snow_and_hurts_one_and_a_half() {
        let world = Grid::flat(10);
        let mut rng = Rng::new(3);
        let mut mob = Mob::new(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5), 0.0);
        mob.effects.add(Effect::Freezing, 0, 900);
        run(&mut mob, &world, 139, &mut rng);
        assert_eq!(mob.ticks_frozen, 139);
        assert!(!mob.fully_frozen());
        run(&mut mob, &world, 1, &mut rng);
        assert!(mob.fully_frozen());
        assert!((mob.speed_add() + 0.05).abs() < 1e-6, "full freeze slows by 0.05");
        // Damage lands on tickCount 160 and 200: 1.5 each.
        let lost = run(&mut mob, &world, 60, &mut rng);
        assert!((lost - 3.0).abs() < 1e-4, "{lost}");
        // Without the effect it thaws two a tick.
        mob.effects.remove(Effect::Freezing);
        run(&mut mob, &world, 10, &mut rng);
        assert_eq!(mob.ticks_frozen, 120);
    }

    #[test]
    fn powder_snow_and_the_effect_add_up_and_extra_types_take_five_times() {
        let mut world = Grid::flat(10);
        world.set(IVec3::new(0, 10, 0), crate::world::scaffolding::POWDER_SNOW);
        let mut rng = Rng::new(3);
        let mut mob = Mob::new(MobKind::Strider, DVec3::new(0.5, 10.0, 0.5), 0.0);
        mob.effects.add(Effect::Freezing, 0, 900);
        run(&mut mob, &world, 70, &mut rng);
        assert!(mob.fully_frozen(), "two a tick: {}", mob.ticks_frozen);
        // tickCount 80: 1.5 × 5.
        let lost = run(&mut mob, &world, 10, &mut rng);
        assert!((lost - 7.5).abs() < 1e-4, "{lost}");
    }

    #[test]
    fn immune_mobs_leather_and_fire_keep_a_mob_from_freezing() {
        let world = Grid::flat(10);
        let mut rng = Rng::new(3);
        for kind in [MobKind::PolarBear, MobKind::SnowGolem, MobKind::Zombie, MobKind::Stray, MobKind::WitherSkeleton] {
            let mut mob = Mob::new(kind, DVec3::new(0.5, 10.0, 0.5), 0.0);
            assert!(!mob.kind.accepts_potion_effect(Effect::Freezing), "{kind:?}");
            mob.effects.add(Effect::Freezing, 0, 900);
            run(&mut mob, &world, 20, &mut rng);
            assert_eq!(mob.ticks_frozen, 0, "{kind:?}");
        }
        let mut mob = Mob::new(MobKind::Pillager, DVec3::new(0.5, 10.0, 0.5), 0.0);
        mob.equipment.wear(
            crate::item::ArmorPiece::Boots,
            crate::entity::armor::ArmorKind::Leather,
            crate::enchant::Enchants::NONE,
        );
        mob.effects.add(Effect::Freezing, 0, 900);
        run(&mut mob, &world, 20, &mut rng);
        assert_eq!(mob.ticks_frozen, 0, "leather keeps the effect from freezing");
        assert!(mob.effects.has(Effect::Freezing), "without removing it");
        let mut mob = Mob::new(MobKind::Pillager, DVec3::new(0.5, 10.0, 0.5), 0.0);
        mob.effects.add(Effect::Freezing, 0, 900);
        run(&mut mob, &world, 30, &mut rng);
        assert_eq!(mob.ticks_frozen, 30);
        mob.ignite(5.0);
        assert_eq!(mob.ticks_frozen, 0, "catching fire clears the freeze");
        run(&mut mob, &world, 10, &mut rng);
        assert_eq!(mob.ticks_frozen, 0, "and nothing freezes while it burns");
    }

    #[test]
    fn a_frozen_mob_saves_and_reloads_its_freeze() {
        let mut mob = Mob::new(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5), 0.0);
        mob.ticks_frozen = 97;
        let saved = crate::entity::nether::save_mob(&mob);
        assert_eq!(saved["ticks_frozen"], 97);
        let loaded = crate::entity::nether::load_mob(&saved).unwrap();
        assert_eq!(loaded.ticks_frozen, 97);
        mob.ticks_frozen = 0;
        let saved = crate::entity::nether::save_mob(&mob);
        assert!(saved.get("ticks_frozen").is_none(), "older records stay as they were");
        assert_eq!(crate::entity::nether::load_mob(&saved).unwrap().ticks_frozen, 0);
    }
}
