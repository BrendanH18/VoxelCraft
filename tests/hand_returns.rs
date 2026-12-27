//! Java 26.4.1 hand exchanges through the shared click and consumption paths.
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    agent::item_argument,
    entity::{Entities, MobKind, PlayerId, sulfur_cube},
    inventory::{Inventory, Lodestone, Stack, StackName},
    item::Item,
    rules::GameMode,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
    },
    survival_items::bucket,
    world::{
        World, bees,
        block::{Block, Facing},
        chunk::ChunkData,
        overworld_blocks::MUD,
        terrain::Generator,
        utilities::LODESTONE,
    },
};

const SELECTED: usize = 5;
const TARGET: IVec3 = IVec3::new(7, 146, 4);
const MOB: DVec3 = DVec3::new(6.5, 146.5, 4.5);

/// Only the selected hotbar slot is free. While trying the off hand, that
/// slot temporarily holds the input and the free space appears to be gone.
fn scene(mode: GameMode, off: Stack) -> (World, PlayerSession, Entities) {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
    s.set_mode(mode);
    s.inventory.slots.fill(Some(Stack::new(Item::STICK, 64)));
    s.inventory.slots[SELECTED] = None;
    s.inventory.offhand = Some(off);
    (w, s, Entities::new(7))
}

fn click(w: &mut World, s: &mut PlayerSession, e: &mut Entities) -> Used {
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    let done = s.use_held(SELECTED, w, e, &ctx).unwrap().unwrap();
    assert!(done.off_hand, "{:?}", done.used);
    done.used
}

fn saved(inv: &Inventory) {
    assert_eq!(Inventory::deserialize(&inv.serialize()).as_ref(), Some(inv));
}

/// BeehiveBlock.useItemOn shrinks even a Creative stack. The drop only
/// follows a failed Inventory.add, which returns success for Creative overflow.
#[test]
fn full_inventory_hive_harvest_drops_only_survival_overflow() {
    for mode in [GameMode::Creative, GameMode::Survival] {
        let (mut w, mut s, mut e) = scene(mode, Stack::new(Item::GLASS_BOTTLE, 2));
        s.inventory.slots[SELECTED] = Some(Stack::new(Item::STICK, 64));
        let grid = s.inventory.slots;
        let honey = Stack::new(Item::HONEY_BOTTLE, 1);
        for left in [Stack::new(Item::GLASS_BOTTLE, 1), honey] {
            w.set_block(TARGET, bees::block(false, Facing::South, 5));
            assert_eq!(click(&mut w, &mut s, &mut e), Used::Harvested { cell: TARGET });
            assert_eq!(bees::hive(w.get_block(TARGET).unwrap()).unwrap().2, 0);
            assert_eq!(s.inventory.offhand, Some(left));
            assert_eq!(s.inventory.slots, grid);
            assert_eq!(e.items.len(), usize::from(!mode.is_creative()));
            assert!(e.items.iter().all(|drop| drop.stack == honey));
        }
    }
}

/// AbstractCow and Goat limit Creative milk to one. MushroomCow uses
/// createFilledResult(..., false) for bowls, including suspicious stew.
#[test]
fn milk_and_stew_fill_the_hotbar_and_only_milk_suppresses_creative_duplicates() {
    for (kind, input, result) in [
        (MobKind::Cow, Item::BUCKET, Item::MILK_BUCKET),
        (MobKind::Goat, Item::BUCKET, Item::MILK_BUCKET),
        (MobKind::Mooshroom, Item::BUCKET, Item::MILK_BUCKET),
        (MobKind::Mooshroom, Item::BOWL, Item::MUSHROOM_STEW),
    ] {
        for mode in [GameMode::Survival, GameMode::Creative] {
            let (mut w, mut s, mut e) = scene(mode, Stack::new(input, 2));
            e.spawn(kind, MOB);
            click(&mut w, &mut s, &mut e);
            let filled = Some(Stack::new(result, 1));
            assert_eq!(s.inventory.get(SELECTED), filled, "{kind:?} {mode:?}");
            let count = if mode.is_creative() { 2 } else { 1 };
            assert_eq!(s.inventory.offhand, Some(Stack::new(input, count)));
            // The first result is itself a drink or meal. Move it out of
            // the main hand so the next click also reaches the off hand.
            s.inventory.slots[0] = s.inventory.slots[SELECTED].take();
            click(&mut w, &mut s, &mut e);
            assert_eq!(s.inventory.get(0), filled);
            if mode.is_creative() {
                assert_eq!(s.inventory.offhand, Some(Stack::new(input, 2)));
                assert_eq!(s.inventory.get(SELECTED), if input == Item::BOWL { filled } else { None });
            } else {
                assert_eq!(s.inventory.offhand, filled);
                assert_eq!(s.inventory.get(SELECTED), None);
            }
            assert!(e.items.is_empty());
        }
    }
}

