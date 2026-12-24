//! The selected packs' data files, merged as Java's `MultiPackResourceManager`
//! does: a pack higher in the list wins for a file it shares with a lower
//! one, and tag files merge (`TagLoader.load`: each pack's file adds its
//! `values`, a `replace` file first clears what the packs below gave).
//!
//! Dimensions can select the game's generators. Those generators keep
//! their own noise, biomes, features and structures (FE-01, FE-02).
//! Map-making commands can also load templates and jigsaw pools.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::repository::{Location, Repository, VANILLA};

/// Folders under `data/<namespace>/` VoxelCraft leaves out (FE-01, FE-02).
pub const IGNORED_FOLDERS: [&str; 2] = ["worldgen", "structure"];

/// Java 26.4.1's RegistryDataLoader.WORLDGEN_REGISTRIES. Files in
/// unrelated folders (including a pack's world preset picker entries)
/// cannot change the terrain a dimension selects. Keep ignoring those
/// without preventing another pack from adding a level.
fn defines_terrain(path: &str) -> bool {
    path.ends_with(".json")
        && matches!(
            path.split('/').nth(2),
            Some(
                "biome"
                    | "carver"
                    | "configured_carver"
                    | "feature"
                    | "configured_feature"
                    | "placed_feature"
                    | "structure"
                    | "structure_set"
                    | "noise_settings"
                    | "noise"
                    | "density_function"
                    | "material_rule"
                    | "material_condition"
                    | "multi_noise_biome_source_parameter_list"
            )
        )
}

/// One selected pack's files: `<namespace>/<folder>/<path>` (under `data/`)
/// to the bytes, overlays applied.
#[derive(Clone, Debug, Default)]
pub struct LoadedPack {
    pub id: String,
    files: BTreeMap<String, Vec<u8>>,
    /// Worldgen files left out (FE-01, FE-02).
    pub ignored: usize,
    /// First ignored terrain definition. A dimension pack relying on a
    /// replacement biome or noise must never silently get different land.
    unsupported_terrain: Option<String>,
    /// v1.7 Track 4: the left-out worldgen files that aren't JSON, which
    /// fail Java's registry load ([`DataPacks::validation_problems`]).
    pub broken: Vec<String>,
    /// A selected pack must never be published with only the files that
    /// happened to be readable. Other warnings (e.g. bad paths) are fine.
    read_errors: Vec<String>,
}

impl LoadedPack {
    /// A pack from files already in hand (tests, and the vanilla layer).
    pub fn from_files(id: &str, files: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        let mut pack = Self { id: id.into(), ..Self::default() };
        for (path, bytes) in files {
            pack.add(&path, bytes);
        }
        pack
    }

