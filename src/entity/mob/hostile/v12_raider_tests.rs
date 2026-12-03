//! v1.2 Track 1 (MOB-02d): the vindicator's, pillager's, evoker's,
//! illusioner's and ravager's whole 26.3 goal and target tables on the
//! shared selector.
use glam::{DVec3, IVec3};

use super::*;
use crate::entity::equipment::Slot;
use crate::entity::{Entities, EntityEvent, PlayerId, Target};
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::block::Block;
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

fn player(pos: DVec3) -> Target {
    Target::new(PlayerId::HOST, pos, true)
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    e.mobs[i].on_ground = true;
    i
}

fn slot(kind: MobKind, g: G) -> usize {
    tables(kind).unwrap().0.iter().position(|&x| x == g).unwrap()
}

fn running(m: &Mob, g: G) -> bool {
    m.goals.sel.running(slot(m.kind, g))
}

/// A wall of stone across x = `x`, so nothing sees through it.
fn walled(x: i32) -> Grid {
    let mut w = Grid::flat(1);
    for z in -20..=20 {
        for y in 1..8 {
            w.set(IVec3::new(x, y, z), Block::STONE);
        }
    }
    w
}

type Row = (G, u8, u8, bool);

/// `PatrollingMonster` and `Raider`'s goals, registered before each kind's.
const RAIDER: [Row; 5] = [
    (G::Patrol, 4, MOVE, false),
    (G::RaidBanner, 1, MOVE, false),
    (G::RaidPathfind, 3, MOVE, false),
    (G::RaidVillage, 4, MOVE, false),
    (G::Celebrate, 5, MOVE, false),
];

fn check(kind: MobKind, own: &[Row], targets: &[(T, u8)]) {
    let (g, gs, t, ts) = tables(kind).unwrap();
    let want: Vec<Row> = RAIDER.iter().chain(own).copied().collect();
    let got: Vec<Row> = g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
    assert_eq!(got, want, "{kind:?}'s goals");
    assert!(gs.iter().all(|s| s.interruptable));
    let got: Vec<(T, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority)).collect();
    assert_eq!(got, targets, "{kind:?}'s targets");
    assert!(ts.iter().all(|s| s.flags == TARGET));
}

