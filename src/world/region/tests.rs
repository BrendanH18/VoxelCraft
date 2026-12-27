//! Region file tests (v1.0 Track 3b).
use super::*;
use crate::world::block::Block;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("voxelcraft-region-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn props(pairs: &[(&str, &str)]) -> Props {
    pairs.iter().map(|&(k, v)| (k.to_string(), v.to_string())).collect()
}

impl RegionStore {
    /// Change read access on this store's handle without changing the
    /// file or its permissions. The writer can still replace a whole slot.
    pub(in crate::world) fn set_region_readable(&self, pos: IVec3, readable: bool) {
        let region = region_of(pos);
        let file = lock(&self.shared.files).get(&self.shared.dir, region, false).unwrap().unwrap();
        let path = self.shared.dir.join(file_name(region));
        lock(&file).file = OpenOptions::new().read(readable).write(true).open(path).unwrap();
    }
}

fn chunk(fill: Block, marks: &[(usize, Block)]) -> Arc<ChunkData> {
    let mut data = ChunkData::Uniform(fill);
    for &(i, b) in marks {
        data.set(i % 32, i / 1024, i / 32 % 32, b);
    }
    Arc::new(data)
}

fn full(pos: IVec3) -> ChunkRecord {
    ChunkRecord {
        blocks: Some(chunk(Block::STONE, &[(pos.x.rem_euclid(1000) as usize, Block::GLASS), (9000, Block::CHEST)])),
        state: props(&[("chests", "1,2,3=xyz"), ("sculk", "[[[1,2,3],{\"k\":1}]]")]),
        water: vec![IVec3::new(1, 2, 3), IVec3::new(4, 5, 6)],
        lava: vec![IVec3::new(-7, 8, 9)],
        bubbles: vec![],
        fires: vec![(IVec3::new(10, 11, 12), 33)],
        entities: vec![props(&[("items", "a;b"), ("villagers", "{\"mobs\":[]}")]), props(&[("orbs", "o")])],
        unnamed: None,
    }
}

fn same(a: &ChunkRecord, b: &ChunkRecord) {
    match (&a.blocks, &b.blocks) {
        (Some(x), Some(y)) => {
            for i in 0..32 * 32 * 32 {
                let (cx, cy, cz) = (i % 32, i / 1024, i / 32 % 32);
                assert_eq!(x.get(cx, cy, cz), y.get(cx, cy, cz), "cell {i}");
            }
        }
        (None, None) => {}
        _ => panic!("blocks differ in presence"),
    }
    assert_eq!(a.state, b.state);
    assert_eq!((&a.water, &a.lava, &a.bubbles), (&b.water, &b.lava, &b.bubbles));
    assert_eq!(a.fires, b.fires);
    assert_eq!(a.entities, b.entities);
}

#[test]
fn records_round_trip_and_reject_damage() {
    let pos = IVec3::new(-17, -2, 33);
    let record = full(pos);
    let payload = encode(pos, &record);
    same(&decode(pos, &payload).unwrap(), &record);
    assert_eq!(decode(IVec3::new(-17, -1, 33), &payload).err(), Some("a chunk record is in the wrong place"));
    for cut in [0, 1, 13, payload.len() / 2, payload.len() - 1] {
        assert!(decode(pos, &payload[..cut]).is_err(), "cut at {cut}");
    }
    let mut longer = payload.clone();
    longer.push(0);
    assert!(decode(pos, &longer).is_err(), "trailing bytes");
    let mut newer = payload;
    newer[0] = NAMED_VERSION + 1;
    assert_eq!(decode(pos, &newer).err(), Some("it is from a newer version"));
    // v1.13 Track 1: version 2 has names before the runs, which this lacks.
    newer[0] = NAMED_VERSION;
    assert!(decode(pos, &newer).is_err());
    // A record without blocks regenerates them.
    let state_only = ChunkRecord { blocks: None, ..full(pos) };
    same(&decode(pos, &encode(pos, &state_only)).unwrap(), &state_only);
    assert!(ChunkRecord::default().is_empty());
    assert!(!state_only.is_empty());
}

/// v1.13 Track 1: a record with names of blocks, cut anywhere or with any
/// one byte changed, loads or is refused. What loads can be written again.
#[test]
fn damage_to_a_record_with_names_never_panics() {
    let pos = IVec3::new(-17, -2, 33);
    let state = |name| saved::state_from_name(name, saved::Keep::Cell).unwrap();
    let (lamp, ore) = (state("lost_mod:light[facing=up,lit=true]"), state("lost_mod:ore"));
    let record = ChunkRecord { blocks: Some(chunk(Block::STONE, &[(7, lamp), (8, ore), (900, lamp)])), ..full(pos) };
    let payload = encode(pos, &record);
    assert_eq!(payload[0], NAMED_VERSION);
    let read = decode(pos, &payload).unwrap();
    same(&read, &record);
    assert_eq!(encode(pos, &read), payload);
    for cut in 0..payload.len() {
        assert!(decode(pos, &payload[..cut]).is_err(), "cut at {cut}");
    }
    let mut loaded = 0;
    for i in 0..payload.len() {
        for flip in [1, 0x80, 0xff] {
            let mut damaged = payload.clone();
            damaged[i] ^= flip;
            if let Ok(read) = decode(pos, &damaged) {
                same(&decode(pos, &encode(pos, &read)).unwrap(), &read);
                loaded += 1;
            }
        }
    }
    assert!(loaded > 0, "some damage only changes what is there");
}

