//! v1.2 Track 2 (MOB-02d, PRO-07): the remaining `GoalSelector` kinds on
//! the shared selector, and the breeze's idle stroll.
use super::*;
use crate::event_cues::Cue;
use glam::DVec3;

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players,
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    }
}

fn slides(events: &[EntityEvent]) -> usize {
    events.iter().filter(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Event(Cue::BreezeSlide), .. })).count()
}

/// PRO-07: `BreezeAi.initIdleActivity`: with no target the breeze's
/// `RunOne` picks `DoNothing(20, 100)` or `RandomStroll.stroll(0.6)`, and
/// `SlideToTargetSink(20, 40)` slides it to the walk target with
/// `BREEZE_SLIDE`; an idle slide doesn't arm `BREEZE_SHOOT`.
#[test]
fn an_idle_breeze_strolls_by_sliding() {
    let w = crate::physics::test_util::Grid::flat(0);
    let c = ctx(Vec::new());
    let mut e = Entities::new(5);
    e.spawn(MobKind::Breeze, DVec3::new(0.5, 0.0, 0.5));
    let start = e.mobs[0].pos;
    let mut slide_sounds = 0;
    let mut farthest: f64 = 0.0;
    for _ in 0..1200 {
        let ev = e.update(0.05, &w, &c);
        slide_sounds += slides(&ev) + slides(&std::mem::take(&mut e.pending_sounds));
        farthest = farthest.max(e.mobs[0].pos.with_y(0.0).distance(start.with_y(0.0)));
        assert_eq!(e.mobs[0].breeze.as_ref().unwrap().shoot, 0, "an idle slide arms no shot");
    }
    assert!(slide_sounds >= 3, "{slide_sounds} slides in a minute");
    assert!(farthest > 1.5, "the breeze strolled {farthest} blocks");
}

/// MOB-02d: `IronGolem.registerGoals` in registration order with Java's
/// priorities and flags, and its five target goals.
#[test]
fn iron_golem_goal_and_target_tables_match_java() {
    use crate::entity::mob::selector::{LOOK, MOVE, TARGET};
    let (goals, specs, targets, tspecs) = crate::entity::mob::hostile::tables(MobKind::IronGolem).expect("a table");
    assert_eq!(goals.len(), 7);
    let got: Vec<(u8, u8, bool)> = specs.iter().map(|s| (s.priority, s.flags, s.every_tick)).collect();
    assert_eq!(
        got,
        vec![
            (1, MOVE | LOOK, true),
            (2, MOVE, false),
            (2, MOVE, false),
            (4, MOVE, false),
            (5, MOVE | LOOK, false),
            (7, LOOK, false),
            (8, MOVE | LOOK, true),
        ]
    );
    assert_eq!(targets.len(), 5);
    assert_eq!(tspecs.iter().map(|s| (s.priority, s.flags)).collect::<Vec<_>>(), {
        [1, 2, 3, 3, 4].iter().map(|&p| (p, TARGET)).collect::<Vec<_>>()
    });
}

fn golem_scene() -> (Entities, crate::physics::test_util::Grid) {
    let mut e = Entities::new(9);
    e.spawn(MobKind::IronGolem, DVec3::new(0.5, 1.0, 0.5));
    e.ensure_mob_ids();
    (e, crate::physics::test_util::Grid::flat(0))
}

fn player_hits(events: &[EntityEvent]) -> usize {
    events.iter().filter(|ev| matches!(ev, EntityEvent::PlayerHit { .. })).count()
}

/// `HurtByTargetGoal` and `NeutralMob`'s anger: a player's hit makes the
/// golem's persistent target that player for 20 to 39 seconds, its melee
/// goal hits back for 7.5 to 21.5 with `IRON_GOLEM_ATTACK`, and the anger
/// is saved and reloaded (with its target).
#[test]
fn a_hit_iron_golem_holds_a_grudge_hits_back_and_saves_it() {
    let (mut e, w) = golem_scene();
    let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(2.0, 1.0, 0.5), true)]);
    e.attack(0, DVec3::X, 1.0);
    let mut hits = 0;
    let mut sounds = 0;
    for _ in 0..60 {
        let ev = e.update(0.05, &w, &c);
        hits += player_hits(&ev);
        sounds += ev
            .iter()
            .filter(|x| matches!(x, EntityEvent::Sound { sound: MobSound::Event(Cue::IronGolemAttack), .. }))
            .count();
    }
    assert!(hits > 0, "the golem hit back");
    assert_eq!(hits, sounds, "each swing with its sound");
    let m = &e.mobs[0];
    assert_eq!(m.anger_target(), Some(PlayerId::HOST));
    assert!((17.0..=39.0).contains(&m.provoked), "anger left {}", m.provoked);
    let mut loaded = Entities::new(9);
    loaded.load_villagers(&e.villagers_to_string());
    let g = loaded.mobs.iter().find(|m| m.kind == MobKind::IronGolem).expect("golem reloaded");
    assert_eq!(g.anger_target(), Some(PlayerId::HOST), "the grudge is saved");
    assert!((g.provoked - e.mobs[0].provoked).abs() < 1e-3);
    assert_eq!(g.hostile_target(), Some(crate::entity::mob::goals::Foe::Player(PlayerId::HOST)));
}

/// `IronGolem.canAttack`: a golem a player built never targets a player,
/// even one that hit it; and the anger runs out.
#[test]
fn a_built_iron_golem_never_turns_on_players() {
    let (mut e, w) = golem_scene();
    e.mobs[0].built = true;
    let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(2.0, 1.0, 0.5), true)]);
    e.attack(0, DVec3::X, 1.0);
    for _ in 0..80 {
        assert_eq!(player_hits(&e.update(0.05, &w, &c)), 0);
    }
    assert_eq!(e.mobs[0].hostile_target(), None);
}

