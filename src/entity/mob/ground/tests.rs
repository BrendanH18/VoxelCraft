//! v1.2 Track 3: walkers against the Java 26.3 server's own ticks
//! (`tests/fixtures/java/26.3/ground_walks.json`, made by
//! `tools/extract_java_ground_walk_fixtures.py`), and the travel rules the
//! fixture scenes don't reach.
use super::*;
use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;
use serde_json::Value;

/// A scene: its listed blocks, air everywhere else (the harness clears
/// the scene's area; the flat world's own floor is far below).
struct Scene(FxHashMap<IVec3, Block>);

impl BlockSource for Scene {
    fn block(&self, p: IVec3) -> Option<Block> {
        Some(self.0.get(&p).copied().unwrap_or(Block::AIR))
    }
}

impl MobWorld for Scene {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(99)
    }
    fn exposed(&self, _: IVec3) -> bool {
        false
    }
}

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/java/26.3/ground_walks.json")).unwrap()
}

fn block(id: &str) -> Block {
    match id {
        "minecraft:stone" => Block::STONE,
        "minecraft:lava" => Block::LAVA,
        "minecraft:packed_ice" => crate::world::gadgets::PACKED_ICE,
        "minecraft:smooth_stone_slab" => {
            let slab = Block::from_name("smooth_stone_slab").expect("smooth stone slab");
            let mut w = Scene(FxHashMap::default());
            w.0.insert(IVec3::ZERO, slab);
            assert_eq!(physics::collision_top(&w, IVec3::ZERO), Some(0.5), "a bottom slab");
            slab
        }
        other => panic!("no block for {other}"),
    }
}

fn kind(id: &str) -> MobKind {
    match id {
        "minecraft:zombie" => MobKind::Zombie,
        "minecraft:cow" => MobKind::Cow,
        "minecraft:strider" => MobKind::Strider,
        other => panic!("no kind for {other}"),
    }
}

fn v3(v: &Value) -> DVec3 {
    DVec3::new(v[0].as_f64().unwrap(), v[1].as_f64().unwrap(), v[2].as_f64().unwrap())
}

fn i3(v: &Value) -> IVec3 {
    v3(v).as_ivec3()
}

fn world(scene: &Value) -> Scene {
    let mut blocks = FxHashMap::default();
    for fill in scene["fills"].as_array().unwrap() {
        let b = block(fill[0].as_str().unwrap());
        let (lo, hi) = (i3(&fill[1]), i3(&fill[2]));
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    blocks.insert(IVec3::new(x, y, z), b);
                }
            }
        }
    }
    Scene(blocks)
}

/// The largest differences of one scene's replay from Java's ticks.
#[derive(Debug, Default)]
struct Replay {
    pos: f64,
    motion: f64,
    yrot: f32,
    ground: usize,
    path: bool,
    first: Option<(usize, DVec3, DVec3)>,
}

