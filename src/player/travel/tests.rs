//! Player movement against Java 26.3: tick-by-tick values derived from
//! `LivingEntity.travel`, `jumpFromGround` and `LocalPlayer.modifyInput`, and
//! the published Java speeds they produce (walking 4.317 m/s, sprinting
//! 5.612 m/s, sneaking 1.295 m/s, a 1.2522-block jump).

use glam::{DVec3, IVec3};

use super::super::{MoveInput, Player};
use super::modify_input;
use crate::entity::model::PlayerPose;
use crate::physics::test_util::Grid;
use crate::world::block::Block;

const FLOOR: i32 = 64;

fn ground() -> Grid {
    Grid::flat(FLOOR)
}

/// A player standing on the floor facing +X, settled onto the ground.
fn standing(world: &Grid) -> Player {
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64, 0.5));
    for _ in 0..3 {
        p.tick(MoveInput::default(), world);
    }
    assert!(p.on_ground, "settled on the floor");
    assert_eq!(p.pos.y, FLOOR as f64, "Java collision leaves the feet exactly on the block");
    p
}

fn forward() -> MoveInput {
    MoveInput { forward: 1.0, ..Default::default() }
}

/// Ticks `n` times and returns the last tick's displacement.
fn run(p: &mut Player, world: &Grid, input: MoveInput, n: usize) -> DVec3 {
    let mut last = DVec3::ZERO;
    for _ in 0..n {
        let before = p.pos;
        p.tick(input, world);
        last = p.pos - before;
    }
    last
}

fn near(a: f64, b: f64, tolerance: f64, what: &str) {
    assert!((a - b).abs() <= tolerance, "{what}: {a} vs {b}");
}

#[test]
fn walking_accelerates_like_java_and_tops_out_at_4_317_metres_a_second() {
    let world = ground();
    let mut p = standing(&world);
    // Tick 1: `0.1 * (0.21600002 / 0.6^3)` (floats) times the 0.98 key scale.
    let first = run(&mut p, &world, forward(), 1);
    let accel = (0.1_f32 * (0.21600002_f32 / (0.6_f32 * 0.6_f32 * 0.6_f32))) as f64 * 0.98_f32 as f64;
    near(first.x, accel, 1e-9, "first walking tick");
    // Tick 2 keeps 0.546 of it (`0.6 * 0.91` as floats).
    let second = run(&mut p, &world, forward(), 1);
    near(second.x, accel + accel * (0.6_f32 * 0.91_f32) as f64, 1e-9, "second walking tick");
    let top = run(&mut p, &world, forward(), 200);
    near(top.x * 20.0, 4.317, 0.001, "walking speed");
    assert!(top.z.abs() < 1e-12 && top.y == 0.0);
}

#[test]
fn sprinting_latches_and_sneaking_slows_to_java_speeds() {
    let world = ground();
    let mut p = standing(&world);
    let sprint = MoveInput { sprint: true, ..forward() };
    run(&mut p, &world, sprint, 1);
    assert!(p.sprinting);
    // Releasing the sprint key does not stop a Java sprint.
    let top = run(&mut p, &world, forward(), 200);
    assert!(p.sprinting, "sprint stays latched while moving forward");
    near(top.x * 20.0, 5.612, 0.001, "sprinting speed");
    // Letting go of forward ends it.
    run(&mut p, &world, MoveInput::default(), 1);
    assert!(!p.sprinting);

    let mut p = standing(&world);
    let sneak = MoveInput { descend: true, ..forward() };
    let top = run(&mut p, &world, sneak, 200);
    assert!(p.crouching && p.pose == PlayerPose::Crouching);
    near(top.x * 20.0, 1.295, 0.001, "sneaking speed");
}

#[test]
fn double_tapping_forward_starts_a_sprint() {
    let world = ground();
    let mut p = standing(&world);
    run(&mut p, &world, forward(), 1);
    run(&mut p, &world, MoveInput::default(), 2);
    assert!(!p.sprinting);
    run(&mut p, &world, forward(), 1);
    assert!(p.sprinting, "a second press inside the 7-tick window sprints");
}

#[test]
fn hunger_or_blindness_stops_a_sprint() {
    let world = ground();
    let mut p = standing(&world);
    run(&mut p, &world, MoveInput { sprint: true, ..forward() }, 5);
    assert!(p.sprinting);
    run(&mut p, &world, MoveInput { sprint_blocked: true, sprint: true, ..forward() }, 1);
    assert!(!p.sprinting);
}

#[test]
fn diagonal_keys_reach_full_input_length() {
    // `modifyInputSpeedForSquareMovement`: 0.98 straight, 1.0 diagonally.
    let (x, y) = modify_input(0.0, 1.0, false, false);
    assert!((x, y) == (0.0, 0.98));
    let d = std::f32::consts::FRAC_1_SQRT_2;
    let (x, y) = modify_input(d, d, false, false);
    near((x * x + y * y).sqrt() as f64, 1.0, 1e-6, "diagonal input length");
    // Sneaking scales before squaring: 0.98 * 0.3 straight.
    let (_, y) = modify_input(0.0, 1.0, false, true);
    near(y as f64, (0.98_f32 * 0.3_f32) as f64, 1e-9, "sneaking input");
    let (_, y) = modify_input(0.0, 1.0, true, false);
    near(y as f64, (0.98_f32 * 0.2_f32) as f64, 1e-9, "item use input");
}

#[test]
fn a_standing_jump_follows_javas_arc() {
    let world = ground();
    let mut p = standing(&world);
    let jump = MoveInput { jump: true, ..Default::default() };
    // Heights above the floor after each tick of a held jump (Java's
    // 0.42 take-off, 0.08 gravity, 0.98 drag).
    let expected = [
        0.41999998688697815,
        0.7531999805212017,
        1.0013359791121474,
        1.166109260938214,
        1.2491870787446813,
        1.2522033402537238,
    ];
    p.tick(jump, &world);
    assert!(p.jumped);
    near(p.pos.y - FLOOR as f64, expected[0], 1e-12, "tick 1");
    for (i, &h) in expected.iter().enumerate().skip(1) {
        p.tick(MoveInput::default(), &world);
        near(p.pos.y - FLOOR as f64, h, 1e-9, &format!("tick {}", i + 1));
    }
    let mut ticks = expected.len();
    while !p.on_ground {
        p.tick(MoveInput::default(), &world);
        ticks += 1;
    }
    assert_eq!(ticks, 12, "a jump lands on its twelfth tick");
    assert_eq!(p.pos.y, FLOOR as f64);
}

