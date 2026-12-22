//! `hud`, `key`, `screen` and `client` and the events of keys against the
//! fake game: what each function sends and what it makes of the game's
//! reply. The replies are as the game writes them; `sdk/checks/screens` runs
//! the same functions in the real one.

use voxelcraft_mod::client::{self, Seat};
use voxelcraft_mod::event::{Event, KeyPressed, KeyReleased};
use voxelcraft_mod::hud::{self, Align, Anchor, Bar, Icon, Image, Label, List, Rect, Toward};
use voxelcraft_mod::key::{self, Key, Pad};
use voxelcraft_mod::player::GameMode;
use voxelcraft_mod::screen::{self, Screen};
use voxelcraft_mod::testing::Game;
use voxelcraft_mod::text::{Color, Text};
use voxelcraft_mod::{Block, BlockPos, Handlers, Item, Level, Result, Rotation, Uuid, Value, Vec3, info, json};

const ALEX: Uuid = Uuid(0x0f1e2d3c_4b5a_6978_8796_a5b4c3d2e1f0);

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
fn a_hud_is_set_for_everyone_or_one_seat() {
    let list = || List::new(Anchor::BottomRight).offset(4, 2.5).size(90, 20).draw(Rect::new(1, 2).color(Color::RED));
    let set = json!({
        "id": "mana", "anchor": "bottom_right", "x": 4.0, "y": 2.5, "width": 90.0, "height": 20.0,
        "elements": [{"type": "rect", "x": 0.0, "y": 0.0, "width": 1.0, "height": 2.0, "color": "#FF5555"}]
    });
    assert_eq!(ask("hud.set", json!(null), || hud::set("mana", list())).0, set);
    let mut one = set.clone();
    one["seat"] = json!(1);
    assert_eq!(ask("hud.set", json!(null), || hud::set_for(1, "mana", list())).0, one);
    let mut alex = set;
    alex["player"] = json!(ALEX);
    assert_eq!(ask("hud.set", json!(null), || hud::set_for(ALEX, "mana", list())).0, alex);
    let empty = ask("hud.set", json!(null), || hud::set("mana", List::default())).0;
    assert_eq!(empty, json!({"id": "mana", "anchor": "top_left", "x": 0.0, "y": 0.0, "elements": []}));

    assert_eq!(ask("hud.remove", json!(true), || hud::remove("mana")), (json!({"id": "mana"}), true));
    let one = ask("hud.remove", json!(false), || hud::remove_for(2, "mana"));
    assert_eq!(one, (json!({"id": "mana", "seat": 2}), false));
    assert_eq!(ask("hud.clear", json!(true), hud::clear), (json!({}), true));
    assert_eq!(ask("hud.clear", json!(false), || hud::clear_for(ALEX)), (json!({"player": ALEX}), false));
}

