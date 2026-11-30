//! v1.0 second gap round R11d: the bee's goal and target tables.
use super::*;
use crate::entity::{Target, mob::goals::Foe};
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

fn bee(e: &mut Entities, pos: DVec3) -> usize {
    e.spawn(MobKind::Bee, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    i
}

/// The table is `Bee.registerGoals`, in order, with Java's flags.
#[test]
fn the_table_is_javas_register_goals() {
    let t = super::super::registered::table(MobKind::Bee).unwrap();
    let pri: Vec<u8> = t.iter().map(|g| g.spec.priority).collect();
    assert_eq!(pri, [0, 1, 2, 3, 3, 3, 4, 5, 5, 5, 6, 7, 8, 9]);
    assert_eq!(t[0].spec.flags, MOVE | LOOK);
    assert!(t[0].spec.every_tick && t[6].spec.every_tick && t[13].spec.every_tick);
    let own: Vec<S> = t.iter().map(|g| g.slot).collect();
    assert_eq!(
        own,
        [
            S::Own(ATTACK),
            S::Own(ENTER),
            S::Table(0),
            S::Table(1),
            S::Own(VALIDATE_HIVE),
            S::Own(VALIDATE_FLOWER),
            S::Own(POLLINATE),
            S::Table(2),
            S::Own(LOCATE_HIVE),
            S::Own(GO_TO_HIVE),
            S::Own(GO_TO_FLOWER),
            S::Own(GROW),
            S::Own(WANDER),
            S::Float,
        ]
    );
    assert_eq!([t[6].spec.flags, t[9].spec.flags, t[10].spec.flags, t[12].spec.flags], [MOVE; 4]);
    assert_eq!([t[1].spec.flags, t[4].spec.flags, t[7].spec.flags, t[11].spec.flags], [0; 4]);
    assert_eq!(TARGET_SPECS.map(|s| (s.priority, s.flags)), [(1, TARGET), (2, TARGET), (3, 0)]);
}

/// `BeeHurtByOtherGoal`: the attacker becomes the target, the anger
/// follows (20 to 39 seconds), and the other bees around without a target
/// take it too when the hurt bee can see it; a bee out of the box doesn't.
#[test]
fn a_hurt_bee_and_the_bees_around_turn_on_the_attacker() {
    let world = Grid::flat(0);
    let mut e = Entities::new(5);
    let a = bee(&mut e, DVec3::new(0.5, 2.0, 0.5));
    let b = bee(&mut e, DVec3::new(6.5, 2.0, 0.5));
    let far = bee(&mut e, DVec3::new(40.5, 2.0, 0.5));
    let player = Target::new(PlayerId::HOST, DVec3::new(3.5, 0.0, 3.5), true);
    let c = ctx(vec![player]);
    e.mobs[a].set_last_hurt_by(Foe::Player(PlayerId::HOST));
    for _ in 0..3 {
        e.update(0.05, &world, &c);
    }
    let foe = Some(Foe::Player(PlayerId::HOST));
    assert_eq!(e.mobs[a].bee_target(), foe);
    assert_eq!(e.mobs[b].bee_target(), foe, "alerted");
    assert_eq!(e.mobs[far].bee_target(), None, "outside the follow range's box");
    for i in [a, b] {
        let s = e.mobs[i].bee.unwrap();
        assert!((390..=780).contains(&s.anger), "{}", s.anger);
        assert_eq!(s.target, Some(PlayerId::HOST.0));
    }
    assert_eq!(e.mobs[far].bee.unwrap().anger, 0);
}

/// `BeeAttackGoal` stings within reach; a sting that hurt leaves the bee
/// stung and calm, and its `BaseBeeGoal`s may run again.
#[test]
fn an_angry_bee_stings_once_and_calms_down() {
    let world = Grid::flat(0);
    let mut e = Entities::new(6);
    let a = bee(&mut e, DVec3::new(0.5, 1.2, 0.5));
    let player = Target::new(PlayerId::HOST, DVec3::new(1.0, 0.0, 0.5), true);
    let c = ctx(vec![player]);
    e.mobs[a].set_bee_target(Some(Foe::Player(PlayerId::HOST)));
    let mut stung = None;
    for _ in 0..60 {
        for ev in e.update(0.05, &world, &c) {
            if let EntityEvent::BeeSting { uid, player, poison } = ev {
                stung = Some((uid, player, poison));
            }
        }
        if stung.is_some() {
            break;
        }
    }
    let (uid, player, poison) = stung.expect("a sting within reach");
    assert_eq!((uid, player, poison), (e.mobs[a].uid, PlayerId::HOST, 200), "Normal: 10 seconds of Poison");
    e.confirm_bee_sting(uid, true);
    let s = e.mobs[a].bee.unwrap();
    assert!(s.stung && s.anger == 0 && s.target.is_none());
    assert_eq!(e.mobs[a].bee_target(), None);
    assert!(
        e.pending_sounds.iter().any(|ev| matches!(
            ev,
            EntityEvent::Sound { sound: MobSound::Event(crate::event_cues::Cue::BeeSting), .. }
        ))
    );
}

/// A bee stung by... a zombie: a mob attacker is a target too; the sting
/// hurts it with Poison and the bee has stung.
#[test]
fn bees_fight_back_against_mobs() {
    let world = Grid::flat(0);
    let mut e = Entities::new(7);
    let a = bee(&mut e, DVec3::new(0.5, 1.0, 0.5));
    e.spawn(MobKind::Zombie, DVec3::new(1.2, 0.0, 0.5));
    e.ensure_mob_ids();
    let z = e.mobs.len() - 1;
    let zuid = e.mobs[z].uid;
    e.mobs[z].persistent = true;
    // A player 60 blocks off keeps the mobs simulated, out of the zombie's
    // reach; at night the zombie doesn't burn.
    let mut c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(60.5, 0.0, 0.5), true)]);
    c.daylight = 0.0;
    c.spawn_light = SpawnLight::NIGHT;
    e.mobs[a].set_last_hurt_by(Foe::Mob(zuid));
    let mut hit = false;
    let mut trace = Vec::new();
    // The zombie strolls off; the bee (1.4) catches it.
    for tick in 0..400 {
        let buzz = e.mobs[a].uid;
        let hits = e
            .update(0.05, &world, &c)
            .iter()
            .filter(|ev| matches!(ev, EntityEvent::MobHit { attacker, .. } if *attacker == buzz))
            .count();
        let m = &e.mobs[a];
        let zpos = e.mobs.iter().find(|m| m.uid == zuid).map(|z| (z.pos, z.health, z.damage_cooldown, z.last_hurt));
        let g = m.bee_goals().map(|g| (g.next_attack, g.view.map(|v| v.pos)));
        trace.push(format!(
            "{tick}: target {:?} stung {} anger {} attack {} pos {:.2?} zombie {:.2?} hits {hits} goals {:.2?}",
            m.bee_target(),
            m.bee.unwrap().stung,
            m.bee.unwrap().anger,
            m.goals.sel.running(0),
            m.pos,
            zpos,
            g
        ));
        if m.bee.unwrap().stung {
            hit = true;
            break;
        }
        if m.bee_target() == Some(Foe::Mob(zuid)) {
            assert_eq!(m.bee.unwrap().angry_mob, Some(zuid));
        }
    }
    assert!(hit, "the bee stung the zombie:\n{}", trace.join("\n"));
    let z = e.mobs.iter().find(|m| m.uid == zuid).unwrap();
    assert!(
        z.effects.has(crate::simulation::effects::Effect::Poison)
            || !z.kind.accepts_potion_effect(crate::simulation::effects::Effect::Poison)
    );
    assert_eq!(e.mobs[a].bee.unwrap().anger, 0);
}

