//! Sandboxed WebAssembly mods ([the design](../../docs/mods.md)).
//!
//! [`loader`] reads the packages once at launch, [`Installed`] keeps them and
//! [`launch`] registers their blocks, items and mobs ([`content`],
//! [`mobs`]). When a world opens, [`Mods::start`] runs their code, and the game
//! holds the result: a cheap handle that `World`, `Entities` and
//! `PlayerSession` carry too, since they can't reach the game. Without mods
//! it is empty and every question it answers is one check.
//!
//! - After events are posted where they happen ([`Mods::post`]) and
//!   delivered when the whole game can be lent ([`Mods::deliver`]).
//! - Before events are asked on the spot ([`Mods::ask`]).
//! - [`Mods::call`] hands one mod an event at once and returns its answer.
//!
//! How to add an operation is in [`ops`], and an event in [`events`].
//!
//! A mod never runs while another runs. An event caused by a mod's own
//! operation waits for the next delivery, and its before form isn't asked.

pub mod check;
mod commands;
pub mod content;
pub mod data;
pub mod events;
pub mod guests;
pub mod hurt;
pub mod launch;
pub mod limits;
pub mod listing;
pub mod loader;
pub mod manifest;
pub mod mobs;
pub mod names;
pub mod ops;
pub mod package;
pub mod packs;
mod runtime;
pub mod storage;
pub mod values;
pub mod world;

use std::any::{Any, TypeId};
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::{Value, json};

pub use events::Event;
pub use loader::{Installed, Mod, Refused, Switches};
pub use ops::{Access, Change, Ctx, View};
pub use runtime::Me;
pub use storage::Save;

use crate::entity::PlayerId;
use crate::world::block::Block;
use crate::world::terrain::Dimension;
use events::{Queue, Queued, Wanted};
use runtime::{Code, Env, Instance, Pool};

/// Which half of a mod.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// `server.wasm`, where the world is simulated.
    Server,
    /// `client.wasm`, in each player's own game.
    Client,
}

/// The world mods run in.
#[derive(Clone, Debug, Default)]
pub struct WorldInfo {
    pub name: String,
    /// The folder their data is saved in; `None` saves nothing (client code).
    pub dir: Option<PathBuf>,
    pub seed: u64,
    pub dedicated: bool,
    pub hardcore: bool,
}

/// What other parts of the game keep for a mod, one value of each type. It
/// is dropped when the mod stops.
#[derive(Default)]
pub struct Extensions(FxHashMap<TypeId, Box<dyn Any + Send>>);

impl Extensions {
    /// The mod's `T`, made when it has none yet.
    pub fn get<T: Any + Send + Default>(&mut self) -> &mut T {
        let slot = self.0.entry(TypeId::of::<T>()).or_insert_with(|| Box::new(T::default()));
        if !slot.is::<T>() {
            *slot = Box::new(T::default());
        }
        slot.downcast_mut().expect("kept by its type")
    }

    pub fn peek<T: Any + Send>(&self) -> Option<&T> {
        self.0.get(&TypeId::of::<T>())?.downcast_ref()
    }
}

/// A mod that was stopped, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub id: String,
    pub name: String,
    pub reason: String,
}

/// The mods running in one world, or none. Clones share them.
#[derive(Clone, Default)]
pub struct Mods(Option<Arc<Shared>>);

impl fmt::Debug for Mods {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(if self.0.is_some() { "Mods(on)" } else { "Mods(none)" })
    }
}

struct Shared {
    side: Side,
    world: WorldInfo,
    /// The mods with code for this side, in load order.
    mods: Vec<Arc<Mod>>,
    wanted: Wanted,
    tick: AtomicU64,
    /// The tick the next timer is due, `u64::MAX` without one.
    timer: AtomicU64,
    /// What a mod did is being applied, so nothing is asked about it.
    applying: AtomicBool,
    /// The number of the guest whose doing all this is, plus one, or 0
    /// ([`guests`]).
    acting: AtomicU64,
    /// Something was refused only because a guest does too much.
    too_much: AtomicBool,
    names: Mutex<names::Names>,
    queue: Mutex<Queue>,
    running: Mutex<Running>,
    /// What client code shares with the window.
    local: ops::client::Local,
}

/// The mods themselves. Whoever runs one holds the lock, so a mod can't be
/// run from inside another.
#[derive(Default)]
struct Running {
    slots: Vec<Slot>,
    stopped: Vec<Stopped>,
    /// Ticks since the time the mods take was last looked at.
    timed: u32,
}

