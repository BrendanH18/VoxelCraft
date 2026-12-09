//! v1.9 Track 4: the frostbite and 26.4's zombie conversions against the
//! Java 26.4 sources and fixtures.
use glam::{DVec3, IVec3};

use super::*;
use crate::entity::equipment::Slot;
use crate::entity::{Ctx, Entities, EntityEvent, PlayerId, Target};
use crate::physics::test_util::Grid;
use crate::world::terrain::Dimension;

const ATTRIBUTES: &str = include_str!("../../../tests/fixtures/java/26.4/default_attributes.json");
const FIXTURE: &str = include_str!("../../../tests/fixtures/java/26.4/frostbite.json");

fn snow_world() -> Grid {
    let mut world = Grid::flat(10);
    world.set(IVec3::new(0, 10, 0), crate::world::scaffolding::POWDER_SNOW);
    world
}

fn night(players: Vec<Target>) -> Ctx {
    Ctx {
        players,
        spawning: false,
        daylight: 0.,
        raining: false,
        dimension: Dimension::Overworld,
        spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
    }
}

#[test]
fn attributes_and_shape_match_the_26_4_fixture() {
    let v: serde_json::Value = serde_json::from_str(ATTRIBUTES).unwrap();
    let base = &v["entities"]["frostbite"]["base"];
    assert_eq!(base["max_health"].as_f64(), Some(f64::from(MAX_HEALTH)));
    assert_eq!(base["movement_speed"].as_f64(), Some(MOVEMENT_SPEED));
    assert_eq!(base["attack_damage"].as_f64(), Some(3.0));
    assert_eq!(base["follow_range"].as_f64(), Some(MobKind::Frostbite.follow_range_base()));
    assert_eq!(MobKind::Frostbite.max_health(), 24.0);
    assert_eq!(crate::entity::mob::goals::movement_speed(MobKind::Frostbite), MOVEMENT_SPEED);
    // `EntityTypes.FROSTBITE`: the zombie's `sized(0.6, 1.95)`.
    assert_eq!(MobKind::Frostbite.shape(), MobKind::Zombie.shape());
    assert!(MobKind::Frostbite.is_zombie() && MobKind::Frostbite.is_hostile());
    assert!(MobKind::Frostbite.burns_in_sun());
    assert_eq!(MobKind::Frostbite.creature(), crate::enchant::Creature::Undead);
}

#[test]
fn ranged_intervals_spread_and_attack_times_follow_ranged_attack_goal() {
    use crate::simulation::difficulty::Difficulty as D;
    assert_eq!(ranged_interval(D::Peaceful), (20, 40));
    assert_eq!(ranged_interval(D::Easy), (60, 60));
    assert_eq!(ranged_interval(D::Normal), (20, 40));
    assert_eq!(ranged_interval(D::Hard), (15, 30));
    assert_eq!([D::Peaceful, D::Easy, D::Normal, D::Hard].map(throw_uncertainty), [14.0, 10.0, 6.0, 2.0]);
    use crate::entity::mob::hostile::frostbite_attack_times as times;
    // `floor(dist × (max − min) + min)` after a throw; `floor(lerp(...))`
    // for the first one.
    assert_eq!(times(0.5, 64.0, (20, 40)), (30, 30));
    assert_eq!(times(1.0, 256.0, (20, 40)), (40, 40));
    assert_eq!(times(0.3125, 25.0, (15, 30)), (19, 19));
    assert!((TRAJECTORY_CORRECTION - 0.12).abs() < 1e-12);
    assert_eq!(ICE_BALL_PROJECTILE.gravity(), 0.03);
}

#[test]
fn spawn_equipment_rolls_an_ice_ball_a_quarter_of_the_time() {
    let mut rng = crate::entity::Rng::new(4);
    let rolls = 4000;
    let held = (0..rolls).filter(|_| roll_ice_ball(&mut rng).is_some()).count();
    assert!((900..1100).contains(&held), "{held}");
}

