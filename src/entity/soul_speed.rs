//! R14 (PRO-03): Soul Speed on mobs. Java 26.3's `enchantment/soul_speed.json`
//! acts on any `LivingEntity` wearing the boots (`LivingEntity.onChangedBlock`
//! and `EnchantmentHelper.tickEffects`), so piglins, zombies and the rest
//! that pick up or spawn with Soul Speed boots run the same
//! [`crate::player::soul_speed::SoulSpeed`] rules as a player: activation on
//! a block change, `movement_speed` and `movement_efficiency` while active
//! (applied in `Mob::ground_speed`), boot wear, and the `soul` particle and
//! `particle.soul_escape` sound every fifth tick while moving on soul sand
//! or soul soil. Frost Walker's `location_changed` disk of frosted ice runs
//! here too, as for players (`World::frost_walk_by`).

use glam::DVec3;

use super::{Entities, equipment::Slot};
use crate::player::soul_speed::soul_speed_block;
use crate::world::World;

impl Entities {
    /// Once a tick, for every living mob.
    pub(super) fn tick_mob_soul_speed(&mut self, world: &mut World) {
        self.tick_mob_frost_walker(world);
        let rng = &mut self.rng;
        for m in self.mobs.iter_mut().filter(|m| m.alive()) {
            let boots = m.equipment.get(Slot::Feet).copied();
            let level = boots.map_or(0, |s| s.enchants.level(crate::enchant::Enchantment::SoulSpeed));
            m.soul.set_level(level);
            if level == 0 {
                continue;
            }
            // `getBlockPosBelowThatAffectsMyMovement`: 0.500001 under the feet.
            let on_soul = soul_speed_block(world.get_block(super::item::below_pos(m.pos)));
            m.soul.moved = m.pos - m.previous_pos;
            if m.soul.moved_to(m.pos.floor().as_ivec3()) {
                let roll = rng.next_f32();
                m.soul.location_changed(on_soul, m.on_ground, m.riding.is_some(), false, roll);
            }
            // `change_item_damage` through `ItemStack.hurtAndBreak`:
            // Unbreaking's armor chance, gone at full damage.
            let wear = std::mem::take(&mut m.soul.wear);
            if wear > 0
                && let Some(mut boots) = boots
                && let Some(max) = boots.item.durability()
            {
                let worn = (0..wear).filter(|_| crate::enchant::wears(boots.enchants, true, rng.next_f32())).count();
                boots.damage = boots.damage.saturating_add(worn as u16);
                m.equipment.set(Slot::Feet, (boots.damage < max).then_some(boots));
            }
            if m.soul.emits(m.tick_count, on_soul, m.on_ground, false) {
                use crate::particles::{Burst, Kind, Request};
                // `in_bounding_box` across the width, 0.1 above the feet,
                // moving back against the wearer's motion and up 0.1.
                let width = 2.0 * m.shape().half_width;
                let x = m.pos.x + (f64::from(rng.next_f32()) - 0.5) * width;
                let z = m.pos.z + (f64::from(rng.next_f32()) - 0.5) * width;
                let mut burst = Burst::new(Kind::Soul, DVec3::new(x, m.pos.y + 0.1, z), 1);
                burst.velocity = DVec3::new(m.soul.moved.x * -0.2, 0.1, m.soul.moved.z * -0.2);
                world.particles.push(Request::Burst(burst));
                if rng.next_f32() < 0.35 {
                    world.soul_sounds.push((m.pos, 0.6 + 0.4 * rng.next_f32()));
                }
            }
        }
    }
}

