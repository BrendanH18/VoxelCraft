//! v1.14 Track 7: a guest's own view against its host's snapshots, with the
//! guest's windowless game joined over a socket.

use super::appearance_tests::{pair, settle};
use super::*;
use crate::item::{Item, Tier, ToolKind};

const GUEST: &str = "Alex";

fn session(host: &mut Game) -> &mut voxelcraft::session::PlayerSession {
    &mut host.agents.players.get_mut(GUEST).unwrap().agent.session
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

/// Level event 1010 reaches everyone within 64 blocks of the jukebox
/// (`LevelEventHandler.playJukeboxSong`, `Hud.setNowPlaying`).
#[test]
fn a_guest_near_a_jukebox_sees_what_it_plays() {
    use crate::world::jukebox::{JUKEBOX, disc};
    let (dir, mut host, mut guest) = pair("view-record");
    let cell = glam::IVec3::new(8, 64, 8);
    host.world.load_test_column(glam::IVec2::ZERO, 63);
    let mut play = |away: f64| {
        host.world.set_block(cell, Block::AIR);
        assert!(host.world.set_block(cell, JUKEBOX));
        session(&mut host).player.pos = cell.as_dvec3() + DVec3::X * away;
        guest.view.bar.take();
        assert!(host.world.insert_disc(cell, Stack::new(disc(1), 1)));
        host.play_notes();
        settle(&mut host, &mut guest);
        guest.view.bar.shown(0.0).map(|(text, colour)| (text.to_string(), colour[..3] == [1.0; 3]))
    };
    let (line, white) = play(3.0).expect("a line");
    assert!(line.starts_with("Now Playing: "), "{line}");
    assert!(!white, "it runs through the colours");
    assert_eq!(play(70.0), None);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ClientPacketListener.findTotem`: the stack that saved the player spins
/// up, whatever it is.
#[test]
fn a_guest_sees_the_stack_that_saved_it() {
    let (dir, mut host, mut guest) = pair("view-saved");
    let stick = Stack::new(Item::STICK, 1).with_own("death_protection", Some(&json!({}))).unwrap();
    for stack in [stick, Stack::new(Item::TOTEM_OF_UNDYING, 1)] {
        session(&mut host).vitals.respawn();
        settle(&mut host, &mut guest);
        guest.tick_views();
        let agent = &mut host.agents.players.get_mut(GUEST).unwrap().agent;
        agent.set_mode(GameMode::Survival);
        agent.session.inventory.offhand = Some(stack);
        agent.session.vitals.damage(100.0, "was slain by a zombie", false);
        assert!(agent.session.totem_saves(0));
        guest.view.activation = None;
        settle(&mut host, &mut guest);
        guest.tick_views();
        assert_eq!(guest.view.activation.map(|a| a.stack.item), Some(stack.item));
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
