//! v1.13 Track 11: the two halves of a mod talking through real games over
//! real connections, and guests that send what they shouldn't.

use super::support::{echo, keeper};
use super::*;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};
use voxelcraft::lan::mods::Entry;
use voxelcraft::lan::{Connection, GAME_VERSION, PROTOCOL, Packet};
use voxelcraft::mods::limits;

impl Folder {
    /// A mod whose server and client code differ.
    fn add_halves(&self, id: &str, server: &[u8], client: &[u8]) {
        self.put(&format!("mods/{id}/mod.json"), &manifest(id, json!({"server": "s.wasm", "client": "c.wasm"})));
        self.put(&format!("mods/{id}/s.wasm"), server);
        self.put(&format!("mods/{id}/c.wasm"), client);
    }

    /// The game of a LAN guest with these mods, joining `host` with `list`.
    fn joining(&self, host: &Game, name: &str, installed: Arc<Installed>, list: ModList) -> Game {
        let address = host.lan.host.as_ref().unwrap().address;
        let args = ["--join", &address.to_string(), "--profile", name, "--screenshot", "unused.png"].map(String::from);
        let args = crate::parse_args_from(args).unwrap();
        let shell = self.shell(installed, false);
        let mut guest = Game::start(shell, &args, &self.0, "lan-client", None, WorldData::guest());
        guest.open_mods();
        guest.lan.client = Some(Connection::connect_with(address, name, list).unwrap());
        guest.lan.offline_render_distance = Some(2);
        guest.arrival = None;
        guest.placed = true;
        guest
    }

    pub(in crate::app) fn guest(&self, host: &mut Game, name: &str, installed: Arc<Installed>) -> Game {
        let list = ModList::of(&installed, Side::Client, true);
        let mut guest = self.joining(host, name, installed, list);
        pump(host, &mut [&mut guest], |_, g| g[0].lan.welcomed);
        guest
    }
}

