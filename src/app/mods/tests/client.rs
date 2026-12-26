//! v1.13 Track 10: client code through a real game: its HUD in each view,
//! its keys, and what is left when it stops.

use super::support::hud_echo;
use super::*;
use crate::app::keys::{Action, Input};
use crate::app::options::{KeyBinds, OptionsHost};
use crate::render::ui::{GLYPH, IMAGE, SOLID, Ui, UiVertex};
use gilrs::Button;
use voxelcraft::mods::limits;
use voxelcraft::mods::ops::hud::{Element, Hud};
use voxelcraft::resource_pack::textures::{Image, encode_png};
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

const VIEW: (f32, f32, f32) = (640.0, 480.0, 2.0);

impl Folder {
    fn client(&self, id: &str, wasm: &[u8]) {
        self.put(&format!("mods/{id}/mod.json"), &manifest(id, json!({"name": id.to_uppercase(), "client": "m.wasm"})));
        self.put(&format!("mods/{id}/m.wasm"), wasm);
    }

    /// The desktop game with one mod that runs these requests at its start.
    fn echoing(&self, requests: &[Value]) -> Game {
        self.client("echo", &hud_echo(requests));
        let mut game = self.desktop(self.installed(), false);
        assert!(game.mods.client.is_running("echo"));
        game.tick_client_mods();
        game
    }
}

fn hud(id: &str, more: Value, elements: Value) -> Value {
    let mut request = json!({"op": "hud.set", "id": id, "elements": elements});
    for (k, v) in more.as_object().unwrap() {
        request[k] = v.clone();
    }
    request
}

/// What the mods add to a view, as its physical corners, layer and colour.
fn drawn_in(game: &Game, seat: &str, (w, h, scale): (f32, f32, f32)) -> Vec<UiVertex> {
    let mut ui = Ui::with_scale(w, h, scale);
    game.mods_hud_ui(&mut ui, seat, || game.dial_of(&game.session.player));
    ui.verts
}

fn drawn(game: &Game, seat: &str) -> Vec<UiVertex> {
    drawn_in(game, seat, VIEW)
}

/// The quads as `[left, top, right, bottom]` in GUI pixels, with colours.
fn quads(verts: &[UiVertex]) -> Vec<([f32; 4], [f32; 4])> {
    let quads = verts.chunks(6).map(|q| {
        let x = |v: &UiVertex| (v.pos[0] + 1.0) / 2.0 * VIEW.0 / VIEW.2;
        let y = |v: &UiVertex| (1.0 - v.pos[1]) / 2.0 * VIEW.1 / VIEW.2;
        ([x(&q[0]), y(&q[0]), x(&q[2]), y(&q[2])].map(|v| (v * 100.0).round() / 100.0), q[0].color)
    });
    quads.collect()
}

/// The events the echo heard, in order.
fn heard(game: &Game) -> Vec<Value> {
    let lists = game.mods.client.with_me("echo", |me| me.ext.get::<Hud>().lists().to_vec()).unwrap();
    let events = lists.iter().filter(|l| l.id.parse::<u32>().is_ok()).map(|l| {
        let [Element::Item(i)] = &l.elements[..] else { panic!("{l:?}") };
        voxelcraft::mods::values::item_json(Some(&i.stack))["components"]["minecraft:custom_data"].clone()
    });
    events.collect()
}

/// The keys it heard, as `+key@seat` and `-key@seat`.
fn presses(game: &Game) -> Vec<String> {
    let presses = heard(game).into_iter().map(|e| {
        let sign = match e["event"].as_str().unwrap() {
            "key.pressed" => '+',
            "key.released" => '-',
            other => panic!("{other}"),
        };
        let seat = e["seat"].as_u64().unwrap();
        let name = if seat == 0 { "Host".into() } else { format!("Player{}", seat + 1) };
        assert_eq!(e["player"], player_uuid(&name));
        format!("{sign}{}@{seat}", e["id"].as_str().unwrap())
    });
    presses.collect()
}

fn key(id: &str, more: Value) -> Value {
    let mut request = json!({"op": "key.register", "id": id, "name": format!("The {id}")});
    for (k, v) in more.as_object().unwrap() {
        request[k] = v.clone();
    }
    request
}

