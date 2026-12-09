//! Data packs (DEF-05, the data half; v1.6 Track 1): a world's
//! `datapacks/` folder and the built-in `vanilla` pack
//! ([`repository`]), Java 26.3's `pack.mcmeta` and pack format
//! ([`format`]), the selected packs' merged files ([`files`]), and what
//! they change in the running game ([`active`]): recipes ([`recipes`]),
//! loot tables, tags and advancements. v1.7 Track 2: the loot tables the
//! game rolls for blocks, mobs, fishing and gifts ([`game_loot`]) and the
//! tags blocks and mobs behave by ([`game_tags`]).
//!
//! Other systems read a folder with [`DataPacks::files`] and register
//! with [`active::on_reload`] to hear of each (re)load.

pub mod active;
pub mod files;
pub mod format;
pub mod game_loot;
pub mod game_tags;
pub mod recipes;
pub mod repository;
pub mod sound_sets;
mod zip;

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use active::{generation, on_reload};
pub use files::{DataPacks, LoadedPack, TagValue};
pub use repository::{DATAPACK_DIR, DataPackConfig, Location, Pack, Repository, Source, VANILLA};
pub use zip::write_stored as zip_stored;

/// An id without `minecraft:`.
pub fn bare(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// One world's packs: the repository, the configuration saved with the
/// world and the loaded files of the selection (`MinecraftServer`'s
/// `packRepository`, `worldData.getDataConfiguration()` and resources).
#[derive(Debug)]
pub struct PackManager {
    pub repository: Repository,
    config: DataPackConfig,
    packs: Arc<DataPacks>,
    /// A selection a command asked to reload with (`ReloadCommand.reloadPacks`).
    pending: Option<Vec<String>>,
}

impl Default for PackManager {
    fn default() -> Self {
        Self::none()
    }
}

impl PackManager {
    /// The built-in pack alone, with no folder (a LAN guest, which uses
    /// the host's data, and the title screen).
    pub fn none() -> Self {
        let mut repository = Repository::new(None);
        repository.reload();
        Self { repository, config: DataPackConfig::default(), packs: Arc::new(DataPacks::vanilla()), pending: None }
    }

    /// Opens a world's packs: `world_dir/datapacks` read, the saved
    /// configuration applied (`configurePackRepository`, its lines logged)
    /// and the selection loaded. [`Self::install`] makes it the game's data.
    pub fn open(world_dir: Option<&Path>, saved: &DataPackConfig) -> Self {
        let mut repository = Repository::new(world_dir.map(|d| d.join(DATAPACK_DIR)));
        let config = repository.configure(saved, |line| log::info!("{line}"));
        for w in &repository.warnings {
            log::warn!("{w}");
        }
        let packs = Arc::new(load(&repository));
        Self { repository, config, packs, pending: None }
    }

    /// Makes these packs the running game's data.
    pub fn install(&self) {
        active::install(self.packs.clone());
    }

    /// The `DataPacks` the world saves.
    pub fn config(&self) -> &DataPackConfig {
        &self.config
    }

    pub fn packs(&self) -> &Arc<DataPacks> {
        &self.packs
    }

    /// The world's `datapacks/` folder.
    pub fn dir(&self) -> Option<PathBuf> {
        self.repository.dir().map(Path::to_path_buf)
    }

    /// Asks for a reload with `selected` once the command finishes.
    pub fn request_reload(&mut self, selected: Vec<String>) {
        self.pending = Some(selected);
    }

    pub fn take_request(&mut self) -> Option<Vec<String>> {
        self.pending.take()
    }

    /// `MinecraftServer.reloadResources`: selects `ids`, saves the new
    /// configuration, loads and installs the packs.
    pub fn reload_with<S: AsRef<str>>(&mut self, ids: &[S]) {
        self.repository.set_selected(ids);
        self.config = self.repository.config();
        self.packs = Arc::new(load(&self.repository));
        self.install();
    }

    /// `/datapack create <id> <description>`: a new empty pack folder.
    pub fn create(&mut self, id: &str, description: &str) -> Result<(), CreateError> {
        let dir = self.dir().ok_or(CreateError::Io)?;
        create_pack(&dir, id, description)
    }
}

fn load(repository: &Repository) -> DataPacks {
    let packs = DataPacks::load(repository);
    for w in &packs.warnings {
        log::warn!("{w}");
    }
    packs
}

/// Why `/datapack create` failed (`DataPackCommand`'s errors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateError {
    /// `commands.datapack.create.invalid_name`.
    InvalidName,
    /// `commands.datapack.create.invalid_full_name`.
    InvalidFullName,
    AlreadyExists,
    Io,
}

impl CreateError {
    pub fn message(self, id: &str) -> String {
        match self {
            Self::InvalidName => format!("Invalid characters in new pack name '{id}'"),
            Self::InvalidFullName => format!("Invalid new pack name '{id}'"),
            Self::AlreadyExists => format!("Pack with name '{id}' already exists"),
            Self::Io => format!("Can't create pack with name '{id}'. Check logs"),
        }
    }
}

/// `FileUtil.isValidPathSegment`: `[-._a-z0-9]+`, not `.` or `..`.
fn valid_segment(id: &str) -> bool {
    id != "."
        && id != ".."
        && !id.is_empty()
        && id.bytes().all(|b| matches!(b, b'-' | b'.' | b'_' | b'a'..=b'z' | b'0'..=b'9'))
}

/// `FileUtil.isPathPartPortable`: not ending in `.` nor one of Windows'
/// reserved names (`RESERVED_WINDOWS_FILENAMES`).
fn portable(id: &str) -> bool {
    if id.ends_with('.') {
        return false;
    }
    let stem = id.split('.').next().unwrap_or(id).to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "COM" | "CLOCK$" | "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    !reserved
}

/// `DataPackCommand.createPack`: `dir/<id>/pack.mcmeta` and `data/`.
pub fn create_pack(dir: &Path, id: &str, description: &str) -> Result<(), CreateError> {
    if !valid_segment(id) {
        return Err(CreateError::InvalidName);
    }
    if !portable(id) {
        return Err(CreateError::InvalidFullName);
    }
    let pack = dir.join(id);
    if pack.exists() {
        return Err(CreateError::AlreadyExists);
    }
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::create_dir(&pack))
        .and_then(|()| std::fs::create_dir(pack.join("data")))
        .and_then(|()| std::fs::write(pack.join("pack.mcmeta"), repository::new_pack_mcmeta(description)));
    written.map_err(|e| {
        log::warn!("Failed to create pack at {}: {e}", dir.display());
        CreateError::Io
    })
}

#[cfg(test)]
mod tests;