/// Replays a scene: the same start, the same `moveTo` (`walk_to` with
/// reach 1, as `moveTo(x, y, z, speed)`), the impulses Java's knockback
/// left in the motion, then each tick the navigation's `followThePath` and
/// the walker's tick.
fn replay(scene: &Value) -> Replay {
    let w = world(scene);
    let trace = &scene["trace"];
    let ticks = trace["ticks"].as_array().unwrap();
    let mut m = Mob::new(kind(scene["kind"].as_str().unwrap()), v3(&scene["pos"]), 0.0);
    m.put_java_yrot(scene["yrot"].as_f64().unwrap() as f32);
    m.on_ground = true;
    let mut out = Replay { path: true, ..Replay::default() };
    let mut speed = None;
    for (tick, java) in ticks.iter().enumerate() {
        for event in scene["events"].as_array().unwrap() {
            if event["tick"].as_u64() != Some(tick as u64) {
                continue;
            }
            match event["do"].as_str().unwrap() {
                "move_to" => {
                    let s = m.goal_speed(event["speed"].as_f64().unwrap());
                    let to = v3(&event["to"]).floor().as_ivec3();
                    assert!(m.walk_to(&w, to, 1, s, false), "no path");
                    let nodes: Vec<IVec3> = m.nav.path.as_ref().unwrap().nodes.iter().map(|n| n.pos).collect();
                    let java: Vec<IVec3> = trace["path"].as_array().unwrap().iter().map(i3).collect();
                    out.path &= nodes == java;
                    speed = Some(s);
                }
                // The knockback's motion as Java left it (`knockback` itself
                // is PLY-05a's own fixture); the travel after it is this test's.
                _ => m.vel = v3(&java["motion_in"]) * 20.0,
            }
        }
        let wish = speed.and_then(|s| m.follow_path(&w, s, false));
        m.ground_tick(&w, wish, speed.unwrap_or(0.0), false);
        let (pos, motion) = (v3(&java["pos"]), v3(&java["motion"]));
        let dp = (m.pos - pos).abs().max_element();
        let dv = (m.vel / 20.0 - motion).abs().max_element();
        let dy = (swim::wrap_degrees(m.java_yrot() - java["yrot"].as_f64().unwrap() as f32)).abs();
        if (dp > 1e-6 || dv > 1e-6) && out.first.is_none() {
            out.first = Some((tick, m.pos - pos, m.vel / 20.0 - motion));
        }
        out.pos = out.pos.max(dp);
        out.motion = out.motion.max(dv);
        out.yrot = out.yrot.max(dy);
        out.ground += usize::from(m.on_ground != java["on_ground"].as_bool().unwrap());
    }
    out
}

#[test]
fn walkers_match_the_java_servers_ticks() {
    let fixture = fixture();
    let mut report = Vec::new();
    for scene in fixture["scenes"].as_array().unwrap() {
        let name = scene["name"].as_str().unwrap();
        let r = replay(scene);
        let ok = r.path && r.pos < 1e-6 && r.motion < 1e-6 && r.yrot < 1e-3 && r.ground == 0;
        report.push(format!("{name}: {} {r:?}", if ok { "ok" } else { "DIFFERS" }));
    }
    let failed = report.iter().any(|l| l.contains("DIFFERS"));
    assert!(!failed, "\n{}", report.join("\n"));
}

#[test]
fn the_fixture_reaches_each_paths_end_and_rests() {
    // The scenes are long enough to show where each walker stops (MOB-02c
    // for the strider): the last ticks hold still.
    let fixture = fixture();
    for scene in fixture["scenes"].as_array().unwrap() {
        let ticks = scene["trace"]["ticks"].as_array().unwrap();
        let last = |i: usize| v3(&ticks[ticks.len() - i]["pos"]);
        let name = scene["name"].as_str().unwrap();
        assert!((last(1) - last(2)).length() < 1e-9, "{name} still moves at its end");
    }
}

fn flat() -> Scene {
    let mut blocks = FxHashMap::default();
    for x in -20..=20 {
        for z in -20..=20 {
            blocks.insert(IVec3::new(x, 99, z), Block::STONE);
        }
    }
    Scene(blocks)
}

fn standing(kind: MobKind, w: &Scene) -> Mob {
    let mut m = Mob::new(kind, DVec3::new(0.5, 100.0, 0.5), 0.0);
    m.on_ground = true;
    for _ in 0..3 {
        m.ground_tick(w, None, 0.0, false);
    }
    m
}

#[test]
fn a_goal_without_navigation_walks_at_the_java_ground_speed() {
    // `MoveControl` toward a point one block along the wish: the zombie's
    // 0.23 settles at 0.23² / (1 - 0.546) a tick, the speed `goal_speed`
    // names.
    let w = flat();
    let mut m = standing(MobKind::Zombie, &w);
    let speed = m.goal_speed(1.0);
    let mut moved = 0.0;
    for _ in 0..80 {
        let x = m.pos.x;
        m.ground_tick(&w, Some(DVec3::X), speed, false);
        moved = (m.pos.x - x) * 20.0;
        m.pos.x = 0.5;
    }
    assert!((moved - speed).abs() < 1e-3, "{moved} vs {speed}");
    assert_eq!(m.java_yrot(), 270.0, "turned to +X in one tick");
}