/// Each kind's `registerGoals` (Java 26.3) in registration order, with
/// Java's priorities, flags and `requiresUpdateEveryTick`; the target
/// goals' `mustSee` and unseen memories.
#[test]
fn raider_tables_follow_javas_register_goals() {
    let float = (G::Float, 0, JUMP, true);
    let looks = |p: u8| [(G::Look, p, LOOK, false), (G::LookMob, 10, LOOK, false)];
    let mut v = vec![
        float,
        (G::Table(0), 1, MOVE, false),
        (G::BreakDoor, 2, MOVE, true),
        (G::OpenDoor, 3, 0, true),
        (G::HoldGround, 4, MOVE | LOOK, true),
        (G::Melee, 5, MOVE | LOOK, true),
        (G::Stroll, 8, MOVE, false),
    ];
    v.extend(looks(9));
    let illager_t = [(T::HurtBy, 1), (T::Players, 2), (T::Villagers, 3), (T::Golems, 3)];
    let mut vt = illager_t.to_vec();
    vt.push((T::Johnny, 4));
    check(MobKind::Vindicator, &v, &vt);
    let mut p = vec![
        float,
        (G::Table(0), 1, MOVE, false),
        (G::HoldGround, 2, MOVE | LOOK, true),
        (G::Crossbow, 3, MOVE | LOOK, true),
        (G::Stroll, 8, MOVE, false),
    ];
    p.extend(looks(9));
    check(MobKind::Pillager, &p, &illager_t);
    let mut ev = vec![
        float,
        (G::CastSpell, 1, MOVE | LOOK, false),
        (G::Table(0), 2, MOVE, false),
        (G::Table(1), 3, MOVE, false),
        (G::UseSpell(0), 4, 0, false),
        (G::UseSpell(1), 5, 0, false),
        (G::UseSpell(2), 6, 0, false),
        (G::Stroll, 8, MOVE, false),
    ];
    ev.extend(looks(9));
    check(MobKind::Evoker, &ev, &illager_t);
    let mut il = vec![
        float,
        (G::CastSpell, 1, MOVE | LOOK, false),
        (G::Table(0), 3, MOVE, false),
        (G::UseSpell(0), 4, 0, false),
        (G::UseSpell(1), 5, 0, false),
        (G::Bow, 6, MOVE | LOOK, true),
        (G::Stroll, 8, MOVE, false),
    ];
    il.extend(looks(9));
    check(MobKind::Illusioner, &il, &illager_t);
    let mut r = vec![float, (G::Melee, 4, MOVE | LOOK, true), (G::Stroll, 5, MOVE, false)];
    r.extend(looks(6));
    check(MobKind::Ravager, &r, &[(T::HurtBy, 2), (T::Players, 3), (T::Villagers, 4), (T::Golems, 4)]);
    // The avoid goals `G::Table` points at, and the spells `UseSpell` does.
    use goals::{Avoided, Goal as GK};
    let avoided = |k: MobKind, t: usize| match goals::table(k)[t].goal {
        GK::Avoid(a) => Some(a.what),
        _ => None,
    };
    assert_eq!(avoided(MobKind::Vindicator, 0), Some(Avoided::Creaking));
    assert_eq!(avoided(MobKind::Pillager, 0), Some(Avoided::Creaking));
    assert_eq!(
        (avoided(MobKind::Evoker, 0), avoided(MobKind::Evoker, 1)),
        (Some(Avoided::Player), Some(Avoided::Creaking))
    );
    assert_eq!(avoided(MobKind::Illusioner, 0), Some(Avoided::Creaking));
    use crate::entity::illager::{BLINDNESS, FANGS, MIRROR, SUMMON, WOLOLO, spell_goals};
    assert_eq!(spell_goals(MobKind::Evoker), [SUMMON, FANGS, WOLOLO]);
    assert_eq!(spell_goals(MobKind::Illusioner), [MIRROR, BLINDNESS]);
    // `mustSee` and `setUnseenMemoryTicks`.
    use MobKind as K;
    assert!(must_see(K::Vindicator, T::Villagers) && must_see(K::Ravager, T::Villagers));
    assert!(!must_see(K::Pillager, T::Villagers) && !must_see(K::Evoker, T::Villagers));
    assert!(must_see(K::Pillager, T::Golems) && !must_see(K::Evoker, T::Golems) && !must_see(K::Illusioner, T::Golems));
    assert_eq!(unseen_memory(K::Evoker, T::Players), 300);
    assert_eq!(unseen_memory(K::Evoker, T::Golems), 60);
    assert_eq!(unseen_memory(K::Illusioner, T::Golems), 300);
    assert_eq!(unseen_memory(K::Vindicator, T::Players), 60);
    assert_eq!(unseen_memory(K::Pillager, T::HurtBy), 300);
}

/// `HoldGroundAttackGoal`: a patrolling pillager outside a raid that sees a
/// player 14 blocks away stops and holds (the shout reaches a vindicator
/// within 8 blocks); once the player is within 10 blocks it turns
/// aggressive, the hold stops, and the crossbow goal takes over.
#[test]
fn a_patrolling_pillager_holds_its_ground_then_turns_aggressive() {
    let world = Grid::flat(1);
    let mut e = Entities::new(11);
    let p = spawn(&mut e, MobKind::Pillager, DVec3::new(0.5, 1.0, 0.5));
    let v = spawn(&mut e, MobKind::Vindicator, DVec3::new(0.5, 1.0, -5.5));
    for i in [p, v] {
        e.mobs[i].illager.as_mut().unwrap().raider.patrolling = true;
    }
    let far = ctx(vec![player(DVec3::new(14.5, 1.0, 0.5))]);
    let mut held = false;
    for _ in 0..200 {
        e.update(0.05, &world, &far);
        held |= running(&e.mobs[p], G::HoldGround);
        if held {
            break;
        }
    }
    assert!(held, "the pillager holds its ground");
    let start = e.mobs[p].pos;
    for _ in 0..20 {
        e.update(0.05, &world, &far);
    }
    let pm = &e.mobs[p];
    assert!(running(pm, G::HoldGround) && !running(pm, G::Crossbow), "the hold keeps MOVE and LOOK");
    assert!(pm.pos.distance(start) < 0.5, "it stands: {:?}", pm.pos);
    assert!(!pm.illager.as_ref().unwrap().aggressive);
    assert_eq!(e.mobs[v].hostile_target(), Some(Foe::Player(PlayerId::HOST)), "the shout reached the vindicator");
    // Within 10 blocks: aggressive, the hold stops, the crossbow shoots.
    let near = ctx(vec![player(DVec3::new(8.5, 1.0, 0.5))]);
    let before = e.arrows.len();
    let mut shot = false;
    for _ in 0..120 {
        e.update(0.05, &world, &near);
        shot |= e.arrows.len() > before;
    }
    let pm = e.mobs.iter().find(|m| m.kind == MobKind::Pillager).unwrap();
    assert!(pm.illager.as_ref().unwrap().aggressive);
    assert!(!running(pm, G::HoldGround));
    assert!(shot, "the crossbow goal fired");
}

