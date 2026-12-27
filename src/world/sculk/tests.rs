use super::*;
use crate::world::{
    GENERATION_KEY, REGION_KEY,
    block::Facing,
    chunk::ChunkData,
    overworld_blocks::AMETHYST_BLOCK,
    region::RegionStore,
    storage::{LevelInfo, Storage},
    terrain::Generator,
    vibration::{EventSource, GameEvent},
};
use std::sync::Arc;

const P: IVec3 = IVec3::new(16, 140, 16);

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(263)), Default::default(), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            w.insert_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
    }
    for x in 0..32 {
        for z in 0..32 {
            w.set_block(IVec3::new(x, 139, z), Block::STONE);
        }
    }
    w
}

fn tick(w: &mut World, n: u32) {
    for _ in 0..n {
        w.tick_redstone();
        w.tick_sculk();
    }
}

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::splat(0.5)
}

fn player() -> EventSource {
    EventSource::player(PlayerId(3), false)
}

fn phase(w: &World, p: IVec3) -> Phase {
    cb::any_sensor(w.get_block(p).unwrap()).unwrap().0
}

#[test]
fn a_sensor_hears_a_placed_block_and_powers_by_distance() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    let at = P + IVec3::new(3, 0, 0);
    w.emit_game_event(center(at), GameEvent::BlockPlace, player(), Some(Block::STONE));
    // Chosen on the next tick, arriving after three ticks of travel (floor(3.0)).
    tick(&mut w, 2);
    assert_eq!(phase(&w, P), Phase::Inactive);
    // v1.14 Track 8: with one `VibrationParticleOption` that gets there with
    // it (`VibrationSystem.Ticker.trySelectAndScheduleVibration`).
    use crate::particles::{Detail, Kind, Request};
    let signals: Vec<_> = w
        .particles
        .drain()
        .filter_map(|r| match r {
            Request::Burst(b) if b.kind == Kind::Vibration => Some((b.pos, b.count, b.detail)),
            _ => None,
        })
        .collect();
    assert_eq!(signals, [(center(at), 1, Some(Detail::Target { to: center(P), ticks: 3 }))]);
    tick(&mut w, 1);
    assert_eq!(phase(&w, P), Phase::Active);
    let e = w.sculk_entity(P).unwrap();
    // `15 - floor(15 / 8 * 3)`.
    assert_eq!(e.power, 10);
    assert_eq!(e.last_frequency, 13);
    assert_eq!(w.container_signal(P), Some(13));
    assert_eq!(w.redstone_power(P + IVec3::Z), 10, "weak power to the side");
    tick(&mut w, SENSOR_ACTIVE_TICKS as u32);
    assert_eq!(phase(&w, P), Phase::Cooldown);
    assert_eq!(w.sculk_entity(P).unwrap().power, 0);
    assert_eq!(w.container_signal(P), Some(0));
    tick(&mut w, SENSOR_COOLDOWN_TICKS as u32);
    assert_eq!(phase(&w, P), Phase::Inactive);
}

#[test]
fn wool_occludes_and_dampens_and_sneaking_steps_are_silent() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    // A wool wall between the sensor and the event.
    for y in -3..=3 {
        for z in -3..=3 {
            w.set_block(P + IVec3::new(2, y, z), Block::WOOL);
        }
    }
    w.emit_game_event(center(P + IVec3::new(4, 0, 0)), GameEvent::BlockPlace, player(), Some(Block::STONE));
    tick(&mut w, 10);
    assert_eq!(phase(&w, P), Phase::Inactive, "occluded by wool");
    // Breaking wool itself is dampened.
    w.emit_game_event(center(P + IVec3::new(0, 0, 3)), GameEvent::BlockDestroy, player(), Some(Block::WOOL));
    tick(&mut w, 10);
    assert_eq!(phase(&w, P), Phase::Inactive, "dampened by wool");
    let sneaking = EventSource::player(PlayerId(3), true);
    w.emit_game_event(center(P + IVec3::new(0, 0, 3)), GameEvent::Step, sneaking, Some(Block::STONE));
    tick(&mut w, 10);
    assert_eq!(phase(&w, P), Phase::Inactive, "sneaking steps make no vibration");
    w.emit_game_event(center(P + IVec3::new(0, 0, 3)), GameEvent::Step, player(), Some(Block::STONE));
    tick(&mut w, 5);
    assert_eq!(phase(&w, P), Phase::Active);
    assert_eq!(w.sculk_entity(P).unwrap().last_frequency, 1);
}

