//! Java 26.3's `PackRepository` for resource packs: the built-in `vanilla`
//! pack (the game's own art, sounds and text; `ClientPackSource`) and the
//! packs `FolderRepositorySource` finds in the `resourcepacks` folder, the
//! selection `Options.loadSelectedResourcePacks` restores and
//! `updateResourcePacks` saves, and `PackSelectionModel`, the Resource
//! Packs screen's two lists.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::meta::{self, Compatibility};
use super::zip::Zip;

/// The built-in pack's id.
pub const VANILLA: &str = "vanilla";

/// Where a pack's files come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The game's own resources (`VanillaPackResources`).
    Vanilla,
    /// A folder holding `pack.mcmeta` (`PathPackResources`).
    Folder(PathBuf),
    /// A `.zip` file (`FilePackResources`).
    Zip(PathBuf),
}

/// `Pack.Position`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Top,
    Bottom,
}

/// One pack the repository knows (`Pack`).
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    /// `vanilla`, or `file/` and the file or folder name.
    pub id: String,
    /// The title the screen shows: the file name, or `Default`.
    pub title: String,
    pub description: String,
    pub compatibility: Compatibility,
    pub source: Source,
    /// The overlay folders that apply, bottom first (`OverlayedPackResources`).
    pub overlays: Vec<String>,
    /// `PackSelectionConfig`: always selected, kept in place, and where a
    /// newly selected pack goes.
    pub required: bool,
    pub fixed: bool,
    pub position: Position,
}

impl Pack {
    /// `ClientPackSource`'s `vanilla`: required, at the bottom, not fixed
    /// (so it can be moved above other packs), with `resourcePack.vanilla.*`'s
    /// title and description.
    pub fn vanilla() -> Pack {
        Pack {
            id: VANILLA.into(),
            title: super::strings::get("resourcePack.vanilla.name"),
            description: super::strings::get("resourcePack.vanilla.description").replace("Minecraft", "VoxelCraft"),
            compatibility: Compatibility::Compatible,
            source: Source::Vanilla,
            overlays: Vec::new(),
            required: true,
            fixed: false,
            position: Position::Bottom,
        }
    }

    /// `pack.png` from the pack's root, if it has one.
    pub fn icon(&self) -> Option<Vec<u8>> {
        match &self.source {
            Source::Vanilla => None,
            Source::Folder(dir) => std::fs::read(dir.join("pack.png")).ok(),
            Source::Zip(path) => Zip::open(path).ok()?.read("pack.png"),
        }
    }

    /// `PackSource.decorate`: the description the screen shows under the
    /// title, with the pack's source after it.
    pub fn extended_description(&self) -> String {
        let source = match self.source {
            Source::Vanilla => "pack.source.builtin",
            _ => return self.description.clone(),
        };
        format!("{} ({})", self.description, super::strings::get(source))
    }
}

/// `FolderRepositorySource.discoverPacks` (with `PackDetector`) for one
/// entry of the packs folder: a folder with a `pack.mcmeta` file, or a
/// file whose name ends in `.zip`. Symbolic links are left out, as Java's
/// default `DirectoryValidator` (an empty `allowed_symlinks.txt`) rejects
/// them.
pub fn detect(path: &Path) -> Option<Pack> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let name = path.file_name()?.to_string_lossy().into_owned();
    if meta.file_type().is_symlink() {
        log::warn!("Ignoring potential pack entry: {} is a symbolic link", path.display());
        return None;
    }
    let (source, mcmeta) = if meta.is_dir() {
        let file = path.join("pack.mcmeta");
        if !file.is_file() {
            log::info!("Found non-pack entry '{}', ignoring", path.display());
            return None;
        }
        (Source::Folder(path.to_path_buf()), std::fs::read(file).ok()?)
    } else if meta.is_file() && name.ends_with(".zip") {
        let zip = Zip::open(path).map_err(|e| log::warn!("Can't open pack archive at {}: {e}", path.display())).ok()?;
        let Some(bytes) = zip.read("pack.mcmeta") else {
            log::warn!("Missing metadata in pack file/{name}");
            return None;
        };
        (Source::Zip(path.to_path_buf()), bytes)
    } else {
        log::info!("Found non-pack entry '{}', ignoring", path.display());
        return None;
    };
    let m = meta::read(&mcmeta).map_err(|e| log::warn!("Failed to read pack file/{name} metadata: {e}")).ok()?;
    Some(Pack {
        id: format!("file/{name}"),
        title: name,
        description: m.description,
        compatibility: m.compatibility,
        source,
        overlays: m.overlays,
        required: false,
        fixed: false,
        position: Position::Top,
    })
}

