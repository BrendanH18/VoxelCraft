//! One player's recipe book (Java's `ServerRecipeBook` and
//! `RecipeBookSettings`): the recipes they know, the ones newly unlocked
//! and not yet seen in the book (highlighted), and the book's open and
//! filter settings for each book type, saved by stable Java recipe ID.
//!
//! Recipes unlock through their advancement's criteria, checked directly
//! (advancements themselves are DEF-01): an item entering the inventory,
//! ten occupied inventory slots (the chest), any tick (the crafting table)
//! or standing in water (boats), and crafting or smelting the recipe. A
//! new player knows nothing until those fire. As Java's slot listener
//! reports every filled slot when a player joins, a loaded player's saved
//! inventory is checked again on their first tick; a player saved before
//! the book existed starts from Java's initial state that way, and gains
//! only what their inventory proves.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use super::{BookType, Grid, RecipeId, grid_recipe, recipes};
use crate::datapack::active;
use crate::inventory::{Inventory, SLOTS, Stack};
use crate::item::Item;

/// `RecipeBookSettings.TypeSettings`: both default to false.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TypeSettings {
    pub open: bool,
    pub filtering: bool,
}

/// The inventory slots Java's `Inventory` container reports: 36 main, the
/// four armor pieces and the off-hand (the body and saddle slots a player
/// never fills count as empty).
const WATCHED: usize = SLOTS + 4 + 1;
const CONTAINER_SIZE: usize = SLOTS + 4 + 1 + 2;

#[derive(Clone, Debug)]
pub struct RecipeBook {
    known: Vec<u64>,
    highlight: Vec<u64>,
    /// v1.7 Track 1: known and highlighted recipes that aren't Java's
    /// built-in ones (data packs' new recipes), by name without
    /// `minecraft:`. Kept while their pack is gone, as Java keeps the keys
    /// until the next load.
    pack_known: BTreeSet<String>,
    pack_highlight: BTreeSet<String>,
    /// Recipes unlocked since [`RecipeBook::take_unlocked`] last took them,
    /// for the `recipe_unlocked` trigger. Not saved.
    unlocked: Vec<RecipeId>,
    /// Indexed by [`BookType::index`].
    pub settings: [TypeSettings; 4],
    /// Recipes unlocked with a notification since the adapter last took
    /// them (the toast). Not saved.
    toasts: Vec<RecipeId>,
    /// The inventory as of the last check; `None` until the first, so a
    /// loaded inventory counts as just filled. Not saved.
    seen: Option<Box<[Option<Stack>; WATCHED]>>,
    /// Changes whenever the known or highlighted recipes change, so views
    /// rebuild their pages. Not saved.
    pub revision: u32,
}

impl Default for RecipeBook {
    fn default() -> Self {
        let words = RecipeId::builtin_count().div_ceil(64);
        Self {
            known: vec![0; words],
            highlight: vec![0; words],
            pack_known: BTreeSet::new(),
            pack_highlight: BTreeSet::new(),
            unlocked: Vec::new(),
            settings: Default::default(),
            toasts: Vec::new(),
            seen: None,
            revision: 0,
        }
    }
}

fn has(bits: &[u64], id: RecipeId) -> bool {
    bits.get(id.0 as usize / 64).is_some_and(|w| w & (1 << (id.0 % 64)) != 0)
}

fn set(bits: &mut [u64], id: RecipeId, on: bool) {
    let Some(word) = bits.get_mut(id.0 as usize / 64) else { return };
    if on {
        *word |= 1 << (id.0 % 64);
    } else {
        *word &= !(1 << (id.0 % 64));
    }
}

/// The criteria, indexed by what fires them.
struct Criteria {
    by_item: HashMap<Item, Vec<RecipeId>>,
    tick: Vec<RecipeId>,
    water: Vec<RecipeId>,
    slots: Vec<(RecipeId, usize)>,
}

fn criteria() -> &'static Criteria {
    static CRITERIA: OnceLock<Criteria> = OnceLock::new();
    CRITERIA.get_or_init(|| {
        let mut c = Criteria { by_item: HashMap::new(), tick: Vec::new(), water: Vec::new(), slots: Vec::new() };
        for id in RecipeId::builtin_all() {
            let unlock = id.raw().unlock;
            for &name in unlock.items {
                if let Some(item) = super::name_item(name) {
                    let list = c.by_item.entry(item).or_default();
                    if !list.contains(&id) {
                        list.push(id);
                    }
                }
            }
            if unlock.tick {
                c.tick.push(id);
            }
            if unlock.enter_water {
                c.water.push(id);
            }
            if unlock.occupied_min > 0 {
                c.slots.push((id, usize::from(unlock.occupied_min)));
            }
        }
        c
    })
}

