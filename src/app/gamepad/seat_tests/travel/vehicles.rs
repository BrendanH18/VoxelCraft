//! The keyboard player, controller seat and CLI player share a desktop
//! world. Use the same commands, ticks, saves and joins as ordinary play.

use super::*;
use crate::entity::MobKind;
use crate::entity::minecart::CartKind;
use crate::world::portal::{AXIS_X, AXIS_Z};
use voxelcraft::session::stats::Custom;

const BOAT: CartKind = CartKind::Boat { wood: 0, chest: false };
const EXIT: IVec3 = IVec3::new(1, 64, 1);

fn board(g: &mut Game, kind: CartKind, pos: DVec3, names: &[&str]) -> u32 {
    let id = g.mobs.entities.spawn_cart(kind, pos);
    let c = g.mobs.entities.cart_mut(id).unwrap();
    c.rider = Some(g.agents.players[names[0]].id);
    c.second_rider = names.get(1).map(|&name| g.agents.players[name].id);
    c.passengers = names.len() as u8;
    for &name in names {
        let b = g.agents.players.get_mut(name).unwrap();
        b.agent.session.player.vehicle = Some(id);
        g.mobs.entities.seat_player(&g.world, &mut b.agent.session.player, b.id);
    }
    id
}

fn check_seats(g: &Game, names: &[&str]) -> u32 {
    let id = g.agents.players[names[0]].agent.session.player.vehicle.unwrap();
    let c = g.mobs.entities.cart(id).unwrap();
    assert_eq!(c.rider, Some(g.agents.players[names[0]].id));
    assert_eq!(c.second_rider, names.get(1).map(|&name| g.agents.players[name].id));
    for &name in names {
        let b = &g.agents.players[name];
        let p = &b.agent.session.player;
        assert_eq!(p.vehicle, Some(id));
        assert_eq!(c.seat_for(b.id), Some(p.pos));
    }
    id
}

#[test]
fn two_seats_cross_once_per_tick_with_the_boats_motion_and_turn() {
    let mut c = Couch::travelling("guest-boat-tick");
    c.cli("observe");
    let host = c.session.player.pos;
    let n = c.level_index(Dimension::Nether).unwrap();
    let party = [SEAT, CLI];
    let id = board(&mut c, BOAT, FEET, &party);
    let vel = DVec3::new(0.2, 0.0, 0.1);
    c.mobs.entities.cart_mut(id).unwrap().vel = vel;
    let other = c.levels[n].entities.spawn_cart(CartKind::Rideable, FEET);
    assert_eq!(id, other, "the two levels can use the same number");
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    c.levels[n].world.set_block(EXIT, AXIS_Z);
    let ticks = |g: &Game| party.map(|name| g.agents.players[name].agent.session.stats.get(Custom::PlayTime));
    let before = ticks(&c);
    c.press_pad_hotbar(true);
    c.tick();
    assert_eq!((c.dimension, c.session.player.pos), (Dimension::Overworld, host));
    assert!(c.player_trips.is_empty());
    assert!(c.mobs.entities.minecarts.is_empty());
    c.with_level(n, |g| {
        let new = check_seats(g, &party);
        assert_ne!(new, other);
        assert!(!g.mobs.entities.cart(other).unwrap().occupied());
        let boat = g.mobs.entities.cart(new).unwrap();
        assert_eq!(boat.portal_cooldown, 10, "no second vehicle tick after arrival");
        assert_eq!(boat.yaw, std::f32::consts::FRAC_PI_2);
        assert_eq!(boat.vel, crate::world::portal::quarter_turn_motion(vel, crate::knockback::java_yaw_degrees(0.0)));
        assert_eq!(ticks(g), before.map(|t| t + 1));
        assert_eq!(g.agents.players[SEAT].agent.selected, 1);
        g.guest_portals();
        assert!(g.player_trips.is_empty(), "remaining in the exit does not bounce the party");
        // At the start of the next tick the exit ticket reaches the
        // world's activity map. A vehicle outside it would stay frozen.
        g.update_level_tickets();
        assert!(g.world.is_entity_ticking(EXIT));
        // Step clear for the ten entity ticks, then enter again.
        g.world.set_block(EXIT, Block::AIR);
        for _ in 0..10 {
            g.entity_portals();
        }
        assert_eq!(g.mobs.entities.cart(new).unwrap().portal_cooldown, 0);
        g.world.set_block(EXIT, AXIS_Z);
    });
    c.press_pad_hotbar(true);
    c.tick();
    check_seats(&c, &party);
    assert_eq!(c.levels[n].entities.minecarts.len(), 1);
    assert_eq!(ticks(&c), before.map(|t| t + 2));
    assert_eq!(c.agents.players[SEAT].agent.selected, 2);
    assert_eq!(c.mobs.entities.minecarts.len(), 1);
    assert_eq!(c.cli("observe")["state"]["dimension"], "overworld");
}

