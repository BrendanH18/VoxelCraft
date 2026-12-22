//! What mods hear: the names of the events, what each mod subscribed to and
//! the queue of after events. The game's code reaches all of it through
//! [`Mods`](super::Mods), which `World`, `Entities` and `PlayerSession`
//! each hold.
//!
//! # Adding an event
//!
//! 1. Add a line to the [`events!`] table below, unless the design's name is
//!    already there: the variant, the name, which half hears it (`server`,
//!    `client` or `both`) and whether it also has a `before.` form. Order
//!    doesn't matter and nothing is saved.
//! 2. Where it happens, post it. The closure runs only when a mod listens,
//!    so building the fields costs nothing otherwise:
//!
//!    ```ignore
//!    self.mods.post(Event::PlayerRespawn, || {
//!        json!({"level": level_name(dimension), "player": uuid, "name": name})
//!    });
//!    ```
//!
//! 3. If it can be refused, ask first, before anything has changed, and stop
//!    when the answer is true:
//!
//!    ```ignore
//!    if self.mods.ask(Event::BlockBroken, || json!({"level": level, "pos": pos_json(p)})) {
//!        return;
//!    }
//!    ```
//!
//! `event` and `tick` are filled in. An event meant for one mod (its timer,
//! its dialog's answer) goes through [`Mods::post_to`](super::Mods::post_to)
//! and needs no subscription. Fields must be bounded: a list a player or a
//! mod can make long is cut where it is built.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::{Side, limits};
use crate::commands::blocks::{properties, state_java_id};
use crate::entity::PlayerId;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::terrain::Dimension;

macro_rules! events {
    ($($variant:ident $name:literal $half:ident $before:ident;)*) => {
        /// Everything a mod can hear.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Event { $($variant),* }

        impl Event {
            pub const ALL: &'static [Event] = &[$(Event::$variant),*];

            /// Its name in `events.subscribe` and in the event itself.
            pub const fn name(self) -> &'static str {
                match self { $(Event::$variant => $name),* }
            }

            /// Whether it has a `before.` form that a mod may cancel.
            pub const fn has_before(self) -> bool {
                match self { $(Event::$variant => events!(@before $before)),* }
            }

            /// Whether this half of a mod can hear it.
            pub const fn heard_by(self, side: Side) -> bool {
                match self { $(Event::$variant => events!(@half $half side)),* }
            }
        }
    };
    (@before after) => { false };
    (@before cancel) => { true };
    (@half both $side:ident) => { true };
    (@half server $side:ident) => { matches!($side, Side::Server) };
    (@half client $side:ident) => { matches!($side, Side::Client) };
}

events! {
    ServerStart "server.start" server after;
    ServerStop "server.stop" server after;
    WorldSave "world.save" server after;
    Tick "tick" both after;
    LevelTick "level.tick" server after;
    Timer "timer" both after;
    PlayerJoin "player.join" server after;
    PlayerLeave "player.leave" server after;
    PlayerRespawn "player.respawn" server after;
    PlayerChangedLevel "player.changed_level" server after;
    PlayerDied "player.died" server after;
    PlayerAttack "player.attack" server cancel;
    Chat "chat" server cancel;
    Command "command" server cancel;
    CommandCalled "command.called" server after;
    BlockBroken "block.broken" server cancel;
    BlockPlaced "block.placed" server cancel;
    BlockUsed "block.used" server cancel;
    BlockChanged "block.changed" server after;
    BlockRandomTick "block.random_tick" server after;
    BlockNeighbour "block.neighbour" server after;
    ItemUsed "item.used" server cancel;
    ItemDropped "item.dropped" server cancel;
    ItemPickedUp "item.picked_up" server cancel;
    ItemCrafted "item.crafted" server after;
    EntityUsed "entity.used" server cancel;
    EntitySpawned "entity.spawned" server after;
    EntityRemoved "entity.removed" server after;
    EntityHurt "entity.hurt" server cancel;
    EntityDied "entity.died" server after;
    ProjectileHit "projectile.hit" server after;
    Explosion "explosion" server cancel;
    DialogAnswered "dialog.answered" server after;
    MenuClicked "menu.clicked" server after;
    MenuClosed "menu.closed" server after;
    KeyPressed "key.pressed" client after;
    KeyReleased "key.released" client after;
    Message "message" both after;
}

