//! v1.0 second gap round R12c: the skeletons', creepers' and spiders'
//! goal and target tables on the shared selector.
use glam::DVec3;

use super::*;
use crate::entity::equipment::Slot;
use crate::entity::{Entities, EntityEvent, PlayerId, Target};
use crate::inventory::Stack;
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::simulation::difficulty::Difficulty;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>, daylight: f32) -> Ctx {
    Ctx {
        players,
        daylight,
        spawn_light: if daylight > 0.5 { SpawnLight::DAY } else { SpawnLight::NIGHT },
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    e.mobs[i].on_ground = true;
    i
}

/// Whether skeleton `i` loosed its arrow this tick (`RangedBowAttackGoal`
/// set `attackTime` to the interval as it let go of the draw; the arrow
/// itself is spawned inside the entity pass).
fn shot(e: &Entities, i: usize, interval: i32) -> bool {
    e.mobs[i].hostile_goals().is_some_and(|h| h.bow.drawn.is_none() && h.bow.attack_time == interval)
}

fn bow(e: &mut Entities, i: usize) {
    e.mobs[i].equipment.set(Slot::MainHand, Some(Stack::new(Item::BOW, 1)));
}

/// The tables are Java's, in registration order with their priorities,
/// flags and every-tick goals.
#[test]
fn the_tables_are_javas() {
    let rows = |kind| {
        let (g, gs, t, ts) = tables(kind).unwrap();
        let goals: Vec<(G, u8, u8, bool)> =
            g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
        let targets: Vec<(T, u8, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority, s.flags)).collect();
        (goals, targets)
    };
    let (g, t) = rows(MobKind::Skeleton);
    assert_eq!(
        g,
        [
            (G::RestrictSun, 2, 0, false),
            (G::Table(0), 3, MOVE, false),
            (G::Table(1), 3, MOVE, false),
            (G::Stroll, 5, MOVE, false),
            (G::Look, 6, LOOK, false),
            (G::RandomLook, 6, MOVE | LOOK, true),
            (G::Bow, 4, MOVE | LOOK, true),
            (G::Melee, 4, MOVE | LOOK, true),
        ]
    );
    assert_eq!(t, [(T::HurtBy, 1, TARGET), (T::Players, 2, TARGET), (T::Golems, 3, TARGET), (T::BabyTurtles, 3, TARGET)]);
    // `FleeSunGoal` then the wolves' `AvoidEntityGoal`.
    assert_eq!(goals::table(MobKind::Skeleton)[0].goal, GoalKind::FleeSun);
    assert!(matches!(goals::table(MobKind::Skeleton)[1].goal, GoalKind::Avoid(_)));
    let (_, t) = rows(MobKind::WitherSkeleton);
    assert_eq!(t[0], (T::Piglins, 3, TARGET), "registered before `super.registerGoals()`");
    let (g, t) = rows(MobKind::Creeper);
    assert_eq!(
        g,
        [
            (G::Float, 1, JUMP, true),
            (G::Swell, 2, MOVE, true),
            (G::Table(0), 3, MOVE, false),
            (G::Melee, 4, MOVE | LOOK, true),
            (G::Stroll, 5, MOVE, false),
            (G::Look, 6, LOOK, false),
            (G::RandomLook, 6, MOVE | LOOK, true),
        ]
    );
    assert_eq!(t, [(T::Players, 1, TARGET), (T::HurtBy, 2, TARGET)]);
    let (g, t) = rows(MobKind::CaveSpider);
    assert_eq!(
        g,
        [
            (G::Float, 1, JUMP, true),
            (G::Table(0), 2, MOVE, false),
            (G::Leap, 3, JUMP | MOVE, false),
            (G::Melee, 4, MOVE | LOOK, true),
            (G::Stroll, 5, MOVE, false),
            (G::Look, 6, LOOK, false),
            (G::RandomLook, 6, MOVE | LOOK, true),
        ]
    );
    assert_eq!(t, [(T::HurtBy, 1, TARGET), (T::Players, 2, TARGET), (T::Golems, 3, TARGET)]);
    let (g, t) = rows(MobKind::Silverfish);
    assert_eq!(
        g,
        [
            (G::Float, 1, JUMP, true),
            (G::Climb, 1, JUMP, true),
            (G::Wake, 3, 0, false),
            (G::Melee, 4, MOVE | LOOK, true),
            (G::Merge, 5, MOVE, false),
        ]
    );
    assert_eq!(t, [(T::HurtBy, 1, TARGET), (T::Players, 2, TARGET)]);
    assert!(alerts_others(MobKind::Silverfish) && !alerts_others(MobKind::Skeleton));
    assert_eq!((stroll_modifier(MobKind::Creeper), stroll_modifier(MobKind::Stray)), (0.8, 1.0));
    assert_eq!(melee_traits(MobKind::WitherSkeleton), (1.2, false));
    assert_eq!(melee_traits(MobKind::Spider), (1.0, true));
    for k in [MobKind::Zombie, MobKind::Witch, MobKind::Enderman, MobKind::Slime] {
        assert!(!registered(k), "{k:?}");
    }
}