/// One of the two sets: built-in ids by bit, the packs' by name.
fn mark(bits: &mut [u64], names: &mut BTreeSet<String>, id: RecipeId, on: bool) {
    if id.is_builtin() {
        set(bits, id, on);
    } else if on {
        names.insert(id.name().into_owned());
    } else {
        names.remove(id.name().as_ref());
    }
}

impl RecipeBook {
    /// The saved sets already use stable keys. The pending unlock and
    /// notification queues still contain indices into the old overlay.
    pub(crate) fn rebind(&mut self, extra: &[String]) {
        let remap = |id: RecipeId| {
            if id.is_builtin() {
                return Some(id);
            }
            RecipeId::from_name(extra.get(usize::from(id.0) - RecipeId::builtin_count())?)
        };
        for events in [&mut self.toasts, &mut self.unlocked] {
            *events = events.drain(..).filter_map(remap).collect();
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn knows(&self, id: RecipeId) -> bool {
        if id.is_builtin() {
            has(&self.known, id)
        } else {
            id.pack().is_some_and(|e| self.pack_known.contains(&e.name))
        }
    }

    /// Newly unlocked and not yet shown in the book.
    pub fn highlighted(&self, id: RecipeId) -> bool {
        if id.is_builtin() {
            has(&self.highlight, id)
        } else {
            id.pack().is_some_and(|e| self.pack_highlight.contains(&e.name))
        }
    }

    /// The known recipes the game has now (a pack recipe whose pack is gone
    /// is kept but not listed).
    pub fn known(&self) -> impl Iterator<Item = RecipeId> + '_ {
        RecipeId::all().filter(|&id| self.knows(id))
    }

    pub(super) fn known_in<'a>(&'a self, overlay: Option<&'a super::Overlay>) -> impl Iterator<Item = RecipeId> + 'a {
        let builtin = RecipeId::builtin_all().filter(|&id| has(&self.known, id));
        let extra = overlay
            .into_iter()
            .flat_map(|o| &o.entries)
            .filter(|e| !e.id.is_builtin() && self.pack_known.contains(&e.name))
            .map(|e| e.id);
        builtin.chain(extra)
    }

    pub fn known_count(&self) -> usize {
        self.known.iter().map(|w| w.count_ones() as usize).sum::<usize>()
            + self.pack_known.iter().filter(|n| RecipeId::from_name(n).is_some()).count()
    }

    pub fn highlighted_count(&self) -> usize {
        self.highlight.iter().map(|w| w.count_ones() as usize).sum::<usize>()
            + self.pack_highlight.iter().filter(|n| RecipeId::from_name(n).is_some()).count()
    }

    /// `ServerRecipeBook.addRecipes` for one recipe: known and highlighted,
    /// with a toast if the recipe notifies. False if already known.
    pub fn unlock(&mut self, id: RecipeId) -> bool {
        if self.knows(id) || id.name().is_empty() {
            return false;
        }
        mark(&mut self.known, &mut self.pack_known, id, true);
        mark(&mut self.highlight, &mut self.pack_highlight, id, true);
        if id.notify() && id.toast().is_some() {
            self.toasts.push(id);
        }
        self.unlocked.push(id);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// `ServerPlayer.awardRecipesByKey`: the recipes of these ids that
    /// exist (an advancement's `recipes` reward). Returns how many were new.
    pub fn unlock_names<S: AsRef<str>>(&mut self, names: &[S]) -> usize {
        names.iter().filter_map(|n| RecipeId::from_name(n.as_ref())).filter(|&id| self.unlock(id)).count()
    }

    /// Recipes unlocked since the last call (`RecipeUnlockedTrigger`).
    pub fn take_unlocked(&mut self) -> Vec<RecipeId> {
        std::mem::take(&mut self.unlocked)
    }

    /// `ServerRecipeBook.removeRecipes` for one recipe (`/recipe take`).
    /// False if it wasn't known.
    pub fn forget(&mut self, id: RecipeId) -> bool {
        if !self.knows(id) {
            return false;
        }
        mark(&mut self.known, &mut self.pack_known, id, false);
        mark(&mut self.highlight, &mut self.pack_highlight, id, false);
        self.toasts.retain(|t| *t != id);
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// `removeHighlight`: the book showed the recipe.
    pub fn mark_seen(&mut self, id: RecipeId) {
        if self.highlighted(id) {
            mark(&mut self.highlight, &mut self.pack_highlight, id, false);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Recipes unlocked with a notification since the last call, for the toast.
    pub fn take_toasts(&mut self) -> Vec<RecipeId> {
        std::mem::take(&mut self.toasts)
    }

    pub fn settings(&self, book: BookType) -> TypeSettings {
        self.settings[book.index()]
    }

    pub fn set_open(&mut self, book: BookType, open: bool) {
        self.settings[book.index()].open = open;
    }

    pub fn set_filtering(&mut self, book: BookType, filtering: bool) {
        self.settings[book.index()].filtering = filtering;
    }

    /// One tick's unlock criteria: `tick`, `enter_block` water when
    /// `in_water`, and `inventory_changed` for each inventory slot that
    /// changed since the last tick (every filled slot on the first). Returns
    /// the stacks now in those slots.
    pub fn tick(&mut self, inventory: &Inventory, in_water: bool) -> Vec<Stack> {
        let c = criteria();
        // v1.7 Track 1: a data pack that replaced a recipe's advancement
        // replaced these criteria (its own run as advancement criteria).
        let current = active::snapshot(active::RECIPES);
        let overridden = current.as_ref().map(|a| &a.recipes.replaced_advancements).filter(|r| !r.is_empty());
        let applies = |id: RecipeId| overridden.is_none_or(|r| !r.contains(id.raw().unlock.advancement));
        for &id in &c.tick {
            if applies(id) {
                self.unlock(id);
            }
        }
        if in_water {
            for &id in &c.water {
                if applies(id) {
                    self.unlock(id);
                }
            }
        }
        let mut now: Box<[Option<Stack>; WATCHED]> = Box::new([None; WATCHED]);
        now[..SLOTS].copy_from_slice(&inventory.slots);
        now[SLOTS..SLOTS + 4].copy_from_slice(&inventory.armor);
        now[SLOTS + 4] = inventory.offhand;
        let changed: Vec<usize> = match &self.seen {
            None => (0..WATCHED).filter(|&i| now[i].is_some()).collect(),
            Some(old) => (0..WATCHED).filter(|&i| old[i] != now[i]).collect(),
        };
        let stacks = changed.iter().filter_map(|&i| now[i]).collect();
        if !changed.is_empty() {
            let occupied = now.iter().flatten().count();
            debug_assert!(occupied <= CONTAINER_SIZE);
            for i in changed {
                for &(id, min) in &c.slots {
                    if occupied >= min && applies(id) {
                        self.unlock(id);
                    }
                }
                let Some(item) = now[i].map(|s| s.item) else { continue };
                // v1.13 Track 8: and those of the tags a pack put it in.
                let tagged = current.as_ref().and_then(|a| a.recipes.unlocks.get(&item));
                for &id in c.by_item.get(&item).into_iter().chain(tagged).flatten() {
                    if applies(id) {
                        self.unlock(id);
                    }
                }
            }
        }
        self.seen = Some(now);
        stacks
    }

    /// `RecipeCraftingHolder.awardUsedRecipes`: taking a crafting result
    /// teaches its recipe.
    pub fn crafted(&mut self, grid: &Grid) {
        if let Some(id) = grid_recipe(grid) {
            self.unlock(id);
        }
    }

    /// v1.8 Track 6: [`RecipeBook::cooked`] for a furnace's tally. An
    /// entry a data pack's recipe made teaches that recipe by its id, if a
    /// pack still has it (`recipeAccess().byKey`); the others teach as
    /// before, by their item.
    pub fn cooked_tally(
        &mut self,
        kind: crate::world::furnace::FurnaceKind,
        tally: &[crate::world::furnace::RecipeUse],
    ) {
        let keys: Vec<Item> = tally.iter().filter(|r| r.pack.is_none()).map(|r| r.recipe).collect();
        for id in tally.iter().filter_map(|r| RecipeId::from_name(r.pack.as_deref()?)) {
            self.unlock(id);
        }
        if !keys.is_empty() {
            self.cooked(kind, &keys);
        }
    }

    /// `AbstractFurnaceBlockEntity.awardUsedRecipes`: taking from a
    /// furnace's output teaches every recipe its tally holds
    /// (`furnace::recipe_key` names them).
    pub fn cooked(&mut self, kind: crate::world::furnace::FurnaceKind, keys: &[Item]) {
        use crate::world::furnace::FurnaceKind;
        let cooking = BookType::of_furnace(kind).cooking();
        // v1.7 Track 1: the packs' cooking recipes the tally names.
        let current = active::snapshot(active::RECIPES);
        if let Some(a) = &current {
            use crate::datapack::recipes::Cooking;
            let c = match kind {
                FurnaceKind::Normal => Cooking::Smelting,
                FurnaceKind::Smoker => Cooking::Smoking,
                FurnaceKind::Blast => Cooking::Blasting,
            };
            for id in a.recipes.cooking_ids(c, keys) {
                self.unlock(id);
            }
        }
        for recipe in recipes().iter().filter(|r| {
            Some(r.kind) == cooking
                && current.as_ref().is_none_or(|a| !a.recipes.replaced.contains(r.id.builtin_name()))
        }) {
            let result = recipe.result.item;
            if recipe.ingredients[0]
                .iter()
                .any(|&input| keys.contains(&crate::world::furnace::recipe_key(input, result)))
            {
                self.unlock(recipe.id);
            }
        }
    }

    /// Whether `limited_crafting` lets this player take what `grid` makes:
    /// special recipes always craft, learnable ones only once known
    /// (`RecipeCraftingHolder.setRecipeUsed`).
    pub fn allows(&self, grid: &Grid, limited: bool) -> bool {
        !limited || grid_recipe(grid).is_none_or(|id| self.knows(id))
    }

    /// A LAN guest's copy from the host's [`RecipeBook::serialize`]: the
    /// known and highlighted recipes are replaced, and newly known ones
    /// queue their toasts. The settings are taken only with `settings`,
    /// since the guest changes its own and tells the host.
    pub fn sync_from(&mut self, text: &str, settings: bool) {
        // v1.7 Track 1: the host's pack recipe names are kept even before
        // its pack data has arrived (LAN tag 15).
        let other = Self::read(text, true);
        for id in other.known() {
            if !self.knows(id) && id.notify() && id.toast().is_some() {
                self.toasts.push(id);
            }
        }
        self.known = other.known;
        self.highlight = other.highlight;
        self.pack_known = other.pack_known;
        self.pack_highlight = other.pack_highlight;
        if settings {
            self.settings = other.settings;
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Java's `recipeBook` player data as JSON: the settings keys, then
    /// `recipes` and `toBeDisplayed` as namespaced recipe IDs.
    pub fn serialize(&self) -> String {
        let mut map = Map::new();
        for book in BookType::ALL {
            let (open, filtering) = book.settings_keys();
            let s = self.settings(book);
            map.insert(open.into(), json!(s.open));
            map.insert(filtering.into(), json!(s.filtering));
        }
        let ids = |bits: &[u64], names: &BTreeSet<String>| -> Vec<Value> {
            let builtin = RecipeId::builtin_all().filter(|&id| has(bits, id)).map(|id| id.full_name());
            let packs = names.iter().map(|n| if n.contains(':') { n.clone() } else { format!("minecraft:{n}") });
            builtin.chain(packs).map(Value::String).collect()
        };
        map.insert("recipes".into(), Value::Array(ids(&self.known, &self.pack_known)));
        map.insert("toBeDisplayed".into(), Value::Array(ids(&self.highlight, &self.pack_highlight)));
        Value::Object(map).to_string()
    }

    /// Reads [`RecipeBook::serialize`]'s JSON (`loadUntrusted`): missing
    /// settings are false, and IDs that name no learnable recipe are
    /// dropped. Unreadable text gives the initial book.
    pub fn deserialize(text: &str) -> Self {
        Self::read(text, false)
    }

    /// `keep_unknown`: names that are neither built-in nor an installed
    /// pack's recipe are kept (a LAN guest's copy) instead of dropped with
    /// Java's log line.
    fn read(text: &str, keep_unknown: bool) -> Self {
        let mut book = Self::default();
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) else { return book };
        for b in BookType::ALL {
            let (open, filtering) = b.settings_keys();
            book.settings[b.index()] = TypeSettings {
                open: map.get(open).and_then(Value::as_bool).unwrap_or(false),
                filtering: map.get(filtering).and_then(Value::as_bool).unwrap_or(false),
            };
        }
        for (key, bits, names) in [
            ("recipes", &mut book.known, &mut book.pack_known),
            ("toBeDisplayed", &mut book.highlight, &mut book.pack_highlight),
        ] {
            for name in map.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                match RecipeId::from_name(name) {
                    Some(id) => mark(bits, names, id, true),
                    None if keep_unknown && name.contains(':') => {
                        names.insert(name.strip_prefix("minecraft:").unwrap_or(name).to_string());
                    }
                    None => log::error!(
                        "Tried to load unrecognized recipe: ResourceKey[minecraft:recipe / {name}] removed now."
                    ),
                }
            }
        }
        book
    }
}

impl RecipeId {
    /// What the toast shows (`RecipeToast.addOrUpdate`): the workstation
    /// and the result, if VoxelCraft registers every item of the recipe.
    pub fn toast(self) -> Option<(Item, Stack)> {
        // v1.7 Track 1: a data pack's recipe shows its own; a built-in one
        // a pack broke has none.
        if let Some(a) = active::snapshot(active::RECIPES)
            && (!self.is_builtin() || a.recipes.replaced.contains(self.builtin_name()))
        {
            return a.recipes.toast(self);
        }
        if !self.is_builtin() {
            return None;
        }
        let raw = self.raw();
        let result = super::name_item(raw.result)?;
        let complete = raw
            .slots
            .iter()
            .filter(|&&s| s != u16::MAX)
            .all(|&s| super::alt_slice(s).iter().any(|&n| super::name_item(n).is_some()));
        complete.then(|| (raw.kind.station(), Stack::new(result, raw.count)))
    }
}
