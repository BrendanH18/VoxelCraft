//! v1.13 Track 10: the keys of mods' client code (`key.register`). They sit
//! beside the game's own in [`Bindings`](crate::app::keys::Bindings), under
//! the name `mod:key`, and go to their mod alone as `key.pressed` and
//! `key.released`.
//!
//! A key is down from its press until it is let go or its player opens a
//! screen, dies or leaves. The tick looks at that, so no way out of play has
//! to say so, and a mod always hears of the end.

use std::collections::BTreeMap;
use std::sync::Arc;

use gilrs::Button;
use serde_json::json;
use voxelcraft::mods::ops::key::{Pad, valid_id};
use voxelcraft::mods::values::player_uuid;
use voxelcraft::mods::{Event, Installed, limits, manifest};
use winit::keyboard::KeyCode;

use crate::app::Game;
use crate::app::keys::{Bindings, Input};

/// A mod's key, as the window knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct ModKey {
    /// `mod:key`: its name in the options and in `keybind` components.
    pub name: String,
    pub mod_id: String,
    pub mod_name: String,
    /// Its name within the mod, and what the Key Binds screen calls it.
    pub id: String,
    pub label: String,
    pub default: Input,
    pub pad: Option<Pad>,
}

/// The key or button of this name, but for Escape, which leaves every
/// screen and opens the menu.
fn input(name: &str) -> Option<Input> {
    Input::parse(name).filter(|i| *i != Input::Key(KeyCode::Escape))
}

/// The keys of the installed mods, by mod in load order.
pub(in crate::app) fn list(installed: &Installed) -> Arc<[ModKey]> {
    let mods = installed.client_keys();
    let keys = mods.iter().flat_map(|m| {
        m.keys.iter().map(|k| ModKey {
            name: format!("{}:{}", m.id, k.id),
            mod_id: m.id.clone(),
            mod_name: m.name.clone(),
            id: k.id.clone(),
            label: k.name.clone(),
            default: k.default.as_deref().and_then(input).unwrap_or(Input::Unbound),
            pad: k.pad,
        })
    });
    keys.collect()
}

/// Says which defaults name no key.
fn warn_of_unknown(installed: &Installed) {
    for m in installed.client_keys() {
        for k in &m.keys {
            if let Some(d) = k.default.as_deref().filter(|d| input(d).is_none()) {
                log::warn!(target: "voxelcraft::mods", "[{}] there is no key \"{d}\"; \"{}\" isn't bound", m.id, k.id);
            }
        }
    }
}

/// The keys of mods that aren't on their defaults, also of mods that are
/// away. Each change adds a link that is never freed, so that this is small
/// enough to copy with the options; only the player's own changes and the
/// options file make them.
#[derive(Clone, Copy, Default)]
pub(in crate::app) struct Saved(Option<&'static Link>);

struct Link {
    name: String,
    /// `None`: back on its default.
    input: Option<Input>,
    length: usize,
    before: Saved,
}

impl Saved {
    fn links(self) -> impl Iterator<Item = &'static Link> {
        std::iter::successors(self.0, |l| l.before.0)
    }

    pub fn get(self, name: &str) -> Option<Input> {
        self.links().find(|l| l.name == name)?.input
    }

    pub fn set(&mut self, name: &str, input: Option<Input>) {
        if self.get(name) == input {
            return;
        }
        let length = 1 + self.0.map_or(0, |l| l.length);
        *self = Saved(Some(Box::leak(Box::new(Link { name: name.to_owned(), input, length, before: *self }))));
    }

    /// A line of the options file: whether `name` is a mod's key.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        let fine = name.split_once(':').is_some_and(|(m, k)| manifest::valid_id(m) && valid_id(k));
        if !fine {
            return false;
        }
        if let Some(input) = input(value)
            && self.0.is_none_or(|l| l.length < limits::SAVED_KEYS)
        {
            self.set(name, Some(input));
        }
        true
    }

    pub fn all(self) -> BTreeMap<&'static str, Input> {
        let mut all = BTreeMap::new();
        for l in self.links() {
            all.entry(l.name.as_str()).or_insert(l.input);
        }
        all.into_iter().filter_map(|(name, input)| Some((name, input?))).collect()
    }
}

impl PartialEq for Saved {
    fn eq(&self, other: &Self) -> bool {
        let same = match (self.0, other.0) {
            (Some(a), Some(b)) => std::ptr::eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same || self.all() == other.all()
    }
}

impl Eq for Saved {}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.all().fmt(f)
    }
}

/// Mods' keys among the game's own.
impl Bindings {
    pub fn get_mod(&self, key: &ModKey) -> Input {
        self.1.get(&key.name).unwrap_or(key.default)
    }

    pub fn set_mod(&mut self, key: &ModKey, input: Input) {
        self.1.set(&key.name, (input != key.default).then_some(input));
    }

    pub fn reset_mod(&mut self, key: &ModKey) {
        self.1.set(&key.name, None);
    }

    /// Every key on its default, the mods' that are here too. Those of mods
    /// that are away stay as they are.
    pub fn reset_all(&mut self, mods: &[ModKey]) {
        let mut fresh = Bindings::default();
        fresh.1 = self.1;
        mods.iter().for_each(|k| fresh.reset_mod(k));
        *self = fresh;
    }

