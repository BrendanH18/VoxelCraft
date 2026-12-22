//! Zombie infection, natural variants and golden-apple conversion.
use super::villager::{self, Profession};
use super::{Entities, EntityEvent, Mob, MobKind, MobWorld, Rng};
use crate::session::events::Trigger;
use crate::simulation::difficulty::Difficulty;
use crate::world::block::Block;
use glam::IVec3;
impl Entities {
    /// A killing blow from a zombie converts the villager on Normal (50%) and Hard (100%).
    pub(super) fn infect_or_hit(&mut self, attacker: usize, victim: usize, events: &mut Vec<EntityEvent>) {
        let (damage, _) = self.mobs[attacker].melee_attack();
        let chance = match self.mobs[attacker].difficulty {
            Difficulty::Peaceful | Difficulty::Easy => 0.0,
            Difficulty::Normal => 0.5,
            Difficulty::Hard => 1.0,
        };
        let killing = self.mobs[victim].health <= damage && self.mobs[victim].kind == MobKind::Villager;
        if killing && self.rng.chance(chance) {
            // R16c: `convertVillagerToZombieVillager`'s level event 1026,
            // `ZOMBIE_INFECT`, at the zombie.
            let at = self.mobs[attacker].pos.floor() + glam::DVec3::splat(0.5);
            events.push(EntityEvent::Sound {
                sound: super::MobSound::Event(crate::event_cues::Cue::ZombieInfect),
                pos: at,
            });
            // R13b: `setTradeOffers(villager.getOffers().copy())` reads them.
            self.read_offers(victim);
            let mob = &mut self.mobs[victim];
            mob.kind = MobKind::ZombieVillager;
            mob.health = MobKind::ZombieVillager.max_health();
            // `finalizeSpawn(CONVERSION)` on the new zombie villager: a leader
            // gains max health but is not healed.
            let special = crate::simulation::difficulty::special_multiplier(mob.local_difficulty);
            super::zombie::finalize_spawn(mob, special, false, &mut self.rng);
            mob.dying = None;
            mob.baby = mob.age < 0;
            mob.age = if mob.baby { -24000 } else { 0 };
            mob.built = false;
            mob.hurt = 0.3;
            if let Some(v) = &mut mob.villager {
                v.sleeping = false;
                v.trading = false;
                v.customer = None;
                v.fleeing = false;
                v.goal = None;
            }
            return;
        }
        self.hit_mob(attacker, victim, damage, 5.0, events);
    }

    /// A golden apple starts the 3–5 minute cure while Weakness is still active.
    pub fn try_cure(&mut self, index: usize) -> bool {
        self.try_cure_for(index, super::PlayerId::HOST)
    }
    pub fn try_cure_for(&mut self, index: usize, owner: super::PlayerId) -> bool {
        let Some(mob) = self.mobs.get_mut(index) else { return false };
        if !mob.alive() || mob.kind != MobKind::ZombieVillager || mob.weakness_left <= 0.0 || mob.convert_left > 0.0 {
            return false;
        }
        // `mobInteract`: `nextInt(2401) + 3600` ticks; `startConverting`
        // removes Weakness and grants Strength for the whole conversion.
        let ticks = CONVERSION_MIN + self.rng.next_int(CONVERSION_MAX - CONVERSION_MIN + 1);
        mob.convert_left = ticks as f32 / 20.0;
        mob.effects.add(crate::simulation::effects::Effect::Strength, 0, ticks);
        mob.weakness_left = 0.0;
        mob.convert_tick = 0.0;
        mob.convert_by = Some(owner);
        true
    }

    /// Natural zombies everywhere have Java's 5% chance to be zombie villagers.
    #[cfg(test)]
    pub(super) fn note_zombie_villager(&mut self, kind: MobKind) {
        if kind != MobKind::Zombie {
            return;
        }
        if self.mobs.is_empty() {
            return;
        }
        if self.rng.chance(0.05) {
            self.make_zombie_villager();
        }
    }

