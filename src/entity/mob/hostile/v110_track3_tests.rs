//! v1.10 Track 3 (MOB-02a, MOB-02b, MOB-02d, MOB-04d): mob-on-mob hit
//! effects, scoreboard teams on mobs (`isAlliedTo` and the shulker's
//! defense goal), the iron golem's offered flower, the evoker's draws, the
//! guardian's stroll on a refused hit, the vex's turn and the bee's whole
//! ticks.
use glam::DVec3;

use super::*;
use crate::enchant::Enchants;
use crate::entity::equipment::Slot;
use crate::entity::holder::Uuid;
use crate::entity::{Entities, EntityEvent, PlayerId, Target};
use crate::inventory::Stack;
use crate::item::{Item, Tier, ToolKind};
use crate::physics::test_util::Grid;
use crate::simulation::effects::Effect;
use crate::simulation::lighting::SpawnLight;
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

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    e.mobs[i].simulation_active = true;
    e.mobs[i].equipment.set(Slot::MainHand, None);
    i
}

/// A melee `MobHit` from `attacker` on `target`, resolved as the entity
/// pass resolves them.
fn hit(e: &mut Entities, attacker: usize, target: usize) {
    let (attacker, target) = (e.mobs[attacker].uid, e.mobs[target].uid);
    let mut events = vec![EntityEvent::MobHit { target, attacker, damage: 1.0, knockback: DVec3::ZERO, melee: true }];
    e.resolve_mob_hits(&mut events);
}

fn far(i: f64) -> DVec3 {
    DVec3::new(20.0 * i, 0.0, 20.0)
}

/// MOB-04d: `Frostbite.doHurtTarget` adds Freezing for 60 ticks to a mob it
/// hits, as to a player; a mob immune to freezing takes none.
#[test]
fn a_frostbites_hit_freezes_the_mob_it_hits() {
    let mut e = Entities::new(1);
    let f = spawn(&mut e, MobKind::Frostbite, DVec3::ZERO);
    let villager = spawn(&mut e, MobKind::Villager, far(1.0));
    let golem = spawn(&mut e, MobKind::IronGolem, far(2.0));
    let stray = spawn(&mut e, MobKind::Stray, far(3.0));
    hit(&mut e, f, villager);
    hit(&mut e, f, golem);
    hit(&mut e, f, stray);
    let freezing = |m: &Mob| m.effects.get(Effect::Freezing).map(|a| a.ticks);
    assert_eq!(freezing(&e.mobs[villager]), Some(crate::entity::frostbite::FREEZING_TICKS_ON_MELEE));
    assert_eq!(freezing(&e.mobs[golem]), Some(60));
    assert!(!e.mobs[stray].kind.accepts_potion_effect(Effect::Freezing) || freezing(&e.mobs[stray]).is_some());
    // A hit the hurt cooldown refuses adds nothing.
    let pig = spawn(&mut e, MobKind::Pig, far(4.0));
    e.mobs[pig].damage(4.0, None, &mut Rng::new(3));
    hit(&mut e, f, pig);
    assert!(freezing(&e.mobs[pig]).is_none(), "the refused hit froze nothing");
}

/// MOB-04d: `Husk.doHurtTarget` adds Hunger for 140 ticks times the whole
/// local difficulty, only with an empty main hand.
#[test]
fn a_bare_handed_husks_hit_adds_hunger_to_a_mob() {
    let mut e = Entities::new(2);
    let h = spawn(&mut e, MobKind::Husk, DVec3::ZERO);
    e.mobs[h].local_difficulty = 2.5;
    let a = spawn(&mut e, MobKind::Villager, far(1.0));
    let b = spawn(&mut e, MobKind::Villager, far(2.0));
    hit(&mut e, h, a);
    assert_eq!(e.mobs[a].effects.get(Effect::Hunger).map(|x| x.ticks), Some(280));
    e.mobs[h].equipment.set(Slot::MainHand, Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1)));
    hit(&mut e, h, b);
    assert!(!e.mobs[b].effects.has(Effect::Hunger), "a husk holding a weapon adds none");
}

