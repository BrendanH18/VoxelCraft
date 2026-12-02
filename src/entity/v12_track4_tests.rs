//! v1.2 Track 4 (PLY-02c, PRO-07): entities against boats, shulkers and
//! still happy ghasts (`Entity.collide`), minecarts against pushable
//! entities (`canVehicleCollide`), projectiles on honey and a trident
//! hitting its own thrower (`Projectile.canHitEntity`, `leftOwner`).
use super::minecart::CartKind;
use super::*;
use crate::inventory::Stack;
use crate::physics::test_util::Grid;
use crate::world::{World, block::Block, chunk::ChunkData, terrain::Generator};
use glam::{DVec3, IVec3};
use std::sync::Arc;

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

/// A boat's box (1.375 wide, 0.5625 tall) with its feet at `(x, y, z)`.
fn boat_box(x: f64, y: f64, z: f64) -> crate::physics::EntityBox {
    (DVec3::new(x - 0.6875, y, z - 0.6875), DVec3::new(x + 0.6875, y + 0.5625, z + 0.6875))
}

/// `canBeCollidedWith` on the server for a mover that isn't a happy
/// ghast: boats always, living shulkers, adult happy ghasts only while
/// they hold still; minecarts and cows never.
#[test]
fn collidable_boxes_are_boats_shulkers_and_still_ghasts() {
    let mut e = Entities::new(1);
    e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(0.5, 64.0, 0.5));
    e.spawn_cart(CartKind::Rideable, DVec3::new(4.5, 64.0, 0.5));
    e.spawn(MobKind::Shulker, DVec3::new(8.5, 64.0, 0.5));
    e.spawn(MobKind::HappyGhast, DVec3::new(12.5, 64.0, 0.5));
    e.spawn(MobKind::Cow, DVec3::new(16.5, 64.0, 0.5));
    assert_eq!(e.collidable_boxes(), vec![e.minecarts[0].aabb(), e.mobs[0].aabb()], "the ghast moves");
    e.mobs[1].happy_ghast.as_mut().unwrap().still_timeout = 10;
    assert_eq!(e.collidable_boxes().len(), 3, "a still ghast collides");
    e.mobs[0].dying = Some(0.0);
    e.mobs[0].health = 0.0;
    assert_eq!(e.collidable_boxes(), vec![e.minecarts[0].aabb(), e.mobs[1].aabb()], "a dead shulker doesn't");
}

/// `Entity.collide`: a dropped item, an orb and primed TNT dropped onto a
/// boat come to rest on it; without it they fall to the floor.
#[test]
fn items_orbs_and_tnt_land_on_a_boat() {
    let world = Grid::flat(10);
    let boat = boat_box(0.5, 12.0, 0.5);
    let top = 12.5625;
    for solids in [vec![boat], Vec::new()] {
        let rest = if solids.is_empty() { 10.0 } else { top };
        let mut rng = Rng::new(3);
        let mut item =
            item::ItemEntity::new(Stack::new(Block::DIRT, 1), DVec3::new(0.5, 15.0, 0.5), DVec3::ZERO, 0.0, &mut rng);
        let mut orb = XpOrb::new(3, DVec3::new(0.5, 15.0, 0.5), &mut rng);
        // Without its random spawn motion, which would carry it off the boat.
        orb.vel = DVec3::ZERO;
        let mut tnt = tnt::PrimedTnt::new(DVec3::new(0.5, 15.0, 0.5), DVec3::ZERO, 10.0);
        let c = ctx(Vec::new());
        for _ in 0..60 {
            assert!(item.update_among(0.05, &world, &solids));
            assert!(orb.update_among(0.05, &world, &c, &solids));
            assert!(tnt.update(0.05, &world, &mut Vec::new(), true, |_| None, &solids));
        }
        for (what, y) in [("item", item.pos.y), ("orb", orb.pos.y), ("tnt", tnt.pos.y)] {
            assert!((y - rest).abs() < 1e-3, "{what} rests at {y}, not {rest}");
        }
    }
}

/// An armor stand falls onto a boat's box (`Entities::tick_decor` gathers
/// the boxes itself).
#[test]
fn an_armor_stand_lands_on_a_boat() {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    for x in 6..11 {
        for z in 6..11 {
            w.set_block(IVec3::new(x, 135, z), Block::STONE);
        }
    }
    for with_boat in [true, false] {
        let mut e = Entities::new(1);
        if with_boat {
            e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(8.5, 136.0, 8.5));
        }
        e.decor.push(decor::Decor::dispensed_stand(IVec3::new(8, 140, 8), 0.0));
        for _ in 0..60 {
            e.tick_decor(&w);
        }
        let y = e.decor[0].pos.y;
        let rest = if with_boat { 136.5625 } else { 136.0 };
        assert!((y - rest).abs() < 1e-3, "boat {with_boat}: {y}");
    }
}

