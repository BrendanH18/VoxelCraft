//! A replacement can keep a vehicle number without inheriting any shots.

use super::*;
use crate::entity::{
    Arrow,
    fireball::Fireball,
    mob::goals::Foe,
    mounts::MOB_VEHICLE,
    passing::Passing,
    relations::{Reference, Related, Relation},
    shulker::Bullet,
    targets::Key,
    trident::{Owner, Trident},
};
use crate::simulation::damage::Cause;

const SHOT: DVec3 = DVec3::new(5.5, 6., 5.5);
const AIM: Reference = Reference::BulletTarget(0);
const ARROW: Reference = Reference::Origin(Key::Arrow(0));

fn reload(e: &mut Entities) {
    let mut props = std::collections::BTreeMap::new();
    e.save_props(&mut props);
    *e = Entities::new(13);
    e.load_props(&props);
}

#[test]
fn unobserved_shots_keep_one_old_identity_and_the_passenger_keeps_its_vehicle() {
    let mut e = Entities::new(11);
    e.spawn(MobKind::Mooshroom, AT);
    e.spawn(MobKind::Mooshroom, AT + DVec3::X);
    e.ensure_mob_ids();
    let (uid, passenger) = (e.mobs[0].uid, e.mobs[1].uid);
    e.mobs[1].riding = Some(MOB_VEHICLE | uid);
    e.arrows.push(Arrow::mob_shot(SHOT, DVec3::X, Cause::ARROW, uid));
    e.tridents.push(Trident::from_drowned(Stack::new(crate::weapons::TRIDENT, 1), uid, SHOT, AT, 0., &mut e.rng));
    let mut fireball = Fireball::large(SHOT, DVec3::X);
    fireball.owner = Some(Owner::Mob(uid));
    e.fireballs.push(fireball);
    e.shulker_bullets.push(Bullet::new(&Grid::flat(0), SHOT, uid, Foe::Mob(passenger), (AT, 1.), 1, &mut e.rng));
    let origins = [
        ARROW,
        Reference::Origin(Key::Trident(0)),
        Reference::Origin(Key::Passing(Passing::Fireball(0))),
        Reference::Origin(Key::Passing(Passing::Bullet(0))),
    ];
    assert!(e.mobs.iter().all(|m| !m.uuid.is_some()));
    assert!(origins.iter().all(|r| !r.uuid(&e).is_some() && r.actor(&e) == Some(Owner::Mob(uid))));
    assert!(!AIM.uuid(&e).is_some());
    assert!(e.use_mooshroom(0, Item::SHEARS).is_some());
    let old = ARROW.uuid(&e);
    assert!(old.is_some());
    assert_eq!(AIM.actor(&e), Some(Owner::Mob(passenger)));
    assert_eq!(e.related(Key::Mob(1), Relation::Vehicle), [Related::Entity(Key::Mob(0))]);
    assert!(e.use_mooshroom(1, Item::SHEARS).is_some());
    let target = AIM.uuid(&e);
    assert!(target.is_some() && target != old);
    for after_reload in [false, true] {
        if after_reload {
            // The next chunk sync must not capture the replacements.
            e.capture_mob_references();
            reload(&mut e);
        }
        for origin in origins {
            assert_eq!(origin.actor(&e), None);
            assert_eq!(origin.uuid(&e), old);
        }
        assert_eq!(AIM.actor(&e), None);
        assert_eq!(AIM.uuid(&e), target);
        assert!(e.related(Key::Arrow(0), Relation::Origin).is_empty());
        assert_eq!(e.related(Key::Mob(0), Relation::Passengers), [Related::Entity(Key::Mob(1))]);
        assert_ne!(e.give_uuid(Key::Mob(0)), Some(old));
        assert_ne!(e.give_uuid(Key::Mob(1)), Some(target));
    }
    e.update(0.05, &Grid::flat(0), &ctx());
    assert!(!AIM.uuid(&e).is_some());
    assert_eq!(e.shulker_bullets[0].identity.origin_uuid, old);
}

