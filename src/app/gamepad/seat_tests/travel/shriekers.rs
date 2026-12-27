//! The warning group and the response belong to the shrieker's level.

use super::*;
use crate::app::server::tests::join_player;
use crate::audio::Sound;
use crate::entity::warden::{Cue, DARKNESS_TICKS};
use crate::world::cave_blocks::{SCULK_SENSOR, sculk_shrieker};
use crate::world::sculk::{SHRIEKING_TICKS, SculkCue};
use voxelcraft::simulation::effects::Effect;

const IDLE: Block = sculk_shrieker(false, true, false);
const SHRIEKING: Block = sculk_shrieker(true, true, false);

#[test]
fn a_shrieker_warns_and_darkens_only_players_in_its_level() {
    // Keep both region stores so we can reopen the players' profiles.
    let mut c = Couch::new("away-shrieker");
    c.allow_commands = true;
    c.agents.cheats = true;
    c.gamerules.set("spawn_mobs", "false").unwrap();
    // The server can already have loaded the spawn column.
    c.world.unload_test_column(IVec2::ZERO);
    c.world.load_test_column(IVec2::ZERO, 63);
    assert!(c.world.ground_loaded(FEET.as_ivec3(), 0));
    c.session.player.pos = FEET;
    let i = c.open_level(Dimension::Nether);
    c.levels[i].world.load_test_column(IVec2::ZERO, 63);
    let _guest = join_player(&mut c, "Alex");
    c.cli("observe");
    for name in [SEAT, CLI, "Alex"] {
        c.send_to_nether(name);
    }
    let cell = FEET.as_ivec3() + IVec3::X;
    assert!(c.world.set_block(cell, IDLE));
    assert!(c.levels[i].world.set_block(cell, IDLE));
    // A nearby player's cooldown blocks the whole group. Here the host
    // at the same coordinates is in the Overworld.
    c.session.set_mode(GameMode::Survival);
    c.session.vitals.warden.cooldown_ticks = 200;
    for (name, offset) in [(SEAT, 0.0), (CLI, 2.0), ("Alex", 4.0)] {
        let agent = &mut c.levels[i].players.get_mut(name).unwrap().agent;
        agent.set_mode(GameMode::Survival);
        agent.session.player.pos = FEET + DVec3::Z * offset;
    }
    c.levels[i].players.get_mut(CLI).unwrap().agent.session.vitals.warden.warning_level = 2;

    // Walk onto the half-block using the seat's ordinary movement tick.
    c.session().player.yaw = 0.0;
    c.pads.seats[0].held.walk = Vec2::Y;
    for _ in 0..10 {
        c.tick();
        let p = &c.session().player;
        if p.on_ground && p.pos.floor().as_ivec3() == cell {
            break;
        }
    }
    c.pads.seats[0].held.walk = Vec2::ZERO;
    assert!(c.session().player.on_ground);
    assert_eq!(c.session().player.pos.floor().as_ivec3(), cell);
    assert_eq!(c.levels[i].world.get_block(cell), Some(SHRIEKING));
    assert_eq!(c.world.get_block(cell), Some(IDLE));
    for name in [SEAT, CLI, "Alex"] {
        let v = &c.levels[i].players[name].agent.session.vitals;
        assert_eq!((v.warden.warning_level, v.warden.cooldown_ticks), (3, 200), "{name}");
        assert!(!v.effects.has(Effect::Darkness));
    }

    // The warning goes with the player. Darkness reaches whoever is
    // still near the shrieker when it answers 90 ticks later.
    c.cli("tp @s Host");
    c.resolve_player_trips();
    assert_eq!(c.level_of(CLI), Dimension::Overworld);
    for _ in 0..SHRIEKING_TICKS {
        c.tick();
    }
    assert_eq!(c.levels[i].world.get_block(cell), Some(IDLE));
    let tap = c.levels[i].tap.as_ref().unwrap();
    for sound in [Sound::Sculk(SculkCue::Shriek), Sound::Warden(Cue::NearbyClosest)] {
        assert_eq!(tap.iter().filter(|s| s.0 == sound).count(), 1, "{sound:?}");
        assert!(!c.audio.tap.iter().flatten().any(|s| s.0 == sound));
    }
    for name in [SEAT, "Alex"] {
        let v = &c.levels[i].players[name].agent.session.vitals;
        assert_eq!(v.effects.get(Effect::Darkness).map(|e| e.ticks), Some(DARKNESS_TICKS), "{name}");
    }
    let traveller = &c.agents.players[CLI].agent.session.vitals;
    assert_eq!(traveller.warden.warning_level, 3);
    assert!(!traveller.effects.has(Effect::Darkness));
    assert_eq!(c.session.vitals.warden.warning_level, 0);
    assert!(!c.session.vitals.effects.has(Effect::Darkness));

    // A restart after the response keeps each player's own warning
    // and effect, including the traveller's warning without Darkness.
    let tracker = traveller.warden;
    let nearby = c.session().vitals.warden;
    c.save();
    assert_eq!(c.save_error, None);
    c.game = None;
    let mut game = start_test_server(&c.dir);
    game.server = None;
    game.lan.profile = "Host".into();
    c.game = Some(game);
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    let _rejoined = join_player(&mut c, "Alex");
    let i = c.level_index(Dimension::Nether).unwrap();
    for name in [SEAT, "Alex"] {
        let v = &c.levels[i].players[name].agent.session.vitals;
        assert_eq!(v.warden, nearby, "{name}");
        assert!(v.effects.has(Effect::Darkness), "{name}");
    }
    assert_eq!(c.cli("observe")["state"]["dimension"], "overworld");
    let v = &c.agents.players[CLI].agent.session.vitals;
    assert_eq!(v.warden, tracker);
    assert!(!v.effects.has(Effect::Darkness));
}

