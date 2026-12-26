//! v1.6 Track 2: functions (Java 26.3 `ServerFunctionManager`,
//! `ServerFunctionLibrary`, `CommandFunction`, `MacroFunction`), and the
//! commands around them: `/function`, `/return`, `/schedule`, and
//! `/execute if|unless function`, `/execute on` and `/execute summon`.
//!
//! Java runs commands from a queue (`ExecutionContext`) so a function call
//! is a queued entry, not a nested call: deep recursion needs no stack,
//! `maxCommandChainLength` counts every command of the whole run, and
//! `/return` ends its function by dropping the entries queued for it.
//! [`exec`] keeps that queue for the commands of one [`Server`] run; the
//! commands themselves still run as [`Server::execute`] runs them.

mod exec;
mod library;
mod schedule;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use glam::IVec3;

pub use exec::Exec;
pub(super) use exec::Outcome;
pub use library::{CommandFunction, FunctionLibrary, Lines, Template, decimal, identifier, stringify, syntax_message};
pub use schedule::{Callback as ScheduledCallback, Event as ScheduledEvent, Schedule};

use super::data::{self, DataTarget};
use super::nbt_path::{self, NbtPath};
use super::parse::{Cmd, SummonType};
use super::reader::{Parse, Reader};
use super::{Server, Source, Target};
use crate::agent::PermissionLevel;
use crate::entity::custom::{Summoned, full_id};
use crate::entity::relations::{Related, Relation};
use crate::entity::targets::Key;
use crate::nbt::{Compound, Tag};

/// The function tags the game runs itself.
pub const LOAD_TAG: &str = "minecraft:load";
pub const TICK_TAG: &str = "minecraft:tick";

/// The world's functions: the library the enabled packs give, `/schedule`'s
/// queue (saved with the world), and whether `#minecraft:load` is due.
#[derive(Clone, Debug)]
pub struct Functions {
    pub library: Arc<FunctionLibrary>,
    pub schedule: Schedule,
    /// `ServerFunctionManager.postReload`: set on world load and on each
    /// new library, cleared once `#minecraft:load` has run.
    post_reload: bool,
}

impl Default for Functions {
    fn default() -> Self {
        Self { library: Arc::default(), schedule: Schedule::default(), post_reload: true }
    }
}

impl Functions {
    pub fn new(library: FunctionLibrary, schedule: Schedule) -> Self {
        Self { library: Arc::new(library), schedule, post_reload: true }
    }

    /// `ServerFunctionManager.replaceLibrary` (after `/reload`): the load
    /// tag runs again on the next tick.
    pub fn replace_library(&mut self, library: FunctionLibrary) {
        self.library = Arc::new(library);
        self.post_reload = true;
    }

    /// v1.13 Track 7: the same functions, parsed again with the commands
    /// mods have now. Not a reload: the load tag doesn't run again. Returns
    /// the bytes that were parsed.
    pub fn parse_again(&mut self, packs: &crate::datapack::DataPacks) -> usize {
        let (functions, tags) = (packs.files("function"), packs.files("tags/function"));
        let bytes = functions.iter().chain(&tags).map(|(_, text)| text.len()).sum();
        let library = FunctionLibrary::from_files(functions, tags);
        // The log has them from the first time.
        let (before, now) = (self.library.errors.len(), library.errors.len());
        if now < before {
            log::info!("{} functions and tags load now that mods have added commands", before - now);
        }
        self.library = Arc::new(library);
        bytes
    }

    /// Whether `#minecraft:load` runs on the next tick.
    pub fn load_due(&self) -> bool {
        self.post_reload
    }
}

/// `FunctionArgument`: a function, or `#` and a function tag.
#[derive(Clone, Debug, PartialEq)]
pub enum FunctionRef {
    Function(String),
    Tag(String),
}

impl FunctionRef {
    pub fn id(&self) -> &str {
        match self {
            FunctionRef::Function(id) | FunctionRef::Tag(id) => id,
        }
    }
}

/// `/function`'s macro arguments.
#[derive(Clone, Debug)]
pub enum With {
    /// `<arguments>`: an SNBT compound.
    Arguments(Compound),
    /// `with (block|entity|storage) <source> [<path>]`.
    Data(Box<(DataTarget, Option<NbtPath>)>),
}

/// `/function`, `/return` and `/schedule`.
#[derive(Clone, Debug)]
pub enum FunctionCmd {
    Call(FunctionRef, Option<With>),
    Return(i32),
    ReturnFail,
    ReturnRun(Box<Cmd>),
    Schedule { function: FunctionRef, ticks: i32, replace: bool },
    ScheduleClear(String),
}