#[test]
fn a_cli_mount_enters_by_its_own_box_and_carries_its_rider() {
    let mut c = Couch::travelling("guest-mount");
    c.cli("observe");
    let n = c.level_index(Dimension::Nether).unwrap();
    c.levels[n].entities.spawn(MobKind::Pig, FEET);
    c.levels[n].entities.ensure_mob_ids();
    c.mobs.entities.spawn(MobKind::Cow, FEET);
    c.cli("ride @s mount @e[type=cow,limit=1]");
    let id = c.agents.players[CLI].agent.session.player.vehicle.unwrap();
    let rider = c.agents.players[CLI].id;
    let pos = c.agents.players[CLI].agent.session.player.pos;
    // A portal touching only the passenger's head must not pull it off.
    let head = (pos + DVec3::Y * 1.7).floor().as_ivec3();
    c.world.set_block(head, Block::END_PORTAL);
    c.guest_portals();
    assert!(c.player_trips.is_empty());
    c.world.set_block(head, Block::AIR);
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    c.levels[n].world.set_block(EXIT, AXIS_X);
    c.guest_portals();
    c.resolve_player_trips();
    assert_eq!(c.cli("observe")["state"]["dimension"], "nether");
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    assert!(c.mobs.entities.mobs.is_empty());
    let level = &c.levels[n];
    let p = &level.players[CLI].agent.session.player;
    let new = p.vehicle.unwrap();
    assert_ne!(id, new);
    assert_eq!(level.entities.mount(new).unwrap().kind, MobKind::Cow);
    assert_eq!(level.entities.mount_seat(new, rider), Some(p.pos));
    c.cli("ride @s dismount");
    assert!(c.levels[n].entities.vehicle_riders(new).is_empty());
}

#[test]
fn mixed_host_and_guest_or_incomplete_seats_cannot_split_a_ride() {
    let mut c = Couch::travelling("guest-mixed-host");
    let id = board(&mut c, BOAT, FEET, &[SEAT]);
    c.session.player.vehicle = Some(id);
    c.mobs.entities.cart_mut(id).unwrap().second_rider = Some(PlayerId::HOST);
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    c.update_vehicle_portal();
    assert!(!c.process_portal());
    c.guest_portals();
    assert!(c.player_trips.is_empty());
    assert_eq!(c.mobs.entities.vehicle_riders(id), [c.id, PlayerId::HOST]);
    assert_eq!(c.session().player.vehicle, Some(id));
    c.session.player.vehicle = None;
    c.mobs.entities.cart_mut(id).unwrap().second_rider = Some(PlayerId(9000));
    c.guest_portals();
    assert!(c.player_trips.is_empty());
    assert_eq!(c.mobs.entities.vehicle_riders(id), [c.id, PlayerId(9000)]);
    c.mobs.entities.cart_mut(id).unwrap().second_rider = None;
    c.gamerules.set("allow_entering_nether_using_portals", "false").unwrap();
    c.guest_portals();
    assert!(c.player_trips.is_empty());
    assert_eq!(c.owed_portals.len(), 1);
    check_seats(&c, &[SEAT]);
}