#[test]
fn holding_jump_waits_ten_ticks_between_jumps() {
    let world = ground();
    let mut p = standing(&world);
    let jump = MoveInput { jump: true, ..Default::default() };
    let mut takeoffs = Vec::new();
    for tick in 0..40 {
        p.tick(jump, &world);
        if p.jumped {
            takeoffs.push(tick);
        }
    }
    // Landing on tick 11 is inside the 10-tick `noJumpDelay`, so the next
    // jump waits for the ground, then for the delay.
    assert!(takeoffs.len() >= 3, "{takeoffs:?}");
    assert!(takeoffs.windows(2).all(|w| w[1] - w[0] >= 10), "{takeoffs:?}");
}

#[test]
fn a_sprint_jump_adds_a_fifth_of_a_block_forward() {
    let world = ground();
    let mut p = standing(&world);
    run(&mut p, &world, MoveInput { sprint: true, ..forward() }, 30);
    let before = p.vel.x / 20.0;
    p.tick(MoveInput { jump: true, ..forward() }, &world);
    // Ground friction applied to the pre-jump motion, plus the boost and
    // this tick's sprint acceleration, all spent on the move.
    assert!(p.jumped);
    let moved = p.vel.x / 20.0 / (0.6_f32 * 0.91_f32) as f64;
    assert!(moved > before + 0.2, "{moved} after {before}");
}

#[test]
fn steps_up_slabs_but_not_full_blocks() {
    let mut world = ground();
    world.set(IVec3::new(2, FLOOR, 0), Block::STONE_SLAB);
    let mut p = standing(&world);
    // Six ticks of walking reach the slab and step onto it in one move.
    run(&mut p, &world, forward(), 6);
    assert!(p.pos.y == FLOOR as f64 && p.pos.x < 1.7);
    run(&mut p, &world, forward(), 1);
    near(p.pos.y, FLOOR as f64 + 0.5, 1e-9, "stepped onto the slab");
    assert!(!p.horizontal_collision(), "the step carried the whole move");

    let mut world = ground();
    world.set(IVec3::new(2, FLOOR, 0), Block::STONE);
    let mut p = standing(&world);
    run(&mut p, &world, forward(), 30);
    assert_eq!(p.pos.y, FLOOR as f64);
    // Java's float width: half of `0.6f`.
    near(p.pos.x, 2.0 - super::super::HALF_WIDTH, 1e-12, "stopped flush against the block");
    assert!(p.horizontal_collision());
}

#[test]
fn sneaking_never_walks_off_an_edge() {
    let mut world = ground();
    // A pillar one block wide: stone at x = 0 only, a drop everywhere else.
    for x in -3..=3 {
        for z in -3..=3 {
            if (x, z) != (0, 0) {
                world.set(IVec3::new(x, FLOOR - 1, z), Block::AIR);
                world.set(IVec3::new(x, FLOOR - 2, z), Block::AIR);
            }
        }
    }
    let mut p = standing(&world);
    run(&mut p, &world, MoveInput { descend: true, ..forward() }, 60);
    assert!(p.on_ground);
    assert_eq!(p.pos.y, FLOOR as f64);
    // The box may overhang until only its edge is over the block.
    assert!(p.pos.x <= 1.0 + 0.3 + 1e-9, "{}", p.pos.x);
    assert!(p.pos.x > 1.2, "walks right up to the edge: {}", p.pos.x);
}

#[test]
fn ladders_climb_at_2_35_and_slide_at_3_metres_a_second() {
    let mut world = ground();
    for y in FLOOR..FLOOR + 20 {
        world.set(IVec3::new(0, y, 0), Block::LADDER);
    }
    let mut p = standing(&world);
    let jump = MoveInput { jump: true, ..Default::default() };
    let climb = run(&mut p, &world, jump, 40);
    // Climbing sets 0.2, then gravity and drag: (0.2 - 0.08) * 0.98 a tick.
    let rate = (0.2 - 0.08) * 0.98_f32 as f64;
    near(climb.y, rate, 1e-9, "climb displacement");
    near(climb.y * 20.0, 2.35, 0.01, "climb speed");
    near(p.vel.y / 20.0, rate, 1e-9, "climb motion");
    let slide = run(&mut p, &world, MoveInput::default(), 20);
    near(slide.y, -0.15_f32 as f64, 1e-9, "slide");
    // Sneaking holds on.
    run(&mut p, &world, MoveInput { descend: true, ..Default::default() }, 2);
    let held = run(&mut p, &world, MoveInput { descend: true, ..Default::default() }, 5);
    assert_eq!(held.y, 0.0);
    assert!(p.climbing);
}

#[test]
fn soul_sand_slows_walking_to_two_fifths() {
    let mut world = ground();
    for x in -2..40 {
        world.set(IVec3::new(x, FLOOR - 1, 0), Block::SOUL_SAND);
    }
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64, 0.5));
    for _ in 0..5 {
        p.tick(MoveInput::default(), &world);
    }
    // Soul sand's collision is 14/16 tall.
    near(p.pos.y, FLOOR as f64 - 0.125, 1e-9, "sunk into soul sand");
    let top = run(&mut p, &world, forward(), 200);
    // Each move is d = v + a for the walking acceleration a, and the motion
    // kept is v = 0.4 * 0.546 * d.
    let a = (0.1_f32 * (0.21600002_f32 / (0.6_f32 * 0.6_f32 * 0.6_f32))) as f64 * 0.98_f32 as f64;
    let f = (0.6_f32 * 0.91_f32) as f64;
    near(top.x, a / (1.0 - 0.4_f32 as f64 * f), 1e-9, "soul sand displacement");
}