/// v1.2 integration (review S1): an older save could hold a built golem's
/// retaliation at a player; it loads without that grudge or target.
#[test]
fn a_built_golems_saved_player_anger_is_dropped_on_load() {
    let (e, _) = golem_scene();
    let mut saved: serde_json::Value = serde_json::from_str(&e.villagers_to_string()).unwrap();
    let golem = saved["mobs"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|v| v["kind"] == MobKind::IronGolem.name()))
        .expect("golem record");
    golem["built"] = true.into();
    golem["anger_player"] = u64::from(PlayerId::HOST.0).into();
    golem["anger"] = 5.0.into();
    let mut loaded = Entities::new(9);
    loaded.load_villagers(&saved.to_string());
    let g = loaded.mobs.iter().find(|m| m.kind == MobKind::IronGolem).expect("golem reloaded");
    assert!(g.built);
    assert_eq!(g.anger_target(), None);
    assert_eq!(g.hostile_target(), None);
}

/// `NearestAttackableTargetGoal<Mob>(5, false, false, Enemy && !Creeper)`:
/// the golem goes for a zombie it sees, never a creeper; `MeleeAttackGoal`
/// lands the hit.
#[test]
fn iron_golems_target_enemies_but_not_creepers() {
    for (foe, hunted) in [(MobKind::Zombie, true), (MobKind::Creeper, false)] {
        let (mut e, w) = golem_scene();
        e.spawn(foe, DVec3::new(6.5, 1.0, 0.5));
        e.ensure_mob_ids();
        let c = ctx(Vec::new());
        let foe_uid = e.mobs[1].uid;
        let mut targeted = false;
        let mut hurt = false;
        for _ in 0..120 {
            let Some(f) = e.mobs.iter_mut().find(|m| m.uid == foe_uid) else {
                // Killed and removed.
                hurt = true;
                break;
            };
            f.pos = DVec3::new(6.5, 1.0, 0.5);
            f.vel = DVec3::ZERO;
            e.update(0.05, &w, &c);
            targeted |= e.mobs[0].hostile_target() == Some(crate::entity::mob::goals::Foe::Mob(foe_uid));
            hurt |= e.mobs.iter().any(|m| m.uid == foe_uid && m.health < foe.max_health());
        }
        assert_eq!(targeted, hunted, "{foe:?}");
        assert_eq!(hurt, hunted, "{foe:?} hit");
    }
}

/// `DefendVillageTargetGoal`: a player a villager in the golem's box rates
/// at -100 or worse becomes its target; a neutral player doesn't.
#[test]
fn iron_golems_defend_villagers_from_hated_players() {
    for hated in [false, true] {
        let (mut e, w) = golem_scene();
        e.spawn(MobKind::Villager, DVec3::new(6.5, 1.0, 0.5));
        e.ensure_mob_ids();
        if hated {
            // Major negative gossip weighs 5: 25 * 5 = -125.
            e.mobs[1].villager.as_mut().unwrap().gossip.add(PlayerId::HOST, 0, 25);
        }
        let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(3.0, 1.0, 4.5), true)]);
        let mut hits = 0;
        for _ in 0..60 {
            hits += player_hits(&e.update(0.05, &w, &c));
        }
        assert_eq!(hits > 0, hated, "hated: {hated}");
    }
}

/// `OfferFlowerGoal`: it holds the poppy for 400 ticks
/// (`adjustedTickDelay(400)` updates) looking at a villager or copper golem
/// it sees within 6 blocks, and a copper golem with an empty antenna whose
/// box meets the golem's grown by (6, 2, 6) gets the poppy when it ends.
#[test]
fn an_iron_golem_offers_a_poppy_and_a_copper_golem_keeps_it() {
    let (mut e, mut w) = golem_scene();
    // A pen keeps the golem near; its village stroll (priority 4) may still
    // cut an offer short, as in Java, so the run waits for a whole one.
    for x in -3..=6 {
        for z in -3..=4 {
            if x == -3 || x == 6 || z == -3 || z == 4 {
                for y in 1..=4 {
                    w.set(glam::IVec3::new(x, y, z), crate::world::block::Block::STONE);
                }
            }
        }
    }
    e.spawn(MobKind::CopperGolem, DVec3::new(3.5, 1.0, 0.5));
    e.ensure_mob_ids();
    let c = ctx(Vec::new());
    let poppy = crate::item::Item::from(crate::world::block::Block::POPPY);
    let (mut held, mut offers, mut last) = (0, 0, 0);
    for _ in 0..400_000 {
        e.mobs[1].pos = DVec3::new(3.5, 1.0, 0.5);
        e.update(0.05, &w, &c);
        if e.mobs[0].offering_flower() {
            if held == 0 {
                offers += 1;
            }
            held += 1;
        } else if held > 0 {
            last = held;
            held = 0;
        }
        if e.mobs[1].copper_golem.as_ref().and_then(|s| s.antenna).is_some() {
            break;
        }
    }
    assert!(offers > 0, "the golem offered a flower");
    let antenna = e.mobs[1].copper_golem.as_ref().and_then(|s| s.antenna).map(|s| s.item);
    assert_eq!(antenna, Some(poppy), "after {offers} offers");
    assert!((395..=402).contains(&last), "the gift came after {last} ticks of holding it");
}
