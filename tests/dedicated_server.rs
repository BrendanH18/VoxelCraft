//! v1.11 Track 0: `voxelcraft --server` as a Java-style dedicated server,
//! across processes. The real game binary runs with no window and no host
//! player; a LAN guest joins it over a real socket, is welcomed, streams
//! chunks and sees time pass, while the server's console (its standard
//! input) runs commands as the server. `stop` saves and exits; the level
//! file holds no player, the guest's profile is kept, and after a restart
//! the guest comes back where it left. See
//! `docs/verification/2026-12-11-v1.11-track-0-foundation.md`.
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
        server.wait_for("Done", |l| l.contains("Done (") && l.contains("For help, type \"help\""));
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
    client: Connection,
    sequence: u32,
    welcomed: Option<String>,
    chunks: usize,
    /// The day time and position of the last snapshot, and the names of
    /// the other players it showed.
    time: Option<f64>,
    pos: Option<DVec3>,
    others: Vec<String>,
    chat: Vec<String>,
}

impl Guest {
    fn join(address: SocketAddr) -> Self {
        let client = Connection::connect(address, NAME).expect("the guest connects");
        Self {
            client,
            sequence: 0,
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
        for packet in self.client.poll().expect("the connection holds") {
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
                Packet::Disconnect(reason) => panic!("the server closed the connection: {reason}"),
                _ => {}
            }
        }
        if self.welcomed.is_some() {
            self.sequence += 1;
            self.client.send(Packet::Input(Input { sequence: self.sequence, ..Default::default() })).unwrap();
        }
    }

    /// Pumps until `done` holds, within two minutes.
    fn until(&mut self, what: &str, done: impl Fn(&Guest) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !done(self) {
            self.pump();
            assert!(Instant::now() < deadline, "timed out waiting for {what}; chat: {:?}", self.chat);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn leave(mut self) {
        self.client.close("Player left");
    }
}

fn server_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("dedicated-server-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // v1.11 Track 1: Java 26.4's `white-list` is on by default; this guest
    // isn't on one.
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("server.properties"), "white-list=false\n").unwrap();
    dir
}

#[test]
fn a_guest_plays_on_a_dedicated_server_and_comes_back_after_a_restart() {
    let dir = server_dir();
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
    let alone = format!("There are 1 of a max of 8 players online: {NAME}");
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
    let level = Storage::new(dir.join("world")).load_level().expect("the level file is saved");
    assert!(level.player.is_none(), "a dedicated server's level file holds no player");
    for key in ["inventory", "health", "advancements", "stats", "recipe_book"] {
        assert!(!level.props.contains_key(key), "no host {key} in the level file");
    }
    let profiles: Vec<serde_json::Value> = serde_json::from_str(&level.props["agents"]).unwrap();
    let saved = profiles.iter().find(|p| p["name"] == NAME).expect("the guest's profile is saved");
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
    let _ = std::fs::remove_dir_all(&dir);
}
