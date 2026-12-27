//! A boat and the vehicle towing it can leave and arrive independently.

use super::*;
use crate::entity::Ctx;

const BOAT: CartKind = CartKind::Boat { wood: 0, chest: false };
const AT: DVec3 = DVec3::new(4.5, 65., 4.5);
const RIDER: PlayerId = PlayerId(7);
const DRIVER: PlayerId = PlayerId(8);

fn lead(holder: u32) -> Leash {
    if holder & MOB_VEHICLE == 0 { Leash::Boat(holder) } else { Leash::Mob(holder & !MOB_VEHICLE) }
}

fn pair(horse: bool) -> (Entities, u32, u32) {
    let mut from = Entities::new(1);
    let holder = if horse {
        from.spawn(MobKind::Horse, AT + DVec3::X);
        from.ensure_mob_ids();
        MOB_VEHICLE | from.mobs[0].uid
    } else {
        from.spawn_cart(BOAT, AT + DVec3::X)
    };
    let tow = from.spawn_cart(BOAT, AT);
    from.cart_mut(tow).unwrap().leash = Some(lead(holder));
    (from, holder, tow)
}

fn reopen(level: &Entities) -> Entities {
    let mut props = Default::default();
    level.save_props(&mut props);
    let mut back = Entities::new(3);
    back.dimension = level.dimension;
    back.load_props(&props);
    back
}

#[test]
fn parked_guests_reunite_in_either_order_across_a_save_mid_trip() {
    let w = world();
    let ctx = Ctx::overworld(Vec::new(), 1.);
    for horse in [true, false] {
        for park_holder_first in [true, false] {
            for arrive_holder_first in [true, false] {
                let (mut from, holder, tow) = pair(horse);
                if horse {
                    let mount = from.mobs[0].mount.as_mut().unwrap();
                    mount.tame = true;
                    mount.rider = Some(DRIVER);
                } else {
                    from.cart_mut(holder).unwrap().rider = Some(DRIVER);
                }
                from.cart_mut(tow).unwrap().rider = Some(RIDER);
                let mut parties = [(holder, DRIVER), (tow, RIDER)];
                if !park_holder_first {
                    parties.reverse();
                }
                for (id, player) in parties {
                    assert!(from.park_riders(id, &[player]));
                    from.tick_boat_leashes(0.05, &w, &ctx);
                }
                let mut to = Entities::new(2);
                to.dimension = crate::world::terrain::Dimension::Nether;
                // Both sorts of resident can have the old local number.
                to.spawn(MobKind::Cow, AT);
                to.ensure_mob_ids();
                to.spawn_cart(BOAT, AT);
                let (first, last) = if arrive_holder_first { (DRIVER, RIDER) } else { (RIDER, DRIVER) };
                let first_id = to.transfer_vehicle(&mut from, first, AT, DVec3::ZERO, 0.).unwrap();
                to.tick_boat_leashes(0.05, &w, &ctx);
                if first == RIDER {
                    assert_eq!(to.cart(first_id).unwrap().leash, None);
                }
                // The remaining party reopens in its original seat, as
                // when the game reconciles a guest profile on login.
                from = reopen(&from);
                to = reopen(&to);
                let seat = if last == RIDER { tow } else { holder };
                assert!(from.park_riders(seat, &[last]));
                let last_id = to.transfer_vehicle(&mut from, last, AT + DVec3::X, DVec3::ZERO, 0.).unwrap();
                let (driver, boat) = if first == DRIVER { (first_id, last_id) } else { (last_id, first_id) };
                assert_ne!(driver, holder);
                to.tick_boat_leashes(0.05, &w, &ctx);
                assert_eq!(to.cart(boat).unwrap().leash, Some(lead(driver)));
                assert!(to.items.is_empty() && from.items.is_empty());
            }
        }
    }
}

#[test]
fn an_independent_boat_keeps_its_parked_holder_through_a_gateway_then_a_crossing() {
    let (mut from, holder, tow) = pair(false);
    from.cart_mut(holder).unwrap().rider = Some(DRIVER);
    assert!(from.park_riders(holder, &[DRIVER]));
    let gateway = from.take_vehicle(tow).unwrap();
    let id = from.arrive_via(&gateway.batch, AT, None, PortalMove::WithinLevel, false).unwrap();
    assert_eq!(from.cart(id).unwrap().leash, Some(lead(holder)));
    let w = world();
    let ctx = Ctx::overworld(Vec::new(), 1.);
    from.tick_boat_leashes(0.05, &w, &ctx);
    let crossing = from.take_vehicle(id).unwrap();
    let mut to = Entities::new(2);
    assert_eq!(to.spawn_cart(BOAT, AT), holder);
    let id = to.arrive(&crossing.batch, AT, None, 0., false).unwrap();
    to.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(to.cart(id).unwrap().leash, None);
    let driver = to.transfer_vehicle(&mut from, DRIVER, AT + DVec3::X, DVec3::ZERO, 0.).unwrap();
    to.tick_boat_leashes(0.05, &w, &ctx);
    assert_eq!(to.cart(id).unwrap().leash, Some(lead(driver)));
    assert!(to.items.is_empty());
}

