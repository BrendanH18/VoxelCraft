//! `player`, `menu`, `dialog`, `text` and the events of menus and dialogs
//! against the fake game: what each function sends and what it makes of the
//! game's reply. The replies are as the game writes them;
//! `sdk/checks/screens` runs the same functions in the real one.

use std::collections::BTreeMap;

use serde::Deserialize;
use voxelcraft_mod::dialog::{
    self, Body, Button, Checkbox, Choice, Dialog, DialogId, Message, Picture, Slider, TextBox,
};
use voxelcraft_mod::event::{DialogAnswered, Event, MenuClicked, MenuClosed};
use voxelcraft_mod::menu::{self, Change, Click, Menu, MenuId, OnClose};
use voxelcraft_mod::player::{self, Everyone, GameMode, Slot, SpawnKind, Take, Title};
use voxelcraft_mod::testing::Game;
use voxelcraft_mod::text::{Action, Color, Hover, Text};
use voxelcraft_mod::{BlockPos, Handlers, Item, Level, Result, Rotation, Uuid, Value, Vec3, info, json};

const ALEX: Uuid = Uuid(0x0f1e2d3c_4b5a_6978_8796_a5b4c3d2e1f0);
const SAM: Uuid = Uuid(5);

/// What `f` sends to the game, without the operation's name, and what it
/// makes of `reply`.
#[track_caller]
fn ask<R>(op: &str, reply: Value, f: impl FnOnce() -> Result<R>) -> (Value, R) {
    let mut game = Game::new();
    game.reply(op, move |_| Ok(reply.clone()));
    let answer = f().unwrap();
    let mut calls = game.take_calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let mut call = calls.remove(0);
    assert_eq!(call["op"], op);
    call.as_object_mut().unwrap().remove("op");
    (call, answer)
}

#[test]
fn players_are_named_one_by_one_in_a_list_or_all_at_once() {
    let sent = |f: fn() -> Result<usize>| ask("player.message", json!(2), f);
    assert_eq!(sent(|| player::message(ALEX, "hi")), (json!({"player": ALEX, "text": "hi"}), 2));
    let both = json!({"players": [ALEX, SAM], "text": "hi"});
    assert_eq!(sent(|| player::message([ALEX, SAM], "hi")).0, both);
    const LIST: &[Uuid; 2] = &[ALEX, SAM];
    assert_eq!(sent(|| player::message(LIST, "hi")).0, both);
    assert_eq!(sent(|| player::message(&LIST[..], "hi")).0, both);
    assert_eq!(sent(|| player::message(vec![ALEX, SAM], "hi")).0, both);
    let kept = |list: &Vec<Uuid>| ask("player.message", json!(2), || player::message(list, "hi")).0;
    assert_eq!(kept(&LIST.to_vec()), both);
    assert_eq!(sent(|| player::message(Everyone, String::from("hi"))).0, json!({"all": true, "text": "hi"}));
}

#[test]
fn a_player_is_described() {
    let short = json!({
        "player": ALEX, "name": "Alex", "kind": "guest", "permission": 2, "level": "minecraft:the_nether",
        "in_level": true, "pos": [0.5, 64.0, -3.5], "health": 17.0, "dead": false, "game_mode": "adventure"
    });
    let (sent, all) = ask("player.list", json!([short]), player::list);
    assert_eq!(sent, json!({}));
    let [alex] = &all[..] else { panic!("{all:?}") };
    assert_eq!((alex.player, &*alex.name, alex.kind, alex.permission), (ALEX, "Alex", player::Kind::Guest, 2));
    assert_eq!((alex.level, alex.in_level, alex.pos), (Level::Nether, true, Vec3::new(0.5, 64.0, -3.5)));
    assert_eq!((alex.health, alex.dead, alex.game_mode), (17.0, false, GameMode::Adventure));

    let mut long = short;
    let more = json!({
        "rotation": [90.0, -12.5], "max_health": 20.0, "food": 18.0, "saturation": 2.5,
        "experience": {"level": 5, "points": 3, "progress": 0.17647, "total": 58}, "selected": 4,
        "sneaking": true, "sprinting": false, "flying": false, "on_ground": true,
        "main_hand": {"id": "minecraft:bread", "count": 3}, "off_hand": null, "a_later_field": 1
    });
    long.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let (sent, alex) = ask("player.get", long, || player::get(ALEX));
    assert_eq!(sent, json!({"player": ALEX}));
    assert_eq!(
        (alex.rotation, alex.max_health, alex.food, alex.saturation),
        (Rotation::new(90.0, -12.5), 20.0, 18.0, 2.5)
    );
    assert_eq!((alex.experience.level, alex.experience.points, alex.experience.total), (5, 3, 58));
    assert_eq!((alex.selected, alex.sneaking, alex.on_ground), (4, true, true));
    assert_eq!((alex.main_hand, alex.off_hand), (Some(Item::new("minecraft:bread").count(3)), None));
}

