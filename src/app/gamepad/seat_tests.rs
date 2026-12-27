//! v1.13 Track 4: a controller player's mod menus and dialogs in their own
//! view, driven by menu presses as a controller's.

use serde_json::json;
use voxelcraft::commands::dialog::Shown;
use voxelcraft::entity::PlayerId;
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::menus::{Click, MenuSpec, Rule, Slot, What};

use super::super::dialogs::Answer;
use super::*;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::World;
use crate::world::block::Block;
use crate::world::terrain::{Dimension, Generator};

mod operator;
mod spears;
mod travel;

/// A desktop world with one controller player.
struct Couch {
    game: Option<Game>,
    dir: std::path::PathBuf,
    name: String,
    id: PlayerId,
}

impl Drop for Couch {
    fn drop(&mut self) {
        self.game = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl std::ops::Deref for Couch {
    type Target = Game;
    fn deref(&self) -> &Game {
        self.game.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for Couch {
    fn deref_mut(&mut self) -> &mut Game {
        self.game.as_mut().unwrap()
    }
}

impl Couch {
    fn new(test: &str) -> Self {
        let (mut game, dir) = crate::app::server::tests::open_test_server(&format!("couch-{test}"));
        game.server = None;
        game.lan.profile = "Host".into();
        game.virtual_pad("none");
        let name = game.pads.seats[0].name.clone();
        let bot = game.agents.players.get_mut(&name).unwrap();
        bot.agent.session.inventory = Default::default();
        let id = bot.id;
        Self { game: Some(game), dir, name, id }
    }

    fn press(&mut self, nav: Nav) -> bool {
        let name = self.name.clone();
        let left = self.pad_nav(&name, nav);
        // The button comes up again.
        self.pad_drag_end(&name);
        self.pad_screens_frame();
        left
    }

    fn show(&mut self, player: PlayerId, dialog: serde_json::Value) {
        let shown = Shown::from_lan(&json!({"inline": dialog}), &self.dialogs.registry);
        self.show_dialog_to(player, Some(shown.expect("a dialog")));
        self.pad_screens_frame();
    }

    /// Moves the seat's focus to widget `to` of its screen.
    fn focus(&mut self, to: usize) {
        let size = self.view_ui_size(&self.name).unwrap();
        for _ in 0..40 {
            let (shape, at) = self.pads.seats[0].screens.peek(self, size);
            let nav = match at {
                Some(i) if i == to => return,
                None => Nav::Down,
                Some(i) => {
                    let ([x, y, ..], [tx, ty, ..]) = (shape.slots[i].rect, shape.slots[to].rect);
                    match () {
                        _ if ty > y => Nav::Down,
                        _ if ty < y => Nav::Up,
                        _ if tx > x => Nav::Right,
                        _ => Nav::Left,
                    }
                }
            };
            self.press(nav);
        }
        panic!("widget {to} can't be reached");
    }

    /// Moves to widget `i` and presses it. Whether the player left.
    fn activate(&mut self, i: usize) -> bool {
        self.focus(i);
        self.press(Nav::A)
    }

    fn widgets(&self) -> usize {
        let size = self.view_ui_size(&self.name).unwrap();
        self.pads.seats[0].screens.peek(self, size).0.slots.len()
    }

    fn menu(&self) -> Option<Menu> {
        self.pads.seats[0].menu
    }

    fn session(&mut self) -> &mut PlayerSession {
        let id = self.id;
        &mut self.bot_anywhere_mut(id).unwrap().agent.session
    }
}

/// Two boxes, a button that sends them and one that runs a command.
fn form() -> serde_json::Value {
    json!({
        "type": "minecraft:multi_action",
        "title": "Shop",
        "inputs": [
            {"type": "minecraft:text", "key": "name", "label": "Name"},
            {"type": "minecraft:text", "key": "note", "label": "Note", "multiline": {}},
        ],
        "columns": 1,
        "actions": [
            {"label": "Send", "action": {"type": "dynamic/custom", "id": "mypack:form", "additions": {"shop": "main"}}},
            {"label": "Fly", "action": {"type": "run_command", "command": "/gamemode creative"}},
        ],
    })
}

fn notice(id: &str) -> serde_json::Value {
    let action = json!({"label": "OK", "action": {"type": "custom", "id": id}});
    json!({"type": "minecraft:notice", "title": "News", "action": action})
}

#[test]
fn controller_and_cli_players_sign_their_own_books() {
    use crate::app::server::tests::cli_request;
    use voxelcraft::content::books;
    use voxelcraft::session::books::OFFHAND_SLOT;

    let mut c = Couch::new("book-authors");
    let quill = Stack::new(books::WRITABLE_BOOK, 1);
    let full = format!("A {}", "é".repeat(19 * (books::PAGE_LINES - 1)));
    c.session().inventory.offhand = books::edit(quill, std::slice::from_ref(&full));
    c.pad_open_book(0, OFFHAND_SLOT);
    for press in [Nav::A, Nav::Start, Nav::A, Nav::Start] {
        c.press(press);
    }
    assert!(c.menu().is_none());
    let pad_book = books::written(&c.session().inventory.offhand.unwrap()).unwrap();
    assert_eq!(pad_book.author, c.name);
    assert_eq!(pad_book.title, "1");
    assert_eq!(pad_book.pages, [full], "a controller cannot type past the last line either");

    c.find_agent("Agent").unwrap();
    let agent = &mut c.agents.players.get_mut("Agent").unwrap().agent;
    agent.session.inventory.slots[agent.selected] = Some(quill);
    let reply = cli_request(&mut c, r#"book sign "Player2" ["雪"]"#);
    assert_eq!(reply["ok"], true, "{reply}");
    let agent = &c.agents.players["Agent"].agent;
    let cli_book = books::written(&agent.session.inventory.get(agent.selected).unwrap()).unwrap();
    assert_eq!((cli_book.author.as_str(), cli_book.title.as_str()), ("Agent", "Player2"));
    assert_eq!(cli_book.pages, ["雪"]);
}

#[test]
fn a_seats_dialog_is_in_its_view_and_answered_as_that_player() {
    let mut c = Couch::new("dialog");
    c.show(c.id, form());
    assert_eq!(c.menu(), Some(Menu::Screens));
    assert!(!c.game.as_ref().unwrap().menu.is_open(), "the host's screen is their own");
    // A box takes the on-screen keyboard: 1, then 2, erased.
    c.activate(0);
    assert!(matches!(c.menu(), Some(Menu::Keys { .. })));
    for nav in [Nav::A, Nav::Right, Nav::A, Nav::X, Nav::Rb, Nav::B] {
        c.press(nav);
    }
    assert_eq!(c.menu(), Some(Menu::Screens));
    // The box of several lines takes a new line too.
    c.activate(1);
    for nav in [Nav::A, Nav::Rb, Nav::A, Nav::B] {
        c.press(nav);
    }
    // Meanwhile the host has another, which nothing of the seat's touches.
    c.show(PlayerId::HOST, notice("mypack:host"));
    assert!(c.game.as_ref().unwrap().menu.top_is_dialog());
    assert_eq!(c.take_dialog_answers(), []);
    c.activate(2);
    let payload = json!({"name": "1", "note": "1\n1", "shop": "main"});
    let answer = Answer { player: c.id, dialog: None, id: "mypack:form".into(), payload: Some(payload) };
    assert_eq!(c.take_dialog_answers(), [answer]);
    assert_eq!(c.take_dialog_answers(), [], "taken once");
    assert_eq!(c.menu(), None, "back to play");
    assert!(c.game.as_ref().unwrap().menu.top_is_dialog());

    // `/dialog`, from the console, does the same.
    let line = format!("dialog show {} {}", c.name, notice("mypack:news"));
    c.run_console_command(&line);
    c.pad_screens_frame();
    assert_eq!(c.menu(), Some(Menu::Screens));
    c.activate(0);
    let answers = c.take_dialog_answers();
    assert_eq!((answers.len(), answers[0].player, answers[0].id.as_str()), (1, c.id, "mypack:news"));
}

#[test]
fn a_seats_dialog_goes_over_what_is_open_and_back_to_it() {
    let mut c = Couch::new("dialog-over");
    let id = c.id;
    // Over the pause menu, which it goes back to.
    c.pads.seats[0].open(Menu::Pause { choice: 0 });
    c.show(id, notice("mypack:a"));
    assert_eq!(c.menu(), Some(Menu::Screens));
    c.press(Nav::B);
    assert_eq!(c.menu(), Some(Menu::Pause { choice: 0 }));
    // In place of a container, whose items go back.
    c.pads.seats[0].open(Menu::items(Tab::Inventory));
    c.session().inventory.cursor = Some(Stack::new(Item::DIAMOND, 3));
    c.show(id, notice("mypack:b"));
    let inventory = c.session().inventory.clone();
    assert_eq!((inventory.cursor, inventory.slots[0]), (None, Some(Stack::new(Item::DIAMOND, 3))));
    // Another takes its place; clearing closes it, and closes nothing else.
    c.show(id, form());
    assert_eq!(c.pads.seats[0].screens.depth(), 1);
    assert_eq!(c.widgets(), 5);
    c.show_dialog_to(id, None);
    c.pad_screens_frame();
    assert_eq!(c.menu(), None);
    c.pads.seats[0].open(Menu::Pause { choice: 0 });
    c.show_dialog_to(id, None);
    c.pad_screens_frame();
    assert_eq!(c.menu(), Some(Menu::Pause { choice: 0 }));
    // The dead see theirs once they are back.
    c.pads.seats[0].menu = None;
    let name = c.name.clone();
    c.run_console_command(&format!("kill {name}"));
    c.drive_pads(0.05);
    assert!(matches!(c.menu(), Some(Menu::Death { .. })));
    c.show(id, notice("mypack:c"));
    assert!(matches!(c.menu(), Some(Menu::Death { .. })));
    c.client_ticks += 40;
    c.press(Nav::A);
    c.drive_pads(0.05);
    c.pad_screens_frame();
    assert_eq!(c.menu(), Some(Menu::Screens));
}

#[test]
fn a_seats_dialog_runs_its_commands_as_that_player() {
    let mut c = Couch::new("dialog-commands");
    let id = c.id;
    let modes = |c: &mut Couch| (c.session().mode, c.game.as_ref().unwrap().session.mode);
    let before = modes(&mut c);
    assert_ne!(before.0, GameMode::Creative);
    c.allow_commands = true;
    // Without the right to, the warning's Yes changes nothing.
    for (cheats, after) in [(false, before.0), (true, GameMode::Creative)] {
        c.agents.cheats = cheats;
        c.show(id, form());
        c.activate(3);
        assert_eq!(modes(&mut c), before, "it asks first");
        c.activate(0);
        assert_eq!(modes(&mut c), (after, before.1), "cheats {cheats}");
        assert_eq!(c.menu(), None);
    }
    // A signed one has no chat screen to go to: it runs once confirmed.
    c.console.lines.clear();
    let say = json!({"label": "Hi", "action": {"type": "run_command", "command": "say hello all"}});
    c.show(id, json!({"type": "minecraft:notice", "title": "Say", "action": say}));
    c.activate(0);
    c.activate(0);
    let said = format!("{:?}", c.console.lines);
    assert!(said.contains("hello all") && said.contains(&c.name), "{said}");

    // The warning's first button takes the seat out, and only the seat.
    c.show(id, notice("mypack:last"));
    c.activate(1);
    assert!(c.activate(0), "left");
    assert!(c.pads.seats.is_empty());
    assert!(!c.agents.players[&c.name].active);
    assert_eq!(c.take_dialog_answers(), []);
}

#[test]
fn waiting_answers_are_bounded() {
    let mut c = Couch::new("dialog-answers");
    for i in 0..300 {
        c.received_custom_action(None, format!("mypack:{i}"), None);
    }
    c.received_custom_action(Some("Nobody"), "mypack:ghost".into(), None);
    let answers = c.take_dialog_answers();
    assert_eq!(answers.len(), 256);
    assert_eq!((answers[0].id.as_str(), answers[255].id.as_str()), ("mypack:44", "mypack:299"));
    assert!(answers.iter().all(|a| a.player == PlayerId::HOST));
}

#[test]
fn a_controller_works_a_mod_menu() {
    let mut c = Couch::new("menu");
    let id = c.id;
    let arrows = Stack::new(Item::ARROW, 10);
    let slots = vec![
        Slot::new(Rule::Normal, arrows),
        Slot::new(Rule::Button, arrows),
        Slot::new(Rule::Locked, arrows),
        Slot::default(),
    ];
    let spec = MenuSpec { owner: "shop".into(), name: "main".into(), rows: 2, slots, ..Default::default() };
    let menu = c.mod_menus.create(spec).unwrap();
    c.open_mod_menu(id, menu).unwrap();
    assert_eq!(c.menu(), Some(Menu::Items { tab: Tab::Mod(menu), col: 0, row: 0 }));
    let cursor = |c: &mut Couch| c.session().inventory.cursor;
    c.press(Nav::A);
    assert_eq!(cursor(&mut c), Some(arrows));
    // The button with each press, then the locked slot: nothing moves.
    c.press(Nav::Right);
    for nav in [Nav::A, Nav::X, Nav::Y] {
        c.press(nav);
    }
    c.press(Nav::Right);
    for nav in [Nav::A, Nav::X, Nav::Y] {
        c.press(nav);
    }
    assert_eq!(cursor(&mut c), Some(arrows));
    let clicked = |button, click| What::Clicked { slot: 1, button, click };
    let events: Vec<_> = c.mod_menus.take_events().into_iter().map(|e| (e.player, e.what)).collect();
    let expected = [clicked(0, Click::Pickup), clicked(1, Click::Pickup), clicked(0, Click::QuickMove)];
    assert_eq!(events, expected.map(|what| (id, what)));
    // One arrow into the free slot by X; two rows down, the inventory.
    c.press(Nav::Right);
    c.press(Nav::X);
    assert_eq!(c.session().mod_menu().unwrap().stack(3), Some(Stack::new(Item::ARROW, 1)));
    c.press(Nav::Down);
    c.press(Nav::Down);
    c.press(Nav::A);
    let inventory = c.session().inventory.clone();
    assert_eq!((inventory.cursor, inventory.slots[12]), (None, Some(Stack::new(Item::ARROW, 9))));
    // Its owner closes it: the last arrow goes back to the player.
    c.mod_menus.close(menu, None).unwrap();
    c.drive_pads(0.05);
    assert_eq!(c.menu(), None);
    let arrows: u8 = c.session().inventory.slots.iter().flatten().map(|s| s.count).sum();
    assert_eq!(arrows, 10);
    assert_eq!(c.mod_menus.take_events().len(), 1);
}

/// v1.14: what the seat uses, and where it stands.
const CELL: glam::IVec3 = glam::IVec3::new(4, 64, 4);

/// Puts the seat before `block` on flat stone.
fn stand_before(c: &mut Couch, dimension: Dimension, block: Block) {
    let generator = std::sync::Arc::new(Generator::for_dimension(1, dimension));
    c.world = World::new_headless(generator, Default::default(), 4);
    c.dimension = dimension;
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        c.world.load_test_column(glam::IVec2::new(x, z), 63);
    }
    assert!(c.world.set_block(CELL, block));
    let s = c.session();
    s.mode = GameMode::Survival;
    s.player.pos = glam::DVec3::new(4.5, 64.0, 6.5);
    let to = (CELL.as_dvec3() + glam::DVec3::splat(0.5) - s.player.eye()).normalize();
    (s.player.yaw, s.player.pitch) = (to.z.atan2(to.x) as f32, to.y.asin() as f32);
}

/// LT down and up again.
fn use_block(c: &mut Couch) {
    c.pads.seats[0].presses = vec![Press::UseDown, Press::UseUp];
    c.drive_pads(0.05);
}

#[test]
fn the_host_and_seat_keep_using_the_offhand_when_a_meal_cooldown_ends() {
    use voxelcraft::content::{bundle::BUNDLE, chorus::CHORUS_FRUIT};

    let mut c = Couch::new("meal-cooldown");
    stand_before(&mut c, Dimension::Overworld, Block::STONE);
    // Both brushes need a target, each clear of the other player.
    let offset = IVec3::X * 5;
    c.world.set_block(CELL + offset, Block::STONE);
    c.session.set_mode(GameMode::Survival);
    c.session.player.pos = c.session().player.pos + offset.as_dvec3();
    c.session.player.yaw = c.session().player.yaw;
    c.session.player.pitch = c.session().player.pitch;
    let step = |c: &mut Couch, edge: Option<bool>| {
        if let Some(pressed) = edge {
            c.use_button(pressed);
            c.press_pad(false, pressed);
        }
        c.act(true, 0.05);
        c.session.vitals.tick(0.05, &Default::default(), false);
        c.drive_pads(0.05);
        c.tick_agents();
    };
    for off in [Item::SHIELD, Item::SPYGLASS, Item::BRUSH, BUNDLE, Item::GOAT_HORN, Item::BOW] {
        let equip = |s: &mut PlayerSession| {
            s.inventory.slots[0] = Some(Stack::new(CHORUS_FRUIT, 1));
            s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 1));
            s.inventory.offhand = Some(Stack::new(off, 1));
            s.vitals.chorus_cooldown = 0.05;
        };
        equip(&mut c.session);
        equip(c.session());
        for tick in 1..=40 {
            step(&mut c, (tick == 1).then_some(true));
            for s in [&c.session, &c.agents.players[&c.name].agent.session] {
                assert!(!s.consuming(), "{:?} started eating during {off:?} on tick {tick}", s.id);
                assert_eq!(s.using(0).map(|u| (u.off, u.ticks)), Some((true, tick)), "{:?}, {off:?}", s.id);
                assert_eq!(s.inventory.get(0), Some(Stack::new(CHORUS_FRUIT, 1)));
            }
        }
        step(&mut c, Some(false));
        assert!(!c.session.has_active_use() && !c.session().has_active_use());
        step(&mut c, Some(true));
        assert!(c.session.consuming() && c.session().consuming(), "{off:?}");
        step(&mut c, Some(false));
    }
}

#[test]
fn a_seat_switches_to_offhand_food_immediately_and_keeps_that_bite() {
    let mut c = Couch::new("meal-hotbar");
    stand_before(&mut c, Dimension::Overworld, Block::STONE);
    let s = c.session();
    s.vitals.hunger.food = 10.;
    s.inventory.slots[0] = Some(Stack::new(Item::BREAD, 1));
    s.inventory.slots[1] = Some(Stack::new(Item::STICK, 1));
    s.inventory.slots[2] = Some(Stack::new(Item::SHIELD, 1));
    s.inventory.offhand = Some(Stack::new(Item::BREAD, 1));
    c.press_pad(false, true);
    for (slot, off, ticks) in [(0, false, 1), (1, true, 1), (2, true, 2)] {
        if slot != 0 {
            c.press_pad_hotbar(true);
        }
        c.drive_pads(0.05);
        c.tick_agents();
        let agent = &c.agents.players[&c.name].agent;
        assert_eq!(agent.selected, slot);
        assert_eq!(agent.session.using(slot).map(|u| (u.off, u.ticks)), Some((off, ticks)));
        assert!(agent.session.using_item());
        assert_eq!(c.pad_view(&c.name).unwrap().eating, ticks as f32 / 32.);
    }
}

#[test]
fn a_controller_throws_a_wind_charge_from_its_players_eye() {
    use voxelcraft::entity::thrown::{Kind, SHOOT_NOISE};
    use voxelcraft::world::trial::WIND_CHARGE;

    let mut c = Couch::new("wind-charge");
    stand_before(&mut c, Dimension::Overworld, Block::STONE);
    let s = c.session();
    s.inventory.slots[0] = Some(Stack::new(WIND_CHARGE, 2));
    s.player.on_ground = false;
    s.player.vel = glam::DVec3::new(1.0, 2.0, -3.0);
    let (eye, aim, carry) = (s.player.eye(), s.player.forward().as_dvec3().normalize(), s.player.vel);
    use_block(&mut c);
    let shot = &c.mobs.entities.thrown[0];
    assert_eq!((shot.kind, shot.owner, shot.pos), (Kind::WindCharge, Some(c.id), eye));
    assert!(((shot.velocity() - carry) / 30.0 - aim).abs().max_element() <= SHOOT_NOISE);
    assert_eq!(c.session().inventory.get(0), Some(Stack::new(WIND_CHARGE, 1)));
}

#[test]
fn opening_either_half_of_a_double_chest_starts_on_the_seats_hotbar() {
    use crate::world::block::Facing;
    use crate::world::double_chest::{ChestState, ChestType, Kind, block, connected};

    let mut c = Couch::new("double-chest-cursor");
    let half = |ty| block(ChestState { kind: Kind::Plain, facing: Facing::North, ty, wet: false });
    for ty in [ChestType::Left, ChestType::Right] {
        stand_before(&mut c, Dimension::Overworld, half(ty));
        let other = CELL + connected(Facing::North, ty).offset();
        assert!(c.world.set_block(other, half(ty.opposite())));
        assert_eq!(c.world.container_slots(CELL), 54);
        let stack = Some(Stack::new(Item::DIAMOND, 3));
        c.session().inventory.slots[0] = stack;
        use_block(&mut c);
        c.press(Nav::A);
        assert_eq!(c.session().inventory.cursor, stack, "{ty:?}");
        assert_eq!(c.session().inventory.slots[0], None);
        c.press(Nav::Down);
        c.press(Nav::A);
        assert_eq!(c.world.chest_slot(CELL, 0), stack, "wrap to the first chest slot");
        c.press(Nav::B);
    }
}

/// The host's action bar, then the seat's, forgetting both.
fn bars(c: &mut Couch) -> (String, String) {
    let name = c.name.clone();
    let host = c.view.bar.take();
    (host, c.agents.players.get_mut(&name).unwrap().view.bar.take())
}

#[test]
fn debug_stick_uses_the_seats_current_sneak_and_permission() {
    let mut c = Couch::new("debug-stick");
    stand_before(&mut c, Dimension::Overworld, Block::FURNACE);
    c.allow_commands = true;
    c.agents.cheats = true;
    c.session().set_mode(GameMode::Creative);
    c.session().inventory.slots[0] = Some(Stack::new(Item::DEBUG_STICK, 1));
    c.pads.seats[0].presses = vec![Press::Sneak, Press::MineDown, Press::MineUp];
    c.drive_pads(0.05);
    assert_eq!(bars(&mut c), (String::new(), r#"selected "lit" (false)"#.into()));
    use_block(&mut c);
    assert_eq!(bars(&mut c), (String::new(), r#""lit" to true"#.into()));
    assert_eq!(c.world.get_block(CELL), Some(Block::LIT_FURNACE));
    c.agents.cheats = false;
    use_block(&mut c);
    assert_eq!(bars(&mut c), (String::new(), String::new()));
    assert_eq!(c.world.get_block(CELL), Some(Block::LIT_FURNACE));
    assert_eq!(c.menu(), None);
}

#[test]
fn debug_stick_host_clicks_report_on_the_hosts_action_bar() {
    let mut c = Couch::new("debug-stick-host");
    stand_before(&mut c, Dimension::Overworld, Block::LOG);
    let s = c.session();
    let (feet, yaw, pitch) = (s.player.pos, s.player.yaw, s.player.pitch);
    s.player.pos += DVec3::X * 8.;
    let g = c.game.as_mut().unwrap();
    g.allow_commands = true;
    g.session.set_mode(GameMode::Creative);
    (g.session.player.pos, g.session.player.yaw, g.session.player.pitch) = (feet, yaw, pitch);
    g.session.inventory.slots[0] = Some(Stack::new(Item::DEBUG_STICK, 1));
    g.attack_button(true);
    g.act(true, 0.05);
    g.attack_button(false);
    assert_eq!(g.view.bar.take(), r#"selected "axis" (y)"#);
    g.use_button(true);
    g.use_button(false);
    assert_eq!(bars(&mut c), (r#""axis" to z"#.into(), String::new()));
    c.allow_commands = false;
    c.use_button(true);
    c.use_button(false);
    assert_eq!(bars(&mut c), (String::new(), String::new()));
    assert_eq!(c.world.get_block(CELL), voxelcraft::commands::blocks::with_property(Block::LOG, "axis", "z"));

    let g = c.game.as_mut().unwrap();
    g.allow_commands = true;
    g.world.set_block(CELL, voxelcraft::world::gadgets::note(8, false));
    g.attack_button(true);
    g.act(true, 0.05);
    g.attack_button(false);
    assert_eq!(g.view.bar.take(), r#"selected "note" (8)"#);
    assert_eq!(g.session.stats.get(voxelcraft::session::stats::Custom::PlayNoteblock), 0);
}

/// `sendChestLockedNotifications` and `setRespawnPosition` tell the player
/// who used the block: the lock on their action bar, the respawn point in
/// chat, as a bed's.
#[test]
fn a_locked_chest_and_a_respawn_anchor_answer_the_seat_that_used_them() {
    let mut c = Couch::new("answers");
    stand_before(&mut c, Dimension::Overworld, Block::CHEST);
    c.run_console_command("data merge block 4 64 4 {lock:{items:\"minecraft:diamond\"}}");
    use_block(&mut c);
    assert!(c.menu().is_none(), "it stays shut");
    assert_eq!(bars(&mut c), (String::new(), "Chest is locked!".into()));

    stand_before(&mut c, Dimension::Nether, crate::world::utilities::respawn_anchor(1));
    c.console.clear_lines();
    for _ in 0..2 {
        use_block(&mut c);
        assert_eq!(c.session().spawn_anchor, Some(CELL));
        let told = c.console.lines.iter().filter(|l| l.as_str() == "Respawn point set").count();
        assert_eq!(told, 1, "only a new one is news");
        assert_eq!(bars(&mut c), (String::new(), String::new()));
    }
}

/// `Hud.extractRenderState` draws the sleep overlay with the HUD hidden too,
/// and under the player's screen, whose A isn't Leave Bed's.
#[test]
fn a_sleeping_seat_sees_so_under_f1_and_beneath_its_menu() {
    let mut c = Couch::new("asleep");
    let shapes = |c: &Couch| {
        let bot = &c.agents.players[&c.name];
        c.follower_ui(&c.name, bot, (640, 480), Instant::now()).chunks(6).map(|q| q[0].color).collect::<Vec<_>>()
    };
    let dark = |shown: &[[f32; 4]], session: &PlayerSession| {
        let colour = voxelcraft::simulation::sleep::overlay_colour(session.sleep_ticks(), 0).unwrap();
        shown.iter().position(|c| *c == colour)
    };
    for hud in [true, false] {
        c.show_hud = hud;
        c.session().sleeping = None;
        c.pads.seats[0].menu = None;
        let awake = shapes(&c);
        c.pads.seats[0].open(Menu::Pause { choice: 0 });
        let paused = shapes(&c);
        assert!(paused.len() > awake.len(), "F1 leaves a screen up (HUD {hud})");
        c.session().sleeping = Some(3.0);
        let over = shapes(&c);
        assert_eq!(over.len(), paused.len() + 1, "the dark and no button (HUD {hud})");
        let at = dark(&over, c.session()).expect("the dark");
        assert!(over.len() - at > paused.len() - awake.len(), "beneath the menu (HUD {hud})");
        c.pads.seats[0].menu = None;
        let in_bed = shapes(&c);
        assert!(dark(&in_bed, c.session()).is_some() && in_bed.len() > awake.len() + 1, "Leave Bed (HUD {hud})");
    }
}

/// v1.14 leftovers: `ServerPlayerGameMode.useItemOn` passes over a block only
/// for a player who sneaks with something in either hand. The keyboard's
/// player and a controller's open the chest with both empty.
#[test]
fn sneaking_with_empty_hands_opens_a_chest_from_the_keys_and_from_a_seat() {
    use crate::world::{World, chunk::ChunkData};
    use glam::{DVec3, IVec3};
    let mut c = Couch::new("sneak");
    c.world = World::new_remote(c.world.generator.clone(), 2);
    c.world.receive_chunk(IVec3::new(0, 4, 0), std::sync::Arc::new(ChunkData::Uniform(Block::AIR)));
    let chest = IVec3::new(10, 141, 10);
    c.world.set_block(chest, Block::CHEST);
    let stand = |s: &mut PlayerSession| {
        s.player.pos = DVec3::new(10.5, 140.0, 8.0);
        (s.player.yaw, s.player.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        s.player.sneaking = true;
        s.inventory = Default::default();
    };
    let sneak = c.settings.keys.get(crate::app::keys::Action::Sneak);
    c.keys.insert(sneak);
    let (stick, shield) = (Stack::new(Item::STICK, 1), Stack::new(Item::SHIELD, 1));
    for (main, off, opens) in
        [(Some(stick), None, false), (None, Some(stick), false), (None, Some(shield), false), (None, None, true)]
    {
        stand(&mut c.session);
        (c.session.inventory.slots[0], c.session.inventory.offhand) = (main, off);
        c.body.actions.selected = 0;
        c.hand = Default::default();
        c.use_button(true);
        assert_eq!(c.inventory_open, opens, "the host: {main:?} {off:?}");
        // The arm swings as it opens, and stays still as a shield goes up.
        assert_eq!(c.hand.swing_time().is_some(), off != Some(shield), "the host: {main:?} {off:?}");
        c.use_button(false);

        let s = c.session();
        stand(s);
        (s.inventory.slots[0], s.inventory.offhand) = (main, off);
        let name = c.name.clone();
        let bot = c.agents.players.get_mut(&name).unwrap();
        bot.agent.selected = 0;
        bot.hand = Default::default();
        c.press_pad(false, true);
        c.drive_pads(0.05);
        assert_eq!(c.menu().is_some(), opens, "the seat: {main:?} {off:?}");
        let swings = c.agents.players[&name].hand.swing_time().is_some();
        assert_eq!(swings, off != Some(shield), "the seat: {main:?} {off:?}");
        c.press_pad(false, false);
        c.drive_pads(0.05);
    }
}