fn reopen(c: &mut Couch) {
    c.save();
    assert_eq!(c.save_error, None);
    c.game = None;
    let mut game = start_test_server(&c.dir);
    game.server = None;
    game.lan.profile = "Host".into();
    c.game = Some(game);
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    assert!(c.player_trips.is_empty() && c.portal_arrivals.is_empty());
    let id = c.id;
    assert_eq!(c.session().id, id);
}

#[test]
fn a_saved_minecart_stays_in_its_source_if_the_destination_cannot_save() {
    let mut c = Couch::new("guest-ride-no-store");
    assert!(c.world.writes_records());
    c.world.load_test_column(IVec2::ZERO, 63);
    let id = board(&mut c, CartKind::Rideable, FEET, &[SEAT]);
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    let n = c.open_level(Dimension::Nether);
    // A background world with terrain but no writable region store.
    flat(&mut c.levels[n].world, IVec2::ZERO);
    c.guest_portals();
    assert_eq!(c.player_trips.len(), 1);
    c.resolve_player_trips();
    assert_eq!(check_seats(&c, &[SEAT]), id);
    assert_eq!(c.mobs.entities.minecarts.len(), 1);
    assert!(c.player_trips.is_empty() && c.levels[n].entities.minecarts.is_empty());
    assert!(c.levels[n].world.find_portal(EXIT, 16).is_none());
}

#[test]
fn save_while_loading_restores_the_entrance_and_after_arrival_only_the_exit() {
    use crate::world::chunk::CHUNK_SIZE_I;
    let mut c = Couch::new("guest-ride-save");
    let source = IVec2::splat(50);
    let pos = FEET + DVec3::new(1.0, 0.0, 1.0) * f64::from(50 * CHUNK_SIZE_I);
    let target = c.portal_target(Dimension::Nether, pos);
    let center = IVec2::new(target.x, target.z) / CHUNK_SIZE_I;
    c.world.load_test_column(source, 63);
    c.world.set_block(pos.as_ivec3(), AXIS_X);
    let id = board(&mut c, CartKind::Boat { wood: 0, chest: true }, pos, &[SEAT]);
    let cargo = Some(Stack::new(Item::DIAMOND, 17));
    c.mobs.entities.cart_mut(id).unwrap().slots[0] = cargo;
    let seat = c.session().player.pos;
    c.guest_portals();
    c.resolve_player_trips();
    assert!(matches!(c.place_of(SEAT), Some(Place::Trip(_))));
    assert!(c.mobs.entities.minecarts.is_empty() && c.portal_arrivals.is_empty());
    reopen(&mut c);
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    assert_eq!(c.session().player.pos, seat);
    assert_eq!(check_seats(&c, &[SEAT]), id);
    assert_eq!(c.mobs.entities.minecarts.len(), 1);
    assert_eq!(c.mobs.entities.cart(id).unwrap().slots[0], cargo);

    // Re-enter with the destination loaded. Save again after the transfer.
    c.world.load_test_column(source, 63);
    let g: &mut Game = &mut c;
    g.mobs.entities.sync_chunk_entities(&mut g.world);
    let n = c.open_level(Dimension::Nether);
    for x in -1..=1 {
        for z in -1..=1 {
            c.levels[n].world.load_test_column(center + IVec2::new(x, z), 63);
        }
    }
    c.levels[n].world.set_block(target, AXIS_X);
    c.mobs.entities.cart_mut(id).unwrap().portal_cooldown = 0;
    c.guest_portals();
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    let new = c.session().player.vehicle.unwrap();
    reopen(&mut c);
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    c.world.load_test_column(source, 63);
    let g: &mut Game = &mut c;
    g.mobs.entities.sync_chunk_entities(&mut g.world);
    assert!(g.mobs.entities.minecarts.is_empty());
    g.with_player_level(SEAT, |g| {
        g.world.load_test_column(center, 63);
        g.mobs.entities.sync_chunk_entities(&mut g.world);
        assert_eq!(check_seats(g, &[SEAT]), new);
        assert_eq!(g.mobs.entities.minecarts.len(), 1);
        let boat = g.mobs.entities.cart(new).unwrap();
        assert_eq!(boat.slots[0], cargo);
        assert_eq!(boat.portal_cooldown, 10);
    })
    .unwrap();
}

