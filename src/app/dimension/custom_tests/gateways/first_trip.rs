//! Interrupted first trips in the built-in End, using the real exit search and level files.

use super::*;
use crate::entity::{MobKind, PlayerId, leash::Leash, minecart::CartKind};

// This gateway of seed 3 finds no end stone. The island centre is
// across a chunk boundary from the exit, six blocks to its east.
const ENTRY: IVec3 = IVec3::new(-1, 75, 96);
const VOID_EXIT: IVec3 = IVec3::new(-19, 85, 1277);
const ISLAND: IVec3 = IVec3::new(-13, 75, 1280);

fn first_gateway(f: &Folder) -> Game {
    let args = ["--seed", "3", "--dimension", "end", "--pose", "-0.5,75,96.5,0,0"];
    let mut game = open(f, &args, false, Arc::new(Installed::none()));
    assert_eq!(game.dimension, Dimension::End);
    game.world.load_ground_now(ENTRY, 1);
    game.world.build_gateway(ENTRY);
    game.world.set_simulation_players_with_host(Some(game.session.player.pos), [], [false]);
    assert_eq!(game.mobs.entities.gateways().exit(ENTRY), None);
    assert!(!game.world.ground_loaded(VOID_EXIT, 0));
    game
}

fn check_new_gateway(game: &Game) -> DVec3 {
    for cell in crate::world::end_portal::java_island(ISLAND) {
        assert_eq!(game.world.get_block(cell), Some(Block::END_STONE), "missing island block at {cell}");
    }
    assert_eq!(game.world.get_block(VOID_EXIT), Some(Block::END_GATEWAY));
    assert_eq!(game.mobs.entities.gateways().exit(ENTRY), Some(VOID_EXIT));
    assert_eq!(game.mobs.entities.gateways().exit(VOID_EXIT), Some(ENTRY));
    let landing = game.world.gateway_arrival(VOID_EXIT);
    assert_eq!(game.world.get_block(landing.floor().as_ivec3() - IVec3::Y), Some(Block::END_STONE));
    landing
}

fn save_during_first_pearl_trip(game: &mut Game) {
    let from = ENTRY.as_dvec3() + DVec3::new(-0.5, 0.6, 0.5);
    game.mobs.entities.throw_pearl(PlayerId::HOST, from, DVec3::X, DVec3::ZERO);
    game.update_mobs(0.05);
    assert!(game.mobs.entities.pearls.is_empty());
    assert!(game.mobs.entities.gateways().cooling(ENTRY));
    assert!(game.update_arrival());
    assert_eq!(game.session.player.pos, VOID_EXIT.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    game.save();
    assert_eq!(game.save_error, None);
}

#[test]
fn a_mounted_hosts_pearl_resumes_over_the_void_without_bringing_the_boat() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-gateway-mounted-pearl");
    let mut game = first_gateway(&f);
    let here = game.session.player.pos - DVec3::X * 3.0;
    let boat = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, here);
    game.mobs.entities.cart_mut(boat).unwrap().rider = Some(PlayerId::HOST);
    game.session.player.vehicle = Some(boat);
    save_during_first_pearl_trip(&mut game);
    drop(game);
    let saved = Storage::new(f.0.join("world")).load_level().unwrap();
    assert!(saved.props.contains_key("host_gateway"));
    assert!(!saved.props.contains_key("portal_arrivals"));

    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert_eq!(game.session.player.vehicle, None);
    assert!(game.carried_vehicle.is_none());
    assert!(game.update_arrival());
    game.world.load_ground_now(VOID_EXIT, 16);
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, check_new_gateway(&game));
    game.world.load_ground_now(ENTRY, 1);
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    let boat = game.mobs.entities.cart(boat).unwrap();
    assert_eq!(boat.pos, here);
    assert!(!boat.occupied());
}

#[test]
fn a_legacy_pearl_trip_on_foot_recovers_the_island_without_a_player_portal_cooldown() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-gateway-legacy-pearl");
    let mut game = first_gateway(&f);
    game.session.player.pos -= DVec3::X * 3.0;
    save_during_first_pearl_trip(&mut game);
    drop(game);

    // Before host_gateway, a pearl skipped the player's portal processor.
    let root = Storage::new(f.0.join("world"));
    let mut level = root.load_level().unwrap();
    assert_eq!(level.props["portal_cooldown"], "0");
    assert!(level.props.remove("host_gateway").is_some());
    root.save_level(&level).unwrap();

    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.update_arrival());
    game.world.load_ground_now(VOID_EXIT, 16);
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, check_new_gateway(&game));
    assert_eq!(game.portal_cooldown, PORTAL_COOLDOWN);
}

