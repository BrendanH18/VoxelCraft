//! v1.0 R17 (UX-05b): a Nether and End save made by v0.18, the last release
//! before 1.0 (`tests/fixtures/saves/dimensions-v0.18`, made on Boat by
//! `tools/save_fixtures/make-dimension-fixture.sh v0.18` with that tag's own
//! game). The world was created in the Nether, built in, saved by closing
//! the window, opened in the End, built in, saved, and opened and closed
//! once more. This build opens both dimensions with their blocks, chest,
//! furnace and the End's dragon fight, saves and reloads them without loss,
//! and moves both into region records (Optimize World, and the same records
//! the game's first save writes), from which they reopen whole.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::IVec3;
use serde_json::Value;
use voxelcraft::optimize::{self, Progress};
use voxelcraft::world::block::Block;
use voxelcraft::world::region::{REGION_DIR, RegionStore};
use voxelcraft::world::storage::{LevelInfo, SavedChunks, Storage, VERSION_KEY};
use voxelcraft::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::world::{REGION_KEY, World};

const FIXTURE: &str = "dimensions-v0.18";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves").join(FIXTURE)
}

fn manifest() -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("manifest.json")).unwrap()).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to.join(entry.file_name()));
        } else {
            std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

fn copy_world(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voxelcraft-save-dimensions-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&root().join("world"), &dir);
    dir
}

fn pos(v: &Value) -> IVec3 {
    let a: Vec<i32> = v.as_array().unwrap().iter().map(|n| n.as_i64().unwrap() as i32).collect();
    IVec3::new(a[0], a[1], a[2])
}

fn block_at(chunks: &SavedChunks, p: IVec3) -> Option<Block> {
    let chunk = chunks.get(&p.div_euclid(IVec3::splat(32)))?;
    let l = p.rem_euclid(IVec3::splat(32));
    Some(chunk.get(l.x as usize, l.y as usize, l.z as usize))
}

/// Every block a dimension's build placed, and its chest and furnace in the
/// level file.
fn check_build(d: &str, chunks: &SavedChunks, level: &LevelInfo) {
    for b in manifest()[d].as_array().unwrap() {
        let (name, at) = (b["name"].as_str().unwrap(), pos(&b["pos"]));
        let want = Block::from_name(name).unwrap_or_else(|| panic!("{name}"));
        let saved = block_at(chunks, at).unwrap_or_else(|| panic!("{d}: {name} at {at} not saved"));
        assert_eq!(saved.base(), want.base(), "{d}: {name} at {at} is {}", saved.name());
    }
    assert!(level.props["chests"].starts_with("12,100,8="), "{d}: the chest");
    let furnace = manifest()[d].as_array().unwrap().iter().find(|b| b["name"] == "furnace").map(|b| pos(&b["pos"]));
    let furnace = furnace.unwrap();
    assert!(level.props["furnaces"].starts_with(&format!("{},{},{}=", furnace.x, furnace.y, furnace.z)), "{d}");
}

#[test]
fn the_fixture_was_made_by_v0_18_and_stays_small() {
    let m = manifest();
    assert_eq!(m["tag"], "v0.18");
    assert_eq!(m["commit"].as_str().map(str::len), Some(40));
    for run in ["nether", "end", "reopen"] {
        assert_eq!(m["runs"][run], 0, "the {run} run quit cleanly");
    }
    let size: u64 = ["level.txt", "nether/level.txt", "nether/chunks.bin", "end/level.txt", "end/chunks.bin"]
        .iter()
        .map(|f| std::fs::metadata(root().join("world").join(f)).unwrap().len())
        .sum();
    assert!(size < 200_000, "{size} bytes");
}

