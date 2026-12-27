//! Java 26.3's advancements (DEF-01, v1.4): the tree from
//! `advancements.json` (`tools/extract_java_advancements.py`) and one
//! player's progress. Recipe advancements stay in `crafting::book`.
//!
//! The trigger rules that grant criteria are in `session::advancements`;
//! the screen and toasts only read [`all`] and [`Progress`].

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::{Value, json};

use crate::datapack::active::{self, View};
use crate::item::Item;

/// An index into [`all`]. Not saved: saves use [`Advancement::key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AdvancementId(pub u16);

/// `AdvancementType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Task,
    Goal,
    Challenge,
}

#[derive(Debug)]
pub struct Criterion {
    /// Java's criterion name, as saved (`minecraft:blaze`, `iron_tools`).
    pub name: String,
    /// The trigger's id without its namespace (`player_killed_entity`).
    pub trigger: String,
    /// The trigger instance's conditions, as Java's data file has them.
    pub conditions: Value,
}

#[derive(Debug)]
pub struct Advancement {
    /// Java's id without its namespace (`story/mine_stone`).
    pub key: String,
    pub parent: Option<AdvancementId>,
    pub icon: Option<Item>,
    /// The icon's data components (a banner's patterns), else null.
    pub icon_components: Value,
    pub title: String,
    pub description: String,
    pub frame: Frame,
    pub toast: bool,
    pub announce: bool,
    pub hidden: bool,
    /// A root's background texture id (`block/stone` style), for its tab.
    pub background: Option<String>,
    pub criteria: Vec<Criterion>,
    /// `AdvancementRequirements`: every group needs one of its criteria.
    pub requirements: Vec<Vec<usize>>,
    /// `AdvancementRewards.experience`.
    pub experience: u32,
    /// v1.7 Track 1: the other `AdvancementRewards`.
    pub rewards: Rewards,
}

/// `AdvancementRewards` besides experience: loot tables to roll, recipes to
/// teach and a function to run (ids with their namespaces).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rewards {
    pub loot: Vec<String>,
    pub recipes: Vec<String>,
    pub function: Option<String>,
}

impl Rewards {
    /// `rewards` as Java's codec reads it (`loot` a list of loot table
    /// ids or one, `recipes` a list of recipe ids, `function` an id); ids
    /// get `minecraft:` when they have no namespace.
    pub fn parse(v: &Value) -> Result<Self, String> {
        let full = |id: &str| -> Result<String, String> {
            crate::datapack::files::full_id(id).ok_or_else(|| format!("Not a valid resource location: {id}"))
        };
        let list = |key: &str| -> Result<Vec<String>, String> {
            match v.get(key) {
                None => Ok(Vec::new()),
                Some(Value::String(one)) if key == "loot" => Ok(vec![full(one)?]),
                Some(Value::Array(l)) => {
                    l.iter().map(|e| full(e.as_str().ok_or_else(|| format!("Not a string: {e}"))?)).collect()
                }
                Some(other) => Err(format!("Not a list: {other}")),
            }
        };
        let function = match v.get("function") {
            None => None,
            Some(f) => Some(full(f.as_str().ok_or_else(|| format!("Not a string: {f}"))?)?),
        };
        if let Some(x) = v.get("experience")
            && !x.is_i64()
        {
            return Err(format!("Not a number: {x}"));
        }
        Ok(Self { loot: list("loot")?, recipes: list("recipes")?, function })
    }

    /// Whether the game has to give these (loot or a function).
    pub fn needs_server(&self) -> bool {
        !self.loot.is_empty() || self.function.is_some()
    }
}

/// The advancement tree (`AdvancementTree`): the built-in one, or the one
/// the data packs make (`datapack::active`).
#[derive(Debug)]
pub struct Table {
    list: Vec<Advancement>,
    key: usize,
    // Client views are owned by this tree, including while a reader
    // finishes preparing one after another tree has been installed.
    views: Mutex<BTreeMap<usize, Arc<dyn std::any::Any + Send + Sync>>>,
}

