//! Host vehicle departures across levels and through failed saves.

use super::*;
use crate::entity::{MobKind, PlayerId, leash::Leash, minecart::CartKind, mounts::MOB_VEHICLE, targets::Key};
use glam::IVec2;

#[test]
fn a_queued_gateway_reserves_its_boat_and_passengers_without_region_records() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("gateway-legacy-ids");
    let mut app = app(&f, &["--pose", "8.5,64,8.5,0,0"]);
    let mods = Arc::new(Installed::none());
    let (data, lock) = app.prepare_world("world", None, false, true, &mods).unwrap();
    let mut game = Game::start(f.shell(mods, false), &app.args, &f.0, "world", None, data);
    game.session_lock = lock;
    assert!(!game.world.writes_records());
    let at = game.session.player.pos;
    let entry = at.as_ivec3();
    let exit = entry + IVec3::X * 512;
    game.world.load_test_column(IVec2::ZERO, 63);
    game.world.set_simulation_players_with_host(Some(at), [], [false]);
    game.world.set_block(entry, Block::END_GATEWAY);
    game.agents.insert("Guest".into(), voxelcraft::agent::Agent::new(AT));
    let guest = game.agents.players["Guest"].id;
    let e = &mut game.mobs.entities;
    let parked = e.spawn_cart(CartKind::Rideable, AT);
    e.cart_mut(parked).unwrap().rider = Some(guest);
    e.park_vehicle(guest, parked);
    e.gateways_mut().link(entry, exit);
    let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
    e.spawn(MobKind::Pig, at);
    e.spawn(MobKind::Villager, at);
    e.ensure_mob_ids();
    let (pig, villager) = (e.mobs[0].uid, e.mobs[1].uid);
    e.mobs[0].riding = Some(boat);
    e.mobs[1].riding = Some(MOB_VEHICLE | pig);
    game.entity_portals();
    assert_eq!(game.portal_arrivals.len(), 1);
    // Another mob can be saved before the tick that gives it an ID.
    game.mobs.entities.spawn(MobKind::Sheep, AT);
    assert_eq!(game.mobs.entities.mobs[0].uid, 0);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let saved = Storage::new(f.0.join("world")).load_level().unwrap();
    assert!(!saved.props.contains_key("entity_ids"));

    let check = |game: &mut Game| {
        let e = &mut game.mobs.entities;
        assert!(e.minecarts.is_empty());
        assert_eq!(e.mobs[0].kind, MobKind::Sheep);
        assert!(![pig, villager].contains(&e.mobs[0].uid), "the loader assigned a waiting ID");
        let other = e.spawn_cart(CartKind::Rideable, at);
        e.spawn(MobKind::Cow, at);
        e.ensure_mob_ids();
        assert!(![parked, boat].contains(&other));
        assert!(![pig, villager].contains(&e.mobs[1].uid));
        assert_eq!(e.resume_vehicle(guest), Some(parked));
        game.world.load_ground_now(exit, 6);
        game.resolve_waiting();
        assert!(game.portal_arrivals.is_empty());
        let e = &game.mobs.entities;
        assert_eq!(e.cart(boat).unwrap().pos, game.world.gateway_arrival(exit));
        assert_eq!(e.cart(other).unwrap().pos, at);
        assert_eq!(e.vehicle_riders(parked), [guest]);
        assert_eq!(e.mobs.iter().find(|m| m.uid == pig).unwrap().riding, Some(boat));
        assert_eq!(e.mobs.iter().find(|m| m.uid == villager).unwrap().riding, Some(MOB_VEHICLE | pig));
    };
    check(&mut open(&f, &[], false, Arc::new(Installed::none())));
    let mut game = open(&f, &["--dimension", "nether"], false, Arc::new(Installed::none()));
    assert_eq!(game.mobs.entities.spawn_cart(CartKind::Rideable, AT), parked, "the Nether has its own IDs");
    let overworld = game.level_index(Dimension::Overworld).unwrap();
    game.with_level(overworld, check);
}

