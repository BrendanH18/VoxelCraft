//! What the game calls: the mod's start, its events and their handlers.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Display;

use serde_json::{Value, json};

use crate::command::{self, Command};
use crate::event::{After, Before, BlockChanged, Event, EventType, name};
use crate::game::Side;
use crate::{Result, call_as, game, raw};

/// What a handler of a before event says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    /// Let it happen.
    #[default]
    Allow,
    /// It doesn't happen.
    Cancel,
}

/// What a handler may return: `T` itself, or a `Result` of it. An error is
/// written to the log.
#[diagnostic::on_unimplemented(
    message = "a handler can't return `{Self}`",
    label = "a handler of an event returns nothing or a `Result`; one of a before event an `Answer` or a `Result<Answer>`"
)]
pub trait Outcome<T> {
    #[doc(hidden)]
    fn result(self) -> Result<T, String>;
}

impl Outcome<()> for () {
    fn result(self) -> Result<(), String> {
        Ok(())
    }
}

impl Outcome<Answer> for Answer {
    fn result(self) -> Result<Answer, String> {
        Ok(self)
    }
}

impl<E: Display> Outcome<()> for Result<(), E> {
    fn result(self) -> Result<(), String> {
        self.map_err(|e| e.to_string())
    }
}

impl<E: Display> Outcome<Answer> for Result<Answer, E> {
    fn result(self) -> Result<Answer, String> {
        self.map_err(|e| e.to_string())
    }
}

type Run<S> = Box<dyn FnMut(&mut S, &[u8]) -> Result<Answer, String>>;

/// The functions of a mod that events go to. `S` is what the mod keeps in
/// memory, handed to each of them.
///
/// The mod is subscribed to everything named here, and its commands are there,
/// once its start function has returned. Handlers of one event run in the order they were given.
///
/// ```
/// use voxelcraft_mod::event::{Chat, PlayerJoin, PlayerLeave};
/// use voxelcraft_mod::{Answer, Handlers, Result};
///
/// #[derive(Default)]
/// struct Hall {
///     inside: u32,
/// }
///
/// fn start(on: &mut Handlers<Hall>) -> Result<Hall> {
///     on.event(Hall::joined);
///     on.event(|hall, _: PlayerLeave| hall.inside -= 1);
///     on.before(|_, e: &Chat| if e.text.len() > 100 { Answer::Cancel } else { Answer::Allow });
///     Ok(Hall::default())
/// }
///
/// impl Hall {
///     fn joined(&mut self, _: PlayerJoin) {
///         self.inside += 1;
///     }
/// }
/// # voxelcraft_mod::testing::Game::server(start);
/// ```
pub struct Handlers<S = ()> {
    each: Vec<(String, Run<S>)>,
    blocks: BTreeSet<String>,
    commands: Vec<Command<S>>,
    rest: Option<Run<S>>,
}