#[test]
fn everything_on_a_hud_is_described() {
    fn drawn(list: List) -> Value {
        json!(list)["elements"].clone()
    }
    let see_through = Color::BLACK.opacity(0.5);
    let rects = List::default()
        .draw(Rect::new(10, 20).at(1, 2).border(Color::WHITE).border_width(3))
        .draw(Rect::new(10, 20).color(see_through));
    assert_eq!(
        drawn(rects),
        json!([
            {"type": "rect", "x": 1.0, "y": 2.0, "width": 10.0, "height": 20.0, "border": "#FFFFFF", "border_width": 3.0},
            {"type": "rect", "x": 0.0, "y": 0.0, "width": 10.0, "height": 20.0, "color": "#80000000"},
        ])
    );
    let full = Label::new(Text::new("b").bold())
        .at(-1, 2)
        .color(Color::AQUA)
        .shadow(false)
        .align(Align::Right)
        .scale(0.5)
        .wrap(80);
    assert_eq!(
        drawn(List::default().draw(Label::new("a")).draw(full)),
        json!([
            {"type": "text", "x": 0.0, "y": 0.0, "text": "a", "shadow": true, "align": "left"},
            {"type": "text", "x": -1.0, "y": 2.0, "text": {"text": "b", "bold": true}, "color": "#55FFFF",
             "shadow": false, "align": "right", "scale": 0.5, "wrap": 80},
        ])
    );
    let bread = || Item::new("minecraft:bread");
    assert_eq!(
        drawn(List::default().draw(Icon::new(bread())).draw(Icon::new(bread()).at(3, 4).scale(2).decorations(false))),
        json!([
            {"type": "item", "x": 0.0, "y": 0.0, "item": bread(), "decorations": true},
            {"type": "item", "x": 3.0, "y": 4.0, "item": bread(), "scale": 2.0, "decorations": false},
        ])
    );
    let orb = Image::new("magic:gui/orb").at(5, 6).size(24, 12).part(0, 1, 32, 16).color(Color::RED);
    assert_eq!(
        drawn(List::default().draw(Image::new("item/apple")).draw(orb)),
        json!([
            {"type": "image", "x": 0.0, "y": 0.0, "texture": "item/apple"},
            {"type": "image", "x": 5.0, "y": 6.0, "texture": "magic:gui/orb", "width": 24.0, "height": 12.0,
             "part": [0.0, 1.0, 32.0, 16.0], "color": "#FF5555"},
        ])
    );
    let full = Bar::new(60, 0.5_f32)
        .at(7, 8)
        .height(9)
        .color(Color::BLUE)
        .background(see_through)
        .border(Color::GRAY)
        .border_width(2)
        .toward(Toward::Up);
    assert_eq!(
        drawn(List::default().draw(Bar::new(60, 7)).draw(full)),
        json!([
            {"type": "bar", "x": 0.0, "y": 0.0, "width": 60.0, "value": 1.0, "toward": "right"},
            {"type": "bar", "x": 7.0, "y": 8.0, "width": 60.0, "height": 9.0, "value": 0.5, "color": "#5555FF",
             "background": "#80000000", "border": "#AAAAAA", "border_width": 2.0, "toward": "up"},
        ])
    );
    let value = |value: f64| drawn(List::default().draw(Bar::new(1, value)))[0]["value"].clone();
    assert_eq!([value(-1.0), value(f64::NAN), value(f64::INFINITY)], [0.0, 0.0, 1.0]);
    let mut many = List::default();
    many.extend((0..3).map(|n| Label::new(n.to_string())));
    assert_eq!(drawn(many)[2]["text"], "2");
}

#[test]
fn a_key_is_registered() {
    let (sent, ()) = ask("key.register", json!(null), || key::register(Key::new("cast", "Cast")));
    assert_eq!(sent, json!({"id": "cast", "name": "Cast", "default": null, "pad": null}));
    for (pad, name) in [(Pad::Up, "up"), (Pad::Left, "left"), (Pad::Right, "right")] {
        let key = Key::new("cast", Text::translate("magic.cast", [])).starts_on("key.keyboard.k").pad(pad);
        assert_eq!(
            ask("key.register", json!(null), || key::register(key)).0,
            json!({"id": "cast", "name": {"translate": "magic.cast"}, "default": "key.keyboard.k", "pad": name})
        );
    }
}

/// The events as the game sends them (`src/app/mods/keys.rs`), without being
/// subscribed to.
#[test]
fn keys_are_heard() {
    fn start(on: &mut Handlers) -> Result {
        on.event(|_, e: KeyPressed| info!("+{} {} {}", e.id, e.seat, e.player == ALEX));
        on.event(|_, e: KeyReleased| info!("-{} {} {}", e.id, e.seat, e.player == ALEX));
        Ok(())
    }
    let mut game = Game::client(start);
    let key = |event: &str| json!({"event": event, "tick": 3, "id": "cast", "seat": 1, "player": ALEX});
    game.send(key("key.pressed"));
    game.send(key("key.released"));
    assert_eq!(game.log(), ["+cast 1 true", "-cast 1 true"]);
    let event = Event::read(key("key.pressed").to_string().as_bytes()).unwrap();
    assert!(matches!(event, Event::KeyPressed(e) if e.tick == 3));
}

