//! v1.13 Track 11: guests and hosts with mods, each in a process of its
//! own, since the numbers of blocks and items are given out once for each
//! process. This one has registered [`OURS`]; the servers it meets are real
//! `voxelcraft --server` programs with other folders.
#![cfg(feature = "client")]

#[path = "fixtures/mods/support.rs"]
#[allow(dead_code)]
mod support;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::inventory::{Stack, stack_to_string};
use voxelcraft::item::Item;
use voxelcraft::lan::mods::ModList;
use voxelcraft::lan::{Connection, GAME_VERSION, Input, PROTOCOL, Packet, status};
use voxelcraft::mods::{Installed, Side};
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::terrain::Generator;

type Files = &'static [(&'static str, &'static str)];

const GEMS: Files = &[
    ("gems/mod.json", r#"{"id": "gems", "name": "Gems", "version": "1.0.0", "api": 1}"#),
    ("gems/content/blocks/ruby_ore.json", r#"{"name": "Ruby Ore"}"#),
    ("gems/content/items/ruby.json", r#"{"name": "Ruby"}"#),
];
const ALLOYS: Files = &[
    ("alloys/mod.json", r#"{"id": "alloys", "name": "Alloys", "version": "0.1.0", "api": 1}"#),
    ("alloys/content/blocks/bronze.json", r#"{"facing": "horizontal"}"#),
];
const SPARE: Files = &[
    ("spare/mod.json", r#"{"id": "spare", "name": "Spare", "version": "3.0.0", "api": 1}"#),
    ("spare/content/items/part.json", "{}"),
];
/// Custom mobs without an egg are the server's business.
const WOLVES: Files = &[
    ("wolves/mod.json", r#"{"id": "wolves", "name": "Wolves", "version": "1.0.0", "api": 1}"#),
    ("wolves/content/mobs/ash_wolf.json", r#"{"name": "Ash Wolf", "base": "minecraft:wolf"}"#),
];
/// With one, it adds an item.
const EGGS: Files = &[
    ("eggs/mod.json", r#"{"id": "eggs", "name": "Eggs", "version": "1.0.0", "api": 1}"#),
    ("eggs/content/mobs/ember_wolf.json", r#"{"name": "Ember Wolf", "base": "minecraft:wolf", "egg": {}}"#),
];
const NEWER_GEMS: Files = &[
    ("gems/mod.json", r#"{"id": "gems", "name": "Gems", "version": "2.0.0", "api": 1}"#),
    ("gems/content/blocks/ruby_ore.json", r#"{"name": "Ruby Ore"}"#),
    ("gems/content/items/ruby.json", r#"{"name": "Ruby"}"#),
];
/// The same version, with a block that turns the other way.
const OTHER_ALLOYS: Files = &[
    ("alloys/mod.json", r#"{"id": "alloys", "name": "Alloys", "version": "0.1.0", "api": 1}"#),
    ("alloys/content/blocks/bronze.json", r#"{"facing": "axis"}"#),
];

/// What this process has.
const OURS: [Files; 3] = [GEMS, ALLOYS, SPARE];

/// A folder with these mods under its `mods`, removed at the end.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn new(name: &str, mods: &[Files]) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mods-lan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let folder = Self(dir);
        for (path, text) in mods.iter().flat_map(|m| m.iter()) {
            folder.put(&format!("mods/{path}"), text.as_bytes());
        }
        folder.put("server.properties", b"white-list=false\npause-when-empty-seconds=0\nlevel-seed=1\n");
        folder
    }

    fn put(&self, path: &str, bytes: &[u8]) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

/// This process's mods, registered as the game does it at launch.
fn ours() -> &'static Installed {
    static OURS_INSTALLED: OnceLock<Installed> = OnceLock::new();
    OURS_INSTALLED.get_or_init(|| {
        let folder = Folder::new("ours", &OURS);
        let mut installed = Installed::load(&folder.0.join("mods"));
        voxelcraft::mods::launch::register(&mut installed).unwrap();
        assert_eq!(installed.mods().len(), 3, "{:?}", installed.refused());
        installed
    })
}

struct Server {
    child: Child,
    lines: mpsc::Receiver<String>,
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
        let lines = lines(&mut child);
        let mut server = Self { child, lines, seen: Vec::new(), address: ([127, 0, 0, 1], 0).into() };
        let bound = server.wait_for("Starting VoxelCraft server on ", None);
        server.address.set_port(bound.rsplit(':').next().unwrap().trim().parse().unwrap());
        server.wait_for("Done (", None);
        server
    }

    /// The next line with `text`, reading `guest` meanwhile as its game
    /// would.
    #[track_caller]
    fn wait_for(&mut self, text: &str, mut guest: Option<&mut Guest>) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(guest) = &mut guest {
                guest.pump();
            }
            if let Ok(line) = self.lines.recv_timeout(Duration::from_millis(10)) {
                self.seen.push(line.clone());
                if line.contains(text) {
                    return line;
                }
            }
            assert!(Instant::now() < deadline, "no \"{text}\"; the server printed:\n{}", self.seen.join("\n"));
        }
    }

    fn console(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    /// Runs `line` until the server answers with `text`: a chunk that is
    /// still loading makes a command fail.
    #[track_caller]
    fn until(&mut self, line: &str, text: &str, guest: &mut Guest) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            self.console(line);
            let wait = Instant::now() + Duration::from_millis(500);
            while Instant::now() < wait {
                guest.pump();
                if let Ok(got) = self.lines.recv_timeout(Duration::from_millis(10)) {
                    let found = got.contains(text);
                    self.seen.push(got);
                    if found {
                        return;
                    }
                }
            }
        }
        panic!("\"{line}\" never gave \"{text}\"; the server printed:\n{}", self.seen.join("\n"));
    }

    /// Stops it and returns every line it printed.
    fn stop(mut self) -> Vec<String> {
        self.console("stop");
        let deadline = Instant::now() + Duration::from_secs(60);
        while let Ok(line) = self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            self.seen.push(line);
        }
        let status = self.child.wait().unwrap();
        assert!(status.success(), "{status}:\n{}", self.seen.join("\n"));
        std::mem::take(&mut self.seen)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lines(child: &mut Child) -> mpsc::Receiver<String> {
    let out = BufReader::new(child.stdout.take().unwrap());
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in out.lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    lines
}

/// The headless LAN program, which never has mods.
fn harness(args: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_voxelcraft-lan")).args(args).stdout(Stdio::piped()).spawn().unwrap()
}

/// A guest that keeps the world and the inventory it is sent.
struct Guest {
    client: Connection,
    world: Option<World>,
    pos: Option<DVec3>,
    inventory: String,
    input: Input,
    disconnected: Option<String>,
}

impl Guest {
    fn new(client: Connection) -> Self {
        let input = Input::default();
        Self { client, world: None, pos: None, inventory: String::new(), input, disconnected: None }
    }

    fn join(address: SocketAddr) -> Self {
        // As the game does, with the mods' names.
        let mods = ModList::of(ours(), Side::Client, true);
        Self::new(Connection::connect_with(address, "Alex", mods).unwrap())
    }

    fn pump(&mut self) {
        if self.disconnected.is_some() {
            return;
        }
        for packet in self.client.poll().unwrap_or_else(|e| panic!("the connection broke without a reason: {e}")) {
            match packet {
                Packet::Welcome { seed, .. } => {
                    self.world = Some(World::new_remote(Arc::new(Generator::new(seed)), 2));
                }
                Packet::Chunk { pos, data } => self.world.as_mut().unwrap().receive_chunk(pos, data),
                Packet::Edits { pos, cells } => self.world.as_mut().unwrap().receive_edits(pos, &cells),
                Packet::State(v) => {
                    if let Some([x, y, z]) = v["self"]["pos"].as_array().map(Vec::as_slice) {
                        self.pos = Some([x, y, z].map(|c| c.as_f64().unwrap()).into());
                    }
                }
                Packet::InventoryPart { bytes, .. } => self.inventory.push_str(&String::from_utf8_lossy(&bytes)),
                Packet::Disconnect(reason) => {
                    self.disconnected = Some(reason);
                    return;
                }
                _ => {}
            }
        }
        if self.world.is_some() {
            self.input.sequence += 1;
            self.client.send(Packet::Input(self.input)).unwrap();
        }
    }

    #[track_caller]
    fn until(&mut self, what: &str, done: impl Fn(&Guest) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(self) {
            assert!(self.disconnected.is_none(), "{:?} while waiting for {what}", self.disconnected);
            assert!(Instant::now() < deadline, "no {what}");
            self.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The reason it was turned away with, before anything of the world.
    #[track_caller]
    fn refused(&mut self) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.disconnected.is_none() {
            assert!(Instant::now() < deadline, "not refused");
            self.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(self.world.is_none() && self.pos.is_none() && self.inventory.is_empty());
        self.disconnected.clone().unwrap()
    }

    fn sees(&self, pos: IVec3, block: Block) -> bool {
        self.world.as_ref().is_some_and(|w| w.get_block(pos) == Some(block))
    }

    fn has(&self, item: &str, count: u8) -> bool {
        let stack = Stack::new(Item::from_name(item).unwrap(), count);
        self.inventory.contains(&stack_to_string(Some(stack)))
    }
}

/// Speaks the handshake by hand, as a guest that finds nothing wrong
/// whatever the host's list says, and returns what the host does then.
fn insist(address: SocketAddr, name: &str, list: ModList) -> Guest {
    let mut client = Connection::new(TcpStream::connect(address).unwrap()).unwrap();
    client.send(Packet::Hello { protocol: PROTOCOL, version: GAME_VERSION.into(), profile: name.into() }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "no list");
        match client.poll().unwrap().pop() {
            Some(Packet::HostMods(_)) => break,
            Some(_) => panic!("something else before the list"),
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    client.send(Packet::GuestMods(list)).unwrap();
    Guest::new(client)
}

#[test]
fn players_with_the_same_mods_share_their_blocks_and_items() {
    let folder = Folder::new("same", &[GEMS, ALLOYS, SPARE, WOLVES]);
    // Code alone is the server's business too.
    folder.put("mods/guard/mod.json", &support::manifest("guard", serde_json::json!({"server": "m.wasm"})));
    folder.put("mods/guard/m.wasm", &support::puppet());
    let mut server = Server::start(&folder.0);
    let mut guest = Guest::join(server.address);
    guest.until("the welcome", |g| g.world.is_some() && g.pos.is_some());
    let ids: Vec<&str> = guest.client.host_mods().unwrap().mods().iter().map(|m| &*m.id).collect();
    assert_eq!(ids, ["alloys", "gems", "guard", "spare", "wolves"]);

    // It sees the server's blocks as what they are, by number.
    server.console("gamemode creative Alex");
    server.until("forceload add 0 0", "", &mut guest);
    server.until("setblock 0 199 0 stone", "Changed the block", &mut guest);
    server.until("tp Alex 0.5 200 0.5", "Teleported Alex", &mut guest);
    server.until("setblock 2 199 0 gems:ruby_ore", "Changed the block", &mut guest);
    server.until("setblock 0 199 2 alloys:bronze[facing=west]", "Changed the block", &mut guest);
    let ruby_ore = Block::from_name("gems:ruby_ore").unwrap();
    let bronze = Block::from_name("alloys:bronze").unwrap();
    let west = voxelcraft::mods::content::with_property(bronze, "facing", "west").unwrap();
    assert_ne!(west, bronze);
    guest.until("the blocks", |g| g.sees(IVec3::new(2, 199, 0), ruby_ore) && g.sees(IVec3::new(0, 199, 2), west));

    // It holds the server's items, and places one.
    server.until("give Alex alloys:bronze 7", "Gave 7", &mut guest);
    server.until("give Alex gems:ruby 3", "Gave 3", &mut guest);
    guest.until("the items", |g| g.has("alloys:bronze", 7) && g.has("gems:ruby", 3));
    // Eyes are 1.62 above the feet; the top of the ore is 2 ahead.
    guest.input.pitch = -(1.62f32 / 2.0).atan();
    guest.until("the landing", |g| g.pos.is_some_and(|p| (p.y - 200.0).abs() < 0.01));
    let placed = |g: &Guest| {
        let there = g.world.as_ref().unwrap().get_block(IVec3::new(2, 200, 0));
        there.is_some_and(|b| b.name() == "alloys:bronze")
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while !placed(&guest) {
        assert!(Instant::now() < deadline, "the guest places the block");
        for (button, command) in [(16, "use_down"), (0, "use_up")] {
            guest.input.buttons = button;
            guest.pump();
            guest.client.send(Packet::Command(command.into())).unwrap();
            let wait = Instant::now() + Duration::from_millis(400);
            while Instant::now() < wait {
                guest.pump();
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    server.until("execute if block 2 200 0 alloys:bronze run say it-is-bronze", "it-is-bronze", &mut guest);

    // And the status says so, for a player with these mods and one without.
    let listed = status::ping(&server.address.to_string()).unwrap().status.unwrap().mods.unwrap();
    assert_eq!((listed.count, listed.list.as_ref().unwrap().mods().len()), (5, 5));
    assert!(listed.joinable(&ModList::of(ours(), Side::Client, true)) && !listed.joinable(&ModList::default()));
    guest.client.close("Player left");
    server.stop();
}

#[test]
fn every_difference_is_named_on_both_sides() {
    ours();
    let folder = Folder::new("other", &[NEWER_GEMS, OTHER_ALLOYS, EGGS, WOLVES]);
    folder.put(
        "server.properties",
        b"white-list=false\npause-when-empty-seconds=0\nlevel-seed=1\nhide-online-players=true\n",
    );
    let mut server = Server::start(&folder.0);
    let line = "missing eggs 1.0.0; another version: gems 1.0.0 instead of 2.0.0; \
                other blocks or items in alloys 0.1.0; not on the server: spare 3.0.0";
    let reason = format!("Your mods don't match the server's: {line}");

    // The guest finds out itself, and has the names for its screen. The
    // server still says who couldn't join and why, in one line.
    let mut guest = Guest::join(server.address);
    assert_eq!(guest.refused(), reason);
    let found = guest.client.take_refusal().expect("the guest's own refusal");
    let names = |mods: &[voxelcraft::lan::mods::Entry]| mods.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!((names(&found.missing), names(&found.different)), (vec!["Eggs".into()], vec!["Alloys".into()]));
    assert_eq!((names(&found.extra), found.versions.len()), (vec!["Spare".into()], 1));
    let logged = server.wait_for("can't join", None);
    assert!(logged.ends_with(&format!("Alex can't join, their mods don't match: {line}")), "{logged}");

    // A guest that doesn't check is refused by the server.
    let mut liar = insist(server.address, "Liar", ModList::registered());
    assert_eq!(liar.refused(), reason);
    server.wait_for("Liar can't join, their mods don't match: ", None);
    // The headless program has no mods.
    let out = harness(&["--join", &server.address.to_string(), "--ticks", "200"]).wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(
        said.trim(),
        "Your mods don't match the server's: missing alloys 0.1.0, eggs 1.0.0, gems 2.0.0",
        "and nothing of the world"
    );
    server.wait_for("Loopback can't join", None);

    // Another version hears about that and not about mods.
    let mut old = Connection::new(TcpStream::connect(server.address).unwrap()).unwrap();
    old.send(Packet::Hello { protocol: PROTOCOL - 1, version: GAME_VERSION.into(), profile: "Old".into() }).unwrap();
    assert!(Guest::new(old).refused().starts_with("Version mismatch"));

    // This server hides its players, so its mods have no names here; that
    // they don't fit can still be told.
    let listed = status::ping(&server.address.to_string()).unwrap().status.unwrap().mods.unwrap();
    assert_eq!((listed.count, &listed.list), (4, &None));
    assert!(!listed.joinable(&ModList::registered()) && !listed.joinable(&ModList::default()));

    let printed = server.stop();
    let refusals = printed.iter().filter(|l| l.contains("can't join")).count();
    assert_eq!(refusals, 3, "{}", printed.join("\n"));
    assert!(!printed.iter().any(|l| l.contains("joined the game")));
}

#[test]
fn a_host_without_mods_is_as_before_but_turns_content_away() {
    ours();
    let folder = Folder::new("none", &[]);
    let mut server = Server::start(&folder.0);
    let reason = "Your mods don't match the server's: \
                  not on the server: alloys 0.1.0, gems 1.0.0, spare 3.0.0";
    let mut guest = Guest::join(server.address);
    assert_eq!(guest.refused(), reason);
    assert_eq!(guest.client.take_refusal().unwrap().extra.len(), 3);
    assert_eq!(insist(server.address, "Liar", ModList::registered()).refused(), reason);
    // The program without mods joins as ever, and gets the world.
    let out = harness(&["--join", &server.address.to_string(), "--ticks", "60"]).wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(said.contains("handshake in") && said.contains("first chunk in"), "{said}");
    server.wait_for("Loopback joined the game", None);
    assert_eq!(status::ping(&server.address.to_string()).unwrap().status.unwrap().mods, None);
    server.stop();

    // The headless program as a host says the same.
    let mut host = harness(&["--host-lan", "127.0.0.1:0", "--ticks", "1200"]);
    let first = lines(&mut host).recv_timeout(Duration::from_secs(60)).unwrap();
    let address: SocketAddr = first.rsplit(' ').next().unwrap().parse().unwrap();
    let refused = Guest::join(address).refused();
    let _ = host.kill();
    let _ = host.wait();
    assert_eq!(refused, reason);
}