/// v1.0 Track 5: Soul Speed III boots on soul sand: no slowdown (movement
/// efficiency 1) and 0.0615 more `movement_speed`; on stone the effect goes
/// at the first block change, and the speed is plain walking again.
#[test]
fn soul_speed_boots_outrun_soul_sand() {
    use crate::enchant::Enchantment;
    use crate::inventory::Stack;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    let mut world = ground();
    for x in -2..30 {
        world.set(IVec3::new(x, FLOOR - 1, 0), Block::SOUL_SAND);
    }
    let mut boots = Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron), 1);
    boots.enchants.set(Enchantment::SoulSpeed, 3);
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64, 0.5));
    p.powder_snow_equipment(&[None, None, None, Some(boots)], 0);
    for _ in 0..5 {
        p.tick(MoveInput::default(), &world);
    }
    assert!(p.soul.active, "standing on soul sand starts it");
    let top = run(&mut p, &world, forward(), 60);
    let speed = crate::knockback::movement_speed_with(0, 0, false, 0.0615) as f64;
    near(speed, 0.1615, 1e-6, "movement_speed");
    let a = speed * (0.21600002_f32 / (0.6_f32 * 0.6_f32 * 0.6_f32)) as f64 * 0.98_f32 as f64;
    let f = (0.6_f32 * 0.91_f32) as f64;
    near(top.x, a / (1.0 - f), 1e-6, "full speed on soul sand");
    assert!(top.x > 4.317 / 20.0, "faster than walking on stone");
    // Past the sand (x 30 on), stone: plain walking at Java's 4.317 m/s.
    let stone = run(&mut p, &world, forward(), 60);
    assert!(p.pos.x > 31.0 && !p.soul.active);
    near(stone.x * 20.0, 4.317, 2e-3, "walking speed on stone");
}

#[test]
fn ice_keeps_momentum() {
    let mut world = ground();
    for x in -2..60 {
        world.set(IVec3::new(x, FLOOR - 1, 0), Block::ICE);
    }
    let mut p = standing(&world);
    run(&mut p, &world, forward(), 100);
    let mut glide = 0;
    while p.vel.x.abs() > 0.0 && glide < 400 {
        p.tick(MoveInput::default(), &world);
        glide += 1;
    }
    // `0.98 * 0.91` a tick takes walking speed under the 0.003 cut-off in
    // about 37 ticks; stone's `0.6 * 0.91` takes 7.
    assert!((35..=40).contains(&glide), "{glide}");
    let world = ground();
    let mut p = standing(&world);
    run(&mut p, &world, forward(), 100);
    let mut stop = 0;
    while p.vel.x.abs() > 0.0 {
        p.tick(MoveInput::default(), &world);
        stop += 1;
    }
    assert!(stop <= 8, "{stop}");
}

#[test]
fn cobwebs_hold_a_falling_player() {
    let mut world = ground();
    world.set(IVec3::new(0, FLOOR + 2, 0), Block::COBWEB);
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 4.0, 0.5));
    let mut ticks = 0;
    while !p.on_ground && ticks < 400 {
        p.tick(MoveInput::default(), &world);
        ticks += 1;
    }
    assert!(ticks > 40, "the web slows the fall to a crawl: {ticks} ticks");
}

/// v0.15 Track D: Weaving (`WebBlock.entityInside`) holds the player less:
/// (0.5, 0.25, 0.5) instead of (0.25, 0.05, 0.25).
#[test]
fn weaving_slips_through_cobwebs_faster() {
    use crate::simulation::effects::{Effect, Effects};
    let fall = |weaving: bool| {
        let mut world = ground();
        for y in FLOOR..FLOOR + 3 {
            world.set(IVec3::new(0, y, 0), Block::COBWEB);
        }
        let mut effects = Effects::default();
        if weaving {
            effects.add(Effect::Weaving, 0, 3600);
        }
        let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 4.0, 0.5));
        let mut ticks = 0;
        while !p.on_ground && ticks < 1000 {
            p.apply_effects(&effects);
            p.tick(MoveInput::default(), &world);
            ticks += 1;
        }
        ticks
    };
    let (plain, woven) = (fall(false), fall(true));
    assert!(woven * 2 < plain, "weaving {woven} ticks vs {plain}");
}

/// v0.15 Track D: `LivingEntity.travelInAir` under Levitation: the vertical
/// motion eases a fifth of the way toward 0.05 a tick per level, then takes
/// the 0.98 drag, so a levitating player rises at a steady
/// `0.98 * 0.2 * target / (1 - 0.98 * 0.8)` a tick, and no fall is counted.
#[test]
fn levitation_lifts_the_player_steadily() {
    use crate::simulation::effects::{Effect, Effects};
    for amplifier in [0u8, 1, 4] {
        let world = ground();
        let mut p = standing(&world);
        let mut effects = Effects::default();
        effects.add(Effect::Levitation, amplifier, 3600);
        p.apply_effects(&effects);
        let rise = run(&mut p, &world, MoveInput::default(), 200);
        let target = 0.05 * (f64::from(amplifier) + 1.0);
        let steady = 0.98 * 0.2 * target / (1.0 - 0.98 * 0.8);
        near(rise.y, steady, 1e-6, "levitating");
        assert!(!p.on_ground);
    }
    // Without it, the player falls back.
    let world = ground();
    let mut p = standing(&world);
    let mut effects = Effects::default();
    effects.add(Effect::Levitation, 0, 3600);
    p.apply_effects(&effects);
    run(&mut p, &world, MoveInput::default(), 40);
    p.apply_effects(&Effects::default());
    let fall = run(&mut p, &world, MoveInput::default(), 3);
    assert!(fall.y < 0.0);
}

#[test]
fn still_water_sinks_at_half_a_block_a_second() {
    let mut world = ground();
    for y in FLOOR..FLOOR + 40 {
        world.set(IVec3::new(0, y, 0), Block::WATER);
    }
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 30.0, 0.5));
    let sink = run(&mut p, &world, MoveInput::default(), 60);
    assert!(p.in_water);
    // y' = 0.8 y - 0.08 / 16.
    near(sink.y, -0.025, 1e-6, "sinking");
    // Holding jump adds 0.04 a tick before the move, and y' = 0.8 (y + 0.04)
    // - 0.005 after it, so each move rises y + 0.04 = 0.175.
    let rise = run(&mut p, &world, MoveInput { jump: true, ..Default::default() }, 40);
    near(rise.y, 0.175, 1e-4, "swimming up");
}

