//! Java keys RecipesUsed by recipe name. A built-in furnace tally uses an
//! item key, including shared outputs such as glass and charcoal. Resolve
//! that key in the same recipe book used when the player takes the output.

use std::sync::{Arc, OnceLock};

use rustc_hash::FxHashMap;

use crate::crafting::book::{self, BookType, Kind, RecipeId};
use crate::datapack::active;
use crate::item::Item;
use crate::nbt::{Compound, Tag};
use crate::world::furnace::{Furnace, FurnaceKind, RecipeUse, recipe_key, smelt_xp};

fn builtin(kind: FurnaceKind, key: Item) -> Option<RecipeId> {
    static IDS: OnceLock<FxHashMap<(Kind, Item), RecipeId>> = OnceLock::new();
    let ids = IDS.get_or_init(|| {
        let mut ids = FxHashMap::default();
        for r in book::recipes().iter().filter(|r| matches!(r.kind, Kind::Smelting | Kind::Blasting | Kind::Smoking)) {
            for &input in r.ingredients.iter().flatten() {
                ids.insert((r.kind, recipe_key(input, r.result.item)), r.id);
            }
        }
        ids
    });
    ids.get(&(BookType::of_furnace(kind).cooking()?, key)).copied()
}

pub(super) fn save(furnace: &Furnace) -> Compound {
    furnace
        .recipes_used
        .iter()
        .filter_map(|used| {
            let name = match used.pack.as_deref() {
                Some(id) => id.to_owned(),
                None => builtin(furnace.kind, used.recipe)?.full_name(),
            };
            Some((name, Tag::Int(used.count as i32)))
        })
        .collect()
}

pub(super) fn load(data: &Compound, kind: FurnaceKind) -> Vec<RecipeUse> {
    let Some(recipes) = data.compound("RecipesUsed").filter(|r| !r.is_empty()) else { return Vec::new() };
    let cooking = BookType::of_furnace(kind).cooking();
    let packs = active::snapshot(active::RECIPES);
    recipes
        .iter()
        .filter_map(|(id, count)| {
            let count = u32::try_from(count.as_i32()?).ok()?;
            let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
            if !crate::resource_pack::stack::valid_location(ns, path) || count == 0 {
                return None;
            }
            if ns == "minecraft"
                && packs.as_ref().is_none_or(|a| !a.recipes.replaced.contains(path))
                && let Some(r) = RecipeId::from_builtin_name(path).and_then(RecipeId::builtin)
                && Some(r.kind) == cooking
            {
                let out = r.result.item;
                return Some(RecipeUse::builtin(
                    recipe_key(*r.ingredients.first()?.first()?, out),
                    smelt_xp(out),
                    count,
                ));
            }
            // A recipe from a pack that is no longer installed still has its
            // key. RecipeUse looks its XP up at payout and pays nothing if gone.
            let id = format!("{ns}:{path}");
            let entry = packs.as_ref().and_then(|a| a.recipes.entry_named(&id).map(|e| (&a.recipes, e)));
            let recipe = entry
                .and_then(|(packs, e)| {
                    let r = packs.book(e.id)?;
                    let input = *r.ingredients.first()?.first()?;
                    (Some(r.kind) == cooking).then(|| recipe_key(input, r.result.item))
                })
                .unwrap_or(Item(0));
            let xp = entry.and_then(|(packs, e)| packs.recipes[e.recipe].cooking).map_or(0.0, |c| c.xp);
            Some(RecipeUse { recipe, pack: Some(Arc::from(id)), xp, count })
        })
        .collect()
}