/// `PackRepository` for resource packs.
#[derive(Clone, Debug, Default)]
pub struct Repository {
    /// The packs folder (`resourcepacks` in the data folder); `None` when
    /// nothing is read from disk (scripted runs).
    pub dir: Option<PathBuf>,
    /// Every pack found, by id (Java's `TreeMap`).
    pub available: BTreeMap<String, Pack>,
    /// The selected packs' ids, bottom (lowest priority) first.
    pub selected: Vec<String>,
    /// Packs read from these paths too (the game's `--resource-pack`, for
    /// one session), as if they were in the folder.
    pub extra: Vec<PathBuf>,
    /// v1.13 Track 8: the mods whose `assets/` lie right above the game's
    /// own resources, in load order. They aren't packs the player picks, so
    /// the screen doesn't list them and the options don't save them.
    pub mods: Vec<std::sync::Arc<crate::mods::Mod>>,
}

impl Repository {
    /// A repository of `dir`'s packs, discovered now, with only `vanilla`
    /// selected.
    pub fn new(dir: Option<PathBuf>) -> Self {
        let mut r = Repository { dir, ..Default::default() };
        r.reload();
        r
    }

    /// `PackRepository.reload`: finds the packs again and keeps the
    /// selected ones still there. `FolderRepositorySource.loadPacks` makes
    /// the folder if it is missing.
    pub fn reload(&mut self) {
        let mut available = BTreeMap::new();
        available.insert(VANILLA.to_string(), Pack::vanilla());
        if let Some(dir) = &self.dir {
            let _ = std::fs::create_dir_all(dir);
            match std::fs::read_dir(dir) {
                Ok(entries) => {
                    for entry in entries.flatten() {
                        if let Some(pack) = detect(&entry.path()) {
                            available.insert(pack.id.clone(), pack);
                        }
                    }
                }
                Err(e) => log::warn!("Failed to list packs in {}: {e}", dir.display()),
            }
        }
        for path in &self.extra {
            if let Some(pack) = detect(path) {
                available.entry(pack.id.clone()).or_insert(pack);
            }
        }
        self.available = available;
        let selected = std::mem::take(&mut self.selected);
        self.set_selected(&selected);
    }