/// `AbstractMinecart.canCollideWith` (`canVehicleCollide`): a cart rolling
/// along the rails stops at a cow standing on them (pushable), flush with
/// its box; without the cow it rolls past.
#[test]
fn a_minecart_stops_at_a_cow_on_the_rails() {
    for cow in [true, false] {
        let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        for x in 0..16 {
            w.set_block(IVec3::new(x, 139, 0), Block::STONE);
            w.set_block(IVec3::new(x, 140, 0), Block::RAIL);
        }
        let mut e = Entities::new(5);
        // A chest cart: it pushes but never picks a mob up.
        e.spawn_cart(CartKind::Chest, DVec3::new(1.5, 140.0, 0.5));
        e.minecarts[0].vel = DVec3::new(0.3, 0.0, 0.0);
        if cow {
            e.spawn(MobKind::Cow, DVec3::new(7.5, 140.0, 0.5));
        }
        let mut furthest: f64 = 0.0;
        for _ in 0..40 {
            e.tick_minecarts(&mut w, &[]);
            furthest = furthest.max(e.minecarts[0].aabb().1.x);
        }
        if cow {
            let face = e.mobs[0].aabb().0.x;
            assert!(furthest <= face + 1e-6, "the cart's front {furthest} stays behind the cow's {face}");
        } else {
            assert!(furthest > 8.5, "{furthest}");
        }
    }
}

/// `HoneyBlock.entityInside` from an arrow's `applyEffectsFromBlocks`: one
/// falling past a honey block's side slides at `doSlideMovement`'s speed.
#[test]
fn an_arrow_falling_past_honey_slides() {
    let mut world = Grid::flat(0);
    for y in 10..20 {
        world.set(IVec3::new(5, y, 0), Block::HONEY_BLOCK);
    }
    let slide = |x: f64| {
        let mut e = Entities::new(9);
        e.arrows.push(projectile::Arrow::dispensed(DVec3::new(x, 18.0, 0.5), DVec3::new(0.0, -20.0, 0.0)));
        e.update(0.05, &world, &ctx(Vec::new()));
        e.arrows[0].vel.y / 20.0
    };
    let honey = (0.05 + 0.08) * f64::from(0.98_f32);
    // 0.5 wide: 4.8's box reaches into the honey cell's side gap.
    assert!((slide(4.8) + honey).abs() < 0.06, "{}", slide(4.8));
    assert!(slide(3.5) < -0.9, "{}", slide(3.5));
}

/// `Projectile.canHitEntity` with `leftOwner`: a trident falling back onto
/// its thrower hits them once it has left their reach (and `pvp` allows a
/// player's trident to harm a player, its thrower included); one that never
/// left passes through. `LeftOwner` is saved.
#[test]
fn a_trident_hits_its_thrower_once_it_has_left_them() {
    let world = Grid::flat(10);
    let throw = |from_y: f64, pvp: bool| {
        let mut e = Entities::new(11);
        e.pvp = pvp;
        let mut t = trident::Trident::stuck(DVec3::new(0.5, from_y, 0.5), DVec3::NEG_Y, 0);
        t.in_ground = false;
        t.vel = DVec3::new(0.0, -1.0, 0.0);
        t.owner = Some(trident::Owner::Player(PlayerId::HOST));
        e.tridents.push(t);
        let c = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 10.0, 0.5), true)]);
        let mut hit = false;
        for _ in 0..15 {
            hit |= e
                .update(0.05, &world, &c)
                .iter()
                .any(|ev| matches!(ev, EntityEvent::PlayerHit { player, .. } if *player == PlayerId::HOST));
        }
        (hit, e.tridents.first().map(|t| t.left_owner))
    };
    assert!(throw(20.0, true).0, "it came back down on its thrower");
    assert!(!throw(20.0, false).0, "without pvp it can't harm a player");
    let (hit, left) = throw(11.0, true);
    assert!(!hit && left == Some(false), "it never left its thrower: {hit} {left:?}");
    let mut t = trident::Trident::stuck(DVec3::new(0.5, 20.0, 0.5), DVec3::NEG_Y, 0);
    t.left_owner = true;
    let saved = t.save();
    assert_eq!(saved["left_owner"], true);
    assert!(trident::Trident::load(&saved).unwrap().left_owner);
    t.left_owner = false;
    assert!(t.save().get("left_owner").is_none(), "written only once set");
}