// A set of events is two words.
const _: () = assert!(Event::ALL.len() <= 128);

impl Event {
    #[inline]
    const fn bit(self) -> (usize, u64) {
        (self as usize / 64, 1 << (self as usize % 64))
    }

    /// The event `name` names, and whether it is its before form.
    pub fn parse(name: &str) -> Option<(Event, bool)> {
        let (plain, before) = match name.strip_prefix("before.") {
            Some(rest) => (rest, true),
            None => (name, false),
        };
        let event = Event::ALL.iter().copied().find(|e| e.name() == plain)?;
        (!before || event.has_before()).then_some((event, before))
    }
}

// Fields, written the way the design gives them.

/// A level as events and operations name it (`minecraft:overworld`).
pub fn level_name(d: Dimension) -> &'static str {
    crate::commands::parse::dimension_id(d)
}

/// The level a mod named, with or without `minecraft:`.
pub fn level_named(name: &str) -> Option<Dimension> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    [Dimension::Overworld, Dimension::Nether, Dimension::End]
        .into_iter()
        .find(|d| level_name(*d).strip_prefix("minecraft:") == Some(name))
}

pub fn pos_json(p: IVec3) -> Value {
    json!([p.x, p.y, p.z])
}

pub fn place_json(p: DVec3) -> Value {
    json!([p.x, p.y, p.z])
}

/// A block's namespaced id. A block whose mod is missing keeps its own.
pub fn block_id(b: Block) -> String {
    match state_java_id(b) {
        Some(id) if id.contains(':') => id.to_owned(),
        id => format!("minecraft:{}", id.unwrap_or("air")),
    }
}

/// A block as `{"id": ..., "properties": {...}}`.
pub fn block_json(b: Block) -> Value {
    let properties: serde_json::Map<String, Value> =
        properties(b).into_iter().map(|(k, v)| (k.to_owned(), v.into())).collect();
    json!({"id": block_id(b), "properties": properties})
}

/// The UUID mods know a player by.
pub fn player_uuid(name: &str) -> String {
    crate::commands::offline_uuid(name)
}

/// A set of events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Bits([u64; 2]);

impl Bits {
    fn set(&mut self, e: Event, on: bool) {
        let (word, bit) = e.bit();
        if on {
            self.0[word] |= bit;
        } else {
            self.0[word] &= !bit;
        }
    }

    pub fn has(&self, e: Event) -> bool {
        let (word, bit) = e.bit();
        self.0[word] & bit != 0
    }

    fn add(&mut self, other: Bits) {
        self.0[0] |= other.0[0];
        self.0[1] |= other.0[1];
    }
}

const BLOCK_WORDS: usize = STATE_CAPACITY / 64;

/// What one mod asked to hear.
#[derive(Debug, Default)]
pub struct Subscriptions {
    pub(super) after: Bits,
    pub(super) before: Bits,
    /// The blocks `block.changed` is about, by name and by state.
    blocks: BTreeSet<String>,
    states: Option<Box<[u64; BLOCK_WORDS]>>,
    /// Set by every change, until the change is part of [`Wanted`].
    pub(super) changed: bool,
}

impl Subscriptions {
    pub fn set(&mut self, event: Event, before: bool, on: bool) {
        self.changed = true;
        if before { &mut self.before } else { &mut self.after }.set(event, on);
    }