/// `RangedCrossbowAttackGoal.stop` drops the target (`setTarget(null)`):
/// a pillager whose target is hidden behind a wall (so no target goal takes
/// it again) loses it when its crossbow goes.
#[test]
fn a_pillagers_crossbow_goal_drops_its_target_when_it_stops() {
    let world = walled(4);
    let mut e = Entities::new(12);
    let p = spawn(&mut e, MobKind::Pillager, DVec3::new(0.5, 1.0, 0.5));
    let c = ctx(vec![player(DVec3::new(8.5, 1.0, 0.5))]);
    e.mobs[p].set_hostile_target(Some(Foe::Player(PlayerId::HOST)));
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert!(running(&e.mobs[p], G::Crossbow));
    e.mobs[p].equipment.set(Slot::MainHand, None);
    for _ in 0..3 {
        e.update(0.05, &world, &c);
    }
    let pm = &e.mobs[p];
    assert!(!running(pm, G::Crossbow));
    assert_eq!(pm.hostile_target(), None, "`stop` dropped the target");
    let s = pm.illager.as_ref().unwrap();
    assert!(!s.charging_crossbow && !s.aggressive);
}

/// The evoker's spells on the selector: a use-spell goal (no flags) starts
/// on a full update, sets the casting time and plays its prepare sound;
/// `SpellcasterCastingSpellGoal` (1, `MOVE` and `LOOK`) then holds the
/// evoker still until the casting time runs out.
#[test]
fn an_evokers_casting_goal_holds_it_while_a_spell_is_cast() {
    let world = Grid::flat(1);
    let mut e = Entities::new(13);
    let ev = spawn(&mut e, MobKind::Evoker, DVec3::new(0.5, 1.0, 0.5));
    let c = ctx(vec![player(DVec3::new(10.5, 1.0, 0.5))]);
    let mut prepared = false;
    for _ in 0..60 {
        for x in e.update(0.05, &world, &c) {
            prepared |= matches!(
                x,
                EntityEvent::Sound {
                    sound: crate::entity::MobSound::Illager(crate::entity::illager::Cue::Prepare(_)),
                    ..
                }
            );
        }
        if prepared {
            break;
        }
    }
    assert!(prepared, "a spell was prepared");
    let ticks = e.mobs[ev].illager.as_ref().unwrap().spell_ticks;
    assert!(ticks > 0);
    for _ in 0..2 {
        e.update(0.05, &world, &c);
    }
    let m = &e.mobs[ev];
    assert!(running(m, G::CastSpell));
    assert_eq!(m.goals.sel.holder(MOVE), Some(slot(MobKind::Evoker, G::CastSpell)));
    let at = m.pos;
    while e.mobs[ev].illager.as_ref().unwrap().casting_spell() {
        e.update(0.05, &world, &c);
        // It walks nowhere itself. Once its vexes are summoned they push it
        // (`Entity.push`), and Java's `travel` carries that push on
        // (v1.2 Track 3), so only the time before the summon is checked.
        if !e.mobs.iter().any(|m| m.kind == MobKind::Vex) {
            assert!(e.mobs[ev].pos.with_y(0.0).distance(at.with_y(0.0)) < 1e-9, "it stands while casting");
        }
    }
    for _ in 0..2 {
        e.update(0.05, &world, &c);
    }
    assert!(!running(&e.mobs[ev], G::CastSpell));
}

/// `isImmobile`: a stunned ravager runs no `serverAiStep`, so its target
/// selector takes nothing; `hasLineOfSight` is false while stunned or
/// roaring. Once the roar is over it targets the player.
#[test]
fn a_stunned_ravager_takes_no_target_until_its_roar_is_over() {
    let world = Grid::flat(1);
    let mut e = Entities::new(14);
    let r = spawn(&mut e, MobKind::Ravager, DVec3::new(0.5, 1.0, 0.5));
    e.mobs[r].illager.as_mut().unwrap().stun_tick = 40;
    let c = ctx(vec![player(DVec3::new(6.5, 1.0, 0.5))]);
    let mut t = 0;
    while e.mobs[r].illager.as_ref().unwrap().ravager_busy() {
        e.update(0.05, &world, &c);
        assert_eq!(e.mobs[r].hostile_target(), None, "tick {t}");
        t += 1;
        assert!(t < 100);
    }
    assert_eq!(t, 40 + 20, "the stun, then the roar");
    for _ in 0..200 {
        e.update(0.05, &world, &c);
        if e.mobs[r].hostile_target().is_some() {
            break;
        }
    }
    assert_eq!(e.mobs[r].hostile_target(), Some(Foe::Player(PlayerId::HOST)));
}

