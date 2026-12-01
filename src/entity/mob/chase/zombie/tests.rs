//! v1.0 second gap round R12b: the zombies' table on the shared selector,
//! `ZombieAttackTurtleEggGoal` and `MoveThroughVillageGoal`.
use glam::{DVec3, IVec3};

use super::*;
use crate::entity::{Entities, EntityEvent, PlayerId};
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>, daylight: f32) -> Ctx {
    Ctx {
        players,
        daylight,
        spawn_light: SpawnLight::NIGHT,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// The tables are Java's `registerGoals` and `addBehaviourGoals`, in
/// registration order with their priorities and flags.
#[test]
fn the_tables_are_javas() {
    let (slots, specs) = table(MobKind::Zombie);
    let rows: Vec<(Z, u8, u8, bool)> =
        slots.iter().zip(specs).map(|(&z, s)| (z, s.priority, s.flags, s.every_tick)).collect();
    assert_eq!(
        rows,
        [
            (Z::TurtleEgg, 4, MOVE | JUMP, true),
            (Z::Look, 8, LOOK, false),
            (Z::RandomLook, 8, MOVE | LOOK, true),
            (Z::Spear, 2, MOVE | LOOK, false),
            (Z::Attack, 3, MOVE | LOOK, true),
            (Z::Village, 6, MOVE, false),
            (Z::Stroll, 7, MOVE, false),
        ]
    );
    let (slots, specs) = table(MobKind::ZombifiedPiglin);
    assert!(!slots.contains(&Z::Village), "the zombified piglin replaces `addBehaviourGoals`");
    let attack = slots.iter().position(|&z| z == Z::Attack).unwrap();
    assert_eq!(specs[attack].priority, 2);
    for kind in [MobKind::Zombie, MobKind::Husk, MobKind::ZombieVillager, MobKind::ZombifiedPiglin] {
        assert!(registered(kind));
    }
    assert!(!registered(MobKind::Drowned) && !walks_villages(MobKind::ZombifiedPiglin));
}

/// `ZombieAttackTurtleEggGoal`: under `mobGriefing` a zombie walks to the
/// nearest turtle egg, stamps on it (0.3 down on even ticks, up on odd
/// ones) and breaks it after 60 ticks there; without `mobGriefing` it
/// never starts.
#[test]
fn zombies_walk_to_turtle_eggs_and_stamp_them_out() {
    let egg = IVec3::new(5, 0, 0);
    let mut world = Grid::flat(0);
    world.set(egg, crate::world::overworld_blocks::turtle_eggs(2));
    for griefing in [true, false] {
        let mut e = Entities::new(3);
        e.villager_griefing = griefing;
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5));
        e.mobs[0].persistent = true;
        let c = ctx(Vec::new(), 0.0);
        let mut broke = None;
        let mut stamped = false;
        for tick in 0..600 {
            let events = e.update(0.05, &world, &c);
            stamped |= e.mobs[0].zombie_goals().is_some_and(|z| z.egg.since_reached > 0);
            if events.iter().any(|ev| matches!(ev, EntityEvent::ZombieBrokeEgg { cell } if *cell == egg)) {
                broke = Some(tick);
                break;
            }
        }
        if griefing {
            let tick = broke.unwrap_or_else(|| panic!("never broke the egg; zombie at {:?}", e.mobs[0].pos));
            assert!(stamped && tick > 60, "{tick}");
            assert!(e.mobs[0].pos.distance(egg.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)) < 1.5);
        } else {
            assert_eq!(broke, None, "no `mobGriefing`");
            assert!(!stamped);
        }
    }
}