#[test]
fn words_are_shown() {
    let bar = ask("player.actionbar", json!(1), || player::actionbar(ALEX, Text::new("Low").color(Color::RED)));
    assert_eq!(bar, (json!({"player": ALEX, "text": {"text": "Low", "color": "#FF5555"}}), 1));
    let title = |title: Title| ask("player.title", json!(1), || player::title(ALEX, title)).0;
    let plain = json!({"player": ALEX, "title": "Hi", "clear": false, "reset": false});
    assert_eq!(title("Hi".into()), plain);
    assert_eq!(title(Text::new("Hi").into()), plain);
    assert_eq!(
        title(Title::new("Hi").subtitle("there").times(1, 2, 3)),
        json!({"player": ALEX, "title": "Hi", "subtitle": "there", "times": [1, 2, 3], "clear": false, "reset": false})
    );
    assert_eq!(title(Title::clear()), json!({"player": ALEX, "clear": true, "reset": false}));
    assert_eq!(title(Title::reset()), json!({"player": ALEX, "clear": false, "reset": true}));
}

#[test]
fn items_are_given_and_taken() {
    let cakes = || Item::new("minecraft:cake").count(3);
    let reply = json!({"given": 2, "dropped": 0, "left": 1});
    let (sent, given) = ask("player.give", reply.clone(), || player::give(ALEX, cakes()));
    let cake = json!({"id": "minecraft:cake", "count": 1});
    assert_eq!(sent, json!({"player": ALEX, "item": cake, "count": 3, "drop": false}));
    assert_eq!((given.given, given.dropped, given.left), (2, 0, 1));
    let (sent, _) = ask("player.give", reply, || player::give_or_drop(ALEX, cakes()));
    assert_eq!(sent["drop"], true);

    let take = |what: Take| ask("player.take", json!({"taken": 1, "left": 4}), || player::take(ALEX, what));
    let (sent, taken) = take("minecraft:emerald".into());
    assert_eq!(sent, json!({"player": ALEX, "item": "minecraft:emerald", "count": 1, "all": false, "whole": false}));
    assert_eq!((taken.taken, taken.left), (1, 4));
    let (sent, _) = take(Take::new("#minecraft:logs").count(9).whole());
    assert_eq!(sent, json!({"player": ALEX, "item": "#minecraft:logs", "count": 9, "all": false, "whole": true}));
    let (sent, _) = take(Take::exactly(cakes()).all());
    assert_eq!(sent, json!({"player": ALEX, "item": cake, "count": 3, "all": true, "whole": false}));
    let (sent, count) =
        ask("player.take", json!({"taken": 0, "left": 7}), || player::count(ALEX, Take::new("*").all()));
    assert_eq!((sent["count"].clone(), sent["all"].clone(), count), (json!(0), json!(false), 7));
}