/// The built-in tree's data (`advancements.json`). v1.9 Track 3: Java
/// 26.4's changed advancements (`26.4/advancements.json`, an overlay of
/// whole entries and the tags they name) replace 26.3's.
fn vanilla_data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut data: Value = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/advancements.min.json")))
            .expect("advancements.json");
        let overlay: Value =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/advancements_26_4.min.json")))
                .expect("26.4 advancements.json");
        for (key, entry) in overlay["advancements"].as_object().expect("advancements") {
            data["advancements"][key] = entry.clone();
        }
        for (kind, tags) in overlay["tags"].as_object().into_iter().flatten() {
            for (tag, values) in tags.as_object().into_iter().flatten() {
                data["tags"][kind][tag] = values.clone();
            }
        }
        adventuring_time_26_4(&mut data);
        data
    })
}

/// v1.9 Track 5: Java 26.4's Adventuring Time, which adds the ice caves to
/// 26.3's biomes (`tests/fixtures/java/26.4/ice_caves.json`).
fn adventuring_time_26_4(data: &mut Value) {
    let ice: Value =
        serde_json::from_str(include_str!("../tests/fixtures/java/26.4/ice_caves.json")).expect("ice_caves.json");
    let new = &ice["adventuring_time"];
    let Some(old) = data["advancements"].get_mut("adventure/adventuring_time") else { return };
    old["criteria"] = new["criteria"].clone();
    old["requirements"] = new["requirements"].clone();
}

pub(crate) fn builtin() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| Table::build(vanilla_data()["advancements"].as_object().expect("advancements")))
}

impl std::ops::Deref for Table {
    type Target = [Advancement];

    fn deref(&self) -> &[Advancement] {
        &self.list
    }
}

/// A tree's identity is independent of its allocation address. A view
/// storing [`AdvancementId`]s must rebuild if this changes.
pub fn tree_key() -> usize {
    all().key
}

/// Holds the built-in value and identifies the corresponding view in a
/// pack tree. Only the built-in value lives for the process's lifetime.
pub type PerTree<T> = OnceLock<T>;

/// Build from one immutable tree, even if a reload races the builder.
/// A cache miss never holds a lock while calling client code. The tree
/// owns the result, so store derived values without a handle back to it.
pub fn per_tree<T: Send + Sync + 'static>(
    cell: &'static PerTree<T>,
    build: impl FnOnce(&[Advancement]) -> T,
) -> View<T> {
    let tree = all();
    if let View::Builtin(table) = tree {
        return View::Builtin(cell.get_or_init(|| build(table)));
    }
    // The cell is a unique, permanent static, never a recycled tree address.
    let slot = std::ptr::from_ref(cell) as usize;
    let views = || tree.views.lock().unwrap_or_else(|e| e.into_inner());
    let cached = views().get(&slot).cloned();
    let view = cached.unwrap_or_else(|| {
        let new = Arc::new(build(&tree));
        // If another builder won, drop our value after releasing the lock.
        let mut guard = views();
        guard.entry(slot).or_insert_with(|| new.clone()).clone()
    });
    View::Shared(view.downcast::<T>().expect("one view type per static cell"))
}

/// The tags the built-in advancement criteria name, resolved, for the
/// vanilla pack's tag files: `kind` is `item`, `entity_type`, `block` or
/// `damage_type`.
pub fn builtin_tags(kind: &str) -> Vec<(String, Vec<String>)> {
    vanilla_data()["tags"][kind]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(tag, l)| {
            (tag.clone(), l.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect())
        })
        .collect()
}

impl Table {
    /// Resolve an id within this snapshot. Its indices can be used with
    /// this same table even after another install has become current.
    pub fn by_key(&self, key: &str) -> Option<AdvancementId> {
        let key = key.trim_start_matches("minecraft:");
        self.binary_search_by(|a| a.key.as_str().cmp(key)).ok().map(|i| AdvancementId(i as u16))
    }

