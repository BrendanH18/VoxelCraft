//! v1.13 Track 12: `voxelcraft --check-mod`, as an author or CI runs it: the
//! real program, without a display, and with nothing written anywhere.
#![cfg(feature = "client")]

#[path = "fixtures/mods/support.rs"]
mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;
use support::{manifest, module, puppet, recorder};

/// A folder of packages, removed at the end.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every file and folder below `dir`.
fn tree(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            found.extend(tree(&entry.path()));
        }
        found.push(entry.path());
    }
    found.sort();
    found
}

impl Folder {
    fn new(name: &str) -> Folder {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("check-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("home")).unwrap();
        Folder(dir)
    }

    fn put(&self, path: &str, bytes: impl AsRef<[u8]>) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Runs the check in here and returns its exit code and what it said.
    fn check(&self, packages: &[&str]) -> (i32, String) {
        let before = tree(&self.0);
        let home = self.0.join("home");
        let out = Command::new(env!("CARGO_BIN_EXE_voxelcraft"))
            .arg("--check-mod")
            .args(packages)
            .current_dir(&self.0)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .envs([("HOME", &home), ("XDG_DATA_HOME", &home), ("XDG_RUNTIME_DIR", &home), ("LOCALAPPDATA", &home)])
            .output()
            .expect("the game runs");
        assert_eq!(tree(&self.0), before, "it writes nothing");
        let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap();
        (out.status.code().expect("it ends by itself"), text)
    }
}

#[track_caller]
fn says(text: &str, wanted: &[&str]) {
    for line in wanted {
        assert!(text.contains(line), "no {line:?} in:\n{text}");
    }
}

#[test]
fn a_good_mod_is_described() {
    let f = Folder::new("good");
    let more = json!({"name": "Gems", "version": "1.2.0", "server": "s.wasm", "client": "c.wasm"});
    f.put("gems/mod.json", manifest("gems", more));
    f.put("gems/s.wasm", recorder(json!({"events": ["tick", "before.chat"]}), ""));
    let logs = r#"(call $log (i32.const 2) (i32.const 8) (i32.const 5))"#;
    f.put("gems/c.wasm", module(&format!("(i32.store8 (i32.const 8) (i32.const 104)) {logs}"), ""));
    f.put("gems/content/blocks/lamp.json", r#"{"name": "Lamp", "properties": {"lit": ["false", "true"]}, "shine": 1}"#);
    f.put("gems/content/items/ruby.json", r#"{"texture": "gems:item/ruby"}"#);
    f.put("gems/content/items/opal.json", r#"{"texture": "gems:item/opal"}"#);
    f.put("gems/content/mobs/ember_wolf.json", r#"{"name": "Ember Wolf", "base": "minecraft:wolf", "egg": {}}"#);
    f.put("gems/data/gems/recipe/lamp.json", "{");
    f.put("gems/data/minecraft/tags/item/gems.json", "{}");
    f.put("gems/assets/gems/textures/item/ruby.png", b"not looked at");
    let (code, text) = f.check(&["gems"]);
    assert_eq!(code, 0, "{text}");
    says(
        &text,
        &[
            "Gems 1.2.0 (gems), a folder\n",
            "  block gems:lamp \"Lamp\", 2 states\n",
            "  item gems:ruby \"Ruby\"\n",
            "  item gems:ember_wolf_spawn_egg \"Ember Wolf Spawn Egg\"\n",
            "  mob gems:ember_wolf \"Ember Wolf\"\n",
            "  data pack: 2 files for gems, minecraft\n",
            "  resource pack: 1 file for gems\n",
            "  server code s.wasm, ",
            "    listens to tick, before.chat\n",
            " of 50000000 fuel and 64 of 65536 KiB of memory\n",
            "  client code c.wasm, ",
            "answer, block_get, block_set, call, log, random, read\n",
            "    log info: [gems] h",
            // Warnings: a field, two textures and a broken file.
            "warning: content/blocks/lamp.json: shine: ",
            "warning: content/blocks/lamp.json names no texture, so it shows as a placeholder\n",
            "warning: content/items/opal.json names gems:item/opal, and assets/gems/textures/item/opal.png isn't in",
            "warning: \"data/gems/recipe/lamp.json\" isn't valid JSON",
            "No errors.\n",
        ],
    );
    // The ruby has its picture, and an egg needs none.
    assert_eq!(text.matches("warning: ").count(), 4, "{text}");
}

#[test]
fn what_is_wrong_is_named_and_fails() {
    let f = Folder::new("bad");
    f.put("a/mod.json", manifest("a_mod", json!({})));
    f.put("a/content/blocks/x.json", r#"{"hardness": "hard", "light": 16}"#);
    f.put("a/content/items/y.json", r#"{"max_stack": 65}"#);
    let (code, text) = f.check(&["a"]);
    assert_eq!(code, 1, "{text}");
    says(
        &text,
        &[
            "a (a_mod 1.0.0) can't be loaded\n",
            "  error: content/blocks/x.json: hardness: ",
            "  error: content/blocks/x.json: light: ",
            "  error: content/items/y.json: max_stack: ",
            "There are errors.\n",
        ],
    );

    // A mob the game would only leave out.
    f.put("b/mod.json", manifest("b_mod", json!({})));
    f.put("b/content/mobs/dragon.json", r#"{"name": "Mine", "base": "minecraft:ender_dragon"}"#);
    let (code, text) = f.check(&["b"]);
    assert_eq!(code, 1, "{text}");
    says(&text, &["error: content/mobs/dragon.json is left out", "warning: content/mobs/dragon.json: "]);

    // No package at all, and one of another version.
    fs::create_dir_all(f.0.join("empty")).unwrap();
    f.put("later/mod.json", r#"{"api": 2}"#);
    f.put("file.txt", "text");
    for (path, reason) in [
        ("empty", "it has no mod.json"),
        ("nowhere", "it can't be read"),
        ("file.txt", "the zip can't be read"),
        ("later", "it was made for mod API 2, and this game has API 1"),
        ("home/..", "its mod.json is inside \"a\" and must be at the top"),
    ] {
        let (code, text) = f.check(&[path]);
        assert_eq!(code, 1, "{path}: {text}");
        says(&text, &[reason, "There are errors."]);
        assert!(!text.starts_with(' '), "it says which: {text}");
    }
    let (code, text) = f.check(&[]);
    assert_eq!(code, 2, "{text}");
}

#[test]
fn code_that_fails_at_its_start_is_an_error() {
    let f = Folder::new("code");
    for (name, wasm, reason) in [
        ("crashes", module("(unreachable)", ""), "vc_init in the server code: it crashed"),
        ("hangs", module("(loop $l (br $l))", ""), "vc_init in the server code: it ran out of fuel"),
        ("deep", module("(drop (call $deep (i32.const 0)))", ""), "its calls went too deep"),
        ("grows", module("(drop (memory.grow (i32.const 60000)))", ""), "it needs more memory than its 64 MiB"),
        ("text", b"(module)".to_vec(), "\"m.wasm\" isn't a WebAssembly module"),
        ("bare", wat::parse_str("(module)").unwrap(), "\"m.wasm\" doesn't export \"vc_api\""),
        (
            "wasi",
            wat::parse_str(r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)))"#).unwrap(),
            "needs \"fd_write\" from \"wasi_snapshot_preview1\", which no mod has",
        ),
    ] {
        f.put(&format!("{name}/mod.json"), manifest(name, json!({"server": "m.wasm"})));
        f.put(&format!("{name}/m.wasm"), wasm);
        let (code, text) = f.check(&[name]);
        assert_eq!(code, 1, "{name}: {text}");
        says(&text, &[reason]);
    }
}

#[test]
fn a_mod_is_checked_with_the_ones_it_requires() {
    let f = Folder::new("needs");
    f.put("shop/mod.json", manifest("shop", json!({"requires": {"coins": "1.0.0"}, "server": "m.wasm"})));
    f.put("shop/m.wasm", puppet());
    f.put("coins/mod.json", manifest("coins", json!({})));
    f.put("coins/content/items/coin.json", "{}");
    let (code, text) = f.check(&["shop"]);
    assert_eq!(code, 1, "{text}");
    says(&text, &["it needs \"coins\" 1.0.0 or a later 1.x, which isn't installed"]);
    // One of them as a zip.
    let files = ["mod.json", "content/items/coin.json"];
    let files = files.map(|p| (p, fs::read(f.0.join("coins").join(p)).unwrap()));
    let files: Vec<_> = files.iter().map(|(p, b)| (*p, b.as_slice())).collect();
    f.put("coins.zip", voxelcraft::datapack::zip_stored(&files));
    let (code, text) = f.check(&["shop", "coins.zip"]);
    assert_eq!(code, 0, "{text}");
    says(
        &text,
        &["coins 1.0.0 (coins), a zip\n", "item coins:coin \"Coin\"", "  no code\n", "shop 1.0.0 (shop), a folder\n"],
    );
}
