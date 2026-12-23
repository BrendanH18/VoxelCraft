//! v1.14: what Java's client knows of a mob the tick it happens, and a
//! guest's game here has to be sent: a guardian's beam and a wet wolf.
use super::*;
use voxelcraft::entity::MobKind;

/// What a view from `eye` has besides the animals' own boxes: the beams.
fn beams(game: &mut Game, eye: DVec3) -> Vec<([f32; 3], [u8; 4])> {
    let mesh = mesh(game, eye);
    assert!(mesh.boxes().is_empty() && mesh.translucent().is_empty());
    mesh.iter().map(|v| (v.pos, v.color)).collect()
}

#[test]
fn a_guest_sees_a_guardian_s_beam_and_a_wet_wolf() {
    let (dir, mut host, mut guest) = pair("beams");
    let eye = DVec3::new(0.5, 100.0, 0.5);
    host.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = eye;
    let at = eye + DVec3::X * 9.0;
    let kinds = [MobKind::Guardian, MobKind::ElderGuardian, MobKind::Wolf];
    let mobs = kinds.iter().enumerate().map(|(i, &k)| Mob::new(k, at + DVec3::Z * (i as f64 * 3.0 - 3.0), 0.0));
    host.mobs.entities.mobs = mobs.collect();
    host.mobs.entities.mobs[2].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
    host.mobs.entities.ensure_mob_ids();
    host.mobs.entities.snapshot_positions();
    send(&mut host, &mut guest);
    assert!(beams(&mut guest, eye).is_empty(), "no beam yet");

    // Between two of the periodic looks, as a charge comes and goes.
    for charge in [0.5f32, 2.0, 2.95] {
        for m in &mut host.mobs.entities.mobs[..2] {
            let a = m.aquatic.as_mut().unwrap();
            (a.beam, a.charge) = (Some(eye), charge);
        }
        let a = host.mobs.entities.mobs[2].animal.as_mut().unwrap();
        (a.wet, a.shaking, a.shake) = (true, charge > 1.0, charge - 0.5);
        send(&mut host, &mut guest);
        for (h, g) in host.mobs.entities.mobs.iter().zip(&guest.mobs.entities.mobs) {
            assert_eq!(g.guardian_beam_scale(), h.guardian_beam_scale(), "{:?} at {charge}", h.kind);
            assert_eq!((g.wolf_wet_shade(), g.wolf_shake().is_some()), (h.wolf_wet_shade(), h.wolf_shake().is_some()));
        }
        let seen = beams(&mut guest, eye);
        for z in [-3.0, 0.0] {
            let starts = |p: &[f32; 3]| (p[0] - 9.0).hypot(p[2] - z) < 0.5;
            assert!(seen.iter().any(|(p, _)| starts(p)), "both beams at {charge}");
        }
        assert!(seen == beams(&mut host, eye), "drawn alike at {charge}");
    }
    for m in &mut host.mobs.entities.mobs[..2] {
        m.aquatic.as_mut().unwrap().beam = None;
    }
    host.mobs.entities.mobs[2].animal.as_mut().unwrap().wet = false;
    send(&mut host, &mut guest);
    assert!(beams(&mut guest, eye).is_empty(), "the beams ended");
    assert_eq!(guest.mobs.entities.mobs[2].wolf_wet_shade(), 1.0);
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}
