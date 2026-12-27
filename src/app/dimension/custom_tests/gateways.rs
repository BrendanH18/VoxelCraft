use super::*;

mod first_trip;

// A generated return gateway of seed 42 from the End decoration fixture.
const GATEWAY: IVec3 = IVec3::new(-1557, 64, -1538);
const EXIT: IVec3 = IVec3::new(100, 50, 0);
const THERE: DVec3 = DVec3::new(100.5, 50.0, 0.5);

fn gateway_room(f: &Folder, fight: bool) -> Game {
    end_room(f, fight);
    let mut game =
        open(f, &["--dimension", ROOM, "--pose", "-1556.5,64,-1537.5,0,0"], false, Arc::new(Installed::none()));
    assert_eq!(game.dimension.name(), ROOM);
    assert_eq!(game.mobs.entities.fight.is_some(), fight);
    game.world.load_ground_now(GATEWAY, 0);
    assert!(!game.update_arrival());
    assert_eq!(game.world.get_block(GATEWAY), Some(Block::END_GATEWAY));
    assert_eq!(game.world.return_gateway_exit(GATEWAY), Some(EXIT));
    game.world.set_simulation_players_with_host(Some(game.session.player.pos), [], [false]);
    game
}

#[test]
fn a_custom_return_gateway_takes_the_host_without_a_fight() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-host");
    let mut game = gateway_room(&f, false);
    let vel = DVec3::new(0.25, 1.0, -0.5);
    game.session.player.vel = vel;
    game.update_portal();
    assert!(game.process_portal());
    assert!(game.update_arrival(), "wait for the distant column");
    game.world.load_ground_now(EXIT, 0);
    let before = game.world.get_block(EXIT);
    assert!(!game.update_arrival());
    assert_eq!(game.world.get_block(EXIT), before, "an exact exit builds nothing");
    assert_eq!(game.dimension.name(), ROOM);
    assert_eq!((game.session.player.pos, game.session.player.vel), (THERE, vel));
    assert!(game.level_index(Dimension::End).is_none());
    assert!(game.credits.is_none());
}

#[test]
fn a_custom_return_gateway_takes_a_guest_and_spectator_clicks() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use voxelcraft::rules::GameMode;
    let f = Folder::new("gateway-guest");
    let mut game = gateway_room(&f, false);
    let here = game.session.player.pos;
    game.agents.insert("Guest".into(), voxelcraft::agent::Agent::new(here));
    let guest = game.agents.players.get_mut("Guest").unwrap();
    guest.active = true;
    guest.lan_guest = true;
    guest.agent.session.player.vel = DVec3::Z;
    game.guest_portals();
    assert_eq!(game.agents.players["Guest"].gateway, Some(GATEWAY));
    assert!(game.player_trips.is_empty());
    game.world.load_ground_now(EXIT, 0);
    game.guest_portals();
    let guest = &game.agents.players["Guest"];
    assert_eq!(guest.gateway, None);
    assert_eq!((guest.agent.session.player.pos, guest.agent.session.player.vel), (THERE, DVec3::Z));
    assert_eq!(game.session.player.pos, here);

    // The same block is cooling for other travellers. Spectators ask for
    // the destination directly, without entityInside.
    game.update_portal();
    assert!(!game.process_portal());
    let facing = here - DVec3::new(2.0, 1.0, 0.0);
    game.session.set_mode(GameMode::Spectator);
    game.session.player.pos = facing;
    assert!(game.spectator_use(None));
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, THERE);
    let guest = game.agents.players.get_mut("Guest").unwrap();
    guest.agent.session.set_mode(GameMode::Spectator);
    guest.agent.session.player.pos = facing;
    guest.agent.session.player.yaw = 0.0;
    assert!(game.spectator_use(Some("Guest")));
    game.guest_portals();
    assert_eq!(game.agents.players["Guest"].agent.session.player.pos, THERE);
    assert_eq!(game.dimension.name(), ROOM);
}

