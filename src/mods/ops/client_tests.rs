//! What client code may show, ask and register: right and wrong requests,
//! limits, seats, and what is left when a mod stops.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use glam::DVec3;

use super::*;
use crate::mods::ops::hud::{Align, Anchor, Bar, Element, Frame, Hud, Image, Item, List, TextBox, Toward, shown_to};
use crate::mods::ops::key::Pad;
use crate::mods::tests::support::{hud_echo, manifest, puppet};
use crate::mods::{Event, Installed, Mods, WorldInfo};
use crate::text::Text;

/// A folder of mods with client code only.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn new(name: &str, mods: &[(&str, Vec<u8>)]) -> Folder {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vc-client-mods-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (id, wasm) in mods {
            std::fs::create_dir_all(dir.join(id)).unwrap();
            std::fs::write(dir.join(id).join("mod.json"), manifest(id, json!({"client": "m.wasm"}))).unwrap();
            std::fs::write(dir.join(id).join("m.wasm"), wasm).unwrap();
        }
        Folder(dir)
    }

    fn start(&self) -> (Installed, Mods) {
        let installed = Installed::load(&self.0);
        assert_eq!(installed.refused(), []);
        let mods = Mods::start(&installed, Side::Client, WorldInfo::default());
        (installed, mods)
    }
}

fn puppets(name: &str, ids: &[&str]) -> (Folder, Mods) {
    let f = Folder::new(name, &ids.iter().map(|id| (*id, puppet())).collect::<Vec<_>>());
    let mods = f.start().1;
    mods.show(scene());
    (f, mods)
}

/// A window with two players: Host and Guest.
fn scene() -> Scene {
    let host = PlayerView {
        game_mode: "survival",
        health: 13.5,
        max_health: 20.0,
        food: 17,
        air: 300,
        max_air: 300,
        experience_level: 5,
        experience_progress: 0.25,
        selected: 3,
        place: Some(Place {
            pos: DVec3::new(1.5, 64.0, -3.25),
            rotation: (90.0, -12.5),
            biome: Some("minecraft:plains".into()),
            light: (7, 15),
            day_time: 2 * 24_000 + 6_000,
            target_block: Some((IVec3::new(1, 63, -4), Block::STONE)),
            target_entity: Some(("minecraft:pig".into(), "Pig".into())),
        }),
        ..PlayerView::default()
    };
    let seat = |name: &str, screen, player| Seat {
        name: name.into(),
        size: (320.0, 180.0),
        scale: 2.0,
        screen,
        hud: true,
        debug: false,
        player,
    };
    Scene {
        seats: vec![seat("Host", None, host), seat("Guest", Some("inventory"), PlayerView::default())],
        fps: 119.6,
        world: "My World".into(),
        guest: false,
        language: "en_us".into(),
    }
}

fn ask(mods: &Mods, id: &str, request: Value) -> Result<Value, String> {
    // As at the start of a later tick, so that fuel isn't what is tested.
    mods.begin_tick();
    let reply = mods.call(id, Event::Message, request, None).unwrap().unwrap();
    match reply.get("ok") {
        Some(value) => Ok(value.clone()),
        None => Err(reply["error"].as_str().unwrap().to_owned()),
    }
}

fn op(mods: &Mods, request: Value) -> Result<Value, String> {
    ask(mods, "puppet", request)
}

fn set(mods: &Mods, id: &str, elements: Value) -> Result<Value, String> {
    op(mods, json!({"op": "hud.set", "id": id, "elements": elements}))
}

fn lists(mods: &Mods, id: &str) -> Vec<Arc<List>> {
    mods.with_me(id, |me| me.ext.get::<Hud>().lists().to_vec()).unwrap()
}

fn plain(text: &str) -> TextBox {
    TextBox {
        at: [0.0; 2],
        text: Text::from(text),
        color: 0xFFFF_FFFF,
        shadow: true,
        align: Align::Left,
        scale: 1.0,
        wrap: None,
    }
}

