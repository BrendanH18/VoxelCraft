//! The data the selected packs give the running game: their tags, the
//! recipe, loot table and advancement layers over the built-in data, and
//! the reload hooks (Java's `ReloadableServerResources`).
//!
//! One set is active per process, as one server runs at a time; the game
//! installs a world's packs when it opens the world and again on
//! `/reload` or `/datapack`, and resets to the built-in data when it
//! leaves. With only the built-in data installed nothing is held and
//! every loader takes its plain path.
//!
//! An install builds its tables before publishing a single snapshot. A
//! reader can keep that snapshot across a reload without blocking it.
//! Replacing it releases the old data once its last reader is done.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use serde_json::Value;

use super::files::{DataPacks, resolve_tags};
use super::recipes::{Overlay, tagged};
use crate::world::dispense_behavior;

/// A built-in value costs only a borrow. A pack value can outlive the
/// install that supplied it, without keeping the rest of the pack alive.
#[derive(Debug)]
pub enum View<T: ?Sized + 'static> {
    Builtin(&'static T),
    Shared(Arc<T>),
}

impl<T: ?Sized> Clone for View<T> {
    fn clone(&self) -> Self {
        match self {
            Self::Builtin(v) => Self::Builtin(v),
            Self::Shared(v) => Self::Shared(v.clone()),
        }
    }
}

impl<T: ?Sized> std::ops::Deref for View<T> {
    type Target = T;

    fn deref(&self) -> &T {
        match self {
            Self::Builtin(v) => v,
            Self::Shared(v) => v,
        }
    }
}

/// The tag folders the game reads (`tags/<kind>`; v1.8 Track 2: biome tags).
pub const TAG_KINDS: [&str; 9] = [
    "item",
    "block",
    "entity_type",
    "damage_type",
    "worldgen/biome",
    "fluid",
    "block_sound_set",
    "mob_effect",
    "potion",
];

/// One install's data.
pub struct Active {
    pub packs: Arc<DataPacks>,
    /// Resolved tags by kind, then by tag; ids without `minecraft:`.
    tags: BTreeMap<&'static str, BTreeMap<String, Vec<String>>>,
    pub recipes: Overlay,
    /// Loot tables by the game's table name ([`loot_key`]): `None` for a
    /// built-in table a pack's file replaced but failed to parse.
    loot: BTreeMap<String, Option<Value>>,
    /// The advancement tree, when a pack changes it.
    advancements: Option<Arc<crate::advancement::Table>>,
    /// v1.7 Track 2: the packs' loot tables, predicates and item modifiers
    /// for the game's own rolls (blocks, mobs, fishing, gifts).
    pub game_loot: super::game_loot::PackLoot,
    /// v1.8 Track 2: a LAN guest's install holds its host's behaviour tags.
    host_tags: bool,
    /// Criterion predicates expand tags, so even a tag-only install owns
    /// a new set of rules for the built-in tree.
    pub(crate) rules: crate::session::advancements::Rules,
    pub(super) tables: Option<super::game_tags::Tables>,
    pub(crate) tools: Option<crate::content::mining::PackTools>,
    pub(crate) paths: Option<Box<[crate::entity::path::PathType]>>,
    pub(crate) dispense: dispense_behavior::Entries,
    pub(super) sounds: super::sound_sets::Sets,
}

// A single atomic load skips the lock for built-in behaviour even when
// unrelated packs are installed. These bits only ever enable a lookup.
// A racing reader must still check what the snapshot actually contains.
const ANY: u16 = 1;
pub(super) const TAGS: u16 = 2;
pub(crate) const TOOLS: u16 = 4;
pub(crate) const PATHS: u16 = 8;
pub(crate) const DISPENSE: u16 = 16;
pub(super) const SOUNDS: u16 = 32;
pub(crate) const RECIPES: u16 = 64;
pub(crate) const ADVANCEMENTS: u16 = 128;
pub(super) const LOOT: u16 = 256;
static FEATURES: AtomicU16 = AtomicU16::new(0);
static ACTIVE: RwLock<Option<Arc<Active>>> = RwLock::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static HOOKS: Mutex<Vec<fn(&DataPacks)>> = Mutex::new(Vec::new());

