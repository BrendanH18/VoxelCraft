//! `mob.intent`: carried out, cleared, ended by itself, and out of the way
//! of riding, leads, sleep and death.

use glam::{DVec3, IVec3};
use serde_json::json;

use super::*;
use crate::entity::custom::tests::{ctx, define, name_all};
use crate::entity::leash::Leash;
use crate::entity::{MobKind, Target};
use crate::physics::test_util::Grid;
use crate::world::block::Block;

const AT: DVec3 = DVec3::new(0.5, 0.0, 0.5);
const FAR_OFF: DVec3 = DVec3::new(0.5, 0.0, 90.5);

/// The mobs of `kinds`, three blocks apart, with a player far away who keeps
/// them loaded.
fn scene(kinds: &[MobKind]) -> (Entities, Vec<Uuid>, Ctx) {
    let mut e = Entities::new(6);
    for (i, &kind) in kinds.iter().enumerate() {
        e.spawn(kind, AT + DVec3::Z * 3.0 * i as f64);
        let m = e.mobs.last_mut().unwrap();
        (m.persistent, m.on_ground) = (true, true);
    }
    name_all(&mut e);
    let ids = e.mobs.iter().map(|m| m.uuid).collect();
    (e, ids, ctx(vec![Target::new(PlayerId::HOST, FAR_OFF, false)], 0.0))
}

fn run(e: &mut Entities, world: &Grid, c: &Ctx, ticks: u32) -> Vec<EntityEvent> {
    (0..ticks).flat_map(|_| e.update(0.05, world, c)).collect()
}

fn go(to: DVec3) -> Intent {
    Intent::MoveTo { to: Spot::At(to), speed: 1.0, within: 1.0 }
}

fn flat(a: DVec3, b: DVec3) -> f64 {
    (a - b).with_y(0.0).length()
}

#[test]
fn a_mob_goes_where_it_is_told_and_stays() {
    let world = Grid::flat(0);
    let (mut e, ids, c) = scene(&[MobKind::Cow]);
    let goal = DVec3::new(9.5, 0.0, 4.5);
    e.set_mob_intent(ids[0], go(goal)).unwrap();
    assert_eq!(e.mob_intent(ids[0]), Some((go(goal), false)));
    run(&mut e, &world, &c, 400);
    assert_eq!(e.mob_intent(ids[0]), Some((go(goal), true)));
    // A cow left to itself strolls off within these thirty seconds.
    for _ in 0..30 {
        run(&mut e, &world, &c, 20);
        assert!(flat(e.mobs[0].pos, goal) <= 2.0, "{:?}", e.mobs[0].pos);
    }
    assert!(e.take_ended_intents().is_empty());
}

/// It finds its way round a wall, which only navigation does.
#[test]
fn the_way_there_is_a_path() {
    let mut world = Grid::flat(0);
    for z in -4..=4 {
        for y in 0..3 {
            world.set(IVec3::new(4, y, z), Block::STONE);
        }
    }
    let (mut e, ids, c) = scene(&[MobKind::Zombie]);
    let goal = DVec3::new(8.5, 0.0, 0.5);
    e.set_mob_intent(ids[0], go(goal)).unwrap();
    run(&mut e, &world, &c, 500);
    assert!(flat(e.mobs[0].pos, goal) <= 1.0, "{:?}", e.mobs[0].pos);
}

/// Cleared, the mob is its own again: a zombie told to stand still beside a
/// player goes for them once the intent is gone.
#[test]
fn a_cleared_intent_gives_the_mob_back() {
    let world = Grid::flat(0);
    let (mut e, ids, _) = scene(&[MobKind::Zombie]);
    let player = DVec3::new(8.5, 0.0, 0.5);
    let c = ctx(vec![Target::new(PlayerId::HOST, player, true)], 0.0);
    // Already after the player when it is told to stop.
    run(&mut e, &world, &c, 40);
    assert!(e.mobs[0].hostile_target().is_some() || e.mobs[0].pos.x > 0.7);
    e.set_mob_intent(ids[0], Intent::Stop).unwrap();
    run(&mut e, &world, &c, 10);
    let stood = e.mobs[0].pos;
    let events = run(&mut e, &world, &c, 200);
    assert!(flat(e.mobs[0].pos, stood) < 0.1, "{stood:?} {:?}", e.mobs[0].pos);
    assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. })));
    assert!(e.clear_mob_intent(ids[0]));
    assert!(!e.clear_mob_intent(ids[0]), "it had none left");
    let events = run(&mut e, &world, &c, 300);
    assert!(events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. })), "{:?}", e.mobs[0].pos);
}