#[test]
fn a_brown_mooshroom_returns_its_stew_effect_once() {
    let (mut w, mut s, mut e) = scene(GameMode::Survival, Stack::new(Item::BOWL, 2));
    e.spawn(MobKind::Mooshroom, MOB);
    let cow = e.mobs[0].mooshroom.as_mut().unwrap();
    cow.brown = true;
    cow.stew = 7;
    assert_eq!(click(&mut w, &mut s, &mut e), Used::Animal);
    assert_eq!(s.inventory.get(SELECTED), Some(Stack { entity_data: 7, ..Stack::new(Item::SUSPICIOUS_STEW, 1) }));
    assert_eq!(s.inventory.offhand, Some(Stack::new(Item::BOWL, 1)));
    assert_eq!(e.mobs[0].mooshroom.as_ref().unwrap().stew, 0);
    assert!(e.items.is_empty());
    saved(&s.inventory);
}

#[test]
fn creative_stew_and_fish_do_not_spill_when_every_slot_is_full() {
    for (kind, item) in [(MobKind::Mooshroom, Item::BOWL), (MobKind::Cod, Item::WATER_BUCKET)] {
        let (mut w, mut s, mut e) = scene(GameMode::Creative, Stack::new(item, 1));
        s.inventory.slots[SELECTED] = Some(Stack::new(Item::STICK, 64));
        let before = s.inventory.clone();
        e.spawn(kind, MOB);
        click(&mut w, &mut s, &mut e);
        assert_eq!(e.mobs.is_empty(), kind == MobKind::Cod);
        assert_eq!(s.inventory, before);
        assert!(e.items.is_empty());
    }
}

/// Bucketable.bucketMobPickup keeps the input in Creative, but adds each
/// creature, even one with the same saved data as an earlier capture.
#[test]
fn captured_creatures_keep_their_data_and_consume_at_most_one_bucket() {
    for (kind, input, result, used) in [
        (MobKind::Cod, "water_bucket[max_stack_size=16]", Item::COD_BUCKET, Used::Bucket(bucket::Effect::Creature)),
        (MobKind::SulfurCube, "bucket", sulfur_cube::BUCKET, Used::Animal),
    ] {
        for mode in [GameMode::Survival, GameMode::Creative] {
            let single = item_argument::parse(input).unwrap();
            let pair = Stack { count: 2, ..single };
            let (mut w, mut s, mut e) = scene(mode, pair);
            for attempt in 1..=2 {
                e.spawn(kind, MOB);
                e.mobs[0].name = StackName::new("Dart").unwrap();
                assert_eq!(click(&mut w, &mut s, &mut e), used);
                assert!(e.mobs.is_empty());
                assert!(e.items.is_empty());
                let last = !mode.is_creative() && attempt == 2;
                let captured = if last { s.inventory.offhand } else { s.inventory.get(SELECTED) }.unwrap();
                assert_eq!(captured.item, result);
                assert_eq!(captured.name, StackName::new("Dart").unwrap());
                assert!(captured.extra.is_some());
                if last {
                    assert_eq!(s.inventory.get(SELECTED), None);
                } else {
                    assert_eq!(s.inventory.offhand, Some(if mode.is_creative() { pair } else { single }));
                }
                saved(&s.inventory);
                if attempt == 1 {
                    s.inventory.slots[0] = s.inventory.slots[SELECTED].take();
                } else {
                    assert_eq!(s.inventory.get(0), Some(captured));
                }
            }
        }
    }
}

#[test]
fn feeding_a_fish_bucket_returns_water_to_the_only_free_slot() {
    for (kind, input) in [(MobKind::Axolotl, "tropical_fish_bucket"), (MobKind::Nautilus, "pufferfish_bucket")] {
        for mode in [GameMode::Creative, GameMode::Survival] {
            let single = item_argument::parse(&format!("{input}[max_stack_size=16]")).unwrap();
            let pair = Stack { count: 2, ..single };
            let (mut w, mut s, mut e) = scene(mode, pair);
            e.spawn(kind, MOB);
            assert_eq!(click(&mut w, &mut s, &mut e), Used::Animal);
            assert_eq!(s.inventory.get(SELECTED), Some(Stack::new(Item::WATER_BUCKET, 1)), "{kind:?} {mode:?}");
            assert_eq!(s.inventory.offhand, Some(if mode.is_creative() { pair } else { single }));
            assert_eq!(e.mobs.len(), 1);
            assert!(e.items.is_empty());
        }
    }
}

#[test]
fn empty_maps_and_lodestone_compasses_split_into_the_real_hotbar() {
    for mode in [GameMode::Survival, GameMode::Creative] {
        for item in [Item::MAP, Item::COMPASS] {
            let input = Stack::new(item, 2).with_name("Trail").unwrap();
            let (mut w, mut s, mut e) = scene(mode, input);
            let (used, result) = if item == Item::MAP {
                let map = Stack { map_id: Some(w.maps.next_id), ..Stack::new(Item::FILLED_MAP, 1) };
                (Used::MapCreated, map)
            } else {
                w.set_block(TARGET, LODESTONE);
                let lodestone = Some(Lodestone { target: Some((TARGET, w.generator.dimension)) });
                (Used::CompassLocked { cell: TARGET }, Stack { count: 1, lodestone, ..input })
            };
            assert_eq!(click(&mut w, &mut s, &mut e), used);
            assert_eq!(s.inventory.get(SELECTED), Some(result));
            let count = if mode.is_creative() { 2 } else { 1 };
            assert_eq!(s.inventory.offhand, Some(Stack { count, ..input }));
            assert!(e.items.is_empty());
            saved(&s.inventory);

            // No space left for another copy. Survival's last input is
            // replaced in place. Creative keeps the input and drops nothing.
            s.inventory.slots[SELECTED] = Some(Stack::new(Item::STICK, 64));
            let next = if item == Item::MAP { Stack { map_id: Some(w.maps.next_id), ..result } } else { result };
            assert_eq!(click(&mut w, &mut s, &mut e), used);
            assert_eq!(s.inventory.offhand, Some(if mode.is_creative() { input } else { next }));
            assert_eq!(s.inventory.get(SELECTED), Some(Stack::new(Item::STICK, 64)));
            assert!(e.items.is_empty());
        }
    }
}

