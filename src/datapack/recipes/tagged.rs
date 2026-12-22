//! v1.13 Track 8: the game's own recipes under the packs' item tags.
//!
//! The built-in recipe table holds each ingredient as a fixed list, so a
//! pack (or a mod) that adds to `minecraft:planks` would change nothing the
//! game itself makes. Java's recipes name the tag. This gives, for the item
//! tags the packs resolve otherwise than the game does, the built-in recipes
//! that name one of them, as if the top pack had them under the same ids:
//! the recipe layer then reads them with the changed tags, and the grid, the
//! furnaces, the smithing table, the recipe book and LAN guests see one
//! recipe as before. With no changed tag nothing is read or added.
//!
//! The recipes with their own code (`crafting_special_*` and the decorated
//! pot) keep the game's lists.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use serde_json::Value;

use crate::crafting::book::RecipeId;
use crate::item::Item;

/// A recipe file as [`crate::datapack::DataPacks::layered`] gives it: its id,
/// its text and whether it is above the vanilla pack.
pub type File = (String, Vec<u8>, bool);

/// A built-in learnable recipe that names an item tag, or is learned by one.
struct Tagged {
    id: String,
    /// The tags its ingredients name.
    tags: Vec<String>,
    /// The tags its unlock criteria name.
    unlock: Vec<String>,
    /// The recipe as a pack's file; empty without `tags`.
    file: Vec<u8>,
}

/// `[id, [ingredient tags], [unlock tags], recipe or null]`, by id
/// (`build.rs` writes it from the Java 26.4 recipes).
fn table() -> &'static [Tagged] {
    static TABLE: OnceLock<Vec<Tagged>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let rows: Vec<Value> = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/tagged_recipes.min.json")))
            .unwrap_or_default();
        let names = |v: &Value| -> Vec<String> {
            v.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect()
        };
        rows.iter()
            .filter_map(|row| {
                Some(Tagged {
                    id: row[0].as_str()?.to_string(),
                    tags: names(&row[1]),
                    unlock: names(&row[2]),
                    file: if row[3].is_null() { Vec::new() } else { row[3].to_string().into_bytes() },
                })
            })
            .collect()
    })
}

/// Whether `tags` (item tags resolved, bare ids) resolves `tag` otherwise
/// than the game does. A map without the tag, as a guest of a host without
/// packs has, changes nothing.
fn changed(tags: &BTreeMap<String, Vec<String>>, tag: &str) -> bool {
    tags.get(tag).is_some_and(|ids| {
        let own = crate::datapack::active::builtin_tag("item", tag).unwrap_or(&[]);
        ids.len() != own.len() || ids.iter().any(|id| !own.contains(id))
    })
}

/// `files` with the built-in recipes whose tags changed, in id order. A
/// pack's own file of an id stays; one under the vanilla pack doesn't count.
pub fn with_changed_tags(files: Vec<File>, tags: &BTreeMap<String, Vec<String>>) -> Vec<File> {
    if tags.is_empty() {
        return files;
    }
    let mut out: BTreeMap<String, (Vec<u8>, bool)> =
        files.into_iter().map(|(id, bytes, above)| (id, (bytes, above))).collect();
    for row in table() {
        let ours = row.tags.iter().any(|t| changed(tags, t)) && row.tags.iter().all(|t| tags.contains_key(t));
        // One VoxelCraft can't make stays as it is.
        if !ours || RecipeId::from_builtin_name(&row.id).and_then(RecipeId::builtin).is_none() {
            continue;
        }
        let id = format!("minecraft:{}", row.id);
        if !out.get(&id).is_some_and(|(_, above)| *above) {
            out.insert(id, (row.file.clone(), true));
        }
    }
    out.into_iter().map(|(id, (bytes, above))| (id, bytes, above)).collect()
}

