//! Extra levels supplied by a world's data packs and mods.
//!
//! A resource key names a level. Its type sets the rules and its generator
//! chooses the land. Two worlds can use the same key for different levels.
//! Only name lookup changes at world start. Workers, saves and queued events
//! keep their original immutable definitions for as long as they need them.

mod terrain;
mod types;
mod visual;

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock, RwLock};

use serde_json::{Map, Value};

use super::terrain::Dimension;
use crate::datapack::DataPacks;

pub use terrain::Terrain;
pub use types::{BedRule, Clock, DimensionType, Gameplay};
pub use visual::Visuals;
pub(crate) use visual::{AmbientSounds, BackgroundMusic, expected_color};

/// Limits on one world (also checked for a LAN host). A world may keep
/// every level it visits open. They share one streaming worker pool.
pub const MAX_CUSTOM: usize = 16;
pub const MAX_TEXT: usize = 60_000;
pub const MAX_ID: usize = 192;

/// A process can visit many worlds. Bound both the number and total encoded
/// size of the definitions it retains, independently of the per-world limit.
const CAPACITY: usize = 4096;
const MAX_RETAINED: usize = 8 * 1024 * 1024;
// Maps and item stacks can name missing packs, even on the wire. They
// must never consume slots required to open an actual world.
const DORMANT: usize = 4096;

#[derive(Debug, PartialEq)]
pub struct Definition {
    pub id: String,
    pub rules: DimensionType,
    pub terrain: Terrain,
}

/// A compact, process-local handle. Never written to disk or the wire.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Custom(u16);

impl std::fmt::Debug for Custom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.definition().id)
    }
}

impl Custom {
    /// Reads on the terrain and game threads never take the registry lock.
    pub fn definition(self) -> &'static Definition {
        DEFINITIONS[usize::from(self.0)].get().expect("published dimension")
    }

    /// The handle as a number, for mods to name a level by while the game runs.
    pub(crate) fn index(self) -> u16 {
        self.0
    }

    pub(crate) fn from_index(index: u16) -> Option<Self> {
        DEFINITIONS.get(usize::from(index))?.get().map(|_| Self(index))
    }
}

static DEFINITIONS: [OnceLock<Box<Definition>>; CAPACITY + DORMANT] = [const { OnceLock::new() }; CAPACITY + DORMANT];
static REFERENCES: Mutex<BTreeMap<&'static str, Custom>> = Mutex::new(BTreeMap::new());

#[derive(Default)]
struct Pool {
    used: usize,
    bytes: usize,
}

static POOL: Mutex<Pool> = Mutex::new(Pool { used: 0, bytes: 0 });

/// Checked before publication, including when the title screen validates
/// a proposed selection. Those checks consume no permanent handles.
#[derive(Default, Debug)]
pub(crate) struct Catalog {
    entries: Vec<(Definition, usize)>,
    text: String,
}

fn json(packs: &DataPacks, folder: &str, id: &str) -> Result<Value, String> {
    let bytes = packs.file(folder, id).ok_or_else(|| format!("missing {folder} {id}"))?;
    if bytes.len() > MAX_TEXT {
        return Err(format!("{folder} {id} exceeds {MAX_TEXT} bytes"));
    }
    serde_json::from_slice(bytes).map_err(|e| format!("{folder} {id}: {e}"))
}

fn built_in(id: &str) -> bool {
    Dimension::BUILTINS.iter().any(|d| d.id() == id)
}

/// A resource key in the extension space. Built-ins have their own name
/// and wire encoding, and replacing them isn't supported.
pub(crate) fn valid_key(id: &str) -> bool {
    id.len() <= MAX_ID && super::storage::valid_custom_dimension_id(id) && !built_in(id)
}