struct Slot {
    state: State,
    /// Fuel left ([`limits::TICK_REFILL`]).
    fuel: u64,
    /// What of the rest went on guests.
    debts: guests::Debts,
    /// The time its code and operations took, for the log only: nothing a
    /// mod can see depends on it.
    spent: Duration,
    /// The log was told that messages to it are dropped.
    starved: bool,
    /// The log was told that something it asked for wasn't done
    /// ([`Mods::pay`]).
    broke: bool,
    /// The log was told that guests do too much for it.
    crowded: bool,
}

impl Slot {
    fn new(state: State, fuel: u64) -> Slot {
        let spent = Duration::ZERO;
        Slot { state, fuel, debts: Default::default(), spent, starved: false, broke: false, crowded: false }
    }

    /// Whether the mod runs for something `guest` did now. It keeps enough
    /// for what happens without guests, or they could have it stopped.
    fn serves(&mut self, guest: Option<PlayerId>) -> bool {
        let Some(guest) = guest else { return true };
        let serves = self.fuel >= limits::GUEST_FUEL_LEFT && self.debts.allow(guest);
        if !serves && !std::mem::replace(&mut self.crowded, true) {
            let id = self.me().id();
            log::warn!(
                target: "voxelcraft::mods",
                "guests do more at once than mod {id} has fuel for; some of it is refused or told to it later"
            );
        }
        serves
    }
}

enum State {
    On(Box<Instance>),
    /// Its data is still saved with the world.
    Off(Box<Me>),
}

impl Slot {
    fn me(&self) -> &Me {
        match &self.state {
            State::On(i) => i.me(),
            State::Off(me) => me,
        }
    }

    fn me_mut(&mut self) -> &mut Me {
        match &mut self.state {
            State::On(i) => i.me_mut(),
            State::Off(me) => me,
        }
    }

    fn is_on(&self) -> bool {
        matches!(self.state, State::On(_))
    }

    /// Ends the code and keeps the data.
    fn off(self) -> Slot {
        match self.state {
            State::On(instance) => {
                let mut me = instance.into_me();
                me.quiet();
                Slot::new(State::Off(Box::new(me)), 0)
            }
            State::Off(_) => self,
        }
    }
}

impl Running {
    /// Runs one event in one mod. A mod that fails is stopped.
    fn event(&mut self, at: usize, text: &str, game: Option<Access>, env: &Env) -> Result<Option<Value>, String> {
        let Some(slot) = self.slots.get_mut(at) else { return Ok(None) };
        let State::On(instance) = &mut slot.state else { return Ok(None) };
        let start = Instant::now();
        let done = instance.event(text.as_bytes(), game, env, &mut slot.fuel);
        slot.spent += start.elapsed();
        if let Err(reason) = &done {
            self.stop(at, reason);
        }
        done
    }

    /// [`Running::event`] for something `guest` did, who pays for it.
    fn event_of(
        &mut self,
        guest: Option<PlayerId>,
        at: usize,
        text: &str,
        game: Option<Access>,
        env: &Env,
    ) -> Result<Option<Value>, String> {
        let had = self.slots.get(at).map_or(0, |s| s.fuel);
        let done = self.event(at, text, game, env);
        if let Some(guest) = guest
            && let Some(slot) = self.slots.get_mut(at).filter(|s| s.is_on())
        {
            slot.debts.add(guest, had.saturating_sub(slot.fuel));
        }
        done
    }

    fn stop(&mut self, at: usize, reason: &str) {
        if self.slots.get(at).is_some_and(Slot::is_on) {
            let slot = self.slots.remove(at);
            self.slots.insert(at, slot.off());
            self.note(at, reason);
        }
    }

    /// Every [`limits::SLOW_TICKS`], says in the log which mods slow the
    /// game, if they do.
    fn report_time(&mut self) {
        self.timed += 1;
        if self.timed < limits::SLOW_TICKS {
            return;
        }
        let ticks = f64::from(std::mem::take(&mut self.timed));
        let mut each: Vec<(f64, &str)> = Vec::with_capacity(self.slots.len());
        for slot in &mut self.slots {
            let spent = std::mem::take(&mut slot.spent);
            each.push((spent.as_secs_f64() * 1000.0 / ticks, slot.me().id()));
        }
        let all: f64 = each.iter().map(|(ms, _)| ms).sum();
        if all > limits::SLOW_MILLIS {
            each.sort_by(|a, b| b.0.total_cmp(&a.0));
            let list: Vec<String> = each.iter().take(5).map(|(ms, id)| format!("{id} {ms:.1} ms")).collect();
            log::warn!(target: "voxelcraft::mods", "mods take {all:.0} ms of each tick: {}", list.join(", "));
        }
    }