impl Entities {
    /// `frost_walker.json`'s `location_changed` for mobs: on a block change
    /// (or new boots), on the ground and not riding, water under air
    /// within the disk turns to frosted ice where no entity stands, with
    /// `mob_griefing` on.
    fn tick_mob_frost_walker(&mut self, world: &mut World) {
        let level_of = |m: &super::Mob| {
            m.equipment.get(Slot::Feet).map_or(0, |s| s.enchants.level(crate::enchant::Enchantment::FrostWalker))
        };
        if !self.mobs.iter().any(|m| level_of(m) > 0 || m.frost_walk.1 > 0) {
            return;
        }
        let boxes: Vec<(DVec3, DVec3)> = self.mobs.iter().filter(|m| m.alive()).map(|m| m.aabb()).collect();
        // v1.9 Track 6: Java 26.4's `ReplaceDisk.apply` does nothing for a
        // `Mob` with `mob_griefing` off.
        let griefing = self.villager_griefing;
        for m in self.mobs.iter_mut().filter(|m| m.alive()) {
            let level = level_of(m);
            let cell = m.pos.floor().as_ivec3();
            let equipped = std::mem::replace(&mut m.frost_walk.1, level) != level;
            if m.frost_walk.0 == Some(cell) && !equipped {
                continue;
            }
            m.frost_walk.0 = Some(cell);
            if level == 0 || !m.on_ground || m.riding.is_some() || !griefing {
                continue;
            }
            let blocked = |p: glam::IVec3| {
                let (lo, hi) = (p.as_dvec3(), p.as_dvec3() + DVec3::ONE);
                boxes.iter().any(|&(a, b)| a.cmplt(hi).all() && b.cmpgt(lo).all())
            };
            let source = crate::world::vibration::EventSource::mob(m.uid);
            world.frost_walk_by(m.pos, level, blocked, source);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::{DVec3, IVec2, IVec3};

    use crate::enchant::Enchantment;
    use crate::entity::equipment::Slot;
    use crate::entity::{Entities, Mob, MobKind};
    use crate::inventory::Stack;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    use crate::physics::test_util::Grid;
    use crate::world::World;
    use crate::world::block::Block;
    use crate::world::terrain::Generator;

    fn boots(level: u8) -> Stack {
        let mut s = Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron), 1);
        s.enchants.set(Enchantment::SoulSpeed, level);
        s
    }