#[test]
fn it_looks_where_it_is_told() {
    let world = Grid::flat(0);
    let (mut e, ids, c) = scene(&[MobKind::Cow, MobKind::Pig]);
    // The cosine between where the drawn head points and where `at` is.
    let facing = |m: &Mob, at: DVec3| {
        let [body, head, ..] = m.pose_values();
        let head = f64::from(body + head);
        DVec3::new(head.cos(), 0.0, head.sin()).dot((at - m.pos).with_y(0.0).normalize())
    };
    for at in [DVec3::new(10.5, 1.0, 0.5), DVec3::new(-10.5, 1.0, 0.5)] {
        e.set_mob_intent(ids[0], Intent::LookAt(Spot::At(at))).unwrap();
        run(&mut e, &world, &c, 60);
        assert!(facing(&e.mobs[0], at) > 0.95, "{at}: {}", facing(&e.mobs[0], at));
        assert!(flat(e.mobs[0].pos, AT) < 1.5);
    }
    // An entity, wherever it goes.
    e.set_mob_intent(ids[0], Intent::LookAt(Spot::Entity(Who::Mob(ids[1])))).unwrap();
    e.set_mob_intent(ids[1], go(DVec3::new(8.5, 0.0, 8.5))).unwrap();
    run(&mut e, &world, &c, 300);
    assert!(facing(&e.mobs[0], e.mobs[1].pos) > 0.95);
}

