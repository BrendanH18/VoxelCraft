//! The Mods screen driven by keyboard, mouse and the controller adapter,
//! over real mods folders with well-behaved and hostile mods.

use std::fs;
use std::sync::Arc;

use serde_json::{Value, json};
use voxelcraft::mods::Installed;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::*;
use crate::app::gui::{Dyn, Nav, Stack};
use crate::app::title::tests::{Host, SIZE, buttons, click, fits, key, over_title, rows};

impl Host {
    /// Puts a mod in the folder: `mod.json` with `more` over the basics.
    pub(in crate::app) fn put_mod(&self, id: &str, more: Value) -> PathBuf {
        let mut manifest = json!({"id": id, "version": "1.0.0", "api": 1});
        for (k, v) in more.as_object().unwrap() {
            manifest[k] = v.clone();
        }
        let dir = self.root.join("mods").join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("mod.json"), manifest.to_string()).unwrap();
        dir
    }

    /// Reads the folder, as a launch does.
    pub(in crate::app) fn launch_mods(&mut self) {
        self.mods = Arc::new(Installed::load(&self.root.join("mods")));
    }

    fn off(&self) -> Value {
        let text = fs::read_to_string(self.root.join("mods.json")).unwrap_or("{}".into());
        serde_json::from_str::<Value>(&text).unwrap()["off"].take()
    }
}

/// The page of the mod called `name`.
fn page(host: &Host, name: &str) -> ModDetails {
    let shared = Shared::new(host);
    let at = shared.all.iter().position(|m| m.name == name).unwrap_or_else(|| panic!("no {name}"));
    ModDetails { shared: OnceCell::from(shared), at }
}

/// Everything a page says, a line each, headings with a colon.
fn text(host: &Host, page: &ModDetails) -> Vec<String> {
    let line = |part: Part| match part {
        Part::Head => vec![],
        Part::Heading(h) => vec![format!("{h}:")],
        Part::Lines(lines, ..) => lines,
    };
    page.parts(host).into_iter().flat_map(line).collect()
}

fn state(host: &Host, at: usize) -> String {
    let shared = Shared::new(host);
    state_text(&shared.all[at], &shared.switches.borrow(), &host.mods.stopped()).0
}

#[test]
fn every_input_opens_a_mods_page_and_goes_back() {
    let mut host = Host::new("mods-inputs");
    for id in ["alpha", "beta", "gamma"] {
        host.put_mod(id, json!({}));
    }
    host.launch_mods();
    let mut stack = over_title(ModList::default());
    assert_eq!(rows(&stack, &host), 3);
    // Keyboard.
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!(stack.depth(), 3);
    key(&mut stack, &mut host, KeyCode::Escape);
    assert_eq!(stack.depth(), 2);
    // Mouse.
    click(&mut stack, &mut host, 1);
    assert_eq!(stack.depth(), 3);
    // Controller: Done has the focus, so A goes back.
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.depth(), 2);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.depth(), 3);
    stack.nav(&mut host, Nav::Back, SIZE);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(stack.depth(), 1);
    assert_eq!(host.off(), Value::Null, "looking changes nothing");
}

