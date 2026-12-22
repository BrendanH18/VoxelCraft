//! v1.13 Track 7: the commands mods register
//! ([the contract](../../docs/mods.md#commands)): the table of them, their
//! arguments and what one does when it runs.
//!
//! The command parsers here have no tree to add to and get no game, so the
//! table belongs to the thread: every command is parsed and run on the
//! game's own. A mod's [`Registration`] keeps its command in it. With no
//! mod's command there, each question is one check ([`any`]).
//!
//! `/<mod_id>:<name>` always names the command. `/<name>` does too when no
//! command of the game has the name ([`reserved`]) and no other mod took it
//! first; it goes to the next mod in line when that one stops.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use glam::IVec3;
use rustc_hash::FxHashMap;
use serde_json::{Map, Value, json};

use super::blocks::BlockArg;
use super::datapack::DataPackCmd;
use super::locate::Locate;
use super::parse::{Cmd, ROOTS, Wanted};
use super::reader::{Parse, Position, Reader, SyntaxError, error_lines};
use super::scoreboard::{Holders, ScoreCmd};
use super::selector::{ENTITIES, ENTITY, PLAYER, PLAYERS, Selector};
use super::{SERVER_CALLER, Server, Source, Target};
use crate::agent::PermissionLevel;
use crate::entity::Entities;
use crate::inventory::Stack;
use crate::mods::{Access, limits, values};
use crate::nbt::Compound;
use crate::world::block::Block;
use crate::world::terrain::Dimension;

/// The structures whose search builds each one it looks at: seconds of work
/// a mod's fuel can't pay for.
const SLOW_SEARCHES: [&str; 3] = ["ancient_city", "trail_ruins", "trial_chambers"];

/// What an argument takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The argument's own name, as it is.
    Literal,
    /// One word: letters, digits, `_`, `-`, `.` and `+`.
    Word,
    /// One such word, or any text in quotes.
    Text,
    /// The rest of the line.
    Greedy,
    Int(i32, i32),
    Number(f64, f64),
    Bool,
    Choice(Vec<String>),
    Player,
    Players,
    Entity,
    Entities,
    Pos,
    BlockPos,
    Block,
    Item,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Arg {
    pub name: String,
    pub kind: Kind,
    pub optional: bool,
}

/// A mod's command. [`crate::mods::ops::command`] checks what a mod asks
/// for before one is made.
#[derive(Debug)]
pub struct ModCommand {
    pub mod_id: String,
    pub mod_name: String,
    /// Without the mod's id.
    pub name: String,
    pub description: String,
    pub level: PermissionLevel,
    /// Its syntaxes, tried in order. Never empty.
    pub forms: Vec<Vec<Arg>>,
    /// Its mod runs. A parsed function keeps the command longer.
    on: AtomicBool,
}

impl ModCommand {
    pub fn new(mod_id: &str, mod_name: &str, name: &str, level: PermissionLevel) -> ModCommand {
        ModCommand {
            mod_id: mod_id.into(),
            mod_name: mod_name.into(),
            name: name.into(),
            description: String::new(),
            level,
            forms: vec![Vec::new()],
            on: AtomicBool::new(true),
        }
    }

    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// `gems:heal`.
    pub fn full_name(&self) -> String {
        format!("{}:{}", self.mod_id, self.name)
    }

    /// Each form after the root, as `/help` writes it: `set <who> [<amount>]`.
    pub fn usage(&self) -> Vec<String> {
        let word = |a: &Arg| match (&a.kind, a.optional) {
            (Kind::Literal, false) => a.name.clone(),
            (Kind::Literal, true) => format!("[{}]", a.name),
            (_, false) => format!("<{}>", a.name),
            (_, true) => format!("[<{}>]", a.name),
        };
        self.forms.iter().map(|form| form.iter().map(word).collect::<Vec<_>>().join(" ")).collect()
    }
}

/// Keeps a mod's command until it is dropped.
#[derive(Debug)]
pub struct Registration(Arc<ModCommand>);

impl Registration {
    pub fn command(&self) -> &Arc<ModCommand> {
        &self.0
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // Also where another thread drops the mods last: that one's table
        // isn't the game's, but no command that is off is found in any.
        self.0.on.store(false, Ordering::Relaxed);
        let _ = TABLE.try_with(|t| {
            if let Ok(mut t) = t.try_borrow_mut() {
                t.remove(&self.0);
            }
        });
    }
}