/// `attack` on a mob the attacker would never touch by itself, with a mob
/// that never attacks but whose file gives it an attack.
#[test]
fn it_attacks_a_mob_until_it_is_dead() {
    let bull = define("bull", r#"{"name": "Bull", "base": "cow", "attack": 4}"#);
    let world = Grid::flat(0);
    let (mut e, ids, c) = scene(&[MobKind::Cow, MobKind::Pig]);
    let fight = Intent::Attack { target: Who::Mob(ids[1]), speed: 1.3 };
    assert_eq!(e.set_mob_intent(ids[0], fight), Err(IntentError::NoAttack(MobKind::Cow)));
    e.set_mob_variant(ids[0], Some(&bull.id)).unwrap();
    e.set_mob_intent(ids[0], fight).unwrap();
    let mut health = vec![e.mobs[1].health];
    for _ in 0..20 * 40 {
        run(&mut e, &world, &c, 1);
        match e.mobs.iter().find(|m| m.uuid == ids[1]) {
            Some(m) if m.health != *health.last().unwrap() => health.push(m.health),
            Some(_) => {}
            None => break,
        }
    }
    // Ten health at four a blow, each its own hit.
    assert_eq!(health, [10.0, 6.0, 2.0, -2.0]);
    assert_eq!(e.take_ended_intents(), [(ids[0], Ended::Gone)]);
    assert!(e.take_ended_intents().is_empty(), "told once");
    assert_eq!(e.mob_intent(ids[0]), None);
}

/// A player in Survival is hit; one in Creative can't be, and ends it.
#[test]
fn it_attacks_a_player() {
    let world = Grid::flat(0);
    let (mut e, ids, _) = scene(&[MobKind::Wolf]);
    let mut c = ctx(vec![Target::new(PlayerId(4), DVec3::new(6.5, 0.0, 0.5), true)], 1.0);
    e.set_mob_intent(ids[0], Intent::Attack { target: Who::Player(PlayerId(4)), speed: 1.0 }).unwrap();
    let hits = |events: &[EntityEvent]| {
        events.iter().filter(|e| matches!(e, EntityEvent::PlayerHit { player: PlayerId(4), .. })).count()
    };
    let n = hits(&run(&mut e, &world, &c, 200));
    assert!((3..=9).contains(&n), "{n} blows, one a second once it is there");
    c.players[0].targetable = false;
    assert_eq!(hits(&run(&mut e, &world, &c, 60)), 0);
    assert_eq!(e.take_ended_intents(), [(ids[0], Ended::Gone)]);
}

#[test]
fn an_intent_ends_when_it_cannot_go_on() {
    let mut world = Grid::flat(0);
    // A cell of stone round the cow.
    for x in -1..=2 {
        for z in -1..=2 {
            for y in 0..3 {
                if (x, z) != (0, 0) {
                    world.set(IVec3::new(x, y, z), Block::STONE);
                }
            }
        }
    }
    let (mut e, ids, c) = scene(&[MobKind::Cow, MobKind::Pig, MobKind::Sheep]);
    e.mobs[1].pos = DVec3::new(30.5, 0.0, 0.5);
    e.mobs[2].pos = DVec3::new(30.5, 0.0, 9.5);
    e.set_mob_intent(ids[0], go(DVec3::new(20.5, 0.0, 0.5))).unwrap();
    e.set_mob_intent(ids[1], Intent::LookAt(Spot::Entity(Who::Mob(ids[2])))).unwrap();
    e.set_mob_intent(ids[2], Intent::Stop).unwrap();
    run(&mut e, &world, &c, 100);
    assert!(e.take_ended_intents().is_empty());
    e.mobs[2].health = 0.0;
    e.mobs[2].dying = Some(0.0);
    run(&mut e, &world, &c, 200);
    let mut ended = e.take_ended_intents();
    ended.sort_by_key(|(id, _)| ids.iter().position(|i| i == id));
    assert_eq!(ended, [(ids[0], Ended::Unreachable), (ids[1], Ended::Gone), (ids[2], Ended::Died)]);
    // The cow is out of its cell? No: it is its own again, and still inside.
    assert!(flat(e.mobs[0].pos, AT) < 1.0 && !e.mobs[0].steered());
    // Nobody has that name.
    let nobody = Uuid::parse("00000000-0000-0001-0000-000000000001").unwrap();
    e.set_mob_intent(ids[0], Intent::LookAt(Spot::Entity(Who::Mob(nobody)))).unwrap();
    run(&mut e, &world, &c, 1);
    assert_eq!(e.take_ended_intents(), [(ids[0], Ended::Gone)]);
}

/// A sleeping, sitting or ridden mob goes on as it was, and follows its
/// intent afterwards.
#[test]
fn an_intent_waits_for_riders_and_rest() {
    let world = Grid::flat(0);
    let (mut e, ids, _) = scene(&[MobKind::Wolf, MobKind::Horse]);
    // Near enough that the wolf doesn't teleport to its owner as it gets up.
    let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 0.0, -5.5), false)], 0.0);
    e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
    e.mobs[0].animal.as_mut().unwrap().sitting = true;
    let s = e.mobs[1].mount.as_mut().unwrap();
    (s.tame, s.rider) = (true, Some(PlayerId::HOST));
    for &id in &ids {
        e.set_mob_intent(id, go(DVec3::new(12.5, 0.0, 0.5))).unwrap();
    }
    run(&mut e, &world, &c, 100);
    assert!(e.mobs[0].pos.x < 1.5, "a wolf told to sit sits: {:?}", e.mobs[0].pos);
    assert!(e.mobs[1].pos.x < 1.5, "a ridden horse is its rider's: {:?}", e.mobs[1].pos);
    assert!(!e.mobs[0].steered() && !e.mobs[1].steered());
    e.mobs[0].animal.as_mut().unwrap().sitting = false;
    e.mobs[1].mount.as_mut().unwrap().rider = None;
    run(&mut e, &world, &c, 300);
    for m in &e.mobs {
        assert!(flat(m.pos, DVec3::new(12.5, 0.0, 0.5)) < 3.0, "{:?} {:?}", m.kind, m.pos);
    }
}