#[test]
fn a_guest_and_a_cli_player_trigger_separate_shriekers_after_the_host_leaves() {
    use std::time::{Duration, Instant};
    use voxelcraft::lan::{Input, Packet};
    use voxelcraft::simulation::effects::Effects;

    let mut c = Couch::travelling("away-shrieker-sensor");
    c.lan.mode = GameMode::Survival;
    let mut guest = join_player(&mut c, "Alex");
    c.send_to_nether(SEAT);
    let direct = FEET.as_ivec3();
    let sensor = direct + IVec3::X * 20;
    let distant = sensor + IVec3::Z * 3;
    assert!(c.world.set_block(direct, IDLE));
    assert!(c.world.set_block(sensor, SCULK_SENSOR));
    assert!(c.world.set_block(distant, IDLE));
    c.cli("tp 4.5 64.5 6.5");
    c.agents.players.get_mut(CLI).unwrap().agent.session.vitals.warden.warning_level = 3;
    c.run_console_command("tp Alex 23.5 64 6.5");
    assert!(c.switch_dimension(Dimension::Nether, Arrival::Command { pos: FEET }));
    assert!(!c.update_arrival());
    let i = c.level_index(Dimension::Overworld).unwrap();

    // Walk across the sensor. The shrieker is off the guest's path,
    // outside the CLI player's warning radius.
    for sequence in 1..=20 {
        guest.send(Packet::Input(Input { sequence, forward: 1.0, ..Default::default() })).unwrap();
        guest.flush().unwrap();
        c.poll_lan();
        c.tick();
        if c.levels[i].world.get_block(distant) == Some(SHRIEKING) {
            break;
        }
    }
    let level = &c.levels[i];
    assert!(level.players["Alex"].agent.session.player.pos.x >= sensor.x as f64);
    assert_eq!(level.players[CLI].agent.session.vitals.warden.warning_level, 4);
    assert_eq!(level.players["Alex"].agent.session.vitals.warden.warning_level, 1);
    assert_eq!(level.world.get_block(distant), Some(SHRIEKING));
    assert_eq!(c.session().vitals.warden.warning_level, 0);
    assert_eq!(c.session.vitals.warden.warning_level, 0);

    // Removing the first shrieker early answers the fourth warning.
    // The guest is outside the warning group but within Darkness range.
    c.cli("setblock 4 64 6 air destroy");
    c.tick();
    assert!(c.levels[i].entities.warden_near(FEET));
    assert!(!c.mobs.entities.warden_near(FEET));
    assert!(c.levels[i].players[CLI].agent.session.vitals.effects.has(Effect::Darkness));
    assert!(!c.session().vitals.effects.has(Effect::Darkness));

    c.send_lan_state();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for packet in guest.poll().unwrap() {
            if let Packet::State(s) = packet
                && s["sequence"].as_u64().unwrap() > 0
            {
                assert_eq!(s["dimension"], "overworld");
                assert!(Effects::deserialize(s["self"]["effects"].as_str().unwrap()).has(Effect::Darkness));
                return;
            }
        }
        assert!(Instant::now() < deadline, "the guest receives the shrieker response");
        c.poll_lan();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_queued_sensor_trigger_expires_when_the_last_player_leaves() {
    let mut c = Couch::travelling("away-shrieker-departure");
    c.cli("observe");
    c.send_to_nether(CLI);
    let i = c.level_index(Dimension::Nether).unwrap();
    assert!(c.levels[i].world.set_block(FEET.as_ivec3(), SCULK_SENSOR));
    assert!(c.levels[i].world.set_block(CELL, IDLE));
    c.cli("tp 4.5 64.5 6.5");
    for _ in 0..10 {
        c.tick();
        if c.levels[i].world.has_shriek_triggers() {
            break;
        }
    }
    assert!(c.levels[i].world.has_shriek_triggers());
    c.cli("tp @s Host");
    c.resolve_player_trips();
    assert!(!c.levels[i].attended());
    c.tick();
    assert!(!c.levels[i].world.has_shriek_triggers());
    assert_eq!(c.agents.players[CLI].agent.session.vitals.warden.warning_level, 0);
    assert_eq!(c.levels[i].world.get_block(CELL), Some(IDLE));

    // The old vibration cannot fire on return. A new step in the
    // Overworld can still warn the host at those same coordinates.
    c.send_to_nether(CLI);
    assert!(c.world.set_block(CELL, IDLE));
    c.session.set_mode(GameMode::Survival);
    c.session.player.pos = CELL.as_dvec3() + DVec3::splat(0.5);
    c.session.player.on_ground = true;
    c.tick();
    assert_eq!(c.session.vitals.warden.warning_level, 1);
    assert_eq!(c.levels[i].players[CLI].agent.session.vitals.warden.warning_level, 0);
    assert_eq!(c.levels[i].world.get_block(CELL), Some(IDLE));
}