#[test]
fn a_custom_gateway_cannot_create_an_exit_even_with_a_dragon_fight() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-fight");
    let mut game = gateway_room(&f, true);
    let cell = GATEWAY + IVec3::X * 5;
    assert!(game.world.set_block(cell, Block::END_GATEWAY));
    assert_eq!(game.world.return_gateway_exit(cell), None);
    assert!(game.world.find_gateway_exit(cell).is_none());
    game.session.set_mode(voxelcraft::rules::GameMode::Spectator);
    game.session.player.pos = cell.as_dvec3() + DVec3::new(-1.5, -1.0, 0.5);
    assert!(game.spectator_use(None));
    assert_eq!(game.arrival, None);
    assert!(game.view.bar.shown(0.0).is_some());
    assert_eq!(game.mobs.entities.fight.as_ref().unwrap().gateway_exit(cell), None);
    // A previously linked gateway in the very same level can still be used.
    game.mobs.entities.fight.as_mut().unwrap().link_gateways(cell, EXIT);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = gateway_room(&f, false);
    game.enter_gateway(cell);
    assert!(matches!(game.arrival, Some(Arrival::Gateway { exit, kind: GatewayKind::Linked, .. }) if exit == EXIT));
    game.world.load_ground_now(EXIT, 6);
    let before = game.world.get_block(EXIT);
    assert!(!game.update_arrival());
    assert_eq!(game.world.get_block(EXIT), before, "no gateway built in a custom level");
    assert_eq!(game.session.player.pos, game.world.gateway_arrival(EXIT));
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let game = gateway_room(&f, true);
    assert_eq!(game.mobs.entities.fight.as_ref().unwrap().gateway_exit(cell), Some(EXIT));
}

#[test]
fn a_link_in_a_flat_level_uses_the_tallest_block_beside_the_exit() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-flat");
    workshop(&f);
    let mut game = open(&f, &["--dimension", ROOM, "--pose", "8.5,64,8.5,0,0"], false, Arc::new(Installed::none()));
    assert!(game.world.generator.end().is_none());
    let entry = IVec3::new(8, 64, 8);
    let exit = IVec3::new(16, 70, 16);
    game.world.load_ground_now(exit, 6);
    assert!(game.world.set_block(entry, Block::END_GATEWAY));
    assert!(game.world.set_block(exit + IVec3::X, Block::STONE));
    game.mobs.entities.gateways_mut().link(entry, exit);
    game.update_portal();
    assert!(game.process_portal());
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, DVec3::new(17.5, 71.0, 16.5));
    assert_eq!(game.world.get_block(exit), Some(Block::AIR));
    assert_eq!(game.dimension.name(), ROOM);
}

#[test]
fn custom_gateways_keep_dropped_items_while_the_exit_loads_and_across_a_save() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-item");
    let mut game = gateway_room(&f, false);
    let here = game.session.player.pos;
    let stack = Stack::new(Item::DIAMOND, 7);
    game.mobs.entities.pop_item_at(stack, here);
    let vel = DVec3::new(0.125, 0.25, -0.5);
    game.mobs.entities.items[0].vel = vel;
    let cell = GATEWAY + IVec3::X * 5;
    assert!(game.world.set_block(cell, Block::END_GATEWAY));
    game.mobs.entities.gateways_mut().link(cell, EXIT);
    let other = Stack::new(Item::COAL, 3);
    game.mobs.entities.pop_item_at(other, here + DVec3::X * 5.0);
    game.entity_portals();
    assert!(game.mobs.entities.items.is_empty());
    assert_eq!(game.portal_arrivals.len(), 2);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = gateway_room(&f, false);
    assert_eq!(game.portal_arrivals.len(), 2);
    game.world.load_ground_now(EXIT, 6);
    game.resolve_waiting();
    let items = &game.mobs.entities.items;
    assert_eq!(items.len(), 2);
    let item = items.iter().find(|i| i.stack == stack).unwrap();
    assert_eq!((item.pos, item.vel), (THERE, vel));
    assert_eq!(item.portal_cooldown, crate::entity::portal_travel::ENTITY_PORTAL_COOLDOWN);
    let linked = items.iter().find(|i| i.stack == other).unwrap();
    assert_eq!(linked.pos, game.world.gateway_arrival(EXIT));
    assert!(game.portal_arrivals.is_empty());
    assert_eq!(game.session.player.pos, here);
    assert_eq!(game.dimension.name(), ROOM);
}

#[test]
fn a_boat_using_a_gateway_keeps_its_local_identity_and_lead_until_the_next_leash_tick() {
    use crate::entity::{MobKind, PlayerId, leash::Leash, minecart::CartKind};

    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-boat");
    let mut game = gateway_room(&f, false);
    let here = game.session.player.pos;
    let e = &mut game.mobs.entities;
    let id = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, here);
    e.cart_mut(id).unwrap().leash = Some(Leash::Player(PlayerId::HOST));
    e.spawn(MobKind::Pig, here);
    e.ensure_mob_ids();
    e.mobs[0].riding = Some(id);
    let uid = e.mobs[0].uid;
    game.entity_portals();
    assert_eq!(game.portal_arrivals.len(), 1);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = gateway_room(&f, false);
    // A newly summoned resident must not steal a queued traveller's ID.
    let e = &mut game.mobs.entities;
    let other = e.spawn_cart(CartKind::Rideable, here);
    e.spawn(MobKind::Cow, here);
    e.ensure_mob_ids();
    assert_ne!(id, other);
    assert_ne!(uid, e.mobs[0].uid);
    game.world.load_ground_now(EXIT, 0);
    game.resolve_waiting();
    assert!(game.portal_arrivals.is_empty());
    let e = &game.mobs.entities;
    let boat = e.cart(id).unwrap();
    assert_eq!((boat.pos, boat.leash), (THERE, Some(Leash::Player(PlayerId::HOST))));
    let pig = e.mobs.iter().find(|m| m.uid == uid).unwrap();
    assert_eq!((pig.kind, pig.riding), (MobKind::Pig, Some(id)));
    assert_eq!(e.cart(other).unwrap().pos, here);
}