    fn add(&mut self, path: &str, bytes: Vec<u8>) {
        let folder = path.split('/').nth(1).unwrap_or("");
        // v1.8 Track 6: `structure/*.nbt` are the templates `/place
        // template` places; the generator still uses its own.
        let template = folder == "structure" && path.ends_with(".nbt");
        let pool = file_id(path, "worldgen/template_pool", ".json").is_some();
        if IGNORED_FOLDERS.contains(&folder) && !template && !pool {
            self.ignored += 1;
            if folder == "worldgen" && self.unsupported_terrain.is_none() && defines_terrain(path) {
                self.unsupported_terrain = Some(format!("{path} in {}", self.id));
            }
            if path.ends_with(".json") && serde_json::from_slice::<Value>(&bytes).is_err() {
                self.broken.push(path.to_string());
            }
        } else {
            if pool && serde_json::from_slice::<Value>(&bytes).is_err() {
                self.broken.push(path.to_string());
            }
            self.files.insert(path.to_string(), bytes);
        }
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// `Identifier.isValidNamespace` / `isValidPath`.
fn valid_namespace(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
}

fn valid_path(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/'))
}

/// Every file under `root` (a folder or the archive's paths), relative, `/`.
fn walk(
    dir: &std::path::Path,
    prefix: &str,
    overlays: &[String],
    out: &mut Vec<(String, std::path::PathBuf)>,
    errors: &mut Vec<String>,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            errors.push(format!("Failed to read {}: {e}", dir.display()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                errors.push(format!("Failed to list {}: {e}", dir.display()));
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if rel != "data" && !overlays.contains(&rel) && !is_data(&format!("{rel}/"), overlays) {
            continue;
        }
        match entry.file_type() {
            Ok(ty) if ty.is_dir() => walk(&path, &rel, overlays, out, errors),
            Ok(ty) if ty.is_file() => out.push((rel, path)),
            Ok(_) => errors.push(format!("Not a regular data file: {}", path.display())),
            Err(e) => errors.push(format!("Failed to read {}: {e}", path.display())),
        }
    }
}

/// Whether the root-relative path `rel` is in a pack's `data/` tree or an
/// active overlay's.
pub(crate) fn is_data(rel: &str, overlays: &[String]) -> bool {
    rel.starts_with("data/")
        || overlays.iter().any(|o| rel.strip_prefix(o.as_str()).is_some_and(|r| r.starts_with("/data/")))
}

impl Repository {
    /// For the title screen's experimental settings warning. Inspect only
    /// file names, including selected overlays, without loading the packs
    /// or publishing a registry. Opening the world still validates them.
    pub fn has_dimensions(&self) -> bool {
        self.selected().any(|pack| {
            let is_stem = |rel: &str| {
                let data = rel.strip_prefix("data/").or_else(|| {
                    pack.overlays.iter().find_map(|o| rel.strip_prefix(o.as_str())?.strip_prefix("/data/"))
                });
                data.and_then(|p| file_id(p, "dimension", ".json"))
                    .is_some_and(|id| crate::world::custom_dimension::valid_key(&id))
            };
            match &pack.location {
                Location::BuiltIn => false,
                Location::Folder(dir) => {
                    let mut found = Vec::new();
                    walk(dir, "", &pack.overlays, &mut found, &mut Vec::new());
                    found.iter().any(|(name, _)| is_stem(name))
                }
                Location::Zip(file) => {
                    crate::resource_pack::zip::Zip::open(file).is_ok_and(|zip| zip.names().any(is_stem))
                }
                Location::Mod(m) => crate::mods::packs::has_data_path(m, is_stem),
            }
        })
    }
}

/// Reads one pack's `data/` tree (`PathPackResources`, `FilePackResources`)
/// with its overlays over it (`OverlayedPackResources`: the last overlay
/// first, then the others, then the pack's root). `warn` gets Java's log
/// lines for files left out.
pub fn load_pack(id: &str, location: &Location, overlays: &[String], warn: &mut impl FnMut(String)) -> LoadedPack {
    let mut pack = LoadedPack { id: id.into(), ..LoadedPack::default() };
    // Root-relative path to bytes.
    let all: BTreeMap<String, Vec<u8>> = match location {
        Location::BuiltIn => return pack,
        Location::Folder(dir) => {
            let mut found = Vec::new();
            walk(dir, "", overlays, &mut found, &mut pack.read_errors);
            found
                .into_iter()
                .filter(|(rel, _)| is_data(rel, overlays))
                .filter_map(|(rel, path)| match std::fs::read(&path) {
                    Ok(bytes) => Some((rel, bytes)),
                    Err(e) => {
                        pack.read_errors.push(format!("Failed to read {} in data pack {id}: {e}", path.display()));
                        None
                    }
                })
                .collect()
        }
        Location::Zip(file) => match super::zip::read(file, overlays) {
            Ok((files, problems)) => {
                pack.read_errors.extend(problems.into_iter().map(|p| format!("Failed to read {p} in data pack {id}")));
                files
            }
            Err(e) => {
                let message = format!("Failed to open pack {}: {e}", file.display());
                warn(message.clone());
                pack.read_errors.push(message);
                return pack;
            }
        },
        Location::Mod(m) => {
            let (files, problems) = crate::mods::packs::data(m);
            pack.read_errors.extend(problems.into_iter().map(|p| format!("Failed to read data pack {id}: {p}")));
            files
        }
    };
    for error in &pack.read_errors {
        warn(error.clone());
    }
    // Highest priority first: overlays in reverse order, then the root.
    let roots: Vec<String> = overlays.iter().rev().map(|o| format!("{o}/data/")).chain(["data/".to_string()]).collect();
    // Each kept path's root-relative key in `all`, so the bytes are moved
    // out rather than copied: a pack near the size cap is held once.
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for root in &roots {
        for (key, rel) in all.keys().filter_map(|k| k.strip_prefix(root.as_str()).map(|r| (k.as_str(), r))) {
            let Some((namespace, path)) = rel.split_once('/') else { continue };
            if !valid_namespace(namespace) {
                warn(format!("Non [a-z0-9_.-] character in namespace {namespace} in pack {id}, ignoring"));
                continue;
            }
            if !valid_path(path) {
                warn(format!("Invalid path in datapack: {namespace}:{path}, ignoring"));
                continue;
            }
            seen.entry(rel.to_string()).or_insert(key);
        }
    }
    let seen: Vec<(String, String)> = seen.into_iter().map(|(path, key)| (path, key.to_owned())).collect();
    // A key can be kept under two paths (an overlay named `data`): only
    // its last use moves the bytes.
    let mut uses: HashMap<String, usize> = HashMap::new();
    for (_, key) in &seen {
        *uses.entry(key.clone()).or_default() += 1;
    }
    let mut all = all;
    for (path, key) in seen {
        let left = uses.get_mut(&key).expect("counted above");
        *left -= 1;
        let bytes = if *left == 0 { all.remove(&key) } else { all.get(&key).cloned() };
        pack.add(&path, bytes.expect("kept keys are in the pack"));
    }
    pack
}

/// One tag entry (`TagEntry`): an element or `#tag` id, and whether a
/// missing one fails the tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagValue {
    /// `ns:path` or `#ns:path`.
    pub id: String,
    pub required: bool,
}

impl TagValue {
    fn to_json(&self) -> Value {
        if self.required { json!(self.id) } else { json!({"id": self.id, "required": false}) }
    }
}

/// `TagFile.CODEC`: `values` (each an id or `{"id", "required"}`) and `replace`.
pub fn parse_tag_file(bytes: &[u8]) -> Result<(Vec<TagValue>, bool), String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or_else(|| format!("Not a JSON object: {v}"))?;
    let values = o.get("values").and_then(Value::as_array).ok_or("No key values in MapLike")?;
    let replace = match o.get("replace") {
        None => false,
        Some(r) => r.as_bool().ok_or_else(|| format!("Not a boolean: {r}"))?,
    };
    let entry = |e: &Value| -> Result<TagValue, String> {
        let (id, required) = match e {
            Value::String(s) => (s.as_str(), true),
            Value::Object(o) => (
                o.get("id").and_then(Value::as_str).ok_or("No key id in MapLike")?,
                match o.get("required") {
                    None => true,
                    Some(r) => r.as_bool().ok_or_else(|| format!("Not a boolean: {r}"))?,
                },
            ),
            _ => return Err(format!("Not a tag entry: {e}")),
        };
        let (tag, bare) = match id.strip_prefix('#') {
            Some(rest) => (true, rest),
            None => (false, id),
        };
        let full = full_id(bare).ok_or_else(|| format!("Not a valid resource location: {id}"))?;
        Ok(TagValue { id: if tag { format!("#{full}") } else { full }, required })
    };
    Ok((values.iter().map(entry).collect::<Result<_, _>>()?, replace))
}

/// `ns:path`, with `minecraft:` added to a bare path; `None` if invalid.
pub fn full_id(id: &str) -> Option<String> {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    (valid_namespace(ns) && valid_path(path)).then(|| format!("{ns}:{path}"))
}

/// The selected packs' files, lowest priority first, and where the
/// built-in vanilla pack sits among them.
#[derive(Clone, Debug, Default)]
pub struct DataPacks {
    /// The selected packs bottom first; the vanilla pack's own entry holds
    /// only its tag files (the rest of its data is built into the game).
    packs: Vec<LoadedPack>,
    /// Java's log lines from reading them.
    pub warnings: Vec<String>,
}

impl DataPacks {
    /// The game's built-in data alone (`DataPackConfig.DEFAULT`).
    pub fn vanilla() -> Self {
        Self { packs: vec![vanilla_layer()], warnings: Vec::new() }
    }