    /// Adds blocks to watch, or names the first that isn't a block.
    pub fn watch(&mut self, blocks: &[String]) -> Result<(), String> {
        let mut wanted: BTreeSet<String> = self.blocks.clone();
        wanted.extend(blocks.iter().map(|b| if b.contains(':') { b.clone() } else { format!("minecraft:{b}") }));
        if wanted.len() > limits::WATCHED_BLOCKS {
            return Err(format!("a mod can watch {} blocks at most", limits::WATCHED_BLOCKS));
        }
        let mut states = Box::new([0u64; BLOCK_WORDS]);
        let mut found = BTreeSet::new();
        for i in 0..STATE_CAPACITY as u16 {
            // States that are no block at all have no id.
            if state_java_id(Block(i)).is_none() {
                continue;
            }
            let id = block_id(Block(i));
            if wanted.contains(&id) {
                states[usize::from(i) / 64] |= 1 << (i % 64);
                found.insert(id);
            }
        }
        if let Some(missing) = wanted.difference(&found).next() {
            return Err(format!("there is no block \"{missing}\""));
        }
        self.blocks = wanted;
        self.states = Some(states);
        self.changed = true;
        Ok(())
    }

    pub fn unwatch(&mut self) {
        self.blocks.clear();
        self.states = None;
        self.changed = true;
    }

    pub(super) fn watches(&self, b: Block) -> bool {
        let at = usize::from(b.0);
        self.states.as_ref().and_then(|s| s.get(at / 64)).is_some_and(|w| w & (1 << (at % 64)) != 0)
    }
}

/// What any mod asked to hear, read without a lock from the hot paths.
#[derive(Debug)]
pub(super) struct Wanted {
    after: [AtomicU64; 2],
    before: [AtomicU64; 2],
    blocks: Box<[AtomicU64; BLOCK_WORDS]>,
    /// The mods that listen to their own blocks: rarely changed, and read
    /// only after [`Wanted::after`] said that one does.
    own: RwLock<Vec<(String, Bits)>>,
}

impl Default for Wanted {
    fn default() -> Self {
        Self {
            after: Default::default(),
            before: Default::default(),
            blocks: Box::new([const { AtomicU64::new(0) }; BLOCK_WORDS]),
            own: RwLock::default(),
        }
    }
}

impl Wanted {
    #[inline]
    pub fn after(&self, e: Event) -> bool {
        let (word, bit) = e.bit();
        self.after[word].load(Ordering::Relaxed) & bit != 0
    }

    #[inline]
    pub fn before(&self, e: Event) -> bool {
        let (word, bit) = e.bit();
        self.before[word].load(Ordering::Relaxed) & bit != 0
    }

    #[inline]
    pub fn block(&self, b: Block) -> bool {
        let at = usize::from(b.0);
        self.blocks.get(at / 64).is_some_and(|w| w.load(Ordering::Relaxed) & (1 << (at % 64)) != 0)
    }

    /// Whether the mod `id` listens to an event about its own blocks.
    pub fn by(&self, id: &str, e: Event) -> bool {
        let own = self.own.read().unwrap_or_else(PoisonError::into_inner);
        own.iter().any(|(mod_id, after)| mod_id == id && after.has(e))
    }

    /// Takes over what the running mods want now.
    pub fn refresh<'a>(&self, mods: impl Iterator<Item = (&'a str, &'a Subscriptions)>) {
        let (mut after, mut before) = (Bits::default(), Bits::default());
        let mut blocks = Box::new([0u64; BLOCK_WORDS]);
        let mut own = Vec::new();
        for (id, m) in mods {
            if m.after.has(Event::BlockRandomTick) || m.after.has(Event::BlockNeighbour) {
                own.push((id.to_owned(), m.after));
            }
            after.add(m.after);
            before.add(m.before);
            for (all, one) in blocks.iter_mut().zip(m.states.iter().flat_map(|s| s.iter())) {
                *all |= one;
            }
        }
        *self.own.write().unwrap_or_else(PoisonError::into_inner) = own;
        for i in 0..2 {
            self.after[i].store(after.0[i], Ordering::Relaxed);
            self.before[i].store(before.0[i], Ordering::Relaxed);
        }
        for (all, one) in self.blocks.iter().zip(blocks.iter()) {
            all.store(*one, Ordering::Relaxed);
        }
    }
}