/// The installed packs' data, or `None` with only the built-in data.
pub fn active() -> Option<Arc<Active>> {
    snapshot(ANY)
}

/// A snapshot for a lookup that may call other parts of the game.
#[inline]
pub(crate) fn snapshot(feature: u16) -> Option<Arc<Active>> {
    read(feature, |a| Some(a.clone()))
}

/// Only for short, non-reentrant lookups. Copy a value or clone its
/// owner under the lock. Use [`active`] before calling other loaders.
#[inline]
pub(crate) fn read<T>(feature: u16, lookup: impl FnOnce(&Arc<Active>) -> Option<T>) -> Option<T> {
    if FEATURES.load(Ordering::Acquire) & feature == 0 {
        return None;
    }
    let current = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
    lookup(current.as_ref()?)
}

/// Read the version under the same lock as the data for caches of local
/// indices. Zero always identifies the built-in data.
pub(crate) fn versioned() -> (u64, Option<Arc<Active>>) {
    read(ANY, |a| Some((generation(), Some(a.clone())))).unwrap_or((0, None))
}

/// A quick invalidation check between ticks. Zero, as in [`versioned`],
/// denotes the built-in data, even after returning from a pack.
pub(crate) fn changed_since(version: u64) -> bool {
    if version == 0 { FEATURES.load(Ordering::Acquire) != 0 } else { generation() != version }
}

/// Counts installs, so caches built from the data know to rebuild.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Registers a function every install calls with the new packs (Java's
/// reload listeners): the function library and predicate registries read
/// their folders with [`DataPacks::files`] here.
pub fn on_reload(hook: fn(&DataPacks)) {
    let mut hooks = HOOKS.lock().unwrap_or_else(|e| e.into_inner());
    if !hooks.contains(&hook) {
        hooks.push(hook);
    }
}

/// Makes `packs` the game's data and runs the reload hooks.
pub fn install(packs: Arc<DataPacks>) {
    install_checked(packs, None);
}

pub(super) fn install_checked(packs: Arc<DataPacks>, checked: Option<Arc<crate::loot_data::Registries>>) {
    let active = Active::build(packs.clone(), checked);
    put(active);
    let hooks = HOOKS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for hook in hooks {
        hook(&packs);
    }
}

fn put(mut active: Active) {
    let mut features = 0;
    let next = (!active.is_plain()).then(|| {
        active.tables = super::game_tags::Tables::build(&active);
        active.tools = crate::content::mining::PackTools::for_packs(&active);
        active.paths = crate::entity::path::pack_types(&active);
        features = ANY;
        for (flag, enabled) in [
            (TAGS, active.tables.is_some()),
            (TOOLS, active.tools.is_some()),
            (PATHS, active.paths.is_some()),
            (DISPENSE, !active.dispense.is_empty()),
            (SOUNDS, !active.sounds.is_empty()),
            (RECIPES, !active.recipes.is_empty()),
            (ADVANCEMENTS, active.advancements.is_some()),
            (LOOT, !active.game_loot.is_empty()),
        ] {
            if enabled {
                features |= flag;
            }
        }
        Arc::new(active)
    });
    let mut current = ACTIVE.write().unwrap_or_else(|e| e.into_inner());
    let previous = std::mem::replace(&mut *current, next);
    FEATURES.store(features, Ordering::Release);
    GENERATION.fetch_add(1, Ordering::AcqRel);
    drop(current);
    drop(previous);
}