    /// The packs in order, bottom first, for tests and other sources.
    pub fn from_packs(packs: Vec<LoadedPack>) -> Self {
        Self { packs, warnings: Vec::new() }
    }

    /// Reads every selected pack of `repo`.
    pub fn load(repo: &Repository) -> Self {
        let mut warnings = Vec::new();
        let mut packs = Vec::new();
        for pack in repo.selected() {
            if pack.id == VANILLA {
                packs.push(vanilla_layer());
                continue;
            }
            let loaded = load_pack(&pack.id, &pack.location, &pack.overlays, &mut |w| warnings.push(w));
            if loaded.ignored > 0 {
                warnings.push(format!(
                    "Data pack {} has {} worldgen file(s) (worldgen, structure); VoxelCraft \
                     keeps its own terrain and structures (FE-01, FE-02) and ignores them",
                    pack.id, loaded.ignored
                ));
            }
            packs.push(loaded);
        }
        Self { packs, warnings }
    }

    /// The selected packs' ids, bottom first.
    pub fn pack_ids(&self) -> impl Iterator<Item = &str> {
        self.packs.iter().map(|p| p.id.as_str())
    }

    pub(crate) fn unsupported_terrain(&self) -> Option<&str> {
        self.packs.iter().find_map(|p| p.unsupported_terrain.as_deref())
    }