#[test]
fn beyond_the_radius_and_its_own_block_events_are_ignored() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    w.emit_game_event(center(P + IVec3::new(9, 0, 0)), GameEvent::Explode, player(), None);
    w.emit_game_event(center(P), GameEvent::BlockPlace, player(), Some(cb::SCULK_SENSOR));
    tick(&mut w, 15);
    assert_eq!(phase(&w, P), Phase::Inactive);
}

#[test]
fn the_nearest_candidate_of_a_tick_wins() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    w.emit_game_event(center(P + IVec3::new(6, 0, 0)), GameEvent::Explode, player(), None);
    w.emit_game_event(center(P + IVec3::new(2, 0, 0)), GameEvent::Step, player(), Some(Block::STONE));
    tick(&mut w, 4);
    assert_eq!(phase(&w, P), Phase::Active);
    assert_eq!(w.sculk_entity(P).unwrap().last_frequency, 1);
}

#[test]
fn calibrated_sensors_filter_by_their_input_and_hear_further() {
    let mut w = world();
    let s = cb::calibrated_sensor(Facing::North, Phase::Inactive, false);
    w.set_block(P, s);
    // The input is the side opposite the facing: south of a north-facing sensor.
    w.set_block(P + IVec3::Z, crate::world::redstone_blocks::REDSTONE_BLOCK);
    assert_eq!(w.calibrated_input(P, s), 15);
    w.emit_game_event(center(P + IVec3::new(12, 0, 0)), GameEvent::BlockPlace, player(), Some(Block::STONE));
    tick(&mut w, 20);
    assert_eq!(phase(&w, P), Phase::Inactive, "frequency 13 filtered out by input 15");
    w.emit_game_event(center(P + IVec3::new(12, 0, 0)), GameEvent::Explode, player(), None);
    tick(&mut w, 14);
    assert_eq!(phase(&w, P), Phase::Active, "frequency 15 passes, 12 blocks out");
    let power = w.sculk_entity(P).unwrap().power;
    assert_eq!(power, redstone_strength(12.0, 16));
    assert_eq!(w.redstone_power(P + IVec3::X), power);
    // Calibrated sensors stay active 10 ticks.
    tick(&mut w, CALIBRATED_ACTIVE_TICKS as u32);
    assert_eq!(phase(&w, P), Phase::Cooldown);
}

#[test]
fn amethyst_resonates_the_frequency_to_a_second_sensor() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    w.set_block(P + IVec3::X, AMETHYST_BLOCK);
    let far = P + IVec3::new(8, 0, 0);
    w.set_block(far, cb::SCULK_SENSOR);
    w.emit_game_event(center(P - IVec3::new(2, 0, 0)), GameEvent::EntityDamage, player(), None);
    tick(&mut w, 4);
    assert_eq!(phase(&w, P), Phase::Active);
    assert!(w.take_sculk_sounds().iter().any(|(_, s)| matches!(s, SculkSound::Resonate(_))));
    tick(&mut w, 10);
    assert_eq!(phase(&w, far), Phase::Active);
    assert_eq!(w.sculk_entity(far).unwrap().last_frequency, 7, "resonate_7 carries entity_damage's frequency");
}

