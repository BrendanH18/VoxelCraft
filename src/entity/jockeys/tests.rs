//! Jockeys against Java 26.4.1's `Spider`, `Zombie` and `Chicken`.
use super::*;
use crate::entity::equipment::Slot;
use crate::entity::{Ctx, EntityEvent, PlayerId, Target};
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        players,
        daylight: 0.0,
        spawn_light: SpawnLight::NIGHT,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// Spawns one `kind` as a spawner, an egg or `/summon` does, `x` blocks out.
fn finalized(kind: MobKind, x: usize, prepare: impl Fn(&mut Entities)) -> Entities {
    let mut e = Entities::new(x as u64);
    e.spawn(kind, DVec3::new(x as f64 + 0.5, 1.0, 0.5));
    prepare(&mut e);
    e.finalize_company(Some(Biome::Plains), 0);
    e
}

fn vehicle_of(e: &Entities, i: usize) -> Option<&Mob> {
    let id = e.mobs[i].riding?;
    e.mobs.iter().find(|m| MOB_VEHICLE | m.uid == id)
}

/// `Spider.finalizeSpawn`: `nextInt(100) == 0`, and no cave spider.
#[test]
fn one_spider_in_a_hundred_carries_a_skeleton() {
    let mut jockeys = 0;
    for x in 0..5000 {
        let e = finalized(MobKind::Spider, x, |_| ());
        assert_eq!(e.mobs[0].kind, MobKind::Spider);
        if e.mobs.len() == 1 {
            continue;
        }
        jockeys += 1;
        let rider = &e.mobs[1];
        assert_eq!((e.mobs.len(), rider.kind), (2, MobKind::Skeleton));
        assert_eq!(rider.equipment.get(Slot::MainHand).map(|s| s.item), Some(Item::BOW));
        assert_eq!(vehicle_of(&e, 1).map(|m| m.kind), Some(MobKind::Spider));
        assert!(rider.pos.y > e.mobs[0].pos.y, "it sits on the spider");
        assert!(!rider.persistent, "nothing in `finalizeSpawn` keeps it");
    }
    assert!((25..=80).contains(&jockeys), "{jockeys} of 5000");
    for x in 0..1000 {
        assert_eq!(finalized(MobKind::CaveSpider, x, |_| ()).mobs.len(), 1);
    }
}

/// `SpiderEffectsGroupData.setRandomEffect`: only on Hard, a tenth of the
/// special multiplier, and by `nextInt(5)`.
#[test]
fn hards_spiders_may_share_an_effect() {
    let mut rng = Rng::new(4);
    let mut roll = |difficulty, special| {
        let mut n = [0; 4];
        for _ in 0..20_000 {
            match spider_effect(difficulty, special, &mut rng) {
                Some(Effect::Speed) => n[0] += 1,
                Some(Effect::Strength) => n[1] += 1,
                Some(Effect::Regeneration) => n[2] += 1,
                Some(Effect::Invisibility) => n[3] += 1,
                Some(other) => panic!("{other:?}"),
                None => {}
            }
        }
        n
    };
    assert_eq!(roll(Difficulty::Normal, 1.0), [0; 4]);
    assert_eq!(roll(Difficulty::Hard, 0.0), [0; 4]);
    let n = roll(Difficulty::Hard, 1.0);
    assert!((680..=920).contains(&n[0]), "two in five: {n:?}");
    assert!(n[1..].iter().all(|n| (320..=480).contains(n)), "{n:?}");
}