    /// `PackRepository.setSelected` (`rebuildSelected`): the packs named
    /// that exist, in order, then each required pack missing from them at
    /// its position.
    pub fn set_selected(&mut self, ids: &[String]) {
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            if self.available.contains_key(id) && !out.contains(id) {
                out.push(id.clone());
            }
        }
        for pack in self.available.values() {
            if pack.required && !out.contains(&pack.id) {
                let at = insert_at(&out, pack.position, false, |id| self.config(id));
                out.insert(at, pack.id.clone());
            }
        }
        self.selected = out;
    }

    fn config(&self, id: &str) -> (bool, Position) {
        self.available.get(id).map_or((false, Position::Top), |p| (p.fixed, p.position))
    }

    pub fn pack(&self, id: &str) -> Option<&Pack> {
        self.available.get(id)
    }

    /// The selected packs, bottom first.
    pub fn selected_packs(&self) -> impl Iterator<Item = &Pack> {
        self.selected.iter().filter_map(|id| self.available.get(id))
    }

    /// `Options.loadSelectedResourcePacks`: selects the packs `options`
    /// lists (`resourcePacks`), looking a name up as `file/` and the name
    /// when it isn't an id. A pack that is gone, or that became incompatible
    /// without being in `incompatible` (`incompatibleResourcePacks`), is
    /// dropped from the options; one that became compatible again leaves
    /// `incompatible`.
    pub fn load_selected(&mut self, options: &mut PackOptions) {
        let mut selected: Vec<String> = Vec::new();
        let mut kept = Vec::new();
        for id in std::mem::take(&mut options.resource_packs) {
            let pack = self
                .available
                .get(&id)
                .or_else(|| (!id.starts_with("file/")).then(|| self.available.get(&format!("file/{id}"))).flatten());
            match pack {
                None => log::warn!("Removed resource pack {id} from options because it doesn't seem to exist anymore"),
                Some(p) if !p.compatibility.is_compatible() && !options.incompatible.contains(&id) => {
                    log::warn!("Removed resource pack {id} from options because it is no longer compatible")
                }
                Some(p) if p.compatibility.is_compatible() && options.incompatible.contains(&id) => {
                    log::info!("Removed resource pack {id} from incompatibility list because it's now compatible");
                    options.incompatible.retain(|i| i != &id);
                    kept.push(id);
                }
                Some(p) => {
                    if !selected.contains(&p.id) {
                        selected.push(p.id.clone());
                    }
                    kept.push(id);
                }
            }
        }
        options.resource_packs = kept;
        self.set_selected(&selected);
    }

    /// `Options.updateResourcePacks`: the options for the selection (the
    /// packs not fixed in place, bottom first, and those of them that are
    /// incompatible). Returns whether the pack list changed, which is
    /// when Java reloads the resources.
    pub fn update_options(&self, options: &mut PackOptions) -> bool {
        let old = std::mem::take(&mut options.resource_packs);
        options.incompatible.clear();
        for pack in self.selected_packs().filter(|p| !p.fixed) {
            options.resource_packs.push(pack.id.clone());
            if !pack.compatibility.is_compatible() {
                options.incompatible.push(pack.id.clone());
            }
        }
        options.resource_packs != old
    }
}

/// `Pack.Position.insert`'s index for a pack whose default position is
/// `position` (opposite when `reverse`, for the screen's top-first lists):
/// past the fixed packs held at that end.
fn insert_at(list: &[String], position: Position, reverse: bool, config: impl Fn(&str) -> (bool, Position)) -> usize {
    let side = if reverse {
        match position {
            Position::Top => Position::Bottom,
            Position::Bottom => Position::Top,
        }
    } else {
        position
    };
    let held = |id: &String| {
        let (fixed, pos) = config(id);
        fixed && pos == position
    };
    match side {
        Position::Bottom => list.iter().position(|id| !held(id)).unwrap_or(list.len()),
        Position::Top => list.iter().rposition(|id| !held(id)).map_or(0, |i| i + 1),
    }
}

/// The options Java keeps for resource packs: `resourcePacks` and
/// `incompatibleResourcePacks`, each a JSON list of pack ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackOptions {
    pub resource_packs: Vec<String>,
    pub incompatible: Vec<String>,
}

