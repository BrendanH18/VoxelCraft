//! v1.13 Track 4: a mod's menu and dialog on a real guest: a windowless
//! client game joined to a dedicated server over a socket.

use voxelcraft::commands::dialog::Shown;
use voxelcraft::session::menus::{Click, MenuSpec, Rule, Slot, What};

use super::appearance_tests::{pair, pump, send};
use super::*;
use crate::inventory::Stack;
use crate::item::Item;

/// Waits until the host has read what the guest sent.
fn settle(host: &mut Game, guest: &mut Game) {
    guest.lan_command("/list");
    let seen = guest.console.lines.len();
    pump(host, guest, |g| g.console.lines.len() > seen);
    send(host, guest);
}

#[test]
fn a_guest_sees_a_mod_menu_clicks_it_and_loses_it() {
    let (dir, mut host, mut guest) = pair("mod-menu");
    let alex = host.agents.players["Alex"].id;
    host.agents.players.get_mut("Alex").unwrap().agent.session.inventory = Default::default();
    let arrows = Stack::new(Item::ARROW, 10);
    let slots = vec![
        Slot::new(Rule::Normal, arrows),
        Slot::new(Rule::Button, Stack::new(Item::DIAMOND, 1)),
        Slot::new(Rule::Locked, arrows),
    ];
    let spec = MenuSpec {
        owner: "shop".into(),
        name: "main".into(),
        title: voxelcraft::text::Text::from("Wares"),
        rows: 2,
        slots,
        ..Default::default()
    };
    let id = host.mod_menus.create(spec).unwrap();
    // The inventory is open when the menu takes its place.
    guest.toggle_inventory();
    settle(&mut host, &mut guest);
    assert!(guest.inventory_open);
    host.open_mod_menu(alex, id).unwrap();
    send(&mut host, &mut guest);
    assert!(guest.inventory_open);
    assert_eq!(guest.body.container, Container::Mod(id));
    assert_eq!((guest.mod_menu_rows(), guest.open_container_count()), (Some(2), 18));
    let shown = |g: &Game, i| g.session.mod_menu_as(id).unwrap().slot(i).unwrap();
    assert_eq!(guest.session.mod_menu_as(id).unwrap().title(), voxelcraft::text::Text::from("Wares"));
    assert_eq!((shown(&guest, 0).stack, shown(&guest, 1).rule), (Some(arrows), Rule::Button));
    settle(&mut host, &mut guest);

    // Clicks, as the mouse's go: taken, reported, refused.
    let click = |host: &mut Game, guest: &mut Game, slot, shift| {
        guest.lan_click(encode_slot(SlotRef::Chest(slot)).unwrap(), false, shift, None);
        settle(host, guest);
    };
    click(&mut host, &mut guest, 0, false);
    assert_eq!((guest.session.inventory.cursor, shown(&guest, 0).stack), (Some(arrows), None));
    click(&mut host, &mut guest, 1, false);
    click(&mut host, &mut guest, 2, true);
    let events = host.mod_menus.take_events();
    assert_eq!(events.len(), 1);
    let clicked = What::Clicked { slot: 1, button: 0, click: Click::Pickup };
    assert_eq!((events[0].player, events[0].what), (alex, clicked));

    // Changed while open.
    host.mod_menus.set_title(id, voxelcraft::text::Text::from("Sold out")).unwrap();
    host.mod_menus.set_slot(id, 1, Slot::new(Rule::Locked, None)).unwrap();
    send(&mut host, &mut guest);
    assert_eq!(guest.session.mod_menu_as(id).unwrap().title(), voxelcraft::text::Text::from("Sold out"));
    assert_eq!((shown(&guest, 1).stack, shown(&guest, 1).rule), (None, Rule::Locked));

    // Closed by its owner: the held arrows are the guest's again.
    host.mod_menus.close(id, None).unwrap();
    host.drive_lan(0.05);
    settle(&mut host, &mut guest);
    assert!(!guest.inventory_open);
    assert_eq!(guest.body.container, Container::Inventory);
    assert!(guest.session.mod_menu_as(id).is_none());
    assert_eq!((guest.session.inventory.cursor, guest.session.inventory.slots[0]), (None, Some(arrows)));

    // A snapshot no host sends leaves the guest running, with no menu or
    // an empty one.
    let rows = |n: usize, stack: &str, rule: &str| json!({"kind":"mod","id":7,"serial":9,"title":"x","slots":vec![stack; n],"rules":rule.repeat(n)});
    for hostile in [
        json!({"kind":"mod"}),
        json!({"kind":"mod","id":-1,"serial":"x","slots":5,"rules":7,"title":{"text":7}}),
        json!({"kind":"mod","id":u64::MAX,"serial":u64::MAX,"slots":[],"rules":""}),
        json!({"kind":"mod","id":7,"serial":9,"slots":[null, 3, "x"],"rules":"nnn"}),
        rows(9, "65535:255:-1:::::", "?"),
        rows(9, "", "\u{e9}"),
        rows(5004, "1:1", "n"),
        rows(0, "", ""),
    ] {
        guest.body.container = guest.receive_lan_menu(&hostile);
        assert!(guest.open_container_count() <= 54, "{hostile}");
        guest.session.show_lan_menu(None);
        guest.body.container = Container::Inventory;
    }
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_guests_dialog_is_answered_as_that_guest() {
    let (dir, mut host, mut guest) = pair("mod-dialog");
    let alex = host.agents.players["Alex"].id;
    let dialog = json!({"type": "minecraft:notice", "title": "News"});
    let shown = Shown::from_lan(&json!({"inline": dialog}), &host.dialogs.registry);
    assert!(shown.is_some());
    host.show_dialog_to(alex, shown);
    pump(&mut host, &mut guest, |g| g.menu.top_is_dialog());
    assert!(!host.menu.is_open());
    guest.send_custom_action(None, "mypack:ok".into(), Some(json!({"n": 1})));
    settle(&mut host, &mut guest);
    let answers = host.take_dialog_answers();
    assert_eq!(answers.len(), 1);
    assert_eq!((answers[0].player, answers[0].id.as_str()), (alex, "mypack:ok"));
    assert_eq!(answers[0].payload, Some(json!({"n": 1})));
    assert_eq!(guest.take_dialog_answers(), [], "the host has it");
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}