#[test]
fn the_hosts_vehicle_resumes_a_saved_gateway_trip_in_the_same_level() {
    use crate::entity::{PlayerId, leash::Leash, minecart::CartKind};

    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-host-boat");
    let mut game = gateway_room(&f, false);
    let id = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, game.session.player.pos);
    let boat = game.mobs.entities.cart_mut(id).unwrap();
    boat.rider = Some(PlayerId::HOST);
    boat.leash = Some(Leash::Player(PlayerId::HOST));
    game.session.player.vehicle = Some(id);
    game.update_vehicle_portal();
    assert!(game.process_portal() && game.update_arrival());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.update_arrival());
    game.world.load_ground_now(EXIT, 0);
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.vehicle, Some(id));
    let boat = game.mobs.entities.cart(id).unwrap();
    assert_eq!((boat.pos, boat.leash), (THERE, Some(Leash::Player(PlayerId::HOST))));
    assert_eq!(boat.seat_for(PlayerId::HOST), Some(game.session.player.pos));
    assert!(game.portal_arrivals.is_empty());
}

#[test]
fn an_unlinked_custom_gateway_leaves_the_original_cart_on_cooldown() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::entity::minecart::CartKind;
    let f = Folder::new("gateway-cart");
    let mut game = gateway_room(&f, false);
    let cell = GATEWAY + IVec3::X * 5;
    assert!(game.world.set_block(cell, Block::END_GATEWAY));
    let pos = game.session.player.pos + DVec3::X * 5.0;
    let id = game.mobs.entities.spawn_cart(CartKind::Rideable, pos);
    game.entity_portals();
    let cart = game.mobs.entities.cart(id).unwrap();
    assert_eq!(cart.pos, pos);
    assert_eq!(cart.portal_cooldown, crate::entity::portal_travel::ENTITY_PORTAL_COOLDOWN);
    assert!(game.mobs.entities.gateways().cooling(cell));
    assert!(game.portal_arrivals.is_empty());
    assert!(game.mobs.entities.gateways().exit(cell).is_none());
}

#[test]
fn the_hosts_pearl_leaves_the_boat_behind_only_at_a_gateway_with_an_exit() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::entity::{PlayerId, minecart::CartKind};
    let f = Folder::new("gateway-mounted-pearl");
    let mut game = gateway_room(&f, false);
    game.world.load_ground_now(EXIT, 0);
    let here = game.session.player.pos - DVec3::X * 4.0;
    let boat = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, here);
    game.mobs.entities.cart_mut(boat).unwrap().rider = Some(PlayerId::HOST);
    game.session.player.vehicle = Some(boat);

    // The same pearl flies through a block with no destination first.
    let unlinked = GATEWAY - IVec3::X * 2;
    assert!(game.world.set_block(unlinked, Block::END_GATEWAY));
    let from = unlinked.as_dvec3() + DVec3::new(-0.5, 0.6, 0.5);
    game.mobs.entities.throw_pearl(PlayerId::HOST, from, DVec3::X, DVec3::ZERO);
    game.update_mobs(0.05);
    assert!(game.mobs.entities.gateways().cooling(unlinked));
    assert_eq!(game.mobs.entities.pearls.len(), 1);
    assert!(game.arrival.is_none());
    assert_eq!(game.session.player.vehicle, Some(boat));
    assert_eq!(game.mobs.entities.cart(boat).unwrap().rider, Some(PlayerId::HOST));

    game.update_mobs(0.05);
    assert!(game.mobs.entities.pearls.is_empty());
    assert!(game.mobs.entities.gateways().cooling(GATEWAY));
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, THERE);
    assert_eq!(game.mobs.entities.cart(boat).unwrap().pos, here);
    game.ride_minecarts(Default::default());
    assert_eq!(game.session.player.pos, THERE, "a seat tick must not pull the host back");
    assert_eq!(game.session.player.vehicle, None);
    assert!(!game.mobs.entities.cart(boat).unwrap().occupied());
}