    /// The tree from `advancements.json`-shaped entries by key (ordered).
    /// Every parent must be among them.
    fn build(map: &serde_json::Map<String, Value>) -> Self {
        let ids: BTreeMap<&str, AdvancementId> =
            map.keys().enumerate().map(|(i, k)| (k.as_str(), AdvancementId(i as u16))).collect();
        let names = &crate::java_registry::registry_names()["items"];
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let list = map
            .iter()
            .map(|(key, v)| {
                let d = &v["display"];
                let icon = d["icon"].as_str().unwrap_or_default();
                let criteria: Vec<Criterion> = v["criteria"]
                    .as_object()
                    .expect("criteria")
                    .iter()
                    .map(|(name, c)| Criterion {
                        name: name.clone(),
                        trigger: text(&c["trigger"]).trim_start_matches("minecraft:").to_string(),
                        conditions: c["conditions"].clone(),
                    })
                    .collect();
                let index = |n: &Value| criteria.iter().position(|c| Some(c.name.as_str()) == n.as_str());
                Advancement {
                    key: key.clone(),
                    parent: v["parent"].as_str().map(|p| ids[p]),
                    icon: crate::java_registry::item(icon, names[icon].as_str().unwrap_or(icon)),
                    icon_components: d["icon_components"].clone(),
                    title: text(&d["title"]),
                    description: text(&d["description"]),
                    frame: match d["frame"].as_str() {
                        Some("goal") => Frame::Goal,
                        Some("challenge") => Frame::Challenge,
                        _ => Frame::Task,
                    },
                    toast: d["toast"] == true,
                    announce: d["announce"] == true,
                    hidden: d["hidden"] == true,
                    background: d["background"].as_str().map(str::to_string),
                    requirements: v["requirements"]
                        .as_array()
                        .expect("requirements")
                        .iter()
                        .map(|g| g.as_array().expect("group").iter().filter_map(index).collect())
                        .collect(),
                    criteria,
                    experience: v["rewards"]["experience"].as_u64().unwrap_or(0) as u32,
                    rewards: Rewards::parse(&v["rewards"]).unwrap_or_default(),
                }
            })
            .collect();
        static NEXT_KEY: AtomicUsize = AtomicUsize::new(1);
        Table { list, key: NEXT_KEY.fetch_add(1, Ordering::Relaxed), views: Mutex::default() }
    }

    /// The built-in tree with data packs' `advancement` files over it
    /// (`(id, bytes, above the vanilla pack)`, [`crate::datapack::DataPacks::layered`]):
    /// a file replaces the built-in advancement of its id, adds a new one,
    /// or, failing to parse, leaves its id out (`ServerAdvancementManager`);
    /// advancements whose parent is missing are left out
    /// (`AdvancementTree.addAll`). v1.7 Track 1: recipe advancements
    /// (`recipes/…`) join the tree too: Java's own stay with the recipe
    /// book's unlock rules, so a pack's file replaces one only from above
    /// the vanilla pack, and `minecraft:recipes/root` (criterion
    /// `impossible`) is there for them to hang from.
    pub fn with_packs(files: &[(String, Vec<u8>, bool)]) -> Self {
        let vanilla = vanilla_data()["advancements"].as_object().expect("advancements");
        let mut map = vanilla.clone();
        let builtin_recipe_advancement =
            |key: &str| key == "recipes/root" || recipe_advancements().contains(key.trim_start_matches("recipes/"));
        let mut recipes_root = false;
        for (id, bytes, above) in files {
            let key = id.strip_prefix("minecraft:").unwrap_or(id);
            let builtin = vanilla.contains_key(key)
                || (id.starts_with("minecraft:recipes/") && builtin_recipe_advancement(key))
                || key == "recipes/root";
            if builtin && !above {
                if key.starts_with("recipes/") {
                    recipes_root = true;
                }
                continue;
            }
            match crate::datapack::active::normalize_advancement(bytes, vanilla) {
                Ok(v) => {
                    map.insert(key.to_string(), v);
                }
                Err(e) => {
                    log::error!(
                        "Couldn't parse data file '{id}' from '{}': {e}",
                        crate::datapack::active::data_path(id, "advancement")
                    );
                    map.remove(key);
                }
            }
        }
        // Java's `recipes/root`, when a recipe advancement hangs from it.
        recipes_root |= map.values().any(|v| v["parent"] == "recipes/root");
        if recipes_root && !map.contains_key("recipes/root") {
            map.insert(
                "recipes/root".into(),
                json!({"criteria":{"impossible":{"trigger":"minecraft:impossible"}},"requirements":[["impossible"]]}),
            );
        }
        // Leave out advancements whose parent is missing, or which are
        // their own ancestors, until none are.
        loop {
            let broken: Vec<String> = map
                .iter()
                .filter(|(key, _)| {
                    let mut at = key.as_str();
                    for _ in 0..=map.len() {
                        match map.get(at).and_then(|v| v["parent"].as_str()) {
                            None => return !map.contains_key(at),
                            Some(p) => at = p,
                        }
                    }
                    true
                })
                .map(|(k, _)| k.clone())
                .collect();
            if broken.is_empty() {
                break;
            }
            log::error!("Couldn't load advancements: {broken:?}");
            for k in broken {
                map.remove(&k);
            }
        }
        if map.len() > usize::from(u16::MAX) {
            log::error!("Too many advancements ({}); keeping the first {}", map.len(), u16::MAX);
            while map.len() > usize::from(u16::MAX) {
                let last = map.keys().next_back().cloned().unwrap_or_default();
                map.remove(&last);
            }
        }
        Self::build(&map)
    }
}

