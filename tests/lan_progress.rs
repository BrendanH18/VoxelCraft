//! v1.5 Track 5: a LAN guest's advancement progress and statistics across
//! two processes: the `voxelcraft-lan` harness hosts in its own process with
//! `--save`, and this test joins it over a real socket as a guest. Its
//! progress is recorded, comes back after it leaves and rejoins, and after
//! the host saves, quits and starts again on the same folder. See
//! `docs/verification/2026-12-04-v1.5-track-5-split-screen-lan.md`.
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use voxelcraft::advancement::{self, AdvancementId, Progress};
use voxelcraft::lan::headless::PLAYERS_FILE;
use voxelcraft::lan::{Connection, Input, Packet};
use voxelcraft::session::stats::{Custom, Stats};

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

/// Java's Adventuring Time: one criterion per biome, granted by the
/// `location` trigger every 20 ticks wherever the player stands.
fn adventuring_time() -> AdvancementId {
    advancement::by_key("adventure/adventuring_time").unwrap()
}

fn biomes_visited(progress: &Progress) -> Vec<String> {
    let id = adventuring_time();
    advancement::get(id).criteria.iter().filter(|c| progress.has(id, &c.name)).map(|c| c.name.clone()).collect()
}

/// Joins as "Guest", stays at least `stay`, asks for its statistics as the
/// Statistics screen does until they show at least `min_play` ticks played,
/// and leaves: the progress and statistics the host sent it last. Play time
/// counts the host's ticks, not the clock, so a slow host (CI's macOS
/// runners) takes longer to reach `min_play`.
fn visit(address: SocketAddr, stay: Duration, min_play: u32) -> (Progress, Stats) {
    let deadline = Instant::now() + Duration::from_secs(90);
    'join: loop {
        let mut client = Connection::connect(address, "Guest").expect("the guest connects");
        let (mut progress, mut stats) = (None, None);
        let (mut joined, mut asked, mut sequence) = (None, None::<Instant>, 0);
        loop {
            assert!(Instant::now() < deadline, "the guest's visit timed out");
            for packet in client.poll().expect("the connection holds") {
                match packet {
                    Packet::Welcome { .. } => joined = Some(Instant::now()),
                    Packet::State(v) => {
                        if let Some(text) = v["advancements"].as_str() {
                            progress = Some(Progress::deserialize(text));
                        }
                        if let Some(text) = v["statistics"].as_str() {
                            stats = Some(Stats::parse(text));
                        }
                    }
                    // Its last visit is still leaving the host.
                    Packet::Disconnect(reason) if reason == "Profile already connected" => {
                        std::thread::sleep(Duration::from_millis(200));
                        continue 'join;
                    }
                    Packet::Disconnect(reason) => panic!("the host closed the connection: {reason}"),
                    _ => {}
                }
            }
            // Before asking again, which drops the answer in hand.
            if let (Some(_), Some(p), Some(s)) = (asked, &progress, &stats)
                && !biomes_visited(p).is_empty()
                && s.get(Custom::PlayTime) >= min_play
            {
                let seen = (p.clone(), s.clone());
                client.close("Player left");
                return seen;
            }
            if let Some(joined) = joined {
                sequence += 1;
                client.send(Packet::Input(Input { sequence, ..Default::default() })).unwrap();
                // Ask once the stay is over, and again every 250 ms until
                // the answer shows enough play.
                if joined.elapsed() >= stay && asked.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
                    client.send(Packet::Command("statistics".into())).unwrap();
                    asked = Some(Instant::now());
                    stats = None;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn saves() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("lan-progress-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn a_guests_progress_survives_leaving_and_the_host_restarting() {
    let dir = saves();
    let host = Host::start(&dir);

    // Recorded: the host runs the guest's triggers and counts its time.
    let (progress, stats) = visit(host.address, Duration::from_secs(2), 20);
    let biomes = biomes_visited(&progress);
    assert!(!progress.is_done(adventuring_time()), "one biome of many");
    let played = stats.get(Custom::PlayTime);
    assert!(played >= 20, "at least a second of play: {played}");
    assert_eq!(stats.get(Custom::LeaveGame), 0);

    // Leaving and rejoining: the host kept the profile.
    let (progress, stats) = visit(host.address, Duration::from_millis(500), 0);
    assert!(biomes.iter().all(|b| biomes_visited(&progress).contains(b)), "{biomes:?}");
    assert_eq!(stats.get(Custom::LeaveGame), 1, "Java counts each leave (`PlayerList.remove`)");
    assert!(stats.get(Custom::PlayTime) > played);
    let played = stats.get(Custom::PlayTime);
    host.quit();
    let saved = std::fs::read_to_string(dir.join(PLAYERS_FILE)).unwrap();
    assert!(saved.contains(r#""name":"Guest""#), "{saved}");

    // A new host process on the same folder.
    let host = Host::start(&dir);
    let (progress, stats) = visit(host.address, Duration::from_millis(500), 0);
    assert!(biomes.iter().all(|b| biomes_visited(&progress).contains(b)), "{biomes:?}");
    assert_eq!(stats.get(Custom::LeaveGame), 2, "both visits counted");
    assert!(stats.get(Custom::PlayTime) > played);
    host.quit();
    let _ = std::fs::remove_dir_all(&dir);
}