#[test]
fn every_element_is_read_with_its_defaults() {
    let (_f, mods) = puppets("elements", &["puppet"]);
    let reply = op(
        &mods,
        json!({"op": "hud.set", "id": "a", "anchor": "bottom_right", "x": 4, "y": -2.5, "width": 100, "elements": [
            {"type": "rect", "width": 10, "height": 5, "color": "#80FF0000"},
            {"type": "rect", "x": 1, "y": 2, "width": 10, "height": 5, "border": "gold", "border_width": 2},
            {"type": "text", "text": "hi"},
            {"type": "text", "x": 3, "y": 4, "text": {"text": "red", "color": "red"}, "color": "#00ff00",
             "shadow": false, "align": "center", "scale": 2, "wrap": 50},
            {"type": "item", "item": {"id": "minecraft:diamond_sword", "components": {"minecraft:damage": 5}}},
            {"type": "item", "x": 20, "item": {"id": "stone", "count": 12}, "scale": 0.5, "decorations": false},
            {"type": "image", "texture": "item/apple"},
            {"type": "image", "texture": "my_mod:gui/logo", "width": 32, "height": 8, "part": [0, 8, 64, 16],
             "color": "#80FFFFFF"},
            {"type": "bar", "width": 50, "value": 0.25},
            {"type": "bar", "width": 5, "height": 50, "value": 7, "color": "aqua", "background": "#40000000",
             "border": "white", "toward": "up"},
        ]}),
    );
    assert_eq!(reply, Ok(Value::Null));
    let lists = lists(&mods, "puppet");
    let list = &lists[0];
    assert_eq!((list.id.as_str(), &list.seat, list.anchor), ("a", &None, Anchor { across: 2, down: 2 }));
    assert_eq!((list.offset, list.size), ([4.0, -2.5], [Some(100.0), None]));
    let frame = |at, size, color, border, border_width| Frame { at, size, color, border, border_width };
    let item = |i: usize| match &list.elements[i] {
        Element::Item(i) => *i,
        other => panic!("{other:?}"),
    };
    let e = &list.elements;
    assert_eq!(e[0], Element::Rect(frame([0.0; 2], [10.0, 5.0], 0x80FF_0000, 0, 1.0)));
    assert_eq!(e[1], Element::Rect(frame([1.0, 2.0], [10.0, 5.0], 0, 0xFFFF_AA00, 2.0)));
    assert_eq!(e[2], Element::Text(plain("hi")));
    let Element::Text(t) = &e[3] else { panic!() };
    assert_eq!((t.at, t.color, t.shadow, t.align), ([3.0, 4.0], 0xFF00_FF00, false, Align::Center));
    assert_eq!((t.scale, t.wrap, t.text.as_str()), (2.0, Some(50), "red"));
    assert_eq!(t.text.style_at(0).color, Some(crate::text::RED));
    let sword = item(4);
    assert_eq!((sword.at, sword.scale, sword.decorations), ([0.0; 2], 1.0, true));
    assert!(sword.stack.wear().is_some_and(|w| w < 1.0));
    let Item { at, stack, scale, decorations } = item(5);
    assert_eq!((at, stack.count, scale, decorations), ([20.0, 0.0], 12, 0.5, false));
    let image =
        Image { at: [0.0; 2], size: [16.0; 2], texture: "minecraft:item/apple".into(), part: None, color: 0xFFFF_FFFF };
    assert_eq!(e[6], Element::Image(image));
    let logo = Image {
        at: [0.0; 2],
        size: [32.0, 8.0],
        texture: "my_mod:gui/logo".into(),
        part: Some([0.0, 8.0, 64.0, 16.0]),
        color: 0x80FF_FFFF,
    };
    assert_eq!(e[7], Element::Image(logo));
    let bar = Bar {
        back: frame([0.0; 2], [50.0, 5.0], 0xFF00_0000, 0, 1.0),
        color: 0xFFFF_FFFF,
        value: 0.25,
        toward: Toward::Right,
    };
    assert_eq!(e[8], Element::Bar(bar));
    let bar = Bar {
        back: frame([0.0; 2], [5.0, 50.0], 0x4000_0000, 0xFFFF_FFFF, 1.0),
        color: 0xFF55_FFFF,
        value: 1.0,
        toward: Toward::Up,
    };
    assert_eq!(e[9], Element::Bar(bar));
}

