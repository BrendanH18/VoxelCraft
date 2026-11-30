//! v1.0 R17 (UX-03a): Optimize World ([`voxelcraft::optimize`], Java's
//! `WorldUpgrader`) over a world saved by every tagged release v0.8.0–v0.18
//! (the save fixtures of `tests/save_compat.rs`): every `chunks.bin` chunk
//! moves into region records and counts as upgraded, the old files are
//! kept, and the world reopens from its records with its blocks, chest,
//! mobs and dropped stack. A second run finds every record current and
//! skips it, as Java skips chunks already at the current data version.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::IVec3;
use serde_json::Value;
use voxelcraft::entity::{Entities, MobKind};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::optimize::{self, Progress, Stage};
use voxelcraft::world::region::{REGION_DIR, RegionStore};
use voxelcraft::world::storage::{SavedChunks, Storage};
use voxelcraft::world::terrain::Generator;
use voxelcraft::world::{GENERATION_KEY, REGION_KEY, World};

const RELEASES: [&str; 11] =
    ["v0.8.0", "v0.9", "v0.10", "v0.11", "v0.12", "v0.13", "v0.14", "v0.15", "v0.16", "v0.17", "v0.18"];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves")
}

fn manifest(tag: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(fixtures().join(tag).join("manifest.json")).unwrap()).unwrap()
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

fn copy_world(tag: &str, what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voxelcraft-optimize-{what}-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&fixtures().join(tag).join("world"), &dir);
    dir
}

fn pos(v: &Value) -> IVec3 {
    let a: Vec<i32> = v.as_array().unwrap().iter().map(|n| n.as_i64().unwrap() as i32).collect();
    IVec3::new(a[0], a[1], a[2])
}

/// The world as the game opens one with region storage: the level file's
/// state for the chunks it names, everything else from the records.
fn reopen(dir: &Path, props: &BTreeMap<String, String>, seed: u64, around: &SavedChunks) -> (World, Entities) {
    let mut world = World::new_headless(Arc::new(Generator::new(seed)), Default::default(), 1);
    let (store, damage) = RegionStore::open(dir.join(REGION_DIR), false).unwrap();
    assert!(damage.is_empty());
    let owned = props.get(REGION_KEY).map(|t| World::parse_region_chunks(t));
    let generation = props.get(GENERATION_KEY).and_then(|g| g.parse().ok()).unwrap_or(0);
    world.attach_regions(store, owned, generation, false);
    if let Some(c) = props.get("chests") {
        world.load_chests(c);
    }
    let mut entities = Entities::new(seed);
    entities.load_props(props);
    if let Some(t) = props.get("stored_index") {
        entities.load_stored_index(t);
    }
    let mut columns: Vec<(i32, i32)> = around.keys().map(|c| (c.x, c.z)).collect();
    columns.extend((-2..=2).flat_map(|x| (-1..=2).map(move |z| (x, z))));
    columns.sort_unstable();
    columns.dedup();
    for (x, z) in columns {
        world.load_test_column(glam::IVec2::new(x, z), 60);
    }
    entities.sync_chunk_entities(&mut world);
    (world, entities)
}

fn run(dir: &Path, erase_cache: bool) -> Progress {
    let progress = Progress::default();
    optimize::run(dir, erase_cache, &progress).unwrap();
    progress
}

