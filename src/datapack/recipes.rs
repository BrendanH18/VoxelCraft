//! Recipes from data packs (`data/<ns>/recipe/*.json`): a pack file with a
//! built-in recipe's id replaces it, a new id adds one, and a file that
//! fails to parse leaves its id with no recipe, as Java's
//! `RecipeManager.prepare` does (it reads only the top pack's file).
//!
//! The crafting grid runs `crafting_shaped` and `crafting_shapeless`, the
//! furnace, smoker and blast furnace `smelting`, `smoking` and `blasting`,
//! and the stonecutter `stonecutting`. The other types parse and replace
//! a built-in id but don't run (listed in the v1.6 Track 1 record).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::crafting::Grid;
use crate::crafting::book::{self, Kind as BookKind, RecipeId};
use crate::inventory::Stack;
use crate::item::Item;

/// What a pack recipe does here.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Width, height and the trimmed pattern's cells.
    Shaped(usize, usize, Vec<Option<Vec<Item>>>),
    Shapeless(Vec<Vec<Item>>),
    Cooking(Cooking, Vec<Item>),
    Stonecutting(Vec<Item>),
    /// A type VoxelCraft reads but doesn't run from packs (smithing,
    /// transmute, dye, special recipes): it still replaces its id.
    Other(String),
}

/// The cooking recipe types (`RecipeType.SMELTING` …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cooking {
    Smelting,
    Blasting,
    Smoking,
    Campfire,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackRecipe {
    /// `ns:path`.
    pub id: String,
    pub shape: Shape,
    /// `None` when the result is a Java item VoxelCraft doesn't have.
    pub result: Option<Stack>,
}

/// The recipe layer the data packs put over the built-in recipes.
#[derive(Clone, Debug, Default)]
pub struct Overlay {
    /// Pack recipes in id order.
    pub recipes: Vec<PackRecipe>,
    /// Built-in recipe ids (without `minecraft:`) a pack replaced or broke.
    pub replaced: BTreeSet<String>,
}

/// Java's item ids VoxelCraft knows of (`registry_names.json`).
fn java_item_exists(id: &str) -> bool {
    crate::java_registry::registry_names()["items"].get(id).is_some()
}

/// One `Ingredient` (an item id, a `#tag` or a list of item ids): the
/// VoxelCraft items it accepts.
fn ingredient(v: &Value, tags: &BTreeMap<String, Vec<String>>) -> Result<Vec<Item>, String> {
    let mut ids: Vec<String> = Vec::new();
    match v {
        Value::String(s) if s.starts_with('#') => {
            let tag = super::bare(&s[1..]);
            let list = tags.get(tag).ok_or_else(|| format!("Missing tag {s}"))?;
            ids.extend(list.iter().cloned());
        }
        Value::String(s) => ids.push(s.clone()),
        Value::Array(list) if !list.is_empty() => {
            for e in list {
                ids.push(e.as_str().ok_or_else(|| format!("Not a string: {e}"))?.to_string());
            }
        }
        _ => return Err(format!("Not an ingredient: {v}")),
    }
    let mut out = Vec::new();
    for id in ids {
        let full = super::files::full_id(&id).ok_or_else(|| format!("Not a valid resource location: {id}"))?;
        let bare = super::bare(&full);
        if !full.starts_with("minecraft:") || !java_item_exists(bare) {
            return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {full}"));
        }
        if let Some(item) = book::java_item(bare)
            && !out.contains(&item)
        {
            out.push(item);
        }
    }
    Ok(out)
}

