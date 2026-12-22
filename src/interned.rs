//! v1.13 Track 6: how much the game keeps until it closes.
//!
//! Item names and components and entity tags are interned: each different
//! one stays for the session, so that a stack is a few numbers. Play makes
//! few. A mod could make them until the memory is full, so the tables count
//! what they keep, and a mod can add no more once that is
//! `mods::limits::INTERNED_BYTES` (`mods::values::room`).

use std::sync::atomic::{AtomicUsize, Ordering};

static KEPT: AtomicUsize = AtomicUsize::new(0);

/// A table keeps another entry of about this many bytes.
pub(crate) fn keep(bytes: usize) {
    KEPT.fetch_add(bytes + ENTRY, Ordering::Relaxed);
}

/// The table's own part of an entry.
const ENTRY: usize = 128;

/// The bytes kept so far.
pub fn kept() -> usize {
    KEPT.load(Ordering::Relaxed)
}
