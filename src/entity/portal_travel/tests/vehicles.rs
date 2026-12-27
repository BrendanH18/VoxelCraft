//! Vehicle trees, portal turns and lead identities across saved levels.

use super::*;
use crate::entity::{camel_husk::rider_seat, holder::Uuid, leash::Leash, minecart::CartKind};

mod boat_leads;

#[test]
fn a_cart_and_a_living_mount_take_their_whole_passenger_trees() {
    let mut w = world();
    let at = DVec3::new(4.5, 65., 4.5);
    w.set_block(at.as_ivec3(), Block::NETHER_PORTAL);
    let mut from = Entities::new(1);
    let cart = from.spawn_cart(CartKind::Rideable, at);
    // Children precede their parents, including a villager saved in a
    // different list. Two roots enter through the same block in one tick.
    for kind in [MobKind::Cat, MobKind::Chicken, MobKind::Villager, MobKind::Cow, MobKind::Pig, MobKind::Horse] {
        from.spawn(kind, at);
    }
    from.ensure_mob_ids();
    for (i, m) in from.mobs.iter_mut().enumerate() {
        m.uuid = Uuid(i as u128 + 1);
    }
    for (rider, parent) in [(0, 2), (2, 5), (1, 3), (3, 4)] {
        from.mobs[rider].riding = Some(MOB_VEHICLE | from.mobs[parent].uid);
    }
    // Fresh spawns may still have placeholder IDs. They must not
    // alias each other, including across the two passenger trees.
    from.mobs[0].uid = 0;
    from.mobs[1].uid = 0;
    from.mobs[4].riding = Some(cart);
    // A passenger's pre-tick offset puts its centre across the
    // destination's loaded edge. The root cart owns the whole stack.
    from.mobs[4].pos.x += 0.5;
    let exit = DVec3::new(31.75, 65., 4.5);
    let (departures, refused) = from.portal_departures(&w, true, &mut Gateways::default());
    assert!(refused.is_empty());
    assert_eq!(departures.len(), 2);
    assert!(from.mobs.is_empty() && from.minecarts.is_empty());

    let mut to = Entities::new(2);
    to.dimension = crate::world::terrain::Dimension::Nether;
    let other = to.spawn_cart(CartKind::Rideable, at);
    to.spawn(MobKind::Sheep, at);
    to.ensure_mob_ids();
    for d in departures {
        to.arrive(&d.batch, exit, None, 0., false);
    }
    let check = |level: &Entities| {
        assert_eq!((level.mobs.len(), level.minecarts.len()), (7, 2));
        assert!(level.cart(other).is_some());
        let mob = |uuid| level.mobs.iter().find(|m| m.uuid == Uuid(uuid)).unwrap();
        for (rider, parent) in [(1, 3), (3, 6), (2, 4), (4, 5)] {
            assert_eq!(mob(rider).riding, Some(MOB_VEHICLE | mob(parent).uid));
        }
        assert_eq!(mob(6).riding, None);
        let id = mob(5).riding.unwrap();
        assert_ne!(id, other);
        let cart = level.cart(id).unwrap();
        assert_eq!(cart.pos, exit);
        assert_eq!(cart.passengers, 1, "only the direct rider occupies a cart seat");
    };
    check(&to);
    assert!(to.mobs.iter().all(|m| m.uid != 0));
    to.sync_chunk_entities(&mut w);
    check(&to);
    let mut saved = Default::default();
    to.save_props(&mut saved);
    let mut reopened = Entities::new(2);
    reopened.dimension = to.dimension;
    reopened.load_props(&saved);
    reopened.sync_chunk_entities(&mut w);
    check(&reopened);
}

