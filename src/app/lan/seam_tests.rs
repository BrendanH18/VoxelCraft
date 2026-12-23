//! v1.14: what the milestone's tracks need of each other over LAN, with a
//! guest's windowless game joined to its host over a socket.

use super::appearance_tests::{join, pair, send, settle};
use super::*;
use crate::app::guest_travel::Place;
use crate::entity::model::PlayerPose;
use crate::entity::{Mob, PlayerId};
use crate::item::{Item, Tier, ToolKind};
use crate::world::block::Facing;
use crate::world::terrain::Dimension;
use voxelcraft::agent::item_argument::parse;
use voxelcraft::commands::riding::Camera;
use voxelcraft::content::item_use::UseAnimation;
use voxelcraft::simulation::damage::Cause;

const GUEST: &str = "Alex";

/// A host that plays, as on the desktop, and Alex, its guest.
fn desktop(test: &str) -> (PathBuf, Game, Game) {
    let (dir, mut host, guest) = pair(&format!("seam-{test}"));
    host.server = None;
    host.lan.profile = "Host".into();
    (dir, host, guest)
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
                host.session.start_blocking(0);
                host.session.tick_blocking(0, true);
            } else {
                host.session.tick_consumption_either(0, true, &mut host.mobs.entities).unwrap();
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
        host.session.tick_consumption_either(0, false, &mut host.mobs.entities).unwrap();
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
