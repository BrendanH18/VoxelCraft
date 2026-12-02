//! v1.2 Track 2b (MOB-02d): the guardian's, elder guardian's, vex's,
//! shulker's and wither's whole 26.3 goal and target tables on the shared
//! selector.
use glam::{DVec3, IVec3};

use super::*;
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
    e.mobs[i].simulation_active = true;
    i
}

fn slot(kind: MobKind, g: G) -> usize {
    tables(kind).unwrap().0.iter().position(|&x| x == g).unwrap()
}

fn running(m: &Mob, g: G) -> bool {
    m.goals.sel.running(slot(m.kind, g))
}

/// The target goal holding `TARGET`.
fn target_goal(m: &Mob) -> Option<T> {
    let (_, _, t, _) = tables(m.kind).unwrap();
    m.hostile_goals().and_then(|h| h.tsel.holder(TARGET)).map(|i| t[i])
}

/// Water from y -3 to 8 over x -8..=40, z -8..=8, on stone.
fn sea() -> Grid {
    let mut w = Grid::flat(-4);
    for x in -8..=40 {
        for y in -3..=8 {
            for z in -8..=8 {
                w.set(IVec3::new(x, y, z), Block::WATER);
            }
        }
    }
    w
}

type Row = (G, u8, u8, bool);

fn check(kind: MobKind, goals: &[Row], targets: &[(T, u8)]) {
    let (g, gs, t, ts) = tables(kind).unwrap();
    let got: Vec<Row> = g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
    assert_eq!(got, goals, "{kind:?}'s goals");
    assert!(gs.iter().all(|s| s.interruptable));
    let got: Vec<(T, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority)).collect();
    assert_eq!(got, targets, "{kind:?}'s targets");
    assert!(ts.iter().all(|s| s.flags == TARGET && !s.every_tick));
}

/// Each kind's `registerGoals` (Java 26.3) in registration order, with
/// Java's priorities, flags (the guardian's `setFlags(MOVE, LOOK)` on its
/// restriction and stroll goals) and `requiresUpdateEveryTick`; the
/// target selectors' priorities. The look goals are the kinds' look
/// tables, whose priorities these match.
#[test]
fn tables_follow_javas_register_goals() {
    use crate::entity::{shulker, wither};
    let guardian = [
        (G::Guardian(guardian::ATTACK), 4, MOVE | LOOK, true),
        (G::TowardsHome, 5, MOVE | LOOK, false),
        (G::Guardian(guardian::STROLL), 7, MOVE | LOOK, false),
        (G::LookSlot(0), 8, LOOK, false),
        (G::LookSlot(1), 8, LOOK, false),
        (G::LookSlot(2), 9, MOVE | LOOK, true),
    ];
    for kind in [MobKind::Guardian, MobKind::ElderGuardian] {
        check(kind, &guardian, &[(T::GuardianPrey, 1)]);
    }
    check(
        MobKind::Vex,
        &[
            (G::Float, 0, JUMP, true),
            (G::Vex(vex::CHARGE), 4, MOVE, true),
            (G::Vex(vex::RANDOM_MOVE), 8, MOVE, false),
            (G::Look, 9, LOOK, false),
            (G::LookMob, 10, LOOK, false),
        ],
        &[(T::HurtBy, 1), (T::VexOwner, 2), (T::Players, 3)],
    );
    check(
        MobKind::Shulker,
        &[
            (G::Look, 1, LOOK, false),
            (G::Shulker(shulker::ATTACK_GOAL), 4, MOVE | LOOK, true),
            (G::Shulker(shulker::PEEK_GOAL), 7, 0, false),
            (G::RandomLook, 8, MOVE | LOOK, true),
        ],
        &[(T::HurtBy, 1), (T::Players, 2), (T::ShulkerDefense, 3)],
    );
    check(
        MobKind::Wither,
        &[
            (G::Wither(wither::DO_NOTHING_GOAL), 0, MOVE | JUMP | LOOK, false),
            (G::Wither(wither::RANGED_GOAL), 2, MOVE | LOOK, true),
            (G::Wither(wither::FLY_GOAL), 5, MOVE, false),
            (G::Look, 6, LOOK, false),
            (G::RandomLook, 7, MOVE | LOOK, true),
        ],
        &[(T::HurtBy, 1), (T::WitherLiving, 2)],
    );
    // The look goals' priorities are the look tables' (`head`).
    for kind in [MobKind::Guardian, MobKind::Vex, MobKind::Shulker, MobKind::Wither] {
        let (g, gs, _, _) = tables(kind).unwrap();
        let looks: Vec<(u8, bool)> = g
            .iter()
            .zip(gs)
            .filter(|(g, _)| matches!(g, G::Look | G::LookMob | G::RandomLook | G::LookSlot(_)))
            .map(|(_, s)| (s.priority, s.every_tick))
            .collect();
        let table: Vec<(u8, bool)> = Mob::look_goal_traits(kind).iter().map(|&(p, _, every)| (p, every)).collect();
        assert_eq!(looks, table, "{kind:?}");
    }
    // `RandomStrollGoal(this, 1.0, 80)`, the elder's `setInterval(400)`;
    // `getAttackDuration`.
    assert_eq!(
        (guardian::stroll_interval(MobKind::Guardian), guardian::stroll_interval(MobKind::ElderGuardian)),
        (80, 400)
    );
    assert_eq!(
        (guardian::attack_duration(MobKind::Guardian), guardian::attack_duration(MobKind::ElderGuardian)),
        (80, 60)
    );
    // `HurtByTargetGoal`: the vex alerts and ignores raiders, the shulker
    // alerts and ignores shulkers; the wither does neither.
    assert!(alerts_others(MobKind::Vex) && alerts_others(MobKind::Shulker) && !alerts_others(MobKind::Wither));
    assert!(ignores_hurt_by(MobKind::Vex, MobKind::Pillager) && !ignores_hurt_by(MobKind::Vex, MobKind::Zombie));
    assert!(ignores_hurt_by(MobKind::Shulker, MobKind::Shulker) && !ignores_hurt_by(MobKind::Wither, MobKind::Wither));
    assert!(!must_see(MobKind::Vex, T::VexOwner) && !must_see(MobKind::Wither, T::WitherLiving));
    assert!(must_see(MobKind::Guardian, T::GuardianPrey) && must_see(MobKind::Shulker, T::Players));
    assert!(own_pass(MobKind::Shulker) && own_pass(MobKind::Wither) && !own_pass(MobKind::Guardian));
}

