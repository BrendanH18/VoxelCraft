//! v1.10 Track 1: LAN players in their own dimensions, across processes. The
//! `voxelcraft-lan` harness hosts in its own process with `--save`; two
//! guests join it over real sockets. One goes to the Nether alone (the
//! harness's `dimension` command runs a Nether portal's trip) while the
//! other stays in the Overworld, each receiving its own level's chunks. Each
//! player's level is saved, and comes back when the host restarts on the same
//! folder; the traveller then returns alone. See
//! `docs/verification/2026-12-10-v1.10-track-1-per-player-dimensions.md`.
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use voxelcraft::lan::headless::PLAYERS_FILE;
use voxelcraft::lan::{Connection, Input, Packet};
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::CHUNK_SIZE;

/// The harness host, in its own process.
struct Host {
    child: Child,
    out: BufReader<ChildStdout>,
    address: SocketAddr,
}

impl Host {
    fn start(saves: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_voxelcraft-lan"))
            .args(["--host-lan", "127.0.0.1:0", "--ticks", "36000", "--save"])
            .arg(saves)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the harness starts");
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let address = line.trim().rsplit(' ').next().and_then(|a| a.parse().ok());
        let address = address.unwrap_or_else(|| panic!("no address in {line:?}"));
        Self { child, out, address }
    }

