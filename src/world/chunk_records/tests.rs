//! Chunk record tests (v1.0 Track 3b): what a chunk owns leaves memory with
//! it and comes back when it loads.
use super::*;
use crate::entity::MobKind;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Block;
use crate::world::terrain::Generator;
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
        w.install_column(vec![crate::workers::LoadedChunk { pos, blocks, record: None }], None);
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