/// The ticks from a guardian (or elder) taking a player target to its
/// beam showing and to its two hits: `GuardianAttackGoal` starts at -10 on
/// the same full update, shows the beam at 0 and fires at 80 (the elder's
/// 60): `indirectMagic` 1 (an elder's 3), then the 6 (8) attack.
fn beam_timing(kind: MobKind) -> (u32, u32, f32, f32) {
    let w = sea();
    let mut e = Entities::new(21);
    let g = spawn(&mut e, kind, DVec3::new(0.5, 2.0, 0.5));
    let c = ctx(vec![player(DVec3::new(10.5, 2.0, 0.5))]);
    let (mut targeted, mut beam) = (None, None);
    for tick in 0..400u32 {
        let events = e.update(0.05, &w, &c);
        if targeted.is_none() && e.mobs[g].hostile_target().is_some() {
            targeted = Some(tick);
            assert!(running(&e.mobs[g], G::Guardian(guardian::ATTACK)), "starts on the same update");
        }
        if beam.is_none() && e.mobs[g].aquatic.as_ref().unwrap().beam.is_some() {
            beam = Some(tick);
        }
        if let Some(&EntityEvent::PlayerBeam { physical, magic, .. }) =
            events.iter().find(|ev| matches!(ev, EntityEvent::PlayerBeam { .. }))
        {
            let t = targeted.unwrap();
            assert_eq!(e.mobs[g].hostile_target(), None, "it drops the target once it fires");
            return (beam.unwrap() - t, tick - t, magic, physical);
        }
    }
    panic!("{kind:?} never fired");
}

#[test]
fn a_guardians_beam_charges_from_its_attack_goal() {
    assert_eq!(beam_timing(MobKind::Guardian), (9, 89, 1.0, 6.0));
    // The elder's 2 more magic now reaches players too.
    assert_eq!(beam_timing(MobKind::ElderGuardian), (9, 69, 3.0, 8.0));
}