impl FunctionCmd {
    /// Java's custom executors and modifiers (`function`, `return`), which
    /// cost nothing themselves and take the source's callback.
    pub fn custom(&self) -> bool {
        !matches!(self, FunctionCmd::Schedule { .. } | FunctionCmd::ScheduleClear(_))
    }

    /// `Cmd::allowed` for `return run`'s command.
    pub fn allowed(&self, level: PermissionLevel) -> bool {
        match self {
            FunctionCmd::ReturnRun(cmd) => cmd.allowed(level),
            _ => true,
        }
    }
}

/// `Identifier.read`: the characters an id may hold, then checked.
pub fn read_id(r: &mut Reader) -> Parse<String> {
    let start = r.at;
    let rest = r.rest();
    let ok = |c: char| c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | ':' | '/' | '.' | '-');
    let end = rest.find(|c| !ok(c)).unwrap_or(rest.len());
    match identifier(&rest[..end]) {
        Some(id) => {
            r.at += end;
            Ok(id)
        }
        None => r.error_at(start, "Invalid ID"),
    }
}

/// `FunctionArgument.parse`.
pub fn function_ref(r: &mut Reader) -> Parse<FunctionRef> {
    // v1.7 Track 6: `SUGGEST_FUNCTION`, the loaded tags and functions.
    if let Some(known) = r.known {
        let short = super::stopwatch::short;
        let tags = known.function_tags.iter().map(|t| format!("#{}", short(t)));
        let ids: Vec<String> = tags.chain(known.functions.iter().map(|f| short(f))).collect();
        r.suggest(r.at, ids);
    }
    if r.eat('#') {
        return Ok(FunctionRef::Tag(read_id(r)?));
    }
    if r.done() {
        return r.incomplete();
    }
    Ok(FunctionRef::Function(read_id(r)?))
}

/// `/function`, `/return` or `/schedule`, after its word.
pub(super) fn parse(word: &str, r: &mut Reader) -> Parse<FunctionCmd> {
    match word {
        "function" => {
            r.space()?;
            let f = function_ref(r)?;
            if !r.more()? {
                return Ok(FunctionCmd::Call(f, None));
            }
            r.suggest(r.at, ["with"]);
            if r.rest().split(' ').next() == Some("with") {
                r.token();
                r.space()?;
                let target = data::target(r)?;
                let path = if r.more()? { Some(NbtPath::parse(r)?) } else { None };
                return Ok(FunctionCmd::Call(f, Some(With::Data(Box::new((target, path))))));
            }
            Ok(FunctionCmd::Call(f, Some(With::Arguments(nbt_path::compound(r)?))))
        }
        "return" => {
            r.space()?;
            r.suggest(r.at, ["fail", "run"]);
            match r.rest().split(' ').next() {
                Some("fail") => {
                    r.token();
                    Ok(FunctionCmd::ReturnFail)
                }
                Some("run") => {
                    r.token();
                    r.space()?;
                    Ok(FunctionCmd::ReturnRun(Box::new(super::parse::command(r)?)))
                }
                _ => Ok(FunctionCmd::Return(r.int(i32::MIN, i32::MAX)?)),
            }
        }
        _ => {
            r.space()?;
            if r.literal(&["clear", "function"])? == "clear" {
                r.space()?;
                // A tag's events are kept under `#id`, as scheduling one names them.
                let tag = r.rest().starts_with('#');
                if tag {
                    r.at += 1;
                }
                let id = read_id(r)?;
                return Ok(FunctionCmd::ScheduleClear(if tag { format!("#{id}") } else { id }));
            }
            r.space()?;
            let function = function_ref(r)?;
            r.space()?;
            let ticks = r.time(0)?;
            let replace = if r.more()? { r.literal(&["append", "replace"])? == "replace" } else { true };
            Ok(FunctionCmd::Schedule { function, ticks, replace })
        }
    }
}

/// `/execute on <relation>`.
pub(super) fn relation(r: &mut Reader) -> Parse<Relation> {
    let names = Relation::ALL.map(Relation::name);
    let word = r.literal(&names)?;
    Ok(Relation::from_name(word).expect("a relation"))
}