#[test]
fn a_view_is_described() {
    let view = |screen: Value| {
        json!({
            "seat": 1, "width": 427.0, "height": 240.5, "scale": 2.0, "screen": screen, "hud": true, "debug": false,
            "language": "en_us", "seats": [{"seat": 0, "player": Uuid(5), "name": "Sam"},
            {"seat": 1, "player": ALEX, "name": "Alex"}]
        })
    };
    let (sent, info) = ask("screen.info", view(json!(null)), || screen::info(ALEX));
    assert_eq!(sent, json!({"player": ALEX}));
    assert_eq!((info.seat, info.width, info.height, info.scale), (1, 427.0, 240.5, 2.0));
    assert_eq!((info.screen, info.hud, info.debug, &*info.language), (None, true, false, "en_us"));
    assert_eq!((info.seats[1].seat, info.seats[1].player, &*info.seats[1].name), (1, ALEX, "Alex"));
    let open = |name: &str| {
        let (sent, info) = ask("screen.info", view(json!(name)), || screen::info(0));
        assert_eq!(sent, json!({"seat": 0}));
        info.screen.unwrap()
    };
    assert_eq!([open("mod_menu"), open("menu"), open("a_later_one")], [Screen::ModMenu, Screen::Menu, Screen::Menu]);

    let reply = json!({"width": 48.0, "height": 18.0, "lines": 1});
    let (sent, size) = ask("screen.text_size", reply.clone(), || screen::text_size("Mana"));
    assert_eq!((&sent["text"], size.width, size.height, size.lines), (&json!("Mana"), 48.0, 18.0, 1));
    let label = Label::new("Mana").scale(2).wrap(50);
    let (sent, _) = ask("screen.text_size", reply, || screen::text_size(&label));
    assert_eq!((&sent["scale"], &sent["wrap"]), (&json!(2.0), &json!(50)));
}

#[test]
fn the_player_at_the_window_is_described() {
    let mut game = Game::new();
    let bread = json!({"id": "minecraft:bread", "count": 1});
    game.reply_with(
        "client.player",
        json!({
            "seat": 2, "player": ALEX, "name": "Alex", "world": "New World", "guest": true, "fps": 119.0,
            "level": "minecraft:the_end", "game_mode": "creative", "health": 17.5, "absorption": 4.0, "food": 18,
            "armor": 7, "air": -20, "experience": {"level": 5, "progress": 0.25}, "selected": 8, "held": bread,
            "rotation": [90.0, -12.5], "light": {"block": 7, "sky": 15}, "time": {"day": 2, "time": 6000},
            "target_block": {"pos": [12, 63, -5], "block": {"id": "minecraft:stone", "properties": {}}},
            "target_entity": {"type": "minecraft:pig", "name": "Pig"}
        }),
    );
    let me = client::player(Seat::Number(2)).unwrap();
    assert_eq!(game.take_calls(), [json!({"op": "client.player", "seat": 2})]);
    assert_eq!((me.seat, me.player, &*me.name, &*me.world, me.guest), (2, ALEX, "Alex", "New World", true));
    assert_eq!((me.fps, me.level, me.game_mode), (119.0, Level::End, GameMode::Creative));
    assert_eq!((me.health, me.max_health, me.absorption, me.food, me.armor), (17.5, 20.0, 4.0, 18, 7));
    assert_eq!((me.air, me.max_air, me.experience.level, me.experience.progress), (-20, 300, 5, 0.25));
    assert_eq!((me.selected, me.held, me.offhand), (8, Some(Item::new("minecraft:bread")), None));
    assert_eq!((me.pos, me.rotation), (Some(Vec3::new(0.5, 64.0, 0.5)), Some(Rotation::new(90.0, -12.5))));
    assert_eq!(me.biome.as_deref(), Some("minecraft:plains"));
    let (light, time) = (me.light.unwrap(), me.time.unwrap());
    assert_eq!((light.block, light.sky, time.day, time.time), (7, 15, 2, 6000));
    let (block, entity) = (me.target_block.unwrap(), me.target_entity.unwrap());
    assert_eq!((block.pos, block.block), (BlockPos::new(12, 63, -5), Block::new("minecraft:stone")));
    assert_eq!((&*entity.kind, &*entity.name), ("minecraft:pig", "Pig"));

    // What `reduced_debug_info` hides.
    let hidden = ["pos", "rotation", "biome", "light", "time", "target_block", "target_entity"];
    let mut changes = json!({"reduced": true});
    for field in hidden {
        changes[field] = json!(null);
    }
    game.reply_with("client.player", changes);
    let me = client::player(ALEX).unwrap();
    assert!(me.reduced && me.pos.is_none() && me.rotation.is_none() && me.biome.is_none() && me.light.is_none());
    assert!(me.time.is_none() && me.target_block.is_none() && me.target_entity.is_none());
}
