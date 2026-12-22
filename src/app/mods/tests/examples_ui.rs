//! v1.13 Track 12: the example mods with menus, dialogs, a HUD and keys in
//! real games, and the check mod that runs every function the crate has for
//! them (`sdk/checks/screens`).

use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use voxelcraft::commands::offline_uuid;
use voxelcraft::mods::ops::hud::{Element, Hud, List};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::client::{down, up};
use super::examples::logged;
use super::*;
use crate::app::gui::Slot;
use crate::app::hud::SlotRef;
use crate::inventory::Stack;
use crate::item::Item;

/// The host's click on a slot of the menu they have open.
fn click(game: &mut Game, slot: usize, right: bool) {
    game.with_screen(|s| s.click_slot_selected(SlotRef::Chest(slot), right, None));
    game.mods.server.begin_tick();
    game.poll_mods();
}

/// A click with the mouse on one of the widgets of the dialog on the
/// screen, `along` its width. The view is so high that nothing has to be
/// scrolled.
fn press(game: &mut Game, pick: impl Fn(&[Slot]) -> usize, along: f32) {
    let size = (640.0, 640.0);
    assert!(game.menu.top_is_dialog());
    game.with_menu(|stack, game, _| {
        let shape = stack.peek(game, size).0;
        let [x, y, w, h] = shape.slots[pick(&shape.slots)].rect;
        stack.mouse_moved(game, (x + w * along, y + h / 2.0), size);
        stack.mouse_button(game, MouseButton::Left, true, size);
        stack.mouse_button(game, MouseButton::Left, false, size);
    });
    game.mods.server.begin_tick();
    game.poll_mods();
}

/// The slider that comes at this place among the sliders.
fn slider(nth: usize) -> impl Fn(&[Slot]) -> usize {
    move |slots| slots.iter().enumerate().filter(|(_, s)| s.slider.is_some()).nth(nth).unwrap().0
}

/// The first of a confirmation's two buttons. After them comes only the
/// button beside the title that every dialog has.
fn yes(slots: &[Slot]) -> usize {
    slots.iter().enumerate().filter(|(_, s)| s.focusable).nth_back(2).unwrap().0
}

/// A server's game becomes one with a player at its own window.
fn with_host(game: &mut Game) {
    game.server = None;
    game.lan.profile = "Host".into();
    game.session.inventory = Default::default();
    // The mods' code learns the host's name.
    game.poll_mods();
}

#[test]
fn a_bell_sells_for_emeralds() {
    let Some(f) = Folder::new("bell-shop").example("bell_shop") else { return };
    assert_eq!(logged("bell_shop"), [""; 0]);
    let mut game = start_test_server(&f.0);
    with_host(&mut game);
    // A place to stand on, in front of a bell.
    let bell = IVec3::new(8, 200, 6);
    let deadline = Instant::now() + Duration::from_secs(60);
    while game.world.get_block(bell).is_none() {
        game.world.set_player_centers(&[bell.as_dvec3()]);
        game.world.update_background();
        assert!(Instant::now() < deadline, "the chunk loads");
        std::thread::sleep(Duration::from_millis(2));
    }
    game.run_console_command("setblock 8 199 6 stone");
    game.run_console_command("setblock 8 200 6 bell");
    let feet = DVec3::new(8.5, 200.0, 8.5);
    let player = &mut game.session.player;
    (player.pos, player.vel) = (feet, DVec3::ZERO);
    let way = (bell.as_dvec3() + DVec3::new(0.5, 0.5, 0.5) - player.eye()).normalize();
    (player.yaw, player.pitch) = (way.z.atan2(way.x) as f32, way.y.asin() as f32);
    game.mouse_grabbed = true;
    let count = |game: &Game, item: Item| -> u32 {
        game.session.inventory.slots.iter().flatten().filter(|s| s.item == item).map(|s| u32::from(s.count)).sum()
    };
    game.session.inventory.slots[1] = Some(Stack::new(Item::EMERALD, 12));

    let ring = |game: &mut Game| {
        game.use_button(true);
        game.use_button(false);
        game.mods.server.begin_tick();
        game.poll_mods();
        let shop = game.session.mod_menu().map(|m| m.id());
        assert!(shop.is_some() && game.inventory_open, "{:?}", logged("bell_shop"));
    };
    ring(&mut game);
    click(&mut game, 10, false);
    click(&mut game, 10, false);
    assert_eq!((count(&game, Item::BREAD), count(&game, Item::EMERALD)), (8, 10));
    // Neither a picture nor a button can be taken.
    click(&mut game, 22, false);
    assert_eq!(count(&game, Item::EMERALD), 10);
    assert!(game.session.mod_menu().is_some());

    // Three times the lucky dip, the most that ten emeralds are enough for.
    click(&mut game, 16, true);
    assert!(game.session.mod_menu().is_none());
    press(&mut game, slider(0), 0.99);
    press(&mut game, yes, 0.5);
    assert_eq!(count(&game, Item::EMERALD), 1);
    assert!(!game.menu.is_open());
    let stacks = game.session.inventory.slots.iter().flatten().count();
    assert!(stacks > 2, "the prizes are there");

    // Too little for another.
    ring(&mut game);
    click(&mut game, 16, false);
    assert_eq!(count(&game, Item::EMERALD), 1);
    assert_eq!(logged("bell_shop"), [""; 0]);
    assert!(game.mods.server.is_running("bell_shop"));
    assert!(game.stop_server());
}

/// What a mod's client half shows.
fn shown(game: &Game, id: &str) -> Vec<Arc<List>> {
    game.mods.client.with_me(id, |me| me.ext.get::<Hud>().lists().to_vec()).expect("the mod runs")
}

