//! Spawn data across the level file, profile store, game transfers and
//! server joins. No test here publishes a custom dimension registry.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::agent::{PermissionLevel, command::from_java_rotation};
use voxelcraft::mods::Installed;
use voxelcraft::rules::GameMode;
use voxelcraft::world::block::Block;
use voxelcraft::world::storage::Storage;
use voxelcraft::world::terrain::Dimension;
use voxelcraft::world::utilities::respawn_anchor;

use super::Game;
use super::guest_travel::{Place, TripRoute};
use super::mods::tests::Folder;
use super::server::tests::{start_test_server_with, test_config};
use super::startup::WorldData;

const END: IVec3 = IVec3::new(8, 150, 8);
const NETHER: IVec3 = IVec3::new(7, 80, 7);

fn open(f: &Folder) -> Game {
    let args = ["--screenshot", "unused.png", "--rd", "4", "--seed", "42", "--world-type", "flat", "--survival"];
    let args = crate::parse_args_from(args.map(String::from)).unwrap();
    let installed = Arc::new(Installed::none());
    let storage = Storage::new(f.0.join("world"));
    let level = super::read_level(&storage, false).unwrap();
    let data = WorldData::open(&storage, level, None, &installed).unwrap();
    Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
}

fn at(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

#[track_caller]
fn command(game: &mut Game, cmd: &str) {
    let reply = game.run_server_command(None, PermissionLevel::Owners, cmd);
    assert!(reply.errors.is_empty(), "{cmd}: {reply:?}");
}

#[track_caller]
fn exchange(host: &mut Game, guest: &mut Game, done: impl Fn(&Game) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(guest) {
        assert!(Instant::now() < deadline, "guest in {:?}, waiting for state", guest.dimension);
        host.poll_lan();
        host.tick();
        host.send_lan_state();
        guest.poll_lan();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_host_respawns_in_the_saved_level_then_leaves_the_end_for_that_same_level() {
    let f = Folder::new("spawn-host");
    let mut game = open(&f);
    command(&mut game, "execute in minecraft:the_end run spawnpoint @s 8 150 8 90 -30");
    command(&mut game, "execute in minecraft:the_nether run setworldspawn 7 80 7 20 15");
    assert_eq!(game.dimension, Dimension::Overworld);
    game.save();
    drop(game);

    let mut game = open(&f);
    assert_eq!(game.session.personal_spawn_dimension(), Some(Dimension::End));
    assert_eq!(game.world_spawn_dimension, Dimension::Nether);
    assert_eq!(game.world_spawn, NETHER);
    assert_eq!(game.world_spawn_angle, [20.0, 15.0]);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.dimension, Dimension::End);
    game.world.load_ground_now(END, 2);
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, at(END) + DVec3::Y * 0.1);
    assert_eq!((game.session.player.yaw, game.session.player.pitch), from_java_rotation(90.0, -30.0));
    assert!(!game.session.vitals.is_dead());

    game.session.player.pos += DVec3::X * 10.0;
    let (to, arrival) = game.home_trip();
    assert!(game.switch_dimension(to, arrival));
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, at(END) + DVec3::Y * 0.1);
    assert_eq!(game.level_index(Dimension::End), None, "no duplicate End");

    // A forced point may become obstructed. The fallback is the one
    // shared spawn in a third level. Spectator defaults remove randomness.
    game.default_mode = GameMode::Spectator;
    game.world.set_block(END + IVec3::Y, Block::STONE);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.dimension, Dimension::Nether);
    game.world.load_ground_now(NETHER, 0);
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, at(NETHER));
    assert_eq!((game.session.player.yaw, game.session.player.pitch), from_java_rotation(20.0, 15.0));
    assert_eq!(game.session.personal_spawn_dimension(), None);
    game.save();
    drop(game);
    let game = open(&f);
    assert_eq!(game.dimension, Dimension::Nether);
    assert_eq!(game.world_spawn_dimension, Dimension::Nether);
    assert_eq!(game.session.personal_spawn_dimension(), None);
}

