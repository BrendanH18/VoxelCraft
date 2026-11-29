use glam::DVec3;

use super::*;
use crate::entity::fox::Attacker;
use crate::entity::mob::registered::Slot;
use crate::entity::{Ctx, Entities, EntityEvent, MobKind, PlayerId, Target};
use crate::physics::test_util::Grid;
use crate::world::terrain::Dimension;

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

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    e.mobs.len() - 1
}

fn tame(e: &mut Entities, i: usize, owner: u32) {
    e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId(owner));
    e.mobs[i].health = 40.0;
}

fn by_uid(e: &Entities, uid: u32) -> usize {
    e.mobs.iter().position(|m| m.uid == uid).unwrap()
}

/// `NonTameRandomTargetGoal<Animal>(PREY_SELECTOR)`: a wild wolf takes a
/// sheep in sight within 16 blocks, gets angry at it (`updatePersistentAnger`),
/// and kills it; a tame wolf doesn't hunt.
#[test]
fn wild_wolves_hunt_sheep_and_tame_ones_dont() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(-20.5, 0.0, 0.5), true)]);
    let mut e = Entities::new(3);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    let sheep = spawn(&mut e, MobKind::Sheep, DVec3::new(6.5, 0.0, 0.5));
    let sheep_uid = e.mobs[sheep].uid;
    let wolf_uid = e.mobs[wolf].uid;
    let mut targeted = false;
    for _ in 0..400 {
        e.update(0.05, &w, &c);
        let wi = by_uid(&e, wolf_uid);
        if e.mobs[wi].wolf_target() == Some(Foe::Mob(sheep_uid)) {
            targeted = true;
            assert_eq!(e.mobs[wi].wolf_angry_mob(), Some(sheep_uid));
            assert!(e.mobs[wi].provoked >= 20.0 - 0.06, "the anger restarts while the target lasts");
        }
        if !e.mobs.iter().any(|m| m.uid == sheep_uid && m.alive()) {
            break;
        }
    }
    assert!(targeted);
    assert!(!e.mobs.iter().any(|m| m.uid == sheep_uid && m.alive()), "the wolf kills the sheep");
    // The dead target ends the anger.
    for _ in 0..4 {
        e.update(0.05, &w, &c);
    }
    let wi = by_uid(&e, wolf_uid);
    assert_eq!(e.mobs[wi].wolf_target(), None);
    assert_eq!(e.mobs[wi].wolf_angry_mob(), None);

    let mut e = Entities::new(3);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, wolf, 1);
    spawn(&mut e, MobKind::Sheep, DVec3::new(6.5, 0.0, 0.5));
    for _ in 0..200 {
        e.update(0.05, &w, &c);
        assert_eq!(e.mobs[0].wolf_target(), None);
    }
}

/// `NearestAttackableTargetGoal<AbstractSkeleton>`: tame wolves take
/// skeletons too.
#[test]
fn tame_wolves_still_take_skeletons() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(-3.5, 0.0, 0.5), true)]);
    let mut e = Entities::new(5);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, wolf, 1);
    let sk = spawn(&mut e, MobKind::Skeleton, DVec3::new(8.5, 0.0, 0.5));
    let sk_uid = e.mobs[sk].uid;
    let mut seen = false;
    for _ in 0..80 {
        e.update(0.05, &w, &c);
        seen |= e.mobs[0].wolf_target() == Some(Foe::Mob(sk_uid));
    }
    assert!(seen);
}

