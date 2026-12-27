//! Runs mod code with wasmi, an interpreter: one instance for each half of
//! each mod, with its own memory, fuel and saved state, and the functions of
//! module `voxelcraft` it may call ([the design](../../docs/mods.md)).
//!
//! Pointers are 32-bit: wasmi is built without 64-bit memories.
//!
//! Whatever goes wrong in here ends in a [`String`] that says why, and the
//! caller stops that one mod.
//!
//! An instance can't hold the game, which is only lent for a while. So
//! `call`, `block_get` and `block_set` pause the mod: they note what it asked
//! for and leave the interpreter, [`drive`] does the work with the game in
//! hand, and the mod goes on with the result.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use glam::IVec3;
use serde_json::Value;
use wasmi::errors::{HostError, LimiterError};
use wasmi::{
    Caller, CompilationMode, Config, Engine, Error, ExternType, Linker, Memory, Module, ResourceLimiter, Store,
    StoreLimits, StoreLimitsBuilder, TrapCode, TypedFunc, TypedResumableCall, Val, ValType,
};

use super::events::Subscriptions;
use super::ops::timer::Timers;
use super::ops::{self, Access, Ctx};
use super::storage::Storage;
use super::{Extensions, Mod, Side, WorldInfo, limits};
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::custom_dimension::Custom;
use crate::world::terrain::Dimension;

/// The module every import comes from.
const MODULE: &str = "voxelcraft";

static ENGINE: LazyLock<Engine> = LazyLock::new(|| {
    let mut config = Config::default();
    config
        .consume_fuel(true)
        // Compiling on first use would charge that call for it, and a mod
        // must cost the same every time.
        .compilation_mode(CompilationMode::Eager)
        .set_max_recursion_depth(limits::CALL_DEPTH)
        .set_max_stack_height(limits::STACK_CELLS)
        .ignore_custom_sections(true)
        .wasm_multi_memory(false)
        .wasm_custom_page_sizes(false);
    Engine::new(&config)
});

use ValType::{I32, I64};

/// The functions a mod may import: name, parameters and results.
const IMPORTS: [(&str, &[ValType], &[ValType]); 7] = [
    ("call", &[I32, I32], &[I32]),
    ("read", &[I32, I32], &[I32]),
    ("answer", &[I32, I32], &[]),
    ("log", &[I32, I32, I32], &[]),
    ("block_get", &[I32, I32, I32, I32], &[I32]),
    ("block_set", &[I32, I32, I32, I32, I32], &[I32]),
    ("random", &[], &[I64]),
];

/// The functions it must export.
const EXPORTS: [(&str, &[ValType], &[ValType]); 3] =
    [("vc_api", &[], &[I32]), ("vc_init", &[], &[]), ("vc_event", &[I32], &[])];

/// A checked and compiled `.wasm` file, shared by every world of a launch.
#[derive(Clone)]
pub(super) struct Code(Module);

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Code")
    }
}

impl Code {
    /// Compiles a module and checks what it imports and exports. The error
    /// follows the file's name.
    pub fn compile(bytes: &[u8]) -> Result<Code, String> {
        if !bytes.starts_with(b"\0asm") {
            return Err("isn't a WebAssembly module".into());
        }
        bounds(bytes)?;
        let module = Module::new(&ENGINE, bytes).map_err(|e| format!("isn't valid: {}", short(&e.to_string())))?;
        for import in module.imports() {
            let name = short(import.name());
            if import.module() != MODULE {
                return Err(format!("needs \"{}\" from \"{}\", which no mod has", name, short(import.module())));
            }
            let Some((_, params, results)) = IMPORTS.iter().find(|(n, ..)| *n == import.name()) else {
                return Err(format!("needs \"{name}\", which this version doesn't have"));
            };
            if !import.ty().func().is_some_and(|f| f.params() == *params && f.results() == *results) {
                return Err(format!("uses \"{name}\" with the wrong parameters"));
            }
        }
        for (name, params, results) in EXPORTS {
            match module.get_export(name) {
                Some(ExternType::Func(f)) if f.params() == params && f.results() == results => {}
                Some(_) => return Err(format!("exports \"{name}\" with the wrong type")),
                None => return Err(format!("doesn't export \"{name}\"")),
            }
        }
        if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
            return Err("doesn't export its \"memory\"".into());
        }
        Ok(Code(module))
    }

    /// The names of the functions it imports.
    pub fn imports(&self) -> Vec<&str> {
        self.0.imports().map(|i| i.name()).collect()
    }
}

