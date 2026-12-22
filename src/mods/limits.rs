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
/// `icon.png`, and the most pixels it is wide or high.
pub const ICON_BYTES: usize = 1 << 20;
pub const ICON_SIDE: u32 = 128;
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
/// The mods read from a world's `level.txt`, missing ones included.
pub const WORLD_MODS: usize = 1024;
/// The characters shown of the reason a mod was refused or stopped.
pub const REASON_CHARS: usize = 512;

// A mod's `data/` and `assets/`.

/// One JSON file, function or `.mcmeta`.
pub const PACK_TEXT_BYTES: usize = 2 << 20;
/// Any other file: a picture, a sound, a structure.
pub const PACK_FILE_BYTES: usize = 16 << 20;
/// Everything in one mod's `data/`.
pub const DATA_BYTES: u64 = 64 << 20;
/// The pixels of one picture: 2048 x 2048, or 64 x 64 with 1024 frames.
pub const PICTURE_PIXELS: u64 = 1 << 22;
/// What all mods' assets may take each time the packs are applied: JSON
/// read, pixels decoded and the bytes of animation frames kept.
pub const ASSET_TEXT_BYTES: u64 = 32 << 20;
pub const ASSET_PIXELS: u64 = 1 << 26;
pub const ASSET_FRAME_BYTES: u64 = 64 << 20;
/// The seconds of sound all mods may keep decoded. A streamed sound isn't
/// kept.
pub const ASSET_SOUND_SECONDS: f32 = 1_200.0;
/// The lines the log gets about one mod's assets.
pub const PACK_WARNINGS: usize = 64;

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
/// tick after tick. For ordinary code and operations it takes 3 to 10 ms on
/// a server (`mods::tests::how_long_fuel_takes`), so most of a tick's 50 ms
/// is left to the game. Code made to be slow takes longer, as every
/// instruction costs about the same: 90 ms to copy memory, and 170 to load
/// from all over 128 MiB (`mods::tests::review::how_long_slow_instructions_take`).
/// Time itself has no limit, which would stop an honest mod on a slow
/// computer. The log names the mods that take it ([`SLOW_MILLIS`]).
pub const TICK_REFILL: u64 = 10_000_000;
/// All mods together may take this long for each tick before the log says
/// which ones slow the game, averaged over [`SLOW_TICKS`].
pub const SLOW_MILLIS: f64 = 25.0;
pub const SLOW_TICKS: u32 = 200;
/// What one guest may have a mod use at once ([`super::guests`]). More of
/// what they do is refused, or told to the mod later.
pub const GUEST_FUEL: u64 = 20_000_000;
/// What the guests get back of that each tick, together: the other half of
/// what a mod gets is for everything else.
pub const GUESTS_REFILL: u64 = TICK_REFILL / 2;
/// A mod only runs for guests with this much left, so that however many
/// there are, it has enough for any event of the game's own.
pub const GUEST_FUEL_LEFT: u64 = EVENT_FUEL + TICK_REFILL;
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
/// How many eighths of both one guest's events may take, and all guests'
/// together: less than half, which is where messages stop.
pub const GUEST_QUEUE_EIGHTHS: usize = 1;
pub const GUESTS_QUEUE_EIGHTHS: usize = 3;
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

// The HUD and keys of client code. The mod is never called to draw, so what
// it may show at once also bounds what a frame costs.