    /// Turn the zombie just spawned into a zombie villager with a random profession.
    pub(super) fn make_zombie_villager(&mut self) {
        let id = self.next_villager_id;
        self.next_villager_id = self.next_villager_id.saturating_add(1);
        let seed = self.rng.next_int(u32::MAX) as u64;
        let prof = Profession::ALL[1 + self.rng.next_int(14) as usize];
        let Some(mob) = self.mobs.last_mut() else { return };
        if mob.baby {
            mob.age = -24000;
        }
        mob.kind = MobKind::ZombieVillager;
        // The zombie's spawn rolls are the zombie villager's (`Zombie.handleAttributes`).
        if mob.attrs.kind == Some(MobKind::Zombie) {
            mob.attrs.kind = Some(MobKind::ZombieVillager);
        }
        let mut v = villager::Villager::new(id, seed);
        v.set_profession(prof);
        mob.villager = Some(Box::new(v));
    }
}

/// `ZombieVillager.VILLAGER_CONVERSION_WAIT_MIN` and `_MAX` (ticks), and
/// the special-block scan's `MAX_SPECIAL_BLOCKS_COUNT` and `SPECIAL_BLOCK_RADIUS`.
pub(super) const CONVERSION_MIN: u32 = 3600;
pub(super) const CONVERSION_MAX: u32 = 6000;
pub(super) const SPECIAL_BLOCKS: u32 = 14;
pub(super) const SPECIAL_RADIUS: i32 = 4;