#[test]
fn slots_have_java_s_names() {
    let reply = json!({"armor.head": null, "hotbar.0": {"id": "minecraft:bread"}, "inventory.26": null,
        "player.cursor": null, "weapon.offhand": null});
    let (sent, items) = ask("player.inventory", reply, || player::inventory(ALEX));
    assert_eq!(sent, json!({"player": ALEX}));
    let bread = Some(Item::new("minecraft:bread"));
    let wanted = [Slot::Head, Slot::Inventory(26), Slot::Cursor, Slot::OffHand].map(|slot| (slot, None));
    assert_eq!(items, BTreeMap::from_iter(wanted.into_iter().chain([(Slot::Hotbar(0), bread.clone())])));

    let (sent, items) = ask("player.inventory", json!({"enderchest.3": null}), || {
        player::slots(ALEX, Slot::ender_chest().skip(3).take(1).chain(Slot::ARMOR))
    });
    let names = json!(["enderchest.3", "armor.head", "armor.chest", "armor.legs", "armor.feet"]);
    assert_eq!(sent, json!({"player": ALEX, "slots": names}));
    assert_eq!(items[&Slot::EnderChest(3)], None);

    let bread_json = json!({"id": "minecraft:bread", "count": 1});
    let set = ask("player.set_slot", json!(null), || player::set_slot(ALEX, Slot::MainHand, bread.clone()));
    assert_eq!(set, (json!({"player": ALEX, "slot": "weapon.mainhand", "item": bread_json}), None));
    let set = ask("player.set_slot", bread_json, || player::set_slot(ALEX, Slot::Hotbar(8), None));
    assert_eq!(set, (json!({"player": ALEX, "slot": "hotbar.8", "item": null}), bread));

    for slot in Slot::hotbar().chain(Slot::inventory()).chain(Slot::ender_chest()).chain(Slot::ARMOR) {
        assert_eq!(slot.to_string().parse(), Ok(slot));
    }
    for wrong in ["", "hotbar", "hotbar.9", "hotbar.x", "inventory.27", "enderchest.-1", "armor.tail"] {
        assert!(wrong.parse::<Slot>().is_err(), "{wrong}");
    }
}

#[test]
fn what_a_player_is_like_is_read_and_set() {
    let mode = ask("player.game_mode", json!("creative"), || player::game_mode(ALEX));
    assert_eq!(mode, (json!({"player": ALEX}), GameMode::Creative));
    let (sent, ()) = ask("player.game_mode", json!("spectator"), || player::set_game_mode(ALEX, GameMode::Spectator));
    assert_eq!(sent, json!({"player": ALEX, "mode": "spectator"}));

    let experience = |f: fn() -> Result<player::Experience>| {
        ask("player.experience", json!({"level": 2, "points": 1, "progress": 0.5, "total": 17}), f)
    };
    let (sent, has) = experience(|| player::experience(ALEX));
    assert_eq!((sent, has.level, has.points, has.total), (json!({"player": ALEX}), 2, 1, 17));
    assert_eq!(experience(|| player::add_points(ALEX, -5)).0, json!({"player": ALEX, "points": -5}));
    assert_eq!(experience(|| player::add_levels(ALEX, 5)).0, json!({"player": ALEX, "levels": 5}));
    assert_eq!(experience(|| player::set_points(ALEX, 5)).0, json!({"player": ALEX, "points": 5, "set": true}));
    assert_eq!(experience(|| player::set_levels(ALEX, 5)).0, json!({"player": ALEX, "levels": 5, "set": true}));

    let hunger = |f: fn() -> Result<player::Hunger>| {
        ask("player.hunger", json!({"food": 7.0, "saturation": 0.5, "exhaustion": 3.25}), f)
    };
    let (sent, has) = hunger(|| player::hunger(ALEX));
    assert_eq!((sent, has.food, has.saturation, has.exhaustion), (json!({"player": ALEX}), 7.0, 0.5, 3.25));
    assert_eq!(hunger(|| player::set_food(ALEX, 20)).0, json!({"player": ALEX, "food": 20}));
    assert_eq!(hunger(|| player::set_saturation(ALEX, 2.5)).0, json!({"player": ALEX, "saturation": 2.5}));
    assert_eq!(hunger(|| player::set_exhaustion(ALEX, 0.0)).0, json!({"player": ALEX, "exhaustion": 0.0}));
}