/// v1.7 Track 1: what a LAN guest needs of the installed packs (LAN tags
/// 15 and 16): the recipe files with the item tags their ingredients name,
/// and the advancement files, each `[id, text, above vanilla]`. Empty
/// lists with the built-in data alone.
pub fn lan_payload() -> (Value, Value) {
    let active = active();
    let files = |folder: &str| -> Value {
        let Some(a) = &active else { return Value::Array(Vec::new()) };
        a.packs
            .layered(folder)
            .into_iter()
            .map(|(id, bytes, above)| serde_json::json!([id, String::from_utf8_lossy(&bytes), above]))
            .collect()
    };
    let tags = |kind: &str| {
        active.as_ref().map_or_else(|| Value::Object(Default::default()), |a| serde_json::json!(a.tags[kind]))
    };
    (
        serde_json::json!({"files": files("recipe"), "tags": tags("item"), "potion_tags": tags("potion")}),
        serde_json::json!({"files": files("advancement")}),
    )
}

/// v1.8 Track 2: what a LAN guest needs of the installed packs' tags (LAN
/// tag 22): every tag the game's behaviour reads
/// ([`super::game_tags::read_tags`]) that the packs resolve otherwise than
/// the built-in data, by kind, as `{kind: {tag: [ids]}}`. The guest digs,
/// harvests and judges blocks, items, mobs and biomes by them as its host
/// does. Empty with the built-in data alone.
pub fn lan_tags_payload() -> Value {
    let mut out = serde_json::Map::new();
    if let Some(a) = active() {
        for (kind, tag) in super::game_tags::read_tags() {
            if a.tag_unchanged(kind, tag) {
                continue;
            }
            let ids = a.tag(kind, tag).unwrap_or(&[]);
            let by_kind = out.entry(kind).or_insert_with(|| Value::Object(Default::default()));
            by_kind[tag] = serde_json::json!(ids);
        }
    }
    Value::Object(out)
}

/// v1.7 Track 1: a LAN guest's copy of its host's pack recipes and
/// advancements, as [`lan_payload`] gives them (v1.8 Track 2: and the
/// behaviour tags of [`lan_tags_payload`]).
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub recipes: Vec<(String, Vec<u8>, bool)>,
    pub item_tags: BTreeMap<String, Vec<String>>,
    pub potion_tags: BTreeMap<String, Vec<String>>,
    pub advancements: Vec<(String, Vec<u8>, bool)>,
    /// The host's behaviour tags that differ from the built-in data.
    pub tags: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// v1.9 Track 7: the host's changed block sound sets (LAN tag 42),
    /// as [`super::sound_sets::lan_payload`] gives them.
    pub sound_sets: Value,
}

impl Remote {
    fn files(v: &Value) -> Vec<(String, Vec<u8>, bool)> {
        v["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some((f[0].as_str()?.to_string(), f[1].as_str()?.as_bytes().to_vec(), f[2].as_bool().unwrap_or(true)))
            })
            .collect()
    }

    /// Takes the recipe half of [`lan_payload`].
    pub fn set_recipes(&mut self, v: &Value) {
        self.recipes = Self::files(v);
        self.item_tags = serde_json::from_value(v["tags"].clone()).unwrap_or_default();
        self.potion_tags = serde_json::from_value(v["potion_tags"].clone()).unwrap_or_default();
    }

    /// Takes the advancement half of [`lan_payload`].
    pub fn set_advancements(&mut self, v: &Value) {
        self.advancements = Self::files(v);
    }

    /// Takes [`lan_tags_payload`]; kinds and tags the game doesn't read
    /// are dropped.
    pub fn set_tags(&mut self, v: &Value) {
        let read = super::game_tags::read_tags();
        let mut tags: BTreeMap<String, BTreeMap<String, Vec<String>>> =
            serde_json::from_value(v.clone()).unwrap_or_default();
        for (kind, by_tag) in &mut tags {
            by_tag.retain(|tag, _| read.iter().any(|(k, t)| k == kind && t == tag));
        }
        tags.retain(|_, by_tag| !by_tag.is_empty());
        self.tags = tags;
    }

    /// Makes this the guest's data: the built-in data with the host's
    /// recipe and advancement layers over it. No reload hooks run (the
    /// host runs functions and loot).
    pub fn install(&self) {
        let mut active = Active::build(Arc::new(DataPacks::vanilla()), None);
        let recipes = tagged::with_changed_tags(self.recipes.clone(), &self.item_tags);
        active.recipes = Overlay::build_in(&recipes, &self.item_tags, &self.potion_tags, None);
        for (kind, by_tag) in &self.tags {
            if let Some(resolved) = active.tags.get_mut(kind.as_str()) {
                for (tag, ids) in by_tag {
                    resolved.insert(tag.clone(), ids.clone());
                    active.host_tags = true;
                }
            }
        }
        for (id, _, above) in &self.advancements {
            if let Some(path) = id.strip_prefix("minecraft:recipes/")
                && *above
                && crate::advancement::recipe_advancements().contains(path)
            {
                active.recipes.replaced_advancements.insert(path.to_string());
            }
        }
        active.advancements = (!self.advancements.is_empty())
            .then(|| Arc::new(crate::advancement::Table::with_packs(&self.advancements)));
        active.sounds = super::sound_sets::from_lan_payload(&self.sound_sets);
        put(active);
    }
}

