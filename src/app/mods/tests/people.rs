//! v1.13 Track 13: the `player`, `menu` and `dialog` operations and their
//! events, for the host, a split-screen player and a guest over a real
//! connection, in one level and in two.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use glam::IVec3;
use voxelcraft::commands::offline_uuid;
use voxelcraft::lan::{Connection, Packet};
use voxelcraft::mods::values::read_item;
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::menus::OnClose;

use super::*;
use crate::app::dimension::Arrival;
use crate::app::hud::SlotRef;
use crate::app::pad_menu::Menu;
use crate::entity::Entities;
use crate::inventory::Stack;
use crate::item::Item;

const EVERYONE: [&str; 3] = ["Host", "Player2", "Alex"];

/// A world with the witness mod and its players.
struct Stage {
    game: Option<Game>,
    alex: Connection,
    /// When Alex last sent something: a quiet guest is dropped.
    pinged: Instant,
    /// Everything Alex was sent that a test may ask for.
    mail: Vec<Packet>,
    /// How many of the witness's events were read.
    read: usize,
    folder: Folder,
}

impl Drop for Stage {
    fn drop(&mut self) {
        // Before its folder goes.
        self.game = None;
    }
}

fn witness() -> Vec<u8> {
    wat::parse_str(include_str!("../../../../tests/fixtures/mods/witness.wat")).unwrap()
}

impl Stage {
    /// A host, a split-screen player and a guest.
    fn new(name: &str) -> Stage {
        let mut stage = Stage::dedicated(name);
        let game = stage.game();
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        game.virtual_pad("none");
        for who in EVERYONE {
            stage.session(who).inventory = Default::default();
        }
        stage
    }

    /// A dedicated server with the guest alone.
    fn dedicated(name: &str) -> Stage {
        let folder = Folder::new(&format!("people-{name}"));
        folder.add("witness", &witness());
        let mut game = start_test_server(&folder.0);
        let alex = join_player(&mut game, "Alex");
        let mut stage = Stage { game: Some(game), alex, pinged: Instant::now(), mail: Vec::new(), read: 0, folder };
        stage.session("Alex").inventory = Default::default();
        stage
    }