/// The target goal's `randomInterval`: without a target a guardian looks
/// on its full updates, one time in five, so it finds a player in sight
/// after about ten ticks; a wall drops the target at once
/// (`GuardianAttackGoal.tick`), which forces its stroll when the attack
/// stops.
#[test]
fn guardians_find_targets_one_full_update_in_five_and_lose_them_behind_walls() {
    let w = sea();
    let c = ctx(vec![player(DVec3::new(10.5, 2.0, 0.5))]);
    let mut total = 0;
    let runs = 300;
    for seed in 0..runs {
        let mut e = Entities::new(seed);
        let g = spawn(&mut e, MobKind::Guardian, DVec3::new(0.5, 2.0, 0.5));
        e.mobs[g].uid = 1000 + seed as u32;
        let mut ticks = 0;
        while e.mobs[g].hostile_target().is_none() {
            e.update(0.05, &w, &c);
            ticks += 1;
            assert!(ticks < 400);
        }
        // Chosen on a full update.
        assert!(selector::full_update(e.mobs[g].goals.ticks - 1, e.mobs[g].uid), "seed {seed}");
        total += ticks;
    }
    let mean = f64::from(total) / f64::from(runs as u32);
    // Geometric over full updates: about 2 × 5 - 1 ticks.
    assert!((mean - 9.0).abs() < 1.5, "mean {mean}");
    // A wall between them: the target goes on the next tick.
    let mut w = sea();
    let mut e = Entities::new(5);
    let g = spawn(&mut e, MobKind::Guardian, DVec3::new(0.5, 2.0, 0.5));
    while e.mobs[g].hostile_target().is_none() {
        e.update(0.05, &w, &c);
    }
    for _ in 0..12 {
        e.update(0.05, &w, &c);
    }
    assert!(e.mobs[g].aquatic.as_ref().unwrap().beam.is_some());
    for y in -3..=8 {
        for z in -8..=8 {
            w.set(IVec3::new(5, y, z), Block::STONE);
        }
    }
    e.update(0.05, &w, &c);
    assert_eq!(e.mobs[g].hostile_target(), None);
    assert!(e.mobs[g].aquatic.as_ref().unwrap().beam.is_none());
    for _ in 0..2 {
        e.update(0.05, &w, &c);
    }
    assert!(!running(&e.mobs[g], G::Guardian(guardian::ATTACK)));
    let a = e.mobs[g].aquatic.as_ref().unwrap();
    assert!(
        a.force_stroll || running(&e.mobs[g], G::Guardian(guardian::STROLL)),
        "the attack's stop forces the stroll"
    );
}

/// `GuardianAttackGoal.tick` hits a mob twice: `indirectMagic` whole with
/// the push, then `doHurtTarget` (v1.0 gap Track 3b). A guardian takes a
/// squid its `GuardianAttackSelector` allows and beams it.
#[test]
fn a_guardian_beam_hits_a_squid_with_magic_then_its_attack() {
    let w = sea();
    let mut e = Entities::new(7);
    let g = spawn(&mut e, MobKind::Guardian, DVec3::new(0.5, 2.0, 0.5));
    let s = spawn(&mut e, MobKind::Squid, DVec3::new(6.5, 2.0, 0.5));
    let squid = e.mobs[s].uid;
    let mut targeted = false;
    let mut hurt = false;
    for _ in 0..400 {
        e.mobs[s].pos = DVec3::new(6.5, 2.0, 0.5);
        e.update(0.05, &w, &ctx(vec![]));
        targeted |= e.mobs[g].hostile_target() == Some(Foe::Mob(squid));
        if e.mobs[s].health < e.mobs[s].kind.max_health() {
            hurt = true;
            break;
        }
    }
    assert!(targeted && hurt, "targeted {targeted}, hurt {hurt}");
    for (kind, magic, physical) in [(MobKind::Guardian, 1.0, 6.0), (MobKind::ElderGuardian, 3.0, 8.0)] {
        let mut m = Mob::new(kind, DVec3::new(0.5, 2.0, 0.5), 0.0);
        m.uid = 1;
        let v =
            View { pos: DVec3::new(6.5, 2.0, 0.5), eye: 0.4, shape: crate::physics::Shape::new(0.4, 0.8), alive: true };
        let mut events = Vec::new();
        m.guardian_fire(Foe::Mob(2), &v, &mut events);
        let hits: Vec<_> = events
            .iter()
            .filter_map(|e| match *e {
                EntityEvent::MobHit { target: 2, damage, knockback, melee, .. } => Some((damage, knockback, melee)),
                _ => None,
            })
            .collect();
        assert_eq!(hits.len(), 2, "{kind:?}: {hits:?}");
        assert_eq!((hits[0].0, hits[0].2), (magic, false), "{kind:?}");
        assert!(hits[0].1.x > 0.0, "pushed away");
        assert_eq!((hits[1].0, hits[1].1, hits[1].2), (physical, DVec3::ZERO, true), "{kind:?}");
    }
}