/// `ItemStackTemplate`: `{"id", "count"}` (components are read and not applied).
fn result(v: &Value) -> Result<Option<Stack>, String> {
    let id = v.get("id").and_then(Value::as_str).ok_or("No key id in MapLike")?;
    let full = super::files::full_id(id).ok_or_else(|| format!("Not a valid resource location: {id}"))?;
    let bare = super::bare(&full);
    if !full.starts_with("minecraft:") || !java_item_exists(bare) {
        return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {full}"));
    }
    let count = match v.get("count") {
        None => 1,
        Some(c) => c
            .as_i64()
            .filter(|n| (1..=99).contains(n))
            .ok_or_else(|| format!("Value must be within range [1;99]: {c}"))?,
    };
    Ok(book::java_item(bare).map(|item| Stack::new(item, count.min(i64::from(item.max_stack())) as u8)))
}

/// Parses one pack recipe file.
pub fn parse(id: &str, bytes: &[u8], tags: &BTreeMap<String, Vec<String>>) -> Result<PackRecipe, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or_else(|| format!("Not a JSON object: {v}"))?;
    let kind = o.get("type").and_then(Value::as_str).ok_or("No key type in MapLike")?;
    let kind = super::bare(kind);
    let field = |k: &str| o.get(k).ok_or_else(|| format!("No key {k} in MapLike"));
    let shape = match kind {
        "crafting_shaped" => {
            let rows: Vec<&str> = field("pattern")?
                .as_array()
                .ok_or("pattern is not a list")?
                .iter()
                .map(|r| r.as_str().ok_or("pattern row is not a string"))
                .collect::<Result<_, _>>()?;
            if rows.is_empty() || rows.len() > 3 {
                return Err("Invalid pattern: too many rows, 3 is maximum".into());
            }
            let width = rows[0].chars().count();
            if width == 0 || width > 3 {
                return Err("Invalid pattern: too many columns, 3 is maximum".into());
            }
            if rows.iter().any(|r| r.chars().count() != width) {
                return Err("Invalid pattern: each row must be the same width".into());
            }
            let key = field("key")?.as_object().ok_or("key is not an object")?;
            let mut symbols: BTreeMap<char, Vec<Item>> = BTreeMap::new();
            for (k, ing) in key {
                let mut chars = k.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else {
                    return Err(format!("Invalid key entry: '{k}' is an invalid symbol (must be 1 character only)."));
                };
                if c == ' ' {
                    return Err("Invalid key entry: ' ' is a reserved symbol.".into());
                }
                symbols.insert(c, ingredient(ing, tags)?);
            }
            let used: BTreeSet<char> = rows.iter().flat_map(|r| r.chars()).filter(|c| *c != ' ').collect();
            if let Some(c) = used.iter().find(|c| !symbols.contains_key(c)) {
                return Err(format!("Pattern references symbol '{c}' but it's not defined in the key"));
            }
            if let Some(c) = symbols.keys().find(|c| !used.contains(c)) {
                return Err(format!("Key defines symbols that aren't used in pattern: [{c}]"));
            }
            // `ShapedRecipePattern.shrink`.
            let cell = |x: usize, y: usize| rows[y].chars().nth(x).filter(|c| *c != ' ');
            let cols: Vec<usize> = (0..width).filter(|&x| (0..rows.len()).any(|y| cell(x, y).is_some())).collect();
            let lines: Vec<usize> = (0..rows.len()).filter(|&y| (0..width).any(|x| cell(x, y).is_some())).collect();
            let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) = (cols.first(), cols.last(), lines.first(), lines.last())
            else {
                return Err("Invalid pattern: empty pattern not allowed".into());
            };
            let cells = (y0..=y1)
                .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
                .map(|(x, y)| cell(x, y).map(|c| symbols[&c].clone()))
                .collect();
            Shape::Shaped(x1 - x0 + 1, y1 - y0 + 1, cells)
        }
        "crafting_shapeless" => {
            let list = field("ingredients")?.as_array().ok_or("ingredients is not a list")?;
            if list.is_empty() || list.len() > 9 {
                return Err(format!("List must have between 1 and 9 elements: {}", list.len()));
            }
            Shape::Shapeless(list.iter().map(|i| ingredient(i, tags)).collect::<Result<_, _>>()?)
        }
        "smelting" | "blasting" | "smoking" | "campfire_cooking" => {
            let cooking = match kind {
                "smelting" => Cooking::Smelting,
                "blasting" => Cooking::Blasting,
                "smoking" => Cooking::Smoking,
                _ => Cooking::Campfire,
            };
            Shape::Cooking(cooking, ingredient(field("ingredient")?, tags)?)
        }
        "stonecutting" => Shape::Stonecutting(ingredient(field("ingredient")?, tags)?),
        "smithing_transform"
        | "smithing_trim"
        | "crafting_transmute"
        | "crafting_dye"
        | "crafting_imbue"
        | "crafting_decorated_pot" => Shape::Other(kind.to_string()),
        k if k.starts_with("crafting_special_") => Shape::Other(kind.to_string()),
        k => {
            return Err(format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:recipe_serializer]: minecraft:{k}"
            ));
        }
    };
    let result = match &shape {
        Shape::Other(_) => None,
        _ => result(field("result")?)?,
    };
    Ok(PackRecipe { id: id.to_string(), shape, result })
}

