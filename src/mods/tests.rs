//! Mods in full: packages on disk, code that behaves and code that doesn't.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU32;

use serde_json::{Value, json};

mod commands;
mod guests;
mod module_bounds;
mod net;
mod review;
#[path = "../../tests/fixtures/mods/support.rs"]
pub(crate) mod support;
mod world_entity_mob;

use super::*;
use crate::commands::{LevelRef, Server};
use crate::entity::Entities;
use crate::resource_pack::zip;
use crate::rules::GameRules;
use crate::world::World;
use crate::world::terrain::Generator;
use support::{manifest, module, puppet, recorder};

/// A mods folder of its own, removed at the end. Two tests may give theirs
/// the same name.
pub(crate) struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    pub(crate) fn new(name: &str) -> Folder {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vc-mods-{name}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::create_dir_all(dir.join("world")).unwrap();
        Folder(dir)
    }

    pub(super) fn mods(&self) -> PathBuf {
        self.0.join("mods")
    }

    pub(super) fn put(&self, path: &str, bytes: &[u8]) -> &Folder {
        let path = self.mods().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        self
    }

    /// A mod folder named after its id.
    pub(super) fn add(&self, id: &str, more: Value) -> &Folder {
        self.put(&format!("{id}/mod.json"), &manifest(id, more))
    }

    /// A mod with this server code.
    pub(crate) fn code(&self, id: &str, wasm: &[u8]) -> &Folder {
        self.add(id, json!({"server": "server.wasm"})).put(&format!("{id}/server.wasm"), wasm)
    }

    pub(super) fn load(&self) -> Installed {
        Installed::load(&self.mods())
    }

    /// Loads every mod, all of which must be fine, and starts them.
    pub(crate) fn start(&self) -> Mods {
        let installed = self.load();
        assert_eq!(installed.refused(), []);
        Mods::start(&installed, Side::Server, self.world())
    }

    fn world(&self) -> WorldInfo {
        WorldInfo { name: "Test".into(), dir: Some(self.0.join("world")), seed: 7, dedicated: false, hardcore: false }
    }

    /// Why the one package was refused.
    fn refusal(&self) -> String {
        let installed = self.load();
        assert!(installed.is_empty());
        assert_eq!(installed.refused().len(), 1, "{:?}", installed.refused());
        installed.refused()[0].reason.clone()
    }
}

#[test]
fn folders_of_one_name_are_apart() {
    let [mine, other] = ["same", "same"].map(Folder::new);
    mine.put("kept.txt", b"");
    drop(other);
    assert!(mine.mods().join("kept.txt").is_file());
}

/// What a [`recorder`] heard, in order.
pub(crate) fn heard(mods: &Mods, id: &str) -> Vec<Value> {
    mods.with_me(id, |me| {
        let keys: Vec<String> = me.storage.keys("").map(str::to_owned).collect();
        keys.iter().map(|k| me.storage.get(k).unwrap()).collect()
    })
    .unwrap()
}

/// The puppet's reply to an operation.
fn op(mods: &Mods, request: Value, game: Option<Access>) -> Result<Value, String> {
    let reply = mods.call("puppet", Event::Message, request, game).unwrap().unwrap();
    match reply.get("ok") {
        Some(value) => Ok(value.clone()),
        None => Err(reply["error"].as_str().unwrap().to_owned()),
    }
}

/// Runs `f` with a small world to lend.
fn with_game<R>(f: impl FnOnce(Access) -> R) -> (R, View) {
    let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        world.load_test_column(glam::IVec2::new(x, z), 60);
    }
    let mut entities = Entities::new(7);
    let rules = GameRules::default();
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
    let mut server = Server::new(Vec::new(), Dimension::Overworld, vec![level], &rules, 7);
    let mut view = View { day_time: 3 * 24_000 + 500, ..View::default() };
    let result = f(Access { server: &mut server, view: &mut view });
    (result, view)
}

// Packages.

#[test]
fn folders_and_zips_load_in_dependency_order() {
    let f = Folder::new("order");
    f.add("aaa", json!({"requires": {"zzz": "1.0.0"}}));
    f.add("bbb", json!({"after": ["ccc", "not_here"]}));
    f.add("ccc", json!({}));
    f.put("z.zip", &zip::write(&[("mod.json", &manifest("zzz", json!({})))], true));
    f.put("readme.txt", b"not a mod").put(".hidden/x", b"");
    let installed = f.load();
    assert_eq!(installed.refused(), []);
    assert_eq!(installed.mods().iter().map(|m| m.id()).collect::<Vec<_>>(), ["ccc", "bbb", "zzz", "aaa"]);
    assert!(Installed::load(&f.0.join("nothing")).is_empty());
}

#[test]
fn a_missing_or_old_requirement_refuses_the_mods_that_need_it() {
    let f = Folder::new("needs");
    f.add("aaa", json!({"requires": {"bbb": "1.0.0"}}));
    f.add("bbb", json!({"requires": {"ccc": "1.2.0"}}));
    f.add("ccc", json!({}));
    f.add("ddd", json!({"requires": {"missing": "1.0.0"}}));
    let installed = f.load();
    assert_eq!(installed.mods().iter().map(|m| m.id()).collect::<Vec<_>>(), ["ccc"]);
    let why = |file: &str| installed.refused().iter().find(|r| r.file == file).unwrap().reason.clone();
    assert_eq!(why("bbb"), "it needs \"ccc\" 1.2.0 or a later 1.x, and 1.0.0 is installed");
    assert_eq!(why("aaa"), "it needs \"bbb\" 1.0.0 or a later 1.x, which couldn't be loaded");
    assert_eq!(why("ddd"), "it needs \"missing\" 1.0.0 or a later 1.x, which isn't installed");
}

#[test]
fn mods_that_wait_for_each_other_are_refused_and_the_rest_load() {
    let f = Folder::new("cycle");
    f.add("aaa", json!({"requires": {"bbb": "1.0.0"}}));
    f.add("bbb", json!({"after": ["ccc"]}));
    f.add("ccc", json!({"after": ["aaa"]}));
    f.add("ddd", json!({"requires": {"aaa": "1.0.0"}}));
    f.add("fine", json!({}));
    let installed = f.load();
    assert_eq!(installed.mods().iter().map(|m| m.id()).collect::<Vec<_>>(), ["fine"]);
    let cycles = installed.refused().iter().filter(|r| r.reason.contains("wait for each other")).count();
    assert_eq!((installed.refused().len(), cycles), (4, 3), "{:?}", installed.refused());
}