#[test]
fn a_guest_and_a_controller_seat_travel_to_their_own_saved_spawn() {
    let f = Folder::new("spawn-players");
    let mut game = open(&f);
    game.virtual_pad("none");
    let seat = game.agents.players.keys().next().unwrap().clone();
    game.find_agent("Alex").unwrap();
    let alex = game.agents.players.get_mut("Alex").unwrap();
    alex.active = true;
    alex.lan_guest = true;
    command(&mut game, "execute in minecraft:the_end run spawnpoint @a 8 150 8 45 30");
    game.save();
    drop(game);

    let mut game = open(&f);
    game.virtual_pad("none");
    assert!(game.pads.seated(&seat));
    for name in [&*seat, "Alex"] {
        game.resume_profile(name).unwrap();
        let bot = game.agents.players.get_mut(name).unwrap();
        bot.active = true;
        bot.lan_guest = name == "Alex";
        assert_eq!(bot.agent.session.personal_spawn_dimension(), Some(Dimension::End));
        bot.agent.session.vitals.damage(1000.0, "test", false);
        assert_eq!(game.respawn_from_screen(name), None);
        assert!(matches!(game.place_of(name), Some(Place::Trip(_))));
    }
    let end = game.open_level(Dimension::End);
    game.with_level(end, |g| g.world.load_ground_now(END, 2));
    game.resolve_player_trips();
    for name in [&*seat, "Alex"] {
        assert_eq!(game.place_of(name), Some(Place::Level(end)));
        game.with_level(end, |g| {
            assert_eq!(g.respawn_from_screen(name), Some(false));
            let s = &g.agents.players[name].agent.session;
            assert!(!s.vitals.is_dead());
            assert_eq!(s.player.pos, at(END) + DVec3::Y * 0.1);
            assert_eq!((s.player.yaw, s.player.pitch), from_java_rotation(45.0, 30.0));
        });
    }
    assert_eq!(game.dimension, Dimension::Overworld);

    // A second trip after an obstructed point must close both screens
    // exactly once, with the notification for the failed block check.
    game.with_level(end, |g| {
        g.world.set_block(END, Block::STONE);
        for name in [&*seat, "Alex"] {
            g.agents.players.get_mut(name).unwrap().agent.session.vitals.damage(1000.0, "test", false);
            assert_eq!(g.respawn_from_screen(name), None);
        }
    });
    game.world.load_ground_now(game.world_spawn, 0);
    game.resolve_player_trips();
    for name in [&*seat, "Alex"] {
        assert_eq!(game.place_of(name), Some(Place::Here));
        assert_eq!(game.respawn_from_screen(name), Some(true));
        assert_eq!(game.respawn_from_screen(name), None);
        assert_eq!(game.agents.players[name].agent.session.personal_spawn_dimension(), None);
    }
}

#[test]
fn a_saved_nether_border_can_block_a_respawn_without_spending_an_anchor_charge() {
    let f = Folder::new("spawn-anchor-border");
    let mut game = open(&f);
    let n = game.open_level(Dimension::Nether);
    let world = &mut game.levels[n].world;
    world.load_test_column(glam::IVec2::ZERO, NETHER.y - 1);
    world.set_block(NETHER, respawn_anchor(1));
    // The top of the anchor is still inside by its centre. No candidate
    // contains the player's whole body in this one-block-wide border.
    command(&mut game, "execute in the_nether run worldborder center 8.0 7.5");
    command(&mut game, "execute in the_nether run worldborder set 1");
    game.session.set_spawn_anchor(Dimension::Nether, NETHER);
    game.save();
    assert_eq!(game.save_error, None);
    drop(game);

    let mut game = open(&f);
    assert_eq!(game.dimension, Dimension::Overworld);
    assert!(game.world.border.size() > 1.0);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.dimension, Dimension::Nether);
    game.world.load_ground_now(NETHER, 1);
    assert_eq!(game.world.border.size(), 1.0);
    assert!(game.world.border.within(at(NETHER).x, at(NETHER).z, 0.0));
    assert_eq!(game.world.get_block(NETHER), Some(respawn_anchor(1)));
    assert!(game.update_arrival());
    assert_eq!(game.dimension, Dimension::Overworld);
    assert_eq!(game.session.personal_spawn_dimension(), None);
    let n = game.open_level(Dimension::Nether);
    assert_eq!(game.levels[n].world.get_block(NETHER), Some(respawn_anchor(1)));
}