    /// Whether anything above the built-in data is loaded.
    pub fn is_vanilla(&self) -> bool {
        self.packs.iter().all(|p| p.id == VANILLA || p.is_empty())
    }

    /// Where the vanilla pack sits (its index), if selected.
    pub fn vanilla_index(&self) -> Option<usize> {
        self.packs.iter().position(|p| p.id == VANILLA)
    }

    /// Every file of one of Java 26.3's data folders (`recipe`,
    /// `loot_table`, `advancement`, `function`, `predicate`,
    /// `item_modifier`, `tags/item`, `tags/function`, …) by its namespaced
    /// id, the highest pack winning. Tag folders give each tag's merged
    /// `values` as one `{"values": […]}` file. A file that fails to parse
    /// as a tag is left out with a logged error, as Java's `TagLoader`
    /// does. The vanilla pack's own files are built into the game and not
    /// listed, except its tags.
    pub fn files(&self, folder: &str) -> Vec<(String, Vec<u8>)> {
        self.layered(folder).into_iter().map(|(id, bytes, _)| (id, bytes)).collect()
    }

    /// v1.8 Track 6: one file of a data folder by its namespaced id, the
    /// highest pack's (the vanilla pack's own files are built in, so it
    /// gives none), without copying the others.
    pub fn file(&self, folder: &str, id: &str) -> Option<&[u8]> {
        let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let wanted = format!("{namespace}/{folder}/{path}{}", extension(folder));
        self.packs.iter().rev().filter(|p| p.id != VANILLA).find_map(|p| p.files.get(&wanted).map(Vec::as_slice))
    }

    /// v1.8 Track 6: the ids of a data folder's files, sorted.
    pub fn ids(&self, folder: &str) -> Vec<String> {
        let extension = extension(folder);
        let ids = self.packs.iter().filter(|p| p.id != VANILLA).flat_map(|p| p.files.keys());
        let mut out: Vec<String> = ids.filter_map(|path| file_id(path, folder, extension)).collect();
        out.sort();
        out.dedup();
        out
    }

    /// [`Self::files`] with, for each, whether the winning pack is above
    /// the vanilla pack (so it replaces a built-in file of that id).
    pub fn layered(&self, folder: &str) -> Vec<(String, Vec<u8>, bool)> {
        if folder.starts_with("tags/") {
            return self
                .tags(folder)
                .into_iter()
                .map(|(id, values)| {
                    let json = json!({"values": values.iter().map(TagValue::to_json).collect::<Vec<_>>()});
                    (id, json.to_string().into_bytes(), true)
                })
                .collect();
        }
        let extension = extension(folder);
        let vanilla = self.vanilla_index();
        let mut out: BTreeMap<String, (Vec<u8>, bool)> = BTreeMap::new();
        for (layer, pack) in self.packs.iter().enumerate() {
            if pack.id == VANILLA {
                continue;
            }
            for (path, bytes) in &pack.files {
                if let Some(id) = file_id(path, folder, extension) {
                    let above = vanilla.is_none_or(|v| layer > v);
                    out.insert(id, (bytes.clone(), above));
                }
            }
        }
        out.into_iter().map(|(id, (bytes, above))| (id, bytes, above)).collect()
    }