/// The built-in recipe advancements' paths under `minecraft:recipes/`.
pub fn recipe_advancements() -> &'static std::collections::BTreeSet<&'static str> {
    static SET: OnceLock<std::collections::BTreeSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| crate::crafting::book::RecipeId::builtin_all().map(|id| id.raw().unlock.advancement).collect())
}

/// The tree corresponding to one snapshot, including the built-in
/// fallback when an install only changes other data.
pub(crate) fn tree_in(packs: Option<&active::Active>) -> &Table {
    packs.and_then(active::Active::advancements).unwrap_or_else(|| builtin())
}

/// Every advancement, ordered by key.
pub fn all() -> View<Table> {
    active::read(active::ADVANCEMENTS, |a| a.tree()).map_or_else(|| View::Builtin(builtin()), View::Shared)
}

/// A single advancement and the tree that owns its strings and criteria.
#[derive(Clone, Debug)]
pub struct Entry {
    tree: View<Table>,
    id: AdvancementId,
}

impl std::ops::Deref for Entry {
    type Target = Advancement;

    fn deref(&self) -> &Advancement {
        &self.tree[self.id.0 as usize]
    }
}

impl Advancement {
    /// The chat line when `player` (their display name) completes it
    /// (`AdvancementType.createAnnouncement`). v1.8 Track 5: with its
    /// styles ([`Self::display_name`]).
    pub fn announcement(&self, player: impl Into<crate::text::Text>) -> crate::text::Text {
        let done = match self.frame {
            Frame::Task => "%s has made the advancement %s",
            Frame::Goal => "%s has reached the goal %s",
            Frame::Challenge => "%s has completed the challenge %s",
        };
        crate::text::Text::translate(done, &[player.into(), self.display_name()], &crate::text::EMPTY)
    }

    /// v1.8 Track 5: `Advancement.decorateName`: the title in square
    /// brackets in its frame's colour (green, a challenge's dark purple),
    /// hovering to show the title and the description in that colour.
    pub fn display_name(&self) -> crate::text::Text {
        use crate::text::{HoverEvent, Style, Text};
        let color = match self.frame {
            Frame::Task | Frame::Goal => crate::text::GREEN,
            Frame::Challenge => crate::text::DARK_PURPLE,
        };
        let tooltip = Text::plain(format!("{}\n{}", self.title, self.description)).in_color(color);
        let title = Text::styled(&self.title, Style::default().with_hover(HoverEvent::ShowText(tooltip)));
        Text::translate("[%s]", &[title], &crate::text::EMPTY).in_color(color)
    }
}

/// v1.8 Track 6: the chat lines for what players just completed, read
/// from the registry as it stands now. `PlayerAdvancements.award`
/// announces from the holder it was given, so the game takes the lines
/// before the rewards run: a reward function that reloads the packs
/// renumbers the registry, and the ids would name other advancements.
/// v1.8 Track 5: `display` gives a player's display name, and the lines
/// keep their styles.
pub fn announcement_lines(
    completed: &[(String, AdvancementId)],
    show: bool,
    display: impl Fn(&str) -> crate::text::Text,
) -> Vec<crate::text::Text> {
    completed
        .iter()
        .filter_map(|(player, id)| {
            let advancement = get(*id);
            (advancement.announce && show).then(|| advancement.announcement(display(player)))
        })
        .collect()
}