#[derive(Default)]
struct Table {
    /// In the order they were registered: vc_init runs in load order.
    all: Vec<Arc<ModCommand>>,
    /// Both names of each, where it has both.
    names: FxHashMap<String, Arc<ModCommand>>,
}

impl Table {
    fn remove(&mut self, gone: &Arc<ModCommand>) {
        self.all.retain(|c| !Arc::ptr_eq(c, gone));
        self.names.remove(&gone.full_name());
        if self.names.get(&gone.name).is_some_and(|c| Arc::ptr_eq(c, gone)) {
            self.names.remove(&gone.name);
            if let Some(next) = self.all.iter().find(|c| c.name == gone.name) {
                self.names.insert(gone.name.clone(), next.clone());
            }
        }
        self.changed();
    }

    fn changed(&self) {
        COUNT.with(|n| n.set(self.all.len()));
        CHANGES.with(|n| n.set(n.get().wrapping_add(1)));
    }
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::default();
    static COUNT: Cell<usize> = const { Cell::new(0) };
    static CHANGES: Cell<u64> = const { Cell::new(0) };
}

/// Words the game's own commands use, besides [`ROOTS`] and
/// [`crate::agent::command::command_names`]: the older parser's, the
/// desktop's and a dedicated server's.
const RESERVED: &[&str] = &[
    "accept",
    "anvil",
    "attack",
    "ban",
    "ban-ip",
    "banlist",
    "beacon",
    "block",
    "book",
    "brew",
    "bundle",
    "cancel",
    "cartography",
    "catalog",
    "chat",
    "chest",
    "commandblock",
    "craft",
    "crafter",
    "creative",
    "debug",
    "deop",
    "dimension",
    "draw",
    "drop",
    "eat",
    "enchanting",
    "fly",
    "furnace",
    "grindstone",
    "help",
    "hotbar",
    "jfr",
    "kick",
    "leave",
    "lectern",
    "look",
    "loom",
    "menu",
    "mine",
    "minecraft",
    "mods",
    "move",
    "observe",
    "offhand",
    "op",
    "pardon",
    "pardon-ip",
    "perf",
    "players",
    "publish",
    "pvp",
    "recipes",
    "respawn",
    "save-all",
    "save-off",
    "save-on",
    "select",
    "setidletimeout",
    "sign",
    "sleep",
    "slot",
    "smithing",
    "splitscreen",
    "stonecut",
    "stop",
    "swap",
    "swaphands",
    "test",
    "trade",
    "transfer",
    "version",
    "voxelcraft",
    "wait",
    "whitelist",
];

/// Whether `name` belongs to the game, so a mod's command only has its long
/// name.
pub fn reserved(name: &str) -> bool {
    ROOTS.contains(&name) || RESERVED.contains(&name) || crate::agent::command::command_names().contains(&name)
}

/// Whether there is any mod's command.
#[inline]
pub fn any() -> bool {
    COUNT.with(Cell::get) > 0
}

/// Goes up whenever a command comes or goes, for what was parsed before.
pub fn changes() -> u64 {
    CHANGES.with(Cell::get)
}

/// Adds a command. It answers to the names returned until the registration
/// is dropped.
pub fn register(command: ModCommand) -> Result<(Registration, Vec<String>), String> {
    TABLE.with_borrow_mut(|t| {
        let full = command.full_name();
        if t.names.contains_key(&full) {
            return Err(format!("the command \"{}\" is registered already", command.name));
        }
        if t.all.len() >= limits::COMMANDS_ALL {
            return Err(format!("the mods have {} commands, the most there can be", limits::COMMANDS_ALL));
        }
        let command = Arc::new(command);
        let mut names = Vec::with_capacity(2);
        if !t.names.contains_key(&command.name) && !reserved(&command.name) {
            t.names.insert(command.name.clone(), command.clone());
            names.push(command.name.clone());
        }
        t.names.insert(full.clone(), command.clone());
        names.push(full);
        t.all.push(command.clone());
        t.changed();
        Ok((Registration(command), names))
    })
}

/// The mod's command `word` names, short or long.
pub fn find(word: &str) -> Option<Arc<ModCommand>> {
    if !any() {
        return None;
    }
    TABLE.with_borrow(|t| t.names.get(word).filter(|c| c.is_on()).cloned())
}