/// Back to the built-in data alone (leaving a world).
pub fn reset() {
    install(Arc::new(DataPacks::vanilla()));
}

/// Whether an element id exists for a tag kind, so a required entry naming
/// something else fails the tag. VoxelCraft has no entity type or damage
/// type registry to check, so those accept any valid id.
fn exists(kind: &str, id: &str) -> bool {
    let Some(bare) = id.strip_prefix("minecraft:") else {
        return match kind {
            // v1.13 Track 8: the mods' own.
            "item" => crate::mods::content::find_item(id).is_some(),
            "block" => crate::mods::content::find_block(id).is_some(),
            _ => kind == "entity_type" || kind == "damage_type",
        };
    };
    match kind {
        "item" => crate::java_registry::registry_names()["items"].get(bare).is_some(),
        "block" => crate::java_registry::registry_names()["blocks"].get(bare).is_some(),
        "potion" => crate::potion::Potion::from_id(bare).is_some(),
        _ => true,
    }
}

/// The built-in tags as the vanilla pack alone resolves them (bare ids),
/// resolved once.
pub(super) fn vanilla_tags() -> &'static BTreeMap<&'static str, BTreeMap<String, Vec<String>>> {
    static VANILLA: std::sync::OnceLock<BTreeMap<&'static str, BTreeMap<String, Vec<String>>>> =
        std::sync::OnceLock::new();
    VANILLA.get_or_init(|| resolve_kinds(&DataPacks::vanilla()))
}

/// A built-in tag as the vanilla pack alone resolves it (ids without
/// `minecraft:`), as [`Active::tag`] gives a pack's.
pub fn builtin_tag(kind: &str, tag: &str) -> Option<&'static [String]> {
    let tag = super::bare(tag.trim_start_matches('#'));
    vanilla_tags().get(kind)?.get(tag).map(Vec::as_slice)
}

/// Every tag folder of `packs` resolved, ids without `minecraft:`.
fn resolve_kinds(packs: &DataPacks) -> BTreeMap<&'static str, BTreeMap<String, Vec<String>>> {
    TAG_KINDS.into_iter().map(|kind| (kind, resolve_kind(packs, kind))).collect()
}

fn resolve_kind(packs: &DataPacks, kind: &str) -> BTreeMap<String, Vec<String>> {
    let raw = packs.tags(&format!("tags/{kind}"));
    resolve_tags(&raw, |id| exists(kind, id))
        .into_iter()
        .map(|(tag, ids)| (super::bare(&tag).to_string(), ids.iter().map(|i| super::bare(i).to_string()).collect()))
        .collect()
}

