use super::*;
use crate::agent::item_argument;
use crate::item::Item;
use crate::world::block::{Block, Facing, RailShape};
use crate::world::terrain::Generator;
use crate::world::{crafter, double_chest as dc, redstone_blocks as r};
use std::sync::Arc;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

const P: IVec3 = IVec3::new(3, 10, 3);

#[test]
fn command_replacement_discards_inventory_and_xp_while_normal_removal_spills_them() {
    use crate::world::furnace::RecipeUse;

    let mut w = world();
    w.set_block(P - IVec3::Y, Block::STONE);
    use crate::world::{jukebox, utilities, wood};
    for (id, block, item) in [
        ("furnace", Block::FURNACE, Item::IRON_INGOT),
        ("brewing_stand", Block::BREWING_STAND, Item::GLASS_BOTTLE),
        ("lectern", Block::LECTERN, Item::WRITABLE_BOOK),
        ("campfire", utilities::CAMPFIRE, Item::RAW_BEEF),
        ("decorated_pot", utilities::DECORATED_POT, Item::EMERALD),
        ("jukebox", jukebox::JUKEBOX, jukebox::disc_named("music_disc_13").unwrap()),
        ("oak_shelf", Block(wood::shelves::FIRST), Item::STICK),
        ("chiseled_bookshelf", wood::bookshelf::CHISELED_BOOKSHELF, Item::BOOK),
    ] {
        let stack = Stack::new(item, 1);
        for suppress in [true, false] {
            assert!(w.set_block(P, block), "{id}");
            match id {
                "lectern" => assert!(w.place_lectern_book(P, stack)),
                "campfire" => assert!(w.campfire_place_food(P, stack.item)),
                "decorated_pot" => w.generate_pot_loot(P, stack),
                "jukebox" => assert!(w.insert_disc(P, stack)),
                _ => {
                    w.set_container_stack(P, 0, Some(stack));
                    assert_eq!(w.container_stack(P, 0), Some(stack), "{id}");
                }
            }
            if id == "furnace" {
                w.furnace_mut(P).unwrap().recipes_used.push(RecipeUse::builtin(Item::IRON_INGOT, 1.0, 3));
            }
            w.drops.clear();
            w.xp_drops.clear();
            if suppress {
                assert!(w.set_block_by_command(P, Block::AIR));
                assert!(w.drops.is_empty(), "{id}: {:?}", w.drops);
                assert!(w.xp_drops.is_empty(), "{id}");
            } else {
                assert!(w.set_block(P, Block::AIR));
                let at = if id == "lectern" { P + IVec3::Y } else { P };
                assert_eq!(w.drops, [(at, stack)], "{id}");
                if id == "furnace" {
                    assert_eq!(w.xp_drops, [(P, 3)]);
                }
            }
        }
    }
}

