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

// Players, menus and dialogs.

/// The players one operation may name.
pub const TARGETS: usize = 256;
/// A text component, as a mod gives it and as it is once filled in.
pub const TEXT_BYTES: usize = 8 << 10;
/// The same for a title, a subtitle, the action bar and a menu's title.
pub const TITLE_BYTES: usize = 2 << 10;
/// What one text may look up: the blocks, storages and entities whose NBT
/// it reads, and the entities its selectors test.
pub const TEXT_READS: usize = 16;
pub const TEXT_TESTS: u64 = 100_000;
/// A dialog's JSON, and the text it shows.
pub const DIALOG_BYTES: usize = 64 << 10;
/// The text and dialogs all mods together may send one player each tick.
pub const SENT_BYTES: usize = 128 << 10;
/// The reason a kicked player reads.
pub const REASON_BYTES: usize = 1_024;
/// The most of one item that `player.take` takes at once.
pub const TAKE: i32 = 1_000_000;
/// The payload of a dialog's answer.
pub const PAYLOAD_BYTES: usize = 64 << 10;
/// The clicks and dialog answers of one player that reach the mods: this
/// many at once, and one more each tick. An answer counts once, and once
/// more for every 2 KiB. A changed client could otherwise use up a mod's
/// fuel.
pub const INPUTS: u32 = 40;
pub const INPUT_BYTES: usize = 2 << 10;

/// Each player named, and a third of hashing a name to a UUID.
pub const PLAYER_FUEL: u64 = 1_000;
/// An item read or written, before what its components cost.
pub const ITEM_FUEL: u64 = 2_000;
/// A stack put on the ground.
pub const DROP_FUEL: u64 = 5_000;
/// A menu or dialog put on a player's screen, or taken off it.
pub const SCREEN_FUEL: u64 = 50_000;
/// Each entity a text's selectors test, and each block, storage or entity
/// whose NBT it reads.
pub const TEST_FUEL: u64 = 100;
/// Each differently styled part of a text.
pub const PART_FUEL: u64 = 2_000;
pub const READ_FUEL: u64 = 100_000;