/// `ResourceArgument.getSummonableEntityType` for both summon forms.
pub(super) fn summonable(r: &mut Reader) -> Parse<SummonType> {
    use crate::entity::objects::Object;
    let at = r.at;
    let carts = super::carts::KINDS.iter().map(|(id, _)| (*id).into());
    r.suggest(
        at,
        Summoned::ids()
            .chain(["lightning_bolt".into()])
            .chain(carts)
            .chain(super::displays::ids())
            .chain(Object::ids()),
    );
    let id = r.id()?;
    if let Some(mob) = Summoned::from_id(id) {
        return Ok(SummonType::Mob(Some(mob)));
    }
    if let Some(cart) = super::carts::from_id(id) {
        return Ok(SummonType::Cart(cart));
    }
    if let Some(kind) = crate::entity::display::Kind::from_id(id) {
        return Ok(SummonType::Display(kind));
    }
    if let Some(object) = Object::from_id(id) {
        return Ok(SummonType::Object(object));
    }
    match id {
        "lightning_bolt" => Ok(SummonType::Mob(None)),
        "player" | "fishing_bobber" => r.error_at(at, format!("Can't summon entity of type {}", full_id(id))),
        _ => r.error_at(at, format!("Can't find element '{}' of type 'minecraft:entity_type'", full_id(id))),
    }
}

/// `Component.translationArg` for a list of ids (`ComponentUtils.formatList`).
fn id_list(ids: &[&str]) -> String {
    ids.join(", ")
}