/// `RangedBowAttackGoal`: a skeleton that has seen its target for 20
/// ticks within 15 blocks stops and strafes; it draws its bow for 20 ticks
/// and looses it every `interval + 20` ticks (40 on Normal, 20 on Hard).
#[test]
fn skeletons_draw_for_20_ticks_and_shoot_on_javas_interval() {
    let world = Grid::flat(0);
    for (difficulty, period) in [(Difficulty::Normal, 60), (Difficulty::Hard, 40)] {
        let mut e = Entities::new(5);
        e.difficulty = difficulty;
        let s = spawn(&mut e, MobKind::Skeleton, DVec3::new(0.5, 0.0, 0.5));
        e.mobs[s].difficulty = difficulty;
        bow(&mut e, s);
        let uid = e.mobs[s].uid;
        let player = Target::new(PlayerId(1), DVec3::new(10.5, 0.0, 0.5), true);
        let c = ctx(vec![player], 0.0);
        let interval = bow_interval(MobKind::Skeleton, difficulty == Difficulty::Hard);
        let mut shots = Vec::new();
        let (mut drew, mut flew) = (false, false);
        for tick in 0..400 {
            e.update_difficulty(0.05, &world, &c, difficulty);
            drew |= e.mobs[s].drawing_bow();
            flew |= e.arrows.iter().any(|a| a.shooter == Some(uid));
            // The tick it looses the arrow: the draw ends and `attackTime`
            // is set to the interval.
            if shot(&e, s, interval) {
                shots.push(tick);
            }
        }
        assert!(flew, "its arrows fly");
        assert_eq!(e.mobs[s].hostile_target(), Some(Foe::Player(PlayerId(1))));
        assert!(drew && shots.len() >= 4, "{difficulty:?}: {shots:?}");
        for w in shots.windows(2) {
            assert_eq!(w[1] - w[0], period, "{difficulty:?}: {shots:?}");
        }
        // It kept its distance (strafing, not walking up to the player).
        let d = e.mobs[s].pos.distance(player.pos);
        assert!((4.0..16.0).contains(&d), "{d}");
    }
}

/// Without a bow the skeleton's `MeleeAttackGoal(1.2)` runs instead.
#[test]
fn a_skeleton_without_a_bow_fights_in_melee() {
    let world = Grid::flat(0);
    let mut e = Entities::new(6);
    let s = spawn(&mut e, MobKind::WitherSkeleton, DVec3::new(0.5, 0.0, 0.5));
    let player = Target::new(PlayerId(1), DVec3::new(6.5, 0.0, 0.5), true);
    let c = ctx(vec![player], 0.0);
    let mut hit = false;
    for _ in 0..300 {
        let events = e.update(0.05, &world, &c);
        hit |= events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { player: PlayerId(1), .. }));
        if hit {
            break;
        }
    }
    let (slots, _) = table(MobKind::WitherSkeleton).unwrap();
    let melee = slots.iter().position(|&g| g == G::Melee).unwrap();
    assert!(hit && e.mobs[s].goals.sel.running(melee));
    assert!(!e.mobs[s].goals.sel.running(slots.iter().position(|&g| g == G::Bow).unwrap()));
}

