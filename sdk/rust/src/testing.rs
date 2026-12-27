//! Runs a mod in an ordinary `cargo test`, without the game: a small fake
//! game that keeps what the mod stores, sends and logs. Not part of a mod
//! built for WebAssembly.
//!
//! It knows the operations of [`storage`](crate::storage),
//! [`timer`](crate::timer), [`net`](crate::net) and
//! [`event`](crate::event), and [`game::side`](crate::game::side), and runs
//! the mod's commands ([`Game::run_command`]). It takes what is shown to
//! players, and one with full health is at the window
//! ([`client::player`](crate::client::player),
//! [`screen::info`](crate::screen::info)). For anything else the test says
//! what it returns ([`Game::reply`]).
//!
//! ```
//! use voxelcraft_mod::event::ServerStart;
//! use voxelcraft_mod::testing::Game;
//! use voxelcraft_mod::{Handlers, Result, game, info, json};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     on.event(|_, _: ServerStart| -> Result {
//!         info!("day {}", game::time()?.day);
//!         Ok(())
//!     });
//!     Ok(())
//! }
//!
//! let mut game = Game::new();
//! game.reply("game.time", |_| Ok(json!({"time": 0, "day": 3, "game_time": 72_000})));
//! game.start_server(start);
//! game.send(json!({"event": "server.start"}));
//! assert_eq!(game.log(), ["day 3"]);
//! ```

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::command;
use crate::game::Side;
use crate::run::{self, Start};
use crate::{Answer, BlockPos, Level, Log, State, Uuid};

type Reply = Rc<dyn Fn(&Value) -> Result<Value, String>>;

#[derive(Default)]
struct Fake {
    client: bool,
    /// The event or reply `read` hands over.
    pending: Vec<u8>,
    answer: Value,
    log: Vec<(Log, String)>,
    stored: BTreeMap<String, Value>,
    timers: Vec<Timer>,
    made: u32,
    /// The menus and dialogs that were shown.
    shown: u32,
    tick: u64,
    subscribed: BTreeSet<String>,
    sent: Vec<Value>,
    calls: Vec<Value>,
    replies: BTreeMap<String, Reply>,
    blocks: BTreeMap<(i32, [i32; 3]), i32>,
    random: u64,
}

#[derive(Clone)]
struct Timer {
    id: u32,
    due: u64,
    every: Option<u64>,
    data: Value,
}

thread_local! {
    static FAKE: RefCell<Fake> = RefCell::default();
}

fn with<R>(f: impl FnOnce(&mut Fake) -> R) -> R {
    FAKE.with_borrow_mut(f)
}

/// The player at the window: the UUID the game has for "Tester".
const TESTER: &str = "f3d28cb0-7225-3cb1-baeb-2dadd2be89ae";

/// The events that come without a subscription.
const UNASKED: [&str; 8] = [
    "timer",
    "message",
    "command.called",
    "menu.clicked",
    "menu.closed",
    "dialog.answered",
    "key.pressed",
    "key.released",
];

/// A game with one mod in it. There is one in each thread, and `cargo test`
/// gives each test a thread, so tests don't see each other's.
pub struct Game {
    /// It stays in its thread.
    here: PhantomData<Rc<()>>,
}

impl Default for Game {
    fn default() -> Game {
        Game::new()
    }
}

impl Game {
    /// An empty game, in which no mod runs yet.
    pub fn new() -> Game {
        FAKE.set(Fake::default());
        Game { here: PhantomData }
    }

