use glam::{DVec3, IVec3};

use super::{Slot, index_of, table};
use crate::entity::mob::goals::{self, Goal as G};
use crate::entity::mob::selector::{JUMP, LOOK, MOVE};
use crate::entity::{Ctx, Entities, MobKind, PlayerId, Target};
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::world::block::Block;
use crate::world::terrain::Dimension;

const KINDS: [MobKind; 7] =
    [MobKind::Cow, MobKind::Mooshroom, MobKind::Chicken, MobKind::Pig, MobKind::Sheep, MobKind::Wolf, MobKind::Strider];

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players,
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn player(id: u32, pos: DVec3, held: Option<Item>) -> Target {
    let mut t = Target::new(PlayerId(id), pos, true);
    t.held_item = held;
    t
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    e.mobs.len() - 1
}

fn holder(e: &Entities, i: usize, flag: u8) -> Option<Slot> {
    let m = &e.mobs[i];
    m.goals.sel.holder(flag).map(|g| table(m.kind).unwrap()[g].slot)
}

/// Every registered table carries each goal of the kind's movement and look
/// tables exactly once, at that table's priority, with Java's flags, in
/// registration (priority) order.
#[test]
fn registered_tables_hold_every_goal_with_javas_flags() {
    for kind in KINDS {
        let t = table(kind).unwrap();
        assert!(t.windows(2).all(|w| w[0].spec.priority <= w[1].spec.priority), "{kind:?}");
        for (i, e) in goals::table(kind).iter().enumerate() {
            let regs: Vec<_> = t.iter().filter(|r| r.slot == Slot::Table(i as u8)).collect();
            assert_eq!(regs.len(), 1, "{kind:?} {:?}", e.goal);
            let r = regs[0];
            assert_eq!(r.spec.priority, e.priority, "{kind:?} {:?}", e.goal);
            let flags = match e.goal {
                G::Panic | G::Stroll | G::Avoid(_) => MOVE,
                G::Breed | G::Tempt | G::FollowOwner { .. } => MOVE | LOOK,
                G::FollowParent => 0,
                G::Lava => MOVE | JUMP,
                other => panic!("{kind:?}: unexpected {other:?}"),
            };
            assert_eq!(r.spec.flags, flags, "{kind:?} {:?}", e.goal);
            assert_eq!(r.spec.every_tick, e.goal == G::Lava, "{kind:?} {:?}", e.goal);
        }
        for (i, (priority, moves, every)) in crate::entity::mob::Mob::look_goal_traits(kind).into_iter().enumerate() {
            let regs: Vec<_> = t.iter().filter(|r| r.slot == Slot::Look(i as u8)).collect();
            assert_eq!(regs.len(), 1, "{kind:?} look {i}");
            assert_eq!(regs[0].spec.priority, priority);
            assert_eq!(regs[0].spec.flags, if moves { MOVE | LOOK } else { LOOK });
            assert_eq!(regs[0].spec.every_tick, every);
        }
        // Striders register no `FloatGoal`.
        match t.iter().find(|r| r.slot == Slot::Float) {
            Some(float) => {
                assert_eq!((float.spec.flags, float.spec.every_tick), (JUMP, true));
                assert_eq!(float.spec.priority, if kind == MobKind::Wolf { 1 } else { 0 });
            }
            None => assert_eq!(kind, MobKind::Strider),
        }
    }
    let eat = table(MobKind::Sheep).unwrap().iter().find(|r| r.slot == Slot::EatGrass).unwrap();
    assert_eq!((eat.spec.priority, eat.spec.flags), (5, MOVE | LOOK | JUMP));
    let wolf = table(MobKind::Wolf).unwrap();
    let find = |s| wolf.iter().find(|r| r.slot == s).unwrap().spec;
    assert_eq!((find(Slot::Sit).priority, find(Slot::Sit).flags), (2, JUMP | MOVE));
    assert_eq!((find(Slot::Melee).priority, find(Slot::Melee).flags), (5, MOVE | LOOK));
    assert_eq!((find(Slot::Beg).priority, find(Slot::Beg).flags), (9, LOOK));
    assert!(table(MobKind::Zombie).is_none() && table(MobKind::Fox).is_none());
}