/// MOB-04d: `EnchantmentHelper.doPostAttackEffects` (Fire Aspect) and
/// `Zombie.doHurtTarget`'s spread of its own fire set the mob hit alight.
#[test]
fn fire_aspect_and_a_burning_zombie_set_the_mob_hit_alight() {
    let mut e = Entities::new(3);
    let z = spawn(&mut e, MobKind::Zombie, DVec3::ZERO);
    let a = spawn(&mut e, MobKind::Villager, far(1.0));
    let b = spawn(&mut e, MobKind::Villager, far(2.0));
    let c = spawn(&mut e, MobKind::Villager, far(3.0));
    let sword = Stack {
        enchants: Enchants::NONE.with(crate::enchant::Enchantment::FireAspect, 2),
        ..Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1)
    };
    e.mobs[z].equipment.set(Slot::MainHand, Some(sword));
    hit(&mut e, z, a);
    assert!(e.mobs[a].burning && e.mobs[a].fire_left == 8.0, "Fire Aspect II: 8 seconds");
    // Bare-handed and burning, at a local difficulty of 4 (chance 1.2).
    e.mobs[z].equipment.set(Slot::MainHand, None);
    e.mobs[z].local_difficulty = 4.0;
    hit(&mut e, z, b);
    assert!(!e.mobs[b].burning, "a zombie that isn't burning spreads nothing");
    e.mobs[z].ignite(5.0);
    hit(&mut e, z, c);
    assert!(e.mobs[c].burning && e.mobs[c].fire_left == 8.0, "2 * (int) 4 seconds");
}

/// MOB-04d: the same spread on a player: a burning bare-handed zombie's
/// hit sends `Ignite`.
#[test]
fn a_burning_zombie_sets_a_player_alight() {
    let mut z = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0);
    z.equipment.set(Slot::MainHand, None);
    z.local_difficulty = 4.0;
    let mut rng = Rng::new(9);
    assert_eq!(z.zombie_fire_spread(&mut rng), None);
    z.ignite(3.0);
    assert_eq!(z.zombie_fire_spread(&mut rng), Some(8.0));
    z.local_difficulty = 0.0;
    assert_eq!(z.zombie_fire_spread(&mut rng), None, "chance 0");
    let mut skeleton = Mob::new(MobKind::Skeleton, DVec3::ZERO, 0.0);
    skeleton.local_difficulty = 4.0;
    skeleton.ignite(3.0);
    assert_eq!(skeleton.zombie_fire_spread(&mut rng), None, "only `Zombie`'s family");
}

fn uuid(e: &mut Entities, i: usize, n: u64) -> Uuid {
    let u = Uuid::random(n, n.wrapping_mul(31));
    e.mobs[i].uuid = u;
    u
}

/// `ShulkerDefenseAttackGoal`: a shulker on a scoreboard team targets the
/// nearest `Enemy` it sees within its follow range, but only 4 blocks along
/// the axis of its attachment; never one on its own team, and not at all
/// when it is on no team.
#[test]
fn a_shulker_on_a_team_defends_against_enemies() {
    let world = Grid::flat(1);
    let run = |team_shulker: bool, team_zombie: bool, zombie_at: DVec3| {
        let mut e = Entities::new(5);
        let s = spawn(&mut e, MobKind::Shulker, DVec3::new(0.5, 1.0, 0.5));
        let z = spawn(&mut e, MobKind::Zombie, zombie_at);
        let (us, uz) = (uuid(&mut e, s, 7), uuid(&mut e, z, 8));
        let mut teams = Vec::new();
        if team_shulker {
            teams.push((us, 0));
        }
        if team_zombie {
            teams.push((uz, 0));
        }
        e.set_mob_teams(1, || teams);
        for _ in 0..60 {
            e.mobs[z].pos = zombie_at;
            e.mobs[z].vel = DVec3::ZERO;
            e.update(0.05, &world, &ctx(vec![]));
            if e.mobs[s].hostile_target().is_some() {
                break;
            }
        }
        (e.mobs[s].hostile_target(), e.mobs[z].uid)
    };
    let near = DVec3::new(6.5, 1.0, 0.5);
    let (target, zombie) = run(true, false, near);
    assert_eq!(target, Some(Foe::Mob(zombie)), "a teamed shulker defends");
    assert_eq!(run(false, false, near).0, None, "no team, no defense");
    assert_eq!(run(true, true, near).0, None, "never a teammate");
    // Attached to the floor (y axis): 4 blocks up, not 6.
    let above = DVec3::new(0.5, 7.0, 6.5);
    assert_eq!(run(true, false, above).0, None, "outside the 4-block slab of its attachment axis");
    // Saved and reloaded: the shulker keeps its UUID, so the scoreboard's
    // team (saved with the world) finds it again.
    let mut e = Entities::new(5);
    let s = spawn(&mut e, MobKind::Shulker, DVec3::new(0.5, 1.0, 0.5));
    let us = uuid(&mut e, s, 7);
    let text = e.nether_mobs_to_string();
    let mut back = Entities::new(6);
    back.load_nether_mobs(&text);
    let s = back.mobs.iter().position(|m| m.kind == MobKind::Shulker).expect("the shulker reloads");
    assert_eq!(back.mobs[s].uuid, us);
    back.set_mob_teams(1, || vec![(us, 0)]);
    let z = spawn(&mut back, MobKind::Zombie, near);
    let zombie = back.mobs[z].uid;
    for _ in 0..60 {
        back.mobs[z].pos = near;
        back.update(0.05, &world, &ctx(vec![]));
        if back.mobs[s].hostile_target().is_some() {
            break;
        }
    }
    assert_eq!(back.mobs[s].team, Some(0));
    assert_eq!(back.mobs[s].hostile_target(), Some(Foe::Mob(zombie)));
}

