//! v1.11 Track 0: `voxelcraft --server` as a Java-style dedicated server,
//! across processes. The real game binary runs with no window and no host
//! player; a LAN guest joins it over a real socket, is welcomed, streams
//! chunks and sees time pass, while the server's console (its standard
//! input) runs commands as the server. `stop` saves and exits; the level
//! file holds no player, the guest's profile is kept, and after a restart
//! the guest comes back where it left. See
//! `docs/verification/2026-12-11-v1.11-track-0-foundation.md`.
//!
//! v1.11 Track 2: operators, the whitelist, bans, `/kick` and the save
//! commands, with Java's files in the server's folder and Java's texts on
//! the refused or disconnected guest's side
//! (`docs/verification/2026-12-11-v1.11-track-2-players-permissions.md`).
#![cfg(feature = "client")]

use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use glam::DVec3;
use voxelcraft::lan::{Connection, Input, Packet};
use voxelcraft::world::storage::Storage;

const NAME: &str = "Alex";

/// The server, in its own process, with its console's lines on a channel.
struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    /// Every line printed so far, for the failure messages.
    seen: Vec<String>,
    address: SocketAddr,
}

impl Server {
    fn start(dir: &Path) -> Self {
        let mut server = Self::launch(dir);
        server.wait_for("Done", |l| l.contains("Done (") && l.contains("For help, type \"help\""));
        server
    }

    /// The server as soon as it listens, before its world is open.
    fn launch(dir: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_voxelcraft"))
            .arg("--server")
            .arg(dir)
            .args(["--port", "0"])
            .env("RUST_LOG", "info")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the server starts");
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Self { child, stdin, lines, seen: Vec::new(), address: ([127, 0, 0, 1], 0).into() };
        let bound = server.wait_for("the port", |l| l.contains("Starting VoxelCraft server on "));
        let port = bound.rsplit(':').next().and_then(|p| p.trim().parse::<u16>().ok());
        server.address.set_port(port.unwrap_or_else(|| panic!("no port in {bound:?}")));
        server
    }