impl Mob {
    pub(super) fn advance_cure<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        world: &W,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        if self.kind != MobKind::ZombieVillager || !self.alive() || self.convert_left <= 0.0 {
            return;
        }
        self.convert_tick += dt * 20.0;
        while self.convert_tick >= 1.0 && self.convert_left > 0.0 {
            self.convert_tick -= 1.0;
            self.convert_left =
                (self.convert_left - conversion_progress(self.pos.as_ivec3(), world, rng) as f32 / 20.0).max(0.0);
        }
        if self.convert_left == 0.0 {
            // R16c: level event 1027, `ZOMBIE_VILLAGER_CONVERTED`.
            let at = self.pos.floor() + glam::DVec3::splat(0.5);
            events.push(EntityEvent::Sound {
                sound: super::MobSound::Event(crate::event_cues::Cue::ZombieVillagerConverted),
                pos: at,
            });
            if let Some(player) = self.convert_by {
                self.reports.push((player, Trigger::CuredZombieVillager.fact()));
            }
            for stack in self.finish_cure() {
                events.push(EntityEvent::DropEquipment { stack, pos: self.pos });
            }
        }
    }
}
/// One percent of conversion ticks scan an 8³ cube, considering at most
/// fourteen beds/bars; each has a 30% chance to add one tick of progress.
fn conversion_progress<W: MobWorld + ?Sized>(pos: IVec3, world: &W, rng: &mut Rng) -> u8 {
    let mut progress = 1;
    if !rng.chance(0.01) {
        return progress;
    }
    let mut count = 0;
    'blocks: for x in pos.x - SPECIAL_RADIUS..pos.x + SPECIAL_RADIUS {
        for y in pos.y - SPECIAL_RADIUS..pos.y + SPECIAL_RADIUS {
            for z in pos.z - SPECIAL_RADIUS..pos.z + SPECIAL_RADIUS {
                if world.block(IVec3::new(x, y, z)).is_some_and(|b| {
                    use crate::datapack::game_tags::{BlockTag, block_or};
                    block_or(BlockTag::SpeedsUpZombieVillagerCuring, b, || b == Block::IRON_BARS || b.is_bed())
                }) {
                    if rng.chance(0.3) {
                        progress += 1;
                    }
                    count += 1;
                    if count == SPECIAL_BLOCKS {
                        break 'blocks;
                    }
                }
            }
        }
    }
    progress
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    #[test]
    fn golems_and_trader_llamas_keep_their_spawn_bonus_across_a_save() {
        let mut e = Entities::new(11);
        let mut kinds = Vec::new();
        for (i, kind) in [MobKind::IronGolem, MobKind::SnowGolem].into_iter().enumerate() {
            e.spawn(kind, glam::DVec3::new(i as f64 * 4.0, 0.0, 0.0));
            let mut attrs = super::super::zombie::Attrs::for_kind(kind);
            attrs.follow_spawn_bonus = 0.05;
            e.mobs[i].attrs = attrs;
            kinds.push((kind, attrs));
        }
        let mut copy = Entities::new(12);
        copy.load_villagers(&e.villagers_to_string());
        for (kind, attrs) in kinds {
            let m = copy.mobs.iter().find(|m| m.kind == kind).expect("reloaded");
            assert_eq!(m.attributes(), attrs, "{kind:?}");
        }
    }
    #[test]
    fn a_leader_zombie_villager_keeps_its_attributes_and_health_across_a_save() {
        let mut e = Entities::new(11);
        e.spawn(MobKind::ZombieVillager, glam::DVec3::ZERO);
        let mut attrs = super::super::zombie::Attrs::for_kind(MobKind::ZombieVillager);
        attrs.leader_health = 2.0;
        attrs.leader_reinforcement = 0.6;
        e.mobs[0].attrs = attrs;
        e.mobs[0].health = e.mobs[0].max_health();
        assert!(e.mobs[0].health > 20.0);
        let mut copy = Entities::new(12);
        copy.load_villagers(&e.villagers_to_string());
        assert_eq!(copy.mobs[0].attributes(), attrs);
        assert_eq!(copy.mobs[0].health, e.mobs[0].health, "a leader's extra health isn't clamped away");
    }
    #[test]
    fn curing_strength_fraction_and_equipment_roundtrip() {
        let mut e = Entities::new(11);
        e.spawn(MobKind::ZombieVillager, glam::DVec3::ZERO);
        e.mobs[0].weakness_left = 30.0;
        assert_eq!(e.mobs[0].melee_attack().0, 0.0);
        assert!(e.try_cure(0));
        assert_eq!(e.mobs[0].melee_attack().0, 6.0);
        e.mobs[0].convert_tick = 0.5;
        e.mobs[0].equipment.wear_set(super::super::armor::ArmorKind::Iron, true);
        // A preserved hand item drops on the cure; Curse of Binding stays
        // with the villager, in its inventory at the slot's index (3, head).
        use super::super::equipment::Slot;
        let sword = crate::inventory::Stack::new(
            crate::item::Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron),
            1,
        );
        e.mobs[0].equipment.set(Slot::MainHand, Some(sword));
        e.mobs[0].equipment.set_guaranteed_drop(Slot::MainHand);
        e.mobs[0].equipment.get_mut(Slot::Head).unwrap().enchants.set(crate::enchant::Enchantment::BindingCurse, 1);
        let mut copy = Entities::new(12);
        copy.load_villagers(&e.villagers_to_string());
        assert_eq!(copy.mobs[0].convert_tick, 0.5);
        // v0.15 Track A (MOB-02d): the held iron sword's 5 counts too.
        assert_eq!(copy.mobs[0].melee_attack().0, 11.0);
        copy.mobs[0].convert_left = 0.05;
        assert_eq!(copy.mobs[0].equipment, e.mobs[0].equipment, "equipment survives the save");
        let mut events = Vec::new();
        copy.mobs[0].advance_cure(0.025, &Grid::flat(0), &mut Rng::new(4), &mut events);
        assert_eq!(copy.mobs[0].kind, MobKind::Villager);
        assert!(copy.mobs[0].equipment.is_empty(), "keepEquipment is false");
        let dropped: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::DropEquipment { stack, .. } => Some(*stack),
                _ => None,
            })
            .collect();
        assert_eq!(dropped, vec![sword]);
        let helmet = copy.mobs[0].villager.as_ref().unwrap().food[Slot::Head.index()].unwrap();
        assert!(helmet.enchants.has(crate::enchant::Enchantment::BindingCurse));
    }
    #[test]
    fn beds_and_bars_accelerate_and_only_first_fourteen_count() {
        let empty = Grid::flat(-10);
        let mut full = Grid::flat(-10);
        let mut fourteen = Grid::flat(-10);
        let mut count = 0;
        for x in -4..4 {
            for y in -4..4 {
                for z in -4..4 {
                    let b = if count % 2 == 0 { Block::IRON_BARS } else { Block::BED_HEAD };
                    full.set(IVec3::new(x, y, z), b);
                    if count < 14 {
                        fourteen.set(IVec3::new(x, y, z), b);
                    }
                    count += 1;
                }
            }
        }
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        let mut c = Rng::new(7);
        let mut accelerated = 0;
        for _ in 0..40000 {
            assert_eq!(conversion_progress(IVec3::ZERO, &empty, &mut a), 1);
            let p = conversion_progress(IVec3::ZERO, &full, &mut b);
            assert_eq!(p, conversion_progress(IVec3::ZERO, &fourteen, &mut c));
            accelerated += p as u32;
        }
        assert!((41000..42500).contains(&accelerated), "{accelerated}");
    }
}