/// `Zombie.finalizeSpawn`: a baby takes a free chicken nearby one time in
/// twenty, and brings its own one time in twenty of the rest. A grown one
/// never rides.
#[test]
fn baby_zombies_ride_chickens() {
    for kind in [MobKind::Zombie, MobKind::Husk, MobKind::ZombieVillager, MobKind::Drowned, MobKind::ZombifiedPiglin] {
        let (mut babies, mut found, mut brought) = (0, 0, 0);
        for x in 0..4000 {
            let e = finalized(kind, x, |e| {
                e.mobs[0].baby = true;
                e.spawn(MobKind::Chicken, e.mobs[0].pos + DVec3::new(4.0, 0.0, 0.0));
            });
            assert!(e.mobs[1].persistent || e.mobs[1].chicken_jockey(), "a chicken stays until it is a jockey's");
            if !e.mobs[0].baby {
                assert_eq!((kind, e.mobs.len()), (MobKind::ZombifiedPiglin, 2), "only it rolls its age here");
                continue;
            }
            babies += 1;
            let Some(chicken) = vehicle_of(&e, 0) else {
                assert_eq!(e.mobs.len(), 2);
                continue;
            };
            assert!(chicken.kind == MobKind::Chicken && chicken.chicken_jockey() && !chicken.persistent);
            if e.mobs.len() == 2 {
                found += 1;
            } else {
                brought += 1;
                assert!(!e.mobs[1].chicken_jockey(), "the other chicken is nobody's");
            }
        }
        // `getSpawnAsBabyOdds` of 4000 is 200 babies for the piglin.
        let expected = f64::from(babies) * CHICKEN_JOCKEY_CHANCE;
        let near = |n: i32| (f64::from(n) - expected).abs() < 5.0 * expected.sqrt() + 1.0;
        assert!(babies == 4000 || (130..=280).contains(&babies), "{kind:?}: {babies}");
        assert!(near(found) && near(brought), "{kind:?}: {found} found, {brought} brought of {babies}");
    }
    for x in 0..500 {
        let e = finalized(MobKind::Zombie, x, |e| {
            e.mobs[0].baby = false;
            e.spawn(MobKind::Chicken, e.mobs[0].pos + DVec3::X);
        });
        assert!(e.mobs.len() == 2 && e.mobs[0].riding.is_none());
    }
}

/// `ENTITY_NOT_BEING_RIDDEN` within `inflate(5, 3, 5)`.
#[test]
fn a_baby_takes_only_a_free_chicken_within_reach() {
    let free = |offset: DVec3, taken: bool| {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 20.0, 0.5));
        e.mobs[0].baby = true;
        e.spawn(MobKind::Chicken, e.mobs[0].pos + offset);
        if taken {
            e.spawn(MobKind::Zombie, e.mobs[1].pos);
            e.ensure_mob_ids();
            e.mobs[2].riding = Some(MOB_VEHICLE | e.mobs[1].uid);
        }
        e.free_chicken_near(0)
    };
    assert_eq!(free(DVec3::new(5.2, 0.0, 0.0), false), Some(1));
    assert_eq!(free(DVec3::new(5.6, 0.0, 0.0), false), None);
    assert_eq!(free(DVec3::new(0.0, 3.8, 0.0), false), Some(1), "a baby is under a block tall");
    assert_eq!(free(DVec3::new(0.0, 4.2, 0.0), false), None);
    assert_eq!(free(DVec3::X, true), None, "someone rides it");
}

/// A pack's first zombie decides for all (`ZombieGroupData`).
#[test]
fn a_pack_of_zombies_is_all_babies_or_none() {
    let mut group = PackGroup::default();
    let mut e = Entities::new(2);
    for (i, baby) in [true, false, false].into_iter().enumerate() {
        e.spawn(MobKind::Zombie, DVec3::new(i as f64, 1.0, 0.0));
        e.mobs[i].baby = baby;
        e.share_babies(i, &mut group);
    }
    assert!(e.mobs.iter().all(|m| m.baby));
}

fn chicken_jockey() -> Entities {
    let mut e = Entities::new(7);
    e.spawn(MobKind::Zombie, DVec3::new(0.5, 1.0, 0.5));
    e.spawn(MobKind::Chicken, DVec3::new(0.5, 1.0, 0.5));
    e.mobs[0].baby = true;
    e.mobs[1].baby = false;
    e.mobs[1].become_jockey_chicken();
    e.ensure_mob_ids();
    e.mobs[0].riding = Some(MOB_VEHICLE | e.mobs[1].uid);
    e.position_mob_riders();
    e
}

/// `Chicken.addAdditionalSaveData`, and the rider still on it; a chicken
/// nobody rode writes nothing new.
#[test]
fn a_chicken_jockey_survives_a_reload() {
    let e = chicken_jockey();
    let mut back = Entities::new(8);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    assert_eq!(back.mobs.len(), 2);
    let zombie = back.mobs.iter().position(|m| m.kind == MobKind::Zombie).unwrap();
    assert!(back.mobs[zombie].baby);
    let chicken = vehicle_of(&back, zombie).expect("it still rides");
    assert!(chicken.chicken_jockey() && !chicken.persistent);

    let mut plain = Entities::new(9);
    plain.spawn(MobKind::Chicken, DVec3::ZERO);
    assert!(!plain.nether_mobs_to_string().contains("chicken_jockey"));
}

