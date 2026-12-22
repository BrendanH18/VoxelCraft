//! Commands: the mod's own, which players type like any of the game's, and
//! [`run`], which runs one.
//!
//! [`Handlers::command`](crate::Handlers::command) adds a command while the
//! mod starts. Each way to write it has its arguments, made by the functions
//! here, and a function that gets their values. The game reads and checks
//! what is typed, suggests it, and lists the command in `/help`.
//!
//! ```
//! use voxelcraft_mod::command::{Caller, Permission, Reply, int, item, number, players};
//! use voxelcraft_mod::{Handlers, Item, Result, Uuid, entity, storage};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     // /heal <who> [<amount>]
//!     on.command("heal")
//!         .description("Heals players")
//!         .permission(Permission::Gamemasters)
//!         .run((players("who"), number("amount", 0.5..=1024.0).optional()), heal);
//!     // /shop, and /shop price <item> <gems>
//!     on.command("shop")
//!         .run((), |_, _, ()| "Welcome! Everything has its price.")
//!         .sub("price", (item("item"), int("gems", 1..=999)), set_price);
//!     Ok(())
//! }
//!
//! /// What is returned is what whoever typed it reads.
//! fn heal(_: &mut (), _: Caller, (who, amount): (Vec<Uuid>, Option<f64>)) -> Result<Reply> {
//!     for player in &who {
//!         entity::heal(*player, amount.unwrap_or(20.0))?;
//!     }
//!     Ok(Reply::new().result(who.len() as i32).feedback(format!("Healed {} players", who.len())))
//! }
//!
//! /// An error fails the command, and is read in red.
//! fn set_price(_: &mut (), by: Caller, (item, gems): (Item, i32)) -> Result<String> {
//!     if item.id == "minecraft:bedrock" {
//!         return Err("Bedrock isn't for sale".into());
//!     }
//!     storage::set(&item.id, &gems)?;
//!     Ok(format!("{} costs {gems} gems now", item.id))
//! }
//! # use voxelcraft_mod::{json, testing::Game};
//! # let mut game = Game::server(start);
//! # game.reply("entity.heal", |_| Ok(json!(20.0)));
//! # let healed = game.run_command("heal", None, json!({"who": [Uuid(1)]}));
//! # assert_eq!(healed, Ok(Reply::new().feedback("Healed 1 players")));
//! # let price = |id| json!({"price": true, "item": {"id": id, "count": 1}, "gems": 5});
//! # assert_eq!(
//! #     game.run_command("shop", None, price("minecraft:bread")),
//! #     Ok(Reply::new().feedback("minecraft:bread costs 5 gems now"))
//! # );
//! # assert_eq!(game.run_command("shop", None, price("minecraft:bedrock")), Err("Bedrock isn't for sale".into()));
//! # assert!(game.run_command("shop", None, json!({})).is_ok());
//! ```
//!
//! A command can be typed as `/<mod id>:<name>` too, and only so when the
//! game or another mod has one of the same name. It works in functions, in
//! command blocks and after `/execute`, but not while a mod is running, so
//! not from another command's function through [`run`]: what both need goes
//! into a function of your code.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::marker::PhantomData;
use std::ops::{RangeFrom, RangeFull, RangeInclusive, RangeToInclusive};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::call::request;
use crate::text::Text;
use crate::{Block, BlockPos, Error, Item, Level, Result, Rotation, Uuid, Vec3, call_as};

/// What someone may do, as `/op` gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum Permission {
    /// Level 0: every player.
    #[default]
    Everyone,
    /// Level 1.
    Moderators,
    /// Level 2: who may use cheats. Command blocks and functions have it.
    Gamemasters,
    /// Level 3.
    Admins,
    /// Level 4.
    Owners,
}

impl From<Permission> for u8 {
    fn from(p: Permission) -> u8 {
        p as u8
    }
}

impl TryFrom<u8> for Permission {
    type Error = Error;

    fn try_from(level: u8) -> Result<Permission> {
        use Permission::*;
        let all = [Everyone, Moderators, Gamemasters, Admins, Owners];
        all.get(usize::from(level)).copied().ok_or_else(|| Error::new(format!("there is no permission level {level}")))
    }
}

/// Who runs a command of the mod's, and where, as `/execute` may have
/// changed it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct Caller {
    /// The server's ticks since the world opened.
    pub tick: u64,
    /// The command, by the name it was added with.
    pub command: String,
    /// The player who runs it. `None` for an entity, the server's console, a
    /// command block and a function that nobody runs.
    #[serde(default)]
    pub player: Option<Uuid>,
    /// The entity that runs it, if it isn't a player.
    #[serde(default)]
    pub entity: Option<Uuid>,
    /// What they may do.
    pub permission: Permission,
    /// The level it runs in.
    pub level: Level,
    /// The place it runs at: a player's feet.
    pub pos: Vec3,
    /// Where they look.
    pub rotation: Rotation,
    /// The arguments given, by name.
    #[serde(default)]
    args: Map<String, Value>,
}