/// Refuses a module that is small and would be slow or large to compile. wasmi
/// has such a set of its own, which can't be changed and refuses some mods
/// built without optimisation.
fn bounds(bytes: &[u8]) -> Result<(), String> {
    use wasmparser::{Parser, Payload};
    let most = |what: &str, has: u32, most: u32| match has > most {
        true => Err(format!("has {has} {what}, and a mod may have {most}")),
        false => Ok(()),
    };
    let invalid = |e: wasmparser::BinaryReaderError| format!("isn't valid: {}", short(&e.to_string()));
    for part in Parser::new(0).parse_all(bytes) {
        match part.map_err(invalid)? {
            Payload::TypeSection(types) => {
                for ty in types.into_iter_err_on_gc_types() {
                    let ty = ty.map_err(invalid)?;
                    if ty.params().len().max(ty.results().len()) > limits::PARAMETERS {
                        return Err(format!(
                            "has a function with more than {} parameters or results",
                            limits::PARAMETERS
                        ));
                    }
                }
            }
            Payload::FunctionSection(s) => most("functions", s.count(), limits::FUNCTIONS)?,
            Payload::TableSection(s) => most("tables", s.count(), limits::TABLES)?,
            Payload::GlobalSection(s) => most("globals", s.count(), limits::SEGMENTS)?,
            Payload::ElementSection(s) => most("element segments", s.count(), limits::SEGMENTS)?,
            Payload::DataSection(s) => most("data segments", s.count(), limits::SEGMENTS)?,
            // An average says nothing about a handful of tiny functions.
            Payload::CodeSectionStart { count, size, .. }
                if size >= limits::FUNCTION_BYTES_FROM && size / count.max(1) < limits::FUNCTION_BYTES =>
            {
                return Err(format!(
                    "has functions of less than {} bytes on average, which no compiler makes",
                    limits::FUNCTION_BYTES
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Text from a mod or about its code, short and on one line.
fn short(text: &str) -> String {
    const MOST: usize = 200;
    let line: String = text.chars().take(MOST).flat_map(char::escape_debug).collect();
    if text.chars().nth(MOST).is_some() { line + "…" } else { line }
}

/// One half of one mod in one world: everything of it that isn't in its
/// memory. Operations reach it as `ctx.me`.
pub struct Me {
    package: Arc<Mod>,
    side: Side,
    pub storage: Storage,
    pub timers: Timers,
    pub subscriptions: Subscriptions,
    /// What other parts of the game keep for this mod while it runs.
    pub ext: Extensions,
    rng: u64,
    log_lines: u32,
}

impl Me {
    pub(super) fn new(package: Arc<Mod>, side: Side, storage: Storage, world: &WorldInfo) -> Me {
        // FNV-1a over the id, on top of the seed; `random` mixes it.
        let mut rng = world.seed ^ 0xcbf2_9ce4_8422_2325;
        for b in package.id().bytes() {
            rng = (rng ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        Me {
            package,
            side,
            storage,
            timers: Timers::default(),
            subscriptions: Subscriptions::default(),
            ext: Extensions::default(),
            rng,
            log_lines: limits::LOG_LINES,
        }
    }

    pub fn id(&self) -> &str {
        self.package.id()
    }

    /// The mod's package and manifest.
    pub fn package(&self) -> &Arc<Mod> {
        &self.package
    }

    pub fn side(&self) -> Side {
        self.side
    }

    /// `SplittableRandom`'s generator (splitmix64).
    fn random(&mut self) -> u64 {
        self.rng = self.rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub(super) fn begin_tick(&mut self) {
        self.log_lines = (self.log_lines + limits::LOG_LINES_PER_TICK).min(limits::LOG_LINES);
    }

    /// Writes a line of the mod's to the log, unless it writes too many.
    fn log(&mut self, level: i32, text: &[u8]) {
        if self.log_lines == 0 {
            return;
        }
        self.log_lines -= 1;
        let level = match level {
            0 => log::Level::Error,
            1 => log::Level::Warn,
            2 => log::Level::Info,
            _ => log::Level::Debug,
        };
        let line: String = String::from_utf8_lossy(text)
            .chars()
            .take(limits::LOG_CHARS)
            .flat_map(|c| if c.is_control() { c.escape_debug().collect() } else { vec![c] })
            .collect();
        log::log!(target: "voxelcraft::mods", level, "[{}] {line}", self.id());
        if self.log_lines == 0 {
            log::warn!(target: "voxelcraft::mods", "[{}] writes too much to the log; some of it is left out", self.id());
        }
    }

    /// What is left of a mod that stopped: its data, to be saved.
    pub(super) fn quiet(&mut self) {
        self.timers = Timers::default();
        self.subscriptions = Subscriptions::default();
        self.subscriptions.changed = true;
        self.ext = Extensions::default();
    }
}

/// What a mod waits for while it is paused.
enum Request {
    /// An operation, or `None` when the request was too long to read.
    Call(Option<Vec<u8>>),
    BlockGet(Option<Dimension>, IVec3),
    BlockSet(Option<Dimension>, IVec3, i32),
}

/// What an instance's store holds.
pub(super) struct Host {
    me: Me,
    limits: Limits,
    /// Unset until the module is in place: its start function may not call
    /// the game.
    memory: Option<Memory>,
    /// The event or reply `read` hands over.
    pending: Vec<u8>,
    answer: Option<Vec<u8>>,
    request: Option<Request>,
}

/// The memory all instances of one world and side have, in bytes.
pub(super) type Pool = Arc<AtomicUsize>;

/// An instance's own limits, and its share of what all of them may have.
struct Limits {
    own: StoreLimits,
    pool: Pool,
    held: usize,
    /// It was the pool that refused, not the mod's own limit.
    pool_empty: bool,
}

impl ResourceLimiter for Limits {
    fn memory_growing(&mut self, now: usize, wanted: usize, most: Option<usize>) -> Result<bool, LimiterError> {
        // Past the memory's own maximum it won't grow, whatever this says.
        if !self.own.memory_growing(now, wanted, most)? || most.is_some_and(|m| wanted > m) {
            return Ok(false);
        }
        let more = wanted.saturating_sub(now);
        let all = (limits::MEMORY_ALL_MIB as usize) << 20;
        let take = |used: usize| used.checked_add(more).filter(|n| *n <= all);
        if self.pool.try_update(Ordering::Relaxed, Ordering::Relaxed, take).is_err() {
            self.pool_empty = true;
            return Err(LimiterError::ResourceLimiterDeniedAllocation);
        }
        self.held += more;
        Ok(true)
    }

    fn table_growing(&mut self, now: usize, wanted: usize, most: Option<usize>) -> Result<bool, LimiterError> {
        self.own.table_growing(now, wanted, most)
    }

    fn instances(&self) -> usize {
        self.own.instances()
    }

    fn tables(&self) -> usize {
        self.own.tables()
    }

    fn memories(&self) -> usize {
        self.own.memories()
    }
}

impl Drop for Limits {
    fn drop(&mut self) {
        self.pool.fetch_sub(self.held, Ordering::Relaxed);
    }
}

/// Leaves the interpreter until [`drive`] has served [`Host::request`].
#[derive(Debug)]
struct Pause;

/// Stops the mod, with the reason.
#[derive(Debug)]
struct Stop(String);

impl fmt::Display for Pause {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("it is waiting for the game")
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl HostError for Pause {}
impl HostError for Stop {}

fn stop(reason: impl Into<String>) -> Error {
    Error::host(Stop(reason.into()))
}

const NO_FUEL: &str = "it ran out of fuel: it did too much at once, or never finished";

/// [`NO_FUEL`] for a mod whose earlier work left it less than one event's.
const TIRED: &str = "it ran out of fuel: it did too much for too many ticks in a row";

fn charge(caller: &mut Caller<Host>, fuel: u64) -> Result<(), Error> {
    let left = caller.get_fuel()?.checked_sub(fuel).ok_or_else(|| stop(NO_FUEL))?;
    caller.set_fuel(left)
}

fn memory(caller: &Caller<Host>) -> Result<Memory, Error> {
    caller.data().memory.ok_or_else(|| stop("it called the game from its start function; use vc_init"))
}

fn range(ptr: u32, len: usize) -> std::ops::Range<usize> {
    let ptr = ptr as usize;
    ptr..ptr.saturating_add(len)
}

/// The mod's `len` bytes at `ptr`.
fn bytes_at<'a>(caller: &'a Caller<Host>, ptr: u32, len: u32) -> Result<&'a [u8], Error> {
    let data = memory(caller)?.data(caller);
    data.get(range(ptr, len as usize)).ok_or_else(|| stop("it passed the game a pointer outside its memory"))
}

/// The level `block_get` and `block_set` call `level`: a built-in's code, or
/// a custom level's handle after them.
pub(super) fn dimension(level: i32) -> Option<Dimension> {
    let level = u16::try_from(level).ok()?;
    match Dimension::BUILTINS.get(usize::from(level)) {
        Some(&d) => Some(d),
        None => Custom::from_index(level - Dimension::BUILTINS.len() as u16).map(Dimension::Custom),
    }
}

/// The number [`dimension`] reads as `d`.
pub(super) fn level_number(d: Dimension) -> i32 {
    match d {
        Dimension::Overworld => 0,
        Dimension::Nether => 1,
        Dimension::End => 2,
        Dimension::Custom(c) => Dimension::BUILTINS.len() as i32 + i32::from(c.index()),
    }
}

fn pause(caller: &mut Caller<Host>, request: Request) -> Error {
    caller.data_mut().request = Some(request);
    Error::host(Pause)
}

static LINKER: LazyLock<Linker<Host>> = LazyLock::new(|| {
    let mut linker = Linker::new(&ENGINE);
    link(&mut linker).expect("every import has its own name");
    linker
});

fn link(linker: &mut Linker<Host>) -> Result<(), wasmi::errors::LinkerError> {
    type C<'a> = Caller<'a, Host>;
    linker.func_wrap(MODULE, "call", |mut caller: C, ptr: u32, len: u32| -> Result<i32, Error> {
        let request = bytes_at(&caller, ptr, len)?;
        let request = (request.len() <= limits::MESSAGE_BYTES).then(|| request.to_vec());
        let read = request.as_ref().map_or(0, Vec::len) as u64;
        charge(&mut caller, limits::CALL_FUEL + limits::BYTE_FUEL * read)?;
        Err(pause(&mut caller, Request::Call(request)))
    })?;
    linker.func_wrap(MODULE, "read", |mut caller: C, ptr: u32, cap: u32| -> Result<i32, Error> {
        charge(&mut caller, limits::SMALL_FUEL)?;
        let (data, host) = memory(&caller)?.data_and_store_mut(&mut caller);
        let n = host.pending.len().min(cap as usize);
        let to = data.get_mut(range(ptr, n)).ok_or_else(|| stop("it passed the game a pointer outside its memory"))?;
        to.copy_from_slice(&host.pending[..n]);
        host.pending.clear();
        Ok(n as i32)
    })?;
    linker.func_wrap(MODULE, "answer", |mut caller: C, ptr: u32, len: u32| -> Result<(), Error> {
        let answer = bytes_at(&caller, ptr, len)?;
        if answer.len() > limits::MESSAGE_BYTES {
            return Err(stop("its answer was too long"));
        }
        let answer = answer.to_vec();
        charge(&mut caller, limits::SMALL_FUEL + limits::BYTE_FUEL * u64::from(len))?;
        caller.data_mut().answer = Some(answer);
        Ok(())
    })?;
    linker.func_wrap(MODULE, "log", |mut caller: C, level: i32, ptr: u32, len: u32| -> Result<(), Error> {
        charge(&mut caller, limits::LOG_FUEL)?;
        let line = bytes_at(&caller, ptr, len)?;
        // Four bytes are the longest character.
        let line = line[..line.len().min(4 * limits::LOG_CHARS)].to_vec();
        caller.data_mut().me.log(level, &line);
        Ok(())
    })?;
    linker.func_wrap(
        MODULE,
        "block_get",
        |mut caller: C, level: i32, x: i32, y: i32, z: i32| -> Result<i32, Error> {
            memory(&caller)?;
            charge(&mut caller, limits::BLOCK_GET_FUEL)?;
            Err(pause(&mut caller, Request::BlockGet(dimension(level), IVec3::new(x, y, z))))
        },
    )?;
    linker.func_wrap(
        MODULE,
        "block_set",
        |mut caller: C, level: i32, x: i32, y: i32, z: i32, state: i32| -> Result<i32, Error> {
            memory(&caller)?;
            charge(&mut caller, limits::BLOCK_SET_FUEL)?;
            Err(pause(&mut caller, Request::BlockSet(dimension(level), IVec3::new(x, y, z), state)))
        },
    )?;
    linker.func_wrap(MODULE, "random", |mut caller: C| -> Result<i64, Error> {
        charge(&mut caller, limits::SMALL_FUEL)?;
        Ok(caller.data_mut().me.random() as i64)
    })?;
    Ok(())
}

/// The block state `n` names, if there is one.
pub(super) fn state(n: i64) -> Option<Block> {
    let b = Block(u16::try_from(n).ok().filter(|n| usize::from(*n) < STATE_CAPACITY)?);
    (b == Block::AIR || crate::commands::blocks::state_java_id(b).is_some()).then_some(b)
}

/// The world of `level` where `pos` can be read and changed.
fn loaded<'a>(
    game: &'a mut Option<Access>,
    level: Option<Dimension>,
    pos: IVec3,
) -> Option<&'a mut crate::world::World> {
    let levels = &mut game.as_mut()?.server.levels;
    let world = &mut *levels.iter_mut().find(|l| Some(l.dimension) == level)?.world;
    (world.contains_y(pos.y) && world.is_loaded(pos)).then_some(world)
}

/// Does what a paused mod asked for and says what it gets back.
fn serve(store: &mut Store<Host>, game: &mut Option<Access>, env: &Env) -> Result<i32, String> {
    let fuel = store.get_fuel().unwrap_or(0);
    let host = store.data_mut();
    match host.request.take() {
        Some(Request::Call(request)) => {
            let mut ctx = Ctx::new(&mut host.me, game.as_mut().map(Access::lend), env, fuel);
            let reply = crate::interned::for_a_mod(|| ops::run(&mut ctx, request.as_deref()));
            let left = ctx.fuel_left();
            host.pending = reply.map_err(|_| NO_FUEL.to_owned())?;
            let len = host.pending.len() as i32;
            store.set_fuel(left).map_err(|e| e.to_string())?;
            Ok(len)
        }
        Some(Request::BlockGet(level, pos)) => {
            Ok(loaded(game, level, pos).and_then(|w| w.get_block(pos)).map_or(-1, |b| i32::from(b.0)))
        }
        Some(Request::BlockSet(level, pos, to)) => match (loaded(game, level, pos), state(i64::from(to))) {
            (Some(world), Some(block)) => {
                let old = world.get_block(pos);
                // Writing what is there already does nothing at all.
                if old == Some(block) {
                    return Ok(0);
                }
                world.settle_light();
                let before = world.light_visits();
                world.set_block_by_command(pos, block);
                let changed = world.get_block(pos) != old;
                // One lamp in the open costs as much as hundreds of stones.
                let light = (world.light_visits() - before) * limits::LIGHT_CELL_FUEL;
                store.set_fuel(fuel.checked_sub(light).ok_or(NO_FUEL)?).map_err(|e| e.to_string())?;
                Ok(i32::from(changed))
            }
            _ => Ok(-1),
        },
        None => Err("it stopped for no reason".into()),
    }
}

/// Runs an exported function to its end, serving what it asks for.
fn drive<P: wasmi::WasmParams>(
    store: &mut Store<Host>,
    func: &TypedFunc<P, ()>,
    params: P,
    mut game: Option<Access>,
    env: &Env,
) -> Result<(), String> {
    let mut call = func.call_resumable(&mut *store, params);
    loop {
        match call {
            Ok(TypedResumableCall::Finished(())) => return Ok(()),
            Ok(TypedResumableCall::OutOfFuel(_)) => return Err(NO_FUEL.into()),
            Ok(TypedResumableCall::HostTrap(paused)) if paused.host_error().downcast_ref::<Pause>().is_some() => {
                let reply = serve(store, &mut game, env)?;
                call = paused.resume(&mut *store, &[Val::I32(reply)]);
            }
            Ok(TypedResumableCall::HostTrap(stopped)) => return Err(reason(stopped.host_error(), store)),
            Err(e) => return Err(reason(&e, store)),
        }
    }
}

/// Why a mod's code stopped, for the player and its author.
fn reason(e: &Error, store: &Store<Host>) -> String {
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => NO_FUEL.into(),
        Some(TrapCode::GrowthOperationLimited) if store.data().limits.pool_empty => {
            format!("it needs more memory, and all mods together have used their {} MiB", limits::MEMORY_ALL_MIB)
        }
        Some(TrapCode::GrowthOperationLimited) => {
            format!("it needs more memory than its {} MiB", store.data().me.package.manifest().memory_mib)
        }
        Some(TrapCode::StackOverflow) => "its calls went too deep".into(),
        Some(TrapCode::UnreachableCodeReached) => "it crashed; its last lines in the log may say why".into(),
        Some(code) => format!("it crashed: {code}"),
        None => match e.downcast_ref::<Stop>() {
            Some(stop) => stop.0.clone(),
            None => format!("it crashed: {}", short(&e.to_string())),
        },
    }
}

/// What every operation may read, whatever the mod is doing.
pub(super) struct Env<'a> {
    pub world: &'a WorldInfo,
    pub mods: &'a [Arc<Mod>],
    pub tick: u64,
    /// `vc_init` is running.
    pub starting: bool,
    pub local: &'a ops::client::Local,
}

/// A mod's running code.
pub(super) struct Instance {
    store: Store<Host>,
    event: TypedFunc<i32, ()>,
}

impl Instance {
    /// Starts the code and runs `vc_init`, on one event's fuel. What the mod
    /// stored comes back even if it fails.
    pub fn start(code: &Code, me: Me, pool: &Pool, env: &Env) -> Result<Instance, Box<(Me, String)>> {
        let own = StoreLimitsBuilder::new()
            .memory_size((me.package.manifest().memory_mib as usize) << 20)
            .table_elements(limits::TABLE_ELEMENTS)
            .instances(1)
            .memories(1)
            // So a mod that wants too much is told so, not that it crashed.
            .trap_on_grow_failure(true)
            .build();
        let limits = Limits { own, pool: pool.clone(), held: 0, pool_empty: false };
        let host = Host { me, limits, memory: None, pending: Vec::new(), answer: None, request: None };
        let mut store = Store::new(&ENGINE, host);
        store.limiter(|host| &mut host.limits);
        match Self::init(code, &mut store, env) {
            Ok(event) => Ok(Instance { store, event }),
            Err(reason) => Err(Box::new((store.into_data().me, reason))),
        }
    }

    fn init(code: &Code, store: &mut Store<Host>, env: &Env) -> Result<TypedFunc<i32, ()>, String> {
        store.set_fuel(limits::EVENT_FUEL).map_err(|e| e.to_string())?;
        let instance = LINKER.instantiate_and_start(&mut *store, &code.0).map_err(|e| reason(&e, store))?;
        let missing = |e: Error| short(&e.to_string());
        let api = instance.get_typed_func::<(), i32>(&*store, "vc_api").map_err(missing)?;
        let init = instance.get_typed_func::<(), ()>(&*store, "vc_init").map_err(missing)?;
        let event = instance.get_typed_func::<i32, ()>(&*store, "vc_event").map_err(missing)?;
        // Before it has its memory, so `vc_api` can only answer.
        let api = api.call(&mut *store, ()).map_err(|e| reason(&e, store))?;
        if api != limits::API {
            return Err(format!("its code was built for mod API {api}, and this version has {}", limits::API));
        }
        let memory = instance.get_memory(&*store, "memory").ok_or("it has no memory")?;
        store.data_mut().memory = Some(memory);
        drive(store, &init, (), None, env)?;
        Ok(event)
    }

    /// Hands the mod one event and returns its answer. `fuel` is what it has
    /// left this tick, and goes down by what it used.
    pub fn event(
        &mut self,
        event: &[u8],
        game: Option<Access>,
        env: &Env,
        fuel: &mut u64,
    ) -> Result<Option<Value>, String> {
        let given = (*fuel).min(limits::EVENT_FUEL);
        self.store.set_fuel(given).map_err(|e| e.to_string())?;
        let host = self.store.data_mut();
        host.pending.clear();
        host.pending.extend_from_slice(event);
        host.answer = None;
        let len = event.len() as i32;
        let done = drive(&mut self.store, &self.event, len, game, env);
        let left = self.store.get_fuel().unwrap_or(0);
        *fuel -= given.saturating_sub(left);
        // The author has to know which of the two limits it was.
        done.map_err(|why| if why == NO_FUEL && given < limits::EVENT_FUEL { TIRED.to_owned() } else { why })?;
        let host = self.store.data_mut();
        // A large event or reply isn't kept around.
        host.pending = Vec::new();
        match host.answer.take() {
            Some(answer) => {
                serde_json::from_slice(&answer).map(Some).map_err(|_| "its answer wasn't valid JSON".into())
            }
            None => Ok(None),
        }
    }

    /// The fuel its last event, or `vc_init`, left over.
    pub fn fuel_left(&self) -> u64 {
        self.store.get_fuel().unwrap_or(0)
    }

    /// The bytes of memory it has.
    pub fn memory_size(&self) -> usize {
        self.store.data().memory.map_or(0, |m| m.data_size(&self.store))
    }

    pub fn me(&self) -> &Me {
        &self.store.data().me
    }

    pub fn me_mut(&mut self) -> &mut Me {
        &mut self.store.data_mut().me
    }

    /// Drops the code and its memory, and keeps the rest.
    pub fn into_me(self) -> Me {
        self.store.into_data().me
    }
}