/// The built-in recipes that holding an item teaches because a pack put the
/// item in a tag their unlock criterion names (`has_planks`).
pub fn unlocks(tags: &BTreeMap<String, Vec<String>>) -> HashMap<Item, Vec<RecipeId>> {
    let mut out: HashMap<Item, Vec<RecipeId>> = HashMap::new();
    if tags.is_empty() {
        return out;
    }
    let mut added: BTreeMap<&str, Vec<Item>> = BTreeMap::new();
    for row in table() {
        for tag in &row.unlock {
            let items = added.entry(tag).or_insert_with(|| {
                if !changed(tags, tag) {
                    return Vec::new();
                }
                let own = crate::datapack::active::builtin_tag("item", tag).unwrap_or(&[]);
                let new = tags[tag].iter().filter(|id| !own.contains(id));
                new.filter_map(|id| super::java_item(id).ok().flatten()).collect()
            });
            if items.is_empty() {
                continue;
            }
            let Some(id) = RecipeId::from_builtin_name(&row.id) else { continue };
            for item in items {
                let ids = out.entry(*item).or_default();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crafting::Grid;
    use crate::datapack::active;
    use crate::datapack::recipes::{Overlay, parse};
    use crate::inventory::Stack;

    /// Every recipe of the table reads as a pack's file, and with the game's
    /// own tags the book shows it exactly as the built-in one.
    #[test]
    fn the_table_is_the_built_in_recipes() {
        let tags = active::vanilla_tags()["item"].clone();
        let mut checked = 0;
        for row in table() {
            assert!(!row.tags.is_empty() || !row.unlock.is_empty(), "{}", row.id);
            assert_eq!(row.tags.is_empty(), row.file.is_empty(), "{}", row.id);
            for t in row.tags.iter().chain(&row.unlock) {
                assert!(active::builtin_tag("item", t).is_some(), "{}: #{t}", row.id);
            }
            if row.tags.is_empty() {
                continue;
            }
            let id = RecipeId::from_builtin_name(&row.id).unwrap_or_else(|| panic!("{}", row.id));
            let recipe =
                parse(&format!("minecraft:{}", row.id), &row.file, &tags).unwrap_or_else(|e| panic!("{}: {e}", row.id));
            assert_eq!(recipe.notify, id.raw().notify, "{}", row.id);
            assert_eq!(recipe.category, Some(id.raw().category), "{}", row.id);
            assert_eq!(recipe.group, id.raw().group.unwrap_or_default(), "{}", row.id);
            if let (Some(own), Some(ours)) = (id.builtin(), recipe.book_recipe(id)) {
                assert_eq!((own.kind, own.result), (ours.kind, ours.result), "{}", row.id);
                assert_eq!(own.ingredients.len(), ours.ingredients.len(), "{}", row.id);
                for (a, b) in own.ingredients.iter().zip(&ours.ingredients) {
                    let (mut a, mut b) = (a.to_vec(), b.to_vec());
                    a.sort_by_key(|i| i.0);
                    b.sort_by_key(|i| i.0);
                    assert_eq!(a, b, "{}", row.id);
                }
                checked += 1;
            }
        }
        assert!(checked > 150, "{checked}");
    }

    #[test]
    fn only_a_changed_tag_adds_recipes() {
        let tags = active::vanilla_tags()["item"].clone();
        let none: Vec<File> = Vec::new();
        assert!(with_changed_tags(none.clone(), &tags).is_empty());
        assert!(unlocks(&tags).is_empty());
        assert!(with_changed_tags(none.clone(), &BTreeMap::new()).is_empty());

        // Stone among the planks: sticks, a barrel, and no recipe of a tag that stayed.
        let mut more = tags.clone();
        more.get_mut("planks").unwrap().push("stone".into());
        let files = with_changed_tags(none, &more);
        let ids: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert!(ids.contains(&"minecraft:stick") && ids.contains(&"minecraft:barrel"), "{ids:?}");
        assert!(!ids.contains(&"minecraft:oak_planks") && !ids.contains(&"minecraft:charcoal"), "{ids:?}");
        assert!(ids.is_sorted());
        let overlay = Overlay::build(&files, &more);
        let item = |id| crate::crafting::book::java_item(id).unwrap();
        let (stone, oak) = (item("stone"), item("oak_planks"));
        let grid = |item| {
            let mut grid = Grid::new(2);
            (grid.cells[0], grid.cells[2]) = (Some(Stack::new(item, 1)), Some(Stack::new(item, 1)));
            grid
        };
        assert_eq!(overlay.craft(&grid(stone)), Some(Some(Stack::new(Item::STICK, 4))));
        assert_eq!(overlay.craft(&grid(oak)), Some(Some(Stack::new(Item::STICK, 4))));
        let stick = RecipeId::from_builtin_name("stick").unwrap();
        assert!(unlocks(&more)[&stone].contains(&stick));

        // A pack's own recipe of the id stays, one under the vanilla pack doesn't.
        let own = |above| vec![("minecraft:stick".to_string(), b"{}".to_vec(), above)];
        let find = |files: Vec<File>| files.into_iter().find(|f| f.0 == "minecraft:stick").unwrap();
        assert_eq!(find(with_changed_tags(own(true), &more)).1, b"{}");
        assert_ne!(find(with_changed_tags(own(false), &more)).1, b"{}");
        assert!(find(with_changed_tags(own(false), &more)).2);
    }
}