#[test]
fn state_updates_keep_the_inventory_but_different_block_types_start_empty() {
    use crate::world::{bees, utilities, wood};

    let mut w = world();
    let ore = Stack::new(Item::IRON_INGOT, 2);
    let furnace = item_argument::parse(r#"furnace[custom_name="Kitchen"]"#).unwrap();
    w.set_block(P, Block::FURNACE);
    w.apply_item_components(P, &furnace);
    w.furnace_mut(P).unwrap().input = Some(ore);
    w.set_block_by_command(P, Block::LIT_FURNACE);
    assert_eq!(w.furnace(P).unwrap().input, Some(ore));
    assert_eq!(w.custom_name(P), Some("Kitchen"));
    w.set_block_by_command(P, Block::SMOKER);
    assert!(w.furnace(P).unwrap().input.is_none());
    assert!(w.custom_name(P).is_none());

    w.set_block_by_command(P, Block(wood::shelves::FIRST));
    w.set_container_stack(P, 0, Some(ore));
    assert!(w.fill_waterlogged(P));
    assert_eq!(w.container_stack(P, 0), Some(ore));
    w.place_by_command(P, Block(wood::shelves::FIRST + wood::shelves::STRIDE), false);
    assert_eq!(w.container_stack(P, 0), None);

    w.place_by_command(P, utilities::CAMPFIRE, true);
    assert!(w.campfire_place_food(P, Item::RAW_BEEF));
    assert!(w.douse_campfire(P));
    assert!(w.campfire_slots(P).is_some());
    w.place_by_command(P, utilities::SOUL_CAMPFIRE, true);
    assert!(w.campfire_slots(P).is_none());

    w.place_by_command(P, bees::NEST, true);
    w.populate_bee_nest(P);
    assert!(w.beehive(P).unwrap().bees.iter().any(Option::is_some));
    w.place_by_command(P, bees::HIVE, true);
    assert!(w.beehive(P).unwrap().bees.iter().all(Option::is_none));
    assert!(w.drops.is_empty());
    assert!(w.xp_drops.is_empty());
}

#[test]
fn template_placement_preserves_normal_removal_effects_only_without_data_or_strict_mode() {
    let mut w = world();
    let book = Stack::new(Item::WRITABLE_BOOK, 1);
    for (strict, data) in [(false, false), (false, true), (true, false), (true, true)] {
        w.set_block(P, Block(crate::world::workstations::LECTERN_BASE));
        assert!(w.place_lectern_book(P, book));
        w.drops.clear();
        assert!(w.place_template_block(P, Block::STONE, strict, data));
        assert_eq!(w.drops.contains(&(P + IVec3::Y, book)), !strict && !data);
        assert!(w.lectern_at(P).is_none());
    }
}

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

const CARTOGRAPHER: &str = "minecraft:chests/village/village_cartographer";
fn paper() -> Stack {
    Stack::new(Item::PAPER, 2)
}

fn double(w: &mut World, left: IVec3) -> IVec3 {
    let half = |ty| dc::block(dc::ChestState { kind: dc::Kind::Plain, facing: Facing::North, ty, wet: false });
    let right = left + IVec3::X;
    w.set_block(left, half(dc::ChestType::Left));
    w.set_block(right, half(dc::ChestType::Right));
    assert_eq!(w.chest_halves(left), (right, Some(left)));
    right
}

#[test]
fn filling_only_uses_empty_slots_and_the_chosen_random_source() {
    for seed in [42, 0] {
        let mut w = world();
        w.set_block(P, Block::BARREL);
        let existing = Stack::new(Item::DIAMOND, 7);
        w.set_chest_slot(P, 9, Some(existing));
        w.set_container_loot(P, Some(loot(CARTOGRAPHER, seed)));
        let random = w.rng;
        assert_eq!(w.read_chest_slot(P, 9), Some(existing));
        assert_eq!(w.rng, random, "neither a seed nor a named sequence draws from the level RNG");
        assert_eq!(w.loot_sequences.sequences.len(), usize::from(seed == 0));
        let sequence = w.loot_sequences.serialize();
        let filled = items(&w, P);
        assert!(filled.len() > 1);
        assert_eq!(filled.iter().filter(|s| s.item == Item::DIAMOND).count(), 1);
        assert!(w.container_signal(P).is_some_and(|n| n > 0));
        assert_eq!(w.loot_sequences.serialize(), sequence);
        assert_eq!(items(&w, P), filled);
    }
}

#[test]
fn passive_inspection_invalid_slots_and_idle_ticks_leave_the_table_alone() {
    let mut w = world();
    for block in [Block::CHEST, Block::BARREL, r::dispenser(0, true), r::dispenser(0, false)] {
        w.set_block(P, block);
        w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
        let n = w.container_slots(P);
        assert!(w.container_kind(P).is_some());
        assert_eq!(w.chest_slot(P, 9), None);
        assert_eq!(w.read_chest_slot(P, n), None);
        assert_eq!(w.container_stack(P, n), None);
        assert!(!w.set_chest_slot(P, n, Some(paper())));
        let _ = (w.chests_to_string(), w.kept_to_string(), w.contents(P));
        for _ in 0..8 {
            w.tick_redstone();
            w.tick_jukeboxes();
        }
        assert_eq!(w.container_loot(P), Some(loot(CARTOGRAPHER, 42)));
        assert!(items(&w, P).is_empty());
        w.set_block_by_command(P, Block::AIR);
        assert!(w.drops.is_empty());
    }
}

#[test]
fn double_chest_access_reaches_one_half_at_a_time_and_never_writes_back_a_stale_copy() {
    let mut w = world();
    let right = double(&mut w, P);
    for p in [P, right] {
        w.set_container_loot(p, Some(loot(CARTOGRAPHER, 42)));
    }
    assert_eq!(w.read_chest_slot(P, 9), Some(paper()));
    assert!(!w.has_container_loot(right));
    assert!(w.has_container_loot(P));
    assert!(!w.chest_is_empty(P));
    assert!(w.has_container_loot(P), "nonempty right half short-circuits isEmpty");
    let taken = w.with_chest_slots(right, |slots| slots[SLOTS + 9].take());
    assert_eq!(taken, Some(Some(paper())));
    assert!(!w.has_container_loot(P));
    assert_eq!(w.read_chest_slot(P, SLOTS + 9), None);
    assert_eq!(w.container_stack(right, SLOTS + 17), Some(paper()));
    assert_eq!(items(&w, P), [paper()]);
    assert_eq!(items(&w, right), [paper(), paper()]);
}

#[test]
fn blocked_chests_wait_then_a_comparator_reads_both_halves_in_menu_order() {
    let mut w = world();
    let right = double(&mut w, P);
    w.set_block(right + IVec3::Y, Block::STONE);
    for p in [P, right] {
        w.set_container_loot(p, Some(loot(CARTOGRAPHER, 0)));
    }
    assert_eq!(w.container_signal(P), Some(0));
    assert!(w.has_container_loot(P) && w.has_container_loot(right));
    w.set_block(right + IVec3::Y, Block::AIR);
    assert!(w.container_signal(P).is_some_and(|s| s > 0));
    let mut control = world();
    for p in [right, P] {
        control.set_block(p, Block::BARREL);
        control.set_container_loot(p, Some(loot(CARTOGRAPHER, 0)));
        assert_eq!(w.chest(p), control.read_chest(p));
        assert!(!w.has_container_loot(p));
    }
    assert_eq!(w.container_signal(P), w.container_signal(right));
    assert_eq!(w.loot_sequences.serialize(), control.loot_sequences.serialize());
}

#[test]
fn a_live_comparator_reads_through_a_conductor_and_tracks_removal() {
    let mut w = world();
    let comparator = P - 2 * IVec3::Z;
    w.set_block(comparator - IVec3::Y, Block::STONE);
    w.set_block(comparator, r::comparator(Facing::North, false, false));
    w.set_block(P - IVec3::Z, Block::STONE);
    w.set_block(P, Block::CHEST);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    for _ in 0..4 {
        w.tick_redstone();
    }
    assert!(!w.has_container_loot(P));
    assert_eq!(w.redstone_power(comparator - IVec3::Z), 1);
    assert_eq!(w.chest_slot(P, 9), Some(paper()));
    assert_eq!(w.chest_slot(P, 17), Some(paper()));
    w.with_chest_slots(P, |slots| slots.fill(None));
    for _ in 0..4 {
        w.tick_redstone();
    }
    assert_eq!(w.redstone_power(comparator - IVec3::Z), 0);
    assert!(items(&w, P).is_empty());
}

#[test]
fn a_crafter_reads_its_backing_list_until_the_menu_or_set_item() {
    let mut w = world();
    w.set_block(P, crafter::CRAFTER);
    w.set_crafter_disabled_mask(P, 0x1ff);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    assert_eq!(w.container_signal(P), Some(9));
    assert_eq!(w.container_stack(P, 0), None);
    assert_eq!(w.crafter_result(P), None);
    assert!(w.has_container_loot(P));
    w.set_chest_slot(P, 4, Some(Stack::new(Item::DIAMOND, 1)));
    assert!(!w.has_container_loot(P));
    assert!(items(&w, P).iter().any(|s| s.item == Item::PAPER));
    for i in 0..crafter::SLOTS {
        assert_eq!(w.crafter_slot_disabled(P, i), w.chest_slot(P, i).is_none());
    }
    let disabled = (0..crafter::SLOTS).find(|&i| w.crafter_slot_disabled(P, i)).unwrap();
    w.set_chest_slot(P, disabled, None);
    assert!(!w.crafter_slot_disabled(P, disabled));
    w.set_block_by_command(P, Block::AIR);
    w.set_block(P, crafter::CRAFTER);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    w.set_block(P, Block::AIR);
    assert!(w.drops.is_empty(), "dropping the crafter uses its raw getItem");
}

#[test]
fn automation_rolls_only_the_containers_it_reaches() {
    let mut w = world();
    let below = P - IVec3::Y;
    w.set_block(P, r::hopper(4, false));
    w.set_block(below, Block::BARREL);
    w.set_container_loot(below, Some(loot(CARTOGRAPHER, 42)));
    w.tick_redstone();
    assert!(w.has_container_loot(below), "no item to push");
    w.set_block(P - IVec3::X, r::REDSTONE_BLOCK);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    w.tick_redstone();
    assert!(w.has_container_loot(P) && w.has_container_loot(below), "locked hopper");
    w.set_block(P - IVec3::X, Block::AIR);
    w.tick_redstone();
    assert!(!w.has_container_loot(P) && !w.has_container_loot(below));
    assert_eq!(items(&w, below).iter().map(|s| s.count).sum::<u8>(), 5);
    assert_eq!(items(&w, P).iter().map(|s| s.count).sum::<u8>(), 3);
    let left = P + IVec3::Y;
    let right = double(&mut w, left);
    w.set_container_loot(left, Some(loot(CARTOGRAPHER, 42)));
    w.set_container_loot(right, Some(loot(CARTOGRAPHER, 42)));
    for _ in 0..7 {
        w.tick_redstone();
    }
    assert!(w.has_container_loot(left) && w.has_container_loot(right), "cooldown");
    w.tick_redstone();
    assert!(!w.has_container_loot(right));
    assert!(w.has_container_loot(left), "one item from the first half was enough");
    assert_eq!(items(&w, right).iter().map(|s| s.count).sum::<u8>(), 3);
}

#[test]
fn hopper_minecart_reads_a_waiting_barrel_without_a_player() {
    let mut w = world();
    let above = P + IVec3::Y;
    w.set_block(P - IVec3::Y, Block::STONE);
    w.set_block(P, Block::rail(RailShape::EastWest));
    w.set_block(above, Block::BARREL);
    w.set_container_loot(above, Some(loot(CARTOGRAPHER, 42)));
    let mut entities = crate::entity::Entities::new(3);
    let cart = entities.place_cart(&w, crate::entity::minecart::CartKind::Hopper, P).unwrap();
    entities.cart_mut(cart).unwrap().disabled = true;
    w.tick_automation_entities(&mut entities);
    assert!(w.has_container_loot(above));
    entities.cart_mut(cart).unwrap().disabled = false;
    w.tick_automation_entities(&mut entities);
    assert_eq!(entities.cart(cart).unwrap().slots[0], Some(Stack::new(Item::PAPER, 1)));
    assert_eq!(w.chest_slot(above, 9), Some(Stack::new(Item::PAPER, 1)));
    assert_eq!(w.chest_slot(above, 17), Some(paper()));
    assert!(!w.has_container_loot(above));
}

#[test]
fn removed_box_metadata_cannot_roll_in_a_replacement_or_consume_a_sequence() {
    let mut w = world();
    let boxed = item_argument::parse("shulker_box").unwrap();
    let b = boxed.item.block().unwrap();
    w.set_block(P, b);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 0)));
    w.set_block(P, Block::AIR);
    w.set_block(P, Block::BARREL);
    assert!(w.block_entity_item(P, Block::BARREL).unwrap().extra.is_none());
    assert_eq!(w.read_chest_slot(P, 0), None);
    w.chest_mut(P);
    assert!(items(&w, P).is_empty());
    assert!(w.loot_sequences.sequences.is_empty());
    w.spill_block(P, b);
    assert_eq!(w.drops.len(), 1);
    assert_eq!(w.drops[0].1.extra.and_then(|e| e.container_loot.clone()), Some(loot(CARTOGRAPHER, 0)));
}

