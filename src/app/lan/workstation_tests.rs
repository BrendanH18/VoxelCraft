//! Existing LAN slot codes and controller actions through the same Screen
//! as the local mouse. No window, devices or new protocol fields required.
use super::{decode_slot, encode_slot};
use crate::app::{
    Container,
    agents::Agents,
    hud::SlotRef,
    pad_menu::{Action, Menu, Nav, Slot, Tab},
    screen::Screen,
};
use crate::audio::Audio;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    advancement,
    agent::Agent,
    crafting::Grid,
    enchant::{Enchantment, Enchants},
    entity::{Entities, PlayerId},
    inventory::{Inventory, Stack, clicks::Drag},
    item::{Item, Tier, ToolKind},
    potion::Potion,
    rules::GameMode,
    session::PlayerSession,
    simulation::experience::Experience,
    world::{World, block::Block, chunk::ChunkData, terrain::Generator},
};

const POS: IVec3 = IVec3::new(4, 151, 5);
const FEET: DVec3 = DVec3::new(2.5, 150.0, 5.5);

fn screen(session: &mut PlayerSession, mut container: Container, block: Block, test: impl FnOnce(&mut Screen)) {
    let mut world = World::new_remote(Arc::new(Generator::new(17)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    world.set_block(POS - IVec3::Y, Block::STONE);
    world.set_block(POS, block);
    test(&mut Screen {
        session,
        container: &mut container,
        craft: &mut Grid::new(2),
        world: &mut world,
        entities: &mut Entities::new(17),
        audio: &mut Audio::new(true, 0., ""),
        requests: Vec::new(),
        limited_crafting: false,
    });
}

fn brewing_screen(test: impl FnOnce(&mut Screen, SlotRef, Stack)) {
    let mut guest = PlayerSession::new(PlayerId(7), FEET);
    let menu = Container::Brewing(POS);
    screen(&mut guest, menu, Block::BREWING_STAND, |s| {
        let bottle = decode_slot(501, menu, GameMode::Survival, 2).unwrap();
        let water = Stack::new(Item::potion(Potion::WATER), 1);
        s.world.brewing_stand_mut(POS).unwrap().bottles[1] = Some(water);
        test(s, bottle, water);
    });
}

fn brewed(s: &mut Screen) -> bool {
    s.session.tick_progress(s.world, s.entities);
    s.session.advancements.has(advancement::by_key("nether/brew_potion").unwrap(), "potion")
}

#[test]
fn beacon_payment_clicks_leave_a_matching_cursor_and_the_full_slot_alone() {
    let mut guest = PlayerSession::new(PlayerId(7), FEET);
    let tab = Tab::Beacon(POS);
    let slot = decode_slot(560, tab.container(), GameMode::Survival, 2).unwrap();
    let mut menu = Menu::Items { tab, row: 0, col: 0 };
    assert_eq!(menu.press(Nav::A, Default::default()), Action::Click(Slot::Ref(slot), false));
    screen(&mut guest, tab.container(), voxelcraft::world::beacon::BEACON, |s| {
        let gem = Stack::new(Item::DIAMOND, 1);
        s.session.inventory.cursor = Some(Stack { count: 4, ..gem });
        s.click_slot(slot, false);
        assert_eq!(s.stack_at(slot), Some(gem));
        assert_eq!(s.session.inventory.cursor, Some(Stack { count: 3, ..gem }));
        for right in [true, false] {
            for count in [1, 3, gem.max()] {
                let carried = Some(Stack { count, ..gem });
                s.session.inventory.cursor = carried;
                s.click_slot(slot, right);
                assert_eq!((s.stack_at(slot), s.session.inventory.cursor), (Some(gem), carried));
            }
        }
        let named = gem.with_name("Gift").unwrap();
        for rejected in [Stack { count: 2, ..named }, Stack::new(Item::STICK, 1)] {
            s.session.inventory.cursor = Some(rejected);
            s.click_slot(slot, false);
            assert_eq!((s.stack_at(slot), s.session.inventory.cursor), (Some(gem), Some(rejected)));
        }
        s.session.inventory.cursor = Some(named);
        s.click_slot(slot, true);
        assert_eq!((s.stack_at(slot), s.session.inventory.cursor), (Some(named), Some(gem)));
        s.click_slot(SlotRef::Inventory(0), false);
        s.click_slot(slot, false);
        assert_eq!((s.stack_at(slot), s.session.inventory.cursor), (None, Some(named)));
        s.click_slot(slot, true);
        s.quick_move(slot);
        assert_eq!((s.stack_at(slot), s.session.inventory.cursor), (None, None));
        assert_eq!(s.session.inventory.get(0), Some(gem));
        assert_eq!(s.session.inventory.get(8), Some(named), "beacon payments still return backwards");
        assert_eq!(s.session.inventory.slots.iter().flatten().count(), 2);
    });
}

#[test]
fn workstation_inputs_return_to_the_main_grid_first() {
    use voxelcraft::{color::DyeColor, content::banner_patterns as bp};
    let map = Stack { map_id: Some(19), ..Stack::new(Item::FILLED_MAP, 1) };
    for (tab, block, col, code, input) in [
        (Tab::Stonecutter(POS), Block::STONECUTTER, 0, 550, Stack::new(Block::STONE, 3)),
        (Tab::Loom(POS), Block::LOOM, 0, 552, Stack::new(bp::banner_item(DyeColor::Red), 2)),
        (Tab::Loom(POS), Block::LOOM, 1, 553, Stack::new(DyeColor::Blue.dye(), 4)),
        (Tab::Loom(POS), Block::LOOM, 2, 554, Stack::new(bp::item(0), 1)),
        (Tab::Cartography(POS), Block::CARTOGRAPHY_TABLE, 0, 556, map),
        (Tab::Cartography(POS), Block::CARTOGRAPHY_TABLE, 1, 557, Stack::new(Item::PAPER, 6)),
    ] {
        let mut seat = PlayerSession::new(PlayerId(3), FEET);
        let slot = decode_slot(code, tab.container(), GameMode::Survival, 2).unwrap();
        let mut menu = Menu::Items { tab, row: 0, col };
        assert_eq!(menu.press(Nav::Y, Default::default()), Action::QuickMove(Slot::Ref(slot)));
        screen(&mut seat, tab.container(), block, |s| {
            s.session.inventory.cursor = Some(input);
            s.click_slot(slot, false);
            assert_eq!(s.stack_at(slot), Some(input));
            s.quick_move(slot);
            assert_eq!(s.session.inventory.get(9), Some(input), "{slot:?}");
            assert_eq!(s.session.inventory.slots.iter().flatten().count(), 1);
            assert_eq!((s.session.work, s.session.inventory.cursor), ([None; 3], None));
            assert!(s.entities.items.is_empty());
        });
    }
}

#[test]
fn workstation_inputs_merge_forwards_keep_overflow_and_results_return_backwards() {
    let mut host = PlayerSession::new(PlayerId::HOST, FEET);
    screen(&mut host, Container::Stonecutter(POS), Block::STONECUTTER, |s| {
        let stone = |n| Some(Stack::new(Block::STONE, n));
        s.session.inventory.slots.fill(Some(Stack::new(Block::DIRT, 64)));
        s.session.inventory.slots[9] = stone(63);
        s.session.inventory.slots[8] = stone(61);
        s.session.inventory.cursor = stone(3);
        s.click_slot(SlotRef::CutInput, false);
        s.quick_move(SlotRef::CutInput);
        assert_eq!((s.session.inventory.get(9), s.session.inventory.get(8)), (stone(64), stone(63)));
        s.session.inventory.cursor = stone(2);
        s.click_slot(SlotRef::CutInput, false);
        s.quick_move(SlotRef::CutInput);
        s.quick_move(SlotRef::CutInput);
        assert_eq!(s.session.inventory.get(8), stone(64));
        assert_eq!(s.session.work[0], stone(1), "one item must stay in the input");
        s.session.inventory.slots[8] = None;
        s.session.inventory.slots[9] = None;
        s.click_slot(SlotRef::CutRecipe(0), false);
        let result = crate::app::workstations::cut_result(s.session).unwrap();
        s.quick_move(SlotRef::CutResult);
        assert_eq!((s.session.inventory.get(8), s.session.inventory.get(9)), (Some(result), None));
        assert_eq!((s.session.work, s.session.inventory.cursor), ([None; 3], None));
        assert!(s.entities.items.is_empty());
    });
}

#[test]
fn brewing_number_key_takes_the_potion_and_saves_progress() {
    brewing_screen(|s, bottle, water| {
        s.swap_slot(bottle, Some(4));
        assert_eq!(s.stack_at(bottle), None);
        assert_eq!(s.session.inventory.get(4), Some(water));
        assert!(brewed(s));
        let saved = advancement::Progress::deserialize(&s.session.advancements.serialize());
        assert!(saved.is_done(advancement::by_key("nether/brew_potion").unwrap()));
    });
}

#[test]
fn brewing_number_key_displaces_a_potion_when_only_one_bottle_fits() {
    brewing_screen(|s, bottle, water| {
        s.session.inventory.slots.fill(Some(Stack::new(Block::STONE, 64)));
        s.session.inventory.slots[4] = Some(Stack::new(Item::GLASS_BOTTLE, 2));
        s.swap_slot(bottle, Some(4));
        let glass = Some(Stack::new(Item::GLASS_BOTTLE, 1));
        assert_eq!(s.stack_at(bottle), glass);
        assert_eq!(s.session.inventory.get(4), glass);
        assert_eq!(s.entities.items.len(), 1);
        assert_eq!(s.entities.items[0].stack, water);
        assert!(brewed(s));
    });
}

#[test]
fn brewing_an_occupied_cursor_exchange_is_not_a_slot_take() {
    brewing_screen(|s, bottle, water| {
        let empty = Stack::new(Item::GLASS_BOTTLE, 1);
        s.session.inventory.cursor = Some(empty);
        s.click_slot(bottle, false);
        assert_eq!(s.stack_at(bottle), Some(empty));
        assert_eq!(s.session.inventory.cursor, Some(water));
        // AbstractContainerMenu uses setByPlayer here, without Slot.onTake.
        assert!(!brewed(s));
    });
}

#[test]
fn brewing_offhand_swaps_take_even_an_identical_potion() {
    for replacement in [None, Some(Item::GLASS_BOTTLE), Some(Item::potion(Potion::WATER))] {
        brewing_screen(|s, bottle, water| {
            let hand = replacement.map(|item| Stack::new(item, 1));
            s.session.inventory.offhand = hand;
            s.swap_slot(bottle, None);
            assert_eq!(s.stack_at(bottle), hand);
            assert_eq!(s.session.inventory.offhand, Some(water));
            assert!(brewed(s), "offhand was {hand:?}");
        });
    }
}

#[test]
fn brewing_drop_key_credits_only_a_successful_throw() {
    use crate::app::mods::tests::{Folder, support::recorder};
    use voxelcraft::mods::{Installed, Mods, Side, WorldInfo};

    let folder = Folder::new("brewing-drop");
    let events = serde_json::json!({"events": ["before.item.dropped"]});
    folder.add("refuser", &recorder(events, r#"{"cancel":true}"#));
    let veto = Mods::start(&Installed::load(&folder.0.join("mods")), Side::Server, WorldInfo::default());
    let healing = Potion::from_id("healing").unwrap();
    for (whole, potion) in
        [(false, Stack::new(Item::splash_potion(healing), 1)), (true, Stack::lingering_potion(healing))]
    {
        brewing_screen(|s, bottle, _| {
            s.world.brewing_stand_mut(POS).unwrap().bottles[1] = Some(potion);
            s.session.mods = veto.clone();
            s.throw_slot(bottle, whole);
            assert_eq!(s.stack_at(bottle), Some(potion));
            assert!(s.entities.items.is_empty());
            assert!(!brewed(s));

            s.session.mods = Mods::none();
            s.throw_slot(bottle, whole);
            assert_eq!(s.stack_at(bottle), None);
            assert_eq!(s.entities.items.len(), 1);
            assert_eq!(s.entities.items[0].stack, potion);
            assert!(brewed(s));
        });
    }
}

#[test]
fn brewing_double_click_credits_only_a_bottle_it_collects() {
    brewing_screen(|s, bottle, water| {
        let empty = SlotRef::Inventory(9);
        s.session.inventory.cursor = Some(water);
        s.pickup_all(empty, false);
        assert_eq!(s.stack_at(bottle), Some(water));
        assert!(!brewed(s), "an ordinary potion already fills the cursor");

        let stackable = water.with_own("max_stack_size", Some(&serde_json::json!(16))).unwrap();
        s.session.inventory.cursor = Some(stackable);
        s.world.brewing_stand_mut(POS).unwrap().bottles[1] = Some(stackable);
        s.pickup_all(empty, false);
        assert_eq!(s.session.inventory.cursor, Some(Stack { count: 2, ..stackable }));
        assert_eq!(s.stack_at(bottle), None);
        assert!(brewed(s));
    });

    // Shift double-click quick-moves each matching bottle separately.
    brewing_screen(|s, bottle, water| {
        s.world.brewing_stand_mut(POS).unwrap().bottles[0] = Some(water);
        s.move_all(bottle, water);
        assert_eq!(s.world.brewing_stand(POS).unwrap().bottles, [None; 3]);
        assert_eq!(s.session.inventory.slots[7..9], [Some(water); 2]);
        assert!(brewed(s));
    });
}

#[test]
fn brewing_failed_transfers_placement_and_empty_bottles_give_no_credit() {
    brewing_screen(|s, bottle, water| {
        let stone = Stack::new(Block::STONE, 64);
        s.session.inventory.slots.fill(Some(stone));
        s.swap_slot(bottle, Some(4));
        s.quick_move(bottle);
        s.session.inventory.cursor = Some(stone);
        s.throw_slot(bottle, false);
        assert_eq!(s.stack_at(bottle), Some(water));
        assert!(s.entities.items.is_empty());
        assert!(!brewed(s));

        s.session.inventory.cursor = None;
        s.session.inventory.slots[4] = Some(water);
        s.throw_slot(SlotRef::Inventory(4), false);
        let empty = SlotRef::BrewBottle(0);
        s.session.inventory.slots[4] = Some(Stack::new(Item::GLASS_BOTTLE, 1));
        s.swap_slot(empty, Some(4));
        s.throw_slot(empty, true);
        s.session.inventory.slots[4] = Some(water);
        s.swap_slot(empty, Some(4));
        assert_eq!(s.stack_at(empty), Some(water));
        assert!(!brewed(s));
        s.click_slot(empty, false);
        assert_eq!(s.session.inventory.cursor, Some(water));
        assert!(brewed(s));
    });
}

#[test]
fn partial_furnace_takes_still_count_only_the_removed_items() {
    use voxelcraft::session::stats::Type;
    let mut host = PlayerSession::new(PlayerId::HOST, FEET);
    screen(&mut host, Container::Furnace(POS), Block::FURNACE, |s| {
        s.world.furnace_mut(POS).unwrap().output = Some(Stack::new(Item::IRON_INGOT, 3));
        let iron = Type::Crafted.find("iron_ingot").unwrap();
        s.throw_slot(SlotRef::FurnaceOutput, false);
        assert_eq!(s.session.stats.counted(Type::Crafted, iron), 1);
        s.swap_slot(SlotRef::FurnaceOutput, Some(4));
        assert_eq!(s.session.inventory.get(4), Some(Stack::new(Item::IRON_INGOT, 2)));
        assert_eq!(s.session.stats.counted(Type::Crafted, iron), 3);
    });
}

#[test]
fn result_codes_and_controller_actions_only_name_slots_on_their_menu() {
    for (tab, row, col, code) in [
        (Tab::Anvil(POS), 0, 2, 522),
        (Tab::Grindstone(POS), 0, 2, 522),
        (Tab::Smithing(POS), 0, 3, 533),
        (Tab::Trading(19), 2, 2, 572),
    ] {
        let mut menu = Menu::Items { tab, col, row };
        let slot = decode_slot(code, tab.container(), GameMode::Survival, 2).unwrap();
        assert_eq!(encode_slot(slot), Some(code));
        assert_eq!(menu.press(Nav::A, Default::default()), Action::Click(Slot::Ref(slot), false));
        assert_eq!(menu.press(Nav::Y, Default::default()), Action::QuickMove(Slot::Ref(slot)));
        for other in [522, 533, 572].into_iter().filter(|&s| s != code) {
            assert!(decode_slot(other, tab.container(), GameMode::Survival, 2).is_none());
        }
    }
}

#[test]
fn guest_and_controller_take_only_their_own_results_once() {
    let mut players = Agents::default();
    for name in ["Guest", "Seat"] {
        players.insert(name.into(), Agent::new(FEET));
    }
    let guest = &mut players.players.get_mut("Guest").unwrap().agent.session;
    guest.vitals.xp.add_levels(9);
    guest.inventory.slots[0] = Some(Stack::new(Item::STICK, 4));
    let anvil = Container::Anvil(POS);
    screen(guest, anvil, Block::CHIPPED_ANVIL, |s| {
        let decode = |n| decode_slot(n, anvil, GameMode::Survival, 2).unwrap();
        s.quick_move(decode(0));
        assert!(s.session.set_anvil_name("Old name"));
        s.swap_slot(decode(520), Some(0));
        s.swap_slot(decode(520), Some(0));
        s.click_slot(decode(522), false);
        assert_eq!(s.session.inventory.cursor, None, "reinserting the same stack resets its name box");
        assert_eq!(s.session.vitals.xp.level, 9);
        assert!(s.session.set_anvil_name("Rod"));
        let result = Stack::new(Item::STICK, 4).with_name("Rod").unwrap();
        s.session.inventory.cursor = Some(Stack { count: 61, ..result });
        s.click_slot(decode(522), false);
        assert_eq!(s.session.vitals.xp.level, 9);
        assert_eq!(s.session.work[0], Some(Stack::new(Item::STICK, 4)));
        s.session.inventory.cursor = Some(Stack { count: 60, ..result });
        s.click_slot(decode(522), true);
        s.click_slot(decode(522), false);
        assert_eq!(s.session.inventory.cursor, Some(Stack { count: 64, ..result }));
        assert_eq!(s.session.vitals.xp.level, 8);
        assert_eq!(s.session.work, [None; 3]);
    });

    let seat = &mut players.players.get_mut("Seat").unwrap().agent.session;
    assert_eq!(seat.inventory.cursor, None);
    assert_eq!(seat.vitals.xp.level, 0);
    let tab = Tab::Smithing(POS);
    screen(seat, tab.container(), Block::SMITHING_TABLE, |s| {
        let base = Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Diamond), 1);
        s.session.inventory.slots[..3].copy_from_slice(&[
            Some(Stack::new(Item::NETHERITE_UPGRADE, 2)),
            Some(base),
            Some(Stack::new(Item::NETHERITE_INGOT, 3)),
        ]);
        for i in 0..3 {
            s.quick_move(SlotRef::Inventory(i));
        }
        let mut menu = Menu::Items { tab, row: 0, col: 3 };
        let Action::QuickMove(Slot::Ref(slot)) = menu.press(Nav::Y, Default::default()) else { panic!() };
        s.quick_move(slot);
        s.quick_move(slot);
        let result = Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Netherite), 1);
        assert_eq!(s.session.inventory.get(8), Some(result));
        assert_eq!(s.session.inventory.slots.iter().flatten().count(), 1);
        assert_eq!(
            s.session.work,
            [Some(Stack::new(Item::NETHERITE_UPGRADE, 1)), None, Some(Stack::new(Item::NETHERITE_INGOT, 2))]
        );
    });
    let guest = &players.players["Guest"].agent.session;
    assert_ne!(guest.id, players.players["Seat"].id);
    assert_eq!(guest.inventory.cursor.unwrap().display_name(), "Rod");
    assert_eq!(guest.vitals.xp.level, 8);

    // The real profile writer saves each player's cursor and work slots
    // with that player's inventory, without changing a live screen.
    let mut restored = Agents::default();
    restored.restore(&players.serialize("overworld"), "overworld", FEET);
    for name in ["Guest", "Seat"] {
        let session = &players.players[name].agent.session;
        let saved = &restored.offline[name];
        assert_eq!(saved["id"], session.id.0);
        assert_eq!(Experience::parse(saved["xp"].as_str().unwrap()), Some(session.vitals.xp));
        let inv = Inventory::deserialize(saved["inventory"].as_str().unwrap()).unwrap();
        if name == "Guest" {
            assert_eq!(inv.get(0), guest.inventory.cursor);
            assert_eq!(inv.slots.iter().flatten().count(), 1);
        } else {
            assert_eq!(inv.get(8), session.inventory.get(8));
            assert_eq!(inv.get(0), session.work[0]);
            assert_eq!(inv.get(1), session.work[2]);
            assert_eq!(inv.slots.iter().flatten().count(), 3);
        }
    }
}