/// A lead holds the cow however long it strains, and the intent goes on once
/// the lead is off.
#[test]
fn a_lead_pulls_harder() {
    let mut world = Grid::flat(0);
    world.set(IVec3::new(0, 0, 0), Block::OAK_FENCE);
    let (mut e, ids, c) = scene(&[MobKind::Cow]);
    e.mobs[0].pos = DVec3::new(6.5, 0.0, 0.5);
    e.mobs[0].leash = Some(Leash::Fence(IVec3::ZERO));
    e.set_mob_intent(ids[0], go(DVec3::new(40.5, 0.0, 0.5))).unwrap();
    let mut furthest = 0.0f64;
    for _ in 0..400 {
        run(&mut e, &world, &c, 1);
        furthest = furthest.max(e.mobs[0].pos.x);
    }
    assert!(e.mobs[0].leash.is_some(), "the lead held");
    assert!(furthest < 7.0, "{furthest}");
    assert!(e.take_ended_intents().is_empty(), "straining isn't out of reach");
    e.drop_leash(0, false);
    run(&mut e, &world, &c, 500);
    assert!(e.mobs[0].pos.x > 20.0, "{:?}", e.mobs[0].pos);
    assert!(e.take_ended_intents().is_empty());
}

/// What can't be asked is refused, and nothing hostile gets through.
#[test]
fn bad_intents_are_refused() {
    let (mut e, ids, _) = scene(&[MobKind::Zombie, MobKind::Bat, MobKind::Creeper]);
    let me = ids[0];
    for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1e300] {
        let to = Spot::At(AT);
        for intent in [
            Intent::MoveTo { to, speed: bad, within: 1.0 },
            Intent::MoveTo { to, speed: 1.0, within: bad },
            Intent::Attack { target: Who::Mob(ids[1]), speed: bad },
        ] {
            assert_eq!(e.set_mob_intent(me, intent), Err(IntentError::Value), "{intent:?}");
        }
        if bad != 0.0 && bad != -1.0 {
            let spot = Spot::At(DVec3::new(bad, 0.0, 0.0));
            assert_eq!(e.set_mob_intent(me, Intent::LookAt(spot)), Err(IntentError::Value));
        }
    }
    let itself = Intent::Attack { target: Who::Mob(me), speed: 1.0 };
    assert_eq!(e.set_mob_intent(me, itself), Err(IntentError::Itself));
    assert_eq!(e.set_mob_intent(ids[1], Intent::Stop), Err(IntentError::Kind(MobKind::Bat)));
    let blow = Intent::Attack { target: Who::Mob(me), speed: 1.0 };
    assert_eq!(e.set_mob_intent(ids[2], blow), Err(IntentError::NoAttack(MobKind::Creeper)));
    assert_eq!(e.set_mob_intent(Uuid::default(), Intent::Stop), Err(IntentError::NoMob));
    assert_eq!(e.mob_intent(me), None);
}

