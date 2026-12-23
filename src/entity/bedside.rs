//! v1.14 Track 4: what the mobs of a level have to do with a player's bed,
//! from Java 26.4.1: the monsters that keep a player up
//! (`Monster.isPreventingPlayerRest`) and the villager asleep in the bed a
//! player clicks (`AbstractBedBlock.kickVillagerOutOfBed`).
use super::{Entities, Mob, MobKind, PlayerId};
use crate::world::World;
use crate::world::block::Facing;
use crate::world::dismount;
use glam::{DVec3, IVec3};

/// `SleepInBed.COOLDOWN_AFTER_BEING_WOKEN`: how long a villager turned out
/// of bed stays up, in ticks.
pub(super) const UP_AFTER_WAKING: i64 = 100;

/// Whether `kind`'s Java class extends `Monster`. Slimes and magma cubes,
/// phantoms, ghasts, shulkers and hoglins attack players but don't, so
/// nobody lies awake for them.
fn is_monster(kind: MobKind) -> bool {
    super::mob_steps::monster_splash(kind) && kind != MobKind::Hoglin
}

impl Mob {
    /// `Monster.isPreventingPlayerRest`: every monster does, but a zombified
    /// piglin only while it is angry at that player.
    fn prevents_rest(&self, player: PlayerId) -> bool {
        is_monster(self.kind) && (self.kind != MobKind::ZombifiedPiglin || self.is_angry_at(player))
    }
}

impl Entities {
    /// `ServerPlayer.startSleepInBed`'s search: a monster whose box meets
    /// `(min, max)`.
    pub fn monsters_prevent_rest(&self, player: PlayerId, (min, max): (DVec3, DVec3)) -> bool {
        self.mobs.iter().any(|m| {
            let (lo, hi) = m.aabb();
            lo.cmplt(max).all() && hi.cmpgt(min).all() && m.prevents_rest(player)
        })
    }

