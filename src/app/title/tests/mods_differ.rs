//! v1.13 Track 11: the screen that says why mods don't match, and what the
//! server list says about a server's mods, asked of real servers.

use std::sync::atomic::{AtomicBool, Ordering};

use voxelcraft::lan::mods::{Entry, Mismatch, ModList};
use voxelcraft::lan::server_list::{ServerData, ServerList};

use super::*;
use crate::app::title::mods_differ::ModsDiffer;
use crate::app::title::multiplayer::Multiplayer;
use crate::render::ui::Ui;

pub(super) fn entry(name: &str, version: &str, content: Option<u128>) -> Entry {
    Entry { id: name.to_lowercase(), name: name.into(), version: version.into(), content, code: content.is_none() }
}

fn list(mods: Vec<Entry>) -> ModList {
    let numbering = mods.iter().filter_map(|m| m.content).fold(0, |a, b| a * 31 + b);
    ModList::new(mods, numbering)
}

/// Every kind of mismatch, and more lines than any window has.
pub(super) fn found() -> Box<Mismatch> {
    let mut host: Vec<Entry> = (0..45).map(|i| entry(&format!("Missing{i}"), "1.0.0", Some(i))).collect();
    host.extend([entry("Ores", "2.0.0", Some(50)), entry("Gems", "1.0.0", Some(51))]);
    let long = Entry { name: "W".repeat(64), ..entry("Mine", "0.1.0", Some(52)) };
    let guest = vec![entry("Ores", "1.9.0", Some(50)), entry("Gems", "1.0.0", Some(99)), long];
    Mismatch::between(&list(host), &list(guest)).unwrap()
}

#[test]
fn a_long_mismatch_scrolls_and_its_button_goes_back() {
    let mut host = Host::new("mods-differ");
    for size in SIZES {
        let mut stack = over_title(ModsDiffer::new(&found()));
        let (shape, _) = stack.peek(&host, size);
        assert!(shape.max_scroll > 0.0, "{size:?}");
        let last = shape.slots.iter().rposition(|s| s.scrolls).unwrap();
        assert!(shape.slots[0].shown && !shape.slots[last].shown, "{size:?}");
        let mut ui = Ui::with_scale(size.0 * 2.0, size.1 * 2.0, 2.0);
        stack.draw(&host, &mut ui);
        assert!(!ui.verts.is_empty());
        stack.wheel(&mut host, (0.0, -1_000.0), size);
        let (shape, _) = stack.peek(&host, size);
        assert!(!shape.slots[0].shown && shape.slots[last].shown, "{size:?}: the wheel reaches the end");
        stack.draw(&host, &mut ui);
        // The arrow keys and a controller go through it as well.
        stack.nav(&mut host, Nav::Up, size);
        assert!(stack.peek(&host, size).1.is_some_and(|i| i <= last), "{size:?}");
        for key in [KeyCode::Enter, KeyCode::Escape] {
            let mut stack = over_title(ModsDiffer::new(&found()));
            stack.key(&mut host, &Key::new(key), size);
            assert_eq!(stack.depth(), 1, "{key:?} goes back");
        }
    }
}

/// The saved servers' rows after their pings, as `ours` sees them: the
/// tooltips' lines after the first two, which are the latency and players.
fn tooltips(name: &str, servers: &[ModList], ours: ModList) -> Vec<String> {
    let mut host = Host::new(name);
    host.mod_list = ours;
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let mut saved = ServerList::default();
        for (i, mods) in servers.iter().enumerate() {
            let mut h = voxelcraft::lan::headless::generated_host("127.0.0.1:0".parse().unwrap(), 3).unwrap();
            h.status.mods = mods.clone();
            saved.add(ServerData::new(&format!("Server {i}"), &h.address().to_string()), false);
            let stop = &stop;
            scope.spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    h.step().unwrap();
                    std::thread::sleep(Duration::from_millis(2));
                }
            });
        }
        saved.save(&host.saves).unwrap();
        let mut screen = Multiplayer::new(&host);
        let shown = screen.saved();
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while shown.borrow().shown.iter().any(|s| !matches!(s.state, multiplayer::State::Successful)) {
                assert!(std::time::Instant::now() < until, "the pings");
                Screen::<Host>::tick(&mut screen, &mut host);
                std::thread::sleep(Duration::from_millis(5));
            }
        }));
        stop.store(true, Ordering::SeqCst);
        done.unwrap();
        let mut ui = Ui::with_scale(1280.0, 720.0, 2.0);
        let tips = Screen::<Host>::widgets(&screen, &host, SIZE);
        let mut stack = over_title(screen);
        stack.draw(&host, &mut ui);
        stack.nav(&mut host, Nav::Down, SIZE);
        stack.draw(&host, &mut ui);
        tips.into_iter().skip(1).take(servers.len()).map(|w| w.tooltip.unwrap_or_default()).collect()
    })
}

#[test]
fn a_servers_row_says_which_mods_it_has_and_whether_they_fit() {
    let gems = entry("Gems", "1.2.0", Some(1));
    let chat = entry("Chat", "1.0.0", None);
    let many = (0..64).map(|i| entry(&format!("Many{i:02}"), "1.0.0", None)).collect();
    let servers = [
        ModList::default(),
        list(vec![chat.clone()]),
        list(vec![gems.clone(), chat]),
        list(vec![entry("Gems", "2.0.0", Some(1))]),
        list(many),
    ];
    let plain = tooltips("mods-rows-plain", &servers, ModList::default());
    assert!(!plain[0].contains("mod"), "as before: {}", plain[0]);
    assert!(plain[1].ends_with("\n1 mod:\n  Chat 1.0.0"), "{}", plain[1]);
    assert!(plain[2].contains("\n2 mods:\n  Gems 1.2.0\n  Chat 1.0.0\nYou can't join: missing gems 1.2.0"));
    assert!(plain[3].contains("You can't join"));
    assert!(
        plain[4].contains("64 mods:") && plain[4].ends_with("  Many11 1.0.0\n  ... and 52 more ..."),
        "{}",
        plain[4]
    );

    let modded = tooltips("mods-rows-modded", &servers, list(vec![gems]));
    let flat = |tip: &str| tip.split_whitespace().collect::<Vec<_>>().join(" ");
    let why = |tip: &str| flat(tip).split_once("You can't join: ").map(|(_, w)| w.to_owned());
    assert_eq!(why(&modded[0]).as_deref(), Some("not on the server: gems 1.2.0"));
    assert_eq!(why(&modded[1]).as_deref(), Some("not on the server: gems 1.2.0"));
    assert_eq!(why(&modded[2]), None, "{}", modded[2]);
    assert_eq!(why(&modded[3]).as_deref(), Some("another version: gems 1.2.0 instead of 2.0.0"));
}
