//! v1.12 Track 5: the allay's `AllayAi` brain.
use super::*;
use crate::entity::mob::Ai;
use crate::entity::{Entities, ItemEntity, MobKind, Target};
use crate::inventory::Stack;
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        players,
        daylight: 1.0,
        spawn_light: SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// An allay holding a diamond at `pos`.
fn collector(pos: DVec3) -> Entities {
    let mut e = Entities::new(1);
    e.spawn(MobKind::Allay, pos);
    e.ensure_mob_ids();
    e.mobs[0].allay.as_mut().unwrap().liked = Some(Stack::new(Item::DIAMOND, 1));
    e
}

/// One tick: the allay pass, then the allay's brain.
fn tick(e: &mut Entities, world: &Grid, c: &Ctx) -> (Option<DVec3>, f64) {
    e.tick_allays(0.05, world, c, &mut Vec::new());
    let mut rng = std::mem::replace(&mut e.rng, Rng::new(0));
    let wish = e.mobs[0].allay_steer(0.05, world, c, &mut rng);
    e.rng = rng;
    wish
}

fn brain(e: &Entities) -> &Brain {
    &e.mobs[0].allay.as_ref().unwrap().brain
}

/// `GoToWantedItem` walks to the wanted item at 1.75 even while the allay
/// dances (Java's brain never reads `isDancing`), and not during the
/// pickup cooldown.
#[test]
fn a_dancing_allay_still_goes_for_its_item_but_not_on_cooldown() {
    let world = Grid::flat(0);
    let mut e = collector(DVec3::new(0.5, 10.0, 0.5));
    let item = DVec3::new(10.5, 10.0, 0.5);
    e.items.push(ItemEntity::new(Stack::new(Item::DIAMOND, 1), item, DVec3::ZERO, 0.0, &mut e.rng));
    let s = e.mobs[0].allay.as_mut().unwrap();
    s.dancing = true;
    s.jukebox = Some(glam::IVec3::new(0, 10, 0));
    s.pickup_ticks = 5;
    let c = ctx(Vec::new());
    tick(&mut e, &world, &c);
    assert_eq!(e.mobs[0].allay.as_ref().unwrap().wanted, Some(item));
    assert!(e.mobs[0].walking.walk.is_none_or(|w| w.speed != SPEED_RETRIEVING_ITEM), "cooling down");
    for _ in 0..5 {
        tick(&mut e, &world, &c);
    }
    let walk = e.mobs[0].walking.walk.expect("walking to the item");
    assert_eq!((walk.to, walk.speed, walk.close), (WalkTo::Point(item), SPEED_RETRIEVING_ITEM, 0));
    assert_eq!(brain(&e).look, Some(Track::Point(item + DVec3::Y * ITEM_EYE)));
    assert!(e.mobs[0].allay.as_ref().unwrap().dancing, "the jukebox check runs on its own");
}

/// `StayCloseToTarget`: with no wanted item, a liked player 16 or more
/// blocks away is followed to the eyes at 2.25 until within 4; and
/// `GoAndGiveItemsToTarget.start` walks to the deposit target at 2.25.
#[test]
fn stays_close_to_the_liked_player_and_walks_items_to_them() {
    let world = Grid::flat(0);
    let mut e = collector(DVec3::new(0.5, 10.0, 0.5));
    let p = Target::new(PlayerId::HOST, DVec3::new(20.5, 10.0, 0.5), true);
    let c = ctx(vec![p]);
    e.mobs[0].allay.as_mut().unwrap().player = Some(PlayerId::HOST);
    tick(&mut e, &world, &c);
    let walk = e.mobs[0].walking.walk.expect("following the player");
    assert_eq!((walk.to, walk.speed, walk.close), (WalkTo::Point(p.eye()), SPEED_FOLLOWING_DEPOSIT_TARGET, 4));
    assert_eq!(brain(&e).look, Some(Track::Player(PlayerId::HOST, true)));
    // With an item to give, the giving behaviour takes over on its start
    // tick (closer than 16, so the follow doesn't).
    let mut e = collector(DVec3::new(0.5, 10.0, 0.5));
    let near = Target::new(PlayerId::HOST, DVec3::new(8.5, 10.0, 0.5), true);
    let c = ctx(vec![near]);
    let s = e.mobs[0].allay.as_mut().unwrap();
    s.player = Some(PlayerId::HOST);
    s.cargo = Some(Stack::new(Item::DIAMOND, 2));
    tick(&mut e, &world, &c);
    let walk = e.mobs[0].walking.walk.expect("taking the items over");
    assert_eq!((walk.to, walk.speed, walk.close), (WalkTo::Point(near.eye()), SPEED_FOLLOWING_DEPOSIT_TARGET, 3));
    assert_eq!(e.mobs[0].allay.as_ref().unwrap().cargo.unwrap().count, 2, "too far to throw yet");
}