#[test]
fn a_wrong_request_says_what_is_wrong_and_changes_nothing() {
    let (_f, mods) = puppets("wrong", &["puppet"]);
    set(&mods, "a", json!([{"type": "text", "text": "stays"}])).unwrap();
    let before = lists(&mods, "puppet");
    let rect = json!({"type": "rect", "width": 1, "height": 1, "color": "red"});
    let with = |k: &str, v: Value| {
        let mut e = rect.clone();
        e[k] = v;
        e
    };
    let long = "x".repeat(limits::HUD_TEXT_CHARS + 1);
    let elements = [
        (json!(5), "elements[0]: must be an object"),
        (json!({}), "\"type\""),
        (json!({"type": "circle"}), "\"rect\", \"text\", \"item\", \"image\" or \"bar\""),
        (json!({"type": "rect", "width": 1, "height": 1}), "needs a \"color\" or a \"border\""),
        (json!({"type": "rect", "height": 1, "color": "red"}), "\"width\""),
        (with("color", json!("reddish")), "\"color\" must be a colour"),
        (with("color", json!("#12345")), "\"color\""),
        (with("color", json!("#+12345")), "\"color\""),
        (with("color", json!(16_711_680)), "\"color\""),
        (with("x", json!("left")), "\"x\""),
        (with("x", json!(1e9)), "\"x\" must be a number from -4096 to 4096"),
        (with("width", json!(-1)), "\"width\" must be a number from 0 to 8192"),
        (with("border_width", json!(1e300)), "\"border_width\""),
        (json!({"type": "text"}), "\"text\""),
        (json!({"type": "text", "text": 5}), "\"text\" must be text"),
        (json!({"type": "text", "text": {"text": 5, "bold": {}}, "scale": 17}), "\""),
        (json!({"type": "text", "text": long}), "longer than 1024 characters"),
        (json!({"type": "text", "text": "a", "align": "middle"}), "\"align\""),
        (json!({"type": "text", "text": "a", "scale": 0}), "\"scale\" must be a number from 0.25 to 16"),
        (json!({"type": "text", "text": "a", "wrap": 0}), "\"wrap\""),
        (json!({"type": "text", "text": "a", "shadow": "yes"}), "\"shadow\""),
        (json!({"type": "item"}), "\"item\""),
        (json!({"type": "item", "item": null}), "\"item\""),
        (json!({"type": "item", "item": "minecraft:no_such_thing"}), "there is no item"),
        (json!({"type": "item", "item": {"id": "stone", "count": 0}}), "isn't empty"),
        (json!({"type": "item", "item": {"id": "stone", "count": 65}}), "stacks to 64"),
        (json!({"type": "image"}), "\"texture\""),
        (json!({"type": "image", "texture": "../secret"}), "\"texture\""),
        (json!({"type": "image", "texture": "a:b/../../c"}), "\"texture\""),
        (json!({"type": "image", "texture": "UPPER"}), "\"texture\""),
        (json!({"type": "image", "texture": "a".repeat(300)}), "\"texture\""),
        (json!({"type": "image", "texture": "a", "part": [0, 0, 16]}), "\"part\""),
        (json!({"type": "image", "texture": "a", "part": [0, 0, 0, 16]}), "\"part\""),
        (json!({"type": "image", "texture": "a", "part": [0, 0, 16, 5000]}), "\"part\""),
        (json!({"type": "image", "texture": "a", "part": "all"}), "\"part\""),
        (json!({"type": "bar", "width": 5}), "\"value\""),
        (json!({"type": "bar", "width": 5, "value": 0.5, "toward": "north"}), "\"toward\""),
    ];
    for (element, wanted) in elements {
        let error = set(&mods, "b", json!([element])).unwrap_err();
        assert!(error.starts_with("elements[0]: ") && error.contains(wanted), "{element}: {error}");
        // It names the one that is wrong.
        let error = set(&mods, "b", json!([rect, element])).unwrap_err();
        assert!(error.starts_with("elements[1]: "), "{error}");
    }
    let requests = [
        (json!({"id": "b"}), "\"elements\""),
        (json!({"elements": []}), "\"id\""),
        (json!({"id": "", "elements": []}), "\"id\" must be 1 to 64 characters"),
        (json!({"id": "x".repeat(65), "elements": []}), "\"id\""),
        (json!({"id": "b", "elements": {}}), "\"elements\""),
        (json!({"id": "b", "elements": [], "anchor": "middle"}), "\"anchor\" must be top_left"),
        (json!({"id": "b", "elements": [], "width": -1}), "\"width\""),
        (json!({"id": "b", "elements": [], "seat": 2}), "there is no seat 2"),
        (json!({"id": "b", "elements": [], "seat": -1}), "\"seat\""),
        (json!({"id": "b", "elements": [], "seat": 0, "player": "x"}), "not both"),
        (json!({"id": "b", "elements": [], "player": player_uuid("Stranger")}), "isn't at this window"),
    ];
    for (mut request, wanted) in requests {
        request["op"] = "hud.set".into();
        let error = op(&mods, request.clone()).unwrap_err();
        assert!(error.contains(wanted), "{request}: {error}");
    }
    assert_eq!(lists(&mods, "puppet"), before);
    assert!(mods.is_running("puppet"));
}

#[test]
fn a_component_cannot_grow_without_end() {
    let (_f, mods) = puppets("grow", &["puppet"]);
    // Each step repeats the one inside it ten times, or not at all: finding
    // out how long they get must not take twice as long with each step.
    for template in ["%1$s%1$s%1$s%1$s%1$s%1$s%1$s%1$s%1$s%1$s", "none"] {
        let mut text = json!("0123456789");
        for _ in 0..55 {
            text = json!({"translate": template, "with": [text]});
        }
        let start = std::time::Instant::now();
        let reply = set(&mods, "a", json!([{"type": "text", "text": text}]));
        assert_eq!(reply.is_ok(), template == "none", "{reply:?}");
        assert!(reply.err().is_none_or(|e| e.contains("too long")));
        assert!(start.elapsed().as_secs() < 20);
    }
    // A modest one is fine.
    let text = json!({"translate": "%s and %s", "with": ["a", {"text": "b"}]});
    set(&mods, "a", json!([{"type": "text", "text": text}])).unwrap();
    let Element::Text(t) = &lists(&mods, "puppet")[0].elements[0] else { panic!() };
    assert_eq!(t.text.as_str(), "a and b");
}

#[test]
fn a_list_keeps_its_place_and_its_identity_until_it_changes() {
    let (_f, mods) = puppets("place", &["puppet"]);
    let text = |t: &str| json!([{"type": "text", "text": t}]);
    for id in ["a", "b", "c"] {
        set(&mods, id, text(id)).unwrap();
    }
    let ids = |mods: &Mods| lists(mods, "puppet").iter().map(|l| l.id.clone()).collect::<Vec<_>>();
    let revision = |mods: &Mods| mods.with_me("puppet", |me| me.ext.get::<Hud>().revision()).unwrap();
    let (first, at) = (lists(&mods, "puppet"), revision(&mods));
    // The same again changes nothing, so nothing is drawn anew.
    set(&mods, "a", text("a")).unwrap();
    assert!(Arc::ptr_eq(&first[0], &lists(&mods, "puppet")[0]) && revision(&mods) == at);
    set(&mods, "a", text("new")).unwrap();
    assert_eq!(ids(&mods), ["a", "b", "c"]);
    assert!(Arc::ptr_eq(&first[1], &lists(&mods, "puppet")[1]) && revision(&mods) != at);
    assert_eq!(op(&mods, json!({"op": "hud.remove", "id": "a"})), Ok(json!(true)));
    assert_eq!(op(&mods, json!({"op": "hud.remove", "id": "a"})), Ok(json!(false)));
    set(&mods, "a", text("a")).unwrap();
    assert_eq!(ids(&mods), ["b", "c", "a"]);
    assert_eq!(op(&mods, json!({"op": "hud.clear"})), Ok(json!(true)));
    assert_eq!(op(&mods, json!({"op": "hud.clear"})), Ok(json!(false)));
    assert_eq!(ids(&mods), [""; 0]);
}