#[test]
fn a_lightning_strike_detaches_only_the_replaced_mobs_references() {
    use crate::world::{World, terrain::Generator};

    let mut world = World::new_headless(std::sync::Arc::new(Generator::new(26)), Default::default(), 2);
    world.load_test_column(glam::IVec2::ZERO, 0);
    let mut e = Entities::new(26);
    for kind in [MobKind::Pig, MobKind::Villager, MobKind::Mooshroom] {
        e.spawn(kind, AT);
    }
    e.ensure_mob_ids();
    e.mobs[0].uuid = OLD;
    let (pig, villager, cow) = (e.mobs[0].uid, e.mobs[1].uid, e.mobs[2].uid);
    e.arrows.push(Arrow::mob_shot(SHOT, DVec3::X, Cause::ARROW, cow));
    e.shulker_bullets.push(Bullet::new(&world, SHOT, pig, Foe::Mob(villager), (AT, 1.), 1, &mut e.rng));
    e.summon_lightning(AT, false);
    e.tick_lightning(0.05, &mut world, &ctx(), false);
    assert_eq!(e.mobs[0].kind, MobKind::ZombifiedPiglin);
    assert_eq!(e.mobs[1].kind, MobKind::Witch);
    assert_eq!(e.shulker_bullets[0].identity.origin_uuid, OLD);
    assert_eq!(e.shulker_bullets[0].owner, 0);
    assert_eq!(AIM.actor(&e), None);
    assert!(AIM.uuid(&e).is_some() && AIM.uuid(&e) != OLD);
    assert!(e.mobs[2].mooshroom.as_ref().unwrap().brown);
    assert_eq!(ARROW.actor(&e), Some(Owner::Mob(cow)));
    assert!(!ARROW.uuid(&e).is_some());
}

#[test]
fn a_freezing_skeletons_in_flight_arrow_can_hit_the_stray() {
    let mut e = Entities::new(51);
    let mut w = Grid::flat(0);
    w.set(IVec3::Y, crate::world::scaffolding::POWDER_SNOW);
    let mut m = Mob::new(MobKind::Skeleton, AT, 0.);
    let mut f = Freezing::converting();
    f.conversion = Some(0);
    m.freezing = Some(f);
    e.mobs.push(m);
    e.ensure_mob_ids();
    let uid = e.mobs[0].uid;
    e.arrows.push(Arrow::mob_shot(AT + DVec3::Y - DVec3::X, DVec3::X * 26., Cause::SKELETON_ARROW, uid));
    e.update(0.05, &w, &ctx());
    let stray = &e.mobs[0];
    assert_eq!(stray.kind, MobKind::Stray);
    assert!(stray.health < stray.max_health(), "only the old shooter was exempt from collision");
    assert!(e.arrows.is_empty());
}

#[test]
fn a_piglin_can_fire_its_last_bolt_on_the_zombification_tick() {
    let mut e = Entities::new(9);
    let mut piglin = Mob::new(MobKind::Piglin, AT, 0.);
    piglin.set_nether_weapon(nether::Weapon::Crossbow);
    let n = piglin.nether.as_mut().unwrap();
    n.zombify = nether::ZOMBIFY_TIME - 0.01;
    n.charge = 1.;
    n.aim_at = 1.;
    e.mobs.push(piglin);
    e.ensure_mob_ids();
    e.arrows.push(Arrow::mob_shot(SHOT, DVec3::X, Cause::PIGLIN_ARROW, e.mobs[0].uid));
    let mut near = ctx();
    near.players[0].pos = AT + 6. * DVec3::X;
    e.update(0.05, &Grid::flat(0), &near);
    assert_eq!(e.mobs[0].kind, MobKind::ZombifiedPiglin);
    assert_eq!(e.arrows.len(), 2, "the piglin fired before it converted");
    assert!(e.arrows[1].crossbow);
    let old = ARROW.uuid(&e);
    assert!(old.is_some() && old != e.mobs[0].uuid);
    assert!(e.arrows.iter().all(|a| a.shooter.is_none() && a.origin_uuid == old));
}