#[test]
fn the_same_id_twice_loads_neither() {
    let f = Folder::new("twice");
    f.put("one/mod.json", &manifest("same", json!({})));
    f.put("two/mod.json", &manifest("same", json!({})));
    let installed = f.load();
    assert!(installed.is_empty());
    assert_eq!(installed.refused().len(), 2);
    assert_eq!(installed.refused()[0].reason, "one and two have the same id, \"same\"; keep one");
}

#[test]
fn a_mod_turned_off_stays_off_and_so_do_its_dependents() {
    let f = Folder::new("off");
    f.add("aaa", json!({})).add("bbb", json!({"requires": {"aaa": "1.0.0"}})).add("ccc", json!({}));
    let mut switches = Switches::load(&f.mods());
    assert!(!switches.is_off("aaa"));
    switches.set("aaa", false).unwrap();
    assert_eq!(fs::read_to_string(f.0.join("mods.json")).unwrap(), r#"{"off":["aaa"]}"#);
    let installed = f.load();
    assert_eq!(installed.mods().iter().map(|m| m.id()).collect::<Vec<_>>(), ["ccc"]);
    assert_eq!(installed.off().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["aaa"]);
    assert!(installed.refused()[0].reason.ends_with("which is turned off"));
    Switches::load(&f.mods()).set("aaa", true).unwrap();
    assert_eq!(f.load().mods().len(), 3);
    // Damage turns everything on rather than off.
    fs::write(f.0.join("mods.json"), "{").unwrap();
    assert_eq!(f.load().mods().len(), 3);
}

#[test]
fn refusing_a_mod_later_takes_its_dependents_along() {
    let f = Folder::new("later");
    f.add("aaa", json!({})).add("bbb", json!({"requires": {"aaa": "1.0.0"}})).add("ccc", json!({}));
    let mut installed = f.load();
    installed.refuse("aaa", "its block is broken");
    installed.refuse("unknown", "nothing");
    assert_eq!(installed.mods().iter().map(|m| m.id()).collect::<Vec<_>>(), ["ccc"]);
    assert_eq!(installed.refused()[0].reason, "its block is broken");
    assert_eq!(installed.refused().len(), 2);
}

#[test]
fn only_so_many_mods_load() {
    let f = Folder::new("many");
    for i in 0..limits::MODS + 2 {
        f.add(&format!("mod_{i:03}"), json!({}));
    }
    let installed = f.load();
    assert_eq!((installed.mods().len(), installed.refused().len()), (limits::MODS, 2));
}

#[test]
fn zips_that_reach_outside_are_refused() {
    let own = manifest("bad", json!({}));
    for (i, (name, why)) in [
        ("../evil.txt", "leaves the package"),
        ("a/../../evil.txt", "leaves the package"),
        ("/etc/evil", "absolute path"),
        ("C:/evil", "characters"),
        ("a\\..\\..\\evil", "leaves the package"),
        ("a//b", "plain path"),
        ("./a", "plain path"),
    ]
    .into_iter()
    .enumerate()
    {
        let f = Folder::new(&format!("outside-{i}"));
        f.put("bad.zip", &zip::write(&[("mod.json", &own), (name, b"x")], false));
        let reason = f.refusal();
        assert!(reason.contains(why), "{name}: {reason}");
    }
}

#[test]
fn zips_that_lie_or_are_damaged_are_refused() {
    let own = manifest("bad", json!({"server": "server.wasm"}));
    let refuse = |name: &str, bytes: &[u8], why: &str| {
        let f = Folder::new(name);
        f.put("bad.zip", bytes);
        let reason = f.refusal();
        assert!(reason.contains(why), "{name}: {reason}");
    };
    refuse("not-a-zip", b"hello", "the zip can't be read");
    refuse("nested", &zip::write(&[("inside/mod.json", &own)], false), "inside \"inside\"");
    refuse("no-manifest", &zip::write(&[("a.txt", b"")], false), "no mod.json");
    refuse("no-code", &zip::write(&[("mod.json", &own)], false), "names \"server.wasm\"");
    let huge = vec![b' '; limits::MANIFEST_BYTES + 1];
    refuse("huge-manifest", &zip::write(&[("mod.json", &huge)], true), "larger than 64 KiB");
    let bomb = vec![0u8; limits::MODULE_BYTES + 1];
    refuse("large-module", &zip::write(&[("mod.json", &own), ("server.wasm", &bomb)], true), "larger than 16384 KiB");
    // The directory says 100 bytes and the data inflates to far more.
    let mut lying = zip::write(&[("mod.json", &own), ("server.wasm", &bomb)], true);
    let central = lying.windows(4).rposition(|w| w == [0x50, 0x4b, 0x01, 0x02]).unwrap();
    lying[central + 24..central + 28].copy_from_slice(&100u32.to_le_bytes());
    refuse("lying-size", &lying, "damaged in the zip");
    // A symbolic link, as Unix archivers store it.
    let mut link = zip::write(&[("mod.json", &own), ("server.wasm", b"/etc/passwd")], false);
    let central = link.windows(4).rposition(|w| w == [0x50, 0x4b, 0x01, 0x02]).unwrap();
    link[central + 38..central + 42].copy_from_slice(&(0o120777u32 << 16).to_le_bytes());
    refuse("link", &link, "symbolic link");
}

#[test]
fn folders_are_checked_like_zips() {
    let f = Folder::new("deep");
    f.add("bad", json!({})).put(&format!("bad/{}x", "a/".repeat(limits::PACKAGE_DEPTH)), b"");
    assert!(f.refusal().contains("folders deep"), "{}", f.refusal());
    let f = Folder::new("api");
    f.add("bad", json!({"api": 2}));
    assert_eq!(f.refusal(), "it was made for mod API 2, and this game has API 1");
}

#[cfg(unix)]
#[test]
fn links_in_folders_are_refused() {
    use std::os::unix::fs::symlink;
    let f = Folder::new("links");
    f.add("bad", json!({"server": "server.wasm"}));
    symlink("/etc/passwd", f.mods().join("bad/server.wasm")).unwrap();
    assert!(f.refusal().contains("\"server.wasm\" is a symbolic link"));
    let f = Folder::new("linked-folder");
    f.put("../elsewhere/mod.json", &manifest("bad", json!({})));
    symlink(f.0.join("elsewhere"), f.mods().join("bad")).unwrap();
    assert_eq!(f.refusal(), "it is a symbolic link");
    // A file swapped for a link after the package opened.
    let f = Folder::new("swapped");
    f.add("fine", json!({})).put("fine/data/a.json", b"{}");
    let p = package::Package::open(&f.mods().join("fine")).unwrap();
    assert_eq!(p.json("data/a.json", 100), Ok(json!({})));
    assert_eq!(p.files("data/").map(|(name, _)| name).collect::<Vec<_>>(), ["data/a.json"]);
    fs::remove_file(f.mods().join("fine/data/a.json")).unwrap();
    symlink("/etc/passwd", f.mods().join("fine/data/a.json")).unwrap();
    assert!(p.read("data/a.json", 100).unwrap_err().contains("isn't a plain file"));
    assert!(p.read("../../x", 100).is_err());
}

// Code.

#[test]
fn modules_are_checked_when_they_load() {
    let refuse = |wat: &str, why: &str| {
        let f = Folder::new("module");
        f.code("bad", &wat::parse_str(wat).unwrap());
        let reason = f.refusal();
        assert!(reason.starts_with("\"server.wasm\" ") && reason.contains(why), "{reason}");
    };
    refuse("(module)", "doesn't export \"vc_api\"");
    let rest = r#"(func (export "vc_api") (result i32) (i32.const 1)) (func (export "vc_init"))"#;
    refuse(&format!("(module {rest})"), "doesn't export \"vc_event\"");
    refuse(&format!(r#"(module {rest} (func (export "vc_event")))"#), "\"vc_event\" with the wrong type");
    let all = format!(r#"{rest} (func (export "vc_event") (param i32))"#);
    refuse(&format!("(module {all})"), "doesn't export its \"memory\"");
    let import = |import: &str| format!(r#"(module {import} {all} (memory (export "memory") 1))"#);
    refuse(&import(r#"(import "wasi_snapshot_preview1" "fd_write" (func))"#), "from \"wasi_snapshot_preview1\"");
    refuse(&import(r#"(import "voxelcraft" "teleport" (func))"#), "\"teleport\", which this version doesn't have");
    refuse(&import(r#"(import "voxelcraft" "read" (func))"#), "\"read\" with the wrong parameters");
    refuse(&format!(r#"(module (import "voxelcraft" "read" (memory 1)) {all})"#), "with the wrong parameters");
    let f = Folder::new("nonsense");
    f.code("bad", b"MZ not wasm");
    assert_eq!(f.refusal(), "\"server.wasm\" isn't a WebAssembly module");
    let mut cut = puppet();
    cut.truncate(cut.len() - 5);
    let f = Folder::new("cut");
    f.code("bad", &cut);
    assert!(f.refusal().contains("isn't valid"));
}

/// Starts one mod that must fail in `vc_init` or before it, and says why.
fn start_fails(name: &str, wasm: &[u8]) -> String {
    let f = Folder::new(name);
    f.code("bad", wasm);
    let mods = f.start();
    assert!(!mods.is_running("bad"));
    let stopped = mods.take_stopped();
    assert_eq!(stopped.len(), 1);
    assert_eq!(mods.take_stopped(), []);
    stopped[0].reason.clone()
}

#[test]
fn a_mod_that_fails_to_start_says_why() {
    assert_eq!(
        start_fails("init-trap", &module("(unreachable)", "")),
        "it crashed; its last lines in the log may say why"
    );
    assert!(start_fails("init-loop", &module("(loop $l (br $l))", "")).contains("ran out of fuel"));
    let whole = |more: &str| {
        let text = format!(
            r#"(module (import "voxelcraft" "random" (func $random (result i64)))
                (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
                {more}
                (func (export "vc_init")) (func (export "vc_event") (param i32)))"#
        );
        wat::parse_str(text).unwrap()
    };
    let api = r#"(func (export "vc_api") (result i32) (i32.const 1))"#;
    let api2 = whole(r#"(memory (export "memory") 1) (func (export "vc_api") (result i32) (i32.const 2))"#);
    assert_eq!(start_fails("api2", &api2), "its code was built for mod API 2, and this version has 1");
    let big = whole(&format!(r#"(memory (export "memory") 2000) {api}"#));
    assert!(start_fails("big", &big).contains("memory"), "{}", start_fails("big", &big));
    let early = whole(&format!(
        r#"(memory (export "memory") 1) {api}
           (func $start (drop (call $call (i32.const 0) (i32.const 0)))) (start $start)"#
    ));
    assert_eq!(start_fails("early", &early), "it called the game from its start function; use vc_init");
    let spin = whole(&format!(r#"(memory (export "memory") 1) {api} (func $s (loop $l (br $l))) (start $s)"#));
    assert!(start_fails("spin", &spin).contains("ran out of fuel"));
}

#[test]
fn code_that_goes_wrong_in_an_event_stops_that_mod_alone() {
    let page = 65_536;
    let bad: Vec<(&str, String, &str)> = vec![
        ("trap", "(unreachable)".into(), "it crashed"),
        ("loop", "(loop $l (br $l))".into(), "ran out of fuel"),
        ("divide", "(drop (i32.div_u (i32.const 1) (i32.const 0)))".into(), "divide by zero"),
        ("deep", "(drop (call $deep (i32.const 0)))".into(), "its calls went too deep"),
        ("grow", "(loop $l (drop (memory.grow (i32.const 16))) (br $l))".into(), "more memory than its 64 MiB"),
        ("outside", "(drop (i32.load (i32.const 65536)))".into(), "it crashed"),
        ("call", format!("(drop (call $call (i32.const {page}) (i32.const 1)))"), "pointer outside"),
        ("call_wrap", "(drop (call $call (i32.const -1) (i32.const -1)))".into(), "pointer outside"),
        ("read", format!("(drop (call $read (i32.const {}) (i32.const 9)))", page - 4), "pointer outside"),
        ("answer", format!("(call $answer (i32.const 1) (i32.const {page}))"), "pointer outside"),
        ("answer_text", "(call $answer (i32.const 0) (i32.const 3))".into(), "wasn't valid JSON"),
        ("log", "(call $log (i32.const 0) (i32.const -8) (i32.const 9))".into(), "pointer outside"),
        ("log_much", "(loop $l (call $log (i32.const 3) (i32.const 0) (i32.const 1)) (br $l))".into(), "fuel"),
        ("calls", "(loop $l (drop (call $call (i32.const 0) (i32.const 9))) (br $l))".into(), "fuel"),
        (
            "blocks",
            "(loop $l (drop (call $block_get (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0))) (br $l))".into(),
            "fuel",
        ),
        ("randoms", "(loop $l (drop (call $random)) (br $l))".into(), "fuel"),
    ];
    let f = Folder::new("wrong");
    f.code("puppet", &puppet());
    for (id, event, _) in &bad {
        f.code(&format!("bad_{id}"), &module("", event));
    }
    let mods = f.start();
    for (id, _, why) in &bad {
        let id = format!("bad_{id}");
        assert!(mods.is_running(&id));
        let error = mods.call(&id, Event::Message, json!({"text": "hello"}), None).unwrap_err();
        assert!(error.contains(why), "{id}: {error}");
        assert!(!mods.is_running(&id));
        assert_eq!(mods.take_stopped(), [Stopped { id: id.clone(), name: id.clone(), reason: error }]);
        assert_eq!(mods.call(&id, Event::Message, json!({}), None).unwrap_err(), "the mod isn't running");
        assert_eq!(op(&mods, json!({"op": "storage.set", "key": id, "value": 1}), None), Ok(Value::Null));
    }
    assert_eq!(
        op(&mods, json!({"op": "storage.keys"}), None).unwrap().as_array().unwrap().len(),
        bad.len(),
        "the other mod played on"
    );
}

#[test]
fn a_stopped_mod_hears_nothing_more_and_its_data_is_saved() {
    let f = Folder::new("stopped");
    let tick = json!({"events": ["tick", "chat"]});
    f.code("good", &recorder(tick.clone(), ""));
    // Answers with nonsense, so its first event is its last.
    f.code("wild", &recorder(tick, "nonsense"));
    let mods = f.start();
    assert!(mods.wants(Event::Tick) && mods.wants(Event::Chat) && !mods.wants(Event::ServerStart));
    for _ in 0..3 {
        mods.begin_tick();
        mods.post(Event::Tick, || json!({}));
        mods.deliver(None);
    }
    assert_eq!(mods.take_stopped()[0].reason, "its answer wasn't valid JSON");
    assert_eq!(heard(&mods, "good").len(), 3);
    mods.save().write().unwrap();
    let saved = |id: &str| -> Value {
        serde_json::from_slice(&fs::read(f.0.join(format!("world/mods/{id}.json"))).unwrap()).unwrap()
    };
    assert_eq!(saved("good").as_object().unwrap().len(), 3);
    assert_eq!(saved("wild"), json!({"0000": {"event": "tick", "tick": 1}}));
    mods.stop("good", "enough");
    assert!(!mods.wants(Event::Tick) && !mods.wants(Event::Chat), "nobody listens now");
    assert!(mods.save().is_empty());
}

#[test]
fn fuel_is_counted_over_the_whole_tick() {
    // Uses most of what one event may.
    let spend = "(global.set $n (i32.const 0))
        (loop $l (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const 4000000))))";
    let f = Folder::new("tick-fuel");
    f.code("busy", &module("", spend));
    let mods = f.start();
    let run = || mods.call("busy", Event::Message, json!({}), None);
    assert_eq!(run(), Ok(None));
    let failed = (0..20).find_map(|_| run().err()).expect("it can't go on within one tick");
    assert!(failed.contains("too many ticks in a row"), "{failed}");
}

#[test]
fn a_mod_that_is_slow_every_tick_is_stopped_and_one_that_is_slow_at_times_is_not() {
    let fuel = |mods: &Mods, id: &str| {
        let running = mods.0.as_ref().unwrap().running().unwrap();
        running.slots.iter().find(|s| s.me().id() == id).unwrap().fuel
    };
    let spend = |n: u32| {
        format!(
            "(global.set $n (i32.const 0))
            (loop $l (global.set $n (i32.add (global.get $n) (i32.const 1)))
                (br_if $l (i32.lt_u (global.get $n) (i32.const {n}))))"
        )
    };
    let f = Folder::new("slow");
    f.code("slow", &module("", &spend(4_000_000))).code("light", &module("", &spend(400_000)));
    let mods = f.start();
    let run = |id: &str| mods.call(id, Event::Message, json!({}), None);
    // Now and then it may do a lot.
    for _ in 0..6 {
        assert_eq!(run("slow"), Ok(None));
        for _ in 0..10 {
            mods.begin_tick();
        }
        assert_eq!(fuel(&mods, "slow"), limits::TICK_FUEL);
    }
    // The other does a tenth of it every tick, for as long as it likes.
    let failed = (0..60).find_map(|_| {
        mods.begin_tick();
        assert_eq!(run("light"), Ok(None));
        run("slow").err()
    });
    let failed = failed.expect("every tick is too often");
    assert!(failed.contains("too many ticks in a row"), "{failed}");
    assert!(!mods.is_running("slow") && mods.is_running("light"));
}

/// Prints how long fuel takes here: the numbers behind the limits.
/// `cargo test --profile ci --lib mods::tests::how_long -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn how_long_fuel_takes() {
    let count = "(global.set $n (i32.const 0))
        (loop $l (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const 4000000))))";
    let ask = "(global.set $n (i32.const 0))
        (loop $l (drop (call $random)) (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const 500000))))";
    let f = Folder::new("time");
    f.code("count", &module("", count)).code("ask", &module("", ask)).code("puppet", &puppet());
    let mods = f.start();
    let time = |id: &str, fields: Value| {
        let left = |m: &Mods| {
            let running = m.0.as_ref().unwrap().running().unwrap();
            running.slots.iter().find(|s| s.me().id() == id).unwrap().fuel
        };
        let mut best = f64::MAX;
        for _ in 0..5 {
            mods.refill();
            let (before, start) = (left(&mods), std::time::Instant::now());
            mods.call(id, Event::Message, fields.clone(), None).unwrap();
            let millis = start.elapsed().as_secs_f64() * 1000.0;
            best = best.min(millis / (before - left(&mods)) as f64 * 1e6);
        }
        println!("{id}: {best:.2} ms for each million of fuel");
    };
    time("count", json!({}));
    time("ask", json!({}));
    time("puppet", json!({"op": "game.info"}));
}

/// Prints how long v1.13 Track 13's operations take against what they
/// charge, among as many players as one can name.
/// `cargo test --profile ci --lib mods::tests::how_long -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn how_long_player_operations_take() {
    use super::ops::people::{Kind, Person};
    use crate::commands::{PlayerRef, offline_uuid};
    use crate::entity::PlayerId;
    use crate::session::PlayerSession;

    let f = Folder::new("time-players");
    f.code("puppet", &puppet());
    let mods = f.start();
    let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        world.load_test_column(glam::IVec2::new(x, z), 60);
    }
    let (mut entities, rules) = (Entities::new(7), GameRules::default());
    let mut sessions: Vec<PlayerSession> =
        (0..256).map(|i| PlayerSession::new(PlayerId(i), glam::DVec3::new(0.5, 61.0, 0.5))).collect();
    let name = |i: usize| format!("Player_{i:03}");
    let mut people = Vec::new();
    let mut players = Vec::new();
    for (i, session) in sessions.iter_mut().enumerate() {
        people.push(Person { id: session.id, name: name(i), kind: Kind::Guest, permission: 0 });
        players.push(PlayerRef { name: name(i), selected: 0, session });
    }
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
    let mut server = Server::new(players, Dimension::Overworld, vec![level], &rules, 7);
    let mut view = View { people, ..View::default() };

    let (one, last) = (offline_uuid(&name(0)), offline_uuid(&name(255)));
    let everyone: Vec<_> = (0..256).map(|i| offline_uuid(&name(i))).collect();
    let lore: Vec<_> = (0..40).map(|i| format!("line {i} of a long story")).collect();
    let heavy = json!({"id": "stick", "count": 3, "components": {"minecraft:lore": lore}});
    let slots: Vec<_> = (0..54).map(|i| json!({"slot": i, "item": heavy})).collect();
    let deep =
        (0..40).fold(json!("x"), |v, _| json!({"translate": "%1$s%1$s", "with": ["a", v], "fallback": "%1$s%1$s"}));
    let buttons: Vec<_> = (0..300)
        .map(|i| json!({"label": format!("Button {i}"), "action": {"type": "custom", "id": format!("a:b{i}")}}))
        .collect();
    let menu = json!({"op": "menu.show", "player": one, "rows": 6, "slots": slots, "on_close": "drop"});
    // The last menu's number takes the place of a null `menu`.
    let requests = [
        ("list", json!({"op": "player.list"})),
        ("get", json!({"op": "player.get", "player": last})),
        ("message", json!({"op": "player.message", "player": one, "text": "hello"})),
        ("message all, 8 KB", json!({"op": "player.message", "all": true, "text": "x".repeat(8_000)})),
        ("message all, selector", json!({"op": "player.message", "all": true, "text": {"selector": "@a[limit=20]"}})),
        (
            "message, 16 selectors",
            json!({"op": "player.message", "player": one, "text": vec![json!({"selector": "@a[limit=1]"}); 16]}),
        ),
        (
            "message, 300 parts",
            json!({"op": "player.message", "player": one, "text": vec![json!({"text": "ab"}); 300]}),
        ),
        ("message, nested", json!({"op": "player.message", "player": one, "text": deep})),
        ("title all", json!({"op": "player.title", "all": true, "title": "Hello", "subtitle": "there"})),
        ("give", json!({"op": "player.give", "player": one, "item": "arrow"})),
        (
            "give 100 stacks, drop",
            json!({"op": "player.give", "player": one, "item": "stick", "count": 6_400, "drop": true}),
        ),
        ("take tag", json!({"op": "player.take", "player": one, "item": "#minecraft:logs", "count": 0})),
        ("take *", json!({"op": "player.take", "player": one, "item": "*", "all": true})),
        ("set_slot", json!({"op": "player.set_slot", "player": one, "slot": "hotbar.3", "item": heavy})),
        ("inventory", json!({"op": "player.inventory", "player": one, "slots": ["hotbar.*", "enderchest.*"]})),
        ("experience, most", json!({"op": "player.experience", "player": one, "points": i32::MAX})),
        ("experience, least", json!({"op": "player.experience", "player": one, "points": i32::MIN})),
        (
            "grant",
            json!({"op": "player.advancement", "player": one, "advancement": "adventure/adventuring_time", "grant": true}),
        ),
        (
            "revoke",
            json!({"op": "player.advancement", "player": one, "advancement": "adventure/adventuring_time", "grant": false}),
        ),
        ("menu.show 54", menu.clone()),
        ("menu.get 54", json!({"op": "menu.get", "menu": null})),
        ("menu.update 54", json!({"op": "menu.update", "menu": null, "slots": slots, "take": true})),
        ("menu.close 54", json!({"op": "menu.close", "menu": null})),
        ("menu.show all", json!({"op": "menu.show", "players": everyone, "rows": 1})),
        ("menu.close all", json!({"op": "menu.close", "menu": null})),
        (
            "dialog.show",
            json!({"op": "dialog.show", "player": one, "dialog":
            {"type": "minecraft:multi_action", "title": "Pick", "actions": buttons}}),
        ),
        (
            "dialog.show, nested",
            json!({"op": "dialog.show", "player": one, "dialog":
            {"type": "minecraft:notice", "title": {"text": "x".repeat(60_000)}}}),
        ),
        ("dialog.close", json!({"op": "dialog.close", "player": one})),
    ];
    let mut best = vec![(f64::MAX, 0); requests.len()];
    let mut said = vec![String::new(); requests.len()];
    let mut last_menu = Value::Null;
    for _ in 0..5 {
        for (at, (_, request)) in requests.iter().enumerate() {
            let mut request = request.clone();
            if request.get("menu").is_some_and(Value::is_null) {
                request["menu"] = last_menu.clone();
            }
            mods.refill();
            view.sent.clear();
            view.uuids = None;
            server.outputs.clear();
            let start = std::time::Instant::now();
            let lent = Access { server: &mut server, view: &mut view };
            let reply = mods.call("puppet", Event::Message, request, Some(lent)).unwrap().unwrap();
            let millis = start.elapsed().as_secs_f64() * 1000.0;
            let running = mods.0.as_ref().unwrap().running().unwrap();
            let used = limits::TICK_FUEL - running.slots[0].fuel;
            best[at] = if millis < best[at].0 { (millis, used) } else { best[at] };
            said[at] = reply.get("error").map_or(String::new(), Value::to_string);
            last_menu = reply.pointer("/ok/menu").cloned().unwrap_or(last_menu);
        }
    }
    for (((name, _), (millis, used)), said) in requests.iter().zip(best).zip(said) {
        let used = used as f64 / 1e6;
        println!("{name:24} {millis:8.3} ms, {used:7.3} M fuel, {:6.2} ms a million {said}", millis / used);
    }
}

#[test]
fn all_mods_together_have_one_memory_limit() {
    let f = Folder::new("memory");
    // Each takes 200 MiB when it is told to.
    let grow = "(drop (memory.grow (i32.const 3200)))";
    let ids: Vec<String> = (0..7).map(|i| format!("big_{i}")).collect();
    for id in &ids {
        f.add(id, json!({"server": "server.wasm", "memory_mib": 256}));
        f.put(&format!("{id}/server.wasm"), &module("", grow));
    }
    let mods = f.start();
    let run = |id: &str| mods.call(id, Event::Message, json!({}), None);
    for id in &ids[..5] {
        assert_eq!(run(id), Ok(None), "{id}");
    }
    let failed = run(&ids[5]).unwrap_err();
    assert_eq!(failed, "it needs more memory, and all mods together have used their 1024 MiB");
    // One that stops gives its memory back.
    mods.stop(&ids[0], "enough");
    assert_eq!(run(&ids[6]), Ok(None));
}

#[test]
fn a_fuel_bill_is_the_same_every_time() {
    let used = |name: &str| {
        let f = Folder::new(name);
        f.code("puppet", &puppet());
        let mods = f.start();
        let one = |request: Value| {
            let left = |m: &Mods| m.0.as_ref().unwrap().running().unwrap().slots[0].fuel;
            let before = left(&mods);
            let _ = op(&mods, request, None);
            before - left(&mods)
        };
        [one(json!({"op": "game.info"})), one(json!({"op": "game.info"})), one(json!({"op": "nothing"}))]
    };
    let first = used("bill-1");
    assert_eq!(first[0], first[1]);
    assert!(first[0] > limits::CALL_FUEL);
    assert_eq!(first, used("bill-2"));
}

#[test]
fn random_repeats_for_the_same_world_and_mod_only() {
    let roll = "(i64.store (i32.const 1) (call $random))
        (i32.store8 (i32.const 0) (i32.const 34)) (i32.store8 (i32.const 17) (i32.const 34))
        (global.set $n (i32.const 16))
        (loop $l
            (i32.store8 (i32.add (i32.const 0) (global.get $n)) (i32.add (i32.const 65)
                (i32.and (i32.load8_u (i32.add (i32.const 0) (i32.shr_u (i32.add (global.get $n) (i32.const 1)) (i32.const 1)))) (i32.const 15))))
            (global.set $n (i32.sub (global.get $n) (i32.const 1)))
            (br_if $l (i32.gt_u (global.get $n) (i32.const 8))))
        (i64.store (i32.const 1) (i64.const 0x4141414141414141))
        (call $answer (i32.const 0) (i32.const 18))";
    let f = Folder::new("random");
    f.code("one", &module("", roll)).code("two", &module("", roll));
    let rolls = |seed: u64, id: &str| -> Vec<Value> {
        let mods = Mods::start(&f.load(), Side::Server, WorldInfo { seed, ..f.world() });
        (0..8).map(|_| mods.call(id, Event::Message, json!({}), None).unwrap().unwrap()).collect()
    };
    let first = rolls(7, "one");
    assert_eq!(first, rolls(7, "one"));
    assert_ne!(first, rolls(8, "one"));
    assert_ne!(first, rolls(7, "two"));
    assert!(first.windows(2).all(|w| w[0] != w[1]), "{first:?}");
}

// Events.

#[test]
fn before_events_can_be_cancelled_by_the_first_that_wants_to() {
    let f = Folder::new("before");
    let chat = json!({"events": ["before.chat"]});
    f.code("a_quiet", &recorder(chat.clone(), ""));
    f.code("b_no", &recorder(chat.clone(), r#"{"cancel":true}"#));
    f.code("c_late", &recorder(chat, ""));
    let mods = f.start();
    assert!(mods.wants_before(Event::Chat) && !mods.wants(Event::Chat));
    assert!(mods.ask(Event::Chat, || json!({"player": "x", "text": "hi"})));
    assert!(!mods.ask(Event::Command, || unreachable!("nobody listens")));
    assert_eq!(heard(&mods, "a_quiet")[0]["event"], "before.chat");
    assert_eq!(heard(&mods, "b_no")[0]["text"], "hi");
    assert!(heard(&mods, "c_late").is_empty());
    mods.stop("b_no", "test");
    assert!(!mods.ask(Event::Chat, || json!({"text": "again"})));
    assert_eq!(heard(&mods, "c_late").len(), 1);
}

#[test]
fn world_operations_are_errors_without_the_game() {
    let f = Folder::new("no-game");
    f.code("puppet", &puppet());
    let mods = f.start();
    for name in ["game.time", "game.set_time", "game.rule", "game.weather", "game.difficulty"] {
        assert!(op(&mods, json!({"op": name}), None).unwrap_err().contains("before event"), "{name}");
    }
    let info = op(&mods, json!({"op": "game.info"}), None).unwrap();
    assert_eq!((&info["seed"], &info["world"], &info["api"]), (&json!("7"), &json!("Test"), &json!(1)));
    assert_eq!(op(&mods, json!({"op": "game.mods"}), None).unwrap()[0]["id"], "puppet");
    assert_eq!(op(&mods, json!({"op": "game.side"}), None), Ok(json!("server")));
    for bad in [json!({}), json!({"op": 5}), json!({"op": "nothing"}), json!({"op": "game.nothing"})] {
        assert!(op(&mods, bad, None).is_err());
    }
}

#[test]
fn operations_change_the_game_and_read_it_back() {
    let f = Folder::new("game");
    f.code("puppet", &puppet());
    // Copies a block of the ground on top, then tries all that can't work.
    // Its answer is the first step that went wrong, or 0.
    let get = |level: i32, x: i64, y: i64, z: i64| {
        format!("(call $block_get (i32.const {level}) (i32.const {x}) (i32.const {y}) (i32.const {z}))")
    };
    let set = |y: i32, state: &str| {
        format!("(call $block_set (i32.const 0) (i32.const 1) (i32.const {y}) (i32.const 1) {state})")
    };
    let ground = "(global.get $n)";
    let steps = [
        (set(80, ground), "(i32.const 1)"),
        (set(80, ground), "(i32.const 0)"),
        (get(0, 1, 80, 1), ground),
        (set(81, "(i32.const 99999999)"), "(i32.const -1)"),
        (set(81, "(i32.const -5)"), "(i32.const -1)"),
        (set(32767, "(i32.const 1)"), "(i32.const -1)"),
        (get(0, 2147483647, -2147483648, -2147483648), "(i32.const -1)"),
        (get(1, 1, 50, 1), "(i32.const -1)"),
        (get(9, 1, 50, 1), "(i32.const -1)"),
    ];
    let mut body = format!("(global.set $n {}) (i32.store8 (i32.const 0) (i32.const 48))", get(0, 1, 50, 1));
    for (i, (call, wanted)) in steps.iter().enumerate() {
        body += &format!(
            "(if (i32.ne {call} {wanted}) (then (i32.store8 (i32.const 0) (i32.const {})) \
             (call $answer (i32.const 0) (i32.const 1)) (return)))",
            49 + i
        );
    }
    f.code("blocks", &module("", &(body + "(call $answer (i32.const 0) (i32.const 1))")));
    let mods = f.start();
    let (_, view) = with_game(|mut game| {
        assert_eq!(mods.call("blocks", Event::Message, json!({}), Some(game.lend())), Ok(Some(json!(0))));
        let at = |game: &Access, y| game.server.levels[0].world.get_block(IVec3::new(1, y, 1)).unwrap();
        assert_ne!(at(&game, 80), Block::AIR);
        assert_eq!((at(&game, 80), at(&game, 81)), (at(&game, 50), Block::AIR));
        let mut op = |request| op(&mods, request, Some(game.lend()));
        assert_eq!(op(json!({"op": "game.time"})), Ok(json!({"time": 500, "day": 3, "game_time": 0})));
        assert_eq!(op(json!({"op": "game.set_time", "time": 13_000})), Ok(Value::Null));
        assert_eq!(op(json!({"op": "game.time"})).unwrap()["time"], 13_000);
        assert!(op(json!({"op": "game.set_time", "time": 24_000})).is_err());
        assert_eq!(op(json!({"op": "game.weather"})), Ok(json!("clear")));
        op(json!({"op": "game.set_weather", "weather": "rain"})).unwrap();
        op(json!({"op": "game.set_weather", "weather": "thunder", "ticks": 600})).unwrap();
        assert_eq!(op(json!({"op": "game.weather"})), Ok(json!("thunder")));
        assert!(op(json!({"op": "game.set_weather", "weather": "snow"})).is_err());
        assert_eq!(op(json!({"op": "game.rule", "name": "keep_inventory"})), Ok(json!(false)));
        op(json!({"op": "game.set_rule", "name": "keep_inventory", "value": true})).unwrap();
        assert_eq!(op(json!({"op": "game.rule", "name": "keep_inventory"})), Ok(json!(true)));
        assert!(op(json!({"op": "game.set_rule", "name": "keep_inventory", "value": 3})).is_err());
        assert!(op(json!({"op": "game.set_rule", "name": "no_such_rule", "value": 3})).is_err());
        assert!(op(json!({"op": "game.rule", "name": "no_such_rule"})).is_err());
    });
    assert_eq!(
        view.changes,
        [Change::DayTime(3 * 24_000 + 13_000), Change::Weather(true, true, Some(600)), Change::Rules],
        "one of each kind, however often a mod asks"
    );
    assert!(view.rules.bool("keep_inventory"));
}

/// Asking for replies too long to give, over and over, costs what making
/// them does.
#[test]
fn replies_that_are_too_long_cost_fuel_too() {
    let f = Folder::new("long-replies");
    f.code("puppet", &puppet());
    let mods = f.start();
    let long = "x".repeat(250);
    for i in 0..5_000 {
        mods.with_me("puppet", |me| me.storage.set(&format!("{long}{i}"), &json!(0)).unwrap());
    }
    let keys = json!({"op": "storage.keys"});
    assert_eq!(op(&mods, keys.clone(), None), Err("the reply is longer than 1 MiB".into()));
    let asked = (1..=20).find(|_| mods.call("puppet", Event::Message, keys.clone(), None).is_err());
    assert!(asked.is_some_and(|n| n > 2), "{asked:?}");
    assert!(!mods.is_running("puppet"));
}

#[test]
fn block_changes_reach_the_mods_that_watch_them() {
    let f = Folder::new("blocks");
    f.code("stone", &recorder(json!({"events": ["block.changed"], "blocks": ["minecraft:stone"]}), ""));
    f.code("chest", &recorder(json!({"events": ["block.changed"], "blocks": ["chest"]}), ""));
    f.code("unwatched", &recorder(json!({"events": ["block.changed"]}), ""));
    let mods = f.start();
    let change = |from, to| mods.block_changed(Dimension::Nether, IVec3::new(1, 2, -3), from, to);
    change(Block::DIRT, Block::AIR);
    assert!(!mods.pending());
    change(Block::DIRT, Block::STONE);
    change(Block::STONE, Block::AIR);
    mods.deliver(None);
    let stone = heard(&mods, "stone");
    assert_eq!(
        stone[0],
        json!({"event": "block.changed", "tick": 0, "level": "minecraft:the_nether", "pos": [1, 2, -3],
            "from": {"id": "minecraft:dirt", "properties": {}}, "to": {"id": "minecraft:stone", "properties": {}}})
    );
    assert_eq!(stone[1]["to"]["id"], "minecraft:air");
    assert!(heard(&mods, "chest").is_empty() && heard(&mods, "unwatched").is_empty());
}

#[test]
fn a_flood_of_events_is_cut_off_and_order_is_kept() {
    let f = Folder::new("flood");
    f.code("good", &recorder(json!({"events": ["message"]}), ""));
    let mods = f.start();
    for i in 0..limits::QUEUE + 100 {
        mods.post(Event::Message, || json!({"n": i}));
    }
    mods.deliver(None);
    let heard = heard(&mods, "good");
    assert_eq!(heard.len(), limits::QUEUE);
    assert!(heard.iter().enumerate().all(|(i, e)| e["n"] == i));
    assert!(!mods.pending());
}

#[test]
fn timers_fire_on_their_tick_without_a_subscription() {
    let f = Folder::new("timers");
    f.code("puppet", &puppet());
    let mods = f.start();
    // The timer's event is an operation to the puppet only if its data
    // could be one, so look at the timers themselves.
    assert_eq!(op(&mods, json!({"op": "timer.after", "ticks": 2, "data": {"a": 1}}), None), Ok(json!(1)));
    assert_eq!(op(&mods, json!({"op": "timer.every", "ticks": 1}), None), Ok(json!(2)));
    assert!(op(&mods, json!({"op": "timer.after", "ticks": 0}), None).is_err());
    let mut fired = Vec::new();
    for _ in 0..3 {
        mods.begin_tick();
        let due = mods.pending();
        let next = mods.with_me("puppet", |me| me.timers.next()).unwrap();
        mods.deliver(None);
        fired.push((due, next));
    }
    assert_eq!(fired, [(true, Some(1)), (true, Some(2)), (true, Some(3))]);
    assert_eq!(op(&mods, json!({"op": "timer.cancel", "id": 2}), None), Ok(json!(true)));
    assert_eq!(op(&mods, json!({"op": "timer.cancel", "id": 1}), None), Ok(json!(false)));
    mods.begin_tick();
    assert!(!mods.pending());
}

#[test]
fn a_mod_cannot_be_run_from_inside_a_mod() {
    let f = Folder::new("inside");
    f.code("good", &recorder(json!({"events": ["before.chat", "chat"]}), r#"{"cancel":true}"#));
    let mods = f.start();
    mods.each_me(|_| {
        // As if one of its operations had caused this.
        assert!(!mods.ask(Event::Chat, || json!({})), "not asked");
        assert!(mods.call("good", Event::Message, json!({}), None).is_err());
        mods.post(Event::Chat, || json!({"later": true}));
        mods.deliver(None);
        mods.begin_tick();
    });
    assert!(heard(&mods, "good").is_empty());
    mods.deliver(None);
    assert_eq!(heard(&mods, "good")[0]["later"], true);
}

#[test]
fn the_client_half_has_its_own_instance_and_operations() {
    let f = Folder::new("client");
    f.add("puppet", json!({"server": "both.wasm", "client": "both.wasm"})).put("puppet/both.wasm", &puppet());
    f.code("server_only", &puppet());
    let installed = f.load();
    let mods = Mods::start(&installed, Side::Client, WorldInfo::default());
    assert_eq!((mods.side(), mods.is_running("server_only")), (Some(Side::Client), false));
    assert!(op(&mods, json!({"op": "storage.set", "key": "a", "value": 1}), None).unwrap_err().contains("server code"));
    assert!(op(&mods, json!({"op": "game.time"}), None).unwrap_err().contains("server code"));
    assert_eq!(op(&mods, json!({"op": "game.side"}), None), Ok(json!("client")));
    assert_eq!(op(&mods, json!({"op": "timer.after", "ticks": 5}), None), Ok(json!(1)));
    assert!(op(&mods, json!({"op": "events.subscribe", "events": ["block.broken"]}), None).is_err());
    assert_eq!(op(&mods, json!({"op": "events.subscribe", "events": ["tick"]}), None), Ok(Value::Null));
    assert!(mods.wants(Event::Tick) && mods.save().is_empty());
}

#[test]
fn large_requests_and_replies_are_errors() {
    let f = Folder::new("large");
    f.code("puppet", &puppet());
    f.code(
        "long",
        &module(
            "(drop (memory.grow (i32.const 31)))",
            "
        (if (i32.gt_u (call $call (i32.const 0) (i32.const 1048577)) (i32.const 100)) (then unreachable))",
        ),
    );
    let mods = f.start();
    assert_eq!(mods.call("long", Event::Message, json!({}), None), Ok(None));
    let half = "x".repeat(limits::MESSAGE_BYTES / 2);
    mods.with_me("puppet", |me| {
        me.storage.set("a", &json!([half.clone(), half.clone()])).unwrap();
    });
    assert_eq!(
        op(&mods, json!({"op": "storage.get", "key": "a"}), None).unwrap_err(),
        "the reply is longer than 1 MiB"
    );
}

#[test]
fn damaged_data_keeps_the_mod_out_and_the_file_in_place() {
    let f = Folder::new("damaged");
    f.code("puppet", &puppet());
    let file = f.0.join("world/mods/puppet.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{\"a\":").unwrap();
    let mods = f.start();
    assert!(!mods.is_running("puppet"));
    assert!(mods.take_stopped()[0].reason.contains("damaged"));
    assert!(mods.save().is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{\"a\":");
}

#[test]
fn extensions_go_with_the_mod() {
    #[derive(Default, Debug, PartialEq)]
    struct Hud(u32);
    let f = Folder::new("ext");
    f.code("puppet", &puppet());
    let mods = f.start();
    assert_eq!(mods.with_me("puppet", |me| std::mem::replace(me.ext.get::<Hud>(), Hud(4))), Some(Hud(0)));
    assert_eq!(mods.with_me("puppet", |me| me.ext.peek::<Hud>().map(|h| h.0)), Some(Some(4)));
    mods.stop("puppet", "test");
    assert_eq!(mods.with_me("puppet", |me| me.ext.peek::<Hud>().is_some()), None);
}

#[test]
fn no_mods_is_nothing_at_all() {
    let f = Folder::new("none");
    f.add("content_only", json!({}));
    let mods = Mods::start(&f.load(), Side::Server, f.world());
    assert!(!mods.is_on() && !mods.pending() && !mods.wants(Event::Tick));
    assert!(!mods.ask(Event::Chat, || unreachable!()));
    mods.post(Event::Tick, || unreachable!());
    mods.begin_tick();
    mods.deliver(None);
    mods.close();
    assert!(mods.save().is_empty() && !Path::new(&f.0.join("world/mods")).exists());
}
