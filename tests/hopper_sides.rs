//! v0.17 Track C2: sided container access against
//! `fixtures/java/26.3/dispensing.json` (`WorldlyContainer.getSlotsForFace`,
//! `canPlaceItem`/`canPlaceItemThroughFace` and `canTakeItem`/
//! `canTakeItemThroughFace` of every 26.3 container block, read from the
//! jar's own block entities), and hoppers and droppers moving items
//! through those faces in a world, with Java's pickup box.
use glam::{DVec3, IVec3};
use serde_json::Value;
use std::sync::Arc;
use voxelcraft::{
    entity::{Entities, item::ItemEntity, minecart::CartKind},
    inventory::Stack,
    item::Item,
    java_registry,
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        container_sides::{self as sides, Kind},
        redstone_blocks as r,
        terrain::Generator,
        utilities::DECORATED_POT,
    },
};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/java/26.3/dispensing.json")).unwrap()
}

const FACES: [(&str, IVec3); 6] = [
    ("down", IVec3::NEG_Y),
    ("up", IVec3::Y),
    ("north", IVec3::NEG_Z),
    ("south", IVec3::Z),
    ("west", IVec3::NEG_X),
    ("east", IVec3::X),
];

/// The VoxelCraft container kind for each Java container class, and what
/// isn't modelled.
fn kind_of(class: &str, size: u64) -> Result<Kind, &'static str> {
    Ok(match class {
        "ChestBlockEntity"
        | "TrappedChestBlockEntity"
        | "BarrelBlockEntity"
        | "DispenserBlockEntity"
        | "DropperBlockEntity"
        | "HopperBlockEntity" => Kind::Plain { slots: size as u8 },
        "ShulkerBoxBlockEntity" => Kind::ShulkerBox,
        "FurnaceBlockEntity" | "SmokerBlockEntity" | "BlastFurnaceBlockEntity" => Kind::Furnace,
        "BrewingStandBlockEntity" => Kind::BrewingStand,
        "InputContainer" => Kind::ComposterInput,
        "EmptyContainer" => Kind::ComposterFull,
        "OutputContainer" => Kind::ComposterOutput,
        "JukeboxBlockEntity" => Kind::Jukebox,
        "ChiseledBookShelfBlockEntity" => Kind::ChiseledBookshelf,
        "ShelfBlockEntity" => Kind::Shelf,
        "CrafterBlockEntity" => return Err("Track C1 owns the crafter's faces"),
        "DecoratedPotBlockEntity" => Kind::DecoratedPot,
        _ => panic!("unknown container {class}"),
    })
}

fn probe(name: &str) -> Item {
    static NAMES: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    let names =
        NAMES.get_or_init(|| serde_json::from_str(include_str!("fixtures/java/26.3/registry_names.json")).unwrap());
    java_registry::item(name, names["items"][name].as_str().unwrap()).unwrap_or_else(|| panic!("probe {name}"))
}

/// Every Java container class, every face: the same slots in the same
/// order, and the same probes accepted and given up through each.
#[test]
fn container_faces_match_java_both_ways() {
    let fx = fixture();
    let mut checked = 0;
    let mut skipped = Vec::new();
    for group in fx["containers"].as_array().unwrap() {
        let class = group["class"].as_str().unwrap();
        let kind = match kind_of(class, group["size"].as_u64().unwrap()) {
            Ok(kind) => kind,
            Err(why) => {
                skipped.push(format!("{class}: {why}"));
                continue;
            }
        };
        assert_eq!(sides::size(kind) as u64, group["size"].as_u64().unwrap(), "{class} size");
        let level_bound = group.get("note").is_some();
        for (face, step) in FACES {
            let runs = group["faces"].get(face).unwrap_or_else(|| &group["faces"]["all"]);
            let java_slots: Vec<u8> = runs
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|run| run["slots"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap() as u8))
                .collect();
            assert_eq!(sides::slots_for_face(kind, step), java_slots.as_slice(), "{class} {face} slots");
            for run in runs.as_array().unwrap() {
                let list = |key: &str| -> Vec<String> {
                    run[key].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
                };
                let (place, take) = (list("place"), list("take"));
                for slot in run["slots"].as_array().unwrap() {
                    let slot = slot.as_u64().unwrap() as usize;
                    for name in fx_probes() {
                        let item = probe(&name);
                        // The oracle's stand has no level, so it refuses
                        // every bottle and ingredient; Java's rule (from
                        // `canPlaceItem`) is checked below instead.
                        if !(level_bound && slot < 4) {
                            assert_eq!(
                                sides::can_place(kind, slot, item, None, Some(step)),
                                place.contains(&name),
                                "{class} {face} slot {slot} place {name}"
                            );
                        }
                        assert_eq!(
                            sides::can_take(kind, slot, item, step),
                            take.contains(&name),
                            "{class} {face} slot {slot} take {name}"
                        );
                    }
                }
            }
        }
        checked += 1;
    }
    println!("{checked} container rule sets match; skipped: {skipped:?}");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
}