/// Validate the overlays against the candidate's tags, never the current
/// world's. A malformed higher-priority file would otherwise erase its
/// built-in recipe, advancement or chest table at install time.
pub(super) fn check_overlays(packs: &DataPacks, problems: &mut Vec<String>) {
    let recipes = packs.files("recipe");
    if !recipes.is_empty() {
        let items = resolve_kind(packs, "item");
        let potions = resolve_kind(packs, "potion");
        for (id, bytes) in recipes {
            if let Err(e) = super::recipes::parse_in(&id, &bytes, &items, &potions, Some(packs)) {
                problems.push(format!("recipe {id}: {e}"));
            }
        }
    }
    for (id, bytes) in packs.files("advancement") {
        // The built-in translations affect display text only.
        match normalize_advancement(&bytes, &serde_json::Map::new()) {
            Err(e) => problems.push(format!("advancement {id}: {e}")),
            Ok(v)
                if v.get("display").is_some()
                    && v.get("parent").is_some() == v["display"].get("background").is_some() =>
            {
                problems.push(format!("advancement {id}: Only visible roots require and allow a background"));
            }
            Ok(v) => {
                for criterion in v["criteria"].as_object().into_iter().flat_map(|cs| cs.values()) {
                    if let Some(trigger) = criterion["trigger"].as_str()
                        && !known_trigger(super::bare(trigger))
                    {
                        problems.push(format!("advancement {id}: Unknown criterion trigger {trigger}"));
                    }
                }
            }
        }
    }
    for (id, bytes) in packs.files("loot_table") {
        // The typed command registries report syntax errors. The
        // structure loot reader also checks the shape and entry weights.
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes)
            && let Err(e) = check_loot_table(&v)
        {
            problems.push(format!("loot_table {id}: {e}"));
        }
    }
}

/// The 26.4 trigger registry also has six criteria outside the events
/// consumed by the built-in advancement tree. A data pack may use them.
fn known_trigger(id: &str) -> bool {
    matches!(id, "any_block_use" | "default_block_use" | "impossible" | "tick" | "used_ender_eye" | "voluntary_exile")
        || crate::session::events::Trigger::ALL.iter().any(|trigger| trigger.id() == id)
}

/// The game's table name for a loot table id: `minecraft:chests/x` is
/// `x`, other `minecraft:` tables keep their folder, and other namespaces
/// keep theirs (`ns:path`).
pub fn loot_key(id: &str) -> String {
    let path = match id.split_once(':') {
        Some(("minecraft", path)) => path,
        Some(_) => return id.to_string(),
        None => id,
    };
    path.strip_prefix("chests/").unwrap_or(path).to_string()
}

/// Checks a loot table's shape (`LootTable.DIRECT_CODEC` as far as the
/// game reads it): pools of weighted entries.
pub fn check_loot_table(v: &Value) -> Result<(), String> {
    let o = v.as_object().ok_or_else(|| format!("Not a JSON object: {v}"))?;
    let Some(pools) = o.get("pools") else { return Ok(()) };
    for pool in pools.as_array().ok_or("pools is not a list")? {
        let pool = pool.as_object().ok_or_else(|| format!("Not a JSON object: {pool}"))?;
        pool.get("rolls").ok_or("No key rolls in MapLike")?;
        let entries = pool.get("entries").and_then(Value::as_array).ok_or("No key entries in MapLike")?;
        for entry in entries {
            let kind = entry.get("type").and_then(Value::as_str).ok_or("No key type in MapLike")?;
            if let Some(w) = entry.get("weight") {
                // UniformContainerBase reads a signed int. An entry can
                // become eligible only with sufficient luck and quality.
                w.as_i64().and_then(|w| i32::try_from(w).ok()).ok_or_else(|| format!("Invalid weight {w}"))?;
            }
            let kind = super::bare(kind);
            if !["item", "tag", "loot_table", "empty", "dynamic", "alternatives", "group", "sequence", "slots"]
                .contains(&kind)
            {
                return Err(format!(
                    "Unknown registry key in ResourceKey[minecraft:root / minecraft:loot_pool_entry_type]: minecraft:{kind}"
                ));
            }
        }
    }
    Ok(())
}