#[test]
fn dying_owners_survive_refresh_and_both_kinds_of_removal_leave_the_uuid() {
    for discard in [false, true] {
        let mut e = Entities::new(22);
        e.spawn(MobKind::Cow, AT);
        e.ensure_mob_ids();
        let m = &mut e.mobs[0];
        m.uuid = OLD;
        m.health = 0.;
        m.dying = Some(0.);
        let uid = m.uid;
        for id in [OLD, Uuid::default()] {
            let mut arrow = Arrow::mob_shot(SHOT, DVec3::X, Cause::ARROW, uid);
            arrow.origin_uuid = id;
            e.arrows.push(arrow);
        }
        let world = Grid::flat(0);
        e.shulker_bullets.push(Bullet::new(&world, SHOT, uid, Foe::Mob(uid), (AT, 1.), 1, &mut e.rng));
        e.update(0.05, &world, &ctx());
        assert_eq!(e.related(Key::Arrow(0), Relation::Origin), [Related::Entity(Key::Mob(0))]);
        assert_eq!(AIM.actor(&e), Some(Owner::Mob(uid)));
        assert!(e.shulker_bullets[0].pos.y < SHOT.y);
        if discard {
            e.remove_targets(vec![Key::Mob(0)]);
        } else {
            e.mobs[0].dying = Some(crate::entity::mob::DEATH_TIME);
            e.update(0.05, &world, &ctx());
        }
        assert!(e.mobs.is_empty());
        assert_eq!(AIM.actor(&e), None);
        assert_eq!(AIM.uuid(&e), OLD);
        assert_eq!(e.arrows.len(), 2);
        assert!(e.arrows.iter().all(|a| a.shooter.is_none() && a.origin_uuid == OLD));
        reload(&mut e);
        assert_eq!(e.arrows.len(), 2);
        assert!(e.arrows.iter().all(|a| a.shooter.is_none() && a.origin_uuid == OLD));
        assert_eq!(AIM.uuid(&e), OLD);
        e.update(0.05, &world, &ctx());
        assert!(!AIM.uuid(&e).is_some());
        assert_eq!(e.shulker_bullets[0].identity.origin_uuid, OLD);
    }
}

#[test]
fn the_target_lookup_sees_earlier_removals_and_waits_for_each_bullets_own_tick() {
    let mut e = Entities::new(14);
    let world = Grid::flat(0);
    e.spawn(MobKind::Endermite, AT);
    e.ensure_mob_ids();
    let m = &mut e.mobs[0];
    m.endermite.as_mut().unwrap().life = crate::entity::endermite::MAX_LIFE - 1;
    m.persistent = false;
    m.uuid = OLD;
    let uid = m.uid;
    e.shulker_bullets.push(Bullet::new(&world, SHOT, uid, Foe::Mob(uid), (AT, 0.3), 1, &mut e.rng));
    e.capture_mob_references();
    e.update(0.025, &world, &ctx());
    assert_eq!(AIM.uuid(&e), OLD);
    let mut second = Bullet::untargeted(SHOT + DVec3::X);
    second.target_uuid = OLD;
    e.shulker_bullets.push(second);
    e.update(0.025, &world, &ctx());
    assert!(e.mobs.is_empty());
    assert!(!AIM.uuid(&e).is_some());
    assert_eq!(e.shulker_bullets[0].identity.origin_uuid, OLD);
    assert_eq!(e.shulker_bullets[1].target_uuid, OLD);
    e.update(0.025, &world, &ctx());
    assert!(!e.shulker_bullets[1].target_uuid.is_some());
}