#[test]
fn wrong_inputs_stale_blocks_and_full_inventories_cannot_bypass_screen_checks() {
    let mut host = PlayerSession::new(PlayerId::HOST, FEET);
    screen(&mut host, Container::Grindstone(POS), Block::GRINDSTONE, |s| {
        let book = Stack::new(Item::ENCHANTED_BOOK, 1);
        s.session.inventory.cursor = Some(book);
        s.click_slot(SlotRef::AnvilLeft, false);
        assert!(!s.drag_accepts(SlotRef::AnvilLeft, Drag::Even, 0));
        assert_eq!(s.session.inventory.cursor, Some(book));
        s.session.inventory.cursor = None;
        s.session.inventory.slots[0] = Some(book);
        s.swap_slot(SlotRef::AnvilRight, Some(0));
        assert_eq!(s.session.work, [None; 3]);
        let enchanted = Stack { enchants: Enchants::NONE.with(Enchantment::Sharpness, 1), ..book };
        s.session.inventory.cursor = Some(enchanted);
        s.click_slot(SlotRef::AnvilRight, false);
        s.session.inventory.slots.fill(Some(Stack::new(Block::STONE, 64)));
        s.quick_move(SlotRef::AnvilResult);
        assert_eq!(s.session.work[1], Some(enchanted));
        assert!(s.entities.orbs.is_empty());
        s.world.set_block(POS, Block::AIR);
        s.session.inventory.slots[3] = None;
        s.swap_slot(SlotRef::AnvilResult, Some(3));
        s.click_slot(SlotRef::AnvilRight, false);
        s.throw_slot(SlotRef::AnvilResult, true);
        assert!(s.entities.items.is_empty() && s.entities.orbs.is_empty());
        assert_eq!(s.session.work[1], Some(enchanted));
        s.world.set_block(POS, Block::GRINDSTONE);
        s.swap_slot(SlotRef::AnvilResult, Some(3));
        assert_eq!(s.session.inventory.get(3), Some(Stack::new(Item::BOOK, 1)));
        assert_eq!(s.session.work[1], None);
        assert_eq!(s.entities.orbs.len(), 1);
        assert_eq!(s.entities.orbs[0].value, 1);
    });
}