#[test]
fn legacy_gateway_recovery_requires_one_cooling_entry_and_the_exact_loading_position() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-gateway-ambiguous");
    let mut game = first_gateway(&f);
    let here = game.session.player.pos;
    let target = VOID_EXIT.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    game.session.player.pos = target;
    game.restore_host_gateway(None);
    assert!(game.arrival.is_none(), "no cooling entry");

    // The loading position could belong to another traveller in the queue.
    game.mobs.entities.spawn_cart(CartKind::Rideable, here);
    game.entity_portals();
    assert_eq!(game.portal_arrivals.len(), 1);
    assert!(game.mobs.entities.gateways().cooling(ENTRY));
    game.restore_host_gateway(None);
    assert!(game.arrival.is_none(), "waiting cart");
    game.portal_arrivals.clear();
    for offset in [DVec3::X * 0.125, DVec3::Y] {
        game.session.player.pos = target + offset;
        game.restore_host_gateway(None);
        assert!(game.arrival.is_none(), "wrong position by {offset}");
    }

    // Both entries have the same direction, so both searches would match.
    game.session.player.pos = target;
    game.mobs.entities.gateways_mut().trigger(ENTRY + IVec3::Y * 5);
    game.restore_host_gateway(None);
    assert!(game.arrival.is_none(), "two cooling entries");

    let gateways = game.mobs.entities.gateways_mut();
    gateways.list.retain(|g| g.pos == ENTRY);
    gateways.link(ENTRY, VOID_EXIT);
    game.restore_host_gateway(None);
    assert!(game.arrival.is_none(), "already linked");
}

#[test]
fn the_hosts_boat_resumes_the_first_gateway_trip_over_the_void() {
    if crate::app::isolated_pack_test() {
        reopen_first_boat_trip(false);
    }
}

#[test]
fn a_legacy_boat_save_one_above_the_exit_recovers_the_first_gateway_trip_over_the_void() {
    if crate::app::isolated_pack_test() {
        reopen_first_boat_trip(true);
    }
}

fn reopen_first_boat_trip(legacy: bool) {
    let f = Folder::new("first-gateway-boat");
    let mut game = first_gateway(&f);
    let here = game.session.player.pos;
    let vel = DVec3::new(0.125, 0.0, -0.25);
    let lead = Some(Leash::Player(PlayerId::HOST));
    let e = &mut game.mobs.entities;
    let id = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, here);
    let boat = e.cart_mut(id).unwrap();
    boat.rider = Some(PlayerId::HOST);
    boat.leash = lead;
    boat.vel = vel;
    game.session.player.vehicle = Some(id);
    e.spawn(MobKind::Pig, here);
    e.ensure_mob_ids();
    e.mobs[0].riding = Some(id);
    let uid = e.mobs[0].uid;
    game.update_vehicle_portal();
    assert!(game.process_portal() && game.update_arrival());
    let kind = GatewayKind::New { entry: ENTRY, island: Some(ISLAND) };
    let trip = Some(Arrival::Gateway { exit: VOID_EXIT, kind, vel });
    assert_eq!(game.arrival, trip);
    assert!(game.mobs.entities.minecarts.is_empty() && game.mobs.entities.mobs.is_empty());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    if legacy {
        // The old writer saved a plain "at" route, a block above the
        // gateway, with no indication it still owed the island and link.
        let root = Storage::new(f.0.join("world"));
        let mut level = root.load_level().unwrap();
        let queue = level.props.get_mut("portal_arrivals").unwrap();
        let mut data: serde_json::Value = serde_json::from_str(queue).unwrap();
        let arrival = data[0].as_object_mut().unwrap();
        arrival.remove("gateway_entry");
        arrival.remove("gateway_island");
        arrival.get_mut("pos").unwrap()[1] = (VOID_EXIT.y + 1).into();
        *queue = data.to_string();
        root.save_level(&level).unwrap();
    }
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert_eq!(game.arrival, trip);
    assert!(game.update_arrival());
    game.world.load_ground_now(VOID_EXIT, 0);
    assert!(game.update_arrival(), "the island needs more than the gateway's column");
    game.world.load_ground_now(VOID_EXIT, 16);
    assert!(!game.update_arrival());
    let landing = check_new_gateway(&game);
    assert!(game.portal_arrivals.is_empty() && game.carried_vehicle.is_none());
    assert_eq!(game.session.player.vehicle, Some(id));
    let e = &game.mobs.entities;
    let boat = e.cart(id).unwrap();
    assert_eq!((boat.pos, boat.vel, boat.leash), (landing, vel, lead));
    assert_eq!(boat.seat_for(PlayerId::HOST), Some(game.session.player.pos));
    assert_eq!((e.mobs[0].uid, e.mobs[0].riding), (uid, Some(id)));
    assert_eq!((e.minecarts.len(), e.mobs.len()), (1, 1));
}