#[test]
fn same_tick_box_replacement_does_not_copy_an_unclaimed_table() {
    let b = item_argument::parse("shulker_box").unwrap().item.block().unwrap();
    for discard in [false, true] {
        let mut w = world();
        w.set_block(P, b);
        w.set_container_loot(P, Some(loot(CARTOGRAPHER, 0)));
        if discard {
            w.set_block_by_command(P, Block::AIR);
        } else {
            w.set_block(P, Block::AIR);
        }
        w.set_block(P, b);
        assert!(w.block_entity_item(P, b).unwrap().extra.is_none());
        w.set_block(P, Block::AIR);
        w.spill_block(P, b);
        assert_eq!(w.drops.len(), 1);
        assert!(w.drops[0].1.extra.is_none());
        assert!(w.loot_sequences.sequences.is_empty());
    }
}

#[test]
fn two_explosions_cannot_copy_generated_slots_onto_the_next_waiting_box() {
    use crate::content::shulker_box::contents;

    let mut w = world();
    let b = item_argument::parse("shulker_box").unwrap().item.block().unwrap();
    w.set_block(P, b);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    let rolled = w.read_chest(P).unwrap().slots;
    assert_eq!(rolled[9], Some(paper()));
    w.detonate(&[P], 4.0, true, true, false);
    assert_eq!(w.drops.len(), 1);
    assert_eq!(contents(&w.drops[0].1), rolled);

    // Detonation dropped the first box before removal, then stashed its
    // slots. A second box arrives before the end-of-tick cleanup.
    w.set_block(P, b);
    let waiting = loot(CARTOGRAPHER, 0);
    w.set_container_loot(P, Some(waiting.clone()));
    let donor = w.block_entity_item(P, b).unwrap();
    assert!(contents(&donor).iter().all(Option::is_none));
    w.detonate(&[P], 4.0, true, true, false);
    assert_eq!(w.drops.len(), 2);
    assert_eq!(w.drops[1].1, donor);
    assert_eq!(donor.extra.and_then(|e| e.container_loot.clone()), Some(waiting));
    assert!(w.loot_sequences.sequences.is_empty());
}

