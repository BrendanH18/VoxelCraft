//! What guests may have the mods do ([`crate::mods::guests`]): enough of it
//! never stops a mod, never goes through without the mod being asked, and
//! never holds up the host. Real guests are in `app::mods::tests::review`.

#[allow(clippy::duplicate_mod)]
#[path = "../../../tests/fixtures/mods/commander.rs"]
mod commander;

use super::*;
use commander::commander;

/// A mod that stores what it hears and then counts to 200,000, which takes
/// it about a million fuel.
fn busy(events: &[&str]) -> Vec<u8> {
    let count = "(local.set $len (i32.const 200000))
        (loop $l (br_if $l (local.tee $len (i32.sub (local.get $len) (i32.const 1)))))";
    commander(&[json!({"op": "events.subscribe", "events": events})], &[], "", count)
}

fn fuel(mods: &Mods, id: &str) -> u64 {
    let running = mods.0.as_ref().unwrap().running().unwrap();
    running.slots.iter().find(|s| s.me().id() == id).unwrap().fuel
}

/// Whether a chat line is refused, as the game asks for one of a guest, or
/// of nobody's guest.
fn refused(mods: &Mods, guest: Option<u32>, text: &str) -> bool {
    let _by = mods.acting(guest.map(PlayerId));
    mods.ask(Event::Chat, || json!({"text": text}))
}