#[test]
fn a_key_remembers_a_place_and_a_pointer_leads_back() {
    let Some(f) = Folder::new("way-back").example("way_back") else { return };
    assert_eq!(logged("way_back"), [""; 0]);
    let mut game = f.desktop(f.installed(), true);
    game.tick_client_mods();
    assert!(shown(&game, "way_back").is_empty());
    let press = |game: &mut Game| {
        down(game, KeyCode::KeyB);
        up(game, KeyCode::KeyB);
        game.tick_client_mods();
        game.tick_client_mods();
    };
    let words = |game: &Game| {
        let lists = shown(game, "way_back");
        let [list] = &lists[..] else { panic!("{lists:?}") };
        assert_eq!((&*list.id, list.seat.as_deref()), ("pointer", Some("Host")));
        let word = list.elements.iter().find_map(|e| match e {
            Element::Text(t) => Some(t.text.as_str().to_owned()),
            _ => None,
        });
        let icon = list.elements.iter().find_map(|e| match e {
            Element::Item(i) => Some(i.at[0]),
            _ => None,
        });
        (word.expect("words"), icon)
    };
    let start = game.session.player.pos;
    press(&mut game);
    assert_eq!(words(&game).0, "Here!");
    // Ten blocks north of it, looking south, then east and west. The game's
    // own yaw is 0 to the east.
    game.session.player.pos = start - DVec3::new(0.0, 0.0, 10.0);
    let mut look = |yaw: f32| {
        game.session.player.yaw = yaw.to_radians();
        game.tick_client_mods();
        words(&game)
    };
    assert_eq!(look(90.0), ("10 blocks".into(), Some(52.0)), "in the middle");
    assert_eq!(look(0.0).1, Some(104.0), "to the right");
    assert_eq!(look(180.0).1, Some(0.0), "to the left");
    press(&mut game);
    assert!(shown(&game, "way_back").is_empty());
    assert_eq!(logged("way_back"), [""; 0]);
    game.close_mods();
}

#[test]
fn every_function_for_players_and_screens_works_in_the_game() {
    let Some(f) = Folder::new("screens").check("screens") else { return };
    assert_eq!(logged("screens"), [""; 0]);
    let mut host = start_test_server(&f.0);
    let mut guest = f.guest(&mut host, "Alex", f.installed());
    with_host(&mut host);
    /// What the mod writes while the games go on, until `lines` are there.
    #[track_caller]
    fn next(host: &mut Game, guest: &mut Game, from: &mut usize, lines: usize) -> Vec<String> {
        let until = Instant::now() + Duration::from_secs(20);
        while logged("screens").len() < *from + lines {
            assert!(Instant::now() < until, "{:?}", &logged("screens")[*from..]);
            host.mods.server.begin_tick();
            host.poll_lan();
            host.poll_mods();
            guest.poll_lan();
            guest.tick_client_mods();
            std::thread::sleep(Duration::from_millis(1));
        }
        let new = logged("screens").split_off(*from);
        *from += new.len();
        new
    }
    let mut from = 0;
    // The guest's own half, as soon as it has a tick.
    assert_eq!(next(&mut host, &mut guest, &mut from, 1), ["window: fine"]);
    let lists = shown(&guest, "screens");
    assert_eq!((lists.len(), &*lists[0].id, lists[0].elements.len()), (1, "all", 5));
    down(&mut guest, KeyCode::KeyJ);
    up(&mut guest, KeyCode::KeyJ);
    assert_eq!(next(&mut host, &mut guest, &mut from, 2), ["+jay Alex", "-jay 0"]);

    let start = |host: &Game, who: &str, part: &str| {
        let fields = json!({"player": offline_uuid(who), "channel": "screens:part", "data": part});
        host.mods.server.post_to(Event::Message, "screens", || fields);
    };
    for part in ["words", "items", "numbers", "dialogs"] {
        start(&host, "Alex", part);
        assert_eq!(next(&mut host, &mut guest, &mut from, 1), [format!("{part}: fine")]);
    }
    start(&host, "Alex", "menus");
    let closed = ["menus: fine", "box closed", "box closed", "bin closed", "bin closed"];
    assert_eq!(next(&mut host, &mut guest, &mut from, 5), closed);

    // The host answers with the mouse.
    start(&host, "Host", "button");
    assert_eq!(next(&mut host, &mut guest, &mut from, 1), ["button: fine"]);
    click(&mut host, 4, false);
    click(&mut host, 4, true);
    host.with_screen(|s| s.quick_move_with(SlotRef::Chest(4), false));
    let clicks = ["one 4 Pickup 0", "one 4 Pickup 1", "one 4 QuickMove 0"];
    assert_eq!(next(&mut host, &mut guest, &mut from, 3), clicks);
    start(&host, "Host", "form");
    // It takes the place of the menu.
    assert_eq!(next(&mut host, &mut guest, &mut from, 2), ["form: fine", "one closed"]);
    press(&mut host, slider(0), 0.99);
    press(&mut host, slider(1), 0.01);
    press(&mut host, yes, 0.5);
    let answer = r#"sent: Form { from: "a", line: "first", lines: "", tick: true, pick: "l", whole: 9, broken: 0.0 }"#;
    assert_eq!(next(&mut host, &mut guest, &mut from, 1), [answer]);

    start(&host, "Alex", "kick");
    assert_eq!(next(&mut host, &mut guest, &mut from, 1), ["kick: fine"]);
    assert!(host.mods.server.is_running("screens"));
    assert!(host.stop_server());
}