#[test]
fn freezing_turns_zombies_husks_and_drowned_and_leather_stops_it() {
    let world = snow_world();
    for (from, to) in [
        (MobKind::Zombie, MobKind::Frostbite),
        (MobKind::Husk, MobKind::Zombie),
        (MobKind::Drowned, MobKind::Zombie),
        (MobKind::Skeleton, MobKind::Stray),
    ] {
        let mut mob = Mob::new(from, DVec3::new(0.5, 10., 0.5), 0.);
        mob.uid = 9;
        mob.health = 5.0;
        mob.baby = from != MobKind::Skeleton;
        mob.equipment.wear(
            crate::item::ArmorPiece::Helmet,
            crate::entity::armor::ArmorKind::Iron,
            crate::enchant::Enchants::NONE,
        );
        for tick in 0..440 {
            assert_eq!(mob.freeze_in_powder_snow(0.05, &world), None, "{from:?} early at {tick}");
            // The shake starts with the 300-tick countdown.
            assert_eq!(mob.freeze_converting(), tick >= 139, "{from:?} at {tick}");
        }
        assert_eq!(mob.freeze_in_powder_snow(0.05, &world), Some(from));
        assert_eq!(mob.kind, to);
        assert_eq!((mob.uid, mob.health), (9, to.max_health()));
        assert_eq!(mob.baby, from != MobKind::Skeleton);
        assert_eq!(
            mob.equipment.armor_kind(crate::item::ArmorPiece::Helmet),
            Some(crate::entity::armor::ArmorKind::Iron)
        );
        // Leather armor (`#freeze_immune_wearables`) in any armor slot
        // keeps the clock from running.
        let mut dressed = Mob::new(from, DVec3::new(0.5, 10., 0.5), 0.);
        dressed.equipment.wear(
            crate::item::ArmorPiece::Boots,
            crate::entity::armor::ArmorKind::Leather,
            crate::enchant::Enchants::NONE,
        );
        assert!(wears_freeze_immune(&dressed));
        for _ in 0..1000 {
            assert_eq!(dressed.freeze_in_powder_snow(0.05, &world), None);
        }
        assert_eq!(dressed.kind, from);
        assert!(!dressed.freeze_converting());
    }
    // The frostbite, zombie villager and zombified piglin don't freeze.
    for kind in [MobKind::Frostbite, MobKind::ZombieVillager, MobKind::ZombifiedPiglin, MobKind::Stray] {
        let mut mob = Mob::new(kind, DVec3::new(0.5, 10., 0.5), 0.);
        for _ in 0..1000 {
            assert_eq!(mob.freeze_in_powder_snow(0.05, &world), None);
        }
        assert_eq!(mob.kind, kind);
    }
}

#[test]
fn a_freezing_conversion_survives_save_and_reload() {
    let mut e = Entities::new(41);
    e.spawn(MobKind::Zombie, DVec3::new(0.5, 10., 0.5));
    let world = snow_world();
    let m = &mut e.mobs[0];
    m.persistent = true;
    m.equipment.set(Slot::MainHand, Some(crate::inventory::Stack::new(crate::item::Item::BOW, 1)));
    for _ in 0..200 {
        m.freeze_in_powder_snow(0.05, &world);
    }
    assert!(m.freeze_converting());
    let saved = e.nether_mobs_to_string();
    let mut restored = Entities::new(42);
    restored.load_nether_mobs(&saved);
    let m = &mut restored.mobs[0];
    assert_eq!(m.kind, MobKind::Zombie);
    assert!(m.freeze_converting());
    // 60 of the 300 countdown ticks ran before the save.
    let mut left = 0;
    while m.freeze_in_powder_snow(0.05, &world).is_none() {
        left += 1;
        assert!(left < 400);
    }
    assert_eq!(left, 240);
    assert_eq!(m.kind, MobKind::Frostbite);
    assert_eq!(m.equipment.main_hand().map(|s| s.item), Some(crate::item::Item::BOW));
    // The replica's look carries the shake.
    let mut zombie = Mob::new(MobKind::Zombie, DVec3::new(0.5, 10., 0.5), 0.);
    for _ in 0..150 {
        zombie.freeze_in_powder_snow(0.05, &world);
    }
    let mut replica = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.);
    replica.apply_look(&zombie.look());
    assert!(replica.freeze_converting());
}

/// A world that is all water or all air.
struct Water(bool);
impl crate::physics::BlockSource for Water {
    fn block(&self, _: IVec3) -> Option<crate::world::block::Block> {
        Some(if self.0 { crate::world::block::Block::WATER } else { crate::world::block::Block::AIR })
    }
}
impl crate::entity::MobWorld for Water {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn exposed(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        None
    }
}

#[test]
fn a_frostbite_under_water_becomes_a_zombie_and_saves_its_clock() {
    let mut e = Entities::new(43);
    e.spawn(MobKind::Frostbite, DVec3::ZERO);
    let m = &mut e.mobs[0];
    m.persistent = true;
    for _ in 0..700 {
        m.tick_water_conversion(0.05, &Water(true));
    }
    assert!(m.water_conversion.shaking());
    let saved = e.nether_mobs_to_string();
    let mut restored = Entities::new(44);
    restored.load_nether_mobs(&saved);
    let m = &mut restored.mobs[0];
    assert_eq!(m.kind, MobKind::Frostbite);
    for _ in 0..201 {
        m.tick_water_conversion(0.05, &Water(true));
    }
    assert_eq!(m.kind, MobKind::Zombie);
    assert_eq!(m.cry_after, Some(crate::entity::MobSound::Event(crate::event_cues::Cue::FrostbiteConvertedToZombie)));
}