#[test]
fn each_seat_shows_its_own_list_or_everyones() {
    let (_f, mods) = puppets("seats", &["puppet"]);
    let put = |id: &str, text: &str, more: Value| {
        let mut request = json!({"op": "hud.set", "id": id, "elements": [{"type": "text", "text": text}]});
        for (k, v) in more.as_object().unwrap() {
            request[k] = v.clone();
        }
        op(&mods, request).unwrap();
    };
    let shows = |name: &str| -> Vec<String> {
        let lists = lists(&mods, "puppet");
        let texts = shown_to(&lists, name).map(|l| match &l.elements[..] {
            [Element::Text(t)] => t.text.as_str().to_owned(),
            _ => "nothing".into(),
        });
        texts.collect()
    };
    put("a", "all", json!({}));
    put("b", "last", json!({}));
    put("a", "guest's", json!({"seat": 1}));
    assert_eq!(
        (shows("Host"), shows("Guest")),
        (vec!["all".into(), "last".into()], vec!["guest's".into(), "last".into()])
    );
    // Someone who joins later has everyone's.
    assert_eq!(shows("Later"), ["all", "last"]);
    // The same player by UUID, whatever its case.
    put("a", "again", json!({"player": player_uuid("Guest").to_uppercase()}));
    assert_eq!(shows("Guest"), ["again", "last"]);
    op(&mods, json!({"op": "hud.set", "id": "b", "elements": [], "seat": 0})).unwrap();
    assert_eq!(shows("Host"), ["all", "nothing"], "an empty list hides everyone's");
    assert_eq!(
        op(&mods, json!({"op": "hud.remove", "id": "a", "seat": 0})),
        Ok(json!(false)),
        "it has none of its own"
    );
    assert_eq!(op(&mods, json!({"op": "hud.clear", "seat": 0})), Ok(json!(true)));
    assert_eq!(shows("Host"), ["all", "last"]);
    // The guest leaves the window: only that list goes.
    mods.with_me("puppet", |me| me.ext.get::<Hud>().keep_seats(|name| name == "Host"));
    assert_eq!((shows("Guest"), lists(&mods, "puppet").len()), (vec!["all".into(), "last".into()], 2));
    // For everyone: in place of each seat's own.
    put("a", "guest's", json!({"seat": 1}));
    put("a", "new", json!({}));
    assert_eq!((shows("Host"), shows("Guest"), lists(&mods, "puppet").len()), (shows("Later"), shows("Later"), 2));
    assert_eq!(shows("Later"), ["new", "last"]);
}

/// What the HUDs of all mods hold, as the limits count it.
fn total(mods: &Mods) -> (usize, usize, usize) {
    mods.with_me("puppet", |_| ()).unwrap();
    let w = mods.0.as_ref().unwrap().local.hud.weight();
    (w.elements, w.items, w.chars)
}

#[test]
fn a_mods_hud_and_all_of_them_together_have_limits() {
    let ids = ["puppet", "bb", "cc", "dd", "ee"];
    let (_f, mods) = puppets("limits", &ids);
    let rects = |n: usize| json!(vec![json!({"type": "rect", "width": 1, "height": 1, "color": "red"}); n]);
    let set_of = |id: &str, list: &str, elements: Value| {
        ask(&mods, id, json!({"op": "hud.set", "id": list, "elements": elements}))
    };
    // Lists.
    for i in 0..limits::HUD_LISTS {
        set(&mods, &i.to_string(), json!([])).unwrap();
    }
    assert!(set(&mods, "more", json!([])).unwrap_err().contains("64 lists"));
    set(&mods, "5", rects(1)).unwrap();
    op(&mods, json!({"op": "hud.clear"})).unwrap();
    // Elements, over lists.
    set(&mods, "a", rects(1000)).unwrap();
    assert!(set(&mods, "b", rects(25)).unwrap_err().contains("1024 elements"));
    set(&mods, "b", rects(24)).unwrap();
    assert!(set(&mods, "a", rects(1025)).unwrap_err().contains("1024 elements"));
    // One in place of another counts once.
    set(&mods, "a", rects(1000)).unwrap();
    set(&mods, "a", rects(999)).unwrap();
    // Items and text.
    op(&mods, json!({"op": "hud.clear"})).unwrap();
    let items = |n: usize| json!(vec![json!({"type": "item", "item": "stone"}); n]);
    assert!(set(&mods, "a", items(129)).unwrap_err().contains("128 items"));
    set(&mods, "a", items(128)).unwrap();
    let texts = |n: usize| json!(vec![json!({"type": "text", "text": "é".repeat(1024)}); n]);
    set(&mods, "t", texts(4)).unwrap();
    assert!(set(&mods, "u", json!([{"type": "text", "text": "x"}])).unwrap_err().contains("4096 characters"));
    assert_eq!(total(&mods), (132, 128, 4096));
    op(&mods, json!({"op": "hud.clear"})).unwrap();
    assert_eq!(total(&mods), (0, 0, 0));
    // Together.
    for id in &ids[..4] {
        set_of(id, "a", rects(1024)).unwrap();
    }
    assert!(set_of("ee", "a", rects(1)).unwrap_err().contains("all mods together can hold 4096 elements"));
    // A mod at its own limit can still change what it has.
    set_of("bb", "a", rects(1024)).unwrap();
    set_of("bb", "a", rects(1000)).unwrap();
    set_of("ee", "a", rects(24)).unwrap();
    // A stopped mod gives its share back.
    mods.stop("cc", "test");
    assert_eq!(total(&mods).0, 4096 - 1024);
    set_of("ee", "a", rects(1024)).unwrap();
}