#[test]
fn a_guests_pearl_uses_the_custom_return_gateway_and_starts_its_cooldown() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-pearl");
    let mut game = gateway_room(&f, false);
    let here = game.session.player.pos;
    game.world.load_ground_now(EXIT, 0);
    game.agents.insert("Guest".into(), voxelcraft::agent::Agent::new(here - DVec3::X * 3.0));
    let guest = game.agents.players.get_mut("Guest").unwrap();
    guest.active = true;
    guest.lan_guest = true;
    let from = here + DVec3::new(-1.0, 0.6, 0.0);
    game.mobs.entities.throw_pearl(guest.id, from, DVec3::X, DVec3::ZERO);
    game.update_mobs(0.05);
    assert_eq!(game.agents.players["Guest"].agent.session.player.pos, THERE);
    assert!(game.mobs.entities.pearls.is_empty());
    assert!(game.mobs.entities.gateways().cooling(GATEWAY));
    game.update_portal();
    assert!(!game.process_portal());
    assert_eq!(game.session.player.pos, here);
}

#[test]
fn a_shulker_bullet_uses_the_custom_return_gateway_in_its_own_tick() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-bullet");
    let mut game = gateway_room(&f, false);
    game.world.load_ground_now(EXIT, 0);
    let from = game.session.player.pos + DVec3::new(-1.0, 0.5, 0.0);
    let bullet = serde_json::json!([{"pos": from.to_array(), "motion": [1.0, 0.0, 0.0]}]);
    game.mobs.entities.load_props(&[("shulker_bullets".into(), bullet.to_string())].into());
    game.update_mobs(0.05);
    let bullets = &game.mobs.entities.shulker_bullets;
    assert_eq!(bullets.len(), 1);
    assert_eq!(bullets[0].pos, THERE);
    assert_eq!(bullets[0].portal_cooldown, crate::entity::portal_travel::ENTITY_PORTAL_COOLDOWN);
    assert!(game.mobs.entities.gateways().cooling(GATEWAY));
}

#[test]
fn gateway_cooldown_is_local_to_the_level_and_survives_a_reload_without_a_fight() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::entity::dragon::gateway::COOLDOWN_TICKS;
    let f = Folder::new("gateway-cooldown");
    let mut game = gateway_room(&f, false);
    game.update_mobs(0.05);
    assert_eq!(game.mobs.entities.gateways().get(GATEWAY).unwrap().age, 1);
    game.update_portal();
    assert_eq!(game.mobs.entities.gateways().get(GATEWAY).unwrap().cooldown, COOLDOWN_TICKS);
    let i = game.open_level(Dimension::End);
    assert!(!game.levels[i].entities.gateways().cooling(GATEWAY));
    let end = &game.levels[i].world;
    let fresh = end.generator.end().unwrap().gateways()[0];
    assert!(end.find_gateway_exit(fresh).is_some());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = gateway_room(&f, false);
    for _ in 1..COOLDOWN_TICKS {
        game.update_mobs(0.05);
    }
    game.update_portal();
    assert!(!game.process_portal());
    assert_eq!(game.mobs.entities.gateways().get(GATEWAY).unwrap().cooldown, 1);
    game.update_mobs(0.05);
    game.update_portal();
    assert!(game.process_portal());
}

#[test]
fn a_custom_gateway_carries_the_hosts_vehicle_only_if_it_leads_somewhere() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    use crate::entity::{PlayerId, minecart::CartKind};
    let f = Folder::new("gateway-ride");
    let mut game = gateway_room(&f, false);
    let here = game.session.player.pos;
    let unlinked = GATEWAY + IVec3::X * 5;
    assert!(game.world.set_block(unlinked, Block::END_GATEWAY));
    let id = game.mobs.entities.spawn_cart(CartKind::Rideable, here + DVec3::X * 5.0);
    game.mobs.entities.cart_mut(id).unwrap().rider = Some(PlayerId::HOST);
    game.session.player.vehicle = Some(id);
    game.update_vehicle_portal();
    assert!(!game.process_portal());
    assert_eq!(game.session.player.vehicle, Some(id));
    assert!(game.carried_vehicle.is_none());
    game.portal_cooldown = 0.0;
    let cart = game.mobs.entities.cart_mut(id).unwrap();
    cart.pos = here;
    cart.vel = DVec3::X;
    game.update_vehicle_portal();
    assert!(game.process_portal());
    assert!(game.mobs.entities.minecarts.is_empty());
    game.world.load_ground_now(EXIT, 0);
    assert!(!game.update_arrival());
    let cart = game.mobs.entities.cart(game.session.player.vehicle.unwrap()).unwrap();
    assert_eq!((cart.pos, cart.vel, cart.rider), (THERE, DVec3::X, Some(PlayerId::HOST)));
    assert_eq!(game.dimension.name(), ROOM);
}