/// `BeeLocateHiveGoal`: a bee that wants its hive takes the nearest one
/// with room within 20 blocks, skipping a blacklisted one.
#[test]
fn a_bee_wanting_home_finds_the_nearest_hive_with_room() {
    struct Hives(Grid, Vec<IVec3>);
    impl crate::physics::BlockSource for Hives {
        fn block(&self, p: IVec3) -> Option<crate::world::block::Block> {
            if self.1.contains(&p) {
                return Some(crate::world::bees::HIVE);
            }
            self.0.block(p)
        }
    }
    impl MobWorld for Hives {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, x: i32, z: i32) -> Option<i32> {
            self.0.surface(x, z)
        }
        fn exposed(&self, p: IVec3) -> bool {
            self.0.exposed(p)
        }
        fn bee_hives(&self, _center: IVec3, visit: &mut dyn FnMut(IVec3, bool)) {
            for &p in &self.1 {
                visit(p, false);
            }
        }
    }
    let near = IVec3::new(4, 3, 0);
    let farther = IVec3::new(9, 3, 0);
    let world = Hives(Grid::flat(0), vec![farther, near, IVec3::new(30, 3, 0)]);
    let mut e = Entities::new(8);
    let a = bee(&mut e, DVec3::new(0.5, 3.0, 0.5));
    e.mobs[a].bee.as_mut().unwrap().nectar = true;
    let c = ctx(vec![]);
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[a].bee.unwrap().hive, Some(near.to_array()));
    // Blacklisted: the next nearest.
    let m = &mut e.mobs[a];
    m.bee.as_mut().unwrap().hive = None;
    m.bee.as_mut().unwrap().search = 0;
    m.bee_goals_mut().blacklist = vec![near];
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[a].bee.unwrap().hive, Some(farther.to_array()));
}