#[test]
fn a_shrieker_that_cannot_summon_shrieks_for_a_player_and_answers_nothing() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    let shrieker = P + IVec3::new(3, 0, 0);
    w.set_block(shrieker, cb::sculk_shrieker(false, false, false));
    w.emit_game_event(center(P + IVec3::new(0, 0, 2)), GameEvent::BlockPlace, player(), Some(Block::STONE));
    tick(&mut w, 3);
    assert_eq!(phase(&w, P), Phase::Active);
    // The tendril clicks reach the shrieker three blocks away.
    tick(&mut w, 5);
    assert_eq!(cb::shrieker_of(w.get_block(shrieker).unwrap()), Some((true, false, false)));
    tick(&mut w, SHRIEKING_TICKS as u32);
    assert_eq!(cb::shrieker_of(w.get_block(shrieker).unwrap()), Some((false, false, false)));
    assert!(w.take_shrieker_responses().is_empty());
}

#[test]
fn summoning_shriekers_raise_warning_levels_with_cooldowns_and_answer_at_four() {
    let mut w = world();
    let s = P + IVec3::new(0, 0, 0);
    w.set_block(s, cb::sculk_shrieker(false, true, false));
    let mut tracker = WardenSpawnTracker::default();
    let mut other = WardenSpawnTracker { warning_level: 2, ..Default::default() };
    let shriek = |w: &mut World, t: &mut WardenSpawnTracker, o: &mut WardenSpawnTracker| {
        w.sculk_step_on(s, center(s) + DVec3::Y * 0.5, player(), false);
        let mut players = [
            ShriekPlayer {
                id: PlayerId(3),
                pos: center(s),
                alive: true,
                spectator: false,
                untargetable: false,
                tracker: t,
            },
            ShriekPlayer {
                id: PlayerId(4),
                pos: center(s) + DVec3::X * 5.0,
                alive: true,
                spectator: false,
                untargetable: false,
                tracker: o,
            },
        ];
        w.resolve_shrieks(&mut players, |_| false);
    };
    shriek(&mut w, &mut tracker, &mut other);
    // The highest level among nearby players rises and both take it.
    assert_eq!((tracker.warning_level, other.warning_level), (3, 3));
    assert!(cb::shrieker_of(w.get_block(s).unwrap()).unwrap().0, "shrieking");
    tick(&mut w, SHRIEKING_TICKS as u32);
    assert_eq!(w.take_shrieker_responses(), vec![ShriekerResponse { pos: s, warning: 3 }]);
    // On cooldown: no warning, no shriek.
    shriek(&mut w, &mut tracker, &mut other);
    assert!(!cb::shrieker_of(w.get_block(s).unwrap()).unwrap().0);
    for _ in 0..200 {
        tracker.tick();
        other.tick();
    }
    shriek(&mut w, &mut tracker, &mut other);
    assert_eq!(tracker.warning_level, 4);
    tick(&mut w, SHRIEKING_TICKS as u32);
    assert_eq!(w.take_shrieker_responses(), vec![ShriekerResponse { pos: s, warning: 4 }]);
    // A warden nearby stops warnings.
    for _ in 0..200 {
        tracker.tick();
    }
    let before = tracker;
    w.sculk_step_on(s, center(s), player(), false);
    let mut players = [ShriekPlayer {
        id: PlayerId(3),
        pos: center(s),
        alive: true,
        spectator: false,
        untargetable: false,
        tracker: &mut tracker,
    }];
    w.resolve_shrieks(&mut players, |_| true);
    assert_eq!(tracker, before);
    // Peaceful or the gamerule off: summoning shriekers shriek without warnings.
    w.rules.spawn_wardens = false;
    tick(&mut w, 5);
    w.sculk_step_on(s, center(s), player(), false);
    assert!(cb::shrieker_of(w.get_block(s).unwrap()).unwrap().0);
}

#[test]
fn warning_levels_decay_every_twelve_thousand_ticks() {
    let mut t = WardenSpawnTracker { warning_level: 3, ..Default::default() };
    for _ in 0..12000 {
        t.tick();
    }
    assert_eq!(t.warning_level, 3);
    t.tick();
    assert_eq!(t.warning_level, 2);
    let back = WardenSpawnTracker::load(&t.save());
    assert_eq!(back, t);
}