#[test]
fn a_saved_end_platform_trip_turns_the_hosts_trader_llama_motion_once() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("end-llama-motion");
    let mut game = open(&f, &["--pose", "4.5,64,6.5,0,0"], false, Arc::new(Installed::none()));
    let at = game.session.player.pos;
    game.world.load_test_column(IVec2::ZERO, 63);
    game.world.set_block(at.as_ivec3(), Block::END_PORTAL);
    let e = &mut game.mobs.entities;
    e.spawn(MobKind::TraderLlama, at);
    e.ensure_mob_ids();
    let llama = &mut e.mobs[0];
    llama.mount.as_mut().unwrap().rider = Some(PlayerId::HOST);
    llama.yaw = 0.0;
    llama.vel = DVec3::new(0.25, 0.125, -0.5);
    game.session.player.vehicle = Some(MOB_VEHICLE | llama.uid);
    game.update_vehicle_portal();
    assert!(game.process_portal() && game.update_arrival());
    assert_eq!(game.dimension, Dimension::End);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    game.world.load_ground_now(crate::world::end::SPAWN, 2);
    assert!(!game.update_arrival());
    let llama = game.mobs.entities.mount(game.session.player.vehicle.unwrap()).unwrap();
    assert_eq!(llama.kind, MobKind::TraderLlama);
    assert_eq!(llama.yaw, std::f32::consts::PI);
    assert!(llama.vel.abs_diff_eq(DVec3::new(-0.25, 0.125, 0.5), 1e-6), "{:?}", llama.vel);
}

#[test]
fn failed_or_interrupted_departures_restore_the_hosts_boat_with_its_local_references() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("boat-save-failure");
    let mut game = open(&f, &["--pose", "0.5,64,0.5,0,0"], false, Arc::new(Installed::none()));
    game.world.load_test_column(IVec2::ZERO, 63);
    let e = &mut game.mobs.entities;
    let pos = AT + DVec3::X * 0.125;
    let id = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, pos);
    game.session.player.vehicle = Some(id);
    for kind in [MobKind::Horse, MobKind::Pig, MobKind::Chicken] {
        e.spawn(kind, AT);
    }
    e.ensure_mob_ids();
    let lead = Some(Leash::Mob(e.mobs[0].uid));
    let boat = e.cart_mut(id).unwrap();
    boat.rider = Some(PlayerId::HOST);
    boat.leash = lead;
    let pig = e.mobs[1].uid;
    e.mobs[1].riding = Some(id);
    e.mobs[2].riding = Some(MOB_VEHICLE | pig);

    // A directory prevents the save from creating its temporary file.
    fs::create_dir(f.0.join("world/level.txt.tmp")).unwrap();
    let arrival = Arrival::Portal(PortalTrip::without_portal(IVec3::ZERO));
    assert!(!game.depart(Dimension::Nether, arrival));
    assert!(game.save_error.is_some() && game.carried_vehicle.is_none());
    let check = |game: &Game| {
        assert_eq!(game.dimension, Dimension::Overworld);
        assert_eq!(game.session.player.vehicle, Some(id));
        let e = &game.mobs.entities;
        let boat = e.cart(id).unwrap();
        assert_eq!((boat.pos, boat.leash, boat.portal_cooldown), (pos, lead, 10));
        assert_eq!(boat.seat_for(PlayerId::HOST), Some(game.session.player.pos));
        assert_eq!(e.vehicle_riders(id), [PlayerId::HOST]);
        assert_eq!(e.mobs.len(), 3);
        assert_eq!(e.mobs.iter().find(|m| m.uid == pig).unwrap().riding, Some(id));
        assert_eq!(e.mobs.iter().find(|m| m.kind == MobKind::Chicken).unwrap().riding, Some(MOB_VEHICLE | pig));
    };
    check(&game);

    // Interrupt the retry just after the source save, before the first
    // save in the destination. There must still be one ride at the source.
    fs::remove_dir(f.0.join("world/level.txt.tmp")).unwrap();
    assert!(game.depart(Dimension::Nether, arrival));
    drop(game);
    let game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.portal_arrivals.is_empty() && game.arrival.is_none());
    check(&game);
}