#[test]
fn flowing_water_pushes_the_player_downstream() {
    let mut world = ground();
    world.set(IVec3::new(0, FLOOR, 0), Block::WATER);
    for x in 1..=7 {
        world.set(IVec3::new(x, FLOOR, 0), Block(23 + x as u16));
        for z in [-1, 1] {
            world.set(IVec3::new(x, FLOOR, z), Block::STONE);
        }
    }
    let mut p = standing(&world);
    p.pos.x = 2.5;
    run(&mut p, &world, MoveInput::default(), 20);
    assert!(p.pos.x > 2.6, "carried along +X: {}", p.pos.x);
}

#[test]
fn a_one_block_gap_forces_a_slow_crawl() {
    let mut world = ground();
    for x in -2..20 {
        world.set(IVec3::new(x, FLOOR + 1, 0), Block::STONE);
    }
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64, 0.5));
    p.tick(MoveInput::default(), &world);
    assert_eq!(p.pose, PlayerPose::Swimming);
    let top = run(&mut p, &world, forward(), 200);
    assert!(p.pose.crawling(p.in_water));
    near(top.x * 20.0, 1.295, 0.001, "crawling speed");
}

#[test]
fn a_bed_bounces_a_falling_player_unless_sneaking() {
    let mut world = ground();
    world.set(IVec3::new(0, FLOOR, 0), Block::BED_FOOT);
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 5.0, 0.5));
    let mut bounced = false;
    for _ in 0..60 {
        let was_falling = p.vel.y < 0.0;
        p.tick(MoveInput::default(), &world);
        bounced |= was_falling && p.vel.y > 0.0;
    }
    assert!(bounced);

    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 5.0, 0.5));
    let sneak = MoveInput { descend: true, ..Default::default() };
    for _ in 0..60 {
        p.tick(sneak, &world);
        assert!(p.vel.y <= 0.0, "no bounce while sneaking");
    }
}

#[test]
fn creative_flight_moves_like_java() {
    let world = ground();
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 10.0, 0.5));
    p.can_fly = true;
    p.flying = true;
    let up = run(&mut p, &world, MoveInput { jump: true, ..Default::default() }, 60);
    // Each move is y + 0.15 with y' = 0.6 (y + 0.15): 0.375 a tick.
    near(up.y, 0.375, 1e-6, "flying up");
    run(&mut p, &world, MoveInput::default(), 60);
    let level = run(&mut p, &world, forward(), 200);
    // x' = 0.91 (x + 0.05 * 0.98).
    near(level.x, 0.05_f32 as f64 * 0.98_f32 as f64 / (1.0 - 0.91_f32 as f64), 1e-6, "flying speed");
}

#[test]
fn a_one_and_a_half_block_gap_forces_a_crouch_without_the_sneak_key() {
    // A bottom slab floor under a stone ceiling leaves exactly 1.5 blocks.
    let mut world = ground();
    for x in -2..20 {
        world.set(IVec3::new(x, FLOOR, 0), Block::STONE_SLAB);
        world.set(IVec3::new(x, FLOOR + 2, 0), Block::STONE);
    }
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 0.5, 0.5));
    p.tick(MoveInput::default(), &world);
    assert_eq!(p.pose, PlayerPose::Crouching, "standing doesn't fit, crouching does");
    // `LocalPlayer.crouching` follows on the next tick, and with it the 0.3 input.
    let top = run(&mut p, &world, forward(), 200);
    assert!(p.crouching);
    near(top.x * 20.0, 1.295, 0.001, "crouch-walking speed");
}

#[test]
fn sprinting_under_water_swims_with_the_low_pose() {
    let mut world = ground();
    for x in -2..40 {
        for y in FLOOR..FLOOR + 6 {
            world.set(IVec3::new(x, y, 0), Block::WATER);
        }
    }
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 2.0, 0.5));
    run(&mut p, &world, MoveInput::default(), 3);
    assert!(p.head_in_water(&world));
    run(&mut p, &world, MoveInput { sprint: true, ..forward() }, 3);
    assert!(p.sprinting && p.swimming);
    assert_eq!(p.pose, PlayerPose::Swimming);
    assert!(!p.pose.crawling(p.in_water), "swimming, not crawling");
    // Letting go of forward off the ground ends the swim sprint, and the
    // pose stands back up.
    run(&mut p, &world, MoveInput::default(), 2);
    assert!(!p.sprinting && !p.swimming);
    assert_eq!(p.pose, PlayerPose::Standing);
}

/// Java 26.3 Blocks.HONEY_BLOCK factors are applied to retained velocity,
/// not directly to displacement (steady walking therefore is not 4.317 * 0.4).
#[test]
fn honey_speed_and_jump_follow_java_factors() {
    let mut world = ground();
    for x in -2..80 {
        for z in -2..3 {
            world.set(IVec3::new(x, FLOOR - 1, z), Block::HONEY_BLOCK);
        }
    }
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 - 0.0625, 0.5));
    run(&mut p, &world, MoveInput::default(), 3);
    assert!(p.on_ground && p.on_honey(&world));
    let first = run(&mut p, &world, forward(), 1);
    let drag = f64::from(0.6_f32 * 0.91_f32);
    near(p.vel.x / 20.0, first.x * f64::from(0.4_f32) * drag, 1e-9, "honey retained velocity");
    let top = run(&mut p, &world, forward(), 200);
    let acceleration = f64::from(0.1_f32 * (0.21600002_f32 / (0.6_f32 * 0.6_f32 * 0.6_f32))) * f64::from(0.98_f32);
    near(top.x, acceleration / (1.0 - f64::from(0.4_f32) * drag), 1e-8, "Java honey walking");
    let base = p.pos.y;
    p.vel = DVec3::ZERO;
    p.tick(MoveInput { jump: true, ..Default::default() }, &world);
    near(p.pos.y - base, f64::from(0.42_f32 * 0.5_f32), 1e-9, "honey jump impulse");
    let mut peak = p.pos.y;
    for _ in 0..20 {
        p.tick(MoveInput::default(), &world);
        peak = peak.max(p.pos.y);
    }
    near(peak - base, 0.3838519838586434, 1e-7, "honey jump height");
    assert!(p.on_ground);
}

