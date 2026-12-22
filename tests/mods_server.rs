//! v1.13: the real `voxelcraft --server` program with a mods folder. The mod
//! is read before the options are, its block and mob are in the world, and
//! the world keeps both while the mod is away.
#![cfg(feature = "client")]

#[path = "fixtures/mods/commander.rs"]
mod commander;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    lines: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Server {
    fn start(dir: &Path, extra: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_voxelcraft"))
            .arg("--server")
            .arg(dir)
            .args(["--port", "0"])
            .args(extra)
            .env("RUST_LOG", "info")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the server starts");
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Self { child, lines, seen: Vec::new() };
        server.wait_for("Done (");
        server
    }

    fn wait_for(&mut self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while let Ok(line) = self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            let found = line.contains(text);
            self.seen.push(line);
            if found {
                return;
            }
        }
        panic!("no \"{text}\"; the server printed:\n{}", self.seen.join("\n"));
    }

    fn console(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    /// Runs `line` until the server answers with `text`: a chunk that is
    /// still loading makes a command fail.
    fn until(&mut self, line: &str, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            self.console(line);
            let wait = Instant::now() + Duration::from_millis(500);
            while let Ok(got) = self.lines.recv_timeout(wait.saturating_duration_since(Instant::now())) {
                let found = got.contains(text);
                self.seen.push(got);
                if found {
                    return;
                }
            }
        }
        panic!("\"{line}\" never gave \"{text}\"; the server printed:\n{}", self.seen.join("\n"));
    }

    /// Starts it on a world it refuses, and returns what it printed.
    fn refused(dir: &Path, extra: &[&str]) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_voxelcraft"))
            .arg("--server")
            .arg(dir)
            .args(["--port", "0"])
            .args(extra)
            .env("RUST_LOG", "info")
            .stdin(Stdio::null())
            .output()
            .expect("the server runs");
        let printed = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{printed}");
        assert!(!printed.contains("Done ("), "{printed}");
        printed
    }

    /// Stops it and returns everything it printed.
    fn stop(mut self) -> String {
        self.console("stop");
        let deadline = Instant::now() + Duration::from_secs(60);
        while let Ok(line) = self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            self.seen.push(line);
        }
        let status = self.child.wait().unwrap();
        assert!(status.success(), "{status}:\n{}", self.seen.join("\n"));
        self.seen.join("\n")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_server_plays_a_mods_block_and_mob_and_keeps_them_without_it() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mods-server-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let gems = dir.join("mods/gems");
    for (path, text) in [
        ("mod.json", r#"{"id": "gems", "name": "Gems", "version": "1.0.0", "api": 1}"#),
        ("content/blocks/ruby_ore.json", r#"{"name": "Ruby Ore"}"#),
        ("content/mobs/ember_wolf.json", r#"{"name": "Ember Wolf", "base": "minecraft:wolf", "egg": {}}"#),
    ] {
        let path = gems.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::write(dir.join("server.properties"), "white-list=false\npause-when-empty-seconds=0\nlevel-seed=1\n").unwrap();

    let mut server = Server::start(&dir, &[]);
    assert!(server.seen.iter().any(|l| l.contains("mod gems 1.0.0 (Gems) loaded")), "{}", server.seen.join("\n"));
    server.console("forceload add 0 0");
    server.until("setblock 0 200 0 stone", "Changed the block");
    server.until("setblock 0 201 0 gems:ruby_ore", "Changed the block");
    server.until("execute if block 0 201 0 gems:ruby_ore run say it-is-ruby", "it-is-ruby");
    server.until("summon gems:ember_wolf 0.5 202 0.5", "Ember Wolf");
    server.stop();

    // v1.13 Track 9: without the mod it says which, and what to do, and
    // leaves the world alone.
    let level = fs::read(dir.join("world/level.txt")).unwrap();
    let printed = Server::refused(&dir, &["--no-mods"]);
    assert!(printed.contains("mod gems: Gems 1.0.0 isn't installed"), "{printed}");
    assert!(printed.contains("start with --allow-missing-mods to open the world without them"), "{printed}");
    assert_eq!(fs::read(dir.join("world/level.txt")).unwrap(), level);

    // Without the mod the block and the mob are still there, and a save
    // writes both again.
    let mut server = Server::start(&dir, &["--no-mods", "--allow-missing-mods"]);
    server.until("execute unless block 0 201 0 air run say still-there", "still-there");
    server.until("fill 0 200 0 0 202 0 dirt replace air", "Successfully filled 1 block");
    server.until("setblock 1 200 0 stone", "Changed the block");
    server.until("execute if entity @e[type=wolf] run say a-wolf", "a-wolf");
    let printed = server.stop();
    assert!(!printed.contains("mod gems 1.0.0 (Gems) loaded"), "{printed}");

    // The world remembers it for as long as it is away.
    let level = fs::read_to_string(dir.join("world/level.txt")).unwrap();
    assert!(level.contains(r#"{"id":"gems","missing":true,"name":"Gems","version":"1.0.0"}"#), "{level}");
    Server::refused(&dir, &["--no-mods"]);

    let mut server = Server::start(&dir, &[]);
    server.until("execute if block 0 201 0 gems:ruby_ore run say ruby-again", "ruby-again");
    server.until("kill @e[type=wolf]", "Killed Ember Wolf");
    server.stop();
    fs::remove_dir_all(dir).unwrap();
}

/// v1.13 Track 8: the mod's `data/` is a data pack on a server, which reads
/// none of its `assets/`.
#[test]
fn a_server_runs_a_mods_data_and_reads_no_assets() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mods-server-data-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("mods")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mods/gallery");
    copy(&fixture, &dir.join("mods/gallery"));
    // Anything that read this would say so in the log.
    let broken = "assets/gallery/textures/block/kiln_front.png";
    fs::write(dir.join("mods/gallery").join(broken), b"no picture").unwrap();
    fs::write(dir.join("server.properties"), "white-list=false\npause-when-empty-seconds=0\nlevel-seed=1\n").unwrap();

    let mut server = Server::start(&dir, &[]);
    server.until("datapack list enabled", "[mod/gallery (mod)]");
    server.until("datapack disable \"mod/gallery\"", "belongs to a mod and can't be disabled!");
    // `minecraft:load` ran the mod's function, and `minecraft:tick` does.
    server.until("scoreboard objectives list", "gallery");
    server.console("forceload add 0 0");
    server.until("setblock 0 200 0 gallery:kiln", "Changed the block");
    server.until("execute if block 0 200 0 #gallery:glazed run say it-is-glazed", "it-is-glazed");
    server.until("execute positioned 0 201 0 if predicate gallery:on_glazed run say on-it", "on-it");
    server.console("setblock 0 200 0 air destroy");
    server.until("execute if entity @e[type=item] run say it-dropped", "it-dropped");
    server.until("reload", "Reload");
    server.until("datapack list enabled", "[mod/gallery (mod)]");
    let printed = server.stop();
    assert!(!printed.contains("assets/"), "{printed}");
    let level = fs::read_dir(&dir).unwrap().flatten().map(|e| e.path().join("world.dat"));
    let level = level.filter_map(|p| fs::read(p).ok()).next();
    assert!(level.is_none_or(|bytes| !String::from_utf8_lossy(&bytes).contains("mod/gallery")), "not the world's pack");

    // Safe Mode: none of its data, and its block all the same.
    let mut server = Server::start(&dir, &["--safeMode"]);
    server.until("setblock 0 200 0 gallery:kiln", "Changed the block");
    server.until("execute if block 0 200 0 gallery:kiln run say still-a-kiln", "still-a-kiln");
    server.until("execute if block 0 200 0 #gallery:glazed", "Unknown block tag");
    let from = server.seen.len();
    server.until("datapack list enabled", "data pack(s) enabled");
    assert!(!server.seen[from..].join("\n").contains("mod/gallery"), "{}", server.seen.join("\n"));
    server.stop();
    fs::remove_dir_all(dir).unwrap();
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        match entry.path() {
            path if path.is_dir() => copy(&path, &to.join(entry.file_name())),
            path => drop(fs::copy(path, to.join(entry.file_name())).unwrap()),
        }
    }
}

#[test]
fn a_servers_console_runs_a_mods_commands() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mods-commands-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let n = serde_json::json!([{"type": "int", "name": "n", "min": 1, "max": 9}]);
    let init = [
        serde_json::json!({"op": "command.register", "name": "gem", "description": "Gives a gem", "args": n}),
        serde_json::json!({"op": "command.register", "name": "stop"}),
    ];
    let run = [
        serde_json::json!({"op": "command.run", "command": "say from the mod"}),
        serde_json::json!({"op": "command.run", "command": "stop"}),
    ];
    let code = commander::commander(&init, &run, r#"{"result": 7, "feedback": "A gem for you"}"#, "");
    fs::create_dir_all(dir.join("mods/gems")).unwrap();
    let manifest = r#"{"id": "gems", "name": "Gems", "version": "1.0.0", "api": 1, "server": "m.wasm"}"#;
    fs::write(dir.join("mods/gems/mod.json"), manifest).unwrap();
    fs::write(dir.join("mods/gems/m.wasm"), code).unwrap();
    fs::write(dir.join("server.properties"), "white-list=false\nlevel-seed=1\n").unwrap();

    let mut server = Server::start(&dir, &[]);
    server.console("gem 3");
    server.wait_for("from the mod");
    server.wait_for("A gem for you");
    server.console("gems:gem 12");
    server.wait_for("Integer must not be more than 9: found 12");
    server.wait_for("gems:gem 12<--[HERE]");
    server.console("help gem");
    server.wait_for("/gem <n>");
    server.wait_for("Gives a gem");
    server.console("scoreboard objectives add n dummy");
    server.console("execute store result score total n run gem 1");
    server.console("scoreboard players get total n");
    server.wait_for("total has 7 [n]");
    // The server's own /stop stays its own, and only that one stops it.
    server.console("gems:stop");
    server.wait_for("A gem for you");
    server.console("list");
    server.wait_for("There are 0 of a max of");
    let printed = server.stop();
    assert!(!printed.contains("was stopped"), "{printed}");
    fs::remove_dir_all(dir).unwrap();
}