    /// `quit`: the host closes, saving everyone, and exits.
    fn quit(mut self) {
        writeln!(self.child.stdin.as_mut().unwrap(), "quit").unwrap();
        let mut rest = String::new();
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                self.out.read_line(&mut rest).unwrap();
                assert!(status.success(), "the host exits cleanly: {status} {rest}");
                assert_eq!(rest.trim(), "LAN harness closed");
                return;
            }
            assert!(Instant::now() < deadline, "the host didn't quit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A guest, keeping count of what its level has sent since it was last
/// welcomed.
struct Guest {
    name: &'static str,
    client: Connection,
    sequence: u32,
    /// The level of the last `Welcome`.
    dimension: Option<String>,
    /// How many welcomes have come.
    welcomes: usize,
    /// Chunks since the last welcome, and how many of them are mostly
    /// netherrack.
    chunks: usize,
    nether_chunks: usize,
    /// The level the last snapshot named.
    state_dimension: Option<String>,
    errors: Vec<String>,
}

impl Guest {
    fn join(address: SocketAddr, name: &'static str) -> Self {
        let client = Connection::connect(address, name).expect("the guest connects");
        Self {
            name,
            client,
            sequence: 0,
            dimension: None,
            welcomes: 0,
            chunks: 0,
            nether_chunks: 0,
            state_dimension: None,
            errors: Vec::new(),
        }
    }

    /// Reads what has come and sends an idle input, as a client does each tick.
    fn pump(&mut self) {
        for packet in self.client.poll().expect("the connection holds") {
            match packet {
                Packet::Welcome { dimension, .. } => {
                    self.dimension = Some(dimension);
                    self.welcomes += 1;
                    self.chunks = 0;
                    self.nether_chunks = 0;
                }
                Packet::Chunk { data, .. } => {
                    self.chunks += 1;
                    // Mostly netherrack: a Nether chunk (an Overworld one
                    // may hold a ruined portal's few blocks).
                    let n = CHUNK_SIZE;
                    let netherrack = (0..n)
                        .flat_map(|x| (0..n).flat_map(move |y| (0..n).map(move |z| (x, y, z))))
                        .filter(|&(x, y, z)| data.get(x, y, z) == Block::NETHERRACK)
                        .count();
                    if netherrack > n * n * n / 8 {
                        self.nether_chunks += 1;
                    }
                }
                Packet::State(v) => {
                    if let Some(d) = v["dimension"].as_str() {
                        self.state_dimension = Some(d.to_owned());
                    }
                }
                Packet::Chat(line) if line.starts_with("Error") => self.errors.push(line),
                Packet::Disconnect(reason) => panic!("{}: the host closed the connection: {reason}", self.name),
                _ => {}
            }
        }
        if self.welcomes > 0 {
            self.sequence += 1;
            self.client.send(Packet::Input(Input { sequence: self.sequence, ..Default::default() })).unwrap();
        }
    }

    fn command(&mut self, text: &str) {
        self.client.send(Packet::Command(text.into())).unwrap();
    }

    fn leave(mut self) {
        self.client.close("Player left");
    }
}

/// Pumps every guest until `done` holds for all of them.
fn until(guests: &mut [&mut Guest], what: &str, done: impl Fn(&Guest) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        for g in guests.iter_mut() {
            g.pump();
            assert!(g.errors.is_empty(), "{}: {:?}", g.name, g.errors);
        }
        if guests.iter().all(|g| done(g)) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn in_level(g: &Guest, dimension: &str) -> bool {
    g.dimension.as_deref() == Some(dimension) && g.state_dimension.as_deref() == Some(dimension) && g.chunks >= 8
}

fn saved_dimension(dir: &Path, name: &str) -> String {
    let saved = std::fs::read_to_string(dir.join(PLAYERS_FILE)).unwrap();
    let list: Vec<serde_json::Value> = serde_json::from_str(&saved).unwrap();
    let p = list.iter().find(|p| p["name"] == name).unwrap_or_else(|| panic!("{name} saved: {saved}"));
    p["dimension"].as_str().unwrap_or_else(|| panic!("{name}'s level saved: {saved}")).to_owned()
}

fn saves() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("lan-dimensions-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_guest_goes_to_the_nether_alone_and_its_level_survives_a_restart() {
    let dir = saves();
    let host = Host::start(&dir);
    let mut stay = Guest::join(host.address, "Stay");
    let mut rover = Guest::join(host.address, "Rover");
    until(&mut [&mut stay, &mut rover], "both in the Overworld", |g| in_level(g, "overworld"));
    assert_eq!(stay.nether_chunks, 0);

    // Rover goes alone: welcomed to the Nether, which streams to it, while
    // Stay is never welcomed again and keeps the Overworld's chunks.
    rover.command("dimension nether");
    until(&mut [&mut stay, &mut rover], "Rover in the Nether", |g| {
        g.name == "Stay" || (in_level(g, "nether") && g.nether_chunks >= 4)
    });
    let stay_chunks = stay.chunks;
    // Stay goes on playing in the Overworld meanwhile.
    until(&mut [&mut stay, &mut rover], "a while longer", |g| g.name == "Rover" || g.sequence >= 60);
    assert_eq!(stay.welcomes, 1, "the Overworld player isn't moved");
    assert_eq!(stay.dimension.as_deref(), Some("overworld"));
    assert_eq!(stay.state_dimension.as_deref(), Some("overworld"));
    assert!(stay.chunks >= stay_chunks);
    assert_eq!(stay.nether_chunks, 0, "no Nether chunks reach the Overworld player");
    assert_eq!(rover.welcomes, 2);
    stay.leave();
    rover.leave();
    host.quit();
    assert_eq!(saved_dimension(&dir, "Rover"), "nether");
    assert_eq!(saved_dimension(&dir, "Stay"), "overworld");

    // A new host on the same folder: each comes back in its own level.
    let host = Host::start(&dir);
    let mut rover = Guest::join(host.address, "Rover");
    let mut stay = Guest::join(host.address, "Stay");
    until(&mut [&mut stay, &mut rover], "each back in its level", |g| match g.name {
        "Rover" => in_level(g, "nether") && g.nether_chunks >= 4,
        _ => in_level(g, "overworld"),
    });
    assert_eq!((rover.welcomes, stay.welcomes), (1, 1), "welcomed straight to its own level");

    // Rover returns alone.
    rover.command("dimension overworld");
    until(&mut [&mut stay, &mut rover], "Rover back in the Overworld", |g| in_level(g, "overworld"));
    assert_eq!(rover.welcomes, 2);
    assert_eq!(stay.welcomes, 1);
    assert_eq!(rover.nether_chunks, 0, "only the Overworld's chunks since its welcome");
    stay.leave();
    rover.leave();
    host.quit();
    assert_eq!(saved_dimension(&dir, "Rover"), "overworld");
    let _ = std::fs::remove_dir_all(&dir);
}