#[test]
fn a_redirect_or_disconnect_while_loading_returns_the_other_passenger_and_boat() {
    let mut c = Couch::travelling("guest-ride-stop");
    c.cli("observe");
    let id = board(&mut c, BOAT, FEET, &[SEAT, CLI]);
    let another = c.level_index(Dimension::Nether).unwrap();
    let other = c.levels[another].entities.spawn_cart(CartKind::Rideable, FEET);
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    c.guest_portals();
    assert_eq!(c.player_trips.len(), 2);
    let cli = c.player_trips.iter().find(|t| t.name == CLI).unwrap().bot.id;
    c.command_travel(vec![(cli, Dimension::Nether, FEET)]);
    c.resolve_player_trips();
    assert_eq!(c.level_of(CLI), Dimension::Nether);
    assert_eq!(c.levels[another].players[CLI].agent.session.player.vehicle, None);
    assert!(!c.levels[another].entities.cart(other).unwrap().occupied());
    assert_eq!(c.mobs.entities.vehicle_riders(id), [c.id]);
    assert_eq!(c.session().player.vehicle, Some(id));

    c.mobs.entities.cart_mut(id).unwrap().portal_cooldown = 0;
    c.guest_portals();
    assert_eq!(c.player_trips.len(), 1);
    c.leave_pad(SEAT);
    assert!(c.player_trips.is_empty());
    assert!(c.mobs.entities.cart(id).is_none(), "parked until rejoin");
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    assert_eq!(c.session().player.vehicle, Some(id));
    assert_eq!(c.mobs.entities.vehicle_riders(id), [c.id]);
    assert_eq!(c.mobs.entities.minecarts.len(), 1);
}

#[test]
fn recalling_a_whole_party_dismounts_every_rider_in_the_original_level() {
    let party = [SEAT, CLI];
    let pos = DVec3::new(10.5, 80.0, 5.5);
    for background in [false, true] {
        let mut c = Couch::travelling(if background { "guest-recall-away" } else { "guest-recall-here" });
        c.cli("observe");
        if background {
            for name in party {
                c.send_to_nether(name);
            }
        }
        let id = c
            .with_player_level(SEAT, |g| {
                let id = board(g, BOAT, FEET, &party);
                g.world.set_block(FEET.as_ivec3(), AXIS_X);
                g.guest_portals();
                assert_eq!(g.player_trips.len(), 2);
                id
            })
            .unwrap();
        if background {
            let recalls = c.player_trips.iter().map(|t| (t.bot.id, Dimension::Nether, pos)).collect();
            c.command_travel(recalls);
        } else {
            c.run_console_command("tp @a 10.5 80 5.5");
        }
        assert!(c.player_trips.is_empty());
        c.with_player_level(SEAT, |g| {
            assert!(!g.mobs.entities.cart(id).unwrap().occupied());
            for name in party {
                let b = &g.agents.players[name];
                assert_eq!(b.agent.session.player.vehicle, None);
                assert_eq!(b.agent.session.player.pos, pos);
                assert_eq!(b.agent.previous_pos, pos);
            }
        })
        .unwrap();
    }
}

#[test]
fn an_unlinked_gateway_does_not_close_a_mounted_players_menu() {
    let mut c = Couch::travelling("guest-ride-unlinked");
    let id = board(&mut c, BOAT, FEET, &[SEAT]);
    let entry = FEET.as_ivec3();
    c.world.set_block(entry, Block::END_GATEWAY);
    c.pads.seats[0].menu = Some(Menu::Screens);
    c.guest_portals();
    assert!(!c.mobs.entities.gateway_lets_in(entry), "the block still started its cooldown");
    assert!(c.player_trips.is_empty());
    assert_eq!(check_seats(&c, &[SEAT]), id);
    assert_eq!(c.menu(), Some(Menu::Screens));
}

