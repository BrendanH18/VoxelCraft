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
fn spectator(test: &str) -> (PathBuf, Game, Game) {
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