impl Active {
    fn build(packs: Arc<DataPacks>, checked: Option<Arc<crate::loot_data::Registries>>) -> Self {
        let tags = resolve_kinds(&packs);
        let files = tagged::with_changed_tags(packs.layered("recipe"), &tags["item"]);
        let mut recipes = Overlay::build_in(&files, &tags["item"], &tags["potion"], Some(&packs));
        let mut loot = BTreeMap::new();
        for (id, bytes, above) in packs.layered("loot_table") {
            let key = loot_key(&id);
            let builtin = crate::world::loot::builtin_table(&key);
            if builtin && !above {
                continue;
            }
            let parsed = serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()).and_then(|v| {
                check_loot_table(&v)?;
                Ok(v)
            });
            match parsed {
                Ok(v) => {
                    loot.insert(key, Some(v));
                }
                Err(e) => {
                    log::error!("Couldn't parse data file '{id}' from '{}': {e}", data_path(&id, "loot_table"));
                    if builtin {
                        loot.insert(key, None);
                    }
                }
            }
        }
        let advancement_files = packs.layered("advancement");
        // v1.7 Track 1: a built-in recipe advancement a pack above the
        // vanilla pack replaced (or broke) takes its unlock rules with it.
        for (id, _, above) in &advancement_files {
            if let Some(path) = id.strip_prefix("minecraft:recipes/")
                && *above
                && crate::advancement::recipe_advancements().contains(path)
            {
                recipes.replaced_advancements.insert(path.to_string());
            }
        }
        let advancements = (!advancement_files.is_empty())
            .then(|| Arc::new(crate::advancement::Table::with_packs(&advancement_files)));
        // A file below vanilla can be shadowed by a built-in drop table,
        // so only share when the selection has the same lookup order.
        let game_loot = match checked {
            Some(loot) if packs.vanilla_index().is_none_or(|i| i == 0) => {
                super::game_loot::PackLoot::from_checked(loot)
            }
            _ => super::game_loot::PackLoot::build(&packs),
        };
        let dispense = dispense_behavior::build(&packs);
        let sounds = super::sound_sets::build(&packs);
        Self {
            packs,
            tags,
            recipes,
            loot,
            advancements,
            game_loot,
            host_tags: false,
            rules: Default::default(),
            tables: None,
            tools: None,
            paths: None,
            dispense,
            sounds,
        }
    }

    /// Nothing differs from the built-in data.
    fn is_plain(&self) -> bool {
        self.packs.is_vanilla()
            && !self.host_tags
            && self.recipes.is_empty()
            && self.loot.is_empty()
            && self.advancements.is_none()
            && self.game_loot.is_empty()
            && self.sounds.is_empty()
            && self.dispense.is_empty()
    }

    /// v1.7 Track 2: whether the packs leave a tag as the built-in data
    /// resolves it (so the game's own table for it stands).
    pub fn tag_unchanged(&self, kind: &str, tag: &str) -> bool {
        let tag = super::bare(tag.trim_start_matches('#'));
        let ours = self.tags.get(kind).and_then(|m| m.get(tag));
        let builtin = vanilla_tags().get(kind).and_then(|m| m.get(tag));
        ours == builtin
    }

    /// A resolved tag (`item`, `block`, `entity_type`, `damage_type`), ids
    /// without `minecraft:`; the tag may have it or a `#`.
    pub fn tag(&self, kind: &str, tag: &str) -> Option<&[String]> {
        let tag = super::bare(tag.trim_start_matches('#'));
        self.tags.get(kind)?.get(tag).map(Vec::as_slice)
    }

    /// Every tag of a kind.
    pub fn tag_names<'a>(&'a self, kind: &str) -> impl Iterator<Item = &'a str> + use<'a> {
        self.tags.get(kind).into_iter().flat_map(|m| m.keys()).map(String::as_str)
    }

    /// A pack's loot table for a game table name: `Some(None)` when a
    /// pack removed it, `None` when the built-in table stands.
    pub fn loot_table(&self, key: &str) -> Option<Option<&Value>> {
        self.loot.get(key).map(Option::as_ref)
    }

    pub fn advancements(&self) -> Option<&crate::advancement::Table> {
        self.advancements.as_deref()
    }

    pub(crate) fn tree(&self) -> Option<Arc<crate::advancement::Table>> {
        self.advancements.clone()
    }
}

