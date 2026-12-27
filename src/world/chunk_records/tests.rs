//! Chunk record tests (v1.0 Track 3b): what a chunk owns leaves memory with
//! it and comes back when it loads.
use super::*;
use crate::entity::MobKind;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Block;
use crate::world::region::FIRE_STATE;
use crate::world::storage::{LevelInfo, Storage};
use crate::world::terrain::{Dimension, Generation, Generator};
use crate::world::{GeneratedChunk, InstallLight, chunk::local_of, fortress::Feature};
use glam::IVec2;
use std::sync::Arc;

const GROUND: i32 = 64;

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("voxelcraft-records-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn world(dir: &std::path::Path, owned: Option<FxHashSet<IVec3>>) -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let (store, damage) = RegionStore::open(dir, true).unwrap();
    assert!(damage.is_empty());
    w.attach_regions(store, owned, 0, true);
    w
}

fn count(w: &World, name: &str) -> usize {
    w.diagnostics().into_iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no {name}")).1
}

fn nether(dir: &std::path::Path, saved: Option<LevelInfo>) -> World {
    let g = Generator::with_generation(12345, Dimension::Nether, Generation::V13);
    let mut w = World::new_headless(Arc::new(g), Default::default(), 2);
    let (store, damage) = RegionStore::open(dir, true).unwrap();
    assert!(damage.is_empty());
    if let Some(info) = saved {
        let owned = info.props.get(REGION_KEY).map(|s| World::parse_region_chunks(s));
        let generation = info.props.get(GENERATION_KEY).map_or(0, |s| s.parse().unwrap());
        w.attach_regions(store, owned, generation, true);
        if let Some(redstone) = info.props.get("redstone") {
            w.load_redstone(redstone);
        }
        if let Some(text) = info.props.get("chests") {
            w.load_chests(text);
        }
        if let Some(text) = info.props.get("inhabited") {
            w.load_inhabited(text);
        }
        if let Some(text) = info.props.get("falling") {
            w.load_falling_with_motion(text, info.props.get("falling_motion").map_or("", String::as_str));
        }
        w.load_fluid_state(&info.props);
    } else {
        w.attach_regions(store, Some(FxHashSet::default()), 0, true);
    }
    w
}

fn save_nether(w: &mut World, level: &Storage) {
    w.save_records(Vec::new());
    w.flush_regions().unwrap();
    let mut props = BTreeMap::from([
        ("redstone".to_owned(), w.redstone_to_string()),
        ("chests".to_owned(), w.chests_to_string()),
        ("inhabited".to_owned(), w.inhabited_to_string()),
    ]);
    w.save_falling_state(&mut props);
    w.save_region_state(&mut props);
    level.save_level(&LevelInfo { seed: 12345, player: None, props }).unwrap();
}

#[test]
fn generated_nether_fire_stays_idle_beside_a_relit_fire_with_a_saved_delay() {
    let dir = temp("nether-fire");
    let level = Storage::new(&dir);
    let reopen = |mut w: World| {
        save_nether(&mut w, &level);
        drop(w);
        nether(&dir, Some(level.load_level().unwrap()))
    };
    let c = IVec3::new(-3, 1, -3);
    let column = IVec2::new(c.x, c.z);
    let fire = IVec3::new(-87, 58, -77);
    let relit = IVec3::new(-90, 59, -78);
    let mut w = nether(&dir, None);
    assert!(w.load_chunk_now(c));
    for p in [fire, relit] {
        assert_eq!(w.get_block(p), Some(Block::FIRE));
        assert_eq!(w.get_block(p - IVec3::Y), Some(Block::NETHERRACK));
        assert!(!w.tick_intentionally_idle(p, Block::FIRE));
    }
    assert!(w.fire.pending.is_empty());
    assert!(!w.chunks[&c].modified);
    w.unload_test_column(column);
    assert!(!w.redstone_to_string().contains("|i,"), "no markers for untouched terrain");
    assert!(w.load_chunk_now(c));
    let edit = c * 32 + IVec3::splat(4);
    assert!(w.set_block(edit, Block::GLASS));
    assert!(w.tick_intentionally_idle(fire, Block::FIRE));
    assert!(w.tick_intentionally_idle(relit, Block::FIRE));
    // Saving with the chunk loaded also keeps the level's idle markers.
    let mut w = reopen(w);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.get_block(edit), Some(Block::GLASS));
    assert!(w.fire.pending.is_empty());
    assert!(w.tick_intentionally_idle(fire, Block::FIRE));
    // On eviction the chunk's record also holds its live timers.
    assert!(w.set_block(relit, Block::AIR));
    assert!(w.ignite(relit));
    assert!(!w.tick_intentionally_idle(relit, Block::FIRE));
    w.tick_fire(0.5, relit.as_dvec3());
    let delay = w.fire.pending[&relit].due - w.fire.tick;
    assert!((20..=29).contains(&delay), "remaining delay {delay}");
    w.unload_test_column(column);
    assert!(!w.tick_intentionally_idle(fire, Block::FIRE), "the record owns the unloaded marker");
    w.flush_regions().unwrap();
    let saved = w.regions().unwrap().read(c).unwrap();
    assert!(saved.blocks.is_some());
    assert_eq!(saved.fires, [(relit, delay as u32)]);
    let mut w = reopen(w);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.get_block(edit), Some(Block::GLASS));
    assert_eq!(w.fire.pending.len(), 1);
    assert_eq!(w.fire.pending[&relit].due - w.fire.tick, delay);
    assert!(w.tick_intentionally_idle(fire, Block::FIRE));
    for _ in 0..200 {
        w.tick_fire(0.05, fire.as_dvec3());
    }
    assert_eq!(w.get_block(fire), Some(Block::FIRE));
    assert!(!w.fire.pending.contains_key(&fire));
    assert!(w.fire.pending.contains_key(&relit));
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn newer_fire_record_without_a_level_file_keeps_generated_and_strict_fire_idle() {
    interrupted_fire_save(false);
}

#[test]
fn newer_fire_record_overrides_an_older_level_that_owns_the_chunk() {
    interrupted_fire_save(true);
}

fn interrupted_fire_save(level_owns: bool) {
    let dir = temp(if level_owns { "fire-owned" } else { "fire-no-level" });
    let level = Storage::new(&dir);
    let mut w = nether(&dir, None);
    let fire = IVec3::new(-87, 58, -77);
    let relit = IVec3::new(-90, 59, -78);
    let c = chunk_of(fire);
    let strict = c * 32 + IVec3::splat(4);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.get_block(fire), Some(Block::FIRE));
    assert_eq!(w.get_block(relit), Some(Block::FIRE));
    if level_owns {
        save_nether(&mut w, &level);
        assert!(w.level_owns(c));
    }
    assert!(w.place_by_command(strict, Block::fire(7), true));
    assert!(w.set_block(relit, Block::AIR));
    assert!(w.ignite(relit));
    w.tick_fire(0.5, relit.as_dvec3());
    let delay = w.fire.pending[&relit].due - w.fire.tick;
    assert!((20..=29).contains(&delay));
    w.unload_test_column(IVec2::new(c.x, c.z));
    w.flush_regions().unwrap();
    assert_eq!(w.regions().unwrap().read(c).unwrap().fires, [(relit, delay as u32)]);
    // The process stops here, before a level save can include those edits.
    drop(w);

    let mut w = nether(
        &dir,
        level_owns.then(|| {
            let mut info = level.load_level().unwrap();
            info.props.remove("redstone");
            info
        }),
    );
    assert!(w.load_chunk_now(c));
    assert_eq!(w.get_block(strict), Some(Block::fire(7)));
    assert_eq!(w.fire.pending[&relit].due - w.fire.tick, delay);
    assert!(!w.fire.pending.contains_key(&fire), "generated fire started ticking");
    assert!(!w.fire.pending.contains_key(&strict), "strict placement started ticking");
    assert!(w.tick_intentionally_idle(fire, Block::FIRE));
    assert!(w.tick_intentionally_idle(strict, Block::fire(7)));
    assert_eq!(w.fire.pending.len(), 1);
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn evicting_regenerated_fire_after_a_read_error_keeps_saved_edits_and_timers() {
    recover_after_read_error("fire-read-evict", |w, c, _| {
        w.regions().unwrap().set_region_readable(c, true);
        w.unload_test_column(IVec2::new(c.x, c.z));
    });
}

