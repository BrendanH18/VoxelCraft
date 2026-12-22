//! The packs a world can use (`PackRepository`): the built-in `vanilla`
//! pack (`ServerPacksSource`) and the world's `datapacks/` folder, whose
//! folders with a `pack.mcmeta` and `.zip` files are packs
//! (`FolderRepositorySource`, `PackDetector`), and the enabled and disabled
//! lists saved with the world (`DataPackConfig`, `MinecraftServer
//! .configurePackRepository`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use super::format::{self, Compatibility, PackFormat};

/// The built-in pack's id.
pub const VANILLA: &str = "vanilla";
/// A world's data pack folder (`LevelResource.DATAPACK_DIR`).
pub const DATAPACK_DIR: &str = "datapacks";

/// `PackSource`: how a pack's description is decorated (`pack.nameAndSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    BuiltIn,
    World,
    /// v1.13 Track 8: a mod's `data/`. It isn't the world's, so the world
    /// doesn't save it, and nothing in the game turns it off.
    Mod,
}

impl Source {
    /// `pack.source.*`.
    pub fn name(self) -> &'static str {
        match self {
            Source::BuiltIn => "built-in",
            Source::World => "world",
            Source::Mod => "mod",
        }
    }

    /// `PackSource.decorate`: `%s (%s)`.
    pub fn decorate(self, text: &str) -> String {
        format!("{text} ({})", self.name())
    }
}

/// Where a pack's files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// The game's own data.
    BuiltIn,
    Folder(PathBuf),
    Zip(PathBuf),
    /// v1.13 Track 8: an installed mod's package.
    Mod(Arc<crate::mods::Mod>),
}

/// One pack (`Pack`, with its `PackSelectionConfig`).
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    /// `vanilla`, `file/<name>` or (v1.13 Track 8) `mod/<id>`.
    pub id: String,
    /// `dataPack.vanilla.name` or the file name.
    pub title: String,
    pub description: String,
    pub source: Source,
    pub compatibility: Compatibility,
    /// `features.enabled` beyond `minecraft:vanilla`.
    pub features: Vec<String>,
    pub overlays: Vec<String>,
    /// `PackSelectionConfig.required`: always selected.
    pub required: bool,
    /// `PackSelectionConfig.fixedPosition`.
    pub fixed: bool,
    /// `defaultPosition == TOP` (else `BOTTOM`).
    pub top: bool,
    pub location: Location,
}

impl Pack {
    /// The built-in pack. Java 26.3 lets Default be moved out of Selected
    /// (`VANILLA_SELECTION_CONFIG` is not required); VoxelCraft keeps it
    /// required and fixed at the bottom, since its built-in recipes, loot
    /// tables, tags and advancements can't be unloaded (a Java world
    /// without it fails to load and offers Safe Mode).
    pub fn vanilla() -> Self {
        Self {
            id: VANILLA.into(),
            title: "Default".into(),
            description: "The default data for Minecraft".into(),
            source: Source::BuiltIn,
            compatibility: Compatibility::Compatible,
            features: Vec::new(),
            overlays: Vec::new(),
            required: true,
            fixed: true,
            top: false,
            location: Location::BuiltIn,
        }
    }

    /// v1.13 Track 8: a mod's data, always on and right above vanilla.
    fn of_mod(m: &Arc<crate::mods::Mod>) -> Self {
        let manifest = m.manifest();
        Self {
            id: crate::mods::packs::pack_id(m),
            title: manifest.name.clone(),
            description: manifest.description.clone(),
            source: Source::Mod,
            location: Location::Mod(m.clone()),
            ..Self::vanilla()
        }
    }

    /// `PackLocationInfo.createChatLink`'s text: `[id (source)]`.
    pub fn chat_link(&self) -> String {
        format!("[{}]", self.source.decorate(&self.id))
    }

    /// The description with its source (`Entry.getExtendedDescription`).
    pub fn extended_description(&self) -> String {
        self.source.decorate(&self.description)
    }

    /// Whether the pack asks for feature flags VoxelCraft worlds don't have
    /// (only `minecraft:vanilla` is ever enabled).
    pub fn missing_features(&self) -> Vec<&str> {
        self.features.iter().map(String::as_str).filter(|f| *f != "minecraft:vanilla").collect()
    }

    /// `Pack.Position.insert`: where `pack` goes in `list` by its default
    /// position, past the fixed packs already at that end. `reverse` flips
    /// the position (the screen's lists run top first).
    pub fn insert(list: &mut Vec<String>, pack: &Pack, reverse: bool, lookup: impl Fn(&str) -> Option<(bool, bool)>) {
        let top = pack.top != reverse;
        let fixed_here = |id: &String| lookup(id).is_some_and(|(fixed, at_top)| fixed && at_top == pack.top);
        if !top {
            let index = list.iter().position(|id| !fixed_here(id)).unwrap_or(list.len());
            list.insert(index, pack.id.clone());
        } else {
            let index = list.iter().rposition(|id| !fixed_here(id)).map_or(0, |i| i + 1);
            list.insert(index, pack.id.clone());
        }
    }
}

