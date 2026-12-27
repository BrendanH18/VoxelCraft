//! v1.14: what the milestone's tracks need of each other over LAN, with a
//! guest's windowless game joined to its host over a socket.

use super::appearance_tests::{join, pair, pump, send, settle};
use super::*;
use crate::app::guest_travel::{Place, TripRoute};
use crate::audio::{BlockCue, Sound, block_sounds, named_tests::Ear};
use crate::entity::model::PlayerPose;
use crate::entity::{Mob, PlayerId};
use crate::item::{Item, Tier, ToolKind};
use crate::world::block::Facing;
use crate::world::terrain::Dimension;
use voxelcraft::agent::item_argument::parse;
use voxelcraft::commands::riding::Camera;
use voxelcraft::content::item_use::UseAnimation;
use voxelcraft::simulation::damage::Cause;

mod sound_delivery;

const GUEST: &str = "Alex";

/// A host that plays, as on the desktop, and Alex, its guest.
fn desktop(test: &str) -> (PathBuf, Box<Game>, Box<Game>) {
    let (dir, mut host, guest) = pair(&format!("seam-{test}"));
    host.server = None;
    host.lan.profile = "Host".into();
    (dir, host, guest)
}

/// ServerLevel forwards a horn to 256 blocks before either client's
/// resource pack supplies its own file, volume and attenuation distance.
#[test]
fn a_guest_resolves_a_distant_horn_with_its_own_pack() {
    use crate::audio::{SoundSource, named_tests::Pack};
    let (dir, mut host, mut guest) = desktop("horn-pack");
    above(&mut host, &mut [&mut guest]);
    send(&mut host, &mut guest);
    let listener = host.agents.players[GUEST].agent.session.player.pos;
    let host_pack = Pack::with_java(
        "horn-host",
        r#"{
        "item.goat_horn.sound.0": {"replace":true, "sounds":[{"name":"mypack:hiss", "volume":0.125}]}
    }"#,
    );
    let guest_pack = Pack::with_java(
        "horn-guest",
        r#"{
        "item.goat_horn.sound.0": {"replace":true, "sounds":[{"name":"mypack:hiss", "attenuation_distance":24}]}
    }"#,
    );
    let local = Ear::new(&mut host.audio, Some(&host_pack));
    let remote = Ear::new(&mut guest.audio, Some(&guest_pack));
    for distance in [255., 256.] {
        crate::app::items::horn_sound(&mut host.audio, 0, listener + DVec3::X * distance);
    }
    send(&mut host, &mut guest);
    let horns = |ear: Ear| ear.heard().into_iter().filter(|h| h.source == SoundSource::Records).collect::<Vec<_>>();
    let (here, there) = (horns(local), horns(remote));
    assert_eq!(here.len(), 2, "{here:?}");
    assert_eq!((here[0].sound, here[0].gain, here[0].range), (None, 2., 32.));
    assert_eq!(there.len(), 1, "{there:?}");
    assert_eq!((there[0].sound, there[0].gain, there[0].range), (None, 16., 384.));
    assert_eq!(there[0].pos, here[0].pos);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// The kill screen has its own message. This checks only the system chat
