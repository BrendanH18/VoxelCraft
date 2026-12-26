//! Java 26.4.1 distinguishes BlockEntity.setChanged (comparators) from
//! JukeboxBlockEntity.onSongChanged (all neighbors). Watch both outputs.

mod common;

use std::fs;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, Server};
use voxelcraft::datapack::{DataPackConfig, PackManager};
use voxelcraft::entity::Entities;
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::nbt;
use voxelcraft::rules::GameRules;
use voxelcraft::world::World;
use voxelcraft::world::block::{Block, Facing};
use voxelcraft::world::jukebox::{self, JUKEBOX, JUKEBOX_WITH_RECORD, JukeboxEvent};
use voxelcraft::world::redstone_blocks::{self as r, Component};
use voxelcraft::world::redstone_order::Traced;
use voxelcraft::world::region::RegionStore;
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::wood::{ShelfUse, bookshelf};

const SRC: IVec3 = IVec3::new(4, 80, 4);
const DST: IVec3 = IVec3::new(8, 80, 8);

fn ticks(w: &mut World, count: usize) {
    for _ in 0..count {
        w.tick_redstone();
    }
}

fn scene(packs: Option<&mut PackManager>, check: impl FnOnce(&mut Server<'_>)) {
    let mut w = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
    w.load_test_column(IVec2::ZERO, 64);
    w.set_block(DST - IVec3::X, r::LAMP);
    w.set_block(DST + IVec3::X - IVec3::Y, Block::STONE);
    w.set_block(DST + IVec3::X, r::comparator(Facing::East, false, false));
    ticks(&mut w, 5);
    let mut entities = Entities::new(1);
    let rules = GameRules::default();
    let level = LevelRef { dimension: Dimension::Overworld, world: &mut w, entities: &mut entities };
    let mut s = Server::new(vec![], Dimension::Overworld, vec![level], &rules, 1);
    s.packs = packs;
    check(&mut s);
}

#[track_caller]
fn run(s: &mut Server<'_>, command: &str) {
    let result = s.run_as_server(PermissionLevel::Owners, DST, command);
    assert!(result.errors.is_empty(), "{command} returned {result:?}");
}

#[track_caller]
fn outputs(w: &mut World, lit: bool, analog: u8) {
    ticks(w, 5);
    assert_eq!(w.get_block(DST - IVec3::X).and_then(r::component), Some(Component::Lamp(lit)));
    assert_eq!(w.redstone_power(DST + IVec3::X * 2), analog);
}

#[track_caller]
fn quiet_load(w: &mut World, lit: bool, analog: u8) {
    // Drain deferred changes before the comparator's own scheduled tick.
    w.tick_redstone();
    let trace = w.take_redstone_trace();
    assert!(
        !trace.iter().any(|e| matches!(e, Traced::Neighbor(p, _) | Traced::Shape(p, _) if *p == DST - IVec3::X)),
        "the lamp received an update during restoration: {trace:?}"
    );
    w.trace_redstone(false);
    assert!(w.records_started.is_empty());
    assert!(w.take_item_pops().is_empty());
    assert!(w.drops.is_empty());
    outputs(w, lit, analog);
}

fn play(w: &mut World, p: IVec3) {
    w.set_block(p, JUKEBOX);
    assert!(w.insert_disc(p, Stack::new(jukebox::FLURRY, 1)));
    w.records_started.clear();
    ticks(w, 5);
}

#[test]
fn strict_clone_copies_playback_and_the_song_resumes_after_a_chunk_reload() {
    let root = common::world_dir("jukebox", "clone");
    scene(None, |s| {
        let w = &mut *s.levels[0].world;
        let (store, _) = RegionStore::open(root.join("regions"), true).unwrap();
        w.attach_regions(store, Some(Default::default()), 0, true);
        play(w, SRC);
        w.tick_jukeboxes();
        w.set_jukebox_playlist(SRC, Some(6));
        let expected = *w.jukebox(SRC).unwrap();
        w.trace_redstone(true);
        run(s, "clone 4 80 4 4 80 4 8 80 8 strict");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.jukebox(DST), Some(&expected));
        assert_eq!(w.jukebox_signal(DST), 15);
        quiet_load(w, false, 7);

        w.unload_test_column(IVec2::ZERO);
        w.flush_regions().unwrap();
        assert!(w.jukebox(DST).is_none());
        w.load_test_column(IVec2::ZERO, 64);
        assert_eq!(w.get_block(DST), Some(JUKEBOX_WITH_RECORD));
        assert_eq!(w.jukebox(DST), Some(&expected));
        w.tick_jukeboxes();
        assert_eq!(w.jukebox(DST).unwrap().playing, Some(2));
    });
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn strict_clone_of_an_empty_jukebox_clears_the_comparator_and_leaves_the_lamp_on() {
    scene(None, |s| {
        let w = &mut *s.levels[0].world;
        w.set_block(SRC, JUKEBOX);
        play(w, DST);
        outputs(w, true, 7);
        w.trace_redstone(true);
        run(s, "clone 4 80 4 4 80 4 8 80 8 strict");
        let w = &mut *s.levels[0].world;
        assert!(w.jukebox(DST).unwrap().record.is_none());
        assert_eq!(w.jukebox_signal(DST), 0);
        quiet_load(w, true, 0);
    });
}

#[test]
fn strict_clone_of_the_same_disc_does_not_inherit_playback_or_advance_the_old_playlist() {
    scene(None, |s| {
        let w = &mut *s.levels[0].world;
        let above = DST + IVec3::Y;
        w.set_block(above, Block::CHEST);
        let next = Some(Stack::new(jukebox::DISC_5, 1));
        assert!(w.set_chest_slot(above, 3, next));
        play(w, DST);
        w.set_block(SRC + IVec3::Y, Block::CHEST);
        run(
            s,
            "setblock 4 80 4 jukebox[has_record=true,playlist_mode=true]{RecordItem:{id:'minecraft:music_disc_flurry'}} strict",
        );
        let w = &mut *s.levels[0].world;
        assert_eq!(w.get_block(SRC), w.get_block(DST));
        assert!(w.jukebox_playing(DST));
        w.trace_redstone(true);
        run(s, "clone 4 80 4 4 80 4 8 80 8 strict");
        let w = &mut *s.levels[0].world;
        assert!(!w.jukebox_playing(DST));
        assert_eq!(w.jukebox_events, [(DST, JukeboxEvent::Stop)]);
        assert_eq!(w.chest_slot(above, 3), next);
        quiet_load(w, true, 7);
    });
}

#[test]
fn ordinary_setblock_notifies_neighbors_after_loading_the_song() {
    scene(None, |s| {
        run(
            s,
            "setblock 8 80 8 jukebox[has_record=true]{RecordItem:{id:'minecraft:music_disc_flurry'},ticks_since_song_started:55L}",
        );
        let w = &mut *s.levels[0].world;
        assert_eq!(w.jukebox(DST).unwrap().playing, Some(55));
        assert!(w.records_started.is_empty());
        outputs(w, true, 7);
    });
}

#[test]
fn ordinary_clone_notifies_neighbors_even_with_identical_block_states() {
    scene(None, |s| {
        play(s.levels[0].world, SRC);
        run(s, "setblock 8 80 8 jukebox[has_record=true]{RecordItem:{id:'minecraft:music_disc_cat'}} strict");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.get_block(SRC), w.get_block(DST));
        outputs(w, false, 2);
        run(s, "clone 4 80 4 4 80 4 8 80 8");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.jukebox(DST), w.jukebox(SRC));
        assert!(w.records_started.is_empty());
        outputs(w, true, 7);
    });
}

