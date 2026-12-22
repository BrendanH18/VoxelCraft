//! Every limit on a mod, in one place ([the design](../../docs/mods.md)).
//! Code is limited by fuel rather than time, so a mod behaves alike on every
//! computer.

/// The API version this game speaks (`api` in `mod.json`, `vc_api()`).
pub const API: i32 = 1;

// Packages.

/// The most mods loaded at once.
pub const MODS: usize = 64;
/// The most entries of the mods folder looked at.
pub const FOLDER_ENTRIES: usize = 1024;
/// `mod.json`, and `mods.json` beside the folder.
pub const MANIFEST_BYTES: usize = 64 << 10;
/// One `.wasm` file.
pub const MODULE_BYTES: usize = 16 << 20;
/// One block, item or mob definition.
pub const CONTENT_BYTES: usize = 64 << 10;
/// `icon.png`.
pub const ICON_BYTES: usize = 1 << 20;
/// The files of one package, together, once inflated.
pub const PACKAGE_BYTES: u64 = 256 << 20;
/// The files in one package.
pub const PACKAGE_FILES: usize = 16_384;
/// How deep a package's folders go.
pub const PACKAGE_DEPTH: usize = 16;
/// The length of one path in a package.
pub const PATH_BYTES: usize = 512;
/// The length of a manifest's `name`, `version`, an author or a licence.
pub const NAME_CHARS: usize = 64;
/// The length of a manifest's `description` or `homepage`.
pub const DESCRIPTION_CHARS: usize = 1024;
/// The entries in a manifest's `authors`, `requires` or `after`.
pub const MANIFEST_LIST: usize = 64;

// Code.

/// An instance's memory in MiB when its manifest doesn't say.
pub const MEMORY_MIB: u32 = 64;
/// The most a manifest may ask for.
pub const MEMORY_MIB_MOST: u32 = 256;
/// The memory of every mod's server code together, and of every mod's client
/// code. The one that asks for more is stopped.
pub const MEMORY_ALL_MIB: u32 = 1024;
/// What one module may have, so that compiling it takes the time and memory
/// its size lets expect. A small mod built without optimisation has 2,000
/// functions, and one that uses several large crates 12,000.
pub const FUNCTIONS: u32 = 50_000;
/// Its functions' shortest average length, once they have
/// [`FUNCTION_BYTES_FROM`] bytes together. Compilers come to 200 and more.
pub const FUNCTION_BYTES: u32 = 40;
pub const FUNCTION_BYTES_FROM: u32 = 1_000;
/// Its data segments, globals and element segments, of each.
pub const SEGMENTS: u32 = 1_000;
pub const TABLES: u32 = 100;
/// The parameters, and the results, of one function or block. A jump copies
/// all of them, so many make a short module a very long one.
pub const PARAMETERS: usize = 32;
/// The entries of an instance's function table.
pub const TABLE_ELEMENTS: usize = 65_536;
/// How deep a mod's calls go, and the 8-byte cells they may keep on the
/// stack together.
pub const CALL_DEPTH: usize = 4_096;
pub const STACK_CELLS: usize = 1 << 20;
/// Fuel for one event, `vc_init` or before event.
pub const EVENT_FUEL: u64 = 50_000_000;
/// Fuel for everything a mod does in one tick, if it did little before.
pub const TICK_FUEL: u64 = 100_000_000;
/// What a mod gets back each tick, up to [`TICK_FUEL`]: what it can use
/// tick after tick. It takes 3 to 10 ms on a server
/// (`mods::tests::how_long_fuel_takes`), so most of a tick's 50 ms is left
/// to the game.
pub const TICK_REFILL: u64 = 10_000_000;
/// All mods together may take this long for each tick before the log says
/// which ones slow the game, averaged over [`SLOW_TICKS`].
pub const SLOW_MILLIS: f64 = 25.0;
pub const SLOW_TICKS: u32 = 200;
/// The most bytes in one request, reply, event or answer.
pub const MESSAGE_BYTES: usize = 1 << 20;

// What the host's own work costs, in fuel (one unit is about one
// interpreted instruction).

/// An operation, before anything it charges for itself.
pub const CALL_FUEL: u64 = 1_000;
/// Each byte of a request, a reply or an answer.
pub const BYTE_FUEL: u64 = 8;
/// `read`, `random` and `answer`, which do next to nothing.
pub const SMALL_FUEL: u64 = 50;
pub const BLOCK_GET_FUEL: u64 = 100;
/// A block change: its light, neighbours and meshes.
pub const BLOCK_SET_FUEL: u64 = 5_000;
pub const LOG_FUEL: u64 = 2_000;

// Events, storage and timers.

/// After events waiting to be delivered.
pub const QUEUE: usize = 4_096;
/// The bytes those events may hold together.
pub const QUEUE_BYTES: usize = 32 << 20;
/// The blocks one mod may watch with `block.changed`.
pub const WATCHED_BLOCKS: usize = 1_024;
/// A mod's stored JSON: keys and values together.
pub const STORAGE_BYTES: usize = 4 << 20;
pub const STORAGE_KEYS: usize = 65_536;
pub const STORAGE_KEY_BYTES: usize = 256;
/// A mod's running timers.
pub const TIMERS: usize = 1_024;
/// What a mod's timers may carry together.
pub const TIMER_BYTES: usize = 1 << 20;
/// Log lines a mod may write at once, how many it gets back each tick, and
/// the characters of one.
pub const LOG_LINES: u32 = 100;
pub const LOG_LINES_PER_TICK: u32 = 2;
pub const LOG_CHARS: usize = 1_024;

// The network ([`super::ops::net`]).

/// The JSON of one `net.send`.
pub const NET_BYTES: usize = 32 << 10;
/// The name in a channel, after the mod's id.
pub const NET_CHANNEL_CHARS: usize = 64;
/// The messages and bytes a mod may send one player each tick, and get from
/// one, if it did more before.
pub const NET_MESSAGES_PER_TICK: u32 = 16;
pub const NET_BYTES_PER_TICK: u32 = 64 << 10;
/// What it may send at once after sending little.
pub const NET_MESSAGES: u32 = 64;
pub const NET_BYTES_AT_ONCE: u32 = 256 << 10;
/// A message from the other side only reaches a mod with this much fuel
/// left, so that no flood of them can use a mod up and have it stopped.
pub const NET_FUEL_LEFT: u64 = TICK_FUEL / 2;
/// Bytes waiting for a slow connection past which mod messages to it are
/// dropped, well before the connection itself is.
pub const NET_WAITING_BYTES: usize = 1 << 20;