fn texts(mods: &Mods, id: &str) -> Vec<String> {
    heard(mods, id).iter().map(|e| e["text"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn what_a_guest_does_too_much_of_is_refused_and_never_unasked() {
    let f = Folder::new("guests-ask");
    f.code("busy", &busy(&["before.chat"]));
    let mods = f.start();
    let mut asked = Vec::new();
    let mut say = |guest: Option<u32>, text: &str| {
        let no = refused(&mods, guest, text);
        if !no {
            asked.push(text.to_owned());
        }
        assert_eq!(texts(&mods, "busy"), asked, "it was asked about all that went through");
        assert_eq!(mods.was_too_much(), no, "this mod refuses nothing itself");
        assert!(!mods.was_too_much(), "told once");
        !no
    };
    let one = (0..100).take_while(|i| say(Some(1), &format!("one {i}"))).count();
    let used = limits::TICK_FUEL - fuel(&mods, "busy");
    assert!((10..40).contains(&one), "{one}");
    let each = used / one as u64;
    assert!((limits::GUEST_FUEL..limits::GUEST_FUEL + 2 * each).contains(&used), "{used} for {one}");
    // Another guest has a limit of their own.
    let two = (0..100).take_while(|i| say(Some(2), &format!("two {i}"))).count();
    assert!(two.abs_diff(one) <= 1, "{one} and {two}");
    // However many they are, the mod keeps what the game's own events need.
    for guest in 3..20 {
        for i in 0..3 {
            say(Some(guest), &format!("{guest} {i}"));
        }
    }
    let left = fuel(&mods, "busy");
    assert!((limits::GUEST_FUEL_LEFT - 2 * each..limits::GUEST_FUEL_LEFT).contains(&left), "{left}");
    assert!(!say(Some(20), "too late"));
    for i in 0..20 {
        assert!(say(None, &format!("host {i}")), "the host is always asked about");
    }
    assert!(mods.is_running("busy"));
}

#[test]
fn a_flood_goes_on_for_ever_and_the_mod_too() {
    let f = Folder::new("guests-flood");
    // Two million fuel a line.
    f.code("busy", &busy(&["before.chat", "chat"]));
    let mods = f.start();
    let mut through = [0; 6];
    for tick in 0..300 {
        mods.begin_tick();
        assert!(!refused(&mods, None, "host"), "tick {tick}");
        for i in 0..64 * 6 {
            let guest = i % 6;
            // The last one only says something now and then.
            if guest == 5 && (i > 6 || tick % 20 > 0) {
                continue;
            }
            if !refused(&mods, Some(guest as u32), "x") {
                through[guest] += 1;
            }
        }
        mods.deliver(None);
        assert!(mods.is_running("busy"), "tick {tick}");
        // Only so much of it is kept.
        mods.with_me("busy", |me| {
            let keys: Vec<String> = me.storage.keys("").map(str::to_owned).collect();
            keys.iter().for_each(|k| assert!(me.storage.delete(k)));
        });
    }
    // Half of what it gets back goes to them, or 1.5 billion fuel.
    let all: usize = through.iter().sum();
    assert!((800..2_400).contains(&all), "{through:?}");
    assert!(through[..5].iter().all(|n| *n > all / 20), "each of them gets some: {through:?}");
}

#[test]
fn what_a_guest_did_is_told_later_in_order_and_once() {
    let f = Folder::new("guests-tell");
    f.code("busy", &busy(&["chat"])).code("other", &recorder(json!({"events": ["chat"]}), ""));
    let mods = f.start();
    let mut all = Vec::new();
    for i in 0..60 {
        let guest = (i != 50).then_some(PlayerId(1 + i / 30));
        let text = guest.map_or("host".to_owned(), |g| format!("{} {i}", g.0));
        let _by = mods.acting(guest);
        mods.post(Event::Chat, || json!({"text": text}));
        all.push(text);
    }
    mods.deliver(None);
    let first = texts(&mods, "busy");
    assert_eq!(texts(&mods, "other"), all, "a mod with enough fuel hears all of it at once");
    assert!((20..50).contains(&first.len()), "{first:?}");
    assert!(first.contains(&"host".to_owned()), "what isn't a guest's doesn't wait");
    assert!(mods.pending());
    let mut ticks = 0;
    while mods.pending() {
        mods.begin_tick();
        if ticks == 0 {
            // It comes after what waited.
            let _by = mods.acting(Some(PlayerId(1)));
            mods.post(Event::Chat, || json!({"text": "1 last"}));
            all.push("1 last".into());
        }
        mods.deliver(None);
        ticks += 1;
        assert!(ticks < 100);
    }
    let end = texts(&mods, "busy");
    assert_eq!(end.len(), all.len());
    for guest in ["1 ", "2 ", "host"] {
        let of = |all: &[String]| all.iter().filter(|t| t.starts_with(guest)).cloned().collect::<Vec<_>>();
        assert_eq!(of(&end), of(&all));
    }
    assert_eq!(texts(&mods, "other"), all, "and nothing twice");
}

#[test]
fn messages_of_a_guest_over_the_limit_are_dropped() {
    let f = Folder::new("guests-message");
    f.code("busy", &busy(&["chat"]));
    let mods = f.start();
    let send = |guest: u32, n: usize| {
        let _by = mods.acting(Some(PlayerId(guest)));
        for i in 0..n {
            assert!(mods.post_message("busy", || json!({"text": format!("{guest} {i}")})));
        }
        mods.deliver(None);
        assert!(!mods.pending());
        texts(&mods, "busy").iter().filter(|t| t.starts_with(&format!("{guest} "))).count()
    };
    let one = send(1, 60);
    assert!((10..40).contains(&one), "{one}");
    assert_eq!(send(1, 1), one);
    assert_eq!(send(2, 3), 3);
}

/// What is only paid for afterwards takes at most half of what is left.
#[test]
fn paying_later_never_stops_a_mod() {
    let f = Folder::new("pay-later");
    f.code("puppet", &puppet());
    let mods = f.start();
    let had = fuel(&mods, "puppet");
    assert!(mods.pay("puppet", had / 2, "a test"));
    assert_eq!(fuel(&mods, "puppet"), had - had / 2);
    assert!(!mods.pay("puppet", had / 2, "a test"));
    assert_eq!(fuel(&mods, "puppet"), had - had / 2, "nothing is taken for what isn't done");
    assert!(!mods.pay("nobody", 1, "a test"));
    assert!(mods.is_running("puppet"));
}
