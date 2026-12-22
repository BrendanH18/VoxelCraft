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
/// A block change: its neighbours and meshes. Its light is besides
/// ([`LIGHT_CELL_FUEL`]).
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

// The world, entities and mobs (`src/mods/ops/{world,entity,mob}.rs`). The
// fuel is what each took on a server at about 0.5 ms a million (the record,
// docs/verification/2026-12-22-v1.13-track-6-world-entity-mob-operations.md).

/// The most blocks of one `world.fill`, if the rule `max_block_modifications`
/// allows as many, and of one that breaks what was there.
pub const FILL_BLOCKS: i64 = 8_192;
pub const DESTROY_BLOCKS: i64 = 2_048;
/// The most blocks `world.find_blocks` looks at, the kinds it looks for and
/// the places it tells.
pub const FIND_BLOCKS: i64 = 262_144;
pub const FIND_KINDS: usize = 64;
pub const FIND_FOUND: i32 = 4_096;
/// How far `world.raycast` sees, and the entities it can look past.
pub const RAY_LENGTH: f64 = 256.0;
pub const RAY_IGNORED: usize = 16;
/// The most power of `world.explode`: three times TNT's.
pub const EXPLOSION_POWER: f64 = 12.0;
/// The entities a level may have loaded before mods can add no more.
pub const ENTITIES: usize = 8_192;
/// The most entities one `entity.find` tells of, and the types it takes.
pub const FOUND_ENTITIES: i32 = 512;
pub const FIND_TYPES: usize = 64;
/// The fastest `entity.velocity` makes anything, in blocks a tick on each
/// axis, as Java loads no more.
pub const VELOCITY: f64 = 10.0;
/// The most `entity.hurt` takes and `entity.heal` gives.
pub const HEALTH: f64 = 1e6;
/// The largest base and modifier of `entity.set_attribute`, the modifiers it
/// leaves on one attribute and the length of a modifier's id.
pub const ATTRIBUTE_BASE: f64 = 1e6;
pub const ATTRIBUTE_AMOUNT: f64 = 1e4;
pub const MODIFIERS: usize = 64;
pub const MODIFIER_ID_CHARS: usize = 256;
/// The length of a tag `entity.tag` gives.
pub const TAG_CHARS: usize = 256;
/// How many entities `entity.ride` lets ride on each other.
pub const RIDERS: usize = 16;
/// How deep the NBT a mod writes goes, and the keys of one of its objects.
pub const DATA_DEPTH: usize = 120;
pub const DATA_KEYS: usize = 1_024;
/// The most NBT a mod reads and writes at once, in [`Tag::weight`]s: a tag,
/// and more for a long string or array. 27 boxes of enchanted, named swords
/// are about 18,000.
///
/// [`Tag::weight`]: crate::nbt::Tag::weight
pub const DATA_READ: u64 = 65_536;
pub const DATA_WRITTEN: u64 = 16_384;
/// The different item names, components and entity tags the game may have
/// met since it started before mods can make no more: they stay in memory.
pub const INTERNED_BYTES: usize = 128 << 20;

pub const BLOCK_READ_FUEL: u64 = 2_000;
/// `world.set_block`: its neighbours too, and besides, as for `block_set`,
/// each cell its light is worked out at.
pub const PLACE_FUEL: u64 = 8_000;
pub const LIGHT_CELL_FUEL: u64 = 200;
/// Each block of a fill's box, by its mode, and what a filter adds.
pub const FILL_FUEL: u64 = 5_000;
pub const STRICT_FUEL: u64 = 1_500;
pub const DESTROY_FUEL: u64 = 15_000;
pub const FILTER_FUEL: u64 = 500;
/// Each block of the box looked through, and each block state in it, or type
/// of entity in the level, tested against each kind looked for.
pub const FIND_FUEL: u64 = 25;
pub const TEST_FUEL: u64 = 250;
pub const BIOME_FUEL: u64 = 5_000;
pub const LIGHT_FUEL: u64 = 2_000;
pub const HEIGHT_FUEL: u64 = 8_000;
pub const RAY_FUEL: u64 = 5_000;
/// Each block of a ray's length.
pub const RAY_BLOCK_FUEL: u64 = 100;
/// A blast, what its power squared is multiplied by when it breaks blocks,
/// and each block of each line from it to the entities near.
pub const EXPLODE_FUEL: u64 = 100_000;
pub const EXPLODE_POWER_FUEL: u64 = 250_000;
pub const EXPLODE_LINE_FUEL: u64 = 60;
pub const DROP_FUEL: u64 = 5_000;
/// Making NBT of anything at all, each tag of it, making things of each
/// tag, and each byte of SNBT.
pub const DATA_BASE_FUEL: u64 = 10_000;
pub const DATA_FUEL: u64 = 400;
pub const DATA_WRITE_FUEL: u64 = 1_000;
pub const SNBT_FUEL: u64 = 20;
/// Each loaded entity looked at to find one by its UUID, or by anything
/// else.
pub const LOOK_FUEL: u64 = 10;
pub const SCAN_FUEL: u64 = 100;
/// All `entity.get` tells of one entity.
pub const RECORD_FUEL: u64 = 5_000;
/// Each mob of its level looked at to tell who rides it.
pub const RIDER_FUEL: u64 = 5;
pub const SUMMON_FUEL: u64 = 10_000;
/// A change to one entity.
pub const ENTITY_FUEL: u64 = 5_000;
/// Each modifier an attribute has when it changes.
pub const MODIFIER_FUEL: u64 = 1_500;
/// Each tag an entity has when it gets or loses one, and each byte of them.
pub const TAG_FUEL: u64 = 40;
pub const TAG_BYTE_FUEL: u64 = 2;
