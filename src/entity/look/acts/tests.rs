use crate::entity::armadillo::{IDLE, ROLLING, SCARED, UNROLLING};
use crate::entity::{Mob, MobKind, model, sniffer};
use crate::lan::Packet;
use glam::{DVec3, Vec3};
use serde_json::{Value, json};

/// A mob, and what its host does to it at a tick of the test.
type Script = (MobKind, &'static str, u32, fn(&mut Mob, u32));

fn mesh(m: &Mob) -> model::EntityMesh {
    let mut mesh = model::EntityMesh::default();
    model::build(std::slice::from_ref(m), DVec3::NEG_X * 8.0, Vec3::X, 100.0, 0.5, &mut mesh);
    assert!(!mesh.skinned().is_empty());
    mesh
}

/// The same boxes in the same places, to a thousandth of a block: the last
/// of a fox's head tilt, smaller than that, isn't sent.
fn alike(a: &Mob, b: &Mob) -> bool {
    let (a, b) = (mesh(a), mesh(b));
    let near = |a: &[[f32; 4]; 3], b: &[[f32; 4]; 3]| {
        a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-3)
    };
    a.skinned().len() == b.skinned().len()
        && a.skinned().iter().zip(b.skinned()).all(|(a, b)| {
            (a.skins, a.min, a.max, a.light) == (b.skins, b.min, b.max, b.light) && near(&a.rows, &b.rows)
        })
}

/// One of the host's snapshots, through the frame codec.
fn sent(host: &Mob, refresh: bool) -> Value {
    let mut row = json!({});
    host.write_lan_look(&mut row, refresh);
    let bytes = Packet::State(json!({ "mobs": [row] })).encode().unwrap();
    let Packet::State(state) = Packet::decode(&bytes[4..]).unwrap() else { panic!("expected a state") };
    state["mobs"][0].clone()
}

/// The guest's side of a snapshot (`Game::apply_snapshot`): the clock, the
/// look and a tick of its own animations.
fn receive(guest: &mut Mob, host: &Mob, row: &Value) {
    guest.tick_count = host.tick_count.wrapping_sub(1);
    guest.apply_lan_look(row);
    guest.tick_count = guest.tick_count.wrapping_add(1);
    guest.tick_anim(DVec3::ZERO);
}

fn panda(m: &mut Mob, act: impl FnOnce(&mut crate::entity::panda::State)) {
    act(m.panda.as_mut().unwrap());
}

/// The actions that are over, or change, within the second between two
/// full looks: a guest that only had the looks would hold one frame of a
/// panda's roll and then jump, and would miss a fox's pounce. The host's
/// counters move here as its own ticks move them.
#[test]
fn a_guest_sees_every_tick_of_a_short_action() {
    let scripts: [Script; 9] = [
        (MobKind::Panda, "a roll", 40, |m, t| panda(m, |s| s.rolling = if t < 32 { t as u8 + 1 } else { 0 })),
        (MobKind::Panda, "a sneeze", 26, |m, t| panda(m, |s| s.sneezing = if t < 21 { t as u8 + 1 } else { 0 })),
        (MobKind::Panda, "a fright", 30, |m, t| {
            panda(m, |s| (s.sitting, s.scared) = (t < 12, t < 12));
        }),
        (MobKind::Panda, "a grumble", 40, |m, t| panda(m, |s| s.unhappy = 32u8.saturating_sub(t as u8))),
        (MobKind::PolarBear, "a warning", 24, |m, t| {
            let s = m.polar_bear.as_mut().unwrap();
            s.standing = t < 10;
            s.animation = (s.animation + if s.standing { 1.0 } else { -1.0 }).clamp(0.0, 6.0);
        }),
        (MobKind::Armadillo, "rolling up", 100, |m, t| {
            let s = m.armadillo.as_mut().unwrap();
            (s.pose, s.pose_ticks) = match t {
                0..=10 => (ROLLING, t as u16),
                11..=70 => (SCARED, t as u16 - 11),
                71..=90 => (UNROLLING, t as u16 - 71),
                _ => (IDLE, 0),
            };
            s.peeking = if (15..65).contains(&t) { 65 - t as u8 } else { 0 };
        }),
        (MobKind::Sniffer, "a scent", 40, |m, t| {
            let s = m.sniffer.as_mut().unwrap();
            (s.pose, s.elapsed) = if t < 30 { (sniffer::SCENTING, t as u16) } else { (sniffer::IDLE, 0) };
        }),
        (MobKind::Fox, "a stalk", 40, |m, t| {
            let s = m.fox.as_mut().unwrap();
            (s.crouching, s.interested) = (t < 30, t < 25);
            s.animate();
        }),
        (MobKind::Fox, "a pounce", 30, |m, t| {
            let s = m.fox.as_mut().unwrap();
            (s.pouncing, s.faceplanted) = ((3..10).contains(&t), (10..18).contains(&t));
            s.animate();
        }),
    ];
    for baby in [false, true] {
        for (kind, name, ticks, script) in scripts {
            let fresh = || {
                let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
                m.baby = baby;
                m
            };
            let (mut host, mut guest) = (fresh(), fresh());
            // The first sight of it is a full look; the action starts on
            // the snapshot after.
            receive(&mut guest, &host, &sent(&host, true));
            let mut wrong = Vec::new();
            for t in 0..ticks {
                script(&mut host, t);
                host.tick_count += 1;
                host.tick_anim(DVec3::ZERO);
                let row = sent(&host, (t + 1) % 20 == 0);
                receive(&mut guest, &host, &row);
                // A faceplanted fox's paddling legs run on a counter of the
                // model's own (`FoxModel.legMotionPos`), a frame at a time.
                let paddles = |m: &Mob| m.fox.as_ref().is_some_and(|s| s.faceplanted);
                if paddles(&host) != paddles(&guest) || !paddles(&host) && !alike(&host, &guest) {
                    wrong.push(t);
                }
            }
            assert!(wrong.is_empty(), "{kind:?}, baby {baby}: {name} differs at ticks {wrong:?}");
            let rest = sent(&host, false);
            assert!(rest.get("act").is_none(), "{kind:?}: nothing is sent once {name} is over: {rest}");
        }
    }
}