#[test]
fn honey_wall_slides_at_java_post_gravity_speed_and_resets_fall_distance() {
    let mut world = ground();
    for y in FLOOR..FLOOR + 30 {
        world.set(IVec3::new(1, y, 0), Block::HONEY_BLOCK);
    }
    let mut p = Player::new(DVec3::new(0.7625, (FLOOR + 20) as f64, 0.5));
    p.vel = DVec3::new(0.0, -20.0, 0.0);
    for _ in 0..10 {
        p.tick(MoveInput::default(), &world);
        assert!(p.honey_sliding);
        near(p.vel.y, (-0.05 - 0.08) * f64::from(0.98_f32) * 20.0, 1e-12, "honey slide");
        assert_eq!(p.motion.fall_distance, 0.0);
    }
    p.pos.x = 0.5;
    p.tick(MoveInput::default(), &world);
    assert!(!p.honey_sliding, "moving away leaves the wall");
    assert!(p.vel.y < -2.548);
}

#[test]
fn honey_slide_thresholds_scale_horizontal_motion_and_honey_does_not_bounce() {
    let mut p = Player::new(DVec3::new(0.7625, 65.0, 0.5));
    p.motion.fall_distance = 20.0;
    let mut dm = DVec3::new(0.2, (-0.5 - 0.08) * f64::from(0.98_f32), 0.1);
    p.honey_slide(IVec3::new(1, 65, 0), &mut dm);
    near(dm.x, 0.02, 1e-12, "slide x reduction");
    near(dm.z, 0.01, 1e-12, "slide z reduction");
    assert!(p.honey_sliding);
    p.honey_sliding = false;
    dm.y = (-0.08 - 0.08) * f64::from(0.98_f32);
    p.honey_slide(IVec3::new(1, 65, 0), &mut dm);
    assert!(!p.honey_sliding, "old Y at threshold does not slide");
    let mut world = ground();
    world.set(IVec3::new(0, FLOOR - 1, 0), Block::HONEY_BLOCK);
    p = Player::new(DVec3::new(0.5, (FLOOR + 10) as f64, 0.5));
    for _ in 0..80 {
        p.tick(MoveInput::default(), &world);
        if p.on_ground {
            near(p.pos.y, FLOOR as f64 - 0.0625, 1e-12, "honey collision top");
            assert!(p.vel.y <= 0.0, "SUPPRESSES_BOUNCE");
            return;
        }
    }
    panic!("never landed on honey");
}

#[test]
fn swift_sneak_raises_the_sneaking_speed_attribute() {
    use crate::enchant::{Enchantment, Enchants};
    use crate::inventory::Stack;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    // `sneaking_speed` 0.3 + 0.15 per level, so level III sneaks at 0.75
    // of walking input: 1.295 m/s scales to 3.2375 m/s.
    for (level, expected) in [(0u8, 1.295), (1, 1.295 * 0.45 / 0.3), (3, 1.295 * 0.75 / 0.3)] {
        let world = ground();
        let mut p = standing(&world);
        let mut legs = Stack::new(Item::armor(ArmorPiece::Leggings, ArmorMaterial::Iron), 1);
        legs.enchants = Enchants::NONE.with(Enchantment::SwiftSneak, level);
        p.powder_snow_equipment(&[None, None, Some(legs), None], 0);
        let sneak = MoveInput { descend: true, ..forward() };
        let mut top = DVec3::ZERO;
        for _ in 0..200 {
            p.powder_snow_equipment(&[None, None, Some(legs), None], 0);
            top = run(&mut p, &world, sneak, 1);
        }
        near(top.x * 20.0, expected, 0.002, "swift sneak speed");
    }
}

/// v1.0 Track 9: walks `p` forward (or as `input` says) for `n` ticks and
/// returns the highest the feet got.
fn highest(p: &mut Player, world: &Grid, input: MoveInput, n: usize) -> f64 {
    let mut top = p.pos.y;
    for _ in 0..n {
        p.tick(input, world);
        top = top.max(p.pos.y);
    }
    top
}

/// v1.0 Track 9: `LocalPlayer.updateAutoJump`. With the option on, walking
/// into a one-block step jumps onto it; off (Java 26.3's default) it stops.
#[test]
fn auto_jump_climbs_a_one_block_step_only_when_enabled() {
    let mut world = ground();
    for x in 2..12 {
        world.set(IVec3::new(x, FLOOR, 0), Block::STONE);
    }
    let mut off = standing(&world);
    assert!(!off.auto_jump, "off by default");
    assert_eq!(highest(&mut off, &world, forward(), 30), FLOOR as f64);
    let mut on = standing(&world);
    on.auto_jump = true;
    // The jump comes the tick after the move that found the block: a
    // vertical velocity of Java's 0.42 a tick.
    let mut jumped_at = None;
    for tick in 0..30 {
        on.tick(forward(), &world);
        if on.jumped && jumped_at.is_none() {
            jumped_at = Some(tick);
            near(on.vel.y / 20.0, (0.42_f32 - 0.08) as f64 * 0.98_f32 as f64, 1e-6, "jump velocity after gravity");
        }
    }
    assert_eq!(jumped_at, Some(4), "found on the fourth move, about 0.9 blocks short");
    assert_eq!(on.pos.y, FLOOR as f64 + 1.0, "on top of the ledge");
    assert!(on.pos.x > 2.0);
}

