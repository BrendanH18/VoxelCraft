//! v1.12 Track 5: the ghastling's `HappyGhastAi` brain.
use super::*;
use crate::entity::happy_ghast::State;
use crate::entity::mob::Ai;
use crate::entity::{Entities, Target};
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::{block::Block, terrain::Dimension};
use glam::IVec3;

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

fn baby(pos: DVec3) -> Mob {
    let mut m = Mob::new(MobKind::HappyGhast, pos, 0.0);
    m.baby = true;
    m.age = crate::entity::animals::BABY_AGE;
    m
}

fn brain(m: &Mob) -> &Brain {
    &m.happy_ghast.as_ref().unwrap().brain
}

fn think(m: &mut Mob, world: &Grid, c: &Ctx, rng: &mut Rng, n: usize) {
    for _ in 0..n {
        m.happy_ghast_think(0.05, world, c, rng);
    }
}

/// `TemptingSensor` (every 20 ticks) finds a player holding a snowball;
/// `FollowTemptation` walks to their eyes at 1.25 and stops walking within
/// 3 blocks; once the snowball goes it stops, and its 100-tick
/// `TEMPTATION_COOLDOWN_TICKS` is saved and loaded with `IS_PANICKING`.
#[test]
fn follow_temptation_walks_to_the_eyes_and_its_cooldown_is_saved() {
    let world = Grid::flat(0);
    let mut m = baby(DVec3::new(0.5, 80.0, 0.5));
    let mut rng = Rng::new(4);
    let mut p = Target::new(PlayerId(3), DVec3::new(8.5, 80.0, 0.5), true);
    p.held_item = Some(Item::SNOWBALL);
    let mut c = ctx(vec![p]);
    think(&mut m, &world, &c, &mut rng, 20);
    assert_eq!(brain(&m).tempting, Some(PlayerId(3)));
    assert!(brain(&m).tempt_running());
    let walk = m.walking.walk.expect("a walk target");
    assert_eq!(walk.to, WalkTo::Point(p.eye()));
    assert_eq!((walk.speed, walk.close), (BABY_TEMPT_SPEED as f32, 2));
    assert!(m.move_ctl.wanted.is_some(), "the path's next node");
    assert_eq!(m.move_ctl.speed, BABY_TEMPT_SPEED);
    // Within 3 blocks it stops walking but stays tempted.
    c.players[0].pos = DVec3::new(2.5, 80.0, 0.5);
    think(&mut m, &world, &c, &mut rng, 1);
    assert!(brain(&m).tempt_running());
    assert_eq!(m.walking.walk, None);
    assert_eq!(m.move_ctl.wanted, None);
    // The snowball goes: the next scan forgets the player and the
    // behaviour stops with its cooldown.
    c.players[0].held_item = None;
    let mut stopped = None;
    for t in 0..21 {
        think(&mut m, &world, &c, &mut rng, 1);
        if !brain(&m).tempt_running() {
            stopped = Some(t);
            break;
        }
    }
    assert!(stopped.is_some(), "stops within one scan");
    assert_eq!(brain(&m).tempt_cooldown, TEMPTATION_COOLDOWN - 1);
    // Saved and loaded: the cooldown and the panic flag come back; the
    // rest of the brain starts afresh. An older save has neither key.
    let saved = m.happy_ghast.as_ref().unwrap().save();
    assert_eq!(saved["temptation_cooldown_ticks"], TEMPTATION_COOLDOWN - 1);
    assert_eq!(saved["is_panicking"], false);
    let loaded = State::load(&saved);
    assert_eq!(loaded.brain.tempt_cooldown, TEMPTATION_COOLDOWN - 1);
    assert!(!loaded.brain.panicking && loaded.brain.tempting.is_none());
    let old = State::load(&serde_json::json!({"still_timeout": 3}));
    assert_eq!(old.still_timeout, 3);
    assert_eq!(old.brain, Brain::load(false, 0));
    // No temptation while the cooldown lasts.
    c.players[0].held_item = Some(Item::SNOWBALL);
    for _ in 0..(TEMPTATION_COOLDOWN - 2) {
        think(&mut m, &world, &c, &mut rng, 1);
        assert!(!brain(&m).tempt_running(), "cooling down");
    }
    think(&mut m, &world, &c, &mut rng, 22);
    assert!(brain(&m).tempt_running(), "tempted again");
}