/// `ElderGuardian.customServerAiStep` after its goals: Mining Fatigue III
/// once a minute at its own phase (R8b) to survival players within 50
/// blocks, through walls; and a 16-block home where it first acts, which
/// `MoveTowardsRestrictionGoal` brings it back to. Java's target goal
/// doesn't read the home: a player beside an elder outside it is a target.
#[test]
fn elders_pulse_fatigue_and_keep_to_their_home() {
    let mut m = Mob::new(MobKind::ElderGuardian, DVec3::ZERO, 0.0);
    let mut c = ctx(vec![player(DVec3::new(40.0, 0.0, 0.0))]);
    c.players.push(Target::new(PlayerId(8), DVec3::Y, false));
    let mut events = Vec::new();
    m.uid = 1000;
    m.tick_count = 199;
    m.guardian_after_goals(&c, &mut events);
    assert!(events.is_empty(), "not this tick");
    m.tick_count = 200;
    m.guardian_after_goals(&c, &mut events);
    let fatigue = |events: &[EntityEvent]| {
        events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    EntityEvent::PlayerEffect {
                        effect: crate::simulation::effects::Effect::MiningFatigue,
                        amplifier: 2,
                        ticks: 6000,
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(fatigue(&events), 1, "the creative player is spared");
    assert_eq!(m.restrict, Some((IVec3::ZERO, 16)));
    // Home and the restriction goal.
    let w = sea();
    let mut e = Entities::new(6);
    let g = spawn(&mut e, MobKind::ElderGuardian, DVec3::new(0.5, 2.0, 0.5));
    e.update(0.05, &w, &ctx(vec![]));
    assert_eq!(e.mobs[g].restrict, Some((IVec3::new(0, 2, 0), 16)));
    e.mobs[g].pos = DVec3::new(25.5, 2.0, 0.5);
    let mut back = false;
    for _ in 0..800 {
        e.update(0.05, &w, &ctx(vec![]));
        back |= e.mobs[g].pos.x < 15.5;
    }
    assert!(back, "stayed at {}", e.mobs[g].pos);
    e.mobs[g].pos = DVec3::new(30.5, 2.0, 0.5);
    let near = ctx(vec![player(DVec3::new(36.5, 2.0, 0.5))]);
    let mut found = false;
    for _ in 0..200 {
        e.mobs[g].pos = DVec3::new(30.5, 2.0, 0.5);
        e.update(0.05, &w, &near);
        found |= e.mobs[g].hostile_target() == Some(Foe::Player(PlayerId::HOST));
    }
    assert!(found, "outside its home it still takes a target");
}

/// `Guardian.hurtServer` forces its stroll (`randomStrollGoal.trigger()`),
/// which then skips its 1 in 40 roll.
#[test]
fn a_hurt_guardian_strolls_at_once() {
    let w = sea();
    let mut e = Entities::new(9);
    let g = spawn(&mut e, MobKind::Guardian, DVec3::new(0.5, 2.0, 0.5));
    e.update(0.05, &w, &ctx(vec![]));
    e.mobs[g].idle = 10.0;
    let mut rng = Rng::new(1);
    e.mobs[g].damage(1.0, None, &mut rng);
    assert!(e.mobs[g].aquatic.as_ref().unwrap().force_stroll);
    for _ in 0..2 {
        e.update(0.05, &w, &ctx(vec![]));
    }
    assert!(running(&e.mobs[g], G::Guardian(guardian::STROLL)));
    assert!(!e.mobs[g].aquatic.as_ref().unwrap().force_stroll);
}

/// `VexCopyOwnerTargetGoal`: a vex takes its evoker's target, a mob here
/// (a villager the evoker's `<AbstractVillager>` goal picked, with no
/// player about), and its charge goal flies at it.
#[test]
fn a_vex_copies_its_owners_target_and_charges() {
    let world = Grid::flat(1);
    let mut e = Entities::new(31);
    let ev = spawn(&mut e, MobKind::Evoker, DVec3::new(0.5, 1.0, 0.5));
    let vi = spawn(&mut e, MobKind::Villager, DVec3::new(5.5, 1.0, 0.5));
    let x = spawn(&mut e, MobKind::Vex, DVec3::new(0.5, 4.0, -3.5));
    let (evoker, villager) = (e.mobs[ev].uid, e.mobs[vi].uid);
    e.mobs[x].illager.as_mut().unwrap().owner = Some(evoker);
    let vex = e.mobs[x].uid;
    let mut copied = false;
    let mut charged = false;
    for _ in 0..300 {
        e.update(0.05, &world, &ctx(vec![]));
        let Some(m) = e.mobs.iter().find(|m| m.uid == vex) else { break };
        if m.hostile_target() == Some(Foe::Mob(villager)) && target_goal(m) == Some(T::VexOwner) {
            copied = true;
        }
        charged |= copied && m.illager.as_ref().unwrap().charging;
        if charged {
            break;
        }
    }
    assert!(copied, "the vex took its owner's target");
    assert!(charged, "and charged at it");
}

/// A vex with a player in sight charges it (`VEX_CHARGE`) and hits it once
/// their boxes touch.
#[test]
fn a_vex_charges_a_player_and_hits() {
    let world = Grid::flat(1);
    let mut e = Entities::new(32);
    spawn(&mut e, MobKind::Vex, DVec3::new(0.5, 3.0, 0.5));
    let c = ctx(vec![player(DVec3::new(6.5, 1.0, 0.5))]);
    let (mut sound, mut hit) = (false, false);
    for _ in 0..600 {
        let events = e.update(0.05, &world, &c);
        sound |= events.iter().any(|ev| {
            matches!(ev, EntityEvent::Sound { sound: MobSound::Illager(crate::entity::illager::Cue::VexCharge), .. })
        });
        hit |= events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { player: PlayerId::HOST, .. }));
        if hit {
            break;
        }
    }
    assert!(sound && hit, "charge sound {sound}, hit {hit}");
}

