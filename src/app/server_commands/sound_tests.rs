//! v1.13 Track 4: a resource pack's sounds by name through `/playsound`,
//! `/stopsound` and the calls mods will use, for the host, a controller
//! player and guests in other levels.

use std::time::{Duration, Instant};

use voxelcraft::agent::Agent;
use voxelcraft::lan::{Connection, Packet};

use super::*;
use crate::app::server::tests::{join_player, open_test_server};
use crate::audio::named_tests::{Ear, Pack};

/// What the snapshots since the last call, and one more, show `guest`
/// alone.
fn shown(game: &mut Game, guest: &mut Connection) -> Vec<Value> {
    let marker = (game.day_time + 0.125).fract();
    game.day_time = marker;
    game.send_lan_state();
    let until = Instant::now() + Duration::from_secs(20);
    let mut all = Vec::new();
    loop {
        for packet in guest.poll().unwrap() {
            if let Packet::State(state) = packet {
                all.extend(state["shown"].as_array().cloned().unwrap_or_default());
                if state["time"] == marker {
                    return all;
                }
            }
        }
        assert!(Instant::now() < until, "a snapshot");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_packs_sound_reaches_every_player_by_name() {
    let (mut game, dir) = open_test_server("named-sounds");
    let pos = game.session.player.pos;
    game.agents.insert("Bea".into(), Agent::new(pos));
    game.agents.players.get_mut("Bea").unwrap().dimension = Some(Dimension::Nether);
    let mut alex = join_player(&mut game, "Alex");
    let mut bea = join_player(&mut game, "Bea");
    // Nobody at the server's own computer: the guests alone.
    let id = |g: &Game, name: &str| g.online_bots().find(|(n, _)| *n == name).unwrap().1.id;
    let (alex_id, bea_id) = (id(&game, "Alex"), id(&game, "Bea"));
    let roar = NamedSound { volume: 2.0, pitch: 0.75, ..NamedSound::new("mypack:roar", 5) };
    let pack = Pack::new("app");
    let ear = Ear::new(&mut game.audio, Some(&pack));
    assert_eq!(game.play_named_sound(None, None, &roar), Ok(2));
    assert_eq!(game.play_named_sound(Some(PlayerId::HOST), None, &roar), Ok(0));
    assert_eq!(ear.heard(), []);
    for guest in [&mut alex, &mut bea] {
        let list = shown(&mut game, guest);
        assert_eq!((list.len(), &list[0][0], &list[0][1]), (1, &json!("sound"), &json!("mypack:roar")));
    }

    // A desktop host with a controller player: one pair of speakers.
    game.server = None;
    game.lan.profile = "Host".into();
    game.virtual_pad("none");
    let seat = id(&game, "Player2");
    game.agents.players.get_mut("Player2").unwrap().agent.session.player.pos = pos;
    game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = pos;
    assert_eq!(game.play_named_sound(None, None, &roar), Ok(4));
    let heard = ear.heard();
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!((heard[0].source, heard[0].sound), (SoundSource::ALL[5], None));
    assert_eq!(game.play_named_sound(Some(seat), None, &roar), Ok(1));
    assert_eq!(ear.heard().len(), 1);
    assert_eq!(game.play_named_sound(Some(PlayerId(9_999)), None, &roar), Ok(0));
    // At a place: near it, in its level.
    let near = Some((game.dimension, pos + DVec3::X * 20.0));
    assert_eq!(game.play_named_sound(None, near, &roar), Ok(3));
    assert_eq!(ear.heard().len(), 1);
    let quiet = NamedSound { volume: 1.0, ..roar.clone() };
    assert_eq!(game.play_named_sound(None, near, &quiet), Ok(0), "over 16 blocks away");
    assert_eq!(game.play_named_sound(Some(bea_id), near, &roar), Ok(0), "another level");
    let there = Some((Dimension::Nether, DVec3::ZERO));
    assert_eq!(game.play_named_sound(Some(alex_id), there, &roar), Ok(0));
    assert_eq!(ear.heard(), []);
    assert_eq!((shown(&mut game, &mut alex).len(), shown(&mut game, &mut bea).len()), (2, 1));
    for bad in [
        NamedSound { volume: f32::NAN, ..roar.clone() },
        NamedSound { event: "My Pack:roar".into(), ..roar.clone() },
        NamedSound { event: "a".repeat(5000), ..roar.clone() },
        NamedSound { source: 99, ..roar.clone() },
    ] {
        assert!(game.play_named_sound(None, None, &bad).is_err());
    }

    // The commands: `/playsound` finds a pack's sound and `/stopsound`
    // stops it.
    game.run_console_command("playsound mypack:roar hostile @a ~ ~ ~ 1 1");
    let at = |x: f64| format!("{} {} {}", pos.x + x, pos.y, pos.z);
    ear.heard();
    shown(&mut game, &mut alex);
    game.run_console_command(&format!("playsound mypack:roar hostile @a {} 1 1", at(1.0)));
    assert_eq!(ear.heard().len(), 1);
    game.run_console_command("stopsound Alex hostile mypack:roar");
    game.stop_named_sound(Some(alex_id), None, Some("mypack:theme"));
    let list = shown(&mut game, &mut alex);
    let kinds: Vec<_> = list.iter().map(|v| v[0].as_str().unwrap()).collect();
    assert_eq!(kinds, ["sound", "stopsound", "stopsound"]);
    assert_eq!((&list[1][2], &list[2][2]), (&json!("mypack:roar"), &json!("mypack:theme")));
    drop((game, alex, bea));
    let _ = std::fs::remove_dir_all(dir);

    // A guest's side: heard with the pack, and silent without it.
    let (mut guest, dir) = open_test_server("named-sounds-guest");
    let without = Ear::new(&mut guest.audio, None);
    guest.apply_shown(&Value::Array(list.clone()));
    assert_eq!(without.heard(), []);
    drop(guest);
    let _ = std::fs::remove_dir_all(dir);
    let (mut guest, dir) = open_test_server("named-sounds-guest");
    let with = Ear::new(&mut guest.audio, Some(&pack));
    guest.apply_shown(&Value::Array(list));
    let heard = with.heard();
    assert_eq!((heard.len(), heard[0].source, heard[0].stream), (1, SoundSource::ALL[5], false));
    drop(guest);
    let _ = std::fs::remove_dir_all(dir);
}