/// sent by ServerPlayer.die and PlayerList.broadcastSystemToTeam.
#[test]
fn a_team_death_message_goes_to_the_other_teammates() {
    let (dir, mut host, mut alex) = desktop("team-death");
    let mut bo = join(&dir, &mut host, "Bo");
    for command in ["team add red", "team join red Host", "team join red Alex"] {
        host.run_console_command(command);
    }
    for (rule, victim, recipients) in [
        ("hideForOtherTeams", GUEST, [true, false, false]),
        ("hideForOtherTeams", "Host", [false, true, false]),
        ("hideForOwnTeam", GUEST, [false, false, true]),
        ("never", GUEST, [false; 3]),
        ("always", GUEST, [true; 3]),
    ] {
        host.run_console_command(&format!("team modify red deathMessageVisibility {rule}"));
        let marker = format!("fell-{victim}-{rule}");
        host.announce_death(victim, &format!("{victim} {marker}"));
        settle(&mut host, &mut alex);
        pump(&mut host, &mut bo, |g| g.lan.ready && g.day_time == alex.day_time);
        let received = [&host, &alex, &bo].map(|g| g.console.lines.iter().any(|line| line.as_str().contains(&marker)));
        assert_eq!(received, recipients, "{marker}");
    }
    drop((host, alex, bo));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_elder_guardian_curses_each_affected_view_once() {
    use crate::app::dimension::Arrival;
    use crate::entity::{flags::Flag, model::CURSE_TICKS};
    use voxelcraft::event_cues::Cue;
    use voxelcraft::simulation::difficulty::Difficulty;
    use voxelcraft::simulation::effects::Effect::MiningFatigue;

    let (dir, mut host, mut guest) = desktop("elder-guardian");
    let mut bo = join(&dir, &mut host, "Bo");
    host.world.load_test_column(glam::IVec2::ZERO, 63);
    let at = DVec3::new(8.5, 64., 8.5);
    host.world.set_simulation_players([at]);
    host.difficulty = Difficulty::Normal;
    host.session.player.pos = at;
    host.virtual_pad("play");
    for (name, offset) in [(GUEST, 2.), ("Player2", 4.), ("Bo", 6.)] {
        let agent = &mut host.agents.players.get_mut(name).unwrap().agent;
        agent.set_mode(GameMode::Survival);
        agent.session.player.pos = at + DVec3::X * offset;
    }
    host.session.set_mode(GameMode::Survival);
    host.session.vitals.apply_effect(MiningFatigue, 2, 1200);
    let other = &mut host.agents.players.get_mut("Bo").unwrap().agent.session;
    other.vitals.apply_effect(MiningFatigue, 3, voxelcraft::simulation::effects::INFINITE);
    host.sync_listeners();
    send(&mut host, &mut guest);
    pump(&mut host, &mut bo, |g| g.lan.ready && g.day_time == guest.day_time);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    let bystander = Ear::new(&mut bo.audio, None);
    let curses = |ear: &Ear| {
        ear.heard()
            .into_iter()
            .filter(|s| s.sound == Some(Sound::Event(Cue::ElderGuardianCurse)))
            .map(|s| s.pos)
            .collect::<Vec<_>>()
    };
    host.mobs.entities.spawn(MobKind::ElderGuardian, at + DVec3::Z * 4.);
    host.mobs.entities.ensure_mob_ids();
    let pulse = |host: &mut Game| {
        let m = host.mobs.entities.mobs.iter_mut().find(|m| m.kind == MobKind::ElderGuardian).unwrap();
        // Guardian goals run before the walk animation advances tick_count.
        m.tick_count = 1200 - m.uid % 1200;
        m.persistent = true;
        host.update_mobs(0.05);
        let m = host.mobs.entities.mobs.iter().find(|m| m.kind == MobKind::ElderGuardian).unwrap();
        assert_eq!((m.tick_count + m.uid) % 1200, 1);
    };
    pulse(&mut host);
    send(&mut host, &mut guest);
    pump(&mut host, &mut bo, |g| g.day_time == guest.day_time);
    let seat = &host.agents.players["Player2"].agent.session;
    for s in [seat, &host.agents.players[GUEST].agent.session, &guest.session] {
        let active = s.vitals.effects.get(MiningFatigue).unwrap_or_else(|| panic!("missing fatigue on {:?}", s.id));
        assert_eq!((active.amplifier, active.ticks), (2, 6000));
    }
    assert_eq!(
        (curses(&local), curses(&remote), curses(&bystander)),
        (
            vec![Some(seat.player.pos.as_vec3().to_array())],
            vec![Some(guest.session.player.pos.as_vec3().to_array())],
            vec![]
        ),
    );
    let seat_age = |g: &Game| g.agents.players["Player2"].view.elder_curse_age(g.client_ticks);
    let age = |g: &Game| g.view.elder_curse_age(g.client_ticks);
    assert_eq!((age(&host), seat_age(&host), age(&guest), age(&bo)), (None, Some(0), Some(0), None));
    // Another pulse and snapshot must not restart the image or sound.
    host.client_ticks += u64::from(CURSE_TICKS - 1);
    guest.client_ticks += u64::from(CURSE_TICKS - 1);
    pulse(&mut host);
    send(&mut host, &mut guest);
    assert!(curses(&remote).is_empty() && curses(&local).is_empty());
    assert_eq!(seat_age(&host), Some(CURSE_TICKS - 1));
    assert_eq!(age(&guest), Some(CURSE_TICKS - 1));
    host.client_ticks += 1;
    guest.client_ticks += 1;
    assert_eq!((seat_age(&host), age(&guest)), (None, None));

    // At 1199 ticks the host becomes eligible. Alex is close enough
    // to hear a world sound, but this event is for the host alone.
    host.session.vitals.effects.remove(MiningFatigue);
    host.session.vitals.apply_effect(MiningFatigue, 2, 1199);
    pulse(&mut host);
    send(&mut host, &mut guest);
    assert_eq!((age(&host), seat_age(&host), age(&guest)), (Some(0), None, None));
    assert_eq!(curses(&local), [Some(at.as_vec3().to_array())]);
    assert!(curses(&remote).is_empty());

    // An elder marked Silent still sends the particle to its target.
    let m = host.mobs.entities.mobs.iter_mut().find(|m| m.kind == MobKind::ElderGuardian).unwrap();
    m.flags.set(Flag::Silent, true);
    alex(&mut host).vitals.effects.remove(MiningFatigue);
    pulse(&mut host);
    send(&mut host, &mut guest);
    assert_eq!(age(&guest), Some(0));
    assert!(curses(&remote).is_empty() && curses(&local).is_empty());

    // A change of level clears the old image and drops an event still
    // waiting for its first snapshot in the level the guest left.
    alex(&mut host).vitals.effects.remove(MiningFatigue);
    pulse(&mut host);
    let i = host.open_level(Dimension::End);
    host.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    host.depart_player(GUEST, Dimension::End, TripRoute::At { pos: at });
    host.resolve_player_trips();
    send(&mut host, &mut guest);
    assert_eq!(guest.dimension, Dimension::End);
    assert_eq!(age(&guest), None);
    assert_eq!(age(&host), Some(0));
    assert!(host.switch_dimension(Dimension::End, Arrival::Command { pos: at }));
    assert_eq!(age(&host), None);
    drop((host, guest, bo));
    let _ = std::fs::remove_dir_all(dir);
}

/// Each guest hears the other from the moving replica, even in a level
/// where the host has no view. Joining them adds the host's own footsteps.
#[test]
fn a_guest_hears_each_other_players_step_once() {
    use crate::app::dimension::Arrival;
    use voxelcraft::agent::Event;
    use voxelcraft::event_cues::Cue;

    let (dir, mut host, mut alex) = desktop("steps");
    let mut bo = join(&dir, &mut host, "Bo");
    let i = host.open_level(Dimension::End);
    host.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    let at = DVec3::new(8.5, 64., 8.5);
    for (name, pos) in [(GUEST, at), ("Bo", at + 4. * DVec3::X)] {
        host.depart_player(name, Dimension::End, TripRoute::At { pos });
    }
    host.resolve_player_trips();
    assert!(host.levels[i].world.is_background());
    for bot in host.levels[i].players.values_mut() {
        let p = &mut bot.agent.session.player;
        (p.on_ground, p.flying, bot.drawn_feet) = (true, false, p.pos);
    }
    let send_both = |host: &mut Game, alex: &mut Game, bo: &mut Game| {
        send(host, alex);
        pump(host, bo, |g| g.lan.ready && g.day_time == alex.day_time);
    };
    send_both(&mut host, &mut alex, &mut bo);
    let (a, b) = (Ear::new(&mut alex.audio, None), Ear::new(&mut bo.audio, None));
    let step = block_sounds::play(Block::STONE, BlockCue::Step).unwrap().0;
    for bot in host.levels[i].players.values_mut() {
        bot.agent.session.player.pos.z += 1.;
        bot.agent.swings += 1;
    }
    host.levels[i].players.get_mut("Bo").unwrap().agent.events.push(Event::Chew);
    host.update_audio(0.05, 1., false);
    let walker = &host.levels[i].players["Bo"];
    assert!(walker.agent.events.is_empty());
    assert_eq!(walker.seen_swings, walker.agent.swings);
    send_both(&mut host, &mut alex, &mut bo);
    for (guest, ear, other) in [(&mut alex, &a, "Bo"), (&mut bo, &b, GUEST)] {
        guest.update_audio(0.05, 1., false);
        let heard = ear.heard();
        let feet = guest.agents.players[other].agent.session.player.pos.as_vec3().to_array();
        let steps = heard.iter().filter(|s| s.sound == Some(step)).map(|s| s.pos).collect::<Vec<_>>();
        assert_eq!(steps, [Some(feet)], "{other}'s step");
        assert_eq!(heard.iter().filter(|s| s.sound == Some(Sound::Event(Cue::GenericEat))).count(), 1);
    }

    let ear = Ear::new(&mut host.audio, None);
    assert!(host.switch_dimension(Dimension::End, Arrival::Command { pos: at }));
    host.session.player.pos = at + 8. * DVec3::X;
    host.session.player.on_ground = true;
    host.session.player.flying = false;
    host.update_audio(0.05, 1., false);
    send(&mut host, &mut alex);
    alex.update_audio(0.05, 1., false);
    a.heard();
    host.session.player.pos.z += 1.;
    host.update_audio(0.05, 1., false);
    send(&mut host, &mut alex);
    alex.update_audio(0.05, 1., false);
    for output in [ear, a] {
        assert_eq!(output.heard().iter().filter(|s| s.sound == Some(step)).count(), 1, "the host's step");
    }
    drop((host, alex, bo));
    let _ = std::fs::remove_dir_all(dir);
}

/// The same End has a local view and a network guest. The guest uses its
/// own clock and particle requests for sound, and rolls its own ambience.
#[test]
fn a_guest_hears_the_end_flash_and_honey_slide_once() {
    use crate::particles::{BlockSound, Request};
    use voxelcraft::event_cues::Cue;

    let (dir, mut host, mut guest) = desktop("flash");
    let i = host.open_level(Dimension::End);
    host.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    let pos = DVec3::new(8.5, 64., 8.5);
    host.depart_player(GUEST, Dimension::End, TripRoute::At { pos });
    host.resolve_player_trips();
    host.session.player.pos = pos + DVec3::X * 5.;
    host.virtual_pad("play");
    host.place_capture_pad(Dimension::End);
    host.sync_listeners();
    let mut flash = voxelcraft::atmosphere::EndFlash::default();
    host.end_clock = (600..1200)
        .find(|&t| {
            flash.tick(t);
            flash.started()
        })
        .unwrap();
    send(&mut host, &mut guest);
    assert_eq!(guest.end_clock, host.end_clock);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    for _ in 0..30 {
        host.tick_views();
        guest.tick_lightmap_clock();
    }
    host.with_level(i, |g| {
        g.world.particles.push(Request::Honey { pos, count: 2, sound: true });
        g.particles.portal_sounds.push(pos);
        g.particles.drip_sounds.push((pos, false, 0.5));
        g.particles.block_sounds.push(BlockSound {
            pos,
            cue: Cue::BubbleColumnUpwardsAmbient,
            volume: 0.3,
            pitch: 1.,
            at_listener: false,
        });
        g.particles.gas_sounds.push(pos);
        g.particles.block_sounds.push(BlockSound {
            pos,
            cue: Cue::BeehiveDrip,
            volume: 0.7,
            pitch: 1.,
            at_listener: false,
        });
        g.tick_particles();
    });
    send(&mut host, &mut guest);
    for (output, ambient) in [(local, 1), (remote, 0)] {
        let heard = output.heard();
        let count = |sound| heard.iter().filter(|s| s.sound == Some(sound)).count();
        assert_eq!(count(Sound::Event(Cue::WeatherEndFlash)), 1, "{heard:?}");
        assert_eq!(count(Sound::HoneySlide), 1, "{heard:?}");
        for sound in [
            Sound::Event(Cue::BeehiveDrip),
            Sound::Portal(crate::audio::sounds::PortalCue::Ambient),
            Sound::DripstoneDrip(false),
            Sound::Event(Cue::BubbleColumnUpwardsAmbient),
            Sound::Geyser(crate::world::potent_sulfur::Cue::NoxiousGas),
        ] {
            assert_eq!(count(sound), ambient, "{sound:?} in {heard:?}");
        }
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// Only the player entering a bubble column hears its inside sound.
#[test]
fn a_guest_hears_no_echo_of_the_hosts_bubble_column() {
    let (dir, mut host, mut guest) = desktop("bubble-entry");
    above(&mut host, &mut [&mut guest]);
    host.tick();
    send(&mut host, &mut guest);
    let local = Ear::new(&mut host.audio, None);
    let remote = Ear::new(&mut guest.audio, None);
    let cell = AT.floor().as_ivec3();
    host.world.set_block(cell - IVec3::Y, Block::SOUL_SAND);
    host.world.set_block(cell, crate::world::bubble::UP);
    host.tick();
    send(&mut host, &mut guest);
    for (output, expected) in [(local, 1), (remote, 0)] {
        let heard = output.heard();
        let inside = heard
            .iter()
            .filter(|s| s.sound.and_then(Sound::java_event).as_deref() == Some("block.bubble_column.upwards_inside"));
        assert_eq!(inside.count(), expected, "{heard:?}");
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// A guest sees its host as it sees any other player: sprinting, crouched,
/// gliding or spinning, on what they ride, with the stack in the hand they
/// chose.
#[test]
fn a_guest_sees_all_of_its_host() {
    let (dir, mut host, mut guest) = desktop("host-row");
    let sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1);
    host.session.set_mode(GameMode::Survival);
    host.session.inventory = Default::default();
    host.session.inventory.slots[0] = Some(Stack::new(Item::STICK, 1));
    host.session.inventory.slots[3] = Some(sword);
    host.body.actions.selected = 3;
    let p = &mut host.session.player;
    (p.sprinting, p.on_ground, p.flying) = (true, true, false);
    p.vehicle = None;
    host.session.shoulders.variants = [Some(2), None];
    host.session.player.stuck.arrows = 4;
    send(&mut host, &mut guest);
    let shown = |guest: &Game| guest.agents.players["Host"].agent.selected;
    let s = &guest.agents.players["Host"].agent.session;
    assert!(s.player.sprinting && s.player.on_ground);
    assert_eq!(s.inventory.get(shown(&guest)), Some(sword), "the hand's own slot");
    assert_eq!(s.shoulders.variants, [Some(2), None]);
    assert_eq!(s.player.stuck.arrows, 4);

    let p = &mut host.session.player;
    (p.sprinting, p.on_ground, p.flying) = (false, false, true);
    p.vehicle = Some(77);
    send(&mut host, &mut guest);
    let p = &guest.agents.players["Host"].agent.session.player;
    assert!(!p.sprinting && !p.on_ground && p.flying);
    assert_eq!(p.vehicle, Some(77));

    let p = &mut host.session.player;
    (p.flying, p.vehicle) = (false, None);
    (p.fall_flying, p.fall_fly_ticks) = (true, 12);
    send(&mut host, &mut guest);
    let p = &guest.agents.players["Host"].agent.session.player;
    assert_eq!((p.fall_flying, p.fall_fly_ticks), (true, 12));

    let p = &mut host.session.player;
    (p.fall_flying, p.spin_attack) = (false, true);
    send(&mut host, &mut guest);
    let p = &guest.agents.players["Host"].agent.session.player;
    assert!(p.spin_attack && p.pose == PlayerPose::SpinAttack);

    host.session.player.spin_attack = false;
    host.session.player.bed_facing = Some(Facing::West);
    host.session.sleeping = Some(0.5);
    send(&mut host, &mut guest);
    let p = &guest.agents.players["Host"].agent.session.player;
    assert_eq!((p.pose, p.bed_facing), (PlayerPose::Sleeping, Some(Facing::West)));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Entity.DATA_POSE` and what `RemotePlayer.tick` makes of it and of the
/// player's steps: guests see others crouch, swim, walk and turn, the host
/// and each other.
#[test]
fn guests_see_the_others_crouch_swim_walk_and_turn() {
    let (dir, mut host, mut guest) = desktop("poses");
    let mut bo = voxelcraft::agent::Agent::new(host.session.player.pos + DVec3::X * 3.0);
    bo.session.set_mode(GameMode::Survival);
    host.agents.insert("Bo".into(), bo);
    host.agents.players.get_mut("Bo").unwrap().active = true;
    for name in ["Host", "Bo"] {
        fn body<'a>(host: &'a mut Game, name: &str) -> &'a mut crate::player::Player {
            match host.agents.players.get_mut(name) {
                Some(b) => &mut b.agent.session.player,
                None => &mut host.session.player,
            }
        }
        let p = body(&mut host, name);
        (p.sneaking, p.crouching, p.pose) = (true, true, PlayerPose::Crouching);
        send(&mut host, &mut guest);
        let seen = |guest: &Game| {
            let p = &guest.agents.players[name].agent.session.player;
            (p.pose, p.crouching, p.swim_amount, p.elytra_rotation(1.0))
        };
        let (pose, crouching, swim, wings) = seen(&guest);
        assert_eq!((pose, crouching, swim), (PlayerPose::Crouching, true, 0.0), "{name}");
        assert_ne!(wings, crate::player::ELYTRA_REST, "{name}'s wings tuck");

        let p = body(&mut host, name);
        (p.sneaking, p.crouching, p.pose) = (false, false, PlayerPose::Swimming);
        for _ in 0..2 {
            send(&mut host, &mut guest);
        }
        let (pose, crouching, swim, _) = seen(&guest);
        assert_eq!((pose, crouching), (PlayerPose::Swimming, false), "{name}");
        assert!((swim - 0.18).abs() < 1e-6, "{name} lies down over 12 ticks: {swim}");

        // On foot again: the legs go with the steps, the body with the head.
        let p = body(&mut host, name);
        (p.pose, p.yaw) = (PlayerPose::Standing, 0.0);
        for _ in 0..12 {
            body(&mut host, name).pos.x += 0.2;
            send(&mut host, &mut guest);
        }
        let p = &guest.agents.players[name].agent.session.player;
        assert_eq!((p.pose, p.swim_amount), (PlayerPose::Standing, 0.0), "{name}");
        assert!(p.animation.speed > 0.5 && p.animation.position > 1.0, "{name}: {:?}", p.animation);
        body(&mut host, name).yaw = 2.0;
        for _ in 0..12 {
            send(&mut host, &mut guest);
        }
        let p = &guest.agents.players[name].agent.session.player;
        assert!((p.animation.body_yaw - 2.0).abs() < 0.2, "{name}: {:?}", p.animation);
        assert!(p.animation.speed < 0.01, "{name} stands: {:?}", p.animation);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

fn alex(host: &mut Game) -> &mut voxelcraft::session::PlayerSession {
    &mut host.agents.players.get_mut(GUEST).unwrap().agent.session
}

#[test]
fn a_guests_spear_still_pushes_a_blocking_host_and_stops_the_guest_sprinting() {
    use crate::app::keys::Action;
    use crate::item::{ArmorMaterial, ArmorPiece};
    use voxelcraft::enchant::Enchantment;
    use voxelcraft::session::hands::SHIELD_DELAY;
    use voxelcraft::weapons::Cue;

    let (dir, mut host, mut guest) = desktop("spear-shield");
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    host.lan.pvp = true;
    host.session.set_mode(GameMode::Survival);
    host.session.player.pos = AT + DVec3::X * 3.5;
    host.session.player.vel = DVec3::ZERO;
    host.session.player.yaw = std::f32::consts::PI;
    host.body.actions.selected = 0;
    host.session.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    let mut helmet = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather), 1);
    helmet.enchants = helmet.enchants.with(Enchantment::Thorns, 7);
    host.session.inventory.armor[0] = Some(helmet);
    assert!(host.session.start_blocking(0, &host.world));
    for _ in 0..SHIELD_DELAY {
        host.session.tick_blocking(0, true);
    }
    let s = alex(&mut host);
    s.set_mode(GameMode::Survival);
    s.player.pos = AT;
    s.player.vel = DVec3::X * 5.0;
    s.player.sprinting = true;
    let mut spear = Stack::new(voxelcraft::weapons::spear(Tier::Iron), 1);
    spear.damage = spear.durability().unwrap() - 1;
    spear.enchants = spear.enchants.with(Enchantment::Lunge, 1).with(Enchantment::FireAspect, 1);
    s.inventory.slots[0] = Some(spear);
    for _ in 0..25 {
        s.tick_attack_strength(0);
    }
    send(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.body.actions.selected = 0;
    guest.settings.toggle_sprint = false;
    for key in [Action::Forward, Action::Sprint] {
        guest.keys.insert(guest.settings.keys.get(key));
    }
    (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
    guest.attack_button(true);
    settle(&mut host, &mut guest);
    let peer = &mut host.lan.peers[0];
    assert!(peer.input.movement().sprint);
    peer.last_input = Instant::now();
    let ear = Ear::new(&mut guest.audio, None);
    host.drive_lan(0.05);
    assert_eq!(host.session.vitals.health, 20.0);
    assert!(!host.session.vitals.burning());
    assert_eq!(host.session.stats.get(Custom::DamageBlockedByShield), 30);
    assert_eq!(host.session.inventory.armor[0], Some(helmet));
    assert!((host.session.player.vel.x - 8.0).abs() < 1e-6, "only the fixed facing push");
    let a = &host.agents.players[GUEST].agent;
    assert_eq!(a.vitals.health, 20., "a fully blocked stab cannot trigger Thorns");
    assert_eq!(a.stats.get(Custom::DamageDealt), 0);
    assert!(a.inventory.get(0).is_none(), "even a blocked stab spends the last use");
    assert_eq!(a.player.vel, DVec3::X * 3.0);
    assert!(!a.player.sprinting && !a.movement_input().sprint);
    assert_eq!(a.movement_input().forward, 1.0);
    send(&mut host, &mut guest);
    assert!(!guest.session.player.sprinting);
    assert!(guest.session.inventory.get(0).is_none());
    let heard = ear.heard();
    let count = |sound| heard.iter().filter(|h| h.sound == Some(sound)).count();
    assert_eq!(count(Sound::Weapon(Cue::SpearHit)), 1, "{heard:?}");
    assert_eq!(count(Sound::Event(voxelcraft::event_cues::Cue::ItemBreak)), 1, "{heard:?}");
    assert_eq!(count(Sound::Weapon(Cue::Lunge1)), 0);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_guests_attack_click_during_spear_use_cannot_add_a_jab_to_the_charge_tick() {
    use voxelcraft::enchant::Enchantment;
    use voxelcraft::weapons::{self, Cue};

    let (dir, mut host, mut guest) = desktop("spear-charge-click");
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    host.lan.pvp = true;
    host.session.set_mode(GameMode::Survival);
    host.session.player.pos = AT + DVec3::X * 3.5;
    host.session.player.vel = DVec3::ZERO;
    let s = alex(&mut host);
    s.set_mode(GameMode::Survival);
    s.player.pos = AT;
    s.player.vel = DVec3::X * 6.;
    let mut spear = Stack::new(weapons::spear(Tier::Wood), 1);
    spear.enchants = spear.enchants.with(Enchantment::Lunge, 2);
    s.inventory.slots[0] = Some(spear);
    for _ in 0..25 {
        s.tick_attack_strength(0);
    }
    send(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.body.actions.selected = 0;
    (guest.session.player.yaw, guest.session.player.pitch) = (0., 0.);
    guest.use_button(true);
    settle(&mut host, &mut guest);
    for _ in 0..weapons::spear::kinetic(Tier::Wood).delay_ticks {
        host.lan.peers[0].last_input = Instant::now();
        host.drive_lan(0.05);
    }
    assert_eq!(host.session.vitals.health, 20.);
    send(&mut host, &mut guest);
    guest.attack_button(true);
    assert!(guest.hand.swing_time().is_none(), "no predicted jab while charging");
    settle(&mut host, &mut guest);
    let ear = Ear::new(&mut guest.audio, None);
    host.lan.peers[0].last_input = Instant::now();
    host.drive_lan(0.05);
    let a = &host.agents.players[GUEST].agent;
    assert!(a.session.charging_spear());
    assert_eq!(a.inventory.get(0).unwrap().damage, 1);
    assert_eq!(a.session.attack_strength(0, 0.), 1.);
    assert!((a.player.vel.x - 3.6).abs() < 1e-6);
    assert_eq!(host.session.vitals.health, 15., "only 1 + floor(6 × 0.7)");
    assert_eq!(a.stats.get(Custom::DamageDealt), 50);
    send(&mut host, &mut guest);
    let sounds: Vec<_> = ear
        .heard()
        .into_iter()
        .filter_map(|h| match h.sound {
            Some(Sound::Weapon(cue)) => Some(cue),
            _ => None,
        })
        .collect();
    assert_eq!(sounds, [Cue::SpearWoodHit]);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_blast_checks_the_host_and_guest_shields_from_each_players_side() {
    use voxelcraft::combat_cues::Cue;
    use voxelcraft::entity::trident::Owner;
    use voxelcraft::session::hands::SHIELD_DELAY;
    use voxelcraft::simulation::difficulty::Difficulty;

    let (dir, mut host, mut guest) = desktop("blast-shield");
    host.world.load_test_column(glam::IVec2::ZERO, 63);
    host.difficulty = Difficulty::Easy;
    let center = AT + DVec3::X * 2.0;
    let shield = Stack::new(Item::SHIELD, 1);
    // Both face east. Only Alex faces the blast between them.
    host.body.actions.selected = 0;
    host.agents.players.get_mut(GUEST).unwrap().agent.selected = 3;
    for (s, slot, pos) in [
        (&mut host.session, 0, center + DVec3::X * 2.0),
        (&mut host.agents.players.get_mut(GUEST).unwrap().agent.session, 3, AT),
    ] {
        s.set_mode(GameMode::Survival);
        (s.player.pos, s.player.vel, s.player.yaw) = (pos, DVec3::ZERO, 0.0);
        s.inventory.slots[slot] = Some(shield);
        assert!(s.start_blocking(slot, &host.world));
        for _ in 0..SHIELD_DELAY {
            s.tick_blocking(slot, true);
        }
        assert!(s.blocking());
    }
    let (_, push) = session(&host, GUEST).blast(&host.world, center, 2.0).unwrap();
    assert!(push.x < 0.0);
    let attacker = Some(Owner::Mob(7));
    host.explode(center, 2.0, Cause::TNT.by(attacker), false);
    // 11.5 before difficulty, 6.75 on Easy.
    let s = &host.agents.players[GUEST].agent.session;
    assert_eq!(s.vitals.health, 20.0);
    // resolveMobResponsibleForDamage credits even a fully blocked hit.
    assert_eq!(s.vitals.kill_credit(), attacker);
    assert_eq!(s.stats.get(Custom::DamageBlockedByShield), 68);
    assert_eq!(s.inventory.get(3).unwrap().damage, 7);
    assert_eq!(s.player.vel, push, "blocking still takes the blast push, once");
    assert_eq!(s.player.animation.hurt_direction, 0.0);
    assert_eq!(host.mobs.entities.queued_combat_sounds(), [(Cue::ShieldBlock, AT)]);
    assert_eq!(host.session.vitals.health, 13.25);
    assert_eq!(host.session.vitals.kill_credit(), attacker);
    assert_eq!(host.session.inventory.get(0), Some(shield));
    assert_eq!(host.session.stats.get(Custom::DamageBlockedByShield), 0);
    assert_eq!(host.session.player.vel, push.with_x(-push.x));
    send(&mut host, &mut guest);
    assert_eq!(guest.session.vitals.health, 20.0);
    assert_eq!(guest.session.inventory.get(3).unwrap().damage, 7);

    // The same tick's second full block cannot advance the statistic.
    host.explode(center, 1.0, Cause::TNT, false);
    assert_eq!(session(&host, GUEST).stats.get(Custom::DamageBlockedByShield), 68);
    let finish_cooldowns = |host: &mut Game| {
        host.session.vitals.tick(0.5, &Default::default(), false);
        alex(host).vitals.tick(0.5, &Default::default(), false);
    };
    // At the edge there's one point of damage and no impulse to infer a direction from.
    finish_cooldowns(&mut host);
    host.explode(center, 1.0, Cause::TNT, false);
    let s = session(&host, GUEST);
    assert_eq!(s.vitals.health, 20.0);
    assert_eq!(s.stats.get(Custom::DamageBlockedByShield), 78);
    assert_eq!(s.player.vel, push);

    // Now both face west. Alex takes the full hit from behind, the host blocks.
    finish_cooldowns(&mut host);
    host.session.player.yaw = std::f32::consts::PI;
    alex(&mut host).player.yaw = std::f32::consts::PI;
    host.explode(center, 2.0, Cause::TNT.by(attacker), false);
    let s = session(&host, GUEST);
    assert_eq!(s.vitals.health, 13.25);
    assert_eq!(s.vitals.kill_credit(), attacker);
    assert_eq!(s.inventory.get(3).unwrap().damage, 7);
    assert_eq!(s.player.vel, push * 2.0);
    assert_eq!(s.player.animation.hurt_direction, -std::f32::consts::FRAC_PI_2);
    assert_eq!(host.session.inventory.get(0).unwrap().damage, 7);
    assert_eq!(host.session.stats.get(Custom::DamageBlockedByShield), 68);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Item.getUseAnimation`: a stack's own `consumable`, else its own
/// `blocks_attacks`, chooses how it is held up, on its holder's screen and
/// on everyone else's.
#[test]
fn a_stacks_own_components_choose_how_it_is_held_up() {
    let (dir, mut host, mut guest) = desktop("own-use");
    let pos = host.session.player.pos;
    alex(&mut host).player.pos = pos;
    for (stack, animation) in [
        ("stick[consumable={animation:\"drink\",consume_seconds:100}]", UseAnimation::Drink),
        ("bread[consumable={animation:\"block\",consume_seconds:100}]", UseAnimation::Block),
        ("stick[blocks_attacks={}]", UseAnimation::Block),
        ("honey_bottle[consumable={animation:\"none\",consume_seconds:100}]", UseAnimation::None),
    ] {
        let own = parse(stack).unwrap();
        host.session.set_mode(GameMode::Survival);
        host.session.inventory = Default::default();
        host.session.inventory.slots[0] = Some(own);
        host.body.actions.selected = 0;
        // As the frame does with the use button held.
        for _ in 0..3 {
            host.session.vitals.hunger.food = 10.0;
            if own.blocks_attacks().is_some() {
                host.session.start_blocking(0, &host.world);
                host.session.tick_blocking(0, true);
            } else {
                host.session.tick_consumption_either(0, true, &host.world, &mut host.mobs.entities).unwrap();
            }
        }
        let used = host.session.using(0).unwrap_or_else(|| panic!("{stack} is in use"));
        assert_eq!(used.animation, animation, "{stack}");
        send(&mut host, &mut guest);
        let seen = &guest.agents.players["Host"].agent;
        assert_eq!(seen.session.using(seen.selected), Some(used), "{stack}");
        // The guest's own arm, as it starts the same use.
        guest.session.inventory = Default::default();
        guest.session.inventory.slots[0] = Some(own);
        guest.body.actions.selected = 0;
        guest.hand = Default::default();
        guest.use_button(true);
        assert!(guest.hand.swing_time().is_none(), "{stack} doesn't swing");
        guest.use_button(false);
        host.session.tick_consumption_either(0, false, &host.world, &mut host.mobs.entities).unwrap();
        host.session.stop_blocking();
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ClientPacketListener.findTotem`: what spins up over the view is the
/// stack that saved its holder.
#[test]
fn what_saved_its_holder_spins_up_over_the_view() {
    let (dir, mut host, mut guest) = desktop("own-totem");
    let charm = parse("emerald[death_protection={},item_name=\"Charm\"]").unwrap();
    let plain = Stack::new(Item::TOTEM_OF_UNDYING, 1);
    send(&mut host, &mut guest);
    guest.tick_views();
    host.tick_views();
    // The second hit is harder, as it falls within the first one's cooldown.
    for (saver, hit) in [(charm, 1000.0), (plain, 2000.0)] {
        let own = &mut host.session;
        own.set_mode(GameMode::Survival);
        own.inventory = Default::default();
        own.inventory.offhand = Some(saver);
        own.vitals.damage(hit, Cause::FALL, false);
        assert!(own.totem_saves(0));
        host.tick_views();
        assert_eq!(host.view.activation.unwrap().stack, saver, "the host's own");

        let s = alex(&mut host);
        s.set_mode(GameMode::Survival);
        s.inventory = Default::default();
        s.inventory.slots[0] = Some(saver);
        s.vitals.damage(hit, Cause::FALL, false);
        assert!(s.totem_saves(0));
        send(&mut host, &mut guest);
        guest.tick_views();
        assert_eq!(guest.view.activation.unwrap().stack, saver, "a guest's");
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// A server tick with the land around everyone loading, and what `guests`
/// make of it.
fn step(host: &mut Game, guests: &mut [&mut Game]) {
    host.poll_lan();
    let mut centers = host.agents.chunk_loading_positions(&host.gamerules);
    centers.push(host.session.player.pos);
    host.world.set_player_centers(&centers);
    host.world.update_background();
    host.tick();
    host.send_lan_state();
    for guest in guests {
        guest.poll_lan();
        if guest.lan.ready {
            guest.tick_lan_client();
        }
        assert!(guest.lan.lost.is_none(), "{:?}", guest.lan.lost);
    }
    std::thread::sleep(Duration::from_millis(5));
}

#[track_caller]
fn until(host: &mut Game, guests: &mut [&mut Game], what: &str, mut done: impl FnMut(&mut Game) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done(host) {
        assert!(Instant::now() < end, "{what}");
        step(host, guests);
    }
}

const AT: DVec3 = DVec3::new(8.5, 200.0, 8.5);
const THERE: DVec3 = DVec3::new(20.5, 100.0, 20.5);

/// Everyone in the air of the Overworld.
fn above(host: &mut Game, guests: &mut [&mut Game]) {
    host.gamerules.set("spawn_mobs", "false").unwrap();
    host.session.set_mode(GameMode::Creative);
    (host.session.player.pos, host.session.player.flying) = (AT, true);
    host.arrival = None;
    host.placed = true;
    for bot in host.agents.players.values_mut() {
        bot.agent.session.set_mode(GameMode::Spectator);
        bot.agent.session.player.pos = AT + DVec3::X * 3.0;
    }
    until(host, guests, "the land loads", |g| g.world.column_loaded(8, 8));
}

fn is_in(host: &Game, name: &str, d: Dimension) -> bool {
    match host.place_of(name) {
        Some(Place::Here) => host.dimension == d,
        Some(Place::Level(i)) => host.levels[i].dimension == d,
        _ => false,
    }
}

fn session<'a>(host: &'a Game, name: &str) -> &'a voxelcraft::session::PlayerSession {
    let bots = host.all_profiles();
    &bots.into_iter().find(|b| b.0 == name).unwrap().1.agent.session
}

/// `Entity.teleportSpectators`: who sees through a player goes with it to
/// another level, comes out where it does and lets go there.
#[test]
fn a_spectator_goes_along_to_another_level() {
    let (dir, mut host, mut guest) = desktop("along-host");
    above(&mut host, &mut [&mut guest]);
    host.run_console_command("spectate Host Alex");
    let host_camera = Some(Camera::Player(PlayerId::HOST));
    step(&mut host, &mut [&mut guest]);
    assert_eq!(session(&host, GUEST).camera, host_camera);

    host.run_console_command("execute in the_nether run tp Host 20.5 100 20.5 45 10");
    until(&mut host, &mut [&mut guest], "Alex follows the host", |g| {
        if g.arrival.is_some() {
            assert_eq!(session(g, GUEST).camera, host_camera, "watches until the host is there");
            assert_eq!(session(g, GUEST).player.pos, AT, "and stays where the host left");
        }
        is_in(g, GUEST, Dimension::Nether)
    });
    assert_eq!(host.dimension, Dimension::Nether);
    let s = session(&host, GUEST);
    assert!(s.camera.is_none() && s.player.spectated_eye.is_none(), "lets go there");
    assert!(s.player.pos.distance(host.session.player.pos) < 1.0, "{} by the host", s.player.pos);
    assert!((s.player.yaw - host.session.player.yaw).abs() < 1e-3, "looking the same way");
    until(&mut host, &mut [&mut guest], "its client is there too", |_| true);
    let end = Instant::now() + Duration::from_secs(30);
    while !(guest.lan.ready && guest.dimension == Dimension::Nether) {
        assert!(Instant::now() < end, "its client is there too");
        step(&mut host, &mut [&mut guest]);
    }
    assert!(guest.session.camera.is_none());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// The same when a guest is watched, by a guest and by the host; and when
/// the one watched dies nobody goes anywhere (`Entity.isAlive`).
#[test]
fn spectators_of_a_guest_go_along_and_let_go_when_it_dies() {
    let (dir, mut host, mut guest) = desktop("along-guest");
    let mut bo = join(&dir, &mut host, "Bo");
    let id = host.agents.players["Bo"].id;
    above(&mut host, &mut [&mut guest, &mut bo]);
    let s = &mut host.agents.players.get_mut("Bo").unwrap().agent.session;
    s.set_mode(GameMode::Creative);
    s.player.flying = true;
    host.session.set_mode(GameMode::Spectator);
    host.run_console_command("spectate Bo Alex");
    host.run_console_command("spectate Bo Host");
    step(&mut host, &mut [&mut guest, &mut bo]);
    assert_eq!(session(&host, GUEST).camera, Some(Camera::Player(id)));
    assert_eq!(host.session.camera, Some(Camera::Player(id)));

    host.run_console_command("execute in the_nether run tp Bo 20.5 100 20.5");
    until(&mut host, &mut [&mut guest, &mut bo], "both follow Bo", |g| {
        g.dimension == Dimension::Nether && g.arrival.is_none() && is_in(g, GUEST, Dimension::Nether)
    });
    assert!(is_in(&host, "Bo", Dimension::Nether));
    assert!(host.session.camera.is_none() && session(&host, GUEST).camera.is_none());
    assert!(host.session.player.pos.distance(THERE) < 2.0, "{}", host.session.player.pos);
    assert!(session(&host, GUEST).player.pos.distance(THERE) < 2.0);

    host.run_console_command("spectate Bo Alex");
    host.run_console_command("spectate Bo Host");
    step(&mut host, &mut [&mut guest, &mut bo]);
    assert_eq!(session(&host, GUEST).camera, Some(Camera::Player(id)));
    host.run_console_command("kill Bo");
    step(&mut host, &mut [&mut guest, &mut bo]);
    assert!(session(&host, "Bo").vitals.is_dead());
    step(&mut host, &mut [&mut guest, &mut bo]);
    assert!(session(&host, GUEST).camera.is_none() && host.session.camera.is_none(), "the dead aren't watched");
    assert!(is_in(&host, GUEST, Dimension::Nether));
    drop((host, guest, bo));
    let _ = std::fs::remove_dir_all(dir);
}

/// Stacks may carry 32 KiB of their own components: what others hold and
/// wear, and what waits on their cooldowns, still leaves room for a
/// guest's snapshot.
#[test]
fn stacks_with_long_components_leave_room_for_the_snapshot() {
    let (dir, mut host, mut guest) = pair("seam-long");
    let long = |i: usize| {
        let group = format!("a:{i}{}", "x".repeat(31_000));
        parse(&format!("diamond_sword[use_cooldown={{seconds:60,cooldown_group:\"{group}\"}},item_model=\"stick\"]"))
            .unwrap()
    };
    for (n, name) in ["Bo", "Cy"].into_iter().enumerate() {
        let mut agent = voxelcraft::agent::Agent::new(host.session.player.pos);
        agent.session.inventory = Default::default();
        agent.session.inventory.slots[0] = Some(long(n * 6));
        agent.session.inventory.offhand = Some(long(n * 6 + 1));
        for (i, piece) in agent.session.inventory.armor.iter_mut().enumerate() {
            *piece = Some(long(n * 6 + 2 + i));
        }
        host.agents.insert(name.into(), agent);
        host.agents.players.get_mut(name).unwrap().active = true;
    }
    send(&mut host, &mut guest);
    for name in ["Bo", "Cy"] {
        let s = &guest.agents.players[name].agent.session;
        let held = s.inventory.get(0).unwrap_or_else(|| panic!("{name} holds a sword"));
        assert_eq!(held.item, Item::tool(ToolKind::Sword, Tier::Diamond));
        let model = held.extra.and_then(|e| e.get().item_model.as_deref());
        assert_eq!(model, Some("minecraft:stick"), "drawn as it is");
        assert!(s.inventory.armor.iter().all(Option::is_some) && s.inventory.offhand.is_some());
    }

    // Nine wands wait, each on a group of its own, and more of each do.
    let s = alex(&mut host);
    for i in 0..9 {
        s.vitals.cooldowns.start(&long(i), 1200);
    }
    send(&mut host, &mut guest);
    for i in 0..9 {
        assert!(guest.session.vitals.cooldowns.on(&long(i)), "wand {i} waits on the guest's screen");
    }
    assert!(!guest.session.vitals.cooldowns.on(&long(9)));
    settle(&mut host, &mut guest);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ClientLevel.tickEntities` skips what is frozen: a chicken in the air
/// and guardians hold still on a guest's screen while the game does, move
/// for a `/tick step` and go on with the game.
#[test]
fn a_frozen_games_mobs_hold_still_for_a_guest() {
    let (dir, mut host, mut guest) = pair("seam-frozen");
    let at = host.session.player.pos + DVec3::Y * 40.0;
    alex(&mut host).player.pos = at;
    host.mobs.entities.mobs = [MobKind::Chicken, MobKind::Guardian, MobKind::ElderGuardian, MobKind::Horse]
        .into_iter()
        .enumerate()
        .map(|(i, kind)| Mob::new(kind, at + DVec3::X * (4.0 * i as f64 + 4.0), 0.0))
        .collect();
    host.mobs.entities.ensure_mob_ids();
    fn all(g: &Game) -> Vec<(u32, voxelcraft::entity::mob_anim::Anim)> {
        g.mobs.entities.mobs.iter().map(|m| (m.tick_count, m.anim)).collect()
    }
    /// The mobs' own tick on the host, as `Mob::update` counts it.
    fn tick(host: &mut Game) {
        for m in &mut host.mobs.entities.mobs {
            m.animate_replica(0.05);
        }
    }
    for _ in 0..5 {
        tick(&mut host);
        send(&mut host, &mut guest);
    }
    let running = all(&guest);
    tick(&mut host);
    send(&mut host, &mut guest);
    let flying = all(&guest);
    assert!((0..3).all(|i| flying[i].1 != running[i].1), "each moves while the game runs");

    host.run_console_command("tick freeze");
    // The guest hears of it with the next snapshot, and counts in ticks.
    for _ in 0..2 {
        send(&mut host, &mut guest);
        guest.tick_lan_client();
    }
    assert!(guest.tick_rate.frozen());
    let still = all(&guest);
    for _ in 0..4 {
        send(&mut host, &mut guest);
        guest.tick_lan_client();
        assert_eq!(all(&guest), still);
    }
    // `/tick step`: what the host's mobs did, the guest's do.
    tick(&mut host);
    send(&mut host, &mut guest);
    let stepped = all(&guest);
    assert!((0..3).all(|i| stepped[i].1 != still[i].1 && stepped[i].0 == still[i].0 + 1));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `getGameTimeDeltaPartialTick` is 1 for what is frozen: the host's screen
/// draws it where it stands, not on its way there again and again.
#[test]
fn a_frozen_games_mobs_are_drawn_where_they_stand() {
    let (dir, mut host, mut guest) = desktop("frozen-host");
    above(&mut host, &mut [&mut guest]);
    host.mobs.entities.mobs = vec![Mob::new(MobKind::Chicken, AT + DVec3::X * 2.0, 0.0)];
    for _ in 0..3 {
        step(&mut host, &mut [&mut guest]);
    }
    let m = &host.mobs.entities.mobs[0];
    let at = m.pos;
    assert!(m.previous_pos.y > at.y, "it falls");
    host.run_console_command("tick freeze");
    for _ in 0..2 {
        step(&mut host, &mut [&mut guest]);
    }
    let m = &host.mobs.entities.mobs[0];
    assert_eq!((m.previous_pos, m.pos), (at, at));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