#[test]
fn a_mounted_players_pearl_waits_for_the_gateway_and_dismounts_on_arrival() {
    let mut c = Couch::travelling("guest-ride-pearl");
    let i = c.open_level(Dimension::End);
    flat(&mut c.levels[i].world, IVec2::ZERO);
    let pad = c.id;
    c.command_travel(vec![(pad, Dimension::End, FEET)]);
    c.resolve_player_trips();
    c.with_level(i, |g| {
        let boat = board(g, BOAT, FEET, &[SEAT]);
        let entry = IVec3::new(12, 64, 2);
        let exit = IVec3::new(512, 64, 2);
        g.world.set_block(entry, Block::END_GATEWAY);
        g.mobs.entities.fight.as_mut().unwrap().link_gateways(entry, exit);
        g.agents.players.get_mut(SEAT).unwrap().agent.session.sleeping = Some(1.0);
        assert!(!g.guest_gateway(SEAT, entry));
        g.agents.players.get_mut(SEAT).unwrap().agent.session.sleeping = None;
        g.world.set_simulation_players_with_host(None, [FEET], [false]);
        let from = entry.as_dvec3() + DVec3::new(-0.5, 0.6, 0.5);
        g.mobs.entities.throw_pearl(pad, from, DVec3::X, DVec3::ZERO);
        g.update_mobs(0.05);
        assert!(g.mobs.entities.pearls.is_empty());
        assert!(g.mobs.entities.gateways().cooling(entry));
        g.guest_portals();
        assert_eq!(g.agents.players[SEAT].gateway, Some(entry));
        assert_eq!(check_seats(g, &[SEAT]), boat);
        g.world.load_ground_now(exit, 6);
        g.guest_portals();
        let seat = &g.agents.players[SEAT];
        assert_eq!(seat.gateway, None);
        assert_eq!(seat.agent.session.player.pos, g.world.gateway_arrival(exit));
        assert_eq!(seat.agent.session.player.vehicle, None);
        assert!(!g.mobs.entities.cart(boat).unwrap().occupied());
    });
}

#[test]
fn the_end_checks_every_passenger_then_returns_the_boat_to_world_spawn() {
    let mut c = Couch::travelling("guest-ride-end");
    c.cli("observe");
    let party = [CLI, SEAT];
    board(&mut c, BOAT, FEET, &party);
    let i = c.open_level(Dimension::End);
    flat(&mut c.levels[i].world, IVec2::new(end::SPAWN.x, end::SPAWN.z) / crate::world::chunk::CHUNK_SIZE_I);
    c.world.set_block(FEET.as_ivec3(), Block::END_PORTAL);
    c.guest_portals();
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::End);
    c.with_level(i, |g| {
        let id = check_seats(g, &party);
        let boat = g.mobs.entities.cart_mut(id).unwrap();
        assert_eq!(boat.pos, end::SPAWN.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
        g.world.set_block(boat.pos.as_ivec3(), Block::END_PORTAL);
        boat.portal_cooldown = 0;
        g.agents.players.get_mut(CLI).unwrap().seen_credits = true;
        g.guest_portals();
        assert!(g.player_trips.is_empty());
        assert!(!g.agents.players[SEAT].seen_credits);
        assert_eq!(check_seats(g, &party), id);
        g.agents.players.get_mut(SEAT).unwrap().seen_credits = true;
        g.agents.players.get_mut(SEAT).unwrap().agent.session.spawn_anchor = Some(EXIT);
        g.mobs.entities.cart_mut(id).unwrap().portal_cooldown = 0;
        g.guest_portals();
    });
    c.resolve_player_trips();
    let id = check_seats(&c, &party);
    let landing = c.spawn_top();
    assert_eq!(c.mobs.entities.cart(id).unwrap().pos, landing);
    assert_eq!(c.session().spawn_anchor, Some(EXIT));
}