/// The names to offer for what is typed of a command's: the short ones, and
/// the long ones once something is typed or where there is no short one.
/// Sorted.
pub fn words(typed: &str) -> Vec<String> {
    if !any() {
        return Vec::new();
    }
    let mut out: Vec<String> = TABLE.with_borrow(|t| {
        let short = |c: &Arc<ModCommand>| t.names.get(&c.name).is_some_and(|o| Arc::ptr_eq(o, c));
        let on = t.names.iter().filter(|(_, c)| c.is_on());
        on.filter(|(name, c)| !name.contains(':') || !typed.is_empty() || !short(c)).map(|(n, _)| n.clone()).collect()
    });
    out.sort_unstable();
    out
}

/// The online player with a UUID or a name (in any case), for a mod.
pub(crate) fn player(server: &Server, who: &str) -> Option<usize> {
    use crate::entity::holder::Uuid;
    let Some(uuid) = Uuid::parse(&who.to_ascii_lowercase()) else {
        return server.players.iter().position(|p| p.name.eq_ignore_ascii_case(who));
    };
    server.players.iter().position(|p| Uuid::parse(&super::offline_uuid(&p.name)) == Some(uuid))
}

// ---- Parsing ---------------------------------------------------------------

/// A mod's command as typed.
#[derive(Clone, Debug)]
pub struct ModCmd {
    command: Arc<ModCommand>,
    args: Vec<(String, Given)>,
}

impl ModCmd {
    /// `Cmd::allowed`.
    pub(super) fn allowed(&self, level: PermissionLevel) -> bool {
        level >= self.command.level
    }
}

#[derive(Clone, Debug)]
enum Given {
    Literal,
    Text(String),
    Int(i32),
    Number(f64),
    Bool(bool),
    /// Players only, and one or a list.
    Targets(Selector, bool, bool),
    Pos(Position),
    BlockPos(Position),
    Block(Block),
    Item(Box<Stack>),
}

const WRONG: &str = "Incorrect argument for command";

/// `Double.toString` for the sizes commands print.
fn jd(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1.0e7 { format!("{n:.1}") } else { format!("{n}") }
}

/// The arguments of `command`, whose name was just read, to the end of the
/// line: a command's arguments are always the last thing on it.
pub(super) fn parse(command: Arc<ModCommand>, r: &mut Reader) -> Parse<Cmd> {
    let start = r.at;
    if r.text.len() - r.command_start > limits::COMMAND_LINE {
        return r.error("The command is too long");
    }
    // The failure that got furthest is the one worth reading: where its
    // argument starts, and whether only a literal word failed there.
    let mut worst: Option<(usize, bool, SyntaxError)> = None;
    let mut found = None;
    // What is typed so far may fit one form and be the start of others:
    // completion hears all of them.
    let completing = r.known.is_some();
    for form in &command.forms {
        r.at = start;
        let mut from = start;
        let mut literal = false;
        match arguments(form, r, &mut from, &mut literal) {
            Ok(args) => {
                found.get_or_insert(args);
                if !completing {
                    break;
                }
            }
            Err(e) => {
                worst = Some(match worst {
                    None => (from, literal, e),
                    Some(w) if w.0 > from => w,
                    Some(w) if w.0 < from => (from, literal, e),
                    // Brigadier looks at a word's place first, then at what
                    // else could be there, and names neither of several.
                    Some(w) if literal => w,
                    Some(w) if w.1 => (from, literal, e),
                    Some(w) if w.2 == e => w,
                    Some(_) => (from, false, SyntaxError { message: WRONG.into(), at: from }),
                });
            }
        }
    }
    // Several forms may offer the same word at one place.
    if let Some((_, words)) = &mut r.suggestions {
        let mut seen = rustc_hash::FxHashSet::default();
        words.retain(|w| seen.insert(w.clone()));
    }
    match (found, worst) {
        (Some(args), _) => {
            // A form is the whole line.
            r.at = r.text.len();
            Ok(Cmd::Mod(Box::new(ModCmd { command, args })))
        }
        (None, Some((.., e))) => {
            r.at = start;
            Err(e)
        }
        (None, None) => r.error(WRONG),
    }
}