#[test]
fn nether_and_end_open_with_their_builds_and_the_dragon_fight() {
    let dir = copy_world("open");
    let level = Storage::new(&dir).load_level().unwrap();
    assert_eq!((level.seed, level.props["dimension"].as_str()), (20261129, "end"), "saved in the End");
    assert_eq!(level.props["version"], "0.18.0");
    let (p, _, _) = level.player.unwrap();
    assert!(p.distance(glam::DVec3::new(8.5, 100.0, 8.5)) < 1e-6, "the player where the End run left it");
    for (d, name) in [(Dimension::Nether, "nether"), (Dimension::End, "end")] {
        let storage = Storage::new(optimize::dimension_dir(&dir, d));
        let chunks = storage.load_chunks().unwrap();
        assert_eq!(chunks.len().to_string(), manifest()["trimmed"][name][0].as_str().unwrap(), "{name}");
        check_build(name, &chunks, &storage.load_level().unwrap());
    }
    let end = Storage::new(dir.join("end")).load_level().unwrap();
    assert!(end.props["dragon"].starts_with("1,"), "the End's fight state");
    assert_eq!(end.props["end_crystals"].split(';').count(), 10, "the pillars' crystals");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nether_and_end_save_and_reload_without_loss() {
    let dir = copy_world("resave");
    for d in [Dimension::Nether, Dimension::End] {
        let storage = Storage::new(optimize::dimension_dir(&dir, d));
        let (level, chunks) = (storage.load_level().unwrap(), storage.load_chunks().unwrap());
        let list: Vec<_> = chunks.iter().map(|(p, c)| (*p, c.clone())).collect();
        storage.save(&level, &list).unwrap();
        let (again, reread) = (storage.load_level().unwrap(), storage.load_chunks().unwrap());
        // Every key comes back; the save names this version as its writer.
        assert_eq!(again.props[VERSION_KEY], env!("CARGO_PKG_VERSION"), "{d:?}");
        let keys: std::collections::BTreeSet<_> = again.props.keys().chain(level.props.keys()).collect();
        for k in keys.into_iter().filter(|k| k.as_str() != VERSION_KEY) {
            assert_eq!(again.props.get(k), level.props.get(k), "{d:?}: {k}");
        }
        assert_eq!(reread.len(), chunks.len());
        for (p, c) in &chunks {
            let r = &reread[p];
            for i in (0..32 * 32 * 32).step_by(3) {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                assert_eq!(r.get(x, y, z), c.get(x, y, z), "{d:?} {p}");
            }
        }
        assert_eq!(storage.load_level_old().unwrap().props, level.props, "{d:?}: level.txt_old kept");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nether_and_end_move_into_region_records_and_reopen() {
    let dir = copy_world("regions");
    let before: BTreeMap<_, _> = [Dimension::Nether, Dimension::End]
        .into_iter()
        .map(|d| {
            let s = Storage::new(optimize::dimension_dir(&dir, d));
            (d.name(), (s.load_chunks().unwrap(), s.load_level().unwrap()))
        })
        .collect();
    let progress = Progress::default();
    optimize::run(&dir, false, &progress).unwrap();
    let total: usize = before.values().map(|(c, _)| c.len()).sum();
    assert_eq!((progress.converted(), progress.skipped(), progress.total()), (total, 0, total));
    for d in [Dimension::Nether, Dimension::End] {
        assert!(progress.dimension_progress(d) > 0.0, "{d:?}");
    }
    for d in [Dimension::Nether, Dimension::End] {
        let (chunks, level) = &before[d.name()];
        let ddir = optimize::dimension_dir(&dir, d);
        let storage = Storage::new(&ddir);
        assert!(!ddir.join("chunks.bin").exists() && ddir.join("chunks.bin_old").exists(), "{d:?}");
        let migrated = storage.load_level().unwrap();
        assert_eq!(migrated.props[REGION_KEY], "", "{d:?}");
        assert_eq!(migrated.props.get("dragon"), level.props.get("dragon"), "{d:?}: the fight stays");
        assert_eq!(migrated.props["end_crystals"], level.props["end_crystals"], "{d:?}");
        // Reopened from the records as the game opens a dimension.
        let root_level = Storage::new(&dir).load_level().unwrap();
        let generation = Generation::from_prop(root_level.props.get(Generation::KEY).map(String::as_str));
        let generator = Generator::with_generation(level.seed, d, generation);
        let mut world = World::new_headless(Arc::new(generator), Default::default(), 1);
        let (store, damage) = RegionStore::open(ddir.join(REGION_DIR), false).unwrap();
        assert!(damage.is_empty());
        let owned = migrated.props.get(REGION_KEY).map(|t| World::parse_region_chunks(t));
        world.attach_regions(store, owned, 0, false);
        world.load_chests(&migrated.props["chests"]);
        world.load_furnaces(&migrated.props["furnaces"]);
        let mut columns: Vec<_> = chunks.keys().map(|c| glam::IVec2::new(c.x, c.z)).collect();
        columns.sort_unstable_by_key(|c| (c.x, c.y));
        columns.dedup();
        for c in columns {
            world.load_test_column(c, 60);
        }
        for (p, c) in chunks {
            for i in (0..32 * 32 * 32).step_by(5) {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                let at = *p * 32 + IVec3::new(x as i32, y as i32, z as i32);
                assert_eq!(world.get_block(at), Some(c.get(x, y, z)), "{d:?}: {at}");
            }
        }
        assert!(world.chest(IVec3::new(12, 100, 8)).is_some(), "{d:?}: the chest came back from its record");
        assert!(world.furnaces_to_string().contains(",100,4="), "{d:?}: the furnace came back from its record");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
