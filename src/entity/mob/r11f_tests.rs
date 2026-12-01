//! v1.0 second gap round R11f: the parrot's `FlyingMoveControl` flight and
//! the rabbit's `RabbitMoveControl` hops, against Java 26.3's numbers.
use glam::{DVec3, IVec3};

use super::{Mob, MobKind};
use crate::entity::Rng;
use crate::physics::test_util::Grid;

/// One Java tick of a mob following its path: navigation, then the move
/// control and travel.
fn step(m: &mut Mob, w: &Grid, speed: f64, rng: &mut Rng) {
    let wish = m.follow_path(w, speed, false);
    m.java_tick(w, wish, speed, rng);
}

/// `FlyingMoveControl(10, false)` with `travelInAir`: in the air the
/// parrot accelerates `0.02 × (0, 0.4, 0.4)` a tick without gravity
/// against 0.91 drag, so at speed modifier 1.0 it moves `0.4 × 0.02 /
/// 0.09` (about 0.089 blocks a tick, 1.78 a second) and keeps 0.91 of that
/// as its motion; with no wanted position its gravity is back, slowed to
/// 0.6 by `calculateFlapping`.
#[test]
fn parrots_fly_at_javas_flying_speed_and_glide_down_when_waiting() {
    let w = Grid::flat(0);
    let mut rng = Rng::new(3);
    let mut m = Mob::new(MobKind::Parrot, DVec3::new(0.5, 8.0, 0.5), 0.0);
    m.on_ground = false;
    let speed = m.goal_speed(1.0);
    assert!(m.walk_to(&w, IVec3::new(60, 8, 0), 1, speed, false));
    for _ in 0..80 {
        step(&mut m, &w, speed, &mut rng);
    }
    let drag = f64::from(0.91_f32);
    let steady = 0.4 * f64::from(0.02_f32) * drag / (1.0 - drag);
    let per_tick = m.vel / 20.0;
    assert!((per_tick.x - steady).abs() < 0.004, "level flight {per_tick}");
    assert!(per_tick.y.abs() < 0.01 && (m.pos.y - 8.0).abs() < 1.5, "no gravity while it moves: {}", m.pos.y);
    // Waiting: gravity 0.08, drag 0.91 and the 0.6 of a falling parrot.
    m.nav.stop();
    for _ in 0..30 {
        m.java_tick(&w, None, speed, &mut rng);
        if m.on_ground {
            break;
        }
    }
    let terminal = -(0.08 * f64::from(0.91_f32) * 0.6) / (1.0 - f64::from(0.91_f32) * 0.6);
    let fall = m.vel.y / 20.0;
    assert!(m.on_ground || (fall - terminal).abs() < 0.01, "glides down at {fall}, Java {terminal}");
}

/// `RabbitMoveControl` and `RabbitJumpControl`: a walking rabbit (speed
/// modifier 0.6) has no ground speed between hops, waits
/// `jumpDelayTicks` 10 after each landing (3 at 2.2, its panic speed),
/// and leaves the ground at `getJumpPower` 0.2 plus the slow hop's
/// `moveRelative(0.1, (0, 1.5, 1))` lift, less a tick of gravity.
#[test]
fn rabbits_hop_on_javas_timing() {
    let w = Grid::flat(0);
    for (modifier, wait) in [(0.6, 10), (2.2, 3)] {
        let mut rng = Rng::new(5);
        let mut m = Mob::new(MobKind::Rabbit, DVec3::new(0.5, 1.0, 0.5), 0.0);
        m.on_ground = true;
        let speed = m.goal_speed(modifier);
        assert!(m.walk_to(&w, IVec3::new(80, 1, 0), 0, speed, false));
        let mut grounded = Vec::new();
        let mut run = 0;
        let mut first_lift = None;
        for _ in 0..240 {
            step(&mut m, &w, speed, &mut rng);
            // The hop leaves the ground on the tick it starts.
            if m.rabbit_started_jumping() && first_lift.is_none() {
                first_lift = Some(m.vel.y / 20.0);
            }
            // Ticks on the ground before each hop: the landing's (the
            // travel that lands), then the delay counted down from the
            // next tick's `customServerAiStep`.
            if m.rabbit_started_jumping() {
                grounded.push(run);
                run = 0;
            } else if m.on_ground {
                run += 1;
            }
        }
        // The first wait follows the spawn; the later ones each follow a
        // hop's landing.
        assert!(grounded.len() > 3, "{modifier}: hops {grounded:?}");
        for &g in &grounded[1..] {
            assert_eq!(g, wait + 1, "{modifier}: waits {grounded:?}");
        }
        assert!(m.pos.x > 5.0, "{modifier}: it travels, at {}", m.pos.x);
        if modifier <= 0.6 {
            let lift = (0.2_f64 + f64::from(0.1_f32) * 1.5 / 3.25_f64.sqrt() - 0.08) * f64::from(0.98_f32);
            let first = first_lift.unwrap();
            assert!((first - lift).abs() < 0.01, "first hop {first}, Java {lift}");
        }
    }
}
