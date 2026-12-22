//! v1.13 review: a mod's blocks, items and mobs where they meet the game's
//! own machines and commands on a real `voxelcraft --server`: pistons,
//! dispensers, hoppers, blasts, gravity, `/clone`, `/fill` and `/data`, and
//! what is left of them while the mod is away and once it is back.
#![cfg(feature = "client")]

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
    /// What didn't come, so that one run tells of everything.
    missing: Vec<String>,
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
        let mut server = Self { child, lines, seen: Vec::new(), missing: Vec::new() };
        assert!(server.comes("Done (", Duration::from_secs(120)), "{}", server.seen.join("\n"));
        server
    }

    fn comes(&mut self, text: &str, within: Duration) -> bool {
        let deadline = Instant::now() + within;
        while let Ok(line) = self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            let found = line.contains(text);
            self.seen.push(line);
            if found {
                return true;
            }
        }
        false
    }

    fn run(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    /// Runs `line` until the server answers with `text`, for up to a minute.
    /// Once something is missing the test has failed, and only looks on for
    /// what else is.
    fn until(&mut self, line: &str, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(if self.missing.is_empty() { 60 } else { 10 });
        let from = self.seen.len();
        while Instant::now() < deadline {
            self.run(line);
            if self.comes(text, Duration::from_millis(400)) {
                return;
            }
        }
        let said = self.seen[from..].last().cloned().unwrap_or_default();
        self.missing.push(format!("`{line}` never gave \"{text}\", but: {said}"));
    }

    /// Whether `test` holds at some time, as [`Server::until`] waits.
    fn holds(&mut self, what: &str, test: &str) {
        let word = format!("yes-{}", what.replace(' ', "-"));
        self.until(&format!("execute {test} run say {word}"), &word);
    }

    fn stop(mut self) -> Vec<String> {
        self.run("stop");
        while let Ok(line) = self.lines.recv_timeout(Duration::from_secs(60)) {
            self.seen.push(line);
        }
        let status = self.child.wait().unwrap();
        assert!(status.success(), "{status}:\n{}", self.seen.join("\n"));
        for line in self.seen.iter().filter(|l| l.contains("WARN") || l.contains("ERROR") || l.contains("panicked")) {
            println!("said: {line}");
        }
        std::mem::take(&mut self.missing)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_mods_things_go_through_the_games_machines_and_come_back() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mod-meetings-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let gems = dir.join("mods/gems");
    for (path, text) in [
        ("mod.json", r#"{"id": "gems", "name": "Gems", "version": "1.0.0", "api": 1}"#),
        (
            "content/blocks/lamp.json",
            r#"{"facing": "horizontal", "properties": {"lit": ["false", "true"]}, "light": 9}"#,
        ),
        ("content/blocks/ore.json", r#"{"name": "Ruby Ore"}"#),
        ("content/blocks/dust.json", r#"{"gravity": true}"#),
        ("content/items/ruby.json", r#"{"name": "Ruby", "max_stack": 16}"#),
        ("content/mobs/wolf.json", r#"{"name": "Ember Wolf", "base": "minecraft:wolf", "egg": {}}"#),
    ] {
        let path = gems.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::write(dir.join("server.properties"), "white-list=false\npause-when-empty-seconds=0\nlevel-seed=1\n").unwrap();

    let mut s = Server::start(&dir, &[]);
    s.run("forceload add 0 0 31 15");
    s.run("gamerule spawn_mobs false");
    s.until("setblock 0 199 0 stone", "Changed the block");
    s.until("fill 0 199 0 31 199 15 stone", "Successfully filled");

    // A piston pushes it and a sticky one pulls it back, as it was turned.
    let lamp = "gems:lamp[facing=south,lit=true]";
    s.run("setblock 0 200 0 sticky_piston[facing=south]");
    s.run(&format!("setblock 0 200 1 {lamp}"));
    s.run("setblock 0 201 0 redstone_block");
    s.holds("it was pushed", &format!("if block 0 200 2 {lamp}"));
    s.run("setblock 0 201 0 air");
    s.holds("it was pulled", &format!("if block 0 200 1 {lamp}"));
    s.run("setblock 0 200 0 air");

    // A dispenser throws the item and uses the egg.
    s.run(r#"setblock 6 200 2 dispenser[facing=south]{Items:[{Slot:0b,id:"gems:ruby",count:1}]}"#);
    s.run("setblock 7 200 2 redstone_block");
    s.holds("it was thrown", r#"if entity @e[type=item,nbt={Item:{id:"gems:ruby"}}]"#);
    s.run(r#"setblock 10 200 2 dispenser[facing=south]{Items:[{Slot:0b,id:"gems:wolf_spawn_egg",count:1}]}"#);
    s.run("setblock 11 200 2 redstone_block");
    s.holds("a wolf came out", "if entity @e[type=wolf]");
    s.until("data get entity @e[type=wolf,limit=1]", "Ember Wolf has");

    // A hopper carries it from chest to chest.
    s.run("setblock 14 200 2 chest");
    s.run("setblock 14 201 2 hopper");
    s.run(r#"setblock 14 202 2 chest{Items:[{Slot:0b,id:"gems:ruby",count:5}]}"#);
    s.holds("the hopper carried it", r#"if data block 14 200 2 Items[{id:"gems:ruby",count:5}]"#);

    // A blast drops it, and it falls.
    s.run("setblock 20 200 8 gems:ore");
    s.run("setblock 21 200 8 tnt");
    s.run("setblock 22 200 8 redstone_block");
    s.holds("the blast took it", "unless block 20 200 8 gems:ore");
    s.until("setblock 28 206 8 gems:dust", "Changed the block");
    s.holds("it fell", "if block 28 200 8 gems:dust");

    // Commands copy it, find it and read it.
    s.until("clone 0 200 1 0 200 1 1 200 6", "Successfully cloned");
    s.holds("the copy is turned the same", &format!("if block 1 200 6 {lamp}"));
    s.until("fill 0 200 0 5 205 7 gems:ore replace gems:lamp[facing=south]", "Successfully filled 2 block");
    s.run(&format!("setblock 1 200 6 {lamp}"));
    s.run(&format!("setblock 3 200 6 {lamp}"));
    s.run(r#"setblock 16 200 6 chest{Items:[{Slot:0b,id:"gems:ruby",count:7,components:{"minecraft:custom_name":"Red"}},{Slot:3b,id:"gems:lamp",count:2}]}"#);
    s.until("data get block 16 200 6 Items", "gems:lamp");
    s.run("setblock 6 200 12 barrel");
    s.until("item replace block 6 200 12 container.2 with gems:ruby 4", "Replaced");
    let first = s.stop();

    // Away: the same machines on what stands for them.
    let mut s = Server::start(&dir, &["--no-mods", "--allow-missing-mods"]);
    s.holds("it is still there", "unless block 1 200 6 air");
    s.run("setblock 1 200 5 piston[facing=south]");
    s.run("setblock 1 201 5 redstone_block");
    s.holds("it doesn't move", "unless block 1 200 6 air");
    s.until("clone 3 200 6 3 200 6 3 200 10", "Successfully cloned");
    s.run("setblock 16 201 6 stone");
    s.run("setblock 16 199 6 hopper");
    s.run("setblock 16 198 6 chest");
    s.holds("the hopper took them all", "unless data block 16 200 6 Items[0]");
    // Were the last lamp still in it, it would join the first once their mod
    // is back.
    s.holds("the hopper passed them all on", "unless data block 16 199 6 Items[0]");
    s.run("setblock 6 201 12 stone");
    s.until("data get block 6 200 12 Items", "gems:ruby");
    // Its base's name, until it is back.
    s.until("data get entity @e[type=wolf,limit=1]", "Wolf has");
    let second = s.stop();

    // Back: all of it is what it was, wherever it went. A hopper takes one at
    // a time, and those of a missing mod don't merge again.
    let mut s = Server::start(&dir, &[]);
    s.holds("it is a lamp again", &format!("if block 1 200 6 {lamp}"));
    s.holds("its copy is one too", &format!("if block 3 200 10 {lamp}"));
    s.holds(
        "the rubies kept their name",
        r#"if data block 16 198 6 Items[{id:"gems:ruby",count:1,components:{"minecraft:custom_name":"Red"}}]"#,
    );
    s.holds("the lamps came through", r#"if data block 16 198 6 Items[{id:"gems:lamp",count:1}]"#);
    s.holds("the barrel has its rubies", r#"if data block 6 200 12 Items[{id:"gems:ruby",count:4}]"#);
    s.until("data get block 16 198 6 Items", "gems:lamp");
    s.until("kill @e[type=wolf]", "Killed Ember Wolf");
    let third = s.stop();

    let all = [("with it", first), ("without it", second), ("with it again", third)];
    let wrong: Vec<String> =
        all.into_iter().flat_map(|(when, l)| l.into_iter().map(move |t| format!("{when}: {t}"))).collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    fs::remove_dir_all(dir).unwrap();
}

/// The same machines with the game's own block and item, on a server without
/// mods: what the test above may expect of a server nobody is on.
#[test]
fn control_the_machines_without_mods() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mod-control-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("server.properties"), "white-list=false\npause-when-empty-seconds=0\nlevel-seed=1\n").unwrap();
    let mut s = Server::start(&dir, &["--no-mods"]);
    s.run("forceload add 0 0 31 15");
    s.until("setblock 0 199 0 stone", "Changed the block");
    s.until("fill 0 199 0 31 199 15 stone", "Successfully filled");
    s.run("setblock 0 200 0 sticky_piston[facing=south]");
    s.run("setblock 0 200 1 gold_block");
    s.run("setblock 0 201 0 redstone_block");
    s.holds("it was pushed", "if block 0 200 2 gold_block");
    s.run(r#"setblock 6 200 2 dispenser[facing=south]{Items:[{Slot:0b,id:"diamond",count:1}]}"#);
    s.run("setblock 7 200 2 redstone_block");
    s.holds("it was thrown", "if entity @e[type=item]");
    s.run("setblock 14 200 2 chest");
    s.run("setblock 14 201 2 hopper");
    s.run(r#"setblock 14 202 2 chest{Items:[{Slot:0b,id:"diamond",count:5}]}"#);
    s.holds("the hopper carried it", r#"if data block 14 200 2 Items[{id:"minecraft:diamond",count:5}]"#);
    for line in &s.seen {
        println!("{line}");
    }
    let wrong = s.stop();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    fs::remove_dir_all(dir).unwrap();
}
