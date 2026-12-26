//! v1.14 Track 9: a guest who spectates, from its keys to its host and
//! back to its screen, over a real connection to a dedicated server.
use super::appearance_tests::{pair, send, settle};
use super::*;
use crate::app::keys::Action as A;
use crate::entity::MobKind;
use voxelcraft::commands::riding::Camera;
use voxelcraft::entity::mounts::MOB_VEHICLE;

const AT: DVec3 = DVec3::new(8.5, 200.0, 8.5);

/// Alex, a spectator in the air of the server's world.
fn spectator(test: &str) -> (PathBuf, Box<Game>, Box<Game>) {
    let (dir, mut host, mut guest) = pair(&format!("spectator-{test}"));
    guest.mouse_grabbed = true;
    let s = &mut host.agents.players.get_mut("Alex").unwrap().agent.session;
    s.set_mode(GameMode::Spectator);
    s.player.pos = AT;
    let until = Instant::now() + Duration::from_secs(60);
    while !host.world.column_loaded(8, 8) {
        assert!(Instant::now() < until, "the land loads");
        host.world.set_player_centers(&[AT]);
        host.world.update_background();
        std::thread::sleep(Duration::from_millis(2));
    }
    send(&mut host, &mut guest);
    assert_eq!(guest.session.mode, GameMode::Spectator);
    (dir, host, guest)
}

/// A guest's game sends what is held all the time; a host that hears
/// nothing for fifteen seconds lets it go.
fn stay(guest: &mut Game) {
    let held = guest.sample_lan_input();
    guest.lan_send(Packet::Input(held));
}

fn alex(host: &Game) -> &voxelcraft::session::PlayerSession {
    &host.agents.players["Alex"].agent.session
}