    /// The next line `matches` holds for, within a minute.
    fn wait_for(&mut self, what: &str, matches: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => {
                    self.seen.push(line.clone());
                    if matches(&line) {
                        return line;
                    }
                }
                Err(_) => panic!("timed out waiting for {what}; the server printed:\n{}", self.seen.join("\n")),
            }
        }
    }

    /// [`Server::wait_for`], reading the guests meanwhile as their clients
    /// do: a guest left unread through a long save falls behind, and the
    /// server drops a client too slow to take its chunks.
    fn wait_reading(&mut self, what: &str, guests: &mut [&mut Guest], matches: impl Fn(&str) -> bool) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            for guest in guests.iter_mut() {
                guest.pump();
            }
            match self.lines.recv_timeout(Duration::from_millis(10)) {
                Ok(line) => {
                    self.seen.push(line.clone());
                    if matches(&line) {
                        return line;
                    }
                }
                Err(_) => assert!(
                    Instant::now() < deadline,
                    "timed out waiting for {what}; the server printed:\n{}",
                    self.seen.join("\n")
                ),
            }
        }
    }

    /// Lines printed since the last look, without waiting.
    fn drain(&mut self) {
        while let Ok(line) = self.lines.try_recv() {
            self.seen.push(line);
        }
    }

    fn console(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// `stop`: everything is saved and the process exits cleanly.
    fn stop(mut self) -> Vec<String> {
        self.console("stop");
        self.stopped()
    }

    /// What it printed, once it has saved and exited by itself.
    fn stopped(mut self) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            self.drain();
            if let Some(status) = self.child.try_wait().unwrap() {
                // The rest of what it printed.
                while let Ok(line) = self.lines.recv_timeout(Duration::from_secs(2)) {
                    self.seen.push(line);
                }
                assert!(status.success(), "the server exits cleanly: {status}\n{}", self.seen.join("\n"));
                return std::mem::take(&mut self.seen);
            }
            assert!(Instant::now() < deadline, "the server didn't stop:\n{}", self.seen.join("\n"));
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A guest, keeping what the server has sent it.
struct Guest {
    name: String,
    client: Connection,
    sequence: u32,
    /// Where it looks, what it holds and the buttons it has down.
    input: Input,
    welcomed: Option<String>,
    chunks: usize,
    /// The day time and position of the last snapshot, and the names of
    /// the other players it showed.
    time: Option<f64>,
    pos: Option<DVec3>,
    others: Vec<String>,
    chat: Vec<String>,
    /// v1.11 Track 2: the reason the server closed the connection with.
    disconnected: Option<String>,
}

impl Guest {
    fn join(address: SocketAddr) -> Self {
        Self::join_as(address, NAME)
    }

    fn join_as(address: SocketAddr, name: &str) -> Self {
        let client = Connection::connect(address, name).expect("the guest connects");
        Self {
            name: name.to_owned(),
            disconnected: None,
            client,
            sequence: 0,
            input: Input::default(),
            welcomed: None,
            chunks: 0,
            time: None,
            pos: None,
            others: Vec::new(),
            chat: Vec::new(),
        }
    }

    /// Reads what has come and sends an idle input, as a client does each tick.
    fn pump(&mut self) {
        if self.disconnected.is_some() {
            return;
        }
        let packets = match self.client.poll() {
            Ok(packets) => packets,
            Err(e) => panic!("{}'s connection broke without a reason: {e}; chat: {:?}", self.name, self.chat),
        };
        for packet in packets {
            match packet {
                Packet::Welcome { dimension, .. } => self.welcomed = Some(dimension),
                Packet::Chunk { .. } => self.chunks += 1,
                Packet::State(v) => {
                    self.time = v["time"].as_f64().or(self.time);
                    if let Some(p) = v["self"]["pos"].as_array().filter(|p| p.len() == 3) {
                        let c = |i: usize| p[i].as_f64().unwrap();
                        self.pos = Some(DVec3::new(c(0), c(1), c(2)));
                    }
                    if let Some(players) = v["players"].as_array() {
                        self.others =
                            players.iter().filter_map(|p| p["name"].as_str()).map(str::to_owned).collect::<Vec<_>>();
                    }
                }
                Packet::Chat(line) => self.chat.push(line),
                Packet::StyledChat(json) => self.chat.push(voxelcraft::text::decode(&json).words().to_string()),
                Packet::Disconnect(reason) => {
                    self.disconnected = Some(reason);
                    return;
                }
                _ => {}
            }
        }
        if self.welcomed.is_some() {
            self.sequence += 1;
            self.client.send(Packet::Input(Input { sequence: self.sequence, ..self.input })).unwrap();
        }
    }

    /// Pumps until `done` holds, within two minutes.
    fn until(&mut self, what: &str, done: impl Fn(&Guest) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !done(self) {
            if let Some(reason) = &self.disconnected {
                panic!("disconnected ({reason:?}) while waiting for {what}; chat: {:?}", self.chat);
            }
            self.pump();
            assert!(Instant::now() < deadline, "timed out waiting for {what}; chat: {:?}", self.chat);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn leave(mut self) {
        self.client.close("Player left");
    }
}

/// A fresh server folder for one test (tests run in parallel, so each has
/// its own).
fn server_dir(test: &str) -> PathBuf {
    let dir =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("dedicated-server-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // v1.11 Track 1: Java 26.4's `white-list` is on by default; this guest
    // isn't on one.
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("server.properties"), "white-list=false\n").unwrap();
    dir
}

#[test]
fn invalid_utf8_skips_the_whole_console_line_and_keeps_the_server_running() {
    let dir = server_dir("console-utf8");
    let mut server = Server::start(&dir);
    server.stdin.write_all(b"say discarded\xffstop\r\nsay still-running\r\n").unwrap();
    server.wait_for("the next console command", |l| l.ends_with("still-running"));
    let lines = server.stop();
    assert!(!lines.iter().any(|l| l.contains("discarded")), "{lines:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// What the log says from `prepareLevels` to "Done", without the times.
fn preparing(seen: &[String]) -> Vec<&str> {
    let said = seen.iter().map(|l| l.split_once("]: ").map_or(&l[..], |(_, said)| said));
    said.skip_while(|l| !l.ends_with(" persistent chunks...")).collect()
}

/// v1.16 Track 0: `MinecraftServer.prepareLevels`. What tickets hold is in
/// before the server is done starting, and the log says so as
/// `LoggingLevelLoadListener` does, a new world's with nothing to load
/// included.
#[test]
fn a_server_loads_its_kept_land_before_it_is_done() {
    let dir = server_dir("kept-land");
    let mut server = Server::start(&dir);
    let said = preparing(&server.seen);
    assert!(
        matches!(said[..], ["Loading 0 persistent chunks...", took, done]
            if took.starts_with("Time elapsed: ") && took.ends_with(" ms") && done.starts_with("Done (")),
        "{said:?}"
    );
    for (line, answer) in [
        ("forceload add 1000 1000", "Marked chunk [62, 62] in minecraft:overworld to be force loaded"),
        ("setblock 1039 200 1039 gold_block", "Changed the block at 1039, 200, 1039"),
    ] {
        server.console(line);
        server.wait_for(answer, |l| l.ends_with(answer));
    }
    server.stop();

    let mut server = Server::start(&dir);
    let said = preparing(&server.seen);
    // The 5 by 5 chunks round the mark: 100 * 10 / 35 before the first.
    assert!(
        matches!(said[..], ["Loading 25 persistent chunks...", "Preparing spawn area: 28%", .., took, done]
            if took.starts_with("Time elapsed: ") && done.starts_with("Done (")),
        "{said:?}"
    );
    server.console("execute if block 1039 200 1039 gold_block");
    server.wait_for("the block", |l| l.ends_with("Test passed") || l.ends_with("That position is not loaded"));
    assert!(server.seen.last().unwrap().ends_with("Test passed"), "{:?}", server.seen.last());
    server.stop();
    let _ = std::fs::remove_dir_all(dir);
}

/// Whoever stops a server that still loads thousands of kept chunks doesn't
/// wait for them, and they stay kept.
#[cfg(unix)]
#[test]
fn a_signal_ends_the_wait_for_kept_land() {
    let dir = server_dir("kept-signal");
    // Nine storage columns each: minutes of work.
    let marks: Vec<_> = (0..2000).map(|i| [100 * i, 7]).collect();
    let marks = serde_json::to_string(&marks).unwrap();
    let storage = Storage::new(dir.join("world"));
    let props = [("forced_chunks".to_string(), marks.clone())].into();
    storage.save_level(&voxelcraft::world::storage::LevelInfo { seed: 1, player: None, props }).unwrap();
    let mut server = Server::launch(&dir);
    server.wait_for("the land to load", |l| l.contains("Loading 50000 persistent chunks..."));
    let asked = Instant::now();
    let pid = server.child.id().to_string();
    assert!(Command::new("kill").args(["-TERM", &pid]).status().unwrap().success());
    let lines = server.stopped();
    assert!(asked.elapsed() < Duration::from_secs(45), "{:?}", asked.elapsed());
    assert!(lines.iter().any(|l| l.ends_with("Saved the world")), "{}", lines.join("\n"));
    assert_eq!(storage.load_level().unwrap().props["forced_chunks"], marks);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_guest_plays_on_a_dedicated_server_and_comes_back_after_a_restart() {
    let dir = server_dir("restart");
    // An existing world with 32 prior visitors must still accept a new
    // guest. Alex sorts last, so a truncated reload would lose this player.
    let visitors: Vec<_> = (1..=32)
        .map(|id| serde_json::json!({"name":format!("A{id}"),"id":id,"dimension":"nether","position":[4,70,8]}))
        .collect();
    let storage = Storage::new(dir.join("world"));
    storage
        .save_level(&voxelcraft::world::storage::LevelInfo {
            seed: 1,
            player: None,
            props: [("agents".into(), serde_json::to_string(&visitors).unwrap())].into(),
        })
        .unwrap();
    let mut server = Server::start(&dir);
    assert!(
        server.seen.iter().any(|l| l.contains("Preparing level \"world\"")),
        "the server prepares its level:\n{}",
        server.seen.join("\n")
    );

    // The first guest joins an empty server: welcomed to the Overworld, its
    // chunks stream, and time passes.
    let mut guest = Guest::join(server.address);
    guest.until("the welcome and chunks", |g| {
        g.welcomed.as_deref() == Some("overworld") && g.chunks >= 8 && g.pos.is_some()
    });
    let before = guest.time.expect("a snapshot has the time");
    guest.until("time to pass", |g| g.time.is_some_and(|t| t != before));
    server.wait_for("the join", |l| l.contains(&format!("{NAME} joined the game")));
    // No host: nobody else is drawn for the guest.
    assert!(guest.others.is_empty(), "no host player is shown: {:?}", guest.others);

    // The console runs commands as the server: one that changes the world…
    server.console("time set 12000");
    server.wait_for("the time command's feedback", |l| l.contains("Set time to 12000"));
    guest.until("midday's time", |g| g.time.is_some_and(|t| (0.5..0.51).contains(&t)));
    // …one that finds the guest by name…
    let at = guest.pos.unwrap() + DVec3::new(6.0, 0.0, 6.0);
    server.console(&format!("tp {NAME} {:.1} {:.1} {:.1}", at.x, at.y + 20.0, at.z));
    server.wait_for("the teleport's feedback", |l| l.contains(&format!("Teleported {NAME}")));
    guest.until("the teleport", |g| g.pos.is_some_and(|p| (p.x - at.x).abs() < 0.2 && (p.z - at.z).abs() < 0.2));
    // …and the player list, which has the guest alone: there's no host.
    let alone = format!("There are 1 of a max of 20 players online: {NAME}");
    server.console("list");
    server.wait_for("the list", |l| l.ends_with(&alone));
    // The guest runs a command of its own, and is answered.
    guest.client.send(Packet::Command("/list".into())).unwrap();
    guest.until("the guest's /list", |g| g.chat.iter().any(|l| l.ends_with(&alone)));

    // Let the guest settle, then leave and stop the server.
    let settle = Instant::now() + Duration::from_secs(3);
    guest.until("landing", |_| Instant::now() > settle);
    let left_at = guest.pos.unwrap();
    guest.leave();
    server.wait_for("the leave", |l| l.contains(&format!("{NAME} left the game")));
    let printed = server.stop();
    assert!(printed.iter().any(|l| l.contains("Saving worlds")), "{}", printed.join("\n"));

    // Saved without a host: no player in the level file, no host keys, and
    // the guest's profile in the world.
    let level = storage.load_level().expect("the level file is saved");
    assert!(level.player.is_none(), "a dedicated server's level file holds no player");
    for key in ["inventory", "health", "advancements", "stats", "recipe_book"] {
        assert!(!level.props.contains_key(key), "no host {key} in the level file");
    }
    let profiles: Vec<serde_json::Value> = serde_json::from_str(&level.props["agents"]).unwrap();
    assert_eq!(profiles.len(), 33);
    let saved = profiles.iter().find(|p| p["name"] == NAME).expect("the guest's profile is saved");
    assert_eq!(saved["id"], 33);
    let pos = saved["position"].as_array().unwrap();
    assert!((pos[0].as_f64().unwrap() - left_at.x).abs() < 0.5, "saved where it left: {saved}");
    assert!((pos[2].as_f64().unwrap() - left_at.z).abs() < 0.5, "saved where it left: {saved}");
    assert_eq!(level.props["time"].parse::<f64>().map(|t| t >= 0.5), Ok(true), "the world's time is saved");

    // A restart on the same folder: the guest comes back where it left.
    let mut server = Server::start(&dir);
    let mut guest = Guest::join(server.address);
    guest.until("the welcome back", |g| g.welcomed.is_some() && g.pos.is_some());
    let back = guest.pos.unwrap();
    assert!(
        (back.x - left_at.x).abs() < 0.5 && (back.z - left_at.z).abs() < 0.5 && (back.y - left_at.y).abs() < 2.0,
        "back where it left: {back} (left at {left_at})"
    );
    guest.leave();
    server.drain();
    server.stop();
    let level = storage.load_level().unwrap();
    let profiles: Vec<serde_json::Value> = serde_json::from_str(&level.props["agents"]).unwrap();
    assert_eq!(profiles.len(), 33);
    for visitor in visitors {
        let kept = profiles.iter().find(|p| p["name"] == visitor["name"]).unwrap();
        assert_eq!(kept["id"], visitor["id"]);
        assert_eq!(kept["dimension"], visitor["dimension"]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

impl Guest {
    /// Pumps until the server closes the connection, returning its reason.
    fn until_disconnected(&mut self, what: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        while self.disconnected.is_none() {
            self.pump();
            assert!(Instant::now() < deadline, "timed out waiting for {what}; chat: {:?}", self.chat);
            std::thread::sleep(Duration::from_millis(10));
        }
        self.disconnected.clone().unwrap()
    }

    /// Sends a command and waits for a chat line ending with `answer`.
    fn command(&mut self, command: &str, answer: &str) {
        self.client.send(Packet::Command(command.into())).unwrap();
        self.until(&format!("{command:?}'s answer {answer:?}"), |g| g.chat.iter().any(|l| l.ends_with(answer)));
    }

    fn welcomed(address: SocketAddr, name: &str) -> Self {
        let mut guest = Self::join_as(address, name);
        guest.until("the welcome", |g| g.welcomed.is_some() && g.pos.is_some());
        guest
    }
}

/// v1.13 Track 14: a guest's look and the height it clicks at reach the
/// server's placement: the half of a trapdoor, the way of a rail and the axis
/// of a pillar (`tests/look_placement.rs` has every case).
#[test]
fn a_guests_look_and_click_say_how_its_blocks_lie() {
    let dir = server_dir("placing");
    let mut server = Server::start(&dir);
    let mut guest = Guest::welcomed(server.address, NAME);
    let mut asked = 0;
    // Runs `line` until the server answers with `text`: a chunk that is
    // still loading makes a command fail.
    let until = |server: &mut Server, guest: &mut Guest, line: &str, text: &str| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !{
            server.console(line);
            let wait = Instant::now() + Duration::from_millis(500);
            let mut found = false;
            while !found && Instant::now() < wait {
                guest.pump();
                if let Ok(got) = server.lines.recv_timeout(Duration::from_millis(10)) {
                    found = got.contains(text);
                    server.seen.push(got);
                }
            }
            found
        } {
            assert!(Instant::now() < deadline, "{line:?} never gave {text:?}:\n{}", server.seen.join("\n"));
        }
    };
    until(&mut server, &mut guest, "forceload add -1 -1 0 0", "");
    for cell in ["0 199 0", "1 199 0", "2 200 0", "2 201 0", "0 201 -3"] {
        until(&mut server, &mut guest, &format!("setblock {cell} stone"), "Changed the block");
    }
    until(&mut server, &mut guest, &format!("gamemode creative {NAME}"), "");
    until(&mut server, &mut guest, &format!("tp {NAME} 0.5 200 0.5"), "Teleported");
    for item in ["oak_trapdoor", "bone_block", "rail"] {
        until(&mut server, &mut guest, &format!("give {NAME} {item}"), "Gave 1");
    }
    guest.until("the landing", |g| g.pos.is_some_and(|p| (p.y - 200.0).abs() < 0.01));
    // The eye is 1.62 above the feet. The wall is 1.5 to the east, the other
    // stone's south side 2.5 to the north.
    let (east, north) = (0.0, -std::f32::consts::FRAC_PI_2);
    let down = |by: f32, over: f32| -(by / over).atan();
    for (selected, yaw, pitch, cell, wanted) in [
        (0, east, 0.0, "1 201 0", "oak_trapdoor[facing=west,half=top]"),
        (0, east, down(0.4, 1.5), "1 201 0", "oak_trapdoor[facing=west,half=bottom]"),
        (1, north, 0.0, "0 201 -2", "bone_block[axis=z]"),
        (2, east, down(1.62, 1.0), "1 200 0", "rail[shape=east_west]"),
    ] {
        guest.input = Input { selected, yaw, pitch, ..guest.input };
        let deadline = Instant::now() + Duration::from_secs(60);
        let placed = 'placed: loop {
            assert!(Instant::now() < deadline, "no {wanted}:\n{}", server.seen.join("\n"));
            for (button, command) in [(16, "use_down"), (0, "use_up")] {
                guest.input.buttons = button;
                guest.pump();
                guest.client.send(Packet::Command(command.into())).unwrap();
                let wait = Instant::now() + Duration::from_millis(200);
                while Instant::now() < wait {
                    guest.pump();
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            asked += 1;
            server.console(&format!("execute if block {cell} air run say nothing-{asked}"));
            server.console(&format!("execute if block {cell} {wanted} run say right-{asked}"));
            server.console(&format!("say asked-{asked}"));
            let mut nothing = false;
            loop {
                let line = server.wait_reading("the answer", &mut [&mut guest], |l| l.contains(&format!("-{asked}")));
                if line.contains("right-") {
                    break 'placed true;
                } else if line.contains("asked-") {
                    break;
                }
                nothing |= line.contains("nothing-");
            }
            if !nothing {
                break false;
            }
        };
        assert!(placed, "{cell} isn't {wanted}:\n{}", server.seen.join("\n"));
        until(&mut server, &mut guest, &format!("setblock {cell} air"), "Changed the block");
    }
    guest.leave();
    server.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn status_settings_hide_the_sample_or_silence_both_probes_without_blocking_joins() {
    use voxelcraft::lan::status::{Pinged, ping};

    let dir = server_dir("status");
    let file = dir.join("server.properties");
    std::fs::write(&file, "white-list=false\nhide-online-players=true\nmax-players=1\nmotd=Private\n").unwrap();
    let server = Server::start(&dir);
    let guest = Guest::welcomed(server.address, NAME);
    let pinged = ping(&server.address.to_string()).unwrap();
    assert!(pinged.ping.is_some());
    let status = pinged.status.unwrap();
    assert_eq!(status.description.words(), "Private");
    assert!(status.version.unwrap().compatible());
    let players = status.players.unwrap();
    assert_eq!((players.online, players.max), (1, 1));
    assert!(players.sample.is_empty());
    guest.leave();
    server.stop();

    // A saved-server ping retries with a legacy probe. Neither probe
    // should disclose a version or make the server appear incompatible.
    std::fs::write(&file, "white-list=false\nenable-status=false\nmax-players=1\n").unwrap();
    let server = Server::start(&dir);
    assert_eq!(ping(&server.address.to_string()).unwrap(), Pinged::default());
    let guest = Guest::welcomed(server.address, NAME);
    guest.leave();
    server.stop();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn console_and_operator_difficulty_changes_are_saved_before_success_and_survive_restart() {
    let dir = server_dir("difficulty");
    let file = dir.join("server.properties");
    std::fs::write(&file, "white-list=false\ncustom=preserved\n").unwrap();
    let mut server = Server::start(&dir);
    server.console("difficulty normal");
    server.wait_for("console difficulty", |l| l.ends_with("The difficulty has been set to Normal"));
    assert!(std::fs::read_to_string(&file).unwrap().lines().any(|l| l == "difficulty=normal"));
    let mut guest = Guest::welcomed(server.address, NAME);
    guest.command("/difficulty hard", "difficulty hard<--[HERE]");
    assert!(std::fs::read_to_string(&file).unwrap().lines().any(|l| l == "difficulty=normal"));
    server.console(&format!("op {NAME}"));
    server.wait_reading("op", &mut [&mut guest], |l| l.ends_with("Made Alex a server operator"));
    guest.command("/difficulty hard", "The difficulty has been set to Hard");
    let properties = std::fs::read_to_string(&file).unwrap();
    assert!(properties.lines().any(|l| l == "difficulty=hard"));
    assert!(properties.lines().any(|l| l == "custom=preserved"));
    guest.leave();
    server.stop();

    let mut server = Server::start(&dir);
    server.console("difficulty hard");
    server.wait_for("restored difficulty", |l| l.ends_with("The difficulty did not change; it is already set to Hard"));
    server.stop();
    let level = Storage::new(dir.join("world")).load_level().unwrap();
    assert_eq!(level.props["difficulty"], "hard");
    let _ = std::fs::remove_dir_all(dir);
}

/// A list file as JSON.
fn list(dir: &Path, file: &str) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file} isn't JSON ({e}): {text}"))
}

/// v1.11 Track 2: Java's operator files, the permission levels guests get
/// from them, the whitelist, bans, `/kick`, a duplicate login and the save
/// commands, across the real binary and real sockets.
#[test]
fn operators_whitelist_bans_and_kicks_on_a_dedicated_server() {
    let dir = server_dir("admin");
    let mut server = Server::start(&dir);
    // `DedicatedPlayerList` creates the four files, empty.
    for file in ["ops.json", "whitelist.json", "banned-players.json", "banned-ips.json"] {
        assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), "[]", "{file}");
    }
    // Players are keyed by Java's offline UUID of the name.
    let alex_uuid = voxelcraft::commands::offline_uuid(NAME);
    let steve_uuid = voxelcraft::commands::offline_uuid("Steve");

    // A guest who isn't an operator has level 0: `/tag` (level 2) doesn't exist.
    let mut alex = Guest::welcomed(server.address, NAME);
    alex.command("/tag @s add admin", "tag @s add admin<--[HERE]");
    // `/seed` needs level 2 on a dedicated server.
    alex.command("/seed", "seed<--[HERE]");

    // `op` writes ops.json at `op-permission-level` 4, tells the new
    // operator, and the guest's level-2 and level-3 commands work.
    server.console(&format!("op {NAME}"));
    server.wait_for("the op's feedback", |l| l.ends_with(&format!("Made {NAME} a server operator")));
    let ops = list(&dir, "ops.json");
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0]["uuid"], alex_uuid.as_str());
    assert_eq!(ops[0]["name"], NAME);
    assert_eq!(ops[0]["level"], 4);
    assert_eq!(ops[0]["bypassesPlayerLimit"], false);
    alex.until("the operator notice", |g| {
        g.chat.iter().any(|l| l.ends_with(&format!("[Server: Made {NAME} a server operator]")))
    });
    alex.command("/tag @s add admin", &format!("Added tag 'admin' to {NAME}"));
    // An operator's world commands work with no host to keep them for.
    alex.command("/time set 1000", "Set time to 1000");
    alex.command("/gamerule advance_weather false", "Set advance_weather to false");
    server.console(&format!("op {NAME}"));
    server.wait_for("op's failure", |l| l.ends_with("Nothing changed. The player is already an operator"));

    // The whitelist: on, a player who isn't on it is refused with Java's
    // text; added, they join.
    server.console("whitelist on");
    server.wait_for("whitelist on", |l| l.ends_with("Whitelist is now turned on"));
    // Java writes it to `server.properties` too.
    let properties = std::fs::read_to_string(dir.join("server.properties")).unwrap();
    assert!(properties.lines().any(|l| l == "white-list=true"), "{properties}");
    let mut steve = Guest::join_as(server.address, "Steve");
    assert_eq!(steve.until_disconnected("the whitelist refusal"), "You are not white-listed on this server!");
    assert!(steve.welcomed.is_none(), "refused before joining");
    alex.command("/whitelist add Steve", "Added Steve to the whitelist");
    server.wait_for("the logged admin command", |l| l.ends_with("[Alex: Added Steve to the whitelist]"));
    assert_eq!(list(&dir, "whitelist.json")[0]["uuid"], steve_uuid.as_str());
    alex.command("/whitelist list", "There are 1 whitelisted player(s): Steve");
    let mut steve = Guest::welcomed(server.address, "Steve");

    // Keep reading both guests during the kick and ban. Waiting for the
    // caller's feedback first can strand the reason behind Steve's chunks.
    alex.client.send(Packet::Command("/kick Steve Too loud".into())).unwrap();
    server.wait_reading("the kick's leave", &mut [&mut alex, &mut steve], |l| l.contains("Steve left the game"));
    assert_eq!(steve.until_disconnected("the kick"), "Too loud");
    alex.until("the kick's feedback", |g| g.chat.iter().any(|l| l.ends_with("Kicked Steve: Too loud")));

    // `ban`: the guest is disconnected, banned-players.json has Java's
    // entry, and a rejoin is refused with the reason.
    let mut steve = Guest::welcomed(server.address, "Steve");
    server.console("ban Steve");
    server.wait_reading("the ban's feedback", &mut [&mut alex, &mut steve], |l| {
        l.ends_with("Banned Steve: Banned by an operator.")
    });
    assert_eq!(steve.until_disconnected("the ban"), "You are banned from this server");
    let bans = list(&dir, "banned-players.json");
    assert_eq!(bans[0]["uuid"], steve_uuid.as_str());
    assert_eq!(bans[0]["name"], "Steve");
    assert_eq!(bans[0]["source"], "Server");
    assert_eq!(bans[0]["expires"], "forever");
    assert!(bans[0].get("reason").is_none(), "no reason given: Java writes none");
    assert!(bans[0]["created"].as_str().is_some_and(|c| c.len() == "2026-12-11 08:40:22 +0000".len()));
    let mut again = Guest::join_as(server.address, "Steve");
    assert_eq!(
        again.until_disconnected("the ban refusal"),
        "You are banned from this server.\nReason: Banned by an operator."
    );
    server.console("banlist");
    server.wait_for("the ban list", |l| l.ends_with("Steve was banned by Server: Banned by an operator."));
    server.console("pardon Steve");
    server.wait_for("the pardon", |l| l.ends_with("Unbanned Steve"));
    let mut steve = Guest::welcomed(server.address, "Steve");
    alex.command("/list", "There are 2 of a max of 20 players online: Alex, Steve");

    // Steve isn't an operator: level-3 commands don't exist for him.
    steve.command("/kick Alex", "kick Alex<--[HERE]");

    // Logging in again from elsewhere closes the old connection.
    let mut second = Guest::join_as(server.address, "Steve");
    // v1.13 Track 11: the new one has to answer the server's mod list first.
    let deadline = Instant::now() + Duration::from_secs(60);
    while steve.disconnected.is_none() {
        second.pump();
        steve.pump();
        assert!(Instant::now() < deadline, "timed out waiting for the duplicate login; chat: {:?}", steve.chat);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(steve.disconnected.as_deref(), Some("You logged in from another location"));
    second.until("the second welcome", |g| g.welcomed.is_some());

    // The save commands.
    let mut guests = [&mut alex, &mut second];
    server.console("save-off");
    server.wait_reading("save-off", &mut guests, |l| l.ends_with("Automatic saving is now disabled"));
    server.console("save-off");
    server.wait_reading("save-off again", &mut guests, |l| l.ends_with("Saving is already turned off"));
    server.console("save-all flush");
    server.wait_reading("save-all", &mut guests, |l| l.ends_with("Saving the game (this may take a moment!)"));
    server.wait_reading("saved", &mut guests, |l| l.ends_with("Saved the game"));
    server.console("save-on");
    server.wait_reading("save-on", &mut guests, |l| l.ends_with("Automatic saving is now enabled"));
    // A guest operator's own `/save-all` is answered once the save is done.
    alex.command("/save-all", "Saved the game");

    second.leave();
    alex.leave();
    let printed = server.stop();
    assert!(printed.iter().any(|l| l.ends_with("Stopping the server")), "{}", printed.join("\n"));
    assert!(printed.iter().any(|l| l.contains("Saving worlds")), "{}", printed.join("\n"));
    // The lists outlive the server.
    assert_eq!(list(&dir, "ops.json")[0]["name"], NAME);
    assert!(list(&dir, "banned-players.json").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