/// As the window does for a key going down and up.
pub(super) fn down(game: &mut Game, code: KeyCode) {
    game.on_key(code);
    if !game.menu.is_open() && !game.console.open {
        game.keys.insert(Input::Key(code));
    }
}

pub(super) fn up(game: &mut Game, code: KeyCode) {
    game.keys.remove(&Input::Key(code));
    game.on_release(Input::Key(code));
}

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

#[test]
fn a_hud_is_drawn_where_it_belongs_until_it_goes() {
    let f = Folder::new("hud");
    let rect = json!([{"type": "rect", "x": 1, "width": 10, "height": 20, "color": "#FF0000"}]);
    let mut game = f.echoing(&[
        hud("a", json!({}), rect.clone()),
        hud("b", json!({"anchor": "bottom_right", "x": 5, "y": 6}), rect.clone()),
        hud("c", json!({"anchor": "center"}), rect),
    ]);
    // The view is 320 x 240 GUI pixels.
    let wanted = [[1.0, 0.0, 11.0, 20.0], [305.0, 214.0, 315.0, 234.0], [155.0, 110.0, 165.0, 130.0]];
    assert_eq!(quads(&drawn(&game, "Host")), wanted.map(|at| (at, RED)));
    // The same at another GUI scale, twice from what it kept.
    let small = drawn_in(&game, "Host", (640.0, 480.0, 1.0));
    assert_eq!(small.len(), 18);
    assert!((small[0].pos[0] - (1.0 / 640.0 * 2.0 - 1.0)).abs() < 1e-5);
    let again = drawn_in(&game, "Host", (640.0, 480.0, 1.0));
    assert!(small.iter().zip(&again).all(|(a, b)| a.pos == b.pos));

    // Over the vanilla HUD and under what covers it, and gone with F1.
    let all = |game: &mut Game| game.build_ui(Instant::now()).0;
    let red = |verts: &[UiVertex]| verts.iter().filter(|v| v.color == RED && v.layer == SOLID).count();
    assert_eq!(red(&all(&mut game)), 18);
    game.show_hud = false;
    assert_eq!((red(&all(&mut game)), drawn(&game, "Host").len()), (0, 0));
    game.show_hud = true;
    game.open_menu();
    let menu = all(&mut game);
    assert_eq!(red(&menu), 18);
    assert!(menu.iter().rposition(|v| v.color == RED).unwrap() < menu.len() - 6, "the menu is over it");
    game.menu = Default::default();

    game.mods.client.stop("echo", "test");
    game.tick_client_mods();
    assert_eq!((red(&all(&mut game)), drawn(&game, "Host").len()), (0, 0));
}

#[test]
fn nothing_is_left_when_the_world_closes() {
    let f = Folder::new("hud-close");
    let mut game = f.echoing(&[
        hud("a", json!({}), json!([{"type": "text", "text": "hi"}])),
        key("open", json!({"default": "key.keyboard.k"})),
    ]);
    down(&mut game, KeyCode::KeyK);
    assert!(!drawn(&game, "Host").is_empty());
    game.close_mods();
    assert!(drawn(&game, "Host").is_empty());
    game.release_mod_keys();
    game.tick_client_mods();
    assert!(drawn(&game, "Host").is_empty());
}