/// A `#panic_causes` hit reaches `HURT_BY` on the hurt sensor's scan;
/// `AnimalPanic(2.5)` runs 100 to 120 ticks toward `LandRandomPos(5, 4)`
/// spots, stops the dancing, and doesn't stop the pickup. `IS_PANICKING`
/// is saved: a reloaded allay panics again, and an older save loads calm.
#[test]
fn panic_stops_dancing_but_not_pickup_and_survives_a_reload() {
    let world = Grid::flat(0);
    let mut e = collector(DVec3::new(0.5, 10.0, 0.5));
    let c = ctx(Vec::new());
    let s = e.mobs[0].allay.as_mut().unwrap();
    s.dancing = true;
    s.jukebox = Some(glam::IVec3::new(0, 10, 0));
    let mut rng = Rng::new(3);
    e.mobs[0].damage(1.0, None, &mut rng);
    assert_eq!(e.mobs[0].ai, Ai::Panic);
    let mut started = false;
    for _ in 0..21 {
        tick(&mut e, &world, &c);
        if brain(&e).panic_running() {
            started = true;
            break;
        }
    }
    assert!(started, "within one scan of the hit");
    assert!(brain(&e).panicking);
    assert!(!e.mobs[0].allay.as_ref().unwrap().dancing, "panicking stops the dance");
    // A matching item beside it is still picked up.
    let at = e.mobs[0].pos;
    e.items.push(ItemEntity::new(Stack::new(Item::DIAMOND, 3), at, DVec3::ZERO, 0.0, &mut e.rng));
    tick(&mut e, &world, &c);
    assert_eq!(e.mobs[0].allay.as_ref().unwrap().cargo.map(|s| s.count), Some(3));
    // Saved mid-panic and loaded: it panics again.
    let saved = e.mobs[0].allay.as_ref().unwrap().save();
    assert_eq!(saved["is_panicking"], true);
    let loaded = crate::entity::allay::State::load(&saved);
    assert!(loaded.brain.panicking);
    let mut r = collector(DVec3::new(0.5, 10.0, 0.5));
    **r.mobs[0].allay.as_mut().unwrap() = loaded;
    tick(&mut r, &world, &c);
    assert!(brain(&r).panic_running());
    let mut old = saved.clone();
    old.as_object_mut().unwrap().remove("is_panicking");
    assert!(!crate::entity::allay::State::load(&old).brain.panicking);
    // The panic ends within 122 ticks and doesn't start again.
    let mut ran = 0;
    while brain(&e).panic_running() {
        tick(&mut e, &world, &c);
        ran += 1;
        assert!(ran <= 125);
    }
    assert!(!brain(&e).panicking);
    for _ in 0..40 {
        tick(&mut e, &world, &c);
        assert!(!brain(&e).panic_running());
    }
}

/// The `RunOne` of `RandomStroll.fly(1.0)`, `SetWalkTargetFromLookTarget(1.0,
/// 3)` and `DoNothing(30, 60)`: an idle allay with nothing to fetch or give
/// strolls to `AirAndWaterRandomPos(10, 7, -2)` spots and sometimes waits.
#[test]
fn an_idle_allay_strolls_and_waits() {
    let world = Grid::flat(0);
    let mut e = collector(DVec3::new(0.5, 20.0, 0.5));
    let c = ctx(Vec::new());
    let (mut strolls, mut waits) = (0, 0);
    for _ in 0..400 {
        let had = e.mobs[0].walking.walk.is_some();
        let held = brain(&e).hold.is_some();
        tick(&mut e, &world, &c);
        if !had && e.mobs[0].walking.walk.is_some_and(|w| w.speed == 1.0) {
            strolls += 1;
        }
        if !held && brain(&e).hold.is_some() {
            waits += 1;
        }
        // Arrive at once so the gate picks again.
        if e.mobs[0].walking.walk.is_some() {
            e.mobs[0].walking.walk = None;
            e.mobs[0].stop_navigation();
        }
    }
    assert!(strolls > 5 && waits > 0, "{strolls} strolls, {waits} waits");
}
