//! Expectations independent of the serialized data, shared by the headless
//! storage tests and the application's full startup/save tests.

use std::path::Path;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::entity::{Entities, MobKind};
use voxelcraft::inventory::{Stack, components::Payload};
use voxelcraft::item::Item;
use voxelcraft::world::{World, block::Block, ice_blocks, terrain::Generation};

#[derive(Clone, Copy)]
pub struct Release {
    pub tag: &'static str,
    pub generation: Generation,
    pub scores: bool,
    pub nether: bool,
    pub server: bool,
}

pub const RELEASES: &[Release] = &[
    Release { tag: "1.0", generation: Generation::V7, scores: false, nether: false, server: false },
    Release { tag: "1.8", generation: Generation::V10, scores: true, nether: false, server: false },
    Release { tag: "1.10", generation: Generation::V12, scores: true, nether: true, server: false },
    Release { tag: "1.11", generation: Generation::V12, scores: true, nether: true, server: true },
    Release { tag: "1.12", generation: Generation::V12, scores: true, nether: true, server: true },
];

/// Only open writable stores on a private copy, including the server's
/// configuration and the background dimension.
pub fn copy_dir(from: &Path, to: &Path) {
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

pub const NEAR: IVec3 = IVec3::new(7, 70, 9);
pub const FAR: IVec3 = IVec3::new(40, 70, 9);
pub const ANCHOR: IVec3 = IVec3::new(4, 70, 5);

/// The release left the near chest loaded and evicted the far one. Load
/// both from disk over different terrain so missing edits cannot pass.
pub fn check_overworld(release: Release, world: &mut World, entities: &mut Entities, emeralds: u8) {
    assert_eq!(world.generator.generation, release.generation);
    world.load_test_column(IVec2::ZERO, 60);
    world.load_test_column(IVec2::X, 60);
    entities.sync_chunk_entities(world);
    assert!(world.take_region_notices().is_empty());
    for pos in [NEAR, FAR] {
        assert_eq!(world.get_block(pos).map(Block::base), Some(Block::CHEST));
        assert_eq!(world.chest(pos).unwrap().slots.iter().flatten().count(), 1);
    }
    assert_eq!(world.chest(NEAR).unwrap().slots[5], Some(Stack::new(Item::EMERALD, emeralds)));
    if release.tag == "1.12" {
        use voxelcraft::text::{GOLD, Text};
        assert_eq!(world.custom_name(NEAR), Some("Supplies"));
        assert_eq!(world.kept(NEAR).name.text(), Some(Text::plain("Supplies").in_color(GOLD)));
    }
    let book = world.chest(FAR).unwrap().slots[22].unwrap();
    assert_eq!((book.item, book.count), (Item::WRITABLE_BOOK, 1));
    assert_eq!(book.payload(), Some(&Payload::WritableBook(vec!["Route | 7,9".into(), "North\n雪".into()])));
    if release.nether {
        assert_eq!(world.get_block(NEAR + IVec3::X), Some(ice_blocks::brittle(2)));
    }
    assert_eq!(entities.mobs.len(), 1);
    assert_eq!(entities.mobs[0].kind, MobKind::Cow);
    assert_eq!(entities.mobs[0].pos, DVec3::new(41.5, 70.0, 8.5));
    assert_eq!(entities.items.len(), 1);
    assert_eq!(entities.items[0].stack, Stack::new(Item::GOLD_INGOT, 3));
}
