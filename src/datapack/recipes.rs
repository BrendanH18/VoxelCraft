//! Recipes from data packs (`data/<ns>/recipe/*.json`): a pack file with a
//! built-in recipe's id replaces it, a new id adds one, and a file that
//! fails to parse blocks a live reload. Only the winning file is read.
//!
//! The crafting grid runs `crafting_shaped`, `crafting_shapeless`,
//! `crafting_transmute`, `crafting_dye` and `crafting_imbue`; the furnace,
//! smoker and blast furnace `smelting`, `smoking` and `blasting`; campfires
//! `campfire_cooking`; the stonecutter `stonecutting`; and the smithing
//! table `smithing_transform` and `smithing_trim` (v1.6 Track 1, v1.7
//! Track 1). The stand uses [`brewing`]. Special crafting recipes read
//! and replace their built-in id but don't run.
//!
//! v1.7 Track 1: each learnable pack recipe is also a recipe book entry
//! ([`BookEntry`]): its `show_notification`, `category` and `group`, and
//! a [`RecipeId`] the book, `/recipe` and the unlock rules use.

pub mod brewing;
pub mod tagged;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Map, Value};

use crate::crafting::Grid;
use crate::crafting::book::{self, BookRecipe, Category, Kind as BookKind, RecipeId};
use crate::inventory::Stack;
use crate::inventory::components::TrimPattern;
use crate::item::Item;

/// What a pack recipe does here.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Width, height and the trimmed pattern's cells.
    Shaped(usize, usize, Vec<Option<Vec<Item>>>),
    Shapeless(Vec<Vec<Item>>),
    Cooking(Cooking, Vec<Item>),
    Brewing(Box<brewing::Recipe>),
    Stonecutting(Vec<Item>),
    /// `TransmuteRecipe`: one input and `min..=max` materials.
    Transmute {
        input: Vec<Item>,
        material: Vec<Item>,
        min: u8,
        max: u8,
        add_material_count: bool,
    },
    /// `DyeRecipe`: one target and one or more dyes.
    Dye {
        target: Vec<Item>,
        dye: Vec<Item>,
    },
    /// `ImbueRecipe`: the source in the middle of a full 3 x 3 grid of the material.
    Imbue {
        source: Vec<Item>,
        material: Vec<Item>,
    },
    /// `SmithingTransformRecipe`: the template and addition may be absent.
    SmithingTransform {
        template: Option<Vec<Item>>,
        base: Vec<Item>,
        addition: Option<Vec<Item>>,
    },
    /// `SmithingTrimRecipe`.
    SmithingTrim {
        template: Vec<Item>,
        base: Vec<Item>,
        addition: Vec<Item>,
        pattern: TrimPattern,
    },
    /// A type VoxelCraft reads but doesn't run from packs (special
    /// recipes): it still replaces its id.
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

/// A cooking recipe's `cookingtime` (ticks) and `experience`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CookInfo {
    pub time: u32,
    pub xp: f32,
}

/// What a cooking recipe makes of one input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cooked {
    /// `None` when the result is a Java item VoxelCraft doesn't have.
    pub result: Option<Stack>,
    pub time: u32,
    pub xp: f32,
    /// v1.8 Track 6: the recipe's place in [`Overlay::recipes`], which
    /// names it for the furnace's tally ([`Overlay::recipe_id`]).
    pub index: usize,
}

/// Materializing a component can create a permanent inventory handle.
/// Keep an unused template as pack data until a stack is actually needed.
#[derive(Clone, Debug)]
struct ResultPatch {
    components: Map<String, Value>,
    applied: OnceLock<Stack>,
}