#[test]
fn visiting_an_anchor_alive_never_spends_the_charge_and_a_failed_death_changes_level_once() {
    use crate::audio::{Sound, SoundSource, named_tests::Ear};
    use voxelcraft::event_cues::Cue;

    let f = Folder::new("spawn-charge");
    let mut game = open(&f);
    let i = game.open_level(Dimension::Nether);
    game.with_level(i, |g| {
        g.world.load_ground_now(NETHER, 1);
        for x in -1..=1 {
            for z in -1..=1 {
                for y in -1..=3 {
                    g.world.set_block(NETHER + IVec3::new(x, y, z), if y == -1 { Block::STONE } else { Block::AIR });
                }
            }
        }
        g.world.set_block(NETHER, respawn_anchor(1));
    });
    game.session.set_spawn_anchor(Dimension::Nether, NETHER);
    let ear = Ear::new(&mut game.audio, None);
    let depletions = || {
        ear.heard()
            .into_iter()
            .filter(|s| s.sound == Some(Sound::Event(Cue::RespawnAnchorDeplete)))
            .map(|s| (s.level, s.pos, s.source, s.gain))
            .collect::<Vec<_>>()
    };
    let expected = [(Dimension::Nether, Some(NETHER.as_vec3().to_array()), SoundSource::Blocks, 1.0)];
    let (to, arrival) = game.home_trip();
    assert!(game.switch_dimension(to, arrival));
    assert!(!game.update_arrival());
    assert_eq!(game.world.get_block(NETHER), Some(respawn_anchor(1)));
    assert!(depletions().is_empty(), "the living return is silent");
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert!(!game.update_arrival());
    assert_eq!(game.world.get_block(NETHER), Some(respawn_anchor(0)));
    assert_eq!(game.session.spawn_anchor, Some(NETHER));
    assert_eq!(depletions(), expected, "the last charge still sounds");
    // PlayerList.respawn checks the block, even for a forced point
    // taking the same-level fast path with no charge to spend.
    game.session.set_spawn_point(Dimension::Nether, NETHER, [0.0; 2]);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(depletions(), expected);
    assert_eq!(game.world.get_block(NETHER), Some(respawn_anchor(0)));
    game.session.clear_spawn();
    game.session.set_spawn_anchor(Dimension::Nether, NETHER);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert!(game.update_arrival());
    assert_eq!(game.dimension, Dimension::Overworld);
    assert_eq!(game.session.personal_spawn_dimension(), None);
    game.world.load_ground_now(game.world_spawn, 0);
    assert!(!game.update_arrival());
    assert_eq!(game.level_index(Dimension::Overworld), None);
    assert!(depletions().is_empty(), "an invalid point is silent");
}

#[test]
fn absent_custom_levels_survive_a_load_death_and_resave() {
    let f = Folder::new("spawn-missing");
    let mut game = open(&f);
    game.session.set_spawn_bed(Dimension::Overworld, END);
    game.session.restore_spawn_dimension(Some("pack:garden"));
    game.missing_world_spawn_dimension = Some("pack:sky".into());
    game.find_agent("Alex").unwrap();
    let guest = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
    guest.set_spawn_anchor(Dimension::Nether, NETHER);
    guest.restore_spawn_dimension(Some("pack:cavern"));
    game.save();
    drop(game);

    for _ in 0..2 {
        let mut game = open(&f);
        assert_eq!(game.missing_world_spawn_dimension.as_deref(), Some("pack:sky"));
        assert_eq!(game.world_spawn_dimension, Dimension::Overworld);
        assert_eq!(game.session.saved_spawn_dimension(), Some("pack:garden"));
        game.session.vitals.damage(1000.0, "test", false);
        game.respawn();
        assert_eq!(game.session.saved_spawn_dimension(), Some("pack:garden"));
        assert_eq!(game.dimension, Dimension::Overworld);
        game.resume_profile("Alex").unwrap();
        let guest = &game.agents.players["Alex"].agent.session;
        assert_eq!(guest.saved_spawn_dimension(), Some("pack:cavern"));
        assert_eq!(guest.personal_spawn_dimension(), None);
        assert_eq!(guest.spawn_anchor, Some(NETHER));
        game.save();
    }
}