/// Whether a mob stands or flies picks its pose and drives its wings: a
/// parrot on the ground folds them and stands on its feet for a guest too.
#[test]
fn a_guest_sees_who_is_on_the_ground() {
    for kind in [MobKind::Parrot, MobKind::Bee, MobKind::Chicken] {
        let (mut host, mut guest) = (Mob::new(kind, DVec3::ZERO, 0.0), Mob::new(kind, DVec3::ZERO, 0.0));
        for on_ground in [true, false, true] {
            host.on_ground = on_ground;
            for t in 0..30 {
                host.tick_count += 1;
                host.tick_anim(DVec3::ZERO);
                let row = sent(&host, t == 0);
                receive(&mut guest, &host, &row);
            }
            // The wings' place in their beat isn't sent, as Java's isn't;
            // how far they are open is worked out from it.
            assert_eq!((host.on_ground, host.anim.flap_speed), (guest.on_ground, guest.anim.flap_speed), "{kind:?}");
            if on_ground {
                assert!(alike(&host, &guest), "{kind:?}");
            }
        }
    }
}

/// A pose is another machine's data: numbers out of range, of the wrong
/// type or missing leave a mob that still draws, within its own bounds.
#[test]
fn a_bad_act_stays_within_bounds() {
    let bad = [
        json!("roll"),
        json!([]),
        json!({ "0": 7 }),
        json!([-1, -1, -1, -1, -1]),
        json!([u64::MAX, u64::MAX, u64::MAX, u64::MAX, u64::MAX]),
        json!([1e300, 1e300, 1e300, 1e300, 1e300]),
        json!([63, "9", null, [1], true]),
    ];
    use MobKind as K;
    for kind in [K::Panda, K::PolarBear, K::Armadillo, K::Sniffer, K::Fox, K::Parrot] {
        for baby in [false, true] {
            for act in &bad {
                let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
                m.baby = baby;
                m.apply_lan_look(&json!({ "act": act, "air": "yes" }));
                assert!(m.on_ground || kind != K::Parrot);
                if let Some(s) = &m.panda {
                    assert!(s.rolling <= 32 && s.sneezing <= 21 && s.unhappy <= 32, "{act}");
                }
                if let Some(s) = &m.polar_bear {
                    assert!((0.0..=6.0).contains(&s.animation), "{act}");
                }
                if let Some(s) = &m.armadillo {
                    assert!(s.pose <= UNROLLING && s.peeking <= 50, "{act}");
                }
                if let Some(s) = &m.sniffer {
                    assert!(s.pose <= sniffer::RISING && s.elapsed <= 600, "{act}");
                }
                if let Some(s) = &m.fox {
                    let most = crate::entity::fox::MAX_CROUCH_AMOUNT;
                    assert!((0.0..=most).contains(&s.crouch_amount) && (0.0..=1.0).contains(&s.interested_angle));
                }
                for _ in 0..3 {
                    m.tick_count += 1;
                    m.tick_anim(DVec3::ZERO);
                    mesh(&m);
                }
            }
        }
    }
}

