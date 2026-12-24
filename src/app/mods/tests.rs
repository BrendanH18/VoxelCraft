//! Mods through real games: a dedicated server with a guest, a desktop
//! world, a LAN guest's own game, and what they leave on disk.

mod commands;
mod examples;
mod examples_ui;
mod net;
mod people;
mod review;
#[path = "../../../tests/fixtures/mods/support.rs"]
pub(in crate::app) mod support;
mod world_entity_mob;

use super::*;
use crate::app::server::tests::{join_player, start_test_server, try_start_test_server};
use crate::app::startup::WorldData;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use support::{manifest, module, puppet, recorder};
use voxelcraft::lan::Packet;

mod client;

/// A server folder under `target/`, removed at the end. Two tests may give
/// theirs the same name.
pub(in crate::app) struct Folder(pub PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    pub(in crate::app) fn new(name: &str) -> Folder {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-mods")
            .join(format!("{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }

    fn put(&self, path: &str, bytes: &[u8]) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// A mod whose one module is both halves.
    pub(in crate::app) fn add(&self, id: &str, wasm: &[u8]) {
        self.put(&format!("mods/{id}/mod.json"), &manifest(id, json!({"server": "m.wasm", "client": "m.wasm"})));
        self.put(&format!("mods/{id}/m.wasm"), wasm);
    }

    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    /// What a recorder has stored in the world on disk, in order.
    fn stored(&self, id: &str) -> Vec<Value> {
        let all: std::collections::BTreeMap<String, Value> =
            serde_json::from_str(&self.text(&format!("world/mods/{id}.json"))).unwrap();
        all.into_values().collect()
    }

    /// The desktop game on this folder's world, without a window. Unless
    /// `writable`, there are no region files, as when they can't be opened.
    fn desktop(&self, installed: Arc<Installed>, writable: bool) -> Game {
        let args =
            crate::parse_args_from(["--screenshot", "unused.png", "--profile", "Host"].map(String::from)).unwrap();
        let storage = Storage::new(self.0.join("world"));
        let level = crate::app::read_level(&storage, false).unwrap();
        let data = WorldData::open(&storage, level, None, &installed).unwrap();
        let mut game = Game::start(self.shell(installed, writable), &args, &self.0, "world", None, data);
        game.open_mods();
        game
    }

    pub(in crate::app) fn shell(&self, mods: Arc<Installed>, writable: bool) -> Shell {
        let mut settings = settings::Settings { render_distance: 2, ..Default::default() };
        let packs = resource_packs::Packs::load(None, &[], &mut settings, mods.mods());
        Shell {
            renderer: Gpu::none(),
            audio: crate::audio::Audio::silent(),
            settings,
            settings_path: writable.then(|| self.0.join("options.txt")),
            session_options: Default::default(),
            updates: crate::update::Updater::new(&self.0, crate::update::Source::GitHub, false),
            packs,
            gilrs: None,
            loading: None,
            mods,
        }
    }

    fn installed(&self) -> Arc<Installed> {
        Arc::new(Installed::load(&self.0.join("mods")))
    }
}

fn names(events: &[Value]) -> Vec<&str> {
    events.iter().map(|e| e["event"].as_str().unwrap()).collect()
}

/// Has the puppet run an operation at the next delivery.
fn ask(game: &Game, request: Value) {
    game.mods.server.post_to(Event::Message, "puppet", || request);
}

#[test]
fn a_servers_mods_hear_the_world_and_find_their_data_again() {
    let f = Folder::new("server");
    let events = json!({"events": [
        "server.start", "server.stop", "world.save", "tick", "level.tick", "player.join", "player.leave"
    ]});
    f.add("recorder", &recorder(events, ""));
    let mut game = start_test_server(&f.0);
    // The first save is part of opening, after `server.start`.
    assert_eq!(names(&f.stored("recorder")), ["server.start", "world.save"]);
    game.tick();
    let mut alex = join_player(&mut game, "Alex");
    game.tick();
    game.run_console_command("kick Alex");
    let _ = alex.poll();
    game.tick();
    assert!(game.stop_server());
    let first = f.stored("recorder");
    let mut wanted = vec!["server.start", "world.save"];
    wanted.extend(["level.tick", "tick"]);
    wanted.extend(["level.tick", "player.join", "tick"]);
    wanted.extend(["level.tick", "player.leave", "tick"]);
    wanted.push("server.stop");
    assert_eq!(names(&first), wanted);
    let join = &first[5];
    assert_eq!(
        (&join["name"], &join["level"], &join["player"]),
        (&json!("Alex"), &json!("minecraft:overworld"), &json!(voxelcraft::commands::offline_uuid("Alex")))
    );
    assert_eq!(join["tick"], 2);
    assert_eq!(first[2]["level"], "minecraft:overworld");
    drop(game);

    // The recorder goes on after the keys it finds.
    let mut game = start_test_server(&f.0);
    game.tick();
    assert!(game.stop_server());
    let again = f.stored("recorder");
    assert_eq!(again[..first.len()], first);
    assert_eq!(names(&again[first.len()..]), ["server.start", "world.save", "level.tick", "tick", "server.stop"]);
    assert!(
        f.text("world/level.txt")
            .contains("\nmods=[{\"id\":\"recorder\",\"name\":\"recorder\",\"version\":\"1.0.0\"}]\n")
    );
}

#[test]
fn an_autosave_writes_the_mods_data_with_the_world() {
    let f = Folder::new("autosave");
    f.add("puppet", &puppet());
    let mut game = start_test_server(&f.0);
    assert!(!f.0.join("world/mods").exists(), "nothing stored yet");
    ask(&game, json!({"op": "storage.set", "key": "a", "value": [1, "two"]}));
    game.tick();
    game.autosave();
    game.world.flush_regions().unwrap();
    assert_eq!(f.text("world/mods/puppet.json"), r#"{"a":[1,"two"]}"#);
}

#[test]
fn operations_reach_the_real_game() {
    let f = Folder::new("operations");
    f.add("puppet", &puppet());
    let mut game = start_test_server(&f.0);
    game.day_count = 4;
    ask(&game, json!({"op": "game.set_time", "time": 6000}));
    ask(&game, json!({"op": "game.set_weather", "weather": "thunder", "ticks": 100}));
    ask(&game, json!({"op": "game.set_rule", "name": "keep_inventory", "value": true}));
    ask(&game, json!({"op": "game.set_rule", "name": "block_drops", "value": false}));
    // Between ticks, as after a guest's message.
    game.poll_mods();
    assert_eq!((game.day_count, game.day_time), (4, 0.25));
    assert!(game.weather.raining && game.weather.thundering);
    assert!(game.gamerules.bool("keep_inventory") && !game.gamerules.bool("block_drops"));
    assert!(game.mods.server.is_running("puppet"));
}

#[test]
fn a_mod_that_hangs_is_stopped_and_the_others_and_the_world_go_on() {
    let f = Folder::new("hangs");
    let subscribe = r#"(drop (call $call (i32.const 1024) (i32.const 44)))"#;
    let request = r#"{"op":"events.subscribe","events":["tick"]}"#;
    assert_eq!(request.len(), 43);
    // Writes its request byte by byte, then loops for ever at a tick.
    let stores: String = (request.bytes().chain(*b" ").enumerate())
        .map(|(i, b)| format!("(i32.store8 (i32.const {}) (i32.const {b}))", 1024 + i))
        .collect();
    f.add("hangs", &module(&(stores + subscribe), "(loop $l (br $l))"));
    f.add("recorder", &recorder(json!({"events": ["tick"]}), ""));
    let mut game = f.desktop(f.installed(), true);
    game.placed = false;
    // Its client half stops as well, on its own.
    for _ in 0..3 {
        game.tick();
        game.tick_client_mods();
    }
    assert!(game.system_toast.is_none(), "the world is still loading");
    game.placed = true;
    game.tick_client_mods();
    assert!(!game.mods.server.is_running("hangs") && game.mods.server.is_running("recorder"));
    assert!(!game.mods.client.is_running("hangs") && game.mods.client.is_running("recorder"));
    let told: Vec<_> = game.console.lines.iter().filter(|l| l.contains("The mod hangs was stopped")).collect();
    assert_eq!(told.len(), 1, "once, though both halves stopped: {told:?}");
    assert!(told[0].contains("ran out of fuel"));
    let toast = game.system_toast.take().expect("a notice");
    assert_eq!(toast.lines().0, ["hangs was stopped"]);
    assert!(toast.lines().1.concat().starts_with("It ran out of fuel"), "{:?}", toast.lines());
    game.tick();
    assert!(game.system_toast.is_none(), "not again");
    assert_eq!(game.mods.installed.stopped().len(), 1, "the Mods screen still has it");
    // Two more that stop while a notice is up wait for it, and share one.
    game.system_toast = Some(gui::SystemToast::new("Another", "", Instant::now()));
    let stopped = |id: &str| Stopped { id: id.into(), name: id.to_uppercase(), reason: "it failed".into() };
    game.mods.untold = vec![stopped("one"), stopped("two")];
    game.tick();
    assert_eq!(game.system_toast.as_ref().unwrap().lines().0, ["Another"]);
    let past = Instant::now().checked_sub(Duration::from_secs(10)).unwrap();
    game.system_toast = Some(gui::SystemToast::new("Another", "", past));
    game.tick();
    let toast = game.system_toast.take().expect("a notice for both");
    assert_eq!(toast.lines().0, ["2 mods were stopped"]);
    assert!(toast.lines().1.concat().starts_with("ONE, TWO."), "{:?}", toast.lines());
    game.close_mods();
    game.save();
    assert_eq!(f.stored("recorder").len(), 6);
}

#[test]
fn a_servers_operators_are_told_of_a_stopped_mod_now_and_when_they_join() {
    let f = Folder::new("ops");
    f.add("puppet", &puppet());
    let mut game = start_test_server(&f.0);
    game.run_console_command("op Alex");
    let mut alex = join_player(&mut game, "Alex");
    let mut steve = join_player(&mut game, "Steve");
    game.tick();
    game.mods.server.stop("puppet", "it was naughty");
    game.tick();
    game.run_console_command("op Blake");
    let mut blake = join_player(&mut game, "Blake");
    for _ in 0..3 {
        game.tick();
    }
    // Two seconds of the game, in which nobody is told again. All it sent
    // comes before this line, however long that takes.
    for _ in 0..40 {
        game.tick();
        game.poll_lan();
    }
    game.run_console_command("say that was all");
    let mut heard = |client: &mut voxelcraft::lan::Connection| {
        let until = Instant::now() + std::time::Duration::from_secs(20);
        let mut told = 0;
        loop {
            assert!(Instant::now() < until, "the last line arrives");
            game.poll_lan();
            for message in client.poll().unwrap() {
                let line = match message {
                    Packet::Chat(line) => line,
                    Packet::StyledChat(json) => voxelcraft::text::decode(&json).into_string(),
                    _ => continue,
                };
                if line.ends_with("that was all") {
                    return told;
                }
                told += usize::from(line == "The mod puppet was stopped: it was naughty");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    assert_eq!([heard(&mut alex), heard(&mut steve), heard(&mut blake)], [1, 0, 1]);
}

/// `level.txt`'s record of the mods.
fn recorded(f: &Folder) -> Value {
    let level = f.text("world/level.txt");
    let line = level.lines().find_map(|l| l.strip_prefix("mods=")).expect("a record");
    serde_json::from_str(line).unwrap()
}

#[test]
fn a_world_saved_without_a_mod_remembers_it_and_its_data() {
    let f = Folder::new("remembers");
    f.add("puppet", &puppet());
    f.add("stays", &puppet());
    let mut game = f.desktop(f.installed(), true);
    ask(&game, json!({"op": "storage.set", "key": "a", "value": "kept"}));
    game.poll_mods();
    game.close_mods();
    game.save();
    drop(game);
    let whole = json!([
        {"id": "puppet", "name": "puppet", "version": "1.0.0"},
        {"id": "stays", "name": "stays", "version": "1.0.0"},
    ]);
    assert_eq!(recorded(&f), whole);

    // Without it, twice, with saves in between.
    let away = f.0.join("puppet-away");
    fs::rename(f.0.join("mods/puppet"), &away).unwrap();
    for _ in 0..2 {
        let mut game = f.desktop(f.installed(), true);
        assert!(!game.mods.server.is_running("puppet"));
        game.tick();
        game.save();
        game.close_mods();
        game.save();
        drop(game);
        let missing = json!({"id": "puppet", "name": "puppet", "version": "1.0.0", "missing": true});
        assert_eq!(recorded(&f), json!([{"id": "stays", "name": "stays", "version": "1.0.0"}, missing]));
        assert_eq!(f.text("world/mods/puppet.json"), r#"{"a":"kept"}"#);
    }

    // And with it again: an ordinary entry, and its data.
    fs::rename(&away, f.0.join("mods/puppet")).unwrap();
    let mut game = f.desktop(f.installed(), true);
    assert!(game.mods.server.is_running("puppet"));
    game.close_mods();
    game.save();
    assert_eq!(recorded(&f), whole);
    assert_eq!(f.text("world/mods/puppet.json"), r#"{"a":"kept"}"#);
}

#[test]
fn a_server_refuses_a_world_without_its_mods_unless_allowed() {
    let f = Folder::new("refuses");
    f.add("puppet", &puppet());
    assert!(start_test_server(&f.0).stop_server());
    let before = f.text("world/level.txt");
    // Missing, off, refused, and another major version.
    let manifest = |more: Value| f.put("mods/puppet/mod.json", &manifest("puppet", more));
    let refused = |extra: &[&str]| try_start_test_server(&f.0, extra).is_none();
    assert!(refused(&["--no-mods"]));
    f.put("mods.json", br#"{"off": ["puppet"]}"#);
    assert!(refused(&[]));
    fs::remove_file(f.0.join("mods.json")).unwrap();
    manifest(json!({"requires": {"nowhere": "1.0.0"}}));
    assert!(refused(&[]));
    manifest(json!({"version": "2.0.0"}));
    assert!(refused(&[]));
    assert!(refused(&["--safeMode"]));
    assert_eq!(f.text("world/level.txt"), before, "nothing was changed");
    // A newer version of the same major one is no reason.
    manifest(json!({"version": "1.9.0"}));
    assert!(try_start_test_server(&f.0, &[]).unwrap().stop_server());
    assert_eq!(recorded(&f)[0]["version"], "1.9.0");
    // Allowed, each time it is asked for.
    for _ in 0..2 {
        assert!(try_start_test_server(&f.0, &["--no-mods", "--allow-missing-mods"]).unwrap().stop_server());
        assert_eq!(recorded(&f)[0]["missing"], true);
        assert!(refused(&["--no-mods"]));
    }
    assert!(try_start_test_server(&f.0, &[]).unwrap().stop_server());
    assert_eq!(recorded(&f)[0].get("missing"), None);
}

#[test]
fn every_level_and_player_can_reach_the_mods() {
    let f = Folder::new("handles");
    f.add("recorder", &recorder(json!({"events": ["level.tick", "before.chat"]}), r#"{"cancel":true}"#));
    let mut game = start_test_server(&f.0);
    let i = game.open_level(Dimension::Nether);
    assert!(game.levels[i].world.mods.is_on(), "before its first tick");
    let _alex = join_player(&mut game, "Alex");
    game.tick();
    assert!(game.world.mods.is_on() && game.mobs.entities.mods.is_on());
    assert!(game.levels[i].entities.mods.is_on());
    let session = &game.agents.players["Alex"].agent.session;
    assert!(session.mods.ask(Event::Chat, || json!({"text": "hi"})), "asked on the spot");
    assert!(game.stop_server());
    let heard = f.stored("recorder");
    let levels: Vec<_> = heard.iter().filter(|e| e["event"] == "level.tick").map(|e| e["level"].clone()).collect();
    assert_eq!(levels, ["minecraft:overworld", "minecraft:the_nether"]);
    assert!(!game.world.mods.wants(Event::LevelTick), "over with the world");
}

#[test]
fn a_lan_guest_runs_client_code_only() {
    let f = Folder::new("guest");
    f.add("recorder", &recorder(json!({"events": ["tick"]}), ""));
    let args = crate::parse_args_from(
        ["--join", "127.0.0.1:1", "--profile", "Alex", "--screenshot", "unused.png"].map(String::from),
    )
    .unwrap();
    let mut guest = Game::start(f.shell(f.installed(), false), &args, &f.0, "lan-client", None, WorldData::guest());
    guest.open_mods();
    guest.tick_client_mods();
    assert!(!guest.mods.server.is_on() && !guest.world.mods.is_on());
    assert!(guest.mods.client.is_running("recorder") && guest.mods.client.wants(Event::Tick));
    assert!(!f.0.join("lan-client").exists());
}

#[test]
fn safe_mode_runs_no_code_and_keeps_the_data() {
    let f = Folder::new("safe");
    f.add("recorder", &recorder(json!({"events": ["server.start"]}), ""));
    assert!(start_test_server(&f.0).stop_server());
    let before = f.text("world/mods/recorder.json");
    let storage = Storage::new(f.0.join("world"));
    let data = WorldData::safe_mode(&storage, crate::app::read_level(&storage, false).unwrap());
    let args = crate::parse_args_from(["--server".to_string(), f.0.display().to_string()]).unwrap();
    let mut game = Game::start(f.shell(f.installed(), false), &args, &f.0, "world", None, data);
    game.open_mods();
    game.tick();
    assert!(!game.mods.server.is_on() && !game.mods.client.is_on());
    game.save();
    assert_eq!(f.text("world/mods/recorder.json"), before);
    assert!(f.text("world/level.txt").contains("\nmods=[{\"id\":\"recorder\""));
}

/// v1.13 Track 8: Safe Mode takes the mods' `assets/` from under the packs,
/// and the world after it has them again.
#[test]
fn safe_mode_leaves_the_mods_assets_out() {
    let f = Folder::new("safe-assets");
    f.add("recorder", &recorder(json!({"events": ["server.start"]}), ""));
    let mods = f.installed();
    let mut packs = resource_packs::Packs::load(None, &[], &mut settings::Settings::default(), mods.mods());
    assert!(!packs.use_mods(true), "they count from the start");
    assert!(packs.use_mods(false) && !packs.use_mods(false));
    assert!(packs.use_mods(true) && !packs.use_mods(true));
}

/// Opens a server on a new world, runs it and returns its level file.
fn level_file(f: &Folder, extra: &[&str]) -> String {
    let mut game = try_start_test_server(&f.0, extra).unwrap();
    for _ in 0..5 {
        game.tick();
    }
    assert!(game.stop_server());
    f.text("world/level.txt")
}

#[test]
fn without_mods_the_level_file_is_the_same_byte_for_byte() {
    let none = Folder::new("same-none");
    let plain = level_file(&none, &[]);
    assert!(!plain.lines().any(|l| l.starts_with("mods=")));
    assert!(!none.0.join("world/mods").exists() && !none.0.join("mods").exists() && !none.0.join("mods.json").exists());
    let empty = Folder::new("same-empty");
    fs::create_dir_all(empty.0.join("mods")).unwrap();
    assert_eq!(level_file(&empty, &[]), plain);
    let off = Folder::new("same-off");
    off.add("recorder", &recorder(json!({"events": ["tick"]}), ""));
    assert_eq!(level_file(&off, &["--no-mods"]), plain);
    assert!(!off.0.join("world/mods").exists());
    // A running mod adds its one line and nothing else.
    let on = Folder::new("same-on");
    on.add("recorder", &recorder(json!({"events": ["tick"]}), ""));
    let with = level_file(&on, &[]);
    let rest: String = with.lines().filter(|l| !l.starts_with("mods=")).map(|l| format!("{l}\n")).collect();
    assert_eq!(rest, plain);
    assert_ne!(with, plain);
}

#[test]
fn a_world_without_region_files_saves_the_data_too() {
    let f = Folder::new("legacy");
    f.add("puppet", &puppet());
    let mut game = f.desktop(f.installed(), false);
    assert!(!game.world.writes_records());
    ask(&game, json!({"op": "storage.set", "key": "a", "value": 1}));
    game.poll_mods();
    game.save();
    assert_eq!(game.save_error, None);
    assert_eq!(f.text("world/mods/puppet.json"), r#"{"a":1}"#);
}

#[test]
fn a_new_world_in_an_old_ones_place_starts_without_its_data() {
    let f = Folder::new("replaced");
    f.put("world/mods/puppet.json", br#"{"a":1}"#);
    let args = crate::parse_args_from(["--new", "--profile", "Host"].map(String::from)).unwrap();
    let mut app = crate::app::App::new(args, f.0.clone());
    let (data, _lock) = app.prepare_world("world", None, false, false, &Installed::none()).unwrap();
    let _game = Game::start(f.shell(Default::default(), true), &app.args, &f.0, "world", None, data);
    assert!(!f.0.join("world/mods").exists());
}

#[test]
fn a_server_world_cant_be_the_mods_folder() {
    for name in ["mods", "MODS", "./mods", "mods/world"] {
        let f = Folder::new("clash");
        let mut config = crate::app::server::tests::test_config(&f.0);
        config.level_name = name.into();
        let args = |extra: &[&str]| {
            let all = ["--server", f.0.to_str().unwrap()].into_iter().chain(extra.iter().copied());
            crate::parse_args_from(all.map(String::from)).unwrap()
        };
        assert!(crate::app::server::open(&args(&[]), config).is_none(), "{name}");
        assert!(!f.0.join("mods").exists(), "nothing was made");
        let world = f.0.join(name);
        assert!(!world_in_mods(&args(&["--no-mods"]), &f.0.join("mods"), &world));
        assert!(!world_in_mods(&args(&["--mods-dir", "elsewhere"]), &f.0.join("mods"), &world));
    }
    let args = crate::parse_args_from(["--server".to_string()]).unwrap();
    assert!(!world_in_mods(&args, Path::new("a/mods"), Path::new("a/mods_world")));
}

#[test]
fn the_options_choose_the_folder() {
    let parse = |args: &[&str]| crate::parse_args_from(args.iter().map(|a| (*a).to_string())).unwrap();
    let default = Path::new("data/mods");
    assert_eq!(folder(&parse(&[]), Some(default)), Some(default));
    // A scripted run has no default.
    assert_eq!(folder(&parse(&[]), None), None);
    assert_eq!(folder(&parse(&["--mods-dir", "x"]), None), Some(Path::new("x")));
    assert_eq!(folder(&parse(&["--mods-dir", "x"]), Some(default)), Some(Path::new("x")));
    assert_eq!(folder(&parse(&["--no-mods", "--mods-dir", "x"]), Some(default)), None);
}
