//! Operator Utilities through the controller inventory, including changes
//! between drawing a cell and acting on it.

use super::*;
use crate::app::pad_menu::Slot as PadSlot;
use crate::render::ui::Ui;
use voxelcraft::creative;

const SEAT: &str = "Player2";

fn creative_seat(test: &str) -> Couch {
    let mut c = Couch::new(test);
    c.allow_commands = true;
    c.agents.cheats = true;
    c.settings.operator_items_tab = true;
    c.session.set_mode(GameMode::Survival);
    // No tick to refresh the agent's Creative flag or session's operator flag.
    c.session().set_mode(GameMode::Creative);
    c.session().operator = false;
    c
}

fn tab(id: &str) -> Tab {
    Tab::Palette(creative::catalogue().index(id).unwrap() as u8)
}

/// Backwards from Inventory through Saved Hotbars to the last category.
fn last_category(c: &mut Couch) {
    c.pads.show(SEAT, Menu::items(Tab::Inventory));
    c.press(Nav::Lb);
    assert_eq!(c.menu(), Some(Menu::items(tab("hotbar"))));
    c.press(Nav::Lb);
}

/// The light sprites actually drawn in a minimum-size controller view.
fn drawn_lights(c: &Couch) -> Vec<u16> {
    use crate::world::technical_blocks::t::LIGHT;
    let mut ui = Ui::with_scale(320., 180., 1.);
    c.pad_menu_ui(&mut ui, SEAT, c.pad_menu(SEAT).unwrap());
    ui.verts
        .chunks_exact(6)
        .map(|q| q[0].layer as u16)
        .filter(|id| (LIGHT..LIGHT + 16).contains(id))
        .map(|id| id - LIGHT)
        .collect()
}

#[test]
fn a_creative_seat_sees_and_picks_the_map_making_stacks_in_reference_order() {
    let mut c = creative_seat("operator-picks");
    let other = c.join_pad(None).unwrap();
    c.pads.show(&other, Menu::items(Tab::Inventory));
    c.pad_nav(&other, Nav::Lb);
    assert_eq!(c.pad_menu(&other), Some(Menu::items(Tab::Crafting)), "the other seat is in Survival");
    last_category(&mut c);
    assert_eq!(c.menu(), Some(Menu::items(tab("op_blocks"))));
    assert_eq!(drawn_lights(&c), (0..=15).rev().collect::<Vec<_>>());

    // The four command block items come first. The test blocks are out
    // of scope, so the lights start on the second row.
    for _ in 0..3 {
        c.press(Nav::Right);
    }
    let blocks = [Block::JIGSAW, Block::STRUCTURE_BLOCK, Block::STRUCTURE_VOID, Block::BARRIER];
    for item in blocks.map(Item::from_block).into_iter().chain([Item::DEBUG_STICK]) {
        c.press(Nav::Right);
        c.press(Nav::A);
        assert_eq!(c.session().inventory.cursor, Some(Stack::new(item, 1)));
        c.press(Nav::X);
        assert_eq!(c.session().inventory.cursor, None);
    }
    c.press(Nav::Down);
    c.press(Nav::Y);
    let lamp = c.session().inventory.cursor.take().unwrap();
    assert_eq!((lamp.item, lamp.count), (Item::from_block(Block::LIGHT), 64));
    assert_eq!(lamp.apply_block_state(Block::LIGHT).light_level(), Some(7));
    c.pad_slot_key(SEAT, SlotKey::SwapOffhand);
    c.pad_slot_key(SEAT, SlotKey::Clone);
    assert_eq!(c.session().inventory.offhand, Some(lamp));
    assert_eq!(c.session().inventory.cursor, Some(lamp));
    assert!(c.session.inventory.offhand.is_none() && c.session.inventory.cursor.is_none());
    assert!(c.agents.players[&other].agent.session.inventory.offhand.is_none());
    c.press(Nav::Rb);
    assert_eq!(c.menu(), Some(Menu::items(tab("hotbar"))));

    // Turn off the tab with a throw still held. Once it has disappeared,
    // neither the release nor re-enabling the tab should restore that pick.
    c.press(Nav::Lb);
    c.pads.seats[0].throw_since = Some(Instant::now());
    c.settings.operator_items_tab = false;
    c.drive_pads(0.05);
    assert!(c.pads.seats[0].throw_since.is_none());
    c.settings.operator_items_tab = true;
    assert_eq!(c.pad_menu(SEAT), Some(Menu::items(tab("building_blocks"))));
    assert_eq!(c.session().inventory.offhand, Some(lamp));
    assert_eq!(c.session().inventory.cursor, Some(lamp));
}