    /// Every tag of a tag folder (`tags/item`, …): each pack's file adds its
    /// values in pack order, a `replace` file clearing the ones below
    /// (`TagLoader.load`). Files that don't parse are left out with an
    /// error ("Couldn't read tag list …").
    pub fn tags(&self, folder: &str) -> BTreeMap<String, Vec<TagValue>> {
        let mut out: BTreeMap<String, Vec<TagValue>> = BTreeMap::new();
        for pack in &self.packs {
            for (path, bytes) in &pack.files {
                let Some(id) = file_id(path, folder, ".json") else { continue };
                match parse_tag_file(bytes) {
                    Ok((values, replace)) => {
                        let list = out.entry(id).or_default();
                        if replace {
                            list.clear();
                        }
                        list.extend(values);
                    }
                    Err(e) => log::error!("Couldn't read tag list {id} from {path} in data pack {}: {e}", pack.id),
                }
            }
        }
        out
    }
}

/// v1.7 Track 4 (DEF-05): Java 26.3's registries read from data packs
/// besides the worldgen ones (`RegistryDataLoader.WORLDGEN_REGISTRIES`'
/// other folders), whose files must parse for the world to load.
pub const REGISTRY_FOLDERS: [&str; 35] = [
    "chat_type",
    "trim_pattern",
    "trim_material",
    "trial_spawner",
    "wolf_variant",
    "wolf_sound_variant",
    "pig_variant",
    "pig_sound_variant",
    "frog_variant",
    "cat_variant",
    "cat_sound_variant",
    "cow_variant",
    "cow_sound_variant",
    "sulfur_cube_archetype",
    "chicken_variant",
    "chicken_sound_variant",
    "zombie_nautilus_variant",
    "painting_variant",
    "damage_type",
    "banner_pattern",
    "enchantment",
    "enchantment_provider",
    "jukebox_song",
    "instrument",
    "test_environment",
    "test_instance",
    "dialog",
    "world_clock",
    "timeline",
    "villager_trade",
    "trade_set",
    "decorated_pot_pattern",
    "block_transformer",
    // v1.9 Track 7: Java 26.4's new registries.
    "dispense_behavior",
    "block_sound_set",
];

impl DataPacks {
    /// v1.7 Track 4 (DEF-05): what fails `CreateWorldScreen.applyNewPackConfig`'s
    /// load of the selected packs (`WorldLoader.load` throwing, Java's "Data
    /// pack validation failed!"): a registry file that isn't JSON, in the
    /// worldgen folders (`dimension`, `dimension_type`, `worldgen/*`) or the
    /// other registries ([`REGISTRY_FOLDERS`], the top pack's file of each
    /// id). Static registries the game does not implement get a JSON
    /// check. The running game's registries get the reload checks too.
    pub fn validation_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.check_static_registries(&mut out);
        self.validate_reload(&mut out);
        out
    }

    pub(super) fn check_static_registries(&self, out: &mut Vec<String>) -> crate::world::custom_dimension::Catalog {
        out.extend(self.packs.iter().flat_map(|p| p.broken.iter().map(move |f| format!("{f} in {}", p.id))));
        // Loading a world also reads the static registries. Only the
        // registries VoxelCraft replaces at runtime need the reload check.
        let static_folders: Vec<_> = REGISTRY_FOLDERS
            .into_iter()
            .filter(|f| !matches!(*f, "dialog" | "dispense_behavior" | "block_sound_set"))
            .collect();
        self.check_registries(&static_folders, out);
        crate::world::custom_dimension::Catalog::read(self).unwrap_or_else(|e| {
            out.push(e);
            Default::default()
        })
    }

    pub(super) fn check_reads(&self, out: &mut Vec<String>) {
        out.extend(self.packs.iter().flat_map(|p| p.read_errors.iter().cloned()));
    }