/// A tempted cow's `TemptGoal` (3) holds `MOVE` and `LOOK`, so neither look
/// goal (6, 7) nor the stroll (5) runs beside it; `FloatGoal` takes `JUMP`
/// in deep water while the temptation goes on.
#[test]
fn a_tempted_cow_holds_move_and_look_and_floats_beside_it() {
    let mut w = Grid::flat(0);
    let c = ctx(vec![player(1, DVec3::new(5.5, 0.0, 0.5), Some(Item::WHEAT))]);
    let mut e = Entities::new(3);
    let i = spawn(&mut e, MobKind::Cow, DVec3::new(0.5, 0.0, 0.5));
    for _ in 0..20 {
        e.update(0.05, &w, &c);
        if holder(&e, i, MOVE) == Some(Slot::Table(2)) {
            assert_eq!(holder(&e, i, LOOK), Some(Slot::Table(2)));
            assert!(!e.mobs[i].slot_running(Slot::Look(0)) && !e.mobs[i].slot_running(Slot::Look(1)));
            assert!(!e.mobs[i].slot_running(Slot::Table(4)), "no stroll beside the temptation");
        }
    }
    assert_eq!(holder(&e, i, MOVE), Some(Slot::Table(2)), "tempted");
    assert_eq!(holder(&e, i, JUMP), None, "dry: no float");
    // Deep water around the cow: `FloatGoal` (0) takes `JUMP`.
    let at = e.mobs[i].pos.floor().as_ivec3();
    for dx in -2..=2 {
        for dz in -2..=2 {
            for dy in -1..=2 {
                w.set(at + IVec3::new(dx, dy, dz), Block::WATER);
            }
        }
    }
    e.mobs[i].pos.y = at.y as f64 - 0.5;
    let mut rng = crate::entity::Rng::new(4);
    for _ in 0..2 {
        e.mobs[i].run_goals(&w, &c, &mut rng);
    }
    assert_eq!(holder(&e, i, JUMP), Some(Slot::Float));
}