#[test]
fn remote_replica_does_not_fill_and_an_unknown_table_is_consumed_only_on_the_server() {
    let mut w = world();
    w.set_block(P, Block::BARREL);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 0)));
    w.remote = true;
    assert_eq!(w.read_chest_slot(P, 9), None);
    assert_eq!(w.container_signal(P), Some(0));
    assert_eq!(w.unpack_container_loot(P, None), None);
    assert!(w.has_container_loot(P));
    assert!(w.loot_sequences.sequences.is_empty());
    w.remote = false;
    w.set_container_loot(P, Some(loot("test:missing_container_table", 0)));
    assert_eq!(w.read_chest_slot(P, 0), None);
    assert!(!w.has_container_loot(P));
    assert!(w.loot_sequences.sequences.is_empty());
    assert_eq!(w.unpack_container_loot(P, None), None);
}

#[test]
fn a_replacement_hopper_does_not_finish_the_previous_hoppers_pull() {
    let mut w = world();
    let mut entities = crate::entity::Entities::new(42);
    let above = P + IVec3::Y;
    w.set_block(P, r::hopper(4, false));
    w.tick_redstone(); // The empty space above leaves a pull for the entity pass.
    w.set_block(P, Block::AIR);
    w.set_block(P, r::hopper(4, false));
    w.set_block(above, Block::BARREL);
    for p in [P, above] {
        w.set_container_loot(p, Some(loot(CARTOGRAPHER, 42)));
    }
    w.tick_automation_entities(&mut entities);
    assert!(w.has_container_loot(P) && w.has_container_loot(above));
    w.tick_redstone();
    assert!(!w.has_container_loot(P) && !w.has_container_loot(above));
    assert_eq!(items(&w, above).iter().map(|s| s.count).sum::<u8>(), 3);
}