#[test]
fn a_guest_boat_can_follow_a_holder_that_left_or_unloaded_before_parking() {
    let ctx = Ctx::overworld(Vec::new(), 1.);
    for horse in [true, false] {
        for unload in [true, false] {
            let mut w = world();
            let (mut from, holder, tow) = pair(horse);
            from.cart_mut(tow).unwrap().rider = Some(RIDER);
            let batch = if unload {
                w.unload_test_column(glam::IVec2::ZERO);
                let mut stored = from.take_stored_batches(&mut w);
                assert_eq!(stored.len(), 1);
                w.load_test_column(glam::IVec2::ZERO, 64);
                let mut back = Entities::new(1);
                back.load_props(&stored.pop().unwrap().1.into_iter().collect());
                back.take_vehicle(holder).unwrap().batch
            } else {
                from.take_vehicle(holder).unwrap().batch
            };
            from.tick_boat_leashes(0.05, &w, &ctx);
            assert!(from.park_riders(tow, &[RIDER]));
            // Even if the source now has another entity at that number,
            // the parked boat's confirmed UUID wins at transfer time.
            if horse {
                from.spawn(MobKind::Cow, AT);
                from.mobs[0].uid = holder & !MOB_VEHICLE;
            } else {
                from.minecarts.push(Minecart::new(holder, BOAT, AT));
            }
            let mut to = Entities::new(2);
            let tow = to.transfer_vehicle(&mut from, RIDER, AT, DVec3::ZERO, 0.).unwrap();
            to = reopen(&to);
            let arrived = to.arrive(&batch, AT + DVec3::X, None, 0., false).unwrap();
            to.tick_boat_leashes(0.05, &w, &ctx);
            assert_eq!(to.cart(tow).unwrap().leash, Some(lead(arrived)));
        }
    }
}

fn waiting_boat() -> (Entities, u32, PortalBatch) {
    let (mut from, holder, tow) = pair(true);
    let boat = from.take_vehicle(tow).unwrap();
    let mut to = Entities::new(2);
    let id = to.arrive(&boat.batch, AT, None, 0., false).unwrap();
    to.tick_boat_leashes(0.05, &world(), &Ctx::overworld(Vec::new(), 1.));
    assert_eq!(to.cart(id).unwrap().leash_wait, 1);
    (to, id, from.take_vehicle(holder).unwrap().batch)
}

#[test]
fn re_leashing_then_untying_before_the_next_tick_cancels_the_old_lookup() {
    let (mut to, id, horse) = waiting_boat();
    let eye = AT + DVec3::new(0., 0.3, -3.);
    assert_eq!(to.use_boat_leash(eye, DVec3::Z, 5., RIDER, Some(Item::LEAD), false, false), Some(true));
    let boat = to.cart(id).unwrap();
    assert_eq!((boat.leash, boat.leash_wait), (Some(Leash::Player(RIDER)), 0));
    assert!(boat.portal_leash.is_none() && to.items.is_empty());
    assert_eq!(to.use_boat_leash(eye, DVec3::Z, 5., RIDER, None, false, false), Some(false));
    to = reopen(&to);
    to.arrive(&horse, AT + DVec3::X, None, 0., false);
    to.tick_boat_leashes(0.05, &world(), &Ctx::overworld(Vec::new(), 1.));
    assert_eq!(to.cart(id).unwrap().leash, None);
    assert_eq!(to.items.len(), 1);
    assert_eq!(to.items[0].stack, Stack::new(Item::LEAD, 1));
}

fn check_boat_removal(command: Option<&str>, returns_boat: bool) {
    use crate::agent::PermissionLevel;
    use crate::commands::{LevelRef, Server};
    use crate::rules::GameRules;
    use crate::world::terrain::Dimension;

    let mut w = world();
    let kind = CartKind::Boat { wood: 0, chest: true };
    let cargo = Stack::new(Item::DIAMOND, 3);
    for resolved in [false, true] {
        for drops in [false, true] {
            let (mut to, id, horse) = waiting_boat();
            to.entity_drops = drops;
            let boat = to.cart_mut(id).unwrap();
            boat.kind = kind;
            boat.slots[0] = Some(cargo);
            if resolved {
                let holder = to.arrive(&horse, AT + DVec3::X, None, 0., false).unwrap();
                to.tick_boat_leashes(0.05, &w, &Ctx::overworld(Vec::new(), 1.));
                to.sync_chunk_entities(&mut w);
                assert_eq!(to.cart(id).unwrap().leash, Some(lead(holder)));
            }
            if let Some(line) = command {
                let mut rules = GameRules::default();
                rules.set("entity_drops", &drops.to_string()).unwrap();
                let level = LevelRef { dimension: Dimension::Overworld, world: &mut w, entities: &mut to };
                let mut server = Server::new(vec![], Dimension::Overworld, vec![level], &rules, 1);
                let reply = server.run_as_server(PermissionLevel::Owners, AT.as_ivec3(), line);
                assert!(reply.errors.is_empty(), "{line}: {:?}", reply.errors);
            } else {
                assert!(to.hurt_cart_by(AT + DVec3::new(0., 0.3, -3.), DVec3::Z, 5., false, 5.));
            }
            assert!(to.cart(id).is_none());
            let mut leads = to.items.iter().filter(|i| i.stack.item == Item::LEAD);
            let lead = leads.next().map(|i| (i.stack, i.pos, i.pickup_delay));
            assert_eq!(lead, resolved.then(|| (Stack::new(Item::LEAD, 1), AT, 0.5)));
            assert!(leads.next().is_none());
            assert_eq!(to.items.iter().any(|i| i.stack == cargo), drops);
            assert_eq!(to.items.iter().any(|i| i.stack.item == kind.item()), drops && returns_boat);
            assert_eq!(to.items.len(), usize::from(resolved) + usize::from(drops) + usize::from(drops && returns_boat));
        }
    }
}

#[test]
fn breaking_a_boat_drops_only_a_resolved_lead_once() {
    check_boat_removal(None, true);
}

#[test]
fn kill_releases_a_boats_lead_and_deferred_damage_removal_cannot_drop_it_twice() {
    check_boat_removal(Some("/kill @e[type=oak_chest_boat]"), false);
    check_boat_removal(Some("/damage @e[type=oak_chest_boat,limit=1] 5"), true);
}