#[test]
fn different_components_are_limited_since_the_game_keeps_them() {
    let (_f, mods) = puppets("components", &["puppet"]);
    let stone = |data: Value| json!([{"type": "item", "item": {"id": "stone", "components": data}}]);
    let named = |i: usize| stone(json!({"minecraft:custom_data": {"n": i, "pad": "x".repeat(15_000)}}));
    let error = (0..200).find_map(|i| set(&mods, "a", named(i)).err().map(|e| (i, e))).unwrap();
    assert!((60..75).contains(&error.0) && error.1.contains("too many different items"), "{error:?}");
    // Those it showed before still do, and wear costs nothing.
    set(&mods, "a", named(3)).unwrap();
    for damage in 0..500 {
        let sword = json!({"id": "diamond_sword", "components": {"minecraft:damage": damage}});
        set(&mods, "a", json!([{"type": "item", "item": sword}])).unwrap();
    }
    let long = stone(json!({"minecraft:custom_data": {"pad": "x".repeat(17_000)}}));
    assert!(set(&mods, "a", long).unwrap_err().contains("longer than 16 KiB"));
    let mut deep = json!(1);
    for _ in 0..40 {
        deep = json!([deep]);
    }
    assert!(set(&mods, "a", stone(json!({"minecraft:custom_data": {"a": deep}}))).unwrap_err().contains("nested"));
}

#[test]
fn a_list_hangs_from_its_anchor() {
    let elements = vec![
        Element::Rect(Frame { at: [-2.0, 0.0], size: [12.0, 20.0], color: 1, border: 0, border_width: 0.0 }),
        Element::Text(TextBox { at: [8.0, 4.0], align: Align::Right, ..plain("hello") }),
    ];
    let mut list = List {
        id: "a".into(),
        seat: None,
        anchor: Anchor { across: 0, down: 0 },
        offset: [3.0, 5.0],
        size: [None; 2],
        elements,
    };
    let lines: Vec<Vec<Text>> =
        list.elements.iter().map(|e| if let Element::Text(t) = e { t.lines() } else { vec![] }).collect();
    let width = crate::text::width(&Text::from("hello")) as f32;
    // The text reaches further left than the rectangle does.
    let left = 8.0 - width;
    assert!(left < -2.0);
    let view = (320.0, 180.0);
    let wide = 10.0 - left;
    let across = [3.0 - left, ((320.0 - wide) / 2.0f32).floor() + 3.0 - left, 320.0 - 3.0 - 10.0];
    let down = [5.0, 80.0 + 5.0, 180.0 - 5.0 - 20.0];
    for name in Anchor::NAMES {
        list.anchor = Anchor::parse(name).unwrap();
        let (x, y) = (across[usize::from(list.anchor.across)], down[usize::from(list.anchor.down)]);
        assert_eq!(list.origin(view, &lines), [x, y], "{name}");
    }
    assert_eq!(Anchor::parse("top_right"), Some(Anchor { across: 2, down: 0 }));
    assert_eq!(Anchor::parse("left"), Some(Anchor { across: 0, down: 1 }));
    assert_eq!(Anchor::parse("Top"), None);
    // A given size is what is placed, whatever is in it.
    list.size = [Some(100.0), Some(50.0)];
    list.anchor = Anchor { across: 1, down: 2 };
    assert_eq!(list.origin(view, &lines), [110.0 + 3.0, 180.0 - 50.0 - 5.0]);
}

