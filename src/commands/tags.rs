//! The block, entity type, item and biome (`worldgen/biome`, v1.7 Track 5)
//! tags of Java 26.3's data pack (`tools/extract_java_command_tags.py`;
//! block tags since v1.7 Track 2).
use std::sync::OnceLock;

use serde_json::Value;

use crate::datapack::active::{self, Active};
use crate::world::block::Block;

fn table() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("tags.json")).expect("command tags"))
}

/// The built-in tags of a kind (`block`, `entity_type`, `item` or
/// `worldgen/biome`).
pub fn builtin_names(kind: &str) -> impl Iterator<Item = &'static str> + use<> {
    names(None, kind)
}

/// A built-in tag's values as the data file lists them (`#` for a tag).
pub fn builtin_values(kind: &str, tag: &str) -> Vec<&'static str> {
    table()[kind][tag].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The tags of a kind (`entity_type` or `item`), data packs' included
/// (v1.6 Track 1); a pack's own namespace keeps its prefix.
pub fn names<'a>(packs: Option<&'a Active>, kind: &str) -> impl Iterator<Item = &'a str> + use<'a> {
    let section: Option<&'a Value> = packs.is_none().then(|| &table()[kind]);
    let builtin = section.and_then(Value::as_object).into_iter().flat_map(|m| m.keys()).map(String::as_str);
    let loaded = packs.map(|a| a.tag_names(kind)).into_iter().flatten();
    builtin.chain(loaded)
}

pub fn known(kind: &str, tag: &str) -> bool {
    match active::active() {
        Some(a) => a.tag(kind, tag).is_some(),
        None => table()[kind].get(tag).is_some(),
    }
}

/// Whether the tag, or one it names, holds an id; neither has a namespace.
pub fn tagged(kind: &str, tag: &str, id: &str) -> bool {
    if let Some(a) = active::active() {
        return a.tag(kind, tag).is_some_and(|l| l.iter().any(|v| v == id));
    }
    builtin_tagged(kind, tag, id)
}

/// v1.13 Track 8: whether a block tag exists: one the game's own rules know,
/// Java's others or a data pack's.
pub fn block_tag_known(tag: &str) -> bool {
    crate::world::java_feature::knows_tag(tag) || known("block", tag)
}

/// v1.13 Track 8: whether `b` is in a block tag as the data packs have it.
/// The game's own table answers for a tag they leave alone.
pub fn block_tagged(tag: &str, b: Block) -> bool {
    let listed = |a: &Active| {
        let id = super::blocks::state_java_id(b);
        a.tag("block", tag).is_some_and(|l| l.iter().any(|v| Some(v.as_str()) == id))
    };
    let changed = active::active().filter(|a| !a.tag_unchanged("block", tag));
    match changed {
        Some(a) => listed(&a),
        None if crate::world::java_feature::knows_tag(tag) => crate::world::java_feature::in_tag(tag, b),
        None => super::blocks::state_java_id(b).is_some_and(|id| tagged("block", tag, id)),
    }
}

fn builtin_tagged(kind: &str, tag: &str, id: &str) -> bool {
    table()[kind][tag].as_array().is_some_and(|values| {
        values.iter().filter_map(Value::as_str).any(|v| match v.strip_prefix('#') {
            Some(inner) => builtin_tagged(kind, inner, id),
            None => v == id,
        })
    })
}

#[test]
fn tags_name_tags_that_exist() {
    for kind in ["block", "entity_type", "item"] {
        for tag in names(None, kind) {
            for v in table()[kind][tag].as_array().unwrap() {
                let inner = v.as_str().unwrap().strip_prefix('#');
                assert!(inner.is_none_or(|t| known(kind, t)), "{tag}: {v}");
            }
        }
    }
    assert!(tagged("entity_type", "undead", "husk") && !tagged("entity_type", "undead", "cow"));
    assert!(tagged("item", "planks", "oak_planks") && !tagged("item", "planks", "stone"));
    assert!(tagged("block", "mineable/pickaxe", "stone") && !tagged("block", "mineable/pickaxe", "dirt"));
    assert!(tagged("block", "incorrect_for_wooden_tool", "iron_ore"));
}

/// v1.6 Track 3: the ids a tag holds, nested tags expanded, in file order
/// (v1.7 Track 2: the data packs' tag while packs are installed).
pub fn values(kind: &str, tag: &str) -> Vec<String> {
    if let Some(a) = active::active() {
        return a.tag(kind, tag).map(<[String]>::to_vec).unwrap_or_default();
    }
    builtin_tag_ids(kind, tag)
}

/// The ids a built-in tag holds, nested tags expanded.
pub(crate) fn builtin_tag_ids(kind: &str, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    for v in table()[kind][tag].as_array().into_iter().flatten().filter_map(Value::as_str) {
        match v.strip_prefix('#') {
            Some(inner) => out.extend(builtin_tag_ids(kind, inner)),
            None => out.push(v.to_string()),
        }
    }
    out
}