#[test]
fn advancements_spawn_points_and_kicks() {
    const ROOT: &str = "minecraft:story/root";
    let story = |f: fn() -> Result<player::Advancement>| {
        ask("player.advancement", json!({"done": false, "changed": true, "criteria": {"a": true, "b": false}}), f)
    };
    let (sent, has) = story(|| player::advancement(ALEX, ROOT));
    let asked = |grant: Value, criterion: Value| json!({"player": ALEX, "advancement": ROOT, "grant": grant, "criterion": criterion});
    assert_eq!(sent, asked(json!(null), json!(null)));
    assert_eq!((has.done, has.changed, has.criteria["a"], has.criteria["b"]), (false, true, true, false));
    assert_eq!(story(|| player::grant_advancement(ALEX, ROOT)).0, asked(json!(true), json!(null)));
    assert_eq!(story(|| player::revoke_advancement(ALEX, ROOT)).0, asked(json!(false), json!(null)));
    assert_eq!(story(|| player::grant_criterion(ALEX, ROOT, "a")).0, asked(json!(true), json!("a")));
    assert_eq!(story(|| player::revoke_criterion(ALEX, ROOT, "a")).0, asked(json!(false), json!("a")));

    let bed = json!({"kind": "bed", "level": "minecraft:overworld", "pos": [1, 64, -2], "yaw": 90.0, "pitch": 0.0});
    let (sent, there) = ask("player.spawn_point", bed.clone(), || player::spawn_point(ALEX));
    let there = there.unwrap();
    assert_eq!((sent, there.kind, there.level), (json!({"player": ALEX}), SpawnKind::Bed, Level::Overworld));
    assert_eq!((there.pos, there.yaw, there.pitch), (BlockPos::new(1, 64, -2), 90.0, 0.0));
    assert_eq!(ask("player.spawn_point", json!(null), || player::spawn_point(ALEX)).1, None);
    let pos = BlockPos::new(1, 64, -2);
    let (sent, ()) = ask("player.spawn_point", bed.clone(), || player::set_spawn_point(ALEX, pos, None));
    assert_eq!(sent, json!({"player": ALEX, "pos": [1, 64, -2], "yaw": 0.0, "pitch": 0.0}));
    let (sent, ()) = ask("player.spawn_point", bed, || player::set_spawn_point(ALEX, pos, Rotation::new(90.0, 5.0)));
    assert_eq!(sent, json!({"player": ALEX, "pos": [1, 64, -2], "yaw": 90.0, "pitch": 5.0}));
    let (sent, ()) = ask("player.spawn_point", json!(null), || player::clear_spawn_point(ALEX));
    assert_eq!(sent, json!({"player": ALEX, "clear": true}));

    let (sent, ()) = ask("player.kick", json!(null), || player::kick(ALEX, "Bye"));
    assert_eq!(sent, json!({"player": ALEX, "reason": "Bye"}));
}