    pub(super) fn check_registries(&self, folders: &[&str], out: &mut Vec<String>) {
        for &folder in folders {
            for (id, bytes) in self.files(folder) {
                match serde_json::from_slice::<Value>(&bytes) {
                    Err(_) => out.push(format!("{folder} {id}")),
                    Ok(v) if folder == "trim_pattern" && !super::recipes::valid_pattern(&v) => {
                        out.push(format!("{folder} {id}"))
                    }
                    // v1.9 Track 7: a dispense behaviour list decodes by its codec.
                    Ok(v)
                        if folder == "dispense_behavior"
                            && crate::world::dispense_behavior::Step::parse_list(&v).is_err() =>
                    {
                        out.push(format!("{folder} {id}"))
                    }
                    // and a block sound set by `BlockSoundSet.DIRECT_CODEC`.
                    Ok(v) if folder == "block_sound_set" && super::sound_sets::SoundSet::parse(&v).is_err() => {
                        out.push(format!("{folder} {id}"))
                    }
                    Ok(_) => {}
                }
            }
        }
    }
}

/// The file extension of a folder's files (`FileToIdConverter`).
pub fn extension(folder: &str) -> &'static str {
    match folder {
        "function" => ".mcfunction",
        "structure" => ".nbt",
        _ => ".json",
    }
}

/// `<ns>/<folder>/<path><ext>` to `ns:path`.
fn file_id(path: &str, folder: &str, extension: &str) -> Option<String> {
    let (namespace, rest) = path.split_once('/')?;
    let rest = rest.strip_prefix(folder)?.strip_prefix('/')?;
    let name = rest.strip_suffix(extension)?;
    (!name.is_empty()).then(|| format!("{namespace}:{name}"))
}

/// The vanilla pack's tag files, from the game's built-in tag tables (the
/// command tags and the tags advancement criteria name), so a pack's tag
/// without `replace` adds to vanilla's.
fn vanilla_layer() -> LoadedPack {
    let mut pack = LoadedPack { id: VANILLA.into(), ..LoadedPack::default() };
    for (kind, tags) in super::active::builtin_tags() {
        for (name, values) in tags {
            let file = json!({"values": values});
            pack.files.insert(format!("minecraft/tags/{kind}/{name}.json"), file.to_string().into_bytes());
        }
    }
    pack
}

/// `TagLoader.build`: each tag's elements, nested tags expanded, in order
/// without repeats. A tag missing a required element or tag isn't built
/// (logged: "Couldn't load tag … as it is missing following references").
/// `exists` says whether an element id is registered.
pub fn resolve_tags(
    tags: &BTreeMap<String, Vec<TagValue>>,
    exists: impl Fn(&str) -> bool,
) -> BTreeMap<String, Vec<String>> {
    let mut built: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut failed: std::collections::BTreeSet<String> = Default::default();
    // `DependencySorter`: build a tag after the tags it names.
    fn visit(
        id: &str,
        tags: &BTreeMap<String, Vec<TagValue>>,
        exists: &dyn Fn(&str) -> bool,
        built: &mut BTreeMap<String, Vec<String>>,
        failed: &mut std::collections::BTreeSet<String>,
        stack: &mut Vec<String>,
    ) {
        if built.contains_key(id) || failed.contains(id) || stack.iter().any(|s| s == id) {
            return;
        }
        let Some(values) = tags.get(id) else { return };
        stack.push(id.to_string());
        for v in values {
            if let Some(inner) = v.id.strip_prefix('#') {
                visit(inner, tags, exists, built, failed, stack);
            }
        }
        stack.pop();
        let mut out: Vec<String> = Vec::new();
        let mut missing = Vec::new();
        for v in values {
            match v.id.strip_prefix('#') {
                Some(inner) => match built.get(inner) {
                    Some(list) => {
                        for e in list {
                            if !out.contains(e) {
                                out.push(e.clone());
                            }
                        }
                    }
                    None if v.required => missing.push(v.id.clone()),
                    None => {}
                },
                None if exists(&v.id) => {
                    if !out.contains(&v.id) {
                        out.push(v.id.clone());
                    }
                }
                None if v.required => missing.push(v.id.clone()),
                None => {}
            }
        }
        if missing.is_empty() {
            built.insert(id.to_string(), out);
        } else {
            log::error!("Couldn't load tag {id} as it is missing following references: {}", missing.join(", "));
            failed.insert(id.to_string());
        }
    }
    for id in tags.keys() {
        visit(id, tags, &exists, &mut built, &mut failed, &mut Vec::new());
    }
    built
}