#[test]
fn the_host_on_foot_resumes_the_first_gateway_trip_over_the_void() {
    if crate::app::isolated_pack_test() {
        reopen_first_trip_on_foot(false);
    }
}

#[test]
fn a_legacy_host_at_the_loading_position_recovers_the_first_gateway_trip_over_the_void() {
    if crate::app::isolated_pack_test() {
        reopen_first_trip_on_foot(true);
    }
}

fn reopen_first_trip_on_foot(legacy: bool) {
    let f = Folder::new("first-gateway-host");
    let mut game = first_gateway(&f);
    let vel = DVec3::new(0.125, 0.25, -0.5);
    game.session.player.vel = vel;
    game.update_portal();
    assert!(game.process_portal() && game.update_arrival());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    if legacy {
        let root = Storage::new(f.0.join("world"));
        let mut level = root.load_level().unwrap();
        assert!(level.props.remove("host_gateway").is_some());
        root.save_level(&level).unwrap();
    }
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.update_arrival());
    game.world.load_ground_now(VOID_EXIT, 16);
    assert!(!game.update_arrival());
    let landing = check_new_gateway(&game);
    assert_eq!(game.session.player.pos, landing);
    assert_eq!(game.session.player.vel, if legacy { DVec3::ZERO } else { vel });
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.arrival.is_none() && game.portal_arrivals.is_empty());
    game.world.load_ground_now(VOID_EXIT, 16);
    assert_eq!(check_new_gateway(&game), landing);
    assert_eq!(game.session.player.pos, landing);
}

#[test]
fn a_queued_boat_resumes_the_first_gateway_trip_over_the_void() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-gateway-queued");
    let mut game = first_gateway(&f);
    let here = game.session.player.pos;
    let id = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, here);
    let lead = Some(Leash::Player(PlayerId::HOST));
    game.mobs.entities.cart_mut(id).unwrap().leash = lead;
    game.entity_portals();
    assert_eq!(game.portal_arrivals.len(), 1);
    assert!(game.mobs.entities.minecarts.is_empty());
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.arrival.is_none());
    game.world.load_ground_now(VOID_EXIT, 0);
    game.resolve_waiting();
    assert_eq!(game.portal_arrivals.len(), 1);
    game.world.load_ground_now(VOID_EXIT, 16);
    game.resolve_waiting();
    let landing = check_new_gateway(&game);
    let boat = game.mobs.entities.cart(id).unwrap();
    assert_eq!((boat.pos, boat.leash), (landing, lead));
    assert!(game.portal_arrivals.is_empty());
    assert_eq!(game.session.player.pos, here);
}

#[test]
fn a_first_gateway_trip_to_existing_ground_can_be_saved_before_streaming_moves_the_host() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("first-gateway-land");
    let start = |args: &[&str]| open(&f, args, false, Arc::new(Installed::none()));
    let mut game = start(&["--dimension", "end", "--pose", "0.5,75,0.5,0,0"]);
    let entry = game.world.generator.end().unwrap().gateways()[0];
    game.world.load_ground_now(entry, 1);
    game.world.build_gateway(entry);
    let here = entry.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    game.session.player.pos = here;
    game.update_portal();
    assert!(game.process_portal());
    let Some(Arrival::Gateway { exit, kind: GatewayKind::New { island: None, .. }, .. }) = game.arrival else {
        panic!("expected a first trip to an existing island");
    };
    assert_eq!(game.session.player.pos, here);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let posed = start(&["--pose", "0.5,75,0.5,0,0"]);
    assert!(posed.arrival.is_none());
    assert_eq!(posed.session.player.pos, DVec3::new(0.5, 75.0, 0.5));
    drop(posed);

    let mut game = start(&[]);
    assert!(game.update_arrival());
    game.world.load_ground_now(exit, 6);
    assert!(!game.update_arrival());
    assert_eq!(game.mobs.entities.gateways().exit(entry), Some(exit));
    assert_eq!(game.world.get_block(exit), Some(Block::END_GATEWAY));
    assert_eq!(game.session.player.pos, game.world.gateway_arrival(exit));
}