impl PartialEq for ResultPatch {
    fn eq(&self, other: &Self) -> bool {
        self.components == other.components
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PackRecipe {
    /// `ns:path`.
    pub id: String,
    pub shape: Shape,
    base: Option<Stack>,
    patch: Option<Box<ResultPatch>>,
    /// A transmute's or smithing transform's result components, applied
    /// over the input's own (`TransmuteRecipe.createWithOriginalComponents`).
    pub components: Option<Map<String, Value>>,
    /// A transmute result without an `id`: the input's item.
    pub keep_input: bool,
    /// The result's `count`.
    pub count: u8,
    /// `show_notification` (default true).
    pub notify: bool,
    /// `group` (default empty).
    pub group: String,
    /// `Recipe.recipeBookCategory`.
    pub category: Option<Category>,
    pub cooking: Option<CookInfo>,
}

/// v1.7 Track 1: one learnable pack recipe as the recipe book holds it.
#[derive(Debug)]
pub struct BookEntry {
    pub id: RecipeId,
    /// Java's id, without `minecraft:` for that namespace.
    pub name: String,
    /// Index into [`Overlay::recipes`].
    pub recipe: usize,
    pub notify: bool,
    /// What the book shows; `None` for a recipe no book lists (campfire,
    /// stonecutting, smithing) or one with an item VoxelCraft lacks.
    book: OnceLock<Option<Arc<BookRecipe>>>,
    /// The toast's workstation and result.
    toast: OnceLock<Option<(Item, Stack)>>,
}

type Menus = HashMap<Item, Arc<[(Item, u8)]>>;

/// The recipe layer the data packs put over the built-in recipes.
#[derive(Debug, Default)]
pub struct Overlay {
    pub(crate) brewing: Option<Box<brewing::Index>>,
    /// Pack recipes in id order.
    pub recipes: Vec<PackRecipe>,
    /// Built-in recipe ids (without `minecraft:`) a pack replaced or broke.
    pub replaced: BTreeSet<String>,
    /// v1.7 Track 1: the learnable pack recipes in id order.
    pub entries: Vec<Arc<BookEntry>>,
    /// Menus belong to this layer, so a slow lookup cannot refill the next one.
    pub(crate) menus: Option<Mutex<Menus>>,
    /// Built-in [`RecipeId`] a pack recipe replaced → its entry.
    by_builtin: HashMap<u16, usize>,
    /// Entries of new ids, in [`RecipeId`] order after the built-in ones.
    extra: Vec<usize>,
    /// Entry by name (without `minecraft:`).
    by_name: BTreeMap<String, usize>,
    /// v1.7 Track 1: built-in recipe advancements (`misc/stick`, under
    /// `minecraft:recipes/`) a pack replaced or removed, whose built-in
    /// unlock criteria no longer apply.
    pub replaced_advancements: BTreeSet<String>,
    /// v1.13 Track 8: built-in recipes an item teaches because a pack put
    /// it in a tag their unlock criterion names ([`tagged::unlocks`]).
    pub unlocks: HashMap<Item, Vec<RecipeId>>,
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
        let Some(item) = java_item(&id)? else { continue };
        // Java's one `potion` (and `splash_potion`) item is one item per
        // potion here, so the ingredient takes them all.
        let family: Vec<Item> = match super::bare(&id) {
            "potion" => {
                (0..crate::potion::Potion::COUNT).map(|i| Item::potion(crate::potion::Potion(i as u8))).collect()
            }
            "splash_potion" => {
                (0..crate::potion::Potion::COUNT).map(|i| Item::splash_potion(crate::potion::Potion(i as u8))).collect()
            }
            _ => vec![item],
        };
        for item in family {
            if !out.contains(&item) {
                out.push(item);
            }
        }
    }
    Ok(out)
}

/// A Java item id: `Err` when it names no Java item, `Ok(None)` when it is
/// one VoxelCraft doesn't have.
fn java_item(id: &str) -> Result<Option<Item>, String> {
    let full = super::files::full_id(id).ok_or_else(|| format!("Not a valid resource location: {id}"))?;
    let bare = super::bare(&full);
    // v1.13 Track 8: a mod's item.
    if let Some(item) = crate::mods::content::find_item(&full) {
        return Ok(Some(item));
    }
    if !full.starts_with("minecraft:") || !java_item_exists(bare) {
        return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {full}"));
    }
    Ok(book::java_item(bare))
}

fn components(v: &Value) -> Result<Option<Map<String, Value>>, String> {
    match v.get("components") {
        None => Ok(None),
        Some(Value::Object(m)) => Ok(Some(m.clone())),
        Some(c) => Err(format!("Not a JSON object: {c}")),
    }
}

fn count(v: &Value) -> Result<u8, String> {
    match v.get("count") {
        None => Ok(1),
        Some(c) => c
            .as_i64()
            .filter(|n| (1..=99).contains(n))
            .map(|n| n as u8)
            .ok_or_else(|| format!("Value must be within range [1;99]: {c}")),
    }
}

/// `ItemStackTemplate.validate`: a stack over its item's limit is no stack.
fn validate(stack: Stack, id: &str) -> Option<Stack> {
    if stack.count > stack.item.max_stack() {
        log::warn!(
            "Can't create item stack with properties {id}, error: Item stack with stack size of {} was larger than maximum: {}",
            stack.count,
            stack.item.max_stack()
        );
        return None;
    }
    Some(stack)
}

/// The template's components set over `stack` (`DataComponentPatch` applied).
pub fn with_components(stack: Stack, components: Option<&Map<String, Value>>) -> Stack {
    match components {
        Some(c) if !c.is_empty() => {
            let plain = Stack { count: stack.count.min(stack.max()), ..stack };
            crate::loot_data::function::set_components(&stack, c).unwrap_or(plain)
        }
        _ => stack,
    }
}

/// `ItemStackTemplate.CODEC`: an item id, or `{"id", "count", "components"}`.
fn result(v: &Value) -> Result<(Option<Stack>, Option<Box<ResultPatch>>), String> {
    let (id, n, c) = match v {
        Value::String(s) => (s.as_str(), 1, None),
        _ => (v.get("id").and_then(Value::as_str).ok_or("No key id in MapLike")?, count(v)?, components(v)?),
    };
    // v1.14 Track 6: a result may set how many of it make a stack.
    let sized = c.as_ref().is_some_and(|c| c.keys().any(|k| crate::loot_data::short_id(k) == "max_stack_size"));
    let base = java_item(id)?
        .and_then(|item| if sized { Some(Stack::new(item, n)) } else { validate(Stack::new(item, n), id) });
    let patch =
        c.filter(|c| !c.is_empty()).map(|components| Box::new(ResultPatch { components, applied: OnceLock::new() }));
    Ok((base, patch))
}

/// `CraftingBookCategory` / `CookingBookCategory` by name, defaulting to `misc`.
fn book_category<'a>(o: &'a Map<String, Value>, allowed: &[&'a str]) -> Result<&'a str, String> {
    match o.get("category") {
        None => Ok("misc"),
        Some(Value::String(c)) if allowed.contains(&c.as_str()) => Ok(c),
        Some(c) => Err(format!("Unknown element name:{}", c.as_str().unwrap_or_default())),
    }
}

/// Parses one pack recipe file.
pub fn parse(id: &str, bytes: &[u8], tags: &BTreeMap<String, Vec<String>>) -> Result<PackRecipe, String> {
    parse_in(id, bytes, tags, &BTreeMap::new(), None)
}

/// A custom pattern can be valid even though the saved trim component
/// currently supports only built-in patterns. Check the reference and
/// the rest of the recipe before classifying it as unsupported.
pub(super) fn valid_pattern(v: &Value) -> bool {
    v.get("asset_id").and_then(Value::as_str).and_then(super::files::full_id).is_some()
        && v.get("description").and_then(crate::text::from_json).is_some()
        && v.get("decal").is_none_or(Value::is_boolean)
}

pub(super) fn parse_in(
    id: &str,
    bytes: &[u8],
    tags: &BTreeMap<String, Vec<String>>,
    potions: &BTreeMap<String, Vec<String>>,
    packs: Option<&super::DataPacks>,
) -> Result<PackRecipe, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or_else(|| format!("Not a JSON object: {v}"))?;
    let kind = o.get("type").and_then(Value::as_str).ok_or("No key type in MapLike")?;
    let kind = super::bare(kind);
    let field = |k: &str| o.get(k).ok_or_else(|| format!("No key {k} in MapLike"));
    let ing = |k: &str| ingredient(field(k)?, tags);
    let optional_ing = |k: &str| o.get(k).map(|v| ingredient(v, tags)).transpose();
    let crafting = |o| -> Result<Category, String> {
        Ok(match book_category(o, &["building", "redstone", "equipment", "misc"])? {
            "building" => Category::CraftingBuildingBlocks,
            "redstone" => Category::CraftingRedstone,
            "equipment" => Category::CraftingEquipment,
            _ => Category::CraftingMisc,
        })
    };
    let mut cooking = None;
    let mut category = None;
    let shape = match kind {
        "brewing" => Shape::Brewing(Box::new(brewing::Recipe::parse(&v, tags, potions)?)),
        "crafting_shaped" => {
            category = Some(crafting(o)?);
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
            category = Some(crafting(o)?);
            let list = field("ingredients")?.as_array().ok_or("ingredients is not a list")?;
            if list.is_empty() || list.len() > 9 {
                return Err(format!("List must have between 1 and 9 elements: {}", list.len()));
            }
            Shape::Shapeless(list.iter().map(|i| ingredient(i, tags)).collect::<Result<_, _>>()?)
        }
        "crafting_transmute" => {
            category = Some(crafting(o)?);
            // `TransmuteRecipe.MATERIAL_COUNT_BOUNDS`: within 1..=8.
            let (min, max) = match o.get("material_count") {
                None => (1, 1),
                Some(Value::Number(n)) => {
                    let n = n.as_i64().ok_or("material_count is not an int")?;
                    (n, n)
                }
                Some(Value::Object(b)) => {
                    let bound = |k: &str| b.get(k).map(|v| v.as_i64().ok_or(format!("{k} is not an int"))).transpose();
                    let (lo, hi) = (bound("min")?, bound("max")?);
                    if let (Some(lo), Some(hi)) = (lo, hi)
                        && lo > hi
                    {
                        return Err("Min must be less than or equal to max".into());
                    }
                    (lo.unwrap_or(1), hi.unwrap_or(8))
                }
                Some(v) => return Err(format!("Not a number or range: {v}")),
            };
            if min < 1 || max > 8 {
                return Err(format!("Value {} outside of range [1:8]", if min < 1 { min } else { max }));
            }
            let add = match o.get("add_material_count_to_result") {
                None => false,
                Some(b) => b.as_bool().ok_or_else(|| format!("Not a boolean: {b}"))?,
            };
            Shape::Transmute {
                input: ing("input")?,
                material: ing("material")?,
                min: min as u8,
                max: max as u8,
                add_material_count: add,
            }
        }
        "crafting_dye" => {
            category = Some(crafting(o)?);
            Shape::Dye { target: ing("target")?, dye: ing("dye")? }
        }
        "crafting_imbue" => {
            category = Some(crafting(o)?);
            Shape::Imbue { source: ing("source")?, material: ing("material")? }
        }
        "smelting" | "blasting" | "smoking" | "campfire_cooking" => {
            let (c, cat) = match kind {
                "smelting" => (Cooking::Smelting, ["food", "blocks", "misc"]),
                "blasting" => (Cooking::Blasting, ["food", "blocks", "misc"]),
                "smoking" => (Cooking::Smoking, ["food", "blocks", "misc"]),
                _ => (Cooking::Campfire, ["food", "blocks", "misc"]),
            };
            let named = book_category(o, &cat)?;
            category = Some(match (c, named) {
                (Cooking::Smelting, "food") => Category::FurnaceFood,
                (Cooking::Smelting, "blocks") => Category::FurnaceBlocks,
                (Cooking::Smelting, _) => Category::FurnaceMisc,
                (Cooking::Blasting, "blocks") => Category::BlastFurnaceBlocks,
                (Cooking::Blasting, _) => Category::BlastFurnaceMisc,
                (Cooking::Smoking, _) => Category::SmokerFood,
                (Cooking::Campfire, _) => Category::Campfire,
            });
            // `cookingtime` is required; `experience` defaults to 0.
            let time = field("cookingtime")?.as_i64().ok_or("cookingtime is not an int")?;
            let xp = match o.get("experience") {
                None => 0.0,
                Some(x) => x.as_f64().ok_or_else(|| format!("Not a number: {x}"))? as f32,
            };
            // A furnace's saved tally takes only finite, non-negative
            // experience; anything else would lose the furnace on reload.
            let xp = if xp.is_finite() { xp.max(0.0) } else { 0.0 };
            cooking = Some(CookInfo { time: time.clamp(0, i64::from(i32::MAX)) as u32, xp });
            Shape::Cooking(c, ing("ingredient")?)
        }
        "stonecutting" => {
            category = Some(Category::Stonecutter);
            Shape::Stonecutting(ing("ingredient")?)
        }
        "smithing_transform" => {
            category = Some(Category::Smithing);
            Shape::SmithingTransform {
                template: optional_ing("template")?,
                base: ing("base")?,
                addition: optional_ing("addition")?,
            }
        }
        "smithing_trim" => {
            category = Some(Category::Smithing);
            let (template, base, addition) = (ing("template")?, ing("base")?, ing("addition")?);
            let value = field("pattern")?;
            let pattern = if let Some(p) = value.as_str() {
                let full = super::files::full_id(p).ok_or_else(|| format!("Not a valid resource location: {p}"))?;
                let pattern = full.strip_prefix("minecraft:").and_then(TrimPattern::from_name);
                // A LAN guest receives recipes validated by its host,
                // without the host's trim-pattern registry. Both sides
                // leave unsupported patterns out of the recipe book.
                if pattern.is_none()
                    && let Some(packs) = packs
                    && !packs
                        .file("trim_pattern", &full)
                        .and_then(|bytes| serde_json::from_slice(bytes).ok())
                        .is_some_and(|v| valid_pattern(&v))
                {
                    return Err(format!(
                        "Unknown registry key in ResourceKey[minecraft:root / minecraft:trim_pattern]: {full}"
                    ));
                }
                pattern
            } else if valid_pattern(value) {
                None
            } else {
                return Err("Invalid trim pattern".into());
            };
            match pattern {
                Some(pattern) => Shape::SmithingTrim { template, base, addition, pattern },
                None => {
                    log::warn!("Recipe {id} uses a custom trim pattern that cannot be stored on armour");
                    Shape::Other(kind.to_string())
                }
            }
        }
        "crafting_decorated_pot" => Shape::Other(kind.to_string()),
        "crafting_special_bannerduplicate"
        | "crafting_special_bookcloning"
        | "crafting_special_firework_rocket"
        | "crafting_special_firework_star"
        | "crafting_special_firework_star_fade"
        | "crafting_special_mapextending"
        | "crafting_special_repairitem"
        | "crafting_special_shielddecoration" => Shape::Other(kind.to_string()),
        k => {
            return Err(format!(
                "Unknown registry key in ResourceKey[minecraft:root / minecraft:recipe_serializer]: minecraft:{k}"
            ));
        }
    };
    let mut patch = None;
    let (mut result_stack, mut comps, mut keep_input, mut result_count) = (None, None, false, 1);
    match &shape {
        Shape::Other(_) | Shape::SmithingTrim { .. } => {}
        Shape::Brewing(_) => {
            (result_stack, patch) = result(field("output")?)?;
            result_count = result_stack.map_or(1, |s| s.count);
        }
        Shape::Transmute { .. } => {
            // `TransmuteResult.CODEC`: an item id, or `{id?, count, components}`.
            let r = field("result")?;
            let (id, n, c) = match r {
                Value::String(s) => (Some(s.as_str()), 1, None),
                _ => (
                    r.get("id").map(|i| i.as_str().ok_or("id is not a string")).transpose()?,
                    count(r)?,
                    components(r)?,
                ),
            };
            match id {
                Some(id) => result_stack = java_item(id)?.map(|item| Stack::new(item, n)),
                None => keep_input = true,
            }
            result_count = n;
            comps = c;
        }
        Shape::SmithingTransform { .. } | Shape::Dye { .. } => {
            let r = field("result")?;
            let (id, n, c) = match r {
                Value::String(s) => (s.as_str(), 1, None),
                _ => (r.get("id").and_then(Value::as_str).ok_or("No key id in MapLike")?, count(r)?, components(r)?),
            };
            result_stack = java_item(id)?.map(|item| Stack::new(item, n));
            result_count = n;
            comps = c;
        }
        _ => {
            (result_stack, patch) = result(field("result")?)?;
            result_count = result_stack.map_or(1, |s| s.count);
        }
    }
    let notify = match o.get("show_notification") {
        None => true,
        Some(b) => b.as_bool().ok_or_else(|| format!("Not a boolean: {b}"))?,
    };
    let group = match o.get("group") {
        None => String::new(),
        Some(g) => g.as_str().ok_or_else(|| format!("Not a string: {g}"))?.to_string(),
    };
    Ok(PackRecipe {
        id: id.to_string(),
        shape,
        base: result_stack,
        patch,
        components: comps,
        keep_input,
        count: result_count,
        notify,
        group,
        category,
        cooking,
    })
}

impl Overlay {
    /// The packs' recipe files (top pack per id, `above` the vanilla pack
    /// or not) over the built-in recipes.
    pub fn build(files: &[(String, Vec<u8>, bool)], tags: &BTreeMap<String, Vec<String>>) -> Self {
        Self::build_in(files, tags, &BTreeMap::new(), None)
    }