#[test]
fn a_menu_is_shown_changed_and_closed() {
    let reply = json!({"menu": 7});
    let (sent, id) = ask("menu.show", reply.clone(), || menu::show([ALEX, SAM], Menu::new(2)));
    let bare = json!({"players": [ALEX, SAM], "rows": 2, "rest": "normal", "on_close": "return", "slots": []});
    assert_eq!((sent, id), (bare, MenuId(7)));

    let gem = || Item::new("minecraft:emerald");
    let full = Menu::new(6)
        .title(Text::new("Shop").bold())
        .rest(menu::Kind::Locked)
        .slot(0, menu::Kind::Normal, None)
        .slot(1, menu::Kind::Output, gem())
        .button(8, gem())
        .item(9, gem())
        .keep("shop");
    let gem_json = json!({"id": "minecraft:emerald", "count": 1});
    assert_eq!(
        ask("menu.show", reply.clone(), || menu::show(ALEX, full)).0,
        json!({
            "player": ALEX, "rows": 6, "title": {"text": "Shop", "bold": true}, "rest": "locked", "on_close": "keep",
            "name": "shop", "slots": [
                {"slot": 0, "kind": "normal", "item": null}, {"slot": 1, "kind": "output", "item": gem_json},
                {"slot": 8, "kind": "button", "item": gem_json}, {"slot": 9, "item": gem_json}
            ]
        })
    );
    let dropping = Menu::new(1).name("bin").drop_items();
    let (sent, _) = ask("menu.show", reply.clone(), || menu::show(ALEX, dropping));
    assert_eq!((&sent["name"], &sent["on_close"]), (&json!("bin"), &json!("drop")));
    assert_eq!(ask("menu.show", reply, || menu::share(SAM, MenuId(7))).0, json!({"player": SAM, "menu": 7}));

    let (sent, there) = ask(
        "menu.get",
        json!({
            "name": "shop", "title": {"text": "Shop", "bold": true}, "rows": 1, "on_close": "keep",
            "players": [ALEX], "slots": [{"slot": 0, "kind": "button", "item": gem_json},
            {"slot": 1, "kind": "normal", "item": null}]
        }),
        || menu::get(MenuId(7)),
    );
    assert_eq!((sent, &*there.name, there.title.words()), (json!({"menu": 7}), "shop", "Shop".into()));
    assert_eq!((there.rows, there.on_close, &there.players[..]), (1, OnClose::Keep, &[ALEX][..]));
    assert_eq!((there.slots[0].kind, &there.slots[0].item), (menu::Kind::Button, &Some(gem())));
    assert_eq!((there.slots[1].slot, there.slots[1].kind, &there.slots[1].item), (1, menu::Kind::Normal, &None));

    let change = Change::new().title("Sold").item(3, None).kind(4, menu::Kind::Locked).button(5, gem());
    let replaced = json!({"replaced": [{"slot": 3, "item": gem_json}]});
    let (sent, old) = ask("menu.update", replaced, || menu::update(MenuId(7), change));
    assert_eq!(
        sent,
        json!({"menu": 7, "title": "Sold", "take": false, "slots": [
            {"slot": 3, "item": null}, {"slot": 4, "kind": "locked"}, {"slot": 5, "kind": "button", "item": gem_json}
        ]})
    );
    assert_eq!((old[0].slot, &old[0].item), (3, &gem()));
    let take = Change::new().slot(0, menu::Kind::Normal, None).take();
    let (sent, _) = ask("menu.update", json!({"replaced": []}), || menu::update(MenuId(7), take));
    assert_eq!(sent["take"], true);

    assert_eq!(ask("menu.close", json!(2), || menu::close(MenuId(7))), (json!({"menu": 7}), 2));
    let some = ask("menu.close", json!(1), || menu::close_for(ALEX, MenuId(7)));
    assert_eq!(some, (json!({"menu": 7, "player": ALEX}), 1));
}

#[test]
fn a_dialog_is_built() {
    fn built(dialog: Dialog) -> Value {
        let mut dialog = json!(dialog);
        assert_eq!(dialog.as_object_mut().unwrap().remove("title"), Some(json!("T")));
        dialog
    }
    assert_eq!(built(Dialog::notice("T", "OK")), json!({"type": "notice", "action": {"label": "OK"}}));
    assert_eq!(
        built(Dialog::confirm("T", Button::new("Yes").tooltip("Sure").width(80), "No")),
        json!({"type": "confirmation", "yes": {"label": "Yes", "tooltip": "Sure", "width": 80}, "no": {"label": "No"}})
    );
    let buttons = [
        Button::new("A").answer("a"),
        Button::new("B").answer_with("b", json!({"n": 1})),
        Button::new("C").command("say $(x)"),
        Button::new("D").action(Action::open_url("https://example.com")),
        Button::new("E").action(Action::show_dialog("my_pack:rules")),
        Button::new("F").action(Action::answer("f", 5)),
    ];
    assert_eq!(
        built(Dialog::choices("T", buttons).exit("Back").columns(3)),
        json!({"type": "multi_action", "exit_action": {"label": "Back"}, "columns": 3, "actions": [
            {"label": "A", "action": {"type": "dynamic/custom", "id": "a", "additions": {}}},
            {"label": "B", "action": {"type": "dynamic/custom", "id": "b", "additions": {"n": 1}}},
            {"label": "C", "action": {"type": "dynamic/run_command", "template": "say $(x)"}},
            {"label": "D", "action": {"type": "open_url", "url": "https://example.com"}},
            {"label": "E", "action": {"type": "show_dialog", "dialog": "my_pack:rules"}},
            {"label": "F", "action": {"type": "custom", "id": "f", "payload": 5}},
        ]})
    );
    let inner = Dialog::notice("T", "OK").external_title("Out");
    assert_eq!(
        built(Dialog::list("T", [inner]).button_width(90)),
        json!({"type": "dialog_list", "button_width": 90, "dialogs": [
            {"type": "notice", "title": "T", "external_title": "Out", "action": {"label": "OK"}}
        ]})
    );
    assert_eq!(built(Dialog::list("T", ["a:b", "a:c"]))["dialogs"], json!(["a:b", "a:c"]));
    assert_eq!(built(Dialog::tag("T", "a:all"))["dialogs"], "#a:all");
    assert_eq!(
        built(Dialog::server_links("T").escape(false).stay()),
        json!({"type": "server_links", "can_close_with_escape": false, "after_action": "none", "pause": false})
    );
    let waits = built(Dialog::server_links("T").wait().pause(false));
    assert_eq!((&waits["after_action"], &waits["pause"]), (&json!("wait_for_response"), &json!(false)));
}