#[test]
fn a_catalyst_takes_a_deaths_experience_blooms_and_spreads_sculk() {
    let mut w = world();
    let catalyst = IVec3::new(16, 139, 16);
    w.set_block(catalyst, cb::SCULK_CATALYST);
    assert!(w.sculk_catalyst_near(center(catalyst) + DVec3::X * 6.0));
    assert!(!w.sculk_catalyst_near(center(catalyst) + DVec3::X * 12.0));
    let death = DVec3::new(22.5, 140.0, 16.5);
    assert!(w.sculk_catalyst_death(death, 30));
    assert_eq!(w.get_block(catalyst), Some(cb::sculk_catalyst(true)));
    assert!(w.take_sculk_sounds().iter().any(|(_, s)| *s == SculkSound::Bloom));
    assert_eq!(w.sculk_entity(catalyst).unwrap().cursors.iter().map(|c| c.charge).sum::<i32>(), 30);
    tick(&mut w, BLOOM_TICKS as u32);
    assert_eq!(w.get_block(catalyst), Some(cb::sculk_catalyst(false)));
    let count = |w: &World| {
        let mut n = 0;
        for x in 0..32 {
            for z in 0..32 {
                n += (w.get_block(IVec3::new(x, 139, z)) == Some(cb::SCULK)) as u32;
            }
        }
        n
    };
    tick(&mut w, 400);
    assert!(count(&w) > 0, "charge turned stone into sculk");
    // Far deaths go unheard.
    assert!(!w.sculk_catalyst_death(DVec3::new(30.5, 140.0, 30.5), 5));
}

#[test]
fn listener_state_saves_and_reloads() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    let shrieker = P + IVec3::new(4, 0, 0);
    w.set_block(shrieker, cb::sculk_shrieker(false, true, false));
    w.emit_game_event(center(P + IVec3::new(0, 0, 5)), GameEvent::Eat, player(), None);
    tick(&mut w, 2);
    w.sculk_entity_mut(shrieker).warning = 2;
    let catalyst = P + IVec3::new(-5, -1, 0);
    w.set_block(catalyst, cb::SCULK_CATALYST);
    w.sculk_catalyst_death(center(catalyst) + DVec3::Y, 12);
    let text = w.sculk_to_string();
    let mut other = world();
    other.load_sculk(&text);
    let saved = w.sculk_entity(P).unwrap().vibration.clone();
    assert!(saved.current.is_some(), "a vibration in flight");
    assert_eq!(other.sculk.entities[&P.to_array()].vibration, saved);
    assert_eq!(other.sculk.entities[&shrieker.to_array()].warning, 2);
    assert_eq!(other.sculk.entities[&catalyst.to_array()].cursors.len(), 1);
    assert_eq!(SculkEntity::load(&w.sculk_entity(P).unwrap().save()).vibration, saved);
}

fn regions(disk: &Storage) -> RegionStore {
    let (store, damage) = RegionStore::open_for(disk, true).unwrap();
    assert!(damage.is_empty());
    store
}

fn restart(mut w: World, disk: &Storage) -> World {
    w.save_records(Vec::new());
    w.flush_regions().unwrap();
    let props = [
        (REGION_KEY.into(), w.region_chunks_to_string()),
        (GENERATION_KEY.into(), w.save_generation().to_string()),
        ("redstone".into(), w.redstone_to_string()),
        ("sculk".into(), w.sculk_to_string()),
    ]
    .into();
    disk.save_level(&LevelInfo { seed: w.generator.seed, player: None, props }).unwrap();
    drop(w);

    let level = disk.load_level().unwrap();
    let props = level.props;
    let mut w = World::new_headless(Arc::new(Generator::new(level.seed)), Default::default(), 2);
    let owned = World::parse_region_chunks(&props[REGION_KEY]);
    w.attach_regions(regions(disk), Some(owned), props[GENERATION_KEY].parse().unwrap(), true);
    w.load_redstone(&props["redstone"]);
    w.load_sculk(&props["sculk"]);
    // SavedTick.unpack counts the remaining delay from the chunk's return.
    tick(&mut w, 100);
    assert!(w.load_chunk_now(chunk_of(P)));
    w
}