#[test]
fn parked_riders_keep_their_stack_and_villager_data_on_gateways_and_level_changes() {
    let mut from = Entities::new(1);
    let player = PlayerId(7);
    let id = from.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::ZERO);
    let boat = from.cart_mut(id).unwrap();
    boat.rider = Some(player);
    boat.leash = Some(Leash::Player(player));
    for (i, kind) in [MobKind::Chicken, MobKind::Villager, MobKind::Cow].into_iter().enumerate() {
        from.spawn(kind, DVec3::Y * (2 - i) as f64);
        from.mobs[i].uuid = Uuid(10 + i as u128);
    }
    from.ensure_mob_ids();
    from.mobs[0].uid = 0;
    from.mobs[0].riding = Some(MOB_VEHICLE | from.mobs[1].uid);
    from.mobs[1].riding = Some(MOB_VEHICLE | from.mobs[2].uid);
    from.mobs[1].villager.as_mut().unwrap().xp = 5;
    from.mobs[2].riding = Some(id);

    let check = |level: &Entities, id| {
        let boat = level.cart(id).unwrap();
        assert_eq!((boat.rider, boat.passengers), (Some(player), 2));
        let mob = |uuid| level.mobs.iter().find(|m| m.uuid == Uuid(uuid)).unwrap();
        let (chicken, villager, cow) = (mob(10), mob(11), mob(12));
        assert_eq!(cow.riding, Some(id));
        assert_eq!(cow.pos, boat.mob_seat(1, cow));
        assert_eq!(villager.riding, Some(MOB_VEHICLE | cow.uid));
        assert_eq!(chicken.riding, Some(MOB_VEHICLE | villager.uid));
        assert!(chicken.pos.abs_diff_eq(cow.pos + DVec3::Y * 2., 1e-9));
        assert_eq!(chicken.previous_pos, chicken.pos);
        assert_eq!(villager.villager.as_ref().unwrap().xp, 5);
    };
    assert!(from.park_riders(id, &[player]));
    assert_eq!(from.resume_vehicle_at(player, DVec3::X * 20.), Some(id));
    check(&from, id);
    assert_eq!(from.cart(id).unwrap().leash, Some(Leash::Player(player)));
    assert!(from.park_riders(id, &[player]));
    let mut to = Entities::new(2);
    to.dimension = crate::world::terrain::Dimension::Nether;
    to.spawn_cart(CartKind::Rideable, DVec3::ZERO);
    let exit = DVec3::new(4.5, 65., 4.5);
    let new_id = to.transfer_vehicle(&mut from, player, exit, DVec3::ZERO, std::f32::consts::FRAC_PI_2).unwrap();
    assert_ne!(new_id, id);
    assert_eq!(to.cart(new_id).unwrap().leash, None);
    assert!(from.mobs.is_empty() && from.minecarts.is_empty());
    check(&to, new_id);
    let ctx = crate::entity::Ctx::overworld(vec![crate::entity::Target::new(player, exit, false)], 1.);
    to.tick_boat_leashes(0.05, &world(), &ctx);
    assert_eq!(to.cart(new_id).unwrap().leash, Some(Leash::Player(player)));
}

#[test]
fn a_parked_passenger_keeps_its_cure_or_trader_deadline_across_levels_and_reload() {
    use crate::entity::wandering_trader::HOME_RADIUS;
    let rider = PlayerId(7);
    let origin = DVec3::new(1., 70., 1.);
    let home = IVec3::new(5, 70, 8);
    for kind in [MobKind::ZombieVillager, MobKind::WanderingTrader] {
        let mut from = Entities::new(11);
        let boat = from.spawn_cart(CartKind::Boat { wood: 0, chest: false }, origin);
        from.cart_mut(boat).unwrap().rider = Some(rider);
        from.spawn(kind, origin);
        let m = &mut from.mobs[0];
        m.riding = Some(boat);
        if kind == MobKind::ZombieVillager {
            m.convert_left = 83.5;
            m.convert_tick = 0.25;
            m.convert_by = Some(rider);
        } else {
            let t = m.trader.as_mut().unwrap();
            t.despawn = 345.;
            t.home = Some(home);
            t.destination = Some(home.as_dvec3());
            m.restrict = Some((home, HOME_RADIUS));
        }
        assert!(from.park_riders(boat, &[rider]));
        let mut to = Entities::new(12);
        to.dimension = crate::world::terrain::Dimension::Nether;
        let boat = to.transfer_vehicle(&mut from, rider, origin + DVec3::X * 8., DVec3::ZERO, 0.).unwrap();
        let check = |level: &Entities| {
            assert_eq!(level.mobs.len(), 1);
            let m = &level.mobs[0];
            assert_eq!((m.kind, m.riding), (kind, Some(boat)));
            if kind == MobKind::ZombieVillager {
                assert_eq!((m.convert_left, m.convert_tick, m.convert_by), (83.5, 0.25, Some(rider)));
            } else {
                let t = m.trader.as_ref().unwrap();
                assert_eq!((t.despawn, t.home, t.destination), (345., Some(home), Some(home.as_dvec3())));
                assert_eq!(m.restrict, Some((home, HOME_RADIUS)));
            }
        };
        check(&to);
        let mut props = std::collections::BTreeMap::new();
        to.save_props(&mut props);
        let mut reopened = Entities::new(13);
        reopened.dimension = to.dimension;
        reopened.load_props(&props);
        check(&reopened);
    }
}