/// One form. `from` is where the argument being read starts, and `literal`
/// whether it is only a word.
fn arguments(form: &[Arg], r: &mut Reader, from: &mut usize, literal: &mut bool) -> Parse<Vec<(String, Given)>> {
    let mut out = Vec::with_capacity(form.len());
    for arg in form {
        (*from, *literal) = (r.at, false);
        if arg.optional && r.done() {
            return Ok(out);
        }
        r.space()?;
        (*from, *literal) = (r.at, arg.kind == Kind::Literal);
        out.push((arg.name.clone(), argument(arg, r)?));
    }
    // What `parse` says of a line that goes on.
    if !r.done() {
        (*from, *literal) = (r.at, false);
        return if r.rest().trim().is_empty() { r.incomplete() } else { r.error(WRONG) };
    }
    Ok(out)
}

fn argument(arg: &Arg, r: &mut Reader) -> Parse<Given> {
    let start = r.at;
    let word = |r: &mut Reader, words: &[&str]| -> Parse<String> {
        r.suggest(start, words);
        let token = r.token();
        match words.iter().find(|w| **w == token) {
            Some(w) => Ok((*w).to_owned()),
            None if token.is_empty() => r.incomplete(),
            None => r.error_at(start, WRONG),
        }
    };
    let targets = |r: &mut Reader, takes, players, one| Ok(Given::Targets(Selector::parse(r, takes)?, players, one));
    match &arg.kind {
        Kind::Literal => word(r, &[&arg.name]).map(|_| Given::Literal),
        Kind::Choice(words) => {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            word(r, &words).map(Given::Text)
        }
        Kind::Word => match r.unquoted() {
            "" if r.done() => r.incomplete(),
            "" => r.error(WRONG),
            word => Ok(Given::Text(word.to_owned())),
        },
        Kind::Text => {
            if r.done() {
                return r.incomplete();
            }
            let text = r.string()?;
            if r.at == start { r.error(WRONG) } else { Ok(Given::Text(text)) }
        }
        Kind::Greedy => {
            let text = r.rest().to_owned();
            r.at = r.text.len();
            if text.is_empty() { r.incomplete() } else { Ok(Given::Text(text)) }
        }
        Kind::Int(min, max) => r.int(*min, *max).map(Given::Int),
        Kind::Number(min, max) => {
            let n = r.double()?;
            if n < *min {
                return r.error_at(start, format!("Double must not be less than {}: found {}", jd(*min), jd(n)));
            }
            if n > *max {
                return r.error_at(start, format!("Double must not be more than {}: found {}", jd(*max), jd(n)));
            }
            Ok(Given::Number(n))
        }
        Kind::Bool => r.bool().map(Given::Bool),
        Kind::Player => targets(r, PLAYER, true, true),
        Kind::Players => targets(r, PLAYERS, true, false),
        Kind::Entity => targets(r, ENTITY, false, true),
        Kind::Entities => targets(r, ENTITIES, false, false),
        Kind::Pos => Position::parse(r, true, false).map(Given::Pos),
        Kind::BlockPos => Position::parse(r, false, true).map(Given::BlockPos),
        Kind::Block => BlockArg::parse(r).map(|b| Given::Block(b.0)),
        Kind::Item => super::parse::item(r).map(|stack| Given::Item(Box::new(stack))),
    }
}

// ---- Running ---------------------------------------------------------------

/// What a mod's `command.run` did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ran {
    /// The number `/execute store result` would store, 0 when it failed.
    pub result: i32,
    pub feedback: Vec<String>,
    pub errors: Vec<String>,
    /// The fuel it left; none when it was stopped for want of it.
    pub left: u64,
}

/// What a command keeps while a mod it called runs commands of its own.
struct Outer {
    feedback: Vec<String>,
    said: Vec<(bool, Option<crate::text::Text>)>,
    failures: Vec<String>,
    spent: u64,
    exec: super::function::Exec,
    successes: i32,
    source_name: Option<String>,
}