/// `EatBlockGoal` (5) starts from the sheep's selector on grass (a baby's
/// one chance in 25 updates), holds `MOVE`, `LOOK` and `JUMP` while the
/// two-second meal lasts, and stops the looks and the stroll; panic (1)
/// ends it.
#[test]
fn a_sheeps_meal_runs_in_its_selector() {
    let mut w = Grid::flat(0);
    for x in -12..=12 {
        for z in -12..=12 {
            w.set(IVec3::new(x, -1, z), Block::GRASS);
        }
    }
    let c = ctx(vec![player(1, DVec3::new(3.5, 0.0, 0.5), None)]);
    let mut e = Entities::new(11);
    let i = spawn(&mut e, MobKind::Sheep, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[i].baby = true;
    e.mobs[i].age = -24000;
    let mut ate = false;
    for _ in 0..600 {
        e.update(0.05, &w, &c);
        if e.mobs[i].slot_running(Slot::EatGrass) {
            ate = true;
            assert!(e.mobs[i].animal.as_ref().unwrap().grazing > 0.0);
            for flag in [MOVE, LOOK, JUMP] {
                assert_eq!(holder(&e, i, flag), Some(Slot::EatGrass));
            }
            assert!(e.mobs[i].head_running_none(), "no look goal while eating");
            break;
        }
    }
    assert!(ate, "a baby sheep on grass eats within 600 ticks");
    let mut rng = crate::entity::Rng::new(5);
    e.mobs[i].damage(1.0, None, &mut rng);
    for _ in 0..4 {
        e.update(0.05, &w, &c);
    }
    assert!(!e.mobs[i].slot_running(Slot::EatGrass));
    assert_eq!(e.mobs[i].animal.as_ref().unwrap().grazing, 0.0, "panic stops the meal");
    assert_eq!(holder(&e, i, MOVE), Some(Slot::Table(0)));
}

/// `BegGoal` (9, `LOOK`): a wolf sees a player holding a bone within 8
/// blocks, begs (`setIsInterested`) and keeps the look from
/// `LookAtPlayerGoal` (10); it stops when the bone is put away.
#[test]
fn wolves_beg_from_their_selector() {
    let w = Grid::flat(0);
    let mut c = ctx(vec![player(1, DVec3::new(3.5, 0.0, 0.5), Some(Item::BONE))]);
    let mut e = Entities::new(7);
    let i = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    for _ in 0..4 {
        e.update(0.05, &w, &c);
    }
    assert!(e.mobs[i].slot_running(Slot::Beg));
    assert!(e.mobs[i].animal.as_ref().unwrap().begging);
    assert_eq!(holder(&e, i, LOOK), Some(Slot::Beg));
    assert_eq!(e.mobs[i].goals.beg.map(|(id, _)| id), Some(PlayerId(1)));
    c.players[0].held_item = None;
    for _ in 0..4 {
        e.update(0.05, &w, &c);
    }
    assert!(!e.mobs[i].slot_running(Slot::Beg));
    assert!(!e.mobs[i].animal.as_ref().unwrap().begging);
    // Out of sight behind a wall, a bone isn't begged for.
    let mut walled = Grid::flat(0);
    for y in 0..3 {
        for z in -3..=3 {
            walled.set(IVec3::new(2, y, z), Block::STONE);
        }
    }
    c.players[0].held_item = Some(Item::BONE);
    let mut e = Entities::new(7);
    let i = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    for _ in 0..4 {
        e.update(0.05, &walled, &c);
    }
    assert!(!e.mobs[i].slot_running(Slot::Beg));
}

/// `Mob.updateControlFlags`: a mob passenger steering disables `MOVE`,
/// `LOOK` and `JUMP`, so a tempted pig stops following the carrot and no
/// look goal starts; when it leaves, the goals start again.
#[test]
fn a_steering_passenger_disables_the_flags() {
    let w = Grid::flat(0);
    let c = ctx(vec![player(1, DVec3::new(5.5, 0.0, 0.5), Some(Item::CARROT))]);
    let mut e = Entities::new(9);
    let i = spawn(&mut e, MobKind::Pig, DVec3::new(0.5, 0.0, 0.5));
    let mut rng = crate::entity::Rng::new(6);
    for _ in 0..4 {
        e.mobs[i].run_goals(&w, &c, &mut rng);
    }
    let tempt = index_of(MobKind::Pig, Slot::Table(2)).unwrap();
    assert!(e.mobs[i].goals.sel.running(tempt));
    e.mobs[i].head.carrying_mob = true;
    for _ in 0..4 {
        e.mobs[i].run_goals(&w, &c, &mut rng);
    }
    assert_eq!(e.mobs[i].goals.sel.disabled(), MOVE | LOOK | JUMP);
    assert!(!e.mobs[i].goals.sel.any_running(), "every goal of the pig's table holds a disabled flag or none");
    // `FollowParentGoal` has no flags, but an adult never follows. Once
    // the passenger leaves, the temptation starts again after its
    // `calmDown` (`reducedTickDelay(100)` updates).
    e.mobs[i].head.carrying_mob = false;
    for _ in 0..120 {
        e.mobs[i].run_goals(&w, &c, &mut rng);
    }
    assert!(e.mobs[i].goals.sel.running(tempt));
    // In a boat only `JUMP` is disabled.
    e.mobs[i].head.in_boat = true;
    e.mobs[i].run_goals(&w, &c, &mut rng);
    assert_eq!(e.mobs[i].goals.sel.disabled(), JUMP);
}

/// Save and reload: goals aren't saved, as in Java; the meal's timer (this
/// game saves it) resumes as the running `EatBlockGoal` after a reload, and
/// an ordered wolf sits again from its selector.
#[test]
fn a_saved_meal_and_sitting_wolf_resume_in_their_selectors() {
    let w = Grid::flat(0);
    let c = ctx(vec![player(1, DVec3::new(30.5, 0.0, 0.5), None)]);
    let mut e = Entities::new(13);
    let sheep = spawn(&mut e, MobKind::Sheep, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[sheep].animal.as_mut().unwrap().grazing = 1.5;
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(4.5, 0.0, 0.5));
    let a = e.mobs[wolf].animal.as_mut().unwrap();
    a.owner = Some(PlayerId(1));
    a.sitting = true;
    let mut back = Entities::new(14);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    back.ensure_mob_ids();
    let find = |b: &Entities, k: MobKind| b.mobs.iter().position(|m| m.kind == k).unwrap();
    let (s, f) = (find(&back, MobKind::Sheep), find(&back, MobKind::Wolf));
    assert!(back.mobs[s].animal.as_ref().unwrap().grazing > 1.0, "the meal's timer is saved");
    assert!(!back.mobs[s].goals.sel.any_running(), "goals aren't saved");
    back.mobs[f].on_ground = true;
    let start = back.mobs[s].pos;
    for _ in 0..10 {
        back.update(0.05, &w, &c);
    }
    assert!(back.mobs[s].slot_running(Slot::EatGrass), "the loaded meal resumes");
    assert!((back.mobs[s].pos - start).with_y(0.0).length() < 1e-6);
    assert!(back.mobs[f].slot_running(Slot::Sit));
    assert!(back.mobs[f].animal.as_ref().unwrap().sit_pose);
}

/// `LookAtPlayerGoal(Player, 6)` (6) in a cow's selector: at 0.02 a full
/// update it looks at a player 5 blocks off for `adjustedTickDelay(40 +
/// nextInt(40))` full updates (every other tick), and never at one 7 off.
#[test]
fn a_cow_looks_at_players_from_its_selector() {
    let w = Grid::flat(0);
    let near = ctx(vec![player(1, DVec3::new(0.5, 0.0, 5.5), None)]);
    let far = ctx(vec![player(1, DVec3::new(0.5, 0.0, 7.5), None)]);
    for seed in 0..6 {
        let mut e = Entities::new(5);
        let i = spawn(&mut e, MobKind::Cow, DVec3::new(0.5, 0.0, 0.5));
        let mut rng = crate::entity::Rng::new(seed);
        for _ in 0..400 {
            e.mobs[i].run_goals(&w, &far, &mut rng);
            assert!(!e.mobs[i].slot_running(Slot::Look(0)), "too far");
        }
        let mut ticks = 0;
        while !e.mobs[i].slot_running(Slot::Look(0)) {
            e.mobs[i].run_goals(&w, &near, &mut rng);
            ticks += 1;
            assert!(ticks < 5000, "seed {seed}");
        }
        assert_eq!(holder(&e, i, LOOK), Some(Slot::Look(0)));
        assert!(e.mobs[i].look.looking(), "it asks the look control");
        let mut held = 0;
        while e.mobs[i].slot_running(Slot::Look(0)) {
            e.mobs[i].run_goals(&w, &near, &mut rng);
            held += 1;
            assert!(held < 200);
        }
        assert!((38..=84).contains(&held), "seed {seed}: {held}");
    }
}