impl Caller {
    /// The player who runs it, or the error `Only a player can do that`, for
    /// a command that makes no sense otherwise.
    ///
    /// ```no_run
    /// use voxelcraft_mod::command::Caller;
    /// use voxelcraft_mod::{Result, entity};
    ///
    /// fn sit_down(_: &mut (), by: Caller, _: ()) -> Result {
    ///     entity::tag(by.a_player()?, "sitting").map(drop)
    /// }
    /// ```
    pub fn a_player(&self) -> Result<Uuid> {
        self.player.ok_or_else(|| Error::new("Only a player can do that"))
    }
}

/// How a command ended well: its result and what whoever ran it reads.
///
/// ```
/// use voxelcraft_mod::command::Reply;
/// use voxelcraft_mod::text::{Color, Text};
///
/// let reply = Reply::new().result(3).feedback(Text::new("Three wolves came").color(Color::GREEN));
/// assert_eq!(reply.result, 3);
/// ```
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Reply {
    /// What `/execute store result` stores.
    #[serde(default = "one")]
    pub result: i32,
    /// Only whoever ran the command reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feedback: Option<Text>,
}

fn one() -> i32 {
    1
}

impl Default for Reply {
    fn default() -> Reply {
        Reply::new()
    }
}

impl Reply {
    /// The result 1, and nothing to read.
    pub fn new() -> Reply {
        Reply { result: one(), feedback: None }
    }

    /// The same with this result.
    #[must_use]
    pub fn result(mut self, result: i32) -> Reply {
        self.result = result;
        self
    }

    /// The same with this to read.
    #[must_use]
    pub fn feedback(mut self, feedback: impl Into<Text>) -> Reply {
        self.feedback = Some(feedback.into());
        self
    }
}

/// What a command's function may return: nothing, a text to read, a number as
/// the result, a [`Reply`] with both, or a `Result` of one of them. An error
/// fails the command, and whoever ran it reads it in red.
#[diagnostic::on_unimplemented(
    message = "a command's function can't return `{Self}`",
    label = "it returns nothing, a `Text`, a `String`, an `i32`, a `Reply`, or a `Result` of one of them"
)]
pub trait IntoReply {
    #[doc(hidden)]
    fn reply(self) -> Result<Reply, String>;
}

impl IntoReply for () {
    fn reply(self) -> Result<Reply, String> {
        Ok(Reply::new())
    }
}

impl IntoReply for i32 {
    fn reply(self) -> Result<Reply, String> {
        Ok(Reply::new().result(self))
    }
}

impl IntoReply for &str {
    fn reply(self) -> Result<Reply, String> {
        Ok(Reply::new().feedback(self))
    }
}

impl IntoReply for String {
    fn reply(self) -> Result<Reply, String> {
        Ok(Reply::new().feedback(self))
    }
}

impl IntoReply for Text {
    fn reply(self) -> Result<Reply, String> {
        Ok(Reply::new().feedback(self))
    }
}

impl IntoReply for Reply {
    fn reply(self) -> Result<Reply, String> {
        Ok(self)
    }
}

impl<T: IntoReply, E: Display> IntoReply for Result<T, E> {
    fn reply(self) -> Result<Reply, String> {
        self.map_err(|e| e.to_string())?.reply()
    }
}

/// One argument of a command, whose value is a `T`.
///
/// Its name is what `/help` and the chat show, and up to 32 letters, digits,
/// `_`, `-`, `.` and `+`.
#[derive(Clone, Debug)]
pub struct Arg<T> {
    form: Value,
    value: PhantomData<fn() -> T>,
}

fn arg<T>(name: &str, kind: &str) -> Arg<T> {
    Arg { form: json!({"name": name, "type": kind}), value: PhantomData }
}

impl<T> Arg<T> {
    /// It may be left out, and its value is then `None`. Only optional
    /// arguments can follow.
    pub fn optional(mut self) -> Arg<Option<T>> {
        self.form["optional"] = true.into();
        Arg { form: self.form, value: PhantomData }
    }

    fn set(mut self, key: &str, value: impl Serialize) -> Arg<T> {
        self.form[key] = json!(value);
        self
    }
}