    /// An empty game that runs a mod's server half.
    pub fn server<S: 'static>(start: Start<S>) -> Game {
        let mut game = Game::new();
        game.start_server(start);
        game
    }

    /// An empty game that runs a mod's client half.
    pub fn client<S: 'static>(start: Start<S>) -> Game {
        let mut game = Game::new();
        game.start_client(start);
        game
    }

    /// Starts a mod's server half, in place of what ran before. Calling it
    /// again is what closing and opening the world does: what the mod stored
    /// is still there, and its memory and timers aren't.
    pub fn start_server<S: 'static>(&mut self, start: Start<S>) {
        self.start(Side::Server, start);
    }

    /// Starts a mod's client half, in place of what ran before.
    pub fn start_client<S: 'static>(&mut self, start: Start<S>) {
        self.start(Side::Client, start);
    }

    fn start<S: 'static>(&mut self, side: Side, start: Start<S>) {
        with(|f| {
            f.client = side == Side::Client;
            f.timers.clear();
            f.subscribed.clear();
            f.tick = 0;
        });
        run::only(side, start);
    }

    /// What `op` returns from now on, in place of what this game would do.
    /// `reply` gets the arguments.
    pub fn reply(&mut self, op: &str, reply: impl Fn(&Value) -> Result<Value, String> + 'static) {
        with(|f| f.replies.insert(op.to_owned(), Rc::new(reply)));
    }

    /// What `op` returns from now on: what this game would return, with these
    /// fields changed.
    ///
    /// ```
    /// use voxelcraft_mod::testing::Game;
    /// use voxelcraft_mod::{client, json};
    ///
    /// let mut game = Game::new();
    /// game.reply_with("client.player", json!({"health": 3.0, "held": {"id": "minecraft:bread"}}));
    /// let me = client::player(0).unwrap();
    /// assert_eq!((me.health, me.max_health), (3.0, 20.0));
    /// ```
    pub fn reply_with(&mut self, op: &str, changes: Value) {
        let name = op.to_owned();
        self.reply(op, move |args| {
            let mut reply = with(|f| f.run(&name, args))?;
            for (key, value) in changes.as_object().into_iter().flatten() {
                reply[key] = value.clone();
            }
            Ok(reply)
        });
    }

    /// Hands the mod an event if it is subscribed to it, and returns its
    /// answer. A `timer`, a `message`, a command and what comes from the
    /// mod's own menus, dialogs and keys need no subscription. `tick` may be
    /// left out.
    pub fn send(&mut self, mut event: Value) -> Answer {
        let name = event["event"].as_str().expect("an event has a name").to_owned();
        let heard = with(|f| {
            if event.get("tick").is_none() {
                event["tick"] = f.tick.into();
            }
            f.pending = event.to_string().into_bytes();
            f.answer = Value::Null;
            f.subscribed.contains(&name) || UNASKED.contains(&&*name)
        });
        if heard {
            run::event(with(|f| f.pending.len()));
        }
        if with(|f| f.answer["cancel"] == true) { Answer::Cancel } else { Answer::Allow }
    }

    /// Runs one of the mod's commands as the game does once it has read the
    /// line, for a player or for the console, with every permission. `args`
    /// has the values by name, as `docs/mods.md` lists them, and `true` for
    /// each word of a [`sub`](command::Command::sub). Returns what the mod
    /// answered.
    ///
    /// ```
    /// use voxelcraft_mod::command::{Reply, int};
    /// use voxelcraft_mod::testing::Game;
    /// use voxelcraft_mod::{Handlers, Result, json};
    ///
    /// fn start(on: &mut Handlers) -> Result {
    ///     on.command("add").sub("two", int("to", ..), |_, _, n| format!("That is {}", n + 2));
    ///     Ok(())
    /// }
    ///
    /// let mut game = Game::server(start);
    /// let said = game.run_command("add", None, json!({"two": true, "to": 3}));
    /// assert_eq!(said, Ok(Reply::new().feedback("That is 5")));
    /// ```
    pub fn run_command(
        &mut self,
        name: &str,
        player: impl Into<Option<Uuid>>,
        args: Value,
    ) -> Result<command::Reply, String> {
        let mut event = json!({
            "event": "command.called", "command": name, "args": args, "permission": 4,
            "level": Level::Overworld, "pos": [0.0, 64.0, 0.0], "rotation": [0.0, 0.0],
        });
        if let Some(player) = player.into() {
            event["player"] = json!(player);
        }
        self.send(event);
        match with(|f| f.answer.take()) {
            Value::Null => panic!("the mod has no command {name:?}"),
            Value::Object(mut answer) if answer.contains_key("error") => {
                Err(answer["error"].take().as_str().expect("an error is text").to_owned())
            }
            answer => Ok(serde_json::from_value(answer).expect("the answer to a command")),
        }
    }

    /// Lets this many ticks pass, with their `tick` events and the mod's
    /// timers.
    pub fn ticks(&mut self, count: u32) {
        for _ in 0..count {
            let now = with(|f| {
                f.tick += 1;
                f.tick
            });
            self.send(json!({"event": "tick"}));
            let due: Vec<Timer> = with(|f| f.timers.iter().filter(|t| t.due <= now).cloned().collect());
            for timer in due {
                // An earlier one may have cancelled it.
                let runs = with(|f| {
                    let at = f.timers.iter().position(|t| t.id == timer.id)?;
                    match timer.every {
                        Some(every) => f.timers[at].due = now + every,
                        None => drop(f.timers.remove(at)),
                    }
                    Some(())
                });
                if runs.is_some() {
                    self.send(json!({"event": "timer", "id": timer.id, "data": timer.data}));
                }
            }
        }
    }

    /// Puts a value in the mod's storage.
    pub fn store(&mut self, key: &str, value: impl Into<Value>) {
        with(|f| f.stored.insert(key.to_owned(), value.into()));
    }

    /// What the mod has stored under `key`.
    pub fn stored(&self, key: &str) -> Option<Value> {
        with(|f| f.stored.get(key).cloned())
    }

    /// The lines the mod logged, of every level.
    pub fn log(&self) -> Vec<String> {
        with(|f| f.log.iter().map(|(_, line)| line.clone()).collect())
    }

    /// The errors and warnings the mod logged.
    pub fn trouble(&self) -> Vec<String> {
        with(|f| f.log.iter().filter(|(l, _)| *l <= Log::Warn).map(|(_, line)| line.clone()).collect())
    }

    /// What the mod sent to its other half since the last time: the arguments
    /// of `net.send`.
    pub fn take_sent(&mut self) -> Vec<Value> {
        with(|f| std::mem::take(&mut f.sent))
    }

    /// The operations the mod ran since the last time, as requests.
    pub fn take_calls(&mut self) -> Vec<Value> {
        with(|f| std::mem::take(&mut f.calls))
    }

    /// Loads a place, with a block in it.
    pub fn put_block(&mut self, level: Level, pos: BlockPos, state: State) {
        let number = level.number().expect("every level has a number here");
        with(|f| f.blocks.insert((number, pos.into()), i32::from(state.0)));
    }
}