#[test]
fn a_player_is_told_what_their_own_screen_shows() {
    let (_f, mods) = puppets("player", &["puppet"]);
    let host = op(&mods, json!({"op": "client.player"})).unwrap();
    assert_eq!(
        host,
        json!({
            "seat": 0, "player": player_uuid("Host"), "name": "Host",
            "world": "My World", "guest": false, "fps": 120.0,
            "level": "minecraft:overworld", "game_mode": "survival",
            "health": 13.5, "max_health": 20.0, "absorption": 0.0, "food": 17, "armor": 0,
            "air": 300, "max_air": 300, "experience": {"level": 5, "progress": 0.25},
            "selected": 3, "held": null, "offhand": null, "reduced": false,
            "pos": [1.5, 64.0, -3.25], "rotation": [90.0, -12.5], "biome": "minecraft:plains",
            "light": {"block": 7, "sky": 15}, "time": {"day": 2, "time": 6000},
            "target_block": {"pos": [1, 63, -4], "block": {"id": "minecraft:stone", "properties": {}}},
            "target_entity": {"type": "minecraft:pig", "name": "Pig"},
        })
    );
    // reducedDebugInfo hides where the player is and what is around.
    let guest = op(&mods, json!({"op": "client.player", "player": player_uuid("Guest")})).unwrap();
    assert_eq!((&guest["seat"], &guest["name"], &guest["reduced"]), (&json!(1), &json!("Guest"), &json!(true)));
    for hidden in ["pos", "rotation", "biome", "light", "time", "target_block", "target_entity"] {
        assert_eq!(guest[hidden], Value::Null, "{hidden}");
        assert!(guest.as_object().unwrap().contains_key(hidden));
    }
    assert!(op(&mods, json!({"op": "client.player", "seat": 7})).is_err());

    let info = op(&mods, json!({"op": "screen.info", "seat": 1})).unwrap();
    assert_eq!(
        info,
        json!({
            "seat": 1, "width": 320.0, "height": 180.0, "scale": 2.0, "screen": "inventory", "hud": true,
            "debug": false, "language": "en_us",
            "seats": [
                {"seat": 0, "player": player_uuid("Host"), "name": "Host"},
                {"seat": 1, "player": player_uuid("Guest"), "name": "Guest"},
            ],
        })
    );
    assert_eq!(op(&mods, json!({"op": "screen.info"})).unwrap()["screen"], Value::Null);
}

#[test]
fn text_can_be_measured_before_it_is_shown() {
    let (_f, mods) = puppets("measure", &["puppet"]);
    let size = |request: Value| {
        let mut request = request;
        request["op"] = "screen.text_size".into();
        let v = op(&mods, request).unwrap();
        (v["width"].as_f64().unwrap(), v["height"].as_f64().unwrap(), v["lines"].as_u64().unwrap())
    };
    let one = f64::from(crate::text::width(&Text::from("hello")));
    let line = f64::from(crate::font::LINE_HEIGHT);
    assert_eq!(size(json!({"text": "hello"})), (one, line, 1));
    assert_eq!(size(json!({"text": "hello", "scale": 2})), (2.0 * one, 2.0 * line, 1));
    assert_eq!(size(json!({"text": "hello hello", "wrap": one})), (one, 2.0 * line, 2));
    assert_eq!(size(json!({"text": {"text": "hello", "bold": true}})), (one + 5.0, line, 1));
    assert!(op(&mods, json!({"op": "screen.text_size"})).is_err());
}

#[test]
fn there_is_no_player_in_vc_init_but_everyones_hud_can_be_set() {
    let text = json!([{"type": "text", "text": "hi"}]);
    let code = hud_echo(&[
        json!({"op": "hud.set", "id": "all", "elements": text}),
        json!({"op": "hud.set", "id": "one", "elements": text, "seat": 0}),
    ]);
    let f = Folder::new("init", &[("echo", code), ("puppet", puppet())]);
    let (_, mods) = f.start();
    assert_eq!(lists(&mods, "echo").iter().map(|l| l.id.clone()).collect::<Vec<_>>(), ["all"]);
    for request in [json!({"op": "client.player"}), json!({"op": "screen.info"})] {
        assert!(op(&mods, request).unwrap_err().contains("no player yet"));
    }
}

#[test]
fn keys_are_registered_at_the_start_only() {
    let key = |id: &str, more: Value| {
        let mut request = json!({"op": "key.register", "id": id, "name": "Open"});
        for (k, v) in more.as_object().unwrap() {
            request[k] = v.clone();
        }
        request
    };
    let code = hud_echo(&[
        key("open", json!({"name": "Open the map", "default": "key.keyboard.k", "pad": "up"})),
        key("open", json!({"name": "Twice"})),
        key("a.b-c_1", json!({"name": {"text": "Close", "color": "red"}})),
        key("Bad", json!({})),
        key("a=b", json!({})),
        key("a:b", json!({})),
        key("", json!({})),
        key("empty", json!({"name": " "})),
        key("long", json!({"name": "x".repeat(65)})),
        key("lines", json!({"name": "a\nb"})),
        key("default", json!({"default": "K"})),
        key("pad", json!({"pad": "south"})),
        key("unnamed", json!({"name": null})),
    ]);
    let many: Vec<Value> = (0..70).map(|i| key(&i.to_string(), json!({}))).collect();
    let f = Folder::new("keys", &[("map", code), ("many", hud_echo(&many)), ("puppet", puppet())]);

    // Without a world: the client code's start is run once to learn them.
    let installed = Installed::load(&f.0);
    let keys = installed.client_keys();
    assert_eq!(keys.iter().map(|m| (m.id.as_str(), m.keys.len())).collect::<Vec<_>>(), [("many", 64), ("map", 2)]);
    let [open, close] = &keys[1].keys[..] else { panic!() };
    assert_eq!((open.id.as_str(), open.name.as_str(), open.pad), ("open", "Open the map", Some(Pad::Up)));
    assert_eq!(open.default.as_deref(), Some("key.keyboard.k"));
    assert_eq!((close.id.as_str(), close.name.as_str(), &close.default), ("a.b-c_1", "Close", &None));
    assert_eq!(installed.client_keys(), keys);

    let (installed, mods) = f.start();
    assert_eq!(installed.client_keys(), keys);
    assert!(op(&mods, key("late", json!({}))).unwrap_err().contains("only be registered in vc_init"));
}