    pub fn all_reset(&self, mods: &[ModKey]) -> bool {
        self.all_default() && mods.iter().all(|k| self.get_mod(k) == k.default)
    }

    /// The mods' keys on `input`. Unlike two of the game's own, a clash with
    /// one of these is marked even where both are on their defaults: the
    /// game never meant them to share a key.
    pub fn mods_on<'a>(&self, input: Input, mods: &'a [ModKey]) -> impl Iterator<Item = &'a ModKey> {
        let keys = *self;
        mods.iter().filter(move |k| input != Input::Unbound && keys.get_mod(k) == input)
    }
}

/// What holds a key down.
#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Input(Input),
    /// A controller's direction.
    Pad(Pad),
}

#[derive(Clone, Debug, PartialEq)]
struct Held {
    key: usize,
    /// The player who holds it.
    seat: String,
    by: By,
}

/// The keys of the mods running in this world, and which are down.
pub(in crate::app) struct Keys {
    list: Arc<[ModKey]>,
    held: Vec<Held>,
}

impl Keys {
    /// No mod's client code runs.
    pub fn none() -> Keys {
        Keys { list: Arc::new([]), held: Vec::new() }
    }

    pub fn of(installed: &Installed) -> Keys {
        warn_of_unknown(installed);
        Keys { list: list(installed), held: Vec::new() }
    }

    pub fn list(&self) -> &Arc<[ModKey]> {
        &self.list
    }

    pub fn clear(&mut self) {
        self.held.clear();
    }
}

fn direction(button: Button) -> Option<Pad> {
    match button {
        Button::DPadUp => Some(Pad::Up),
        Button::DPadLeft => Some(Pad::Left),
        Button::DPadRight => Some(Pad::Right),
        _ => None,
    }
}

impl Game {
    /// Whether the keyboard's player is playing, with no screen or chat open.
    pub(in crate::app) fn keys_play(&self) -> bool {
        self.credits.is_none()
            && !self.menu.is_open()
            && !self.console.open
            && !self.inventory_open
            && !self.session.vitals.is_dead()
    }

    /// A key or mouse button went down while its player was playing.
    pub(in crate::app) fn press_mod_keys(&mut self, input: Input) {
        if self.mods.keys.list.is_empty() {
            return;
        }
        let list = self.mods.keys.list.clone();
        let bound = |key: &ModKey| input != Input::Unbound && self.settings.keys.get_mod(key) == input;
        let on: Vec<usize> = (0..list.len()).filter(|i| bound(&list[*i])).collect();
        let seat = self.lan.profile.clone();
        for key in on {
            self.mod_key_down(Held { key, seat: seat.clone(), by: By::Input(input) });
        }
    }

    /// A button of a controller player went down or up.
    pub(in crate::app) fn mod_pad_button(&mut self, seat: &str, button: Button, down: bool) {
        let Some(pad) = direction(button).filter(|_| !self.mods.keys.list.is_empty()) else { return };
        if !down {
            self.let_go_mod_keys(|h| h.seat != seat || h.by != By::Pad(pad));
            return;
        }
        let list = self.mods.keys.list.clone();
        if self.pad_plays(seat) {
            for key in (0..list.len()).filter(|i| list[*i].pad == Some(pad)) {
                self.mod_key_down(Held { key, seat: seat.to_owned(), by: By::Pad(pad) });
            }
        }
    }

    fn pad_plays(&self, seat: &str) -> bool {
        let bot = self.agents.players.get(seat).or_else(|| self.levels.iter().find_map(|l| l.players.get(seat)));
        self.pads.plays(seat) && bot.is_some_and(|b| b.active && !b.agent.session.vitals.is_dead())
    }

    fn mod_key_down(&mut self, held: Held) {
        // Let go and pressed again before a tick saw it.
        self.let_go_mod_keys(|h| *h != held);
        self.post_mod_key(Event::KeyPressed, &held);
        self.mods.keys.held.push(held);
    }

    fn post_mod_key(&self, event: Event, held: &Held) {
        let Some(key) = self.mods.keys.list.get(held.key) else { return };
        self.mods.client.post_to(
            event,
            &key.mod_id,
            || json!({"id": key.id, "seat": self.seat_number(&held.seat), "player": player_uuid(&held.seat)}),
        );
    }

    /// Lets go of the keys `stays` doesn't keep.
    fn let_go_mod_keys(&mut self, stays: impl Fn(&Held) -> bool) {
        if self.mods.keys.held.iter().all(&stays) {
            return;
        }
        let (kept, gone) = std::mem::take(&mut self.mods.keys.held).into_iter().partition(stays);
        self.mods.keys.held = kept;
        let gone: Vec<Held> = gone;
        gone.iter().for_each(|h| self.post_mod_key(Event::KeyReleased, h));
    }

    /// Before a tick's events: lets go of what isn't held any more.
    pub(super) fn release_mod_keys(&mut self) {
        if self.mods.keys.held.is_empty() {
            return;
        }
        let playing = self.keys_play();
        let down: Vec<bool> = self
            .mods
            .keys
            .held
            .iter()
            .map(|h| match h.by {
                By::Input(input) => playing && self.keys.contains(&input),
                By::Pad(_) => self.pad_plays(&h.seat),
            })
            .collect();
        let held = self.mods.keys.held.clone();
        self.let_go_mod_keys(|h| held.iter().zip(&down).any(|(o, down)| o == h && *down));
    }
}