/// `MoveThroughVillageGoal.canUse`: only at night, near a village, to an
/// occupied village POI it hasn't visited, with a path that the doors it
/// can't break cut short; it leaves the navigation opening doors. Once the
/// path ran out (or the POI is within 4 blocks) the POI counts as visited.
#[test]
fn zombies_walk_through_villages_at_night() {
    let world = Grid::flat(0);
    let poi = IVec3::new(9, 0, 3);
    let mut m = Mob::new(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5), 0.0);
    m.on_ground = true;
    let sense = VillageSense { near: true, pois: vec![poi], sections: vec![IVec3::ZERO] };
    m.zombie_goals_mut().sense = Some(sense.clone());
    let mut rng = Rng::new(9);
    let day = ctx(Vec::new(), 1.0);
    assert!(!m.village_can_use(&world, &day, &mut rng), "only at night");
    let night = ctx(Vec::new(), 0.0);
    let found = (0..20).any(|_| m.village_can_use(&world, &night, &mut rng));
    assert!(found, "a spot in the village with the POI near it");
    let z = m.zombie_goals().unwrap();
    assert_eq!(z.village.poi, poi);
    assert!(z.opens_doors, "`setCanOpenDoors(true)` stays");
    assert!(m.caps(false).can_open_doors);
    let end = z.village.path.as_ref().and_then(|p| p.end()).unwrap();
    assert!((end - poi).abs().max_element() <= 1, "{end:?}");
    m.village_start(&world);
    assert!(m.village_can_continue());
    // Walked to within 4 blocks of it: done, and visited.
    m.pos = poi.as_dvec3() + DVec3::new(0.5, 0.0, -2.5);
    assert!(!m.village_can_continue());
    m.village_stop();
    assert_eq!(m.zombie_goals().unwrap().village.visited, [poi]);
    assert!(!(0..20).any(|_| m.village_can_use(&world, &night, &mut rng)), "visited POIs are skipped");
    // Away from a village: never.
    let mut far = Mob::new(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5), 0.0);
    far.zombie_goals_mut().sense = Some(VillageSense { near: false, ..sense });
    assert!(!(0..20).any(|_| far.village_can_use(&world, &night, &mut rng)));
}

/// On the selector the attack goal outranks the stroll and the looks: a
/// zombie that has a target stops strolling and its idle look goals, and
/// a zombie with nothing to do strolls and looks about.
#[test]
fn the_attack_goal_takes_move_and_look_from_the_idle_goals() {
    let world = Grid::flat(0);
    let mut e = Entities::new(12);
    e.spawn(MobKind::Zombie, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[0].persistent = true;
    let (slots, _) = table(MobKind::Zombie);
    let idx = |z: Z| slots.iter().position(|&s| s == z).unwrap();
    // Idle: within a while something idle runs (a stroll or a look).
    let alone = ctx(Vec::new(), 0.0);
    let idle = (0..600).any(|_| {
        e.update(0.05, &world, &alone);
        let sel = e.mobs[0].goals.sel;
        sel.running(idx(Z::Stroll)) || sel.running(idx(Z::RandomLook)) || sel.running(idx(Z::Look))
    });
    assert!(idle, "strolls or looks about");
    // A player in sight: the attack goal holds MOVE and LOOK.
    let at = e.mobs[0].pos + DVec3::new(4.0, 0.0, 0.0);
    let c = ctx(vec![Target::new(PlayerId(1), at, true)], 0.0);
    let attacking = (0..200).any(|_| {
        e.update(0.05, &world, &c);
        e.mobs[0].goals.sel.running(idx(Z::Attack))
    });
    assert!(attacking, "attacks");
    let sel = e.mobs[0].goals.sel;
    assert_eq!(sel.holder(MOVE), Some(idx(Z::Attack)));
    assert_eq!(sel.holder(LOOK), Some(idx(Z::Attack)));
    assert!(!sel.running(idx(Z::Stroll)) && !sel.running(idx(Z::RandomLook)) && !sel.running(idx(Z::Look)));
}

/// R12c: `MoveThroughVillageGoal` takes the first POI `PoiManager.find`'s
/// stream reaches (chunks from the square's low corner, x fastest), not the
/// nearest; visited ones are skipped.
#[test]
fn the_village_walk_takes_the_first_poi_in_javas_stream_order() {
    let world = Grid::flat(0);
    let p = IVec3::new(16, 0, 16);
    // The nearer POI sits in a later chunk (higher z) than the farther one.
    let near = IVec3::new(17, 0, 17);
    let far = IVec3::new(20, 0, 9);
    let sense = VillageSense { near: true, pois: vec![near, far], sections: vec![IVec3::new(1, 0, 1)] };
    assert_eq!(first_poi(&world, &sense, &[], p), Some(far));
    assert_eq!(first_poi(&world, &sense, &[far], p), Some(near));
    // Out of the 10-block reach: none.
    assert_eq!(first_poi(&world, &sense, &[], IVec3::new(40, 0, 40)), None);
}