#[test]
fn only_the_overworld_exit_needs_credits_and_a_same_level_exit_keeps_the_boats_lead() {
    if !crate::app::isolated_pack_test() {
        return;
    }
    let f = Folder::new("boat-end-spawn");
    let args = ["--dimension", "end", "--pose", "4.5,64,6.5,0,0"];
    let mut game = open(&f, &args, false, Arc::new(Installed::none()));
    game.world.load_test_column(IVec2::ZERO, 63);
    assert!(!game.update_arrival());
    let at = game.session.player.pos;
    let id = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
    let boat = game.mobs.entities.cart_mut(id).unwrap();
    boat.rider = Some(PlayerId::HOST);
    boat.leash = Some(Leash::Player(PlayerId::HOST));
    game.session.player.vehicle = Some(id);
    game.world.set_block(at.as_ivec3(), Block::END_PORTAL);
    assert!(!game.credits_seen);
    assert_eq!(game.world_spawn_dimension, Dimension::Overworld);
    game.update_vehicle_portal();
    assert!(!game.process_portal());
    assert_eq!(game.session.player.vehicle, Some(id));

    run(&mut game, "execute in the_end run setworldspawn 12 64 5");
    game.portal_cooldown = 0.0;
    game.update_vehicle_portal();
    assert!(game.process_portal());
    assert!(game.mobs.entities.cart(id).is_none());
    assert_eq!(game.session.player.vehicle, None);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let storage = storage_for(&Storage::new(f.0.join("world")), Dimension::End);
    let mut saved = storage.load_level().unwrap();
    assert!(saved.props.remove("entity_ids").is_some());
    storage.save_level(&saved).unwrap();
    let mut game = open(&f, &[], false, Arc::new(Installed::none()));
    assert!(game.carried_vehicle.is_some() && game.session.player.vehicle.is_none());
    assert_ne!(game.mobs.entities.spawn_cart(CartKind::Rideable, at), id);
    game.world.load_test_column(IVec2::ZERO, 63);
    assert!(!game.update_arrival());
    assert_eq!(game.dimension, Dimension::End);
    assert_eq!(game.session.player.vehicle, Some(id));
    let boat = game.mobs.entities.cart(id).unwrap();
    assert_eq!(boat.pos, DVec3::new(12.5, 64., 5.5));
    assert_eq!(boat.leash, Some(Leash::Player(PlayerId::HOST)));
}

#[test]
fn the_hosts_boat_can_leave_the_end_through_a_nether_portal_with_stacked_passengers() {
    if crate::app::isolated_pack_test() {
        cross_levels(false);
    }
}

#[test]
fn reopening_during_the_crossing_restores_the_host_and_passengers_together() {
    if crate::app::isolated_pack_test() {
        cross_levels(true);
    }
}