/// `Chicken.aiStep`: a jockey's chicken lays no eggs, and it is worth 10
/// experience.
#[test]
fn a_jockeys_chicken_lays_no_eggs_and_gives_ten_experience() {
    let world = Grid::flat(0);
    for jockey in [true, false] {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Chicken, DVec3::new(0.5, 1.0, 0.5));
        e.mobs[0].baby = false;
        e.mobs[0].egg_timer = 0.2;
        if jockey {
            e.mobs[0].become_jockey_chicken();
        }
        let near = Target::new(PlayerId::HOST, DVec3::new(8.5, 1.0, 0.5), true);
        for _ in 0..20 {
            e.update(0.05, &world, &ctx(vec![near]));
        }
        assert_eq!(e.items.len(), usize::from(!jockey), "eggs");
        e.items.clear();
        let mut rng = Rng::new(1);
        e.mobs[0].damage(100.0, None, &mut rng);
        let at = e.mobs[0].pos;
        e.drop_loot_with_fire(MobKind::Chicken, at, 0, false, true);
        let xp: u32 = e.orbs.iter().map(|o| o.value * o.count).sum();
        if jockey {
            assert_eq!(xp, CHICKEN_JOCKEY_XP);
        } else {
            assert!((1..=3).contains(&xp), "{xp}");
        }
    }
}

/// `Chicken.removeWhenFarAway`: a jockey's chicken goes away far from
/// players; another chicken and a named one stay.
#[test]
fn a_jockeys_chicken_despawns_far_away() {
    let world = Grid::flat(0);
    let left = |jockey: bool, name: Option<&str>| {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Chicken, DVec3::new(0.5, 1.0, 0.5));
        if let Some(name) = name {
            e.mobs[0].name = crate::inventory::StackName::new(name).unwrap();
        }
        if jockey {
            e.mobs[0].become_jockey_chicken();
        }
        let far = Target::new(PlayerId::HOST, DVec3::new(200.5, 1.0, 0.5), true);
        for _ in 0..40 {
            e.update(0.05, &world, &ctx(vec![far]));
        }
        e.mobs.len()
    };
    assert_eq!(left(true, None), 0);
    assert_eq!(left(false, None), 1);
    assert_eq!(left(true, Some("Nugget")), 1);

    // Its rider doesn't hold it, and goes the same way.
    let mut e = chicken_jockey();
    let far = Target::new(PlayerId::HOST, DVec3::new(200.5, 1.0, 0.5), true);
    for _ in 0..40 {
        e.update(0.05, &world, &ctx(vec![far]));
    }
    assert_eq!(e.mobs.len(), 0);
}

/// `Mob.requiresCustomPersistence` holds it while a lead is on, and
/// `Animal`'s own rule, which keeps what a player fed or led, isn't a
/// jockey's chicken's.
#[test]
fn a_lead_holds_a_jockeys_chicken_only_while_it_is_on() {
    let post = glam::IVec3::new(2, 1, 0);
    let mut world = Grid::flat(1);
    world.set(post, crate::world::block::Block::OAK_FENCE);
    let alone = || {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Chicken, DVec3::new(0.5, 1.0, 0.5));
        e.mobs[0].baby = false;
        e
    };
    let away = |e: &mut Entities| {
        let far = Target::new(PlayerId::HOST, DVec3::new(200.5, 1.0, 0.5), true);
        for _ in 0..40 {
            e.update(0.05, &world, &ctx(vec![far]));
        }
        e.mobs.len()
    };
    let tie = |e: &mut Entities| {
        let lead = crate::inventory::Stack::new(Item::LEAD, 1);
        assert_eq!(e.use_lead_or_name(0, Some(lead), PlayerId::HOST, false), Some(true));
        assert!(e.use_fence_knot(PlayerId::HOST, post));
    };
    for tied_first in [false, true] {
        let mut e = alone();
        if tied_first {
            tie(&mut e);
        }
        e.mobs[0].become_jockey_chicken();
        if !tied_first {
            tie(&mut e);
        }
        assert_eq!(away(&mut e), 1, "tied up, it stays");
        let mut back = Entities::new(8);
        back.load_nether_mobs(&e.nether_mobs_to_string());
        assert_eq!(away(&mut back), 1, "also after a reload");
        for mut e in [e, back] {
            assert!(e.shear_leashes(0, Some(PlayerId::HOST)));
            assert_eq!(away(&mut e), 0, "let go, it leaves");
        }
    }

    let mut e = alone();
    e.mobs[0].become_jockey_chicken();
    let seeds = crate::inventory::Stack::new(Item::WHEAT_SEEDS, 1);
    assert_eq!(e.use_animal(0, Some(seeds), PlayerId::HOST), Some(true));
    assert_eq!(away(&mut e), 0, "feeding it doesn't keep it");
}

