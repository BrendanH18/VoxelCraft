use super::*;
use crate::agent::item_argument;
use crate::item::Item;
use crate::world::block::Block;
use crate::world::terrain::Generator;
use std::sync::Arc;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

const P: IVec3 = IVec3::new(3, 10, 3);

fn loot(table: &str, seed: i64) -> ContainerLoot {
    ContainerLoot { loot_table: table.into(), seed }
}

fn items(w: &World, p: IVec3) -> Vec<Stack> {
    w.chest(p).map(|c| c.slots.iter().flatten().copied().collect()).unwrap_or_default()
}

#[test]
fn a_chest_rolls_its_table_once_when_first_reached() {
    let mut w = world();
    w.set_block(P, Block::CHEST);
    w.set_container_loot(P, Some(loot("minecraft:chests/simple_dungeon", 7)));
    assert!(items(&w, P).is_empty(), "nothing until something reaches the slots");
    assert_eq!(w.unpack_container_loot(P, None).as_deref(), Some("minecraft:chests/simple_dungeon"));
    let rolled = items(&w, P);
    assert!(!rolled.is_empty());
    assert_eq!(w.container_loot(P), None, "the table is cleared");
    assert_eq!(w.unpack_container_loot(P, None), None, "and rolls only once");
    // The same seed rolls the same stacks into the same slots.
    let mut again = world();
    again.set_block(P, Block::CHEST);
    again.set_container_loot(P, Some(loot("minecraft:chests/simple_dungeon", 7)));
    again.chest_mut(P);
    assert_eq!(again.chest(P).map(|c| c.slots), w.chest(P).map(|c| c.slots));
}

#[test]
fn a_waiting_table_survives_a_save_and_reload() {
    let mut w = world();
    w.set_block(P, Block::BARREL);
    w.set_container_loot(P, Some(loot("minecraft:chests/village/village_plains_house", 0)));
    let saved = w.kept_to_string();
    let mut loaded = world();
    loaded.set_block(P, Block::BARREL);
    loaded.load_kept(&saved);
    assert_eq!(loaded.container_loot(P), Some(loot("minecraft:chests/village/village_plains_house", 0)));
    // The seed-0 roll draws from the table's random sequence.
    loaded.unpack_container_loot(P, None);
    assert!(!items(&loaded, P).is_empty());
}

#[test]
fn breaking_a_chest_spills_what_its_table_rolls_and_a_shulker_box_keeps_it() {
    let mut w = world();
    w.set_block(P, Block::CHEST);
    w.set_container_loot(P, Some(loot("minecraft:chests/simple_dungeon", 3)));
    w.drops.clear();
    w.set_block(P, Block::AIR);
    assert!(!w.drops.is_empty(), "Containers.dropContents reads, and so rolls, every slot");

    let mut w = world();
    let boxed =
        item_argument::parse("shulker_box[container_loot={loot_table:\"minecraft:chests/simple_dungeon\",seed:5}]")
            .unwrap();
    let b = boxed.item.block().unwrap();
    w.set_block(P, b);
    w.restore_shulker_box_item(P, &boxed);
    w.apply_item_components(P, &boxed);
    assert_eq!(w.container_loot(P), Some(loot("minecraft:chests/simple_dungeon", 5)));
    w.drops.clear();
    w.set_block(P, Block::AIR);
    w.spill_block(P, b);
    let own: Vec<Stack> = w.drops.iter().map(|(_, s)| *s).filter(|s| s.item == boxed.item).collect();
    assert_eq!(own.len(), 1);
    assert_eq!(
        own[0].extra.and_then(|e| e.container_loot.clone()),
        Some(loot("minecraft:chests/simple_dungeon", 5)),
        "`copy_components` keeps the table unrolled on the box"
    );
}

#[test]
fn a_hopper_reaching_a_loot_chest_rolls_it() {
    let mut w = world();
    w.set_block(P, Block::CHEST);
    w.set_container_loot(P, Some(loot("minecraft:chests/simple_dungeon", 11)));
    assert_eq!(w.insert_container(P, Stack::new(Item::DIAMOND, 1), IVec3::Y), None);
    assert_eq!(w.container_loot(P), None);
    assert!(items(&w, P).len() > 1, "the roll and the diamond");
}

#[test]
fn only_randomizable_containers_take_a_table() {
    let mut w = world();
    w.set_block(P, Block::STONE);
    w.set_container_loot(P, Some(loot("minecraft:chests/simple_dungeon", 1)));
    assert_eq!(w.container_loot(P), None);
}