/// `HurtByTargetGoal(Raider).setAlertOthers()`: a raider's hit is ignored;
/// a player's behind a wall turns the vex and alerts the vexes near it.
#[test]
fn a_hurt_vex_alerts_its_kind_and_ignores_raiders() {
    let mut world = Grid::flat(1);
    for z in -20..=20 {
        for y in 1..12 {
            world.set(IVec3::new(4, y, z), Block::STONE);
        }
    }
    let mut e = Entities::new(33);
    let a = spawn(&mut e, MobKind::Vex, DVec3::new(0.5, 3.0, 0.5));
    let b = spawn(&mut e, MobKind::Vex, DVec3::new(0.5, 3.0, 3.5));
    let p = spawn(&mut e, MobKind::Pillager, DVec3::new(-6.5, 1.0, 0.5));
    let c = ctx(vec![player(DVec3::new(10.5, 1.0, 0.5))]);
    let pillager = e.mobs[p].uid;
    e.mobs[a].set_last_hurt_by(Foe::Mob(pillager));
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert_ne!(e.mobs[a].hostile_target(), Some(Foe::Mob(pillager)), "a raider's hit is ignored");
    e.mobs[a].set_last_hurt_by(Foe::Player(PlayerId::HOST));
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    let you = Some(Foe::Player(PlayerId::HOST));
    assert_eq!(e.mobs[a].hostile_target(), you);
    assert_eq!(e.mobs[b].hostile_target(), you, "the other vex was alerted");
}