/// An after event on its way.
#[derive(Debug)]
pub(super) struct Queued {
    pub event: Event,
    /// The one mod it is for; everyone who subscribed otherwise.
    pub to: Option<String>,
    pub text: String,
    /// `block.changed`'s old and new block, for each mod's own list.
    pub blocks: Option<[Block; 2]>,
    /// The guest whose doing it was ([`super::guests`]).
    pub guest: Option<PlayerId>,
    /// The mods, by their place, that haven't been told yet.
    pub waiting: u64,
}

/// After events in the order they happened, bounded in number and size.
#[derive(Debug, Default)]
pub(super) struct Queue {
    events: VecDeque<Queued>,
    bytes: usize,
    /// How many of them are guests', and their bytes: each guest's, and all.
    guests: BTreeMap<PlayerId, (usize, usize)>,
    all_guests: (usize, usize),
    warned: bool,
}

impl Queue {
    pub fn push(&mut self, event: Queued) {
        if event.text.len() > limits::MESSAGE_BYTES {
            log::warn!("a \"{}\" event was too long for the mods", event.event.name());
            return;
        }
        // A closed menu is always told, or its mod would wait for ever.
        let guest = event.guest.filter(|_| event.event != Event::MenuClosed);
        if self.events.len() >= limits::QUEUE
            || self.bytes + event.text.len() > limits::QUEUE_BYTES
            || !self.room_for(guest, event.text.len())
        {
            if !std::mem::replace(&mut self.warned, true) {
                log::warn!("too many mod events at once ({}); some are lost", self.events.len());
            }
            return;
        }
        self.count(&event);
        self.events.push_back(event);
    }

    fn count(&mut self, event: &Queued) {
        let bytes = event.text.len();
        self.bytes += bytes;
        if let Some(guest) = event.guest {
            for n in [self.guests.entry(guest).or_default(), &mut self.all_guests] {
                *n = (n.0 + 1, n.1 + bytes);
            }
        }
    }

    /// Whether another event of so many bytes fits in a guest's part of it.
    pub fn room_for(&self, guest: Option<PlayerId>, bytes: usize) -> bool {
        let Some(guest) = guest else { return true };
        let fits = |has: (usize, usize), part: usize| {
            has.0 < part * limits::QUEUE / 8 && has.1 + bytes <= part * limits::QUEUE_BYTES / 8
        };
        fits(self.guests.get(&guest).copied().unwrap_or_default(), limits::GUEST_QUEUE_EIGHTHS)
            && fits(self.all_guests, limits::GUESTS_QUEUE_EIGHTHS)
    }