#[test]
fn what_client_code_shows_goes_with_it() {
    let (_f, mods) = puppets("stop", &["puppet", "bb"]);
    set(&mods, "a", json!([{"type": "text", "text": "hi"}])).unwrap();
    mods.stop("puppet", "test");
    assert_eq!(mods.with_me("puppet", |_| ()), None);
    let mut left = 0;
    mods.each_me(|me| left += me.ext.get::<Hud>().lists().len());
    assert_eq!((left, mods.0.as_ref().unwrap().local.hud.weight()), (0, Default::default()));
}

#[test]
fn server_code_has_none_of_it() {
    let f = Folder::new("server", &[]);
    std::fs::create_dir_all(f.0.join("puppet")).unwrap();
    std::fs::write(f.0.join("puppet/mod.json"), manifest("puppet", json!({"server": "m.wasm"}))).unwrap();
    std::fs::write(f.0.join("puppet/m.wasm"), puppet()).unwrap();
    let mods = Mods::start(&Installed::load(&f.0), Side::Server, WorldInfo::default());
    for name in
        ["hud.set", "hud.remove", "hud.clear", "key.register", "screen.info", "screen.text_size", "client.player"]
    {
        assert!(op(&mods, json!({"op": name})).unwrap_err().contains("client code"), "{name}");
    }
}

/// The largest HUD there is, set anew every tick: it must stay within the
/// fuel of a tick or the mod is stopped, and either way the tick ends soon.
#[test]
fn the_largest_hud_every_tick_is_paid_for() {
    let (_f, mods) = puppets("hostile", &["puppet"]);
    let sword = |i: usize| json!({"id": "diamond_sword", "components": {"minecraft:damage": i}});
    let largest = |tick: usize| {
        let mut all: Vec<Value> =
            (0..limits::HUD_ITEMS).map(|i| json!({"type": "item", "item": sword(i + tick)})).collect();
        all.extend((0..4).map(|i| json!({"type": "text", "text": format!("{tick}{i}").repeat(200), "wrap": 1})));
        let rect = json!({"type": "rect", "x": tick, "width": 8192, "height": 8192, "color": "#80FF0000"});
        all.resize(limits::HUD_ELEMENTS, rect);
        json!({"op": "hud.set", "id": "a", "elements": all})
    };
    let start = std::time::Instant::now();
    let mut set = 0;
    for tick in 0..60 {
        mods.begin_tick();
        match mods.call("puppet", Event::Message, largest(tick), None) {
            Ok(Some(reply)) => {
                assert_eq!(reply["error"], Value::Null);
                set += 1;
            }
            // Out of fuel.
            _ => break,
        }
    }
    let took = start.elapsed().as_secs_f64() / f64::from(set.max(1));
    assert!(set > 0);
    // Bounded, however slow the machine is: tests aren't built for speed.
    assert!(took < 0.5, "{took} s for each");
}

/// A small generator, so that a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }

    fn pick(&mut self, from: &[Value]) -> Value {
        from[self.roll(from.len())].clone()
    }

    fn value(&mut self, depth: usize) -> Value {
        let simple = json!([
            null,
            true,
            0,
            1,
            -1,
            0.5,
            16,
            1e308,
            -1e308,
            9_007_199_254_740_993_u64,
            "",
            "a",
            "stone",
            "white",
            "#FFFFFF",
            "#80FFFFFF",
            "key.keyboard.k",
            "item/apple",
            "a:b",
            "../x",
            "center",
            "up",
            "\u{202e}é漢😀\n\u{0}"
        ]);
        match self.roll(8) {
            0 if depth > 0 => (0..self.roll(5)).map(|_| self.value(depth - 1)).collect(),
            1 if depth > 0 => self.object(depth - 1),
            _ => self.pick(simple.as_array().unwrap()),
        }
    }

    fn object(&mut self, depth: usize) -> Value {
        let names = json!([
            "type",
            "x",
            "y",
            "width",
            "height",
            "color",
            "border",
            "border_width",
            "text",
            "align",
            "scale",
            "wrap",
            "shadow",
            "item",
            "decorations",
            "texture",
            "part",
            "value",
            "toward",
            "background",
            "id",
            "count",
            "components",
            "minecraft:damage",
            "minecraft:custom_name",
            "minecraft:lore",
            "translate",
            "with",
            "extra",
            "keybind",
            "bold",
            "obfuscated",
            "elements",
            "anchor",
            "seat",
            "player",
            "name",
            "default",
            "pad"
        ]);
        let mut o = serde_json::Map::new();
        for _ in 0..self.roll(9) {
            let name = self.pick(names.as_array().unwrap()).as_str().unwrap().to_owned();
            o.insert(name, self.value(depth));
        }
        Value::Object(o)
    }

    /// A request that is right in places.
    fn request(&mut self) -> Value {
        let ops = json!([
            "hud.set",
            "hud.set",
            "hud.set",
            "hud.set",
            "hud.remove",
            "hud.clear",
            "screen.info",
            "screen.text_size",
            "client.player",
            "key.register"
        ]);
        let mut request = self.object(3);
        request["op"] = self.pick(ops.as_array().unwrap());
        if self.roll(4) > 0 {
            request["id"] = self.pick(&[json!("a"), json!("b"), json!("c")]);
        }
        if self.roll(4) > 0 {
            for name in ["seat", "player", "anchor"] {
                request.as_object_mut().unwrap().remove(name);
            }
        }
        if self.roll(8) > 0 {
            let kinds = json!(["rect", "text", "item", "image", "bar"]);
            let count = self.roll(6);
            let elements = (0..count).map(|_| {
                let mut e = json!({"width": 5, "height": 9, "color": "red", "value": 0.4, "texture": "item/apple",
                    "text": "hello there", "item": "stone"});
                e["type"] = self.pick(kinds.as_array().unwrap());
                for (k, v) in self.object(3).as_object().unwrap() {
                    if self.roll(3) == 0 {
                        e[k] = v.clone();
                    }
                }
                e
            });
            request["elements"] = elements.collect();
        }
        request
    }
}