/// A `#panic_causes` hit reaches `HURT_BY` on the hurt sensor's next scan;
/// `AnimalPanic` sets `IS_PANICKING`, flies to `AirAndWaterRandomPos(5, 4,
/// 0)` spots at 2.0 for 100 to 120 ticks, and no temptation starts
/// meanwhile. A ghastling saved mid-panic panics again once loaded.
#[test]
fn animal_panic_runs_its_duration_and_survives_a_reload() {
    let world = Grid::flat(0);
    let mut m = baby(DVec3::new(0.5, 80.0, 0.5));
    let mut rng = Rng::new(9);
    let mut p = Target::new(PlayerId(3), DVec3::new(8.5, 80.0, 0.5), true);
    p.held_item = Some(Item::SNOWBALL);
    let c = ctx(vec![p]);
    m.damage(1.0, None, &mut rng);
    assert_eq!(m.ai, Ai::Panic);
    let mut started = None;
    for t in 0..21 {
        think(&mut m, &world, &c, &mut rng, 1);
        if brain(&m).panic_running() {
            started = Some(t);
            break;
        }
    }
    assert!(started.is_some(), "within one scan of the hit");
    assert!(brain(&m).panicking && !brain(&m).tempt_running());
    // `AnimalPanic.start` stopped the navigation, so the running
    // `MoveToTargetSink` stopped this tick and erased the walk target, as
    // Java's `stop` does; the next tick's panic spot is walked.
    think(&mut m, &world, &c, &mut rng, 1);
    let walk = m.walking.walk.expect("a panic spot");
    assert_eq!(walk.speed, BABY_PANIC_SPEED as f32);
    if let WalkTo::Point(to) = walk.to {
        let d = to - m.pos;
        assert!(d.x.abs() <= 6.0 && d.z.abs() <= 6.0 && d.y.abs() <= 5.0, "{d}");
    }
    // Saved mid-panic: `IS_PANICKING` restarts the panic on load.
    let saved = m.happy_ghast.as_ref().unwrap().save();
    assert_eq!(saved["is_panicking"], true);
    let mut r = baby(m.pos);
    **r.happy_ghast.as_mut().unwrap() = State::load(&saved);
    think(&mut r, &world, &c, &mut rng, 1);
    assert!(brain(&r).panic_running() && brain(&r).panicking);
    // The panic times out after 100 to 120 ticks; the hit is long
    // forgotten, so it doesn't start again, and the temptation follows.
    let mut ran = 0;
    while brain(&m).panic_running() {
        assert!(!brain(&m).tempt_running());
        think(&mut m, &world, &c, &mut rng, 1);
        ran += 1;
        assert!(ran <= 125, "times out");
    }
    assert!((95..=122).contains(&ran), "{ran}");
    assert!(!brain(&m).panicking);
    think(&mut m, &world, &c, &mut rng, 21);
    assert!(brain(&m).tempt_running());
}

/// `BabyFollowAdult` on `NEAREST_VISIBLE_PLAYER`: with no walk target, a
/// visible player 3 to 17 blocks away is followed to the eyes at 1.1; a
/// player behind a wall isn't seen. Without either, the `RunOne` strolls
/// (`RandomStroll.fly(1.0)`) or walks to its look target.
#[test]
fn baby_follow_adult_follows_a_visible_player() {
    let mut world = Grid::flat(0);
    let mut m = baby(DVec3::new(0.5, 80.0, 0.5));
    let mut rng = Rng::new(11);
    let p = Target::new(PlayerId(5), DVec3::new(10.5, 80.0, 0.5), true);
    let c = ctx(vec![p]);
    think(&mut m, &world, &c, &mut rng, 21);
    assert_eq!(brain(&m).nearest_player, Some(PlayerId(5)));
    // Arrived where it strolled: the running `MoveToTargetSink` stops (and
    // erases the walk target) on the next tick, and the follow takes the
    // walk target after it.
    m.walking.walk = None;
    m.stop_navigation();
    think(&mut m, &world, &c, &mut rng, 2);
    let walk = m.walking.walk.expect("following");
    assert_eq!(walk.to, WalkTo::Point(p.eye()));
    assert_eq!((walk.speed, walk.close), (BABY_FOLLOW_SPEED as f32, 2));
    // A wall hides the player from the next scan.
    for y in 60..100 {
        for z in -8..=8 {
            world.set(IVec3::new(5, y, z), Block::STONE);
        }
    }
    think(&mut m, &world, &c, &mut rng, 21);
    assert_eq!(brain(&m).nearest_player, None);
    // A player within 3 blocks isn't followed either; the stroll goes on.
    let mut near = ctx(vec![Target::new(PlayerId(6), DVec3::new(2.0, 80.0, 0.5), true)]);
    near.players[0].pos = DVec3::new(2.0, 80.0, 0.5);
    let mut n = baby(DVec3::new(0.5, 80.0, 0.5));
    think(&mut n, &world, &near, &mut rng, 21);
    assert_eq!(brain(&n).nearest_player, Some(PlayerId(6)));
    n.walking.walk = None;
    n.stop_navigation();
    think(&mut n, &world, &near, &mut rng, 1);
    assert!(n.walking.walk.is_none_or(|w| w.speed == 1.0), "{:?}", n.walking.walk);
}

/// `AdultSensorAnyType` (in the upkeep pass) finds the nearest visible
/// adult within 16 blocks and tracks it; growing up clears the brain
/// (`adultGhastSetup`).
#[test]
fn ghastlings_see_adults_and_growing_up_clears_the_brain() {
    let world = Grid::flat(0);
    let mut e = Entities::new(3);
    e.spawn_ghastling(IVec3::new(0, 80, 0), 0.0);
    e.spawn(MobKind::HappyGhast, DVec3::new(9.5, 80.0, 0.5));
    e.ensure_mob_ids();
    let adult = e.mobs[1].uid;
    let c = ctx(Vec::new());
    for _ in 0..22 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(brain(&e.mobs[0]).adult.map(|a| a.0), Some(adult));
    // Grown up: the brain's behaviours stop and its memories go.
    let m = &mut e.mobs[0];
    m.happy_ghast.as_mut().unwrap().brain.panicking = true;
    m.baby = false;
    m.age = 0;
    let mut rng = Rng::new(1);
    m.happy_ghast_think(0.05, &world, &c, &mut rng);
    assert_eq!(*brain(m), Brain::default());
}