/// `TargetingConditions`' `isAlliedTo`: a skeleton on a player's team
/// leaves that player be, and one on another team hunts them.
#[test]
fn mobs_leave_their_teammates_be() {
    let world = Grid::flat(1);
    let run = |same_team: bool| {
        let mut e = Entities::new(6);
        let z = spawn(&mut e, MobKind::Skeleton, DVec3::new(0.5, 1.0, 0.5));
        let u = uuid(&mut e, z, 11);
        e.set_mob_teams(1, || vec![(u, 3)]);
        let mut p = Target::new(PlayerId::HOST, DVec3::new(4.5, 1.0, 0.5), true);
        p.team = Some((if same_team { 3 } else { 4 }, false));
        for _ in 0..80 {
            e.update(0.05, &world, &ctx(vec![p.clone()]));
            if e.mobs[z].hostile_target().is_some() {
                break;
            }
        }
        e.mobs[z].hostile_target()
    };
    assert_eq!(run(false), Some(Foe::Player(PlayerId::HOST)));
    assert_eq!(run(true), None);
    // The other target paths (zombies' chase, blazes' and ghasts'
    // `java_target`) share `Mob::allied_to`.
    let mut z = Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0);
    let mut p = Target::new(PlayerId::HOST, DVec3::X, true);
    p.team = Some((3, false));
    assert!(!z.allied_to(&p), "a mob on no team");
    z.team = Some(3);
    assert!(z.allied_to(&p));
    z.team = Some(4);
    assert!(!z.allied_to(&p));
}

/// The scoreboard's entity members reach the mobs by UUID, read again
/// only when the scoreboard changes.
#[test]
fn scoreboard_teams_reach_mobs_by_uuid() {
    let mut board = crate::scoreboard::Scoreboard::default();
    board.add_team("red");
    board.add_team("blue");
    let u = Uuid::random(1, 2);
    let name = u.to_string();
    board.join(&name, "blue");
    board.join("Steve", "red");
    assert_eq!(board.entity_teams(), vec![(u, 1)]);
    let mut e = Entities::new(7);
    e.set_mob_teams(board.revision, || board.entity_teams());
    assert_eq!(e.mob_team(u), Some(1));
    assert_eq!(e.mob_team(Uuid::default()), None, "no UUID, no team");
    // The same revision isn't read again.
    e.set_mob_teams(board.revision, Vec::new);
    assert_eq!(e.mob_team(u), Some(1));
    board.leave(&name);
    e.set_mob_teams(board.revision, || board.entity_teams());
    assert_eq!(e.mob_team(u), None);
}

/// `IronGolemModel` and `IronGolemFlowerLayer`: while it offers a flower
/// the right arm is held out and a poppy block is drawn in its hand; a LAN
/// guest's copy takes the host's tick.
#[test]
fn an_offering_golem_holds_out_a_poppy() {
    use crate::entity::model::{EntityMesh, build};
    let mesh = |m: &Mob| {
        let mut out = EntityMesh::flat();
        build(std::slice::from_ref(m), DVec3::new(0.0, 64.0, 0.0), glam::Vec3::X, 100.0, 1.0, &mut out);
        out
    };
    let mut golem = Mob::new(MobKind::IronGolem, DVec3::new(6.0, 64.0, 0.0), 0.0);
    assert!(mesh(&golem).held_items().is_empty());
    golem.set_offer_flower_tick(400);
    assert_eq!(golem.offer_flower_tick(), 400);
    let out = mesh(&golem);
    let held = out.held_items();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].block, Some(crate::world::block::Block::POPPY));
    // The block's centre sits in front of the golem's chest, at hand height.
    let centre = held[0].transform.transform_point3(glam::Vec3::splat(0.5));
    let rel = centre - glam::Vec3::new(6.0, 0.0, 0.0);
    assert!((0.6..2.0).contains(&rel.y), "hand height: {rel:?}");
    assert!(rel.x.hypot(rel.z) < 1.6, "within reach of its body: {rel:?}");
    // The guest's copy.
    let mut copy = Mob::new(MobKind::IronGolem, DVec3::ZERO, 0.0);
    copy.set_offer_flower_tick(golem.offer_flower_tick());
    assert_eq!(copy.offer_flower_tick(), 400);
    copy.set_offer_flower_tick(0);
    assert_eq!(copy.offer_flower_tick(), 0);
    let mut cow = Mob::new(MobKind::Cow, DVec3::ZERO, 0.0);
    cow.set_offer_flower_tick(5);
    assert_eq!(cow.offer_flower_tick(), 0, "only golems offer flowers");
}