/// `SwellGoal` and `Creeper.tick`: within 3 blocks the creeper starts
/// swelling and explodes after 30 ticks of it; a target past 7 blocks
/// makes it shrink back.
#[test]
fn creepers_swell_for_30_ticks_and_explode() {
    let world = Grid::flat(0);
    let mut e = Entities::new(7);
    let c0 = spawn(&mut e, MobKind::Creeper, DVec3::new(0.5, 0.0, 0.5));
    let near = ctx(vec![Target::new(PlayerId(1), DVec3::new(2.5, 0.0, 0.5), true)], 0.0);
    let mut started = None;
    let mut exploded = None;
    for tick in 0..400 {
        let events = e.update(0.05, &world, &near);
        if started.is_none() && e.mobs[c0].swelling {
            started = Some(tick);
        }
        if events.iter().any(|ev| matches!(ev, EntityEvent::Explosion { .. })) {
            exploded = Some(tick);
            break;
        }
    }
    let (started, exploded) = (started.unwrap(), exploded.unwrap());
    assert_eq!(exploded - started, 30, "{started} {exploded}");

    // Swelling, then the player steps 8 blocks away: it shrinks.
    let mut e = Entities::new(8);
    let c1 = spawn(&mut e, MobKind::Creeper, DVec3::new(0.5, 0.0, 0.5));
    while !e.mobs[c1].swelling {
        e.update(0.05, &world, &near);
    }
    for _ in 0..10 {
        e.update(0.05, &world, &near);
    }
    let lit = e.mobs[c1].fuse;
    let far = ctx(vec![Target::new(PlayerId(1), DVec3::new(8.5, 0.0, 0.5), true)], 0.0);
    for _ in 0..5 {
        e.update(0.05, &world, &far);
    }
    assert!(!e.mobs[c1].swelling && e.mobs[c1].fuse < lit, "{} {lit}", e.mobs[c1].fuse);
}

/// `SpiderTargetGoal`: no new target in bright light, one at night; a
/// spider leaps at a target 2 to 4 blocks away.
#[test]
fn spiders_take_targets_only_in_the_dark_and_leap_at_them() {
    let world = Grid::flat(0);
    for daylight in [1.0, 0.0] {
        let mut e = Entities::new(9);
        let s = spawn(&mut e, MobKind::Spider, DVec3::new(0.5, 0.0, 0.5));
        let (slots, _) = table(MobKind::Spider).unwrap();
        let leap = slots.iter().position(|&g| g == G::Leap).unwrap();
        let mut leapt = false;
        for _ in 0..300 {
            // The player keeps 3 blocks ahead of the spider: within the
            // leap's 2 to 4.
            let at = DVec3::new(e.mobs[s].pos.x + 3.0, 0.0, 0.5);
            e.update(0.05, &world, &ctx(vec![Target::new(PlayerId(1), at, true)], daylight));
            leapt |= e.mobs[s].goals.sel.running(leap);
        }
        if daylight > 0.5 {
            assert_eq!(e.mobs[s].hostile_target(), None);
        } else {
            assert_eq!(e.mobs[s].hostile_target(), Some(Foe::Player(PlayerId(1))));
            assert!(leapt, "a spider leaps at its target");
        }
    }
}

/// The skeletons' mob targets: an iron golem, a baby turtle on land, and
/// for the wither skeleton a piglin, each the nearest it can see within its
/// follow range.
#[test]
fn skeletons_target_golems_baby_turtles_and_piglins() {
    let world = Grid::flat(0);
    let c = ctx(Vec::new(), 0.0);
    for (kind, prey, baby) in [
        (MobKind::Skeleton, MobKind::IronGolem, false),
        (MobKind::Stray, MobKind::Turtle, true),
        (MobKind::WitherSkeleton, MobKind::Piglin, false),
    ] {
        let mut e = Entities::new(10);
        let s = spawn(&mut e, kind, DVec3::new(0.5, 0.0, 0.5));
        let p = spawn(&mut e, prey, DVec3::new(6.5, 0.0, 0.5));
        e.mobs[p].baby = baby;
        let uid = e.mobs[p].uid;
        let mut found = false;
        for _ in 0..200 {
            e.update(0.05, &world, &c);
            let Some(i) = e.mobs.iter().position(|m| m.kind == kind) else { break };
            if e.mobs[i].hostile_target() == Some(Foe::Mob(uid)) {
                found = true;
                break;
            }
        }
        let _ = s;
        assert!(found, "{kind:?} targets the {prey:?}");
    }
    // A grown turtle isn't a target.
    let mut e = Entities::new(11);
    let s = spawn(&mut e, MobKind::Skeleton, DVec3::new(0.5, 0.0, 0.5));
    spawn(&mut e, MobKind::Turtle, DVec3::new(6.5, 0.0, 0.5));
    for _ in 0..200 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[s].hostile_target(), None);
}