/// `LeapAtTargetGoal(0.4)` (4) takes `MOVE` and `JUMP` from the melee goal
/// when the target is 2 to 4 blocks off: 0.4 a tick up, until it lands.
#[test]
fn wolves_leap_at_a_target_two_to_four_blocks_off() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(-20.5, 0.0, 0.5), true)]);
    let mut leaps = 0;
    for seed in 0..6 {
        let mut e = Entities::new(seed);
        let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
        let sheep = spawn(&mut e, MobKind::Sheep, DVec3::new(3.5, 0.0, 0.5));
        let sheep_uid = e.mobs[sheep].uid;
        e.mobs[wolf].set_wolf_target(Some(Foe::Mob(sheep_uid)));
        for _ in 0..60 {
            let was = e.mobs[0].slot_running(Slot::Leap);
            e.update(0.05, &w, &c);
            let m = &e.mobs[0];
            if !was && m.slot_running(Slot::Leap) {
                leaps += 1;
                // 0.4 a tick, less the same tick's gravity and drag
                // ((0.4 - 0.08) * 0.98 in Java's travel).
                assert!((5.5..=8.0).contains(&m.vel.y), "{}", m.vel.y);
                assert!(!m.slot_running(Slot::Melee), "the leap took MOVE from the melee goal");
            }
        }
    }
    assert!(leaps > 0);
}

/// `MeleeAttackGoal`: one bite every 20 ticks at most, 4 damage
/// (`ATTACK_DAMAGE`), at a player who stays in reach.
#[test]
fn the_melee_goal_bites_every_twenty_ticks() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(1.5, 0.0, 0.5), true)]);
    let mut e = Entities::new(11);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[wolf].set_wolf_target(Some(Foe::Player(PlayerId(1))));
    e.mobs[wolf].angry_player = Some(PlayerId(1));
    let mut bites = Vec::new();
    for tick in 0..100 {
        for ev in e.update(0.05, &w, &c) {
            if let EntityEvent::PlayerHit { player, damage, .. } = ev {
                assert_eq!((player, damage), (PlayerId(1), ATTACK_DAMAGE));
                bites.push(tick);
            }
        }
    }
    assert!(bites.len() >= 3, "{bites:?}");
    assert!(bites.windows(2).all(|w| w[1] - w[0] >= 20), "{bites:?}");
}

/// `SitWhenOrderedToGoal.canUse`: an ordered wolf whose owner within 12
/// blocks was hurt by a mob (`getLastHurtByMob`, 100 ticks) doesn't sit;
/// once that is forgotten it sits.
#[test]
fn an_ordered_wolf_stands_while_its_owner_is_attacked() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(3.5, 0.0, 0.5), true)]);
    let mut e = Entities::new(2);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, wolf, 1);
    e.mobs[wolf].animal.as_mut().unwrap().sitting = true;
    e.mobs[wolf].on_ground = true;
    e.player_hurt_by.insert(PlayerId(1), (Attacker::Mob(9999), 1, 0));
    for _ in 0..60 {
        e.update(0.05, &w, &c);
        assert!(!e.mobs[0].slot_running(Slot::Sit), "a nearby owner under attack keeps it standing");
    }
    for _ in 0..60 {
        e.update(0.05, &w, &c);
    }
    assert!(e.mobs[0].slot_running(Slot::Sit));
    assert!(e.mobs[0].animal.as_ref().unwrap().sit_pose);
}

/// `OwnerHurtByTargetGoal` and `OwnerHurtTargetGoal`: a tame wolf takes
/// the mob that hurt its owner, then the mob its owner hurt; another
/// player's hit sends it nowhere, and a creeper is never wanted.
#[test]
fn tame_wolves_answer_their_owners_fights() {
    let w = Grid::flat(0);
    let c = ctx(vec![
        Target::new(PlayerId(1), DVec3::new(-2.5, 0.0, 0.5), true),
        Target::new(PlayerId(2), DVec3::new(-2.5, 0.0, 4.5), true),
    ]);
    let mut e = Entities::new(4);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    tame(&mut e, wolf, 1);
    let cow = spawn(&mut e, MobKind::Cow, DVec3::new(6.5, 0.0, 0.5));
    let creeper = spawn(&mut e, MobKind::Creeper, DVec3::new(6.5, 0.0, -4.5));
    let (cow_uid, creeper_uid) = (e.mobs[cow].uid, e.mobs[creeper].uid);
    e.animals_owner_attack(cow, PlayerId(2));
    for _ in 0..6 {
        e.update(0.05, &w, &c);
    }
    assert_eq!(e.mobs[0].wolf_target(), None, "another player's hit");
    let ci = by_uid(&e, creeper_uid);
    e.animals_owner_attack(ci, PlayerId(1));
    for _ in 0..6 {
        e.update(0.05, &w, &c);
    }
    assert_eq!(e.mobs[0].wolf_target(), None, "`wantsToAttack` refuses creepers");
    let co = by_uid(&e, cow_uid);
    e.animals_owner_attack(co, PlayerId(1));
    for _ in 0..6 {
        e.update(0.05, &w, &c);
    }
    assert_eq!(e.mobs[0].wolf_target(), Some(Foe::Mob(cow_uid)));
    // The owner's attacker outranks it (priority 1).
    let zombie = spawn(&mut e, MobKind::Zombie, DVec3::new(-4.5, 0.0, -3.5));
    let z_uid = e.mobs[zombie].uid;
    e.mob_hurt_player(PlayerId(1), z_uid);
    for _ in 0..6 {
        e.update(0.05, &w, &c);
    }
    assert_eq!(e.mobs[0].wolf_target(), Some(Foe::Mob(z_uid)));
}