/// The evoker's `EvokerSummonSpellGoal.canUse` draws its own `nextInt(8) +
/// 1` against the vexes near it.
#[test]
fn the_evokers_summon_draws_inside_can_use() {
    let mut e = Entities::new(8);
    let ev = spawn(&mut e, MobKind::Evoker, DVec3::ZERO);
    let p = Target::new(PlayerId::HOST, DVec3::new(4.0, 0.0, 0.0), true);
    let c = ctx(vec![p]);
    let m = &mut e.mobs[ev];
    m.set_hostile_target(Some(Foe::Player(PlayerId::HOST)));
    let k = crate::entity::illager::spell_goals(MobKind::Evoker)
        .iter()
        .position(|g| *g == crate::entity::illager::SUMMON)
        .unwrap() as u8;
    m.illager.as_mut().unwrap().vexes_seen = 8;
    let mut rng = Rng::new(4);
    assert!((0..50).all(|_| !m.spell_can_use(k, &c, &mut rng)), "eight vexes are enough");
    m.illager.as_mut().unwrap().vexes_seen = 0;
    assert!(m.spell_can_use(k, &c, &mut rng), "no vexes: any roll");
}

/// `Guardian.hurtServer` triggers its stroll before `LivingEntity.hurtServer`
/// refuses a hit inside the hurt cooldown.
#[test]
fn a_refused_hit_still_sends_a_guardian_strolling() {
    let mut g = Mob::new(MobKind::Guardian, DVec3::ZERO, 0.0);
    let mut rng = Rng::new(5);
    g.damage(4.0, None, &mut rng);
    assert!(g.health < g.max_health());
    g.aquatic.as_mut().unwrap().force_stroll = false;
    assert!(g.refuses_hit(1.0));
    g.damage(1.0, None, &mut rng);
    assert!(g.aquatic.as_ref().unwrap().force_stroll, "triggered though refused");
}

/// `VexMoveControl.tick` turns after this tick's acceleration: a still vex
/// with no target turns toward where it is about to fly.
#[test]
fn a_still_vex_turns_toward_its_wanted_spot() {
    let mut e = Entities::new(9);
    let v = spawn(&mut e, MobKind::Vex, DVec3::ZERO);
    let m = &mut e.mobs[v];
    m.vel = DVec3::ZERO;
    m.yaw = 0.0;
    m.illager.as_mut().unwrap().wanted = Some((DVec3::new(0.0, 0.0, 5.0), 1.0));
    m.vex_move_control(&ctx(vec![]));
    assert!((m.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6, "toward +z: {}", m.yaw);
    // Arrived (within its box's size): no turn.
    m.yaw = 0.0;
    m.illager.as_mut().unwrap().wanted = Some((DVec3::new(0.0, 0.0, 0.3), 1.0));
    m.vex_move_control(&ctx(vec![]));
    assert_eq!(m.yaw, 0.0);
}

/// MOB-02b: the bee's `travel` runs whole Java ticks whatever the frame
/// time: twenty ticks of 60 Hz frames end where twenty 20 Hz ticks do.
#[test]
fn a_bee_travels_in_whole_ticks() {
    let world = Grid::flat(-10);
    let start = DVec3::new(0.5, 5.0, 0.5);
    let fly = |dt: f64, frames: usize| {
        let mut b = Mob::new(MobKind::Bee, start, 0.0);
        b.on_ground = false;
        for _ in 0..frames {
            crate::entity::bee::travel(&mut b, dt, &world, Some(DVec3::new(1.0, 0.2, 0.5)), 1.0);
        }
        (b.pos, b.vel)
    };
    let (a, av) = fly(0.05, 20);
    let (b, bv) = fly(1.0 / 60.0, 60);
    assert!(a.distance(start) > 0.5, "it flew: {a:?}");
    assert!(a.distance(b) < 1e-9 && av.distance(bv) < 1e-9, "{a:?} {b:?}");
    // Two frames of a 60 Hz clock don't make a tick.
    let (c, _) = fly(1.0 / 60.0, 2);
    assert_eq!(c, start);
}