pub fn get(id: AdvancementId) -> Entry {
    Entry { tree: all(), id }
}

/// By Java's id, with or without `minecraft:`.
pub fn by_key(key: &str) -> Option<AdvancementId> {
    all().by_key(key)
}

/// Whether `kind` (`item`, `entity_type`, `block`, `damage_type`) tag `tag`,
/// as a criterion names it, holds Java id `id`; both may have namespaces.
pub fn tagged(kind: &str, tag: &str, id: &str) -> bool {
    let tag = tag.trim_start_matches('#').trim_start_matches("minecraft:");
    let id = id.trim_start_matches("minecraft:");
    if let Some(a) = crate::datapack::active::active() {
        return a.tag(kind, tag).is_some_and(|l| l.iter().any(|v| v == id));
    }
    vanilla_data()["tags"][kind][tag].as_array().is_some_and(|l| l.iter().any(|v| v == id))
}

/// Everything in such a tag.
pub(crate) fn tag_in(packs: Option<&active::Active>, kind: &str, tag: &str) -> Option<Vec<String>> {
    let tag = tag.trim_start_matches('#').trim_start_matches("minecraft:");
    if let Some(a) = packs {
        return a.tag(kind, tag).map(<[String]>::to_vec);
    }
    Some(vanilla_data()["tags"][kind][tag].as_array()?.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
}

/// One player's progress (`PlayerAdvancements`).
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// Obtained criteria and when (Unix seconds), by advancement.
    done: BTreeMap<AdvancementId, BTreeMap<String, u64>>,
    /// Completed since the adapter last took them (toast, chat line). Not saved.
    completed: Vec<AdvancementId>,
    /// Changes with every grant or revoke, so views rebuild. Not saved.
    pub revision: u32,
    /// `AdvancementRewards.experience` not yet given. Not saved.
    experience: u32,
    /// v1.7 Track 1: completed advancements whose other rewards are not
    /// yet given. Not saved.
    rewards: Vec<AdvancementId>,
    /// Of those, the ones whose loot and function the game still has to
    /// give (the session gave the recipes). Keep keys across the boundary
    /// between a session tick and its server, which may reload packs.
    deferred: Vec<String>,
}

impl Progress {
    /// Rebind obtained criteria and queued events by name. Leave the
    /// accrued experience alone and never grant a completion twice.
    pub(crate) fn rebind(&mut self, old: &[String]) {
        let remap = |id: AdvancementId| by_key(old.get(usize::from(id.0))?);
        self.done = std::mem::take(&mut self.done)
            .into_iter()
            .filter_map(|(id, mut criteria)| {
                let next = remap(id)?;
                let advancement = get(next);
                criteria.retain(|name, _| advancement.criteria.iter().any(|c| &c.name == name));
                (!criteria.is_empty()).then_some((next, criteria))
            })
            .collect();
        for events in [&mut self.completed, &mut self.rewards] {
            *events = events.drain(..).filter_map(remap).collect();
        }
        self.deferred.retain(|key| by_key(key).is_some());
        self.revision = self.revision.wrapping_add(1);
    }

    /// `PlayerAdvancements.award`: grants one criterion. Returns whether it
    /// was new. Completing the advancement queues it for [`Self::take_completed`].
    pub fn grant(&mut self, id: AdvancementId, criterion: &str, now: u64) -> bool {
        self.grant_in(&all(), id, criterion, now)
    }

    pub(crate) fn grant_in(&mut self, tree: &Table, id: AdvancementId, criterion: &str, now: u64) -> bool {
        let Some(a) = tree.get(id.0 as usize) else { return false };
        let Some(c) = a.criteria.iter().find(|c| c.name == criterion) else { return false };
        let before = self.is_done_in(tree, id);
        if self.done.entry(id).or_default().insert(c.name.clone(), now).is_some() {
            return false;
        }
        self.revision = self.revision.wrapping_add(1);
        if !before && self.is_done_in(tree, id) {
            self.completed.push(id);
            self.experience += a.experience;
            if a.rewards != Rewards::default() {
                self.rewards.push(id);
            }
        }
        true
    }

