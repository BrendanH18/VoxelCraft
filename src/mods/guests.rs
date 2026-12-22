//! What guests may have the mods do. A guest's game can send thousands of
//! chat lines, clicks or hits a second, and each runs mod code: enough of
//! them would use up a mod's fuel and have it stopped, and with it whatever
//! it protects. So what a mod uses for a guest is counted for that guest
//! ([`Debts`]), and past a limit
//!
//! - what a mod would have been asked about is refused, never let through,
//! - what has happened already is told later, in the same order,
//! - a mod's own messages from the guest's game are dropped.
//!
//! The game says for whom it works with [`Mods::acting`]. The host, split
//! screen players and agents are nobody's guests, and what they do is never
//! held up.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{Mods, Shared, limits};
use crate::entity::PlayerId;
use crate::entity::trident::Owner;

/// The fuel a mod used for each guest and hasn't got back yet.
#[derive(Debug, Default)]
pub(super) struct Debts(BTreeMap<PlayerId, u64>);

impl Debts {
    /// Whether the mod still does something for this guest.
    pub fn allow(&self, guest: PlayerId) -> bool {
        self.0.get(&guest).is_none_or(|owed| *owed < limits::GUEST_FUEL)
    }

    pub fn add(&mut self, guest: PlayerId, fuel: u64) {
        if fuel > 0 {
            *self.0.entry(guest).or_default() += fuel;
        }
    }

    /// A tick's worth back, shared by those who owe any.
    pub fn repay(&mut self) {
        let Some(each) = limits::GUESTS_REFILL.checked_div(self.0.len() as u64) else { return };
        self.0.retain(|_, owed| {
            *owed = owed.saturating_sub(each);
            *owed > 0
        });
    }
}

/// While this lives, what is posted and asked is a guest's doing.
#[must_use = "it ends when this is dropped"]
pub struct Acting(Option<(Arc<Shared>, u64)>);

impl Drop for Acting {
    fn drop(&mut self) {
        if let Some((shared, before)) = self.0.take() {
            shared.acting.store(before, Ordering::Relaxed);
        }
    }
}

impl Shared {
    /// The guest whose doing this is.
    pub(super) fn guest(&self) -> Option<PlayerId> {
        self.acting.load(Ordering::Relaxed).checked_sub(1).map(|id| PlayerId(id as u32))
    }
}

impl Mods {
    /// Until the answer is dropped, what happens is `guest`'s doing, or no
    /// guest's.
    pub fn acting(&self, guest: Option<PlayerId>) -> Acting {
        Acting(self.0.as_ref().map(|s| {
            let id = guest.map_or(0, |g| u64::from(g.0) + 1);
            (s.clone(), s.acting.swap(id, Ordering::Relaxed))
        }))
    }

    /// [`Mods::acting`] for a player who may be a guest.
    pub fn acting_player(&self, id: PlayerId) -> Acting {
        self.acting(self.names().is_some_and(|n| n.is_guest(id)).then_some(id))
    }

    /// [`Mods::acting`] for who is behind a hit or a blast.
    pub fn acting_owner(&self, owner: Option<Owner>) -> Acting {
        match owner {
            Some(Owner::Player(id)) => self.acting_player(id),
            _ => self.acting(None),
        }
    }

    /// Whether the last thing that was refused was only refused because the
    /// guest does too much, and forgets it.
    pub fn was_too_much(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.too_much.swap(false, Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_guests_owe_is_paid_back_in_shares() {
        let (a, b) = (PlayerId(3), PlayerId(4));
        let mut debts = Debts::default();
        debts.repay();
        assert!(debts.allow(a));
        debts.add(a, limits::GUEST_FUEL - 1);
        assert!(debts.allow(a));
        debts.add(a, 1);
        assert!(!debts.allow(a) && debts.allow(b), "each has their own");
        debts.add(b, 1);
        // Half goes to b, who owes less than that.
        debts.repay();
        assert!(debts.allow(a));
        assert_eq!(debts.0, [(a, limits::GUEST_FUEL - limits::GUESTS_REFILL / 2)].into());
        for _ in 0..limits::GUEST_FUEL / limits::GUESTS_REFILL {
            debts.repay();
        }
        assert!(debts.0.is_empty());
    }

    #[test]
    fn a_guest_acts_until_the_guard_is_dropped() {
        assert!(Mods::none().acting(Some(PlayerId(1))).0.is_none());
        let f = crate::mods::tests::Folder::new("acting");
        f.code("puppet", &crate::mods::tests::support::puppet());
        let mods = f.start();
        let now = || mods.0.as_ref().unwrap().guest();
        assert_eq!(now(), None);
        {
            let _outer = mods.acting(Some(PlayerId(0)));
            assert_eq!(now(), Some(PlayerId(0)));
            {
                let _inner = mods.acting(None);
                assert_eq!(now(), None);
            }
            assert_eq!(now(), Some(PlayerId(0)));
        }
        assert_eq!(now(), None);
    }
}