    /// Tells the log now and the player soon.
    fn note(&mut self, at: usize, reason: &str) {
        let Some(slot) = self.slots.get(at) else { return };
        let m = slot.me().package().manifest();
        log::error!(target: "voxelcraft::mods", "mod {} {} was stopped: {reason}", m.id, m.version);
        self.stopped.push(Stopped { id: m.id.clone(), name: m.name.clone(), reason: reason.to_owned() });
    }
}

impl Shared {
    /// The mods, unless one of them is running now.
    fn running(&self) -> Option<MutexGuard<'_, Running>> {
        match self.running.try_lock() {
            Ok(running) => Some(running),
            Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tick(&self) -> u64 {
        self.tick.load(Ordering::Relaxed)
    }

    fn env(&self) -> Env<'_> {
        Env { world: &self.world, mods: &self.mods, tick: self.tick(), starting: false, local: &self.local }
    }

    /// Notes what the mods listen to and wait for after they ran.
    fn settle(&self, running: &mut Running) {
        let mut changed = false;
        for slot in &mut running.slots {
            changed |= std::mem::take(&mut slot.me_mut().subscriptions.changed);
        }
        if changed {
            let named = running.slots.iter().map(|s| (s.me().id(), &s.me().subscriptions));
            self.wanted.refresh(named);
        }
        let next = running.slots.iter().filter_map(|s| s.me().timers.next()).min();
        self.timer.store(next.unwrap_or(u64::MAX), Ordering::Relaxed);
    }

    fn push(&self, event: Event, to: Option<&str>, blocks: Option<[Block; 2]>, fields: Value) {
        let text = events::text(event, false, self.tick(), fields);
        let (to, guest) = (to.map(str::to_owned), self.guest());
        self.queue().push(Queued { event, to, text, blocks, guest, waiting: u64::MAX });
    }
}

impl Mods {
    pub fn none() -> Mods {
        Mods(None)
    }

    /// Starts the `side` half of every installed mod that has one, in load
    /// order, and runs their `vc_init`. The game can't be lent yet, so
    /// `vc_init` only sets the mod up; `server.start` comes when it can.
    pub fn start(installed: &Installed, side: Side, world: WorldInfo) -> Mods {
        let code = |m: &Arc<Mod>| -> Option<Code> {
            match side {
                Side::Server => m.server.clone(),
                Side::Client => m.client.clone(),
            }
        };
        let mods: Vec<Arc<Mod>> = installed.mods().iter().filter(|m| code(m).is_some()).cloned().collect();
        if mods.is_empty() {
            return Mods(None);
        }
        let mut shared = Shared {
            side,
            world,
            mods,
            wanted: Wanted::default(),
            tick: AtomicU64::new(0),
            timer: AtomicU64::new(u64::MAX),
            applying: AtomicBool::new(false),
            acting: AtomicU64::new(0),
            too_much: AtomicBool::new(false),
            names: Mutex::default(),
            queue: Mutex::default(),
            running: Mutex::default(),
            local: Default::default(),
        };
        let mut running = Running::default();
        let pool = Pool::default();
        for m in &shared.mods {
            let Some(code) = code(m) else { continue };
            let storage = match &shared.world.dir {
                Some(dir) => storage::Storage::open(dir, m.id()),
                None => Ok(storage::Storage::default()),
            };
            let (storage, refused) = match storage {
                Ok(storage) => (storage, None),
                // Its file is left as it is: an empty storage without a
                // file is never saved.
                Err(reason) => (storage::Storage::default(), Some(reason)),
            };
            let me = Me::new(m.clone(), side, storage, &shared.world);
            let started = match refused {
                Some(reason) => Err(Box::new((me, reason))),
                None => Instance::start(&code, me, &pool, &Env { starting: true, ..shared.env() }),
            };
            let (state, failed) = match started {
                Ok(instance) => (State::On(Box::new(instance)), None),
                Err(e) => {
                    let (mut me, reason) = *e;
                    me.quiet();
                    (State::Off(Box::new(me)), Some(reason))
                }
            };
            running.slots.push(Slot::new(state, limits::TICK_FUEL));
            if let Some(reason) = failed {
                running.note(running.slots.len() - 1, &reason);
            }
        }
        shared.settle(&mut running);
        if side == Side::Client {
            installed.remember_keys(running.slots.iter().filter(|s| s.is_on()).map(Slot::me));
        }
        shared.running = Mutex::new(running);
        Mods(Some(Arc::new(shared)))
    }

