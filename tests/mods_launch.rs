//! v1.13: a folder of mods becomes blocks, items and mobs at launch
//! (`mods::launch`). One test, since a process registers content once.

use std::fs;
use std::path::Path;

use serde_json::json;
use voxelcraft::content::spawn_egg::{self, Spawns};
use voxelcraft::mods::content::{self, define::Rarity};
use voxelcraft::mods::{Installed, launch, mobs};
use voxelcraft::world::block::Block;

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn manifest(id: &str, requires: serde_json::Value) -> String {
    json!({"id": id, "version": "1.2.0", "api": 1, "requires": requires}).to_string()
}

#[test]
fn a_folder_of_mods_becomes_content_and_a_refused_mod_leaves_none() {
    let root = std::env::temp_dir().join(format!("vc-mods-launch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let dir = root.join("mods");
    let good = manifest("gems", json!({}));
    let wolf = r#"{"name": "Ember Wolf", "base": "minecraft:wolf", "health": 30, "egg": {"tab": "spawn_eggs"}}"#;
    write(
        &dir.join("gems"),
        &[
            ("mod.json", &good),
            ("content/blocks/ruby_ore.json", r#"{"name": "Ruby Ore", "hardness": 3, "shine": 1}"#),
            ("content/blocks/notes.txt", "not a block"),
            ("content/items/ruby.json", "\u{feff}{\"rarity\": \"rare\"}"),
            ("content/mobs/ember_wolf.json", wolf),
            // Its egg is the item the mod has already.
            ("content/mobs/own_egg.json", r#"{"name": "Own", "base": "minecraft:cow", "egg": {}}"#),
            ("content/items/own_egg_spawn_egg.json", r#"{"name": "A Strange Egg"}"#),
            ("content/mobs/dragon.json", r#"{"name": "Mine", "base": "minecraft:ender_dragon"}"#),
        ],
    );
    // Its item is wrong, so its block and mob must not exist either.
    let broken = manifest("broken", json!({}));
    write(
        &dir.join("broken"),
        &[
            ("mod.json", &broken),
            ("content/blocks/fine.json", "{}"),
            ("content/items/bad.json", r#"{"max_stack": 65}"#),
            ("content/mobs/pig.json", r#"{"name": "Pig", "base": "minecraft:pig"}"#),
        ],
    );
    // It is fine, but needs the broken one.
    let needy = manifest("needy", json!({"broken": "1.0.0"}));
    write(&dir.join("needy"), &[("mod.json", &needy), ("content/blocks/fine.json", "{}")]);
    // Only mobs, and none that needs an item.
    let plain = manifest("plain", json!({}));
    write(
        &dir.join("plain"),
        &[("mod.json", &plain), ("content/mobs/big_cow.json", r#"{"name": "Big Cow", "base": "minecraft:cow"}"#)],
    );

    let mut installed = Installed::load(&dir);
    assert_eq!(installed.mods().len(), 4, "the packages themselves are fine: {:?}", installed.refused());
    launch::register(&mut installed).expect("nothing read the tables before");

    let ids: Vec<&str> = installed.mods().iter().map(|m| m.id()).collect();
    assert_eq!(ids, ["gems", "plain"]);
    let reason = |file: &str| &installed.refused().iter().find(|r| r.file == file).unwrap().reason;
    assert!(reason("broken").contains("content/items/bad.json: max_stack"), "{}", reason("broken"));
    assert!(reason("needy").contains("\"broken\""), "{}", reason("needy"));

    // What loaded is there, under its names.
    let ore = content::find_state("gems:ruby_ore").expect("the block");
    assert_eq!(Block::from_name("gems:ruby_ore"), Some(ore));
    assert_eq!(ore.hardness(), 3.0);
    let ruby = content::find_item("gems:ruby").expect("the item");
    assert_eq!(content::rarity(ruby), Some(Rarity::Rare));
    // A mod without blocks and items adds nothing a guest would need.
    assert_eq!(content::mods().iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["gems"]);

    // Nothing of a refused mod is.
    for id in ["broken:fine", "needy:fine"] {
        assert!(content::find_state(id).is_none(), "{id}");
    }
    assert!(mobs::find("broken:pig").is_none());
    assert_eq!(content::blocks().len(), 1);

    // Mobs, and the items that are their eggs.
    let wolf = mobs::find("gems:ember_wolf").expect("the mob");
    let egg = content::find_item("gems:ember_wolf_spawn_egg").expect("its egg");
    assert_eq!(spawn_egg::spawns(egg), Some(Spawns::Custom(wolf)));
    let ty = content::item_type(egg).unwrap();
    assert_eq!((ty.title, ty.def.tab, ty.def.max_stack), ("Ember Wolf Spawn Egg", Some("spawn_eggs"), 64));
    let own = content::find_item("gems:own_egg_spawn_egg").unwrap();
    assert_eq!(content::item_type(own).unwrap().title, "A Strange Egg");
    assert_eq!(spawn_egg::spawns(own), Some(Spawns::Custom(mobs::find("gems:own_egg").unwrap())));
    assert!(mobs::find("plain:big_cow").is_some());
    assert!(mobs::find("gems:dragon").is_none());

    // What was left out or ignored is said, for that mod.
    let said = |text: &str| installed.warnings().iter().any(|(id, w)| id == "gems" && w.contains(text));
    assert!(said("content/mobs/dragon.json"), "{:?}", installed.warnings());
    assert!(said("shine") && said("notes.txt"), "{:?}", installed.warnings());

    // Too late for another folder: its content is refused, not half taken.
    let mut again = Installed::load(&dir);
    assert!(launch::register(&mut again).is_err());
    assert_eq!(again.mods().iter().map(|m| m.id()).collect::<Vec<_>>(), ["plain"]);
    fs::remove_dir_all(root).unwrap();
}