/// The smallest and largest number of an [`int`] or a [`number`]: `1..=10`,
/// `0..`, `..=5`, or `..` for any.
#[derive(Clone, Copy, Debug)]
pub struct Limits<T>(Option<T>, Option<T>);

impl<T> From<RangeInclusive<T>> for Limits<T> {
    fn from(range: RangeInclusive<T>) -> Limits<T> {
        let (min, max) = range.into_inner();
        Limits(Some(min), Some(max))
    }
}

impl<T> From<RangeFrom<T>> for Limits<T> {
    fn from(range: RangeFrom<T>) -> Limits<T> {
        Limits(Some(range.start), None)
    }
}

impl<T> From<RangeToInclusive<T>> for Limits<T> {
    fn from(range: RangeToInclusive<T>) -> Limits<T> {
        Limits(None, Some(range.end))
    }
}

impl<T> From<RangeFull> for Limits<T> {
    fn from(_: RangeFull) -> Limits<T> {
        Limits(None, None)
    }
}

/// The word `name` itself. Its value is always true, so it says something
/// when it is [`optional`](Arg::optional). For a word that comes first there
/// is [`Command::sub`].
pub fn literal(name: &str) -> Arg<bool> {
    arg(name, "literal")
}

/// One word of letters, digits, `_`, `-`, `.` and `+`.
pub fn word(name: &str) -> Arg<String> {
    arg(name, "word")
}

/// One such word, or anything in quotes.
pub fn text(name: &str) -> Arg<String> {
    arg(name, "text")
}

/// All the rest of the line. No argument can follow.
pub fn greedy(name: &str) -> Arg<String> {
    arg(name, "greedy")
}

/// A whole number: `int("gems", 1..=999)`, or `int("gems", ..)` for any.
pub fn int(name: &str, limits: impl Into<Limits<i32>>) -> Arg<i32> {
    let Limits(min, max) = limits.into();
    arg(name, "int").set("min", min).set("max", max)
}

/// A number: `number("speed", 0.0..=2.0)`, or `number("speed", ..)` for any.
pub fn number(name: &str, limits: impl Into<Limits<f64>>) -> Arg<f64> {
    let Limits(min, max) = limits.into();
    arg(name, "number").set("min", min).set("max", max)
}

/// `true` or `false`.
pub fn boolean(name: &str) -> Arg<bool> {
    arg(name, "bool")
}

/// One of these words.
pub fn choice(name: &str, choices: impl IntoIterator<Item = impl Into<String>>) -> Arg<String> {
    arg(name, "choice").set("choices", Vec::from_iter(choices.into_iter().map(Into::<String>::into)))
}

/// One player, by name or a selector such as `@p`.
pub fn player(name: &str) -> Arg<Uuid> {
    arg(name, "player")
}

/// Any number of players, by name or a selector such as `@a`. The command
/// fails by itself when there are none.
pub fn players(name: &str) -> Arg<Vec<Uuid>> {
    arg(name, "players")
}

/// One player or entity, such as `@e[type=cow,limit=1]`.
pub fn entity(name: &str) -> Arg<Uuid> {
    arg(name, "entity")
}

/// Any number of players and entities, such as `@e[type=cow]`. The command
/// fails by itself when there are none.
pub fn entities(name: &str) -> Arg<Vec<Uuid>> {
    arg(name, "entities")
}

/// A place, such as `1.5 64 -3` or `~ ~1 ~`.
pub fn pos(name: &str) -> Arg<Vec3> {
    arg(name, "pos")
}

/// The place of a block, such as `1 64 -3` or `~ ~-1 ~`.
pub fn block_pos(name: &str) -> Arg<BlockPos> {
    arg(name, "block_pos")
}

/// A block, such as `oak_log[axis=x]`.
pub fn block(name: &str) -> Arg<Block> {
    arg(name, "block")
}

/// An item, such as `diamond_sword[custom_name='Edge']`. Its count is 1.
pub fn item(name: &str) -> Arg<Item> {
    arg(name, "item")
}

/// The arguments of one way to write a command: `()` for none, one [`Arg`], or
/// up to eight in parentheses. The command's function gets their values in the
/// same form.
#[diagnostic::on_unimplemented(
    message = "`{Self}` isn't a command's arguments",
    label = "give `()`, one argument such as `player(\"who\")`, or up to eight in parentheses"
)]
pub trait Args: 'static {
    /// Their values.
    type Values;
    #[doc(hidden)]
    fn forms(self) -> Vec<Value>;
    #[doc(hidden)]
    fn read(given: &mut dyn Iterator<Item = Value>) -> serde_json::Result<Self::Values>;
}

impl Args for () {
    type Values = ();

