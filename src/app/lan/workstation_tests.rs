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
    agent::Agent,
    crafting::Grid,
    enchant::{Enchantment, Enchants},
    entity::{Entities, PlayerId},
    inventory::{Inventory, Stack, clicks::Drag},
    item::{Item, Tier, ToolKind},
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
