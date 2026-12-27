use glam::{DVec3, IVec3};
use std::sync::Arc;
use std::time::{Duration, Instant};
use voxelcraft::lan::{Connection, GAME_VERSION, PROTOCOL, Packet, headless::HeadlessHost};
use voxelcraft::rules::GameMode;
use voxelcraft::world::{World, block::Block, chunk::ChunkData, terrain::Generator};

fn fixture() -> HeadlessHost {
    let mut chunk = ChunkData::Uniform(Block::AIR);
    for z in 0..32 {
        for x in 0..32 {
            chunk.set(x, 22, z, Block::STONE);
        }
    }
    chunk.set(3, 24, 0, Block::STONE);
    // Extended states must survive the same wire format as legacy byte states.
    chunk.set(8, 24, 8, Block((voxelcraft::world::block::STATE_CAPACITY - 1) as u16));
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(chunk));
    let world = World::new_headless(Arc::new(Generator::new(12345)), saved, 2);
    HeadlessHost::new("127.0.0.1:0".parse().unwrap(), world, DVec3::new(0.5, 151.0, 0.5), GameMode::Creative).unwrap()
}
fn until(host: &mut HeadlessHost, client: &mut Connection, mut check: impl FnMut(Packet) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        host.step().unwrap();
        for packet in client.poll().unwrap() {
            if check(packet) {
                return;
            }
        }
        assert!(Instant::now() < deadline, "loopback operation timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn the_harness_releases_a_seat_before_reusing_an_id_and_before_travel() {
    use voxelcraft::entity::minecart::CartKind;
    let mut host = fixture();
    let mut first = Connection::connect(host.address(), "Alex").unwrap();
    until(&mut host, &mut first, |p| matches!(p, Packet::Welcome { .. }));
    let id = host.players["Alex"].id;
    let cart = host.entities.spawn_cart(CartKind::Rideable, host.players["Alex"].player.pos);
    host.entities.cart_mut(cart).unwrap().rider = Some(id);
    host.players.get_mut("Alex").unwrap().player.vehicle = Some(cart);
    first.send(Packet::Disconnect("Leaving".into())).unwrap();
    first.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.players.contains_key("Alex") {
        host.step().unwrap();
        assert!(Instant::now() < deadline, "Alex disconnects");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(host.entities.cart(cart).unwrap().rider, None);

    let mut next = Connection::connect(host.address(), "Bo").unwrap();
    until(&mut host, &mut next, |p| matches!(p, Packet::Welcome { .. }));
    assert_eq!(host.players["Bo"].id, id);
    assert_eq!(host.players["Bo"].player.vehicle, None);
    host.entities.cart_mut(cart).unwrap().rider = Some(id);
    host.players.get_mut("Bo").unwrap().player.vehicle = Some(cart);
    next.send(Packet::Command("dimension nether".into())).unwrap();
    until(&mut host, &mut next, |p| matches!(p, Packet::Welcome { dimension, .. } if dimension == "nether"));
    assert_eq!(host.entities.cart(cart).unwrap().rider, None);
    assert_eq!(host.players["Bo"].player.vehicle, None);
}

#[test]
fn a_held_shield_stops_an_anchor_blast_on_the_headless_host() {
    use voxelcraft::agent::Command;
    use voxelcraft::session::{hands::SHIELD_DELAY, stats::Custom};
    use voxelcraft::{inventory::Stack, item::Item, lan::Input, world::utilities::respawn_anchor};

    let mut host = fixture();
    let mut client = Connection::connect(host.address(), "Alex").unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Chunk { pos, .. } if pos == IVec3::new(0, 4, 0)));
    let a = host.players.get_mut("Alex").unwrap();
    a.set_mode(GameMode::Survival);
    a.player.pos = DVec3::new(8.5, 151.0, 8.5);
    a.inventory.slots[1] = Some(Stack::new(Item::SHIELD, 1));
    let anchor = IVec3::new(12, 152, 8);
    assert!(host.world.set_block(anchor, respawn_anchor(1)));
    client.send(Packet::Input(Input { sequence: 1, selected: 1, buttons: 16, ..Default::default() })).unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::State(s) if s["sequence"] == 1));
    for _ in 0..SHIELD_DELAY {
        host.step().unwrap();
    }
    let a = host.players.get_mut("Alex").unwrap();
    assert!(a.blocking());
    a.execute(Command::Place, &mut host.world, &mut host.entities, &[]).unwrap();
    assert_eq!(host.world.get_block(anchor), Some(Block::AIR));
    host.step().unwrap();
    let a = &host.players["Alex"];
    assert_eq!(a.vitals.health, 20.0);
    assert!(a.stats.get(Custom::DamageBlockedByShield) > 200, "the blast would have been lethal");
    assert!(a.inventory.get(1).unwrap().damage > 20);
    assert!(a.player.vel.x < 0.0);
}

