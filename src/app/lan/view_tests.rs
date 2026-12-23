//! v1.14 Track 7: a guest's own view against its host's snapshots, with the
//! guest's windowless game joined over a socket.

use super::appearance_tests::{pair, settle};
use super::*;
use crate::item::{Item, Tier, ToolKind};

const GUEST: &str = "Alex";

fn session(host: &mut Game) -> &mut voxelcraft::session::PlayerSession {
    &mut host.agents.players.get_mut(GUEST).unwrap().agent.session
}

/// Waits for the ground under `at`.
fn load_land(host: &mut Game, at: IVec3) {
    let until = Instant::now() + Duration::from_secs(60);
    while !host.world.column_loaded(at.x, at.z) {
        assert!(Instant::now() < until, "the land loads");
        host.world.set_player_centers(&[at.as_dvec3()]);
        host.world.update_background();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn popping(guest: &Game) -> Vec<usize> {
    (0..10).filter(|&i| guest.view.pops.ticks[i] > 0).collect()
}

/// Java's client is sent the whole inventory and no entity event when it
/// joins or arrives in a level (`initializeContents`): nothing pops, and a
/// totem used before doesn't spin up. What comes after does both.
#[test]
fn what_a_guest_had_before_it_joined_doesnt_arrive_again() {
    let (dir, mut host, mut guest) = pair("view-join");
    let s = session(&mut host);
    s.inventory = Default::default();
    s.inventory.slots[0] = Some(Stack::new(Item::STICK, 5));
    s.vitals.totems_used = 2;
    // The guest ticks while it waits for its first snapshot.
    assert!(!guest.lan.ready);
    guest.tick_views();
    guest.tick_views();
    settle(&mut host, &mut guest);
    assert!(guest.lan.ready && guest.session.inventory.slots[0].is_some());
    guest.tick_views();
    assert_eq!(popping(&guest), Vec::<usize>::new());
    assert!(guest.view.activation.is_none(), "no totem was used here");

    let s = session(&mut host);
    s.inventory.slots[0] = Some(Stack::new(Item::STICK, 6));
    s.vitals.totems_used += 1;
    settle(&mut host, &mut guest);
    guest.tick_views();
    assert_eq!(popping(&guest), [0]);
    assert!(guest.view.activation.is_some());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Minecraft.startUseItem`: the hand that raises a shield doesn't swing,
/// whichever it is; a block the main hand places does.
#[test]
fn a_guests_arm_stays_still_as_it_raises_a_shield() {
    let (dir, mut host, mut guest) = pair("view-shield");
    settle(&mut host, &mut guest);
    let sword = Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1));
    let shield = Some(Stack::new(Item::SHIELD, 1));
    for (main, off, swings) in [
        (shield, None, false),
        (sword, shield, false),
        (None, shield, false),
        (sword, None, true),
        (Some(Stack::new(Block::STONE, 1)), shield, true),
    ] {
        guest.session.inventory = Default::default();
        guest.session.inventory.slots[0] = main;
        guest.session.inventory.offhand = off;
        guest.body.actions.selected = 0;
        guest.hand = Default::default();
        guest.use_button(true);
        assert_eq!(guest.hand.swing_time().is_some(), swings, "{main:?} {off:?}");
        guest.use_button(false);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `LivingEntityRenderer.shouldShowName`: F1 hides names with the HUD, but
/// a team's follow the team's rule alone.
#[test]
fn names_go_with_the_hud_unless_a_team_shows_them() {
    let (mut game, dir) = crate::app::server::tests::open_test_server("view-names");
    let shown = |game: &Game| [GUEST, "Bo"].map(|name| game.name_tag("Sam", name).is_some());
    for line in ["team add red", "team join red Bo"] {
        game.run_console_command(line);
    }
    assert_eq!(shown(&game), [true, true]);
    game.show_hud = false;
    assert_eq!(shown(&game), [false, true]);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// v1.14 leftovers: `ServerPlayerGameMode.useItemOn` and the client's
/// `MultiPlayerGameMode.performUseItemOn` ask the same: a sneaking guest with
/// both hands empty opens the chest, with a swing; with something in either
/// it doesn't.
#[test]
fn a_sneaking_guest_opens_a_chest_with_empty_hands() {
    let (dir, mut host, mut guest) = pair("view-sneak");
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    let sneak = guest.settings.keys.get(crate::app::keys::Action::Sneak);
    guest.keys.insert(sneak);
    // A floor and a chest at eye height, two cells ahead, in open air.
    let feet = IVec3::new(8, 200, 8);
    session(&mut host).player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    load_land(&mut host, feet);
    for x in -1..=3 {
        for z in -1..=1 {
            assert!(host.world.set_block(feet + IVec3::new(x, -1, z), Block::STONE));
        }
    }
    host.world.set_block(feet + IVec3::new(2, 1, 0), Block::CHEST);
    let shield = Some(Stack::new(Item::SHIELD, 1));
    let stick = Some(Stack::new(Item::STICK, 1));
    for (main, off, opens) in [(stick, None, false), (None, shield, false), (None, stick, false), (None, None, true)] {
        let s = session(&mut host);
        s.inventory = Default::default();
        (s.inventory.slots[0], s.inventory.offhand) = (main, off);
        s.player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        s.player.vel = DVec3::ZERO;
        settle(&mut host, &mut guest);
        guest.body.actions.selected = 0;
        (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
        // The host hears that it sneaks first.
        guest.tick_lan_client();
        settle(&mut host, &mut guest);
        host.drive_lan(0.05);
        host.tick_agents();
        settle(&mut host, &mut guest);
        assert!(session(&mut host).player.sneaking);
        guest.hand = Default::default();
        guest.use_button(true);
        assert_eq!(guest.hand.swing_time().is_some(), off != shield, "{main:?} {off:?}");
        settle(&mut host, &mut guest);
        host.drive_lan(0.05);
        settle(&mut host, &mut guest);
        assert_eq!(guest.inventory_open, opens, "{main:?} {off:?}");
        assert_eq!(session(&mut host).shield_raised(), off == shield, "{main:?} {off:?}");
        guest.use_button(false);
        settle(&mut host, &mut guest);
        host.drive_lan(0.05);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// v1.14 leftovers: a guest sees the host's water take the lever, and sand
/// fall and break on a rail.
#[test]
fn a_guest_sees_what_is_washed_away_and_what_breaks() {
    let (dir, mut host, mut guest) = pair("view-washed");
    let feet = IVec3::new(8, 200, 8);
    session(&mut host).player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    load_land(&mut host, feet);
    let lever = voxelcraft::world::redstone_blocks::lever(0, false);
    let (washed, rail) = (feet + IVec3::X * 3, feet - IVec3::X * 2);
    for x in -4..=4 {
        for z in -4..=4 {
            host.world.set_block(feet + IVec3::new(x, -1, z), Block::STONE);
        }
    }
    host.world.set_block(washed, lever);
    host.world.set_block(rail, Block::RAIL);
    settle(&mut host, &mut guest);
    assert_eq!((guest.world.get_block(washed), guest.world.get_block(rail)), (Some(lever), Some(Block::RAIL)));

    // Water runs to the nearest edge of the floor, over the lever.
    host.world.set_block(washed - IVec3::X, Block::WATER);
    host.world.set_block(rail + IVec3::Y * 3, Block::SAND);
    settle(&mut host, &mut guest);
    assert_eq!(guest.world.falling_blocks().len(), 1);
    // The new land's own water has its turns too.
    for _ in 0..400 {
        host.world.tick_fluids(0.25);
        if host.world.get_block(washed) != Some(lever) {
            break;
        }
    }
    for _ in 0..20 {
        host.world.tick_falling(0.05);
    }
    assert!(host.world.get_block(washed).is_some_and(Block::is_water));
    let dropped_at = |p: IVec3| host.world.drops.iter().filter(|(at, _)| *at == p).count();
    assert_eq!((dropped_at(washed), dropped_at(rail)), (1, 1));
    settle(&mut host, &mut guest);
    assert!(guest.world.get_block(washed).unwrap().is_water());
    assert_eq!(guest.world.get_block(rail), Some(Block::RAIL));
    assert!(guest.world.falling_blocks().is_empty());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