impl Server<'_> {
    /// Runs `f` as if no command were running, then goes on with the one
    /// that is. Entities removed meanwhile stay in their lists until that
    /// one is done, since it may hold others by their place.
    pub(crate) fn aside<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = Outer {
            feedback: std::mem::take(&mut self.feedback),
            said: std::mem::take(&mut self.said),
            failures: std::mem::take(&mut self.failures),
            spent: std::mem::take(&mut self.spent),
            exec: std::mem::take(&mut self.exec),
            successes: std::mem::take(&mut self.successes),
            source_name: self.source_name.take(),
        };
        self.nested += 1;
        let out = f(self);
        self.nested -= 1;
        let Outer { feedback, said, failures, spent, exec, successes, source_name } = outer;
        (self.feedback, self.said, self.failures) = (feedback, said, failures);
        (self.spent, self.exec, self.successes, self.source_name) = (spent, exec, successes, source_name);
        out
    }

    /// Runs a mod's command: its mod is called at once with `command.called`
    /// and its answer is the command's result.
    pub(super) fn mod_command(&mut self, source: &Source, cmd: &ModCmd) -> Result<i32, String> {
        let command = &cmd.command;
        if !command.is_on() {
            return Err(format!("The mod {} isn't running", command.mod_name));
        }
        let mut args = Map::new();
        for (name, given) in &cmd.args {
            args.insert(name.clone(), self.given_json(source, name, given)?);
        }
        let mut fields = json!({
            "command": command.name,
            "args": args,
            "level": values::level_name(source.dimension),
            "pos": values::place_json(source.pos),
            "rotation": source.rotation,
            "permission": source.level.number(),
        });
        if let Some(entity) = source.entity.filter(|t| self.exists(*t)) {
            let key = if matches!(entity, Target::Player(_)) { "player" } else { "entity" };
            fields[key] = json!(values::target_uuid(self, entity));
        }
        let mods = self.mods.clone();
        let mut view = self.mod_view.take().unwrap_or_default();
        let answer = self.aside(|server| {
            let game = Access { server, view: &mut view };
            mods.command(&command.mod_id, &command.mod_name, fields, game)
        });
        self.mod_view = Some(view);
        self.mod_answer(source, command, answer?)
    }

    fn given_json(&mut self, source: &Source, name: &str, given: &Given) -> Result<Value, String> {
        Ok(match given {
            Given::Literal => json!(true),
            Given::Text(text) => json!(text),
            Given::Int(n) => json!(n),
            Given::Number(n) => json!(n),
            Given::Bool(b) => json!(b),
            Given::Pos(p) => values::place_json(p.resolve(&self.at(source))),
            Given::BlockPos(p) => values::pos_json(p.block(&self.at(source))),
            Given::Block(b) => values::block_json(*b),
            Given::Item(stack) => values::item_json(Some(&**stack)),
            Given::Targets(selector, players, one) => {
                // `EntitySelectorParser.allowSelectors`.
                if selector.uses_selector() && source.level < PermissionLevel::Gamemasters {
                    return Err("Selector not allowed".into());
                }
                let found = if *players {
                    self.players(selector, source)?.into_iter().map(Target::Player).collect()
                } else {
                    self.targets(selector, source)?
                };
                if found.len() > limits::COMMAND_ENTITIES {
                    let most = limits::COMMAND_ENTITIES;
                    return Err(format!("{name} is {} entities, more than the {most} a mod can take", found.len()));
                }
                let mut ids = found.into_iter().filter_map(|t| values::target_uuid(self, t));
                if *one { json!(ids.next().ok_or("No entity was found")?) } else { json!(ids.collect::<Vec<_>>()) }
            }
        })
    }

    /// What a mod answered: nothing, or `result`, `feedback` and `error`.
    /// A wrong answer fails the command and leaves the mod running.
    fn mod_answer(&mut self, source: &Source, command: &ModCommand, answer: Option<Value>) -> Result<i32, String> {
        let wrong = |what: &str| format!("The mod {} answered /{} with {what}", command.mod_name, command.name);
        let answer = match answer {
            None | Some(Value::Null) => return Ok(1),
            Some(Value::Object(answer)) => answer,
            Some(_) => return Err(wrong("something other than an object")),
        };
        let given = |key: &str| answer.get(key).filter(|v| !v.is_null());
        if let Some(error) = given("error") {
            let text = error.as_str().ok_or_else(|| wrong("an \"error\" that isn't text"))?;
            return Err(text.chars().take(limits::COMMAND_ERROR_CHARS).collect());
        }
        let result = match given("result") {
            None => 1,
            Some(n) => crate::mods::ops::whole(n).ok_or_else(|| wrong("a \"result\" that isn't a whole number"))?,
        };
        if let Some(feedback) = given("feedback") {
            if feedback.to_string().len() > limits::COMMAND_FEEDBACK {
                return Err(wrong("too long a \"feedback\""));
            }
            let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
            let text = super::text::from_value(feedback, &names, 0)
                .and_then(|c| self.resolve_component(&c, source, source.entity))
                .map_err(|e| wrong(&format!("a wrong \"feedback\": {e}")))?;
            self.say_text(text, false);
        }
        Ok(result)
    }

    /// The source a mod's `command.run` starts from: the server's own, which
    /// stands at the world `spawn`, or `entity` where it is. Either way it
    /// may do what the server may, save write files (`/datapack create`).
    pub fn mod_source(&self, entity: Option<Target>, spawn: IVec3) -> Source {
        let mut source = Source {
            entity,
            pos: spawn.as_dvec3(),
            rotation: [0.0; 2],
            eyes: false,
            dimension: Dimension::Overworld,
            caller: SERVER_CALLER,
            level: PermissionLevel::Admins,
        };
        if let Some(t) = entity {
            let at = self.placement(t);
            (source.pos, source.rotation, source.dimension) = (at.pos, at.rotation, self.dimension_of(t));
        }
        source
    }

    /// Runs a line for a mod, with `fuel` for what it does. Nobody but the
    /// mod reads what it says. A dedicated server's operator commands
    /// (`/op`, `/stop`) aren't in this parser, so no line reaches them.
    pub fn run_for_mod(&mut self, source: &Source, input: &str, fuel: u64) -> Ran {
        let line = input.trim();
        let line = line.strip_prefix('/').unwrap_or(line);
        let ran = self.aside(|server| {
            let names: Vec<String> = server.players.iter().map(|p| p.name.clone()).collect();
            let mut r = Reader::new(line, &names);
            let parsed = match super::parse::parse(&mut r) {
                Ok(c) if c.allowed(source.level) => c,
                Ok(_) => {
                    return Ran { errors: crate::agent::unknown_command(line).into(), left: fuel, ..Ran::default() };
                }
                Err(e) => return Ran { errors: error_lines(line, &e), left: fuel, ..Ran::default() },
            };
            server.allowance = Some(fuel);
            server.source_name = source.entity.is_none().then(|| "Server".into());
            let result = server.run_for_number(source, &parsed);
            let mut errors = std::mem::take(&mut server.failures);
            let result = result.unwrap_or_else(|e| {
                errors.push(e);
                0
            });
            Ran {
                result,
                feedback: std::mem::take(&mut server.feedback),
                errors,
                left: server.allowance.take().unwrap_or(0),
            }
        });
        self.finish();
        ran
    }

    /// The fuel a command costs a mod before the work it counts
    /// ([`Self::work`]). Those that count none and take long have a price of
    /// their own.
    pub(super) fn toll(&mut self, cmd: &Cmd) -> Result<(), String> {
        let fuel = match cmd {
            Cmd::Locate(Locate::Structure(name)) if SLOW_SEARCHES.contains(&name.as_str()) => {
                return Err(format!("A mod can't look for minecraft:{name}: the search would stop the game"));
            }
            Cmd::Locate(_) | Cmd::DataPack(DataPackCmd::Reload) => limits::COMMAND_SLOWEST_FUEL,
            Cmd::DataPack(_) => limits::COMMAND_SLOW_FUEL,
            Cmd::Place(_) => limits::COMMAND_PLACE_FUEL,
            _ => limits::COMMAND_FUEL,
        };
        self.each = match cmd {
            Cmd::Recipe { recipe: None, .. } | Cmd::Advancement { wanted: Wanted::Everything, .. } => {
                limits::COMMAND_ALL_WORK
            }
            Cmd::Give(..)
            | Cmd::Item(_)
            | Cmd::Loot(_)
            | Cmd::Spread(_)
            | Cmd::Recipe { .. }
            | Cmd::Advancement { .. } => limits::COMMAND_EACH_WORK,
            _ => 0,
        };
        let more = match cmd {
            Cmd::Give(..) | Cmd::Item(_) | Cmd::Loot(_) | Cmd::Summon(_, _, Some(_)) => limits::COMMAND_EACH_WORK,
            _ => 0,
        };
        let fuel = fuel + more * limits::COMMAND_WORK_FUEL;
        if matches!(cmd, Cmd::Summon(..) | Cmd::Give(..) | Cmd::Loot(_)) {
            self.entity_room()?;
        }
        let left = self.allowance.unwrap_or(u64::MAX);
        self.allowance = Some(left.saturating_sub(fuel));
        if left < fuel { Err(super::run::TOO_MUCH.into()) } else { Ok(()) }
    }

    /// Whether a mod's command may add an entity to the game.
    pub(super) fn entity_room(&self) -> Result<(), String> {
        let count = |e: &Entities| e.mobs.len() + e.items.len() + e.minecarts.len() + e.decor.len();
        if self.allowance.is_some()
            && self.levels.iter().map(|l| count(l.entities)).sum::<usize>() >= limits::COMMAND_WORLD_ENTITIES
        {
            return Err("There are too many entities for a mod to add one".into());
        }
        Ok(())
    }

    /// Whether a mod's command may do `cmd`: a world keeps only so many
    /// scores ([`crate::scoreboard::Scoreboard::from_json`]).
    pub(super) fn score_room(&mut self, cmd: &ScoreCmd) -> Result<(), String> {
        match cmd {
            ScoreCmd::Set(who, name, _)
            | ScoreCmd::Add(who, name, _)
            | ScoreCmd::Remove(who, name, _)
            | ScoreCmd::Enable(who, name)
            | ScoreCmd::DisplayName(who, name, _)
            | ScoreCmd::DisplayFormat(who, name, _)
            | ScoreCmd::Operation(who, name, ..) => self.may_score(who, name),
            // Each holder may have a score of it.
            ScoreCmd::ObjectivesRemove(_) => {
                let holders = self.board().holder_count() as u64;
                self.mod_pays(|| holders / 7)
            }
            _ => Ok(()),
        }
    }

    pub(super) fn may_score(&mut self, who: &Holders, objective: &str) -> Result<(), String> {
        if self.allowance.is_none() {
            return Ok(());
        }
        let board = self.board();
        let holders = board.holder_count();
        // How many scores it could add, and whether to a new holder.
        let (new, stranger) = match who {
            Holders::Name(name) if board.score(name, objective).is_some() => return Ok(()),
            Holders::Name(name) => (1, board.scores_of(name).is_empty()),
            Holders::Selector(_) => (limits::COMMAND_WORLD_ENTITIES, true),
            Holders::All => (holders, false),
        };
        let full = "The scoreboard has too many scores for a mod to add one";
        if stranger && holders >= limits::SCORE_HOLDERS {
            return Err(full.into());
        }
        // Counting them looks at each holder.
        if holders * board.objectives().len() + new > limits::SCORES {
            self.mod_pays(|| holders as u64 / 15)?;
            if self.board().counts().1 + new > limits::SCORES {
                return Err(full.into());
            }
        }
        Ok(())
    }

    /// A mod pays for taking `holders` out of their teams, each of which is
    /// looked through.
    pub(super) fn team_work(&mut self, holders: usize) -> Result<(), String> {
        if self.allowance.is_none() {
            return Ok(());
        }
        let most = self.board().teams().iter().map(|t| t.members.len()).max().unwrap_or(0);
        self.mod_pays(|| holders as u64 * (1 + most as u64 / 10))
    }

    /// Whether a mod's command may store `new` at `id`: it is all kept in
    /// memory and saved.
    pub(super) fn storage_room(&mut self, id: &str, old: &Compound, new: &Compound) -> Result<(), String> {
        if self.allowance.is_none() || new.weight() <= old.weight() {
            return Ok(());
        }
        let all = self.storage.as_ref().map_or(0, |s| s.weight());
        self.mod_pays(|| all / 20)?;
        if all + new.weight() > old.weight() + limits::COMMAND_STORAGE_WEIGHT {
            return Err(format!("Command storage is too full for a mod to add to {id}"));
        }
        Ok(())
    }

    /// Takes an entity out of the game for a mod: at once, or when the
    /// command that called the mod is done ([`Server::exists`] is false
    /// from now on). Never take one out of its level's lists yourself while
    /// commands may run: they hold others by their place.
    pub fn remove_entity(&mut self, target: Target) {
        if let Target::Entity(l, key) = target {
            self.removed.insert((l, key));
            self.finish();
        }
    }
}

#[cfg(test)]
mod tests;