/// Two blocks are higher than the 1.2-block jump; a slab is a step (no
/// more than half a block); a ceiling, sneaking or walking backwards stop it.
#[test]
fn auto_jump_skips_tall_walls_steps_ceilings_sneaking_and_backing_up() {
    let auto = |world: &Grid| {
        let mut p = standing(world);
        p.auto_jump = true;
        p
    };
    let mut wall = ground();
    wall.set(IVec3::new(2, FLOOR, 0), Block::STONE);
    wall.set(IVec3::new(2, FLOOR + 1, 0), Block::STONE);
    assert_eq!(highest(&mut auto(&wall), &wall, forward(), 30), FLOOR as f64, "a two-block wall");

    let mut slab = ground();
    slab.set(IVec3::new(2, FLOOR, 0), Block::STONE_SLAB);
    let mut p = auto(&slab);
    assert_eq!(highest(&mut p, &slab, forward(), 30), FLOOR as f64 + 0.5, "stepped, not jumped");

    let mut low = ground();
    low.set(IVec3::new(2, FLOOR, 0), Block::STONE);
    for x in -1..=3 {
        low.set(IVec3::new(x, FLOOR + 2, 0), Block::STONE);
    }
    assert_eq!(highest(&mut auto(&low), &low, forward(), 30), FLOOR as f64, "no headroom");

    let mut step = ground();
    step.set(IVec3::new(2, FLOOR, 0), Block::STONE);
    let sneak = MoveInput { descend: true, ..forward() };
    assert_eq!(highest(&mut auto(&step), &step, sneak, 60), FLOOR as f64, "sneaking");

    let mut behind = ground();
    behind.set(IVec3::new(-2, FLOOR, 0), Block::STONE);
    let back = MoveInput { forward: -1.0, ..Default::default() };
    assert_eq!(highest(&mut auto(&behind), &behind, back, 30), FLOOR as f64, "walking backwards");
}

/// v1.0 gap Track 2c: lava currents push players at the dimension's rate
/// (`FAST_LAVA`: 0.007 in the Nether against 0.0023 elsewhere), which the
/// world's `BlockSource::fast_lava` reports.
#[test]
fn nether_lava_pushes_players_faster() {
    struct Nether<'a>(&'a Grid, bool);
    impl crate::physics::BlockSource for Nether<'_> {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
        fn fast_lava(&self) -> bool {
            self.1
        }
    }
    let mut world = ground();
    for (x, b) in [(-4, Block::LAVA), (-3, Block(38)), (-2, Block(39)), (-1, Block(40))] {
        for z in -3..=3 {
            world.set(IVec3::new(x, FLOOR, z), b);
        }
    }
    let drift = |fast: bool| {
        let mut p = standing(&world);
        p.pos = DVec3::new(-2.5, FLOOR as f64, 0.5);
        let w = Nether(&world, fast);
        for _ in 0..3 {
            p.tick(MoveInput::default(), &w);
        }
        p.pos.x + 2.5
    };
    let (slow, fast) = (drift(false), drift(true));
    assert!(slow > 0.0 && fast > slow * 1.5, "{slow} {fast}");
}

/// v1.0 round 2 R1: the Sprint Window option (`sprintWindow`) sets the
/// double-tap window; 0 turns the double tap off.
#[test]
fn the_sprint_window_option_sets_the_double_tap_window() {
    let world = ground();
    // A second press `gap` ticks after the first sprints when `gap` is less
    // than the window (`sprintTriggerTime` counts down before it is read).
    let tap = |window: u8, gap: usize| {
        let mut p = standing(&world);
        p.sprint_window = window;
        run(&mut p, &world, forward(), 1);
        run(&mut p, &world, MoveInput::default(), gap - 1);
        run(&mut p, &world, forward(), 1);
        p.sprinting
    };
    assert!(tap(7, 6) && !tap(7, 7), "Java's default: 7 ticks");
    assert!(tap(10, 9) && !tap(10, 10));
    assert!(!tap(0, 2), "OFF: no double-tap sprint");
}

/// v1.0 round 2 R1: `LocalPlayer.aiStep`'s creative flight toggle: a
/// second fresh jump press within 7 ticks (`jumpTriggerTime`, counted down
/// in `Player.aiStep`) toggles flight; taking off jumps from the ground.
#[test]
fn a_double_jump_inside_seven_ticks_toggles_creative_flight() {
    let world = ground();
    let jump = MoveInput { jump: true, ..Default::default() };
    // Press, wait `gap - 1` ticks, press again.
    let double = |gap: usize, can_fly: bool| {
        let mut p = standing(&world);
        p.can_fly = can_fly;
        run(&mut p, &world, jump, 1);
        run(&mut p, &world, MoveInput::default(), gap - 1);
        run(&mut p, &world, jump, 1);
        p
    };
    // The first press jumped; wait for the landing before pressing again.
    let p = double(6, true);
    assert!(p.flying, "a second press 6 ticks later toggles flight");
    assert!(!p.on_ground);
    assert!(!double(7, true).flying, "7 ticks later the window has closed");
    assert!(!double(3, false).flying, "survival players can't fly");

    // Flying, two presses land it back in walking mode (in the air).
    let mut p = standing(&world);
    p.can_fly = true;
    p.flying = true;
    p.pos.y += 3.0;
    run(&mut p, &world, jump, 1);
    run(&mut p, &world, MoveInput::default(), 1);
    assert!(p.flying);
    run(&mut p, &world, jump, 1);
    assert!(!p.flying, "the second press stops flying");
    // A held key is one press, never a double tap.
    let mut p = standing(&world);
    p.can_fly = true;
    run(&mut p, &world, jump, 12);
    assert!(!p.flying);

    // A spectator always flies (`gameMode.isSpectator()`).
    let mut p = standing(&world);
    p.can_fly = true;
    p.noclip = true;
    run(&mut p, &world, MoveInput::default(), 1);
    assert!(p.flying);
}