#[test]
fn moving_world_spawn_back_to_the_end_redirects_the_waiting_party_in_place() {
    let mut c = Couch::travelling("guest-ride-moved-spawn");
    let party = [SEAT, CLI];
    c.cli("observe");
    let i = c.open_level(Dimension::End);
    flat(&mut c.levels[i].world, IVec2::ZERO);
    let travellers = party.map(|n| (c.agents.players[n].id, Dimension::End, FEET));
    c.command_travel(travellers.into());
    c.resolve_player_trips();
    let id = c.with_level(i, |g| {
        let id = board(g, BOAT, FEET, &party);
        for name in party {
            g.agents.players.get_mut(name).unwrap().seen_credits = true;
        }
        g.world.set_block(FEET.as_ivec3(), Block::END_PORTAL);
        g.guest_portals();
        id
    });
    assert_eq!(c.player_trips.len(), 2);
    assert!(c.player_trips.iter().all(|t| t.to == Dimension::Overworld));
    let reply = c.run_server_command(
        None,
        voxelcraft::agent::PermissionLevel::Owners,
        "execute in the_end run setworldspawn 12 64 5",
    );
    assert!(reply.errors.is_empty(), "{reply:?}");
    assert_eq!(c.world_spawn_dimension, Dimension::End);
    c.resolve_player_trips();
    assert!(c.player_trips.is_empty());
    assert!(c.mobs.entities.minecarts.is_empty());
    c.with_level(i, |g| {
        assert_eq!(check_seats(g, &party), id);
        assert_eq!(g.mobs.entities.minecarts.len(), 1);
        assert_eq!(g.mobs.entities.cart(id).unwrap().pos, DVec3::new(12.5, 64., 5.5));
    });
}

#[test]
fn a_gateway_preserves_the_boat_and_mob_and_removal_rolls_back_a_waiting_trip() {
    let mut c = Couch::travelling("guest-ride-gateway");
    let i = c.open_level(Dimension::End);
    flat(&mut c.levels[i].world, IVec2::ZERO);
    let pad = c.id;
    c.command_travel(vec![(pad, Dimension::End, FEET)]);
    c.resolve_player_trips();
    let entry = FEET.as_ivec3();
    let exit = IVec3::new(14, 65, 6);
    let (boat, pig) = c.with_level(i, |g| {
        let boat = board(g, BOAT, FEET, &[SEAT]);
        g.mobs.entities.spawn(MobKind::Pig, FEET);
        g.mobs.entities.ensure_mob_ids();
        let pig = g.mobs.entities.mobs.last_mut().unwrap();
        pig.riding = Some(boat);
        let uid = pig.uid;
        g.world.set_block(entry, Block::END_GATEWAY);
        g.mobs.entities.fight.as_mut().unwrap().link_gateways(entry, exit);
        g.guest_portals();
        (boat, uid)
    });
    c.resolve_player_trips();
    let at = c.with_level(i, |g| {
        assert_eq!(check_seats(g, &[SEAT]), boat);
        let at = g.mobs.entities.cart_mut(boat).unwrap();
        at.portal_cooldown = 0;
        let pos = at.pos;
        assert_eq!(pos, g.world.gateway_arrival(exit));
        let passenger = g.mobs.entities.mobs.iter().find(|m| m.uid == pig).unwrap();
        assert_eq!(passenger.riding, Some(boat));
        assert_eq!(passenger.pos, g.mobs.entities.cart(boat).unwrap().mob_seat(1, passenger));
        let cell = pos.floor().as_ivec3();
        g.world.set_block(cell, Block::END_GATEWAY);
        g.mobs.entities.fight.as_mut().unwrap().link_gateways(cell, IVec3::new(512, 64, 6));
        g.guest_portals();
        pos
    });
    c.resolve_player_trips();
    assert_eq!(c.player_trips.len(), 1);
    assert!(c.levels[i].entities.minecarts.is_empty());
    c.levels[i].world.set_block(at.floor().as_ivec3(), Block::AIR);
    c.resolve_player_trips();
    assert!(c.player_trips.is_empty());
    c.with_level(i, |g| {
        assert_eq!(check_seats(g, &[SEAT]), boat);
        assert_eq!(g.mobs.entities.cart(boat).unwrap().pos, at);
        let passenger = g.mobs.entities.mobs.iter().find(|m| m.uid == pig).unwrap();
        assert_eq!(passenger.riding, Some(boat));
    });
}