fn fx_probes() -> Vec<String> {
    // Every probe the oracle used appears in the hopper's "place" list.
    let fx = fixture();
    let hopper = fx["containers"].as_array().unwrap().iter().find(|g| g["class"] == "HopperBlockEntity").unwrap();
    hopper["faces"]["all"][0]["place"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

/// `BrewingStandBlockEntity.canPlaceItem`, which needs the level's recipes:
/// a potion or glass bottle into an empty bottle slot, a reagent as the
/// ingredient, blaze powder as fuel.
#[test]
fn brewing_stand_places_like_java() {
    let water = Item::potion(voxelcraft::potion::Potion::WATER);
    let bottle = Stack::new(water, 1);
    assert!(sides::can_place(Kind::BrewingStand, 0, water, None, Some(IVec3::X)));
    assert!(!sides::can_place(Kind::BrewingStand, 0, water, Some(&bottle), Some(IVec3::X)));
    assert!(sides::can_place(Kind::BrewingStand, 1, Item::GLASS_BOTTLE, None, Some(IVec3::NEG_Y)));
    assert!(sides::can_place(Kind::BrewingStand, 3, Item::NETHER_WART, None, Some(IVec3::Y)));
    assert!(!sides::can_place(Kind::BrewingStand, 3, Item::STICK, None, Some(IVec3::Y)));
    assert!(sides::can_place(Kind::BrewingStand, 4, Item::BLAZE_POWDER, None, Some(IVec3::X)));
}

/// `Hopper.SUCK_AABB` is what the hopper collects from.
#[test]
fn hopper_suck_box_is_javas() {
    let fx = fixture();
    let b: Vec<f64> = fx["hopper_suck_aabb"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert_eq!(b, [0.0, 11.0 / 16.0, 0.0, 1.0, 2.0, 1.0]);
    // An item whose box tops out just under 11/16 stays; one reaching into
    // the box from beside the hopper is taken.
    for (pos, taken) in [
        (DVec3::new(4.5, 145.4374, 8.5), false),
        (DVec3::new(4.5, 145.44, 8.5), true),
        (DVec3::new(3.9, 146.5, 8.5), true),
        (DVec3::new(3.87, 146.5, 8.5), false),
        (DVec3::new(4.5, 147.0, 8.5), false),
    ] {
        let mut w = world();
        let mut e = Entities::new(1);
        w.set_block(HOPPER, r::hopper(4, false));
        e.items.push(ItemEntity::new(
            Stack::new(Item::STICK, 3),
            pos,
            DVec3::ZERO,
            0.0,
            &mut voxelcraft::entity::Rng::new(1),
        ));
        e.items.last_mut().unwrap().pos = pos;
        for _ in 0..3 {
            w.tick_redstone();
            w.tick_automation_entities(&mut e);
        }
        assert_eq!(w.chest(HOPPER).unwrap().slots[0].is_some(), taken, "{pos}");
    }
}

const HOPPER: IVec3 = IVec3::new(4, 145, 8);

fn world() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    for x in -1..=1 {
        for z in -1..=1 {
            w.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
    }
    w
}

fn run(w: &mut World, ticks: usize) {
    let mut e = Entities::new(1);
    for _ in 0..ticks {
        w.tick_redstone();
        w.tick_automation_entities(&mut e);
    }
}

#[test]
fn hoppers_fill_and_drain_the_same_decorated_pot_slot_across_a_save() {
    use voxelcraft::world::block::Facing;
    let mut w = world();
    let pot = HOPPER + IVec3::X;
    let reader = pot - IVec3::Z;
    w.set_block(reader - IVec3::Y, Block::STONE);
    w.set_block(reader, r::comparator(Facing::North, false, false));
    w.set_block(pot, DECORATED_POT);
    w.set_block(HOPPER, r::hopper(2, false));
    let gem = Stack::new(Item::DIAMOND, 1).with_name("Treasure").unwrap();
    let pair = Stack { count: 2, ..gem };
    w.chest_mut(HOPPER).unwrap().slots[0] = Some(pair);
    run(&mut w, 4);
    assert_eq!(w.decorated_pot_item(pot), Some(gem));
    assert_eq!(w.chest(HOPPER).unwrap().slots[0], Some(gem));
    assert_eq!(w.redstone_power(reader - IVec3::Z), 1);
    run(&mut w, 8);
    assert_eq!(w.container_stack(pot, 0), Some(pair));
    assert_eq!(w.container_stack(pot, 1), None);
    assert_eq!(w.chest(HOPPER).unwrap().slots[0], None);

    let saved = w.utilities_to_string();
    let mut w = world();
    w.set_block(pot, DECORATED_POT);
    w.load_utilities(&saved);
    assert_eq!(w.decorated_pot_item(pot), Some(pair));
    w.set_block(reader - IVec3::Y, Block::STONE);
    w.set_block(reader, r::comparator(Facing::North, false, false));
    let below = pot - IVec3::Y;
    w.set_block(below, r::hopper(4, false));
    run(&mut w, 4);
    assert_eq!(w.decorated_pot_item(pot), Some(gem));
    assert_eq!(w.chest(below).unwrap().slots[0], Some(gem));
    assert_eq!(w.redstone_power(reader - IVec3::Z), 1);
    run(&mut w, 8);
    assert_eq!(w.decorated_pot_item(pot), None);
    assert_eq!(w.chest(below).unwrap().slots[0], Some(pair));
    assert_eq!(w.redstone_power(reader - IVec3::Z), 0);
}

#[test]
fn droppers_keep_items_that_do_not_fit_the_decorated_pot() {
    let pot = HOPPER + IVec3::Y;
    let bucket = Stack::new(Item::BUCKET, 1);
    let named = bucket.with_name("Pail").unwrap();
    for (held, count, accepted) in
        [(bucket, 0, true), (bucket, 1, true), (bucket, bucket.max(), false), (named, 1, false)]
    {
        let mut w = world();
        let mut e = Entities::new(1);
        w.set_block(pot, DECORATED_POT);
        for _ in 0..count {
            assert!(w.decorated_pot_insert(pot, bucket));
        }
        w.set_block(HOPPER, r::dispenser(4, true));
        w.chest_mut(HOPPER).unwrap().slots[0] = Some(Stack { count: 2, ..held });
        w.set_block(HOPPER - IVec3::Z, r::REDSTONE_BLOCK);
        for _ in 0..6 {
            w.tick_redstone();
            w.tick_automation_entities(&mut e);
        }
        assert!(e.items.is_empty(), "even a rejecting pot is a container");
        let moved = u8::from(accepted);
        assert_eq!(w.decorated_pot_item(pot), Some(Stack { count: count + moved, ..bucket }));
        assert_eq!(w.chest(HOPPER).unwrap().slots[0], Some(Stack { count: 2 - moved, ..held }));
    }
}

#[test]
fn hopper_cart_pulls_into_an_earlier_gap_before_a_matching_stack() {
    let mut w = world();
    let mut e = Entities::new(1);
    let id = e.spawn_cart(CartKind::Hopper, HOPPER.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5));
    let above = HOPPER + IVec3::Y;
    w.set_block(above, Block::CHEST);
    let gem = Stack::new(Item::DIAMOND, 1).with_name("Gem").unwrap();
    w.chest_mut(above).unwrap().slots[0] = Some(Stack { count: 2, ..gem });
    let other = Some(Stack::new(Item::DIAMOND, 1));
    e.cart_mut(id).unwrap().slots[..3].copy_from_slice(&[other, None, Some(gem)]);
    w.tick_automation_entities(&mut e);
    assert_eq!(&e.cart(id).unwrap().slots[..5], &[other, Some(gem), Some(gem), None, None]);
    assert_eq!(w.chest(above).unwrap().slots[0], Some(gem));
    e.cart_mut(id).unwrap().slots[..5].fill(other);
    w.tick_automation_entities(&mut e);
    assert_eq!(&e.cart(id).unwrap().slots[..5], &[other; 5]);
    assert_eq!(w.chest(above).unwrap().slots[0], Some(gem));
}

#[test]
fn an_empty_pot_stops_the_cart_from_sucking_above_but_not_from_collecting_at_its_sides() {
    let mut w = world();
    let mut e = Entities::new(1);
    let pos = HOPPER.as_dvec3() + DVec3::new(0.75, 0.0625, 0.5);
    let id = e.spawn_cart(CartKind::Hopper, pos);
    let pot = HOPPER + IVec3::Y;
    w.set_block(pot, DECORATED_POT);
    let stick = Stack::new(Item::STICK, 1);
    let gold = Stack::new(Item::GOLD_INGOT, 3);
    let gem = Stack::new(Item::DIAMOND, 1);
    let mut rng = voxelcraft::entity::Rng::new(3);
    // One stack above the rim, one by the adjacent side of the moving cart.
    e.items.push(ItemEntity::new(stick, pos + DVec3::Y * 1.1, DVec3::ZERO, 0.0, &mut rng));
    e.items.push(ItemEntity::new(gold, pos + DVec3::new(0.8, 0.2, 0.), DVec3::ZERO, 99.0, &mut rng));
    assert!(w.decorated_pot_insert(pot, gem));
    w.tick_automation_entities(&mut e);
    assert_eq!(w.decorated_pot_item(pot), None);
    assert_eq!(e.cart(id).unwrap().slots[0], Some(gem));
    assert_eq!(e.items.len(), 2, "one successful pickup per pass");
    w.tick_automation_entities(&mut e);
    assert_eq!(e.cart(id).unwrap().slots[1], Some(gold));
    assert_eq!(e.items.len(), 1);
    assert_eq!(e.items[0].stack, stick);
    w.tick_automation_entities(&mut e);
    assert_eq!(e.items.len(), 1, "the empty pot still blocks the upper box");
    w.set_block(pot, Block::AIR);
    w.tick_automation_entities(&mut e);
    assert_eq!(e.cart(id).unwrap().slots[2], Some(stick));
    assert!(e.items.is_empty());
}

#[test]
fn a_hopper_cart_checks_a_moving_one_block_source_box_before_loose_items() {
    let mut w = world();
    let mut e = Entities::new(1);
    // Higher on a slope, floor(cart.y + 1.5) is two cells above its rail.
    let pos = HOPPER.as_dvec3() + DVec3::new(0.9, 0.625, 0.5);
    let lower = e.spawn_cart(CartKind::Hopper, pos);
    let upper = e.spawn_cart(CartKind::Chest, pos + DVec3::new(0.9, 1.0, 0.0));
    let pot = HOPPER + IVec3::Y * 2;
    w.set_block(pot, DECORATED_POT);
    let stick = Stack::new(Item::STICK, 1);
    let gold = Stack::new(Item::GOLD_INGOT, 1);
    assert!(w.decorated_pot_insert(pot, stick));
    e.cart_mut(upper).unwrap().slots[3] = Some(Stack { count: 2, ..gold });
    let mut rng = voxelcraft::entity::Rng::new(1);
    e.items.push(ItemEntity::new(stick, pos + DVec3::Y * 1.2, DVec3::ZERO, 0.0, &mut rng));
    w.tick_automation_entities(&mut e);
    assert_eq!(e.cart(lower).unwrap().slots[0], Some(stick));
    w.tick_automation_entities(&mut e);
    assert_eq!(e.cart(lower).unwrap().slots[1], None, "the pot takes priority over the other cart");
    w.set_block(pot, Block::AIR);
    w.tick_automation_entities(&mut e);
    assert_eq!(e.cart(lower).unwrap().slots[1], Some(gold));
    assert_eq!(e.cart(upper).unwrap().slots[3], Some(gold));
    assert_eq!(e.items.len(), 1);
}

#[test]
fn hopper_cart_suction_follows_the_cart_and_needs_positive_item_overlap() {
    for (offset, taken) in [
        (DVec3::new(0.624, 1.8, 0.), true),
        (DVec3::new(0.625, 1.8, 0.), false),
        (DVec3::new(0., 2.0, 0.), false),
        (DVec3::new(0., 1.999, 0.), true),
        (DVec3::new(0., -0.25, 0.), false),
        (DVec3::new(0., -0.249, 0.), true),
        (DVec3::new(0.87, 0.1, 0.), false),
    ] {
        let mut w = world();
        let mut e = Entities::new(1);
        let pos = HOPPER.as_dvec3() + DVec3::new(0.875, 0.0625, 0.5);
        let id = e.spawn_cart(CartKind::Hopper, pos);
        w.set_block(HOPPER + IVec3::Y, Block::STONE);
        let mut rng = voxelcraft::entity::Rng::new(1);
        let stack = Stack::new(Item::STICK, 1);
        e.items.push(ItemEntity::new(stack, pos + offset, DVec3::ZERO, 0.0, &mut rng));
        w.tick_automation_entities(&mut e);
        assert_eq!(e.items.is_empty(), taken, "{offset:?}");
        assert_eq!(e.cart(id).unwrap().slots[0], taken.then_some(stack), "{offset:?}");
    }
}

#[test]
fn hopper_cart_collects_loose_items_in_slot_order_and_leaves_only_overflow() {
    let mut w = world();
    let mut e = Entities::new(1);
    let pos = HOPPER.as_dvec3() + DVec3::new(0.5, 0.0625, 0.5);
    let id = e.spawn_cart(CartKind::Hopper, pos);
    let stack = |count| Stack::new(Item::GOLD_INGOT, count);
    let mut rng = voxelcraft::entity::Rng::new(3);
    let mut toss = || ItemEntity::new(stack(4), pos + DVec3::Y * 0.5, DVec3::ZERO, 0.0, &mut rng);
    e.cart_mut(id).unwrap().slots[..3].copy_from_slice(&[Some(stack(63)), None, Some(stack(2))]);
    e.items.push(toss());
    w.tick_automation_entities(&mut e);
    assert!(e.items.is_empty());
    assert_eq!(&e.cart(id).unwrap().slots[..5], &[Some(stack(64)), Some(stack(3)), Some(stack(2)), None, None]);
    e.cart_mut(id).unwrap().slots[..5].fill(Some(stack(64)));
    e.cart_mut(id).unwrap().slots[4] = Some(stack(63));
    e.items.push(toss());
    w.tick_automation_entities(&mut e);
    assert_eq!(&e.cart(id).unwrap().slots[..5], &[Some(stack(64)); 5]);
    assert_eq!(e.items.len(), 1);
    assert_eq!(e.items[0].stack, stack(3));
}

/// A hopper under a furnace takes the output before an empty bucket in the
/// fuel slot (`SLOTS_FOR_DOWN = {2, 1}`), and leaves coal in the fuel slot
/// (`#furnace_fuel_bottom_takeable`).
#[test]
fn hoppers_under_furnaces_take_output_first_and_leave_fuel() {
    let mut w = world();
    let furnace = HOPPER + IVec3::Y;
    w.set_block(furnace, Block::FURNACE);
    w.set_block(HOPPER, r::hopper(4, false));
    w.set_block(HOPPER - IVec3::Y, Block::STONE);
    let f = w.furnace_mut(furnace).unwrap();
    f.fuel = Some(Stack::new(Item::BUCKET, 1));
    f.output = Some(Stack::new(Item::IRON_INGOT, 1));
    run(&mut w, 2);
    let slots = w.chest(HOPPER).unwrap().slots;
    assert_eq!(slots[0].map(|s| s.item), Some(Item::IRON_INGOT), "output first");
    run(&mut w, 9);
    assert_eq!(w.chest(HOPPER).unwrap().slots[1].map(|s| s.item), Some(Item::BUCKET), "then the bucket");

    let mut w = world();
    w.set_block(furnace, Block::FURNACE);
    w.set_block(HOPPER, r::hopper(4, false));
    w.furnace_mut(furnace).unwrap().fuel = Some(Stack::new(Item::COAL, 4));
    run(&mut w, 20);
    assert_eq!(w.chest(HOPPER).unwrap().slots[0], None, "coal stays in the fuel slot");
}

/// A dropper under a furnace pushes fuel in through the bottom face, and a
/// second bucket can't join a bucket already in the fuel slot.
#[test]
fn droppers_fuel_furnaces_from_below() {
    let mut w = world();
    let furnace = HOPPER + IVec3::Y;
    w.set_block(furnace, Block::FURNACE);
    w.set_block(HOPPER, r::dispenser(4, true));
    w.chest_mut(HOPPER).unwrap().slots[0] = Some(Stack::new(Item::COAL, 2));
    w.set_block(HOPPER - IVec3::Z, r::REDSTONE_BLOCK);
    run(&mut w, 6);
    assert_eq!(w.furnace(furnace).unwrap().fuel.map(|s| s.count), Some(1));

    let mut w = world();
    w.set_block(furnace, Block::FURNACE);
    w.furnace_mut(furnace).unwrap().fuel = Some(Stack::new(Item::BUCKET, 1));
    w.set_block(HOPPER, r::dispenser(4, true));
    w.chest_mut(HOPPER).unwrap().slots[0] = Some(Stack::new(Item::BUCKET, 1));
    w.set_block(HOPPER - IVec3::Z, r::REDSTONE_BLOCK);
    run(&mut w, 6);
    assert_eq!(w.furnace(furnace).unwrap().fuel.map(|s| s.count), Some(1));
    assert_eq!(w.chest(HOPPER).unwrap().slots[0].map(|s| s.count), Some(1), "the dropper keeps its bucket");
}

/// Java 26.3 shelves and chiseled bookshelves are hopper containers: a
/// shelf takes anything, a chiseled bookshelf one book a slot (and shows it).
#[test]
fn hoppers_fill_shelves_and_chiseled_bookshelves() {
    use voxelcraft::world::wood::{bookshelf, shelves};
    let mut w = world();
    let below = HOPPER - IVec3::Y;
    let shelf = shelves::palette_ids().map(Block).find(|&b| shelves::shelf(b).is_some()).unwrap();
    w.set_block(below, shelf);
    w.set_block(HOPPER, r::hopper(4, false));
    w.chest_mut(HOPPER).unwrap().slots[0] = Some(Stack::new(Item::STICK, 2));
    run(&mut w, 10);
    assert_eq!(w.wood_entities().shelf(below).unwrap()[0].map(|s| s.count), Some(2));

    let mut w = world();
    let case = bookshelf::state(voxelcraft::world::block::Facing::North, 0);
    w.set_block(below, case);
    w.set_block(HOPPER, r::hopper(4, false));
    w.chest_mut(HOPPER).unwrap().slots[0] = Some(Stack::new(Item::BOOK, 2));
    w.chest_mut(HOPPER).unwrap().slots[1] = Some(Stack::new(Item::STICK, 1));
    run(&mut w, 20);
    let books = w.wood_entities().bookshelf(below).unwrap().books;
    assert_eq!(books.iter().flatten().count(), 2, "one book in each of two slots");
    assert_eq!(bookshelf::slots(w.get_block(below).unwrap()), Some(0b11));
    assert_eq!(w.chest(HOPPER).unwrap().slots[1].map(|s| s.item), Some(Item::STICK), "no stick goes in");
}

/// A hopper only checks loose items when there is no source container
/// above it and the block allows collection.
#[test]
fn a_full_block_or_an_empty_pot_above_stops_collection() {
    for (above, taken) in [(Block::STONE, false), (DECORATED_POT, false), (Block::AIR, true)] {
        let mut w = world();
        let mut e = Entities::new(1);
        w.set_block(HOPPER, r::hopper(4, false));
        w.set_block(HOPPER + IVec3::Y, above);
        let pos = DVec3::new(4.5, 145.8, 8.5);
        e.items.push(ItemEntity::new(
            Stack::new(Item::STICK, 1),
            pos,
            DVec3::ZERO,
            0.0,
            &mut voxelcraft::entity::Rng::new(1),
        ));
        e.items.last_mut().unwrap().pos = pos;
        for _ in 0..3 {
            w.tick_redstone();
            w.tick_automation_entities(&mut e);
        }
        assert_eq!(w.chest(HOPPER).unwrap().slots[0].is_some(), taken, "{above:?}");
    }
}
