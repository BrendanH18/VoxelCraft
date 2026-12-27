//! Shared, level-local sounds and the private respawn packet, through
//! the real LAN encoder, guest and windowless mixer.

use super::*;
use crate::audio::{SoundSource, named_tests::Heard};
use voxelcraft::event_cues::Cue;
use voxelcraft::simulation::{damage::DamageType, effects::Effect};

#[test]
fn a_private_curse_can_be_the_only_sound_on_arrival() {
    use crate::audio::mixer::Command;

    let (dir, mut host, mut guest) = pair("curse-on-arrival");
    send(&mut host, &mut guest);
    let destination = guest.session.player.pos + 128. * DVec3::X;
    alex(&mut host).player.pos = destination;
    let ear = Ear::new(&mut guest.audio, None);
    guest.sync_listeners();
    guest.receive_lan_state(&json!({
        "self": state(&host.agents.players[GUEST].agent, GUEST),
        "elder_curse": true,
    }));
    let cue = Sound::Event(Cue::ElderGuardianCurse);
    let mut near = false;
    let heard = ear.heard_with(|cmd| match cmd {
        Command::Listeners { count, ears } => {
            near = ears[..usize::from(*count)]
                .iter()
                .any(|ear| DVec3::from(ear.pos.map(f64::from)).distance(destination) < 16.);
        }
        Command::Play { sound, .. } if *sound == cue => assert!(near, "still at the departure point"),
        _ => {}
    });
    assert_eq!(heard.iter().filter(|s| s.sound == Some(cue)).count(), 1);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[track_caller]
fn one(heard: &[Heard], sound: Sound, pos: DVec3, source: SoundSource, gain: f32) -> &Heard {
    let plays = heard.iter().filter(|s| s.sound == Some(sound)).collect::<Vec<_>>();
    assert_eq!(plays.len(), 1, "{sound:?} in {heard:?}");
    let s = plays[0];
    assert_eq!((s.pos, s.source, s.gain), (Some(pos.as_vec3().to_array()), source, gain));
    s
}

#[test]
fn each_damage_effect_reaches_the_guest_at_the_hit_once() {
    let (dir, mut host, mut guest) = desktop("hurt-effects");
    above(&mut host, &mut [&mut guest]);
    host.session.set_mode(GameMode::Survival);
    send(&mut host, &mut guest);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    let burn = Sound::Event(Cue::PlayerHurtOnFire);
    let mut varied = false;
    for (cause, cry) in [
        (Cause::IN_FIRE, burn),
        (Cause::ON_FIRE, burn),
        (Cause::HOT_FLOOR, burn),
        (Cause::CAMPFIRE, burn),
        (Cause::LAVA, burn),
        (Cause::BLAZE_FIREBALL, burn),
        (Cause::UNATTRIBUTED_FIREBALL, burn),
        (Cause::new(DamageType::SulfurCubeHot, "test"), burn),
        (Cause::FREEZE, Sound::Event(Cue::PlayerHurtFreeze)),
        (Cause::DROWN, Sound::Event(Cue::PlayerHurtDrown)),
        (Cause::SWEET_BERRY_BUSH, Sound::Event(Cue::PlayerHurtSweetBerryBush)),
        (Cause::THORNS, Sound::Hurt),
        (Cause::FALL, Sound::Hurt),
    ] {
        host.session.vitals.respawn();
        assert_eq!(host.damage_player_armored(1., cause), 1.);
        assert_eq!(host.damage_player_armored(1., cause), 0.);
        assert_eq!(host.damage_player_armored(2., cause), 1.);
        host.play_player_sounds();
        send(&mut host, &mut guest);
        for (ear, own) in [(&local, true), (&remote, false)] {
            let heard = ear.heard();
            let pitch = one(&heard, cry, AT, SoundSource::Players, 1.).pitch;
            if own {
                assert!((0.8..=1.2).contains(&pitch));
                varied |= pitch != 1.;
            } else {
                assert_eq!(pitch, 1.);
            }
            assert!(!heard.iter().any(|s| s.sound == Some(Sound::Event(Cue::GenericBurn))));
            if cry != Sound::Hurt {
                assert!(!heard.iter().any(|s| s.sound == Some(Sound::Hurt)));
            }
        }
    }
    assert!(varied, "the injured player hears a pitch roll");
    // A totem restores health after the local damage event. The
    // server never plays that hit's cry to anyone else.
    host.session.vitals.respawn();
    host.session.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    host.damage_player(1000., Cause::CAMPFIRE);
    assert!(!host.session.vitals.is_dead() && host.session.inventory.offhand.is_none());
    host.play_player_sounds();
    send(&mut host, &mut guest);
    one(&local.heard(), burn, AT, SoundSource::Players, 1.);
    assert!(!remote.heard().iter().any(|s| s.sound == Some(burn)));

    // A guest hit through /damage uses the same effects, without lava
    // contact. Players still make sounds when the entity tick is frozen.
    alex(&mut host).set_mode(GameMode::Survival);
    let at = alex(&mut host).player.pos;
    host.tick_rate.set_frozen(true);
    host.run_console_command("damage Alex 2 minecraft:lava");
    host.tick();
    send(&mut host, &mut guest);
    for (ear, own) in [(&local, false), (&remote, true)] {
        let heard = ear.heard();
        let pitch = one(&heard, burn, at, SoundSource::Players, 1.).pitch;
        if own {
            assert!((0.8..=1.2).contains(&pitch));
        } else {
            assert_eq!(pitch, 1.);
        }
        assert!(!heard.iter().any(|s| s.sound == Some(Sound::Event(Cue::GenericBurn))));
    }
    // The lethal damage event is private in the other direction too.
    let s = alex(&mut host);
    s.vitals.respawn();
    let at = s.player.pos;
    host.run_console_command("damage Alex 1000 minecraft:hot_floor");
    host.tick();
    send(&mut host, &mut guest);
    assert!(guest.session.vitals.is_dead());
    one(&remote.heard(), burn, at, SoundSource::Players, 1.);
    assert!(!local.heard().iter().any(|s| s.sound == Some(burn)));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dedicated_server_keeps_the_cry_in_the_targets_level_even_when_frozen() {
    let (dir, mut server, mut guest) = pair("frozen-hurt");
    let mut other = join(&dir, &mut server, "Bo");
    let i = server.open_level(Dimension::End);
    let pos = DVec3::new(8.5, 64., 8.5);
    server.world.load_test_column(glam::IVec2::ZERO, 63);
    server.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    server.agents.players.get_mut("Bo").unwrap().agent.session.player.pos = pos;
    server.depart_player(GUEST, Dimension::End, TripRoute::At { pos });
    server.resolve_player_trips();
    server.levels[i].players.get_mut(GUEST).unwrap().agent.set_mode(GameMode::Survival);
    send(&mut server, &mut guest);
    pump(&mut server, &mut other, |g| g.lan.ready && g.day_time == guest.day_time);
    let here = Ear::new(&mut guest.audio, None);
    let elsewhere = Ear::new(&mut other.audio, None);
    let freeze = Sound::Event(Cue::PlayerHurtFreeze);
    for (frozen, command, cry) in [
        (true, "damage Alex 2 minecraft:freeze", freeze),
        (false, "damage Alex 2 minecraft:freeze", freeze),
        (false, "kill Alex", Sound::Hurt),
    ] {
        let s = &mut server.levels[i].players.get_mut(GUEST).unwrap().agent.session;
        s.vitals.respawn();
        let at = s.player.pos;
        server.tick_rate.set_frozen(frozen);
        server.run_console_command(command);
        server.tick();
        send(&mut server, &mut guest);
        pump(&mut server, &mut other, |g| g.day_time == guest.day_time);
        assert_eq!(one(&here.heard(), cry, at, SoundSource::Players, 1.).level, Dimension::End);
        assert!(!elsewhere.heard().iter().any(|s| s.sound == Some(cry)));
    }
    drop((server, guest, other));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn lava_contact_burns_on_an_absorbed_hit_and_not_again_during_cooldown() {
    let (dir, mut host, mut guest) = desktop("lava-burn");
    above(&mut host, &mut [&mut guest]);
    let cell = AT.floor().as_ivec3();
    host.world.set_block(cell - IVec3::Y, Block::STONE);
    host.world.set_block(cell, Block::LAVA);
    host.session.set_mode(GameMode::Survival);
    host.session.vitals.apply_effect(Effect::Absorption, 1, 100);
    send(&mut host, &mut guest);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    host.tick();
    assert_eq!(host.session.vitals.health, 20.);
    let at = host.session.player.pos;
    host.tick();
    send(&mut host, &mut guest);
    for ear in [&local, &remote] {
        let heard = ear.heard();
        one(&heard, Sound::Event(Cue::PlayerHurtOnFire), at, SoundSource::Players, 1.);
        let fire = one(&heard, Sound::Event(Cue::GenericBurn), at, SoundSource::Players, 0.4);
        assert!((2.0..=2.4).contains(&fire.pitch));
    }
    // The same contact through an agent's survival tick. Only the excess
    // over the first hit lands. The burn still sounds, without a new cry.
    host.session.set_mode(GameMode::Creative);
    let s = alex(&mut host);
    s.set_mode(GameMode::Survival);
    s.player.pos = AT + 3. * DVec3::X;
    s.vitals.damage(1., Cause::FALL, false);
    let other = cell + 3 * IVec3::X;
    host.world.set_block(other - IVec3::Y, Block::STONE);
    host.world.set_block(other, Block::LAVA);
    host.tick();
    send(&mut host, &mut guest);
    for ear in [local, remote] {
        let heard = ear.heard();
        one(&heard, Sound::Event(Cue::GenericBurn), alex(&mut host).player.pos, SoundSource::Players, 0.4);
        assert!(!heard.iter().any(|s| s.sound == Some(Sound::Event(Cue::PlayerHurtOnFire))));
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_finished_food_component_burps_once_at_the_eater() {
    let (dir, mut host, mut guest) = desktop("food-burp");
    above(&mut host, &mut [&mut guest]);
    alex(&mut host).set_mode(GameMode::Survival);
    send(&mut host, &mut guest);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    for (item, finish, burps) in [
        (Item::APPLE, false, false),
        (Item::APPLE, true, true),
        (Item::MILK_BUCKET, true, false),
        (Item::HONEY_BOTTLE, true, true),
    ] {
        let s = &mut host.agents.players.get_mut(GUEST).unwrap().agent.session;
        let at = s.player.pos;
        s.inventory.slots[0] = Some(Stack::new(item, 1));
        s.vitals.hunger.food = 10.;
        let ticks = s.consumption_duration(0).unwrap();
        for i in 1..=ticks {
            let step = s.tick_consumption(0, i < ticks || finish, &mut host.mobs.entities).unwrap();
            assert_eq!(step.completed.is_some(), i == ticks && finish);
        }
        host.play_player_sounds();
        send(&mut host, &mut guest);
        for ear in [&local, &remote] {
            let heard = ear.heard();
            let cue = Sound::Event(Cue::PlayerBurp);
            if burps {
                assert!((0.9..=1.).contains(&one(&heard, cue, at, SoundSource::Players, 0.5).pitch));
            } else {
                assert!(!heard.iter().any(|s| s.sound == Some(cue)), "{item:?}");
            }
        }
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn guest_and_second_seat_hands_put_books_and_use_offhand_hive_tools_once() {
    use crate::world::{bees, overworld_blocks as plants, workstations::lectern_state};

    let (dir, mut host, mut guest) = desktop("hand-sounds");
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    host.placed = true;
    host.arrival = None;
    host.tick_rate.set_frozen(true);
    host.session.player.pos = AT - DVec3::Z * 4.;
    host.virtual_pad("play");
    let seat = host.agents.players.keys().find(|n| host.pads.seated(n)).unwrap().clone();
    send(&mut host, &mut guest);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    for (name, feet) in [(GUEST, AT), (seat.as_str(), AT + 3. * DVec3::Z)] {
        let cell = feet.floor().as_ivec3() + IVec3::new(2, 1, 0);
        let centre = cell.as_dvec3() + DVec3::splat(0.5);
        let hive = bees::block(false, Facing::West, 5);
        host.world.set_block(cell - IVec3::Y, Block::DIRT);
        host.world.set_block(cell + IVec3::Y, Block::STONE);
        for (block, item, cue, at) in [
            (lectern_state(Facing::West, false, false), Item::WRITABLE_BOOK, Cue::BookPut, centre),
            (hive, Item::SHEARS, Cue::BeehiveShear, feet),
            (hive, Item::GLASS_BOTTLE, Cue::BottleFill, feet),
            // These also report Used::Harvested, even with shears held.
            (plants::berry_bush(3), Item::SHEARS, Cue::SweetBerryBushPickBerries, centre),
            (plants::CAVE_VINES_LIT, Item::SHEARS, Cue::CaveVinesPickBerries, centre),
        ] {
            host.world.set_block(cell, block);
            let bot = host.agents.players.get_mut(name).unwrap();
            bot.agent.set_mode(GameMode::Survival);
            bot.agent.selected = 0;
            let s = &mut bot.agent.session;
            s.player.pos = feet;
            let aim = (centre - s.player.eye()).normalize();
            (s.player.yaw, s.player.pitch) = (aim.z.atan2(aim.x) as f32, aim.y.asin() as f32);
            s.inventory = Default::default();
            let held = Some(Stack::new(item, 1));
            if item == Item::WRITABLE_BOOK && name == GUEST {
                s.inventory.slots[0] = held;
            } else {
                s.inventory.offhand = held;
            }
            host.agent_hands(name, &mut Body::default(), |h| {
                h.use_button(true);
                h.use_button(false);
            })
            .unwrap();
            if item == Item::WRITABLE_BOOK {
                assert!(host.world.lectern_at(cell).is_some(), "{name} put a book on the lectern");
            } else if block == hive {
                assert_eq!(bees::hive(host.world.get_block(cell).unwrap()).unwrap().2, 0, "{name} harvested");
            } else {
                assert_ne!(host.world.get_block(cell), Some(block), "{name} picked the berries");
            }
            host.tick();
            send(&mut host, &mut guest);
            for ear in [&local, &remote] {
                let heard = ear.heard();
                let pitch = one(&heard, Sound::Event(cue), at, SoundSource::Blocks, 1.).pitch;
                if block == hive || item == Item::WRITABLE_BOOK {
                    assert_eq!(pitch, 1.);
                } else {
                    assert!((0.8..=1.2).contains(&pitch));
                }
                if item == Item::SHEARS {
                    assert!(!heard.iter().any(|s| s.sound == Some(Sound::Event(Cue::BottleFill))));
                }
            }
        }
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn anchor_depletion_is_private_to_the_respawning_guest_or_seat_in_its_level() {
    use crate::audio::mixer::Command;
    use crate::world::utilities::respawn_anchor;

    let (dir, mut host, mut guest) = desktop("private-depletion");
    let i = host.open_level(Dimension::Nether);
    let cell = IVec3::new(8, 64, 8);
    host.world.load_test_column(glam::IVec2::ZERO, 63);
    host.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    host.levels[i].world.set_block(cell, respawn_anchor(2));
    host.session.player.pos = cell.as_dvec3() + 3. * DVec3::X;
    host.placed = true;
    host.arrival = None;
    host.virtual_pad("play");
    host.place_capture_pad(Dimension::Nether);
    host.sync_listeners();
    let s = alex(&mut host);
    s.player.pos = AT;
    s.set_spawn_anchor(Dimension::Nether, cell);
    s.vitals.damage(1000., "test", false);
    send(&mut host, &mut guest);
    assert!(guest.session.vitals.is_dead());
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    assert!(guest.session.player.eye().distance(cell.as_dvec3()) > 16.);
    guest.sync_listeners();
    let seat = host.levels[i].players.keys().find(|n| host.pads.seated(n)).unwrap().clone();
    let check = |host: &mut Game, guest: &mut Game, listener: &Ear, other: &Ear, left| {
        assert_eq!(host.levels[i].world.get_block(cell), Some(respawn_anchor(left)));
        send(host, guest);
        send(host, guest);
        let cue = Sound::Event(Cue::RespawnAnchorDeplete);
        let mut near_anchor = false;
        let sounds = listener.heard_with(|cmd| match cmd {
            Command::Listeners { count, ears } => {
                near_anchor = ears[..usize::from(*count)].iter().any(|ear| {
                    ear.level == Dimension::Nether
                        && DVec3::from(ear.pos.map(f64::from)).distance(cell.as_dvec3()) < 16.
                });
            }
            Command::Play { sound, .. } if *sound == cue => {
                assert!(near_anchor, "the listener must arrive before the depletion sound");
            }
            _ => {}
        });
        assert_eq!(one(&sounds, cue, cell.as_dvec3(), SoundSource::Blocks, 1.).level, Dimension::Nether);
        assert!(!other.heard().iter().any(|s| s.sound == Some(cue)));
    };
    // The guest changes level, then the server retries the pending respawn.
    guest.respawn();
    until(&mut host, &mut [&mut guest], "guest respawns at the anchor", |g| {
        is_in(g, GUEST, Dimension::Nether) && !session(g, GUEST).vitals.is_dead()
    });
    check(&mut host, &mut guest, &remote, &local, 1);
    host.with_level(i, |g| {
        let s = &mut g.agents.players.get_mut(&seat).unwrap().agent.session;
        s.set_spawn_anchor(Dimension::Nether, cell);
        s.vitals.damage(1000., "test", false);
        assert_eq!(g.respawn_from_screen(&seat), Some(false));
    });
    check(&mut host, &mut guest, &local, &remote, 0);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