#[test]
fn random_requests_are_answered() {
    let (_f, mods) = puppets("random", &["puppet"]);
    let mut dice = Dice(2026);
    let (mut fine, mut wrong) = (0, 0);
    for i in 0..5_000 {
        let request = dice.request();
        match op(&mods, request.clone()) {
            Ok(_) => fine += 1,
            Err(_) => wrong += 1,
        }
        assert!(mods.is_running("puppet"), "{i}: {request}");
        // What was let in can be laid out.
        if i % 10 == 0 {
            for list in lists(&mods, "puppet") {
                let lines: Vec<Vec<Text>> =
                    list.elements.iter().map(|e| if let Element::Text(t) = e { t.lines() } else { vec![] }).collect();
                assert!(list.origin((320.0, 240.0), &lines).iter().all(|v| v.is_finite()));
            }
        }
    }
    assert!(fine > 500 && wrong > 500, "{fine} right, {wrong} wrong");
}

#[test]
fn a_held_item_can_be_shown_as_it_was_told() {
    let (_f, mods) = puppets("held", &["puppet"]);
    let mut shown = scene();
    shown.seats[0].player.held = values_item("minecraft:apple");
    mods.show(shown);
    let held = op(&mods, json!({"op": "client.player"})).unwrap()["held"].clone();
    assert_eq!(held["id"], "minecraft:apple");
    set(&mods, "a", json!([{"type": "item", "item": held}])).unwrap();
}

/// Whether the design shows a reply as the game gives it: the same fields,
/// with values of the same kind. A null says nothing about the kind.
fn same_form(path: &str, shown: &Value, given: &Value) {
    match (shown, given) {
        (Value::Null, _) | (_, Value::Null) => {}
        (Value::Object(a), Value::Object(b)) => {
            let names = |o: &serde_json::Map<String, Value>| o.keys().cloned().collect::<Vec<_>>();
            assert_eq!(names(a), names(b), "{path}");
            for (k, v) in a {
                same_form(&format!("{path}.{k}"), v, &b[k]);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for (a, b) in a.iter().zip(b) {
                same_form(&format!("{path}[]"), a, b);
            }
        }
        (Value::Number(a), Value::Number(b)) => assert_eq!(a.is_f64(), b.is_f64(), "{path}: {a} and {b}"),
        _ => assert_eq!(std::mem::discriminant(shown), std::mem::discriminant(given), "{path}"),
    }
}

#[test]
fn the_examples_of_the_design_are_right() {
    let text = include_str!("../../../docs/mods.md").replace("\r\n", "\n");
    let text = &text[text.find("\n## Client code\n").unwrap() + 1..];
    let text = &text[..text.find("\n## ").unwrap()];
    let blocks: Vec<Vec<Value>> = text
        .split("```json\n")
        .skip(1)
        .map(|b| {
            let json = &b[..b.find("```").unwrap()];
            serde_json::Deserializer::from_str(json).into_iter().collect::<Result<_, _>>().expect(json)
        })
        .collect();

    // The keys belong to the start, with the others in a message.
    let keys: Vec<Value> = blocks.iter().filter(|b| b[0]["op"] == "key.register").map(|b| b[0].clone()).collect();
    let f = Folder::new("examples", &[("magic", hud_echo(&keys)), ("puppet", puppet())]);
    let (installed, mods) = f.start();
    assert_eq!((keys.len(), installed.client_keys()[0].keys.len()), (1, 1));
    let mut shown = scene();
    shown.seats[0].player.held = values_item("minecraft:apple");
    mods.show(shown);

    let mut seen = std::collections::BTreeSet::new();
    for block in &blocks {
        let first = &block[0];
        let kind = ["op", "type", "event"].iter().find_map(|k| first[k].as_str()).unwrap();
        seen.insert(kind);
        if first.get("type").is_some() {
            set(&mods, "example", json!([first])).unwrap();
        } else if first.get("op").is_some() && kind != "key.register" {
            let given = op(&mods, first.clone()).unwrap_or_else(|e| panic!("{first}: {e}"));
            match block.get(1) {
                Some(reply) if kind == "screen.text_size" => assert_eq!(reply["ok"], given),
                Some(reply) => same_form(kind, &reply["ok"], &given),
                None => {}
            }
        }
    }
    let all = [
        "bar",
        "client.player",
        "hud.clear",
        "hud.remove",
        "hud.set",
        "image",
        "item",
        "key.pressed",
        "key.register",
        "rect",
        "screen.info",
        "screen.text_size",
        "text",
    ];
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), all);
}

fn values_item(id: &str) -> Option<Stack> {
    crate::mods::values::read_item(&json!(id)).unwrap()
}