/// Runs the games as their loops do, without the world's ticks, until
/// `done`.
#[track_caller]
fn pump(host: &mut Game, guests: &mut [&mut Game], done: impl Fn(&Game, &[&mut Game]) -> bool) {
    let until = Instant::now() + Duration::from_secs(20);
    while !done(host, guests) {
        assert!(Instant::now() < until, "waited too long");
        step(host, guests);
        for guest in guests.iter() {
            assert!(guest.lan.lost.is_none(), "{:?}", guest.lan.lost);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn step(host: &mut Game, guests: &mut [&mut Game]) {
    host.mods.server.begin_tick();
    host.poll_lan();
    host.poll_mods();
    host.tick_client_mods();
    for guest in guests {
        guest.poll_lan();
        guest.tick_client_mods();
    }
}

/// Runs the games on for a while in which nothing more should happen.
fn settle(host: &mut Game, guests: &mut [&mut Game]) {
    for _ in 0..50 {
        step(host, guests);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Has the server half of `id` run an operation, and sends what it sent.
fn server_op(game: &mut Game, id: &str, request: Value) -> Value {
    game.see_mod_clients();
    let mods = game.mods.server.clone();
    let mut view = game.mod_view();
    let reply = game.with_command_server(None, |server, _| {
        mods.call(id, Event::Message, request, Some(Access { server, view: &mut view }))
    });
    game.send_mod_messages();
    reply.unwrap().unwrap().unwrap()
}

/// The same for the client half in `game`.
fn client_op(game: &mut Game, id: &str, request: Value) -> Value {
    game.link_client_mods();
    let reply = game.mods.client.call(id, Event::Message, request, None);
    game.send_client_mod_messages();
    reply.unwrap().unwrap()
}

fn send_op(channel: &str, data: impl Into<Value>) -> Value {
    json!({"op": "net.send", "channel": channel, "data": data.into()})
}

fn with(mut request: Value, key: &str, value: impl Into<Value>) -> Value {
    request[key] = value.into();
    request
}

/// The events a keeper heard so far.
fn heard(mods: &Mods, id: &str) -> Vec<Value> {
    mods.refill();
    let run = |request| mods.call(id, Event::Message, request, None).unwrap().unwrap()["ok"].take();
    let keys = run(json!({"op": "storage.keys"}));
    keys.as_array().unwrap().iter().map(|k| run(json!({"op": "storage.get", "key": k}))).collect()
}

/// Who sent each message a server half heard, in order of the name, and
/// what was in it.
fn senders(events: &[Value]) -> Vec<(&str, &Value)> {
    let mut all: Vec<_> = events.iter().map(|e| (e["player"].as_str().unwrap(), &e["data"])).collect();
    all.sort_by_key(|(p, _)| *p);
    all
}

#[test]
fn halves_talk_between_a_server_and_its_guests() {
    let f = Folder::new("net");
    f.add_halves("relay", &keeper(), &echo("relay"));
    f.add("other", &puppet());
    let mut host = start_test_server(&f.0);
    let installed = f.installed();
    let mut alex = f.guest(&mut host, "Alex", installed.clone());
    let mut sam = f.guest(&mut host, "Sam", installed);
    let mut bare = f.guest(&mut host, "Bare", Default::default());
    // A guest's own mod runs there without the host having it.
    let theirs = Folder::new("net-own");
    theirs.add("mine", &puppet());
    let mut own = theirs.guest(&mut host, "Own", theirs.installed());
    assert_eq!(client_op(&mut own, "mine", json!({"op": "net.has"}))["ok"], false);
    assert_eq!(client_op(&mut own, "mine", send_op("mine:a", 1))["ok"], 0);
    assert!(own.mods.client.is_running("mine") && !host.mods.server.has("mine"));
    let [a, s, b] = ["Alex", "Sam", "Bare"].map(player_uuid);
    let nobody = player_uuid("Nobody");
    for (name, has) in [("Alex", true), ("Sam", true), ("Bare", false), ("Nobody", false)] {
        let reply = server_op(&mut host, "relay", json!({"op": "net.has", "player": player_uuid(name)}));
        assert_eq!(reply["ok"], has, "{name}");
    }
    assert_eq!(client_op(&mut alex, "relay", json!({"op": "net.has"}))["ok"], true);

    // To everyone who has the mod, one, a list, someone without it, nobody.
    let hello = || send_op("relay:hello", json!({"n": [1, "é"]}));
    for (request, games) in [
        (hello(), 2),
        (with(hello(), "to", a.to_uppercase()), 1),
        (with(hello(), "to", json!([a, b, nobody])), 1),
        (with(hello(), "to", b.clone()), 0),
        (with(hello(), "to", nobody), 0),
        (with(hello(), "to", json!([])), 0),
    ] {
        assert_eq!(server_op(&mut host, "relay", request.clone())["ok"], games, "{request}");
    }
    // Each guest's echo comes back: the message as it heard it, which named
    // that guest, from the player the host knows it as.
    pump(&mut host, &mut [&mut alex, &mut sam, &mut bare], |h, _| heard(&h.mods.server, "relay").len() >= 4);
    settle(&mut host, &mut [&mut alex, &mut sam, &mut bare]);
    let events = heard(&host.mods.server, "relay");
    let mut wanted = vec![&a, &a, &a, &s];
    wanted.sort();
    assert_eq!(senders(&events).iter().map(|(p, _)| *p).collect::<Vec<_>>(), wanted);
    for e in &events {
        assert_eq!((&e["event"], &e["channel"]), (&json!("message"), &json!("relay:echo")));
        let inner = &e["data"];
        assert_eq!(inner["player"], e["player"]);
        assert_eq!((&inner["channel"], &inner["data"]), (&json!("relay:hello"), &json!({"n": [1, "é"]})));
    }

    // A client half on its own account, and what each side can't say.
    assert_eq!(client_op(&mut sam, "relay", send_op("relay:key", "k"))["ok"], 1);
    pump(&mut host, &mut [&mut sam], |h, _| heard(&h.mods.server, "relay").len() == 5);
    let last = heard(&host.mods.server, "relay").pop().unwrap();
    assert_eq!((&last["player"], &last["channel"], &last["data"]), (&json!(s), &json!("relay:key"), &json!("k")));
    let error = |reply: Value| reply["error"].as_str().unwrap_or_else(|| panic!("{reply}")).to_owned();
    for channel in ["relay:a", "other", "other:", "other:A", "minecraft:a"] {
        assert!(error(server_op(&mut host, "other", send_op(channel, 1))).contains("\"other:name\""), "{channel}");
    }
    let mine = || send_op("other:a", 1);
    assert!(error(server_op(&mut host, "other", with(mine(), "player", a.clone()))).contains("\"to\""));
    assert!(error(server_op(&mut host, "other", with(mine(), "to", 5))).contains("UUID"));
    assert!(error(client_op(&mut alex, "other", with(mine(), "to", a.clone()))).contains("server code"));
    assert!(error(client_op(&mut alex, "other", with(mine(), "player", s))).contains("at this computer"));
    assert_eq!(client_op(&mut alex, "other", with(mine(), "player", a))["ok"], 1);
    let long = "x".repeat(limits::NET_BYTES - 2);
    assert_eq!(server_op(&mut host, "other", send_op("other:a", long.clone()))["ok"], 2);
    assert!(error(server_op(&mut host, "other", send_op("other:a", long + "x"))).contains("32 KiB"));
    settle(&mut host, &mut [&mut alex, &mut sam, &mut bare]);
    assert!(alex.lan.lost.is_none() && sam.lan.lost.is_none() && bare.lan.lost.is_none());
}

#[test]
fn the_host_and_split_screen_players_get_theirs_without_the_network() {
    let f = Folder::new("net-seats");
    f.add_halves("relay", &keeper(), &echo("relay"));
    let mut game = f.desktop(f.installed(), true);
    game.virtual_pad("none");
    let pad = game.pads.names().next().unwrap().to_owned();
    let [host, seat] = [player_uuid("Host"), player_uuid(&pad)];
    let count = |g: &Game| heard(&g.mods.server, "relay").len();
    assert_eq!(client_op(&mut game, "relay", json!({"op": "net.has"}))["ok"], true);
    assert_eq!(server_op(&mut game, "relay", send_op("relay:all", 1))["ok"], 2);
    pump(&mut game, &mut [], |g, _| count(g) == 2);
    assert_eq!(server_op(&mut game, "relay", with(send_op("relay:seat", 2), "to", seat.clone()))["ok"], 1);
    pump(&mut game, &mut [], |g, _| count(g) == 3);
    let events = heard(&game.mods.server, "relay");
    // The one client half heard it once for each player, and answered as
    // this computer's own.
    let for_whom: Vec<_> = events.iter().map(|e| (&e["data"]["player"], &e["data"]["data"])).collect();
    assert_eq!(for_whom, [(&json!(host), &json!(1)), (&json!(seat), &json!(1)), (&json!(seat), &json!(2))]);
    assert!(events.iter().all(|e| e["player"] == host));
    // It can also speak for the seat, but for nobody else.
    let said = send_op("relay:said", 3);
    assert_eq!(client_op(&mut game, "relay", with(said.clone(), "player", seat.clone()))["ok"], 1);
    pump(&mut game, &mut [], |g, _| count(g) == 4);
    let last = heard(&game.mods.server, "relay").pop().unwrap();
    assert_eq!((&last["player"], &last["data"]), (&json!(seat), &json!(3)));
    assert!(client_op(&mut game, "relay", with(said, "player", player_uuid("Alex")))["error"].is_string());
    // On a tick's own path too: the server half's timer or event.
    game.tick();
    game.tick_client_mods();
    game.close_mods();
    assert!(!game.mods.client.is_running("relay") && !game.mods.server.is_running("relay"));
}

/// A guest made of a bare connection, which can send anything.
fn raw_guest(host: &mut Game, name: &str) -> Connection {
    let code = |id: &str| Entry { id: id.into(), name: id.into(), version: "1".into(), content: None, code: true };
    let list = ModList::new(vec![code("relay"), code("absent")], 0);
    let address = host.lan.host.as_ref().unwrap().address;
    let mut guest = Connection::connect_with(address, name, list).unwrap();
    let online = host.online_guests().len();
    let until = Instant::now() + Duration::from_secs(20);
    while host.online_guests().len() == online {
        assert!(Instant::now() < until, "{name} joins");
        host.poll_lan();
        let _ = guest.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    guest
}

#[test]
fn a_guest_that_floods_or_talks_nonsense_troubles_nobody_else() {
    let f = Folder::new("net-flood");
    f.add_halves("relay", &keeper(), &echo("relay"));
    let mut host = start_test_server(&f.0);
    let mut alex = f.guest(&mut host, "Alex", f.installed());
    let mut flood = raw_guest(&mut host, "Flood");
    let message = |channel: &str, data: &str| Packet::ModMessage { channel: channel.into(), data: data.into() };
    // Not JSON, too deep to read, for a mod the host hasn't got: dropped.
    let deep = "[".repeat(20_000);
    for (channel, data) in
        [("relay:a", "{"), ("relay:a", ""), ("relay:a", "1 2"), ("relay:a", &deep), ("absent:a", "1"), ("nope:a", "1")]
    {
        flood.send(message(channel, data)).unwrap();
    }
    flood.send(message("relay:good", "1")).unwrap();
    let all = |host: &mut Game, flood: &mut Connection, alex: &mut Game| {
        step(host, &mut [alex]);
        let _ = flood.poll();
        std::thread::sleep(Duration::from_millis(1));
    };
    let until = Instant::now() + Duration::from_secs(20);
    while heard(&host.mods.server, "relay").is_empty() {
        assert!(Instant::now() < until);
        all(&mut host, &mut flood, &mut alex);
    }
    // Then as fast as the connection takes them, for two seconds or, where
    // that is slower, until it is a flood and the host has read enough of it.
    let started = Instant::now();
    let kept = |host: &Game| heard(&host.mods.server, "relay").len() - 1;
    let mut sent = 0;
    while started.elapsed() < Duration::from_secs(2) || sent <= 5_000 || kept(&host) < 128 {
        assert!(started.elapsed() < Duration::from_secs(60), "{} of {sent} came through", kept(&host));
        sent += (0..500).take_while(|_| flood.send(message("relay:flood", "\"x\"")).is_ok()).count();
        all(&mut host, &mut flood, &mut alex);
    }
    let kept = kept(&host);
    let ticks = (started.elapsed().as_millis() / 50) as usize + 1;
    assert!(kept <= 128 + 16 * ticks, "{kept} of {sent} came through");
    assert!(host.mods.server.is_running("relay"));

    // Another player's messages have their own room.
    let from_alex =
        |h: &Game| heard(&h.mods.server, "relay").iter().filter(|e| e["player"] == player_uuid("Alex")).count();
    assert_eq!(client_op(&mut alex, "relay", send_op("relay:me", "still here"))["ok"], 1);
    pump(&mut host, &mut [&mut alex], |h, _| from_alex(h) == 1);
    assert!(alex.lan.lost.is_none());
}

/// What the game's own code would never put on the wire.
#[test]
fn broken_frames_cost_only_their_sender() {
    let f = Folder::new("net-frames");
    f.add_halves("relay", &keeper(), &echo("relay"));
    let mut host = start_test_server(&f.0);
    let mut alex = f.guest(&mut host, "Alex", f.installed());
    let address = host.lan.host.as_ref().unwrap().address;
    let frame = |payload: &[u8]| [&(payload.len() as u32).to_le_bytes()[..], payload].concat();
    let channel = |name: &[u8]| [&[64][..], &(name.len() as u16).to_le_bytes(), name].concat();
    let hello = Packet::Hello { protocol: PROTOCOL, version: GAME_VERSION.into(), profile: "Broken".into() };
    let join = [hello.encode().unwrap(), Packet::GuestMods(ModList::default()).encode().unwrap()].concat();
    let bad: [Vec<u8>; 7] = [
        // A message that is too long, has no channel, or isn't text.
        frame(&[channel(b"relay:a"), vec![b' '; limits::NET_BYTES + 1]].concat()),
        frame(&channel(b"relay")),
        frame(&[channel(b"relay:a"), vec![0xff]].concat()),
        frame(&[64, 255, 255]),
        // A second list, once joined, and one that lies about its length.
        frame(&[63, 64]),
        frame(&[62, 255, 0]),
        // A frame longer than any may be.
        u32::MAX.to_le_bytes().to_vec(),
    ];
    for (i, bytes) in bad.iter().enumerate() {
        for joined in [false, true] {
            let mut stream = TcpStream::connect(address).unwrap();
            if joined {
                stream.write_all(&join).unwrap();
            }
            stream.write_all(bytes).unwrap();
            // Ended by the host for that, and not after 5 s because nobody
            // joined, which it says, or 15 s because nothing more came.
            stream.set_nonblocking(true).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            let (mut said, mut buf) = (Vec::new(), [0; 4096]);
            loop {
                assert!(Instant::now() < until, "case {i}, joined: {joined}");
                step(&mut host, &mut [&mut alex]);
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => said.extend_from_slice(&buf[..n]),
                    Err(e) if e.kind() != ErrorKind::WouldBlock => break,
                    _ => std::thread::sleep(Duration::from_millis(1)),
                }
            }
            let said = String::from_utf8_lossy(&said);
            assert!(!said.contains("Handshake timed out"), "case {i}, joined: {joined}");
            assert_eq!(host.online_guests(), ["Alex"]);
            // The host gives up a guest who says nothing for 15 s.
            alex.lan_send(Packet::Input(Default::default()));
        }
    }
    assert_eq!(client_op(&mut alex, "relay", send_op("relay:me", 1))["ok"], 1);
    pump(&mut host, &mut [&mut alex], |h, _| heard(&h.mods.server, "relay").len() == 1);
}

#[test]
fn messages_while_players_join_and_leave_go_nowhere_wrong() {
    let f = Folder::new("net-leave");
    f.add_halves("relay", &keeper(), &echo("relay"));
    let mut host = start_test_server(&f.0);
    let installed = f.installed();
    // Before the server has answered there is nobody to talk to.
    let list = ModList::of(&installed, Side::Client, true);
    let mut alex = f.joining(&host, "Alex", installed.clone(), list);
    assert_eq!(client_op(&mut alex, "relay", json!({"op": "net.has"}))["ok"], false);
    assert_eq!(client_op(&mut alex, "relay", send_op("relay:early", 1))["ok"], 0);
    assert_eq!(server_op(&mut host, "relay", send_op("relay:hello", 1))["ok"], 0);
    // The game's loop runs meanwhile, and sends its input.
    for _ in 0..3 {
        alex.tick_lan_client();
    }
    pump(&mut host, &mut [&mut alex], |_, g| g[0].lan.welcomed);
    // At once after the join, before the guest has the world.
    assert_eq!(server_op(&mut host, "relay", send_op("relay:hello", 1))["ok"], 1);
    pump(&mut host, &mut [&mut alex], |h, _| heard(&h.mods.server, "relay").len() == 1);

    // Sent, but the guest is gone before it arrives; then it is sent to one
    // who left.
    assert_eq!(server_op(&mut host, "relay", send_op("relay:hello", 2))["ok"], 1);
    alex.close_mods();
    assert!(!alex.mods.client.is_running("relay"));
    drop(alex);
    let until = Instant::now() + Duration::from_secs(10);
    while !host.online_guests().is_empty() {
        assert!(Instant::now() < until);
        step(&mut host, &mut []);
        std::thread::sleep(Duration::from_millis(2));
    }
    let gone = with(send_op("relay:hello", 3), "to", player_uuid("Alex"));
    assert_eq!(server_op(&mut host, "relay", gone)["ok"], 0);
    // It joins again with the same name but without the mod.
    let mut bare = f.guest(&mut host, "Alex", Default::default());
    assert_eq!(server_op(&mut host, "relay", send_op("relay:hello", 4))["ok"], 0);
    settle(&mut host, &mut [&mut bare]);
    assert_eq!(heard(&host.mods.server, "relay").len(), 1);
    assert!(host.stop_server());
}

/// A game that knows a mod with blocks the host hasn't got. Nothing here
/// registers any, so the list says so for it.
#[test]
fn a_guest_that_is_refused_never_is_in_the_game() {
    let f = Folder::new("net-refused");
    f.add_halves("relay", &keeper(), &echo("relay"));
    let mut host = start_test_server(&f.0);
    let mine = Entry { id: "mine".into(), name: "Mine".into(), version: "0.1.0".into(), content: Some(5), code: false };
    let mut guest = f.joining(&host, "Alex", f.installed(), ModList::new(vec![mine], 7));
    let until = Instant::now() + Duration::from_secs(20);
    while guest.lan.lost.is_none() {
        assert!(Instant::now() < until);
        step(&mut host, &mut [&mut guest]);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(guest.lan.lost.as_deref(), Some("Your mods don't match the server's: not on the server: mine 0.1.0"));
    assert!(!guest.lan.welcomed && host.online_guests().is_empty());
    let found = guest.lan.client.as_mut().unwrap().take_refusal().expect("what its screen shows");
    assert_eq!(found.extra.len(), 1);
    // Its client code had nobody to talk to, and ends with the game.
    assert_eq!(client_op(&mut guest, "relay", send_op("relay:x", 1))["ok"], 0);
    guest.close_mods();
    assert!(!guest.mods.client.is_running("relay"));
    while !host.lan.peers.is_empty() {
        assert!(Instant::now() < until, "the host lets go of it");
        step(&mut host, &mut []);
        std::thread::sleep(Duration::from_millis(2));
    }
    // The next one is let in.
    let _sam = f.guest(&mut host, "Sam", f.installed());
    assert_eq!(host.online_guests(), ["Sam"]);
}