#[test]
fn strict_placement_without_nbt_uses_the_supplied_playlist_mode_for_ticking() {
    scene(None, |s| {
        let w = &mut *s.levels[0].world;
        let above = DST + IVec3::Y;
        w.set_block(above, Block::CHEST);
        let next = Some(Stack::new(jukebox::FLURRY, 1));
        assert!(w.set_chest_slot(above, 3, next));
        run(s, "setblock 8 80 8 jukebox strict");
        s.levels[0].world.tick_jukeboxes();
        assert_eq!(s.levels[0].world.chest_slot(above, 3), next);
        run(s, "setblock 8 80 8 jukebox[playlist_mode=true] strict");
        let w = &mut *s.levels[0].world;
        assert!(w.jukebox(DST).unwrap().listed);
        assert_eq!(w.chest_slot(above, 3), next);
        w.tick_jukeboxes();
        assert_eq!(w.chest_slot(above, 3), None);
        assert_eq!(w.jukebox(DST).unwrap().record, next);
        outputs(w, true, 7);
    });
}

#[test]
fn setblock_still_recognizes_identical_playlist_data_after_a_reload() {
    scene(None, |s| {
        let command = "setblock 8 80 8 jukebox[has_record=true,playlist_mode=true]{RecordItem:{id:'minecraft:music_disc_flurry'},ticks_since_song_started:55L} strict";
        run(s, command);
        let w = &mut *s.levels[0].world;
        w.load_jukeboxes(&w.jukeboxes_to_string());
        let result = s.run_as_server(PermissionLevel::Owners, DST, command);
        assert_eq!(result.errors, ["Could not set the block"]);
        assert_eq!(s.levels[0].world.jukebox(DST).unwrap().playing, Some(55));
    });
}