/// `Wolf.tick` on Java's client wets, shakes and dries the wolf itself: a
/// guest sees its fur darken in the rain and its shake, with the drops it
/// throws off, on the host's ticks.
#[test]
fn a_guest_sees_a_wet_wolf_shake_itself_dry() {
    for baby in [false, true] {
        let [mut host, mut guest] = [0, 1].map(|_| Mob::new(MobKind::Wolf, DVec3::ZERO, 0.0));
        (host.baby, guest.baby) = (baby, baby);
        receive(&mut guest, &host, &sent(&host, true));
        let (mut darkest, mut drops) = (1.0f32, false);
        for t in 0..80 {
            let a = host.animal.as_mut().unwrap();
            a.wet = (5..75).contains(&t);
            a.shaking = (30..75).contains(&t);
            a.shake = if a.shaking { ((t - 30) as f32 * 0.05).min(2.0) } else { 0.0 };
            host.tick_count += 1;
            host.tick_anim(DVec3::ZERO);
            receive(&mut guest, &host, &sent(&host, false));
            assert_eq!(guest.wolf_wet_shade(), host.wolf_wet_shade(), "baby {baby} tick {t}");
            assert_eq!(guest.wolf_shake(), host.wolf_shake(), "baby {baby} tick {t}");
            assert!(alike(&host, &guest), "baby {baby} tick {t}");
            darkest = darkest.min(guest.wolf_wet_shade());
            drops |= guest.wolf_shake().is_some_and(|s| s > 0.4);
        }
        assert!(darkest == 0.75 && drops);
        assert!(sent(&host, false).get("act").is_none(), "nothing is sent of a dry wolf");
        host.animal.as_mut().unwrap().shake = 1.0;
        guest.apply_lan_look(&json!({"act": [3, 1e300]}));
        assert_eq!(guest.wolf_shake(), Some(2.0));
    }
}

/// What else Java tells a client a mob does: `isAggressive` (raised arms,
/// an aimed bow), `isUsingItem` (the bow drawn back), a drowned's
/// `isSwimming` and the sheep's entity event 10 (its head in the grass).
/// Every kind that hunts looks the same to a guest, and stops with the host.
#[test]
fn a_guest_sees_hunters_aim_drowned_swim_and_sheep_graze() {
    use crate::entity::mob::Ai;
    let same = |host: &mut Mob, guest: &mut Mob, refresh: bool, what: &str| {
        host.tick_count += 1;
        host.tick_anim(DVec3::ZERO);
        receive(guest, host, &sent(host, refresh));
        let held = |m: &Mob| mesh(m).held_items().iter().map(|h| (h.transform, h.icon)).collect::<Vec<_>>();
        assert!(alike(host, guest) && held(host) == held(guest), "{:?} {what}", host.kind);
    };
    for kind in MobKind::ALL {
        let [mut host, mut guest] = [0, 1].map(|_| Mob::new(kind, DVec3::ZERO, 0.0));
        same(&mut host, &mut guest, true, "at rest");
        host.ai = Ai::Chase;
        same(&mut host, &mut guest, false, "hunting");
        host.ai = Ai::Idle;
        same(&mut host, &mut guest, false, "at rest again");
    }
    let [mut host, mut guest] = [0, 1].map(|_| Mob::new(MobKind::Skeleton, DVec3::ZERO, 0.0));
    same(&mut host, &mut guest, true, "at rest");
    host.ai = Ai::Chase;
    let mut frames = std::collections::HashSet::new();
    for t in 0..30 {
        host.show_bow_draw((t < 25).then_some(t));
        same(&mut host, &mut guest, false, "drawing its bow");
        frames.insert(mesh(&guest).held_items()[0].icon);
    }
    assert_eq!(frames.len(), 4, "the bow at rest and its three pulls: {frames:?}");

    let [mut host, mut guest] = [0, 1].map(|_| Mob::new(MobKind::Drowned, DVec3::ZERO, 0.0));
    (host.in_water, guest.in_water) = (true, true);
    same(&mut host, &mut guest, true, "treading water");
    let treading = mesh(&guest).skinned().to_vec();
    for t in 0..30 {
        host.show_drowned_swimming(t < 15);
        same(&mut host, &mut guest, false, "swimming");
        assert!(t != 14 || mesh(&guest).skinned() != treading, "it lies flat");
    }

    for baby in [false, true] {
        let [mut host, mut guest] = [0, 1].map(|_| Mob::new(MobKind::Sheep, DVec3::ZERO, 0.0));
        (host.baby, guest.baby) = (baby, baby);
        same(&mut host, &mut guest, true, "standing");
        for t in 0..45 {
            host.animal.as_mut().unwrap().grazing = (2.0 - t as f32 * 0.05).max(0.0);
            same(&mut host, &mut guest, false, "grazing");
        }
    }
}
