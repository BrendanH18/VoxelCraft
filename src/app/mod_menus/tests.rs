//! Mod menus through the game's own screens: the host, a controller player
//! and a guest over a real socket.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use glam::DVec3;
use voxelcraft::agent::Agent;
use voxelcraft::lan::{Connection, Packet};
use voxelcraft::session::menus::{MAX_CLICKS, MenuSpec, OnClose, Slot, What};

use super::*;
use crate::app::dimension::Arrival;
use crate::app::server::tests::{join_player, open_test_server, start_test_server};
use crate::entity::Entities;
use crate::inventory::Stack;
use crate::inventory::clicks::Drag;
use crate::item::Item;
use crate::world::terrain::Dimension;
use voxelcraft::rules::GameMode;

const TICK: f64 = 0.05;
const EVERYONE: [&str; 3] = ["Host", "Player2", "Alex"];

fn stack(item: Item, n: u8) -> Stack {
    Stack::new(item, n)
}

/// Slot 0 holds 10 arrows, 1 is empty, 2 an output of 6 sticks, 3 a locked
/// picture of 5 arrows, 4 a button drawn as 7 arrows; the rest are locked.
fn spec(on_close: OnClose) -> MenuSpec {
    let mut slots = vec![Slot::new(Rule::Locked, None); COLUMNS];
    slots[0] = Slot::new(Rule::Normal, stack(Item::ARROW, 10));
    slots[1] = Slot::default();
    slots[2] = Slot::new(Rule::Output, stack(Item::STICK, 6));
    slots[3] = Slot::new(Rule::Locked, stack(Item::ARROW, 5));
    slots[4] = Slot::new(Rule::Button, stack(Item::ARROW, 7));
    MenuSpec { owner: "shop".into(), name: "main".into(), title: Text::from("Shop"), rows: 1, slots, on_close }
}