#[test]
fn sculk_ticks_resume_after_saving_loaded_and_unloaded_listeners() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let dir = std::env::temp_dir().join(format!("voxelcraft-sculk-ticks-{}-{nonce}", std::process::id()));
    let disk = Storage::new(&dir);
    let mut w = world();
    w.attach_regions(regions(&disk), Some(Default::default()), 0, true);
    let calibrated = P + IVec3::X * 4;
    let shrieker = P + IVec3::Z * 12;
    let catalyst = P - IVec3::Z * 12;
    w.set_block(P, cb::SCULK_SENSOR);
    w.set_block(calibrated, cb::calibrated_sensor(Facing::West, Phase::Inactive, true));
    w.set_block(shrieker, cb::sculk_shrieker(false, true, true));
    w.set_block(catalyst, cb::SCULK_CATALYST);
    let event = center(P + IVec3::X * 2);
    w.emit_game_event(event, GameEvent::BlockPlace, player(), Some(Block::STONE));
    tick(&mut w, 2);
    w.try_shriek(shrieker, PlayerId(3));
    let mut tracker = WardenSpawnTracker::default();
    let mut players = [ShriekPlayer {
        id: PlayerId(3),
        pos: center(shrieker),
        alive: true,
        spectator: false,
        untargetable: false,
        tracker: &mut tracker,
    }];
    w.resolve_shrieks(&mut players, |_| false);
    assert!(w.sculk_catalyst_death(center(catalyst), 0));

    // A strict template can paste these same states without a timer.
    let idle = [P, calibrated, shrieker, catalyst].map(|p| {
        let block = w.get_block(p).unwrap();
        let copy = p + IVec3::X * 8;
        assert!(w.place_template_block(copy, block, true, true));
        (copy, block)
    });

    // All four started together. Save with them loaded, then unload during
    // the bloom and again during the calibrated sensor's cooldown. Only
    // the listener data moves to the region. Timers stay in the level file.
    tick(&mut w, 3);
    w = restart(w, &disk);
    for age in 3..=91 {
        if matches!(age, 5 | 15) {
            w.unload_test_column(glam::IVec2::ZERO);
            assert!(w.get_block(P).is_none());
            assert!(w.sculk_entity(P).is_none());
            tick(&mut w, 100);
            w = restart(w, &disk);
        }
        // Java 26.4.1 SculkSensorBlock.tick and the calibrated sensor's
        // shorter getActiveTicks, counting only ticks with the chunk loaded.
        let expected = |active| {
            if age < active {
                Phase::Active
            } else if age < active + 10 {
                Phase::Cooldown
            } else {
                Phase::Inactive
            }
        };
        assert_eq!(phase(&w, P), expected(30), "sensor at {age}");
        assert_eq!(w.redstone_power(P + IVec3::Z), if age < 30 { 12 } else { 0 });
        assert_eq!(w.container_signal(P), Some(if age < 30 { 13 } else { 0 }));
        assert_eq!(
            w.get_block(calibrated),
            Some(cb::calibrated_sensor(Facing::West, expected(10), true)),
            "calibrated sensor at {age}"
        );
        assert_eq!(w.redstone_power(calibrated + IVec3::Z), if age < 10 { 14 } else { 0 });
        assert_eq!(w.get_block(catalyst), Some(cb::sculk_catalyst(age < 8)), "bloom at {age}");
        assert_eq!(w.get_block(shrieker), Some(cb::sculk_shrieker(age < 90, true, true)), "shriek at {age}");
        let reply = (age == 90).then_some(ShriekerResponse { pos: shrieker, warning: 1 });
        assert_eq!(w.take_shrieker_responses(), reply.as_slice(), "response at {age}");
        tick(&mut w, 1);
    }
    for (copy, block) in idle {
        assert_eq!(w.get_block(copy), Some(block), "a strict paste stays idle");
        assert!(!w.redstone_tick_scheduled(copy));
    }
    // All the listeners can start again. With warnings disabled, the
    // second shriek must not replay the saved response.
    w.emit_game_event(event, GameEvent::Step, player(), None);
    w.rules.spawn_wardens = false;
    w.try_shriek(shrieker, PlayerId(3));
    assert!(w.sculk_catalyst_death(center(catalyst), 0));
    tick(&mut w, 2);
    assert_eq!(phase(&w, P), Phase::Active);
    assert_eq!(phase(&w, calibrated), Phase::Active);
    assert_eq!(w.container_signal(P), Some(1));
    assert_eq!(w.get_block(shrieker), Some(cb::sculk_shrieker(true, true, true)));
    assert_eq!(w.get_block(catalyst), Some(cb::sculk_catalyst(true)));
    tick(&mut w, 88);
    assert_eq!(w.get_block(shrieker), Some(cb::sculk_shrieker(false, true, true)));
    assert_eq!(w.get_block(catalyst), Some(cb::SCULK_CATALYST));
    assert!(w.take_shrieker_responses().is_empty());
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_sculk_ticks_only_accept_the_four_saved_block_families() {
    let mut w = world();
    // The old records use the default block ID even for wet, directed
    // or active variants. Neither state IDs nor other cave blocks qualify.
    for id in [11265, 11268, 11276, 11520] {
        let entry = format!("t,16,140,16,7,0,1,{id}");
        w.load_redstone(&format!("v1,80,1|{entry}"));
        assert_eq!(w.redstone_to_string(), format!("v2,80,1|{entry}"));
    }
    for id in [11264, 11266, 11267, 11269, 11278, 11521, 11544, 11268 + 65536] {
        w.load_redstone(&format!("v2,80,1|t,16,140,16,7,0,1,{id}"));
        assert_eq!(w.redstone_to_string(), "v2,80,1", "invalid family {id}");
    }

    // A newer region record can already hold a different listener at P.
    // A sensor tick must never end a catalyst's bloom.
    w.set_block(P, cb::sculk_catalyst(true));
    w.load_redstone("v2,80,1|t,16,140,16,1,0,1,11268");
    tick(&mut w, 1);
    assert_eq!(w.get_block(P), Some(cb::sculk_catalyst(true)));
}