/// The vex's owner, bound origin and life are saved; its goals aren't, and
/// pick up on the reloaded vex.
#[test]
fn a_reloaded_vex_keeps_its_owner_and_life_and_runs_its_goals() {
    let world = Grid::flat(1);
    let mut e = Entities::new(34);
    let x = spawn(&mut e, MobKind::Vex, DVec3::new(0.5, 3.0, 0.5));
    {
        let s = e.mobs[x].illager.as_mut().unwrap();
        s.owner = Some(77);
        s.bound = Some(IVec3::new(3, 2, 1));
        s.life = Some(400);
    }
    let mut back = Entities::new(35);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    let v = back.mobs.iter().position(|m| m.kind == MobKind::Vex).unwrap();
    let s = back.mobs[v].illager.as_ref().unwrap();
    assert_eq!((s.owner, s.bound, s.life), (Some(77), Some(IVec3::new(3, 2, 1)), Some(400)));
    back.mobs[v].simulation_active = true;
    let c = ctx(vec![player(DVec3::new(6.5, 1.0, 0.5))]);
    let mut targeted = false;
    for _ in 0..100 {
        back.update(0.05, &world, &c);
        targeted |= back.mobs[v].hostile_target() == Some(Foe::Player(PlayerId::HOST));
    }
    assert!(targeted);
    assert!(back.mobs[v].illager.as_ref().unwrap().life.unwrap() < 400, "its life ran on");
}

/// A shulker hurt by a mob turns on it (`HurtByTargetGoal` targets mobs
/// too), opens and fires a bullet that homes on the mob, and the bullet's
/// mob target survives a save; another shulker's hit is ignored.
#[test]
fn a_shulker_hurt_by_a_mob_shoots_it() {
    let world = Grid::flat(1);
    let mut e = Entities::new(41);
    let s = spawn(&mut e, MobKind::Shulker, DVec3::new(0.5, 1.0, 0.5));
    let o = spawn(&mut e, MobKind::Shulker, DVec3::new(0.5, 1.0, 6.5));
    let z = spawn(&mut e, MobKind::Zombie, DVec3::new(6.5, 1.0, 0.5));
    let (other, zombie) = (e.mobs[o].uid, e.mobs[z].uid);
    e.mobs[s].set_last_hurt_by(Foe::Mob(other));
    for _ in 0..4 {
        e.update(0.05, &world, &ctx(vec![]));
    }
    assert_eq!(e.mobs[s].hostile_target(), None, "another shulker's hit is ignored");
    e.mobs[s].set_last_hurt_by(Foe::Mob(zombie));
    let mut opened = false;
    for _ in 0..80 {
        e.mobs[z].pos = DVec3::new(6.5, 1.0, 0.5);
        e.update(0.05, &world, &ctx(vec![]));
        opened |= e.mobs[s].shulker().unwrap().peek == 100;
        if !e.shulker_bullets.is_empty() {
            break;
        }
    }
    assert_eq!(e.mobs[s].hostile_target(), Some(Foe::Mob(zombie)));
    assert!(opened && running(&e.mobs[s], G::Shulker(crate::entity::shulker::ATTACK_GOAL)));
    // The other shulker (no target of its own) was alerted.
    assert_eq!(e.mobs[o].hostile_target(), Some(Foe::Mob(zombie)));
    let b = e.shulker_bullets.first().expect("a bullet");
    assert_eq!(b.targets(), (None, Some(zombie)));
    let mut props = std::collections::BTreeMap::new();
    e.save_shulker_bullets(&mut props);
    let mut back = Entities::new(42);
    back.load_shulker_bullets(&props);
    assert_eq!(back.shulker_bullets[0].targets(), (None, Some(zombie)));
}