impl Overlay {
    /// The packs' recipe files (top pack per id, `above` the vanilla pack
    /// or not) over the built-in recipes.
    pub fn build(files: &[(String, Vec<u8>, bool)], tags: &BTreeMap<String, Vec<String>>) -> Self {
        let mut out = Self::default();
        for (id, bytes, above) in files {
            let bare = super::bare(id);
            let builtin =
                id.starts_with("minecraft:") && (RecipeId::from_name(bare).is_some() || book::is_special(bare));
            // A built-in recipe wins over a pack below the vanilla pack.
            if builtin && !above {
                continue;
            }
            if builtin {
                out.replaced.insert(bare.to_string());
            }
            match parse(id, bytes, tags) {
                Ok(recipe) => out.recipes.push(recipe),
                Err(e) => log::error!("Couldn't parse data file '{id}' from 'data/{}': {e}", recipe_path(id)),
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty() && self.replaced.is_empty()
    }

    /// What a pack recipe makes from the grid (`RecipeManager.getRecipeFor`
    /// over the pack recipes, in id order).
    pub fn craft(&self, grid: &Grid) -> Option<Stack> {
        self.recipes.iter().find(|r| r.matches_grid(grid)).and_then(|r| r.result)
    }

    /// Whether the grid matches a built-in crafting recipe a pack replaced,
    /// whose own result must not be made.
    pub fn hides_builtin(&self, grid: &Grid) -> bool {
        self.replaced.iter().any(|id| {
            RecipeId::from_name(id)
                .and_then(RecipeId::builtin)
                .is_some_and(|r| r.kind.is_crafting() && r.matches_grid(grid))
        })
    }

    /// A cooking recipe of `kind` for `input`: `Some(Some(out))` a pack's,
    /// `Some(None)` a built-in one a pack replaced (nothing cooks), `None`
    /// the built-in recipes decide.
    pub fn cook(&self, kind: Cooking, input: Item) -> Option<Option<Item>> {
        if let Some(r) = self
            .recipes
            .iter()
            .find(|r| matches!(&r.shape, Shape::Cooking(k, ing) if *k == kind && ing.contains(&input)))
        {
            return Some(r.result.map(|s| s.item));
        }
        let book_kind = match kind {
            Cooking::Smelting => BookKind::Smelting,
            Cooking::Blasting => BookKind::Blasting,
            Cooking::Smoking => BookKind::Smoking,
            Cooking::Campfire => BookKind::Campfire,
        };
        let replaced = self.replaced.iter().any(|id| {
            RecipeId::from_name(id)
                .and_then(RecipeId::builtin)
                .is_some_and(|r| r.kind == book_kind && r.ingredients.first().is_some_and(|i| i.contains(&input)))
        });
        replaced.then_some(None)
    }

    /// The stonecutter's recipes for `input` with the packs' changes:
    /// `builtin` (in recipe id order) without the replaced ids, and the
    /// packs' `stonecutting` recipes, sorted by id.
    pub fn stonecutting(&self, input: Item, builtin: &[(Item, u8)]) -> Vec<(Item, u8)> {
        let from = crate::crafting::stonecutting::java_id(input);
        let mut list: Vec<(String, Item, u8)> = builtin
            .iter()
            .map(|&(out, n)| {
                (format!("minecraft:{}_from_{from}_stonecutting", crate::crafting::stonecutting::java_id(out)), out, n)
            })
            .filter(|(id, _, _)| !self.replaced.contains(super::bare(id)))
            .collect();
        for r in &self.recipes {
            if let (Shape::Stonecutting(ing), Some(result)) = (&r.shape, r.result)
                && ing.contains(&input)
            {
                list.retain(|(id, _, _)| *id != r.id);
                list.push((r.id.clone(), result.item, result.count));
            }
        }
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list.into_iter().map(|(_, out, n)| (out, n)).collect()
    }

    /// Whether any pack touches stonecutting.
    pub fn changes_stonecutting(&self) -> bool {
        self.recipes.iter().any(|r| matches!(r.shape, Shape::Stonecutting(_)))
            || self.replaced.iter().any(|id| id.ends_with("_stonecutting"))
    }
}

fn recipe_path(id: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("{ns}/recipe/{path}.json")
}

impl PackRecipe {
    /// `Recipe.matches` for a crafting grid.
    pub fn matches_grid(&self, grid: &Grid) -> bool {
        let n = grid.size;
        let cells = &grid.cells[..n * n];
        match &self.shape {
            Shape::Shaped(w, h, pattern) => {
                let filled = |x: usize, y: usize| cells[y * n + x].is_some();
                let cols: Vec<usize> = (0..n).filter(|&x| (0..n).any(|y| filled(x, y))).collect();
                let rows: Vec<usize> = (0..n).filter(|&y| (0..n).any(|x| filled(x, y))).collect();
                let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
                    (cols.first(), cols.last(), rows.first(), rows.last())
                else {
                    return false;
                };
                if x1 - x0 + 1 != *w || y1 - y0 + 1 != *h {
                    return false;
                }
                let fits = |mirror: bool| {
                    (0..*h).all(|y| {
                        (0..*w).all(|x| {
                            let px = if mirror { w - 1 - x } else { x };
                            match (&pattern[y * w + px], cells[(y0 + y) * n + x0 + x]) {
                                (None, None) => true,
                                (Some(options), Some(s)) => options.contains(&s.item),
                                _ => false,
                            }
                        })
                    })
                };
                fits(false) || fits(true)
            }
            Shape::Shapeless(needed) => {
                let have: Vec<Item> = cells.iter().flatten().map(|s| s.item).collect();
                have.len() == needed.len() && every_ingredient_matched(needed, &have)
            }
            _ => false,
        }
    }
}

/// Whether each ingredient takes a different item of `have`, in any order
/// (Java's `StackedItemContents` finds any assignment, so an ingredient
/// whose options overlap another's doesn't take the item the other needs):
/// Kuhn's augmenting paths over at most nine ingredients.
fn every_ingredient_matched(needed: &[Vec<Item>], have: &[Item]) -> bool {
    fn augment(i: usize, needed: &[Vec<Item>], have: &[Item], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
        for j in 0..have.len() {
            if !seen[j] && needed[i].contains(&have[j]) {
                seen[j] = true;
                if owner[j].is_none_or(|k| augment(k, needed, have, owner, seen)) {
                    owner[j] = Some(i);
                    return true;
                }
            }
        }
        false
    }
    let mut owner = vec![None; have.len()];
    (0..needed.len()).all(|i| augment(i, needed, have, &mut owner, &mut vec![false; have.len()]))
}