#[test]
fn a_dialog_has_things_to_read_and_to_fill_in() {
    let cake = || Item::new("minecraft:cake");
    let picture = Picture::new(cake()).description("A cake").decorations(false).tooltip(false).size(20, 30);
    let dialog = Dialog::notice("T", "OK")
        .body("Hello")
        .body(Message::new("wide").width(300))
        .body(cake())
        .body(picture)
        .body(Body::from(Text::new("bold").bold()));
    let cake = json!({"id": "minecraft:cake", "count": 1});
    assert_eq!(
        json!(dialog)["body"],
        json!([
            {"type": "plain_message", "contents": "Hello"},
            {"type": "plain_message", "contents": "wide", "width": 300},
            {"type": "item", "item": cake, "show_decorations": true, "show_tooltip": true},
            {"type": "item", "item": cake, "description": {"contents": "A cake"}, "show_decorations": false,
             "show_tooltip": false, "width": 20, "height": 30},
            {"type": "plain_message", "contents": {"text": "bold", "bold": true}},
        ])
    );

    let dialog = Dialog::notice("T", "OK")
        .input(TextBox::new("a", "A"))
        .input(TextBox::new("b", "B").initial("x").max_length(9).multiline(3, None).label_visible(false).width(50))
        .input(Checkbox::new("c", "C"))
        .input(Checkbox::new("d", "D").ticked().values("on", "off"))
        .input(Choice::new("e", "E").option("s", "S").option("l", "L").initial("l").label_visible(false).width(60))
        .input(Slider::new("f", "F", 1..=16))
        .input(Slider::new("g", "G", 0.5..=1.5).step(0.25).initial(1).label_format("%s: %s x").width(70));
    assert_eq!(
        json!(dialog)["inputs"],
        json!([
            {"type": "text", "key": "a", "label": "A", "label_visible": true, "initial": ""},
            {"type": "text", "key": "b", "label": "B", "label_visible": false, "initial": "x", "max_length": 9,
             "multiline": {"max_lines": 3}, "width": 50},
            {"type": "boolean", "key": "c", "label": "C", "initial": false},
            {"type": "boolean", "key": "d", "label": "D", "initial": true, "on_true": "on", "on_false": "off"},
            {"type": "single_option", "key": "e", "label": "E", "label_visible": false, "width": 60, "options": [
                {"id": "s", "display": "S", "initial": false}, {"id": "l", "display": "L", "initial": true}
            ]},
            {"type": "number_range", "key": "f", "label": "F", "start": 1.0, "end": 16.0},
            {"type": "number_range", "key": "g", "label": "G", "start": 0.5, "end": 1.5, "step": 0.25,
             "initial": 1.0, "label_format": "%s: %s x", "width": 70},
        ])
    );
}

#[test]
fn a_dialog_is_shown_and_closed() {
    let reply = json!({"dialog": 3});
    let shown = ask("dialog.show", reply.clone(), || dialog::show(ALEX, "my_pack:rules"));
    assert_eq!(shown, (json!({"player": ALEX, "dialog": "my_pack:rules"}), DialogId(3)));
    let (sent, _) = ask("dialog.show", reply, || dialog::show([ALEX, SAM], Dialog::notice("T", "OK")));
    assert_eq!((&sent["players"], &sent["dialog"]["type"]), (&json!([ALEX, SAM]), &json!("notice")));
    assert_eq!(ask("dialog.close", json!(1), || dialog::close(ALEX)), (json!({"player": ALEX}), 1));
    let one = ask("dialog.close", json!(0), || dialog::close_one(ALEX, DialogId(3)));
    assert_eq!(one, (json!({"player": ALEX, "dialog": 3}), 0));
}