    /// `kickVillagerOutOfBed`: the villager asleep in the bed with this head
    /// gets up beside it (`LivingEntity.stopSleeping`) and remembers when
    /// (`LAST_WOKEN`), which keeps it up for [`UP_AFTER_WAKING`]. Returns
    /// whether there was one.
    pub fn turn_out_of_bed(&mut self, world: &World, head: IVec3) -> bool {
        let asleep = |m: &Mob| {
            m.kind == MobKind::Villager
                && m.alive()
                && m.villager.as_ref().is_some_and(|v| v.sleeping)
                && m.pos.floor().as_ivec3() == head
        };
        let Some(i) = self.mobs.iter().position(asleep) else { return false };
        let now = self.game_time;
        let m = &mut self.mobs[i];
        if let Some(v) = &mut m.villager {
            v.sleeping = false;
            v.last_woken = Some(now);
        }
        let facing = world
            .get_block(head)
            .and_then(|half| world.bed_partner(head, half))
            .and_then(|foot| Facing::from_offset(head - foot));
        let beside = facing.and_then(|f| dismount::bed_stand_up(world, head, f, dismount::java_yaw_degrees(m.yaw)));
        let (at, yaw) = beside.unwrap_or_else(|| {
            let at = head.as_dvec3() + DVec3::new(0.5, 1.1, 0.5);
            (at, dismount::look_at_bed(at, head))
        });
        m.pos = at;
        m.previous_pos = at;
        m.vel = DVec3::ZERO;
        m.yaw = yaw;
        m.body_yaw = yaw;
        m.head_yaw = yaw;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::lighting::flat_test_world;

    const HEAD: IVec3 = IVec3::new(8, 64, 8);

    fn keeps_up(kind: MobKind, pos: DVec3) -> bool {
        let mut e = Entities::new(1);
        e.spawn(kind, pos);
        e.monsters_prevent_rest(PlayerId::HOST, crate::simulation::sleep::monster_box(HEAD))
    }

    /// Java's class tree: `getEntitiesOfClass(Monster.class, ..)`.
    #[test]
    fn monsters_keep_a_player_up_but_slimes_phantoms_and_calm_piglins_do_not() {
        let beside = HEAD.as_dvec3() + DVec3::new(2.5, 0.0, 0.5);
        use MobKind as K;
        for kind in [K::Zombie, K::Skeleton, K::Creeper, K::Spider, K::Enderman, K::Witch, K::Pillager, K::Silverfish] {
            assert!(keeps_up(kind, beside), "{kind:?}");
        }
        for kind in [K::Slime, K::MagmaCube, K::Phantom, K::Ghast, K::Shulker, K::Hoglin, K::ZombifiedPiglin, K::Cow] {
            assert!(!keeps_up(kind, beside), "{kind:?}");
        }
    }

    #[test]
    fn an_angry_zombified_piglin_keeps_up_only_the_player_it_is_angry_at() {
        let other = PlayerId(7);
        let mut e = Entities::new(1);
        e.spawn(MobKind::ZombifiedPiglin, HEAD.as_dvec3());
        let area = crate::simulation::sleep::monster_box(HEAD);
        e.mobs[0].angry_player = Some(other);
        assert!(!e.monsters_prevent_rest(other, area), "its anger has run out");
        e.mobs[0].provoked = 20.0;
        assert!(e.monsters_prevent_rest(other, area) && !e.monsters_prevent_rest(PlayerId::HOST, area));
        // `universal_anger`: angry at every player.
        e.mobs[0].angry_player = None;
        e.mobs[0].neutral_universal = true;
        assert!(e.monsters_prevent_rest(PlayerId::HOST, area));
    }

    /// `new AABB(x - 8, y - 5, z - 8, x + 8, y + 5, z + 8)` round the bottom
    /// centre of the head, against the monster's own box.
    #[test]
    fn the_search_reaches_eight_blocks_across_and_five_up_and_down() {
        let at = |x: f64, y: f64, z: f64| {
            keeps_up(MobKind::Zombie, DVec3::new(f64::from(HEAD.x) + 0.5 + x, 64.0 + y, f64::from(HEAD.z) + 0.5 + z))
        };
        // A zombie is 0.6 wide and 1.95 tall (a baby half of that).
        assert!(at(8.1, 0.0, 0.0) && !at(8.4, 0.0, 0.0));
        assert!(at(8.0, 0.0, 8.0), "the corners count: a box, not a ball");
        assert!(at(0.0, 4.9, 0.0) && !at(0.0, 5.1, 0.0));
        assert!(at(0.0, -5.5, 0.0) && !at(0.0, -7.0, 0.0));
    }

    #[test]
    fn a_villager_turned_out_of_bed_stands_beside_it_and_stays_up_for_a_hundred_ticks() {
        let mut w = flat_test_world([glam::IVec2::ZERO, glam::IVec2::new(1, 0)], 63);
        assert!(w.place_colored_bed(HEAD - IVec3::X, IVec3::X, crate::color::DyeColor::Red));
        let mut e = Entities::new(3);
        e.spawn(MobKind::Villager, HEAD.as_dvec3() + DVec3::new(0.5, 0.5625, 0.5));
        e.game_time = 5000;
        e.village_time = 0.75;
        assert!(!e.turn_out_of_bed(&w, HEAD), "it isn't asleep");
        let asleep = |e: &Entities| e.mobs[0].villager.as_ref().unwrap().sleeping;
        e.mobs[0].villager.as_mut().unwrap().home = Some(HEAD);
        let pass = |e: &mut Entities, w: &World, now: i64| {
            e.game_time = now;
            e.village_timer = 0.0;
            e.village_upkeep(0.05, w);
        };
        pass(&mut e, &w, 5000);
        assert!(asleep(&e));
        assert!(!e.turn_out_of_bed(&w, HEAD - IVec3::X), "only by the head it lies on");
        assert!(e.turn_out_of_bed(&w, HEAD));
        assert!(!asleep(&e) && !e.turn_out_of_bed(&w, HEAD));
        let pos = e.mobs[0].pos;
        assert_eq!(pos.y, 64.0, "on the floor");
        assert_ne!(pos.floor().as_ivec3(), HEAD);
        // `SleepInBed.checkExtraStartConditions`, saved with the villager.
        assert!(e.villagers_to_string().contains(r#""woken":5000"#));
        pass(&mut e, &w, 5099);
        assert!(!asleep(&e));
        pass(&mut e, &w, 5100);
        assert!(asleep(&e), "back to bed");
        assert!(!e.villagers_to_string().contains("woken"), "an old waking isn't saved");
    }

    /// `LAST_WOKEN` is kept with the villager wherever it goes: in its
    /// chunk's record, and through a portal.
    #[test]
    fn a_villager_turned_out_of_bed_remembers_it_in_an_unloaded_chunk_and_through_a_portal() {
        use crate::world::region::RegionStore;
        let dir = std::env::temp_dir().join(format!("voxelcraft-woken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut w = crate::world::World::new_headless(
            std::sync::Arc::new(crate::world::terrain::Generator::new(3)),
            Default::default(),
            2,
        );
        w.attach_regions(RegionStore::open(&dir, true).unwrap().0, Some(Default::default()), 0, true);
        w.load_test_column(glam::IVec2::ZERO, 63);
        let mut e = Entities::new(3);
        e.game_time = 411;
        for (x, woken) in [(4.5, 400), (9.5, 300)] {
            e.spawn(MobKind::Villager, DVec3::new(x, 64.0, 4.5));
            e.mobs.last_mut().unwrap().villager.as_mut().unwrap().last_woken = Some(woken);
        }
        let woken =
            |e: &Entities| -> Vec<_> { e.mobs.iter().map(|m| m.villager.as_ref().unwrap().last_woken).collect() };
        e.sync_chunk_entities(&mut w);
        w.unload_test_column(glam::IVec2::ZERO);
        e.sync_chunk_entities(&mut w);
        assert!(e.mobs.is_empty() && e.stored_entities() == 0, "both are in the record");
        w.flush_regions().unwrap();
        w.load_test_column(glam::IVec2::ZERO, 63);
        e.sync_chunk_entities(&mut w);
        assert_eq!(woken(&e), [Some(400), None], "an old waking isn't kept");
        drop(w);
        std::fs::remove_dir_all(dir).unwrap();

        // A level file saved before the first tick, when the time isn't
        // known yet, still has it.
        let mut opened = Entities::new(4);
        opened.load_villagers(&e.villagers_to_string());
        let mut again = Entities::new(5);
        again.load_villagers(&opened.villagers_to_string());
        assert_eq!(woken(&again), [Some(400), None]);
        // In a boat that leaves by a portal.
        let boat = e.spawn_cart(crate::entity::minecart::CartKind::Boat { wood: 0, chest: false }, e.mobs[0].pos);
        e.mobs[0].riding = Some(boat);
        let trip = e.take_vehicle(boat).unwrap();
        let mut there = Entities::new(6);
        there.arrive(&trip.batch, DVec3::new(0.5, 70.0, 0.5), None, 0.0, false);
        assert_eq!(woken(&there), [Some(400)]);
        // Damaged times are no trouble.
        there.mobs[0].villager.as_mut().unwrap().last_woken = Some(i64::MIN);
        assert!(!there.villagers_to_string().contains("woken"));
    }
}