/// `data/<ns>/<folder>/<path>.json` for a log line.
pub fn data_path(id: &str, folder: &str) -> String {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    format!("{ns}:{folder}/{path}.json")
}

/// The game's built-in tags as the vanilla pack's tag files: Java 26.3's
/// block, entity type and item tags (`commands/tags.json`) and the tags advancement criteria name
/// (`item`, `entity_type`, `block`, `damage_type`), by kind and tag, with
/// namespaced values (`minecraft:x`, `#minecraft:y`).
pub fn builtin_tags() -> BTreeMap<&'static str, BTreeMap<String, Vec<String>>> {
    let mut out: BTreeMap<&'static str, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let mut add = |kind: &'static str, tag: &str, values: Vec<String>| {
        let list = out.entry(kind).or_default().entry(tag.to_string()).or_default();
        for v in values {
            if !list.contains(&v) {
                list.push(v);
            }
        }
    };
    let namespaced = |v: &str| match v.strip_prefix('#') {
        Some(t) => format!("#minecraft:{}", super::bare(t)),
        None => format!("minecraft:{}", super::bare(v)),
    };
    // 26.4's five potion tags. The order for a random potion is the
    // same one used for a fletcher's offer.
    for tag in ["douses_fire", "extinguishes_entities", "hurts_water_sensitive_entities", "rehydrates_axolotls"] {
        add("potion", tag, vec![namespaced("water")]);
    }
    add(
        "potion",
        "tradeable",
        crate::entity::villager::trades::TRADEABLE_POTIONS.iter().map(|p| namespaced(p)).collect(),
    );
    // v1.7 Track 2: block tags too, so a pack adds to `#mineable/pickaxe`.
    // v1.9 Track 7: fluid tags too (`#swimmable`).
    for kind in ["block", "entity_type", "item", "worldgen/biome", "fluid", "block_sound_set"] {
        for tag in crate::commands::tags::builtin_names(kind) {
            let values = crate::commands::tags::builtin_values(kind, tag).iter().map(|v| namespaced(v)).collect();
            add(kind, tag, values);
        }
    }
    for kind in TAG_KINDS {
        for (tag, values) in crate::advancement::builtin_tags(kind) {
            add(kind, &tag, values.iter().map(|v| namespaced(v)).collect());
        }
    }
    out
}

/// An advancement file in `advancements.json`'s shape (as
/// `tools/extract_java_advancements.py` writes it): `minecraft:` taken off
/// the parent and icon, default requirements (every criterion), display
/// defaults (`show_toast`, `announce_to_chat` true, `frame` task) and text
/// components as plain text. A `translate` key of a built-in advancement's
/// title or description (`advancements.story.root.title`) reads as that
/// text; other keys read as their `fallback` or the key itself.
pub fn normalize_advancement(bytes: &[u8], vanilla: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or_else(|| format!("Not a JSON object: {v}"))?;
    let criteria = o.get("criteria").and_then(Value::as_object).ok_or("No key criteria in MapLike")?;
    if criteria.is_empty() {
        return Err("Advancement criteria cannot be empty".into());
    }
    for (name, c) in criteria {
        let c = c.as_object().ok_or_else(|| format!("{name}: Not a JSON object: {c}"))?;
        let trigger =
            c.get("trigger").and_then(Value::as_str).ok_or_else(|| format!("{name}: No key trigger in MapLike"))?;
        super::files::full_id(trigger).ok_or_else(|| format!("{name}: Not a valid resource location: {trigger}"))?;
        if let Some(cond) = c.get("conditions")
            && !cond.is_object()
        {
            return Err(format!("{name}: Not a JSON object: {cond}"));
        }
    }
    let mut out = serde_json::Map::new();
    out.insert("criteria".into(), Value::Object(criteria.clone()));
    let requirements = match o.get("requirements") {
        None => Value::Array(criteria.keys().map(|c| serde_json::json!([c])).collect()),
        Some(r) => {
            let groups = r.as_array().ok_or("requirements is not a list")?;
            let mut used = std::collections::BTreeSet::new();
            for g in groups {
                let names = g.as_array().ok_or("requirements group is not a list")?;
                if names.is_empty() {
                    return Err("Requirement entry cannot be empty".into());
                }
                for n in names {
                    let n = n.as_str().ok_or("requirement is not a string")?;
                    used.insert(n);
                }
            }
            if used.len() != criteria.len() || criteria.keys().any(|n| !used.contains(n.as_str())) {
                return Err("Advancement completion requirements did not exactly match specified criteria".into());
            }
            r.clone()
        }
    };
    out.insert("requirements".into(), requirements);
    if let Some(parent) = o.get("parent") {
        let parent = parent.as_str().ok_or("parent is not a string")?;
        let full = super::files::full_id(parent).ok_or_else(|| format!("Not a valid resource location: {parent}"))?;
        out.insert("parent".into(), Value::String(super::bare(&full).to_string()));
    }
    if let Some(rewards) = o.get("rewards") {
        if !rewards.is_object() {
            return Err(format!("Not a JSON object: {rewards}"));
        }
        // v1.7 Track 1: `AdvancementRewards.CODEC`.
        crate::advancement::Rewards::parse(rewards)?;
        out.insert("rewards".into(), rewards.clone());
    }
    if let Some(d) = o.get("display") {
        out.insert("display".into(), display(d, vanilla)?);
    }
    Ok(Value::Object(out))
}