    /// The server stops, and starts again with Alex back.
    fn reopen(&mut self) {
        assert!(self.game().stop_server());
        self.game = None;
        self.game = Some(start_test_server(&self.folder.0));
        self.alex = join_player(self.game.as_mut().unwrap(), "Alex");
        self.mail.clear();
        self.read = 0;
        self.game().mods.server.with_me("witness", |me| {
            for key in me.storage.keys("").map(str::to_owned).collect::<Vec<_>>() {
                me.storage.delete(&key);
            }
        });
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

    /// The witness runs an operation now, and its effects are applied.
    fn op(&mut self, request: Value) -> Result<Value, String> {
        let game = self.game();
        game.mods.server.refill();
        let mods = game.mods.server.clone();
        let mut view = game.mod_view();
        let answer = game
            .with_command_server(None, |server, _| {
                mods.call("witness", Event::Message, request.clone(), Some(Access { server, view: &mut view }))
            })
            .unwrap();
        game.apply_mod_changes(view);
        let reply = answer.unwrap_or_else(|e| panic!("{request}: {e}")).expect("a reply");
        match reply.get("ok") {
            Some(v) => Ok(v.clone()),
            None => Err(reply["error"].as_str().unwrap_or_else(|| panic!("{request}: {reply}")).to_owned()),
        }
    }

    fn ok(&mut self, request: Value) -> Value {
        self.op(request.clone()).unwrap_or_else(|e| panic!("{request}: {e}"))
    }

    fn err(&mut self, request: Value) -> String {
        self.op(request.clone()).map(|v| panic!("{request} worked: {v}")).unwrap_err()
    }

    /// The witness's events since the last time, without the tick.
    fn events(&mut self) -> Vec<Value> {
        self.game().poll_mods();
        let from = self.read;
        let mods = &self.game().mods.server;
        let mut all = mods
            .with_me("witness", |me| {
                let keys: Vec<String> = me.storage.keys("").map(str::to_owned).collect();
                keys.iter().map(|k| me.storage.get(k).unwrap()).collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.read = all.len();
        let mut new = all.split_off(from);
        for e in &mut new {
            e.as_object_mut().unwrap().remove("tick");
        }
        new
    }

    /// Reads what Alex was sent.
    fn collect(&mut self) {
        if self.pinged.elapsed() > Duration::from_secs(2) {
            self.pinged = Instant::now();
            let ping = Packet::CommandSuggestion { id: 1, command: "/".into() };
            let _ = self.alex.send(ping).and_then(|()| self.alex.flush());
        }
        self.mail.extend(self.alex.poll().unwrap_or_default());
    }

    /// Waits until the game has read everything Alex has sent.
    fn heard(&mut self) {
        self.alex.send(Packet::Command("/list".into())).unwrap();
        self.alex.flush().unwrap();
        self.until("Alex is answered", |p| match p {
            Packet::Chat(line) => line.starts_with("There are "),
            Packet::StyledChat(json) => voxelcraft::text::decode(json).as_str().starts_with("There are "),
            _ => false,
        });
    }

    /// Runs the network until Alex gets a packet `f` wants, and returns it.
    fn until(&mut self, what: &str, f: impl Fn(&Packet) -> bool) -> Packet {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(i) = self.mail.iter().position(&f) {
                return self.mail.remove(i);
            }
            self.game().poll_lan();
            self.game().send_lan_state();
            self.collect();
            let there = self.game().online_guests();
            assert!(Instant::now() < deadline, "{what}; guests: {there:?}, Alex: {:?}", self.alex.poll().err());
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The part `key` of Alex's next snapshot that has it.
    fn snapshot(&mut self, key: &str) -> Value {
        self.mail.retain(|p| !matches!(p, Packet::State(_)));
        let Packet::State(state) = self.until(key, |p| matches!(p, Packet::State(s) if !s[key].is_null())) else {
            unreachable!()
        };
        state[key].clone()
    }

    /// Alex's client says it shows the menu the host has open for it.
    fn say_shown(&mut self) {
        let container = self.snapshot("container");
        assert_eq!(container["kind"], "mod", "{container}");
        self.alex.send(Packet::Command(format!("menu_shown {}", container["serial"]))).unwrap();
        self.heard();
    }

    /// A click on slot `i` of menu `id`, as each player's own screen makes
    /// it.
    fn click(&mut self, who: &str, id: u32, i: usize, shift: bool) {
        self.click_on(who, id, SlotRef::Chest(i), shift);
    }

    fn click_on(&mut self, who: &str, id: u32, slot: SlotRef, shift: bool) {
        match who {
            "Host" => self.game().with_screen(|s| match shift {
                true => s.quick_move_with(slot, false),
                false => _ = s.click_slot_selected(slot, false, None),
            }),
            "Player2" => self
                .game()
                .with_player_level(who, |g| g.pad_click(0, who, Container::Mod(id), slot, shift, false))
                .unwrap(),
            _ => {
                let slot = crate::app::lan::encode_slot(slot).unwrap();
                let click = Packet::Click { slot, right: false, shift, revision: 0, grid_size: 2, selected: None };
                self.alex.send(click).unwrap();
                self.heard();
            }
        }
    }

    /// Whether a mod menu is on `who`'s screen.
    fn on_screen(&mut self, who: &str) -> Option<u32> {
        let open = self.session(who).mod_menu().map(|m| m.id());
        let shown = match who {
            "Host" => {
                let game = self.game();
                match game.body.container {
                    Container::Mod(id) if game.inventory_open => Some(id),
                    _ => None,
                }
            }
            "Player2" => self.game().pads.mod_menu(who),
            // One that was on its way already may come first.
            _ => {
                let deadline = Instant::now() + Duration::from_secs(20);
                loop {
                    let container = self.snapshot("container");
                    let shown = (container["kind"] == "mod").then(|| container["id"].as_u64().unwrap() as u32);
                    if shown == open || Instant::now() > deadline {
                        break shown;
                    }
                }
            }
        };
        assert_eq!(open, shown, "{who}'s screen shows the menu they have");
        shown
    }

    /// Opens a menu with the usual slots and has Alex say so.
    fn show(&mut self, who: &str, on_close: &str, name: &str) -> u32 {
        let menu = self.ok(json!({
            "op": "menu.show", "player": offline_uuid(who), "rows": 1, "title": {"text": "Shop", "color": "gold"},
            "rest": "locked", "on_close": on_close, "name": name,
            "slots": [
                {"slot": 0, "kind": "normal", "item": {"id": "arrow", "count": 10}},
                {"slot": 1, "kind": "normal"},
                {"slot": 2, "kind": "output", "item": {"id": "stick", "count": 6}},
                {"slot": 3, "item": {"id": "arrow", "count": 5}},
                {"slot": 4, "kind": "button", "item": "diamond"},
            ],
        }));
        let id = menu["menu"].as_u64().unwrap() as u32;
        assert_eq!(self.on_screen(who), Some(id));
        if who == "Alex" {
            self.say_shown();
        }
        id
    }

    /// The checks every tick makes on the open screens.
    fn settle(&mut self) {
        let game = self.game();
        if game.has_host() {
            game.update_items();
        }
        game.drive_pads(0.05);
        game.drive_lan(0.05);
        for i in 0..game.levels.len() {
            game.with_level(i, |g| {
                g.drive_lan(0.05);
                g.drive_pads(0.05);
            });
        }
    }

    /// Every item that is really somewhere: on a player, on the ground, in
    /// a menu or put away.
    fn total(&mut self) -> BTreeMap<String, i64> {
        fn person(s: &PlayerSession, add: &mut impl FnMut(&Stack)) {
            let i = &s.inventory;
            i.slots.iter().chain(&i.armor).chain([&i.cursor, &i.offhand]).flatten().for_each(&mut *add);
            s.ender.slots.iter().flatten().for_each(add);
        }
        fn ground(e: &Entities, add: &mut impl FnMut(&Stack)) {
            e.items.iter().for_each(|i| add(&i.stack));
        }
        let mut out = BTreeMap::new();
        let mut add = |s: &Stack| *out.entry(id_of(s)).or_default() += i64::from(s.count);
        let game = self.game();
        if game.has_host() {
            person(&game.session, &mut add);
        }
        game.online_bots().for_each(|(_, b)| person(&b.agent.session, &mut add));
        ground(&game.mobs.entities, &mut add);
        game.levels.iter().for_each(|l| ground(&l.entities, &mut add));
        for (id, _) in game.mod_menus.viewers(None) {
            let menu = game.mod_menus.view(id).unwrap();
            if menu.on_close != OnClose::Keep {
                menu.slots.iter().filter(|s| s.rule.may_pickup()).filter_map(|s| s.stack.as_ref()).for_each(&mut add);
            }
        }
        for name in ["bag", "chest"] {
            game.mod_menus.kept("witness", name).iter().for_each(&mut add);
        }
        out
    }

    fn count(&mut self, item: &str) -> i64 {
        self.total().get(&format!("minecraft:{item}")).copied().unwrap_or(0)
    }
}

fn id_of(s: &Stack) -> String {
    voxelcraft::mods::values::item_json(Some(s))["id"].as_str().unwrap().to_owned()
}

fn stack(item: Item, n: u8) -> Option<Stack> {
    Some(Stack::new(item, n))
}

fn uuid(who: &str) -> String {
    offline_uuid(who)
}

/// Every player operation for each kind of player, and for a guest in
/// another level.
#[test]
fn player_operations_work_for_every_kind_of_player() {
    let mut s = Stage::new("all");
    for (who, kind) in [("Host", "host"), ("Player2", "seat"), ("Alex", "guest"), ("Alex away", "guest")] {
        let away = who == "Alex away";
        let who = who.split(' ').next().unwrap();
        let at = s.session(who).player.pos;
        if away {
            s.game().open_level(Dimension::Nether);
            s.game().run_console_command("execute in the_nether run tp Alex 0 100 0");
            s.game().resolve_player_trips();
        }
        let player = uuid(who);
        s.session(who).inventory = Default::default();
        s.session(who).vitals.xp = Default::default();
        s.session(who).vitals.hunger.food = 20.0;

        let got = s.ok(json!({"op": "player.get", "player": player}));
        assert_eq!((&got["player"], &got["name"], &got["kind"]), (&json!(player), &json!(who), &json!(kind)));
        let level = if away { "minecraft:the_nether" } else { "minecraft:overworld" };
        assert_eq!(
            (&got["level"], &got["dead"], &got["health"]),
            (&json!(level), &json!(false), &json!(20.0)),
            "{who}"
        );
        assert_eq!((&got["food"], &got["max_health"], &got["selected"]), (&json!(20.0), &json!(20.0), &json!(0)));
        if !away {
            assert_eq!(got["pos"], json!([at.x, at.y, at.z]));
            assert_eq!(got["in_level"], true);
        }
        assert_eq!(got["experience"], json!({"level": 0, "points": 0, "progress": 0.0, "total": 0}));
        for flag in ["sneaking", "sprinting", "flying", "on_ground"] {
            assert!(got[flag].is_boolean(), "{flag}");
        }
        assert_eq!((&got["main_hand"], &got["off_hand"]), (&Value::Null, &Value::Null));
        assert_eq!(got["rotation"].as_array().unwrap().len(), 2);
        let list = s.ok(json!({"op": "player.list"}));
        let names: Vec<_> = list.as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Host", "Alex", "Player2"]);
        let one = list.as_array().unwrap().iter().find(|p| p["name"] == who).unwrap();
        assert!(one.as_object().unwrap().iter().all(|(k, v)| got[k] == *v), "{one} is the short form of {got}");

        // Give, take and the slots.
        let gave = s.ok(json!({"op": "player.give", "player": player, "item": {"id": "arrow", "count": 3}}));
        assert_eq!(gave, json!({"given": 3, "dropped": 0, "left": 0}), "{who}");
        s.ok(json!({"op": "player.give", "player": player, "item": "diamond_sword[damage=5]".split('[').next().unwrap()}));
        assert_eq!(s.session(who).inventory.slots[0], stack(Item::ARROW, 3), "{who}");
        let taken = s.ok(json!({"op": "player.take", "player": player, "item": "#minecraft:arrows", "count": 2}));
        assert_eq!(taken, json!({"taken": 2, "left": 1}), "{who}");
        let old = s.ok(json!({"op": "player.set_slot", "player": player, "slot": "weapon.offhand", "item": "shield"}));
        assert_eq!(old, Value::Null);
        let old = s.ok(json!({
            "op": "player.set_slot", "player": player, "slot": "hotbar.0", "item": {"id": "stick", "count": 4}
        }));
        assert_eq!(old, json!({"id": "minecraft:arrow", "count": 1}), "{who}");
        let old = s.ok(json!({"op": "player.set_slot", "player": player, "slot": "armor.head", "item": "iron_helmet"}));
        assert_eq!(old, Value::Null);
        let slots = s.ok(json!({"op": "player.inventory", "player": player}));
        assert_eq!(slots.as_object().unwrap().len(), 9 + 27 + 4 + 1 + 1);
        assert_eq!(slots["hotbar.0"], json!({"id": "minecraft:stick", "count": 4}));
        assert_eq!(slots["armor.head"]["id"], "minecraft:iron_helmet");
        assert_eq!(slots["weapon.offhand"]["id"], "minecraft:shield");
        assert_eq!((&slots["inventory.26"], &slots["player.cursor"]), (&Value::Null, &Value::Null));
        let some =
            s.ok(json!({"op": "player.inventory", "player": player, "slots": ["weapon.mainhand", "enderchest.*"]}));
        assert_eq!(some.as_object().unwrap().len(), 1 + 27);
        assert_eq!(some["weapon.mainhand"], slots["hotbar.0"]);

        // What isn't an item.
        let mode = |mode: &str| json!({"op": "player.game_mode", "player": player, "mode": mode});
        let was = s.ok(json!({"op": "player.game_mode", "player": player}));
        assert_eq!(s.ok(mode("creative")), "creative");
        assert_eq!(s.session(who).mode, GameMode::Creative, "{who}");
        assert_eq!(s.ok(mode(was.as_str().unwrap())), was);
        let xp = s.ok(json!({"op": "player.experience", "player": player, "levels": 5}));
        assert_eq!(xp["level"], 5);
        let xp = s.ok(json!({"op": "player.experience", "player": player, "points": 3}));
        assert_eq!((&xp["level"], &xp["points"]), (&json!(5), &json!(3)));
        assert_eq!(s.session(who).vitals.xp.level, 5, "{who}");
        let ate = s.ok(json!({"op": "player.hunger", "player": player, "food": 7, "saturation": 20}));
        assert_eq!(ate, json!({"food": 7.0, "saturation": 7.0, "exhaustion": ate["exhaustion"]}));
        let key = "minecraft:story/mine_stone";
        let done = s.ok(json!({"op": "player.advancement", "player": player, "advancement": key, "grant": true}));
        assert_eq!((&done["done"], &done["changed"]), (&json!(true), &json!(true)), "{who}");
        let again = s.ok(json!({"op": "player.advancement", "player": player, "advancement": key, "grant": true}));
        assert_eq!((&again["done"], &again["changed"]), (&json!(true), &json!(false)));
        let undone = s.ok(json!({"op": "player.advancement", "player": player, "advancement": key, "grant": false}));
        assert_eq!((&undone["done"], &undone["changed"]), (&json!(false), &json!(true)));
        let spawn = s.ok(json!({"op": "player.spawn_point", "player": player, "pos": [4, 70, -3], "yaw": 90}));
        assert_eq!(
            spawn,
            json!({"kind": "point", "level": "minecraft:overworld", "pos": [4, 70, -3], "yaw": 90.0, "pitch": 0.0})
        );
        assert_eq!(s.session(who).spawn_point, Some(IVec3::new(4, 70, -3)));
        let moved = s.ok(json!({"op": "player.spawn_point", "player": player, "level": "minecraft:the_end",
            "pos": [4, 70, -3]}));
        assert_eq!(moved["level"], "minecraft:the_end");
        assert_eq!(s.session(who).personal_spawn_dimension(), Some(Dimension::End));
        assert_eq!(s.ok(json!({"op": "player.spawn_point", "player": player, "clear": true})), Value::Null);
        assert_eq!(s.session(who).spawn_point, None);
        assert_eq!(s.session(who).saved_spawn_dimension(), None);
    }
    // What `/gamemode` tells a guest's screen came to the guest too.
    assert!(s.game().save_error.is_none());
}

/// What doesn't fit is told, or on the ground, and never both or neither.
#[test]
fn a_full_inventory_loses_nothing() {
    let mut s = Stage::new("full");
    for who in EVERYONE {
        s.session(who).inventory.slots = [stack(Item::STICK, 64); 36];
        s.session(who).inventory.slots[5] = stack(Item::ARROW, 60);
        let give =
            |drop: bool| json!({"op": "player.give", "player": uuid(who), "item": "arrow", "count": 100, "drop": drop});
        let before = s.count("arrow");
        assert_eq!(s.ok(give(false)), json!({"given": 4, "dropped": 0, "left": 96}), "{who}");
        assert_eq!(s.count("arrow"), before + 4);
        let ground = s.game().mobs.entities.items.len();
        assert_eq!(s.ok(give(true)), json!({"given": 0, "dropped": 100, "left": 0}), "{who}");
        assert_eq!(s.count("arrow"), before + 104);
        assert!(s.game().mobs.entities.items.len() > ground);
        // As many as are there, all or nothing, and only counted.
        let take = |more: Value| {
            let mut v = json!({"op": "player.take", "player": uuid(who), "item": "minecraft:arrow"});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            v
        };
        assert_eq!(s.ok(take(json!({"count": 0}))), json!({"taken": 0, "left": 64}));
        assert_eq!(s.ok(take(json!({"count": 65, "whole": true}))), json!({"taken": 0, "left": 64}));
        assert_eq!(s.ok(take(json!({"count": 65}))), json!({"taken": 64, "left": 0}));
        assert_eq!(s.ok(take(json!({"all": true}))), json!({"taken": 0, "left": 0}));
        assert_eq!(s.count("arrow"), before + 40);
    }
}

/// An item object has to be the same in everything but its count.
#[test]
fn take_tells_items_apart_by_their_components() {
    let mut s = Stage::dedicated("apart");
    let player = uuid("Alex");
    let named = json!({"id": "stick", "count": 2, "components": {"custom_name": "Wand"}});
    s.ok(json!({"op": "player.give", "player": player, "item": {"id": "stick", "count": 5}}));
    s.ok(json!({"op": "player.give", "player": player, "item": named}));
    assert_eq!(s.ok(json!({"op": "player.take", "player": player, "item": named})), json!({"taken": 2, "left": 0}));
    let plain = json!({"op": "player.take", "player": player, "item": {"id": "stick"}, "all": true});
    assert_eq!(s.ok(plain), json!({"taken": 5, "left": 0}));
    // As text it is what `/clear` takes.
    s.ok(json!({"op": "player.give", "player": player, "item": named}));
    let text = json!({"op": "player.take", "player": player, "item": "stick", "all": true});
    assert_eq!(s.ok(text), json!({"taken": 2, "left": 0}));
}

/// Messages, titles and the action bar on each kind of screen.
#[test]
fn texts_reach_every_screen() {
    let mut s = Stage::new("texts");
    let styled = json!({"text": "Hello ", "color": "red", "extra": [{"selector": "@s"}]});
    let told = s.ok(json!({"op": "player.message", "all": true, "text": styled}));
    assert_eq!(told, 3);
    // `@s` is nobody for the server, so this is one line for all.
    let lines: Vec<String> = s.game().console.lines.iter().map(|l| l.as_str().to_owned()).collect();
    assert_eq!(lines.iter().filter(|l| l.starts_with("Hello")).count(), 1, "one chat for the host and the seat");
    s.until("the line", |p| matches!(p, Packet::StyledChat(json) if json.contains("Hello") && json.contains("red")));

    s.ok(json!({"op": "player.message", "player": uuid("Alex"), "text": "only you"}));
    s.until("the plain line", |p| matches!(p, Packet::Chat(line) if line == "only you"));
    assert!(!s.game().console.lines.iter().any(|l| l.contains("only you")));
    // Longer than a plain chat line can be, and still whole.
    let long = "word ".repeat(1_000);
    s.ok(json!({"op": "player.message", "player": uuid("Alex"), "text": long}));
    s.until("the long line", |p| matches!(p, Packet::StyledChat(j) if voxelcraft::text::decode(j).as_str() == long));

    let title = |who: &str| {
        json!({"op": "player.title", "player": uuid(who), "title": "Day 3", "subtitle": {"text": "again", "bold": true},
            "times": [5, 40, 5], "reset": true})
    };
    s.ok(title("Host"));
    let titles = &s.game().titles;
    assert_eq!((titles.title.as_str(), titles.subtitle.as_str()), ("Day 3", "again"));
    s.ok(title("Alex"));
    s.ok(json!({"op": "player.actionbar", "player": uuid("Alex"), "text": "below"}));
    // A flood of them in one tick leaves the last, and room for the rest.
    for i in 0..200 {
        s.ok(json!({"op": "player.actionbar", "players": [uuid("Alex")], "text": format!("n {i}")}));
    }
    let shown = s.snapshot("shown");
    let kinds: Vec<_> = shown.as_array().unwrap().iter().map(|v| v[0].as_str().unwrap()).collect();
    assert_eq!(kinds, ["reset", "times", "subtitle", "title", "actionbar"]);
    assert_eq!((&shown[1], &shown[4][1]), (&json!(["times", 5, 40, 5]), &json!("n 199")));
    s.ok(json!({"op": "player.actionbar", "player": uuid("Player2"), "text": "seat"}));
    assert_eq!(s.game().titles.action_bar.as_str(), "seat");

    // Only so much goes to one player in a tick.
    let kilobytes = "x".repeat(8_000);
    let send = json!({"op": "player.message", "player": uuid("Alex"), "text": kilobytes});
    let sent = (0..100).take_while(|_| s.op(send.clone()).is_ok()).count();
    assert!((5..=17).contains(&sent), "{sent}");
    assert_eq!(s.err(send.clone()), "too much was sent to Alex in this tick");
    s.ok(json!({"op": "player.message", "player": uuid("Host"), "text": "others still hear"}));
    s.game().tick();
    s.ok(send);
}

/// Requests that aren't right say so, change nothing and stop nobody.
#[test]
fn wrong_player_requests_are_errors() {
    let mut s = Stage::new("wrong");
    let host = uuid("Host");
    s.session("Host").inventory.slots[0] = stack(Item::ARROW, 9);
    let before = (s.total(), s.session("Host").inventory.clone());
    let deep = (0..2_000).fold(json!("x"), |v, _| json!({"text": "", "extra": [v]}));
    let cases = [
        (json!({"op": "player.get"}), "\"player\" must be text"),
        (json!({"op": "player.get", "player": "Host"}), "there is no player \"Host\""),
        (json!({"op": "player.get", "player": uuid("Nobody")}), "there is no player"),
        (json!({"op": "player.get", "player": "x".repeat(10_000)}), "there is no player \"xxx"),
        (json!({"op": "player.message", "text": "x"}), "say who it is for"),
        (json!({"op": "player.message", "all": true, "player": host, "text": "x"}), "say who it is for"),
        (json!({"op": "player.message", "players": [host, 5], "text": "x"}), "a list of texts"),
        (json!({"op": "player.message", "players": vec![&host; 257], "text": "x"}), "256 at most"),
        (json!({"op": "player.message", "player": host}), "\"text\" must be text or a text component"),
        (json!({"op": "player.message", "player": host, "text": {"color": "red"}}), "the text can't be read"),
        (json!({"op": "player.message", "player": host, "text": deep}), ""),
        (json!({"op": "player.message", "player": host, "text": "x".repeat(9_000)}), "longer than 8 KiB"),
        (json!({"op": "player.actionbar", "player": host, "text": "x".repeat(3_000)}), "longer than 2 KiB"),
        (json!({"op": "player.title", "player": host}), "give at least one"),
        (json!({"op": "player.title", "player": host, "times": [1, 2]}), "list of three"),
        (json!({"op": "player.title", "player": host, "times": [1, 2, -3]}), "whole numbers of ticks"),
        (json!({"op": "player.give", "player": host}), "\"item\" is empty"),
        (json!({"op": "player.give", "player": host, "item": "moon"}), "there is no item \"moon\""),
        (json!({"op": "player.give", "player": host, "item": "arrow", "count": 0}), "from 1 to 6400"),
        (json!({"op": "player.give", "player": host, "item": "arrow", "count": 6401}), "from 1 to 6400"),
        (json!({"op": "player.give", "player": host, "item": {"id": "arrow", "count": 65}}), "stacks to 64"),
        (json!({"op": "player.take", "player": host}), "\"item\" must be an item"),
        (json!({"op": "player.take", "player": host, "item": "arrow", "count": -1}), "from 0 to"),
        (json!({"op": "player.take", "player": host, "item": "#moons"}), ""),
        (json!({"op": "player.take", "player": host, "item": "arrow[["}), ""),
        (json!({"op": "player.take", "player": host, "item": {"id": "arrow", "count": 0}}), "\"item\" is empty"),
        (json!({"op": "player.inventory", "player": host, "slots": ["hotbar.9"]}), "no slot \"hotbar.9\""),
        (json!({"op": "player.inventory", "player": host, "slots": ["horse.saddle"]}), "no slot"),
        (json!({"op": "player.inventory", "player": host, "slots": "hotbar.*"}), "must be a list"),
        (json!({"op": "player.set_slot", "player": host, "slot": "hotbar.*", "item": null}), "more than one slot"),
        (json!({"op": "player.set_slot", "player": host, "slot": "hotbar.0"}), "or null to empty"),
        (json!({"op": "player.set_slot", "player": host, "slot": "armor.feet", "item": "arrow"}), "can't be worn"),
        (json!({"op": "player.game_mode", "player": host, "mode": "god"}), "must be survival"),
        (json!({"op": "player.experience", "player": host, "points": 1, "levels": 1}), "not both"),
        (json!({"op": "player.experience", "player": host, "points": 7, "set": true}), "has room for"),
        (json!({"op": "player.experience", "player": host, "levels": -1, "set": true}), "from 0 to"),
        (json!({"op": "player.hunger", "player": host, "food": 21}), "from 0 to 20"),
        (json!({"op": "player.hunger", "player": host, "saturation": -1}), "from 0 to 20"),
        (json!({"op": "player.hunger", "player": host, "exhaustion": "much"}), "must be a number"),
        (json!({"op": "player.advancement", "player": host, "advancement": "a:b"}), "no advancement \"a:b\""),
        (
            json!({"op": "player.advancement", "player": host, "advancement": "story/mine_stone", "criterion": "x"}),
            "no criterion \"x\"",
        ),
        (json!({"op": "player.spawn_point", "player": host, "pos": [0, 4_000, 0]}), "outside the world"),
        (json!({"op": "player.spawn_point", "player": host, "pos": [0, 70, 0], "yaw": 400}), "from -180 to 180"),
        (json!({"op": "player.spawn_point", "player": host, "pos": [0, 70, 0], "clear": true}), "not both"),
        (json!({"op": "player.kick", "player": host}), "is the host and can't be kicked"),
        (json!({"op": "player.kick", "player": uuid("Player2")}), "plays at the host's computer"),
        (json!({"op": "player.fly", "player": host}), "there is no operation \"player.fly\""),
    ];
    for (request, wanted) in cases {
        let said = s.err(request.clone());
        assert!(said.contains(wanted), "{request}: {said}");
        assert!(said.len() < 400, "{said}");
    }
    assert_eq!((s.total(), s.session("Host").inventory.clone()), before);
    let host = s.session("Host");
    assert_eq!((host.spawn_point, host.vitals.xp.level, host.mode), (None, 0, host.mode));
    assert!(s.game().mods.server.is_running("witness"));
}

/// A text that would grow without end, or look through the whole world.
#[test]
fn hostile_texts_and_dialogs_are_bounded() {
    let mut s = Stage::new("hostile");
    let host = uuid("Host");
    // Each level says the one inside it twice.
    let bomb =
        (0..40).fold(json!("boom"), |v, _| json!({"translate": "%1$s%1$s", "fallback": "%1$s%1$s", "with": [v]}));
    let started = Instant::now();
    for op in ["player.message", "player.actionbar"] {
        s.err(json!({"op": op, "player": host, "text": bomb}));
    }
    let notice = |title: &Value| json!({"type": "minecraft:notice", "title": title});
    let show = |dialog: Value| json!({"op": "dialog.show", "player": host, "dialog": dialog});
    assert_eq!(s.err(show(notice(&bomb))), "\"dialog\" is longer than 64 KiB");
    assert_eq!(s.err(show(notice(&json!("x".repeat(70_000))))), "\"dialog\" is longer than 64 KiB");
    s.err(json!({"op": "menu.show", "player": host, "rows": 1, "title": bomb}));
    let nbt: Vec<_> = (0..50).map(|_| json!({"nbt": "Inventory", "entity": "@e"})).collect();
    s.err(json!({"op": "player.message", "player": host, "text": nbt}));
    let nested = (0..500)
        .fold(notice(&json!("x")), |d, _| json!({"type": "minecraft:dialog_list", "title": "x", "dialogs": [d]}));
    let _ = s.op(show(nested));
    for dialog in [
        json!({}),
        json!([]),
        json!(5),
        json!("no:such"),
        json!("Not An Id"),
        json!({"type": "minecraft:notice"}),
        json!({"type": "minecraft:multi_action", "title": "x", "actions": []}),
    ] {
        s.err(show(dialog));
    }
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    assert!(s.game().mods.server.is_running("witness"));
    assert!(!s.game().menu.is_open());
}

/// The dead keep what death leaves them, and those between levels get what
/// needs no level.
#[test]
fn the_dead_and_those_between_levels() {
    let mut s = Stage::new("dead");
    for who in EVERYONE {
        s.session(who).inventory.slots[3] = stack(Item::STICK, 7);
        s.game().run_console_command(&format!("kill {who}"));
        s.settle();
        let player = uuid(who);
        let before = s.total();
        for request in [
            json!({"op": "player.give", "player": player, "item": "arrow"}),
            json!({"op": "player.take", "player": player, "item": "arrow"}),
            json!({"op": "player.set_slot", "player": player, "slot": "hotbar.0", "item": "arrow"}),
            json!({"op": "player.experience", "player": player, "levels": 1}),
            json!({"op": "player.hunger", "player": player, "food": 1}),
            json!({"op": "menu.show", "player": player, "rows": 1, "slots": [{"slot": 0, "item": "arrow"}]}),
        ] {
            assert_eq!(s.err(request), format!("{who} is dead"));
        }
        assert_eq!(s.total(), before);
        assert_eq!(s.ok(json!({"op": "player.get", "player": player}))["dead"], true);
        s.ok(json!({"op": "player.message", "player": player, "text": "still here"}));
        s.ok(json!({"op": "player.inventory", "player": player}));
        s.ok(json!({"op": "player.spawn_point", "player": player, "pos": [1, 80, 1]}));
        s.ok(json!({"op": "player.experience", "player": player}));
    }

    let mut s = Stage::dedicated("between");
    let player = uuid("Alex");
    s.game().open_level(Dimension::Nether);
    s.game().run_console_command("execute in the_nether run tp Alex 0 100 0");
    assert_eq!(s.game().player_trips.len(), 1, "on the way");
    let got = s.ok(json!({"op": "player.get", "player": player}));
    assert_eq!((&got["in_level"], &got["level"]), (&json!(false), &json!("minecraft:the_nether")));
    let gave = s.ok(json!({"op": "player.give", "player": player, "item": "arrow", "count": 2_400, "drop": true}));
    assert_eq!(gave, json!({"given": 2_304, "dropped": 0, "left": 96}), "no ground to drop it on");
    assert_eq!(s.count("arrow"), 2_304);
    s.ok(json!({"op": "player.take", "player": player, "item": "arrow", "all": true}));
    s.ok(json!({"op": "player.message", "player": player, "text": "bon voyage"}));
    let menu = json!({"op": "menu.show", "player": player, "rows": 1});
    assert_eq!(s.err(menu), "Alex is between levels");
    // A dialog can be shown and answered on the way.
    let dialog = json!({"type": "minecraft:notice", "title": "Hi",
        "action": {"label": "OK", "action": {"type": "custom", "id": "a:ok"}}});
    s.ok(json!({"op": "dialog.show", "player": player, "dialog": dialog}));
    s.until("the dialog", |p| matches!(p, Packet::Dialog(Some(_))));
    s.alex.send(Packet::CustomClick { id: "a:ok".into(), payload: None }).unwrap();
    s.alex.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let heard = loop {
        s.game().poll_lan();
        let heard = s.events();
        if !heard.is_empty() {
            break heard;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(heard[0]["event"], "dialog.answered");
    assert_eq!(s.game().player_trips.len(), 1, "still on the way");
}

/// A kicked guest reads why, after what they were sent, and the mod hears
/// that their menu closed.
#[test]
fn a_kick_ends_a_guests_connection() {
    let mut s = Stage::new("kick");
    let id = s.show("Alex", "drop", "shop");
    let arrows = s.count("arrow");
    s.ok(json!({"op": "player.message", "player": uuid("Alex"), "text": "goodbye"}));
    s.ok(json!({"op": "player.kick", "player": uuid("Alex"), "reason": {"text": "Closing", "color": "red"}}));
    assert_eq!(s.game().online_guests(), Vec::<String>::new());
    s.until("goodbye", |p| matches!(p, Packet::Chat(line) if line == "goodbye"));
    s.until("the reason", |p| matches!(p, Packet::Disconnect(why) if why == "Closing"));
    assert_eq!(s.events(), [json!({"event": "menu.closed", "player": uuid("Alex"), "menu": id, "name": "shop"})]);
    assert_eq!(s.count("arrow"), arrows, "dropped where they stood");
    assert!(s.err(json!({"op": "player.get", "player": uuid("Alex")})).contains("there is no player"));
}

/// A menu for each player: its look, its clicks, its changes and its end.
#[test]
fn a_menu_shows_changes_and_closes_for_everyone() {
    let mut s = Stage::new("menu");
    for who in EVERYONE {
        let player = uuid(who);
        let (arrows, sticks) = (s.count("arrow"), s.count("stick"));
        let id = s.show(who, "return", "shop");
        assert_eq!((s.count("arrow"), s.count("stick")), (arrows + 10, sticks + 6), "pictures aren't items");
        let menu = s.ok(json!({"op": "menu.get", "menu": id}));
        assert_eq!((&menu["name"], &menu["rows"], &menu["on_close"]), (&json!("shop"), &json!(1), &json!("return")));
        let title = json!({"text": "", "extra": [{"text": "Shop", "color": "gold"}]});
        assert_eq!((&menu["title"], &menu["players"]), (&title, &json!([player])));
        let slots = menu["slots"].as_array().unwrap();
        assert_eq!(slots.len(), 9);
        assert_eq!(slots[0], json!({"slot": 0, "kind": "normal", "item": {"id": "minecraft:arrow", "count": 10}}));
        assert_eq!(slots[4]["kind"], "button");
        assert_eq!(slots[8], json!({"slot": 8, "kind": "locked", "item": null}));

        s.click(who, id, 4, false);
        s.click(who, id, 4, true);
        s.click(who, id, 3, false);
        let click = |click: &str| {
            json!({"event": "menu.clicked", "player": player, "menu": id, "name": "shop",
                "slot": 4, "click": click, "button": 0})
        };
        assert_eq!(s.events(), [click("pickup"), click("quick_move")], "{who}");

        // What a change takes the place of goes back to the player, and the
        // reply says what it was.
        let change = json!({"op": "menu.update", "menu": id, "title": "Closed", "slots": [
            {"slot": 0, "kind": "locked", "item": "paper"},
            {"slot": 4, "kind": "locked"},
            {"slot": 3, "item": null},
        ]});
        let replaced = s.ok(change);
        let ten = json!({"id": "minecraft:arrow", "count": 10});
        assert_eq!(replaced, json!({"replaced": [{"slot": 0, "item": ten}]}), "{who}");
        assert_eq!(s.session(who).inventory.slots[0], stack(Item::ARROW, 10), "{who}");
        // Or to the mod, which is how it takes a payment.
        s.click(who, id, 2, true);
        assert_eq!(s.count("stick"), sticks + 6);
        s.ok(json!({"op": "menu.update", "menu": id, "slots": [{"slot": 1, "item": {"id": "stick", "count": 3}}]}));
        let take = json!({"op": "menu.update", "menu": id, "take": true, "slots": [{"slot": 1, "item": null}]});
        assert_eq!(s.ok(take)["replaced"][0]["item"], json!({"id": "minecraft:stick", "count": 3}));
        assert_eq!((s.count("arrow"), s.count("stick")), (arrows + 10, sticks + 6), "{who}");

        assert_eq!(s.ok(json!({"op": "menu.close", "menu": id})), 1);
        assert_eq!(s.on_screen(who), None);
        let closed = json!({"event": "menu.closed", "player": player, "menu": id, "name": "shop"});
        assert_eq!(s.events(), [closed], "{who}");
        assert_eq!(s.err(json!({"op": "menu.get", "menu": id})), format!("there is no menu {id}"));
        s.session(who).inventory = Default::default();
    }
}

/// One menu for all three, one of them in another level.
#[test]
fn several_players_share_a_menu() {
    let mut s = Stage::new("shared");
    s.game().open_level(Dimension::Nether);
    s.game().run_console_command("execute in the_nether run tp Alex 0 100 0");
    s.game().resolve_player_trips();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !s.game().player_trips.is_empty() {
        s.game().tick();
        s.game().poll_lan();
        s.collect();
        assert!(Instant::now() < deadline, "Alex arrives");
    }
    let all = EVERYONE.map(uuid);
    let shown = s.ok(json!({"op": "menu.show", "players": all[..2], "rows": 6, "slots": [
        {"slot": 53, "item": {"id": "arrow", "count": 20}}]}));
    let id = shown["menu"].as_u64().unwrap() as u32;
    // Another joins; those who look already keep it.
    assert_eq!(s.ok(json!({"op": "menu.show", "players": all, "menu": id})), shown);
    for who in EVERYONE {
        assert_eq!(s.on_screen(who), Some(id), "{who}");
    }
    s.say_shown();
    assert_eq!(s.ok(json!({"op": "menu.get", "menu": id}))["players"], json!(all));
    // A guest takes the arrows: a change in the same moment finds the slot
    // as it is.
    s.click("Alex", id, 53, false);
    let put = json!({"op": "menu.update", "menu": id, "slots": [{"slot": 53, "item": "diamond"}]});
    assert_eq!(s.ok(put), json!({"replaced": []}));
    assert_eq!(s.session("Alex").inventory.cursor, stack(Item::ARROW, 20));
    assert_eq!(s.ok(json!({"op": "menu.close", "menu": id, "player": all[1]})), 1);
    assert_eq!((s.on_screen("Player2"), s.on_screen("Host"), s.on_screen("Alex")), (None, Some(id), Some(id)));
    // Who has looked the longest gets what is in it.
    assert_eq!(s.ok(json!({"op": "menu.close", "menu": id})), 2);
    assert_eq!(s.session("Host").inventory.slots[0], stack(Item::DIAMOND, 1));
    assert_eq!((s.count("arrow"), s.count("diamond")), (20, 1), "the held arrows are in Alex's inventory");
    assert_eq!(s.session("Alex").inventory.cursor, None);
    let heard: Vec<_> = s.events().into_iter().map(|e| e["player"].clone()).collect();
    assert_eq!(heard, [all[1].clone(), all[2].clone(), all[0].clone()]);
}

/// Every way a menu ends, for every player and rule, with a stack on the
/// cursor: each item is somewhere once, and the mod hears it once.
#[test]
fn no_end_of_a_menu_loses_or_doubles_an_item() {
    for on_close in ["return", "drop", "keep"] {
        let mut s = Stage::new(&format!("ends-{on_close}"));
        let at = s.session("Host").player.pos;
        let mut cases = Vec::new();
        for how in ["op", "another", "again", "player", "travel", "die", "stop"] {
            for who in EVERYONE {
                if how != "stop" || who == "Host" {
                    cases.push((who, how));
                }
            }
        }
        // The players who travelled or died need a fresh world before
        // another menu can be shown to them.
        for (who, how) in cases {
            let case = format!("{on_close} {who} {how}");
            if who == "Host" && matches!(how, "die" | "stop") {
                s = Stage::new(&format!("ends-{on_close}-{how}"));
            }
            let player = uuid(who);
            s.events();
            let name = if on_close == "keep" { "bag" } else { "shop" };
            let kept = s.count("arrow");
            let id = s.show(who, on_close, name);
            // Its own items are only its first ones.
            let (arrows, sticks) = (s.count("arrow"), s.count("stick"));
            assert!(arrows == kept || arrows == kept + 10, "{case}");
            if s.session(who).mod_menu().unwrap().stack(0).is_none() {
                s.ok(json!({"op": "menu.update", "menu": id, "slots": [{"slot": 0, "item": "arrow"}]}));
            }
            let arrows = s.count("arrow").max(arrows);
            s.click(who, id, 0, false);
            assert!(s.session(who).inventory.cursor.is_some(), "{case}");
            // Changed under the stack that is held.
            let swap = json!({"op": "menu.update", "menu": id, "slots": [{"slot": 0, "item": "diamond"}]});
            assert_eq!(s.ok(swap), json!({"replaced": []}), "{case}");
            let diamonds = s.count("diamond");
            let mut next = None;
            match how {
                "op" => assert_eq!(s.ok(json!({"op": "menu.close", "menu": id, "players": [player]})), 1),
                "another" => {
                    let show = json!({"op": "menu.show", "player": player, "rows": 1, "name": "next"});
                    next = Some(s.ok(show)["menu"].clone());
                }
                "again" => {
                    // Opened a second time it stays as it is.
                    s.ok(json!({"op": "menu.show", "player": player, "menu": id}));
                    assert_eq!(s.events(), Vec::<Value>::new(), "{case}");
                    s.ok(json!({"op": "menu.close", "menu": id}));
                }
                "player" => match who {
                    "Host" => s.game().toggle_inventory(),
                    "Player2" => {
                        s.game().close_pad_menu(who);
                        s.game().pads.forget_menu(who);
                    }
                    _ => {
                        s.alex.send(Packet::Command("close".into())).unwrap();
                        s.heard();
                    }
                },
                "die" => {
                    s.game().run_console_command(&format!("kill {who}"));
                }
                "travel" if who == "Host" => {
                    s.game().open_level(Dimension::Nether);
                    assert!(s.game().switch_dimension(Dimension::Nether, Arrival::Command { pos: at }));
                }
                "travel" => {
                    s.game().run_console_command(&format!("execute in the_end run tp {who} 0 100 0"));
                }
                _ => {
                    s.game().mods.server.stop("witness", "a test");
                    // A direct stop can leave no events to poll. As in
                    // play, the tick always reports stops before it ends.
                    s.game().end_mod_tick();
                    assert_eq!(s.game().mod_menus.viewers(None), [], "{case}: gone at once");
                }
            }
            s.settle();
            assert!(s.session(who).mod_menu_as(id).is_none(), "{case}");
            assert_eq!(s.session(who).inventory.cursor, None, "{case}");
            let now = (s.count("arrow"), s.count("stick"), s.count("diamond"));
            assert_eq!(now, (arrows, sticks, diamonds), "{case}");
            if how == "stop" {
                continue;
            }
            let closed = json!({"event": "menu.closed", "player": player, "menu": id, "name": name});
            assert_eq!(s.events(), [closed], "{case}");
            if let Some(next) = next {
                assert_eq!(s.on_screen(who).map(|n| json!(n)), Some(next.clone()), "{case}");
                s.ok(json!({"op": "menu.close", "menu": next}));
                s.events();
            }
        }
        s.game().save();
        assert_eq!(s.game().save_error, None);
    }
}

/// A guest whose connection ends with a menu open and a stack held has
/// everything, or finds it on the ground or in the menu, when they are back.
#[test]
fn a_guest_who_leaves_in_a_menu_loses_nothing() {
    let mut s = Stage::new("leaving");
    for on_close in ["return", "drop", "keep"] {
        let id = s.show("Alex", on_close, if on_close == "keep" { "bag" } else { "shop" });
        s.click("Alex", id, 0, false);
        assert_eq!(s.session("Alex").inventory.cursor, stack(Item::ARROW, 10), "{on_close}");
        s.ok(json!({"op": "menu.update", "menu": id, "slots": [{"slot": 0, "item": "diamond"}]}));
        s.events();
        let before = s.total();
        s.alex.close("bye");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !s.game().online_guests().is_empty() {
            s.game().poll_lan();
            assert!(Instant::now() < deadline, "{on_close}: Alex leaves");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(s.game().mod_menus.viewers(None), [], "{on_close}");
        let closed = json!({"event": "menu.closed", "player": uuid("Alex"), "menu": id,
            "name": if on_close == "keep" { "bag" } else { "shop" }});
        assert_eq!(s.events(), [closed], "{on_close}: who left still has a name");
        s.alex = join_player(s.game.as_mut().unwrap(), "Alex");
        s.mail.clear();
        assert_eq!(s.total(), before, "{on_close}");
    }
}

/// A kept menu's items are in it when the world opens again, and a menu
/// that gives them back has given them before the save.
#[test]
fn menus_survive_the_world_closing_once() {
    let mut s = Stage::dedicated("closing");
    let id = s.show("Alex", "keep", "bag");
    s.click("Alex", id, 0, false);
    // One replaced waits in the menu's spare room.
    s.ok(json!({"op": "menu.update", "menu": id, "slots": [{"slot": 2, "item": {"id": "diamond", "count": 2}}]}));
    let before = s.total();
    assert_eq!((before["minecraft:arrow"], before["minecraft:stick"]), (10, 6));
    s.reopen();
    assert_eq!(s.total(), before);
    let menu = s.ok(json!({"op": "menu.show", "player": uuid("Alex"), "rows": 1, "name": "bag", "on_close": "keep",
        "slots": [{"slot": 0, "item": {"id": "arrow", "count": 64}}]}));
    assert_eq!(s.total(), before, "its first items aren't given twice");
    let menu = s.ok(json!({"op": "menu.get", "menu": menu["menu"]}));
    let ids: BTreeSet<_> = menu["slots"].as_array().unwrap().iter().filter_map(|s| s["item"]["id"].as_str()).collect();
    assert_eq!(ids, ["minecraft:diamond", "minecraft:stick"].into());
    s.reopen();
    assert_eq!(s.total(), before);

    let id = s.show("Alex", "return", "shop");
    s.click("Alex", id, 2, false);
    let before = s.total();
    s.reopen();
    assert_eq!(s.total(), before);
    assert_eq!(s.game().mod_menus.viewers(None), []);
}

/// Menus that aren't right, and other mods' menus.
#[test]
fn wrong_menu_requests_are_errors() {
    let mut s = Stage::new("wrong-menu");
    let host = uuid("Host");
    let id = s.show("Host", "return", "shop");
    s.events();
    let before = (s.total(), s.ok(json!({"op": "menu.get", "menu": id})));
    let other = voxelcraft::session::menus::MenuSpec {
        owner: "another".into(),
        name: "x".into(),
        rows: 1,
        ..Default::default()
    };
    let other = s.game().mod_menus.create(other).unwrap();
    let show = |more: Value| {
        let mut v = json!({"op": "menu.show", "player": host, "rows": 1});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let update = |more: Value| {
        let mut v = json!({"op": "menu.update", "menu": id});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let cases = [
        (show(json!({"rows": 0})), "from 1 to 6"),
        (show(json!({"rows": 7})), "from 1 to 6"),
        (show(json!({"rows": null})), "from 1 to 6"),
        (show(json!({"player": null, "players": []})), "\"players\" is empty"),
        (show(json!({"player": null})), "say who it is for"),
        (show(json!({"slots": [{"slot": 9}]})), "no slot 9"),
        (show(json!({"slots": [{"slot": -1}]})), "\"slot\" number"),
        (show(json!({"slots": [5]})), "\"slot\" number"),
        (show(json!({"slots": [{"slot": 1}, {"slot": 1}]})), "slot 1 is there twice"),
        (show(json!({"slots": vec![json!({"slot": 1}); 55]})), "54 at most"),
        (show(json!({"slots": [{"slot": 1, "kind": "door"}]})), "\"kind\" must be normal"),
        (show(json!({"slots": [{"slot": 1, "item": "moon"}]})), "slot 1: there is no item"),
        (show(json!({"slots": [{"slot": 1, "item": {"id": "ender_pearl", "count": 17}}]})), "stacks to 16"),
        (show(json!({"rest": 5})), "\"rest\" must be"),
        (show(json!({"on_close": "burn"})), "return, drop or keep"),
        (show(json!({"on_close": "keep"})), "needs a \"name\""),
        (show(json!({"name": ""})), "name are 1 to 128 bytes"),
        (show(json!({"name": "a\nb"})), "no control characters"),
        (show(json!({"title": "x".repeat(3_000)})), "longer than 2 KiB"),
        (show(json!({"menu": id})), "\"rows\" can't be given"),
        (show(json!({"menu": other, "rows": null})), "there is no menu"),
        (show(json!({"menu": 9_999, "rows": null})), "there is no menu 9999"),
        (update(json!({})), "\"title\", \"slots\" or both"),
        (update(json!({"slots": [{"slot": 0, "item": null}, {"slot": 12}]})), "no slot 12"),
        (update(json!({"slots": [{"slot": 0, "item": null}, {"slot": 0}]})), "twice"),
        (update(json!({"title": "x".repeat(3_000), "slots": [{"slot": 0, "item": null}]})), "2 KiB"),
        (update(json!({"menu": other, "title": "mine"})), "there is no menu"),
        (json!({"op": "menu.get"}), "\"menu\" must be a menu's number"),
        (json!({"op": "menu.get", "menu": "shop"}), "\"menu\" must be a menu's number"),
        (json!({"op": "menu.close", "menu": other}), "there is no menu"),
        (json!({"op": "menu.close", "menu": id, "player": "me"}), "there is no player"),
    ];
    for (request, wanted) in cases {
        let said = s.err(request.clone());
        assert!(said.contains(wanted), "{request}: {said}");
    }
    assert_eq!((s.total(), s.ok(json!({"op": "menu.get", "menu": id}))), before, "nothing changed");
    assert_eq!(s.on_screen("Host"), Some(id));
    assert_eq!(s.events(), Vec::<Value>::new());
    // Somebody else's looking is no reason to lose it: a player with none.
    assert_eq!(s.ok(json!({"op": "menu.close", "menu": id, "player": uuid("Alex")})), 0);
    // All or nobody.
    s.session("Player2").set_mode(GameMode::Spectator);
    let both = json!({"op": "menu.show", "players": [uuid("Alex"), uuid("Player2")], "rows": 1});
    assert_eq!(s.err(both), "Player2 is a spectator");
    assert_eq!(s.on_screen("Alex"), None);
    // The same kept menu can't be open twice.
    let bag = |who: &str| json!({"op": "menu.show", "player": uuid(who), "rows": 1, "on_close": "keep", "name": "bag"});
    let first = s.ok(bag("Alex"))["menu"].clone();
    assert_eq!(s.err(bag("Host")), format!("this kept menu is open already, as menu {first}"));
    assert_eq!(s.on_screen("Host"), Some(id), "their own is still there");
}

/// A dialog on each screen: only its mod hears the answer, once.
#[test]
fn only_the_mod_that_showed_a_dialog_hears_its_answer() {
    let mut s = Stage::new("dialog");
    s.folder.add("recorder", &recorder(json!({"events": ["dialog.answered", "menu.closed"]}), ""));
    // Both mods, in a new game on the same folder.
    let dialog = json!({"type": "minecraft:confirmation", "title": "Buy?", "body": {"type": "plain_message",
        "contents": "One diamond"},
        "yes": {"label": "Yes", "action": {"type": "custom", "id": "shop:buy", "payload": {"n": 1}}},
        "no": {"label": "No"}});
    let mut numbers = Vec::new();
    for who in EVERYONE {
        let player = uuid(who);
        let shown = s.ok(json!({"op": "dialog.show", "player": player, "dialog": dialog}));
        numbers.push(shown["dialog"].as_u64().unwrap());
        let answer = |s: &mut Stage, id: &str, payload: Option<Value>| match who {
            "Host" => s.game().send_custom_action(None, id.into(), payload),
            "Player2" => s.game().send_custom_action(Some(who), id.into(), payload),
            _ => {
                let payload = payload.map(|p| p.to_string());
                s.alex.send(Packet::CustomClick { id: id.into(), payload }).unwrap();
                s.heard();
            }
        };
        match who {
            "Host" => assert!(s.game().menu.top_is_dialog()),
            "Player2" => {
                s.game().pad_screens_frame();
                assert_eq!(s.game().pad_menu(who), Some(Menu::Screens));
            }
            _ => {
                let Packet::Dialog(Some(sent)) = s.until("the dialog", |p| matches!(p, Packet::Dialog(_))) else {
                    panic!("no dialog")
                };
                assert!(sent.contains("shop:buy") && !sent.contains("witness"), "{sent}");
            }
        }
        // One no button of it sends isn't its answer.
        answer(&mut s, "shop:steal", Some(json!({"n": 64})));
        assert_eq!(s.events(), Vec::<Value>::new(), "{who}");
        answer(&mut s, "shop:buy", Some(json!({"n": 1})));
        answer(&mut s, "shop:buy", Some(json!({"n": 1})));
        let heard = json!({"event": "dialog.answered", "player": player, "dialog": shown["dialog"],
            "id": "shop:buy", "payload": {"n": 1}});
        assert_eq!(s.events(), [heard], "{who}: once");
        // It is still this mod's to close.
        assert_eq!(s.ok(json!({"op": "dialog.close", "player": player, "dialog": 9_999})), 0);
        assert_eq!(s.ok(json!({"op": "dialog.close", "player": player})), 1);
        assert_eq!(s.ok(json!({"op": "dialog.close", "player": player})), 0);
        match who {
            "Alex" => _ = s.until("the close", |p| matches!(p, Packet::Dialog(None))),
            _ => assert!(!s.game().dialogs.registry.quick_action().is_some()),
        }
        // A command's dialog belongs to no mod.
        s.ok(json!({"op": "dialog.show", "player": player, "dialog": dialog}));
        s.game().run_console_command(&format!("dialog show {who} {dialog}"));
        assert_eq!(s.ok(json!({"op": "dialog.close", "player": player})), 0, "{who}");
        answer(&mut s, "shop:buy", None);
        assert_eq!(s.events(), Vec::<Value>::new(), "{who}");
        s.game().run_console_command(&format!("dialog clear {who}"));
    }
    assert!(numbers.windows(2).all(|w| w[0] < w[1]), "{numbers:?}");
    // One from the registry by its id.
    s.ok(json!({"op": "dialog.show", "players": EVERYONE.map(uuid), "dialog": "minecraft:custom_options"}));
    s.until("its id", |p| matches!(p, Packet::Dialog(Some(d)) if d.contains("custom_options")));
    // The mod stops: what is on the screens goes with it.
    s.game().mods.server.stop("witness", "a test");
    s.game().poll_mods();
    s.until("the close", |p| matches!(p, Packet::Dialog(None)));
}

/// Another mod hears nothing of a menu or dialog that isn't its own, even
/// when it asks for the event.
#[test]
fn other_mods_hear_nothing_of_it() {
    let folder = Folder::new("people-others");
    folder.add("witness", &witness());
    folder.add("recorder", &recorder(json!({"events": ["dialog.answered", "menu.clicked", "menu.closed"]}), ""));
    let mut game = start_test_server(&folder.0);
    let alex = join_player(&mut game, "Alex");
    let mut s = Stage { game: Some(game), alex, pinged: Instant::now(), mail: Vec::new(), read: 0, folder };
    let id = s.show("Alex", "return", "shop");
    s.click("Alex", id, 4, false);
    s.ok(json!({"op": "menu.close", "menu": id}));
    let dialog = json!({"type": "minecraft:notice", "title": "x",
        "action": {"label": "OK", "action": {"type": "custom", "id": "a:b"}}});
    s.ok(json!({"op": "dialog.show", "player": uuid("Alex"), "dialog": dialog}));
    s.alex.send(Packet::CustomClick { id: "a:b".into(), payload: None }).unwrap();
    s.heard();
    assert_eq!(names(&s.events()), ["menu.clicked", "menu.closed", "dialog.answered"]);
    let recorded = s.game().mods.server.with_me("recorder", |me| me.storage.len());
    assert_eq!(recorded, Some(0));
}

/// A changed client can't use up a mod's fuel or the queue with clicks and
/// answers, and what it does never hides that a menu closed.
#[test]
fn a_flood_of_clicks_and_answers_is_cut_off() {
    let mut s = Stage::dedicated("flood");
    let id = s.show("Alex", "return", "shop");
    s.events();
    for _ in 0..3_000 {
        s.session("Alex").mod_menu().unwrap().press(4, voxelcraft::session::menus::Click::Pickup, 0);
    }
    s.ok(json!({"op": "menu.close", "menu": id}));
    let heard = s.events();
    assert_eq!(heard.len(), limits::INPUTS as usize + 1);
    assert_eq!(heard.last().unwrap()["event"], "menu.closed");
    // A tick gives one back.
    s.game().tick();
    s.events();
    let dialog = json!({"type": "minecraft:notice", "title": "x", "after_action": "none", "pause": false,
        "action": {"label": "OK", "action": {"type": "custom", "id": "a:b"}}});
    s.ok(json!({"op": "dialog.show", "player": uuid("Alex"), "dialog": dialog}));
    for _ in 0..500 {
        s.game().received_custom_action(Some("Alex"), "a:b".into(), None);
        s.game().received_custom_action(Some("Alex"), "x:y".into(), None);
    }
    assert_eq!(s.events().len(), 1);
    for _ in 0..limits::INPUTS + 5 {
        s.game().tick();
    }
    s.events();
    // One that is too large, then one that isn't.
    let large = json!({"text": "x".repeat(limits::PAYLOAD_BYTES + 1)});
    s.game().received_custom_action(Some("Alex"), "a:b".into(), Some(large));
    assert_eq!(s.events(), Vec::<Value>::new());
    let fits = json!({"text": "\u{0}\"\\é𝄞".repeat(100)});
    s.game().received_custom_action(Some("Alex"), "a:b".into(), Some(fits.clone()));
    assert_eq!(s.events()[0]["payload"], fits);
    assert!(s.game().mods.server.is_running("witness"));
}

/// Without mods both queues are emptied, and nothing is kept.
#[test]
fn without_mods_nothing_piles_up() {
    let folder = Folder::new("people-none");
    let mut game = start_test_server(&folder.0);
    let _alex = join_player(&mut game, "Alex");
    for i in 0..10 {
        game.received_custom_action(Some("Alex"), format!("a:{i}"), None);
    }
    game.tick();
    assert_eq!(game.take_dialog_answers(), []);
    assert_eq!(game.mod_menus.take_events(), []);
}

/// A game paused by a dialog still answers it, with fuel for each answer.
#[test]
fn a_paused_game_still_hears_its_dialog() {
    let mut s = Stage::new("paused");
    let dialog = json!({"type": "minecraft:notice", "title": "x", "after_action": "none", "pause": false,
        "action": {"label": "OK", "action": {"type": "custom", "id": "a:b"}}});
    s.ok(json!({"op": "dialog.show", "player": uuid("Host"), "dialog": dialog}));
    let mut heard = 0;
    for _ in 0..200 {
        // What a frame does while no tick runs.
        s.game().idle_mods();
        s.game().send_custom_action(None, "a:b".into(), None);
        heard += s.events().len();
    }
    assert_eq!(heard, 200);
    assert!(s.game().mods.server.is_running("witness"));
}

/// The permission level of each player, on a server with an operator.
#[test]
fn permission_levels_are_the_games_own() {
    let level = |s: &mut Stage, who: &str| s.ok(json!({"op": "player.get", "player": uuid(who)}))["permission"].clone();
    let mut s = Stage::dedicated("permission");
    assert_eq!(level(&mut s, "Alex"), 0);
    s.game().run_console_command("op Alex");
    let op = level(&mut s, "Alex");
    assert_eq!(op, s.game().player_level("Alex").number());
    assert!(op.as_u64().unwrap() >= 2, "{op}");
    let mut s = Stage::new("permission-lan");
    for (allow, cheats) in [(false, false), (true, false), (true, true)] {
        s.game().allow_commands = allow;
        s.game().lan.cheats = cheats;
        assert_eq!(level(&mut s, "Host"), if allow { 4 } else { 0 });
        for who in ["Player2", "Alex"] {
            assert_eq!(level(&mut s, who), s.game().player_level(who).number(), "{who}");
        }
    }
}

/// Numbers that repeat for the same seed.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.roll(from.len())]
    }
}

/// How many of each item a request that worked made (or, below zero, took).
fn made(request: &Value, reply: &Value, menu: Option<&Value>) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    let mut add = |v: &Value, times: i64| {
        if let Ok(Some(s)) = read_item(v) {
            *out.entry(id_of(&s)).or_default() += times * i64::from(s.count);
        }
    };
    let one = |v: &Value| match v {
        Value::String(id) => json!({"id": id, "count": 1}),
        v => json!({"id": v["id"], "count": 1}),
    };
    let real = |kind: &Value| kind == "normal" || kind == "output";
    match request["op"].as_str().unwrap() {
        "player.give" => {
            let n = reply["given"].as_i64().unwrap() + reply["dropped"].as_i64().unwrap();
            add(&one(&request["item"]), n);
        }
        "player.take" => add(&one(&request["item"]), -reply["taken"].as_i64().unwrap()),
        "player.set_slot" => {
            add(&request["item"], 1);
            add(reply, -1);
        }
        "menu.show" => {
            for slot in request["slots"].as_array().into_iter().flatten() {
                let rest = if request["rest"].is_null() { json!("normal") } else { request["rest"].clone() };
                let kind = if slot["kind"].is_null() { rest } else { slot["kind"].clone() };
                if real(&kind) {
                    add(&slot["item"], 1);
                }
            }
        }
        "menu.update" => {
            for slot in request["slots"].as_array().into_iter().flatten() {
                let old = &menu.unwrap()["slots"][slot["slot"].as_u64().unwrap() as usize]["kind"];
                if real(if slot["kind"].is_null() { old } else { &slot["kind"] }) {
                    add(&slot["item"], 1);
                }
            }
            if request["take"] == true {
                for r in reply["replaced"].as_array().unwrap() {
                    add(&r["item"], -1);
                }
            }
        }
        _ => {}
    }
    out
}

/// Thousands of random requests, some sensible and some not, between
/// players' clicks and ticks: no item is lost or doubled by any of them,
/// nothing panics, and the world saves.
#[test]
fn random_requests_keep_every_item() {
    let mut s = Stage::new("random");
    // Nothing else drops, burns or picks items up.
    s.game().run_console_command("gamerule spawn_mobs false");
    let mut dice = Dice(20_261_222);
    let mut menus: Vec<u64> = vec![0, 1, u64::MAX];
    let mut worked: BTreeMap<String, usize> = BTreeMap::new();
    for step in 0..1_500 {
        let who = *dice.pick(&EVERYONE);
        let items = [
            json!("arrow"),
            json!({"id": "stick", "count": 1 + dice.roll(64)}),
            json!({"id": "diamond", "count": 1 + dice.roll(3)}),
            json!("iron_helmet"),
            json!({"id": "arrow", "count": dice.roll(200)}),
            json!(null),
            json!("moon"),
            json!([1]),
        ];
        let slots = [
            "hotbar.0",
            "hotbar.8",
            "inventory.13",
            "armor.head",
            "armor.legs",
            "weapon.offhand",
            "weapon.mainhand",
            "player.cursor",
            "enderchest.4",
            "hotbar.*",
            "saddle",
            "",
        ];
        let kinds = [json!("normal"), json!("output"), json!("locked"), json!("button"), json!(null), json!("x")];
        let mut list = Vec::new();
        for _ in 0..dice.roll(5) {
            let mut slot = json!({"slot": dice.roll(20)});
            if dice.roll(3) > 0 {
                slot["item"] = dice.pick(&items[..6]).clone();
            }
            if dice.roll(2) > 0 {
                slot["kind"] = dice.pick(&kinds).clone();
            }
            list.push(slot);
        }
        let menu = *dice.pick(&menus);
        let player = json!(uuid(who));
        let item = dice.pick(&items).clone();
        let mut request = match dice.roll(16) {
            0 | 1 => json!({"op": "player.give", "player": player, "item": item, "drop": dice.roll(2) == 0}),
            2 => json!({"op": "player.give", "player": player, "item": item, "count": dice.roll(300), "drop": true}),
            3 => json!({"op": "player.take", "player": player, "item": item, "count": dice.roll(200)}),
            4 => json!({"op": "player.take", "player": player, "item": item, "all": true}),
            5 | 6 => json!({"op": "player.set_slot", "player": player, "slot": dice.pick(&slots), "item": item}),
            // A kept menu's own items are only its first ones, so it has none.
            7 => json!({"op": "menu.show", "player": player, "rows": 1 + dice.roll(3), "on_close": "keep",
                "name": dice.pick(&["bag", "chest"])}),
            8 | 9 => json!({"op": "menu.show", "players": [player, uuid(dice.pick::<&str>(&EVERYONE))],
                "rows": 1 + dice.roll(3), "slots": list, "on_close": dice.pick(&["return", "drop"]),
                "rest": dice.pick(&kinds)}),
            10 => json!({"op": "menu.show", "player": player, "menu": menu}),
            11 | 12 => json!({"op": "menu.update", "menu": menu, "slots": list, "take": dice.roll(3) == 0}),
            13 => json!({"op": "menu.close", "menu": menu}),
            14 => json!({"op": "menu.close", "menu": menu, "player": player}),
            _ => json!({"op": dice.pick(&["dialog.show", "dialog.close", "player.get", "player.inventory",
                "player.experience", "menu.get", "player.hunger", "player.game_mode", "player.list",
                "player.advancement", "player.spawn_point", "player.title"]),
                "player": player, "dialog": "minecraft:server_links", "menu": menu}),
        };
        // Now and then an argument is something else entirely.
        if dice.roll(8) == 0 {
            let nonsense = [json!(-1), json!(1e300), json!("\u{0}"), json!([[]]), json!({"id": {}}), json!(true)];
            let keys: Vec<String> = request.as_object().unwrap().keys().filter(|k| *k != "op").cloned().collect();
            let key = dice.pick(&keys).clone();
            request[key] = dice.pick(&nonsense).clone();
        }
        let before = s.total();
        let old = match request["op"] == "menu.update" {
            true => s.op(json!({"op": "menu.get", "menu": request["menu"]})).ok(),
            false => None,
        };
        let result = s.op(request.clone());
        let mut wanted = before;
        if let Ok(reply) = &result {
            *worked.entry(request["op"].as_str().unwrap().to_owned()).or_default() += 1;
            for (id, n) in made(&request, reply, old.as_ref()) {
                *wanted.entry(id).or_default() += n;
            }
            if let Some(id) = reply["menu"].as_u64() {
                menus.push(id);
                menus = menus.split_off(menus.len().saturating_sub(5));
            }
        }
        wanted.retain(|_, n| *n != 0);
        assert_eq!(s.total(), wanted, "step {step}: {request} gave {result:?}");
        // Players move things about meanwhile.
        if dice.roll(3) == 0
            && let Some(id) = s.session(who).mod_menu().map(|m| m.id())
        {
            if who == "Alex" {
                s.say_shown();
            }
            for _ in 0..3 {
                let slot = match dice.roll(3) {
                    0 => SlotRef::Inventory(dice.roll(36)),
                    _ => SlotRef::Chest(dice.roll(9)),
                };
                s.click_on(who, id, slot, dice.roll(2) == 0);
            }
            s.settle();
            assert_eq!(s.total(), wanted, "step {step}: {who} clicked");
        }
        s.events();
    }
    for op in ["player.give", "player.take", "player.set_slot", "menu.show", "menu.update", "menu.close"] {
        assert!(worked.get(op).is_some_and(|n| *n >= 20), "{worked:?}");
    }
    assert!(s.game().mods.server.is_running("witness"));
    let before = s.total();
    s.game().close_mods();
    assert_eq!(s.total(), before, "every menu gave back what it held");
    assert_eq!(s.game().mod_menus.viewers(None), []);
    s.game().save();
    assert_eq!(s.game().save_error, None);
    let level = s.folder.text("world/level.txt");
    assert!(level.contains("\nmods=["));
}
