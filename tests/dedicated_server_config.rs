//! v1.11 Track 1: a dedicated server's `server.properties`, log and
//! lifecycle, across processes. The real `voxelcraft --server` binary reads
//! a properties file with a custom port, level name, game mode and message
//! of the day, writes every key back, logs Java's lines to standard output
//! and `logs/latest.log`, puts a joining guest in the configured game mode,
//! and on a restart moves the last log to a dated archive and applies
//! `force-gamemode`. See
//! `docs/verification/2026-12-11-v1.11-track-1-config-lifecycle.md`.
#![cfg(feature = "client")]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use voxelcraft::lan::{Connection, Input, Packet};

const NAME: &str = "Alex";

/// The server, in its own process, with its standard output's lines on a
/// channel.
struct Server {
    child: Child,
    stdin: ChildStdin,
    lines: mpsc::Receiver<String>,
    seen: Vec<String>,
    address: SocketAddr,
}

impl Server {
    /// Starts it on `dir` with no `--port`: the properties file decides.
    fn start(dir: &Path) -> Self {
        Self::start_with(dir, &[])
    }

    fn start_with(dir: &Path, options: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_voxelcraft"))
            .arg("--server")
            .arg(dir)
            .args(options)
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
        let port = bound.rsplit(':').next().and_then(|p| p.trim().parse::<u16>().ok()).unwrap();
        assert_ne!(port, 25565, "server-port=0 in the file chose a free port: {bound}");
        server.address.set_port(port);
        server.wait_for("Done", |l| l.contains("Done (") && l.contains("For help, type \"help\""));
        server
    }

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

    fn console(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
    }