/// `VindicatorJohnnyAttackGoal`: a Johnny takes any living mob but its
/// allies (`#illager_friends`): a vex, never the pillager beside it; a
/// plain vindicator takes neither.
#[test]
fn johnny_takes_a_vex_but_never_an_illager() {
    let world = Grid::flat(1);
    for johnny in [false, true] {
        let mut e = Entities::new(15);
        let v = spawn(&mut e, MobKind::Vindicator, DVec3::new(0.5, 1.0, 0.5));
        e.mobs[v].illager.as_mut().unwrap().johnny = johnny;
        spawn(&mut e, MobKind::Pillager, DVec3::new(2.5, 1.0, 0.5));
        let x = spawn(&mut e, MobKind::Vex, DVec3::new(-4.5, 1.0, 0.5));
        let vex = e.mobs[x].uid;
        let mut target = None;
        for _ in 0..20 {
            e.update(0.05, &world, &ctx(vec![]));
            target = e.mobs.iter().find(|m| m.kind == MobKind::Vindicator).unwrap().hostile_target();
            if target.is_some() {
                break;
            }
        }
        assert_eq!(target, johnny.then_some(Foe::Mob(vex)), "johnny {johnny}");
    }
}

/// `HurtByTargetGoal(Raider).setAlertOthers()`: a vindicator hurt by a
/// player behind a wall turns on it and alerts the vindicators without a
/// target near it, not the pillager; a hit from a raider is ignored.
#[test]
fn a_hurt_vindicator_alerts_its_kind_and_ignores_raiders() {
    let world = walled(4);
    let mut e = Entities::new(16);
    let a = spawn(&mut e, MobKind::Vindicator, DVec3::new(0.5, 1.0, 0.5));
    let b = spawn(&mut e, MobKind::Vindicator, DVec3::new(0.5, 1.0, 3.5));
    let p = spawn(&mut e, MobKind::Pillager, DVec3::new(0.5, 1.0, -3.5));
    let c = ctx(vec![player(DVec3::new(10.5, 1.0, 0.5))]);
    let pillager = e.mobs[p].uid;
    e.mobs[a].set_last_hurt_by(Foe::Mob(pillager));
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[a].hostile_target(), None, "a raider's hit is ignored");
    e.mobs[a].set_last_hurt_by(Foe::Player(PlayerId::HOST));
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    let you = Some(Foe::Player(PlayerId::HOST));
    assert_eq!(e.mobs[a].hostile_target(), you);
    assert_eq!(e.mobs[b].hostile_target(), you, "the other vindicator was alerted");
    assert_eq!(e.mobs[p].hostile_target(), None, "the pillager wasn't");
}

/// Saves: goals aren't saved, but `SpellTicks` and the ravager's timers
/// are, so a reloaded evoker mid-cast stands in its casting goal and a
/// reloaded stunned ravager still takes no target.
#[test]
fn casting_and_stun_survive_a_save_on_the_selector() {
    let world = walled(4);
    let mut e = Entities::new(17);
    let ev = spawn(&mut e, MobKind::Evoker, DVec3::new(0.5, 1.0, 0.5));
    let r = spawn(&mut e, MobKind::Ravager, DVec3::new(0.5, 1.0, 6.5));
    e.mobs[ev].illager.as_mut().unwrap().spell_ticks = 33;
    e.mobs[r].illager.as_mut().unwrap().stun_tick = 30;
    let saved = e.nether_mobs_to_string();
    let mut back = Entities::new(18);
    back.load_nether_mobs(&saved);
    let c = ctx(vec![player(DVec3::new(0.5, 1.0, 8.5))]);
    for _ in 0..4 {
        back.update(0.05, &world, &c);
    }
    let evoker = back.mobs.iter().find(|m| m.kind == MobKind::Evoker).unwrap();
    assert!(running(evoker, G::CastSpell), "the reloaded cast holds the evoker");
    let ravager = back.mobs.iter().find(|m| m.kind == MobKind::Ravager).unwrap();
    assert_eq!(ravager.illager.as_ref().unwrap().stun_tick, 26);
    assert_eq!(ravager.hostile_target(), None);
}