/// `HurtByTargetGoal(this).setAlertOthers()`: a wild wolf a player hits
/// takes the player on its next full update, and so does the wild wolf
/// beside it.
#[test]
fn a_hurt_wolf_alerts_its_pack() {
    let w = Grid::flat(0);
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(-6.5, 0.0, 0.5), true)]);
    let mut e = Entities::new(8);
    spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 6.5));
    let tamed = spawn(&mut e, MobKind::Wolf, DVec3::new(2.5, 0.0, 3.5));
    tame(&mut e, tamed, 7);
    e.hurt_by_player_target(0, PlayerId(1));
    for _ in 0..3 {
        e.update(0.05, &w, &c);
    }
    assert_eq!(e.mobs[0].wolf_target(), Some(Foe::Player(PlayerId(1))));
    assert_eq!(e.mobs[1].wolf_target(), Some(Foe::Player(PlayerId(1))), "the pack is alerted");
    assert_eq!(e.mobs[2].wolf_target(), None, "another owner's wolf isn't");
    assert_eq!(e.mobs[0].angry_player, Some(PlayerId(1)));
    assert!(e.mobs[0].provoked >= 20.0 - 0.06 && e.mobs[0].provoked <= 39.0);
}

/// Save and reload: a wolf angry at a mob saves it (`angry_at`) and, as
/// `readPersistentAngerSaveData` does, takes it as its target again.
#[test]
fn an_angry_wolf_keeps_its_mob_target_through_a_reload() {
    let mut e = Entities::new(12);
    let wolf = spawn(&mut e, MobKind::Wolf, DVec3::new(0.5, 0.0, 0.5));
    let sheep = spawn(&mut e, MobKind::Sheep, DVec3::new(5.5, 0.0, 0.5));
    let sheep_uid = e.mobs[sheep].uid;
    e.mobs[wolf].set_wolf_target(Some(Foe::Mob(sheep_uid)));
    e.mobs[wolf].set_wolf_angry_mob(Some(sheep_uid));
    e.mobs[wolf].provoked = 25.0;
    let mut back = Entities::new(13);
    back.load_nether_mobs(&e.nether_mobs_to_string());
    let f = back.mobs.iter().position(|m| m.kind == MobKind::Wolf).unwrap();
    assert_eq!(back.mobs[f].wolf_angry_mob(), Some(sheep_uid));
    assert_eq!(back.mobs[f].wolf_target(), Some(Foe::Mob(sheep_uid)));
    assert!((back.mobs[f].provoked - 25.0).abs() < 1e-3);
    // An old save without the mob loads calm.
    let old = e.nether_mobs_to_string().replace(&format!("\"mob\":{sheep_uid}"), "\"zzz\":0");
    let mut back = Entities::new(14);
    back.load_nether_mobs(&old);
    let f = back.mobs.iter().position(|m| m.kind == MobKind::Wolf).unwrap();
    assert_eq!(back.mobs[f].wolf_angry_mob(), None);
    assert_eq!(back.mobs[f].wolf_target(), None);
}
