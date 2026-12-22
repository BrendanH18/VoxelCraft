//! v1.13 Track 5: who is who, for the code that posts and asks. A mob or a
//! session knows a player by a [`PlayerId`] and a mob by its number, while
//! mods know both by UUID, so the game keeps this list beside the mods.

use rustc_hash::FxHashMap;
use serde_json::Value;

use super::events::{level_name, player_uuid};
use crate::entity::PlayerId;
use crate::entity::holder::Uuid;
use crate::entity::trident::Owner;
use crate::world::terrain::Dimension;

/// How long a mob that is gone can still be named as an attacker, in ticks:
/// its arrow may still fly, and a creeper is gone when its blast hits.
const KEPT: u64 = 200;

/// A player in the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub id: PlayerId,
    pub name: String,
    pub uuid: String,
    pub level: Dimension,
}

#[derive(Debug, Default)]
pub(super) struct Names {
    players: Vec<Who>,
    /// The players from another computer.
    guests: Vec<PlayerId>,
    mobs: FxHashMap<(Dimension, u32), (Uuid, u64)>,
}

impl Names {
    /// Takes over who is in the game. Nothing is allocated while nobody
    /// joins, leaves or travels.
    pub fn set_players<'a>(&mut self, now: impl Iterator<Item = (PlayerId, &'a str, Dimension)>) {
        let mut n = 0;
        for (id, name, level) in now {
            match self.players.get_mut(n) {
                Some(w) if w.id == id && w.name == name => w.level = level,
                Some(w) => *w = Who { id, name: name.to_owned(), uuid: player_uuid(name), level },
                None => self.players.push(Who { id, name: name.to_owned(), uuid: player_uuid(name), level }),
            }
            n += 1;
        }
        self.players.truncate(n);
    }

    pub fn player(&self, id: PlayerId) -> Option<&Who> {
        self.players.iter().find(|w| w.id == id)
    }

    pub fn is_guest(&self, id: PlayerId) -> bool {
        self.guests.contains(&id)
    }

    /// Notes the mobs of a level, and forgets the ones long gone.
    pub fn set_mobs(&mut self, level: Dimension, tick: u64, mobs: impl Iterator<Item = (u32, Uuid)>) {
        for (uid, uuid) in mobs {
            self.mobs.insert((level, uid), (uuid, tick));
        }
        if tick.is_multiple_of(KEPT) {
            self.mobs.retain(|_, (_, seen)| *seen + KEPT >= tick);
        }
    }

    /// The UUID behind an [`Owner`], or null for one nobody knows.
    pub fn owner(&self, level: Dimension, owner: Option<Owner>) -> Value {
        match owner {
            Some(Owner::Player(id)) => self.player(id).map(|w| w.uuid.clone()).into(),
            Some(Owner::Mob(uid)) => self.mobs.get(&(level, uid)).map(|(uuid, _)| uuid.to_string()).into(),
            None => Value::Null,
        }
    }
}

impl super::Mods {
    pub(super) fn names(&self) -> Option<std::sync::MutexGuard<'_, Names>> {
        self.0.as_ref().map(|s| s.names.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Tells the mods' list of names who is in the game, and where.
    pub fn set_players<'a>(&self, now: impl Iterator<Item = (PlayerId, &'a str, Dimension)>) {
        if let Some(mut names) = self.names() {
            names.set_players(now);
        }
    }

    /// Tells it which of them play over the network ([`super::guests`]).
    pub fn set_guests(&self, now: impl Iterator<Item = PlayerId>) {
        if let Some(mut names) = self.names() {
            names.guests.clear();
            names.guests.extend(now);
        }
    }

    pub(crate) fn set_mobs(&self, level: Dimension, mobs: impl Iterator<Item = (u32, Uuid)>) {
        let tick = self.0.as_ref().map_or(0, |s| s.tick());
        if let Some(mut names) = self.names() {
            names.set_mobs(level, tick, mobs);
        }
    }

    /// The player with this number, as the mods know them.
    pub fn player(&self, id: PlayerId) -> Option<Who> {
        self.names()?.player(id).cloned()
    }

    /// A player's UUID, or null for one who isn't in the game.
    pub fn player_json(&self, id: PlayerId) -> Value {
        self.player(id).map(|w| w.uuid).into()
    }

    /// The level a player is in, for an action whose code doesn't know.
    pub fn level_of(&self, id: PlayerId) -> &'static str {
        level_name(self.player(id).map_or(Dimension::Overworld, |w| w.level))
    }

    /// The UUID of who is behind something in a level, or null.
    pub fn owner_json(&self, level: Dimension, owner: Option<Owner>) -> Value {
        self.names().map_or(Value::Null, |n| n.owner(level, owner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_and_mobs_are_known_by_uuid() {
        let mut n = Names::default();
        let guest = PlayerId(3);
        n.set_players([(PlayerId::HOST, "Ann", Dimension::Overworld), (guest, "Bo", Dimension::Nether)].into_iter());
        let level = Dimension::Nether;
        assert_eq!(n.owner(level, Some(Owner::Player(guest))), player_uuid("Bo"));
        assert_eq!(n.player(guest).unwrap().level, Dimension::Nether);
        // The first leaves, and the other keeps their name.
        n.set_players([(guest, "Bo", Dimension::End)].into_iter());
        assert_eq!(n.owner(level, Some(Owner::Player(PlayerId::HOST))), Value::Null);
        assert_eq!(n.player(guest).unwrap().level, Dimension::End);

        let uuid = Uuid::random(1, 2);
        n.set_mobs(level, 1, [(7, uuid)].into_iter());
        assert_eq!(n.owner(level, Some(Owner::Mob(7))), uuid.to_string());
        assert_eq!(n.owner(Dimension::Overworld, Some(Owner::Mob(7))), Value::Null, "numbers are a level's own");
        n.set_mobs(level, KEPT, std::iter::empty());
        assert_eq!(n.owner(level, Some(Owner::Mob(7))), uuid.to_string(), "just gone");
        n.set_mobs(level, 2 * KEPT, std::iter::empty());
        assert_eq!(n.owner(level, Some(Owner::Mob(7))), Value::Null, "long gone");
        assert_eq!(n.owner(level, None), Value::Null);
    }
}