#[test]
fn a_dedicated_servers_first_join_and_protection_follow_its_saved_world_spawn() {
    let f = Folder::new("spawn-server");
    let start = || {
        let mut config = test_config(&f.0);
        config.level_type = "flat".into();
        config.game_mode = GameMode::Spectator;
        start_test_server_with(config)
    };
    let mut game = start();
    game.run_console_command("execute in minecraft:the_end run setworldspawn 8 150 8 120 10");
    assert_eq!(game.world_spawn_dimension, Dimension::End);
    assert!(game.stop_server());
    drop(game);
    let mut game = start();
    assert_eq!(game.dimension, Dimension::Overworld);
    assert_eq!(game.world_spawn_dimension, Dimension::End);
    // The first command on restart has a source before anyone logs in.
    // It must use the stored spawn's level, even if no player has opened it.
    game.run_console_command("worldborder set 804");
    let end = game.level_index(Dimension::End).unwrap();
    assert_eq!(game.levels[end].world.border.size(), 804.0);
    assert_ne!(game.world.border.size(), 804.0);
    game.run_console_command("op Ada");
    let mut guest = f.guest(&mut game, "Alex", Arc::new(Installed::none()));
    assert_eq!(game.spawn_protection_for("Alex"), None);
    let end = game.level_index(Dimension::End).unwrap();
    assert_eq!(game.place_of("Alex"), Some(Place::Level(end)));
    game.with_level(end, |g| {
        let p = &g.agents.players["Alex"].agent.session.player;
        assert_eq!(p.pos, at(END));
        assert_eq!((p.yaw, p.pitch), from_java_rotation(120.0, 10.0));
        assert_eq!(g.spawn_protection_for("Alex"), Some((END, 16)));
    });
    // A move to the same coordinates in another level must update the
    // compass, including when the optional level is omitted again.
    for d in [Dimension::End, Dimension::Overworld] {
        if d == Dimension::Overworld {
            game.run_console_command("execute in minecraft:overworld run setworldspawn 8 150 8");
        }
        exchange(&mut game, &mut guest, |g| g.world_spawn_dimension == d && g.world_spawn == END);
        assert_eq!(guest.dimension, Dimension::End);
        if d == Dimension::End {
            assert_eq!((guest.session.player.yaw, guest.session.player.pitch), from_java_rotation(120.0, 10.0));
        }
    }
    // Exercise the actual network command, including the replacement
    // body and the facing sent after the cross-level welcome.
    let home = IVec3::new(7, 150, 7);
    game.world.load_ground_now(home, 2);
    game.run_console_command("spawnpoint Alex 7 150 7 -120 20");
    game.run_console_command("kill Alex");
    exchange(&mut game, &mut guest, |g| g.session.vitals.is_dead());
    guest.lan_command("respawn");
    exchange(&mut game, &mut guest, |g| {
        g.dimension == Dimension::Overworld
            && !g.session.vitals.is_dead()
            && g.session.player.pos.floor().as_ivec3() == home
    });
    assert_eq!((guest.session.player.yaw, guest.session.player.pitch), from_java_rotation(-120.0, 20.0));
    assert!(game.stop_server());
}

#[test]
fn world_spawn_routes_follow_the_level_and_the_coordinates_together() {
    let f = Folder::new("spawn-arrivals");
    let mut game = open(&f);
    game.portal_arrivals = super::portal_travel::parse_arrivals(
        r#"[
        {"to":"overworld","route":"world_spawn","batch":[["items","[]"]]},
        {"to":"overworld","route":"at","pos":[4,65,8],"batch":[["items","[]"]]}
    ]"#,
    );
    assert_eq!(game.portal_arrivals.len(), 2);
    game.world_spawn_dimension = Dimension::Nether;
    game.open_waiting_levels();
    assert!(game.level_index(Dimension::Nether).is_some());
    assert_eq!(game.portal_arrivals[0].to, Dimension::Nether);
    assert_eq!(game.portal_arrivals[1].to, Dimension::Overworld);
    game.missing_world_spawn_dimension = Some("missing:room".into());
    game.world_spawn_dimension = Dimension::Overworld;
    game.portal_arrivals = super::portal_travel::parse_arrivals(
        r#"[{"to":"missing:room","route":"world_spawn","batch":[["items","[]"]]}]"#,
    );
    game.open_waiting_levels();
    game.resolve_portal_arrivals(false);
    assert_eq!(game.portal_arrivals[0].to.name(), "missing:room");
}