/// `DataPackConfig`: the world's `DataPacks` (`Enabled`, bottom first, and
/// `Disabled`), saved in the level file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataPackConfig {
    pub enabled: Vec<String>,
    pub disabled: Vec<String>,
}

impl Default for DataPackConfig {
    /// `DataPackConfig.DEFAULT`: vanilla only. Worlds saved before v1.6
    /// have no `datapacks` key and load as this.
    fn default() -> Self {
        Self { enabled: vec![VANILLA.into()], disabled: Vec::new() }
    }
}

impl DataPackConfig {
    /// The level file's `datapacks` value: Java's `DataPacks` compound as JSON.
    pub fn serialize(&self) -> String {
        json!({"Enabled": self.enabled, "Disabled": self.disabled}).to_string()
    }

    /// Reads [`Self::serialize`]'s text; anything unreadable is
    /// `DataPackConfig.DEFAULT` (Java's `lenientOptionalFieldOf`).
    pub fn deserialize(text: &str) -> Self {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return Self::default() };
        let list = |key: &str| -> Option<Vec<String>> {
            v.get(key)?.as_array()?.iter().map(|s| s.as_str().map(str::to_string)).collect()
        };
        match (list("Enabled"), list("Disabled")) {
            (Some(enabled), Some(disabled)) => Self { enabled, disabled },
            _ => Self::default(),
        }
    }
}

/// `PackRepository` for one world.
#[derive(Clone, Debug, Default)]
pub struct Repository {
    /// The world's `datapacks/` folder (`None`: built-in packs only).
    dir: Option<PathBuf>,
    /// By id, sorted (`Maps.newTreeMap`).
    available: BTreeMap<String, Pack>,
    /// Bottom (lowest priority) first.
    selected: Vec<String>,
    /// Why entries of the folder aren't packs, from the last discovery.
    pub warnings: Vec<String>,
    /// A failed directory read is different from an empty directory.
    /// An invalid entry only matters if the world was using that pack.
    failed: DiscoveryErrors,
    /// v1.13 Track 8: the mods whose `data/` counts, in load order.
    mods: Vec<Arc<crate::mods::Mod>>,
}

#[derive(Clone, Debug, Default)]
struct DiscoveryErrors {
    directory: Option<String>,
    entries: BTreeMap<String, String>,
}

impl Repository {
    /// A repository over `dir` (a world's `datapacks/`), not yet read.
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { dir, ..Self::default() }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// v1.13 Track 8: the mods whose `data/` is a pack here from the next
    /// [`Self::reload`] on. A repository starts with none.
    pub fn set_mods(&mut self, mods: &[Arc<crate::mods::Mod>]) {
        self.mods = mods.iter().filter(|m| m.package.files("data/").next().is_some()).cloned().collect();
    }

    /// What [`Self::set_mods`] was given, as far as it has data.
    pub fn mods(&self) -> &[Arc<crate::mods::Mod>] {
        &self.mods
    }

    /// [`discover`], and the mods' packs.
    fn find(&mut self) -> (BTreeMap<String, Pack>, Vec<String>) {
        let (mut available, warnings) = discover(self.dir.as_deref(), &mut self.failed);
        available.extend(self.mods.iter().map(Pack::of_mod).map(|p| (p.id.clone(), p)));
        (available, warnings)
    }

    /// `PackRepository.reload`: reads the folder again and keeps the
    /// selection that still exists (required packs added).
    pub fn reload(&mut self) {
        let current = std::mem::take(&mut self.selected);
        let (available, warnings) = self.find();
        self.available = available;
        self.warnings = warnings;
        self.selected = self.rebuild_selected(&current);
    }

    /// Refresh the choices for `/datapack list` while keeping every
    /// enabled pack's metadata until a successful reload replaces it.
    /// In particular a broken pack must still be possible to disable.
    pub(crate) fn refresh_available(&mut self) {
        let (mut available, warnings) = self.find();
        for id in &self.selected {
            if let Some(pack) = self.available.get(id) {
                available.insert(id.clone(), pack.clone());
            }
        }
        self.available = available;
        self.warnings = warnings;
    }

    pub(super) fn discovery_problems(&self, selected: &[String]) -> Vec<String> {
        let mut errors: Vec<_> = self.failed.directory.iter().cloned().collect();
        for id in selected {
            if let Some(reason) = self.failed.entries.get(id) {
                errors.push(format!("Could not read pack {id}: {reason}"));
            }
        }
        errors
    }