#[test]
fn strict_template_and_jigsaw_resume_silently_ordinary_placement_updates_neighbors() {
    let root = common::world_dir("jukebox", "restore");
    common::pack(
        &root,
        "music",
        &[(
            "data/test/worldgen/template_pool/music.json",
            r#"{"fallback":"minecraft:empty","elements":[{"weight":1,"element":{
              "element_type":"minecraft:single_pool_element","location":"test:music",
              "projection":"rigid","processors":"minecraft:empty"}}]}"#,
        )],
    );
    let dir = root.join("datapacks/music/data/test/structure");
    fs::create_dir_all(&dir).unwrap();
    let (template, _) = nbt::parse_compound_prefix(
        r#"{
        size:[1,2,1],palette:[
          {Name:"minecraft:jigsaw",Properties:{orientation:"down_north"}},
          {Name:"minecraft:jukebox",Properties:{has_record:"true"}}],
        blocks:[
          {pos:[0,0,0],state:0,nbt:{name:"test:start",final_state:"minecraft:stone"}},
          {pos:[0,1,0],state:1,nbt:{RecordItem:{id:"minecraft:music_disc_flurry"},
            ticks_since_song_started:127L,playlist_position:6}}]
        }"#,
    )
    .unwrap();
    fs::write(dir.join("music.nbt"), nbt::binary::write_compressed(&template)).unwrap();
    let (empty, _) = nbt::parse_compound_prefix(
        r#"{size:[1,1,1],palette:[{Name:"minecraft:jukebox"}],blocks:[{pos:[0,0,0],state:0,nbt:{}}]}"#,
    )
    .unwrap();
    fs::write(dir.join("empty.nbt"), nbt::binary::write_compressed(&empty)).unwrap();
    let mut packs = PackManager::open(Some(&root), &DataPackConfig::default());
    for command in
        ["place template test:music 8 79 8 none none 1.0 7 strict", "place jigsaw test:music test:start 1 8 80 8"]
    {
        scene(Some(&mut packs), |s| {
            s.levels[0].world.trace_redstone(true);
            run(s, command);
            let w = &mut *s.levels[0].world;
            assert_eq!(w.get_block(DST), Some(JUKEBOX_WITH_RECORD));
            let j = w.jukebox(DST).unwrap();
            assert_eq!((j.playing, j.playlist), (Some(127), Some(6)));
            quiet_load(w, false, 7);
            w.tick_jukeboxes();
            assert_eq!(w.jukebox(DST).unwrap().playing, Some(128));
        });
    }
    scene(Some(&mut packs), |s| {
        run(s, "place template test:music 8 79 8");
        outputs(s.levels[0].world, true, 7);
        s.levels[0].world.trace_redstone(true);
        run(s, "place template test:empty 8 80 8 none none 1.0 7 strict");
        let w = &mut *s.levels[0].world;
        assert!(w.jukebox(DST).unwrap().record.is_none());
        quiet_load(w, true, 0);
    });
    scene(Some(&mut packs), |s| {
        s.levels[0].world.set_block(DST + IVec3::Y, Block::CHEST);
        run(s, "place template test:empty 8 80 8 none none 1.0 7 strict");
        assert_eq!(s.levels[0].world.get_block(DST), Some(JUKEBOX));
        assert!(!s.levels[0].world.jukebox(DST).unwrap().listed);
        run(s, "place template test:empty 8 80 8");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.get_block(DST), Some(jukebox::state(false, true)));
        assert!(w.jukebox(DST).unwrap().listed);
    });
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn data_load_keeps_block_properties_and_only_stopping_a_live_song_notifies_neighbors() {
    scene(None, |s| {
        let w = &mut *s.levels[0].world;
        play(w, DST);
        outputs(w, true, 7);
        w.trace_redstone(true);
        run(s, "data merge block 8 80 8 {ticks_since_song_started:123L,playlist_position:5}");
        run(s, "data remove block 8 80 8 ticks_since_song_started");
        run(s, "data merge block 8 80 8 {ticks_since_song_started:99999L}");
        run(s, "data modify block 8 80 8 RecordItem.count set value 2");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.jukebox(DST).unwrap().playing, Some(123));
        assert_eq!(w.jukebox(DST).unwrap().record.unwrap().count, 2);
        assert!(w.jukebox_events.is_empty());
        quiet_load(w, true, 7);

        // isSameItemSameComponents ignores count, but changing the name
        // stops the old song before the merged ticks restore playback.
        run(s, r#"data merge block 8 80 8 {RecordItem:{components:{"minecraft:custom_name":"Winter"}}}"#);
        let w = &mut *s.levels[0].world;
        assert_eq!(w.jukebox(DST).unwrap().playing, Some(123));
        assert_eq!(w.jukebox_events, [(DST, JukeboxEvent::Stop)]);
        w.jukebox_events.clear();
        outputs(w, true, 7);

        run(s, "data remove block 8 80 8 RecordItem");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.jukebox_events, [(DST, JukeboxEvent::Stop)]);
        assert_eq!(w.get_block(DST), Some(JUKEBOX_WITH_RECORD));
        outputs(w, false, 0);
    });
}