impl Server<'_> {
    /// The library the commands run with (empty without one).
    fn library(&self) -> Arc<FunctionLibrary> {
        self.functions.as_ref().map(|f| f.library.clone()).unwrap_or_default()
    }

    /// `FunctionArgument.getFunctionCollection`.
    fn functions_for(&self, f: &FunctionRef) -> Result<Vec<Arc<CommandFunction>>, String> {
        let lib = self.library();
        match f {
            FunctionRef::Function(id) => {
                lib.function(id).map(|f| vec![f.clone()]).ok_or_else(|| format!("Unknown function {id}"))
            }
            FunctionRef::Tag(id) => Ok(lib.tag(id).to_vec()),
        }
    }

    /// `/function`, `/return` and `/schedule`.
    pub(super) fn function_command(&mut self, source: &Source, cmd: &FunctionCmd) -> Result<i32, String> {
        match cmd {
            FunctionCmd::Call(f, with) => self.call_command(source, f, with.as_ref()),
            FunctionCmd::Return(v) => {
                // `ReturnValueCustomExecutor`.
                let callback = self.exec.take_pending();
                self.fire(&callback, true, *v);
                self.frame_return(true, *v);
                self.exec.outcome = Some(Outcome::Handled);
                Ok(*v)
            }
            FunctionCmd::ReturnFail => {
                let callback = self.exec.take_pending();
                self.fire(&callback, false, 0);
                self.frame_return(false, 0);
                self.exec.outcome = Some(Outcome::Handled);
                Ok(0)
            }
            FunctionCmd::ReturnRun(cmd) => self.return_run(source, cmd),
            FunctionCmd::Schedule { function, ticks, replace } => {
                self.exec.cost();
                // The function is found before the time is checked.
                let functions = self.functions_for(function)?;
                if *ticks == 0 {
                    return Err("Can't schedule for current tick".into());
                }
                let at = self.game_time() + i64::from(*ticks);
                let Some(state) = self.functions.as_deref_mut() else {
                    return Err("Functions aren't available here".into());
                };
                let (id, line) = match function {
                    FunctionRef::Function(id) => {
                        if functions.first().is_some_and(|f| f.is_macro()) {
                            return Err("Can't schedule a macro".into());
                        }
                        let line = format!("Scheduled function '{id}' in {ticks} tick(s) at gametime {at}");
                        (id.clone(), line)
                    }
                    FunctionRef::Tag(id) => {
                        (format!("#{id}"), format!("Scheduled tag '{id}' in {ticks} tick(s) at gametime {at}"))
                    }
                };
                if *replace {
                    state.schedule.remove(&id);
                }
                let callback = match function {
                    FunctionRef::Function(f) => ScheduledCallback::Function(f.clone()),
                    FunctionRef::Tag(t) => ScheduledCallback::Tag(t.clone()),
                };
                state.schedule.schedule(&id, at, callback);
                self.say(line);
                Ok(at.rem_euclid(i64::from(i32::MAX)) as i32)
            }
            FunctionCmd::ScheduleClear(id) => {
                self.exec.cost();
                let removed = self.functions.as_deref_mut().map_or(0, |f| f.schedule.remove(id));
                if removed == 0 {
                    return Err(format!("No schedules with ID {id}"));
                }
                self.say(format!("Removed {removed} schedule(s) with ID {id}"));
                Ok(removed as i32)
            }
        }
    }

    /// The game time (`Level.getGameTime`), the clock the players' level
    /// keeps.
    pub fn game_time(&self) -> i64 {
        self.level_of(self.dimension).map_or(0, |l| self.levels[l].world.maps.game_ticks as i64)
    }

    /// `FunctionCommand.FunctionCustomExecutor.runGuarded`.
    fn call_command(&mut self, source: &Source, f: &FunctionRef, with: Option<&With>) -> Result<i32, String> {
        let functions = self.functions_for(f)?;
        if functions.is_empty() {
            return Err(format!("Can't find any functions for name {}", f.id()));
        }
        let arguments = match with {
            None => None,
            Some(With::Arguments(c)) => Some(c.clone()),
            Some(With::Data(data)) => {
                let (target, path) = &**data;
                let a = self.accessor(source, target)?;
                let data = self.data_of(&a)?;
                match path {
                    None => Some(data),
                    Some(path) => {
                        let mut found = path.get(&Tag::Compound(data))?;
                        if found.len() > 1 {
                            return Err("This argument accepts a single NBT value".into());
                        }
                        match found.remove(0) {
                            Tag::Compound(c) => Some(c),
                            other => {
                                return Err(format!("Invalid argument type: {}. Expected Compound", other.type_name()));
                            }
                        }
                    }
                }
            }
        };
        let ids: Vec<&str> = functions.iter().map(|f| f.id.as_str()).collect();
        self.say(match ids[..] {
            [one] => format!("Running function {one}"),
            _ => format!("Running functions {}", id_list(&ids)),
        });
        // `modifySenderForExecution`: silent, at level 2 or more.
        let runner = Source { level: source.level.max(self.function_level), ..*source };
        self.queue_functions(&functions, arguments.as_ref(), runner)
    }

    /// `/return run`: the command's result is the function's.
    fn return_run(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        // `ReturnFromCommandCustomModifier`: the rest of the frame goes now.
        let control = self.exec.frame().control;
        self.discard(control);
        let source_callback = self.exec.take_pending();
        let before = self.exec.return_to.replace(source_callback.clone());
        self.exec.pending = Some(source_callback.clone());
        let result = self.execute(source, cmd);
        self.exec.pending = None;
        self.exec.return_to = before;
        let handled = self.exec.outcome.take().is_some();
        if !handled && !matches!(cmd, Cmd::Execute(..)) {
            let (success, n) = match &result {
                Ok(n) => (true, *n),
                Err(_) => (false, 0),
            };
            let frame = exec::Callback::Frame(self.exec.frame());
            self.fire(&exec::Callback::Chain(Box::new(source_callback), Box::new(frame)), success, n);
        }
        // The other sources of an `/execute` around it are dropped.
        self.exec.halted = true;
        self.exec.outcome = Some(Outcome::Handled);
        result.map(|_| 0)
    }

    /// `/execute on`: the entities `rel` leads to from `s`'s entity.
    pub(super) fn related(&self, s: &Source, rel: Relation) -> Vec<Source> {
        let Some(t) = s.entity else { return Vec::new() };
        let (level, found) = match t {
            Target::Player(i) => {
                let Some(l) = self.player_level(i) else { return Vec::new() };
                let vehicle = self.players[i].session.player.vehicle;
                (l, self.levels[l].entities.player_related(vehicle, rel))
            }
            Target::Entity(l, k) => {
                if !self.exists(t) {
                    return Vec::new();
                }
                if rel == Relation::Origin {
                    let id = crate::entity::relations::Reference::Origin(k).uuid(self.levels[l].entities);
                    if id.is_some() {
                        return self
                            .referenced_origin(l, k, id)
                            .into_iter()
                            .map(|t| Source { entity: Some(t), ..*s })
                            .collect();
                    }
                }
                (l, self.levels[l].entities.related(k, rel))
            }
        };
        let player = |id| self.players.iter().position(|p| p.session.id == id).map(Target::Player);
        found
            .into_iter()
            .filter_map(|r| match r {
                // ExecuteCommand excludes removed entities. A native
                // player link, like a UUID, can follow a player across
                // levels only once the player is present again.
                Related::Player(id) => player(id).filter(|&p| self.in_level(p, self.dimension_of(p))),
                Related::Profile(uuid) if rel == Relation::Owner => self.referenced_living(level, uuid),
                // Interaction uses Level.getPlayerByUUID, restricted to
                // current members of the interaction's own level.
                Related::Profile(uuid) => (0..self.players.len())
                    .find(|&i| {
                        self.in_level(Target::Player(i), self.levels[level].dimension)
                            && self.players[i].session.profile_uuid == uuid
                    })
                    .map(Target::Player),
                Related::Entity(k) => Some(Target::Entity(level, k)),
            })
            .filter(|t| self.exists(*t))
            .map(|t| Source { entity: Some(t), ..*s })
            .collect()
    }

    /// `/execute summon`: a new entity where the source is, which becomes
    /// the source (`SummonCommand.createEntity` with no NBT).
    pub(super) fn summon_source(&mut self, s: &Source, kind: SummonType) -> Result<Source, String> {
        let level = self.source_level(s)?;
        let target = match kind {
            SummonType::Mob(mob) => self.summon_at(level, s.pos, mob, None)?.1,
            SummonType::Cart(cart) => {
                self.summonable_at(level, s.pos)?;
                let entities = &mut *self.levels[level].entities;
                entities.spawn_cart(cart, s.pos);
                Target::Entity(level, Key::Cart(entities.minecarts.len() - 1))
            }
            SummonType::Display(kind) => self.new_display(s, kind, s.pos, None)?,
            SummonType::Object(object) => self.summon_object_at(level, object, s.pos, None)?,
        };
        Ok(Source { entity: Some(target), ..*s })
    }

    /// `ServerFunctionManager.tick`: `#minecraft:load` once after a load or
    /// reload, then `#minecraft:tick`, each function a run of its own as
    /// the server (`getGameLoopSender`) from the world spawn.
    pub fn tick_functions(&mut self, spawn: IVec3) {
        let Some(state) = self.functions.as_deref_mut() else { return };
        let load = std::mem::take(&mut state.post_reload);
        let lib = state.library.clone();
        if load {
            for f in lib.tag(LOAD_TAG) {
                self.run_function(f, spawn);
            }
        }
        for f in lib.tag(TICK_TAG) {
            self.run_function(f, spawn);
        }
    }

    /// `TimerQueue.tick`: the scheduled functions due by `now`, each run
    /// as the server.
    pub fn run_scheduled(&mut self, now: i64, spawn: IVec3) {
        loop {
            let Some(state) = self.functions.as_deref_mut() else { return };
            let Some(event) = state.schedule.pop_due(now) else { return };
            let lib = state.library.clone();
            match &event.callback {
                ScheduledCallback::Function(id) => {
                    if let Some(f) = lib.function(id) {
                        self.run_function(f, spawn);
                    }
                }
                ScheduledCallback::Tag(id) => {
                    for f in lib.tag(id) {
                        self.run_function(f, spawn);
                    }
                }
            }
        }
    }

    /// `ServerFunctionManager.execute`: one function as the game loop's
    /// sender, at level 2 and silent. A macro function fails to start, as
    /// it has no arguments.
    pub fn run_function(&mut self, f: &CommandFunction, spawn: IVec3) {
        let Ok(lines) = f.instantiate(None) else { return };
        let source = self.server_source(spawn, self.function_level);
        let before = self.source_name.replace("Server".into());
        self.run_function_lines(lines, &source);
        self.source_name = before;
        self.finish();
    }

    /// v1.7 Track 1: an advancement's `function` reward
    /// (`AdvancementRewards.grant`): the function as `player`, silent. Java
    /// runs it at level 2, but its commands were parsed (and their levels
    /// checked) at `function-permission-level` when the function loaded;
    /// running at that level gives the same outcome (v1.11 Track 2). False
    /// when no such function is loaded.
    pub fn run_function_as(&mut self, id: &str, player: usize) -> bool {
        let lib = self.library();
        let Some(f) = identifier(id).and_then(|id| lib.function(&id).cloned()) else { return false };
        let Ok(lines) = f.instantiate(None) else { return false };
        let source = self.source(player, self.function_level);
        self.run_function_lines(lines, &source);
        self.finish();
        true
    }

    /// Runs a function by id from outside a command (tests, tools): as
    /// [`Server::run_function`], `false` when there is no such function.
    pub fn run_function_id(&mut self, id: &str, spawn: IVec3) -> bool {
        let lib = self.library();
        let Some(f) = identifier(id).and_then(|id| lib.function(&id).cloned()) else { return false };
        self.run_function(&f, spawn);
        true
    }
}