#[test]
fn a_host_without_a_current_level_starts_in_the_shared_level() {
    let f = Folder::new("spawn-new-host");
    let mut game = open(&f);
    command(&mut game, "execute in minecraft:the_end run setworldspawn 8 150 8 120 10");
    game.default_mode = GameMode::Spectator;
    game.save();
    drop(game);

    let storage = Storage::new(f.0.join("world"));
    let mut level = storage.load_level().unwrap();
    level.player = None;
    storage.save_level(&level).unwrap();
    let game = open(&f);
    assert_eq!(game.dimension, Dimension::End);
    assert_eq!(game.session.player.pos, at(END));
    assert_eq!((game.session.player.yaw, game.session.player.pitch), from_java_rotation(120.0, 10.0));
    assert!(game.arrival.is_none());
    drop(game);

    let pose = (DVec3::new(17.25, 91.3, 5.0), 1.0, 0.0);
    level.player = Some(pose);
    level.props.insert("dimension".into(), "lost:castle".into());
    storage.save_level(&level).unwrap();
    let game = open(&f);
    assert_eq!(game.dimension, Dimension::End);
    assert!(game.session.player.pos.distance(pose.0) < 1.0e-4);
    assert!(game.arrival.is_none());
}

#[test]
fn a_missing_current_level_uses_the_shared_level_but_does_not_erase_a_personal_key() {
    let f = Folder::new("spawn-removed-current");
    let mut game = open(&f);
    let profiles = serde_json::json!([
        {"name": "Alex", "position": [7, 80, 7], "dimension":"pack:gone",
         "spawn_anchor":[8, 150, 8], "spawn_dimension":"pack:gone"},
        {"name": "NoKey", "position": [7, 80, 7]},
        {"name": "Malformed", "spawn_anchor":[7, 80, 7], "spawn_dimension":1},
        {"name": "Overflow", "spawn_anchor":[4294967303_i64, 80, 7], "spawn_dimension":"nether"}
    ]);
    let host = game.session.player.pos;
    game.agents.restore(&profiles.to_string(), game.dimension.name(), host);
    game.save();
    drop(game);
    let mut game = open(&f);
    assert_eq!(game.agents.offline["Alex"]["dimension"], "pack:gone");
    command(&mut game, "execute in minecraft:the_end run setworldspawn 8 150 8");
    for name in ["Alex", "NoKey", "Malformed", "Overflow"] {
        game.resume_profile(name).unwrap();
    }
    let alex = &game.agents.players["Alex"];
    assert_eq!(alex.dimension, Some(Dimension::End));
    assert_eq!(alex.agent.session.player.pos, NETHER.as_dvec3());
    assert_eq!(alex.agent.session.saved_spawn_dimension(), Some("pack:gone"));
    assert_eq!(game.agents.players["NoKey"].agent.session.player.pos, host);
    for name in ["Malformed", "Overflow"] {
        assert_eq!(game.agents.players[name].agent.session.spawn_anchor, None);
    }
}