/// `HurtByTargetGoal`: a skeleton another skeleton shot turns on it, once
/// per hurt; a creative player's hit doesn't count.
#[test]
fn hurt_by_target_takes_the_last_attacker() {
    let world = Grid::flat(0);
    let c = ctx(Vec::new(), 0.0);
    let mut e = Entities::new(12);
    let a = spawn(&mut e, MobKind::Skeleton, DVec3::new(0.5, 0.0, 0.5));
    let b = spawn(&mut e, MobKind::Skeleton, DVec3::new(8.5, 0.0, 0.5));
    let b_uid = e.mobs[b].uid;
    e.hurt_by_mob(a, b_uid, false);
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[a].hostile_target(), Some(Foe::Mob(b_uid)));
    assert_eq!(e.mobs[b].hostile_target(), None, "no alert for skeletons");
    // A creative player's hit: `canAttack` refuses it.
    let mut e = Entities::new(13);
    let s = spawn(&mut e, MobKind::Creeper, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[s].set_last_hurt_by(Foe::Player(PlayerId(1)));
    let creative = Target::new(PlayerId(1), DVec3::new(30.5, 0.0, 0.5), false);
    for _ in 0..4 {
        e.update(0.05, &world, &ctx(vec![creative], 0.0));
    }
    assert_eq!(e.mobs[s].hostile_target(), None);
    // A survival player's hit is taken at any distance (`HURT_BY_TARGETING`
    // has no range), then kept while within the follow range.
    let mut e = Entities::new(14);
    let s = spawn(&mut e, MobKind::Creeper, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[s].set_last_hurt_by(Foe::Player(PlayerId(1)));
    let survival = Target::new(PlayerId(1), DVec3::new(12.5, 0.0, 0.5), true);
    e.update(0.05, &world, &ctx(vec![survival], 0.0));
    assert_eq!(e.mobs[s].hostile_target(), Some(Foe::Player(PlayerId(1))));
}

/// `RestrictSunGoal`: by day a skeleton without a helmet has its path kept
/// in the shade (`setAvoidSun`); a helmet or the night lifts it.
#[test]
fn skeletons_avoid_the_sun_by_day_without_a_helmet() {
    let world = Grid::flat(0);
    for (daylight, helmet, avoid) in [(1.0, false, true), (1.0, true, false), (0.0, false, false)] {
        let mut e = Entities::new(15);
        let s = spawn(&mut e, MobKind::Skeleton, DVec3::new(0.5, 0.0, 0.5));
        if helmet {
            e.mobs[s].equipment.set(Slot::Head, Some(Stack::new(Item::TURTLE_HELMET, 1)));
        }
        e.update(0.05, &world, &ctx(Vec::new(), daylight));
        assert_eq!(e.mobs[s].nav.avoid_sun, avoid, "{daylight} {helmet}");
    }
}

/// Save and reload: the tables keep no state (as Java's goals don't); a
/// reloaded skeleton holding its saved bow takes its target and shoots
/// again on the same cadence.
#[test]
fn a_reloaded_skeleton_runs_its_tables_again() {
    let world = Grid::flat(0);
    let mut e = Entities::new(16);
    let s = spawn(&mut e, MobKind::Skeleton, DVec3::new(0.5, 0.0, 0.5));
    bow(&mut e, s);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(10.5, 0.0, 0.5), true)], 0.0);
    for _ in 0..40 {
        e.update(0.05, &world, &c);
    }
    assert!(e.mobs[s].hostile_target().is_some());
    let text = e.nether_mobs_to_string();
    let mut back = Entities::new(16);
    back.load_nether_mobs(&text);
    let i = back.mobs.iter().position(|m| m.kind == MobKind::Skeleton).expect("the skeleton reloads");
    assert_eq!(back.mobs[i].main_hand().map(|s| s.item), Some(Item::BOW));
    assert_eq!(back.mobs[i].hostile_target(), None, "targets aren't saved");
    back.ensure_mob_ids();
    let uid = back.mobs[i].uid;
    let (mut fired, mut flew) = (false, false);
    for _ in 0..200 {
        back.update(0.05, &world, &c);
        fired |= shot(&back, i, bow_interval(MobKind::Skeleton, false));
        flew |= back.arrows.iter().any(|a| a.shooter == Some(uid));
    }
    assert!(fired && flew);
}

