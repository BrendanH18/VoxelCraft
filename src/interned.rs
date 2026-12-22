//! v1.13 Track 6: how much the game keeps until it closes.
//!
//! Item names and components and entity tags are interned: each different
//! one stays for the session, so that a stack is a few numbers. Play makes
//! few. A mod or a guest could make them until the memory is full, so the
//! tables count what they keep. Mods can add no more once what they added
//! is `mods::limits::INTERNED_BYTES` (`mods::values::room`), and a guest who
//! adds much waits ([`Guest`]).

use std::cell::Cell;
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

/// What a guest has had the tables keep. Twenty full books are far less than
/// [`Guest::AT_ONCE`], and nobody writes as fast as it is forgiven.
pub struct Guest {
    used: usize,
    at: Instant,
}

impl Guest {
    pub const AT_ONCE: usize = 8 << 20;
    const A_SECOND: usize = 32 << 10;

    pub fn new(now: Instant) -> Self {
        Self { used: 0, at: now }
    }

    /// Whether they may add more now.
    pub fn may_add(&mut self, now: Instant) -> bool {
        let forgiven = (now.saturating_duration_since(self.at).as_secs_f64() * Self::A_SECOND as f64) as usize;
        self.used = self.used.saturating_sub(forgiven);
        // Only the time that whole bytes took: asking often loses nothing.
        self.at += Duration::from_secs_f64(forgiven as f64 / Self::A_SECOND as f64);
        self.used < Self::AT_ONCE
    }

    /// They added this many bytes. However many, they wait no longer than
    /// for twice what is allowed at once.
    pub fn added(&mut self, bytes: usize) {
        self.used = self.used.saturating_add(bytes).min(2 * Self::AT_ONCE);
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
        let mut guest = Guest::new(start);
        // A book with 100 full pages, 20 times.
        for _ in 0..20 {
            assert!(guest.may_add(start));
            guest.added(400_000);
        }
        guest.added(1 << 40);
        assert!(!guest.may_add(start));
        let wait = Duration::from_secs((Guest::AT_ONCE / Guest::A_SECOND) as u64);
        assert!(!guest.may_add(start + wait - Duration::from_secs(1)));
        assert!(guest.may_add(start + wait + Duration::from_secs(1)));
        // Asking often doesn't lose the time in between.
        let mut guest = Guest::new(start);
        guest.added(Guest::AT_ONCE + 1000);
        assert!((0..100_000).any(|us| guest.may_add(start + Duration::from_micros(us))));
    }
}