#[test]
fn saving_regenerated_fire_twice_after_a_read_error_keeps_the_original_delay() {
    recover_after_read_error("fire-read-save", |w, c, level| {
        w.regions().unwrap().set_region_readable(c, true);
        save_nether(w, level);
    });
}

#[test]
fn a_failed_eviction_and_another_failed_read_do_not_promote_fallback_fires() {
    recover_after_read_error("fire-read-retry", |w, c, _| {
        w.unload_test_column(IVec2::new(c.x, c.z));
        assert!(w.flush_regions().is_err());
        assert!(w.load_chunk_now(c));
        assert_eq!(w.chunks[&c].record, RecordStatus::Unread);
        assert!(!w.level_owns(c));
        w.regions().unwrap().set_region_readable(c, true);
    });
}

fn recover_after_read_error(name: &str, after_error: impl FnOnce(&mut World, IVec3, &Storage)) {
    let dir = temp(name);
    let level = Storage::new(&dir);
    let c = IVec3::new(-3, 1, -3);
    let fire = IVec3::new(-87, 58, -77);
    let relit = IVec3::new(-90, 59, -78);
    let edit = c * 32 + IVec3::splat(4);
    let mut w = nether(&dir, None);
    assert!(w.load_chunk_now(c));
    assert!(w.set_block(edit, Block::GLASS));
    w.schedule_fire_in(relit, 13);
    save_nether(&mut w, &level);
    drop(w);

    // A write-only file handle forces an I/O error on the first read.
    // The regenerated row still has fire at exactly the marked cell.
    let mut w = nether(&dir, Some(level.load_level().unwrap()));
    w.regions().unwrap().set_region_readable(c, false);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.regions().unwrap().take_notices().len(), 1);
    assert_eq!(w.chunks[&c].record, RecordStatus::Unread);
    assert!(!w.chunks[&c].modified);
    assert_ne!(w.get_block(edit), Some(Block::GLASS));
    assert_eq!(w.get_block(fire), Some(Block::FIRE));
    assert!(w.tick_intentionally_idle(fire, Block::FIRE));
    after_error(&mut w, c, &level);
    save_nether(&mut w, &level);
    drop(w);

    let mut w = nether(&dir, Some(level.load_level().unwrap()));
    assert!(w.load_chunk_now(c));
    assert_eq!(w.get_block(edit), Some(Block::GLASS));
    assert!(w.tick_intentionally_idle(fire, Block::FIRE));
    assert_eq!(w.fire.pending[&relit].due, 13);
    assert_eq!(w.fire.pending.len(), 1);
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_unread_region_keeps_its_own_chest_entities_and_fires_across_saves_and_eviction() {
    let c = IVec3::new(-3, 1, -3);
    let column = IVec2::new(c.x, c.z);
    let fire = IVec3::new(-87, 58, -77);
    let relit = IVec3::new(-90, 59, -78);
    let chest = c * 32 + IVec3::splat(4);
    let gems = Some(Stack::new(Item::DIAMOND, 9));
    let batch = vec![("mobs".to_owned(), "saved batch".to_owned())];
    for evict in [false, true] {
        let dir = temp(if evict { "unread-region-evict" } else { "unread-region-save" });
        let level = Storage::new(&dir);
        let mut w = nether(&dir, None);
        assert!(w.load_chunk_now(c));
        assert!(w.set_block(chest, Block::CHEST));
        w.chest_mut(chest).unwrap().slots[3] = gems;
        w.schedule_fire_in(relit, 13);
        w.unload_test_column(column);
        w.store_entities(vec![(c, batch.clone())]);
        // Make the region record older than the level. It still owns the row.
        save_nether(&mut w, &level);
        save_nether(&mut w, &level);
        drop(w);

        let mut w = nether(&dir, Some(level.load_level().unwrap()));
        assert!(!w.level_owns(c));
        let store = w.regions().unwrap();
        store.set_region_readable(c, false);
        let chunk = crate::workers::LoadedChunk::new(&w.generator, Some(&store.reader()), c);
        w.center = Some(c);
        w.gen_in_flight.insert(c);
        w.install_column(vec![chunk], None);
        assert_eq!(w.chunks[&c].record, RecordStatus::Unread);
        assert_ne!(w.get_block(chest), Some(Block::CHEST));
        w.regions().unwrap().set_region_readable(c, true);
        if evict {
            // Generated state is no evidence that the disk record was empty.
            w.remember_idle_tick(fire, Block::FIRE);
            w.unload_test_column(column);
        }
        save_nether(&mut w, &level);
        save_nether(&mut w, &level);
        drop(w);

        let mut w = nether(&dir, Some(level.load_level().unwrap()));
        assert!(!w.level_owns(c));
        assert!(w.load_chunk_now(c));
        assert_eq!(w.chest(chest).unwrap().slots[3], gems);
        assert_eq!(w.take_entity_records(), [(c, vec![batch.clone()])]);
        assert!(w.tick_intentionally_idle(fire, Block::FIRE));
        assert_eq!(w.fire.pending[&relit].due, 13);
        assert_eq!(w.fire.pending.len(), 1);
        drop(w);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn saving_before_revisiting_an_unread_row_cannot_claim_the_generated_state() {
    reopen_before_streaming("unread-second-save", false, false);
}

#[test]
fn falling_through_an_unread_row_does_not_replace_its_chest_or_mobs() {
    reopen_before_streaming("unread-in-flight", true, false);
    reopen_before_streaming("unread-in-flight-evicted", true, true);
}

fn reopen_before_streaming(name: &str, falling: bool, evict: bool) {
    let dir = temp(name);
    let level = Storage::new(&dir);
    let c = IVec3::ZERO;
    let chest = IVec3::splat(4);
    let extra = chest + IVec3::X;
    let gems = Some(Stack::new(Item::DIAMOND, 9));
    let batch = vec![("mobs".to_owned(), "saved batch".to_owned())];
    let mut w = nether(&dir, None);
    assert!(w.load_chunk_now(c));
    assert!(w.set_block(chest, Block::CHEST));
    w.chest_mut(chest).unwrap().slots[3] = gems;
    w.set_inhabited_time(chest, 731);
    w.unload_test_column(IVec2::ZERO);
    w.store_entities(vec![(c, batch.clone())]);
    save_nether(&mut w, &level);
    drop(w);

    let mut w = nether(&dir, Some(level.load_level().unwrap()));
    w.regions().unwrap().set_region_readable(c, false);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.chunks[&c].record, RecordStatus::Unread);
    w.regions().unwrap().set_region_readable(c, true);
    // A generated chest the player previously removed, and time spent
    // nearby. Neither means the row's saved state was successfully read.
    w.chests.insert(extra, Default::default());
    w.set_inhabited_time(extra, 34);
    if falling {
        let index = w.summon_falling(extra.as_dvec3(), Block::SAND);
        w.falling_mut(index).unwrap().portal_cooldown = 19;
    }
    if evict {
        w.unload_test_column(IVec2::ZERO);
    }
    let other = IVec3::new(37, 4, 4);
    assert!(w.load_chunk_now(chunk_of(other)));
    w.set_inhabited_time(other, 91);
    save_nether(&mut w, &level);
    if !evict {
        assert_eq!(w.inhabited_time(chest), 34);
        assert!(w.chest(extra).is_some());
    }
    drop(w);

    // Optimize World, or a quick save after opening elsewhere, before
    // either chunk has streamed in.
    let mut w = nether(&dir, Some(level.load_level().unwrap()));
    assert!(!w.level_owns(c));
    save_nether(&mut w, &level);
    drop(w);
    let mut w = nether(&dir, Some(level.load_level().unwrap()));
    assert!(w.load_chunk_now(c));
    assert_eq!(w.chest(chest).and_then(|ch| ch.slots[3]), gems);
    assert!(w.chest(extra).is_none());
    assert_eq!(w.inhabited_time(chest), 731);
    assert_eq!(w.take_entity_records(), [(c, vec![batch])]);
    if falling {
        let [sand] = w.falling_blocks() else { panic!("expected exactly one falling block") };
        assert_eq!((sand.block, sand.portal_cooldown), (Block::SAND, 19));
    }
    assert!(w.load_chunk_now(chunk_of(other)));
    assert_eq!(w.inhabited_time(other), 91);
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn carried_sand_joins_distinct_sand_already_in_the_record() {
    reopen_carried_sand("unread-sand-distinct", true);
}

#[test]
fn carried_sand_is_not_replayed_after_eviction_and_an_interrupted_save() {
    reopen_carried_sand("unread-sand-interrupted", false);
}

fn reopen_carried_sand(name: &str, record_has_sand: bool) {
    let dir = temp(name);
    let level = Storage::new(&dir);
    let c = IVec3::ZERO;
    let chest = IVec3::splat(4);
    let gems = Some(Stack::new(Item::DIAMOND, 9));
    let summon = |w: &mut World, offset: IVec3| {
        let i = w.summon_falling((chest + offset).as_dvec3(), Block::SAND);
        let sand = w.falling_mut(i).unwrap();
        let motion = (offset - IVec3::Y).as_dvec3();
        sand.set_motion(motion);
        (Block::SAND, sand.pos, motion)
    };
    let mut w = nether(&dir, None);
    assert!(w.load_chunk_now(c));
    assert!(w.set_block(chest, Block::CHEST));
    w.chest_mut(chest).unwrap().slots[3] = gems;
    let recorded = record_has_sand.then(|| summon(&mut w, IVec3::Z));
    w.unload_test_column(IVec2::ZERO);
    save_nether(&mut w, &level);
    drop(w);

    let mut w = nether(&dir, Some(level.load_level().unwrap()));
    assert!(!w.level_owns(c));
    w.regions().unwrap().set_region_readable(c, false);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.chunks[&c].record, RecordStatus::Unread);
    w.regions().unwrap().set_region_readable(c, true);
    let carried = summon(&mut w, IVec3::X);
    save_nether(&mut w, &level);
    let id = w.falling_blocks()[0].identity.uuid;
    assert!(id.is_some());
    drop(w);

    let reopen = || nether(&dir, Some(level.load_level().unwrap()));
    let mut w = reopen();
    assert!(!w.level_owns(c));
    assert_eq!(w.stored_falling_blocks(), 1);
    assert!(w.load_chunk_now(c));
    assert_eq!(w.chest(chest).unwrap().slots[3], gems);
    let sand = |w: &World| w.falling_blocks().iter().map(|f| (f.block, f.pos, f.motion())).collect::<Vec<_>>();
    if let Some(recorded) = recorded {
        let falls = sand(&w);
        assert_eq!(falls.len(), 2);
        assert!(falls.contains(&carried));
        assert!(falls.contains(&recorded));
    } else {
        assert_eq!(sand(&w), [carried]);
        // Recovery must prefer the newest motion, even when none of the
        // saved coordinates can identify the older copy.
        let block = w.falling_mut(0).unwrap();
        assert_eq!(block.identity.uuid, id);
        block.pos += IVec3::ONE.as_dvec3();
        block.set_motion(-IVec3::ONE.as_dvec3());
        let newer = (block.block, block.pos, block.motion());
        w.unload_test_column(IVec2::ZERO);
        w.flush_regions().unwrap();
        let row = w.regions().unwrap().read(c).unwrap();
        assert!(row.state.iter().any(|(key, _)| key == "falling"));
        // The region reached disk, but the level still carries the same fall.
        drop(w);
        w = reopen();
        save_nether(&mut w, &level);
        drop(w);
        w = reopen();
        assert!(w.load_chunk_now(c));
        assert_eq!(w.chest(chest).unwrap().slots[3], gems);
        assert_eq!(sand(&w), [newer]);
        assert_eq!(w.falling_blocks()[0].identity.uuid, id);
    }
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_newer_fire_record_survives_a_save_before_the_chunk_is_revisited() {
    use crate::world::composter;
    let dir = temp("fire-recovery");
    let level = Storage::new(&dir);
    let p = IVec3::new(8, GROUND + 1, 5);
    let q = p + IVec3::X;
    let other = p + IVec3::Z;
    let c = chunk_of(p);
    let b = Block::fire(7);
    for (evict, legacy) in [(true, false), (false, false), (false, true)] {
        let mut w = nether(&dir, None);
        w.insert_chunk(c, World::flat_test_chunk(c.y, GROUND), true);
        w.insert_chunk(c + IVec3::Y, World::flat_test_chunk(c.y + 1, GROUND), false);
        for cell in [p, q] {
            assert!(w.place_by_command(cell, b, true));
        }
        assert!(w.place_by_command(other, composter::state(7), true));
        w.schedule_fire_in(q, 3);
        save_nether(&mut w, &level);
        // Swap the live and idle fires without changing either final age.
        // The level's idle marker is now stale even though its state matches.
        assert!(w.place_by_command(q, Block::AIR, true));
        assert!(w.place_by_command(q, b, true));
        w.schedule_fire_in(p, 13);
        if evict {
            w.unload_test_column(IVec2::ZERO);
        } else {
            // Autosave also writes the blocks before replacing the level.
            w.save_records(Vec::new());
        }
        w.flush_regions().unwrap();
        drop(w);

        let mut info = level.load_level().unwrap();
        if legacy {
            // An interrupted first save can leave the ownership list
            // missing, so the old level still claims every chunk.
            info.props.remove(REGION_KEY);
            info.props.remove(GENERATION_KEY);
        }
        let mut w = nether(&dir, Some(info));
        assert!(w.tick_intentionally_idle(p, b));
        assert!(!w.tick_intentionally_idle(q, b));
        if !evict {
            // A save during a worker read leaves ownership with the level.
            w.gen_in_flight.extend([c, c + IVec3::Y]);
            save_nether(&mut w, &level);
            assert!(w.level_owns(c));
            assert_eq!(w.regions().unwrap().stats().1, 1, "no patch for the untouched row");
            drop(w);
            w = nether(&dir, Some(level.load_level().unwrap()));
        }
        save_nether(&mut w, &level);
        assert!(!w.tick_intentionally_idle(p, b));
        drop(w);

        let mut w = nether(&dir, Some(level.load_level().unwrap()));
        assert!(w.load_chunk_now(c));
        assert_eq!(w.fire.pending.len(), 1);
        assert_eq!(w.fire.pending[&p].due, 13);
        assert!(!w.tick_intentionally_idle(p, b));
        assert!(w.tick_intentionally_idle(q, b));
        assert!(w.tick_intentionally_idle(other, composter::state(7)));
        // Five ticks off the delay, with no block edit since the load.
        w.tick_fire(0.25, p.as_dvec3());
        assert!(!w.chunks[&c].unsaved);
        save_nether(&mut w, &level);
        drop(w);
        let mut w = nether(&dir, Some(level.load_level().unwrap()));
        assert!(w.load_chunk_now(c));
        assert_eq!(w.fire.pending[&p].due, 8);
        assert!(w.tick_intentionally_idle(q, b));
        for cell in [p, q] {
            assert!(w.place_by_command(cell, Block::AIR, true));
        }
        save_nether(&mut w, &level);
        let record = w.regions().unwrap().read(c).unwrap();
        assert!(!record.state.iter().any(|(key, _)| key == FIRE_STATE));
        assert!(record.fires.is_empty());
        drop(w);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn fire_records_ignore_wrong_cells_keep_one_delay_and_repair_missing_ticks() {
    use crate::world::chunk::index;
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let p = IVec3::new(-31, GROUND + 1, -31);
    let c = chunk_of(p);
    let foreign = p + IVec3::X * 32;
    let mut data = World::flat_test_chunk(c.y, GROUND);
    for x in 1..=4 {
        Arc::make_mut(&mut data).set(x, 1, 1, Block::fire(5));
    }
    w.insert_chunk(chunk_of(foreign), data.clone(), false);
    let a = index(1, 1, 1);
    let b = index(2, 1, 1);
    let d = index(4, 1, 1);
    let cells = format!("6|{a},5;{a},5;{b},5;{d},3;{d},16;{d},5,x;0,0;-1,0;32768,0;broken;");
    let live = p + IVec3::X;
    let stale = p + IVec3::X * 2;
    let id = Block::fire(5).0;
    w.load_redstone(&format!("v2,0,0|i,{},{},{},{id}", stale.x, stale.y, stale.z));
    let record = ChunkRecord {
        blocks: Some(data),
        state: vec![(FIRE_STATE.into(), cells), (FIRE_STATE.into(), format!("5|{d},5;"))],
        fires: vec![(live, 0), (live, 3), (foreign, 3), (p - IVec3::Y, 4)],
        ..Default::default()
    };
    w.insert_record(c, record, InstallLight::Now);
    assert!(w.tick_intentionally_idle(p, Block::fire(5)));
    assert!(!w.tick_intentionally_idle(live, Block::fire(5)));
    assert_eq!(w.fire.pending[&live].due, 0);
    for repair in [stale, p + IVec3::X * 3] {
        assert!((30..=39).contains(&w.fire.pending[&repair].due));
    }
    assert_eq!(w.fire.pending.len(), 3);
    assert_eq!(count(&w, "redstone.idle"), 1);
}

#[test]
fn a_legacy_idle_fire_migrates_without_silencing_an_unmarked_fire() {
    let dir = temp("fire-migrate");
    let p = IVec3::new(1, GROUND + 1, 1);
    let c = chunk_of(p);
    let mut data = World::flat_test_chunk(c.y, GROUND);
    for x in [1, 2] {
        Arc::make_mut(&mut data).set(x, 1, 1, Block::FIRE);
    }
    let mut w = world(&dir, None);
    w.saved.insert(c, data);
    w.load_redstone(&format!("v2,0,0|i,1,65,1,{}", Block::FIRE.0));
    w.save_records(Vec::new());
    w.flush_regions().unwrap();
    assert!(!w.redstone_to_string().contains("|i,"));
    drop(w);
    let mut w = world(&dir, Some(Default::default()));
    assert!(w.load_chunk_now(c));
    assert!(w.tick_intentionally_idle(p, Block::FIRE));
    assert_eq!(w.fire.pending.len(), 1);
    assert!((30..=39).contains(&w.fire.pending[&(p + IVec3::X)].due));
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_older_region_uses_level_markers_except_where_it_saved_a_real_tick() {
    let p = IVec3::new(1, GROUND + 1, 1);
    let c = chunk_of(p);
    let mut data = World::flat_test_chunk(c.y, GROUND);
    for x in [1, 2, 3] {
        Arc::make_mut(&mut data).set(x, 1, 1, Block::FIRE);
    }
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let id = Block::FIRE.0;
    w.load_redstone(&format!("v2,0,0|i,1,65,1,{id}|i,2,65,1,{id}"));
    let record = ChunkRecord { blocks: Some(data), fires: vec![(p, 11)], ..Default::default() };
    w.insert_record(c, record, InstallLight::Now);
    assert_eq!(w.fire.pending[&p].due, 11);
    assert!(!w.tick_intentionally_idle(p, Block::FIRE));
    assert!(w.tick_intentionally_idle(p + IVec3::X, Block::FIRE));
    assert!((30..=39).contains(&w.fire.pending[&(p + IVec3::X * 2)].due));
    assert_eq!(w.fire.pending.len(), 2);
}

#[test]
fn a_newer_neighbour_does_not_revive_a_level_owned_chunks_old_fire_delay() {
    let dir = temp("fire-neighbour");
    let p = IVec3::new(1, GROUND + 1, 1);
    let c = chunk_of(p);
    let mut w = nether(&dir, None);
    w.insert_chunk(c, World::flat_test_chunk(c.y, GROUND), true);
    assert!(w.place_by_command(p, Block::FIRE, true));
    w.schedule_fire_in(p, 4);
    w.unload_test_column(IVec2::ZERO);
    // Only the other chunk in this region has a generation past the level.
    let neighbour = ChunkRecord { blocks: Some(World::flat_test_chunk(c.y, GROUND)), ..Default::default() };
    w.regions().unwrap().queue([(c + IVec3::X, Patch { generation: 3, ..Patch::replace(neighbour) })]);
    w.flush_regions().unwrap();
    drop(w);
    let props = BTreeMap::from([
        ("redstone".into(), format!("v2,0,0|i,1,65,1,{}", Block::FIRE.0)),
        (REGION_KEY.into(), "0,2,0".into()),
        (GENERATION_KEY.into(), "2".into()),
    ]);
    let mut w = nether(&dir, Some(LevelInfo { seed: 12345, player: None, props }));
    assert_eq!(w.save_generation(), 3);
    assert!(w.load_chunk_now(c));
    assert!(w.tick_intentionally_idle(p, Block::FIRE));
    assert!(w.fire.pending.is_empty());
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_edited_row_can_be_saved_before_its_other_bubble_column_half_arrives() {
    use crate::world::{bubble::DOWN, chunk::ChunkData, redstone_order::flags::STRICT};
    let water = IVec3::new(-1, 64, 12);
    let upper = chunk_of(water);
    let lower = upper - IVec3::Y;
    let generated = |w: &mut World, c: IVec3| {
        let (y, b) = if c == upper { (0, Block::WATER) } else { (31, Block::MAGMA) };
        let mut data = ChunkData::Uniform(Block::STONE);
        data.set(30, y, 12, b);
        data.set(31, y, 12, b);
        w.insert_chunk(c, Arc::new(data), false);
    };
    for [first, second] in [[lower, upper], [upper, lower]] {
        for evict in [false, true] {
            let dir = temp("half-seam");
            let mut w = world(&dir, Some(FxHashSet::default()));
            generated(&mut w, first);
            let p = if first == upper { water } else { water - IVec3::Y };
            let untouched = w.get_block(p).unwrap();
            let touched = p - IVec3::X;
            assert!(w.edit_exact_flags(touched, Block::AIR, STRICT));
            assert!(w.edit_exact_flags(touched, untouched, STRICT));
            assert_eq!(w.active_fluids(), 0);
            let mask = format!("-32,{},12,2147483648", p.y);
            assert_eq!(w.bubble_edges_to_string(), mask);
            if evict {
                w.unload_test_column(IVec2::new(-1, 0));
                assert!(w.fluids.bubble_edges.is_empty());
            }
            w.save_records(Vec::new());
            w.flush_regions().unwrap();
            let owned = World::parse_region_chunks(&w.region_chunks_to_string());
            let mut props = BTreeMap::new();
            w.save_fluid_state(&mut props);
            assert!(props[FLUID_TICKS_KEY].is_empty());
            if evict {
                assert!(!props.contains_key(BUBBLE_EDGES_KEY));
                assert!(w.regions().unwrap().read(first).unwrap().state.contains(&(BUBBLE_EDGES_KEY.into(), mask)));
            } else {
                assert_eq!(props[BUBBLE_EDGES_KEY], mask);
            }
            drop(w);

            let mut w = world(&dir, Some(owned));
            w.load_fluid_state(&props);
            if evict {
                generated(&mut w, second);
            }
            assert!(w.load_chunk_now(first));
            if !evict {
                w.tick_bubbles();
                generated(&mut w, second);
            }
            assert_eq!(w.fluids.bubble_edges.is_empty(), first == upper);
            assert_eq!(w.fluids.bubbles.iter().copied().collect::<Vec<_>>(), [water]);
            w.tick_bubbles();
            assert_eq!(w.get_block(water), Some(DOWN));
            assert_eq!(w.get_block(water - IVec3::X), Some(Block::WATER));
            w.save_fluid_state(&mut props);
            assert!(!props.contains_key(BUBBLE_EDGES_KEY));
            drop(w);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn a_saved_base_rebuilds_the_unedited_water_rows_discarded_seed() {
    use crate::world::{
        bubble::DOWN,
        redstone_order::flags::STRICT,
        terrain::{Dimension, Generation},
        world_type::{FlatSettings, Layer, StructureSets, WorldKind, WorldOptions},
    };
    let settings = FlatSettings {
        layers: vec![Layer::new(31, Block::STONE), Layer::new(1, Block::MAGMA), Layer::new(1, Block::WATER)],
        structures: Some(StructureSets::NONE),
        ..Default::default()
    };
    let options = Arc::new(WorldOptions::new(WorldKind::Flat(settings)));
    let g = Arc::new(Generator::with_options(7, Dimension::Overworld, Generation::V13, options));
    let dir = temp("pending-seam");
    let open = || {
        let mut w = World::new_headless(g.clone(), Default::default(), 2);
        let (store, damage) = RegionStore::open(&dir, true).unwrap();
        assert!(damage.is_empty());
        w.attach_regions(store, Some(FxHashSet::default()), 0, true);
        w
    };
    let source = IVec3::new(12, -32, 17);
    let upper = chunk_of(source);
    let lower = upper - IVec3::Y;
    for water_loaded in [false, true] {
        let mut w = open();
        assert!(w.load_chunk_now(lower));
        if water_loaded {
            assert!(w.load_chunk_now(upper));
        }
        // Only the support row will keep its blocks on disk.
        assert!(w.edit_exact_flags(source - IVec3::Y * 2, Block::DIRT, STRICT));
        assert!(w.load_chunk_now(upper));
        assert_eq!(w.fluids.bubbles.len(), 1024);
        assert!(!w.chunks[&upper].modified);
        assert_eq!(w.fluids.bubble_edges.len(), 32);
        assert!(w.fluid_ticks_to_string().is_empty());
        w.unload_test_column(IVec2::ZERO);
        w.flush_regions().unwrap();
        drop(w);

        let mut w = open();
        assert!(w.load_chunk_now(upper));
        w.tick_bubbles();
        assert_eq!(w.get_block(source), Some(Block::WATER));
        assert!(w.load_chunk_now(lower));
        assert_eq!(w.fluids.bubbles.len(), 1024);
        w.tick_bubbles();
        assert_eq!(w.get_block(source), Some(DOWN));
        assert!(w.fluids.bubble_edges.is_empty());
        drop(w);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn a_saved_bubble_seed_waits_for_the_base_and_never_refills_a_drained_column() {
    use crate::world::{bubble::UP, chunk::ChunkData, redstone_order::flags::STRICT};
    let dir = temp("bubble-seam");
    let p = IVec3::new(8, 64, 12);
    let upper = chunk_of(p);
    let lower = upper - IVec3::Y;
    let open = || world(&dir, Some(FxHashSet::default()));
    let mut w = open();
    for (c, y, b) in [(lower, 31, Block::SOUL_SAND), (upper, 0, Block::WATER)] {
        let mut data = ChunkData::Uniform(Block::STONE);
        data.set(8, y, 12, b);
        data.set(9, y, 12, b);
        w.insert_chunk(c, Arc::new(data), false);
    }
    // An unrelated edit in each row makes both sets of blocks persistent.
    for c in [lower, upper] {
        w.edit_exact_flags(c * 32 + IVec3::ONE, Block::DIRT, STRICT);
    }
    assert_eq!(w.fluid_ticks_to_string(), "b8,64,12|b9,64,12");
    w.unload_test_column(IVec2::ZERO);
    w.flush_regions().unwrap();
    assert_eq!(w.regions().unwrap().read(upper).unwrap().bubbles, [p, p + IVec3::X]);
    drop(w);
    let mut w = open();
    assert!(w.load_chunk_now(upper));
    w.tick_bubbles();
    assert_eq!(w.get_block(p), Some(Block::WATER));
    assert_eq!(w.fluids.bubbles.len(), 2);
    assert_eq!(w.active_fluids(), 0);
    assert!(w.load_chunk_now(lower));
    assert_eq!(w.active_fluids(), 2);
    w.tick_bubbles();
    assert!(w.fluids.bubbles.is_empty());
    assert_eq!(w.get_block(p), Some(UP));
    assert_eq!(w.get_block(p + IVec3::X), Some(UP));
    assert!(w.edit_exact_flags(p, Block::AIR, STRICT));
    assert!(w.edit_exact_flags(p + IVec3::X, Block::WATER, STRICT));
    w.unload_test_column(IVec2::ZERO);
    w.flush_regions().unwrap();
    drop(w);
    for order in [[lower, upper], [upper, lower]] {
        let mut w = open();
        for c in order {
            assert!(w.load_chunk_now(c));
            w.tick_bubbles();
        }
        assert!(w.fluids.bubbles.is_empty());
        assert_eq!(w.get_block(p), Some(Block::AIR));
        assert_eq!(w.get_block(p + IVec3::X), Some(Block::WATER));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A chest with diamonds, a spawner, a furnace, a sign, flowing water and
/// a fire, all in column x = 1.
fn furnish(w: &mut World) -> (IVec3, IVec3, IVec3) {
    let chest = IVec3::new(40, GROUND + 1, 5);
    assert!(w.set_block(chest, Block::CHEST));
    w.chest_mut(chest).unwrap().slots[3] = Some(Stack::new(Item::DIAMOND, 9));
    let spawner = IVec3::new(44, GROUND + 1, 5);
    w.set_block(spawner, Block::SPAWNER);
    w.set_spawner(spawner, MobKind::Zombie);
    assert!(w.set_block(IVec3::new(48, GROUND + 1, 5), Block::FURNACE));
    let water = IVec3::new(52, GROUND + 1, 9);
    w.set_block(water, Block::WATER);
    let fire = IVec3::new(56, GROUND + 1, 9);
    w.set_block(fire, Block::FIRE);
    (chest, spawner, water)
}

#[test]
fn an_unloading_chunk_takes_what_it_owns_to_its_record_and_gets_it_back() {
    let dir = temp("unload");
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.load_test_column(IVec2::new(0, 0), GROUND);
    w.load_test_column(IVec2::new(1, 0), GROUND);
    let (chest, spawner, water) = furnish(&mut w);
    let (chests, spawners, furnaces) = (w.chests_to_string(), w.spawners_to_string(), w.furnaces_to_string());
    assert!(count(&w, "fluid.pending") > 0 && count(&w, "fire.scheduled") > 0);

    w.unload_test_column(IVec2::new(1, 0));
    // Nothing of the column stays in memory.
    assert_eq!(count(&w, "chests"), 0);
    assert_eq!(count(&w, "spawners"), 0);
    assert_eq!(count(&w, "furnaces"), 0);
    assert_eq!(count(&w, "chunks.saved_unloaded"), 0, "the blocks are in the record, not in memory");
    assert_eq!(count(&w, "fluid.pending") + count(&w, "fluid.suspended"), 0);
    assert_eq!(count(&w, "fire.scheduled"), 0);
    assert_eq!(w.get_block(chest), None);
    w.flush_regions().unwrap();

    w.load_test_column(IVec2::new(1, 0), GROUND);
    assert_eq!(w.get_block(chest), Some(Block::CHEST));
    assert_eq!(w.chests_to_string(), chests);
    assert_eq!(w.spawners_to_string(), spawners);
    assert_eq!(w.furnaces_to_string(), furnaces);
    assert_eq!(w.chest(chest).unwrap().slots[3], Some(Stack::new(Item::DIAMOND, 9)));
    assert_eq!(w.get_block(spawner), Some(Block::SPAWNER));
    assert!(w.fluid_ticks_to_string().contains(&format!("w{},{},{}", water.x, water.y, water.z)), "fluid ticks too");
    assert!(count(&w, "fire.scheduled") > 0, "the fire's tick came back");
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn restoring_an_unrelated_hive_neither_erases_nor_replays_a_pending_explosion() {
    use crate::entity::{Ctx, Entities, PlayerId, bee::Occupant};
    use crate::world::bees::HIVE;

    let dir = temp("hive-anger");
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.load_test_column(IVec2::ZERO, GROUND);
    w.load_test_column(IVec2::X, GROUND);
    let p = IVec3::new(8, GROUND + 1, 5);
    let far = p + 32 * IVec3::X;
    w.set_block(far, HIVE);
    assert!(w.bee_enter(far, Occupant::natural(15)));
    w.unload_test_column(IVec2::X);
    w.flush_regions().unwrap();

    w.set_block(p, HIVE);
    assert!(w.bee_enter(p, Occupant::natural(0)));
    w.detonate(&[p], 4.0, true, true, false);
    let pending = w.beehives_to_string();
    w.load_test_column(IVec2::X, GROUND);
    assert_eq!(w.beehive(far).unwrap().bees[0], Some(Occupant::natural(15)));
    w.unload_test_column(IVec2::X);
    w.flush_regions().unwrap();
    assert_eq!(w.beehives_to_string(), pending);

    let mut entities = Entities::new(31);
    let (lo, hi) = crate::physics::Shape::new(0.3, 1.8).aabb(p.as_dvec3() + 2.0 * glam::DVec3::Z);
    entities.set_bee_box_players(vec![(PlayerId::HOST, lo, hi)]);
    let ctx = Ctx::overworld(vec![], 1.);
    w.tick_beehives(&mut entities, 0.05, &ctx);
    assert_eq!(entities.mobs.len(), 1);
    assert_eq!(entities.mobs[0].bee_target_player(), Some(PlayerId::HOST));

    // The far chunk was written while anger was pending in the near one.
    entities.spawn(MobKind::Bee, p.as_dvec3());
    w.load_test_column(IVec2::X, GROUND);
    w.tick_beehives(&mut entities, 0.05, &ctx);
    assert_eq!(entities.mobs.len(), 2);
    assert_eq!(entities.mobs[1].bee_target_player(), None);
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_hive_records_append_local_events_in_order_and_ignore_foreign_anger() {
    use crate::entity::bee::Occupant;

    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let p = IVec3::new(8, GROUND + 1, 5);
    let far = p + IVec3::X * 32;
    let near = serde_json::json!({"released": [[p.to_array(), Occupant::natural(3).save()]]});
    w.load_beehives(&near.to_string());
    w.hive_hit_by_explosion(p);
    let pending = w.beehives_to_string();

    let bee = Occupant::natural(7);
    let text = serde_json::json!({
        "released": [[far.to_array(), bee.save()]],
        "angered": [[0, p.to_array()], [0, far.to_array()], [1, far.to_array()]],
    });
    let record = ChunkRecord { state: vec![("beehives".into(), text.to_string())], ..Default::default() };
    w.restore_record(chunk_of(far), record);
    let merged: serde_json::Value = serde_json::from_str(&w.beehives_to_string()).unwrap();
    assert_eq!(merged["angered"], serde_json::json!([[1, p.to_array()], [1, far.to_array()], [2, far.to_array()]]));

    let mut saved = w.take_chunk_state(&|pos| pos == chunk_of(far), &|_| false);
    assert_eq!(w.beehives_to_string(), pending);
    let chunk = saved.remove(&chunk_of(far)).unwrap();
    let (_, hive_text) = chunk.state.iter().find(|(k, _)| k == "beehives").unwrap();
    let data: serde_json::Value = serde_json::from_str(hive_text).unwrap();
    assert_eq!(data["released"], serde_json::json!([[far.to_array(), bee.save()]]));
    assert_eq!(data["angered"], serde_json::json!([[0, far.to_array()], [1, far.to_array()]]));
}

#[test]
fn a_blast_that_released_no_bees_still_belongs_to_its_chunk() {
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let p = IVec3::new(8, GROUND + 1, 5);
    let empty = w.beehives_to_string();
    w.hive_hit_by_explosion(p);
    let pending = w.beehives_to_string();
    let pos = chunk_of(p);
    let mut saved = w.take_chunk_state(&|c| c == pos, &|_| false);
    assert_eq!(w.beehives_to_string(), empty);
    let record = ChunkRecord { state: saved.remove(&pos).unwrap().state, ..Default::default() };
    w.restore_record(pos, record);
    assert_eq!(w.beehives_to_string(), pending);
}

#[test]
fn a_chunk_the_level_file_holds_ignores_its_records_older_state() {
    let dir = temp("owned");
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.load_test_column(IVec2::new(1, 0), GROUND);
    let (chest, ..) = furnish(&mut w);
    w.unload_test_column(IVec2::new(1, 0));
    drop(w);
    // The level file names the chest's chunk: it holds that chunk's state
    // (here: an emptied chest), and the record's state is older.
    let owned: FxHashSet<IVec3> = [chunk_of(chest)].into_iter().collect();
    let mut w = world(&dir, Some(owned));
    let empty = crate::world::chest::Chest::default().serialize();
    w.load_chests(&format!("{},{},{}={empty}", chest.x, chest.y, chest.z));
    w.load_test_column(IVec2::new(1, 0), GROUND);
    assert_eq!(w.get_block(chest), Some(Block::CHEST), "the blocks still come from the record");
    assert!(w.chest(chest).unwrap().slots.iter().all(Option::is_none), "the level file's chest wins");
    assert_eq!(count(&w, "spawners"), 0, "the record's spawner state is older than the level file");
    // Once it unloads, its record holds it all again.
    w.unload_test_column(IVec2::new(1, 0));
    assert_eq!(w.region_chunks_to_string(), "");
    w.load_test_column(IVec2::new(1, 0), GROUND);
    assert!(w.chest(chest).unwrap().slots.iter().all(Option::is_none));
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_first_save_moves_the_level_files_unloaded_state_into_records() {
    let dir = temp("migrate");
    // A world from before region storage: chests in the level file for an
    // unloaded chunk, and a saved chunk from `chunks.bin`.
    let far = IVec3::new(200, GROUND + 1, 200);
    let mut saved: crate::world::storage::SavedChunks = Default::default();
    let mut data = World::flat_test_chunk(2, GROUND);
    let l = far.rem_euclid(IVec3::splat(32));
    Arc::make_mut(&mut data).set(l.x as usize, l.y as usize, l.z as usize, Block::CHEST);
    saved.insert(chunk_of(far), data);
    let mut w = World::new_headless(Arc::new(Generator::new(3)), saved, 2);
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    w.attach_regions(store, None, 0, true);
    let mut held = crate::world::chest::Chest::default();
    held.slots[0] = Some(Stack::new(Item::DIAMOND, 5));
    w.load_chests(&format!("{},{},{}={}", far.x, far.y, far.z, held.serialize()));
    let text = w.chests_to_string();
    assert!(!text.is_empty());
    w.load_test_column(IVec2::new(0, 0), GROUND);
    assert!(w.keeps_entities(IVec3::new(9, 2, 9)), "the level file holds every chunk until the first save");
    let queued = w.save_records(Vec::new());
    assert!(queued >= 2, "{queued}");
    assert_eq!(w.chests_to_string(), "", "the unloaded chest left memory");
    assert_eq!(count(&w, "chunks.saved_unloaded"), 0);
    assert!(!w.keeps_entities(IVec3::new(9, 2, 9)));
    let owned = World::parse_region_chunks(&w.region_chunks_to_string());
    assert_eq!(owned.len(), w.generator.dimension.column_chunks() as usize, "the loaded column");
    w.flush_regions().unwrap();
    drop(w);
    // Reopened from the regions: the chest and its chunk are there.
    let mut w = world(&dir, Some(owned));
    w.load_test_column(IVec2::new(far.x.div_euclid(32), far.z.div_euclid(32)), GROUND);
    assert_eq!(w.get_block(far), Some(Block::CHEST));
    assert_eq!(w.chests_to_string(), text);
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

fn generated_container(at: IVec3, block: Block, feature: Feature) -> GeneratedChunk {
    let mut data = World::flat_test_chunk(chunk_of(at).y, GROUND);
    let l = local_of(at);
    Arc::make_mut(&mut data).set(l.x as usize, l.y as usize, l.z as usize, block);
    GeneratedChunk {
        data,
        features: vec![(at, feature)],
        fluid_ticks: Vec::new(),
        bubble_seeds: Vec::new(),
        rolled: Vec::new(),
        block_ticks: Vec::new(),
    }
}

/// Neon review N1: a generated chunk loading from its record gets its
/// structure chest from the record, and its loot isn't rolled again
/// (rolling would advance the loot sequence, number new explorer maps and
/// claim new chest identities on every reload).
#[test]
fn a_generated_chunk_reloading_from_its_record_rolls_no_structure_loot_again() {
    let dir = temp("features");
    let mut w = world(&dir, Some(FxHashSet::default()));
    let chest = IVec3::new(40, GROUND + 1, 5);
    let pos = chunk_of(chest);
    // Seed 0: the table's world loot sequence rolls it.
    let generated = || generated_container(chest, Block::CHEST, Feature::DungeonChest(0));
    w.insert_generated(pos, generated(), None, InstallLight::Now);
    assert!(w.chest(chest).unwrap().slots.iter().any(Option::is_some), "the dungeon's loot");
    // The player empties it, and the chunk unloads with it in its record.
    w.chest_mut(chest).unwrap().slots.fill(None);
    let (sequences, identities) = (w.loot_sequences.serialize(), w.next_chest_identity);
    w.unload_test_column(IVec2::new(pos.x, pos.z));
    assert!(w.chest(chest).is_none());
    let record = w.regions().unwrap().read(pos);
    assert!(record.as_ref().is_some_and(|r| r.blocks.is_none()), "the blocks regenerate");
    w.insert_generated(pos, generated(), record, InstallLight::Now);
    assert!(w.chest(chest).unwrap().slots.iter().all(Option::is_none), "still empty");
    assert_eq!(w.loot_sequences.serialize(), sequences, "nothing rolled again");
    assert_eq!(w.next_chest_identity, identities + 1, "one identity, the restored chest's");
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_generated_pot_drained_by_a_hopper_cart_stays_empty_after_reload() {
    use crate::entity::{Entities, minecart::CartKind};
    use crate::world::{trial_chambers::SherdPot, utilities::DECORATED_POT};
    let dir = temp("drained-pot");
    let pot = IVec3::new(8, GROUND + 2, 5);
    let pos = chunk_of(pot);
    let generated = || generated_container(pot, DECORATED_POT, Feature::SherdPot(SherdPot::Intersection));
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.insert_generated(pos, generated(), None, InstallLight::Now);
    let loot = SherdPot::Intersection.holds().unwrap();
    assert_eq!(w.decorated_pot_item(pot), Some(loot));
    let mut e = Entities::new(3);
    let id = e.spawn_cart(CartKind::Hopper, pot.as_dvec3() + glam::DVec3::new(0.5, -0.9375, 0.5));
    for _ in 0..loot.count {
        w.tick_automation_entities(&mut e);
    }
    assert_eq!(w.decorated_pot_item(pot), None);
    assert_eq!(e.cart(id).unwrap().slots[0], Some(loot));
    w.unload_test_column(IVec2::ZERO);
    w.flush_regions().unwrap();
    drop(w);

    let mut w = world(&dir, Some(FxHashSet::default()));
    let record = w.regions().unwrap().read(pos).unwrap();
    assert!(record.blocks.is_none(), "the unedited blocks regenerate");
    w.insert_generated(pos, generated(), Some(record), InstallLight::Now);
    assert_eq!(w.pot_decorations(pot), Some(SherdPot::Intersection.decorations()));
    assert_eq!(w.decorated_pot_item(pot), None, "the loot must not regenerate");
    let mut carts = Entities::new(4);
    carts.load_minecarts(&e.minecarts_to_string());
    w.tick_automation_entities(&mut carts);
    assert_eq!(carts.cart(id).unwrap().slots, e.cart(id).unwrap().slots);
    let gem = Stack::new(Item::DIAMOND, 1);
    assert!(w.decorated_pot_insert(pot, gem));
    w.set_block(pot, Block::AIR);
    assert_eq!(w.drops, [(pot, gem)]);
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A column job given out before a chunk was loaded at once, edited and
/// unloaded brings older blocks than the edit left in the chunk's record,
/// or in memory without region storage.
#[test]
fn a_late_column_does_not_replace_an_unloaded_edit() {
    let dir = temp("late");
    let unsaved = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    for mut w in [world(&dir, Some(FxHashSet::default())), unsaved] {
        let pos = IVec3::new(1, 2, 0);
        let cell = pos * 32 + IVec3::splat(5);
        w.gen_in_flight.insert(pos);
        assert!(w.load_chunk_now(pos));
        assert!(w.set_block(cell, Block::GLASS));
        w.unload_test_column(IVec2::new(pos.x, pos.z));
        assert_eq!(w.get_block(cell), None);
        let generator = Arc::clone(&w.generator);
        let blocks = Some(Box::new(crate::world::GeneratedChunk::new(&generator, pos, generator.generate(pos))));
        w.install_column(vec![crate::workers::LoadedChunk { pos, blocks, record: Ok(None) }], None);
        assert_eq!(w.get_block(cell), Some(Block::GLASS), "with region storage: {}", w.writes_records());
        assert!(w.gen_in_flight.is_empty() && w.overtaken.is_empty());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// R18: a column's inhabited time leaves with its chunk into the record
/// and comes back when it loads; a fresh world (an old save) reads 0.
#[test]
fn inhabited_time_goes_to_the_record_and_comes_back() {
    let dir = temp("inhabited");
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.load_test_column(IVec2::new(0, 0), GROUND);
    w.load_test_column(IVec2::new(1, 0), GROUND);
    let (near, far) = (IVec3::new(8, GROUND, 8), IVec3::new(40, GROUND, 8));
    w.set_inhabited_time(near, 1200);
    w.set_inhabited_time(far, 3_600_000);
    w.unload_test_column(IVec2::new(1, 0));
    assert_eq!(w.inhabited_time(far), 0, "unloaded: `getCurrentDifficultyAt` reads 0");
    assert_eq!(w.inhabited_to_string(), "0,0,1200", "the level file holds only the loaded column's");
    w.flush_regions().unwrap();
    w.load_test_column(IVec2::new(1, 0), GROUND);
    assert_eq!(w.inhabited_time(far), 3_600_000);
    assert_eq!(w.inhabited_time(near), 1200);
    drop(w);
    let mut fresh = world(&temp("inhabited-old"), Some(FxHashSet::default()));
    fresh.load_test_column(IVec2::new(0, 0), GROUND);
    assert_eq!(fresh.inhabited_time(near), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

/// v1.6 Track 6 (DEF-03): a command block placed where a removed one's
/// settings were left behind starts fresh (`CommandBlock.newBlockEntity`),
/// and after a crash between saves, a block placed since the level file
/// keeps its own settings from its chunk's record, not the removed one's
/// from the level file.
#[test]
fn a_crash_between_saves_gives_no_new_command_block_a_removed_ones_settings() {
    use crate::world::command_block::{CHAIN, IMPULSE};
    let command = |w: &World, p: IVec3| w.command_block(p).map(|e| e.base.command.clone());
    let dir = temp("command-blocks");
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.load_test_column(IVec2::new(0, 0), GROUND);
    w.load_test_column(IVec2::new(1, 0), GROUND);
    let p = IVec3::new(40, GROUND + 1, 5);
    assert!(w.set_block(p, IMPULSE));
    w.command_block_mut(p).unwrap().base.set_command("say old");
    let q = p + IVec3::Z;
    assert!(w.set_block(q, IMPULSE));
    w.command_block_mut(q).unwrap().base.set_command("say replaced");
    // The level file is saved with the old block.
    w.save_records(Vec::new());
    let (level, generation) = (w.command_blocks_to_string(), w.save_generation());
    let owned = World::parse_region_chunks(&w.region_chunks_to_string());
    assert!(owned.contains(&chunk_of(p)));
    // The block is replaced, its chunk unloads (its record is written),
    // and the game stops before the next level file save.
    assert!(w.set_block(p, Block::AIR));
    assert!(w.set_block(p, IMPULSE));
    assert_eq!(command(&w, p).as_deref(), Some(""), "a placed block starts fresh");
    w.command_block_mut(p).unwrap().base.set_command("say new");
    // A direct change of kind is also a later placement, with no air in between.
    assert!(w.set_block(q, CHAIN));
    w.unload_test_column(IVec2::new(1, 0));
    w.flush_regions().unwrap();
    drop(w);

    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    w.attach_regions(store, Some(owned), generation, true);
    w.load_command_blocks(&level);
    w.load_test_column(IVec2::new(0, 0), GROUND);
    w.load_test_column(IVec2::new(1, 0), GROUND);
    assert_eq!(w.get_block(p), Some(IMPULSE), "the blocks come from the record");
    assert_eq!(command(&w, p).as_deref(), Some("say new"), "the record's later placement wins");
    assert_eq!(w.get_block(q), Some(CHAIN));
    assert_eq!(command(&w, q).as_deref(), Some(""));
    assert!(w.command_block(q).unwrap().auto);
    // Saved again, the level file keeps it.
    w.save_records(Vec::new());
    let text = w.command_blocks_to_string();
    let mut again = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    again.load_test_column(IVec2::new(1, 0), GROUND);
    again.set_block(p, IMPULSE);
    again.load_command_blocks(&text);
    assert_eq!(command(&again, p).as_deref(), Some("say new"));
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();

    // Settings left at an empty position (a level file older than the
    // chunk's blocks) don't go to a block placed there.
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    w.load_test_column(IVec2::new(1, 0), GROUND);
    w.load_command_blocks(&level);
    assert_eq!(command(&w, p), None, "no block stands there");
    assert!(w.set_block(p, IMPULSE));
    assert_eq!(command(&w, p).as_deref(), Some(""));
}

#[test]
fn jigsaw_records_restore_the_latest_placement_and_forget_removed_data() {
    use crate::world::jigsaw_block::{Entity, Joint};
    let dir = temp("jigsaw");
    let p = IVec3::new(40, GROUND + 2, 5);
    let mut w = world(&dir, Some(FxHashSet::default()));
    w.load_test_column(IVec2::X, GROUND);
    assert!(w.set_block(p, Block::JIGSAW));
    let old = Entity { name: "demo:old".into(), ..Entity::default() };
    assert!(w.set_jigsaw(p, old.clone()));
    let edited = p + IVec3::X;
    assert!(w.set_block(edited, Block::JIGSAW));
    assert!(w.set_jigsaw(edited, old.clone()));
    w.save_records(Vec::new());
    let (level, generation) = (w.jigsaws_to_string(), w.save_generation());
    let owned = World::parse_region_chunks(&w.region_chunks_to_string());
    w.set_block(p, Block::AIR);
    assert!(w.jigsaw_block(p).is_none());
    assert!(!w.set_jigsaw(p, old));
    w.set_block(p, Block::JIGSAW);
    assert_eq!(w.jigsaw_block(p), Some(&Entity::default()));
    let current = Entity {
        name: "demo:door".into(),
        pool: "demo:rooms".into(),
        target: "demo:entrance".into(),
        final_state: "minecraft:oak_log[axis=x]".into(),
        joint: Joint::Aligned,
        selection_priority: -1,
        placement_priority: 17,
    };
    assert!(w.set_jigsaw(p, current.clone()));
    assert!(w.set_jigsaw(edited, current.clone()));
    w.unload_test_column(IVec2::X);
    assert!(!w.has_jigsaws());
    w.flush_regions().unwrap();
    drop(w);

    // A crash before the level save must not resurrect the previous settings.
    let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
    let (store, _) = RegionStore::open(&dir, true).unwrap();
    w.attach_regions(store, Some(owned), generation, true);
    w.load_jigsaws(&level);
    w.load_test_column(IVec2::X, GROUND);
    assert_eq!(w.jigsaw_block(p), Some(&current));
    assert_eq!(w.jigsaw_block(edited), Some(&current));
    w.unload_test_column(IVec2::X);
    w.flush_regions().unwrap();
    w.load_test_column(IVec2::X, GROUND);
    assert_eq!(w.jigsaw_block(p), Some(&current));
    drop(w);
    std::fs::remove_dir_all(dir).unwrap();
}