impl<S: 'static> Handlers<S> {
    fn new() -> Handlers<S> {
        Handlers { each: Vec::new(), blocks: BTreeSet::new(), commands: Vec::new(), rest: None }
    }

    fn add(&mut self, name: String, run: impl FnMut(&mut S, &[u8]) -> Result<Answer, String> + 'static) {
        self.each.push((name, Box::new(run)));
    }

    /// Runs `handler` after each event of its parameter's type.
    pub fn event<E: After, R: Outcome<()>>(&mut self, mut handler: impl FnMut(&mut S, E) -> R + 'static) {
        self.add(E::NAME.into(), move |s, json| handler(s, read(json)?).result().map(|()| Answer::Allow));
    }

    /// Asks `handler` before the event happens. The first handler that
    /// answers [`Answer::Cancel`] ends it.
    ///
    /// The game is in the middle of something then, so the handler can use
    /// its own memory, [`storage`](crate::storage), [`timer`](crate::timer),
    /// the log and random numbers, and every other operation is an error.
    ///
    /// Keep it cheap: what a guest does is refused without asking the mod
    /// once they have it use too much fuel at a time.
    pub fn before<E: Before, R: Outcome<Answer>>(&mut self, mut handler: impl FnMut(&mut S, &E) -> R + 'static) {
        self.add(format!("before.{}", E::NAME), move |s, json| handler(s, &read(json)?).result());
    }

    /// Runs `handler` when one of `blocks` comes or goes, whatever the cause.
    ///
    /// ```
    /// # use voxelcraft_mod::{Handlers, Result, info};
    /// fn start(on: &mut Handlers) -> Result {
    ///     on.block_changed(["minecraft:diamond_ore"], |_, e| info!("{} became {} at {:?}", e.from, e.to, e.pos));
    ///     Ok(())
    /// }
    /// ```
    pub fn block_changed<R: Outcome<()>>(
        &mut self,
        blocks: impl IntoIterator<Item = impl Into<String>>,
        mut handler: impl FnMut(&mut S, BlockChanged) -> R + 'static,
    ) {
        let full = |id: String| if id.contains(':') { id } else { format!("minecraft:{id}") };
        let mine: BTreeSet<String> = blocks.into_iter().map(|b| full(b.into())).collect();
        self.blocks.extend(mine.iter().cloned());
        self.add(BlockChanged::NAME.into(), move |s, json| {
            let e: BlockChanged = read(json)?;
            // The game sends what any of the mod's handlers watches.
            if mine.contains(&e.from.id) || mine.contains(&e.to.id) {
                handler(s, e).result()?;
            }
            Ok(Answer::Allow)
        });
    }

    /// Adds the command `/<name>`, which players type like any of the game's.
    /// What is returned says how it is written and what it runs; the module
    /// [`command`] has all about it.
    ///
    /// ```
    /// use voxelcraft_mod::command::{Caller, player};
    /// use voxelcraft_mod::{Handlers, Result, Uuid, Vec3, entity};
    ///
    /// fn start(on: &mut Handlers) -> Result {
    ///     on.command("boost").description("Throws someone into the air").run(player("who"), boost);
    ///     Ok(())
    /// }
    ///
    /// fn boost(_: &mut (), _: Caller, who: Uuid) -> Result<&'static str> {
    ///     entity::add_velocity(who, Vec3::new(0.0, 1.5, 0.0))?;
    ///     Ok("Up they go")
    /// }
    /// # voxelcraft_mod::testing::Game::server(start);
    /// ```
    pub fn command(&mut self, name: &str) -> &mut Command<S> {
        let at = self.commands.len();
        self.commands.push(Command::new(name));
        &mut self.commands[at]
    }

    /// Runs `handler` after an event by its name, for one that has no type in
    /// [`event`](crate::event), such as one of a later game.
    ///
    /// ```
    /// # use voxelcraft_mod::{Handlers, Result, info};
    /// fn start(on: &mut Handlers) -> Result {
    ///     on.named("tick", |_, e| info!("tick {}", e["tick"]));
    ///     Ok(())
    /// }
    /// ```
    pub fn named<R: Outcome<()>>(&mut self, name: &str, mut handler: impl FnMut(&mut S, Value) -> R + 'static) {
        self.add(name.into(), move |s, json| handler(s, read(json)?).result().map(|()| Answer::Allow));
    }

    /// [`Handlers::before`] by name. `name` is the event's, without
    /// `before.`.
    pub fn before_named<R: Outcome<Answer>>(
        &mut self,
        name: &str,
        mut handler: impl FnMut(&mut S, &Value) -> R + 'static,
    ) {
        self.add(format!("before.{name}"), move |s, json| handler(s, &read(json)?).result());
    }

    /// Runs `handler` for every event no other handler is for: one function
    /// with a `match`, for those who like that better. It subscribes to
    /// nothing by itself.
    ///
    /// ```
    /// # use voxelcraft_mod::{Handlers, Result, info};
    /// use voxelcraft_mod::event::{self, Event};
    ///
    /// fn start(on: &mut Handlers) -> Result {
    ///     event::subscribe(&["player.join", "player.leave"])?;
    ///     on.rest(|_, e| match e {
    ///         Event::PlayerJoin(e) => info!("hello {}", e.name),
    ///         Event::PlayerLeave(e) => info!("goodbye {}", e.name),
    ///         _ => {}
    ///     });
    ///     Ok(())
    /// }
    /// ```
    pub fn rest<R: Outcome<()>>(&mut self, mut handler: impl FnMut(&mut S, Event) -> R + 'static) {
        let run = move |s: &mut S, json: &[u8]| {
            handler(s, Event::read(json).map_err(|e| e.to_string())?).result().map(|()| Answer::Allow)
        };
        self.rest = Some(Box::new(run));
    }

    fn subscribe(&self) -> Result {
        let events: BTreeSet<&str> = self.each.iter().map(|(name, _)| name.as_str()).collect();
        if events.is_empty() {
            return Ok(());
        }
        let mut args = json!({"events": events});
        if !self.blocks.is_empty() {
            args["blocks"] = json!(self.blocks);
        }
        call_as("events.subscribe", args)
    }

    /// Runs what an event is for, and gives the answer to it, if there is one.
    fn run(&mut self, state: &mut S, json: &[u8]) -> Option<Vec<u8>> {
        let name = match name(json) {
            Ok(name) => name,
            Err(e) => {
                crate::error!("an event couldn't be read: {e}");
                return None;
            }
        };
        if name == "command.called"
            && let Some(answer) = command::called(&mut self.commands, state, json)
        {
            return Some(answer);
        }
        (self.hear(&name, state, json) == Answer::Cancel).then(|| br#"{"cancel":true}"#.to_vec())
    }

    fn hear(&mut self, name: &str, state: &mut S, json: &[u8]) -> Answer {
        let mut found = false;
        for (_, run) in self.each.iter_mut().filter(|(n, _)| *n == name) {
            found = true;
            if report(name, run(state, json)) == Answer::Cancel {
                return Answer::Cancel;
            }
        }
        match &mut self.rest {
            Some(run) if !found => report(name, run(state, json)),
            _ => Answer::Allow,
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(json: &[u8]) -> Result<T, String> {
    serde_json::from_slice(json).map_err(|e| format!("the event has another form than expected: {e}"))
}

fn report(name: &str, outcome: Result<Answer, String>) -> Answer {
    outcome.unwrap_or_else(|e| {
        crate::error!("{name}: {e}");
        Answer::Allow
    })
}

/// The mod, once it has started: takes an event and gives its answer.
type Running = Box<dyn FnMut(&[u8]) -> Option<Vec<u8>>>;

thread_local! {
    static MOD: RefCell<Option<Running>> = const { RefCell::new(None) };
}

/// A half's start function.
pub type Start<S> = fn(&mut Handlers<S>) -> Result<S>;

/// Starts the half this code runs as.
pub fn halves<A: 'static, B: 'static>(server: Start<A>, client: Start<B>) {
    match side() {
        Side::Server => start(server),
        Side::Client => start(client),
    }
}

/// Starts code that is one half only.
pub fn only<S: 'static>(half: Side, run: Start<S>) {
    if side() != half {
        let half = if half == Side::Server { "client" } else { "server" };
        stop(&format!("this code has no {half} half; take \"{half}\" out of mod.json"));
    }
    start(run);
}

fn side() -> Side {
    #[cfg(target_arch = "wasm32")]
    std::panic::set_hook(Box::new(|info| {
        // Two lines, where the log's are one.
        crate::log(crate::Log::Error, &info.to_string().replace(":\n", ": "));
    }));
    game::side().unwrap_or_else(|e| stop(&e.to_string()))
}

/// Has the game stop the mod, with the reason in its log. It is no panic,
/// whose place in this file would tell the mod's author nothing.
fn stop(why: &str) -> ! {
    #[cfg(target_arch = "wasm32")]
    {
        crate::log(crate::Log::Error, why);
        std::process::abort()
    }
    #[cfg(not(target_arch = "wasm32"))]
    panic!("{why}")
}

/// Runs a start function, subscribes to what it wants to hear and adds its
/// commands.
pub fn start<S: 'static>(run: Start<S>) {
    let mut on = Handlers::new();
    let started = run(&mut on).and_then(|state| {
        on.subscribe()?;
        on.commands.iter().try_for_each(Command::register)?;
        Ok(state)
    });
    let mut state = started.unwrap_or_else(|e| stop(&format!("the mod can't start: {e}")));
    MOD.set(Some(Box::new(move |json| on.run(&mut state, json))));
}

/// Hands the mod the event of `len` bytes that the game has ready.
pub fn event(len: usize) {
    let json = raw::pending(len);
    let answer = MOD.with_borrow_mut(|m| m.as_mut().and_then(|run| run(&json)));
    if let Some(answer) = answer {
        raw::answer(&answer);
    }
}

/// Names the function each half of the mod starts with, and makes the
/// functions the game calls. Once in a mod, outside of any function.
///
/// A start function takes the mod's [`Handlers`](crate::Handlers) and returns
/// what the mod keeps in memory. It runs before the world is there: it can
/// read [`storage`](crate::storage) and set timers, and everything about the
/// world waits for [`ServerStart`](crate::event::ServerStart). If it fails,
/// the mod is stopped.
///
/// ```
/// # mod one {
/// use voxelcraft_mod::{Handlers, Result, entry};
///
/// entry!(server = start);
///
/// fn start(on: &mut Handlers) -> Result {
///     Ok(())
/// }
/// # }
/// ```
///
/// One module can be both halves. `mod.json` then names the same file as
/// `server` and as `client`:
///
/// ```
/// # mod two {
/// # use voxelcraft_mod::{Handlers, Result, entry};
/// entry!(server = server, client = client);
///
/// fn server(on: &mut Handlers) -> Result {
///     Ok(())
/// }
///
/// fn client(on: &mut Handlers) -> Result {
///     Ok(())
/// }
/// # }
/// ```
#[macro_export]
macro_rules! entry {
    (server = $server:expr $(,)?) => {
        $crate::entry!(@exports $crate::run::only($crate::game::Side::Server, $server));
    };
    (client = $client:expr $(,)?) => {
        $crate::entry!(@exports $crate::run::only($crate::game::Side::Client, $client));
    };
    (server = $server:expr, client = $client:expr $(,)?) => {
        $crate::entry!(@exports $crate::run::halves($server, $client));
    };
    (@exports $start:expr) => {
        const _: () = {
            #[unsafe(no_mangle)]
            extern "C" fn vc_api() -> i32 {
                $crate::API
            }

            #[unsafe(no_mangle)]
            extern "C" fn vc_init() {
                $start
            }

            #[unsafe(no_mangle)]
            extern "C" fn vc_event(len: usize) {
                $crate::run::event(len)
            }
        };
    };
}
