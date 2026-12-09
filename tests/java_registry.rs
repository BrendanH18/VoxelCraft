//! Missing reference names must have an owner and disappear from the ledger as they land.
use serde_json::Value;
use std::collections::BTreeSet;
use voxelcraft::{item::Item, java_registry, potion::Potion};
const ALLOWED: &[&str] = &["v0.15", "v0.16", "v0.17", "v0.18", "deferred", "none"];
fn gaps() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/registry_gaps.json")).unwrap()
}
/// v1.9: the names Java 26.4 adds, owned by v1.9's tracks until registered.
fn gaps_26_4() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.4/registry_gaps.json")).unwrap()
}
fn names_26_4() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.4/registry_names.json")).unwrap()
}
#[test]
fn reference_registry_gaps_are_complete_current_and_assigned() {
    let reference: Value = serde_json::from_str(include_str!("fixtures/java/26.3/registry_names.json")).unwrap();
    let brewing: Value = serde_json::from_str(include_str!("fixtures/java/26.3/brewing.json")).unwrap();
    let g = gaps();
    for (kind, resolve) in
        [("blocks", java_registry::resolves_block as fn(&str, &str) -> bool), ("items", java_registry::resolves_item)]
    {
        let names = reference[kind].as_object().unwrap();
        let entries = g[kind].as_object().unwrap();
        for (id, english) in names {
            assert_eq!(
                !resolve(id, english.as_str().unwrap()),
                entries.contains_key(id),
                "{kind}/{id}: missing owner or stale gap"
            );
        }
        for id in entries.keys() {
            assert!(names.contains_key(id), "invented {kind} gap {id}");
        }
        println!("registry {kind}: {} reference names, {} owned gaps", names.len(), entries.len());
    }
    let potions: BTreeSet<_> = brewing["potions"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for id in &potions {
        assert_eq!(Potion::from_id(id).is_none(), g["potions"].get(id).is_some(), "potion {id}");
    }
    for kind in ["blocks", "items", "potions"] {
        for (id, entry) in g[kind].as_object().unwrap() {
            assert!(ALLOWED.contains(&entry["release"].as_str().unwrap()), "{kind}/{id}: bad release");
            assert!(!entry["reason"].as_str().unwrap().trim().is_empty(), "{kind}/{id}: no reason");
            if kind == "potions" {
                assert!(potions.contains(id.as_str()));
            }
        }
    }
}
fn owned_item(name: &str, g: &Value, reference: &Value) -> bool {
    owned_in(name, g, reference) || owned_in(name, &gaps_26_4(), &names_26_4())
}
fn owned_in(name: &str, g: &Value, reference: &Value) -> bool {
    let name = name.trim_start_matches("minecraft:");
    let alias = name;
    let id = alias.replace(' ', "_");
    g["items"].get(&id).is_some()
        || reference["items"].as_object().unwrap().iter().any(|(id, english)| {
            english.as_str().is_some_and(|s| s.to_lowercase() == alias) && g["items"].get(id).is_some()
        })
}
fn loot_names<'a>(v: &'a Value, names: &mut BTreeSet<&'a str>) {
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str).is_some_and(|t| t.trim_start_matches("minecraft:") == "item")
                && let Some(n) = o.get("name").and_then(Value::as_str)
            {
                names.insert(n);
            }
            for child in o.values() {
                loot_names(child, names);
            }
        }
        Value::Array(a) => {
            for child in a {
                loot_names(child, names);
            }
        }
        _ => {}
    }
}
#[test]
fn runtime_table_names_resolve_or_have_explicit_registry_gaps() {
    let g = gaps();
    let r: Value = serde_json::from_str(include_str!("fixtures/java/26.3/registry_names.json")).unwrap();
    // Trade tables name Java items and resolve them as the game does.
    let resolve = voxelcraft::entity::villager::trades::item;
    let trades: BTreeSet<_> = voxelcraft::entity::villager::trade_item_names().collect();
    let mut pending = 0;
    for name in &trades {
        if resolve(name).is_none() {
            pending += 1;
            assert!(owned_item(name, &g, &r), "unowned trade name {name}");
        }
    }
    println!("trades: {} names, {pending} unresolved (all owned)", trades.len());
    let wandering: BTreeSet<_> = voxelcraft::entity::wandering_trader::trade_item_names().collect();
    pending = 0;
    for name in &wandering {
        if resolve(name).is_none() {
            pending += 1;
            assert!(owned_item(name, &g, &r), "unowned wandering-trader name {name}");
        }
    }
    println!("wandering trader: {} names, {pending} unresolved (all owned)", wandering.len());
    let loot: Value = serde_json::from_str(include_str!("../src/world/loot_tables.json")).unwrap();
    let mut names = BTreeSet::new();
    loot_names(&loot["tables"], &mut names);
    pending = 0;
    for name in &names {
        if voxelcraft::world::loot::java_item(name.trim_start_matches("minecraft:")).is_none() {
            pending += 1;
            assert!(owned_item(name, &g, &r), "unowned loot name {name}");
        }
    }
    println!("structure loot: {} names, {pending} unresolved (all owned)", names.len());
}