#[test]
fn intents_are_read_from_json() {
    let steve = Uuid::parse("00000000-0000-0000-0000-000000000009").unwrap();
    let cow = Uuid::parse("00000000-0000-0000-0000-000000000007").unwrap();
    let read = |v: serde_json::Value| Intent::parse(&v, |u| (u == steve).then_some(PlayerId(3)));
    let (s, w) = ("00000000-0000-0000-0000-000000000009", "00000000-0000-0000-0000-000000000007");
    let at = Spot::At(DVec3::new(1.0, 64.0, -2.5));
    assert_eq!(read(json!({"move_to": [1, 64, -2.5]})), Ok(Intent::MoveTo { to: at, speed: 1.0, within: 1.5 }));
    assert_eq!(
        read(json!({"move_to": s, "speed": 1.4, "within": 3})),
        Ok(Intent::MoveTo { to: Spot::Entity(Who::Player(PlayerId(3))), speed: 1.4, within: 3.0 })
    );
    assert_eq!(read(json!({"look_at": w})), Ok(Intent::LookAt(Spot::Entity(Who::Mob(cow)))));
    assert_eq!(read(json!({"attack": s})), Ok(Intent::Attack { target: Who::Player(PlayerId(3)), speed: 1.0 }));
    assert_eq!(read(json!({"stop": true})), Ok(Intent::Stop));
    for bad in [
        json!(null),
        json!([1, 2, 3]),
        json!({}),
        json!({"stop": false}),
        json!({"stop": true, "attack": s}),
        json!({"stop": true, "speed": 1}),
        json!({"attack": [1, 2, 3]}),
        json!({"attack": "not a uuid"}),
        json!({"attack": "00000000-0000-0000-0000-000000000000"}),
        json!({"move_to": [1, 2]}),
        json!({"move_to": [1, 2, "3"]}),
        json!({"move_to": {"x": 1}}),
        json!({"move_to": [1, 2, 3], "speed": "fast"}),
        json!({"move_to": [1, 2, 3], "sped": 1}),
    ] {
        assert!(matches!(read(bad.clone()), Err(IntentError::Json(_))), "{bad}");
    }
    for bad in [
        json!({"move_to": [1e300, 2, 3]}),
        json!({"move_to": [1, 2, 3], "speed": 9}),
        json!({"attack": s, "speed": -1}),
    ] {
        assert_eq!(read(bad.clone()), Err(IntentError::Value), "{bad}");
    }
}

/// Every kind takes every intent it can, on land and in water, with places
/// at the ends of the world among them, and none of it panics.
#[test]
fn every_kind_survives_every_intent() {
    let land = Grid::flat(0);
    let mut sea = Grid::flat(-12);
    for x in -12..=12 {
        for z in -12..=12 {
            for y in -12..0 {
                sea.set(IVec3::new(x, y, z), Block::WATER);
            }
        }
    }
    let mut steerable = 0;
    for kind in MobKind::ALL {
        for world in [&land, &sea] {
            let (mut e, ids, c) = scene(&[kind, MobKind::Pig]);
            let far =
                |x: f64, y: f64| Intent::MoveTo { to: Spot::At(DVec3::new(x, y, 0.0)), speed: MAX_SPEED, within: 0.5 };
            let mut took = 0;
            for intent in [
                go(DVec3::new(6.5, 0.0, 6.5)),
                Intent::LookAt(Spot::Entity(Who::Player(PlayerId::HOST))),
                Intent::Attack { target: Who::Mob(ids[1]), speed: 1.0 },
                far(3.0e7, 3.0e7),
                far(-3.0e7, -3.0e7),
                Intent::MoveTo { to: Spot::Entity(Who::Mob(ids[1])), speed: 0.001, within: 64.0 },
                Intent::Stop,
            ] {
                took += usize::from(e.set_mob_intent(ids[0], intent).is_ok());
                run(&mut e, world, &c, 12);
            }
            e.clear_mob_intent(ids[0]);
            run(&mut e, world, &c, 12);
            assert!(e.mobs.iter().all(|m| m.pos.is_finite()), "{kind:?}");
            assert_eq!(took == 0, unsteerable(kind), "{kind:?} took {took}");
            steerable += usize::from(took > 0);
        }
    }
    assert_eq!(steerable, 2 * (MobKind::ALL.len() - 7));
}

/// A thousand mobs with intents and one look-up each tick, not a thousand.
/// The bound is only there to catch a search per mob.
#[test]
fn ends_are_bounded() {
    let world = Grid::flat(0);
    let (mut e, _, c) = scene(&[]);
    for i in 0..600 {
        e.spawn(MobKind::Pig, DVec3::new(f64::from(i % 30) * 2.0, 0.0, f64::from(i / 30) * 2.0));
    }
    name_all(&mut e);
    let ids: Vec<Uuid> = e.mobs.iter().map(|m| m.uuid).collect();
    let gone = Uuid::parse("00000000-0000-0001-0000-000000000001").unwrap();
    for &id in &ids {
        e.set_mob_intent(id, Intent::LookAt(Spot::Entity(Who::Mob(gone)))).unwrap();
    }
    run(&mut e, &world, &c, 1);
    assert_eq!(e.take_ended_intents().len(), MAX_ENDED);
}

mod review;