    /// Whether any mod has code here, running or stopped.
    #[inline]
    pub fn is_on(&self) -> bool {
        self.0.is_some()
    }

    pub fn side(&self) -> Option<Side> {
        self.0.as_ref().map(|s| s.side)
    }

    /// The one check in front of every after event: whether a mod listens.
    #[inline]
    pub fn wants(&self, event: Event) -> bool {
        self.0.as_ref().is_some_and(|s| s.wanted.after(event))
    }

    /// Whether a mod listens to an event's before form.
    #[inline]
    pub fn wants_before(&self, event: Event) -> bool {
        self.0.as_ref().is_some_and(|s| s.wanted.before(event))
    }

    /// Queues an after event for the mods that subscribed. `fields` is only
    /// run when there is one, and returns a JSON object; `event` and `tick`
    /// are added. Works from anywhere, also while a mod runs.
    #[inline]
    pub fn post(&self, event: Event, fields: impl FnOnce() -> Value) {
        if let Some(s) = &self.0
            && s.wanted.after(event)
        {
            s.push(event, None, None, fields());
        }
    }

    /// Queues an event for one mod, subscribed or not.
    pub fn post_to(&self, event: Event, id: &str, fields: impl FnOnce() -> Value) {
        if let Some(s) = &self.0
            && s.mods.iter().any(|m| m.id() == id)
        {
            s.push(event, Some(id), None, fields());
        }
    }

    /// Whether the mod `id` has code here, running or stopped.
    pub fn has(&self, id: &str) -> bool {
        self.0.as_ref().is_some_and(|s| s.mods.iter().any(|m| m.id() == id))
    }

    /// Queues a `message` from a mod's other half ([`ops::net`]) and says
    /// whether there was room. It never takes the room of the game's own
    /// events.
    pub fn post_message(&self, id: &str, fields: impl FnOnce() -> Value) -> bool {
        let room = self.0.as_ref().is_some_and(|s| {
            let queue = s.queue();
            !queue.half_full() && queue.room_for(s.guest(), 0)
        });
        if room {
            self.post_to(Event::Message, id, fields);
        }
        room
    }

    /// Queues what happened to a mod's own block, for that mod alone and
    /// only if it subscribed.
    #[inline]
    pub fn post_own(&self, event: Event, level: Dimension, pos: IVec3, block: Block) {
        if self.wants(event) {
            self.post_own_now(event, level, pos, block);
        }
    }

    fn post_own_now(&self, event: Event, level: Dimension, pos: IVec3, block: Block) {
        let Some(s) = &self.0 else { return };
        let Some(id) = content::block_type(block).and_then(|t| t.id.split(':').next()) else { return };
        if s.wanted.by(id, event) {
            let fields = json!({
                "level": events::level_name(level),
                "pos": events::pos_json(pos),
                "block": events::block_json(block),
            });
            s.push(event, Some(id), None, fields);
        }
    }

    /// Queues `block.changed` for the mods that watch either block.
    #[inline]
    pub fn block_changed(&self, level: Dimension, pos: IVec3, from: Block, to: Block) {
        if let Some(s) = &self.0
            && s.wanted.after(Event::BlockChanged)
            && (s.wanted.block(from) || s.wanted.block(to))
        {
            let fields = json!({
                "level": events::level_name(level),
                "pos": events::pos_json(pos),
                "from": events::block_json(from),
                "to": events::block_json(to),
            });
            s.push(Event::BlockChanged, None, Some([from, to]), fields);
        }
    }

    /// Asks the mods about something that is about to happen. True means
    /// one of them cancelled it; the rest aren't asked. The mods don't get
    /// the game. What a mod's own operation does isn't asked about. What a
    /// guest does who does too much is cancelled without asking
    /// ([`guests`]).
    #[inline]
    #[must_use = "a cancelled event must not happen"]
    pub fn ask(&self, event: Event, fields: impl FnOnce() -> Value) -> bool {
        self.wants_before(event) && self.ask_now(event, fields())
    }