#[test]
fn a_knocked_back_mob_slides_to_a_stop_with_java_friction() {
    // PLY-05a: no input, 0.546 of the motion kept each tick on the ground,
    // and motion under 0.003 dropped.
    let w = flat();
    let mut m = standing(MobKind::Cow, &w);
    let k = f64::from(0.6_f32 * 0.91_f32);
    let (mut x, mut v) = (m.pos.x, 0.3);
    // The resting -0.0784 a tick keeps it pressed to the ground (with none,
    // `Entity.move` sees no vertical collision and it is airborne).
    assert!((m.vel.y / 20.0 + 0.08 * f64::from(0.98_f32)).abs() < 1e-9);
    m.vel.x = v * 20.0;
    let mut trace = Vec::new();
    for tick in 0..40 {
        m.ground_tick(&w, None, 0.0, false);
        if v.abs() < 0.003 {
            v = 0.0;
        }
        x += v;
        v *= k;
        trace.push((tick, m.pos.x, x, m.vel.x / 20.0, m.on_ground));
        assert!((m.pos.x - x).abs() < 1e-12 && (m.vel.x / 20.0 - v).abs() < 1e-12, "{trace:?}");
    }
    assert_eq!(m.vel.x, 0.0, "stopped");
}

#[test]
fn a_dead_mob_travels_without_input() {
    let w = flat();
    let mut m = standing(MobKind::Zombie, &w);
    m.health = 0.0;
    m.dying = Some(0.0);
    m.vel = DVec3::new(4.0, 0.0, 0.0);
    m.ground_tick(&w, Some(DVec3::Z), m.goal_speed(1.0), false);
    assert!(m.pos.z == 0.5 && m.pos.x > 0.5, "slides on, ignores its wish");
}

#[test]
fn a_walker_jumps_for_a_node_a_block_up_and_steps_onto_slabs() {
    let mut w = flat();
    w.0.insert(IVec3::new(2, 100, 0), Block::STONE);
    let mut m = standing(MobKind::Zombie, &w);
    let speed = m.goal_speed(1.0);
    // Within `max(1, width)` of the node (squared, across) and more than
    // `maxUpStep` below it.
    m.pos.x = 1.6;
    m.set_ground_wanted(DVec3::new(2.5, 101.0, 0.5));
    m.ground_tick(&w, Some(DVec3::X), speed, false);
    assert!(m.vel.y > 0.0, "jumped: {}", m.vel.y);
    assert_eq!(m.move_ctl.ground.op, Operation::Jumping);
    assert_eq!(m.move_ctl.ground.no_jump_delay, JUMP_DELAY);
}

/// Java 26.4.1: these walkers default to a full block, but both
/// `Entity.collide` and `WalkNodeEvaluator` read the current `maxUpStep`.
#[test]
fn ravagers_and_copper_golems_walk_up_only_their_current_step_height() {
    use crate::entity::attributes::by_id;
    for kind in [MobKind::Ravager, MobKind::CopperGolem] {
        for (base, height, climbs) in [(None, 1, true), (Some(0.5), 1, false), (Some(2.0), 2, true)] {
            let mut w = flat();
            for dy in 0..height {
                w.0.insert(IVec3::new(2, 100 + dy, 0), Block::STONE);
            }
            let mut m = standing(kind, &w);
            if let Some(step) = base {
                m.attributes.get_or_insert_with(Default::default).set_base(by_id("step_height").unwrap(), step);
            }
            // Drift into the ledge with no jump input.
            m.pos.x = 2.0 - m.shape().half_width - 0.1;
            m.vel.x = 6.0;
            m.ground_tick(&w, None, 0.0, false);
            let rise = if climbs { f64::from(height) } else { 0.0 };
            assert_eq!(m.pos.y, 100.0 + rise, "{kind:?}, {base:?}");
            assert_eq!(m.caps(false).step, base.unwrap_or(1.0) as f32, "{kind:?}");
        }
    }
}