/// `Silverfish`'s `HurtByTargetGoal(this).setAlertOthers()`: a hit
/// silverfish and every silverfish without a target in its follow range's
/// box (10 up and down) turn on the attacker; one farther off doesn't.
#[test]
fn a_hurt_silverfish_alerts_the_others() {
    let world = Grid::flat(0);
    let mut e = Entities::new(17);
    let hit = spawn(&mut e, MobKind::Silverfish, DVec3::new(0.5, 0.0, 0.5));
    let near = spawn(&mut e, MobKind::Silverfish, DVec3::new(10.5, 0.0, 0.5));
    let far = spawn(&mut e, MobKind::Silverfish, DVec3::new(30.5, 0.0, 0.5));
    // The attacker stands beyond the others' follow range, so only the
    // alert gives them their target (the hurt-by goal has no range).
    let player = Target::new(PlayerId(1), DVec3::new(-15.5, 0.0, 0.5), true);
    e.mobs[hit].set_last_hurt_by(Foe::Player(PlayerId(1)));
    e.update(0.05, &world, &ctx(vec![player], 0.0));
    assert_eq!(e.mobs[hit].hostile_target(), Some(Foe::Player(PlayerId(1))));
    assert_eq!(e.mobs[near].hostile_target(), Some(Foe::Player(PlayerId(1))));
    assert_eq!(e.mobs[far].hostile_target(), None);
}


/// R12c (MOB-04c): a piglin's weapon its arm models don't carry (an iron
/// sword, say) is drawn in its hand, as `ItemInHandLayer` draws it; its
/// golden sword is the arm model's, with no held item. A zombified piglin
/// draws the stack only when the weapon type it kept is such a weapon.
#[test]
fn piglins_draw_other_weapons_in_hand() {
    use crate::entity::model::{EntityMesh, build};
    use crate::entity::nether::Weapon;
    let held = |m: &Mob| {
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(m), DVec3::new(0.0, 64.0, 0.0), glam::Vec3::X, 100.0, 1.0, &mut out);
        out.held_items().len()
    };
    let mut piglin = Mob::new(MobKind::Piglin, DVec3::new(6.0, 64.0, 0.0), 0.0);
    piglin.equipment.set(Slot::MainHand, Some(Stack::new(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron), 1)));
    assert_eq!(piglin.nether_weapon(), Weapon::Other);
    assert_eq!(held(&piglin), 1);
    piglin.set_nether_weapon(Weapon::GoldenSword);
    assert_eq!(held(&piglin), 0, "the sword arm carries it");
    let mut zombified = Mob::new(MobKind::ZombifiedPiglin, DVec3::new(6.0, 64.0, 0.0), 0.0);
    zombified.equipment.set(Slot::MainHand, Some(Stack::new(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron), 1)));
    zombified.held = Some(Weapon::GoldenSword);
    assert_eq!(held(&zombified), 0);
    zombified.held = Some(Weapon::Other);
    assert_eq!(held(&zombified), 1);
}

#[test]
fn zz_debug_spider_wall() {
    let mut world = Grid::flat(1);
    for x in 3..=12 {
        for z in -30..=30 {
            for y in 1..=3 {
                world.set(glam::IVec3::new(x, y, z), crate::world::block::Block::STONE);
            }
        }
    }
    let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(3.5, 4.0, 0.5), true)], 0.0);
    let mut e = Entities::new(19);
    let s = spawn(&mut e, MobKind::Spider, DVec3::new(0.5, 1.0, 0.5));
    for tick in 0..120 {
        e.update(0.05, &world, &c);
        let m = &e.mobs[s];
        let (slots, _) = table(m.kind).unwrap();
        let running: Vec<G> = (0..slots.len()).filter(|&i| m.goals.sel.running(i)).map(|i| slots[i]).collect();
        eprintln!(
            "w{tick} pos {:.2?} vel {:.2?} ground {} blocked {} target {:?} running {:?} nav_done {} path {:?} climb {:?}",
            m.pos,
            m.vel,
            m.on_ground,
            m.blocked,
            m.hostile_target(),
            running,
            m.nav.is_done(),
            m.nav.path.as_ref().map(|p| (p.nodes.len(), p.reached, p.nodes.last().map(|n| n.pos))),
            m.nav.climb_target,
        );
    }
}