#[test]
fn a_roll_matching_the_removed_droppers_stack_is_not_a_pending_delivery() {
    let mut w = world();
    let mut entities = crate::entity::Entities::new(42);
    let dropper = r::dispenser(0, true);
    w.set_block(P, dropper);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    let slots = w.read_chest(P).unwrap().slots;
    let slot = slots.iter().position(Option::is_some).unwrap();
    w.automation_dropper_cart(P, 0, slot, slots[slot].unwrap());
    assert!(w.has_deferred_dispenses());
    w.set_block_by_command(P, Block::AIR);
    w.set_block(P, dropper);
    w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
    w.container_signal(P);
    w.tick_dispensed_entities_with(&mut entities, &mut []);
    assert_eq!(w.chest(P).unwrap().slots, slots);
    assert!(entities.items.is_empty());
}

#[test]
fn old_dispense_tickets_dont_reach_new_inventory_or_send_ghost_items() {
    let mut w = world();
    let mut entities = crate::entity::Entities::new(42);
    for dropper in [false, true] {
        w.set_block(P, r::dispenser(0, dropper));
        w.set_container_loot(P, Some(loot(CARTOGRAPHER, 0)));
        if dropper {
            w.automation_dropper_cart(P, 0, 0, paper());
        } else {
            w.automation.deferred.push((P, 0, 0, paper()));
        }
        assert!(w.has_deferred_dispenses());
        w.tick_dispensed_entities_with(&mut entities, &mut []);
        assert!(!w.has_deferred_dispenses());
        assert!(w.has_container_loot(P));
        assert!(items(&w, P).is_empty() && entities.items.is_empty());
        assert!(w.loot_sequences.sequences.is_empty());
        w.set_block_by_command(P, Block::AIR);
    }
}

#[test]
fn powered_dispenser_and_dropper_each_roll_and_emit_once() {
    for dropper in [false, true] {
        let mut w = world();
        let mut entities = crate::entity::Entities::new(42);
        w.set_block(P, r::dispenser(0, dropper));
        w.set_container_loot(P, Some(loot(CARTOGRAPHER, 42)));
        w.set_block(P + IVec3::Y, r::REDSTONE_BLOCK);
        assert!(w.has_container_loot(P));
        for _ in 0..8 {
            w.tick_redstone();
            w.tick_automation_entities(&mut entities);
        }
        assert!(!w.has_container_loot(P));
        assert_eq!(items(&w, P).iter().map(|s| s.count).sum::<u8>(), 3);
        assert_eq!(entities.items.len(), 1);
        assert_eq!(entities.items[0].stack, Stack::new(Item::PAPER, 1));
    }
}