#[test]
fn melee_hits_every_30_ticks() {
    let mut e = Entities::new(45);
    e.spawn(MobKind::Frostbite, DVec3::new(0.5, 10., 0.5));
    e.mobs[0].equipment.set(Slot::MainHand, None);
    let world = Grid::flat(10);
    let ctx = night(vec![Target::new(PlayerId(3), DVec3::new(1.3, 10., 0.5), true)]);
    let mut hits = Vec::new();
    for tick in 0..200 {
        let events = e.update_difficulty(0.05, &world, &ctx, crate::simulation::difficulty::Difficulty::Normal);
        e.mobs[0].pos = DVec3::new(0.5, 10., 0.5);
        if events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { player: PlayerId(3), .. })) {
            hits.push(tick);
        }
        // `Frostbite.doHurtTarget`: Freezing for 60 ticks.
        let hit = events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. }));
        let froze = events.iter().any(|ev| {
            matches!(
                ev,
                EntityEvent::PlayerEffect {
                    effect: crate::simulation::effects::Effect::Freezing,
                    ticks: FREEZING_TICKS_ON_MELEE,
                    ..
                }
            )
        });
        assert_eq!(hit, froze);
    }
    assert!(hits.len() >= 3, "{hits:?}");
    assert!(hits.windows(2).all(|w| w[1] - w[0] == 30), "{hits:?}");
}

#[test]
fn an_armed_frostbite_throws_ice_balls_from_range_and_closes_in_to_hit() {
    let ball = ICE_BALL;
    let mut e = Entities::new(46);
    e.spawn(MobKind::Frostbite, DVec3::new(0.5, 10., 0.5));
    e.mobs[0].equipment.set(Slot::MainHand, Some(crate::inventory::Stack::new(ball, 1)));
    let world = Grid::flat(10);
    let ctx = night(vec![Target::new(PlayerId(5), DVec3::new(10.5, 10., 0.5), true)]);
    let mut throws = 0;
    for _ in 0..120 {
        let events = e.update_difficulty(0.05, &world, &ctx, crate::simulation::difficulty::Difficulty::Normal);
        throws += events
            .iter()
            .filter(|ev| {
                matches!(ev, EntityEvent::Sound { sound: crate::entity::MobSound::Event(c), .. } if *c == crate::event_cues::Cue::FrostbiteThrow)
            })
            .count();
        // Hold it at range: `RangedAttackGoal` keeps walking in.
        e.mobs[0].pos = DVec3::new(0.5, 10., 0.5);
    }
    assert!(throws >= 2, "{throws}");
    // The ball stays in its hand (`performRangedAttack` copies it).
    assert_eq!(e.mobs[0].equipment.main_hand().map(|s| s.item), Some(ball));
    assert!(!e.thrown.is_empty() || throws > 0);
}

#[test]
fn drops_follow_entities_frostbite() {
    let mut rng = crate::entity::Rng::new(7);
    let mut flesh = [0u32; 4];
    for _ in 0..4000 {
        for (item, count) in MobKind::Frostbite.drops(&mut rng, 0) {
            if item == crate::item::Item::ROTTEN_FLESH {
                flesh[usize::from(count).min(3)] += 1;
            } else {
                assert_eq!(item, ICE_BALL);
                assert!((1..=3).contains(&count));
            }
        }
    }
    // Rotten flesh `uniform(0, 2)`: never more than 2 without Looting.
    assert_eq!(flesh[3], 0);
    assert!(flesh[1] > 0 && flesh[2] > 0);
    let mut most = 0;
    for _ in 0..2000 {
        for (item, c) in MobKind::Frostbite.drops(&mut rng, 3) {
            if item == ICE_BALL {
                most = most.max(c);
            }
        }
    }
    // `uniform(0, 3)` plus `enchanted_count_increase` 0-1 per level.
    assert_eq!(most, 6);
}