    fn forms(self) -> Vec<Value> {
        Vec::new()
    }

    fn read(_: &mut dyn Iterator<Item = Value>) -> serde_json::Result<()> {
        Ok(())
    }
}

impl<T: DeserializeOwned + 'static> Args for Arg<T> {
    type Values = T;

    fn forms(self) -> Vec<Value> {
        vec![self.form]
    }

    fn read(given: &mut dyn Iterator<Item = Value>) -> serde_json::Result<T> {
        serde_json::from_value(given.next().unwrap_or_default())
    }
}

macro_rules! args {
    ($($t:ident)*) => {
        impl<$($t: DeserializeOwned + 'static),*> Args for ($(Arg<$t>,)*) {
            type Values = ($($t,)*);

            #[allow(non_snake_case)]
            fn forms(self) -> Vec<Value> {
                let ($($t,)*) = self;
                vec![$($t.form),*]
            }

            fn read(given: &mut dyn Iterator<Item = Value>) -> serde_json::Result<Self::Values> {
                Ok(($(<Arg<$t>>::read(given)?,)*))
            }
        }
    };
}
args!(A);
args!(A B);
args!(A B C);
args!(A B C D);
args!(A B C D E);
args!(A B C D E F);
args!(A B C D E F G);
args!(A B C D E F G H);

type Run<S> = Box<dyn FnMut(&mut S, Caller, &mut dyn Iterator<Item = Value>) -> Result<Reply, String>>;

/// One way to write a command.
struct Form<S> {
    args: Vec<Value>,
    run: Run<S>,
}

impl<S> Form<S> {
    fn names(&self) -> impl Iterator<Item = &str> {
        self.args.iter().filter_map(|a| a["name"].as_str())
    }

    /// The names of the arguments given, for each number of them there can
    /// be. The optional ones are the last.
    fn shapes(&self) -> impl Iterator<Item = BTreeSet<&str>> {
        let needed = self.args.iter().filter(|a| a["optional"] != true).count();
        (needed..=self.args.len()).map(|n| self.names().take(n).collect())
    }
}

/// A command of the mod's: what
/// [`Handlers::command`](crate::Handlers::command) returns.
pub struct Command<S> {
    name: String,
    description: Option<String>,
    permission: Permission,
    forms: Vec<Form<S>>,
}

impl<S: 'static> Command<S> {
    pub(crate) fn new(name: &str) -> Command<S> {
        Command { name: name.to_owned(), description: None, permission: Permission::Everyone, forms: Vec::new() }
    }

    /// One line for `/help`.
    pub fn description(&mut self, description: &str) -> &mut Command<S> {
        self.description = Some(description.to_owned());
        self
    }

    /// Who may use it. To others it doesn't exist. Otherwise it is for
    /// everyone.
    pub fn permission(&mut self, permission: Permission) -> &mut Command<S> {
        self.permission = permission;
        self
    }

    /// Runs `handler` for `/<name>` with these arguments: one way to write
    /// the command. When a line fits several, the first of them counts. Two
    /// ways can't have arguments of the same names.
    ///
    /// `handler` gets what the mod keeps in memory, who runs the command, and
    /// the arguments' values. It can use every operation, and returns what
    /// [`IntoReply`] lists.
    pub fn run<A: Args, R: IntoReply>(
        &mut self,
        args: A,
        handler: impl FnMut(&mut S, Caller, A::Values) -> R + 'static,
    ) -> &mut Command<S> {
        self.sub("", args, handler)
    }

    /// [`Command::run`] for `/<name> <words>` with these arguments. `words`
    /// is one word, or several with spaces between them. No argument can have
    /// the name of one of them.
    pub fn sub<A: Args, R: IntoReply>(
        &mut self,
        words: &str,
        args: A,
        mut handler: impl FnMut(&mut S, Caller, A::Values) -> R + 'static,
    ) -> &mut Command<S> {
        let words: Vec<Value> = words.split_whitespace().map(|w| literal(w).form).collect();
        let first = words.len();
        let run = move |s: &mut S, by: Caller, given: &mut dyn Iterator<Item = Value>| {
            let values = A::read(&mut given.skip(first));
            handler(s, by, values.map_err(|e| format!("an argument has another form than expected: {e}"))?).reply()
        };
        self.forms.push(Form { args: words.into_iter().chain(args.forms()).collect(), run: Box::new(run) });
        self
    }

    pub(crate) fn register(&self) -> Result {
        let wrong = |what: &str| Err(Error::new(format!("the command {}: {what}", self.name)));
        if self.forms.is_empty() {
            return wrong("nothing runs; give it a function with `run` or `sub`");
        }
        for form in &self.forms {
            let mut names = BTreeSet::new();
            if let Some(twice) = form.names().find(|name| !names.insert(*name)) {
                return wrong(&format!("one way to write it has \"{twice}\" twice; an argument needs another name"));
            }
        }
        // The game only says which arguments it was given.
        let mut shapes = BTreeSet::new();
        if !self.forms.iter().flat_map(Form::shapes).all(|shape| shapes.insert(shape)) {
            return wrong("two ways to write it have arguments of the same names; give them different ones");
        }
        let forms: Vec<&Vec<Value>> = self.forms.iter().map(|f| &f.args).collect();
        let args = json!({
            "name": self.name, "description": self.description, "permission": self.permission, "forms": forms,
        });
        call_as::<Value>("command.register", args).map(drop)
    }

    fn call(&mut self, state: &mut S, mut by: Caller) -> Result<Reply, String> {
        let mut args = std::mem::take(&mut by.args);
        let given: BTreeSet<&str> = args.keys().map(String::as_str).collect();
        let Some(form) = self.forms.iter_mut().find(|f| f.shapes().any(|shape| shape == given)) else {
            return Err(format!("/{} doesn't know the arguments {given:?}", self.name));
        };
        let names: Vec<String> = form.names().map(str::to_owned).collect();
        let mut given = names.iter().map(|name| args.remove(name).unwrap_or_default());
        (form.run)(state, by, &mut given)
    }
}