fn cross_levels(reopen_during_trip: bool) {
    use crate::world::portal::{AXIS_X, AXIS_Z};

    let f = Folder::new("end-nether-boat");
    let start = |options: &[&str]| open(&f, options, false, Arc::new(Installed::none()));
    let mut game = start(&["--dimension", "end", "--profile", "Host", "--pose", "4.5,64,6.5,0,0"]);
    game.world.load_test_column(IVec2::ZERO, 63);
    assert!(!game.update_arrival());
    for cmd in [
        "summon oak_boat 4.5 64 6.5",
        "summon cow 4.5 64 6.5",
        "summon chicken 4.5 65 6.5",
        "ride Host mount @e[type=oak_boat,limit=1]",
        "ride @e[type=cow,limit=1] mount @e[type=oak_boat,limit=1]",
        "ride @e[type=chicken,limit=1] mount @e[type=cow,limit=1]",
    ] {
        run(&mut game, &format!("execute in the_end run {cmd}"));
    }
    let e = &mut game.mobs.entities;
    let ids = [Key::Cart(0), Key::Mob(0), Key::Mob(1)].map(|key| e.give_uuid(key).unwrap());
    let boat = &mut e.minecarts[0];
    assert_eq!(game.session.player.vehicle, Some(boat.id));
    let lead = Some(Leash::Fence(IVec3::new(7, 64, 6)));
    boat.leash = lead;
    game.world.set_block(IVec3::new(4, 64, 6), AXIS_X);
    game.gamerules.set("allow_entering_nether_using_portals", "false").unwrap();
    game.update_vehicle_portal();
    assert!(!game.process_portal());
    assert_eq!(game.dimension, Dimension::End);
    assert_eq!(game.owed_portals.len(), 1);
    assert_eq!(game.mobs.entities.cart(game.session.player.vehicle.unwrap()).unwrap().leash, lead);
    game.gamerules.set("allow_entering_nether_using_portals", "true").unwrap();
    game.portal_cooldown = 0.0;
    let n = game.open_level(Dimension::Nether);
    let nether = &mut game.levels[n];
    let load_exit = |world: &mut World| {
        for x in -1..=1 {
            for z in -1..=1 {
                world.load_test_column(IVec2::new(x, z), 63);
            }
        }
    };
    load_exit(&mut nether.world);
    nether.world.set_block(IVec3::new(1, 64, 1), AXIS_Z);
    nether.entities.spawn(MobKind::Pig, AT);
    nether.entities.ensure_mob_ids();
    game.update_vehicle_portal();
    assert!(game.process_portal(), "a vehicle has no Nether portal delay, even in the End");
    if reopen_during_trip {
        game.save();
        assert_eq!(game.save_error, None);
        drop(game);
        game = start(&["--profile", "Host"]);
        assert_eq!(game.dimension, Dimension::Nether);
        load_exit(&mut game.world);
        game.mobs.entities.sync_chunk_entities(&mut game.world);
    }
    game.resolve_waiting();
    assert!(game.owed_portals.is_empty());
    assert!(!game.update_arrival());
    assert!(game.portal_arrivals.is_empty() && game.carried_vehicle.is_none());
    let check = |game: &mut Game| {
        assert_eq!(game.dimension, Dimension::Nether);
        let key = crate::entity::portal_travel::PORTAL_BOAT_LEASHES_KEY;
        assert!(game.dimension_props().contains_key(key), "the new boat still has a saved fence lookup");
        let e = &game.mobs.entities;
        let boat = e.cart(game.session.player.vehicle.unwrap()).unwrap();
        assert_eq!((boat.uuid, boat.rider, boat.leash), (ids[0], Some(PlayerId::HOST), None));
        assert_eq!((boat.passengers, boat.portal_cooldown), (2, 10));
        assert!(boat.seat_for(PlayerId::HOST).unwrap().abs_diff_eq(game.session.player.pos, 1e-5));
        let cow = e.mobs.iter().find(|m| m.uuid == ids[1]).unwrap();
        let chicken = e.mobs.iter().find(|m| m.uuid == ids[2]).unwrap();
        assert_eq!(cow.riding, Some(boat.id));
        assert_eq!(chicken.riding, Some(MOB_VEHICLE | cow.uid));
        assert_eq!((e.minecarts.len(), e.mobs.len()), (1, 3));
    };
    check(&mut game);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);
    let mut game = start(&["--profile", "Host"]);
    game.world.load_test_column(IVec2::ZERO, 63);
    game.mobs.entities.sync_chunk_entities(&mut game.world);
    check(&mut game);
    let end = game.open_level(Dimension::End);
    game.with_level(end, |g| {
        g.world.load_test_column(IVec2::ZERO, 63);
        g.mobs.entities.sync_chunk_entities(&mut g.world);
        assert!(ids.iter().all(|&id| g.mobs.entities.find_uuid(id).is_none()));
    });
}