impl Fake {
    fn run(&mut self, op: &str, args: &Value) -> Result<Value, String> {
        let key = || args["key"].as_str().map(str::to_owned).ok_or("\"key\" must be text");
        let names = || args["events"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned);
        Ok(match op {
            "events.subscribe" => {
                self.subscribed.extend(names());
                Value::Null
            }
            "events.unsubscribe" => {
                for name in names() {
                    self.subscribed.remove(&name);
                }
                Value::Null
            }
            "game.side" => if self.client { "client" } else { "server" }.into(),
            _ if op.starts_with("storage.") && self.client => {
                return Err(format!("\"{op}\" is only for server code"));
            }
            "storage.get" => self.stored.get(&key()?).cloned().unwrap_or_default(),
            "storage.set" => {
                self.stored.insert(key()?, args["value"].clone());
                Value::Null
            }
            "storage.delete" => self.stored.remove(&key()?).is_some().into(),
            "storage.keys" => {
                let prefix = args["prefix"].as_str().unwrap_or_default();
                self.stored.keys().filter(|k| k.starts_with(prefix)).cloned().collect()
            }
            "timer.after" | "timer.every" => {
                let ticks = args["ticks"].as_u64().filter(|n| *n > 0).ok_or("\"ticks\" must be 1 or more")?;
                self.made += 1;
                let every = (op == "timer.every").then_some(ticks);
                self.timers.push(Timer { id: self.made, due: self.tick + ticks, every, data: args["data"].clone() });
                self.made.into()
            }
            "timer.cancel" => {
                let before = self.timers.len();
                self.timers.retain(|t| args["id"] != t.id);
                (self.timers.len() < before).into()
            }
            "net.send" => {
                self.sent.push(args.clone());
                args["to"].as_array().map_or(1, Vec::len).into()
            }
            "net.has" => true.into(),
            "menu.show" if !args["menu"].is_null() => json!({"menu": args["menu"]}),
            "menu.show" | "dialog.show" => {
                self.shown += 1;
                json!({op.trim_end_matches(".show"): self.shown})
            }
            "player.message" | "player.actionbar" | "player.title" | "menu.close" | "dialog.close" => {
                args["players"].as_array().map_or(1, Vec::len).into()
            }
            // There is room for everything.
            "player.give" => json!({"given": args["count"], "dropped": 0, "left": 0}),
            "hud.set" | "key.register" => Value::Null,
            "hud.remove" | "hud.clear" => true.into(),
            "client.player" => json!({
                "seat": 0, "player": TESTER, "name": "Tester", "world": "Test", "guest": false, "fps": 60.0,
                "level": "minecraft:overworld", "game_mode": "survival", "health": 20.0, "max_health": 20.0,
                "absorption": 0.0, "food": 20, "armor": 0, "air": 300, "max_air": 300,
                "experience": {"level": 0, "progress": 0.0}, "selected": 0, "held": null, "offhand": null,
                "reduced": false, "pos": [0.5, 64.0, 0.5], "rotation": [0.0, 0.0], "biome": "minecraft:plains",
                "light": {"block": 0, "sky": 15}, "time": {"day": 0, "time": 6000},
                "target_block": null, "target_entity": null,
            }),
            "screen.info" => json!({
                "seat": 0, "width": 427.0, "height": 240.0, "scale": 2.0, "screen": null, "hud": true,
                "debug": false, "language": "en_us", "seats": [{"seat": 0, "player": TESTER, "name": "Tester"}],
            }),
            "command.register" => json!({"names": [args["name"]]}),
            _ => return Err(format!("the test's game has no \"{op}\"; give it one with Game::reply")),
        })
    }
}