/// `ShulkerPeekGoal`: with no target a shulker now and then opens to 30
/// for one to three seconds and shuts again, with the lid's sounds; its
/// peek is saved.
#[test]
fn an_idle_shulker_peeks_and_its_peek_is_saved() {
    let world = Grid::flat(1);
    let mut e = Entities::new(43);
    let s = spawn(&mut e, MobKind::Shulker, DVec3::new(0.5, 1.0, 0.5));
    let (mut opened, mut shut) = (None, None);
    let mut sounds = 0;
    for tick in 0..2000u32 {
        let events = e.update(0.05, &world, &ctx(vec![]));
        sounds +=
            events.iter().filter(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Shulker(_), .. })).count();
        let peek = e.mobs[s].shulker().unwrap().peek;
        if opened.is_none() && peek == 30 {
            opened = Some(tick);
            assert!(running(&e.mobs[s], G::Shulker(crate::entity::shulker::PEEK_GOAL)));
            let mut back = Entities::new(44);
            back.load_nether_mobs(&e.nether_mobs_to_string());
            let reloaded = back.mobs.iter().find(|m| m.kind == MobKind::Shulker).unwrap();
            assert_eq!(reloaded.shulker().unwrap().peek, 30);
        }
        if opened.is_some() && peek == 0 {
            shut = Some(tick);
            break;
        }
    }
    let (opened, shut) = (opened.expect("it peeked"), shut.expect("and shut"));
    // 10, 20 or 30 full updates.
    assert!((19..=62).contains(&(shut - opened)), "{}", shut - opened);
    assert_eq!(sounds, 2, "the open and the close");
}

/// The wither's selectors run while it charges up: its
/// `NearestAttackableTargetGoal` (no random interval) takes the nearest
/// pig at once, but `WitherDoNothingGoal` holds `MOVE` and `LOOK`, so the
/// ranged goal waits, the main head has no target and no skull flies until
/// the blast; then it attacks. A ghast is never its target
/// (`Mob.canAttack`).
#[test]
fn a_charging_wither_picks_a_target_but_does_nothing_until_the_blast() {
    let world = Grid::flat(0);
    let c = ctx(vec![]);
    let mut e = Entities::new(51);
    e.spawn_wither(DVec3::new(0.5, 6.0, 0.5), 0.0);
    let w = e.mobs.len() - 1;
    e.mobs[w].simulation_active = true;
    e.ensure_mob_ids();
    spawn(&mut e, MobKind::Ghast, DVec3::new(-3.5, 6.0, 0.5));
    let pig = spawn(&mut e, MobKind::Pig, DVec3::new(6.5, 1.0, 0.5));
    let pig = e.mobs[pig].uid;
    let mut events = Vec::new();
    for _ in 0..10 {
        e.wither_tick(0.05, &world, &c, &mut events);
    }
    let m = &e.mobs[w];
    assert_eq!(m.hostile_target(), Some(Foe::Mob(pig)), "the pig, not the nearer ghast");
    assert_eq!(target_goal(m), Some(T::WitherLiving));
    assert!(running(m, G::Wither(crate::entity::wither::DO_NOTHING_GOAL)));
    assert!(!running(m, G::Wither(crate::entity::wither::RANGED_GOAL)));
    assert_eq!(m.wither.as_ref().unwrap().targets[0], None);
    assert!(e.wither_skulls.is_empty());
    // Reloaded mid-charge, it still does nothing.
    let mut back = Entities::new(52);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    let bw = back.mobs.iter().position(|m| m.kind == MobKind::Wither).unwrap();
    back.mobs[bw].simulation_active = true;
    back.wither_tick(0.05, &world, &c, &mut events);
    assert!(running(&back.mobs[bw], G::Wither(crate::entity::wither::DO_NOTHING_GOAL)));
    // The charge runs out: the blast, then the attack.
    e.mobs[w].wither.as_mut().unwrap().invul = 1;
    events.clear();
    e.wither_tick(0.05, &world, &c, &mut events);
    assert!(events.iter().any(|ev| matches!(ev, EntityEvent::WitherBlast { .. })));
    for _ in 0..80 {
        e.wither_tick(0.05, &world, &c, &mut events);
        if let Some(p) = e.mobs.iter_mut().find(|m| m.uid == pig) {
            p.health = 10.0;
        }
    }
    let m = &e.mobs[w];
    assert!(!running(m, G::Wither(crate::entity::wither::DO_NOTHING_GOAL)));
    assert!(running(m, G::Wither(crate::entity::wither::RANGED_GOAL)));
    assert_eq!(m.wither.as_ref().unwrap().targets[0], Some(crate::entity::wither::Foe::Mob(pig)));
    assert!(!e.wither_skulls.is_empty(), "it shot at the pig");
}