    /// `PlayerAdvancements.revoke`.
    pub fn revoke(&mut self, id: AdvancementId, criterion: &str) -> bool {
        let removed = self.done.get_mut(&id).is_some_and(|d| d.remove(criterion).is_some());
        if removed {
            self.revision = self.revision.wrapping_add(1);
        }
        removed
    }

    pub fn has(&self, id: AdvancementId, criterion: &str) -> bool {
        self.done.get(&id).is_some_and(|d| d.contains_key(criterion))
    }

    /// `AdvancementProgress.isDone`.
    pub fn is_done(&self, id: AdvancementId) -> bool {
        self.is_done_in(&all(), id)
    }

    pub(crate) fn is_done_in(&self, tree: &Table, id: AdvancementId) -> bool {
        let (done, total) = self.groups_in(tree, id);
        done == total
    }

    /// Completed and total requirement groups: the bar and the `3/10` text.
    pub fn groups(&self, id: AdvancementId) -> (usize, usize) {
        self.groups_in(&all(), id)
    }

    fn groups_in(&self, tree: &Table, id: AdvancementId) -> (usize, usize) {
        let a = &tree[id.0 as usize];
        let met = |g: &&Vec<usize>| g.iter().any(|&i| self.has(id, &a.criteria[i].name));
        (a.requirements.iter().filter(met).count(), a.requirements.len())
    }

    /// Any criterion granted (`AdvancementProgress.hasProgress`).
    pub fn started(&self, id: AdvancementId) -> bool {
        self.done.get(&id).is_some_and(|d| !d.is_empty())
    }

    /// The experience of what completed since the last call; the session's
    /// `reward_advancements` gives it to the player.
    pub fn take_experience(&mut self) -> u32 {
        std::mem::take(&mut self.experience)
    }

    pub fn take_completed(&mut self) -> Vec<AdvancementId> {
        std::mem::take(&mut self.completed)
    }

    /// v1.7 Track 1: the completed advancements with rewards other than
    /// experience, since the last call.
    pub fn take_rewards(&mut self) -> Vec<AdvancementId> {
        std::mem::take(&mut self.rewards)
    }

    /// Leaves an advancement's loot and function for the game to give.
    pub fn defer(&mut self, id: AdvancementId) {
        self.defer_in(&all(), id);
    }

    pub(crate) fn defer_in(&mut self, tree: &Table, id: AdvancementId) {
        if let Some(entry) = tree.get(usize::from(id.0)) {
            self.deferred.push(entry.key.clone());
        }
    }

    pub(crate) fn take_deferred_keys(&mut self) -> Vec<String> {
        std::mem::take(&mut self.deferred)
    }

    /// The advancements whose loot and function the game must give now.
    pub fn take_deferred(&mut self) -> Vec<AdvancementId> {
        if self.deferred.is_empty() {
            return Vec::new();
        }
        let tree = all();
        self.take_deferred_keys().into_iter().filter_map(|key| tree.by_key(&key)).collect()
    }

    /// `{"story/root": {"crafting_table": 1764800000}}`.
    pub fn serialize(&self) -> String {
        let tree = all();
        let map: serde_json::Map<String, Value> = self
            .done
            .iter()
            .filter(|(_, d)| !d.is_empty())
            .map(|(id, d)| (tree[id.0 as usize].key.clone(), json!(d)))
            .collect();
        Value::Object(map).to_string()
    }

    /// Reads [`Progress::serialize`]'s text; unknown names are dropped.
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::default();
        if let Ok(Value::Object(map)) = serde_json::from_str(text) {
            let tree = all();
            for (key, criteria) in &map {
                let (Some(id), Some(criteria)) = (tree.by_key(key), criteria.as_object()) else { continue };
                for (name, at) in criteria {
                    out.grant_in(&tree, id, name, at.as_u64().unwrap_or(0));
                }
            }
        }
        out.completed.clear();
        out.experience = 0;
        out.rewards.clear();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_is_complete_and_progress_round_trips() {
        // v1.9 Track 4: 26.4 adds What Goes Around Comes Around.
        assert_eq!(all().len(), 127);
        for a in all().iter() {
            assert!(a.icon.is_some(), "{}: icon", a.key);
            assert!(!a.title.is_empty() && !a.requirements.is_empty(), "{}", a.key);
        }
        let id = by_key("minecraft:adventure/kill_a_mob").unwrap();
        let mut p = Progress::default();
        assert!(!p.grant(id, "no such criterion", 1) && !p.started(id));
        // Any one mob is enough.
        assert!(p.grant(id, "minecraft:blaze", 5) && p.is_done(id));
        assert!(!p.grant(id, "minecraft:blaze", 6));
        assert_eq!(p.take_completed(), vec![id]);
        let back = Progress::deserialize(&p.serialize());
        assert!(back.is_done(id) && back.has(id, "minecraft:blaze"));
        assert!(Progress::deserialize("junk").serialize() == "{}");
        assert!(p.revoke(id, "minecraft:blaze") && !p.is_done(id));
    }

