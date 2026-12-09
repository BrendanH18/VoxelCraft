//! The data-pack harness the pack tests share. The packs a world installs
//! are the process's data, so a test that installs one holds `lock()`,
//! which puts the built-in data back when dropped.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use voxelcraft::datapack::{self, DataPackConfig, PackManager};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Holds the lock; puts the built-in data back when dropped.
pub struct Installed(MutexGuard<'static, ()>);

impl Drop for Installed {
    fn drop(&mut self) {
        datapack::active::reset();
    }
}

pub fn lock() -> Installed {
    Installed(ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()))
}

pub const MCMETA: &str = r#"{"pack":{"description":"Test pack","min_format":129,"max_format":129}}"#;

/// An empty world folder `vc-{prefix}-{name}-{pid}` in the temp dir, with its `datapacks` folder.
pub fn world_dir(prefix: &str, name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vc-{prefix}-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("datapacks")).unwrap();
    dir
}

/// Writes pack `name` into the world's `datapacks`, replacing whatever was there.
pub fn pack(world: &Path, name: &str, files: &[(&str, &str)]) {
    let root = world.join("datapacks").join(name);
    let _ = std::fs::remove_dir_all(&root);
    let mut all = vec![("pack.mcmeta", MCMETA)];
    all.extend_from_slice(files);
    for (path, text) in all {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

pub fn install(world: &Path) -> PackManager {
    let manager = PackManager::open(Some(world), &DataPackConfig::default());
    manager.install();
    manager
}
