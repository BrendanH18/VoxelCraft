//! Set down the seed and world settings before attaching writable region
//! files. A chunk can leave memory long before the first periodic save.
//! The regular save replaces this small record and drops its marker.
use super::*;
use crate::app::{save, world_options};
use crate::world::storage::{CHUNKS_FILE, CUSTOM_DIMENSIONS_DIR, DIMENSION_DIRS, LEVEL_FILE, LEVEL_OLD};
use std::fs;
use std::io;
use std::path::Path;

pub(super) const INITIAL: &str = "initial_level";
pub(in crate::app) const STAGING: &str = ".replacing";

pub(super) fn new_seed(new: Option<&title::NewWorld>, args: &Args) -> u64 {
    new.and_then(|n| n.seed).or(args.seed).unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
    })
}

impl WorldData {
    /// Called under the session lock, after validation and before either
    /// a desktop owner or a dedicated server can open the first level.
    pub(in crate::app) fn initialize(
        &mut self,
        storage: &Storage,
        new: Option<&title::NewWorld>,
        args: &Args,
        mods: &voxelcraft::mods::Installed,
    ) -> Result<(), String> {
        if self.existing.is_some() {
            return Ok(());
        }
        let (options, bonus) = world_options::starting(None, new, args)?;
        let mut props = std::collections::BTreeMap::new();
        let mode = new.map(|n| n.mode).or(args.mode).unwrap_or_default();
        let hardcore = starting_hardcore(new, false, args, &props);
        let allow = commands::starting_allow_commands(new, None, args, mode, hardcore);
        let default_mode = commands::starting_default_mode(new, None, mode, hardcore);
        commands::record(&mut props, allow, default_mode);
        if let Some(new) = new {
            props.insert("name".into(), new.name.clone());
            props.insert("difficulty".into(), new.difficulty.name().into());
        }
        if !self.safe_mode
            && let Some(record) = voxelcraft::mods::world::record(mods, &[])
        {
            props.insert(voxelcraft::mods::manifest::WORLD_KEY.into(), record);
        }
        props.insert("mode".into(), mode.name().into());
        props.insert("hardcore".into(), hardcore.to_string());
        props.insert("gamerules".into(), initial_rules(new, args).serialize());
        props.insert("datapacks".into(), self.data_packs.config_for_save().serialize());
        // This is a modern level with zero chunks in the level file. A
        // missing ownership list would mean that it holds *every* chunk's
        // inventory and entities, hiding anything written on eviction.
        props.insert(crate::world::REGION_KEY.into(), String::new());
        props.insert(crate::world::GENERATION_KEY.into(), "0".into());
        props.insert("terrain".into(), "2".into());
        props.insert(INITIAL.into(), "1".into());
        save::record_generation(&mut props, Generation::LATEST);
        options.to_props(&mut props);
        bonus.to_props(&mut props);
        let level = LevelInfo { seed: new_seed(new, args), player: None, props };
        let result = if args.new_world && args.server.is_none() {
            replace(storage.dir(), &level)
        } else {
            storage.save_level(&level)
        };
        result.map_err(|e| format!("Can't initialize the world in {}: {e}", storage.dir().display()))?;
        self.existing = Some(level);
        Ok(())
    }
}

pub(super) fn initial_rules(new: Option<&title::NewWorld>, args: &Args) -> GameRules {
    let mut rules = new.map_or_else(GameRules::default, |n| (*n.rules).clone());
    apply_rules(&mut rules, args);
    rules
}

/// Stage the new level and move the replaced records aside on the same
/// filesystem. Keep the old root in place until the very last rename.
/// Neither an old recovery file nor a legacy chunks.bin may be grafted
/// onto the new seed. Never move the lock or the world's data packs.
fn replace(dir: &Path, level: &LevelInfo) -> io::Result<()> {
    let stage = dir.join(STAGING);
    // A crash after the final rename can leave just the replaced files.
    // read_level already ruled out links and an unfinished transaction.
    // Keep unrecognized leftovers intact rather than deleting a directory
    // we didn't create in this session.
    if stage.try_exists()? && fs::remove_dir(&stage).is_err() {
        let stamp = crate::world::storage::unix_secs();
        let old = dir.join(format!(".replaced-{stamp}"));
        if old.try_exists()? || !stage.is_dir() {
            return Err(io::Error::other(format!("couldn't move {} aside", stage.display())));
        }
        fs::rename(&stage, &old)?;
        log::warn!("kept the previous replacement files in {}", old.display());
    }
    fs::create_dir(&stage)?;
    let mut moved = Vec::new();
    let result = (|| {
        Storage::for_world(&stage).save_level(level)?;
        let records = [
            crate::world::region::REGION_DIR,
            CUSTOM_DIMENSIONS_DIR,
            voxelcraft::mods::storage::DIR,
            CHUNKS_FILE,
            LEVEL_OLD,
        ];
        for name in DIMENSION_DIRS.into_iter().chain(records) {
            let path = dir.join(name);
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            let file = matches!(name, CHUNKS_FILE | LEVEL_OLD);
            if crate::world::storage::is_link(&path) || (if file { !meta.is_file() } else { !meta.is_dir() }) {
                return Err(io::Error::other(format!("unexpected entry at {}", path.display())));
            }
            // A player may have created an unrelated "end" or "nether"
            // folder. Only replace it when it holds world data.
            if DIMENSION_DIRS.contains(&name) {
                let old = Storage::new(&path);
                if !old.exists() && !old.has_chunks_without_level() {
                    continue;
                }
            }
            fs::rename(&path, stage.join(name))?;
            moved.push(name);
        }
        fs::rename(stage.join(LEVEL_FILE), dir.join(LEVEL_FILE))
    })();
    if result.is_err() {
        for name in moved.into_iter().rev() {
            fs::rename(stage.join(name), dir.join(name))
                .map_err(|e| io::Error::other(format!("couldn't restore {name} from {}: {e}", stage.display())))?;
        }
    }
    if let Err(e) = fs::remove_dir_all(&stage) {
        log::warn!("couldn't remove {} after replacing the world: {e}", stage.display());
    }
    result
}