/// `Options.readListOfStrings`: a JSON list of strings; anything else
/// reads as an empty list.
pub fn read_list(value: &str) -> Vec<String> {
    match serde_json::from_str::<serde_json::Value>(value) {
        Ok(serde_json::Value::Array(a)) => a
            .iter()
            .filter_map(|v| match v {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                serde_json::Value::Bool(b) => Some(b.to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The list as `options.txt` holds it (Gson's `toJson`).
pub fn write_list(list: &[String]) -> String {
    serde_json::to_string(list).unwrap_or_else(|_| "[]".into())
}

/// `PackSelectionModel`: the screen's Available and Selected lists, the
/// selected one top (highest priority) first. Nothing reaches the
/// repository until [`SelectionModel::commit`] (Done).
#[derive(Clone, Debug)]
pub struct SelectionModel {
    pub selected: Vec<String>,
    pub unselected: Vec<String>,
}

impl SelectionModel {
    pub fn new(repo: &Repository) -> Self {
        let selected: Vec<String> = repo.selected.iter().rev().cloned().collect();
        let unselected = repo.available.keys().filter(|id| !selected.contains(id)).cloned().collect();
        SelectionModel { selected, unselected }
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.iter().any(|s| s == id)
    }

    fn list(&mut self, id: &str) -> &mut Vec<String> {
        if self.is_selected(id) { &mut self.selected } else { &mut self.unselected }
    }

    /// `EntryBase.toggleSelection`: moves the pack to the other list at its
    /// position (a newly selected pack goes to the top).
    fn toggle(&mut self, repo: &Repository, id: &str) {
        let Some(pack) = repo.pack(id) else { return };
        let from_selected = self.is_selected(id);
        self.list(id).retain(|i| i != id);
        let other = if from_selected { &mut self.unselected } else { &mut self.selected };
        let at = insert_at(other, pack.position, true, |i| repo.config(i));
        other.insert(at, id.to_string());
    }

    /// `canSelect`.
    pub fn can_select(&self, id: &str) -> bool {
        !self.is_selected(id)
    }

    /// `canUnselect`: selected and not required.
    pub fn can_unselect(&self, repo: &Repository, id: &str) -> bool {
        self.is_selected(id) && !repo.pack(id).is_some_and(|p| p.required)
    }

    pub fn select(&mut self, repo: &Repository, id: &str) {
        if self.can_select(id) {
            self.toggle(repo, id);
        }
    }

    pub fn unselect(&mut self, repo: &Repository, id: &str) {
        if self.can_unselect(repo, id) {
            self.toggle(repo, id);
        }
    }

    fn index(&self, id: &str) -> Option<(bool, usize)> {
        self.selected
            .iter()
            .position(|i| i == id)
            .map(|i| (true, i))
            .or_else(|| self.unselected.iter().position(|i| i == id).map(|i| (false, i)))
    }

    /// `canMoveUp`: not first in its list and not below a fixed pack.
    pub fn can_move_up(&self, repo: &Repository, id: &str) -> bool {
        let Some((sel, i)) = self.index(id) else { return false };
        let list = if sel { &self.selected } else { &self.unselected };
        i > 0 && !repo.pack(&list[i - 1]).is_some_and(|p| p.fixed)
    }

    /// `canMoveDown`.
    pub fn can_move_down(&self, repo: &Repository, id: &str) -> bool {
        let Some((sel, i)) = self.index(id) else { return false };
        let list = if sel { &self.selected } else { &self.unselected };
        i + 1 < list.len() && !repo.pack(&list[i + 1]).is_some_and(|p| p.fixed)
    }

    pub fn move_up(&mut self, repo: &Repository, id: &str) {
        if self.can_move_up(repo, id) {
            self.shift(id, -1);
        }
    }

    pub fn move_down(&mut self, repo: &Repository, id: &str) {
        if self.can_move_down(repo, id) {
            self.shift(id, 1);
        }
    }

    fn shift(&mut self, id: &str, by: isize) {
        let list = self.list(id);
        if let Some(i) = list.iter().position(|x| x == id) {
            let item = list.remove(i);
            list.insert((i as isize + by) as usize, item);
        }
    }

    /// `findNewPacks`: the repository read again; packs that went are
    /// dropped, new ones join the Available list.
    pub fn find_new_packs(&mut self, repo: &mut Repository) {
        repo.reload();
        self.selected.retain(|id| repo.available.contains_key(id));
        self.unselected = repo.available.keys().filter(|id| !self.selected.contains(id)).cloned().collect();
    }

    /// `commit`: the repository's selection becomes the Selected list,
    /// bottom first.
    pub fn commit(&self, repo: &mut Repository) {
        let ids: Vec<String> = self.selected.iter().rev().cloned().collect();
        repo.set_selected(&ids);
    }
}