#[test]
fn a_switch_is_written_for_the_next_launch() {
    let mut host = Host::new("mods-switch");
    host.put_mod("alone", json!({"name": "Alone"}));
    host.put_mod("library", json!({"name": "Library"}));
    host.put_mod("user", json!({"name": "User", "requires": {"library": "1.0.0"}}));
    host.launch_mods();
    let mut stack = over_title(ModList::default());
    let switch = |stack: &mut Stack<Host>, host: &mut Host, row: usize| {
        click(stack, host, row);
        let button = buttons(stack, host)[0].0;
        click(stack, host, button);
    };
    assert_eq!(state(&host, 0), "On");
    switch(&mut stack, &mut host, 0);
    assert_eq!(host.off(), json!(["alone"]));
    assert_eq!(state(&host, 0), "Off after a restart");
    // And back on, as if nothing had happened.
    let button = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, button);
    assert_eq!((host.off(), state(&host, 0)), (json!([]), "On".into()));
    key(&mut stack, &mut host, KeyCode::Escape);

    // Another mod needs this one: asked first, and Cancel changes nothing.
    switch(&mut stack, &mut host, 1);
    assert_eq!((stack.depth(), host.off()), (4, json!([])));
    key(&mut stack, &mut host, KeyCode::Escape);
    assert_eq!((stack.depth(), host.off()), (3, json!([])));
    let button = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, button);
    let yes = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, yes);
    assert_eq!((stack.depth(), host.off()), (3, json!(["library"])));
    key(&mut stack, &mut host, KeyCode::Escape);

    // At the next launch it is off, and the one that needs it is refused.
    host.launch_mods();
    let shared = Shared::new(&host);
    let states: Vec<_> = (0..3).map(|i| (shared.all[i].name.clone(), state(&host, i))).collect();
    let wanted = [("User", "Not loaded"), ("Alone", "On"), ("Library", "Off")];
    assert_eq!(states, wanted.map(|(n, s)| (n.to_owned(), s.to_owned())));
    assert!(text(&host, &page(&host, "User")).join(" ").contains("It wasn't loaded: "));
}

#[test]
fn a_file_that_cant_be_written_changes_nothing() {
    let mut host = Host::new("mods-unwritable");
    host.put_mod("alone", json!({}));
    fs::write(host.root.join("mods.json"), b"{\"off\": [").unwrap();
    host.launch_mods();
    let mut stack = over_title(page(&host, "alone"));
    let button = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, button);
    assert_eq!(stack.depth(), 3, "a notice says why");
    assert_eq!(fs::read(host.root.join("mods.json")).unwrap(), b"{\"off\": [");
    assert_eq!(state(&host, 0), "On");
    // The list says what is wrong with the file from the start.
    let notes = ModList::notes(&Shared::new(&host), SIZE.0);
    assert!(notes.iter().any(|(l, _)| l.contains("mods.json")), "{notes:?}");
    fs::remove_file(host.root.join("mods.json")).unwrap();
    fs::create_dir(host.root.join("mods.json")).unwrap();
    key(&mut stack, &mut host, KeyCode::Escape);
    click(&mut stack, &mut host, button);
    assert_eq!((stack.depth(), state(&host, 0)), (3, "On".into()));
}

#[test]
fn a_page_says_what_the_mod_is_in_plain_text() {
    let mut host = Host::new("mods-page");
    let name = format!("§kEvil\u{202e}\n{}", "W".repeat(50));
    let dir = host.put_mod(
        "evil",
        json!({
            "name": name,
            "description": format!("{{\"text\":\"x\"}}§cRed\u{200b} {}", "long ".repeat(200)),
            "authors": vec!["§lSomeone"; limits::MANIFEST_LIST],
            "license": "MIT\nor not",
            "homepage": "javascript:alert(1)",
        }),
    );
    fs::create_dir_all(dir.join("content/blocks")).unwrap();
    fs::write(dir.join("content/blocks/ruby.json"), "{}").unwrap();
    host.put_mod("needs", json!({"name": "Needs", "requires": {"evil": "1.0.0"}}));
    host.launch_mods();
    assert_eq!(host.mods.mods().len(), 2, "within the limits, so both load");
    let shared = Shared::new(&host);
    let evil = shared.all.iter().find(|m| m.id.as_deref() == Some("evil")).unwrap();
    let said = text(&host, &page(&host, &evil.name));
    for line in said.iter().chain([&evil.name, &evil.authors()]) {
        assert!(!line.contains('§') && !line.chars().any(char::is_control), "{line:?}");
        assert!(!line.contains('\u{202e}'), "{line:?}");
    }
    for part in page(&host, &evil.name).parts(&host) {
        if let Part::Lines(lines, ..) = part {
            assert!(lines.len() <= STEP_LINES);
            assert!(lines.iter().all(|l| Ui::text_width(l) <= ROW_W - 8.0), "{lines:?}");
        }
    }
    let at = |heading: &str| said.iter().position(|l| l == heading).unwrap_or_else(|| panic!("no {heading} {said:?}"));
    assert_eq!(said[at("Adds:") + 1], "1 block");
    assert_eq!(said[at("Needed by:") + 1], "Needs");
    assert!(said.contains(&"License: MIT or not".to_owned()) && said.contains(&"File: evil".to_owned()));
    // It isn't a web address, so there is no button for it.
    assert_eq!(buttons(&over_title(page(&host, &evil.name)), &host).len(), 2);
}