#[test]
fn a_boat_without_a_player_seats_even_a_deep_stack_on_the_first_ride_tick() {
    let mut from = Entities::new(1);
    let id = from.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::ZERO);
    // More tiers than the AI limit on baby piglins. Commands can
    // attach a passenger to a passenger without that limit.
    for y in 0..6 {
        from.spawn(MobKind::Chicken, DVec3::new(0.25, f64::from(y), 0.));
    }
    from.ensure_mob_ids();
    let mut parent = id;
    for mob in &mut from.mobs {
        mob.riding = Some(parent);
        parent = MOB_VEHICLE | mob.uid;
    }
    let d = from.take_vehicle(id).unwrap();
    let mut to = Entities::new(2);
    let exit = DVec3::new(4.5, 65., 4.5);
    let id = to.arrive(&d.batch, exit, None, std::f32::consts::FRAC_PI_2, false).unwrap();
    let boat = to.cart(id).unwrap();
    assert_eq!((boat.passengers, boat.previous_yaw), (1, boat.yaw));
    assert_eq!(to.mobs.len(), 6);
    assert!(to.mobs.iter().all(|m| m.pos.x == exit.x + 0.25));

    let mut w = world();
    w.set_simulation_players_with_host(Some(exit), [], [false]);
    to.tick_minecarts(&mut w, &[]);
    to.position_mob_riders();
    for (index, m) in to.mobs.iter().enumerate() {
        let seat = match m.riding.unwrap() {
            r if r == id => to.cart(id).unwrap().mob_seat(0, m),
            r => rider_seat(to.mount(r).unwrap(), 0, 1, 0.),
        };
        assert!(m.pos.abs_diff_eq(seat, 1e-9), "rider at index {index} is at {}, seat {seat}", m.pos);
    }
}

#[test]
fn a_boat_crossing_levels_cannot_bind_to_an_unrelated_local_holder() {
    let mut w = world();
    let at = DVec3::new(4.5, 65., 4.5);
    w.set_block(at.as_ivec3(), Block::NETHER_PORTAL);
    let mut from = Entities::new(1);
    from.spawn(MobKind::Horse, at + DVec3::X * 4.);
    from.ensure_mob_ids();
    let holder = from.mobs[0].uid;
    from.mobs[0].uuid = Uuid(17);
    let id = from.spawn_cart(CartKind::Boat { wood: 0, chest: true }, at);
    let cargo = Some(Stack::new(Item::DIAMOND, 9));
    let boat = from.cart_mut(id).unwrap();
    boat.uuid = Uuid(99);
    boat.slots[0] = cargo;
    boat.leash = Some(Leash::Mob(holder));
    let (gone, refused) = from.portal_departures(&w, false, &mut Gateways::default());
    assert!(gone.is_empty() && refused.len() == 1);
    let boat = from.cart_mut(id).unwrap();
    assert_eq!(boat.leash, Some(Leash::Mob(holder)));
    boat.portal_cooldown = 0;

    let (gone, _) = from.portal_departures(&w, true, &mut Gateways::default());
    assert_eq!(gone.len(), 1);
    assert!(from.minecarts.is_empty() && from.items.is_empty());
    assert_eq!(from.mobs.len(), 1);
    let mut to = Entities::new(2);
    to.dimension = crate::world::terrain::Dimension::Nether;
    to.spawn(MobKind::Cow, at);
    to.ensure_mob_ids();
    assert_eq!(to.mobs[0].uid, holder);
    let id = to.arrive(&gone[0].batch, at, None, 0., false).unwrap();
    let boat = to.cart(id).unwrap();
    assert_eq!((boat.uuid, boat.slots[0]), (Uuid(99), cargo));
    assert_eq!(boat.leash, None);
    assert!(to.items.is_empty());
    let ctx = crate::entity::Ctx::overworld(Vec::new(), 1.);
    to.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(to.cart(id).unwrap().leash, None);
    let mut saved = Default::default();
    to.save_props(&mut saved);
    let reopen = || {
        let mut e = Entities::new(2);
        e.dimension = to.dimension;
        e.load_props(&saved);
        e
    };
    let mut alone = reopen();
    alone.entity_drops = false;
    for _ in 0..100 {
        alone.tick_boat_leashes(0.05, &w, &ctx);
    }
    assert!(alone.items.is_empty());
    for _ in 0..2 {
        alone.tick_boat_leashes(0.05, &w, &ctx);
    }
    assert_eq!(alone.items.len(), 1);
    assert_eq!(alone.items[0].stack, Stack::new(Item::LEAD, 1));
    assert_eq!((alone.items[0].pos, alone.items[0].pickup_delay), (at, 0.5));

    // The original horse arrives later, with a different level ID.
    let mut reunited = reopen();
    let d = from.take_vehicle(MOB_VEHICLE | holder).unwrap();
    let mount = reunited.arrive(&d.batch, at + DVec3::X, None, 0., false).unwrap();
    assert_ne!(mount & !MOB_VEHICLE, holder);
    reunited.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(reunited.cart(id).unwrap().leash, Some(Leash::Mob(mount & !MOB_VEHICLE)));
    assert!(reunited.items.is_empty());

    let mut fresh = reopen();
    fresh.spawn(MobKind::Horse, at);
    fresh.mobs.last_mut().unwrap().uuid = Uuid(17);
    assert_eq!(fresh.mobs.last().unwrap().uid, 0);
    fresh.tick_boat_leashes(0.05, &w, &ctx);
    let assigned = fresh.mobs.last().unwrap().uid;
    assert_ne!(assigned, 0);
    assert_eq!(fresh.cart(id).unwrap().leash, Some(Leash::Mob(assigned)));
}