    /// `stop`: saved, and the process exits 0. Everything it printed.
    fn stop(mut self) -> Vec<String> {
        self.console("stop");
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            while let Ok(line) = self.lines.try_recv() {
                self.seen.push(line);
            }
            if let Some(status) = self.child.try_wait().unwrap() {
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

/// A guest, keeping its game mode from the snapshots.
struct Guest {
    client: Connection,
    sequence: u32,
    welcomed: bool,
    mode: Option<String>,
}

impl Guest {
    fn join(address: SocketAddr) -> Self {
        let client = Connection::connect(address, NAME).expect("the guest connects");
        Self { client, sequence: 0, welcomed: false, mode: None }
    }

    fn pump(&mut self) {
        for packet in self.client.poll().expect("the connection holds") {
            match packet {
                Packet::Welcome { .. } => self.welcomed = true,
                Packet::State(v) => {
                    if let Some(mode) = v["self"]["mode"].as_str() {
                        self.mode = Some(mode.to_string());
                    }
                }
                Packet::Disconnect(reason) => panic!("the server closed the connection: {reason}"),
                _ => {}
            }
        }
        if self.welcomed {
            self.sequence += 1;
            self.client.send(Packet::Input(Input { sequence: self.sequence, ..Default::default() })).unwrap();
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Guest) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !done(self) {
            self.pump();
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn properties(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("server.properties")).expect("server.properties is written")
}

fn set(dir: &Path, key: &str, value: &str) {
    let text: Vec<String> = properties(dir)
        .lines()
        .map(|l| if l.starts_with(&format!("{key}=")) { format!("{key}={value}") } else { l.to_string() })
        .collect();
    std::fs::write(dir.join("server.properties"), text.join("\n") + "\n").unwrap();
}

#[test]
fn a_server_runs_from_its_properties_and_logs_as_java_does() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("dedicated-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // A hand-written file with some keys, one Java doesn't know, and a bad
    // value; the rest are missing.
    std::fs::write(
        dir.join("server.properties"),
        "# my server\nmotd=Track one\\: config\nserver-port=0\nlevel-name=custom_world\ngamemode=creative\n\
         white-list=false\nmax-players=lots\nmy-plugin.colour=red\n",
    )
    .unwrap();

    common::pack(
        &dir.join("custom_world"),
        "studio",
        &[("data/demo/dimension/rooms/studio.json", r#"{"type":"overworld","generator":{"type":"debug"}}"#)],
    );
    let mut server = Server::start(&dir);
    let file = properties(&dir);
    // Java's header (lines end in `\r\n` on Windows, as `Properties.store` ends them).
    let mut lines = file.lines();
    assert_eq!(lines.next(), Some("#Minecraft server properties"), "Java's header:\n{file}");
    assert!(lines.next().is_some_and(|l| l.starts_with('#')), "the date:\n{file}");
    for line in [
        "motd=Track one\\: config",
        "server-port=0",
        "level-name=custom_world",
        "gamemode=creative",
        "white-list=false",
        "max-players=20",
        "my-plugin.colour=red",
        "online-mode=false",
        "difficulty=easy",
        "view-distance=10",
        "pause-when-empty-seconds=60",
    ] {
        assert!(file.lines().any(|l| l == line), "{line} in the written file:\n{file}");
    }
    assert_eq!(file.lines().filter(|l| !l.starts_with('#')).count(), 74, "every key:\n{file}");
    assert!(dir.join("custom_world").is_dir() && !dir.join("world").exists(), "level-name names the world");
    for line in ["Loading properties", "Default game type: CREATIVE", "Preparing level \"custom_world\""] {
        assert!(server.seen.iter().any(|l| l.ends_with(line)), "{line}:\n{}", server.seen.join("\n"));
    }

    // A new guest joins in the configured game mode, logged as Java logs it.
    let mut guest = Guest::join(server.address);
    guest.until("creative", |g| g.mode.as_deref() == Some("creative"));
    let login = server.wait_for("the login line", |l| l.contains(" logged in with entity id "));
    assert!(login.contains(&format!("[Server thread/INFO]: {NAME}[/127.0.0.1:")), "{login}");
    server.wait_for("the join", |l| l.ends_with(&format!("System chat: {NAME} joined the game")));
    // A status ping (Track 3) reports the properties' `motd` and
    // `max-players` and the guest online.
    let pinged = voxelcraft::lan::status::ping(&server.address.to_string()).expect("the ping connects");
    let status = pinged.status.expect("the server answers the status request");
    assert_eq!(status.description.words(), "Track one: config");
    let players = status.players.expect("players");
    assert_eq!((players.online, players.max, players.sample), (1, 20, vec![NAME.to_string()]));
    guest.client.send(Packet::Chat("hello".into())).unwrap();
    let sent = Instant::now() + Duration::from_millis(500);
    guest.until("the chat to go", |_| Instant::now() > sent);
    server.wait_for("the chat", |l| l.ends_with(&format!("[Not Secure] <{NAME}> hello")));
    server.console("seed");
    server.wait_for("the console's feedback", |l| l.contains("System chat: Seed: ["));
    guest.client.close("Player left");
    server.wait_for("the leave", |l| l.ends_with(&format!("System chat: {NAME} left the game")));
    let printed = server.stop();
    for line in [
        "System chat: Stopping the server",
        "Stopping server",
        "Saving players",
        "Saving worlds",
        "Saving chunks for level 'ServerLevel[custom_world]'/minecraft:overworld",
        "Saving chunks for level 'ServerLevel[custom_world]'/demo:rooms/studio",
    ] {
        assert!(printed.iter().any(|l| l.ends_with(line)), "{line}:\n{}", printed.join("\n"));
    }
    assert!(printed.iter().any(|l| l.contains(" lost connection: ")), "{}", printed.join("\n"));

    // The log file has what standard output had.
    let log = std::fs::read_to_string(dir.join("logs/latest.log")).expect("logs/latest.log");
    for line in ["Loading properties", "Done (", "logged in with entity id", "joined the game", "Stopping server"] {
        assert!(log.contains(line), "{line} in latest.log:\n{log}");
    }
    assert!(log.lines().all(|l| l.starts_with('[') && l.contains("] [")), "Java's format:\n{log}");
    assert_eq!(properties(&dir), file, "stopping leaves the file as written");

    // A restart moves the last log to a dated archive; `force-gamemode`
    // puts the returning creative guest in the new default.
    set(&dir, "gamemode", "adventure");
    set(&dir, "force-gamemode", "true");
    let mut server = Server::start(&dir);
    let archives: Vec<PathBuf> = std::fs::read_dir(dir.join("logs"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_str().unwrap().ends_with("-1.log.gz"))
        .collect();
    assert_eq!(archives.len(), 1, "one archive: {archives:?}");
    let name = archives[0].file_name().unwrap().to_str().unwrap();
    assert!(name.len() == "YYYY-MM-DD-1.log.gz".len() && name.as_bytes()[4] == b'-', "{name}");
    let old = voxelcraft::nbt::binary::gunzip(&std::fs::read(&archives[0]).unwrap()).unwrap();
    assert_eq!(String::from_utf8(old).unwrap(), log, "the archive is the last run's log");
    let log = std::fs::read_to_string(dir.join("logs/latest.log")).unwrap();
    assert!(!log.contains("joined the game"), "a new latest.log:\n{log}");
    let mut guest = Guest::join(server.address);
    guest.until("adventure", |g| g.mode.as_deref() == Some("adventure"));
    guest.client.close("Player left");
    server.wait_for("the leave", |l| l.ends_with("left the game"));
    server.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.14 Track 0: `level-type`, `generator-settings`, `generate-structures`
/// and `--bonusChest` make the new world, which says so in its own file and
/// to a guest; what a file gets wrong is logged as Java logs it.
#[test]
fn a_new_world_is_of_the_servers_level_type() {
    use voxelcraft::world::world_type::{BonusChest, WorldOptions};
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("dedicated-type-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("server.properties"),
        "server-port=0\nwhite-list=false\nlevel-type=FLAT\ngenerate-structures=false\n\
         generator-settings={\"layers\":[{\"block\":\"nope\",\"height\":1},{\"block\":\"stone\",\"height\":3}]}\n",
    )
    .unwrap();
    let mut server = Server::start_with(&dir, &["--bonusChest"]);
    let printed = server.seen.join("\n");
    assert!(printed.contains("/ERROR]: Unknown registry key") && printed.contains("minecraft:nope"), "{printed}");
    assert!(printed.contains("/ERROR]: Unknown biome, defaulting to plains"), "{printed}");
    let mut client = Connection::connect(server.address, NAME).expect("the guest connects");
    let deadline = Instant::now() + Duration::from_secs(60);
    let options = 'welcome: loop {
        assert!(Instant::now() < deadline, "no welcome");
        for packet in client.poll().expect("the connection holds") {
            if let Packet::Welcome { options, .. } = packet {
                break 'welcome options;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    client.close("Player left");
    server.wait_for("the leave", |l| l.ends_with("left the game"));
    server.stop();
    let saved = voxelcraft::world::storage::Storage::new(dir.join("world")).load_level().unwrap();
    let read = WorldOptions::from_props(&saved.props).unwrap();
    assert_eq!(read, *options);
    assert!(read.is_flat() && !read.structures);
    assert_eq!(BonusChest::from_props(&saved.props), BonusChest::Placed);

    // An unknown one is an ordinary world.
    std::fs::remove_dir_all(dir.join("world")).unwrap();
    set(&dir, "level-type", "largebiomes");
    let server = Server::start(&dir);
    let warned = "/WARN]: Failed to parse level-type largebiomes, defaulting to minecraft:normal";
    assert!(server.seen.iter().any(|l| l.contains(warned)), "{}", server.seen.join("\n"));
    server.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