/// Under `universal_anger` a player's hit makes the bee and the bees
/// around angry at every player (`ResetUniversalAngerTargetGoal`); then
/// `BeeBecomeAngryTargetGoal` picks the nearest one it sees.
#[test]
fn universal_anger_angers_the_bees_at_every_player() {
    let world = Grid::flat(0);
    let mut e = Entities::new(9);
    e.neutral_universal_anger = true;
    let a = bee(&mut e, DVec3::new(0.5, 2.0, 0.5));
    let b = bee(&mut e, DVec3::new(5.5, 2.0, 0.5));
    let player = Target::new(PlayerId::HOST, DVec3::new(2.5, 0.0, 2.5), true);
    let c = ctx(vec![player]);
    e.mobs[a].set_last_hurt_by(Foe::Player(PlayerId::HOST));
    e.update(0.05, &world, &c);
    e.update(0.05, &world, &c);
    for i in [a, b] {
        assert!(e.mobs[i].bee.unwrap().anger > 0, "bee {i} angry");
    }
    let mut found = false;
    for _ in 0..200 {
        e.update(0.05, &world, &c);
        if e.mobs[b].bee_target() == Some(Foe::Player(PlayerId::HOST)) {
            found = true;
            break;
        }
    }
    assert!(found, "the nearest visible player becomes the target");
}

/// A saved angry bee keeps its mob grudge (`angry_at`) and takes its target
/// back when loaded (`readPersistentAngerSaveData`).
#[test]
fn an_angry_bees_grudge_survives_a_save() {
    let mut m = Mob::new(MobKind::Bee, DVec3::ZERO, 0.0);
    let s = m.bee.as_mut().unwrap();
    s.anger = 300;
    s.angry_mob = Some(77);
    s.flower_cooldown = 0;
    let saved = crate::entity::nether::save_mob(&m);
    let mut loaded = crate::entity::nether::load_mob(&saved).unwrap();
    assert_eq!(loaded.bee.unwrap().angry_mob, Some(77));
    assert_eq!(loaded.bee_goals_mut().target, Some(Foe::Mob(77)));
    // The constructor's flower cooldown: 20 to 60 ticks.
    assert!((20..=60).contains(&loaded.bee.unwrap().flower_cooldown));
    // An older save (no index 15) loads with no mob grudge.
    let mut old = saved.clone();
    old["bee"].as_array_mut().unwrap().truncate(15);
    assert_eq!(crate::entity::nether::load_mob(&old).unwrap().bee.unwrap().angry_mob, None);
}

/// `Bee.attractsBees`: a sunflower only by its upper half; the other tall
/// flowers by both; nothing waterlogged.
#[test]
fn flowers_attract_as_java_says() {
    use crate::world::overworld_blocks::double_of;
    let ids: Vec<crate::world::block::Block> =
        (2041..=2052).map(crate::world::block::Block).filter(|b| double_of(*b).is_some()).collect();
    let mut sunflower = 0;
    for b in ids {
        let (lower, upper) = double_of(b).unwrap();
        if lower.name() == "sunflower" {
            sunflower += 1;
            assert_eq!(bee::attracts(b), upper);
        } else if bee::flower(lower) {
            assert!(bee::attracts(b), "{}", b.name());
        }
    }
    assert_eq!(sunflower, 2);
    assert!(bee::attracts(crate::world::block::Block::DANDELION));
}

/// `Bee.doHurtTarget` on a mob through the entity pass's hits: the bee has
/// stung, isn't angry, and the victim is poisoned.
#[test]
fn a_sting_on_a_mob_leaves_the_bee_stung() {
    let mut e = Entities::new(8);
    let a = bee(&mut e, DVec3::new(0.5, 1.0, 0.5));
    e.spawn(MobKind::Pig, DVec3::new(1.2, 0.0, 0.5));
    e.ensure_mob_ids();
    let pig = e.mobs.last().unwrap().uid;
    e.mobs[a].bee.as_mut().unwrap().anger = 300;
    e.mobs[a].bee.as_mut().unwrap().angry_mob = Some(pig);
    let attacker = e.mobs[a].uid;
    let mut events =
        vec![EntityEvent::MobHit { target: pig, attacker, damage: 2.0, knockback: DVec3::X, melee: true }];
    e.resolve_mob_hits(&mut events);
    let s = e.mobs[a].bee.unwrap();
    assert!(s.stung && s.anger == 0 && s.angry_mob.is_none(), "{s:?}");
    let p = e.mobs.iter().find(|m| m.uid == pig).unwrap();
    assert!(p.effects.has(crate::simulation::effects::Effect::Poison));
}