#[test]
fn a_guest_clicks_sees_and_lets_go() {
    let (dir, mut host, mut guest) = spectator("click");
    host.mobs.entities.spawn(MobKind::Creeper, AT + DVec3::X * 2.0);
    host.mobs.entities.ensure_mob_ids();
    let camera = Camera::Entity(MOB_VEHICLE | host.mobs.entities.mobs[0].uid);
    // The guest's own look is what its host aims along.
    (guest.session.player.yaw, guest.session.player.pitch) = (0.0, -0.2);
    guest.press(A::Attack);
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    assert_eq!(alex(&host).camera, Some(camera));
    host.mobs.entities.mobs[0].yaw = 1.0;
    host.mobs.entities.mobs[0].head_yaw = 1.0;
    host.tick_agents();
    send(&mut host, &mut guest);
    assert_eq!(guest.session.camera, Some(camera));
    let (there, here) = (&alex(&host).player, &guest.session.player);
    assert!(here.pos.distance(there.pos) < 1e-6);
    assert_eq!(here.eye(), there.eye(), "from the creeper's eyes");
    assert!((here.yaw - there.yaw).abs() < 1e-3, "looking its way");
    assert_eq!(guest.spectator_effect().map(|e| e.id()), Some("minecraft:creeper"));

    // The eased eye height settles on the creeper's (`Camera.tick`), and
    // the view moves with it between the ticks.
    for _ in 0..12 {
        guest.tick_lan_client();
        settle(&mut host, &mut guest);
        send(&mut host, &mut guest);
    }
    for alpha in [0.0, 0.5, 1.0] {
        let off = guest.session.player.camera_eye_offset(alpha);
        assert!(off.abs() < 1e-3, "{alpha}: {off}");
    }
    let creeper = &mut guest.mobs.entities.mobs[0];
    let (pos, step) = (creeper.pos, DVec3::X * 0.4);
    creeper.previous_pos = pos - step;
    let feet = guest.view_eye(0.5) - DVec3::Y * guest.session.player.eye_height();
    assert!(feet.distance(pos - step * 0.5) < 1e-4, "{feet} by {pos}");

    // Nothing the guest holds moves it, but sneaking lets go.
    let at = guest.session.player.pos;
    let forward = guest.settings.keys.get(A::Forward);
    guest.keys.insert(forward);
    guest.tick_lan_client();
    assert_eq!(guest.session.player.pos, at);
    let sneak = guest.settings.keys.get(A::Sneak);
    guest.keys.insert(sneak);
    guest.tick_lan_client();
    settle(&mut host, &mut guest);
    for _ in 0..2 {
        host.drive_lan(0.05);
        host.tick_agents();
    }
    assert!(alex(&host).camera.is_none());
    send(&mut host, &mut guest);
    assert!(guest.session.camera.is_none() && guest.spectator_effect().is_none());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// The wheel and the menu, and what a guest can't ask for.
#[test]
fn a_guest_flies_at_its_own_speed_and_teleports() {
    let (dir, mut host, mut guest) = spectator("wheel");
    guest.wheel(0.0, 4.0);
    settle(&mut host, &mut guest);
    assert!((alex(&host).player.fly_speed - 0.07).abs() < 1e-6);
    assert_eq!(guest.session.player.fly_speed, alex(&host).player.fly_speed, "a snapshot leaves it");
    for bad in ["9", "NaN", "-0.1", "fast", ""] {
        guest.lan_command(&format!("fly_speed {bad}"));
    }
    settle(&mut host, &mut guest);
    assert!((alex(&host).player.fly_speed - 0.07).abs() < 1e-6);

    // Somebody to go to.
    let bo = voxelcraft::agent::Agent::new(AT + DVec3::Z * 6.0);
    host.agents.insert("Bo".into(), bo);
    host.agents.players.get_mut("Bo").unwrap().active = true;
    host.send_player_lists();
    settle(&mut host, &mut guest);
    for _ in 0..5 {
        guest.press(A::Hotbar1);
    }
    settle(&mut host, &mut guest);
    assert_eq!(alex(&host).player.pos, AT + DVec3::Z * 6.0);
    send(&mut host, &mut guest);
    assert!(guest.session.player.pos.distance(AT + DVec3::Z * 6.0) < 1e-6);

    // Out of Spectator mode the host takes neither.
    let s = &mut host.agents.players.get_mut("Alex").unwrap().agent.session;
    s.set_mode(GameMode::Creative);
    s.player.pos = AT;
    guest.lan_command("fly_speed 0.2");
    guest.lan_command("spectator_teleport Bo");
    settle(&mut host, &mut guest);
    assert_eq!((alex(&host).player.fly_speed, alex(&host).player.pos), (0.05, AT));
    assert_eq!(guest.session.player.fly_speed, 0.05);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ClientPacketListener.handleRespawn` makes a new `LocalPlayer`, with
/// the flying speed it begins with.
#[test]
fn a_guest_flies_at_the_first_speed_after_a_respawn() {
    let (dir, mut host, mut guest) = spectator("wheel-respawn");
    guest.wheel(0.0, 4.0);
    settle(&mut host, &mut guest);
    let speeds = |host: &Game, guest: &Game| [alex(host), &guest.session].map(|s| s.player.fly_speed);
    assert!(speeds(&host, &guest).iter().all(|s| (s - 0.07).abs() < 1e-6));
    host.run_console_command("kill Alex");
    host.tick_agents();
    send(&mut host, &mut guest);
    assert!(guest.session.vitals.is_dead());
    guest.lan_command("respawn");
    let until = Instant::now() + Duration::from_secs(60);
    while guest.session.vitals.is_dead() {
        assert!(Instant::now() < until, "the respawn");
        stay(&mut guest);
        host.tick();
        send(&mut host, &mut guest);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(guest.session.mode, GameMode::Spectator);
    assert_eq!(speeds(&host, &guest), [0.05; 2]);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ServerPlayerGameMode.useItemOn` and `Player.interactOn` for a guest:
/// what it looks into opens on its screen, and its host refuses whatever it
/// asks to be changed there.
#[test]
fn a_guest_looks_into_things_and_changes_none() {
    use crate::inventory::Stack;
    use crate::item::Item;
    use crate::world::block::Block;
    use crate::world::utilities;
    use voxelcraft::entity::minecart::CartKind;

    let (dir, mut host, mut guest) = spectator("opens");
    (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
    let p = (AT + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    let step = |host: &mut Game, guest: &mut Game| {
        settle(host, guest);
        host.drive_lan(0.05);
        send(host, guest);
    };
    let use_ahead = |host: &mut Game, guest: &mut Game| {
        guest.mouse_grabbed = true;
        guest.press(A::Use);
        step(host, guest);
        guest.use_button(false);
        step(host, guest);
    };
    let close = |host: &mut Game, guest: &mut Game| {
        guest.toggle_inventory();
        step(host, guest);
        assert!(!guest.inventory_open && !host.lan.peers[0].open);
    };
    let ingots = Some(Stack::new(Item::IRON_INGOT, 4));
    let coal = Some(Stack::new(Item::COAL, 9));
    host.agents.players.get_mut("Alex").unwrap().agent.session.inventory.slots[1] = coal;
    host.world.set_block(p, Block::FURNACE);
    host.world.furnace_mut(p).unwrap().output = ingots;
    step(&mut host, &mut guest);
    assert!(guest.spectator_crosshair(&guest.session, None), "its crosshair shows");
    use_ahead(&mut host, &mut guest);
    assert!(guest.inventory_open);
    assert_eq!(guest.body.container, Container::Furnace(p));
    assert_eq!(guest.world.furnace(p).and_then(|f| f.output), ingots, "it sees what is inside");
    for slot in [SlotRef::FurnaceOutput, SlotRef::Inventory(1)] {
        let n = encode_slot(slot).unwrap();
        for shift in [false, true] {
            guest.lan_click(n, false, shift, None);
        }
        for command in [format!("slot_swap {n} 3"), format!("slot_throw {n} 1"), format!("collect {n} 0")] {
            guest.lan_command(&command);
        }
    }
    for command in ["swap", "drop_stack", "pick", "anvil_name Mine"] {
        guest.lan_command(command);
    }
    step(&mut host, &mut guest);
    assert_eq!(host.world.furnace(p).unwrap().output, ingots);
    let own = &alex(&host).inventory;
    assert_eq!((own.slots[1], own.cursor, own.offhand), (coal, None, None));
    assert!(host.mobs.entities.items.is_empty());
    close(&mut host, &mut guest);

    // A cart, and what has no screen for a spectator.
    host.world.set_block(p, Block::AIR);
    let id = host.mobs.entities.spawn_cart(CartKind::Chest, AT + DVec3::new(2.0, 1.2, 0.0));
    host.mobs.entities.cart_mut(id).unwrap().slots[0] = ingots;
    step(&mut host, &mut guest);
    assert!(guest.spectator_crosshair(&guest.session, None), "over the cart too");
    use_ahead(&mut host, &mut guest);
    assert_eq!(guest.body.container, Container::Minecart(id));
    guest.lan_click(encode_slot(SlotRef::Chest(0)).unwrap(), false, true, None);
    step(&mut host, &mut guest);
    assert_eq!(host.mobs.entities.cart(id).unwrap().slots[0], ingots);
    assert!(host.viewed_vehicles().is_empty());
    close(&mut host, &mut guest);
    host.mobs.entities.minecarts.clear();
    host.world.set_block(p, utilities::ENDER_CHEST);
    step(&mut host, &mut guest);
    use_ahead(&mut host, &mut guest);
    assert!(!guest.inventory_open);

    // Its own things, by the inventory key.
    guest.press(A::Inventory);
    step(&mut host, &mut guest);
    assert!(guest.inventory_open);
    assert_eq!(guest.body.container, Container::Inventory);
    guest.lan_click(encode_slot(SlotRef::Inventory(1)).unwrap(), false, false, None);
    step(&mut host, &mut guest);
    assert_eq!((alex(&host).inventory.slots[1], alex(&host).inventory.cursor), (coal, None));
    close(&mut host, &mut guest);

    // The beacon's Cancel is the one button there is.
    host.world.set_block(p, crate::world::beacon::BEACON);
    step(&mut host, &mut guest);
    use_ahead(&mut host, &mut guest);
    assert_eq!(guest.body.container, Container::Beacon(p));
    guest.lan_click(encode_slot(SlotRef::BeaconCancel).unwrap(), false, false, None);
    step(&mut host, &mut guest);
    assert!(!guest.inventory_open);

    // Loot nobody has made yet stays unmade.
    host.world.set_block(p, Block::BARREL);
    let loot = voxelcraft::inventory::extra::ContainerLoot {
        loot_table: "minecraft:chests/village/village_cartographer".into(),
        seed: 42,
    };
    host.world.set_container_loot(p, Some(loot));
    step(&mut host, &mut guest);
    use_ahead(&mut host, &mut guest);
    assert!(!guest.inventory_open);
    assert!(host.world.has_container_loot(p));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ServerPlayerGameMode.useItemOn` for a guest's click on a portal: it
/// travels alone, to a Nether portal that is there and into the End without
/// its platform, and reads why it can't otherwise.
#[test]
fn a_guest_travels_by_a_click() {
    use crate::world::block::Block;
    use crate::world::end;
    use crate::world::terrain::Dimension;

    let (dir, mut host, mut guest) = spectator("portals");
    (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
    let p = (AT + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    // The host answers nothing while the guest is between levels.
    let click = |host: &mut Game, guest: &mut Game| {
        guest.mouse_grabbed = true;
        guest.use_button(true);
        settle(host, guest);
        host.drive_lan(0.05);
        host.guest_portals();
        guest.use_button(false);
    };
    let open = |host: &mut Game, guest: &mut Game, to: Dimension, near: glam::IVec3| {
        let i = host.open_level(to);
        let until = Instant::now() + Duration::from_secs(120);
        while !host.levels[i].world.ground_loaded(near, 16) {
            assert!(Instant::now() < until, "the {} loads", to.name());
            host.levels[i].world.set_player_centers(&[near.as_dvec3()]);
            host.levels[i].world.update_background();
            stay(guest);
            send(host, guest);
            std::thread::sleep(Duration::from_millis(2));
        }
        i
    };
    assert!(host.world.set_block(p, Block::NETHER_PORTAL));
    send(&mut host, &mut guest);
    assert!(guest.spectator_crosshair(&guest.session, None), "a crosshair on the portal");
    click(&mut host, &mut guest);
    assert!(host.player_trips.is_empty());
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    let shown = guest.view.bar.shown(0.0).map(|(text, _)| text.to_string());
    assert_eq!(shown.as_deref(), Some("Unable to teleport. The other side is not generated yet."));

    // The way to the Nether, now that it has a portal.
    let near = glam::IVec3::new(1, 70, 1);
    let nether = open(&mut host, &mut guest, Dimension::Nether, near);
    host.levels[nether].world.create_portal(near, true).expect("room for a portal");
    let portal = host.levels[nether].world.find_portal(near, 16).expect("the portal");
    host.agents.players.get_mut("Alex").unwrap().agent.session.camera =
        Some(Camera::Player(voxelcraft::entity::PlayerId::HOST));
    click(&mut host, &mut guest);
    assert_eq!(host.player_trips.len(), 1);
    host.resolve_player_trips();
    let there = &host.levels[nether].players["Alex"].agent.session;
    let at = there.player.pos;
    assert!(at.distance(portal.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)) < 3.0, "{at} by {portal}");
    assert!(there.camera.is_none() && there.mode == GameMode::Spectator);

    // Back, and into the End.
    let bot = host.levels[nether].players.remove("Alex").unwrap();
    host.agents.players.insert("Alex".into(), bot);
    host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = AT;
    // Its button came up on the way, and it looks where the portal faced.
    (guest.session.player.yaw, guest.session.player.pitch) = (alex(&host).player.yaw, alex(&host).player.pitch);
    stay(&mut guest);
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    let the_end = open(&mut host, &mut guest, Dimension::End, end::SPAWN);
    guest.wheel(0.0, 4.0);
    settle(&mut host, &mut guest);
    assert!((alex(&host).player.fly_speed - 0.07).abs() < 1e-6);
    // `createEndPlatform` would take it away.
    let put = end::SPAWN + glam::IVec3::new(2, 2, 2);
    assert!(host.levels[the_end].world.set_block(put, Block::STONE));
    assert!(host.world.set_block(p, Block::END_PORTAL));
    send(&mut host, &mut guest);
    (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
    click(&mut host, &mut guest);
    assert_eq!(host.player_trips.len(), 1);
    host.resolve_player_trips();
    let level = &host.levels[the_end];
    let there = &level.players["Alex"].agent.session.player;
    assert_eq!(there.pos, end::SPAWN.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    assert!((there.yaw - std::f32::consts::PI).abs() < 1e-5, "facing west: {}", there.yaw);
    assert_eq!(level.world.get_block(put), Some(Block::STONE));
    // Its flying speed is its new `LocalPlayer`'s.
    assert_eq!(there.fly_speed, 0.05);
    send(&mut host, &mut guest);
    assert_eq!((guest.dimension, guest.session.player.fly_speed), (Dimension::End, 0.05));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Camera.tickFov` for a guest that sees through another player: that
/// player's speed and drawn bow are in what its host tells it.
#[test]
fn a_guests_view_through_a_player_has_their_speed_and_bow() {
    use crate::inventory::Stack;
    use crate::item::Item;
    use voxelcraft::simulation::effects::Effect;

    let (dir, mut host, mut guest) = spectator("player-fov");
    host.virtual_pad("none");
    let seat = host.agents.players.keys().find(|n| *n != "Alex").expect("the seat's player").clone();
    let s = &mut host.agents.players.get_mut(&seat).unwrap().agent.session;
    s.set_mode(GameMode::Creative);
    (s.player.pos, s.player.flying) = (AT + DVec3::X * 3.0, true);
    s.vitals.effects.add(Effect::Speed, 1, 9999);
    s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 9));
    let id = s.id;
    host.agents.players.get_mut("Alex").unwrap().agent.session.camera = Some(Camera::Player(id));
    let ticks = |host: &mut Game, guest: &mut Game, n: usize| {
        for _ in 0..n {
            host.drive_pads(0.05);
            host.tick_agents();
            send(host, guest);
            guest.tick_views();
        }
        guest.view.fov.at(1.0)
    };
    let fast = ticks(&mut host, &mut guest, 20);
    assert!((fast - 1.2).abs() < 1e-3, "Speed II: {fast}");
    host.press_pad(false, true);
    let drawn = ticks(&mut host, &mut guest, 40);
    assert!((drawn - 1.2 * 0.85).abs() < 1e-3, "a full draw: {drawn}");
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Hud.extractHotbarAndDecorations` for a guest: none of what it carries
/// or how it does is on its screen.
#[test]
fn a_guests_screen_is_bare() {
    use crate::inventory::Stack;
    use crate::item::Item;

    let (dir, mut host, mut guest) = spectator("hud");
    let drawn = |guest: &mut Game| guest.build_ui(Instant::now()).0.len();
    guest.console.lines.clear();
    guest.tick_views();
    let bare = drawn(&mut guest);
    let s = &mut host.agents.players.get_mut("Alex").unwrap().agent.session;
    for slot in &mut s.inventory.slots[..9] {
        *slot = Some(Stack::new(Item::STICK, 5));
    }
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    (s.vitals.health, s.vitals.air, s.vitals.xp.level) = (3.0, 2.0, 7);
    host.mobs.entities.spawn(MobKind::Pig, AT + DVec3::X * 3.0);
    host.mobs.entities.ensure_mob_ids();
    let pig = Camera::Entity(MOB_VEHICLE | host.mobs.entities.mobs[0].uid);
    for camera in [None, Some(pig)] {
        host.agents.players.get_mut("Alex").unwrap().agent.session.camera = camera;
        host.tick_agents();
        send(&mut host, &mut guest);
        guest.console.lines.clear();
        guest.tick_views();
        assert!(guest.session.inventory.slots[8].is_some());
        assert_eq!(guest.session.camera, camera);
        assert_eq!(drawn(&mut guest), bare, "{camera:?}");
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// Through what has no number to go by: the guest finds its own copy of it,
/// by kind and place, so its view leaves that one out and moves with it.
#[test]
fn a_guest_sees_through_what_flies_and_falls() {
    use crate::world::block::Block;
    use voxelcraft::entity::fireball::Fireball;
    use voxelcraft::entity::passing::Passing;
    use voxelcraft::entity::targets::{Key, Watch};
    use voxelcraft::entity::tnt::PrimedTnt;

    let (dir, mut host, mut guest) = spectator("passing");
    let at = AT + DVec3::new(2.0, 1.2, 0.0);
    let up = DVec3::Y * 9.0;
    for key in [Key::Tnt(1), Key::Crystal(1), Key::Passing(Passing::Fireball(1)), Key::Passing(Passing::Falling(1))] {
        let e = &mut host.mobs.entities;
        match key {
            Key::Tnt(_) => e.tnt.extend([at + up, at].map(|p| PrimedTnt::new(p, DVec3::ZERO, 60.0))),
            Key::Crystal(_) => {
                for p in [at + up, at] {
                    e.crystals.spawn(p, None, true, false);
                }
            }
            Key::Passing(Passing::Fireball(_)) => {
                e.fireballs.extend([at + up, at].map(|p| Fireball::large(p, DVec3::X)));
            }
            // By its corner.
            _ => {
                let corner = at - DVec3::new(0.5, 0.0, 0.5);
                let fall = |p| (Block::SAND, p, p - DVec3::Y * 0.2);
                host.world.set_falling_replica([corner + up, corner].map(fall));
            }
        }
        host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = AT;
        send(&mut host, &mut guest);
        (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
        guest.press(A::Attack);
        settle(&mut host, &mut guest);
        host.drive_lan(0.05);
        host.tick_agents();
        send(&mut host, &mut guest);
        assert_eq!(guest.session.camera, Some(Camera::Watch(Watch::Place(key))));
        assert_eq!(guest.hide_seen_through(), Some(key), "its view leaves it out");
        let (there, here) = (&alex(&host).player, &guest.session.player);
        assert!(here.pos.distance(there.pos) < 1e-6 && here.pos != AT, "{key:?}: {}", here.pos);
        assert_eq!(here.eye(), there.eye());
        if key == Key::Passing(Passing::Falling(1)) {
            let feet = guest.view_eye(0.5) - DVec3::Y * guest.session.player.eye_height();
            assert!(feet.distance(here.pos - DVec3::Y * 0.1) < 1e-6, "between the ticks: {feet} by {}", here.pos);
        }

        let e = &mut host.mobs.entities;
        e.tnt.clear();
        e.crystals.list.clear();
        e.fireballs.clear();
        host.world.set_falling_replica([]);
        host.tick_agents();
        send(&mut host, &mut guest);
        assert_eq!((alex(&host).camera, guest.session.camera), (None, None), "{key:?}: gone");
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