#[test]
fn a_hidden_operator_tab_loses_focus_and_cannot_supply_a_pending_pick() {
    let mut c = creative_seat("operator-revocation");
    c.session.set_mode(GameMode::Creative);
    c.sync_operators();
    last_category(&mut c);
    c.press(Nav::Down);
    let op = tab("op_blocks");
    let stale = Menu::Items { tab: op, col: 0, row: 1 };
    let default = Menu::items(tab("building_blocks"));
    assert_eq!(c.menu(), Some(stale));
    let mut pressed = stale;
    let pending = pressed.press(Nav::Y, c.pad_lists(SEAT, op));
    assert_eq!(pending, Action::QuickMove(PadSlot::Palette(9)));
    c.settings.operator_items_tab = false;
    assert_eq!(c.pad_menu(SEAT), Some(default));
    assert!(drawn_lights(&c).is_empty());
    assert!(c.apply_menu(0, SEAT, &mut pressed, pending));
    assert_eq!(c.session().inventory.cursor, None);
    c.press(Nav::A);
    assert_eq!(c.menu(), Some(default));
    assert_eq!(c.session().inventory.cursor, None, "the replacement cell wasn't clicked");
    last_category(&mut c);
    assert_eq!(c.menu(), Some(Menu::items(tab("spawn_eggs"))));

    c.settings.operator_items_tab = true;
    c.press(Nav::Rb);
    assert_eq!(c.menu(), Some(Menu::items(op)));
    c.press(Nav::Down);
    c.agents.cheats = false;
    assert!(c.session.can_use_game_master_blocks(), "the host still has access");
    assert!(!c.game_master_now(SEAT));
    assert!(c.session().operator, "the last tick still says operator");
    assert_eq!(stale.slot(c.pad_lists(SEAT, op)), None);
    assert_eq!(c.pad_slot_ref(SEAT, op, PadSlot::Palette(9)), None);
    assert_eq!(c.pad_slot_stack(SEAT, op, PadSlot::Palette(9)), None);
    for key in [SlotKey::SwapHotbar, SlotKey::SwapOffhand, SlotKey::Clone, SlotKey::Throw { whole: true }] {
        c.pads.show(SEAT, stale);
        c.pad_slot_key(SEAT, key);
        assert_eq!(c.menu(), Some(default));
    }
    let inv = &c.session().inventory;
    assert!(inv.slots.iter().all(Option::is_none) && inv.offhand.is_none() && inv.cursor.is_none());
    assert!(c.mobs.entities.items.is_empty());
    last_category(&mut c);
    assert_eq!(c.menu(), Some(Menu::items(tab("spawn_eggs"))));
    c.settings.operator_items_tab = false;
    c.sync_operators();
}

#[test]
fn leaving_creative_cancels_a_saved_hotbar_load_even_before_the_tick() {
    let mut c = creative_seat("operator-hotbar");
    c.agents.players.get_mut(SEAT).unwrap().agent.set_mode(GameMode::Creative);
    c.hotbars.rows[0][0] = Some(Stack::new(Item::DIAMOND, 3));
    let saved = tab("hotbar");
    c.pads.show(SEAT, Menu::items(Tab::Inventory));
    c.press(Nav::Lb);
    assert_eq!(c.menu(), Some(Menu::items(saved)));
    c.press(Nav::Y);
    assert_eq!(c.session().inventory.slots[0], Some(Stack::new(Item::DIAMOND, 3)));
    c.session().inventory.slots[0] = None;
    c.session().set_mode(GameMode::Adventure);
    assert!(c.agents.players[SEAT].agent.creative, "cached mode has not caught up");
    c.press(Nav::Y);
    assert_eq!(c.menu(), Some(Menu::items(Tab::Inventory)));
    assert!(c.session().inventory.slots[0].is_none());
    c.press(Nav::Lb);
    assert_eq!(c.menu(), Some(Menu::items(Tab::Crafting)));
}

#[test]
fn the_palette_follows_the_seats_level_and_its_picks_survive_restart() {
    let mut c = creative_seat("operator-away");
    let id = c.id;
    let i = c.open_level(Dimension::Nether);
    c.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
    c.command_travel(vec![(id, Dimension::Nether, DVec3::new(4.5, 64., 6.5))]);
    c.resolve_player_trips();
    assert!(!c.agents.players.contains_key(SEAT));
    last_category(&mut c);
    assert_eq!(c.pad_menu(SEAT), Some(Menu::items(tab("op_blocks"))));
    c.press(Nav::Down);
    c.press(Nav::Right);
    c.pad_slot_key(SEAT, SlotKey::SwapHotbar);
    let lamp = c.session().inventory.slots[0].unwrap();
    assert_eq!(lamp.apply_block_state(Block::LIGHT).light_level(), Some(14));
    assert!(c.session.inventory.slots[0].is_none());

    // A mode change with no menu presses must leave the hidden tab.
    c.session().set_mode(GameMode::Survival);
    assert_eq!(c.pad_menu(SEAT), Some(Menu::items(Tab::Inventory)));
    c.with_player_level(SEAT, |g| g.drive_pads(0.05)).unwrap();
    assert_eq!(c.menu(), Some(Menu::items(Tab::Inventory)));
    c.press(Nav::B);
    c.save();
    assert_eq!(c.save_error, None);
    c.game = None;
    let mut game = crate::app::server::tests::start_test_server(&c.dir);
    game.server = None;
    game.lan.profile = "Host".into();
    c.game = Some(game);
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    assert_eq!(c.session().inventory.slots[0], Some(lamp));
}