    /// `PackRepository.setSelected`.
    pub fn set_selected<S: AsRef<str>>(&mut self, ids: &[S]) {
        let ids: Vec<String> = ids.iter().map(|s| s.as_ref().to_string()).collect();
        self.selected = self.rebuild_selected(&ids);
    }

    /// `rebuildSelected`: the available ones of `ids`, in order, with every
    /// required pack inserted at its default position. A required pack
    /// with a fixed position (VoxelCraft's vanilla pack) is put back there
    /// wherever `ids` had it.
    fn rebuild_selected(&self, ids: &[String]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            if self.available.contains_key(id) && !out.contains(id) {
                out.push(id.clone());
            }
        }
        let own = |pack: &&Pack| pack.source != Source::Mod;
        for pack in self.available.values().filter(own) {
            if pack.required && pack.fixed {
                out.retain(|id| *id != pack.id);
            }
            if pack.required && !out.contains(&pack.id) {
                Pack::insert(&mut out, pack, false, |id| self.available.get(id).map(|p| (p.fixed, p.top)));
            }
        }
        // v1.13 Track 8: the mods' packs right above vanilla, in load order
        // rather than by id, wherever `ids` had them.
        if !self.mods.is_empty() {
            let mods: Vec<String> = self.mods.iter().map(|m| crate::mods::packs::pack_id(m)).collect();
            out.retain(|id| !mods.contains(id));
            let at = out.iter().position(|id| id == VANILLA).map_or(0, |i| i + 1);
            out.splice(at..at, mods);
        }
        out
    }

    /// v1.13 Track 8: whether the world saves this pack in its lists. A
    /// mod's comes with the mod.
    pub fn is_saved(&self, id: &str) -> bool {
        self.available.get(id).is_none_or(|p| p.source != Source::Mod)
    }

    pub fn pack(&self, id: &str) -> Option<&Pack> {
        self.available.get(id)
    }

    pub fn is_available(&self, id: &str) -> bool {
        self.available.contains_key(id)
    }

    /// Every pack, by id.
    pub fn available(&self) -> impl Iterator<Item = &Pack> {
        self.available.values()
    }

    /// The selected ids, bottom first.
    pub fn selected_ids(&self) -> &[String] {
        &self.selected
    }

    /// The selected packs, bottom first.
    pub fn selected(&self) -> impl Iterator<Item = &Pack> {
        self.selected.iter().filter_map(|id| self.available.get(id))
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|s| s == id)
    }

    /// `MinecraftServer.getSelectedPacks(repository, true)`: the selection,
    /// and every other available pack as disabled.
    pub fn config(&self) -> DataPackConfig {
        let disabled = self.available.keys().filter(|id| !self.is_selected(id)).cloned().collect();
        DataPackConfig { enabled: self.selected.iter().filter(|id| self.is_saved(id)).cloned().collect(), disabled }
    }

    /// `MinecraftServer.configurePackRepository` (not Safe Mode): reads the
    /// folder, selects the saved `Enabled` packs that exist and every new
    /// pack not `Disabled` (a world pack adds itself), and returns the
    /// configuration to save. `log` gets Java's info and warning lines.
    pub fn configure(&mut self, saved: &DataPackConfig, mut log: impl FnMut(String)) -> DataPackConfig {
        self.reload();
        let mut selected: Vec<String> = Vec::new();
        for id in &saved.enabled {
            if self.is_available(id) {
                if !selected.contains(id) {
                    selected.push(id.clone());
                }
            } else {
                log(format!("Missing data pack {id}"));
            }
        }
        for pack in self.available.values() {
            if saved.disabled.contains(&pack.id) {
                continue;
            }
            let is_selected = selected.contains(&pack.id);
            let missing = pack.missing_features();
            // `PackSource.shouldAddAutomatically`: world packs, not features.
            if !is_selected && pack.source == Source::World {
                if missing.is_empty() {
                    log(format!("Found new data pack {}, loading it automatically", pack.id));
                    selected.push(pack.id.clone());
                } else {
                    log(format!(
                        "Found new data pack {}, but can't load it due to missing features {}",
                        pack.id,
                        missing.join(", ")
                    ));
                }
            }
            if is_selected && !missing.is_empty() {
                log(format!(
                    "Pack {} requires features {} that are not enabled for this world, disabling pack.",
                    pack.id,
                    missing.join(", ")
                ));
                selected.retain(|s| *s != pack.id);
            }
        }
        if selected.is_empty() {
            log("No datapacks selected, forcing vanilla".into());
            selected.push(VANILLA.into());
        }
        self.set_selected(&selected);
        self.config()
    }

    /// `ReloadCommand.discoverNewPacks`: reads the folder again and adds
    /// every pack neither selected nor in the world's `disabled` list, at
    /// the end (the top).
    pub fn discover_new(&mut self, disabled: &[String]) -> Vec<String> {
        let current = self.selected.clone();
        self.reload();
        let mut selected = current;
        for (id, pack) in &self.available {
            if !disabled.contains(id) && !selected.contains(id) {
                let missing = pack.missing_features();
                if !missing.is_empty() {
                    log::warn!(
                        "Found new data pack {id}, but can't load it due to missing features {}",
                        missing.join(", ")
                    );
                    continue;
                }
                selected.push(id.clone());
            }
        }
        selected
    }
}