    /// While this is on nothing is asked: what the mods did is being
    /// applied, after they ran. Returns whether it was on.
    pub fn set_applying(&self, on: bool) -> bool {
        self.0.as_ref().is_some_and(|s| s.applying.swap(on, Ordering::Relaxed))
    }

    fn ask_now(&self, event: Event, fields: Value) -> bool {
        let Some(s) = &self.0 else { return false };
        if s.applying.load(Ordering::Relaxed) {
            return false;
        }
        let Some(mut running) = s.running() else { return false };
        let guest = s.guest();
        let hears = |slot: &Slot| slot.is_on() && slot.me().subscriptions.before.has(event);
        let served = running.slots.iter_mut().filter(|slot| hears(slot)).all(|slot| slot.serves(guest));
        s.too_much.store(!served, Ordering::Relaxed);
        if !served {
            return true;
        }
        let text = events::text(event, true, s.tick(), fields);
        let mut cancelled = false;
        for at in 0..running.slots.len() {
            if !hears(&running.slots[at]) {
                continue;
            }
            if let Ok(Some(answer)) = running.event_of(guest, at, &text, None, &s.env())
                && answer["cancel"] == Value::Bool(true)
            {
                cancelled = true;
                break;
            }
        }
        s.settle(&mut running);
        cancelled
    }

    /// Hands one mod an event at once, subscribed or not, and returns its
    /// answer. An error means the mod isn't running, is busy (it asked for
    /// this itself) or was stopped by it.
    pub fn call(&self, id: &str, event: Event, fields: Value, game: Option<Access>) -> Result<Option<Value>, String> {
        let s = self.0.as_ref().ok_or("no mods are running")?;
        let mut running = s.running().ok_or("a mod is running already")?;
        let at = running.slots.iter().position(|s| s.is_on() && s.me().id() == id).ok_or("the mod isn't running")?;
        let text = events::text(event, false, s.tick(), fields);
        let answer = running.event(at, &text, game, &s.env());
        s.settle(&mut running);
        answer
    }

    /// Starts a tick: the mods get some fuel back and timers move on.
    pub fn begin_tick(&self) {
        let Some(s) = &self.0 else { return };
        s.tick.fetch_add(1, Ordering::Relaxed);
        let Some(mut running) = s.running() else { return };
        for slot in &mut running.slots {
            slot.fuel = (slot.fuel + limits::TICK_REFILL).min(limits::TICK_FUEL);
            slot.debts.repay();
            slot.me_mut().begin_tick();
        }
        running.report_time();
    }

    /// All the fuel a mod can have, for a game that stands still but still
    /// delivers events (a paused server that players talk on, a world that
    /// closes).
    pub fn refill(&self) {
        let Some(mut running) = self.0.as_ref().and_then(|s| s.running()) else { return };
        for slot in &mut running.slots {
            slot.fuel = limits::TICK_FUEL;
            slot.debts.repay();
            slot.me_mut().begin_tick();
        }
    }

    /// Takes fuel for something a mod asked for whose price is only known
    /// after its event, and says whether it had enough: at most half of what
    /// is left, so that this alone never leaves it none for its next event.
    pub fn pay(&self, id: &str, fuel: u64, what: &str) -> bool {
        let Some(mut running) = self.0.as_ref().and_then(|s| s.running()) else { return false };
        let Some(slot) = running.slots.iter_mut().find(|s| s.is_on() && s.me().id() == id) else { return false };
        let enough = fuel <= slot.fuel / 2;
        if enough {
            slot.fuel -= fuel;
        } else if !std::mem::replace(&mut slot.broke, true) {
            log::warn!(target: "voxelcraft::mods", "mod {id} is low on fuel; {what} it asked for was left out");
        }
        enough
    }