/// The HUD lists a mod may have.
pub const HUD_LISTS: usize = 64;
/// The elements, the items among them and the characters of text in a mod's
/// lists together.
pub const HUD_ELEMENTS: usize = 1_024;
pub const HUD_ITEMS: usize = 128;
pub const HUD_CHARS: usize = 4_096;
/// The same for every mod together.
pub const HUD_ELEMENTS_ALL: usize = 4_096;
pub const HUD_ITEMS_ALL: usize = 512;
pub const HUD_CHARS_ALL: usize = 16_384;
/// The characters of one text, and what a component may grow to while its
/// translations are filled in, in bytes.
pub const HUD_TEXT_CHARS: usize = 1_024;
pub const HUD_TEXT_BYTES: usize = 32 << 10;
/// A list's id, a texture's id.
pub const HUD_ID_CHARS: usize = 64;
pub const TEXTURE_BYTES: usize = 256;
/// How far from its place in the view something may be, and how wide or
/// high, in GUI pixels.
pub const HUD_FAR: f64 = 4_096.0;
pub const HUD_LONG: f64 = 8_192.0;
/// How much text and items are magnified.
pub const HUD_SCALE: std::ops::RangeInclusive<f64> = 0.25..=16.0;
/// The components of one HUD item as JSON, and of all the different ones a
/// mod shows while the world is open: the game never forgets a component.
pub const HUD_ITEM_BYTES: usize = 16 << 10;
pub const HUD_ITEM_BYTES_ALL: usize = 1 << 20;
/// How deep lists and objects go in the components of a HUD item.
pub const HUD_ITEM_DEPTH: usize = 16;
/// What one view draws for a mod and for all mods: quads, and how many times
/// over they may cover the view. The lists past it aren't drawn.
pub const HUD_QUADS: usize = 8_192;
pub const HUD_QUADS_ALL: usize = 16_384;
pub const HUD_COVER: f32 = 8.0;
pub const HUD_COVER_ALL: f32 = 24.0;
/// The side of a picture a HUD shows, in pixels, and how many are looked up
/// in one tick.
pub const HUD_IMAGE_SIDE: u32 = 1_024;
pub const HUD_IMAGE_LOADS: usize = 8;
/// An element, a character of text or an item in a HUD: reading it, laying
/// it out and drawing it once.
pub const HUD_ELEMENT_FUEL: u64 = 1_000;
pub const HUD_CHAR_FUEL: u64 = 200;
pub const HUD_ITEM_FUEL: u64 = 20_000;
/// The state of the player's own view.
pub const CLIENT_FUEL: u64 = 5_000;
/// The keys a mod may register, and the length of a key's id and name.
pub const KEYS: usize = 64;
pub const KEY_ID_CHARS: usize = 64;
pub const KEY_NAME_CHARS: usize = 64;
/// The keys of mods kept in the options, of mods that are away too.
pub const SAVED_KEYS: usize = 1_024;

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
/// A menu or dialog put on a player's screen, or taken off it.
pub const SCREEN_FUEL: u64 = 50_000;
/// Each entity a text's selectors test, and each block, storage or entity
/// whose NBT it reads.
pub const SELECTOR_TEST_FUEL: u64 = 100;
/// Each differently styled part of a text.
pub const PART_FUEL: u64 = 2_000;
pub const READ_FUEL: u64 = 100_000;

// Commands, scores, sounds and particles.

/// The commands of one mod, and of all of them.
pub const COMMANDS: usize = 128;
pub const COMMANDS_ALL: usize = 1_024;
/// The ticks after the functions were parsed for a new command before they
/// are again, and one more for each so many bytes of functions.
pub const PARSE_TICKS: u32 = 100;
pub const PARSE_BYTES_PER_TICK: usize = 8 << 10;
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
/// Each byte of a line it reads, a function's macro lines too.
pub const LINE_FUEL: u64 = 40;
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
/// The different item names, components and entity tags all mods together may
/// make until the game closes: they stay in memory.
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
/// v1.13 Track 14: each block that the blocks beside it decide about, for
/// each block test.
pub const BESIDE_FUEL: u64 = 1_000;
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
/// A stack put on the ground.
pub const DROP_FUEL: u64 = 5_000;
/// Making NBT of anything at all, each tag of it, making things of each
/// tag, and each byte of SNBT.
pub const DATA_BASE_FUEL: u64 = 10_000;
pub const DATA_FUEL: u64 = 400;
pub const DATA_WRITE_FUEL: u64 = 1_000;
pub const SNBT_FUEL: u64 = 40;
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