#[test]
fn every_release_world_is_optimized_into_region_records_and_reopens() {
    for tag in RELEASES {
        let m = manifest(tag);
        let dir = copy_world(tag, "release");
        let storage = Storage::new(&dir);
        let before = storage.load_chunks().unwrap();
        let level = storage.load_level().unwrap();
        assert!(!before.is_empty(), "{tag}");

        // Erase Cached Data finds nothing cached: the same result.
        let progress = run(&dir, true);
        assert_eq!(progress.stage(), Stage::Finishing, "{tag}");
        assert_eq!((progress.converted(), progress.skipped()), (before.len(), 0), "{tag}: every chunk upgraded");
        assert_eq!(progress.total(), before.len(), "{tag}");
        assert!((progress.total_progress() - 1.0).abs() < 1e-6, "{tag}");
        assert!(!dir.join("chunks.bin").exists(), "{tag}: chunks.bin moved aside");
        assert_eq!(
            std::fs::read(dir.join("chunks.bin_old")).unwrap(),
            std::fs::read(fixtures().join(tag).join("world/chunks.bin")).unwrap(),
            "{tag}: and kept unchanged"
        );
        assert_eq!(storage.load_level_old().unwrap().props, level.props, "{tag}: the old level file is kept");
        let migrated = storage.load_level().unwrap();
        assert_eq!(migrated.player, level.player, "{tag}: the player stays");
        assert_eq!(migrated.props.get("gamerules"), level.props.get("gamerules"), "{tag}");
        assert_eq!(migrated.props[REGION_KEY], "", "{tag}: the level file holds no chunk");
        assert_eq!(migrated.props["chests"], "", "{tag}: the chest is in its chunk's record");

        // Reopened from the records: blocks, chest, mobs and the dropped stack.
        let (world, entities) = reopen(&dir, &migrated.props, level.seed, &before);
        for (p, c) in &before {
            for i in (0..32 * 32 * 32).step_by(5) {
                let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
                let at = *p * 32 + IVec3::new(x as i32, y as i32, z as i32);
                assert_eq!(world.get_block(at), Some(c.get(x, y, z)), "{tag}: {at}");
            }
        }
        let chest = world.chest(pos(&m["chest"]["pos"])).unwrap_or_else(|| panic!("{tag}: the chest"));
        for (slot, want) in m["chest"]["slots"].as_object().unwrap() {
            let item = Item::from_name(want[0].as_str().unwrap()).unwrap();
            let want = Some(Stack::new(item, want[1].as_u64().unwrap() as u8));
            assert_eq!(chest.slots[slot.parse::<usize>().unwrap()], want, "{tag}: chest slot {slot}");
        }
        for s in m["spawn"].as_array().unwrap() {
            let parts: Vec<&str> = s.as_str().unwrap().split(',').collect();
            let kind = MobKind::from_name(parts[0]).unwrap();
            let x: f64 = parts[1].parse().unwrap();
            let near =
                entities.mobs.iter().any(|mob| mob.kind == kind && (mob.pos.x - x).hypot(mob.pos.z - 12.0) < 24.0);
            assert!(near, "{tag}: the {} came back", parts[0]);
        }
        assert!(!entities.items.is_empty() || m["drop"].as_array().unwrap().is_empty(), "{tag}: the dropped stack");
        drop(world);

        // Again: every record (the moved chunks', and those the level file's
        // state and entities went to) is current, so every one is skipped.
        let records = RegionStore::open(dir.join(REGION_DIR), false).unwrap().0.stored_at_open().len();
        assert!(records >= before.len(), "{tag}");
        let again = run(&dir, false);
        assert_eq!((again.converted(), again.skipped(), again.total()), (0, records, records), "{tag}");
        assert_eq!(storage.load_level().unwrap().props, migrated.props, "{tag}: nothing rewritten");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_world_open_elsewhere_is_not_touched_and_cancel_stops_between_chunks() {
    let dir = copy_world("v0.18", "locked");
    let storage = Storage::new(&dir);
    let held = storage.lock().unwrap();
    let progress = Progress::default();
    assert!(optimize::run(&dir, false, &progress).is_err(), "the session lock is held");
    assert!(dir.join("chunks.bin").exists());
    drop(held);
    let progress = Progress::default();
    progress.cancel();
    optimize::run(&dir, false, &progress).unwrap();
    assert_eq!(progress.converted() + progress.skipped(), 0, "canceled before the first chunk");
    assert!(dir.join("chunks.bin").exists(), "nothing changed");
    // The thread reports the stages to the screen.
    let progress = optimize::start(dir.clone(), false);
    for _ in 0..500 {
        if progress.finished() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(progress.stage(), Stage::Finished);
    assert!(progress.converted() > 0);
    std::fs::remove_dir_all(dir).unwrap();
}