    /// Whether [`Mods::deliver`] has anything to do, so the game is only
    /// lent when it is needed.
    pub fn pending(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.timer.load(Ordering::Relaxed) <= s.tick() || !s.queue().is_empty())
    }

    /// Delivers what is queued now, in order, then the timers that are due.
    /// What this causes waits for the next time, so it always ends, and so
    /// does what a guest did who does too much ([`guests`]).
    pub fn deliver(&self, mut game: Option<Access>) {
        let Some(s) = &self.0 else { return };
        let Some(mut running) = s.running() else { return };
        let batch = s.queue().take();
        let env = s.env();
        let mut late = Vec::new();
        for mut queued in batch {
            let waiting = std::mem::take(&mut queued.waiting);
            for at in 0..running.slots.len() {
                // There are at most 64.
                let bit = 1 << (at % limits::MODS);
                if waiting & bit == 0 || !running.slots[at].is_on() {
                    continue;
                }
                let me = running.slots[at].me();
                let hears = match (&queued.to, &queued.blocks) {
                    (Some(id), _) => me.id() == id,
                    (None, blocks) => {
                        me.subscriptions.after.has(queued.event)
                            && blocks.is_none_or(|b| b.iter().any(|b| me.subscriptions.watches(*b)))
                    }
                };
                if !hears {
                    continue;
                }
                let slot = &mut running.slots[at];
                let served = slot.serves(queued.guest);
                // Others send messages, so they can't use up a mod's fuel.
                if queued.event == Event::Message && (!served || slot.fuel < limits::NET_FUEL_LEFT) {
                    if !std::mem::replace(&mut slot.starved, true) {
                        let id = slot.me().id();
                        log::warn!(target: "voxelcraft::mods", "mod {id} is low on fuel; messages to it are dropped");
                    }
                    continue;
                }
                if !served {
                    queued.waiting |= bit;
                    continue;
                }
                let game = game.as_mut().map(Access::lend);
                let _ = running.event_of(queued.guest, at, &queued.text, game, &env);
            }
            if queued.waiting != 0 {
                late.push(queued);
            }
        }
        s.queue().put_back(late);
        for at in 0..running.slots.len() {
            // Bounded: a timer never comes due again in the tick it fired.
            while let Some((id, data)) = running.slots[at].me_mut().timers.take_due(env.tick) {
                let text = events::text(Event::Timer, false, env.tick, json!({"id": id, "data": data}));
                let _ = running.event(at, &text, game.as_mut().map(Access::lend), &env);
            }
        }
        s.settle(&mut running);
    }

    /// Shows client code the players of this window as they are now, before
    /// it is handed anything ([`ops::client`]).
    pub fn show(&self, scene: ops::client::Scene) {
        if let Some(s) = &self.0 {
            s.local.show(scene);
        }
    }

    /// The mods stopped since the last time, to tell the player.
    pub fn take_stopped(&self) -> Vec<Stopped> {
        self.0.as_ref().and_then(|s| s.running()).map(|mut r| std::mem::take(&mut r.stopped)).unwrap_or_default()
    }

    /// Whether the mod's code is running here.
    pub fn is_running(&self, id: &str) -> bool {
        let running = self.0.as_ref().and_then(|s| s.running());
        running.is_some_and(|r| r.slots.iter().any(|s| s.is_on() && s.me().id() == id))
    }

    /// Stops a mod for this session.
    pub fn stop(&self, id: &str, reason: &str) {
        let Some(s) = &self.0 else { return };
        let Some(mut running) = s.running() else { return };
        if let Some(at) = running.slots.iter().position(|s| s.me().id() == id) {
            running.stop(at, reason);
            s.settle(&mut running);
        }
    }

    /// Reads or changes what is kept for a running mod, such as its
    /// [`Extensions`]. `None` when it isn't running, or busy.
    pub fn with_me<R>(&self, id: &str, f: impl FnOnce(&mut Me) -> R) -> Option<R> {
        let mut running = self.0.as_ref()?.running()?;
        let slot = running.slots.iter_mut().find(|s| s.is_on() && s.me().id() == id)?;
        Some(f(slot.me_mut()))
    }

    /// [`Mods::with_me`] for every running mod, in load order.
    pub fn each_me(&self, mut f: impl FnMut(&mut Me)) {
        let Some(mut running) = self.0.as_ref().and_then(|s| s.running()) else { return };
        for slot in running.slots.iter_mut().filter(|s| s.is_on()) {
            f(slot.me_mut());
        }
    }

    /// The data that changed since it was last saved, of stopped mods too.
    pub fn save(&self) -> Save {
        let Some(running) = self.0.as_ref().and_then(|s| s.running()) else { return Save::default() };
        Save(running.slots.iter().filter_map(|s| s.me().storage.unsaved()).collect())
    }

    /// Ends the mods' code, when the world closes. Their data stays for one
    /// last [`Mods::save`].
    pub fn close(&self) {
        let Some(s) = &self.0 else { return };
        let Some(mut running) = s.running() else { return };
        running.slots = std::mem::take(&mut running.slots).into_iter().map(Slot::off).collect();
        s.settle(&mut running);
        s.queue().take();
    }
}

#[cfg(test)]
pub(crate) mod tests;