/// A click of any kind on a screen.
#[derive(Clone, Copy, Debug)]
enum Act {
    Click(SlotRef, bool),
    Shift(SlotRef, bool),
    /// A number key, or `None` for the swap-hands key.
    Swap(SlotRef, Option<usize>),
    Throw(SlotRef, bool),
    Drag(&'static [SlotRef], Drag),
    Collect(SlotRef),
    Clone(SlotRef),
}

/// A world with a host, a controller player and a guest, or a dedicated
/// server with the guest alone.
struct Party {
    game: Option<Game>,
    alex: Connection,
    dir: PathBuf,
    /// The name [`Party::create`] gives a menu.
    menu: String,
}

impl Drop for Party {
    fn drop(&mut self) {
        self.game = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Party {
    fn new(name: &str) -> Self {
        let mut party = Self::dedicated(name);
        let game = party.game();
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        game.virtual_pad("none");
        for who in EVERYONE {
            party.session(who).inventory = Default::default();
        }
        party
    }

    fn dedicated(name: &str) -> Self {
        let (mut game, dir) = open_test_server(&format!("mod-menu-{name}"));
        let alex = join_player(&mut game, "Alex");
        let mut party = Self { game: Some(game), alex, dir, menu: "main".into() };
        party.session("Alex").inventory = Default::default();
        party
    }

    fn game(&mut self) -> &mut Game {
        self.game.as_mut().unwrap()
    }

    fn session(&mut self, who: &str) -> &mut PlayerSession {
        let game = self.game();
        if who == "Host" {
            return &mut game.session;
        }
        let id = game.online_bots().find(|(n, _)| *n == who).unwrap().1.id;
        &mut game.bot_anywhere_mut(id).unwrap().agent.session
    }

    fn id(&mut self, who: &str) -> PlayerId {
        self.session(who).id
    }

    /// Waits until the game has read everything Alex has sent.
    fn heard(&mut self) {
        self.alex.send(Packet::Command("/list".into())).unwrap();
        self.alex.flush().unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            self.game.as_mut().unwrap().poll_lan();
            for packet in self.alex.poll().unwrap() {
                let line = match packet {
                    Packet::Disconnect(reason) => panic!("Alex is disconnected: {reason}"),
                    Packet::Chat(line) => line,
                    Packet::StyledChat(json) => voxelcraft::text::decode(&json).into_string(),
                    _ => continue,
                };
                if line.starts_with("There are ") {
                    return;
                }
            }
            assert!(Instant::now() < until, "Alex is answered");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Alex's screen in the next snapshot.
    fn snapshot(&mut self) -> serde_json::Value {
        self.heard();
        self.game().send_lan_state();
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            for packet in self.alex.poll().unwrap() {
                if let Packet::State(state) = packet {
                    return serde_json::json!([state["open"], state["container"]]);
                }
            }
            assert!(Instant::now() < until, "a snapshot");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Opens menu `id` for `who`; Alex's client says it is showing.
    fn open(&mut self, who: &str, id: u32) {
        let player = self.id(who);
        self.game().open_mod_menu(player, id).unwrap();
        assert!(self.looking(who, id));
        if who == "Alex" {
            let shown = self.snapshot();
            assert_eq!((&shown[0], &shown[1]["kind"]), (&true.into(), &"mod".into()));
            self.alex.send(Packet::Command(format!("menu_shown {}", shown[1]["serial"]))).unwrap();
        }
    }

    fn looking(&mut self, who: &str, id: u32) -> bool {
        self.session(who).mod_menu_as(id).is_some_and(|m| m.is_open())
    }

    fn act(&mut self, who: &str, id: u32, act: Act) {
        match who {
            "Host" => self.game().with_screen(|s| apply(s, act)),
            "Player2" => {
                let mut container = Container::Mod(id);
                self.game()
                    .with_player_level(who, |g| match act {
                        Act::Click(slot, right) => g.pad_click(0, who, container, slot, false, right),
                        Act::Shift(slot, right) => g.pad_click(0, who, container, slot, true, right),
                        act => _ = g.agent_screen(who, &mut container, |s| apply(s, act)).unwrap(),
                    })
                    .unwrap();
            }
            _ => {
                let code = |s: SlotRef| crate::app::lan::encode_slot(s).unwrap();
                let click = |slot, right, shift| Packet::Click {
                    slot: code(slot),
                    right,
                    shift,
                    revision: 0,
                    grid_size: 2,
                    selected: None,
                };
                let packet = match act {
                    Act::Click(slot, right) => click(slot, right, false),
                    Act::Shift(slot, right) => click(slot, right, true),
                    Act::Swap(slot, key) => Packet::Command(format!("slot_swap {} {}", code(slot), key.unwrap_or(40))),
                    Act::Throw(slot, whole) => {
                        Packet::Command(format!("slot_throw {} {}", code(slot), u8::from(whole)))
                    }
                    Act::Drag(slots, kind) => {
                        let slots: Vec<_> = slots.iter().map(|s| code(*s).to_string()).collect();
                        Packet::Command(format!("drag {} {}", crate::app::clicks::drag_word(kind), slots.join(" ")))
                    }
                    Act::Collect(slot) => Packet::Command(format!("collect {} 0", code(slot))),
                    Act::Clone(slot) => Packet::Command(format!("slot_clone {}", code(slot))),
                };
                self.alex.send(packet).unwrap();
                self.heard();
            }
        }
    }

    /// The checks every tick makes on the open screens.
    fn settle(&mut self) {
        let game = self.game();
        if game.has_host() {
            game.update_items();
        }
        game.drive_pads(TICK);
        game.drive_lan(TICK);
        for i in 0..game.levels.len() {
            game.with_level(i, |g| {
                g.drive_lan(TICK);
                g.drive_pads(TICK);
            });
        }
    }

    /// Every `item` that is really somewhere: on a player, on the ground,
    /// in menu `id` or put away.
    fn count(&mut self, item: Item, id: u32) -> u32 {
        let name = self.menu.clone();
        let game = self.game();
        let n = |s: &Stack| if s.item == item { u32::from(s.count) } else { 0 };
        let on = |s: &PlayerSession| {
            let i = &s.inventory;
            i.slots.iter().chain([&i.cursor, &i.offhand]).flatten().map(n).sum::<u32>()
        };
        let ground = |e: &Entities| e.items.iter().map(|i| n(&i.stack)).sum::<u32>();
        let mut total = game.online_bots().map(|(_, b)| on(&b.agent.session)).sum::<u32>() + on(&game.session);
        total += ground(&game.mobs.entities) + game.levels.iter().map(|l| ground(&l.entities)).sum::<u32>();
        total += match game.mod_menus.view(id) {
            Some(menu) => {
                menu.slots.iter().filter(|s| s.rule.may_pickup()).filter_map(|s| s.stack.as_ref()).map(n).sum::<u32>()
            }
            None => game.mod_menus.kept("shop", &name).iter().map(n).sum(),
        };
        total
    }

    fn create(&mut self, on_close: OnClose) -> u32 {
        let spec = MenuSpec { name: self.menu.clone(), ..spec(on_close) };
        self.game().mod_menus.create(spec).unwrap()
    }

    fn events(&mut self) -> Vec<(PlayerId, What)> {
        self.game().mod_menus.take_events().into_iter().map(|e| (e.player, e.what)).collect()
    }
}

fn apply(s: &mut Screen, act: Act) {
    match act {
        Act::Click(slot, right) => _ = s.click_slot_selected(slot, right, None),
        Act::Shift(slot, right) => s.quick_move_with(slot, right),
        Act::Swap(slot, key) => s.swap_slot(slot, key),
        Act::Throw(slot, whole) => s.throw_slot(slot, whole),
        Act::Drag(slots, kind) => s.drag(slots, kind),
        Act::Collect(slot) => s.pickup_all(slot, false),
        Act::Clone(slot) => s.clone_slot(slot),
    }
}

/// Every kind of click on the button, on a locked slot, and among the
/// ordinary slots, for all three players: the same comes of each.
#[test]
fn every_click_does_the_same_for_a_host_a_seat_and_a_guest() {
    use SlotRef::{Chest, Inventory};
    let mut p = Party::new("clicks");
    for who in EVERYONE {
        let id = p.create(OnClose::Return);
        let player = p.id(who);
        p.open(who, id);
        let before = p.game().mod_menus.view(id).unwrap().slots;
        p.session(who).inventory.slots[2] = Some(stack(Item::DIAMOND, 1));
        p.session(who).inventory.offhand = Some(stack(Item::DIAMOND, 2));
        for slot in [Chest(3), Chest(4)] {
            for act in [
                Act::Click(slot, false),
                Act::Click(slot, true),
                Act::Shift(slot, false),
                Act::Shift(slot, true),
                Act::Swap(slot, Some(2)),
                Act::Swap(slot, None),
                Act::Throw(slot, false),
                Act::Throw(slot, true),
                Act::Collect(slot),
                // Not in Creative: nothing.
                Act::Clone(slot),
            ] {
                p.act(who, id, act);
                let i = &p.session(who).inventory;
                let kept = (i.cursor, i.slots[2], i.offhand);
                assert_eq!(kept, (None, Some(stack(Item::DIAMOND, 1)), Some(stack(Item::DIAMOND, 2))), "{who} {act:?}");
            }
        }
        assert_eq!(p.game().mod_menus.view(id).unwrap().slots, before, "{who}");
        let clicked = |button, click| (player, What::Clicked { slot: 4, button, click });
        assert_eq!(
            p.events(),
            [
                clicked(0, Click::Pickup),
                clicked(1, Click::Pickup),
                clicked(0, Click::QuickMove),
                clicked(1, Click::QuickMove),
                clicked(2, Click::Swap),
                clicked(40, Click::Swap),
                clicked(0, Click::Throw),
                clicked(1, Click::Throw),
                clicked(0, Click::PickupAll),
            ],
            "{who}"
        );

        // Ten arrows dragged over the slots that take none stay held; over
        // two that do, they are shared.
        p.act(who, id, Act::Click(Chest(0), false));
        p.act(who, id, Act::Drag(&[Chest(3), Chest(4), Chest(2)], Drag::Even));
        assert_eq!(p.session(who).inventory.cursor, Some(stack(Item::ARROW, 10)), "{who}");
        p.act(who, id, Act::Drag(&[Chest(1), Inventory(9)], Drag::Even));
        let inventory = p.session(who).inventory.clone();
        assert_eq!((inventory.cursor, inventory.slots[9]), (None, Some(stack(Item::ARROW, 5))), "{who}");
        assert_eq!(p.session(who).mod_menu().unwrap().stack(1), Some(stack(Item::ARROW, 5)), "{who}");
        // Shift puts them with the others, not in the output or a picture.
        p.act(who, id, Act::Shift(Inventory(9), false));
        assert_eq!(p.session(who).mod_menu().unwrap().stack(1), Some(stack(Item::ARROW, 10)), "{who}");
        // Half of them held, a double click gathers the rest and leaves
        // the pictures of arrows alone.
        p.act(who, id, Act::Click(Chest(1), true));
        p.session(who).inventory.slots[20] = Some(stack(Item::ARROW, 3));
        p.act(who, id, Act::Collect(Chest(0)));
        assert_eq!(p.session(who).inventory.cursor, Some(stack(Item::ARROW, 13)), "{who}");
        // The output takes none of them, then gives its sticks.
        p.act(who, id, Act::Click(Chest(2), false));
        assert_eq!(p.session(who).inventory.cursor, Some(stack(Item::ARROW, 13)), "{who}");
        p.act(who, id, Act::Click(Chest(0), false));
        p.act(who, id, Act::Swap(Chest(2), Some(5)));
        assert_eq!(p.session(who).inventory.slots[5], Some(stack(Item::STICK, 6)), "{who}");
        // Thrown one by one or all at once.
        p.act(who, id, Act::Throw(Chest(0), false));
        assert_eq!(p.session(who).mod_menu().unwrap().stack(0), Some(stack(Item::ARROW, 12)), "{who}");
        p.act(who, id, Act::Throw(Chest(0), true));
        let thrown: Vec<_> = p.game().mobs.entities.items.drain(..).map(|i| i.stack).collect();
        assert_eq!(thrown, [stack(Item::ARROW, 1), stack(Item::ARROW, 12)], "{who}");
        assert_eq!(p.events(), [], "only the button says it was clicked");

        // In Creative the middle button copies what a slot shows, and is
        // one more click on a button.
        p.session(who).set_mode(GameMode::Creative);
        p.act(who, id, Act::Clone(Chest(4)));
        assert_eq!(p.session(who).inventory.cursor, None, "{who}");
        p.act(who, id, Act::Clone(Chest(3)));
        assert_eq!(p.session(who).inventory.cursor, Some(stack(Item::ARROW, 64)), "{who}");
        p.session(who).inventory.cursor = None;
        assert_eq!(p.events(), [clicked(2, Click::Clone)], "{who}");
    }
}

/// Closed by the player, by its owner, by death, by a trip and by leaving,
/// for each player and each rule, with a stack on the cursor: every item is
/// somewhere exactly once, and one `closed` tells the owner.
#[test]
fn no_way_of_closing_loses_or_doubles_an_item() {
    for on_close in OnClose::ALL {
        let mut p = Party::new(&format!("closing-{}", on_close.name()));
        let at = p.session("Host").player.pos;
        let cases = [
            ("Host", "close"),
            ("Player2", "close"),
            ("Alex", "close"),
            ("Host", "owner"),
            ("Player2", "owner"),
            ("Alex", "owner"),
            ("Host", "another"),
            ("Player2", "another"),
            ("Alex", "another"),
            ("Alex", "travel"),
            ("Host", "travel"),
            ("Host", "die"),
            ("Player2", "die"),
        ];
        for (who, how) in cases {
            let case = format!("{on_close:?} {who} {how}");
            p.menu = case.clone();
            let id = p.create(on_close);
            // What a kept menu held before is in it again.
            let (arrows, sticks) = (p.count(Item::ARROW, id), p.count(Item::STICK, id));
            let player = p.id(who);
            p.open(who, id);
            p.act(who, id, Act::Click(SlotRef::Chest(0), true));
            assert!(p.session(who).inventory.cursor.is_some(), "{case}");
            p.events();
            let mut other = None;
            match (how, who) {
                ("close", "Host") => p.game().toggle_inventory(),
                ("close", "Player2") => {
                    p.game().close_pad_menu(who);
                    p.game().pads.forget_menu(who);
                }
                ("close", _) => {
                    p.alex.send(Packet::Command("close".into())).unwrap();
                    p.heard();
                }
                ("owner", _) => {
                    p.game().mod_menus.close(id, Some(player)).unwrap();
                    p.settle();
                }
                ("another", _) => {
                    let next = MenuSpec { name: "next".into(), slots: Vec::new(), ..spec(OnClose::Return) };
                    let next = p.game().mod_menus.create(next).unwrap();
                    p.open(who, next);
                    other = Some(next);
                }
                ("travel", "Host") => {
                    p.game().open_level(Dimension::Nether);
                    assert!(p.game().switch_dimension(Dimension::Nether, Arrival::Command { pos: at }));
                }
                ("travel", _) => {
                    p.game().run_console_command("execute in the_nether run tp Alex 0 100 0");
                }
                _ => {
                    p.game().run_console_command(&format!("kill {who}"));
                }
            }
            p.settle();
            assert!(!p.looking(who, id), "{case}");
            assert_eq!(p.session(who).inventory.cursor, None, "{case}");
            assert_eq!(p.game().mod_menus.view(id), None, "{case}");
            assert_eq!((p.count(Item::ARROW, id), p.count(Item::STICK, id)), (arrows, sticks), "{case}");
            assert_eq!(p.events(), [(player, What::Closed)], "{case}");
            if let Some(next) = other {
                assert!(p.looking(who, next), "{case}");
                p.game().mod_menus.close(next, None).unwrap();
                p.settle();
                p.events();
            }
            let open = match who {
                "Host" => p.game().inventory_open,
                "Player2" => matches!(p.game().pad_menu(who), Some(Menu::Items { .. })),
                // Between levels a guest has no screen, and answers nothing.
                _ => how != "travel" && p.snapshot()[0] == true,
            };
            assert!(!open, "{case}: the screen went with it");
            if how == "die" {
                let id = p.create(OnClose::Return);
                assert_eq!(p.game().open_mod_menu(player, id), Err(MenuError::CantOpen), "{case}");
                p.game().mod_menus.close(id, None).unwrap();
            }
        }
        // The controller player leaves the game with one open. Their items
        // stay with their profile.
        let id = p.create(OnClose::Return);
        assert_eq!(p.game().open_mod_menu(PlayerId(9_999), id), Err(MenuError::NoPlayer));
    }
}

/// A guest killed or kicked with one open: the same holds.
#[test]
fn a_guests_death_or_kick_keeps_every_item_once() {
    for (on_close, how) in OnClose::ALL.into_iter().flat_map(|c| [(c, "kill Alex"), (c, "kick Alex")]) {
        let case = format!("{on_close:?} {how}");
        let mut p = Party::dedicated(&format!("{}-{}", on_close.name(), &how[..4]));
        let id = p.create(on_close);
        let player = p.id("Alex");
        p.open("Alex", id);
        p.act("Alex", id, Act::Click(SlotRef::Chest(0), true));
        p.game().run_console_command(how);
        p.settle();
        assert_eq!(p.events(), [(player, What::Closed)], "{case}");
        assert_eq!(p.game().mod_menus.view(id), None, "{case}");
        if how.starts_with("kick") {
            assert_eq!(p.game().online_bots().count(), 0, "{case}");
            p.game().poll_lan();
            p.alex = join_player(p.game.as_mut().unwrap(), "Alex");
        }
        assert_eq!(p.session("Alex").inventory.cursor, None, "{case}");
        assert_eq!((p.count(Item::ARROW, id), p.count(Item::STICK, id)), (10, 6), "{case}");
    }
}

/// A guest who leaves, and a server that stops, with menus open: the items
/// are with the player once when they come back, and a kept menu's are in
/// it again.
#[test]
fn leaving_and_stopping_the_server_keep_every_item_once() {
    let carried = |s: &PlayerSession, item: Item| {
        s.inventory.slots.iter().flatten().filter(|s| s.item == item).map(|s| u32::from(s.count)).sum::<u32>()
    };
    let mut p = Party::dedicated("leaving");
    let id = p.create(OnClose::Return);
    assert_eq!(p.game().open_mod_menu(PlayerId::HOST, id), Err(MenuError::NoPlayer), "no host here");
    p.open("Alex", id);
    p.act("Alex", id, Act::Click(SlotRef::Chest(0), true));
    let player = p.id("Alex");
    p.alex.send(Packet::Disconnect("Leaving".into())).unwrap();
    p.alex.flush().unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while p.game().online_bots().count() > 0 {
        p.game().poll_lan();
        assert!(Instant::now() < until, "Alex leaves");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(p.events(), [(player, What::Closed)]);
    assert_eq!(p.game().mod_menus.view(id), None);
    p.alex = join_player(p.game.as_mut().unwrap(), "Alex");
    let s = p.session("Alex");
    assert_eq!((carried(s, Item::ARROW), carried(s, Item::STICK)), (10, 6));
    assert!(p.game().mobs.entities.items.is_empty());

    // The server stops with a kept menu open, and Alex holding half a stack.
    p.session("Alex").inventory = Default::default();
    let id = p.create(OnClose::Keep);
    p.open("Alex", id);
    p.act("Alex", id, Act::Click(SlotRef::Chest(0), true));
    assert!(p.game().stop_server());
    p.game = None;
    p.game = Some(start_test_server(&p.dir));
    p.alex = join_player(p.game.as_mut().unwrap(), "Alex");
    let s = p.session("Alex");
    assert_eq!((carried(s, Item::ARROW), carried(s, Item::STICK)), (5, 0));
    let id = p.create(OnClose::Keep);
    let slots = p.game().mod_menus.view(id).unwrap().slots;
    assert_eq!((slots[0].stack, slots[2].stack), (Some(stack(Item::ARROW, 5)), Some(stack(Item::STICK, 6))));
    // And with one whose items go back to the player.
    p.game().mod_menus.close(id, None).unwrap();
    p.session("Alex").inventory = Default::default();
    let id = p.create(OnClose::Return);
    p.open("Alex", id);
    p.act("Alex", id, Act::Click(SlotRef::Chest(0), true));
    assert!(p.game().stop_server());
    p.game = None;
    p.game = Some(start_test_server(&p.dir));
    p.alex = join_player(p.game.as_mut().unwrap(), "Alex");
    p.game().tick_agents();
    let s = p.session("Alex");
    assert_eq!((carried(s, Item::ARROW), carried(s, Item::STICK)), (10, 6));
    assert_eq!(p.game().mod_menus.kept("shop", "main").len(), 2, "the kept one is still there");
}

/// The host and a guest in another dimension look into one menu.
#[test]
fn players_in_two_dimensions_share_one_menu() {
    let (mut game, dir) = open_test_server("mod-menu-shared");
    game.agents.insert("Alex".into(), Agent::new(DVec3::new(0.5, 100.0, 0.5)));
    game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
    let alex = join_player(&mut game, "Alex");
    let mut p = Party { game: Some(game), alex, dir, menu: "main".into() };
    p.game().server = None;
    p.game().lan.profile = "Host".into();
    p.session("Host").inventory = Default::default();
    p.session("Alex").inventory = Default::default();
    let id = p.create(OnClose::Return);
    p.open("Host", id);
    p.open("Alex", id);
    let (host, alex) = (p.id("Host"), p.id("Alex"));
    assert_eq!(p.game().mod_menus.view(id).unwrap().viewers, [host, alex]);
    // One takes the arrows: the other finds none, and sees none.
    p.act("Alex", id, Act::Shift(SlotRef::Chest(0), false));
    p.act("Host", id, Act::Click(SlotRef::Chest(0), false));
    assert_eq!(p.session("Host").inventory.cursor, None);
    p.act("Host", id, Act::Click(SlotRef::Chest(2), false));
    p.act("Alex", id, Act::Click(SlotRef::Chest(2), false));
    assert_eq!(p.session("Alex").inventory.cursor, None);
    // The owner changes it while both look.
    let menus = p.game().mod_menus.clone();
    menus.set_title(id, Text::from("Closing soon")).unwrap();
    menus.set_slot(id, 1, Slot::new(Rule::Button, stack(Item::DIAMOND, 1))).unwrap();
    let shown = p.snapshot()[1].to_string();
    assert!(shown.contains("Closing soon"), "{shown}");
    p.act("Alex", id, Act::Click(SlotRef::Chest(1), false));
    let click = What::Clicked { slot: 1, button: 0, click: Click::Pickup };
    assert_eq!(p.events(), [(alex, click)]);
    // One leaving doesn't end it for the other.
    p.game().toggle_inventory();
    assert_eq!(p.game().mod_menus.view(id).unwrap().viewers, [alex]);
    menus.close(id, None).unwrap();
    p.settle();
    assert_eq!(p.events(), [(host, What::Closed), (alex, What::Closed)]);
    assert_eq!((p.count(Item::ARROW, id), p.count(Item::STICK, id), p.count(Item::DIAMOND, id)), (10, 6, 0));
}

/// A guest's clicks for the screen before the menu don't land on it, and
/// nothing it can send does more than click.
#[test]
fn a_guests_stale_or_hostile_clicks_do_nothing() {
    let mut p = Party::dedicated("stale");
    p.alex.send(Packet::Command("inventory".into())).unwrap();
    p.heard();
    let id = p.create(OnClose::Return);
    let player = p.id("Alex");
    p.game().open_mod_menu(player, id).unwrap();
    let before = p.game().mod_menus.view(id).unwrap();
    for act in [Act::Click(SlotRef::Chest(0), false), Act::Shift(SlotRef::Chest(4), false)] {
        p.act("Alex", id, act);
    }
    p.act("Alex", id, Act::Throw(SlotRef::Chest(0), true));
    assert_eq!(p.game().mod_menus.view(id).unwrap(), before);
    assert_eq!(p.events(), []);

    let serial = p.snapshot()[1]["serial"].as_u64().unwrap();
    for command in ["menu_shown", "menu_shown x", "menu_shown -1", "menu_shown 99999999999"] {
        p.alex.send(Packet::Command(command.into())).unwrap();
    }
    p.act("Alex", id, Act::Click(SlotRef::Chest(0), false));
    assert_eq!(p.game().mod_menus.view(id).unwrap(), before);
    p.alex.send(Packet::Command(format!("menu_shown {serial}"))).unwrap();
    for command in [
        "slot_clone 200",
        "slot_clone",
        "slot_clone x",
        "slot_swap 209 0",
        "slot_swap 253 40",
        "slot_throw 252 1",
        "drag even 209 253 65535",
        "collect 253 0",
    ] {
        p.alex.send(Packet::Command(command.into())).unwrap();
    }
    for slot in [209, 253, 254, u16::MAX] {
        let click = |shift| Packet::Click { slot, right: false, shift, revision: 0, grid_size: 2, selected: None };
        p.alex.send(click(false)).unwrap();
        p.alex.send(click(true)).unwrap();
    }
    p.heard();
    assert_eq!(p.game().mod_menus.view(id).unwrap(), before);
    assert_eq!(p.session("Alex").inventory, Default::default());
    p.act("Alex", id, Act::Click(SlotRef::Chest(0), false));
    assert_eq!(p.session("Alex").inventory.cursor, Some(stack(Item::ARROW, 10)), "its own clicks count");

    // A flood of clicks leaves the newest events, and no more.
    for _ in 0..MAX_CLICKS + 50 {
        p.game().agent_screen("Alex", &mut Container::Mod(id), |s| s.throw_slot(SlotRef::Chest(4), false));
        p.session("Alex").mod_menu().unwrap().press(4, Click::Pickup, 0);
    }
    assert_eq!(p.events().len(), MAX_CLICKS);
}

/// A menu asked for in the middle of a level's tick opens after it, and
/// one that can't be shown says so.
#[test]
fn a_menu_opened_inside_a_tick_waits_for_its_end() {
    let mut p = Party::dedicated("waiting");
    let player = p.id("Alex");
    let id = p.create(OnClose::Return);
    p.game().unattended = true;
    for _ in 0..MAX_WAITING {
        p.game().open_mod_menu(player, id).unwrap();
    }
    assert_eq!(p.game().open_mod_menu(player, id), Err(MenuError::Full));
    assert_eq!(p.game().open_mod_menu(player, 77), Err(MenuError::NoMenu(77)));
    assert!(!p.looking("Alex", id));
    p.game().unattended = false;
    p.game().show_waiting_menus();
    assert!(p.looking("Alex", id));
    assert_eq!(p.game().mod_menus.view(id).unwrap().viewers, [player], "once");
    p.game().mod_menus.close(id, None).unwrap();
    p.settle();

    p.session("Alex").set_mode(GameMode::Spectator);
    let id = p.create(OnClose::Return);
    assert_eq!(p.game().open_mod_menu(player, id), Err(MenuError::CantOpen));
    assert_eq!(p.game().mod_menus.view(id).unwrap().viewers, []);
}