/// v1.0 round 2 R1: a sleeper takes `Pose.SLEEPING` (0.2 box, eyes 0.2),
/// settles the 0.125 `setPosToBed` adds, and can't walk or jump
/// (`Player.isImmobile`); waking stands them up.
#[test]
fn a_sleeper_lies_still_in_the_sleeping_pose() {
    let world = ground();
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 0.125, 0.5));
    p.sleeping = true;
    let held = MoveInput { forward: 1.0, jump: true, sprint: true, ..Default::default() };
    run(&mut p, &world, held, 10);
    assert_eq!(p.pose, PlayerPose::Sleeping);
    assert_eq!(p.pos, DVec3::new(0.5, FLOOR as f64, 0.5), "settled, not walked or jumped");
    assert_eq!(p.eye().y - p.pos.y, 0.2_f32 as f64);
    assert!(!p.sprinting && !p.crouching);
    p.sleeping = false;
    run(&mut p, &world, MoveInput::default(), 1);
    assert_eq!(p.pose, PlayerPose::Standing);
}

/// v1.0 round 2 R1: Riptide's spin takes `Pose.SPIN_ATTACK` (0.6 box), so a
/// spinning player passes a one-block gap standing upright can't.
#[test]
fn the_riptide_spin_takes_the_spin_attack_pose() {
    let world = ground();
    let mut p = standing(&world);
    p.spin_attack = true;
    run(&mut p, &world, MoveInput::default(), 1);
    assert_eq!(p.pose, PlayerPose::SpinAttack);
    assert_eq!(p.collision_shape().height, 0.6_f32 as f64);
    assert!(!p.pose.crawling(p.in_water), "not crawling: full walking speed");
    p.spin_attack = false;
    run(&mut p, &world, MoveInput::default(), 1);
    assert_eq!(p.pose, PlayerPose::Standing);
}

/// v1.0 round 2 R1: entities with collision boxes (`getEntityCollisions`:
/// boats, shulkers, happy ghasts) stop a walk, carry a player standing on
/// them, step up like blocks, and keep a crouching player from standing up.
#[test]
fn entity_collision_boxes_stop_carry_and_cover_the_player() {
    let world = ground();
    // A shulker's box ahead (a block: more than a step).
    let shulker = (DVec3::new(2.0, FLOOR as f64, 0.0), DVec3::new(3.0, FLOOR as f64 + 1.0, 1.0));
    let mut p = standing(&world);
    p.solid_entities = vec![shulker];
    run(&mut p, &world, forward(), 30);
    near(p.pos.x, 2.0 - PlayerPose::HALF_WIDTH, 1e-9, "stopped flush against the box");
    assert_eq!(p.pos.y, FLOOR as f64);
    // Auto-Jump sees it (`getCollisions` includes entities) and climbs on.
    let long = (shulker.0, DVec3::new(20.0, shulker.1.y, shulker.1.z));
    let mut p = standing(&world);
    p.solid_entities = vec![long];
    p.auto_jump = true;
    run(&mut p, &world, forward(), 30);
    assert!(p.on_ground && p.pos.y == long.1.y, "on top: {}", p.pos);
    // A boat (0.5625 high) is under the 0.6 step: walked onto.
    let boat = (DVec3::new(2.0, FLOOR as f64, -0.6875), DVec3::new(3.375, FLOOR as f64 + 0.5625, 0.6875));
    let mut p = standing(&world);
    p.solid_entities = vec![boat];
    assert_eq!(highest(&mut p, &world, forward(), 12), FLOOR as f64 + 0.5625);
    // A shulker's box overhead keeps a sneaking player crouched.
    let roof = (DVec3::new(-0.5, FLOOR as f64 + 1.6, -0.5), DVec3::new(1.5, FLOOR as f64 + 2.6, 1.5));
    let mut p = standing(&world);
    p.solid_entities = vec![roof];
    run(&mut p, &world, MoveInput { descend: true, ..Default::default() }, 2);
    assert_eq!(p.pose, PlayerPose::Crouching);
    run(&mut p, &world, MoveInput::default(), 2);
    assert_eq!(p.pose, PlayerPose::Crouching, "standing doesn't fit under the box");
}

/// v1.0 round 2 R1: the world border's outside is solid to a player close
/// to it (`WorldBorder.isInsideCloseToBorder`, `getCollisionShape`).
#[test]
fn the_world_border_stops_a_player() {
    let edge = crate::world::portal::BORDER.max_x;
    let world = ground();
    let mut p = Player::new(DVec3::new(edge - 3.5, FLOOR as f64, 0.5));
    run(&mut p, &world, MoveInput::default(), 3);
    run(&mut p, &world, forward(), 60);
    near(p.pos.x, edge - PlayerPose::HALF_WIDTH, 1e-6, "flush with the border");
    // Far from it, nothing changes.
    let mut far = standing(&world);
    run(&mut far, &world, forward(), 10);
    assert!(far.pos.x > 1.5, "{}", far.pos);
}

/// v1.1 Track 2 (PLY-02a): `checkInsideBlocks` walks the tick's movement,
/// so a player falling through a cobweb in one tick is caught by it (the
/// stuck multiplier, the fall reset), though the box after the move is
/// already below the web. The box after the move alone missed it.
#[test]
fn a_fast_fall_through_a_cobweb_is_caught_on_the_way() {
    let mut world = ground();
    let web = IVec3::new(0, FLOOR + 10, 0);
    world.set(web, Block::COBWEB);
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 12.0, 0.5));
    p.vel.y = -3.9 * 20.0;
    p.motion.fall_distance = 5.0;
    p.tick(MoveInput::default(), &world);
    let (_, top) = p.collision_shape().aabb(p.pos);
    assert!(top.y < web.y as f64, "the box ends below the web: {}", top.y);
    assert!(p.in_web, "the web on the way caught it");
    assert_eq!(p.motion.stuck, DVec3::new(0.25, 0.05_f32 as f64, 0.25));
    assert_eq!(p.motion.fall_distance, 0.0, "makeStuckInBlock resets the fall");
    // The same fall beside the web is not caught.
    let mut q = Player::new(DVec3::new(2.5, FLOOR as f64 + 12.0, 0.5));
    q.vel.y = -3.9 * 20.0;
    q.tick(MoveInput::default(), &world);
    assert!(!q.in_web);
}