#[test]
fn elements_are_drawn_as_they_are_described() {
    let f = Folder::new("hud-elements");
    let game = f.echoing(&[hud(
        "a",
        json!({}),
        json!([
            {"type": "bar", "width": 12, "height": 6, "value": 0.25, "color": "#FF0000", "background": "#0000FF",
             "border": "#00FF00"},
            {"type": "bar", "y": 10, "width": 12, "height": 6, "value": 0.5, "color": "#FF0000",
             "background": "#0000FF", "toward": "up"},
            {"type": "rect", "y": 20, "width": 4, "height": 4, "color": "#80FF0000", "border": "#8000FF00",
             "border_width": 9},
            {"type": "image", "y": 30, "texture": "item/apple", "part": [8, 0, 8, 4], "color": "#80FFFFFF"},
            {"type": "image", "y": 50, "width": 8, "height": 8, "texture": "nobody:nothing"},
            {"type": "image", "y": 60, "texture": "item/apple", "part": [16, 0, 4, 4]},
        ]),
    )]);
    let verts = drawn(&game, "Host");
    let (green, blue) = ([0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    let quads = quads(&verts);
    assert_eq!(
        quads[..6],
        [
            ([0.0, 0.0, 12.0, 1.0], green),
            ([0.0, 5.0, 12.0, 6.0], green),
            ([0.0, 1.0, 1.0, 5.0], green),
            ([11.0, 1.0, 12.0, 5.0], green),
            ([3.5, 1.0, 11.0, 5.0], blue),
            ([1.0, 1.0, 3.5, 5.0], RED),
        ]
    );
    assert_eq!(quads[6..8], [([0.0, 10.0, 12.0, 13.0], blue), ([0.0, 13.0, 12.0, 16.0], RED)]);
    // A border as thick as the rectangle leaves no inside, and covers it once.
    let half = 128.0 / 255.0;
    assert_eq!(
        quads[8..10],
        [([0.0, 20.0, 4.0, 22.0], [0.0, 1.0, 0.0, half]), ([0.0, 22.0, 4.0, 24.0], [0.0, 1.0, 0.0, half])]
    );
    let apple = &verts[60..66];
    assert!(apple.iter().all(|v| v.layer >= 0.0 && v.color == [1.0, 1.0, 1.0, half]));
    assert_eq!((apple[0].uv, apple[2].uv), ([0.5, 0.0], [1.0, 0.25]));
    // Java's missing texture, and a part outside the picture is nothing.
    let magenta = [f32::from(0xF8u8) / 255.0, 0.0, f32::from(0xF8u8) / 255.0, 1.0];
    assert_eq!(quads.len(), 15);
    assert_eq!((quads[11].1, quads[12].1), ([0.0, 0.0, 0.0, 1.0], magenta));
}

#[test]
fn text_wraps_aligns_and_shows_the_players_keys() {
    let f = Folder::new("hud-text");
    let text = |more: Value| {
        let mut e = json!({"type": "text", "shadow": false});
        for (k, v) in more.as_object().unwrap() {
            e[k] = v.clone();
        }
        json!([e])
    };
    let mut game = f.echoing(&[
        key("open", json!({"default": "key.keyboard.k"})),
        hud("a", json!({}), text(json!({"text": "ii ii", "wrap": 6}))),
        hud("b", json!({"anchor": "top_right"}), text(json!({"text": "ii", "align": "right"}))),
        hud("c", json!({"y": 100}), text(json!({"text": {"keybind": "echo:open"}}))),
    ]);
    game.build_ui(Instant::now());
    let verts = drawn(&game, "Host");
    assert!(verts.iter().all(|v| v.layer == GLYPH));
    let q = quads(&verts);
    assert_eq!(q.len(), 7);
    assert_eq!(q[2].0[1] - q[0].0[1], voxelcraft::font::LINE_HEIGHT as f32, "the second line");
    assert_eq!(q[2].0[0], q[0].0[0]);
    let wide = voxelcraft::font::width("ii") as f32;
    assert_eq!(q[4].0[0] - q[0].0[0], 320.0 - wide);
    let glyph = |verts: &[UiVertex]| verts[36].uv;
    let k = glyph(&verts);
    // Bound to another key: the text changes though the list didn't.
    let list = game.mods.keys.list().clone();
    game.settings.keys.set_mod(&list[0], Input::Key(KeyCode::KeyJ));
    game.build_ui(Instant::now());
    assert_ne!(glyph(&drawn(&game, "Host")), k);
    assert_eq!(voxelcraft::text::key_name("echo:open"), "J");
}

/// A pack's own pictures, such as a mod's assets once they are one.
#[test]
fn pictures_of_packs_go_into_the_atlas_and_make_room() {
    let f = Folder::new("hud-pictures");
    let picture = |w: usize, h: usize| encode_png(&Image { w, h, px: vec![[9, 8, 7, 255]; w * h] });
    f.put("pack/pack.mcmeta", br#"{"pack": {"min_format": 88, "max_format": 88, "description": ""}}"#);
    f.put("pack/assets/art/textures/gui/logo.png", &picture(40, 20));
    f.put("pack/assets/art/textures/gui/large.png", &picture(1024, 512));
    f.put("pack/assets/art/textures/gui/huge.png", &picture(1025, 1));
    f.put("pack/assets/art/textures/gui/broken.png", b"\x89PNG\r\n\x1a\n");
    for i in 0..9 {
        f.put(&format!("pack/assets/art/textures/big/{i}.png"), &picture(256, 256));
    }
    let image = |id: &str| json!({"type": "image", "texture": id, "width": 10, "height": 10});
    f.client("puppet", &puppet());
    f.put("mods/puppet/assets/puppet/textures/gui/own.png", &picture(24, 12));
    for i in 0..8 {
        f.put(&format!("mods/puppet/assets/puppet/textures/big/{i}.png"), &picture(1024, 1024));
    }
    let mut game = f.desktop(f.installed(), false);
    let mut settings = settings::Settings::default();
    game.packs = resource_packs::Packs::load(None, &[f.0.join("pack")], &mut settings, game.mods.installed.mods());
    let show = |game: &mut Game, ids: &[String]| {
        let elements: Vec<Value> = ids.iter().map(|id| image(id)).collect();
        game.mods.client.post_to(Event::Message, "puppet", || hud("a", json!({}), json!(elements)));
        for _ in 0..30 {
            game.tick_client_mods();
        }
        let verts = drawn(game, "Host");
        // The part of the atlas each takes; none for the missing texture.
        let at = verts.chunks(6).filter(|q| q[0].layer == IMAGE);
        at.map(|q| [q[0].uv[0], q[0].uv[1], q[2].uv[0], q[2].uv[1]].map(|v| (v * 1024.0).round() as u32))
            .collect::<Vec<_>>()
    };
    let ids = |names: &[&str]| names.iter().map(|n| format!("art:{n}")).collect::<Vec<_>>();
    let art = show(&mut game, &ids(&["gui/logo", "gui/large", "gui/huge", "gui/broken", "gui/none"]));
    // The large one is a quarter of its size; three are missing.
    assert_eq!(art.iter().map(|r| (r[2] - r[0], r[3] - r[1])).collect::<Vec<_>>(), [(40, 20), (256, 128)]);
    assert!(art.iter().all(|r| r[1] >= 512 && (r[0] >= 146 || r[1] >= 692)), "only in its own room: {art:?}");
    assert!(art[0][2] <= art[1][0] || art[0][3] <= art[1][1], "beside each other");

    // Four of these fit below the book. The next four take their place.
    let big = |from: usize, to: usize| (from..to).map(|i| format!("art:big/{i}")).collect::<Vec<_>>();
    assert_eq!(show(&mut game, &big(0, 4)).len(), 4);
    let next = show(&mut game, &big(4, 8));
    assert_eq!(next.len(), 4);
    assert!(next.iter().all(|r| r[1] >= 692 && r[3] <= 1024 && r[2] - r[0] == 256), "{next:?}");
    // Five at once don't: one shows as missing, until there is room.
    assert_eq!(show(&mut game, &big(0, 5)).len(), 4);
    assert_eq!(show(&mut game, &big(4, 5)).len(), 1);

    // The mod's own assets are under the packs, except in Safe Mode.
    let own = ["puppet:gui/own".to_owned()];
    let at = show(&mut game, &own);
    assert_eq!(at.iter().map(|r| (r[2] - r[0], r[3] - r[1])).collect::<Vec<_>>(), [(24, 12)]);
    // However often they take each other's place, they stay: what is read
    // again doesn't count towards the limit of all mods' pictures.
    let turns = voxelcraft::mods::limits::ASSET_PIXELS / (4 * 1024 * 1024) + 2;
    for turn in 0..turns as usize {
        let four: Vec<String> = (0..4).map(|i| format!("puppet:big/{}", i + turn % 2 * 4)).collect();
        assert_eq!(show(&mut game, &four).len(), 4, "turn {turn}");
    }
    assert!(game.packs.use_mods(false));
    game.packs.note_applied();
    assert!(show(&mut game, &own).is_empty());
}

#[test]
fn hud_player_information_follows_the_seat_across_levels() {
    use crate::app::guest_travel::TripRoute;
    use crate::world::terrain::Dimension;
    let f = Folder::new("seat-levels");
    let mut game = f.desktop(f.installed(), false);
    game.session.player.pos = glam::DVec3::new(8.5, 64., 8.5);
    game.world.load_ground_now(game.session.player.pos.floor().as_ivec3(), 0);
    game.virtual_pad("play");
    game.place_capture_pad(Dimension::Nether);
    let i = game.level_index(Dimension::Nether).unwrap();
    let check = |game: &Game| {
        let seats = game.mod_scene().seats;
        assert_eq!(seats.len(), 2);
        assert_eq!(seats[0].player.level, Dimension::Overworld);
        assert!(seats[0].player.place.as_ref().unwrap().biome.is_some());
        assert_eq!(seats[1].player.level, Dimension::Nether);
        assert!(seats[1].player.place.as_ref().unwrap().biome.is_none(), "only the host's column is loaded");
    };
    check(&game);
    game.with_level(i, |g| {
        check(g);
        let pos = g.session.player.pos;
        g.depart_player("Player2", Dimension::End, TripRoute::At { pos });
    });
    let seats = game.mod_scene().seats;
    assert_eq!(seats[1].player.level, Dimension::End);
    assert!(seats[1].player.place.is_none(), "a travelling player has no world to sample yet");
}

#[test]
fn each_seat_has_its_own_hud_and_keys() {
    let f = Folder::new("seats");
    let rect = |color: &str| json!([{"type": "rect", "width": 5, "height": 5, "color": color}]);
    f.client("puppet", &puppet());
    f.client(
        "echo",
        &hud_echo(&[
            hud("all", json!({}), rect("#FF0000")),
            key("open", json!({"default": "key.keyboard.k", "pad": "up"})),
        ]),
    );
    let mut game = f.desktop(f.installed(), false);
    game.virtual_pad("");
    assert_eq!(game.followed().map(|(n, _)| n.clone()).collect::<Vec<_>>(), ["Player2"]);
    let ask = |game: &mut Game, request: Value| {
        game.mods.client.post_to(Event::Message, "puppet", || request);
        game.tick_client_mods();
    };
    let green = [0.0, 1.0, 0.0, 1.0];
    ask(&mut game, hud("mine", json!({"player": player_uuid("Player2")}), rect("#00FF00")));
    // The rectangles: `echo` shows what it hears as items.
    let colours = |game: &Game, seat: &str| {
        let solid: Vec<UiVertex> = drawn(game, seat).into_iter().filter(|v| v.layer == SOLID).collect();
        quads(&solid).iter().map(|q| q.1).collect::<Vec<_>>()
    };
    assert_eq!((colours(&game, "Host"), colours(&game, "Player2")), (vec![RED], vec![RED, green]));
    // Its own view draws it, unless F1 hides it.
    let count = |game: &Game| {
        let bot = &game.agents.players["Player2"];
        let ui = game.follower_ui("Player2", bot, (427, 480), Instant::now());
        ui.iter().filter(|v| v.color == green && v.layer == SOLID).count()
    };
    assert_eq!(count(&game), 6);
    game.show_hud = false;
    assert_eq!(count(&game), 0);
    game.show_hud = true;

    let reply = |game: &Game, request: Value| {
        let reply = game.mods.client.call("puppet", Event::Message, request, None).unwrap().unwrap();
        assert_eq!(reply["error"], Value::Null, "{reply}");
        reply["ok"].clone()
    };
    let info = reply(&game, json!({"op": "screen.info", "seat": 1}));
    assert_eq!((&info["screen"], info["seats"].as_array().unwrap().len()), (&Value::Null, 2));
    let player = reply(&game, json!({"op": "client.player", "seat": 1}));
    assert_eq!(
        (&player["name"], &player["world"], &player["guest"]),
        (&json!("Player2"), &json!("world"), &json!(false))
    );

    // The keyboard is the host's, the controller its player's.
    down(&mut game, KeyCode::KeyK);
    game.mod_pad_button("Player2", Button::DPadUp, true);
    game.mod_pad_button("Player2", Button::DPadDown, true);
    game.mod_pad_button("Player2", Button::South, true);
    game.tick_client_mods();
    game.mod_pad_button("Player2", Button::DPadUp, false);
    game.tick_client_mods();
    assert_eq!(presses(&game), ["+open@0", "+open@1", "-open@1"]);
    // A menu of theirs lets go of their keys only, and takes the button.
    game.mod_pad_button("Player2", Button::DPadUp, true);
    game.pads.show("Player2", crate::app::pad_menu::Menu::Pause { choice: 0 });
    game.tick_client_mods();
    game.mod_pad_button("Player2", Button::DPadUp, true);
    game.tick_client_mods();
    assert_eq!(presses(&game)[3..], ["+open@1", "-open@1"]);
    ask(&mut game, json!({"op": "hud.remove", "id": "nothing"}));
    assert_eq!(reply(&game, json!({"op": "screen.info", "seat": 1}))["screen"], "menu");

    // They leave: what was for them goes.
    game.leave_pad("Player2");
    game.tick_client_mods();
    assert_eq!(colours(&game, "Host"), [RED]);
    let mine = |me: &mut voxelcraft::mods::Me| me.ext.get::<Hud>().lists().len();
    assert_eq!(game.mods.client.with_me("puppet", mine), Some(0));
}

#[test]
fn keys_are_heard_in_play_only_and_always_let_go() {
    let f = Folder::new("keys");
    let mut game = f.echoing(&[
        key("k", json!({"default": "key.keyboard.k"})),
        key("also", json!({"default": "key.keyboard.k"})),
        key("mouse", json!({"default": "key.mouse.4"})),
        key("none", json!({})),
        key("escape", json!({"default": "key.keyboard.escape"})),
        key("nonsense", json!({"default": "key.keyboard.nonsense"})),
    ]);
    down(&mut game, KeyCode::KeyK);
    down(&mut game, KeyCode::KeyL);
    up(&mut game, KeyCode::KeyK);
    // Down and up within one tick: both are heard, in order.
    game.tick_client_mods();
    assert_eq!(presses(&game), ["+k@0", "+also@0", "-k@0", "-also@0"]);
    game.menu = Default::default();
    let from = |game: &Game, n: usize| presses(game)[n..].to_vec();

    // Held, and a screen opens.
    let mouse = Input::Mouse(MouseButton::Back);
    game.keys.insert(mouse);
    game.on_press(mouse);
    for _ in 0..3 {
        game.tick_client_mods();
    }
    assert_eq!(from(&game, 4), ["+mouse@0"]);
    game.toggle_inventory();
    game.tick_client_mods();
    assert_eq!(from(&game, 5), ["-mouse@0"]);
    // Not while a screen, the chat or a menu is open, or when dead.
    down(&mut game, KeyCode::KeyK);
    game.toggle_inventory();
    game.keys.clear();
    game.console.open = true;
    game.on_press(Input::Key(KeyCode::KeyK));
    game.console.open = false;
    game.open_menu();
    game.on_press(Input::Key(KeyCode::KeyK));
    game.menu = Default::default();
    game.on_press(Input::Unbound);
    // The key that opens the chat isn't typed into it, but is still a press.
    game.tick_client_mods();
    assert_eq!(from(&game, 6), [""; 0]);

    // The mod stops with a key held: nothing is left of it.
    down(&mut game, KeyCode::KeyK);
    game.mods.client.stop("echo", "test");
    game.tick_client_mods();
    game.keys.clear();
    game.tick_client_mods();
    assert!(!game.mods.client.is_running("echo"));
}

#[test]
fn a_mods_keys_are_in_key_binds_saved_and_kept_while_it_is_away() {
    let f = Folder::new("key-binds");
    f.client(
        "map",
        &hud_echo(&[
            key("zoom", json!({"default": "key.keyboard.w"})),
            key("open", json!({"default": "key.keyboard.k"})),
        ]),
    );
    f.client("zz", &hud_echo(&[key("open", json!({"default": "key.keyboard.k"}))]));
    let mut game = f.desktop(f.installed(), true);
    let list = game.mod_keys();
    assert_eq!(list.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["map:zoom", "map:open", "zz:open"]);
    assert_eq!((list[0].mod_name.as_str(), list[0].label.as_str()), ("MAP", "The zoom"));

    let screen = |game: &Game| {
        use crate::app::gui::{Kind, Screen};
        let widgets = KeyBinds::default().widgets(game, (640.0, 360.0));
        let headings = widgets.iter().filter_map(|w| match &w.kind {
            Kind::Heading(l) => Some(l.clone()),
            _ => None,
        });
        let headings: Vec<String> = headings.collect();
        (headings, widgets)
    };
    let tip = |game: &Game, id: crate::app::options::KeyBindsId| {
        let (_, widgets) = screen(game);
        widgets.iter().find(|w| w.id == id).unwrap().tooltip.clone().unwrap_or_default()
    };
    use crate::app::options::KeyBindsId as Id;
    assert_eq!(screen(&game).0[8..], ["VoxelCraft", "MAP", "ZZ"]);
    // Clashes are marked on both sides, though all are defaults.
    assert_eq!(tip(&game, Id::ModChange(0)), "This key is also used for:\nWalk Forward");
    assert_eq!(tip(&game, Id::Change(Action::Forward)), "This key is also used for:\nThe zoom");
    assert_eq!(tip(&game, Id::ModChange(1)), "This key is also used for:\nThe open");
    assert_eq!(tip(&game, Id::Change(Action::Jump)), "");

    let keys = &mut game.settings.keys;
    keys.set_mod(&list[0], Input::Mouse(MouseButton::Forward));
    keys.set_mod(&list[2], Input::Unbound);
    assert_eq!((tip(&game, Id::ModChange(0)), tip(&game, Id::ModChange(1))), (String::new(), String::new()));
    let saved = |keys: &crate::app::keys::Bindings| {
        let mut text = String::new();
        keys.serialize(&mut text);
        text.lines().filter(|l| l.contains(':')).map(str::to_owned).collect::<Vec<_>>()
    };
    let lines = ["key_map:zoom=key.mouse.5", "key_zz:open=key.keyboard.unknown"];
    assert_eq!(saved(&game.settings.keys), lines);

    // Through the options file, with the mods away and back again.
    game.save_settings().unwrap();
    let text = f.text("options.txt");
    let read = settings::Settings::parse(&text);
    assert_eq!(read.keys, game.settings.keys);
    assert_eq!(saved(&read.keys), lines);
    let mut away = read.keys;
    away.reset_all(&[]);
    assert_eq!(saved(&away), lines, "Reset Keys doesn't touch the keys of mods that aren't here");
    away.reset_all(&list[2..]);
    assert_eq!(saved(&away), lines[..1]);
    assert!(away.all_reset(&list[2..]) && !away.all_reset(&list));
    away.reset_mod(&list[0]);
    assert_eq!((saved(&away), away.get_mod(&list[0])), (vec![], Input::Key(KeyCode::KeyW)));

    // Only lines a mod could have made are kept.
    let odd = settings::Settings::parse(
        "key_map:zoom=garbage\nkey_Map:zoom=key.keyboard.a\nkey_map:zo om=key.keyboard.a\nkey_:=key.keyboard.a\n\
         key_a:b:c=key.keyboard.a\nkey_map:x=key.keyboard.escape\n",
    );
    assert_eq!(saved(&odd.keys), [""; 0]);
}

#[test]
fn a_saved_key_is_the_one_that_works() {
    let f = Folder::new("rebound");
    f.client("echo", &hud_echo(&[key("open", json!({"default": "key.keyboard.k"}))]));
    let mut game = f.desktop(f.installed(), false);
    game.settings = settings::Settings::parse("key_echo:open=key.keyboard.j\nrender_distance=2\n");
    down(&mut game, KeyCode::KeyK);
    down(&mut game, KeyCode::KeyJ);
    game.tick_client_mods();
    assert_eq!(presses(&game), ["+open@0"]);
}

#[test]
fn a_player_is_told_of_their_own_game() {
    let f = Folder::new("scene");
    f.client("puppet", &puppet());
    let mut game = f.desktop(f.installed(), false);
    let player = |game: &mut Game| {
        game.mods.client.post_to(Event::Message, "puppet", || json!({"op": "hud.clear"}));
        game.tick_client_mods();
        let reply = game.mods.client.call("puppet", Event::Message, json!({"op": "client.player"}), None);
        reply.unwrap().unwrap()["ok"].clone()
    };
    (game.day_count, game.day_time) = (3, 0.25);
    let p = player(&mut game);
    assert_eq!((&p["name"], &p["level"], &p["guest"]), (&json!("Host"), &json!("minecraft:overworld"), &json!(false)));
    assert_eq!(p["time"], json!({"day": 3, "time": 6000}));
    assert_eq!(p["pos"], place_json(game.session.player.pos));
    assert_eq!((&p["health"], &p["food"], &p["air"]), (&json!(20.0), &json!(20), &json!(300)));
    game.gamerules.set("reduced_debug_info", "true").unwrap();
    let p = player(&mut game);
    assert_eq!((&p["reduced"], &p["pos"], &p["target_block"]), (&json!(true), &Value::Null, &Value::Null));
}

#[test]
fn a_guests_own_client_code_runs_on_the_guest() {
    let f = Folder::new("guest-hud");
    f.client("puppet", &puppet());
    f.client("echo", &hud_echo(&[hud("a", json!({}), json!([{"type": "text", "text": "hi"}]))]));
    let args = crate::parse_args_from(
        ["--join", "127.0.0.1:1", "--profile", "Alex", "--screenshot", "unused.png"].map(String::from),
    )
    .unwrap();
    let mut guest = Game::start(f.shell(f.installed(), false), &args, &f.0, "lan-client", None, WorldData::guest());
    guest.open_mods();
    guest.mods.client.post_to(Event::Message, "puppet", || json!({"op": "hud.clear"}));
    guest.tick_client_mods();
    assert!(!drawn(&guest, "Alex").is_empty());
    let reply = guest.mods.client.call("puppet", Event::Message, json!({"op": "client.player"}), None);
    assert_eq!(reply.unwrap().unwrap()["ok"]["name"], "Alex");
}

/// The largest HUD of each of several mods: what a view gets is bounded.
#[test]
fn a_hostile_hud_costs_a_frame_only_so_much() {
    let f = Folder::new("hostile-hud");
    let ids = ["aa", "bb", "cc", "dd", "ee"];
    for id in ids {
        f.client(id, &puppet());
    }
    let mut game = f.desktop(f.installed(), false);
    let texts = |lists: usize| {
        let obfuscated = json!({"text": "x".repeat(1000), "obfuscated": true, "bold": true, "underlined": true});
        (0..lists)
            .map(move |i| hud(&i.to_string(), json!({}), json!([{"type": "text", "text": obfuscated, "wrap": 300}])))
    };
    let ask = |game: &mut Game, id: &str, request: Value| {
        game.mods.client.post_to(Event::Message, id, || request);
        game.tick_client_mods();
    };
    for id in ids {
        for request in texts(4) {
            ask(&mut game, id, request);
        }
    }
    let verts = drawn(&game, "Host");
    assert!(verts.len() <= 6 * limits::HUD_QUADS_ALL && !verts.is_empty(), "{}", verts.len());
    // Lists that cover the view again and again: eight times for a mod.
    for id in ids {
        ask(&mut game, id, json!({"op": "hud.clear"}));
        for i in 0..20 {
            let rect =
                json!([{"type": "rect", "x": -100, "y": -100, "width": 8000, "height": 8000, "color": "#40FF0000"}]);
            ask(&mut game, id, hud(&i.to_string(), json!({}), rect));
        }
    }
    assert_eq!(drawn(&game, "Host").len(), 6 * 24, "24 times for all of them");
    for id in &ids[1..] {
        ask(&mut game, id, json!({"op": "hud.clear"}));
    }
    assert_eq!(drawn(&game, "Host").len(), 6 * 8);
    // What is out of view isn't sent.
    ask(&mut game, "aa", json!({"op": "hud.clear"}));
    let far = json!([{"type": "rect", "x": 4000, "width": 5, "height": 5, "color": "red"},
        {"type": "text", "y": -50, "text": "above"}]);
    ask(&mut game, "aa", hud("far", json!({"height": 10}), far));
    assert_eq!(quads(&drawn(&game, "Host")), []);
}

#[test]
fn without_client_code_nothing_is_done() {
    let f = Folder::new("no-client");
    let mut game = f.desktop(Default::default(), false);
    assert!(!game.mods.client.is_on() && game.mods.keys.list().is_empty());
    let mut ui = Ui { verts: Vec::new(), portrait: None, width: 640.0, height: 480.0, scale: 2.0 };
    game.mods_hud_ui(&mut ui, "Host", || panic!("nothing asks for this"));
    down(&mut game, KeyCode::KeyK);
    game.tick_client_mods();
    assert_eq!(ui.verts.capacity(), 0);
}