/// The built-in pack and every pack of `dir` (`ServerPacksSource`,
/// `FolderRepositorySource.loadPacks`), with why other entries were skipped.
fn discover(dir: Option<&Path>, failed: &mut DiscoveryErrors) -> (BTreeMap<String, Pack>, Vec<String>) {
    *failed = DiscoveryErrors::default();
    let mut out = BTreeMap::new();
    let mut warnings = Vec::new();
    let vanilla = Pack::vanilla();
    out.insert(vanilla.id.clone(), vanilla);
    let Some(dir) = dir else { return (out, warnings) };
    let entries = match std::fs::create_dir_all(dir).and_then(|()| std::fs::read_dir(dir)) {
        Ok(entries) => entries,
        Err(e) => {
            let error = format!("Failed to list packs in {}: {e}", dir.display());
            failed.directory = Some(error.clone());
            warnings.push(error);
            return (out, warnings);
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                let error = format!("Failed to list packs in {}: {e}", dir.display());
                failed.directory = Some(error.clone());
                warnings.push(error);
                continue;
            }
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let (location, meta) = match detect(&path) {
            Ok(pack) => pack,
            Err(reason) => {
                failed.entries.insert(format!("file/{name}"), reason.clone());
                warnings.push(reason);
                continue;
            }
        };
        match format::read(&meta) {
            Ok(m) => {
                warnings.extend(m.warnings.iter().map(|w| format!("file/{name}: {w}")));
                let pack = Pack {
                    id: format!("file/{name}"),
                    title: name.clone(),
                    description: m.description,
                    source: Source::World,
                    compatibility: m.compatibility,
                    features: m.features,
                    overlays: m.overlays,
                    // `DISCOVERED_PACK_SELECTION_CONFIG`.
                    required: false,
                    fixed: false,
                    top: true,
                    location,
                };
                out.insert(pack.id.clone(), pack);
            }
            Err(e) => {
                failed.entries.insert(format!("file/{name}"), e.to_string());
                warnings.push(format!("{e} in pack file/{name}"));
            }
        }
    }
    (out, warnings)
}

/// `PackDetector.detectPackResources`: a folder with a `pack.mcmeta`, or a
/// `.zip` file; with the metadata's bytes.
fn detect(path: &Path) -> Result<(Location, Vec<u8>), String> {
    // Apply the same default DirectoryValidator rule as drag-and-drop.
    // Never discover a partial pack by skipping just the linked files.
    use crate::resource_pack::drop::{Shape, shape};
    if shape(path) == Shape::Symlink {
        return Err(format!("Ignoring pack with a symbolic link: {}", path.display()));
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| format!("Cannot inspect {}: {e}", path.display()))?;
    if meta.is_dir() {
        let mcmeta = path.join("pack.mcmeta");
        if !mcmeta.is_file() {
            return Err(format!("Found non-pack entry '{}' without pack.mcmeta, ignoring", path.display()));
        }
        let bytes = std::fs::read(&mcmeta).map_err(|e| format!("Failed to read {}: {e}", mcmeta.display()))?;
        Ok((Location::Folder(path.to_path_buf()), bytes))
    } else if meta.is_file() && path.extension().is_some_and(|e| e == "zip") {
        let bytes = super::zip::mcmeta(path)
            .map_err(|e| format!("Failed to open pack {}: {e}", path.display()))?
            .ok_or_else(|| format!("Missing metadata in pack {}", path.display()))?;
        Ok((Location::Zip(path.to_path_buf()), bytes))
    } else {
        Err(format!("Found non-pack entry '{}', ignoring", path.display()))
    }
}

/// The `pack.mcmeta` `/datapack create` writes (`PackMetadataSection`
/// encoded with the current format's minor range).
pub fn new_pack_mcmeta(description: &str) -> String {
    let (min, max) = format::DATA_PACK_FORMAT.minor_range();
    let encode = |f: PackFormat, default_minor: i32| {
        if f.minor != default_minor { json!([f.major, f.minor]) } else { json!(f.major) }
    };
    let pack = json!({
        "pack": {
            "description": description,
            "min_format": encode(min, 0),
            "max_format": encode(max, i32::MAX),
        }
    });
    serde_json::to_string_pretty(&pack).unwrap_or_default()
}