/// v1.1 Track 2 (PLY-02a): while riding, `LocalPlayer.aiStep` still
/// counts `jumpTriggerTime`, and a second fresh press inside 7 ticks
/// toggles creative flight from a vehicle the player controls that can
/// jump (`jumpableVehicle()`), never from another vehicle; a held key is
/// one press.
#[test]
fn a_double_jump_while_riding_a_jumpable_vehicle_toggles_flight() {
    let jump = MoveInput { jump: true, ..Default::default() };
    let rider = |jumpable: bool, gap: usize| {
        let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 1.0, 0.5));
        p.can_fly = true;
        p.vehicle = Some(7);
        p.ride_tick(jump, jumpable);
        for _ in 1..gap {
            p.ride_tick(MoveInput::default(), jumpable);
        }
        p.ride_tick(jump, jumpable);
        p
    };
    assert!(rider(true, 6).flying, "a saddled horse: the second press toggles");
    assert!(!rider(true, 7).flying, "after 7 ticks the window has closed");
    assert!(!rider(false, 3).flying, "a boat or minecart: no toggle");
    let mut p = rider(true, 3);
    assert!(p.flying);
    p.ride_tick(MoveInput::default(), true);
    p.ride_tick(jump, true);
    p.ride_tick(MoveInput::default(), true);
    p.ride_tick(jump, true);
    assert!(!p.flying, "two more presses toggle it back");
    let mut held = Player::new(DVec3::ZERO);
    held.can_fly = true;
    held.vehicle = Some(7);
    for _ in 0..12 {
        held.ride_tick(jump, true);
    }
    assert!(!held.flying, "a held key never toggles");
}

/// v1.1 Track 2 (PLY-02a): fire met on the way counts as fire contact
/// (`BaseFireBlock.entityInside` through the swept `checkInsideBlocks`),
/// though the box after the move is past it.
#[test]
fn fire_met_on_the_way_is_recorded() {
    let mut world = ground();
    world.set(IVec3::new(0, FLOOR + 8, 0), Block::FIRE);
    let mut p = Player::new(DVec3::new(0.5, FLOOR as f64 + 9.5, 0.5));
    p.vel.y = -3.9 * 20.0;
    p.tick(MoveInput::default(), &world);
    assert!(p.pos.y + 1.8 < FLOOR as f64 + 8.0, "{}", p.pos.y);
    assert!(p.swept_blocks.contains(&Block::FIRE));
    p.ride_tick(MoveInput::default(), false);
    assert!(p.swept_blocks.is_empty(), "a rider meets nothing of its own");
}

#[test]
fn a_fast_move_touches_only_lava_it_crosses_below_the_surface() {
    let mut world = ground();
    world.set(IVec3::new(0, FLOOR + 8, 0), Block::flowing_lava(7));
    for (height, hit) in [(0.2, false), (0.05, true)] {
        let mut player = Player::new(DVec3::new(-1.0, f64::from(FLOOR + 8) + height, 0.5));
        player.vel.x = 3.0 * 20.0;
        player.tick(MoveInput::default(), &world);
        assert!(player.pos.x > 1.3);
        assert!(!player.lava_before_move());
        assert_eq!(player.in_lava(&world), hit);
        player.tick(MoveInput::default(), &world);
        assert!(!player.in_lava(&world));
    }
    let mut player = Player::new(DVec3::new(0.5, f64::from(FLOOR) + 9.5, 0.5));
    player.vel.y = -3.9 * 20.0;
    player.tick(MoveInput::default(), &world);
    assert!(player.pos.y + 1.8 < f64::from(FLOOR + 8));
    assert!(player.in_lava(&world));
}

/// v1.8 Track 6: `/attribute` changes to `jump_strength` and `gravity`
/// follow `jumpFromGround` and `travelInAir` (the take-off is the attribute
/// as a float; each tick takes the gravity off, then the 0.98 drag).
#[test]
fn jump_strength_and_gravity_attributes_change_the_arc() {
    let world = ground();
    let mut p = standing(&world);
    p.attrs.jump_strength = Some(0.84);
    p.attrs.gravity = Some(0.04);
    p.tick(MoveInput { jump: true, ..Default::default() }, &world);
    let take_off = f64::from(0.84_f32);
    near(p.pos.y - FLOOR as f64, take_off, 1e-9, "tick 1");
    p.tick(MoveInput::default(), &world);
    let second = (take_off - 0.04) * f64::from(0.98_f32);
    near(p.pos.y - FLOOR as f64, take_off + second, 1e-6, "tick 2");
    // A default player's second tick is 0.7532 (see the jump arc above).
    assert!(p.pos.y - FLOOR as f64 > 1.6);
}

/// v1.8 Track 6: `step_height` is `maxUpStep`: with 1.0 a player walks up
/// a full block that stops a default player; with 0 it can't climb a slab.
#[test]
fn step_height_attribute_climbs_a_full_block() {
    let mut world = ground();
    // Long enough that 30 ticks of walking stay on it.
    for z in -2..=2 {
        for x in 2..16 {
            world.set(IVec3::new(x, FLOOR, z), Block::STONE);
        }
    }
    let mut default = standing(&world);
    run(&mut default, &world, forward(), 30);
    assert_eq!(default.pos.y, FLOOR as f64, "0.6 doesn't climb a block");
    let mut stepper = standing(&world);
    stepper.attrs.step_height = Some(1.0);
    run(&mut stepper, &world, forward(), 30);
    assert_eq!(stepper.pos.y, FLOOR as f64 + 1.0, "1.0 steps onto the block");
    assert!(stepper.pos.x > 2.0);
}

/// v1.8 Track 6: `scale` multiplies the box and the eyes
/// (`EntityDimensions.scale`), as floats; a sleeper keeps Java's fixed box.
#[test]
fn scale_attribute_resizes_the_box_and_eyes() {
    let mut p = Player::new(DVec3::ZERO);
    let (eye, height) = (p.eye_height(), p.collision_shape().height);
    p.attrs.scale = Some(2.0);
    assert_eq!(p.eye_height(), f64::from(eye as f32 * 2.0));
    assert_eq!(p.collision_shape().height, f64::from(height as f32 * 2.0));
    assert_eq!(p.shape_in(PlayerPose::Sleeping), PlayerPose::Sleeping.shape());
}