#[test]
fn text_becomes_java_s_components() {
    let text = Text::new("a").color(Color::GOLD).italic().underlined().strikethrough().obfuscated();
    assert_eq!(
        json!(text),
        json!({"text": "a", "color": "#FFAA00", "italic": true, "underlined": true, "strikethrough": true,
            "obfuscated": true})
    );
    assert_eq!(json!(Text::new("a").bold().plain())["bold"], false);
    let line = Text::new("a").push("b").push(Text::new("c").bold().push('d'.to_string()));
    let last = json!({"text": "c", "bold": true, "extra": ["d"]});
    assert_eq!(json!(line), json!({"text": "a", "extra": ["b", last]}));
    assert_eq!(line.words(), "abcd");
    // A list, as `/tellraw` takes it too, keeps its pieces.
    let list = Text::from(json!(["a", {"text": "b"}])).push("c");
    assert_eq!((json!(list), list.words()), (json!({"text": "a", "extra": [{"text": "b"}, "c"]}), "abc".into()));

    assert_eq!(json!(Text::translate("gui.ok", [])), json!({"translate": "gui.ok"}));
    let price = Text::translate("a.b", ["5".into(), Text::keybind("key.jump")]);
    assert_eq!(json!(price), json!({"translate": "a.b", "with": ["5", {"keybind": "key.jump"}]}));
    assert_eq!(json!(Text::score("*", "kills")), json!({"score": {"name": "*", "objective": "kills"}}));
    assert_eq!(json!(Text::selector("@a")), json!({"selector": "@a"}));

    let clicks = [
        (Action::open_url("https://a.b"), json!({"action": "open_url", "url": "https://a.b"})),
        (Action::run_command("/list"), json!({"action": "run_command", "command": "/list"})),
        (Action::suggest_command("/me "), json!({"action": "suggest_command", "command": "/me "})),
        (Action::copy("x"), json!({"action": "copy_to_clipboard", "value": "x"})),
        (Action::change_page(2), json!({"action": "change_page", "page": 2})),
        (Action::show_dialog("a:b"), json!({"action": "show_dialog", "dialog": "a:b"})),
        (Action::answer("x", json!(null)), json!({"action": "custom", "id": "x"})),
        (Action::answer("x", json!({"n": 1})), json!({"action": "custom", "id": "x", "payload": {"n": 1}})),
    ];
    for (action, wanted) in clicks {
        assert_eq!(json!(Text::new("a").click(action))["click_event"], wanted);
    }
    let hover = |hover: Hover| json!(Text::new("a").hover(hover))["hover_event"].clone();
    assert_eq!(hover("b".into()), json!({"action": "show_text", "value": "b"}));
    let bread = Item::new("minecraft:bread").count(2);
    assert_eq!(hover(bread.into()), json!({"action": "show_item", "id": "minecraft:bread", "count": 2}));
    let pig = Hover::ShowEntity { id: "minecraft:pig".into(), uuid: SAM, name: None };
    assert_eq!(hover(pig), json!({"action": "show_entity", "id": "minecraft:pig", "uuid": SAM}));
}

#[test]
fn an_item_has_words() {
    let item = Item::new("minecraft:stick").named("Wand").lore(["Old", "Heavy"]);
    let gray = |words: &str| json!({"text": words, "color": "#AAAAAA", "italic": false});
    assert_eq!(item.components["minecraft:custom_name"], json!({"text": "Wand", "italic": false}));
    assert_eq!(item.components["minecraft:lore"], json!([gray("Old"), gray("Heavy")]));
    let own = Item::new("minecraft:stick").named(Text::new("W").italic()).lore([Text::new("L").color(Color::RED)]);
    assert_eq!(own.components["minecraft:custom_name"]["italic"], true);
    assert_eq!(own.components["minecraft:lore"][0]["color"], "#FF5555");
}