    pub(super) fn build_in(
        files: &[(String, Vec<u8>, bool)],
        tags: &BTreeMap<String, Vec<String>>,
        potions: &BTreeMap<String, Vec<String>>,
        packs: Option<&super::DataPacks>,
    ) -> Self {
        let mut out = Self::default();
        for (id, bytes, above) in files {
            let bare = super::bare(id);
            let builtin = id.starts_with("minecraft:")
                && (RecipeId::from_builtin_name(bare).is_some() || book::is_special(bare) || brewing::builtin(id));
            // A built-in recipe wins over a pack below the vanilla pack.
            if builtin && !above {
                continue;
            }
            if builtin {
                out.replaced.insert(bare.to_string());
            }
            match parse_in(id, bytes, tags, potions, packs) {
                Ok(recipe) => out.recipes.push(recipe),
                Err(e) => log::error!("Couldn't parse data file '{id}' from 'data/{}': {e}", recipe_path(id)),
            }
        }
        out.brewing = brewing::Index::build(&out.recipes, &out.replaced);
        out.index_book();
        out.menus = out.changes_stonecutting().then(Mutex::default);
        out.unlocks = tagged::unlocks(tags);
        out
    }

    /// v1.7 Track 1: the book entries of the learnable recipes
    /// (`Recipe.isSpecial` false), with their [`RecipeId`]s.
    fn index_book(&mut self) {
        let builtin = RecipeId::builtin_count();
        for (i, r) in self.recipes.iter().enumerate() {
            if matches!(r.shape, Shape::Other(_) | Shape::Brewing(_)) {
                continue;
            }
            let name = super::bare(&r.id).to_string();
            let id = match r.id.strip_prefix("minecraft:").and_then(RecipeId::from_builtin_name) {
                Some(id) => {
                    self.by_builtin.insert(id.0, self.entries.len());
                    id
                }
                None => {
                    let Ok(n) = u16::try_from(builtin + self.extra.len()) else {
                        log::error!("Too many data pack recipes; '{}' left out of the recipe book", r.id);
                        continue;
                    };
                    self.extra.push(self.entries.len());
                    RecipeId(n)
                }
            };
            self.by_name.insert(name.clone(), self.entries.len());
            let book = OnceLock::new();
            let toast = OnceLock::new();
            self.entries.push(Arc::new(BookEntry { id, name, recipe: i, notify: r.notify, book, toast }));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.recipes.is_empty()
            && self.replaced.is_empty()
            && self.replaced_advancements.is_empty()
            && self.unlocks.is_empty()
    }

    /// The entry of a recipe id, if a pack gives it.
    pub fn entry(&self, id: RecipeId) -> Option<&BookEntry> {
        self.shared_entry(id).map(AsRef::as_ref)
    }

    pub(crate) fn shared_entry(&self, id: RecipeId) -> Option<&Arc<BookEntry>> {
        let builtin = RecipeId::builtin_count();
        let i = match (id.0 as usize).checked_sub(builtin) {
            None => *self.by_builtin.get(&id.0)?,
            Some(k) => *self.extra.get(k)?,
        };
        self.entries.get(i)
    }

    /// Build book and toast displays only if a reader asks for one.
    pub fn book(&self, id: RecipeId) -> Option<Arc<BookRecipe>> {
        let entry = self.entry(id)?;
        entry.book.get_or_init(|| self.recipes[entry.recipe].book_recipe(id).map(Arc::new)).clone()
    }

    pub fn toast(&self, id: RecipeId) -> Option<(Item, Stack)> {
        let entry = self.entry(id)?;
        *entry.toast.get_or_init(|| self.recipes[entry.recipe].toast_display())
    }

    /// The entry of a recipe name (with or without `minecraft:`).
    pub fn entry_named(&self, name: &str) -> Option<&BookEntry> {
        self.by_name.get(super::bare(name)).map(|&i| &*self.entries[i])
    }

    /// How many new recipe ids the packs add after the built-in ones.
    pub fn extra_count(&self) -> usize {
        self.extra.len()
    }

    /// The pack recipe the grid makes (`RecipeManager.getRecipeFor` over the
    /// pack recipes, in id order).
    pub fn grid_recipe(&self, grid: &Grid) -> Option<&PackRecipe> {
        self.recipes.iter().find(|r| r.matches_grid(grid))
    }

    /// What a pack recipe makes from the grid. A matching recipe whose
    /// result VoxelCraft can't make gives nothing.
    pub fn craft(&self, grid: &Grid) -> Option<Option<Stack>> {
        self.grid_recipe(grid).map(|r| r.assemble(grid))
    }

    /// Whether the grid matches a built-in crafting recipe a pack replaced,
    /// whose own result must not be made.
    pub fn hides_builtin(&self, grid: &Grid) -> bool {
        self.replaced.iter().any(|id| {
            RecipeId::from_builtin_name(id)
                .and_then(RecipeId::builtin)
                .is_some_and(|r| r.kind.is_crafting() && r.matches_grid(grid))
        })
    }

    /// A cooking recipe of `kind` for `input`: `Some(Some(_))` a pack's,
    /// `Some(None)` a built-in one a pack replaced (nothing cooks), `None`
    /// the built-in recipes decide.
    pub fn cook(&self, kind: Cooking, input: Item) -> Option<Option<Cooked>> {
        if let Some((index, r)) = self
            .recipes
            .iter()
            .enumerate()
            .find(|(_, r)| matches!(&r.shape, Shape::Cooking(k, ing) if *k == kind && ing.contains(&input)))
        {
            let info = r.cooking.unwrap_or(CookInfo { time: 200, xp: 0.0 });
            return Some(Some(Cooked { result: r.result(), time: info.time, xp: info.xp, index }));
        }
        let book_kind = match kind {
            Cooking::Smelting => BookKind::Smelting,
            Cooking::Blasting => BookKind::Blasting,
            Cooking::Smoking => BookKind::Smoking,
            Cooking::Campfire => BookKind::Campfire,
        };
        let replaced = self.replaced.iter().any(|id| {
            RecipeId::from_builtin_name(id).is_some_and(|r| {
                let raw = r.raw();
                raw.kind == book_kind && book::slot_items(raw.slots.first().copied()).contains(&input)
            })
        });
        replaced.then_some(None)
    }

    /// v1.8 Track 6: the Java id (`ns:path`) of the pack recipe at `index`.
    pub fn recipe_id(&self, index: usize) -> Option<&str> {
        self.recipes.get(index).map(|r| r.id.as_str())
    }

    /// v1.8 Track 6: the `experience` of the pack cooking recipe `id`
    /// (`ns:path`), as `getRecipesToAwardAndPopExperience` looks the
    /// tally's recipes up when it pays; `None` when no pack has it now.
    pub fn cooking_experience(&self, id: &str) -> Option<f32> {
        self.recipes
            .iter()
            .find(|r| r.id == id && matches!(r.shape, Shape::Cooking(..)))
            .map(|r| r.cooking.map_or(0.0, |c| c.xp))
    }

    /// The pack cooking recipe ids of `kind` whose ingredient takes one of
    /// `inputs`, for the book's unlocks.
    pub fn cooking_ids(&self, kind: Cooking, keys: &[Item]) -> Vec<RecipeId> {
        self.entries
            .iter()
            .filter(|e| {
                let r = &self.recipes[e.recipe];
                matches!(&r.shape, Shape::Cooking(k, ing) if *k == kind
                    && r.base.is_some_and(|out| ing.iter().any(|&i| keys.contains(&crate::world::furnace::recipe_key(i, out.item)))))
            })
            .map(|e| e.id)
            .collect()
    }

    /// The smithing table's recipe for its three slots: `Some(Some(_))` a
    /// pack's (its index and result), `Some(None)` a built-in one a pack
    /// replaced, `None` the built-in recipes decide.
    pub fn smith(
        &self,
        template: Option<Stack>,
        base: Option<Stack>,
        addition: Option<Stack>,
    ) -> Option<Option<(usize, Stack)>> {
        if let Some(i) = self.recipes.iter().position(|r| r.matches_smithing(template, base, addition)) {
            return Some(self.recipes[i].assemble_smithing(base?, addition).map(|s| (i, s)));
        }
        let (Some(t), Some(b), Some(a)) = (template, base, addition) else { return None };
        let replaced = self.replaced.iter().any(|id| {
            RecipeId::from_builtin_name(id).is_some_and(|r| {
                let raw = r.raw();
                raw.kind == BookKind::Smithing
                    && raw.slots.len() == 3
                    && book::slot_items(Some(raw.slots[0])).contains(&t.item)
                    && book::slot_items(Some(raw.slots[1])).contains(&b.item)
                    && book::slot_items(Some(raw.slots[2])).contains(&a.item)
            })
        });
        replaced.then_some(None)
    }

    /// Whether a pack smithing recipe takes `item` in slot `slot`
    /// (0 template, 1 base, 2 addition): `SmithingMenu`'s property sets.
    pub fn smithing_accepts(&self, slot: usize, item: Item) -> bool {
        self.recipes.iter().any(|r| match &r.shape {
            Shape::SmithingTransform { template, base, addition } => match slot {
                0 => template.as_ref().is_some_and(|t| t.contains(&item)),
                1 => base.contains(&item),
                _ => addition.as_ref().is_some_and(|a| a.contains(&item)),
            },
            Shape::SmithingTrim { template, base, addition, .. } => {
                [template, base, addition][slot.min(2)].contains(&item)
            }
            _ => false,
        })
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
            if let Shape::Stonecutting(ing) = &r.shape
                && ing.contains(&input)
                && let Some(result) = r.result()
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

/// The filled cells of a grid, trimmed to their bounding box (`CraftingInput`):
/// width, height and the cells row by row.
fn trimmed(grid: &Grid) -> Option<(usize, usize, Vec<Option<Stack>>)> {
    let n = grid.size;
    let cells = &grid.cells[..n * n];
    let filled = |x: usize, y: usize| cells[y * n + x].is_some();
    let cols: Vec<usize> = (0..n).filter(|&x| (0..n).any(|y| filled(x, y))).collect();
    let rows: Vec<usize> = (0..n).filter(|&y| (0..n).any(|x| filled(x, y))).collect();
    let (x0, x1, y0, y1) = (*cols.first()?, *cols.last()?, *rows.first()?, *rows.last()?);
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    Some((w, h, (0..h).flat_map(|y| (0..w).map(move |x| cells[(y0 + y) * n + x0 + x])).collect()))
}

/// The potion a stack carries (`potion_contents`).
fn potion_of(s: Stack) -> Option<crate::potion::Potion> {
    s.item.as_potion().or_else(|| s.item.as_splash_potion()).or_else(|| s.lingering_contents())
}

impl PackRecipe {
    /// The result with its components applied. A transmute keeping the
    /// input item or a recipe for an unavailable item has no fixed result.
    pub fn result(&self) -> Option<Stack> {
        let base = self.base?;
        Some(match &self.patch {
            None => base,
            Some(p) => *p.applied.get_or_init(|| {
                let mut stack = with_components(base, Some(&p.components));
                if let Shape::Brewing(recipe) = &self.shape {
                    recipe.apply_potion(&mut stack);
                }
                stack
            }),
        })
    }

    /// `Recipe.matches` for a crafting grid.
    pub fn matches_grid(&self, grid: &Grid) -> bool {
        let n = grid.size;
        let cells = &grid.cells[..n * n];
        let stacks: Vec<Stack> = cells.iter().flatten().copied().collect();
        match &self.shape {
            Shape::Shaped(w, h, pattern) => {
                let Some((gw, gh, cells)) = trimmed(grid) else { return false };
                if gw != *w || gh != *h {
                    return false;
                }
                let fits = |mirror: bool| {
                    (0..*h).all(|y| {
                        (0..*w).all(|x| {
                            let px = if mirror { w - 1 - x } else { x };
                            match (&pattern[y * w + px], cells[y * w + x]) {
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
                let have: Vec<Item> = stacks.iter().map(|s| s.item).collect();
                have.len() == needed.len() && every_ingredient_matched(needed, &have)
            }
            Shape::Transmute { input, material, min, max, add_material_count } => {
                let n = stacks.len();
                if n < usize::from(*min) + 1 || n > usize::from(*max) + 1 {
                    return false;
                }
                let mut found = None;
                let mut materials = 0u8;
                for s in &stacks {
                    if input.contains(&s.item) {
                        if found.is_some() {
                            return false;
                        }
                        found = Some(*s);
                    } else if !material.contains(&s.item) {
                        return false;
                    } else {
                        materials += 1;
                        if materials > *max {
                            return false;
                        }
                    }
                }
                let Some(found) = found else { return false };
                if materials < *min {
                    return false;
                }
                let size = self.result_count(materials, *add_material_count);
                if size != 1 {
                    return true;
                }
                // A one-item result must change the input.
                self.transmuted(found, 0).is_some_and(|r| !r.stacks_with(&found) || r.item != found.item)
            }
            Shape::Dye { target, dye } => {
                if stacks.len() < 2 {
                    return false;
                }
                let (mut has_target, mut has_dye) = (false, false);
                for s in &stacks {
                    if target.contains(&s.item) {
                        if has_target {
                            return false;
                        }
                        has_target = true;
                    } else if dye.contains(&s.item) && s.item.dye_color().is_some() {
                        has_dye = true;
                    } else {
                        return false;
                    }
                }
                has_target && has_dye
            }
            Shape::Imbue { source, material } => {
                let Some((3, 3, cells)) = trimmed(grid) else { return false };
                cells.iter().enumerate().all(|(i, c)| {
                    c.is_some_and(|s| if i == 4 { source.contains(&s.item) } else { material.contains(&s.item) })
                })
            }
            _ => false,
        }
    }

    fn result_count(&self, materials: u8, add: bool) -> u8 {
        let base = self.count;
        if add { base.saturating_add(materials) } else { base }
    }

    /// `TransmuteRecipe.computeResult`: the result item (or the input's)
    /// with the input's components and the result's over them.
    fn transmuted(&self, input: Stack, materials: u8) -> Option<Stack> {
        let Shape::Transmute { add_material_count, .. } = self.shape else { return None };
        let item = match (self.keep_input, self.result()) {
            (true, _) => input.item,
            (false, Some(r)) => r.item,
            (false, None) => return None,
        };
        let count = self.result_count(materials, add_material_count);
        let stack = with_components(Stack { item, count, ..input }, self.components.as_ref());
        validate(stack, &self.id)
    }

    /// `Recipe.assemble` for a matching grid.
    pub fn assemble(&self, grid: &Grid) -> Option<Stack> {
        let n = grid.size;
        let stacks: Vec<Stack> = grid.cells[..n * n].iter().flatten().copied().collect();
        match &self.shape {
            Shape::Transmute { input, material, add_material_count, .. } => {
                let found = *stacks.iter().find(|s| input.contains(&s.item))?;
                let materials = if *add_material_count {
                    stacks.iter().filter(|s| !input.contains(&s.item) && material.contains(&s.item)).count() as u8
                } else {
                    0
                };
                self.transmuted(found, materials)
            }
            Shape::Dye { target, .. } => {
                let found = *stacks.iter().find(|s| target.contains(&s.item))?;
                let dyes: Vec<crate::color::DyeColor> =
                    stacks.iter().filter(|s| !target.contains(&s.item)).filter_map(|s| s.item.dye_color()).collect();
                let result = self.result()?;
                let out = with_components(
                    Stack { item: result.item, count: result.count, ..found },
                    self.components.as_ref(),
                );
                // `DyedItemColor.applyDyes`; an item without a dyed colour
                // here keeps the plain result.
                Some(crate::inventory::components::apply_dyes(out, &dyes).unwrap_or(out))
            }
            Shape::Imbue { .. } => {
                let (_, _, cells) = trimmed(grid)?;
                let source = cells[4]?;
                let mut out = self.result()?;
                if let Some(p) = potion_of(source) {
                    if out.item == Item::TIPPED_ARROW {
                        out = Stack { count: out.count, ..Stack::tipped_arrow(p, out.count) };
                    } else {
                        let name = crate::content::advanced_tooltip::java_id(&out);
                        crate::loot_data::function::set_potion(&mut out, &name, p);
                    }
                }
                Some(out)
            }
            _ => self.result(),
        }
    }

    /// `SmithingRecipe.matches`: an absent template or addition wants an
    /// empty slot.
    pub fn matches_smithing(&self, template: Option<Stack>, base: Option<Stack>, addition: Option<Stack>) -> bool {
        let test = |want: Option<&Vec<Item>>, have: Option<Stack>| match (want, have) {
            (None, None) => true,
            (Some(w), Some(s)) => w.contains(&s.item),
            _ => false,
        };
        match &self.shape {
            Shape::SmithingTransform { template: t, base: b, addition: a } => {
                test(t.as_ref(), template) && test(Some(b), base) && test(a.as_ref(), addition)
            }
            Shape::SmithingTrim { template: t, base: b, addition: a, .. } => {
                test(Some(t), template) && test(Some(b), base) && test(Some(a), addition)
            }
            _ => false,
        }
    }

    /// `SmithingRecipe.assemble`.
    pub fn assemble_smithing(&self, base: Stack, addition: Option<Stack>) -> Option<Stack> {
        match &self.shape {
            Shape::SmithingTransform { .. } => {
                let r = self.result()?;
                validate(
                    with_components(Stack { item: r.item, count: r.count, ..base }, self.components.as_ref()),
                    &self.id,
                )
            }
            // `SmithingTrimRecipe.applyTrim`.
            Shape::SmithingTrim { pattern, .. } => {
                let material = crate::content::trim::provides_material(addition?.item)?;
                let trim = crate::inventory::components::Trim { pattern: *pattern, material };
                (base.trim != Some(trim)).then_some(Stack { count: 1, trim: Some(trim), ..base })
            }
            _ => None,
        }
    }

    /// The book kind of this recipe.
    fn book_kind(&self) -> Option<BookKind> {
        Some(match &self.shape {
            Shape::Shaped(..) | Shape::Imbue { .. } => BookKind::Shaped,
            Shape::Shapeless(_) => BookKind::Shapeless,
            Shape::Transmute { .. } => BookKind::Transmute,
            Shape::Dye { .. } => BookKind::Dye,
            Shape::Cooking(Cooking::Smelting, _) => BookKind::Smelting,
            Shape::Cooking(Cooking::Blasting, _) => BookKind::Blasting,
            Shape::Cooking(Cooking::Smoking, _) => BookKind::Smoking,
            Shape::Cooking(Cooking::Campfire, _) => BookKind::Campfire,
            Shape::Stonecutting(_) => BookKind::Stonecutting,
            Shape::SmithingTransform { .. } | Shape::SmithingTrim { .. } => BookKind::Smithing,
            Shape::Other(_) | Shape::Brewing(_) => return None,
        })
    }

    /// The result the book and toast show (`RecipeDisplay.result`).
    fn shown_result(&self) -> Option<Stack> {
        match &self.shape {
            Shape::Transmute { input, .. } if self.keep_input => {
                input.first().map(|&i| Stack::new(i, self.result_count(0, false)))
            }
            Shape::SmithingTrim { base, .. } => base.first().map(|&i| Stack::new(i, 1)),
            _ => self.result(),
        }
    }

    /// What the recipe book shows, for the four books' kinds; `None` for
    /// campfire, stonecutting and smithing recipes (no book lists them) and
    /// for recipes with an ingredient or result VoxelCraft lacks.
    fn book_recipe(&self, id: RecipeId) -> Option<BookRecipe> {
        let kind = self.book_kind()?;
        let (width, height, cells): (usize, usize, Vec<Option<Vec<Item>>>) = match &self.shape {
            Shape::Shaped(w, h, p) => (*w, *h, p.clone()),
            Shape::Imbue { source, material } => {
                let m = Some(material.clone());
                (
                    3,
                    3,
                    vec![
                        m.clone(),
                        m.clone(),
                        m.clone(),
                        m.clone(),
                        Some(source.clone()),
                        m.clone(),
                        m.clone(),
                        m.clone(),
                        m,
                    ],
                )
            }
            Shape::Shapeless(list) => (0, 0, list.iter().cloned().map(Some).collect()),
            Shape::Transmute { input, material, .. } => (0, 0, vec![Some(input.clone()), Some(material.clone())]),
            Shape::Dye { target, dye } => (0, 0, vec![Some(target.clone()), Some(dye.clone())]),
            Shape::Cooking(Cooking::Campfire, _) => return None,
            Shape::Cooking(_, ing) => (0, 0, vec![Some(ing.clone())]),
            _ => return None,
        };
        let mut ingredients = Vec::new();
        let mut slots = Vec::new();
        for c in cells {
            match c {
                None => slots.push(None),
                Some(options) if options.is_empty() => return None,
                Some(options) => {
                    slots.push(Some(ingredients.len()));
                    ingredients.push(options);
                }
            }
        }
        let group = (!self.group.is_empty()).then(|| self.group.clone().into());
        Some(BookRecipe {
            id,
            kind,
            category: self.category?,
            group,
            width,
            height,
            ingredients,
            slots,
            result: self.shown_result()?,
        })
    }

    /// `RecipeToast`: the workstation and the result, when VoxelCraft has
    /// every item of the recipe.
    fn toast_display(&self) -> Option<(Item, Stack)> {
        let kind = self.book_kind()?;
        let complete = match &self.shape {
            Shape::Shaped(_, _, p) => p.iter().flatten().all(|o| !o.is_empty()),
            Shape::Shapeless(l) => l.iter().all(|o| !o.is_empty()),
            Shape::Transmute { input, material, .. } => !input.is_empty() && !material.is_empty(),
            Shape::Dye { target, dye } => !target.is_empty() && !dye.is_empty(),
            Shape::Imbue { source, material } => !source.is_empty() && !material.is_empty(),
            Shape::Cooking(_, i) | Shape::Stonecutting(i) => !i.is_empty(),
            Shape::SmithingTransform { base, .. } => !base.is_empty(),
            Shape::SmithingTrim { template, base, addition, .. } => {
                !template.is_empty() && !base.is_empty() && !addition.is_empty()
            }
            Shape::Other(_) | Shape::Brewing(_) => false,
        };
        complete.then(|| Some((kind.station(), self.shown_result()?))).flatten()
    }
}

#[test]
fn an_unused_pack_does_not_create_inventory_handles_for_result_components() {
    let bytes = br#"{"type":"crafting_shapeless","ingredients":["minecraft:dirt"],
        "result":{"id":"minecraft:diamond","components":{"minecraft:custom_name":"A named gem"}}}"#;
    let overlay = Overlay::build(&[("demo:gem".into(), bytes.to_vec(), true)], &BTreeMap::new());
    let entry = overlay.entry_named("demo:gem").unwrap();
    let patch = overlay.recipes[entry.recipe].patch.as_ref().unwrap();
    assert!(patch.applied.get().is_none());
    assert!(entry.book.get().is_none() && entry.toast.get().is_none());
    let book = overlay.book(entry.id).unwrap();
    assert_eq!(book.result.display_name(), "A named gem");
    assert_eq!(patch.applied.get(), Some(&book.result));
    assert_eq!(overlay.toast(entry.id).unwrap().1, book.result);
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