#[test]
fn a_living_trip_follows_command_changes_but_does_not_retry_a_blocked_home() {
    let f = Folder::new("spawn-on-the-way");
    let mut game = open(&f);
    game.default_mode = GameMode::Spectator;
    game.find_agent("Alex").unwrap();
    let alex = game.agents.players.get_mut("Alex").unwrap();
    alex.active = true;
    alex.lan_guest = true;
    alex.agent.session.set_spawn_point(Dimension::Nether, NETHER, [0.0; 2]);
    game.depart_player("Alex", Dimension::Nether, TripRoute::Home);
    command(&mut game, "execute in minecraft:the_end run spawnpoint Alex 8 150 8");
    let end = game.open_level(Dimension::End);
    game.with_level(end, |g| {
        g.world.load_ground_now(END, 2);
        g.world.set_block(END, Block::STONE);
    });
    game.resolve_player_trips();
    assert_eq!(game.player_trips.len(), 1);
    assert_eq!(game.player_trips[0].route, TripRoute::SharedSpawn);
    command(&mut game, "setworldspawn 7 80 7");
    game.world.load_ground_now(NETHER, 0);
    game.resolve_player_trips();
    assert_eq!(game.place_of("Alex"), Some(Place::Here));
    let s = &game.agents.players["Alex"].agent.session;
    assert_eq!(s.player.pos, at(NETHER));
    assert_eq!(s.spawn_point, Some(END));
    assert_eq!(s.personal_spawn_dimension(), Some(Dimension::End));
}

#[test]
fn a_border_moves_the_effective_respawn_without_rewriting_the_saved_one() {
    let f = Folder::new("spawn-border");
    let mut game = open(&f);
    game.default_mode = GameMode::Spectator;
    command(&mut game, "setworldspawn 200 100 200");
    let saved = game.world_spawn;
    let floor = IVec3::new(2, 90, 2);
    game.world.load_ground_now(floor, 0);
    game.world.set_block(floor, Block::STONE);
    game.world.border.set_center(2.5, 2.5);
    game.world.border.set_size(10.0);
    assert_eq!(game.first_spawn(GameMode::Spectator, false), at(saved));
    assert_eq!(game.world_spawn_point(GameMode::Spectator), at(floor + IVec3::Y));
    game.world.border.set_size(1000.0);
    assert_eq!(game.world_spawn_point(GameMode::Spectator), at(saved));
}

#[test]
fn the_host_can_respawn_in_a_named_level_and_keep_its_bed_when_the_pack_disappears() {
    use voxelcraft::world::custom_dimension::Registry;
    use voxelcraft::world::world_type::{FlatSettings, WorldKind};

    const NAME: &str = "spawn_test:private/orchard";
    let generator = WorldKind::Flat(FlatSettings::default()).to_json();
    // Use a handle without installing it. Reopening the game will not
    // find its pack, as if the user took it out between runs.
    let levels =
        Registry::from_text(&serde_json::json!({NAME: {"type":"overworld", "generator":generator}}).to_string())
            .unwrap();
    let named = levels.custom()[0];
    let f = Folder::new("spawn-named");
    let mut game = open(&f);
    game.session.set_spawn_point(named, END, [0.0; 2]);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.dimension, named);
    game.world.load_ground_now(END, 2);
    assert!(!game.update_arrival());
    assert_eq!(game.session.player.pos, at(END) + DVec3::Y * 0.1);
    for x in -2..=3 {
        for z in -2..=2 {
            game.world.set_block(END + IVec3::new(x, -1, z), Block::STONE);
        }
    }
    assert!(game.world.place_colored_bed(END, IVec3::X, voxelcraft::color::DyeColor::Red));
    game.session.player.pos = at(END) + DVec3::Z * 2.0;
    game.use_bed(END);
    assert_eq!(game.session.personal_spawn_dimension(), Some(named));
    assert_eq!(game.session.spawn_bed, Some(END));
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.session.spawn_bed, Some(END));
    assert_ne!(game.session.player.pos.floor().as_ivec3(), END);
    command(&mut game, "setworldspawn 7 80 7");
    assert_eq!(game.world_spawn_dimension, named);
    game.save();
    assert!(game.save_error.is_none());
    drop(game);
    let mut game = open(&f);
    assert_eq!(game.session.saved_spawn_dimension(), Some(NAME));
    assert_eq!(game.missing_world_spawn_dimension.as_deref(), Some(NAME));
    assert_eq!(game.world_spawn_dimension, Dimension::Overworld);
    game.session.vitals.damage(1000.0, "test", false);
    game.respawn();
    assert_eq!(game.session.spawn_bed, Some(END));
    assert_eq!(game.session.saved_spawn_dimension(), Some(NAME));
    command(&mut game, "setworldspawn");
    assert!(game.missing_world_spawn_dimension.is_none());
}