#[test]
fn a_homepage_opens_only_through_the_link_question() {
    let mut host = Host::new("mods-homepage");
    host.put_mod("site", json!({"homepage": "https://example.com/mod"}));
    host.launch_mods();
    let mut stack = over_title(page(&host, "site"));
    let homepage = buttons(&stack, &host)[1].0;
    click(&mut stack, &mut host, homepage);
    assert_eq!(stack.depth(), 3);
    assert!(host.links.is_empty(), "asked first");
    key(&mut stack, &mut host, KeyCode::Escape);
    click(&mut stack, &mut host, homepage);
    let open = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, open);
    assert_eq!(host.links, ["https://example.com/mod"]);
    // With Web Links off nothing opens.
    host.settings.chat_links = false;
    let stack = over_title(page(&host, "site"));
    assert!(!buttons(&stack, &host)[1].1);
}

#[test]
fn a_stopped_mod_says_why_until_another_world_opens() {
    let mut host = Host::new("mods-stopped");
    host.put_mod("loop", json!({"name": "Loop"}));
    host.launch_mods();
    let stop = Stopped { id: "loop".into(), name: "Loop".into(), reason: "it ran out of §cfuel".into() };
    assert!(host.mods.note_stopped(&stop) && !host.mods.note_stopped(&stop));
    assert_eq!(state(&host, 0), "Stopped");
    let said = text(&host, &page(&host, "Loop")).join(" ");
    assert!(said.contains("It was stopped: it ran out of fuel. It runs again when a world opens."), "{said}");
    host.mods.forget_stopped();
    assert_eq!(state(&host, 0), "On");
}

#[test]
fn an_empty_list_says_where_mods_go() {
    let mut host = Host::new("mods-empty");
    host.launch_mods();
    let shared = Shared::new(&host);
    let said: Vec<String> = ModList::empty(&shared, 320.0).into_iter().map(|(l, _)| l).collect();
    assert_eq!(said[0], "No mods yet");
    let folder = host.root.join("mods");
    assert_eq!(said[2..].concat().replace(' ', ""), folder.to_string_lossy().replace(' ', ""));
    // The button makes the folder, then shows it.
    let mut stack = over_title(ModList::default());
    let open = buttons(&stack, &host)[0].0;
    click(&mut stack, &mut host, open);
    assert!(folder.is_dir());
    assert_eq!(host.opened, std::slice::from_ref(&folder));
    fs::remove_dir(&folder).unwrap();
    fs::write(&folder, "in the way").unwrap();
    click(&mut stack, &mut host, open);
    assert_eq!((stack.depth(), host.opened.len()), (3, 1), "a notice says why");
    // `--no-mods`.
    host.mods = Default::default();
    assert_eq!(ModList::empty(&Shared::new(&host), 320.0)[0].0, "Mods are off");
    assert!(!buttons(&over_title(ModList::default()), &host)[0].1);
}

