//! v1.8 Track 1: Java 26.3's own loot tables and predicates as data, for
//! the places a pack reaches them by id: a pack table's `loot_table` entry
//! (`NestedLootTable`), a `"condition": "minecraft:tool/can_shear"`
//! reference and `/loot … loot <id>`.
//!
//! The game still rolls its own drops in code, which reproduces these
//! tables roll for roll ([`crate::datapack::game_loot`]); this is what a
//! pack sees when it names one. The block, entity, gameplay, shearing,
//! harvest, carve, till, charged creeper and brush tables are in
//! `builtin_loot.json` (`tools/extract_java_loot_tables.py`, plus the 22
//! Java 26.4 tables of v1.9 Track 1's blocks, written from
//! `tests/fixtures/java/26.4/ice_calcite_blocks.json` with their
//! `minecraft:` names restored); the chest,
//! archaeology, pot, spawner, dispenser and equipment tables are the ones
//! `world::loot` already holds.

use std::collections::BTreeMap;
use std::sync::{LazyLock, OnceLock};

use serde_json::Value;

use super::{Condition, table::Table};

static DATA: &str = include_str!("builtin_loot.json");

/// Each section's entries: the id without `minecraft:`, and its JSON text.
/// The file has one entry a line, so nothing is parsed until it is asked
/// for.
fn index() -> &'static [BTreeMap<&'static str, &'static str>; 2] {
    static INDEX: OnceLock<[BTreeMap<&'static str, &'static str>; 2]> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut out = [BTreeMap::new(), BTreeMap::new()];
        let mut section = None;
        for line in DATA.lines() {
            match line {
                " \"predicates\": {" => section = Some(0),
                " \"tables\": {" => section = Some(1),
                " }" | " }," => section = None,
                _ => {
                    if let Some(s) = section
                        && let Some((key, json)) = line.trim_end_matches(',').split_once("\": ")
                        && let Some(key) = key.strip_prefix("  \"")
                    {
                        out[s].insert(key, json);
                    }
                }
            }
        }
        out
    })
}

fn path(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// A built-in table's JSON, by namespaced id.
fn table_json(id: &str) -> Option<Value> {
    if let Some(key) = crate::world::loot::builtin_table_key(id) {
        return crate::world::loot::builtin_json(&key).cloned();
    }
    serde_json::from_str(index()[1].get(path(id))?).ok()
}

/// Find a built-in table that still needs a missing enchantment tag. Only
/// failed bindings need to search the tables the game normally rolls in code.
pub(crate) fn enchantment_tag_user(name: &str, replaced: impl Fn(&str) -> bool) -> Option<String> {
    fn references(v: &Value, tag: &str) -> bool {
        match v {
            Value::Object(o) => o.iter().any(|(key, value)| {
                (matches!(key.as_str(), "options" | "enchantments") && value == tag) || references(value, tag)
            }),
            Value::Array(a) => a.iter().any(|value| references(value, tag)),
            _ => false,
        }
    }

    let tag = format!("#{name}");
    // Skip unrelated rows of the embedded file without parsing them.
    let rows = index()[1].iter().filter(|(_, json)| json.contains(&tag)).map(|(id, _)| format!("minecraft:{id}"));
    rows.chain(crate::world::loot::builtin_ids())
        .find(|id| !replaced(id) && table_json(id).is_some_and(|v| references(&v, &tag)))
}

// Cache only known built-ins. A pack (or command) can ask about any
// number of distinct missing ids over the lifetime of the process.
static TABLES: LazyLock<BTreeMap<String, OnceLock<Option<Table>>>> = LazyLock::new(|| {
    table_ids().chain(crate::world::loot::builtin_ids()).map(|id| (path(&id).to_owned(), OnceLock::new())).collect()
});

/// Java's built-in loot table of this namespaced id, parsed once.
pub fn table(id: &str) -> Option<&'static Table> {
    TABLES.get(path(id))?.get_or_init(|| table_json(id).and_then(|v| Table::parse(&v).ok())).as_ref()
}

/// The table a reference to `id` gets when no pack has one: the built-in
/// table, unless a pack's broken file emptied it.
pub fn referenced(id: &str) -> Option<&'static Table> {
    match crate::datapack::game_loot::lookup(id) {
        Some(_) => None,
        None => table(id),
    }
}

/// Java's built-in predicate of this namespaced id
/// (`LootPredicates.bootstrap`): `tool/can_silk_touch`, `tool/can_shear`
/// and `block/fast_cooking`.
pub fn predicate(id: &str) -> Option<&'static Condition> {
    static CACHE: OnceLock<BTreeMap<String, Condition>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            index()[0]
                .iter()
                .filter_map(|(key, json)| {
                    let v: Value = serde_json::from_str(json).ok()?;
                    Some((format!("minecraft:{key}"), Condition::parse(&v).ok()?))
                })
                .collect()
        })
        .get(id)
}

/// Every built-in table id of the data file, namespaced.
pub fn table_ids() -> impl Iterator<Item = String> {
    index()[1].keys().map(|k| format!("minecraft:{k}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_ids_never_get_cache_slots_and_aliases_share_their_table() {
        let size = TABLES.len();
        for n in 0..1024 {
            assert!(table(&format!("demo:missing_{n}")).is_none());
        }
        let chest = table("minecraft:chests/simple_dungeon").unwrap();
        assert!(std::ptr::eq(chest, table("chests/simple_dungeon").unwrap()));
        assert_eq!(TABLES.len(), size);
    }

    #[test]
    fn every_built_in_table_and_predicate_loads() {
        let ids: Vec<String> = table_ids().collect();
        // 26.3's 1370 and the 22 block tables of v1.9 Track 1.
        assert_eq!(ids.len(), 1392);
        for id in &ids {
            let v: Value = serde_json::from_str(index()[1][path(id)]).unwrap();
            if let Err(e) = Table::parse(&v) {
                panic!("{id}: {e}");
            }
        }
        for id in ["minecraft:tool/can_silk_touch", "minecraft:tool/can_shear", "minecraft:block/fast_cooking"] {
            assert!(predicate(id).is_some(), "{id}");
        }
        // The chest tables come from the corpus `world::loot` rolls.
        assert!(table("minecraft:chests/simple_dungeon").is_some());
        assert!(table("minecraft:chests/spawn_bonus_chest").is_some());
        assert!(table("minecraft:spawners/trial_chamber/key").is_some());
        assert!(table("minecraft:blocks/no_such_block").is_none());
    }
}