/// Runs the function of the command an event is about, and gives the answer.
/// `None` when it isn't one of these.
pub(crate) fn called<S: 'static>(commands: &mut [Command<S>], state: &mut S, event: &[u8]) -> Option<Vec<u8>> {
    let by: Caller = match serde_json::from_slice(event) {
        Ok(by) => by,
        Err(e) => return Some(answer(Err(format!("the event has another form than expected: {e}")))),
    };
    let command = commands.iter_mut().find(|c| c.name == by.command)?;
    Some(answer(command.call(state, by)))
}

fn answer(reply: Result<Reply, String>) -> Vec<u8> {
    match reply {
        Ok(reply) => json!(reply),
        Err(error) => json!({"error": error}),
    }
    .to_string()
    .into_bytes()
}

/// What a command that [`run`] ran did.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Ran {
    /// What `/execute store result` would store: 0 when it failed.
    pub result: i32,
    /// What it said.
    pub feedback: Vec<String>,
    /// What it said in red. Not empty when it failed.
    pub errors: Vec<String>,
}

/// Runs a line as the server does, with the rights of an admin. Nobody but the
/// mod reads what it says. A command that fails is no [`Error`]: look at
/// [`Ran::errors`].
///
/// ```no_run
/// use voxelcraft_mod::command;
/// # fn f() -> voxelcraft_mod::Result {
/// let ran = command::run("function hall:open_doors")?;
/// if !ran.errors.is_empty() {
///     voxelcraft_mod::warn!("the doors stay shut: {:?}", ran.errors);
/// }
/// # Ok(()) }
/// ```
pub fn run(line: &str) -> Result<Ran> {
    self::line(line).run()
}

/// [`run`] as somebody or somewhere else.
///
/// ```no_run
/// use voxelcraft_mod::{Level, Uuid, Vec3, command};
/// # fn f(player: Uuid) -> voxelcraft_mod::Result {
/// let cows = command::line("execute if entity @e[type=cow,distance=..10]").by(player).run()?.result;
/// command::line("place feature minecraft:oak").level(Level::Overworld).pos(Vec3::new(0.5, 64.0, 0.5)).run()?;
/// # Ok(()) }
/// ```
pub fn line(line: &str) -> Line {
    Line(json!({"command": line}))
}

request! {
    /// A command to be run: what [`line()`] returns.
    Line = "command.run" -> Ran
}

impl Line {
    /// This player or entity runs it, where they are: `@s` is them. It still
    /// has the server's rights.
    pub fn by(self, entity: Uuid) -> Line {
        self.set("as", entity)
    }

    /// In this level.
    pub fn level(self, level: Level) -> Line {
        self.at("level", level)
    }

    /// From this place: `~ ~ ~` is here.
    pub fn pos(self, pos: Vec3) -> Line {
        self.at("pos", pos)
    }

    /// Looking this way: `^ ^ ^1` is one block there.
    pub fn rotation(self, rotation: Rotation) -> Line {
        self.at("rotation", rotation)
    }

    fn at(mut self, key: &str, value: impl Serialize) -> Line {
        self.0["at"][key] = json!(value);
        self
    }
}
