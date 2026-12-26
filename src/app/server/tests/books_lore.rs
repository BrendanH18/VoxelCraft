//! Exercise the actual guest use button with the peer list temporarily
//! removed during dispatch. No command is run as the guest to read a book.

use super::*;
use glam::{DVec3, IVec3};
use voxelcraft::agent::item_argument;
use voxelcraft::content::books;
use voxelcraft::inventory::Stack;
use voxelcraft::lan::Input;
use voxelcraft::world::block::Block;

fn fresh() -> Stack {
    item_argument::parse(
        r#"written_book[written_book_content={title:"Reader",author:"A",
        pages:[{selector:"@s",bold:true},{score:{name:"*",objective:"points"}},{selector:"@a"}]}]"#,
    )
    .unwrap()
}

fn read(game: &Game) -> Stack {
    game.agents.players["Alex"].agent.session.inventory.slots[0].unwrap()
}

fn press(game: &mut Game, alex: &mut Connection, done: impl Fn(&Game) -> bool) {
    alex.send(Packet::Input(Input { sequence: 1, ..Default::default() })).unwrap();
    alex.send(Packet::Command("use_down".into())).unwrap();
    alex.send(Packet::Command("use_up".into())).unwrap();
    alex.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        game.poll_lan();
        game.drive_lan(0.05);
        if done(game) {
            return;
        }
        assert!(Instant::now() < deadline, "Alex's use button was not handled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn read_hand(game: &mut Game, alex: &mut Connection) -> Stack {
    let player = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
    player.inventory.slots[0] = Some(fresh());
    player.player.pos = DVec3::new(4.5, 210.0, 4.5);
    press(game, alex, |g| books::written(&read(g)).unwrap().resolved);
    read(game)
}

#[test]
fn dedicated_book_guest_uses_their_own_level_and_saves_the_frozen_result() {
    let (mut game, dir) = open_test_server("dedicated-book");
    let mut alex = join_alex(&mut game);
    game.run_console_command("scoreboard objectives add points dummy");
    game.run_console_command("scoreboard players set Alex points 27");
    let first = read_hand(&mut game, &mut alex);
    let denied = books::written(&first).unwrap();
    assert!(denied.pages[0].contains("@s") && denied.pages[2].contains("@a"));
    assert_eq!(denied.pages[1], "27");
    game.run_console_command("op Alex");
    let second = read_hand(&mut game, &mut alex);
    let allowed = books::written(&second).unwrap();
    for i in [0, 2] {
        let text = voxelcraft::text::read_styled_line(&allowed.pages[i]).unwrap();
        assert_eq!(text.as_str(), "Alex", "a dedicated server has no implicit host");
    }
    // The actual bytes on the guest connection must include the resolved
    // stack before the host asks the guest to display it.
    let expected = voxelcraft::inventory::stack_to_string(Some(second));
    let mut inventory = Vec::new();
    let mut received = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    'open: loop {
        game.send_lan_state();
        for packet in alex.poll().unwrap() {
            match packet {
                Packet::InventoryPart { last, bytes } => {
                    inventory.extend(bytes);
                    if last {
                        received |= std::str::from_utf8(&inventory).unwrap().contains(&expected);
                        inventory.clear();
                    }
                }
                Packet::State(v) if v["book_open"]["slot"] == 0 => {
                    assert!(received, "book opened before the right inventory arrived");
                    break 'open;
                }
                _ => {}
            }
        }
        assert!(Instant::now() < deadline, "guest never received an open request");
        std::thread::sleep(Duration::from_millis(5));
    }
    game.run_console_command("scoreboard players set Alex points 42");
    assert!(game.stop_server());
    drop(game);
    let mut game = start_test_server(&dir);
    let _alex = join_alex(&mut game);
    assert_eq!(read(&game), second);
    game.resolve_book_use(Some("Alex"), voxelcraft::session::interact::Used::OpenBook { slot: 0 });
    assert_eq!(read(&game), second);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn integrated_book_guest_follows_lan_access_and_host_uses_the_host_profile() {
    let (mut game, dir) = open_test_server("lan-book");
    game.server = None;
    game.lan.profile = "Host".into();
    let mut alex = join_alex(&mut game);
    game.set_allow_commands(true);
    game.agents.cheats = true;
    game.lan.cheats = false;
    let first = read_hand(&mut game, &mut alex);
    assert!(books::written(&first).unwrap().pages[0].contains("@s"));
    game.agents.cheats = false;
    game.lan.cheats = true;
    let second = read_hand(&mut game, &mut alex);
    let allowed = books::written(&second).unwrap();
    assert_eq!(voxelcraft::text::read_styled_line(&allowed.pages[0]).unwrap().as_str(), "Alex");
    assert_eq!(voxelcraft::text::read_styled_line(&allowed.pages[2]).unwrap().as_str(), "Host, Alex");
    game.session.inventory.slots[0] = Some(fresh());
    game.resolve_book_use(None, voxelcraft::session::interact::Used::OpenBook { slot: 0 });
    let host = books::written(&game.session.inventory.slots[0].unwrap()).unwrap();
    assert_eq!(voxelcraft::text::read_styled_line(&host.pages[0]).unwrap().as_str(), "Host");
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dedicated_guest_places_and_reads_a_lectern_via_the_authority() {
    let (mut game, dir) = open_test_server("lectern-book");
    let mut alex = join_alex(&mut game);
    let pos = IVec3::new(7, 146, 4);
    game.server.as_mut().unwrap().config.spawn_protection = 0;
    game.world.load_test_column(glam::IVec2::ZERO, 0);
    game.world.set_block(pos, Block(voxelcraft::world::workstations::LECTERN_BASE));
    let player = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
    player.player.pos = DVec3::new(4.5, 145.0, 4.5);
    player.inventory.slots[0] = Some(fresh());
    press(&mut game, &mut alex, |game| game.world.lectern_at(pos).is_some());
    let stack = game.world.lectern_at(pos).unwrap().book;
    let placed = books::written(&stack).unwrap();
    assert!(placed.resolved);
    assert_eq!(voxelcraft::text::read_styled_line(&placed.pages[0]).unwrap().as_str(), "");
    assert_eq!(voxelcraft::text::read_styled_line(&placed.pages[2]).unwrap().as_str(), "Alex");
    game.world.set_lectern_page(pos, 2);
    press(&mut game, &mut alex, |game| {
        game.agents.players["Alex"].agent.session.stats.get(voxelcraft::session::stats::Custom::InteractWithLectern) > 0
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    'wait: loop {
        game.send_lan_state();
        for packet in alex.poll().unwrap() {
            if let Packet::LecternPage { pos: received, open, page, count, text } = packet {
                assert_eq!((received, open, page, count), (pos, true, 2, 3));
                assert_eq!(text, placed.pages[2]);
                break 'wait;
            }
        }
        assert!(Instant::now() < deadline, "no lectern reply");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Recheck spawn protection between ticks. The server can promote
    // Alex after the last tick but before the page packet.
    game.world_spawn = pos;
    game.server.as_mut().unwrap().config.spawn_protection = 16;
    game.run_console_command("op Admin");
    game.tick_agents();
    assert!(game.agents.players["Alex"].agent.session.spawn_protects(pos));
    game.run_console_command("op Alex");
    // Turn a page, then take the very same frozen book back into the
    // inventory. Neither request reopens the menu.
    for (action, count) in [("page 1", 3), ("take", 0)] {
        alex.send(Packet::Command(format!("lectern 7 146 4 {action}"))).unwrap();
        alex.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        'change: loop {
            game.poll_lan();
            game.send_lan_state();
            for packet in alex.poll().unwrap() {
                if let Packet::LecternPage { pos: p, open, page, count: n, text } = packet {
                    assert_eq!((p, open, n), (pos, false, count));
                    if n != 0 {
                        assert_eq!((page, text.as_str()), (1, placed.pages[1].as_str()));
                    }
                    break 'change;
                }
            }
            assert!(Instant::now() < deadline, "no update after {action}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(game.world.lectern_at(pos).is_none());
    assert!(game.agents.players["Alex"].agent.session.inventory.slots.contains(&Some(stack)));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn split_offhand_and_cli_use_bind_their_own_profiles() {
    use crate::app::hands::Request;
    use std::io::{BufReader, Write};
    use std::net::TcpStream;
    use voxelcraft::session::interact::Used;

    let (mut game, dir) = open_test_server("local-readers");
    game.server = None;
    game.set_allow_commands(true);
    game.agents.cheats = true;
    game.lan.cheats = false;
    let spawn = DVec3::new(4.5, 210.0, 4.5);
    game.session.player.pos = spawn;
    game.session.inventory.slots[0] = None;
    game.session.inventory.offhand = Some(fresh());
    game.virtual_pad("play");
    let (_, requests) = game.agent_hands("Player2", &mut Default::default(), |h| h.use_button(true)).unwrap();
    assert!(
        requests.iter().any(|r| matches!(r, Request::Open(Used::OpenBook { slot: voxelcraft::inventory::OFFHAND })))
    );
    let pad = game.agents.players["Player2"].agent.session.inventory.offhand.unwrap();
    let read = books::written(&pad).unwrap();
    assert!(read.resolved);
    assert_eq!(voxelcraft::text::read_styled_line(&read.pages[0]).unwrap().as_str(), "Player2");
    assert!(!books::written(&game.session.inventory.offhand.unwrap()).unwrap().resolved);

    let mut agent = voxelcraft::agent::Agent::new(spawn + DVec3::Z * 3.0);
    agent.session.inventory.slots[agent.selected] = Some(fresh());
    game.agents.insert("Scribe".into(), agent);
    let control = voxelcraft::control::Host::bind("127.0.0.1:0".parse().unwrap(), None).unwrap();
    let mut client = TcpStream::connect(control.address).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    game.agents.host = Some(control);
    writeln!(
        client,
        "{}",
        serde_json::json!({"version":voxelcraft::control::VERSION,"player":"Scribe","command":"place"})
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        game.poll_agents();
        let agent = &game.agents.players["Scribe"].agent;
        if agent.session.inventory.slots[agent.selected].as_ref().and_then(books::written).is_some_and(|b| b.resolved) {
            let book = books::written(&agent.session.inventory.slots[agent.selected].unwrap()).unwrap();
            assert_eq!(voxelcraft::text::read_styled_line(&book.pages[0]).unwrap().as_str(), "Scribe");
            break;
        }
        assert!(Instant::now() < deadline, "CLI book wasn't resolved");
        std::thread::sleep(Duration::from_millis(5));
    }
    let reply = voxelcraft::control::read_response(&mut BufReader::new(client)).unwrap().unwrap();
    assert_eq!(serde_json::from_str::<serde_json::Value>(&reply).unwrap()["ok"], true);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
