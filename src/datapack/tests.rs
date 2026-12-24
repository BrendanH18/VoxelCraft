//! v1.6 Track 1: pack metadata, discovery and ordering, merged files and
//! tags, saved lists and the pack recipe, loot and advancement readers.
//! Nothing here installs packs (the game's active data stays built-in);
//! `tests/datapacks.rs` does.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::files::{DataPacks, LoadedPack, TagValue, parse_tag_file, resolve_tags};
use super::format::{self, Compatibility, PackFormat};
use super::recipes::{Overlay, Shape};
use super::repository::{DataPackConfig, Pack, Repository};
use super::*;
use crate::crafting::Grid;
use crate::crafting::book::RecipeId;
use crate::inventory::Stack;
use crate::item::Item;

fn meta(text: &str) -> Result<format::Metadata, String> {
    format::read(text.as_bytes())
}

#[test]
fn pack_mcmeta_formats_and_compatibility() {
    let m = meta(r#"{"pack":{"description":"Hi","min_format":129,"max_format":129}}"#).unwrap();
    assert_eq!(m.description, "Hi");
    assert_eq!(m.formats, (PackFormat::new(129, 0), PackFormat::new(129, i32::MAX)));
    assert_eq!(m.compatibility, Compatibility::Compatible);
    assert!(m.warnings.is_empty());
    // A newer minor than 26.4's 129.0.
    let m = meta(r#"{"pack":{"description":"x","min_format":[129,1],"max_format":130}}"#).unwrap();
    assert_eq!(m.compatibility, Compatibility::TooNew);
    // An old pack_format-only pack still reads, as too old.
    let m = meta(r#"{"pack":{"description":"x","pack_format":48}}"#).unwrap();
    assert_eq!(m.formats, (PackFormat::new(48, 0), PackFormat::new(48, 0)));
    assert_eq!(m.compatibility, Compatibility::TooOld);
    // `pack_format` past 81 needs min_format and max_format: Java reads the
    // description alone and calls the pack unknown.
    let m = meta(r#"{"pack":{"description":"x","pack_format":129}}"#).unwrap();
    assert_eq!(m.compatibility, Compatibility::Unknown);
    assert!(m.warnings[0].starts_with(
        "Error reading pack metadata, attempting fallback type: Pack declares support for version newer than 81, but \
         is missing mandatory fields min_format and max_format"
    ));
    let m = meta(r#"{"pack":{"description":"x","min_format":129}}"#).unwrap();
    assert!(m.warnings[0].ends_with("Pack missing field, must declare both min_format and max_format"));
    let m = meta(r#"{"pack":{"description":"x","min_format":61,"max_format":129}}"#).unwrap();
    assert!(m.warnings[0].contains(
        "Pack declares support for format 61, but game versions supporting formats 15 to 81 require a \
         supported_formats field. Add \"supported_formats\": [61, 81] or require a version greater or equal to 82.0."
    ));
    // A pack spanning both eras declares both.
    let m = meta(
        r#"{"pack":{"description":"x","pack_format":61,"supported_formats":[61,81],"min_format":61,"max_format":129}}"#,
    )
    .unwrap();
    assert_eq!(m.compatibility, Compatibility::Compatible);
    assert!(m.warnings.is_empty());
    let m = meta(r#"{"pack":{"description":"x","min_format":[100,2],"max_format":[90,0]}}"#).unwrap();
    assert!(m.warnings[0].ends_with("Pack min_format (100.2) is greater than max_format (90.0)"));
    // Unreadable files aren't packs at all.
    assert_eq!(meta(r#"{"nope":{}}"#).unwrap_err(), "Missing metadata");
    assert!(meta("{").unwrap_err().starts_with("Failed to read pack metadata"));
    assert!(meta(r#"{"pack":{"min_format":129,"max_format":129}}"#).unwrap_err().contains("No key description"));
    // Text components and feature flags.
    let m =
        meta(r#"{"pack":{"description":[{"text":"a","extra":[{"text":"b"}]},"c"],"min_format":129,"max_format":129}}"#)
            .unwrap();
    assert_eq!(m.description, "abc");
    let m = meta(
        r#"{"pack":{"description":"x","min_format":129,"max_format":129},"features":{"enabled":["trade_rebalance"]}}"#,
    )
    .unwrap();
    assert_eq!(m.features, ["minecraft:trade_rebalance"]);
    let e = meta(r#"{"pack":{"description":"x","min_format":129,"max_format":129},"features":{"enabled":["foo"]}}"#)
        .unwrap_err();
    assert!(e.ends_with("Unknown feature ids: minecraft:foo"), "{e}");
}

#[test]
fn overlays_apply_by_format_in_order() {
    let m = meta(
        r#"{"pack":{"description":"x","min_format":129,"max_format":129},"overlays":{"entries":[
            {"directory":"now","min_format":129,"max_format":129},
            {"directory":"later","min_format":130,"max_format":140},
            {"directory":"also_now","min_format":100,"max_format":[129,5]}]}}"#,
    )
    .unwrap();
    assert_eq!(m.overlays, ["now", "also_now"]);
    let e = meta(
        r#"{"pack":{"description":"x","min_format":129,"max_format":129},"overlays":{"entries":[
            {"directory":"bad dir","min_format":129,"max_format":129}]}}"#,
    )
    .unwrap_err();
    assert!(e.ends_with("bad dir is not accepted directory name"), "{e}");
    // An overlay reaching back before 82 needs `formats` in every overlay.
    let e = meta(
        r#"{"pack":{"description":"x","min_format":129,"max_format":129},"overlays":{"entries":[
            {"directory":"old","min_format":70,"max_format":129}]}}"#,
    )
    .unwrap_err();
    assert!(e.contains("Overlay \"old\" missing required field formats"), "{e}");
}

/// A scratch folder, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-datapack-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const MCMETA: &str = r#"{"pack":{"description":"A pack","min_format":129,"max_format":129}}"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn folder_pack(dir: &Path, name: &str, files: &[(&str, &str)]) {
    write(&dir.join(name).join("pack.mcmeta"), MCMETA);
    for (path, text) in files {
        write(&dir.join(name).join(path), text);
    }
}

#[test]
fn discovery_ordering_and_the_saved_lists() {
    let dir = scratch("discover");
    folder_pack(&dir, "b", &[]);
    folder_pack(&dir, "a", &[]);
    std::fs::write(dir.join("c.zip"), zip::write_stored(&[("pack.mcmeta", MCMETA.as_bytes())])).unwrap();
    std::fs::create_dir_all(dir.join("junk")).unwrap();
    std::fs::write(dir.join("notes.txt"), "x").unwrap();
    let mut repo = Repository::new(Some(dir.clone()));
    let mut log = Vec::new();
    // A world without a saved list: vanilla, then every new world pack.
    let config = repo.configure(&DataPackConfig::default(), |l| log.push(l));
    assert_eq!(repo.selected_ids(), ["vanilla", "file/a", "file/b", "file/c.zip"]);
    assert_eq!(config.enabled, repo.selected_ids());
    assert!(config.disabled.is_empty());
    assert!(log.contains(&"Found new data pack file/a, loading it automatically".to_string()));
    let junk = dir.join("junk");
    assert!(
        repo.warnings.contains(&format!("Found non-pack entry '{}' without pack.mcmeta, ignoring", junk.display()))
    );
    let pack = repo.pack("file/c.zip").unwrap();
    assert_eq!(
        (pack.chat_link(), pack.extended_description()),
        ("[file/c.zip (world)]".into(), "A pack (world)".into())
    );
    assert_eq!(repo.pack("vanilla").unwrap().chat_link(), "[vanilla (built-in)]");
    // The saved order wins; disabled packs stay out; new ones join on top.
    let saved = DataPackConfig {
        enabled: vec!["vanilla".into(), "file/gone".into(), "file/b".into()],
        disabled: vec!["file/a".into()],
    };
    log.clear();
    let config = repo.configure(&saved, |l| log.push(l));
    assert_eq!(config.enabled, ["vanilla", "file/b", "file/c.zip"]);
    assert_eq!(config.disabled, ["file/a"]);
    assert!(log.contains(&"Missing data pack file/gone".to_string()));
    // Nothing selected: vanilla is forced (and required anyway).
    let none = DataPackConfig {
        enabled: vec![],
        disabled: vec!["file/a".into(), "file/b".into(), "file/c.zip".into(), "vanilla".into()],
    };
    log.clear();
    repo.configure(&none, |l| log.push(l));
    assert_eq!(repo.selected_ids(), ["vanilla"]);
    assert!(log.contains(&"No datapacks selected, forcing vanilla".to_string()));
    // Vanilla can't leave, and stays at the bottom.
    repo.set_selected(&["file/a", "file/b"]);
    assert_eq!(repo.selected_ids(), ["vanilla", "file/a", "file/b"]);
    // `/reload`'s discovery: new packs not disabled join at the top.
    folder_pack(&dir, "d", &[]);
    let next = repo.discover_new(&["file/c.zip".to_string()]);
    assert_eq!(next, ["vanilla", "file/a", "file/b", "file/d"]);
    // `Position.insert`: a top pack goes above the others; a bottom pack
    // below everything but the fixed bottom packs.
    let lookup = |id: &str| repo.pack(id).map(|p| (p.fixed, p.top));
    let mut list = vec!["vanilla".to_string(), "file/a".to_string()];
    Pack::insert(&mut list, repo.pack("file/b").unwrap(), false, lookup);
    assert_eq!(list, ["vanilla", "file/a", "file/b"]);
    let mut bottom = repo.pack("file/d").unwrap().clone();
    bottom.top = false;
    Pack::insert(&mut list, &bottom, false, lookup);
    assert_eq!(list, ["vanilla", "file/d", "file/a", "file/b"]);
    // A fixed required pack goes back to its place.
    repo.set_selected(&["file/a", "vanilla", "file/b"]);
    assert_eq!(repo.selected_ids(), ["vanilla", "file/a", "file/b"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_lists_round_trip_and_old_worlds_load_vanilla_only() {
    let config = DataPackConfig { enabled: vec!["vanilla".into(), "file/x".into()], disabled: vec!["file/y".into()] };
    assert_eq!(config.serialize(), r#"{"Disabled":["file/y"],"Enabled":["vanilla","file/x"]}"#);
    assert_eq!(DataPackConfig::deserialize(&config.serialize()), config);
    // A world saved before v1.6 has no key: `DataPackConfig.DEFAULT`.
    let old = DataPackConfig::default();
    assert_eq!((old.enabled.as_slice(), old.disabled.len()), (["vanilla".to_string()].as_slice(), 0));
    assert_eq!(DataPackConfig::deserialize("not json"), old);
    assert_eq!(DataPackConfig::deserialize(r#"{"Enabled":[1]}"#), old);
    // And opening such a world selects vanilla alone.
    let dir = scratch("old-world");
    let manager = PackManager::open(Some(&dir), &DataPackConfig::default());
    assert_eq!(manager.repository.selected_ids(), ["vanilla"]);
    assert!(manager.packs().is_vanilla());
    assert!(dir.join("datapacks").is_dir());
    let _ = std::fs::remove_dir_all(&dir);
}

fn loaded(id: &str, files: &[(&str, &str)]) -> LoadedPack {
    LoadedPack::from_files(id, files.iter().map(|(p, t)| (p.to_string(), t.as_bytes().to_vec())))
}

#[test]
fn files_layer_by_pack_and_tags_merge() {
    let vanilla = loaded("vanilla", &[("minecraft/tags/item/planks.json", r#"{"values":["minecraft:oak_planks"]}"#)]);
    let low = loaded(
        "file/low",
        &[
            ("minecraft/recipe/stick.json", "low"),
            ("minecraft/tags/item/planks.json", r#"{"values":["minecraft:birch_planks"]}"#),
            ("minecraft/tags/item/mine.json", r#"{"values":["minecraft:stone"]}"#),
        ],
    );
    let high = loaded(
        "file/high",
        &[
            ("minecraft/recipe/stick.json", "high"),
            ("demo/recipe/new.json", "new"),
            ("minecraft/tags/item/planks.json", r##"{"values":["#minecraft:mine",{"id":"demo:x","required":false}]}"##),
            ("minecraft/tags/item/mine.json", r#"{"replace":true,"values":["minecraft:dirt"]}"#),
            ("minecraft/tags/item/broken.json", r#"{"values":"no"}"#),
            ("minecraft/worldgen/biome/plains.json", "{}"),
            ("minecraft/dimension/x.json", "{}"),
        ],
    );
    assert_eq!(high.ignored, 1);
    let packs = DataPacks::from_packs(vec![low.clone(), vanilla.clone(), high]);
    assert_eq!(packs.ids("dimension"), ["minecraft:x"]);
    // The top pack wins per id; the vanilla pack's place decides whether a
    // file replaces built-in data.
    assert_eq!(
        packs.layered("recipe"),
        [("demo:new".to_string(), b"new".to_vec(), true), ("minecraft:stick".to_string(), b"high".to_vec(), true)]
    );
    let below = DataPacks::from_packs(vec![low, vanilla]);
    assert_eq!(below.layered("recipe"), [("minecraft:stick".to_string(), b"low".to_vec(), false)]);
    assert!(packs.files("worldgen/biome").is_empty());
    // Tags: values add up pack by pack; `replace` clears those below.
    let tags = packs.tags("tags/item");
    let ids = |t: &str| tags[t].iter().map(|v| v.id.as_str()).collect::<Vec<_>>();
    assert_eq!(
        // Pack order: `file/low`, then `vanilla`, then `file/high`.
        ids("minecraft:planks"),
        ["minecraft:birch_planks", "minecraft:oak_planks", "#minecraft:mine", "demo:x"]
    );
    assert_eq!(ids("minecraft:mine"), ["minecraft:dirt"]);
    assert!(!tags.contains_key("minecraft:broken"));
    let files = packs.files("tags/item");
    let planks = &files.iter().find(|(id, _)| id == "minecraft:planks").unwrap().1;
    assert_eq!(
        String::from_utf8_lossy(planks),
        r##"{"values":["minecraft:birch_planks","minecraft:oak_planks","#minecraft:mine",{"id":"demo:x","required":false}]}"##
    );
    // Resolved: nested tags expand in place, optional missing ids drop out.
    let resolved = resolve_tags(&tags, |id| id.starts_with("minecraft:"));
    assert_eq!(resolved["minecraft:planks"], ["minecraft:birch_planks", "minecraft:oak_planks", "minecraft:dirt"]);
}

#[test]
fn tag_files_and_required_references() {
    let (values, replace) =
        parse_tag_file(br##"{"replace":true,"values":["stone","#minecraft:logs",{"id":"x:y","required":false}]}"##)
            .unwrap();
    assert!(replace);
    assert_eq!(
        values,
        [
            TagValue { id: "minecraft:stone".into(), required: true },
            TagValue { id: "#minecraft:logs".into(), required: true },
            TagValue { id: "x:y".into(), required: false },
        ]
    );
    assert!(parse_tag_file(br#"{"values":["Bad Id"]}"#).is_err());
    assert!(parse_tag_file(br#"{"replace":1,"values":[]}"#).is_err());
    let mut tags = BTreeMap::new();
    tags.insert("t:a".to_string(), vec![TagValue { id: "t:missing".into(), required: true }]);
    tags.insert("t:b".to_string(), vec![TagValue { id: "#t:a".into(), required: true }]);
    tags.insert(
        "t:c".to_string(),
        vec![TagValue { id: "#t:a".into(), required: false }, TagValue { id: "t:ok".into(), required: true }],
    );
    tags.insert("t:loop".to_string(), vec![TagValue { id: "#t:loop".into(), required: true }]);
    let built = resolve_tags(&tags, |id| id == "t:ok");
    // A missing required element fails its tag and every tag needing it.
    assert!(!built.contains_key("t:a") && !built.contains_key("t:b"));
    assert_eq!(built["t:c"], ["t:ok"]);
    assert!(!built.contains_key("t:loop"));
}

#[test]
fn overlays_and_zips_load_their_files() {
    let dir = scratch("overlay");
    folder_pack(
        &dir,
        "p",
        &[
            ("data/demo/recipe/a.json", "root"),
            ("data/demo/recipe/b.json", "root-b"),
            ("now/data/demo/recipe/a.json", "overlay"),
            ("data/Bad/recipe/c.json", "x"),
        ],
    );
    let mut warnings = Vec::new();
    let pack = files::load_pack("file/p", &repository::Location::Folder(dir.join("p")), &["now".into()], &mut |w| {
        warnings.push(w)
    });
    let packs = DataPacks::from_packs(vec![pack]);
    assert_eq!(
        packs.files("recipe"),
        [("demo:a".to_string(), b"overlay".to_vec()), ("demo:b".to_string(), b"root-b".to_vec())]
    );
    assert!(warnings.iter().any(|w| w.starts_with("Non [a-z0-9_.-] character in namespace Bad")), "{warnings:?}");
    let zip_path = dir.join("z.zip");
    std::fs::write(
        &zip_path,
        zip::write_stored(&[
            ("pack.mcmeta", MCMETA.as_bytes()),
            ("data/demo/loot_table/x.json", b"{}"),
            // Neither an inactive overlay nor a resource is data.
            ("later/data/demo/loot_table/y.json", b"{}"),
            ("assets/data/demo/loot_table/z.json", b"{}"),
        ]),
    )
    .unwrap();
    let pack = files::load_pack("file/z.zip", &repository::Location::Zip(zip_path), &[], &mut |_| {});
    assert_eq!(DataPacks::from_packs(vec![pack]).files("loot_table"), [("demo:x".to_string(), b"{}".to_vec())]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_overlay_wins_over_the_others_and_the_root() {
    let dir = scratch("overlay-order");
    folder_pack(
        &dir,
        "p",
        &[
            ("data/demo/recipe/a.json", "root-a"),
            ("data/demo/recipe/b.json", "root-b"),
            ("data/demo/recipe/c.json", "root-c"),
            ("one/data/demo/recipe/a.json", "one-a"),
            ("one/data/demo/recipe/b.json", "one-b"),
            ("two/data/demo/recipe/a.json", "two-a"),
            // An overlay named `data`: this file is its `demo:d` recipe and
            // also the root's `data` namespace, folder `demo`.
            ("data/data/demo/recipe/d.json", "both"),
        ],
    );
    let overlays = ["one".into(), "two".into(), "data".into()];
    let pack = files::load_pack("file/p", &repository::Location::Folder(dir.join("p")), &overlays, &mut |_| {});
    let packs = DataPacks::from_packs(vec![pack]);
    assert_eq!(
        packs.files("recipe"),
        [
            ("demo:a".to_string(), b"two-a".to_vec()),
            ("demo:b".to_string(), b"one-b".to_vec()),
            ("demo:c".to_string(), b"root-c".to_vec()),
            ("demo:d".to_string(), b"both".to_vec()),
        ]
    );
    let demo = packs.files("demo");
    assert_eq!(demo.iter().map(|(_, b)| b.as_slice()).collect::<Vec<_>>(), [b"both"]);
    let _ = std::fs::remove_dir_all(&dir);
}

fn grid(cells: &[(usize, Item)]) -> Grid {
    let mut g = Grid::new(3);
    for &(i, item) in cells {
        g.cells[i] = Some(Stack::new(item, 1));
    }
    g
}

#[test]
fn pack_recipes_parse_match_and_replace() {
    let tags: BTreeMap<String, Vec<String>> =
        [("planks".to_string(), vec!["oak_planks".to_string(), "birch_planks".to_string()])].into();
    // Shaped, trimmed to its filled cells, mirrored or not.
    let r = recipes::parse(
        "demo:ladder",
        br##"{"type":"minecraft:crafting_shaped","pattern":["   "," D ","#  "],"key":{"D":"minecraft:diamond","#":"#minecraft:planks"},"result":{"id":"minecraft:ladder","count":3}}"##,
        &tags,
    )
    .unwrap();
    let Shape::Shaped(w, h, _) = &r.shape else { panic!("{r:?}") };
    assert_eq!((*w, *h), (2, 2));
    let ladder = crate::crafting::book::java_item("ladder").unwrap();
    assert_eq!(r.result(), Some(Stack::new(ladder, 3)));
    let oak = crate::crafting::book::java_item("oak_planks").unwrap();
    assert!(r.matches_grid(&grid(&[(4, Item::DIAMOND), (6, oak)])));
    assert!(r.matches_grid(&grid(&[(1, Item::DIAMOND), (5, oak)])), "mirrored");
    assert!(!r.matches_grid(&grid(&[(4, Item::DIAMOND), (8, Item::DIAMOND)])));
    // Shapeless.
    let r = recipes::parse(
        "demo:two",
        br#"{"type":"crafting_shapeless","ingredients":["minecraft:diamond",["minecraft:stick","minecraft:diamond"]],"result":{"id":"minecraft:emerald"}}"#,
        &tags,
    )
    .unwrap();
    assert!(r.matches_grid(&grid(&[(0, Item::STICK), (8, Item::DIAMOND)])));
    assert!(!r.matches_grid(&grid(&[(0, Item::STICK), (8, Item::STICK)])));
    // An ingredient whose options overlap another's doesn't take the item
    // the other needs, whatever the order in the grid.
    let r = recipes::parse(
        "demo:overlap",
        br#"{"type":"crafting_shapeless","ingredients":[["minecraft:stick","minecraft:diamond"],"minecraft:stick"],"result":{"id":"minecraft:emerald"}}"#,
        &tags,
    )
    .unwrap();
    assert!(r.matches_grid(&grid(&[(0, Item::STICK), (8, Item::DIAMOND)])));
    assert!(r.matches_grid(&grid(&[(0, Item::DIAMOND), (8, Item::STICK)])));
    assert!(!r.matches_grid(&grid(&[(0, Item::DIAMOND), (8, Item::DIAMOND)])));
    // Java's errors.
    let err = |json: &str| recipes::parse("demo:x", json.as_bytes(), &tags).unwrap_err();
    assert!(err(r#"{"type":"crafting_shaped","pattern":["AB"],"key":{"A":"minecraft:stick"},"result":{"id":"minecraft:stick"}}"#)
        .contains("Pattern references symbol 'B' but it's not defined in the key"));
    assert!(err(r#"{"type":"minecraft:nope"}"#).contains("minecraft:recipe_serializer]: minecraft:nope"));
    assert!(
        err(r#"{"type":"smelting","ingredient":"minecraft:no_such_item","result":{"id":"minecraft:stick"},"cookingtime":1}"#)
            .contains("minecraft:item]: minecraft:no_such_item")
    );
    assert!(
        err(r##"{"type":"crafting_shapeless","ingredients":["#minecraft:nope"],"result":{"id":"minecraft:stick"}}"##)
            .contains("Missing tag #minecraft:nope")
    );
    // The overlay: a pack above vanilla replaces a built-in id (here with
    // a broken file, which removes it), one below vanilla doesn't.
    assert!(RecipeId::from_name("stick").is_some(), "the built-in stick recipe");
    let files = vec![
        ("minecraft:stick".to_string(), b"{broken".to_vec(), true),
        (
            "minecraft:torch".to_string(),
            br#"{"type":"crafting_shapeless","ingredients":["minecraft:dirt"],"result":{"id":"minecraft:diamond"}}"#
                .to_vec(),
            false,
        ),
        (
            "demo:smelt".to_string(),
            br#"{"type":"smelting","ingredient":"minecraft:dirt","result":{"id":"minecraft:diamond"},"cookingtime":100,"experience":0.5}"#.to_vec(),
            true,
        ),
        (
            "demo:cut".to_string(),
            br#"{"type":"stonecutting","ingredient":"minecraft:dirt","result":{"id":"minecraft:diamond","count":2}}"#
                .to_vec(),
            true,
        ),
    ];
    let overlay = Overlay::build(&files, &tags);
    assert!(overlay.replaced.contains("stick") && !overlay.replaced.contains("torch"));
    assert_eq!(overlay.recipes.len(), 2);
    let sticks = grid(&[(1, oak), (4, oak)]);
    assert!(overlay.hides_builtin(&sticks));
    assert_eq!(overlay.craft(&sticks), None);
    let dirt = crate::crafting::book::java_item("dirt").unwrap();
    let cooked = overlay.cook(recipes::Cooking::Smelting, dirt).unwrap().unwrap();
    assert_eq!((cooked.result, cooked.time, cooked.xp), (Some(Stack::new(Item::DIAMOND, 1)), 100, 0.5));
    assert_eq!(overlay.cook(recipes::Cooking::Blasting, dirt), None);
    assert_eq!(overlay.stonecutting(dirt, &[]), [(Item::DIAMOND, 2)]);
    assert!(overlay.changes_stonecutting());
}

#[test]
fn loot_tables_and_advancements_read_as_the_game_needs() {
    use active::{check_loot_table, loot_key};
    assert_eq!(loot_key("minecraft:chests/simple_dungeon"), "simple_dungeon");
    assert_eq!(loot_key("chests/simple_dungeon"), "simple_dungeon");
    assert_eq!(loot_key("minecraft:archaeology/desert_well"), "archaeology/desert_well");
    assert_eq!(loot_key("demo:chests/x"), "demo:chests/x");
    assert!(crate::world::loot::builtin_table("simple_dungeon"));
    let ok: serde_json::Value = serde_json::from_str(
        r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","weight":3}]}]}"#,
    )
    .unwrap();
    assert!(check_loot_table(&ok).is_ok());
    let bad = |t: &str| check_loot_table(&serde_json::from_str(t).unwrap()).unwrap_err();
    assert!(bad(r#"{"pools":[{"entries":[]}]}"#).contains("rolls"));
    // Effective weights at or below zero are skipped at roll time.
    for weight in [i32::MIN, -1, 0, i32::MAX] {
        let mut valid = ok.clone();
        valid["pools"][0]["entries"][0]["weight"] = weight.into();
        check_loot_table(&valid).unwrap();
    }
    assert!(
        bad(r#"{"pools":[{"rolls":1,"entries":[{"type":"item","weight":2147483648}]}]}"#).contains("Invalid weight")
    );
    assert!(bad(r#"{"pools":[{"rolls":1,"entries":[{"type":"wat"}]}]}"#).contains("loot_pool_entry_type"));
    // Advancements take `advancements.json`'s shape, with Java's defaults.
    let vanilla = serde_json::json!({"story/mine_stone": {"display": {"title": "Stone Age", "description": "Mine Stone with your new Pickaxe"}}});
    let vanilla = vanilla.as_object().unwrap();
    let v = active::normalize_advancement(
        br#"{"parent":"minecraft:story/root","criteria":{"a":{"trigger":"minecraft:tick"},"b":{"trigger":"minecraft:tick"}},
            "display":{"icon":{"id":"minecraft:diamond"},"title":{"translate":"advancements.story.mine_stone.title"},
            "description":{"text":"Own ","extra":["text"]},"frame":"goal","show_toast":false}}"#,
        vanilla,
    )
    .unwrap();
    assert_eq!(v["parent"], "story/root");
    assert_eq!(v["requirements"], serde_json::json!([["a"], ["b"]]));
    assert_eq!(v["display"]["title"], "Stone Age");
    assert_eq!(v["display"]["description"], "Own text");
    assert_eq!(v["display"]["icon"], "diamond");
    assert_eq!(
        (v["display"]["frame"].as_str(), v["display"]["toast"].as_bool(), v["display"]["announce"].as_bool()),
        (Some("goal"), Some(false), Some(true))
    );
    let e = active::normalize_advancement(br#"{"criteria":{}}"#, vanilla).unwrap_err();
    assert_eq!(e, "Advancement criteria cannot be empty");
    let e = active::normalize_advancement(
        br#"{"criteria":{"a":{"trigger":"tick"}},"display":{"icon":{"id":"minecraft:nope"},"title":"t","description":"d"}}"#,
        vanilla,
    )
    .unwrap_err();
    assert!(e.contains("minecraft:item]: minecraft:nope"));
}

#[test]
fn datapack_create_names_and_metadata() {
    let dir = scratch("create");
    assert_eq!(create_pack(&dir, "Upper", "d"), Err(CreateError::InvalidName));
    assert_eq!(create_pack(&dir, "..", "d"), Err(CreateError::InvalidName));
    assert_eq!(create_pack(&dir, "con", "d"), Err(CreateError::InvalidFullName));
    assert_eq!(create_pack(&dir, "lpt1.txt", "d"), Err(CreateError::InvalidFullName));
    assert_eq!(create_pack(&dir, "ends.", "d"), Err(CreateError::InvalidFullName));
    assert_eq!(create_pack(&dir, "my_pack", "Hello"), Ok(()));
    assert_eq!(create_pack(&dir, "my_pack", "Hello"), Err(CreateError::AlreadyExists));
    assert!(dir.join("my_pack/data").is_dir());
    let m = format::read(&std::fs::read(dir.join("my_pack/pack.mcmeta")).unwrap()).unwrap();
    assert_eq!((m.description.as_str(), m.compatibility), ("Hello", Compatibility::Compatible));
    assert_eq!(CreateError::AlreadyExists.message("my_pack"), "Pack with name 'my_pack' already exists");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builtin_tags_hold_the_command_and_criteria_tags() {
    let tags = active::builtin_tags();
    assert!(tags["item"]["planks"].contains(&"minecraft:oak_planks".to_string()));
    // The vanilla layer's tag files resolve to the same members.
    let packs = DataPacks::vanilla();
    let resolved = resolve_tags(&packs.tags("tags/item"), |_| true);
    assert!(resolved["minecraft:planks"].contains(&"minecraft:oak_planks".to_string()));
    let resolved = resolve_tags(&packs.tags("tags/entity_type"), |_| true);
    assert!(resolved["minecraft:undead"].contains(&"minecraft:husk".to_string()));
}