#[test]
fn a_lan_passenger_receives_the_same_remapped_boat_as_the_controller() {
    use crate::app::server::tests::join_player;
    use crate::entity::minecart::Minecart;
    use std::time::{Duration, Instant};
    use voxelcraft::lan::Packet;

    let mut c = Couch::travelling("guest-ride-lan");
    let mut peer = join_player(&mut c, "Alex");
    let alex = c.agents.players["Alex"].id;
    let party = [SEAT, "Alex"];
    let id = board(&mut c, BOAT, FEET, &party);
    let n = c.level_index(Dimension::Nether).unwrap();
    c.levels[n].entities.spawn_cart(CartKind::Rideable, FEET);
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    c.levels[n].world.set_block(EXIT, AXIS_X);
    c.guest_portals();
    c.send_lan_state();
    c.resolve_player_trips();
    let new = c.with_level(n, |g| check_seats(g, &party));
    assert_ne!(id, new);
    c.send_lan_state();
    let mut welcomed = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for packet in peer.poll().unwrap() {
            match packet {
                Packet::Welcome { dimension, id, .. } if dimension == "nether" => {
                    assert_eq!(id, alex.0);
                    welcomed = true;
                }
                Packet::State(s) if s["dimension"] == "nether" => {
                    assert!(welcomed);
                    assert_eq!(s["self"]["vehicle"], new);
                    let boat = s["carts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|v| Minecart::deserialize(v["cart"].as_str()?))
                        .find(|cart| cart.id == new)
                        .unwrap();
                    assert_eq!((boat.rider, boat.second_rider), (Some(c.id), Some(alex)));
                    return;
                }
                _ => {}
            }
        }
        assert!(Instant::now() < deadline, "the seated guest receives its destination snapshot");
        c.poll_lan();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_mob_passenger_follows_the_new_boat_and_a_killed_rider_leaves_it_behind() {
    let mut c = Couch::travelling("guest-ride-pig");
    let boat = board(&mut c, BOAT, FEET, &[SEAT]);
    c.mobs.entities.spawn(MobKind::Pig, FEET);
    c.mobs.entities.ensure_mob_ids();
    c.mobs.entities.mobs[0].riding = Some(boat);
    let n = c.level_index(Dimension::Nether).unwrap();
    c.levels[n].entities.spawn_cart(CartKind::Rideable, FEET);
    c.world.set_block(FEET.as_ivec3(), AXIS_X);
    c.levels[n].world.set_block(EXIT, AXIS_X);
    c.guest_portals();
    c.resolve_player_trips();
    let new = c.with_level(n, |g| {
        let new = check_seats(g, &[SEAT]);
        assert_ne!(boat, new);
        assert_eq!(g.mobs.entities.mobs[0].riding, Some(new));
        g.mobs.entities.cart_mut(new).unwrap().portal_cooldown = 0;
        g.guest_portals();
        new
    });
    assert_eq!(c.player_trips.len(), 1);
    c.run_console_command("kill Player2");
    assert!(c.player_trips.is_empty());
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    assert!(c.session().vitals.is_dead());
    assert_eq!(c.session().player.vehicle, None);
    let e = &c.levels[n].entities;
    assert!(!e.cart(new).unwrap().occupied());
    assert_eq!(e.mobs[0].riding, Some(new));
    assert!(c.mobs.entities.mobs.is_empty() && c.mobs.entities.minecarts.is_empty());
}
