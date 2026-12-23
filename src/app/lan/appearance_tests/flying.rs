//! v1.14 Track 19: what flies, on a guest's screen.

use super::*;
use voxelcraft::entity::in_flight::InFlight;
use voxelcraft::entity::model::flying::line::InHand;

/// A guest's own hook hangs from the rod before its eyes, though its game
/// counts its own player as the host, and another guest's from beside them,
/// though their number differs in the two games. The host's own hangs from
/// the host.
#[test]
fn a_guest_holds_its_own_line() {
    let (dir, mut host, mut guest) = pair("fishing");
    let at = DVec3::new(0.5, 100.0, 0.5);
    let alex = &mut host.agents.players.get_mut("Alex").unwrap().agent.session;
    alex.player.pos = at + DVec3::X * 6.0;
    let id = alex.id;
    host.agents.insert("Sam".into(), Agent::new(at));
    let sam = host.agents.players.get_mut("Sam").unwrap();
    sam.active = true;
    let sams = sam.id;
    let hook = |whose: &str, at: DVec3| InFlight {
        what: format!("fishing_bobber:{whose}"),
        at,
        dir: DVec3::X,
        burning: false,
    };
    // A host that plays, not a dedicated server.
    host.server = None;
    host.session.player.pos = at - DVec3::X * 6.0;
    let hooks = [
        hook("Alex", at + DVec3::new(6.0, 1.0, 5.0)),
        hook("Sam", at + DVec3::Z * 5.0),
        hook("", at + DVec3::new(-6.0, 0.0, 7.0)),
    ];
    host.mobs.entities.hold_in_flight(&hooks, |name| match name {
        "Alex" => id,
        "Sam" => sams,
        _ => PlayerId::HOST,
    });
    send(&mut host, &mut guest);

    let hers = guest.own_id();
    assert_eq!(hers, id);
    assert_ne!(hers, PlayerId::HOST);
    let owners: Vec<_> = guest.mobs.entities.bobbers.iter().map(|b| b.owner).collect();
    assert_eq!(owners, [id, sams, PlayerId::HOST]);
    guest.rendered_eye = guest.session.player.eye();
    let eye = guest.rendered_eye;
    let view = InHand { eye, forward: Vec3::X, fov: 70.0, aspect: 1.6 };
    let everything = voxelcraft::entity::draw_distance::DrawDistance::fog_only(1000.0);
    let lines = guest.fishing_lines(hers, Some(&view), (eye, &everything), 1.0);
    let hers = lines.iter().find(|l| (l.0 - hooks[0].at).length() < 1e-3).expect("her own line");
    assert!((hers.1 - eye).length() < 1.0 && hers.1.x > eye.x, "before her eyes: {} {eye}", hers.1);
    // Sam's runs from beside Sam, whatever number the guest's game gives
    // that player of its own.
    let theirs = lines.iter().find(|l| (l.0 - hooks[1].at).length() < 1e-3).expect("Sam's line");
    assert!((theirs.1 - at).length() < 3.0, "beside Sam: {} {at}", theirs.1);
    let hosts = lines.iter().find(|l| (l.0 - hooks[2].at).length() < 1e-3).expect("the host's line");
    assert!((hosts.1 - (at - DVec3::X * 6.0)).length() < 3.0, "beside the host: {} {at}", hosts.1);
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}
