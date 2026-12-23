//! v1.14 Track 7: a guest's own view against its host's snapshots, with the
//! guest's windowless game joined over a socket.

use super::appearance_tests::{pair, send, settle};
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

/// `LivingEntityRenderer.extractNameTags`: `/attribute` sets how far off a
/// player's name, the score under it and a mob's name show, for the host
/// and for a guest who looks at them, and a reset takes it back.
#[test]
fn an_attribute_moves_where_a_name_shows() {
    use crate::entity::MobKind;
    use voxelcraft::entity::attributes::NAME_DISTANCES;

    let (dir, mut host, mut guest) = pair("view-name-distance");
    host.virtual_pad("none");
    let seat = host.agents.players.keys().find(|n| *n != GUEST).expect("the seat's player").clone();
    let at = host.agents.players[GUEST].agent.session.player.pos;
    host.mobs.entities.mobs.clear();
    host.mobs.entities.spawn(MobKind::Pig, at + DVec3::X * 4.0);
    host.mobs.entities.ensure_mob_ids();
    let seen = |host: &mut Game, guest: &mut Game| {
        // A mob's look goes out now and then, not with every snapshot.
        for _ in 0..25 {
            send(host, guest);
        }
        let far = |g: &Game, viewer: &str| g.name_tag(viewer, &seat).expect("a name").distances;
        let pig = guest.mobs.entities.mobs.iter().find(|m| m.kind == MobKind::Pig).expect("the pig");
        (far(host, "Sam"), far(guest, GUEST), pig.attributes.as_ref().and_then(|a| a.name_distances()[0]))
    };
    assert_eq!(seen(&mut host, &mut guest), (NAME_DISTANCES, NAME_DISTANCES, None));
    for line in [
        &format!("attribute {seat} name_tag_distance base set 20"),
        &format!("attribute {seat} below_name_distance base set 40"),
        "attribute @e[type=pig,limit=1] name_tag_distance base set 3",
    ] {
        host.run_console_command(line);
    }
    assert_eq!(seen(&mut host, &mut guest), ([20.0, 40.0], [20.0, 40.0], Some(3.0)));
    for (who, id) in
        [(&*seat, "name_tag_distance"), (&*seat, "below_name_distance"), ("@e[type=pig,limit=1]", "name_tag_distance")]
    {
        host.run_console_command(&format!("attribute {who} {id} base reset"));
    }
    assert_eq!(seen(&mut host, &mut guest), (NAME_DISTANCES, NAME_DISTANCES, None));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