#[test]
fn strict_block_nbt_does_not_reconcile_record_or_occupied_bits() {
    scene(None, |s| {
        s.levels[0].world.trace_redstone(true);
        run(s, "setblock 8 80 8 jukebox{RecordItem:{id:'minecraft:music_disc_flurry'}} strict");
        let w = &mut *s.levels[0].world;
        assert_eq!(w.get_block(DST), Some(JUKEBOX));
        quiet_load(w, false, 7);
        w.trace_redstone(true);
        run(
            s,
            "setblock 8 80 8 chiseled_bookshelf[facing=east,slot_0_occupied=true]{Items:[{Slot:2b,id:'minecraft:book'}],last_interacted_slot:4} strict",
        );
        let w = &mut *s.levels[0].world;
        assert_eq!(w.get_block(DST), Some(bookshelf::state(Facing::East, 1)));
        assert_eq!(w.wood_entities().bookshelf(DST).unwrap().books[2], Some(Stack::new(Item::BOOK, 1)));
        quiet_load(w, false, 5);
    });
}

// The flags mark slots 0 and 5, but the inventory holds books in 2 and 5.
const BOOKS: &str = "setblock 8 80 8 chiseled_bookshelf[facing=south,slot_0_occupied=true,slot_5_occupied=true]\
    {Items:[{Slot:2b,id:'minecraft:book'},{Slot:5b,id:'minecraft:enchanted_book'}],last_interacted_slot:3} strict";

#[test]
fn only_a_real_player_edit_rebuilds_all_six_bookshelf_flags() {
    scene(None, |s| {
        run(s, BOOKS);
        let w = &mut *s.levels[0].world;
        let hit = |x, y| DST.as_dvec3() + DVec3::new(x, y, 1.0);
        outputs(w, false, 4);
        w.trace_redstone(true);
        // The block chooses the interaction from the clicked flag. An
        // empty removal leaves both the flags and last slot untouched.
        assert_eq!(
            w.use_bookshelf(DST, IVec3::Z, hit(0.1, 0.75), None),
            Some((ShelfUse::BookOut { enchanted: false }, None))
        );
        assert_eq!(w.use_bookshelf(DST, IVec3::Z, hit(0.9, 0.75), None), Some((ShelfUse::Nothing, None)));
        assert_eq!(w.get_block(DST), Some(bookshelf::state(Facing::South, 0b100001)));
        quiet_load(w, false, 4);

        let book = Some(Stack::new(Item::BOOK, 3));
        assert_eq!(
            w.use_bookshelf(DST, IVec3::Z, hit(0.5, 0.25), book),
            Some((ShelfUse::BookIn { enchanted: false }, None))
        );
        assert_eq!(w.get_block(DST), Some(bookshelf::state(Facing::South, 0b110100)));
        assert_eq!(w.wood_entities().bookshelf(DST).unwrap().books[4], Some(Stack::new(Item::BOOK, 1)));
        outputs(w, false, 5);

        run(s, BOOKS);
        let w = &mut *s.levels[0].world;
        assert_eq!(
            w.use_bookshelf(DST, IVec3::Z, hit(0.9, 0.25), None),
            Some((ShelfUse::BookOut { enchanted: true }, Some(Stack::new(Item::ENCHANTED_BOOK, 1))))
        );
        assert_eq!(w.get_block(DST), Some(bookshelf::state(Facing::South, 0b000100)));
        outputs(w, false, 6);
    });
}

#[test]
fn a_hopper_inserting_or_pulling_a_book_rebuilds_all_six_flags() {
    for (offset, expected, signal) in [(IVec3::Y, 0b100101, 1), (IVec3::NEG_Y, 0b100000, 3)] {
        scene(None, |s| {
            run(s, BOOKS);
            let level = &mut s.levels[0];
            let w = &mut *level.world;
            let hopper = DST + offset;
            w.set_block(hopper, r::hopper(4, false));
            let book = Some(Stack::new(Item::BOOK, 1));
            if offset == IVec3::Y {
                assert!(w.set_chest_slot(hopper, 0, book));
            }
            for _ in 0..3 {
                w.tick_redstone();
                w.tick_automation_entities(level.entities);
            }
            assert_eq!(w.chest_slot(hopper, 0), if offset == IVec3::Y { None } else { book });
            assert_eq!(w.get_block(DST), Some(bookshelf::state(Facing::South, expected)));
            outputs(w, false, signal);
        });
    }
}