    /// Puts events back that some mods haven't been told of, before those
    /// that came since.
    pub fn put_back(&mut self, late: Vec<Queued>) {
        for event in late.into_iter().rev() {
            self.count(&event);
            self.events.push_front(event);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Whether half of it is taken, which is where messages from other
    /// computers stop: the rest is for what happens in the game.
    pub fn half_full(&self) -> bool {
        self.events.len() >= limits::QUEUE / 2 || self.bytes > limits::QUEUE_BYTES / 2
    }

    /// Everything waiting. What these events cause waits for the next time,
    /// so two mods can't keep each other going for ever.
    pub fn take(&mut self) -> VecDeque<Queued> {
        (self.bytes, self.all_guests) = (0, (0, 0));
        self.guests.clear();
        std::mem::take(&mut self.events)
    }
}

/// An event as the mod reads it.
pub(super) fn text(event: Event, before: bool, tick: u64, fields: Value) -> String {
    let mut map = match fields {
        Value::Object(map) => map,
        _ => Default::default(),
    };
    let name = if before { format!("before.{}", event.name()) } else { event.name().to_owned() };
    map.insert("event".into(), name.into());
    map.insert("tick".into(), tick.into());
    Value::Object(map).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_its_own_and_reads_back() {
        let mut names = BTreeSet::new();
        for &e in Event::ALL {
            assert!(names.insert(e.name()), "{} twice", e.name());
            assert_eq!(Event::parse(e.name()), Some((e, false)));
            let before = Event::parse(&format!("before.{}", e.name()));
            assert_eq!(before, e.has_before().then_some((e, true)));
            assert!(e.heard_by(Side::Server) || e.heard_by(Side::Client));
        }
        assert_eq!(Event::parse("before."), None);
        // The design's before events.
        let before: Vec<_> = Event::ALL.iter().filter(|e| e.has_before()).map(|e| e.name()).collect();
        assert_eq!(
            before,
            [
                "player.attack",
                "chat",
                "command",
                "block.broken",
                "block.placed",
                "block.used",
                "item.used",
                "item.dropped",
                "item.picked_up",
                "entity.used",
                "entity.hurt",
                "explosion"
            ]
        );
    }

    #[test]
    fn a_block_list_covers_every_state_and_refuses_unknown_names() {
        let mut s = Subscriptions::default();
        s.watch(&["minecraft:stone".into(), "chest".into()]).unwrap();
        assert!(s.watches(Block::STONE) && !s.watches(Block::DIRT));
        assert!(s.watch(&["minecraft:nonsense".into()]).unwrap_err().contains("minecraft:nonsense"));
        assert!(s.watches(Block::STONE), "a refused list changes nothing");
        let wanted = Wanted::default();
        wanted.refresh([("tester", &s)].into_iter());
        assert!(wanted.block(Block::STONE) && !wanted.block(Block::DIRT) && !wanted.block(Block(u16::MAX)));
    }

    #[test]
    fn the_queue_is_bounded_in_number_and_bytes() {
        let event = |len| queued(Event::Tick, None, len);
        let mut q = Queue::default();
        for _ in 0..limits::QUEUE + 10 {
            q.push(event(1));
        }
        assert_eq!(q.take().len(), limits::QUEUE);
        for _ in 0..40 {
            q.push(event(1 << 20));
        }
        assert_eq!(q.take().len(), limits::QUEUE_BYTES >> 20);
        assert!(q.is_empty());
    }

    fn queued(event: Event, guest: Option<u32>, len: usize) -> Queued {
        let guest = guest.map(PlayerId);
        Queued { event, to: None, text: "x".repeat(len), blocks: None, guest, waiting: u64::MAX }
    }

    #[test]
    fn guests_only_fill_their_part_of_the_queue() {
        let mut q = Queue::default();
        for guest in 1..=5 {
            for _ in 0..limits::QUEUE {
                q.push(queued(Event::Chat, Some(guest), 1));
            }
            assert_eq!(q.events.len(), guest.min(3) as usize * limits::QUEUE / 8);
            assert!(!q.half_full(), "other messages still fit");
        }
        // What isn't a guest's doing, and a menu they closed, always fits.
        q.push(queued(Event::Tick, None, 1));
        q.push(queued(Event::MenuClosed, Some(1), 1));
        let all = q.take();
        assert_eq!(all.len(), 3 * limits::QUEUE / 8 + 2);
        // Put back they count again, before what came since.
        q.push(queued(Event::Tick, None, 1));
        q.put_back(all.into_iter().take(limits::QUEUE / 8).collect());
        assert!(!q.room_for(Some(PlayerId(1)), 0) && q.room_for(Some(PlayerId(2)), 0));
        assert_eq!((q.events[0].event, q.events.back().unwrap().event), (Event::Chat, Event::Tick));
        q.take();
        for _ in 0..40 {
            q.push(queued(Event::DialogAnswered, Some(1), 1 << 20));
        }
        assert_eq!(q.take().len(), (limits::QUEUE_BYTES / 8) >> 20);
    }
}