impl Catalog {
    pub(crate) fn read(packs: &DataPacks) -> Result<Self, String> {
        let ids = packs.ids("dimension");
        if ids.len() > MAX_CUSTOM {
            return Err(format!("at most {MAX_CUSTOM} custom dimensions may be enabled"));
        }
        let mut entries = Map::new();
        let mut referenced = std::collections::BTreeSet::new();
        for id in ids {
            let stem = json(packs, "dimension", &id)?;
            if let Some(name) = stem["type"].as_str().and_then(crate::datapack::files::full_id) {
                referenced.insert(name);
            }
            entries.insert(id, stem);
        }
        let tags = types::pack_tags::BlockTags::new(packs);
        let mut types = BTreeMap::new();
        for id in packs.ids("dimension_type") {
            if built_in(&id) || id == "minecraft:overworld_caves" {
                return Err(format!("dimension_type {id}: replacing a built-in type isn't supported"));
            }
            let mut value = json(packs, "dimension_type", &id)?;
            if !value.is_object() {
                return Err(format!("dimension_type {id}: expected a dimension type object"));
            }
            tags.resolve_infiniburn(&mut value).map_err(|e| format!("dimension_type {id}: {e}"))?;
            DimensionType::parse(&value).map_err(|e| format!("dimension_type {id}: {e}"))?;
            // Validate every definition but retain the expanded block
            // tags for at most one type per enabled dimension.
            if referenced.contains(&id) {
                types.insert(id, value);
            }
        }
        if !entries.is_empty()
            && let Some(file) = packs.unsupported_terrain()
        {
            return Err(format!(
                "Custom dimensions require built-in terrain. Unsupported world generation file: {file}"
            ));
        }
        for (id, stem) in &mut entries {
            // Send resolved type data. A guest has no access to the
            // server's pack files, nor should it need them.
            if let Some(name) = stem["type"].as_str().and_then(crate::datapack::files::full_id)
                && let Some(rules) = types.get(&name)
            {
                stem["type"] = rules.clone();
            } else if let Some(inline) = stem.get_mut("type") {
                tags.resolve_infiniburn(inline).map_err(|e| format!("dimension {id}: {e}"))?;
            }
        }
        Self::parse(entries)
    }

    fn parse(entries: Map<String, Value>) -> Result<Self, String> {
        if entries.is_empty() {
            return Ok(Self::default());
        }
        if entries.len() > MAX_CUSTOM {
            return Err(format!("at most {MAX_CUSTOM} custom dimensions may be enabled"));
        }
        let mut out = Vec::with_capacity(entries.len());
        for (id, stem) in &entries {
            if id.len() > MAX_ID || !super::storage::valid_custom_dimension_id(id) {
                return Err(format!("Invalid dimension id {id:?}"));
            }
            if built_in(id) {
                return Err(format!("dimension {id}: replacing a built-in level isn't supported"));
            }
            let err = |e: String| format!("dimension {id}: {e}");
            let fields = stem.as_object().ok_or_else(|| err("expected type and generator fields".into()))?;
            if let Some(extra) = fields.keys().find(|key| !matches!(key.as_str(), "type" | "generator")) {
                return Err(err(format!("unsupported level field {extra:?}")));
            }
            let rules = DimensionType::parse(&stem["type"]).map_err(err)?;
            let terrain = Terrain::parse(&stem["generator"]).map_err(err)?;
            if rules.has_ender_dragon_fight && terrain.shape != Dimension::End {
                return Err(err("has_ender_dragon_fight requires the End generator".into()));
            }
            if (rules.min_y, rules.max_y) != (terrain.shape.min_y(), terrain.shape.max_y()) {
                return Err(err(format!(
                    "generator requires min_y {} and height {}",
                    terrain.shape.min_y(),
                    terrain.shape.max_y() - terrain.shape.min_y()
                )));
            }
            let bytes = id.len() + stem.to_string().len();
            out.push((Definition { id: id.clone(), rules, terrain }, bytes));
        }
        let text = Value::Object(entries).to_string();
        if text.len() > MAX_TEXT {
            return Err(format!("Custom dimension definitions exceed {MAX_TEXT} bytes"));
        }
        // Resource-key order is independent of JSON object iteration order.
        out.sort_unstable_by(|(a, _), (b, _)| a.id.cmp(&b.id));
        Ok(Self { entries: out, text })
    }