/// `getBaseExperienceReward` is the dying mob's own.
#[test]
fn a_mob_that_dies_with_a_jockeys_chicken_keeps_its_own_worth() {
    let mut e = chicken_jockey();
    let at = e.mobs[1].pos;
    e.spawn(MobKind::Cow, at);
    let mut rng = Rng::new(1);
    e.mobs[1].damage(100.0, None, &mut rng);
    e.mobs[2].damage(100.0, None, &mut rng);
    e.drop_loot_with_fire(MobKind::Cow, at, 0, false, true);
    let xp: u32 = e.orbs.iter().map(|o| o.value * o.count).sum();
    assert!((1..=3).contains(&xp), "{xp}");
}

/// `OceanRuinPieces` finalizes its drowned (`EntitySpawnReason.STRUCTURE`),
/// so a baby among them may ride too.
#[test]
fn an_ocean_ruins_drowned_may_ride_chickens() {
    use crate::world::block::Block;
    use crate::world::temples::{Built, Kind};
    use crate::world::terrain::{Generation, Generator};
    use std::sync::Arc;
    struct Ruin(Arc<Built>);
    impl crate::physics::BlockSource for Ruin {
        fn block(&self, _: glam::IVec3) -> Option<Block> {
            Some(Block::AIR)
        }
    }
    impl crate::entity::MobWorld for Ruin {
        fn loaded(&self, _: glam::IVec3) -> bool {
            true
        }
        fn exposed(&self, _: glam::IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(0)
        }
        fn structures_near(&self, _: glam::IVec3, _: i32) -> Vec<Arc<Built>> {
            vec![self.0.clone()]
        }
    }
    let generator = Generator::with_generation(42, Dimension::Overworld, Generation::V4);
    let at = generator.temples.nearest(&generator, Kind::OceanRuin, glam::IVec2::ZERO, 20_000).unwrap();
    let ruin = generator.temples.near(&generator, at, 200).into_iter().find(|b| b.kind == Kind::OceanRuin).unwrap();
    let drowned = ruin.residents.iter().filter(|r| r.0 == MobKind::Drowned).count();
    assert!(drowned > 0);
    let world = Ruin(ruin);
    let (mut babies, mut riding) = (0, 0);
    for seed in 0..3000 {
        let mut e = Entities::new(seed);
        let host = Target::new(PlayerId::HOST, DVec3::ZERO, true);
        e.populate_structures(1.0, &world, &ctx(vec![host]), Difficulty::Normal);
        assert_eq!(e.count(MobKind::Drowned), drowned);
        for m in e.mobs.iter().filter(|m| m.kind == MobKind::Drowned) {
            assert!(m.persistent, "`setPersistenceRequired`");
            babies += usize::from(m.baby);
            riding += usize::from(m.riding.is_some());
        }
        assert!(e.mobs.iter().all(|m| m.kind == MobKind::Drowned || m.chicken_jockey() && !m.persistent));
    }
    let expected = babies as f64 * (CHICKEN_JOCKEY_CHANCE * 2.0);
    assert!(riding > 0 && (riding as f64 - expected).abs() < 5.0 * expected.sqrt(), "{riding} of {babies} babies");
}