/// The 26.4 entity type tags that name the frostbite
/// (`tests/fixtures/java/26.4/frostbite.json`), against the game's built-in
/// membership for every mob kind.
#[test]
fn tags_match_26_4() {
    let fx: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let tags = &fx["entity_type_tags"];
    let members = |tag: &str| -> Vec<String> {
        tags[tag].as_array().unwrap_or_else(|| panic!("{tag}")).iter().map(|v| v.as_str().unwrap().to_owned()).collect()
    };
    let check = |tag: &str, ours: &dyn Fn(MobKind) -> bool, skip: &[&str]| {
        let java = members(tag);
        for kind in MobKind::ALL {
            let id = kind.name().replace(' ', "_");
            if skip.contains(&id.as_str()) {
                continue;
            }
            assert_eq!(ours(kind), java.contains(&id), "#{tag} {id}");
        }
    };
    check("powder_snow_walkable_mobs", &walks_on_powder_snow, &[]);
    check("does_not_break_brittle_ice", &does_not_break_brittle_ice, &[]);
    check("undead", &|k| k.undead(), &[]);
    check("immune_to_freezing", &|k| k.immune_to_freezing_built_in(), &[]);
    // The wither skeleton is in `#burn_in_daylight` but fire-immune, so the
    // game leaves it out of its sun check.
    check("burn_in_daylight", &|k| k.burns_in_sun(), &["wither_skeleton"]);
    assert!(members("zombies").contains(&"frostbite".to_owned()));
    assert!(members("no_anger_from_wind_charge").contains(&"frostbite".to_owned()));
    assert_eq!(fx["preferred_weapons"], serde_json::json!(["ice_ball"]));
    assert!(is_ice_ball(ICE_BALL) && !is_ice_ball(crate::item::Item::SNOWBALL));
    // `Parrot.MOB_SOUND_MAP` gains the frostbite.
    assert_eq!(
        crate::entity::pets::imitation(MobKind::Frostbite),
        Some(Some(crate::event_cues::Cue::ParrotImitateFrostbite))
    );
    for b in [Biome::SnowyPlains, Biome::IceSpikes, Biome::FrozenOcean, Biome::FrozenPeaks, Biome::JaggedPeaks] {
        assert!(spawn_biome(b), "{b:?}");
    }
    assert!(!spawn_biome(Biome::Plains) && !spawn_biome(Biome::Taiga));
}

/// `EntityTypes.FROSTBITE` and the constants of `Frostbite`,
/// `RangedZombie` and `Zombie` this module copies.
#[test]
fn entity_type_and_constants_match_26_4() {
    let fx: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    let t = &fx["entity_type"];
    let shape = MobKind::Frostbite.shape();
    assert_eq!((shape.half_width * 2.0) as f32, t["width"].as_f64().unwrap() as f32);
    assert_eq!(shape.height as f32, t["height"].as_f64().unwrap() as f32);
    let mob = Mob::new(MobKind::Frostbite, DVec3::ZERO, 0.);
    assert_eq!(mob.adult_eye_height() as f32, t["eye_height"].as_f64().unwrap() as f32);
    assert_eq!(t["category"], "monster");
    assert_eq!(t["not_in_peaceful"], true);
    assert_eq!(fx["name"], "Frostbite");
    let c = &fx["constants"];
    assert_eq!(c["frostbite"]["MELEE_ATTACK_TICKS"].as_i64(), Some(i64::from(MELEE_ATTACK_TICKS)));
    assert_eq!(c["frostbite"]["FREEZING_TICKS_ON_MELEE"].as_u64(), Some(u64::from(FREEZING_TICKS_ON_MELEE)));
    assert_eq!(c["frostbite"]["MAX_RANGED_ATTACK_DISTANCE"].as_f64(), Some(MAX_RANGED_ATTACK_DISTANCE));
    assert_eq!(c["ranged_zombie"]["MELEE_MODE_DISTANCE_SQR"].as_f64(), Some(MELEE_MODE_DISTANCE_SQR));
    assert_eq!(c["ranged_zombie"]["RANGED_MODE_DISTANCE_SQR"].as_f64(), Some(RANGED_MODE_DISTANCE_SQR));
    assert_eq!(c["zombie"]["FREEZING_CONVERSION_TICKS"].as_i64(), Some(i64::from(FREEZING_CONVERSION_TIME)));
    // The loot table's two pools: rotten flesh 0-2 and ice balls 0-3, each
    // with Looting's 0-1 per level.
    let pools = fx["loot_table"]["pools"].as_array().unwrap();
    let counts: Vec<_> = pools
        .iter()
        .map(|p| {
            let e = &p["entries"][0];
            let n = &e["modifier"][0]["count"];
            (e["name"].as_str().unwrap(), n["min"].as_i64().unwrap(), n["max"].as_i64().unwrap())
        })
        .collect();
    assert_eq!(counts, [("minecraft:rotten_flesh", 0, 2), ("minecraft:ice_ball", 0, 3)]);
}