    /// v1.9 Track 3: Java 26.4's How Did We Get Here? and A Furious
    /// Cocktail need Freezing too (`26.4/advancements.json` over 26.3's),
    /// and the rest of their entries stay as 26.3 had them.
    #[test]
    fn the_effect_advancements_need_freezing_from_java_26_4() {
        let java: Value =
            serde_json::from_str(include_str!("../tests/fixtures/java/26.4/freezing.json")).expect("freezing.json");
        for (key, want) in [("nether/all_effects", "all_effects"), ("nether/all_potions", "all_potions")] {
            let a = get(by_key(key).unwrap());
            let effects: Vec<String> = a.criteria[0].conditions["effects"]
                .as_object()
                .unwrap()
                .keys()
                .map(|k| k.trim_start_matches("minecraft:").to_string())
                .collect();
            let java: Vec<&str> =
                java["advancement_effects"][want].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
            assert_eq!(effects, java, "{key}");
            assert!(effects.iter().any(|e| e == "freezing"));
            assert!(a.criteria[0].trigger == "effects_changed" && a.frame == Frame::Challenge, "{key}");
        }
        assert_eq!(get(by_key("nether/all_effects").unwrap()).title, "How Did We Get Here?");
        assert_eq!(get(by_key("nether/all_potions").unwrap()).title, "A Furious Cocktail");
    }

    /// v1.9 Track 5: Java 26.4's Adventuring Time needs the ice caves as
    /// well as 26.3's 56 biomes; the criterion saves and reloads.
    #[test]
    fn adventuring_time_takes_the_ice_caves() {
        let id = by_key("adventure/adventuring_time").unwrap();
        let a = get(id);
        assert_eq!(a.requirements.len(), 57);
        assert!(a.criteria.iter().any(|c| c.name == "minecraft:ice_caves"));
        let mut p = Progress::default();
        for c in &a.criteria {
            if c.name != "minecraft:ice_caves" {
                p.grant(id, &c.name, 1);
            }
        }
        assert!(!p.is_done(id), "the ice caves still to visit");
        let mut back = Progress::deserialize(&p.serialize());
        assert!(back.grant(id, "minecraft:ice_caves", 2) && back.is_done(id));
        let back = Progress::deserialize(&back.serialize());
        assert!(back.has(id, "minecraft:ice_caves") && back.is_done(id));
    }

    /// v1.7 Track 1: `AdvancementRewards.CODEC` (`loot` one id or a list).
    #[test]
    fn rewards_read_like_javas() {
        let r = Rewards::parse(&serde_json::json!({
            "experience": 3, "loot": "demo:prize", "recipes": ["stick", "demo:gem"], "function": "demo:thanks"
        }))
        .unwrap();
        assert_eq!(r.loot, ["demo:prize"]);
        assert_eq!(r.recipes, ["minecraft:stick", "demo:gem"]);
        assert_eq!(r.function.as_deref(), Some("demo:thanks"));
        assert!(r.needs_server());
        let only = Rewards::parse(&serde_json::json!({"recipes": ["a"]})).unwrap();
        assert!(!only.needs_server());
        assert_eq!(Rewards::parse(&serde_json::json!({})).unwrap(), Rewards::default());
        assert!(Rewards::parse(&serde_json::json!({"recipes": "stick"})).is_err());
        assert!(Rewards::parse(&serde_json::json!({"function": 3})).is_err());
        assert!(Rewards::parse(&serde_json::json!({"experience": 1.5})).is_err());
    }
}