#[test]
fn the_first_debug_stick_swing_uses_the_slot_and_aim_in_the_same_packet() {
    use voxelcraft::{inventory::Stack, item::Item, lan::Input};
    let mut host = fixture();
    let mut builder = Connection::connect(host.address(), "Builder").unwrap();
    until(&mut host, &mut builder, |p| matches!(p, Packet::Welcome { .. }));
    let mut other = Connection::connect(host.address(), "Other").unwrap();
    until(&mut host, &mut other, |p| matches!(p, Packet::Welcome { .. }));
    let log = IVec3::new(3, 152, 0);
    assert!(host.world.set_block(log, Block::LOG));
    let tool = Stack::new(Item::DEBUG_STICK, 1);
    let a = host.players.get_mut("Builder").unwrap();
    a.session.operator = true;
    a.player.pos = DVec3::new(0.5, 151., 0.5);
    a.inventory.slots[1] = Some(tool);
    host.players.get_mut("Other").unwrap().player.pos = DVec3::new(2., 151., 0.5);
    let mut input = |host: &mut HeadlessHost, sequence, selected, yaw, buttons| {
        builder.send(Packet::Input(Input { sequence, selected, yaw, buttons, ..Default::default() })).unwrap();
        // Connection::send only queues a frame. The attack path below
        // observes the host directly, without waiting on a client reply.
        builder.flush().unwrap();
        if buttons == 0 {
            until(host, &mut builder, |p| matches!(p, Packet::State(s) if s["sequence"] == sequence));
            return;
        }
        // Read the first swing at the host. Waiting for the reply to
        // cross the socket can repeat the attack with an updated view.
        assert_ne!(host.players["Builder"].player.yaw, yaw);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // Keep both clients draining snapshots and retry a partial
            // nonblocking write without advancing the simulation twice.
            builder.poll().unwrap();
            other.poll().unwrap();
            host.step().unwrap();
            if host.players["Builder"].player.yaw == yaw {
                break;
            }
            assert!(Instant::now() < deadline, "attack did not arrive");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    input(&mut host, 1, 0, std::f32::consts::FRAC_PI_2, 0);
    input(&mut host, 2, 1, 0., 8);
    let a = &host.players["Builder"];
    assert_eq!(a.selected, 1);
    assert_eq!(a.inventory.get(1), Some(tool));
    assert_eq!(a.debug_stick_message, None);

    // Keep facing the other player on release. The first attack back
    // toward a clear log should also use the new aim immediately.
    input(&mut host, 3, 1, 0., 0);
    assert!(host.world.set_block(IVec3::new(0, 152, 3), Block::LOG));
    input(&mut host, 4, 1, std::f32::consts::FRAC_PI_2, 8);
    let a = &host.players["Builder"];
    assert_ne!(a.inventory.get(1), Some(tool));
    assert_eq!(a.debug_stick_message.as_deref(), Some(r#"selected "axis" (y)"#));
    assert_eq!(host.world.get_block(log), Some(Block::LOG));
}

#[test]
fn loopback_handshake_chunk_edit_and_clean_disconnect() {
    let mut host = fixture();
    let start = Instant::now();
    let mut client = Connection::connect(host.address(), "Builder").unwrap();
    let mut welcome = false;
    let mut replica = World::new_remote(Arc::new(Generator::new(12345)), 2);
    until(&mut host, &mut client, |packet| match packet {
        Packet::Welcome { seed, id, .. } => {
            assert_eq!(seed, 12345);
            assert_ne!(id, 0);
            welcome = true;
            false
        }
        Packet::Chunk { pos, data } => {
            replica.receive_chunk(pos, data);
            welcome && replica.get_block(IVec3::new(3, 152, 0)) == Some(Block::STONE)
        }
        _ => false,
    });
    let join = start.elapsed();
    let initial_bytes = client.received_bytes;
    assert_eq!(
        replica.get_block(IVec3::new(8, 152, 8)),
        Some(Block((voxelcraft::world::block::STATE_CAPACITY - 1) as u16))
    );
    let edit_start = Instant::now();
    client.send(Packet::Command("place".into())).unwrap();
    until(&mut host, &mut client, |packet| {
        if let Packet::Chunk { pos, data } = packet {
            replica.receive_chunk(pos, data);
        }
        replica.get_block(IVec3::new(2, 152, 0)) == Some(Block::DIRT)
    });
    assert_eq!(host.world.get_block(IVec3::new(2, 152, 0)), Some(Block::DIRT));
    let edit = edit_start.elapsed();
    // A failed action cannot grant items or alter remote blocks.
    client.send(Packet::Command("setblock 100 152 100 diamond_ore".into())).unwrap();
    until(&mut host, &mut client, |packet| matches!(packet,Packet::Chat(message) if message.contains("disabled")));
    assert_ne!(host.world.get_block(IVec3::new(100, 152, 100)), Some(Block::DIAMOND_ORE));
    let bytes = client.received_bytes;
    host.close();
    let mut closed = false;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !closed && Instant::now() < deadline {
        for packet in client.poll().expect("shutdown reason must precede EOF") {
            if let Packet::Disconnect(reason) = packet {
                assert_eq!(reason, "Server closed");
                closed = true;
            }
        }
        if !closed {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(closed, "server must send the shutdown reason before EOF");
    // Nonblocking TCP can deliver the disconnect frame before its FIN.
    // Keep checking the clean EOF contract after the final packet arrives.
    let eof_deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match client.poll() {
            Err(error) => {
                assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
                break;
            }
            Ok(packets) => assert!(packets.is_empty(), "packets after the shutdown reason"),
        }
        assert!(Instant::now() < eof_deadline, "shutdown EOF did not arrive");
        std::thread::sleep(Duration::from_millis(1));
    }
    eprintln!(
        "LAN loopback: first chunk {:.2} ms / {} bytes, edit {:.2} ms, total {} bytes received / {} sent",
        join.as_secs_f64() * 1000.0,
        initial_bytes,
        edit.as_secs_f64() * 1000.0,
        bytes,
        client.sent_bytes
    );
}
#[test]
fn a_guest_can_use_an_authored_sign_but_cannot_choose_an_edit_or_command() {
    use voxelcraft::agent::PermissionLevel;
    use voxelcraft::commands::{LevelRef, PlayerRef, Server};
    use voxelcraft::entity::PlayerId;
    use voxelcraft::rules::GameRules;
    use voxelcraft::session::PlayerSession;
    use voxelcraft::world::terrain::Dimension;

    let mut host = fixture();
    let pos = IVec3::new(2, 152, 0);
    let mut client = Connection::connect(host.address(), "Builder").unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Chunk { pos, .. } if pos == IVec3::new(0, 4, 0)));
    host.world.set_block(pos - IVec3::Y, Block::STONE);
    let mut author = PlayerSession::new(PlayerId::HOST, DVec3::ZERO);
    let players = vec![PlayerRef { name: "Author".into(), selected: 0, session: &mut author }];
    let levels =
        vec![LevelRef { dimension: Dimension::Overworld, world: &mut host.world, entities: &mut host.entities }];
    let rules = GameRules::default();
    let mut server = Server::new(players, Dimension::Overworld, levels, &rules, 1);
    let reply = server.run(
        0,
        PermissionLevel::Gamemasters,
        r#"setblock 2 152 0 oak_sign[rotation=4]{allow_op_features:true,front_text:{messages:[{text:"Use",click_event:{action:"run_command",command:"tag @s add clicked"}},"","",""]}}"#,
    );
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    client.send(Packet::SignUpdate { serial: 1, lines: std::array::from_fn(|_| "written".into()) }).unwrap();
    client.send(Packet::Command(r#"sign 2 152 0 back ["written"]"#.into())).unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Chat(t) if t.contains("isn't open for editing")));
    assert_eq!(host.world.sign_at(pos).unwrap().1.back.lines[0], "");
    client.send(Packet::Command("place".into())).unwrap();
    client.send(Packet::Command("setblock 2 152 0 air".into())).unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Chat(t) if t.contains("cheats are disabled")));
    assert!(host.players["Builder"].session.tags.has("clicked"));
    assert!(host.world.sign_at(pos).is_some());
    assert!(!host.players["Builder"].session.operator);
}

#[test]
fn loopback_rejects_mismatched_version_without_joining() {
    let mut host = fixture();
    let stream = std::net::TcpStream::connect(host.address()).unwrap();
    let mut client = Connection::new(stream).unwrap();
    client
        .send(Packet::Hello { protocol: PROTOCOL + 1, version: GAME_VERSION.into(), profile: "OldClient".into() })
        .unwrap();
    until(
        &mut host,
        &mut client,
        |packet| matches!(packet,Packet::Disconnect(reason) if reason.contains("Version mismatch")),
    );
    assert!(host.players.is_empty());
}
#[test]
fn two_clients_share_ordered_authoritative_edits() {
    let mut host = fixture();
    let mut a = Connection::connect(host.address(), "A").unwrap();
    let mut b = Connection::connect(host.address(), "B").unwrap();
    until(&mut host, &mut a, |p| matches!(p, Packet::Welcome { .. }));
    until(&mut host, &mut b, |p| matches!(p, Packet::Welcome { .. }));
    a.send(Packet::Command("place".into())).unwrap();
    a.flush().unwrap();
    until(
        &mut host,
        &mut b,
        |p| matches!(p,Packet::Chunk{pos,data} if pos==IVec3::new(0,4,0)&&data.get(2,24,0)==Block::DIRT),
    );
    a.close("Player left");
    let deadline = Instant::now() + Duration::from_secs(20);
    while host.players.contains_key("A") && Instant::now() < deadline {
        host.step().unwrap();
        let _ = b.poll();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!host.players.contains_key("A"));
    assert!(host.players.contains_key("B"));
}
/// Issue #97: a guest's long book reaches the host whole, and the guest stays connected.
#[test]
fn long_books_from_a_guest_reach_the_host() {
    use voxelcraft::content::books::{self, WRITABLE_BOOK};
    use voxelcraft::inventory::{
        Stack,
        components::{WRITABLE_MAX_PAGES, WRITABLE_PAGE_LENGTH},
    };
    let mut host = fixture();
    let mut client = Connection::connect(host.address(), "Writer").unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Welcome { .. }));
    let writer = host.players.get_mut("Writer").unwrap();
    let selected = writer.selected;
    writer.session.inventory.slots[selected] = Some(Stack::new(WRITABLE_BOOK, 1));
    // The largest book the packet carries: every page full of three-byte
    // characters. (The headless harness sends no inventories back.)
    let pages = vec!["語".repeat(WRITABLE_PAGE_LENGTH); WRITABLE_MAX_PAGES];
    client.send(Packet::Book { pages: pages.clone(), title: None, offhand: false }).unwrap();
    client.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        host.step().unwrap();
        client.poll().expect("the guest stays connected");
        let book = host.players["Writer"].session.inventory.slots[selected].unwrap();
        if books::pages(&book) == pages {
            break;
        }
        assert!(Instant::now() < deadline, "the book never arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
    // Signing the off-hand book sends its title too.
    host.players.get_mut("Writer").unwrap().session.inventory.offhand = Some(Stack::new(WRITABLE_BOOK, 1));
    client.send(Packet::Book { pages: pages.clone(), title: Some("Saga".into()), offhand: true }).unwrap();
    client.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        host.step().unwrap();
        client.poll().expect("the guest stays connected");
        let book = host.players["Writer"].session.inventory.offhand.unwrap();
        if book.item == books::WRITTEN_BOOK {
            assert_eq!(books::pages(&book), pages);
            assert_eq!(books::written(&book).unwrap().author, "Writer");
            break;
        }
        assert!(Instant::now() < deadline, "the signed book never arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// v1.0 second gap round R7c (GEN-06): the headless host sends the image of
/// a map its agent carries, as Java's map data packets, so its clients can
/// draw it like the desktop host's.
#[test]
fn headless_host_sends_carried_map_images() {
    use voxelcraft::inventory::Stack;
    use voxelcraft::item::Item;
    use voxelcraft::world::maps::MapData;
    use voxelcraft::world::terrain::Dimension;
    let mut host = fixture();
    let mut client = Connection::connect(host.address(), "Cartographer").unwrap();
    until(&mut host, &mut client, |packet| matches!(packet, Packet::Welcome { .. }));
    let mut map = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
    map.colors[3 + 4 * 128] = 29;
    let stack = host.world.maps.create(map, Item::FILLED_MAP);
    let id = stack.map_id.unwrap();
    for agent in host.players.values_mut() {
        agent.session.inventory.slots[0] = Some(Stack { count: 1, ..stack });
    }
    let mut maps = std::collections::BTreeMap::new();
    until(&mut host, &mut client, |packet| match packet {
        Packet::Map(p) => {
            voxelcraft::lan::maps::apply(&mut maps, &p);
            p.id == id
        }
        _ => false,
    });
    assert_eq!(maps[&id].colors[3 + 4 * 128], 29);
}

/// v1.8 Track 7 (DEF-03): a guest's locator bar tracks the other guest by
/// its block while they stand together, loses it when `locator_bar` goes
/// off and gets it back when it comes on; a guest is shown the host's
/// dialog, and the custom action of the button it presses, with its
/// inputs' values, reaches the host.
#[test]
fn guests_track_each_other_and_answer_the_hosts_dialogs() {
    use voxelcraft::commands::dialog::Shown;
    use voxelcraft::dialog::{self, Action, ClickEvent, Kind, Registry, Value};
    use voxelcraft::waypoints::{self, ClientWaypoints};

    let mut host = fixture();
    let mut a = Connection::connect(host.address(), "A").unwrap();
    let mut b = Connection::connect(host.address(), "B").unwrap();
    until(&mut host, &mut a, |p| matches!(p, Packet::Welcome { .. }));
    until(&mut host, &mut b, |p| matches!(p, Packet::Welcome { .. }));
    let (a_id, b_id) = (waypoints::player_uuid("A"), waypoints::player_uuid("B"));

    // A sees B, at B's block, and never itself.
    let mut bar = ClientWaypoints::default();
    until(&mut host, &mut a, |p| {
        if let Packet::Waypoint(w) = p {
            bar.apply(&w);
        }
        bar.get(b_id).is_some()
    });
    let feet = host.players["B"].session.player.pos.floor().as_ivec3();
    assert!(matches!(bar.get(b_id).unwrap().kind, waypoints::Kind::Position(p) if p == feet), "{bar:?}");
    assert!(bar.get(a_id).is_none());
    assert!(bar.has_waypoints(), "the locator bar takes the experience bar's place");

    // The rule off breaks the connection; on, it is made again.
    host.locator_bar = false;
    until(&mut host, &mut a, |p| {
        if let Packet::Waypoint(w) = p {
            bar.apply(&w);
        }
        !bar.has_waypoints()
    });
    host.locator_bar = true;
    until(&mut host, &mut a, |p| {
        if let Packet::Waypoint(w) = p {
            bar.apply(&w);
        }
        bar.get(b_id).is_some()
    });

    // The host shows B a dialog with a text box and a custom action.
    let json = serde_json::json!({
        "type": "minecraft:multi_action",
        "title": "Sign in",
        "inputs": [{"type": "minecraft:text", "key": "name", "label": "Name"}],
        "actions": [{"label": "OK", "action": {"type": "dynamic/custom", "id": "demo:sign_in", "additions": {"from": "dialog"}}}],
    });
    let shown =
        Shown { id: None, owner: None, inline: Some(json.clone()), dialog: Arc::new(dialog::parse(&json).unwrap()) };
    assert!(host.show_dialog("B", Some(&shown)));
    let mut received = None;
    until(&mut host, &mut b, |p| match p {
        Packet::Dialog(Some(text)) => {
            received = Some(text);
            true
        }
        _ => false,
    });
    let on_guest = Shown::from_lan(&serde_json::from_str(&received.unwrap()).unwrap(), &Registry::builtin()).unwrap();
    assert_eq!(on_guest.dialog, shown.dialog);

    // B types its name and presses OK: the payload goes back to the host.
    let Kind::MultiAction { actions, .. } = &on_guest.dialog.kind else { panic!("{:?}", on_guest.dialog.kind) };
    let action: &Action = actions[0].action.as_ref().unwrap();
    let Some(ClickEvent::Custom { id, payload }) = action.click_event(&[("name".into(), Value::Text("Bo".into()))])
    else {
        panic!("not a custom action")
    };
    b.send(Packet::CustomClick { id, payload: payload.map(|p| p.to_string()) }).unwrap();
    b.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.custom_clicks.is_empty() {
        host.step().unwrap();
        let _ = b.poll();
        assert!(Instant::now() < deadline, "the custom action never arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
    let (who, id, payload) = &host.custom_clicks[0];
    assert_eq!((who.as_str(), id.as_str()), ("B", "demo:sign_in"));
    let payload: serde_json::Value = serde_json::from_str(payload.as_deref().unwrap()).unwrap();
    assert_eq!(payload, serde_json::json!({"from": "dialog", "name": "Bo"}));
    assert!(host.players.contains_key("B"), "the guest stays connected");

    // And `/dialog clear` reaches it as an empty dialog packet.
    assert!(host.show_dialog("B", None));
    until(&mut host, &mut b, |p| matches!(p, Packet::Dialog(None)));
}

/// The harness has no screen. A use packet must still freeze the pages on
/// the authority, with the profile that actually pressed use.
#[test]
fn headless_use_resolves_a_held_book_and_a_lectern_with_different_permissions() {
    use voxelcraft::agent::item_argument;
    use voxelcraft::content::books;
    let mut host = fixture();
    let mut client = Connection::connect(host.address(), "Reader").unwrap();
    until(&mut host, &mut client, |p| matches!(p, Packet::Welcome { .. }));
    let fresh = item_argument::parse(
        r#"written_book[written_book_content={title:"Notes",author:"A",
        pages:[{selector:"Reader"},{selector:"@p"}]}]"#,
    )
    .unwrap();
    let slot = host.players["Reader"].selected;
    let stand = IVec3::new(3, 152, 0);
    let old = IVec3::new(3, 152, 3);
    host.world.set_block(old, Block(voxelcraft::world::workstations::LECTERN_BASE));
    assert!(host.world.place_lectern_book(old, fresh));
    let saved = host.world.workstations_to_string();
    host.world.load_workstations(&saved);
    host.step().unwrap();
    let loaded = books::written(&host.world.lectern_at(old).unwrap().book).unwrap();
    assert!(loaded.resolved);
    assert_eq!(voxelcraft::text::read_styled_line(&loaded.pages[1]).unwrap().as_str(), "Reader");
    for lectern in [false, true] {
        if lectern {
            // Let the first use finish its ordinary agent action cooldown.
            for _ in 0..5 {
                host.step().unwrap();
                client.poll().unwrap();
            }
            host.world.set_block(stand, Block(voxelcraft::world::workstations::LECTERN_BASE));
        }
        host.players.get_mut("Reader").unwrap().session.inventory.slots[slot] = Some(fresh);
        client.send(Packet::Command("place".into())).unwrap();
        client.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            host.step().unwrap();
            for packet in client.poll().expect("reader stays connected") {
                if let Packet::Chat(message) = packet {
                    assert!(!message.starts_with("Error:"), "{message}");
                }
            }
            let stack = if lectern {
                host.world.lectern_at(stand).map(|l| l.book)
            } else {
                host.players["Reader"].session.inventory.slots[slot]
            };
            if let Some(book) = stack.as_ref().and_then(books::written).filter(|b| b.resolved) {
                assert_eq!(voxelcraft::text::read_styled_line(&book.pages[0]).unwrap().as_str(), "Reader");
                if lectern {
                    assert_eq!(voxelcraft::text::read_styled_line(&book.pages[1]).unwrap().as_str(), "Reader");
                } else {
                    assert!(book.pages[1].contains("@p"));
                }
                break;
            }
            assert!(Instant::now() < deadline, "unresolved book, lectern={lectern}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    host.close();
}