fn display(d: &Value, vanilla: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let d = d.as_object().ok_or_else(|| format!("Not a JSON object: {d}"))?;
    let icon = d.get("icon").and_then(Value::as_object).ok_or("No key icon in MapLike")?;
    let icon_id = icon.get("id").and_then(Value::as_str).ok_or("No key id in MapLike")?;
    let full = super::files::full_id(icon_id).ok_or_else(|| format!("Not a valid resource location: {icon_id}"))?;
    if !exists("item", &full) {
        return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:item]: {full}"));
    }
    let text = |key: &str| -> Result<String, String> {
        let v = d.get(key).ok_or_else(|| format!("No key {key} in MapLike"))?;
        if let Some(k) = v.get("translate").and_then(Value::as_str)
            && v.get("fallback").is_none()
            && let Some(found) = vanilla_text(k, vanilla)
        {
            return Ok(found);
        }
        super::format::component_text(v, 0)
    };
    let flag = |key: &str, default: bool| -> Result<bool, String> {
        match d.get(key) {
            None => Ok(default),
            Some(b) => b.as_bool().ok_or_else(|| format!("Not a boolean: {b}")),
        }
    };
    let frame = match d.get("frame").map(|f| f.as_str()) {
        None => "task",
        Some(Some(f @ ("task" | "goal" | "challenge"))) => f,
        Some(f) => return Err(format!("Unknown element name:{}", f.unwrap_or_default())),
    };
    let mut out = serde_json::json!({
        "icon": super::bare(&full),
        "title": text("title")?,
        "description": text("description")?,
        "frame": frame,
        "toast": flag("show_toast", true)?,
        "announce": flag("announce_to_chat", true)?,
        "hidden": flag("hidden", false)?,
    });
    if let Some(c) = icon.get("components") {
        out["icon_components"] = c.clone();
    }
    if let Some(b) = d.get("background") {
        let b = b.as_str().ok_or("background is not a string")?;
        out["background"] = Value::String(super::bare(b).to_string());
    }
    Ok(out)
}

/// `advancements.<tab>.<name>.title` / `.description` of a built-in
/// advancement, as its text.
fn vanilla_text(key: &str, vanilla: &serde_json::Map<String, Value>) -> Option<String> {
    let rest = key.strip_prefix("advancements.")?;
    let (name, field) = rest.rsplit_once('.')?;
    if field != "title" && field != "description" {
        return None;
    }
    let (tab, path) = name.split_once('.')?;
    let id = format!("{tab}/{path}");
    vanilla.get(&id)?["display"][field].as_str().map(str::to_string)
}