#[test]
fn item_text_defaults_respect_the_first_piece_of_a_list() {
    let label = json!([
        [{"translate":"shop.key", "color":"aqua", "italic":true, "extra":["!"]}, " "],
        {"text":"5", "color":"gold", "italic":false}
    ]);
    let item = Item::new("minecraft:stick").named(label.clone()).lore([
        label,
        json!([{"text":"Slanted", "italic":true}, " too"]),
        json!([{"text":"Red", "color":"red"}]),
        json!(["Gray", {"text":"Bold", "bold":true}]),
    ]);
    let styled = json!({
        "translate":"shop.key", "color":"aqua", "italic":true,
        "extra":["!", " ", {"text":"5", "color":"gold", "italic":false}]
    });
    assert_eq!(item.components["minecraft:custom_name"], styled);
    assert_eq!(
        item.components["minecraft:lore"],
        json!([
            styled,
            {"text":"Slanted", "italic":true, "color":"#AAAAAA", "extra":[" too"]},
            {"text":"Red", "italic":false, "color":"red"},
            {"text":"Gray", "italic":false, "color":"#AAAAAA", "extra":[{"text":"Bold", "bold":true}]}
        ])
    );
}

/// The events as the game sends them (`src/app/mods.rs`), without being
/// subscribed to.
#[test]
fn menus_and_dialogs_are_heard() {
    #[derive(Deserialize)]
    struct Order {
        item: String,
        count: u32,
        half: f32,
        gift: bool,
    }
    fn start(on: &mut Handlers) -> Result {
        on.event(|_, e: MenuClicked| {
            assert_eq!((e.player, e.menu, e.button), (ALEX, MenuId(7), 40));
            info!("{} {} {:?}", e.name, e.slot, e.click);
        });
        on.event(|_, e: MenuClosed| info!("{:?} of {} closed", e.menu, e.player));
        on.event(|_, e: DialogAnswered| -> Result {
            assert_eq!(e.dialog, DialogId(3));
            if e.payload.is_null() {
                info!("{}: nothing", e.id);
            } else {
                let Order { item, count, half, gift } = e.read()?;
                info!("{}: {item} {count} {half} {gift}", e.id);
            }
            Ok(())
        });
        Ok(())
    }
    let mut game = Game::server(start);
    let clicked = |click: &str| {
        json!({"event": "menu.clicked", "player": ALEX, "menu": 7, "name": "shop", "slot": 8, "click": click,
            "button": 40})
    };
    for click in ["pickup", "quick_move", "swap", "clone", "throw", "pickup_all"] {
        game.send(clicked(click));
    }
    game.send(json!({"event": "menu.closed", "player": SAM, "menu": 7, "name": "shop"}));
    let answered = |id: &str, payload: Value| json!({"event": "dialog.answered", "player": ALEX, "dialog": 3, "id": id, "payload": payload});
    game.send(answered("shop:buy", json!({"item": "cake", "count": 4.0, "half": 0.5, "gift": true})));
    game.send(answered("minecraft:no", json!(null)));
    let clicks = [Click::Pickup, Click::QuickMove, Click::Swap, Click::Clone, Click::Throw, Click::PickupAll];
    let mut wanted = clicks.map(|c| format!("shop 8 {c:?}")).to_vec();
    wanted.push(format!("MenuId(7) of {SAM} closed"));
    wanted.push("shop:buy: cake 4 0.5 true".into());
    wanted.push("no: nothing".into());
    assert_eq!(game.log(), wanted);

    // A changed game can send anything.
    for payload in [json!(5), json!([]), json!({"item": 1}), json!({"item": "a", "count": -1.0})] {
        game.send(answered("shop:buy", payload));
    }
    assert_eq!(game.trouble().len(), 4, "{:?}", game.trouble());
    let event = Event::read(clicked("throw").to_string().replacen('{', "{\"tick\":1,", 1).as_bytes()).unwrap();
    assert!(matches!(event, Event::MenuClicked(e) if e.click == Click::Throw && e.tick == 1));
}
