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

// Commands, scores, sounds and particles.

/// The commands of one mod, and of all of them.
pub const COMMANDS: usize = 128;
pub const COMMANDS_ALL: usize = 1_024;
/// A command's name, and an argument's.
pub const COMMAND_NAME_CHARS: usize = 32;
pub const COMMAND_DESCRIPTION_CHARS: usize = 256;
/// The syntaxes of one command, and the arguments of one of them.
pub const COMMAND_FORMS: usize = 32;
pub const COMMAND_ARGS: usize = 16;
/// The words one command's choices have together, and the length of one.
pub const COMMAND_CHOICES: usize = 1_024;
pub const COMMAND_CHOICE_CHARS: usize = 64;
/// The bytes of a line that runs a mod's command: a command block's most.
pub const COMMAND_LINE: usize = 32_500;
/// The players or entities one argument may name.
pub const COMMAND_ENTITIES: usize = 4_096;
/// The bytes of a handler's `feedback` as JSON, which a guest's chat can
/// take, and the characters of its `error`.
pub const COMMAND_FEEDBACK: usize = 16 << 10;
pub const COMMAND_ERROR_CHARS: usize = 1_024;
/// What `command.run` costs before the command runs, each command it runs
/// (a function's too), and each unit of the work the commands count (testing
/// an entity is 1, changing a block 16).
pub const COMMAND_RUN_FUEL: u64 = 20_000;
pub const COMMAND_FUEL: u64 = 4_000;
pub const COMMAND_WORK_FUEL: u64 = 300;
/// Those whose work isn't counted: `/place` (before a template's blocks);
/// `/datapack`; and `/locate` and `/reload`, which take most of what an
/// event may use.
pub const COMMAND_PLACE_FUEL: u64 = 5_000_000;
pub const COMMAND_SLOW_FUEL: u64 = 20_000_000;
pub const COMMAND_SLOWEST_FUEL: u64 = 40_000_000;
/// The work of giving an item, loot, a recipe or an advancement to each
/// player or entity, and of giving every recipe or advancement.
pub const COMMAND_EACH_WORK: u64 = 25;
pub const COMMAND_ALL_WORK: u64 = 1_500;
/// The mobs, items, minecarts and decorations in the loaded levels before a
/// mod's command can't add one.
pub const COMMAND_WORLD_ENTITIES: usize = 4_096;
/// How much `/data` may store for a mod, in the world's own measure: a value
/// is 1, and 16 letters of text are 1 more.
pub const COMMAND_STORAGE_WEIGHT: u64 = 250_000;
/// The holders and scores a scoreboard may have before a mod can't add one.
pub const SCORE_HOLDERS: usize = 16_384;
pub const SCORES: usize = 65_536;
/// The names a mod's UUID is compared with to find a player who isn't
/// online: each takes an MD5.
pub const SCORE_NAMES_TRIED: usize = 2_048;
/// The objectives a mod may add to.
pub const SCORE_OBJECTIVES: usize = 1_024;
/// The length of a holder's or an objective's name.
pub const SCORE_NAME_CHARS: usize = 64;
/// The bytes of an objective's title as JSON.
pub const SCORE_TITLE_BYTES: usize = 4 << 10;
/// The players a mod may name at once for a sound or a particle.
pub const EFFECT_PLAYERS: usize = 256;
/// The sounds one mod may play in a tick, the particles it may ask for in
/// how many calls, and what each costs.
pub const SOUNDS_PER_TICK: u32 = 256;
pub const PARTICLES_PER_TICK: u32 = 16_384;
pub const PARTICLE_CALLS_PER_TICK: u32 = 256;
pub const SOUND_FUEL: u64 = 5_000;
pub const PARTICLE_FUEL: u64 = 5_000;