/// The game's functions for [`crate::raw`].
pub(crate) mod raw {
    use super::*;

    pub fn call(request: &[u8]) -> Vec<u8> {
        let mut args: Value = serde_json::from_slice(request).expect("a request is JSON");
        with(|f| f.calls.push(args.clone()));
        let op = args["op"].take().as_str().expect("a request has an \"op\"").to_owned();
        args.as_object_mut().expect("a request is an object").remove("op");
        let reply = match with(|f| f.replies.get(&op).cloned()) {
            Some(reply) => reply(&args),
            None => with(|f| f.run(&op, &args)),
        };
        match reply {
            Ok(value) => json!({"ok": value}),
            Err(text) => json!({"error": text}),
        }
        .to_string()
        .into_bytes()
    }

    pub fn pending(len: usize) -> Vec<u8> {
        let bytes = with(|f| std::mem::take(&mut f.pending));
        assert_eq!(bytes.len(), len);
        bytes
    }

    pub fn answer(answer: &[u8]) {
        let answer = serde_json::from_slice(answer).expect("an answer is JSON");
        with(|f| f.answer = answer);
    }

    pub fn log(level: i32, line: &str) {
        let level = [Log::Error, Log::Warn, Log::Info, Log::Debug][level.clamp(0, 3) as usize];
        with(|f| f.log.push((level, line.to_owned())));
    }

    pub fn block_get(level: i32, pos: [i32; 3]) -> i32 {
        with(|f| f.blocks.get(&(level, pos)).copied().unwrap_or(-1))
    }

    pub fn block_set(level: i32, pos: [i32; 3], state: i32) -> i32 {
        with(|f| match f.blocks.get_mut(&(level, pos)) {
            Some(here) => i32::from(std::mem::replace(here, state) != state),
            None => -1,
        })
    }

    /// Every custom level there is a test for exists, and has its own number.
    pub fn level_number(id: &str) -> Option<i32> {
        static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
        let n = seen.iter().position(|s| s == id).unwrap_or_else(|| {
            seen.push(id.to_owned());
            seen.len() - 1
        });
        i32::try_from(Level::ALL.len() + n).ok()
    }

    /// The game's own generator, from a seed of 0.
    pub fn random() -> u64 {
        with(|f| {
            f.random = f.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = f.random;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        })
    }
}
