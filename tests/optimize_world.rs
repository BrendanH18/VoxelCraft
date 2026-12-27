//! v1.0 R17 (UX-03a): Optimize World ([`voxelcraft::optimize`], Java's
//! `WorldUpgrader`) over a world saved by every tagged release v0.8.0–v0.18
//! (the save fixtures of `tests/save_compat.rs`): every `chunks.bin` chunk
//! moves into region records and counts as upgraded, the old files are
//! kept, and the world reopens from its records with its blocks, chest,
//! mobs and dropped stack. A second run finds every record current and
//! skips it, as Java skips chunks already at the current data version.
//!
//! v1.1 Track 1 (#129): Cancel while a migration writes waits for its
//! transaction, starts no later dimension and releases the session lock.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glam::IVec3;
use serde_json::Value;
use voxelcraft::entity::{Entities, MobKind};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::mods::content::saved;
use voxelcraft::optimize::{self, Checkpoint, Progress, Stage};
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::region::{ChunkRecord, Patch, REGION_DIR, RegionStore};
use voxelcraft::world::storage::{SavedChunks, Storage, custom_dimension_dir};
use voxelcraft::world::terrain::{Dimension, Generator};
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
    let until = Instant::now() + Duration::from_secs(60);
    while !progress.finished() {
        assert!(Instant::now() < until, "the thread ends");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(progress.stage(), Stage::Finished);
    assert!(progress.converted() > 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The fixture of a v0.18 world with its Nether and End in `chunks.bin`
/// (the Overworld has none), copied to a disposable folder.
fn copy_dimensions(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voxelcraft-optimize-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&fixtures().join("dimensions-v0.18/world"), &dir);
    dir
}

#[test]
fn migrating_falling_blocks_keeps_each_motion_with_its_owner() {
    let dir = copy_world("v0.18", "falling");
    let root = Storage::new(&dir);
    let sand = saved::block_text(voxelcraft::world::block::Block::SAND);
    // A carried block can already have an identity from a command.
    let airborne = format!("{sand},4,18,4,3,cmd,false,true,false,false,0,40,00000000-0000-4000-8000-000000000001,");
    let moving = format!("{sand},36,18,4,2");
    let falling = format!("v1|{moving}|{airborne}");
    root.set_props(&[(REGION_KEY, "1,0,0"), ("falling", &falling), ("falling_motion", "1,0,27,7;0,2,20,19")]).unwrap();
    // Only the second row belongs to the level file. Sand has entered
    // the first without displacing its stored block entities.
    write_regions(&dir, "original", 1);
    for _ in 0..2 {
        run(&dir, false);
        assert!(dir.join("chunks.bin_old").exists());
        let saved = root.load_level().unwrap();
        assert_eq!(saved.props["falling"], format!("v1|{airborne}"));
        assert_eq!(saved.props["falling_motion"], "0,2,20,19");
        let (store, _) = RegionStore::open(dir.join(REGION_DIR), false).unwrap();
        assert_eq!(store.read(IVec3::ZERO).unwrap().state, [("owner".into(), "original".into())]);
        let row = store.read(IVec3::X).unwrap();
        assert!(row.state.contains(&("falling".into(), format!("v1|{moving}\n1,0,27,7"))));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn migrating_the_end_keeps_a_numeric_fight_owner_until_the_fight_can_be_loaded() {
    let dir = copy_dimensions("dragon-owner");
    let end = Storage::new(dir.join("end"));
    let fight = "1,0,200,-,0,0";
    let shots = "[[0,129,0,0,0,0,0,0,0,1,0,false,0]]";
    end.set_props(&[("dragon", fight), ("dragon_fireballs", shots)]).unwrap();
    optimize::run(&dir, false, &Progress::default()).unwrap();
    assert!(end.dir().join("chunks.bin_old").exists());
    let saved = end.load_level().unwrap();
    assert_eq!(saved.props["dragon"], fight);
    assert_eq!(saved.props["dragon_fireballs"], shots);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A dimension's files as the fixture has them.
fn fixture_bytes(d: &str, file: &str) -> Vec<u8> {
    std::fs::read(fixtures().join("dimensions-v0.18/world").join(d).join(file)).unwrap()
}

/// Each dimension has a record at the origin and may span several regions.
fn write_regions(dir: &Path, id: &str, count: i32) {
    let (store, damage) = RegionStore::open(dir.join(REGION_DIR), true).unwrap();
    assert!(damage.is_empty());
    let missing = saved::state_from_name("absent:ore", saved::Keep::Cell).unwrap();
    store.queue((0..count).map(|i| {
        let record = ChunkRecord {
            blocks: Some(Arc::new(ChunkData::Uniform(missing))),
            state: vec![("owner".into(), id.into())],
            ..Default::default()
        };
        (IVec3::new(-17 * i, 0, i), Patch::replace(record))
    }));
    store.flush().unwrap();
    assert!(store.take_errors().is_empty());
}

#[test]
#[cfg(unix)]
fn a_linked_world_named_dimensions_keeps_its_own_custom_region_root() {
    let real = copy_dimensions("trusted-root");
    let id = "isles:sky/dimensions/high/moon";
    write_regions(&custom_dimension_dir(&real, id).unwrap(), id, 2);
    let saves = real.join("saves");
    std::fs::create_dir(&saves).unwrap();
    let world = saves.join("dimensions");
    std::os::unix::fs::symlink(&real, &world).unwrap();
    let progress = Progress::default();
    optimize::run(&world, false, &progress).unwrap();
    assert_eq!(progress.skipped(), 2);
    std::fs::remove_dir_all(real).unwrap();
}

#[test]
fn custom_regions_count_without_a_pack_or_level_file_and_never_migrate_legacy_chunks() {
    let dir = copy_dimensions("custom");
    let nether = Storage::new(dir.join("nether")).load_chunks().unwrap().len();
    let end = Storage::new(dir.join("end")).load_chunks().unwrap().len();
    let custom = [("isles:sky", 2), ("isles:sky/high/moon.1", 1), ("absent:sky", 3)];
    for (id, count) in custom {
        write_regions(&custom_dimension_dir(&dir, id).unwrap(), id, count);
    }
    let sky = dir.join("dimensions/isles/sky");
    let moon = sky.join("high/moon.1");
    let legacy = dir.join("dimensions/absent/legacy");
    // A leftover legacy file by itself, a valid one beside regions, and
    // an unknown one. Never treat any of these as a pre-1.0 world.
    copy_dir(&fixtures().join("dimensions-v0.18/world/nether"), &legacy);
    copy_dir(&legacy, &sky);
    std::fs::write(moon.join("chunks.bin"), b"VXC9").unwrap();
    // Neither a recovery copy nor a subtree of a region is a dimension.
    write_regions(&sky.join("region.unsaved-5"), "old", 1);
    write_regions(&sky.join("region/debris"), "other", 1);
    let original = std::fs::read(moon.join("region/r.0.0.vxr")).unwrap();

    let progress = run(&dir, true);
    let total = nether + end + 6;
    assert_eq!((progress.converted(), progress.skipped(), progress.total()), (nether + end, 6, total));
    assert_eq!(progress.total_progress(), 1.0);
    assert_eq!(progress.dimension_progress(Dimension::Overworld), 0.0);
    assert_eq!(progress.saved_dimension_progress("absent:legacy"), 0.0);
    for (id, count) in custom {
        assert_eq!(progress.saved_dimension_progress(id), count as f32 / total as f32, "{id}");
        let folder = custom_dimension_dir(&dir, id).unwrap();
        let (store, damage) = RegionStore::open(folder.join(REGION_DIR), false).unwrap();
        assert!(damage.is_empty());
        assert_eq!(store.stored_at_open().len(), count as usize);
        let record = store.read(IVec3::ZERO).unwrap();
        assert_eq!(record.state[0].1, id);
        assert_eq!(saved::state_name(record.blocks.unwrap().get(0, 0, 0)).as_deref(), Some("absent:ore"));
    }
    assert_eq!(
        progress.bar_ends(total).collect::<Vec<_>>(),
        [
            (optimize::dimension_colour(Dimension::Overworld), 0),
            (optimize::dimension_colour(Dimension::Nether), nether),
            (optimize::dimension_colour(Dimension::End), nether + end),
            (0xffdddddd, total),
        ]
    );
    for folder in [&legacy, &sky] {
        for file in ["level.txt", "chunks.bin"] {
            assert_eq!(std::fs::read(folder.join(file)).unwrap(), fixture_bytes("nether", file));
        }
        assert!(!folder.join("chunks.bin_old").exists());
    }
    assert!(!legacy.join(REGION_DIR).exists());
    assert!(!moon.join("level.txt").exists());
    assert_eq!(std::fs::read(moon.join("chunks.bin")).unwrap(), b"VXC9");
    assert_eq!(std::fs::read(moon.join("region/r.0.0.vxr")).unwrap(), original);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_second_pass_updates_the_dimension_list_and_resets_progress() {
    let dir = copy_dimensions("custom-second-pass");
    let first = custom_dimension_dir(&dir, "pack:first").unwrap();
    write_regions(&first, "pack:first", 1);
    let progress = optimize::start(dir.clone(), false);
    progress.wait();
    assert_eq!(progress.stage(), Stage::Finished);
    assert!(progress.converted() > 0);
    assert_eq!(progress.skipped(), 1);

    // Migration also writes records for entities outside the old chunks.
    let builtins: usize = ["nether", "end"]
        .map(|d| RegionStore::open(dir.join(d).join(REGION_DIR), false).unwrap().0.stored_at_open().len())
        .into_iter()
        .sum();
    std::fs::remove_dir_all(&first).unwrap();
    write_regions(&custom_dimension_dir(&dir, "pack:second").unwrap(), "pack:second", 2);
    let progress = optimize::start_with(dir.clone(), false, progress);
    progress.wait();
    assert_eq!(progress.stage(), Stage::Finished);
    assert_eq!((progress.converted(), progress.skipped(), progress.total()), (0, builtins + 2, builtins + 2));
    assert_eq!(progress.saved_dimension_progress("pack:first"), 0.0);
    assert_eq!(progress.saved_dimension_progress("pack:second"), 2.0 / (builtins + 2) as f32);
    assert_eq!(progress.total_progress(), 1.0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancel_between_custom_dimensions_keeps_partial_progress_and_releases_the_lock() {
    let dir = copy_dimensions("custom-cancel");
    for d in ["nether", "end"] {
        std::fs::remove_dir_all(dir.join(d)).unwrap();
    }
    for id in ["isles:sky/two", "isles:sky/one", "isles:sky/three"] {
        write_regions(&custom_dimension_dir(&dir, id).unwrap(), id, 1);
    }
    let progress = Arc::new(Progress::default());
    let weak = Arc::downgrade(&progress);
    progress.set_hook(Box::new(move |at| {
        if at == Checkpoint::CustomDimension
            && let Some(p) = weak.upgrade()
            && p.skipped() == 1
        {
            p.cancel();
        }
    }));
    let job = optimize::start_with(dir.clone(), false, progress);
    job.wait();
    assert_eq!(job.stage(), Stage::Canceled);
    assert_eq!((job.converted(), job.skipped(), job.total()), (0, 1, 3));
    assert_eq!(job.saved_dimension_progress("isles:sky/one"), 1.0 / 3.0);
    assert_eq!(job.saved_dimension_progress("isles:sky/two"), 0.0);
    assert_eq!(job.bar_ends(job.skipped()).last(), Some((0xffdddddd, 1)));
    assert!(!Storage::new(&dir).locked_elsewhere());
    let again = run(&dir, false);
    assert_eq!((again.converted(), again.skipped(), again.total()), (0, 3, 3));
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_inside_a_missing_packs_dimensions_stops_optimization_before_any_migration() {
    let dir = copy_dimensions("custom-link");
    let parent = dir.join("dimensions/isles/sky");
    std::fs::create_dir_all(&parent).unwrap();
    let link = parent.join("high");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let error = optimize::run(&dir, false, &Progress::default()).unwrap_err();
    assert!(error.contains(link.to_str().unwrap()), "{error}");
    assert!(!dir.join("session.lock").exists());
    for d in ["nether", "end"] {
        assert_eq!(std::fs::read(dir.join(d).join("chunks.bin")).unwrap(), fixture_bytes(d, "chunks.bin"));
        assert!(!dir.join(d).join(REGION_DIR).exists());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_added_after_counting_is_refused_when_reopening_custom_records() {
    let dir = copy_dimensions("custom-late-link");
    let id = "isles:sky/high/moon";
    write_regions(&custom_dimension_dir(&dir, id).unwrap(), id, 1);
    let prefix = dir.join("dimensions/isles/sky");
    let elsewhere = dir.join("moved");
    let progress = Progress::default();
    progress.set_hook(Box::new(move |at| {
        if at == Checkpoint::CustomDimension {
            std::fs::rename(&prefix, &elsewhere).unwrap();
            std::os::unix::fs::symlink(&elsewhere, &prefix).unwrap();
        }
    }));
    let error = optimize::run(&dir, false, &progress).unwrap_err();
    assert!(error.contains(id) && error.contains("symbolic link"), "{error}");
    assert_eq!(progress.saved_dimension_progress(id), 0.0);
    assert!(!Storage::new(&dir).locked_elsewhere());
    std::fs::remove_dir_all(dir).unwrap();
}

/// v1.1 Track 1 (#129): Cancel pressed while the Nether's migration has its
/// records, level file and `chunks.bin` retirement in flight. The job
/// finishes that transaction (Java's `RegionStorageUpgrader` stops between
/// region files, never inside one) and holds the world until then; then it
/// stops as canceled, releases the session lock and never begins the End.
/// The Nether reopens from its records; the End is untouched, and a later
/// run moves it.
#[test]
fn cancel_while_a_migration_writes_finishes_it_and_starts_no_later_dimension() {
    let dir = copy_dimensions("cancel-writing");
    let nether = Storage::new(dir.join("nether"));
    let before = nether.load_chunks().unwrap();
    let level = nether.load_level().unwrap();
    assert!(!before.is_empty());

    let (seen_tx, seen) = mpsc::channel();
    let (go, go_rx) = mpsc::channel::<()>();
    let go_rx = Mutex::new(go_rx);
    let progress = Arc::new(Progress::default());
    progress.set_hook(Box::new(move |at| {
        let _ = seen_tx.send(at);
        if at == Checkpoint::Committing(Dimension::Nether) {
            // Paused with the writes queued, until the test says go.
            let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(60));
        }
    }));
    let job = optimize::start_with(dir.clone(), false, progress);
    let mut reached = Vec::new();
    while reached.last() != Some(&Checkpoint::Committing(Dimension::Nether)) {
        reached.push(seen.recv_timeout(Duration::from_secs(60)).expect("the Nether's migration begins"));
    }
    assert_eq!(
        reached,
        [
            Checkpoint::Dimension(Dimension::Overworld),
            Checkpoint::Dimension(Dimension::Nether),
            Checkpoint::Committing(Dimension::Nether),
        ]
    );

    job.cancel();
    std::thread::sleep(Duration::from_millis(100));
    assert!(!job.finished(), "the job is still finishing its transaction");
    assert!(Storage::new(&dir).locked_elsewhere(), "and holds the world");
    go.send(()).unwrap();
    job.wait();
    assert_eq!(job.stage(), Stage::Canceled);
    assert!(!Storage::new(&dir).locked_elsewhere(), "the session lock is released");
    let held = Storage::new(&dir).lock().expect("the world opens");
    assert_eq!(seen.try_iter().collect::<Vec<_>>(), [], "no later dimension began");

    // The Nether's transaction is whole: every chunk in a record, the level
    // file rewritten (the old one kept) and chunks.bin retired unchanged.
    assert_eq!(job.converted(), before.len());
    assert!(!dir.join("nether/chunks.bin").exists());
    assert_eq!(std::fs::read(dir.join("nether/chunks.bin_old")).unwrap(), fixture_bytes("nether", "chunks.bin"));
    assert_eq!(nether.load_level_old().unwrap().props, level.props);
    let migrated = nether.load_level().unwrap();
    assert_eq!(migrated.props[REGION_KEY], "", "the level file holds no chunk");
    let (store, damage) = RegionStore::open(dir.join("nether").join(REGION_DIR), false).unwrap();
    assert!(damage.is_empty());
    for (p, c) in &before {
        let blocks = store.read(*p).and_then(|r| r.blocks).unwrap_or_else(|| panic!("chunk {p}'s record"));
        for i in (0..32 * 32 * 32).step_by(7) {
            let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
            assert_eq!(blocks.get(x, y, z), c.get(x, y, z), "chunk {p}");
        }
    }
    drop(store);

    // The End wasn't begun.
    assert_eq!(std::fs::read(dir.join("end/chunks.bin")).unwrap(), fixture_bytes("end", "chunks.bin"));
    assert_eq!(std::fs::read(dir.join("end/level.txt")).unwrap(), fixture_bytes("end", "level.txt"));
    assert!(!dir.join("end").join(REGION_DIR).exists());

    // Optimizing again moves the End, and finds the Nether's records current.
    drop(held);
    let again = run(&dir, false);
    assert_eq!(again.stage(), Stage::Finishing);
    assert!(!dir.join("end/chunks.bin").exists() && dir.join("end/chunks.bin_old").exists());
    assert_eq!(nether.load_level().unwrap().props, migrated.props, "the Nether isn't rewritten");
    std::fs::remove_dir_all(dir).unwrap();
}

/// v1.1 Track 1 (#129): Cancel before a migration's first write (here as
/// the Nether begins) writes nothing: its chunks.bin, level file and the
/// End stay as they were, and the lock is released.
#[test]
fn cancel_before_a_migration_writes_leaves_the_dimension_unchanged() {
    let dir = copy_dimensions("cancel-before");
    let progress = Arc::new(Progress::default());
    let weak = Arc::downgrade(&progress);
    progress.set_hook(Box::new(move |at| {
        assert_ne!(at, Checkpoint::Committing(Dimension::Nether), "no write begins after Cancel");
        if at == Checkpoint::Dimension(Dimension::Nether)
            && let Some(p) = weak.upgrade()
        {
            p.cancel();
        }
    }));
    let job = optimize::start_with(dir.clone(), false, progress);
    job.wait();
    assert_eq!(job.stage(), Stage::Canceled);
    assert_eq!(job.converted() + job.skipped(), 0);
    assert!(!Storage::new(&dir).locked_elsewhere());
    for d in ["nether", "end"] {
        assert_eq!(std::fs::read(dir.join(d).join("chunks.bin")).unwrap(), fixture_bytes(d, "chunks.bin"), "{d}");
        assert_eq!(std::fs::read(dir.join(d).join("level.txt")).unwrap(), fixture_bytes(d, "level.txt"), "{d}");
        assert!(!dir.join(d).join(REGION_DIR).exists(), "{d}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