#[test]
fn relocking_a_compass_restores_the_held_count_even_if_the_copy_merges_back() {
    for mode in [GameMode::Survival, GameMode::Creative] {
        for count in [2, 64] {
            let (mut w, mut s, mut e) = scene(mode, Stack::new(Item::COMPASS, count));
            w.set_block(TARGET, LODESTONE);
            let lodestone = Some(Lodestone { target: Some((TARGET, w.generator.dimension)) });
            s.inventory.offhand.as_mut().unwrap().lodestone = lodestone;
            let before = s.inventory.offhand;
            assert_eq!(click(&mut w, &mut s, &mut e), Used::CompassLocked { cell: TARGET });
            assert_eq!(s.inventory.offhand, before);
            let separate = mode.is_creative() && count == 64;
            assert_eq!(
                s.inventory.get(SELECTED),
                separate.then_some(Stack { lodestone, ..Stack::new(Item::COMPASS, 1) })
            );
            assert!(e.items.is_empty());
        }
    }
}

#[test]
fn stacked_water_on_dirt_leaves_just_the_configured_remainder() {
    for (patch, result) in
        [("", Some(Item::GLASS_BOTTLE)), (r#",use_remainder={id:"bowl"}"#, Some(Item::BOWL)), (",!use_remainder", None)]
    {
        let water =
            item_argument::parse(&format!(r#"potion[potion_contents={{potion:"water"}},max_stack_size=16{patch}]"#))
                .unwrap();
        let (mut w, mut s, mut e) = scene(GameMode::Survival, Stack { count: 2, ..water });
        w.set_block(TARGET, Block::DIRT);
        assert_eq!(click(&mut w, &mut s, &mut e), Used::Mudded { cell: TARGET });
        assert_eq!(w.get_block(TARGET), Some(MUD));
        assert_eq!(s.inventory.get(SELECTED), result.map(|i| Stack::new(i, 1)));
        assert_eq!(s.inventory.offhand, Some(water));
        assert!(e.items.is_empty());
    }
}

#[test]
fn drinking_from_the_off_hand_returns_a_bottle_to_the_first_free_slot() {
    for first in [0, SELECTED] {
        let (w, mut s, mut e) = scene(GameMode::Survival, Stack::new(Item::HONEY_BOTTLE, 2));
        s.inventory.slots[first] = None;
        let ticks = s.consumption_duration_either(SELECTED, &w).unwrap();
        for tick in 1..=ticks {
            let step = s.tick_consumption_either(SELECTED, true, &w, &mut e).unwrap();
            assert_eq!(step.completed.is_some(), tick == ticks);
        }
        assert_eq!(s.inventory.get(first), Some(Stack::new(Item::GLASS_BOTTLE, 1)));
        assert_eq!(s.inventory.get(SELECTED).is_some(), first == SELECTED);
        assert_eq!(s.inventory.offhand, Some(Stack::new(Item::HONEY_BOTTLE, 1)));
        assert!(e.items.is_empty());
    }
}

/// Inventory.getSlotWithRemainingSpace tries the main hand, then the off
/// hand, before ordinary slots. Only the part that did not fit is dropped.
#[test]
fn a_multi_item_remainder_merges_into_the_main_hand_before_the_grid() {
    let ball = item_argument::parse(r#"snowball[use_remainder={id:"bowl",count:4}]"#).unwrap();
    for (start, end, dropped) in [(60, 62, 0), (63, 64, 1)] {
        let (mut w, mut s, mut e) = scene(GameMode::Survival, Stack { count: 2, ..ball });
        s.inventory.slots[SELECTED] = Some(Stack::new(Item::BOWL, 62));
        s.inventory.slots[0] = Some(Stack::new(Item::BOWL, start));
        assert!(matches!(click(&mut w, &mut s, &mut e), Used::ProjectileThrown { .. }));
        assert_eq!(s.inventory.offhand, Some(ball));
        assert_eq!(s.inventory.get(SELECTED), Some(Stack::new(Item::BOWL, 64)));
        assert_eq!(s.inventory.get(0), Some(Stack::new(Item::BOWL, end)));
        assert_eq!(e.items.len(), dropped);
        assert!(e.items.iter().all(|drop| drop.stack == Stack::new(Item::BOWL, 1)));
    }
}