/// `Mob.getControlledVehicle`: the baby runs its chicken at the player and
/// hits from its back, and a skeleton brings its spider into bow range.
#[test]
fn a_passenger_drives_its_mount() {
    let world = Grid::flat(0);
    let player = |x| Target::new(PlayerId(7), DVec3::new(x, 1.0, 0.5), true);
    let mut e = chicken_jockey();
    let mut hits = 0;
    for _ in 0..200 {
        let events = e.update_difficulty(0.05, &world, &ctx(vec![player(10.5)]), Difficulty::Normal);
        hits += events.iter().filter(|ev| matches!(ev, EntityEvent::OwnerHurt { player: PlayerId(7), .. })).count();
    }
    assert_eq!(vehicle_of(&e, 0).map(|m| m.kind), Some(MobKind::Chicken));
    assert!(e.mobs[1].pos.x > 8.0, "the chicken ran to {}", e.mobs[1].pos.x);
    assert!((e.mobs[0].pos - e.mobs[1].pos).with_y(0.0).length() < 0.5, "with the baby on it");
    assert!(hits > 0);

    let mut e = Entities::new(5);
    e.spawn(MobKind::Spider, DVec3::new(0.5, 1.0, 0.5));
    e.spawn(MobKind::Skeleton, DVec3::new(0.5, 1.0, 0.5));
    e.ensure_mob_ids();
    e.mobs[1].riding = Some(MOB_VEHICLE | e.mobs[0].uid);
    e.position_mob_riders();
    let mut shots = 0;
    for _ in 0..300 {
        let before = e.arrows.len();
        e.update_difficulty(0.05, &world, &ctx(vec![player(14.0)]), Difficulty::Normal);
        shots += usize::from(e.arrows.len() > before);
    }
    assert!(shots > 0);
    assert!(e.mobs[1].riding.is_some());
    // The skeleton shoots from up to 15 blocks and never bites; a spider of
    // its own would have run right up to the player.
    let apart = (e.mobs[0].pos - DVec3::new(14.0, 1.0, 0.5)).with_y(0.0).length();
    assert!((3.0..=15.0).contains(&apart), "{apart}");
}

/// The chicken jumps for its rider, onto a step one block high.
#[test]
fn a_chicken_jockey_climbs_a_step() {
    let mut world = Grid::flat(1);
    for x in 5..14 {
        for z in -6..7 {
            world.set(glam::IVec3::new(x, 1, z), crate::world::block::Block::STONE);
        }
    }
    let mut e = chicken_jockey();
    let player = Target::new(PlayerId(7), DVec3::new(9.5, 2.0, 0.5), true);
    let mut nearest = f64::MAX;
    for _ in 0..200 {
        e.update_difficulty(0.05, &world, &ctx(vec![player]), Difficulty::Normal);
        nearest = nearest.min((e.mobs[1].pos - player.pos).length());
    }
    assert!(nearest < 2.0, "{nearest}");
    assert!(e.mobs[0].riding.is_some());
}

/// Eggs, dispensers and `/summon` go the same way.
#[test]
fn a_spawn_egg_can_bring_a_jockey() {
    let world = Grid::flat(0);
    let mut jockeys = 0;
    for x in 0..3000 {
        let mut e = Entities::new(x);
        let cell = glam::IVec3::new(x as i32, 1, 0);
        let i = e.spawn_from_egg(&world, MobKind::Spider, cell, false, false).unwrap();
        assert_eq!(e.mobs[i].kind, MobKind::Spider);
        jockeys += usize::from(e.mobs.iter().any(|m| m.kind == MobKind::Skeleton && m.riding.is_some()));
    }
    assert!((10..=55).contains(&jockeys), "{jockeys} of 3000");
}

/// `Entity.push`: a rider doesn't push its mount, so a jockey with nothing
/// to do stands still between strolls.
#[test]
fn a_rider_does_not_push_its_mount() {
    let world = Grid::flat(0);
    let mut e = chicken_jockey();
    let creative = Target::new(PlayerId::HOST, DVec3::new(0.5, 1.0, 3.4), false);
    let mut still = 0;
    for _ in 0..400 {
        let before = e.mobs[1].pos;
        e.update_difficulty(0.05, &world, &ctx(vec![creative]), Difficulty::Normal);
        still += usize::from((e.mobs[1].pos - before).length() < 1e-6);
    }
    assert!(still > 50, "{still} of 400 ticks");
}