#[test]
fn a_fence_lookup_survives_a_save_without_an_active_rope_in_the_boat_packet() {
    let mut from = Entities::new(1);
    let id = from.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::ZERO);
    let fence = IVec3::new(5, 65, 4);
    from.cart_mut(id).unwrap().leash = Some(Leash::Fence(fence));
    let d = from.take_vehicle(id).unwrap();
    let mut to = Entities::new(2);
    let id = to.arrive(&d.batch, DVec3::new(4.5, 65., 4.5), None, 0., false).unwrap();
    let boat = to.cart(id).unwrap();
    for record in [boat.serialize(), boat.serialize_for_lan()] {
        let read = Minecart::deserialize(&record).unwrap();
        assert!(read.leash.is_none() && read.portal_leash.is_none());
    }
    let mut props = Default::default();
    to.save_props(&mut props);
    let mut reopened = Entities::new(2);
    reopened.load_props(&props);
    assert_eq!(reopened.cart(id).unwrap().leash, None);
    let mut w = world();
    w.set_block(fence, Block::OAK_FENCE);
    reopened.tick_boat_leashes(0.05, &w, &crate::entity::Ctx::overworld(Vec::new(), 1.));
    assert_eq!(reopened.cart(id).unwrap().leash, Some(Leash::Fence(fence)));
    reopened.save_props(&mut props);
    assert!(!props.contains_key(PORTAL_BOAT_LEASHES_KEY));
}

#[test]
fn a_boat_waits_for_its_towing_boat_even_if_another_boat_has_its_old_number() {
    let mut from = Entities::new(1);
    let kind = CartKind::Boat { wood: 0, chest: false };
    let holder = from.spawn_cart(kind, DVec3::ZERO);
    let tow = from.spawn_cart(kind, DVec3::X);
    from.cart_mut(tow).unwrap().leash = Some(Leash::Boat(holder));
    let d = from.take_roots(vec![
        (Root::Cart(0), PortalKind::Nether, IVec3::ZERO),
        (Root::Cart(1), PortalKind::Nether, IVec3::ZERO),
    ]);
    let mut to = Entities::new(2);
    let at = DVec3::new(4.5, 65., 4.5);
    let w = world();
    let ctx = crate::entity::Ctx::overworld(Vec::new(), 1.);
    assert_eq!(to.spawn_cart(kind, at), holder);
    let tow = to.arrive(&d[1].batch, at, None, 0., false).unwrap();
    to.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(to.cart(tow).unwrap().leash, None);
    let new_holder = to.arrive(&d[0].batch, at + DVec3::Z, None, 0., false).unwrap();
    to.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(to.cart(tow).unwrap().leash, Some(Leash::Boat(new_holder)));
    assert!(to.items.is_empty());

    // A queued record written before holder UUIDs were saved must
    // still load its boat without reviving the old numeric link.
    let mut legacy = d[1].batch.clone();
    legacy.retain(|(key, _)| key != PORTAL_BOAT_LEASHES_KEY);
    let old = to.arrive(&legacy, at, None, 0., false).unwrap();
    to.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(to.cart(old).unwrap().leash, None);
}