    pub(crate) fn register(self) -> Result<Registry, String> {
        if self.entries.is_empty() {
            return Ok(Registry::default());
        }
        // Register a batch only if it all fits. Definitions in a batch
        // have unique keys and therefore cannot duplicate one another.
        let mut pool = POOL.lock().unwrap();
        let mut fresh = Vec::new();
        let mut levels = Vec::with_capacity(self.entries.len());
        let mut bytes = pool.bytes;
        for (def, size) in self.entries {
            let i = DEFINITIONS[..pool.used].iter().position(|slot| slot.get().is_some_and(|old| **old == def));
            let index = i.unwrap_or_else(|| {
                let i = pool.used + fresh.len();
                fresh.push(def);
                bytes += size;
                i
            });
            levels.push(Dimension::Custom(Custom(index as u16)));
        }
        if pool.used + fresh.len() > CAPACITY || bytes > MAX_RETAINED {
            return Err(
                "Too many different dimension definitions this session. Restart the game to load this world.".into()
            );
        }
        for def in fresh {
            DEFINITIONS[pool.used].set(Box::new(def)).expect("new dimension slot");
            pool.used += 1;
        }
        pool.bytes = bytes;
        Ok(Registry { levels, text: self.text })
    }
}

/// The extra levels of one world in stable resource-key order. The JSON
/// snapshot is captured before play, independent of later pack reloads.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    levels: Vec<Dimension>,
    text: String,
}

impl Registry {
    pub fn from_packs(packs: &DataPacks) -> Result<Self, String> {
        Catalog::read(packs)?.register()
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        if text.is_empty() {
            return Ok(Self::default());
        }
        if text.len() > MAX_TEXT {
            return Err("Custom dimension definitions too long".into());
        }
        let entries = serde_json::from_str(text).map_err(|e| format!("Invalid dimension definitions: {e}"))?;
        Catalog::parse(entries)?.register()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn custom(&self) -> &[Dimension] {
        &self.levels
    }

    /// Resolve a launch argument without consulting any previous world's
    /// active registry. Built-ins accept both save names and resource ids.
    pub fn named(&self, name: &str) -> Option<Dimension> {
        Dimension::BUILTINS.into_iter().find(|d| d.name() == name || d.id() == name).or_else(|| self.find_custom(name))
    }

    fn find_custom(&self, id: &str) -> Option<Dimension> {
        self.levels.binary_search_by_key(&id, |d| d.name()).ok().map(|i| self.levels[i])
    }

    pub fn install(&self) {
        *ACTIVE.write().unwrap() = self.clone();
    }
}

// Just as for datapack::active there is one running world. Lookups are
// confined to decoding names and enumerating levels. Generation and
// gameplay hold their Dimension directly.
static ACTIVE: RwLock<Registry> = RwLock::new(Registry { levels: Vec::new(), text: String::new() });

pub fn active_text() -> String {
    ACTIVE.read().unwrap().text.clone()
}

pub fn all() -> Vec<Dimension> {
    Dimension::BUILTINS.into_iter().chain(ACTIVE.read().unwrap().custom().iter().copied()).collect()
}

pub(super) fn lookup(id: &str) -> Option<Dimension> {
    ACTIVE.read().unwrap().find_custom(id)
}

/// A saved reference (for example a map) may point into a pack that was
/// temporarily removed. Keep its key across saves without adding a level
/// to the live registry. Never resolve travel or a generator this way.
pub fn saved_reference(name: &str) -> Option<Dimension> {
    if let Some(level) = Dimension::from_name(name) {
        return Some(level);
    }
    if !valid_key(name) {
        return None;
    }
    let mut names = REFERENCES.lock().unwrap();
    if let Some(&stored) = names.get(name) {
        return Some(Dimension::Custom(stored));
    }
    if names.len() == DORMANT {
        return None;
    }
    let placeholder = Definition {
        id: name.to_owned(),
        rules: DimensionType::parse(&Value::from("overworld")).ok()?,
        terrain: Terrain::default(),
    };
    let index = CAPACITY + names.len();
    let slot = DEFINITIONS[index].get_or_init(|| Box::new(placeholder));
    let stored = Custom(index as u16);
    names.insert(&slot.id, stored);
    Some(Dimension::Custom(stored))
}