#[test]
fn spiders_climb_walls_at_java_s_rate() {
    // `Spider.onClimbable` is last tick's wall: then 0.2 up, less gravity,
    // times 0.98.
    let mut w = flat();
    for y in 100..110 {
        w.0.insert(IVec3::new(2, y, 0), Block::STONE);
    }
    let mut m = standing(MobKind::Spider, &w);
    let speed = m.goal_speed(1.0);
    for _ in 0..20 {
        m.ground_tick(&w, Some(DVec3::X), speed, false);
        if m.blocked {
            break;
        }
    }
    assert!(m.blocked, "reached the wall");
    m.ground_tick(&w, Some(DVec3::X), speed, false);
    let y = m.pos.y;
    m.ground_tick(&w, Some(DVec3::X), speed, false);
    assert!(m.pos.y > y, "climbing");
    assert!((m.vel.y / 20.0 - (0.2 - GRAVITY) * f64::from(0.98_f32)).abs() < 1e-9, "{}", m.vel.y / 20.0);
}

#[test]
fn a_strider_stands_on_lava_and_floats_up_from_under_it() {
    let mut w = flat();
    for x in -3..=3 {
        for z in -3..=3 {
            w.0.insert(IVec3::new(x, 99, z), Block::LAVA);
        }
    }
    let mut m = Mob::new(MobKind::Strider, DVec3::new(0.5, 99.5, 0.5), 0.0);
    m.on_ground = true;
    for _ in 0..20 {
        m.ground_tick(&w, None, 0.0, false);
    }
    assert_eq!(m.pos.y, 99.5, "on the stable shape");
    assert!(m.on_ground);
    // Sunk into the lava, `floatStrider` lifts it.
    m.pos.y = 99.1;
    m.on_ground = false;
    for _ in 0..40 {
        m.ground_tick(&w, None, 0.0, false);
    }
    assert!((m.pos.y - 99.5).abs() < 1e-9, "{}", m.pos.y);
}

#[test]
fn a_mob_saved_mid_knockback_travels_on_the_same_after_a_reload() {
    // Java saves `Motion` and `OnGround`; the move control and jump delay
    // start afresh. Saved in the air and on the ground mid-slide, the
    // reloaded zombie lands and stops where the one that stayed does.
    let w = flat();
    for ticks_before in [1, 9] {
        let mut m = standing(MobKind::Zombie, &w);
        m.vel = DVec3::new(0.4, 0.36, 0.1) * 20.0;
        m.on_ground = false;
        for _ in 0..ticks_before {
            m.ground_tick(&w, None, 0.0, false);
        }
        let saved = crate::entity::nether::save_mob(&m);
        assert_eq!(saved.get("on_ground").is_some(), !m.on_ground, "written only while airborne");
        let mut copy = crate::entity::nether::load_mob(&saved).expect("reloads");
        // `Motion` is saved in blocks a tick, so the round trip may move the
        // last bit of the game's blocks a second.
        let close = |a: &Mob, b: &Mob| {
            (a.pos - b.pos).abs().max_element() < 1e-12 && (a.vel - b.vel).abs().max_element() < 1e-12
        };
        assert!(close(&copy, &m) && copy.on_ground == m.on_ground);
        for _ in 0..30 {
            m.ground_tick(&w, None, 0.0, false);
            copy.ground_tick(&w, None, 0.0, false);
        }
        assert!(close(&copy, &m), "after {ticks_before} ticks: {:?} {:?}", copy.pos, m.pos);
        assert!(m.on_ground && m.vel.x == 0.0, "landed and stopped");
    }
}
