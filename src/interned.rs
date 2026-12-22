//! v1.13 Track 6: how much the game keeps until it closes.
//!
//! Item names and components and entity tags are interned: each different
//! one stays for the session, so that a stack is a few numbers. Play makes
//! few. A mod or a guest could make them until the memory is full, so the
//! tables count what they keep. Mods can add no more once what they added
//! is `mods::limits::INTERNED_BYTES` (`mods::values::room`), and a guest who
//! adds much waits ([`Guests`]).

use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static BY_MODS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// What this thread added, and whether it is doing a mod's work.
    static HERE: Cell<usize> = const { Cell::new(0) };
    static FOR_A_MOD: Cell<bool> = const { Cell::new(false) };
}

/// A table keeps another entry of about this many bytes.
pub(crate) fn keep(bytes: usize) {
    let bytes = bytes + ENTRY;
    HERE.set(HERE.get() + bytes);
    if FOR_A_MOD.get() {
        BY_MODS.fetch_add(bytes, Ordering::Relaxed);
    }
}

/// The table's own part of an entry.
const ENTRY: usize = 128;

/// The bytes this thread had the tables keep so far. The game runs on one
/// thread, so it can tell what one piece of its work added.
pub fn kept_here() -> usize {
    HERE.get()
}

/// The bytes that mods' operations had the tables keep so far.
pub fn kept_by_mods() -> usize {
    BY_MODS.load(Ordering::Relaxed)
}

/// Does a mod's `work`, and counts what it keeps as the mods'.
pub(crate) fn for_a_mod<T>(work: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            FOR_A_MOD.set(self.0);
        }
    }
    let _back = Back(FOR_A_MOD.replace(true));
    work()
}

/// So much at once, and so much more each second.
struct Limit {
    at_once: usize,
    a_second: usize,
}

/// What somebody had the tables keep, less what was forgiven since.
#[derive(Default)]
struct Used {
    bytes: usize,
    since: Option<Instant>,
}

impl Used {
    /// Whether there may be more now.
    fn may_add(&mut self, now: Instant, limit: &Limit) -> bool {
        let since = self.since.get_or_insert(now);
        let forgiven = (now.saturating_duration_since(*since).as_secs_f64() * limit.a_second as f64) as usize;
        self.bytes = self.bytes.saturating_sub(forgiven);
        // Only the time that whole bytes took: asking often loses nothing.
        *since += Duration::from_secs_f64(forgiven as f64 / limit.a_second as f64);
        self.bytes < limit.at_once
    }

    /// However much it was, the wait is no longer than for twice what is
    /// allowed at once.
    fn add(&mut self, bytes: usize, limit: &Limit) {
        self.bytes = self.bytes.saturating_add(bytes).min(2 * limit.at_once);
    }
}

/// What guests have had the tables keep: each, by name, and all together,
/// since a guest can come back under another name.
#[derive(Default)]
pub struct Guests {
    each: BTreeMap<String, Used>,
    all: Used,
}

impl Guests {
    /// Twenty full books are less than this, and nobody writes as fast as it
    /// is forgiven.
    pub const EACH_AT_ONCE: usize = 8 << 20;
    pub const ALL_AT_ONCE: usize = 64 << 20;
    /// What each is forgiven in a second.
    pub const EACH_A_SECOND: usize = 32 << 10;
    const EACH: Limit = Limit { at_once: Self::EACH_AT_ONCE, a_second: Self::EACH_A_SECOND };
    const ALL: Limit = Limit { at_once: Self::ALL_AT_ONCE, a_second: 64 << 10 };

    /// Whether this guest may add more now.
    pub fn may_add(&mut self, name: &str, now: Instant) -> bool {
        let each = self.each.get_mut(name).is_none_or(|used| used.may_add(now, &Self::EACH));
        self.all.may_add(now, &Self::ALL) && each
    }

    /// This guest added so many bytes.
    pub fn added(&mut self, name: &str, bytes: usize, now: Instant) {
        if bytes == 0 {
            return;
        }
        if !self.each.contains_key(name) {
            // Those who owe nothing any more needn't be known.
            self.each.retain(|_, used| {
                used.may_add(now, &Self::EACH);
                used.bytes > 0
            });
            self.each.insert(name.to_owned(), Used { bytes: 0, since: Some(now) });
        }
        if let Some(used) = self.each.get_mut(name) {
            used.add(bytes, &Self::EACH);
        }
        self.all.add(bytes, &Self::ALL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_mods_own_work_counts_as_the_mods() {
        // Other tests' mods keep things at the same time, so what this test
        // adds is large.
        const MUCH: usize = 1 << 40;
        let (here, mods) = (kept_here(), kept_by_mods());
        keep(MUCH);
        assert_eq!(kept_here() - here, MUCH + ENTRY);
        assert!(kept_by_mods() - mods < MUCH);
        for_a_mod(|| {
            for_a_mod(|| ());
            keep(10);
        });
        assert!(kept_by_mods() - mods >= 10 + ENTRY);
        let after = kept_by_mods();
        assert!(std::panic::catch_unwind(|| for_a_mod(|| panic!("a mod's"))).is_err());
        keep(MUCH);
        assert!(kept_by_mods() - after < MUCH, "a panic ends the mod's work too");
    }

    #[test]
    fn a_guest_who_adds_much_waits() {
        let start = Instant::now();
        let mut guests = Guests::default();
        // A book with 100 full pages, 20 times.
        for _ in 0..20 {
            assert!(guests.may_add("Alex", start));
            guests.added("Alex", 400_000, start);
        }
        guests.added("Alex", Guests::EACH_AT_ONCE, start);
        assert!(!guests.may_add("Alex", start) && guests.may_add("Bo", start));
        let owed = 20 * 400_000;
        let wait = Duration::from_secs_f64(owed as f64 / Guests::EACH.a_second as f64);
        assert!(!guests.may_add("Alex", start + wait - Duration::from_secs(1)));
        assert!(guests.may_add("Alex", start + wait + Duration::from_secs(1)));
        // Asking often doesn't lose the time in between.
        let mut guests = Guests::default();
        guests.added("Alex", Guests::EACH_AT_ONCE + 1000, start);
        assert!((0..100_000).any(|us| guests.may_add("Alex", start + Duration::from_micros(us))));
    }

    #[test]
    fn another_name_doesnt_give_a_guest_more_for_ever() {
        let start = Instant::now();
        let mut guests = Guests::default();
        let mut kept = 0;
        for i in 0..1_000 {
            let name = format!("Alex{i}");
            while guests.may_add(&name, start) {
                guests.added(&name, 1 << 20, start);
                kept += 1 << 20;
            }
        }
        assert_eq!(kept, Guests::ALL_AT_ONCE);
        assert_eq!(guests.each.len(), 8, "a name that added nothing isn't kept");
        // An hour later it is all forgiven, and the names are forgotten.
        let later = start + Duration::from_secs(3_600);
        assert!(guests.may_add("Bo", later));
        guests.added("Bo", 1, later);
        assert_eq!(guests.each.keys().collect::<Vec<_>>(), ["Bo"]);
    }
}