    /// `Entity.move`'s block speed factor on soul sand for any walker, and
    /// active Soul Speed's `movement_efficiency` and `movement_speed`.
    #[test]
    fn soul_sand_slows_walkers_and_soul_speed_lifts_it() {
        let mut grid = Grid::flat(64);
        grid.set(IVec3::new(0, 63, 0), Block::SOUL_SAND);
        let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 63.875, 0.5), 0.0);
        m.on_ground = true;
        // Java: 0.4 a tick after friction, `0.4 (1 - 0.546) / (1 - 0.4 × 0.546)`.
        assert!((m.ground_speed(&grid) - 0.2323).abs() < 1e-3, "{}", m.ground_speed(&grid));
        m.pos = DVec3::new(3.5, 64.0, 0.5);
        assert_eq!(m.ground_speed(&grid), 1.0, "plain ground");
        m.pos = DVec3::new(0.5, 63.875, 0.5);
        m.soul.set_level(3);
        m.soul.location_changed(true, true, false, false, 1.0);
        assert!(m.soul.active);
        let zombie = 0.23;
        assert!((m.ground_speed(&grid) - (zombie + 0.0615) / zombie).abs() < 1e-6);
    }

    /// `location_changed` on mobs: a piglin in Soul Speed boots activates
    /// it on soul sand and drops it on stone; the boots wear; the `soul`
    /// particle rises every fifth tick while it moves on soul sand.
    #[test]
    fn mobs_in_soul_speed_boots_run_its_effects() {
        let mut w = World::new_headless(Arc::new(Generator::new(14)), Default::default(), 2);
        w.load_test_column(IVec2::ZERO, 63);
        for x in 0..8 {
            w.set_block(IVec3::new(x, 63, 0), Block::SOUL_SAND);
        }
        let mut e = Entities::new(14);
        e.spawn(MobKind::Piglin, DVec3::new(0.5, 63.875, 0.5));
        e.mobs[0].equipment.set(Slot::Feet, Some(boots(3)));
        e.mobs[0].on_ground = true;
        e.mobs[0].tick_count = 5;
        e.mobs[0].previous_pos = e.mobs[0].pos - DVec3::X * 0.2;
        w.particles = Default::default();
        e.tick_mob_soul_speed(&mut w);
        assert!(e.mobs[0].soul.active, "on soul sand");
        assert_eq!(e.mobs[0].soul.level, 3);
        assert_eq!(w.particles.len(), 1, "a soul rises");
        // Off it onto stone: the next block change ends it.
        e.mobs[0].pos = DVec3::new(0.5, 64.0, 3.5);
        e.tick_mob_soul_speed(&mut w);
        assert!(!e.mobs[0].soul.active, "on stone");
        // Many block changes on soul sand: Unbreaking-free boots wear.
        for i in 0..400 {
            e.mobs[0].pos = DVec3::new(f64::from(i % 8) + 0.5, 63.875, 0.5);
            e.tick_mob_soul_speed(&mut w);
        }
        let worn = e.mobs[0].equipment.get(Slot::Feet).map_or(u16::MAX, |s| s.damage);
        assert!((20..90).contains(&worn), "0.12 a change over 400: {worn}");
        // No boots, no effect.
        e.mobs[0].equipment.set(Slot::Feet, None);
        e.tick_mob_soul_speed(&mut w);
        assert!(!e.mobs[0].soul.active && e.mobs[0].soul.level == 0);
    }

    /// Frost Walker on a mob: a zombie in Frost Walker II
    /// boots standing at the water's edge freezes the water around it.
    #[test]
    fn mobs_in_frost_walker_boots_freeze_water() {
        let mut w = World::new_headless(Arc::new(Generator::new(15)), Default::default(), 2);
        w.load_test_column(IVec2::ZERO, 63);
        for x in 2..12 {
            for z in 2..12 {
                w.set_block(IVec3::new(x, 63, z), Block::WATER);
            }
        }
        let mut e = Entities::new(15);
        e.spawn(MobKind::Zombie, DVec3::new(6.5, 64.0, 6.5));
        let mut boots = boots(0);
        boots.enchants.set(Enchantment::FrostWalker, 2);
        e.mobs[0].equipment.set(Slot::Feet, Some(boots));
        e.mobs[0].on_ground = true;
        e.tick_mob_soul_speed(&mut w);
        let ice = crate::world::frosted_ice::frosted_ice(0);
        assert_eq!(w.get_block(IVec3::new(6, 63, 6)), Some(ice), "under its feet");
        assert_eq!(w.get_block(IVec3::new(9, 63, 6)), Some(ice), "radius 4 at level II");
        assert_eq!(w.get_block(IVec3::new(11, 63, 6)), Some(Block::WATER), "out of the disk");
        // Riding or in the air, nothing more freezes.
        w.set_block(IVec3::new(6, 63, 6), Block::WATER);
        e.mobs[0].pos.x += 1.0;
        e.mobs[0].on_ground = false;
        e.tick_mob_soul_speed(&mut w);
        assert_eq!(w.get_block(IVec3::new(6, 63, 6)), Some(Block::WATER));
        // v1.9 Track 6: with `mob_griefing` off, nothing freezes either.
        e.villager_griefing = false;
        e.mobs[0].pos.x += 1.0;
        e.mobs[0].on_ground = true;
        e.tick_mob_soul_speed(&mut w);
        assert_eq!(w.get_block(IVec3::new(11, 63, 6)), Some(Block::WATER));
        e.villager_griefing = true;
        e.mobs[0].pos.x += 1.0;
        e.tick_mob_soul_speed(&mut w);
        assert_eq!(w.get_block(IVec3::new(11, 63, 6)), Some(ice));
    }
}