#[test]
fn java_26_4_additions_are_owned_until_registered() {
    let old: Value = serde_json::from_str(include_str!("fixtures/java/26.3/registry_names.json")).unwrap();
    let new = names_26_4();
    let diff: Value = serde_json::from_str(include_str!("fixtures/java/26.4/version_diff.json")).unwrap();
    let g = gaps_26_4();
    for (kind, resolve) in
        [("blocks", java_registry::resolves_block as fn(&str, &str) -> bool), ("items", java_registry::resolves_item)]
    {
        let (old, new) = (old[kind].as_object().unwrap(), new[kind].as_object().unwrap());
        // 26.4 removes nothing, so 26.3's ledger still covers every older name.
        assert!(old.keys().all(|id| new.contains_key(id)), "26.4 removed a {kind} name");
        let added: Vec<_> = new.iter().filter(|(id, _)| !old.contains_key(*id)).collect();
        let entries = g[kind].as_object().unwrap();
        for (id, english) in &added {
            assert_eq!(
                !resolve(id, english.as_str().unwrap()),
                entries.contains_key(*id),
                "{kind}/{id}: a 26.4 name with no owner, or a stale v1.9 gap"
            );
        }
        for id in entries.keys() {
            assert!(added.iter().any(|(a, _)| *a == id), "invented 26.4 {kind} gap {id}");
        }
        println!("26.4 {kind}: {} added, {} still owned", added.len(), entries.len());
    }
    for id in diff["registries"]["potion"]["added"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()) {
        assert_eq!(Potion::from_id(id).is_none(), g["potions"].get(id).is_some(), "26.4 potion {id}");
    }
    for kind in ["blocks", "items", "potions"] {
        for (id, entry) in g[kind].as_object().unwrap() {
            assert_eq!(entry["release"], "v1.9", "{kind}/{id}: 26.4 names belong to v1.9");
            assert!(!entry["reason"].as_str().unwrap().trim().is_empty(), "{kind}/{id}: no reason");
        }
    }
}

#[test]
fn identity_aliases_do_not_conflate_short_and_tall_grass_or_skull_items_and_blocks() {
    use voxelcraft::world::block::Block;
    assert_eq!(java_registry::block("grass_block", ""), Some(Block::GRASS));
    assert_eq!(java_registry::block("short_grass", ""), Some(Block::TALL_GRASS));
    assert_ne!(java_registry::block("short_grass", ""), java_registry::block("tall_grass", ""));
    assert_eq!(java_registry::item("potion", ""), Some(Item::potion(Potion::WATER)));
    assert_eq!(java_registry::item("splash_potion", ""), Some(Item::splash_potion(Potion::WATER)));
    assert_eq!(voxelcraft::world::loot::java_item("cooked_beef"), Item::from_name("steak"));
    assert_eq!(voxelcraft::world::loot::java_item("quartz"), Some(Item::NETHER_QUARTZ));
    // v0.16 Track C: the skull places; its block and item keep item 641.
    assert!(java_registry::resolves_item("wither_skeleton_skull", ""));
    assert!(java_registry::resolves_block("wither_skeleton_skull", ""));
    assert_eq!(
        java_registry::item("wither_skeleton_skull", ""),
        java_registry::block("wither_skeleton_skull", "").map(Item::from_block)
    );
    assert_eq!(java_registry::item("wither_skeleton_skull", "").map(|i| i.0), Some(641));
    assert!(java_registry::resolves_block("wither_skeleton_wall_skull", ""));
}