#[test]
fn every_row_of_every_dimension_has_its_own_slot() {
    use crate::world::terrain::Dimension;
    for dim in [Dimension::Overworld, Dimension::Nether, Dimension::End] {
        let mut seen = FxHashSet::default();
        for cy in dim.chunk_rows() {
            for cz in -16..32 {
                for cx in -16..32 {
                    let pos = IVec3::new(cx, cy, cz);
                    let region = region_of(pos);
                    assert!(seen.insert((region, slot_of(pos))), "{dim:?} {pos} shares a slot");
                    assert_eq!(slot_pos(region, slot_of(pos)), pos, "{dim:?}");
                }
            }
        }
    }
}

#[test]
fn one_chunk_rewrites_without_touching_the_others_and_sectors_are_reused() {
    let dir = temp("rewrite");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file_name(IVec2::ZERO));
    let (mut file, damage) = RegionFile::open(&path, true).unwrap().unwrap();
    assert!(damage.is_none());
    let positions: Vec<IVec3> = (0..8).map(|i| IVec3::new(i, 2, i * 2)).collect();
    for &p in &positions {
        file.write(slot_of(p), Some(&encode(p, &full(p)))).unwrap();
    }
    let len = fs::metadata(&path).unwrap().len();
    // Rewriting one chunk many times reuses its sectors: the file doesn't grow.
    for _ in 0..20 {
        let p = positions[3];
        file.write(slot_of(p), Some(&encode(p, &full(p)))).unwrap();
    }
    assert!(fs::metadata(&path).unwrap().len() <= len + 2 * SECTOR, "rewrites reuse freed sectors");
    // A bigger record moves; removing one frees its slot.
    let big = ChunkRecord { entities: vec![props(&[("items", &"x".repeat(20_000))])], ..full(positions[1]) };
    file.write(slot_of(positions[1]), Some(&encode(positions[1], &big))).unwrap();
    file.write(slot_of(positions[5]), None).unwrap();
    drop(file);
    let (mut file, damage) = RegionFile::open(&path, false).unwrap().unwrap();
    assert!(damage.is_none(), "every entry is whole");
    for &p in &positions {
        let read = file.read(slot_of(p)).unwrap();
        match p {
            p if p == positions[5] => assert!(read.is_none()),
            p if p == positions[1] => same(&decode(p, &read.unwrap()).unwrap(), &big),
            p => same(&decode(p, &read.unwrap()).unwrap(), &full(p)),
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn patches_merge_in_order_and_partial_ones_keep_the_rest() {
    let pos = IVec3::new(1, 3, 1);
    let mut record = full(pos);
    // Blocks only (an autosave of a loaded chunk): state and entities stay.
    let blocks = chunk(Block::DIRT, &[]);
    Patch { blocks: Some(Some(blocks.clone())), ..Default::default() }.apply(&mut record);
    assert_eq!(record.blocks.as_ref().unwrap().get(0, 0, 0), Block::DIRT);
    assert_eq!(record.state, full(pos).state);
    assert_eq!(record.entities.len(), 2);
    // Unloading replaces everything but appends; entities stored after it join.
    let mut unload = Patch::replace(ChunkRecord { blocks: None, ..Default::default() });
    unload.then(Patch { append: vec![props(&[("items", "late")])], ..Default::default() });
    let mut r = full(pos);
    unload.apply(&mut r);
    assert!(r.blocks.is_none() && r.state.is_empty() && r.fires.is_empty());
    assert_eq!(r.entities, vec![props(&[("items", "late")])]);
    // An append queued before a replacement is replaced with the rest.
    let mut early = Patch { append: vec![props(&[("items", "early")])], ..Default::default() };
    early.then(Patch::replace(ChunkRecord::default()));
    let mut r = full(pos);
    early.apply(&mut r);
    assert!(r.is_empty());
    assert!(early.is_total());
}

fn check_queued_level_transfers(disk: &ChunkRecord, mut first: Patch, second: Patch) -> ChunkRecord {
    let mut separate = disk.clone();
    first.apply(&mut separate);
    second.apply(&mut separate);
    first.then(second);
    let mut queued = disk.clone();
    first.apply(&mut queued);
    same(&queued, &separate);
    queued
}

#[test]
fn queued_fire_saves_and_level_transfers_match_separate_writes() {
    let pos = IVec3::ZERO;
    let p = IVec3::new(10, 11, 12);
    let saved =
        Patch { fire: FirePatch::Save { markers: "4|2,0;".into(), ticks: vec![(p, 13)] }, ..Default::default() };
    let mut record = full(pos);
    saved.apply(&mut record);
    let mut expected = full(pos);
    expected.state.push((FIRE_STATE.into(), "4|2,0;".into()));
    expected.fires = vec![(p, 13)];
    same(&record, &expected);
    for level in [3, 4, 5] {
        for loading in [false, true] {
            let transfer = Patch {
                state: (!loading).then(|| StateParts { state: props(&[("chests", "changed")]), ..Default::default() }),
                fire: FirePatch::FromLevel(level),
                generation: 6,
                ..Default::default()
            };
            let mut separate = record.clone();
            transfer.apply(&mut separate);
            if level <= 4 {
                assert_eq!(separate.fires, [(p, 13)]);
                assert_eq!(fire_state(&separate.state), Some((6, "2,0;")));
            } else if loading {
                same(&record, &separate);
            } else {
                assert!(separate.fires.is_empty() && fire_state(&separate.state).is_none());
            }
            for mut first in [saved.clone(), Patch::replace(record.clone())] {
                first.then(transfer.clone());
                let mut queued = full(pos);
                first.apply(&mut queued);
                same(&queued, &separate);
            }
            // A regenerated row's eviction can still be waiting to read
            // this record when another level transfer arrives.
            let eviction = Patch {
                state: Some(StateParts {
                    state: props(&[("chests", "evicted"), (FIRE_STATE, "5|1,7;")]),
                    fires: vec![(p, 29)],
                    ..Default::default()
                }),
                fire: FirePatch::FromLevel(level),
                generation: 5,
                ..Default::default()
            };
            let queued = check_queued_level_transfers(&record, eviction, transfer);
            let (delay, cells) = if level <= 4 { (13, "2,0;") } else { (29, "1,7;") };
            assert_eq!(queued.fires, [(p, delay)]);
            assert_eq!(fire_state(&queued.state), Some((6, cells)));
        }
    }
    let mut queued = saved;
    queued.then(Patch::replace(ChunkRecord::default()));
    queued.apply(&mut record);
    assert!(record.is_empty());
}

#[test]
fn queued_level_transfers_match_separate_writes_with_partial_fire_state() {
    let transfer = |generation, state| Patch { generation, state, fire: FirePatch::FromLevel(4), ..Default::default() };
    let parts = |chests, markers, fires| {
        Some(StateParts { state: props(&[("chests", chests), (FIRE_STATE, markers)]), fires, ..Default::default() })
    };
    // No replacement, no fire property, a stale one, timers without
    // idle cells, or idle cells without timers.
    let earlier = [
        None,
        Some(StateParts::default()),
        parts("first", "3|", vec![(IVec3::X, 29)]),
        parts("first", "5|", vec![(IVec3::X, 29)]),
        parts("first", "5|1,7;", vec![]),
    ];
    let later =
        [None, Some(StateParts::default()), parts("last", "6|", vec![(IVec3::Y, 17)]), parts("last", "6|2,0;", vec![])];
    for markers in [None, Some("3|2,0;"), Some("4|"), Some("7|2,0;")] {
        let mut disk = ChunkRecord::default();
        if let Some(markers) = markers {
            disk.state = props(&[(FIRE_STATE, markers)]);
            disk.fires.push((IVec3::Z, 13));
        }
        for first in &earlier {
            for second in &later {
                check_queued_level_transfers(&disk, transfer(5, first.clone()), transfer(6, second.clone()));
            }
        }
    }
}

#[test]
fn the_store_reads_what_it_queued_and_writes_it_in_the_background() {
    let dir = temp("store");
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty() && store.stored_at_open().is_empty());
    let a = IVec3::new(0, 1, 0);
    let b = IVec3::new(40, -2, -3);
    store.queue([(a, Patch::replace(full(a))), (b, Patch::replace(full(b)))]);
    // Read your writes, whether or not the I/O thread got to them yet.
    same(&store.read(a).unwrap(), &full(a));
    store.queue([(a, Patch { append: vec![props(&[("orbs", "more")])], ..Default::default() })]);
    assert_eq!(store.read(a).unwrap().entities.len(), 3);
    let (tx, rx) = std::sync::mpsc::channel();
    store.after_writes(move || {
        tx.send(()).unwrap();
        Ok(())
    });
    store.flush().unwrap();
    rx.try_recv().expect("the work after the writes ran");
    assert_eq!(store.stats().0, 0, "nothing waits");
    // Partial patches build on what's on disk.
    store.queue([(b, Patch { blocks: Some(None), ..Default::default() })]);
    store.flush().unwrap();
    let read = store.read(b).unwrap();
    assert!(read.blocks.is_none());
    assert_eq!(read.state, full(b).state);
    // An emptied record leaves no slot behind.
    store.queue([(b, Patch::replace(ChunkRecord::default()))]);
    assert!(store.read(b).is_none());
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    assert_eq!(store.stored_at_open().iter().copied().collect::<Vec<_>>(), vec![a], "b was removed");
    let read = store.read(a).unwrap();
    assert_eq!(read.entities.last().unwrap(), &props(&[("orbs", "more")]));
    assert!(dir.join("r.0.0.vxr").is_file() && dir.join("r.2.-1.vxr").is_file());
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_full_queue_waits_for_the_disk_instead_of_growing() {
    let dir = temp("bounded");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let small = |_: IVec3| Patch::replace(ChunkRecord { state: props(&[("spawners", "x")]), ..Default::default() });
    let many: Vec<(IVec3, Patch)> =
        (0..MAX_PENDING as i32 * 2).map(|i| (IVec3::new(i % 64, 0, i / 64), small(IVec3::ZERO))).collect();
    store.queue(many);
    assert!(store.stats().0 <= MAX_PENDING * 2);
    store.flush().unwrap();
    assert_eq!(store.stats().1, MAX_PENDING as u64 * 2, "every record was written");
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_damaged_record_regenerates_and_is_reported_once_with_a_copy() {
    let dir = temp("corrupt");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let (a, b) = (IVec3::new(1, 0, 1), IVec3::new(2, 0, 1));
    store.queue([(a, Patch::replace(full(a))), (b, Patch::replace(full(b)))]);
    store.flush().unwrap();
    drop(store);
    // Flip a byte inside b's record.
    let path = dir.join(file_name(IVec2::ZERO));
    let mut bytes = fs::read(&path).unwrap();
    let at = SECTOR as usize + slot_of(b) * 8;
    let off = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize * SECTOR as usize;
    bytes[off + 40] ^= 0xff;
    fs::write(&path, &bytes).unwrap();
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty(), "the table is whole");
    same(&store.read(a).unwrap(), &full(a));
    assert!(store.read(b).is_none(), "b regenerates");
    let notices = store.take_notices();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].contains("regenerates") && notices[0].contains("damaged-"), "{}", notices[0]);
    let kept: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".damaged-"))
        .collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(fs::read(kept[0].path()).unwrap(), bytes, "the copy is the damaged file");
    // Writing b again works, and the file reads whole afterwards.
    store.queue([(b, Patch::replace(full(b)))]);
    store.flush().unwrap();
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    same(&store.read(b).unwrap(), &full(b));
    assert!(store.take_notices().is_empty());
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_read_only_store_never_writes() {
    let dir = temp("readonly");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let a = IVec3::new(3, 1, 3);
    store.queue([(a, Patch::replace(full(a)))]);
    drop(store);
    let path = dir.join(file_name(IVec2::ZERO));
    let mut bytes = fs::read(&path).unwrap();
    // Into the record itself (the sector's tail is padding).
    bytes.truncate(bytes.len() - SECTOR as usize + 30);
    fs::write(&path, &bytes).unwrap();
    let (store, damage) = RegionStore::open(&dir, false).unwrap();
    assert_eq!(damage.len(), 1);
    assert!(damage[0].kept_as.is_none());
    assert!(store.read(a).is_none());
    drop(store);
    assert_eq!(fs::read(&path).unwrap(), bytes, "untouched");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no copy");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(unix)]
fn the_writer_rechecks_nested_folders_below_the_trusted_world() {
    use std::os::unix::fs::symlink;
    let root = temp("nested-link");
    let real = root.join("real");
    let world = root.join("dimensions");
    let outside = root.join("outside");
    fs::create_dir_all(real.join("dimensions")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    symlink(&real, &world).unwrap();
    let storage = Storage::scanned_dimension(&world, world.join("dimensions/pack/sky/dimensions/high/moon"));
    let (store, _) = RegionStore::open_for(&storage, true).unwrap();
    let namespace = world.join("dimensions/pack");
    symlink(&outside, &namespace).unwrap();
    let pos = IVec3::new(1, 0, 1);
    store.queue([(pos, Patch::replace(full(pos)))]);
    assert!(store.flush().unwrap_err().to_string().contains("symbolic link"));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert!(RegionStore::open_for(&storage, false).is_err());
    fs::remove_file(&namespace).unwrap();
    store.after_writes(|| Ok(()));
    store.flush().unwrap();
    drop(store);
    let (store, _) = RegionStore::open_for(&storage, false).unwrap();
    same(&store.read(pos).unwrap(), &full(pos));
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

/// Review fix S1: a record that fails to write stays queued, and the level
/// file waits until it is on disk.
#[test]
fn a_failed_write_is_retried_before_the_level_file_is_written() {
    let dir = temp("failed");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    // A folder where the region file goes: every write to it fails.
    let blocker = dir.join(file_name(IVec2::ZERO));
    fs::create_dir_all(&blocker).unwrap();
    let a = IVec3::new(1, 0, 1);
    store.queue([(a, Patch::replace(full(a)))]);
    let level = dir.join("level.txt");
    let save_level = |store: &RegionStore| {
        let level = level.clone();
        store.after_writes(move || fs::write(&level, "seed=1\n"));
    };
    save_level(&store);
    let error = store.flush().unwrap_err().to_string();
    assert!(error.contains("r.0.0.vxr"), "{error}");
    assert!(!level.exists(), "no level file names a record that isn't on disk");
    assert_eq!(store.stats().0, 1, "the record waits to be written again");
    same(&store.read(a).unwrap(), &full(a));
    // The next save writes it first, then the level file.
    fs::remove_dir(&blocker).unwrap();
    save_level(&store);
    store.flush().unwrap();
    assert!(level.exists());
    assert_eq!(store.stats().0, 0);
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    same(&store.read(a).unwrap(), &full(a));
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_fire_save_stays_readable_and_survives_the_level_transfer_on_retry() {
    let dir = temp("fire-retry");
    let pos = IVec3::ZERO;
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let mut expected = full(pos);
    expected.state.push((FIRE_STATE.into(), "3|4,0;".into()));
    store.queue([(pos, Patch { generation: 3, ..Patch::replace(expected.clone()) })]);
    store.flush().unwrap();

    // The chunk can still be read, but the next write fails after reading
    // the base. A reader must see the queued schedule in its entirety.
    let path = dir.join(file_name(region_of(pos)));
    let file = lock(&store.shared.files).open[&region_of(pos)].clone();
    lock(&file).file = File::open(&path).unwrap();
    expected.fires[0].1 = 13;
    let markers = "4|2,7;".to_owned();
    expected.state.last_mut().unwrap().1 = markers.clone();
    let fire = FirePatch::Save { markers, ticks: expected.fires.clone() };
    store.queue([(pos, Patch { generation: 4, fire, ..Default::default() })]);
    store.flush().unwrap_err();
    same(&store.read(pos).unwrap(), &expected);

    // The next save transfers the level's state before the chunk loads.
    // Keep the newer queued schedule even as the other properties change.
    lock(&file).file = OpenOptions::new().read(true).write(true).open(&path).unwrap();
    drop(file);
    expected.state = props(&[("chests", "new")]);
    let state = StateParts { state: expected.state.clone(), ..Default::default() };
    expected.water.clear();
    expected.lava.clear();
    expected.state.push((FIRE_STATE.into(), "5|2,7;".into()));
    store.queue([(
        pos,
        Patch { generation: 5, state: Some(state), fire: FirePatch::FromLevel(4), ..Default::default() },
    )]);
    same(&store.reader().read(pos).unwrap(), &expected);
    store.flush().unwrap();
    drop(store);

    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    same(&store.read(pos).unwrap(), &expected);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_partial_patch_retries_a_failed_read_without_overwriting_the_record() {
    let dir = temp("patch-read");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let pos = IVec3::new(3, -1, 4);
    store.queue([(pos, Patch { generation: 1, ..Patch::replace(full(pos)) })]);
    store.flush().unwrap();
    let path = dir.join(file_name(region_of(pos)));
    let before = fs::read(&path).unwrap();

    // The record is intact and the file can still be written, but a read
    // through the store's handle now gets a real I/O error.
    let file = lock(&store.shared.files).open[&region_of(pos)].clone();
    let mut write_only = OpenOptions::new().write(true).open(&path).unwrap();
    let read_error = write_only.read_exact(&mut [0]).unwrap_err();
    lock(&file).file = write_only;
    let late = props(&[("items", "late")]);
    store.queue([(pos, Patch { append: vec![late.clone()], generation: 2, ..Default::default() })]);
    let level = dir.join("level.txt");
    let save = |store: &RegionStore| {
        let level = level.clone();
        store.after_writes(move || fs::write(level, "save_generation=2\n"));
    };
    save(&store);
    let result = store.flush();
    assert!(fs::read(&path).unwrap() == before, "the original record, table and save generation must stay intact");
    let error = result.unwrap_err().to_string();
    assert!(error.contains("r.0.0.vxr") && error.contains(&pos.to_string()), "{error}");
    assert!(error.contains(&read_error.to_string()), "{error}");
    assert!(!level.exists());
    assert_eq!(store.stats().0, 1, "the append waits for retry");
    assert_eq!(store.stats().1, 1, "only the original record was written");
    assert!(store.read(pos).is_none(), "an append alone isn't the saved chunk");
    assert_eq!(store.take_notices().len(), 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "an I/O error isn't damage");

    lock(&file).file = OpenOptions::new().read(true).write(true).open(&path).unwrap();
    drop(file);
    let mut expected = full(pos);
    expected.entities.push(late);
    same(&store.read(pos).unwrap(), &expected);
    save(&store);
    store.flush().unwrap();
    assert!(level.exists());
    assert_eq!(store.stats().0, 0);
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    assert_eq!(store.generation(), 2);
    same(&store.read(pos).unwrap(), &expected);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_partial_patch_requires_a_decodable_record_but_a_replacement_does_not() {
    let dir = temp("patch-decode");
    fs::create_dir_all(&dir).unwrap();
    let pos = IVec3::new(1, 2, 3);
    let path = dir.join(file_name(region_of(pos)));
    let (mut file, _) = RegionFile::open(&path, true).unwrap().unwrap();
    let mut newer = encode(pos, &full(pos));
    newer[0] = NAMED_VERSION + 1;
    file.write(slot_of(pos), Some(&newer)).unwrap(); // valid framing and checksum
    drop(file);
    let before = fs::read(&path).unwrap();
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    store.queue([(pos, Patch { blocks: Some(None), ..Default::default() })]);
    let error = store.flush().unwrap_err().to_string();
    assert!(error.contains("newer version"), "{error}");
    assert!(fs::read(&path).unwrap() == before, "clearing blocks must not delete the entire record");
    assert_eq!(store.stats(), (1, 0, 0));
    store.queue([(pos, Patch::replace(full(pos)))]);
    store.flush().unwrap();
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    same(&store.read(pos).unwrap(), &full(pos));
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reading_a_failed_patch_cannot_clear_the_only_copy_of_its_base() {
    let dir = temp("patch-backup");
    fs::create_dir_all(&dir).unwrap();
    let pos = IVec3::ZERO;
    let path = dir.join(file_name(region_of(pos)));
    let (mut file, _) = RegionFile::open(&path, true).unwrap().unwrap();
    let mut newer = encode(pos, &full(pos));
    newer[0] = NAMED_VERSION + 1;
    file.write(slot_of(pos), Some(&newer)).unwrap();
    drop(file);
    let before = fs::read(&path).unwrap();
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let late = props(&[("items", "late")]);
    store.queue([(pos, Patch { append: vec![late.clone()], ..Default::default() })]);
    assert!(store.flush().is_err());

    // The open handle still sees the newer record, but the recovery
    // copy cannot read it by path. A retry must not see an empty slot.
    let moved = dir.join("moved");
    fs::rename(&path, &moved).unwrap();
    assert!(store.read(pos).is_none());
    assert!(store.flush().is_err());
    assert_eq!(fs::read(&moved).unwrap(), before);
    fs::rename(moved, &path).unwrap();

    // Loading the damaged chunk explicitly can now preserve it first.
    let recovered = store.read(pos).unwrap();
    assert_eq!(recovered.entities, [late]);
    let kept = fs::read_dir(&dir).unwrap().flatten().find(|f| f.file_name().to_string_lossy().contains("damaged-"));
    assert_eq!(fs::read(kept.unwrap().path()).unwrap(), before);
    store.flush().unwrap();
    drop(store);
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    same(&store.read(pos).unwrap(), &recovered);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_bad_checksum_blocks_the_partial_patch_but_not_its_neighbor() {
    let dir = temp("patch-checksum");
    fs::create_dir_all(&dir).unwrap();
    let (a, b) = (IVec3::ZERO, IVec3::X);
    let path = dir.join(file_name(region_of(a)));
    let (mut file, _) = RegionFile::open(&path, true).unwrap().unwrap();
    file.write(slot_of(a), Some(&encode(a, &full(a)))).unwrap();
    let entry = file.table[slot_of(a)];
    // Change the payload's version byte without updating the checksum.
    file.file.seek(SeekFrom::Start(u64::from(entry.0) * SECTOR + 16)).unwrap();
    file.file.write_all(&[0]).unwrap();
    drop(file);

    let (store, _) = RegionStore::open(&dir, true).unwrap();
    store.queue([
        (a, Patch { blocks: Some(None), generation: 2, ..Default::default() }),
        (b, Patch { generation: 1, ..Patch::replace(full(b)) }),
    ]);
    let error = store.flush().unwrap_err().to_string();
    assert!(error.contains("a chunk record is damaged"), "{error}");
    assert_eq!(store.stats().0, 1);
    drop(store);

    let (mut file, damage) = RegionFile::open(&path, false).unwrap().unwrap();
    assert!(damage.is_none());
    assert_eq!(file.generation, 1, "only the neighbor's generation was written");
    assert_eq!(file.table[slot_of(a)], entry);
    assert_eq!(file.read(slot_of(a)).unwrap_err().kind(), io::ErrorKind::InvalidData);
    same(&decode(b, &file.read(slot_of(b)).unwrap().unwrap()).unwrap(), &full(b));
    drop(file);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_partial_patch_distinguishes_an_inaccessible_region_from_a_missing_record() {
    let dir = temp("patch-missing");
    let pos = IVec3::new(1, 2, 3);
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let blocker = dir.join(file_name(region_of(pos)));
    fs::create_dir_all(&blocker).unwrap();
    let batch = props(&[("items", "first")]);
    store.queue([(pos, Patch { append: vec![batch.clone()], ..Default::default() })]);
    assert!(store.flush().is_err());
    assert!(store.read(pos).is_none(), "the store can't tell whether a record exists");
    assert!(store.flush().is_err(), "a second flush must not report an unwritten record as saved");

    // Once the path is accessible, the missing slot really is empty.
    fs::remove_dir(&blocker).unwrap();
    let expected = ChunkRecord { entities: vec![batch], ..Default::default() };
    same(&store.read(pos).unwrap(), &expected);
    store.flush().unwrap();
    assert_eq!(store.stats().0, 0, "a flush without a level callback retries the failed patch");
    drop(store);
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    same(&store.read(pos).unwrap(), &expected);
    store.queue([(pos, Patch { entities: Some(Vec::new()), ..Default::default() })]);
    store.flush().unwrap();
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty() && store.stored_at_open().is_empty());
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

/// Review fix S4: one region file that can't be opened is moved aside and
/// regenerates; the dimension's other regions load.
#[test]
fn an_unreadable_region_file_is_moved_aside_and_the_others_still_load() {
    let dir = temp("unreadable");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let (a, b) = (IVec3::new(1, 0, 1), IVec3::new(20, 0, 1));
    store.queue([(a, Patch::replace(full(a))), (b, Patch::replace(full(b)))]);
    store.flush().unwrap();
    drop(store);
    // b's region from a newer version.
    let path = dir.join(file_name(region_of(b)));
    let mut bytes = fs::read(&path).unwrap();
    bytes[8..12].copy_from_slice(&(FILE_VERSION + 1).to_le_bytes());
    fs::write(&path, &bytes).unwrap();
    // A read-only store leaves it alone.
    let (store, damage) = RegionStore::open(&dir, false).unwrap();
    assert_eq!((damage.len(), damage[0].kept_as.is_none()), (1, true));
    same(&store.read(a).unwrap(), &full(a));
    assert!(store.read(b).is_none());
    // The same state results when a writable store cannot move the
    // unreadable file aside. A partial patch still needs a readable base.
    let late = props(&[("items", "late")]);
    store.queue([(b, Patch { append: vec![late], ..Default::default() })]);
    assert!(store.flush().is_err());
    assert!(store.read(b).is_none(), "the late entity is not the entire chunk");
    assert!(store.take_notices().is_empty(), "damage was already reported at open");
    store.queue([(b, Patch::replace(full(b)))]);
    same(&store.read(b).unwrap(), &full(b));
    assert!(store.flush().is_err());
    drop(store);
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert_eq!(damage.len(), 1);
    assert_eq!(damage[0].reason, "it is from a newer version");
    let notice = damage[0].notice("overworld");
    assert!(notice.contains("r.1.0.vxr") && notice.contains("regenerate"), "{notice}");
    let kept = damage[0].kept_as.clone().unwrap();
    assert_eq!(fs::read(&kept).unwrap(), bytes, "kept unchanged");
    assert!(!path.exists());
    same(&store.read(a).unwrap(), &full(a));
    assert!(store.read(b).is_none(), "b regenerates");
    assert_eq!(store.stored_at_open().iter().copied().collect::<Vec<_>>(), vec![a]);
    // Its region starts again.
    store.queue([(b, Patch::replace(full(b)))]);
    store.flush().unwrap();
    drop(store);
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    same(&store.read(b).unwrap(), &full(b));
    drop(store);
    assert_eq!(fs::read(&kept).unwrap(), bytes);
    fs::remove_dir_all(dir).unwrap();
}

/// Review fix S1, round 2: a file whose table rewrite fails isn't evicted
/// from the open files, so the check before the next level file still
/// finds it.
#[test]
fn a_file_owing_its_table_is_never_evicted() {
    let dir = temp("evict");
    fs::create_dir_all(&dir).unwrap();
    let mut files = Files::new(Storage::new(dir.parent().unwrap()), true);
    let owing = IVec2::new(-1, -1);
    let owing_file = files.get(&dir, owing, true).unwrap().unwrap();
    // Its table must be rewritten, and its handle can't write.
    let mut f = lock(&owing_file);
    f.file = File::open(dir.join(file_name(owing))).unwrap();
    f.rewrite_header = true;
    drop(f);
    drop(owing_file);
    for x in 0..OPEN_FILES as i32 * 2 {
        files.get(&dir, IVec2::new(x, 0), true).unwrap().unwrap();
    }
    assert!(files.open.get(&owing).is_some_and(|f| lock(f).rewrite_header), "still open, its table still owed");
    assert!(files.open.len() <= OPEN_FILES + 1);
    drop(files);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_in_use_is_never_evicted() {
    let dir = temp("held-evict");
    fs::create_dir_all(&dir).unwrap();
    let mut files = Files::new(Storage::new(dir.parent().unwrap()), true);
    let held = IVec2::new(-1, -1);
    let held_file = files.get(&dir, held, true).unwrap().unwrap();
    for x in 0..OPEN_FILES as i32 * 2 {
        files.get(&dir, IVec2::new(x, 0), true).unwrap().unwrap();
    }
    let open = files.open.get(&held).expect("held region remains open");
    assert!(Arc::ptr_eq(open, &held_file), "the same RegionFile instance remains open");
    drop(files);
    drop(held_file);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn recovery_reads_more_newer_regions_than_files_stay_open() {
    let dir = temp("many-newer-regions");
    let positions: Vec<_> = (0..OPEN_FILES as i32 + 4).map(|x| IVec3::new(x * REGION_COLUMNS, 0, 0)).collect();
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    store.queue(positions.iter().copied().map(|pos| (pos, Patch { generation: 2, ..Patch::replace(full(pos)) })));
    store.flush().unwrap();
    drop(store);

    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty());
    assert_eq!(store.chunks_written_after(1), positions);
    assert!(lock(&store.shared.files).open.len() <= OPEN_FILES);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_of_one_region_never_wait_for_another() {
    let dir = temp("independent-reads");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let in_region_0 = IVec3::new(0, 0, 0);
    let in_region_1 = IVec3::new(16, 0, 0);
    store.queue([(in_region_0, Patch::replace(full(in_region_0))), (in_region_1, Patch::replace(full(in_region_1)))]);
    store.flush().unwrap();

    let region_1 = lock(&store.shared.files).open.get(&IVec2::new(1, 0)).unwrap().clone();
    let guard = lock(&region_1);
    let reader = store.reader();
    let (tx, rx) = std::sync::mpsc::channel();
    let read = std::thread::spawn(move || tx.send(reader.read(in_region_0)).unwrap());
    // Region 1 stays locked for as long as this waits.
    let record = rx.recv_timeout(std::time::Duration::from_secs(60)).expect("independent region read completes");
    same(&record.unwrap(), &full(in_region_0));
    drop(guard);
    read.join().unwrap();
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reads_during_a_save_see_the_old_or_the_new_record() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, Ordering};

    const N: i32 = 512;
    let dir = temp("read-during-save");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let positions: Vec<_> = (0..N).map(|i| IVec3::new(i % 16, i / 256, i / 16 % 16)).collect();
    store.queue(positions.iter().copied().map(|pos| (pos, Patch::replace(full(pos)))));
    store.flush().unwrap();

    let replacement = ChunkRecord { state: props(&[("version", "new")]), ..Default::default() };
    let new_state = replacement.state.clone();
    // Each read must be the whole old record or the whole new one.
    let new = replacement.clone();
    let whole = Arc::new(move |record: &ChunkRecord, pos: IVec3| {
        let old = full(pos);
        // The cells `full` sets apart from stone.
        let at = [pos.x.rem_euclid(1000) as usize, 9000];
        let cells = |r: &ChunkRecord| r.blocks.as_ref().map(|b| at.map(|i| b.get(i % 32, i / 1024, i / 32 % 32)));
        let fields = |r: &ChunkRecord| {
            (r.state.clone(), r.water.clone(), r.lava.clone(), r.bubbles.clone(), r.fires.clone(), r.entities.clone())
        };
        let is = |r: &ChunkRecord| cells(record) == cells(r) && fields(record) == fields(r);
        is(&old) || is(&new)
    });
    let start = Arc::new(Barrier::new(5));
    let done = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let mut readers = Vec::new();
    for _ in 0..4 {
        let reader = store.reader();
        let positions = positions.clone();
        let whole = whole.clone();
        let start = start.clone();
        let done = done.clone();
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            start.wait();
            let mut first = true;
            loop {
                for &pos in &positions {
                    let Some(record) = reader.read(pos) else {
                        if first {
                            let _ = tx.send(Err(format!("{pos} read as none")));
                        }
                        panic!("{pos} read as none");
                    };
                    if !whole(&record, pos) {
                        if first {
                            let _ = tx.send(Err(format!("{pos} saw a mixed record, state {:?}", record.state)));
                        }
                        panic!("{pos} saw a mixed record, state {:?}", record.state);
                    }
                }
                if first {
                    tx.send(Ok(())).unwrap();
                    first = false;
                }
                if done.load(Ordering::Acquire) {
                    break;
                }
            }
        }));
    }
    start.wait();
    for _ in 0..4 {
        rx.recv().unwrap().unwrap();
    }
    store.queue(positions.iter().copied().map(|pos| (pos, Patch::replace(replacement.clone()))));
    store.flush().unwrap();
    done.store(true, Ordering::Release);
    for reader in readers {
        reader.join().unwrap();
    }
    for pos in positions {
        assert_eq!(store.read(pos).unwrap().state, new_state);
    }
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

/// Review fix S8: only the names the game writes are region files; another
/// spelling of the same region is ignored, never moved aside in its place.
#[test]
fn only_canonical_names_are_region_files() {
    let dir = temp("names");
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    let a = IVec3::new(1, 0, 1);
    store.queue([(a, Patch::replace(full(a)))]);
    store.flush().unwrap();
    drop(store);
    let healthy = fs::read(dir.join("r.0.0.vxr")).unwrap();
    for name in ["r.00.0.vxr", "r.+0.0.vxr", "r.0.-0.vxr"] {
        fs::write(dir.join(name), b"not a region").unwrap();
    }
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert!(damage.is_empty(), "{:?}", damage.iter().map(|d| &d.file).collect::<Vec<_>>());
    same(&store.read(a).unwrap(), &full(a));
    drop(store);
    assert_eq!(fs::read(dir.join("r.0.0.vxr")).unwrap(), healthy, "the region file stays");
    assert_eq!(fs::read(dir.join("r.00.0.vxr")).unwrap(), b"not a region");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn region_files_never_write_through_a_link() {
    use std::os::unix::fs::symlink;
    let root = temp("links");
    let dir = root.join("region");
    fs::create_dir_all(&dir).unwrap();
    let outside = root.join("outside.txt");
    fs::write(&outside, "private").unwrap();
    symlink("../outside.txt", dir.join(file_name(IVec2::new(0, 0)))).unwrap();
    symlink("../created", dir.join(file_name(IVec2::new(1, 0)))).unwrap();
    let (store, damage) = RegionStore::open(&dir, true).unwrap();
    assert_eq!(damage.len(), 2, "both links are set aside");
    let (a, b) = (IVec3::new(0, 0, 0), IVec3::new(REGION_COLUMNS, 0, 0));
    store.queue([(a, Patch::replace(full(a))), (b, Patch::replace(full(b)))]);
    store.flush().unwrap();
    drop(store);
    assert_eq!(fs::read_to_string(&outside).unwrap(), "private");
    assert!(!root.join("created").exists());
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    same(&store.read(a).unwrap(), &full(a));
    same(&store.read(b).unwrap(), &full(b));
    drop(store);
    let _ = fs::remove_dir_all(root);
}
