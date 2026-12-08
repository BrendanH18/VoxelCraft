//! v1.7 Track 4 (DEF-05): resource packs' music. Java's `MusicManager`
//! plays a `Music`'s sound event, which `SoundManager` resolves by weight
//! like any other (`WeighedSoundEvents.getSound`): the game's own track,
//! one of a pack's files, or nothing. Where the pick is the game's own
//! track the game's composition for the situation plays; a pack's file
//! plays as a [`Track`] on the music thread, streamed when its entry says
//! `"stream": true` (every vanilla music entry does).

use crate::resource_pack::ogg::Track;
use crate::resource_pack::sounds::{Entry, Pick, Registry, file_bytes};
use crate::resource_pack::stack::Stack;

use super::{EVENTS, RATE};
use crate::world::structure::Rng;

/// The selected packs' music events.
pub struct Overrides {
    registry: Registry,
    stack: std::sync::Arc<Stack>,
    /// Which [`EVENTS`] a pack changed (the rest play the game's own).
    changed: [bool; EVENTS.len()],
}

/// What a music event plays.
pub enum Choice {
    /// The game's composition.
    Own,
    /// Nothing (`SoundManager.EMPTY_SOUND`).
    Silent,
    /// A pack's file.
    File(Box<Track>),
}

impl Overrides {
    /// The packs' music, or `None` when no pack changes any music event.
    pub fn new(stack: std::sync::Arc<Stack>, registry: Registry) -> Option<Overrides> {
        let mut changed = [false; EVENTS.len()];
        for (c, event) in changed.iter_mut().zip(EVENTS) {
            *c = registry
                .events
                .get(&format!("minecraft:{event}"))
                .is_some_and(|r| !(r.entries.len() == 1 && matches!(r.entries[0], Entry::Vanilla { .. })));
        }
        changed.contains(&true).then_some(Overrides { registry, stack, changed })
    }

    /// What event `EVENTS[event]` plays this time.
    pub fn choose(&self, event: usize, rng: &mut Rng) -> Choice {
        if !self.changed.get(event).copied().unwrap_or(false) {
            return Choice::Own;
        }
        let name = format!("minecraft:{}", EVENTS[event]);
        match self.registry.pick(&name, |n| rng.below(n.max(1))) {
            None => Choice::Silent,
            Some(Pick::Vanilla { .. }) => Choice::Own,
            Some(Pick::File(s)) => {
                let opened = file_bytes(&self.stack, &s)
                    .ok_or_else(|| "missing".to_string())
                    .and_then(|bytes| Track::open(bytes, s.stream, RATE, s.volume, s.pitch));
                match opened {
                    Ok(track) => Choice::File(Box::new(track)),
                    Err(e) => {
                        // `SoundEngine.play`: a file that can't be read plays nothing.
                        log::warn!("can't play music {}: {e}", s.name);
                        Choice::Silent
                    }
                }
            }
        }
    }
}