fn png(path: &Path, w: u32, h: u32, pixels: &[u8]) {
    let mut enc = png::Encoder::new(fs::File::create(path).unwrap(), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(pixels).unwrap();
}

#[test]
fn icons_are_checked_and_drawn_square() {
    let mut host = Host::new("mods-icons");
    let icon = |id: &str| host.put_mod(id, json!({})).join("icon.png");
    png(&icon("wide"), 128, 32, &[9; 128 * 32 * 4]);
    png(&icon("large"), 129, 1, &[9; 129 * 4]);
    let good = icon("cut");
    png(&good, 64, 64, &[9; 64 * 64 * 4]);
    let whole = fs::read(&good).unwrap();
    fs::write(&good, &whole[..40]).unwrap();
    fs::write(icon("text"), "not a picture").unwrap();
    icon("without");
    host.launch_mods();
    let find = |id: &str| host.mods.mods().iter().find(|m| m.id() == id).unwrap().clone();
    let wide = picture(&find("wide")).unwrap().unwrap();
    assert_eq!(wide.len(), 64 * 64 * 4);
    assert_eq!((&wide[..4], &wide[(32 * 64 + 5) * 4..][..4]), (&[0; 4][..], &[9; 4][..]), "clear above, whole across");
    assert_eq!(picture(&find("without")), Ok(None));
    for id in ["large", "cut", "text"] {
        assert!(picture(&find(id)).is_err(), "{id}");
    }
    // A few each tick, then all are settled.
    let shared = Shared::new(&host);
    shared.load_icons(&mut host);
    assert!(shared.icons.borrow().contains(&Icon::Waiting));
    shared.load_icons(&mut host);
    let icons = shared.icons.borrow();
    assert!(!icons.contains(&Icon::Waiting));
    assert_eq!(icons.iter().filter(|i| matches!(i, Icon::At(_))).count(), 1);
}

#[test]
fn a_full_folder_of_long_texts_fits_and_scrolls() {
    let mut host = Host::new("mods-full");
    for i in 0..limits::MODS {
        let long = |n: usize| "An extraordinarily long text ".repeat(n);
        let more = json!({
            "name": format!("{i} {}", long(2)),
            "authors": vec![long(2); limits::MANIFEST_LIST],
            "description": long(35),
            "homepage": "https://e.com",
        });
        host.put_mod(&format!("mod_{i}"), more);
    }
    host.put_mod("mod_0", json!({"requires": {"not_there": "1.0.0", "mod_1": "2.0.0"}}));
    fs::write(host.root.join("mods.json"), r#"{"off": ["mod_2"]}"#).unwrap();
    host.launch_mods();
    assert_eq!((host.mods.mods().len(), host.mods.refused().len()), (limits::MODS - 2, 1));
    fits(&mut host, "mods", &|_| Box::new(ModList::default()) as Box<dyn Dyn<Host>>);
    for at in [0, 1, 40] {
        fits(&mut host, "mod", &|h| Box::new(ModDetails { shared: OnceCell::from(Shared::new(h)), at }));
    }
    // The wheel and the keys both reach the last row.
    let mut stack = over_title(ModList::default());
    let last =
        |stack: &Stack<Host>, host: &Host| stack.peek(host, SIZE).0.slots.iter().rfind(|s| s.scrolls).unwrap().shown;
    assert!(!last(&stack, &host));
    stack.mouse_moved(&mut host, (SIZE.0 / 2.0, SIZE.1 / 2.0), SIZE);
    for _ in 0..400 {
        stack.wheel(&mut host, (0.0, -1.0), SIZE);
    }
    assert!(last(&stack, &host));
    stack.mouse_button(&mut host, MouseButton::Left, true, SIZE);
    assert_eq!(stack.depth(), 3, "the row under the mouse opened");
}

#[test]
fn a_changed_switch_moves_the_list_down_for_its_note() {
    let mut host = Host::new("mods-note");
    host.put_mod("alone", json!({}));
    host.launch_mods();
    let shared = Shared::new(&host);
    assert!(ModList::notes(&shared, SIZE.0).is_empty());
    let before = ModList::list_rect(&shared, SIZE);
    shared.switches.borrow_mut().set("alone", false).unwrap();
    assert_eq!(ModList::notes(&shared, SIZE.0)[0].0, "Restart the game to apply your changes.");
    assert!(ModList::list_rect(&shared, SIZE)[1] > before[1]);
    fits(&mut host, "mods with a note", &|_| Box::new(ModList { shared: OnceCell::from(shared.clone()) }));
}