#[test]
fn walking_players_step_on_sensors_and_shriekers_unless_sneaking() {
    let mut w = world();
    w.set_block(P, cb::SCULK_SENSOR);
    let mut p = crate::player::Player::new(DVec3::new(20.5, 140.0, 16.5));
    p.on_ground = true;
    // Walking four blocks posts steps (every 1/0.6 blocks); sneaking ones are silent.
    p.sneaking = true;
    for _ in 0..16 {
        let before = p.pos;
        p.pos.x += 0.25;
        w.player_moved(PlayerId(3), &p, before, false, false);
    }
    tick(&mut w, 10);
    assert_eq!(phase(&w, P), Phase::Inactive);
    p.sneaking = false;
    for _ in 0..16 {
        let before = p.pos;
        p.pos.x -= 0.25;
        w.player_moved(PlayerId(3), &p, before, false, false);
    }
    tick(&mut w, 10);
    assert_eq!(phase(&w, P), Phase::Active);
    // Standing on a sensor triggers it even while sneaking (`stepOn`).
    tick(&mut w, 45);
    assert_eq!(phase(&w, P), Phase::Inactive);
    p.sneaking = true;
    p.pos = DVec3::new(16.5, 140.5, 16.5);
    w.player_moved(PlayerId(3), &p, p.pos, false, false);
    tick(&mut w, 3);
    assert_eq!(phase(&w, P), Phase::Active);
    // Spectators make no events.
    tick(&mut w, 45);
    let s = P + IVec3::new(0, 0, 4);
    w.set_block(s, cb::sculk_shrieker(false, false, false));
    p.pos = DVec3::new(16.5, 140.5, 20.5);
    w.player_moved(PlayerId(3), &p, p.pos, true, false);
    assert!(!cb::shrieker_of(w.get_block(s).unwrap()).unwrap().0);
    w.player_moved(PlayerId(3), &p, p.pos, false, false);
    assert!(cb::shrieker_of(w.get_block(s).unwrap()).unwrap().0, "a player on a shrieker");
}
