# Mods

[← Back to VoxelCraft](../README.md) · [Documentation index](README.md) · [Making a mod](modding.md) · [Architecture](architecture.md) · [v1.13 plan](roadmap.md#v113-plan-2026-12-22)

This is the design contract for VoxelCraft's mod support (DEF-06, v1.13).
Every track of the [v1.13 plan](roadmap.md#v113-plan-2026-12-22) builds
against it. Minecraft Java Edition has no official mod API, so this is a
VoxelCraft choice with nothing in Java to match. A game with no mods
installed behaves exactly as before.

**Status: design, 2026-12-22, being built.** A part is implemented once a
track's verification record says so:

- Packages, the WebAssembly interface, the event queue and the `events`,
  `storage`, `timer` and `game` operations, for worlds of every kind:
  [Track 0](verification/2026-12-22-v1.13-track-0-runtime-and-loader.md).
- Custom blocks and items, their saves and placeholders:
  [Track 1](verification/2026-12-22-v1.13-track-1-blocks-items.md).
- A mod's `data/` and `assets/` as packs: textures, models, sounds, names,
  recipes, loot and tags:
  [Track 8](verification/2026-12-22-v1.13-track-8-packs-and-art.md).
- Custom mobs:
  [Track 3](verification/2026-12-22-v1.13-track-3-custom-mobs.md).
- The `world`, `entity` and `mob` operations:
  [Track 6](verification/2026-12-22-v1.13-track-6-world-entity-mob-operations.md).
- Multiplayer: [Track 11](verification/2026-12-22-v1.13-track-11-multiplayer.md).
- The `player`, `menu` and `dialog` operations and the events of menus and
  dialogs:
  [Track 13](verification/2026-12-22-v1.13-track-13-players-dialogs-menus.md),
  on the menus and dialogs of
  [Track 4](verification/2026-12-22-v1.13-track-4-menus-dialogs-sounds.md).
- Every event of the table below but those of commands, screens and messages:
  [Track 5](verification/2026-12-22-v1.13-track-5-events.md).
- The `command`, `score` and `effect` operations, with the events
  `command.called`, `before.command` and `command`:
  [Track 7](verification/2026-12-22-v1.13-track-7-commands-scores.md),
  with the sounds of Track 4.
- Client code's HUD, keys and what it knows of its player: the `hud`, `key`,
  `screen` and `client` operations and the `key` events:
  [Track 10](verification/2026-12-22-v1.13-track-10-client-mods.md).
- The Mods screen, `mods.json`'s switches, worlds whose mods are away and
  `--allow-missing-mods`:
  [Track 9](verification/2026-12-22-v1.13-track-9-mods-screen-and-worlds.md).
- The Rust crate for mods, seven examples, `--check-mod` and the
  [author's guide](modding.md):
  [Track 12](verification/2026-12-22-v1.13-track-12-sdk.md).

A track that has to change this contract edits this file in the same commit
and says so in its record.

## Principles

1. **Sandboxed.** Mod code is WebAssembly run by
   [wasmi](https://github.com/wasmi-labs/wasmi), an interpreter written in
   Rust. A mod has no files, network, clock, threads or environment. All it
   can do is call the functions below.
2. **A mod can't break a world.** A mod that traps, runs out of fuel or
   memory, or sends nonsense is stopped for the session, the reason is shown
   and the world plays on. Blocks and items of a missing mod are kept as
   placeholders and come back with the mod.
3. **The host decides.** Server code runs only where the world is simulated:
   single-player, the LAN host and the dedicated server. A LAN guest never
   runs it. Client code runs in each player's own game and can only draw,
   listen to its keys, read what its player's own screen shows and send
   messages to its server half.
4. **Nothing installed costs nothing.** Every hook starts with one cheap
   check that is false when no mod listens.
5. **Release builds abort on panic**, so no mod input may reach a panic. Host
   functions return errors and never index, unwrap or overflow on mod data.

## A mod package

A folder `mods/<anything>/` or a zip `mods/<anything>.zip` with `mod.json`
at its root:

```text
mod.json               the manifest (required)
server.wasm            server code (optional)
client.wasm            client code (optional; may be the same file)
content/blocks/*.json  custom blocks (the file name is the block's name)
content/items/*.json   custom items
content/mobs/*.json    custom mobs
data/<namespace>/...   a data pack's contents (no pack.mcmeta needed)
assets/<namespace>/... a resource pack's contents
icon.png               shown on the Mods screen (up to 128 x 128)
```

A mod may have any subset, so a mod of blocks and recipes needs no code.

```json
{
  "id": "lucky_blocks",
  "name": "Lucky Blocks",
  "version": "1.2.0",
  "api": 1,
  "description": "Break one and see.",
  "authors": ["Someone"],
  "license": "MIT",
  "homepage": "https://example.com",
  "server": "server.wasm",
  "client": "client.wasm",
  "requires": { "some_library": "1.0.0" },
  "after": ["other_mod"],
  "memory_mib": 64
}
```

- `id`: `[a-z][a-z0-9_]{1,31}`, unique, and not `minecraft`, `voxelcraft`,
  `mod` or a name Windows keeps for a device (`con`, `prn`, `aux`, `nul`,
  `com0`–`com9`, `lpt0`–`lpt9`). It is the namespace of the mod's content.
- `version`: `major.minor.patch`. `requires` names the lowest version it
  accepts, with the same major version. `after` only orders loading.
- `api`: the API version, 1. The game refuses a version it doesn't know.
- `memory_mib`: each instance's memory limit, 64 by default and 256 at most.
  All mods' server code together may have 1 GiB, and all client code too; the
  mod that asks for more is stopped.
- Unknown keys are ignored, so later versions can add some.

Mods load in dependency order, then by id. A mod whose requirement is
missing, too old or itself refused is refused with the reason. Limits:
`mod.json` 64 KiB, a module 16 MiB, a content file 64 KiB, 64 mods; a
package 256 MiB, 16,384 files and 16 folders deep. Symbolic links and paths
that leave the package are refused. Two packages with one id are both
refused, and so are mods that wait for each other. The log has a line for
each mod that loaded, was refused or is off.

**Where:** `<data folder>/mods` on the desktop and `DIR/mods` for
`--server DIR`. `--mods-dir <folder>` uses another folder and `--no-mods`
loads none, whatever else is given. Scripted runs (screenshots, benchmarks)
load none unless `--mods-dir` is given. A server's world can't be inside its
mods folder, so `level-name=mods` is refused. A new mod is on. Mods the player
turned off are listed in `mods.json` beside the folder, as
`{"off": ["some_mod"]}`. Mods are read once, at launch, because their blocks
and items must exist before anything reads the block tables. Turning one on or
off takes effect at the next launch.

`voxelcraft --check-mod <folder or zip>...` reads mods as a launch does and
prints what each one adds and imports, every warning and mistake with its file
and field, and what its `vc_init` costs, which it runs without a world. It
needs no display, writes nothing and exits with 1 when something is wrong.

### Its data

A mod's `data/` is a data pack, `mod/<id>` in `/datapack list`. It is always
on: `/datapack disable` refuses it, the data pack screen shows it but can't
move it, and `/reload` reads its files again. It lies over the game's own data
and under the packs of the world, in the order the mods load, so a world's
pack can change what a mod does. It may use any namespace, `minecraft` too. A
world's save doesn't list it.

Everything a [data pack](gameplay.md#resource-and-data-packs) can hold works
the same: recipes, loot tables, item modifiers, predicates, advancements, tags,
functions with the `load` and `tick` tags, dialogs, enchantments, damage types,
trades and the other registries. A mod can also add
[custom dimensions](custom-dimensions.md) using the game's terrain.
The game reads `dimension` and `dimension_type` when the world opens.
Reopen the world to change them. Templates for `/place template` go in
`structure` as `.nbt` files. No `pack.mcmeta`
is needed or read, so the files must have the current format: 129.0 for `data/`
and 104.0 for `assets/`, Java 26.4's.

Blocks, items and eggs of mods can be named wherever the game's own can:

| Where | What happens |
|---|---|
| Recipes of every kind | As ingredients, in ingredient tags and as results. The recipe book shows them |
| Loot tables | As entries, in functions and in conditions. A block with `"drops": "loot"` uses `<mod>:blocks/<name>`, a mob its `loot_table` |
| Block and item tags | The game's rules read them: `minecraft:mineable/pickaxe` and `minecraft:needs_iron_tool` add to the definition's own `tool` and `level`, and `minecraft:pig_food` feeds pigs. The game's own recipes take what is in their tags, so a block in `minecraft:planks` makes sticks and doors. The few crafts with code of their own (decorated pots, fireworks, shield patterns, copied books) take only the game's items |
| Predicates, item predicates, advancements | By id and by tag |
| Commands | `/give`, `/clear`, `/setblock`, `/fill`, `/clone`, `/item`, `/loot`, `/execute if`, with the properties a block has, and Tab completes them |

A mistake in a file is reported as any pack's is: a world whose data can't be
read doesn't open, and the message names the mod; a `/reload` that fails keeps
the old data. `--safeMode` starts a server without the mods' data.

A text file may have 2 MiB, any other 16 MiB and a mod's `data/` 64 MiB. A
LAN guest plays by the data its host sends, not by its own mods'.

### Its assets

A mod's `assets/` is a resource pack that lies right over the game's own
resources, under the packs the player picks, so a resource pack can replace
anything of a mod under the same path. It may use any namespace: a mod can use
another mod's pictures and, under `minecraft`, change the game's. The Resource
Packs screen doesn't list it. A dedicated server doesn't read `assets/`.

| File in `assets/<namespace>/` | What it is for |
|---|---|
| `textures/<path>.png` | The picture of texture `<namespace>:<path>`, which definitions and models name |
| `textures/<path>.png.mcmeta` | Animates that picture, as in Java |
| `textures/item/<mob>_spawn_egg.png` | A custom mob's egg. Without it the egg is drawn in its colours |
| `textures/entity/...png` | Whatever a mob's `texture` names, and `<texture>_baby` |
| `blockstates/<name>.json`, `models/...json` | A block's model, in place of what its definition says |
| `items/<name>.json` | An item's or a block's item's model definition |
| `models/item/<name>.json` | The same without a definition. Without either, a block with a blockstates file has its default state's model as its item |
| `lang/<code>.json` | Names: `block.<mod>.<name>`, `item.<mod>.<name>`, `entity.<mod>.<mob>`, and any key the mod's texts use. The player's language, then `en_us`, then the definition's `name` |
| `sounds.json`, `sounds/...ogg` | Sound events. `chime` in `assets/gems/sounds.json` is `gems:chime` |
| Anything else a resource pack may hold | As in a [resource pack](gameplay.md#resource-and-data-packs) |

- A picture may have any size. As in a resource pack, one of up to 16 x 16
  is drawn at 16 x 16 and a larger one at 32 x 32. A mob's picture has the
  size or at least the proportions of its base's and is fitted to it.
- `minecraft:block/stone` in a definition shows the game's own picture, or the
  resource pack's.
- A picture that is missing or can't be read shows the purple and black one,
  and the log has one line that names the file. A mob without its picture
  looks like its base.
- Pictures no block or item definition names, but a model does, use what is
  left of the mods' texture layers, then those of the resource packs.
- Break and landing particles show the definition's `east` picture (the
  `side` or `all` one), also when a model replaces it.
- Mob pictures are read once, at launch. Everything else is read again when the
  resource packs are applied, with **Done** on their screen.

Limits: a JSON file 2 MiB, any other 16 MiB, a picture 4,194,304 pixels
(2048 x 2048). All mods together: 32 MiB of JSON, 67,108,864 pixels, 64 MiB of
animation frames and 20 minutes of sound kept in memory. What is over a limit
is left out and named in the log.

## The WebAssembly interface

The interface moves bytes through one pending buffer, so a mod needs no
allocator exports and any language can implement it. All numbers are `i32`
unless noted. Text is UTF-8 JSON.

The module exports:

| Export | Meaning |
|---|---|
| `memory` | Its linear memory |
| `vc_api() -> i32` | The API version it was built for, 1; it may call nothing |
| `vc_init()` | Called once after instantiation; subscribe and register here. It has no world yet: `server.start` is the first event that does |
| `vc_event(len)` | An event of `len` bytes is pending; `read` it |

The host provides these in module `voxelcraft`:

| Import | Meaning |
|---|---|
| `call(ptr, len) -> i32` | Runs the operation in the JSON at `ptr` and returns the reply's length; the reply is now pending |
| `read(ptr, cap) -> i32` | Copies up to `cap` pending bytes to `ptr`, clears the buffer and returns the count |
| `answer(ptr, len)` | Sets the current event's answer (only the last one counts) |
| `log(level, ptr, len)` | 0 error, 1 warning, 2 info, 3 debug; to the game log with the mod's id |
| `block_get(level, x, y, z) -> i32` | The block state number, or -1 where nothing is loaded |
| `block_set(level, x, y, z, state) -> i32` | 1 if it changed, 0 if not, -1 where it can't |
| `random() -> i64` | The mod's own generator, seeded from the world's seed and the mod's id, from the start each time the world opens. Client code's doesn't depend on the world |

`level` is 0 for the Overworld, 1 for the Nether and 2 for the End. Use
`world.level_number` to look up a custom level by ID. Level and state numbers
are valid for this run only. Save names, never numbers.

When updating a Rust mod, add a `Level::Custom(_)` arm to exhaustive
matches on `Level`. Replace `level as i32` with `level.id()` when storing
or comparing IDs. For block access, pass the `Level` directly to the SDK's
`block_get` and `block_set`.
`Level::ALL` still lists only the three built-in levels.

A call is `{"op": "group.name", ...arguments}`. The reply is `{"ok": value}`
or `{"error": "text"}`. A wrong argument is an error, never a trap. A bad
pointer is a trap. Where an operation needs the world and has none, `call`
gives an error and `block_get` and `block_set` give -1.

**Limits.** Fuel, not time, so a mod behaves alike everywhere. A million is
about half a millisecond on a fast server for ordinary code and most
operations, a few for the slowest, and up to 17 for code made to be slow, such
as loads from all over a large memory: a player who installs a mod trusts it
not to slow the game. One event may use 50,000,000. A mod can have 100,000,000
at most and gets 10,000,000 back each tick, so it can do a lot now and then but
not in every tick. An operation charges fuel for the work it asks for. The log
says which mods take the time when all of them together need more than 25 ms of
each tick. Requests, replies and answers are at most 1 MiB. Calls go 4,096 deep
at most, and a function table has 65,536 entries at most. A mod that runs out
of fuel, grows past its memory limit or goes too deep is stopped. A module may
have one memory, with 32-bit addresses, and at most 50,000 functions, 1,000
globals, 1,000 data segments, 1,000 element segments and 100 tables. A function
may have 32 parameters and 32 results. Functions shorter than 40 bytes on
average are refused, which only a module made to be slow to compile has. The
numbers live in one place, `limits.rs`.

The game keeps each different item name, set of item components and set of
entity tags in memory until it closes. All mods together may make 128 MiB of
them, about a million short names. After that, operations that could make
another, `command.run` among them, answer with an error until the game
restarts. What players write isn't counted.

## Events

`events.subscribe {"events": [...]}` in `vc_init` names what a mod wants;
nothing else is sent. An event is `{"event": "block.broken", "tick": n, ...}`,
where `tick` counts the server's ticks since the world opened. `block.changed`
also needs `"blocks": ["minecraft:stone", ...]` there. A list with an event or
block that doesn't exist is refused whole.
Players and entities are given by UUID, positions as `[x, y, z]`, levels as
`minecraft:overworld`, blocks as `{"id": "...", "properties": {...}}`, items as
`{"id": "...", "count": 1, "components": {...}}` with the components `/data`
shows, and an empty slot as `null`. Operations take and return the same forms
(`src/mods/values.rs`), and a plain id does where a mod gives a block or an
item. Components go through NBT, so what a mod reads back is the same item but
not always the same JSON: `false` is `0` there, and a name may be in `extra`.

**After events** are queued where they happen and delivered in order when the
whole game is in place: at the end of the server tick and after network
messages are read. Handlers can use every operation. The queue holds 4,096
events and 32 MiB; more are dropped with one warning. What a handler causes
is queued for the next delivery, so a delivery always ends.

**Before events** (`before.*`) are delivered at once, while the game is in the
middle of the action. The handler answers `{"cancel": true}` to refuse it, or
nothing. It may use only its own memory, `log`, `random`, `storage.*` and
`timer.*`. Everything else is an error there. If several mods listen, the
first cancel wins and the rest aren't asked. A mod never runs inside
another, so what a mod's own operation does isn't asked about; its after
event still comes.

**Guests who do too much.** A changed game can send thousands of chat lines,
clicks or hits a second, and each may run a mod's code. So that nobody can
stop a mod that way, what a mod uses for the events a guest causes is counted
for that guest. The mod isn't run for a guest whose count has reached
20,000,000 fuel, nor for any guest while it has less than 60,000,000 left:

- What the mod listens to with a **before event** is refused, as if the mod had
  cancelled it. It is never let through without asking. For a chat line or a
  command the guest is told why, once a second at most.
- An **after event** waits. The mod hears it in a later tick, with the `tick` it
  happened in. One guest's events stay in order, but those of others, the
  guest's own `player.leave` and the ticks may come first. What still waits
  when the world closes is lost.
- A **message** from the mod's other half is dropped.

The guests get 5,000,000 of it back each tick, shared by those who have used
any. So a handler that takes 100,000 can run 200 times at once for one guest,
and then 50 times a tick for all of them: keep handlers cheap, before events'
above all. Of the queue, one guest's events may take an eighth and all guests'
three eighths. The host, split-screen players and the console are nobody's
guests and are never held up, and nor is what no player is behind. On a
dedicated server every player is a guest.

| Event | Before | Fields besides `event`, `tick` |
|---|---|---|
| `server.start`, `server.stop`, `world.save` | | |
| `tick` | | every server tick. Client code hears it too, once a client tick |
| `level.tick` | | `level`; not while `/tick freeze` holds |
| `timer` | | `id`, `data`: a timer of the mod's own; no subscription needed |
| `player.join`, `player.leave`, `player.respawn` | | `level`, `pos`, `player`, `name` |
| `player.changed_level` | | `level`, `pos`, `player`, `name`, `from`, `to` |
| `chat` | yes | `level`, `pos`, `player`, `name`, `text` |
| `command` | yes | `level`, `pos`, `player` or null for the console, `text`: a [line someone typed](#commands-that-are-typed) |
| `command.called` | | a command of the mod's own runs; no subscription needed, and it is [answered](#when-a-command-runs) |
| `block.broken` | yes | `level`, `pos`, `player`, `block`, `tool` |
| `block.placed` | yes | `level`, `pos`, `player`, `block`, `item` |
| `block.used` | yes | `level`, `pos`, `player`, `block`, `face`, `item`, `hand`, `sneaking` |
| `block.changed` | | `level`, `pos`, `from`, `to`; needs a `blocks` list in the subscription |
| `block.random_tick`, `block.neighbour` | | `level`, `pos`, `block`; a mod's own blocks only |
| `item.used` | yes | `level`, `pos`, `player`, `item`, `hand`, `on`, `sneaking`; after it also `acted` |
| `entity.used` | yes | `level`, `pos`, `player`, `entity`, `type`, `item`, `hand`, `sneaking` |
| `entity.spawned`, `entity.removed` | | `level`, `pos`, `entity`, `type`, `loaded` |
| `entity.hurt` | yes | `level`, `pos`, `entity`, `type`, `amount`, `cause`, `attacker`; after it also `dealt` |
| `entity.died` | | `level`, `pos`, `entity`, `type`, `cause`, `killer` |
| `player.died` | | `level`, `pos`, `player`, `name`, `cause`, `killer` |
| `player.attack` | yes | `level`, `pos`, `player`, `entity`, `type`, `item` |
| `item.dropped` | yes | `level`, `pos`, `player`, `item` |
| `item.picked_up` | yes | `level`, `pos`, `player`, `item`, `entity` |
| `item.crafted` | | `level`, `pos`, `player`, `item` |
| `projectile.hit` | | `level`, `pos`, `projectile`, `type`, `owner`, `block`, `block_pos`, `entity` |
| `explosion` | yes | `level`, `pos`, `power`, `kind`, `cause`, `source`, `blocks`, `block_count` |
| `dialog.answered`, `menu.clicked`, `menu.closed` | | only for the mod it belongs to, with no subscription: see [What a mod hears](#what-a-mod-hears) |
| `key.pressed`, `key.released` | | client code only, to the mod whose key it is; no subscription needed: `id`, `seat`, `player`. See [Keys](#keys) |
| `message` | | `player`, `channel`, `data`: from the mod's other half, see [Multiplayer](#multiplayer); no subscription needed. Client code hears it too |

A before event named in the "Before" column is `before.<name>`, with the same
fields unless the table says otherwise. A field is always there, except in
`command.called`; what doesn't exist is `null`.

| Field | What it holds |
|---|---|
| `level` | the level it happened in, `"minecraft:overworld"` |
| `pos` | where: a block's position in whole numbers for `block.*`, the entity's feet for `entity.*` and `player.attack`, the item for `item.picked_up`, the centre for `explosion`, the point hit for `projectile.hit`, otherwise the player's feet |
| `player`, `entity`, `projectile` | a UUID. `projectile.hit` supplies the projectile UUID for arrows and tridents and `null` for other projectiles |
| `attacker`, `killer`, `owner`, `source` | the UUID of the player or mob behind it, or `null` |
| `type` | the entity's type, `"minecraft:cow"` or `"minecraft:player"` |
| `cause` | Java's damage type, `"minecraft:fall"` |
| `block`, `from`, `to` | a block; in `projectile.hit`, `null` when it hit an entity |
| `item`, `tool` | a stack, or `null` for an empty hand. `item.used` has it as it was before the use |
| `hand` | `"main"` or `"off"` |
| `face` | the side of the block that was clicked: `down`, `up`, `north`, `south`, `west`, `east` |
| `sneaking`, `loaded`, `acted` | `true` or `false` |
| `amount`, `dealt`, `power` | numbers; health is in points, two a heart |

### Players

```json
{"event": "player.changed_level", "tick": 812, "level": "minecraft:the_nether", "pos": [8.5, 71.0, 8.5],
 "player": "5627dd98-e6be-3c21-b8a8-e92344183641", "name": "Steve",
 "from": "minecraft:overworld", "to": "minecraft:the_nether"}
```

- The game compares players at the end of each tick to detect joins, departures,
  respawns and level changes. Each player who changes levels sends one
  `player.changed_level` event on arrival. A split-screen player can
  [travel independently](agents.md#split-screen-views) of the host.
  When a world closes, everyone leaves, then
  `server.stop` comes, then the world and the mods' data are saved.
  `world.save` comes before every other save, except the one a host's trip to
  another level makes in the middle of a tick; the data is saved then too.
- `player.died` comes once for each death, and `entity.died` with it. A totem
  that saves the player means there is no death.
- `chat` is a line said to the other players, by the host or by a guest. In a
  world that isn't open to others every line is a command, so there is no
  chat. `/say`, `/me` and `/msg` are commands. A refused line reaches nobody
  else, but a guest who typed it still sees their own echo of it.

### Blocks

```json
{"event": "before.block.used", "tick": 90, "level": "minecraft:overworld", "pos": [10, 63, -4],
 "player": "5627dd98-e6be-3c21-b8a8-e92344183641", "block": {"id": "minecraft:stone", "properties": {}},
 "face": "up", "item": {"id": "minecraft:oak_planks", "count": 5}, "hand": "main", "sneaking": false}
```

- `block.broken` and `block.placed` are what players do by hand. `pos` is the
  block itself. `block` is what stands there before it breaks, or what is
  placed. `item` is the stack before one of it is used up. Buckets, flint and
  steel and the like are `item.used`. For all other changes use
  `block.changed`.
- A refused block breaks for nobody: it stays, the tool isn't worn, and digging
  starts over.
- `block.changed` comes for every real change of a block, whatever made it:
  players, commands, pistons, fluids, fire, blasts, growth, redstone, mods. The
  same block again is no change, and neither is a new or loaded chunk. The mod
  gets it when `from` or `to` is in its list, for any state of that block. It
  can't be refused.
- `block.random_tick` and `block.neighbour` go to the mod whose block it is,
  if it subscribed. Random ticks need `"random_ticks": true` in the block's
  definition. `block.neighbour` is Java's `neighborChanged`: one of the six
  blocks around it changed, or one of them sent a redstone update, so one change
  can bring several.

### Clicks and items

```json
{"event": "item.used", "tick": 131, "level": "minecraft:overworld", "pos": [9.5, 64.0, -2.5],
 "player": "5627dd98-e6be-3c21-b8a8-e92344183641", "item": {"id": "minecraft:snowball", "count": 3},
 "hand": "main", "on": null, "sneaking": false, "acted": true}
```

- A press of the use button goes to the entity in reach (`entity.used`), or
  else to the block (`block.used`), and then to the held item (`item.used`)
  if neither took it. A door takes the click; stone doesn't. While the button is
  held the click repeats every 4 ticks, as in Java, and each is an event.
- `block.used` and `entity.used` come whether or not anything came of the
  click, so a mod can give plain blocks and mobs a use. A click is one event for
  both hands: `hand` is `off` only when the main hand is empty and the other
  isn't.
- `before.item.used` comes before a held item does anything. For food, drinks,
  bows, crossbows, tridents, spears, shields and spyglasses that is before the
  player starts. `item.used` then comes when it is done, with `acted` true: the
  food is eaten, the arrow is shot, the shield is up, the spear is lowered. For
  any other item it comes with the click, and `acted` says whether the game did
  something. A mod's own item that is neither food nor a block has nothing to
  do, so its `acted` is false. `on` is the position of the block in reach, or
  `null`.
- Loading a crossbow and shooting it are two uses. Both name
  `minecraft:crossbow`, as Java does; the loaded one has its arrows or rockets
  in `minecraft:charged_projectiles` among its components. (Before v1.14 a
  loaded one was named `minecraft:charged_crossbow`.)
- A refused click ends there, for both hands, and nothing is used up. It is asked
  again when a held button repeats, except for a bow, crossbow, trident or spear
  that is ready: only a new press draws, loads or shoots it.
- `item.dropped` is what a player throws. Before it is asked about, the stack
  is still where it was, and a refused one stays. Items that fall because a
  death, a full inventory or a closed screen lets them go aren't asked about.
- `item.picked_up` has the part of the stack that fits, and `entity` is the
  item lying there. A refused one stays, and is asked about again in each tick
  the player touches it. Arrows and tridents that are picked up count too.
- `item.crafted` has the id and count of what was taken from a crafting grid,
  without components.

### Entities

```json
{"event": "entity.hurt", "tick": 340, "level": "minecraft:overworld", "pos": [3.5, 64.0, 7.5],
 "entity": "0f1c0f5e-52a0-4d0b-9b0e-6a4f2a0c1b11", "type": "minecraft:cow",
 "amount": 7.0, "cause": "minecraft:player_attack",
 "attacker": "5627dd98-e6be-3c21-b8a8-e92344183641", "dealt": 7.0}
```

- Players are entities here too, with the type `minecraft:player`, except that
  they don't spawn and aren't removed: they join and leave.
- `amount` is the hit before armour, enchantments, effects and absorption, and
  after the difficulty and a critical hit. `dealt` is what was left of it for the
  health after all those: 0 when absorption took the whole hit, and more than
  the health there was when it killed.
- A hit is asked about after the game's own refusals (the half second after a
  hit, creative mode, a totem's immunity) and before a shield, so nothing is
  worn when it is refused. A hit a shield stops hurts nobody and has no after
  event. In the half second after a hit only a stronger one counts, and `amount`
  is its whole strength. A refused hit doesn't push, burn or wear anything; a
  refused explosion hit still pushes. `/kill` (`generic_kill`) can't be refused
  and has no `entity.hurt`.
- `entity.spawned` and `entity.removed` are found at the end of each tick, so
  one that comes and goes within a tick has neither. `loaded` is true when the
  entity only came or went with its chunk, a portal or its rider, and for all
  that are there when the world opens. One entity spawns once: afterwards it
  only comes and goes with `loaded`.
- Spawn and removal events cover mobs, items, arrows, tridents, vehicles,
  decorations, displays, markers, interactions, orbs, primed TNT, End
  crystals and the End fight's dragon. Other objects such as fireballs,
  clouds and falling blocks have UUIDs available through `entity.find` and
  command selectors even though they don't send those two events.
- `entity.died` comes for mobs and players when they die. `killer` is who gets
  the credit: the attacker, or the player who hit it shortly before.
- `player.attack` is a player's attack before the hit, with the attack button, a
  spear or a riptide trident. It comes for things that have no health too, such as
  a minecart or an item frame. `entity` is `null` when that has no UUID. The other
  mobs a sweep hits only have `entity.hurt`.
- A spear charge asks about the dragon once per contact even when it
  intersects several parts. Cancelling `before.player.attack` or
  `before.entity.hurt` lets a charge try again on the next tick.
  A hit made with a spear reports `minecraft:spear`. If the weapon
  breaks, later empty-hand hits in that attack report `minecraft:player_attack`.

### Projectiles and explosions

```json
{"event": "projectile.hit", "tick": 77, "level": "minecraft:overworld", "pos": [12.0, 65.2, 3.4],
 "projectile": "c9b2b1b0-3a55-4a6e-8f43-0a0f7a1e2d3c", "type": "minecraft:arrow",
 "owner": "5627dd98-e6be-3c21-b8a8-e92344183641",
 "block": {"id": "minecraft:oak_log", "properties": {"axis": "y"}}, "block_pos": [12, 65, 3], "entity": null}
```

```json
{"event": "before.explosion", "tick": 501, "level": "minecraft:overworld", "pos": [0.5, 64.06, 0.5],
 "power": 4.0, "kind": "tnt", "cause": "minecraft:player_explosion",
 "source": "5627dd98-e6be-3c21-b8a8-e92344183641", "blocks": [[0, 63, 0], [1, 63, 0]], "block_count": 2}
```

- `projectile.hit` comes for arrows, tridents, snowballs, eggs, ender pearls,
  potions, wind charges, fireballs, wither skulls, shulker bullets, llama spit
  and rockets that burst on something. The dragon's fireballs don't have it.
- `kind` of an explosion is what the game rules go by: `tnt` (and TNT
  minecarts), `mob` (creepers, ghasts, the Wither) or `block` (beds, respawn
  anchors, End crystals).
- `blocks` are the blocks it will break, nearest first, at most 4,096 of them.
  `block_count` is how many there are. With `mob_griefing` off, a creeper's list
  is empty.
- A refused explosion does nothing at all: no broken block, no hurt, no push, no
  sound. What exploded is gone all the same. Wind charges and the mace's wind
  burst aren't explosions here.

### Floods

A lot can happen in one tick, such as a big `/fill` of a watched block. The queue
keeps the first 4,096 events, and the mod can't tell how many were lost. Watch
as few blocks as you can, and don't count on every event.

## Operations

Each group is one file under `src/mods/ops/`, listed in one table, so tracks
add groups without touching each other's.

| Group | Operations |
|---|---|
| `events` | `subscribe`, `unsubscribe` |
| `storage` | `get`, `set`, `delete`, `keys`: JSON values saved with the world, 4 MiB a mod. Server code only |
| `timer` | `after {ticks, data?}`, `every {ticks, data?}` (both return an `id`), `cancel {id}`: in server ticks, delivered as `timer`. They aren't saved; set them again when the world opens |
| `game` | `info`, `mods`, `side`, `rule`, `set_rule`, `time`, `set_time`, `weather`, `set_weather`, `difficulty` |
| `world` | `block`, `set_block`, `fill`, `state_id`, `block_data`, `set_block_data`, `biome`, `light`, `height`, `is_loaded`, `raycast`, `explode`, `drop_item`, `find_blocks` |
| `entity` | `get`, `find`, `summon`, `remove`, `teleport`, `velocity`, `hurt`, `heal`, `data`, `merge_data`, `effect`, `clear_effect`, `attribute`, `set_attribute`, `tag`, `untag`, `ride` |
| `player` | `list`, `get`, `message`, `actionbar`, `title`, `give`, `take`, `inventory`, `set_slot`, `game_mode`, `experience`, `hunger`, `advancement`, `spawn_point`, `kick`: see [Players](#players) |
| `command` | `register`, `run` |
| `score` | `get`, `set`, `add`, `objective`, `display` |
| `effect` | `sound`, `stop_sound`, `particle` |
| `mob` | `intent`, `clear_intent`, `variant` (custom mobs) |
| `menu` | `show`, `get`, `update`, `close`: see [Menus](#menus) |
| `dialog` | `show`, `close`: see [Dialogs](#dialogs) |
| `net` | `send {channel, data?, to?}`, `has {player?}`: messages between a mod's two halves, see [Multiplayer](#multiplayer) |
| `hud` | `set`, `remove`, `clear`. Client code only, as are the next three: [Client code](#client-code) |
| `key` | `register` |
| `screen` | `info`, `text_size` |
| `client` | `player` |

`game.info` returns `game`, `api`, `tick`, `world`, `seed` (as text, since
JSON numbers can't hold every seed), `dedicated` and `hardcore`. `game.side`
returns `server` or `client`, so that one file can be both halves. `game.time`
returns `time` (0 to 23,999), `day` and `game_time`; `game.set_time {time}`
sets the time of the current day. `game.set_weather {weather, ticks?}` takes
`clear`, `rain` or `thunder`. Rules go by `/gamerule`'s names.

`world`, `entity` and `mob` are written out in full
[below](#world-entity-and-mob-operations).

### World, entity and mob operations

Server code only, and all but `world.state_id` and `world.level_number` need the whole game, so not in
`vc_init` or a before event. Each does what the command of the same purpose
does, by its own code: `/setblock`, `/fill`, `/data`, `/loot spawn`,
`/summon`, `/teleport`, `/damage`, `/effect`, `/attribute`, `/tag` and
`/ride`, without the permission and without the chat line.

**What the arguments are.** An argument not marked optional must be there.
Null is the same as leaving one out, except where null has a meaning, which
is said. An argument the operation doesn't know is ignored. An error names
the argument, as in `"pos": that place isn't loaded`, and then nothing was
done.

| Form | JSON |
|---|---|
| level | A built-in or [custom level](custom-dimensions.md) ID such as `"minecraft:overworld"` or `"workshop:rooms/blue_floor"`. For a known level that isn't open, `world.is_loaded` returns false without opening it |
| block position | `[x, y, z]`, three whole numbers |
| place | `[x, y, z]`, three numbers, inside the world and, unless said, in a loaded chunk; it may be above or below the blocks |
| block | `{"id": ..., "properties": {...}}`, `"id"` or `"id[key=value]"`. Properties left out have the block's defaults. They are Java's: `minecraft:repeater[facing=east,delay=3]`. [Some the game doesn't keep](#the-properties-of-the-games-blocks) |
| block test | A block, whose properties count only where they are given, or a tag: `"#minecraft:logs"`, `"#minecraft:logs[axis=y]"`. The tags are the 37 the game's `/fill` and `/clone` know, among them `logs`, `leaves`, `dirt`, `sand`, `coral_blocks` and `stone_ore_replaceables`; another is an error. [What a test says of a property the game doesn't keep](#the-properties-of-the-games-blocks) |
| item | `{"id": ..., "count": 1, "components": {...}}` or `"id"` |
| entity | The UUID of a player in the game or of a loaded entity, in any level. In any case of letters; replies are in lower case |
| velocity | `[x, y, z]` in blocks a tick, each from -10 to 10 |
| rotation | `[yaw, pitch]` in degrees as in F3, the pitch from -90 (up) to 90. Any yaw up to a million either way; replies have -180 to 180 |
| data | NBT, as [below](#nbt-as-json-or-snbt) |

Only loaded chunks are read or changed. A box that is not all loaded is an
error before anything is done.

**Players** are entities in every operation of the `entity` group, wherever
they play from: the host, a controller's seat or a guest, in any level.
`entity.remove` and `entity.merge_data` refuse them. A player on the way
between two levels isn't found until they arrive.

#### The properties of the game's blocks

They have Java's names and values, and mean what they do in Java: a piston
faces the way it pushes, a repeater the side its signal comes in at. Two
states of a block have different properties. This holds in every operation,
event and command, in `/setblock` and in data packs.

The game doesn't keep every property Java has. Some it works out from the
blocks beside, such as the sides a fence joins, and some it doesn't have at
all, such as whether somebody is in a bed.

| | A property the game doesn't keep |
|---|---|
| in a reply or an event | isn't there |
| in a block to set | any value Java has is taken and changes nothing: `oak_fence[north=true]` is the oak fence, and joins what is beside it |
| in a block test, worked out from beside | is asked of the block where it is: `oak_fence[north=true]` finds the fences joined to the north |
| in a block test, any other | matches no block, whatever the value |

Worked out from beside are the sides of fences, glass panes, bars, walls,
redstone dust, tripwire and chorus plants, `in_wall` of a fence gate, and
`facing`, `open` and `hinge` of a door's upper half.

Leaves have `persistent` and `distance`. The game keeps only whether a leaf is
too far from a log, which is 7. Any other leaf that nobody placed says 6,
however near its log is, so that what is read of it puts the same leaf back. One
with `persistent` has no `distance`. In a block to set, `oak_leaves[distance=3]`
is a leaf that stays, and one without `distance` is at 7, Java's default: it
decays unless it reaches a log.

A property the block doesn't have in Java is an error, and so is a value it
never has. So is one that the game has no state for, of a property it does
keep: `water[level=12]`.

#### NBT as JSON or SNBT

`world.block_data` and `entity.data` give what `/data get` shows. JSON has no
tag types, so `"as": "snbt"` asks for the exact text instead, for example
`{Health:20.0f}`. The setters take an object or SNBT text, whichever suits.

- It is merged in, as `/data merge` does: an object goes into the object
  there, and anything else, lists included, replaces what was there.
- In JSON a value takes the type of what it replaces, so writing back what
  was read changes nothing in either form. Where nothing was, a whole number
  is an int, another number a double, and true and false are bytes.
- In JSON null takes the key away. SNBT can't say that.
- Keys the game doesn't keep are ignored, as `/data` ignores them.
- An object may have 1,024 keys and go 120 deep. Numbers must be finite.
- One read gives at most 65,536 tags and one write takes at most 16,384, into
  something that has at most 16,384. Every value counts as one, a string as one more for
  each 16 characters, and an array for its length. Twenty shulker boxes full
  of enchanted, named swords are about 14,000. More is an error.
- An entity's UUID can't be changed. When copying entity data for a new
  summon, leave out `UUID`. The same level can't hold two live entities
  with that UUID.
- `Motion` and `entity.velocity` use blocks per tick, including for falling
  blocks and flying projectiles.

#### `world`

**`world.block`** The block at a position.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |

```json
{"op": "world.block", "level": "minecraft:overworld", "pos": [10, 64, -3]}
{"ok": {"id": "minecraft:oak_log", "properties": {"axis": "y"}}}
```

**`world.set_block`** Sets a block as `/setblock` does, with neighbour updates
and light. The reply is whether anything changed.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |
| `block` | block |
| `mode` | optional: `"replace"` (the default), `"destroy"` (the old block breaks and drops), `"keep"` (only into air) or `"strict"` (no neighbour updates) |
| `data` | optional: data for a block that keeps some; an error for another |

```json
{"op": "world.set_block", "level": "minecraft:overworld", "pos": [10, 64, -3], "block": "minecraft:chest[facing=east]", "data": {"Items": [{"Slot": 0, "id": "minecraft:apple", "count": 3}]}}
{"ok": true}
```

**`world.fill`** Fills a box as `/fill` does. The reply is how many blocks
changed; 0 is no error.

| Argument | |
|---|---|
| `level` | level |
| `from`, `to` | block positions of any two opposite corners. The box has at most 8,192 blocks, 2,048 with the mode `"destroy"`, or the game rule `max_block_modifications` if that is lower |
| `block` | block |
| `mode` | optional: `"replace"` (the default), `"destroy"`, `"hollow"` (a shell, air inside), `"keep"`, `"outline"` (a shell, the inside as it was) or `"strict"` |
| `filter` | optional: block test; only these are replaced. Not with `"keep"` |

It costs the same whether blocks change or not. Light settles in the ticks
after a large fill.

```json
{"op": "world.fill", "level": "minecraft:overworld", "from": [0, 64, 0], "to": [9, 67, 9], "block": "minecraft:glass", "mode": "outline"}
{"ok": 272}
```

**`world.state_id`** The number `block_get` and `block_set` use for a block
state in this run of the game. It works at any time, so `vc_init` can ask.

| Argument | |
|---|---|
| `block` | block |

```json
{"op": "world.state_id", "block": "minecraft:stone"}
{"ok": 1}
```

**`world.level_number`** The number `block_get` and `block_set` use for a level
in this run of the game. It works at any time, like `world.state_id`.

| Argument | |
|---|---|
| `level` | level |

```json
{"op": "world.level_number", "level": "minecraft:the_nether"}
{"ok": 1}
```

**`world.block_data`** A block entity's data, or null for a block that keeps
none.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |
| `as` | optional: `"json"` (the default) or `"snbt"` |

```json
{"op": "world.block_data", "level": "minecraft:overworld", "pos": [10, 64, -3]}
{"ok": {"id": "minecraft:chest", "x": 10, "y": 64, "z": -3, "Items": [{"Slot": 0, "id": "minecraft:apple", "count": 3}]}}
```

**`world.set_block_data`** Merges data into a block that keeps some. The reply
is whether anything changed.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |
| `data` | data |

```json
{"op": "world.set_block_data", "level": "minecraft:overworld", "pos": [10, 64, -3], "data": {"CustomName": "Loot"}}
{"ok": true}
```

The blocks that keep data are the containers with slots of their own (chests,
barrels, shulker boxes, dispensers, droppers, hoppers and crafters), signs,
lecterns, command blocks and spawners, the ones `/data` knows. Furnaces,
brewing stands, banners, skulls and the rest aren't among them yet. A spawner
keeps `SpawnData.entity.id`, one of the game's own mobs. Its delays,
counts and ranges are the same for every spawner and aren't part of its data.

**`world.biome`** The biome's id.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |

```json
{"op": "world.biome", "level": "minecraft:overworld", "pos": [10, 64, -3]}
{"ok": "minecraft:plains"}
```

**`world.light`** The light at a position, each from 0 to 15: `block` from
blocks, `sky` from the sky at noon, and `now`, the brighter of the two at this
time of day and weather. `sky` and `now` are null where the game has no light
for the place yet.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |

```json
{"op": "world.light", "level": "minecraft:overworld", "pos": [10, 65, -3]}
{"ok": {"block": 0, "sky": 15, "now": 4}}
```

**`world.height`** The y just above the highest block of a column, or the
bottom of the level where there is none.

| Argument | |
|---|---|
| `level` | level |
| `x`, `z` | whole numbers |
| `map` | Optional. Choose `"motion_blocking"` (default), `"motion_blocking_no_leaves"`, `"ocean_floor"` or `"world_surface"`. |

In 1.15, `motion_blocking` and `ocean_floor` use the block tag
`minecraft:blocks_motion_in_heightmap`. The former also counts fluids.
`motion_blocking_no_leaves` uses the separate
`minecraft:blocks_motion_in_heightmap_no_leaves` tag and also counts
fluids, including water in a waterlogged block. A data pack can add a
block to either tag independently. Collision shape does not determine
membership. `world_surface` counts every non-air block.

```json
{"op": "world.height", "level": "minecraft:overworld", "x": 10, "z": -3}
{"ok": 64}
```

**`world.is_loaded`** Whether the block at a position can be read and changed.
False, not an error, outside the world and in a level that isn't loaded.
The `world` operations load no land. To work where nobody is, run
[`/forceload add`](map-making.md#keep-land-loaded) with
[`command.run`](#running-commands) once. A chunk it marks is there for your
next operation if [half of the mod's fuel](#running-commands) pays for it and
commands haven't just loaded [too much
land](map-making.md#keep-land-loaded) in that level. Otherwise, as with the
rest of a large area, it comes in while the game runs: ask `world.is_loaded`.
A level keeps the land of at most 4,096 marked chunks loaded. Commands reach
the land of marks beyond those, but it doesn't come in by itself.
Each time the world opens, a dedicated server has all of it back before
`server.start`. The game's own window waits about five seconds at most.

| Argument | |
|---|---|
| `level` | level |
| `pos` | block position |

```json
{"op": "world.is_loaded", "level": "minecraft:the_nether", "pos": [0, 64, 0]}
{"ok": false}
```

**`world.raycast`** The first thing a straight line meets, or null. It goes by
the blocks' outlines, as a player's crosshair does.

| Argument | |
|---|---|
| `level` | level |
| `from` | place |
| `direction` | three numbers of any length, not all 0 |
| `distance` | optional: 0 to 256 blocks, 64 by default |
| `fluids` | optional: true to stop at water and lava. False by default |
| `entities` | optional: true to meet players, mobs, minecarts, boats, decorations and End crystals too; not items, orbs or projectiles, spectators or the dead. False by default |
| `ignore` | optional: up to 16 entities it goes through, for one that looks along it. One that has gone is no error |

It is an error if the line leaves the loaded chunks before it meets a block.

```json
{"op": "world.raycast", "level": "minecraft:overworld", "from": [0.5, 65.5, 0.5], "direction": [1, 0, 0]}
{"ok": {"hit": "block", "pos": [10, 65, 0], "block": {"id": "minecraft:stone"}, "face": "west", "point": [10.0, 65.5, 0.5], "distance": 9.5}}
{"op": "world.raycast", "level": "minecraft:overworld", "from": [0.5, 65.5, 0.5], "direction": [1, 0, 0], "entities": true}
{"ok": {"hit": "entity", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "type": "minecraft:pig", "point": [4.05, 65.5, 0.5], "distance": 3.55}}
```

`face` is `down`, `up`, `north`, `south`, `west` or `east`, and null when the
line began inside the block.

**`world.explode`** A blast, which goes off once the mods have had this
delivery's events. Its damage, knockback, drops and kills are the usual ones,
and the game rules for explosions hold. The reply is null.

| Argument | |
|---|---|
| `level` | level |
| `pos` | place |
| `power` | 0 to 12: a creeper's is 3, TNT's 4, a bed's in the Nether 5 |
| `fire` | optional: true to set fires. False by default |
| `break_blocks` | optional: false to leave every block. True by default |
| `by` | optional: entity, who gets the blame and the credit |

```json
{"op": "world.explode", "level": "minecraft:overworld", "pos": [0.5, 64, 0.5], "power": 4, "by": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11"}
{"ok": null}
```

**`world.drop_item`** Drops an item. The reply is the item entity's UUID.

| Argument | |
|---|---|
| `level` | level |
| `pos` | place |
| `item` | item, not empty |
| `velocity` | optional: velocity. By default it hops up a little, to a random side |
| `pickup_delay` | optional: ticks before it can be picked up, 0 to 32,767, 10 by default; 32,767 is never |

A level with 8,192 entities loaded takes no more from mods.

```json
{"op": "world.drop_item", "level": "minecraft:overworld", "pos": [0.5, 65, 0.5], "item": {"id": "minecraft:diamond", "count": 3}}
{"ok": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10"}
```

**`world.find_blocks`** Where blocks are in a box: a list of block positions,
from the lowest z, then the lowest y, then the lowest x.

| Argument | |
|---|---|
| `level` | level |
| `from`, `to` | block positions of any two opposite corners. The box has at most 262,144 blocks (64 × 64 × 64) |
| `block` | block test, or a list of 1 to 64 of them, any of which will do |
| `limit` | optional: the most to return, 1 to 4,096, 64 by default |

It costs by the size of the box, not by what is found.

```json
{"op": "world.find_blocks", "level": "minecraft:overworld", "from": [-16, 0, -16], "to": [15, 63, 15], "block": ["minecraft:diamond_ore", "#minecraft:logs"]}
{"ok": [[3, 12, -9], [4, 12, -9]]}
```

#### `entity`

**`entity.get`** What there is to know about an entity. Every key is always
there, and null where the entity has no such thing.

| Argument | |
|---|---|
| `entity` | entity |

```json
{"op": "entity.get", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11"}
{"ok": {"uuid": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "type": "embers:ember_wolf", "base": "minecraft:wolf", "name": "Ember Wolf", "level": "minecraft:overworld", "pos": [0.5, 64.0, 0.5], "rotation": [90.0, 0.0], "velocity": [0.0, 0.0, 0.0], "health": 30.0, "max_health": 30.0, "on_ground": true, "tags": ["boss"], "age": 0, "passengers": [], "vehicle": null}}
```

| Key | |
|---|---|
| `uuid` | Its UUID |
| `type` | Its type's id; a custom mob's own |
| `base` | For a custom mob, the id of the mob it is made from |
| `name` | A player's name, its custom name, or its type's English name |
| `level`, `pos`, `rotation` | Where it is, by its feet, and where it looks |
| `velocity` | In blocks per tick. Null when the entity has no editable motion, as for clouds, hanging decorations, End crystals and dragons |
| `health`, `max_health` | For players, mobs and the dragon |
| `on_ground` | For players, mobs, minecarts and boats |
| `tags` | The tags `/tag` lists |
| `age` | For an animal or a villager, Java's `Age`: below 0 the ticks until a baby grows up, above 0 until it can breed. For an item or an orb, its ticks in the world |
| `passengers` | The entities riding it |
| `vehicle` | What it rides |

**`entity.find`** The living players and loaded entities that fit everything
given, each as `entity.get` tells of it.

| Argument | |
|---|---|
| `level` | level |
| `type` | optional: a type's id or tag, or a list of 1 to 64 of them. A custom mob goes by its own id and by its base's; the id `minecraft:player` finds players. A type or tag that doesn't exist is an error |
| `tag` | optional: a tag it has |
| `from`, `to` | optional, both or neither: three numbers each, two opposite corners of a box that its hitbox touches |
| `center` | optional: three numbers |
| `radius` | optional, with `center`: how far its feet may be from there, 0 or more |
| `limit` | optional: the most to return, 1 to 512, 64 by default |
| `sort` | optional: `"nearest"` or `"furthest"` from `center`, or `"none"`. Nearest first by default with a `center`, else none |

The search includes the objects command selectors see, such as falling
blocks, thrown potions, fireballs and area effect clouds. Pass the returned
`uuid` to `entity.get`, `entity.tag` or `command.run`'s `as` while the object
is loaded. If objects in different levels share a UUID, the search uses
selector order, starting with the Overworld, Nether and End, then custom
levels by path and namespace. A removed object stops matching immediately.

Without a sort, players come first and the rest in no order to rely on.

```json
{"op": "entity.find", "level": "minecraft:overworld", "type": "#minecraft:undead", "center": [0, 64, 0], "radius": 16, "limit": 1}
{"ok": [{"uuid": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "type": "minecraft:zombie", "base": null, "name": "Zombie", "level": "minecraft:overworld", "pos": [3.5, 64.0, 1.5], "rotation": [0.0, 0.0], "velocity": [0.0, -0.0784, 0.0], "health": 20.0, "max_health": 20.0, "on_ground": true, "tags": [], "age": null, "passengers": [], "vehicle": null}]}
```

**`entity.summon`** Summons a mob, a custom one too. The reply is its UUID, or
null for lightning, which is over at once.

| Argument | |
|---|---|
| `level` | level |
| `pos` | place, for its feet |
| `type` | A mob's ID or `"minecraft:lightning_bolt"`. For other objects, use [`command.run`](#running-commands) with `/summon` |
| `data` | optional: data, merged into the new mob's. Its `Pos` is ignored |
| `rotation` | optional: rotation |

A monster is refused in Peaceful. A level with 8,192 entities loaded
takes no more from mods.

```json
{"op": "entity.summon", "level": "minecraft:overworld", "pos": [0.5, 64, 0.5], "type": "minecraft:zombie", "data": {"CustomName": "Bob", "PersistenceRequired": true}}
{"ok": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10"}
```

**`entity.remove`** Takes an entity out of its level: it doesn't die, so there
is no loot, no experience and no `entity.died`. Whatever rode it stands. A
player and the ender dragon are refused. The reply is null.

| Argument | |
|---|---|
| `entity` | entity |

```json
{"op": "entity.remove", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10"}
{"ok": null}
```

**`entity.teleport`** Moves an entity. The reply is null.

| Argument | |
|---|---|
| `entity` | entity |
| `pos` | place. For a player it needn't be loaded: it loads around them |
| `level` | optional: level, its own by default. Only a player can go to another, and gets there once the event is over |
| `rotation` | optional: rotation, as it was by default |

```json
{"op": "entity.teleport", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "pos": [100.5, 70, 0.5], "rotation": [180, 0]}
{"ok": null}
```

**`entity.velocity`** Reads an entity's velocity, or sets it, or adds to it.
The reply is the velocity it has then.

| Argument | |
|---|---|
| `entity` | An entity whose `velocity` in `entity.get` is not null |
| `velocity` | optional: velocity, its new one |
| `add` | optional, instead: velocity to add; the sum is kept from -10 to 10 each way |

```json
{"op": "entity.velocity", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "add": [0, 0.8, 0]}
{"ok": [0.0, 0.8, 0.0]}
```

**`entity.hurt`** Hurts an entity as `/damage` does. The reply is whether it
took any: not while it is immune, in Creative and so on.

| Argument | |
|---|---|
| `entity` | entity |
| `amount` | 0 to 1,000,000; a heart is 2 |
| `type` | optional: a damage type's id, `"minecraft:generic"` by default |
| `by` | optional: entity, who did it |

```json
{"op": "entity.hurt", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "amount": 6, "type": "minecraft:magic", "by": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11"}
{"ok": true}
```

**`entity.heal`** Heals a living player or mob, never over its most. The reply
is its health then.

| Argument | |
|---|---|
| `entity` | entity |
| `amount` | 0 to 1,000,000 |

```json
{"op": "entity.heal", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "amount": 4}
{"ok": 18.0}
```

**`entity.data`** An entity's data, a player's too.

| Argument | |
|---|---|
| `entity` | entity |
| `as` | optional: `"json"` (the default) or `"snbt"` |

```json
{"op": "entity.data", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "as": "snbt"}
{"ok": "{Health:20.0f,CustomName:\"Bob\"}"}
```

**`entity.merge_data`** Merges data into an entity's. The reply is whether
anything changed. A player is refused, and so is a new `Pos` that isn't
loaded.

| Argument | |
|---|---|
| `entity` | entity |
| `data` | data |

```json
{"op": "entity.merge_data", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "data": {"Health": 10}}
{"ok": true}
```

A key the game doesn't keep, such as `NoAI`, changes nothing. To make a mob
stand still, use `mob.intent` with `"stop": true`.

**`entity.effect`** Gives a living player or mob an effect as `/effect give`
does. The reply is whether it took: not one it is immune to, nor a weaker one
than it has.

| Argument | |
|---|---|
| `entity` | entity |
| `effect` | an effect's id |
| `ticks` | optional: how long, 1 to 20,000,000. By default 600, or 1 for an instant effect |
| `infinite` | optional: true for one without an end, whatever `ticks` says |
| `amplifier` | optional: 0 to 255, one less than the level shown. 0 by default |
| `particles` | optional: false to hide them. True by default |

```json
{"op": "entity.effect", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "effect": "minecraft:speed", "ticks": 200, "amplifier": 1}
{"ok": true}
```

**`entity.clear_effect`** Ends one effect, or every one. The reply is whether
there was any to end.

| Argument | |
|---|---|
| `entity` | entity |
| `effect` | optional: an effect's id |

```json
{"op": "entity.clear_effect", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11"}
{"ok": true}
```

**`entity.attribute`** An attribute of a player or a mob. `value` is what
counts, with the modifiers of its gear and effects; `modifiers` are those that
commands and mods gave it. An error for an entity that has no such attribute.

| Argument | |
|---|---|
| `entity` | entity |
| `attribute` | an attribute's id |

```json
{"op": "entity.attribute", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "attribute": "minecraft:max_health"}
{"ok": {"value": 24.0, "base": 20.0, "default": 20.0, "modifiers": [{"id": "my_mod:boost", "amount": 4.0, "operation": "add_value"}]}}
```

**`entity.set_attribute`** Changes an attribute: first the base, then `remove`,
then `add`. The reply is what `entity.attribute` tells then.

| Argument | |
|---|---|
| `entity` | entity |
| `attribute` | an attribute's id |
| `base` | optional: the new base, -1,000,000 to 1,000,000. The value stays in the attribute's own range |
| `reset` | optional, instead: true for the default base |
| `remove` | optional: a modifier's id. No error if it isn't there |
| `add` | optional: `{"id", "amount", "operation"}`, in place of one with the same id. The id is of 256 characters at most, the amount from -10,000 to 10,000 and the operation `"add_value"`, `"add_multiplied_base"` or `"add_multiplied_total"` |

It leaves at most 64 modifiers on one attribute.

```json
{"op": "entity.set_attribute", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "attribute": "minecraft:max_health", "add": {"id": "my_mod:boost", "amount": 4, "operation": "add_value"}}
{"ok": {"value": 24.0, "base": 20.0, "default": 20.0, "modifiers": [{"id": "my_mod:boost", "amount": 4.0, "operation": "add_value"}]}}
```

**`entity.tag`** Gives an entity a tag. The reply is whether it is new. An
entity holds 1,024.

| Argument | |
|---|---|
| `entity` | entity |
| `tag` | 1 to 256 letters (a–z, A–Z), digits, `_`, `-`, `.` and `+` |

```json
{"op": "entity.tag", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "tag": "vip"}
{"ok": true}
```

**`entity.untag`** Takes a tag away. The reply is whether it was there.

| Argument | |
|---|---|
| `entity` | entity |
| `tag` | as for `entity.tag` |

```json
{"op": "entity.untag", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "tag": "vip"}
{"ok": true}
```

**`entity.ride`** Sets an entity on another as `/ride` does, or takes it off.
The reply is whether anything changed; what `/ride` refuses is an error.

| Argument | |
|---|---|
| `entity` | entity, the rider |
| `vehicle` | entity in the same level, not a player; or null, which must be there, to get off |

At most 16 entities ride on each other.

```json
{"op": "entity.ride", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "vehicle": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10"}
{"ok": true}
{"op": "entity.ride", "entity": "5b3b6b3e-6c3f-4c5e-9d0a-0f2f3f1c9d11", "vehicle": null}
{"ok": true}
```

#### `mob`

These take a living mob; a player or anything else is an error. What they do
is under [Custom mobs](#custom-mobs).

**`mob.intent`** Has a mob do something in place of its own goals. The reply is
null.

| Argument | |
|---|---|
| `entity` | entity, a mob |
| `move_to` | three numbers or an entity: go there |
| `look_at` | three numbers or an entity |
| `attack` | entity |
| `stop` | true: stand still |
| `speed` | optional, with `move_to` and `attack`: above 0, up to 4, 1 by default |
| `within` | optional, with `move_to`: how near is near enough, 0.5 to 64, 1.5 by default |

Exactly one of `move_to`, `look_at`, `attack` and `stop`, and `speed` and
`within` only where they belong.

```json
{"op": "mob.intent", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "move_to": [10, 64, -3], "speed": 1.2}
{"ok": null}
```

**`mob.clear_intent`** The mob is its own again. The reply is whether it had
an intent.

| Argument | |
|---|---|
| `entity` | entity, a mob |

```json
{"op": "mob.clear_intent", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10"}
{"ok": true}
```

**`mob.variant`** Makes a mob a custom one made from the same base, or its base
again. The reply is null.

| Argument | |
|---|---|
| `entity` | entity, a mob |
| `variant` | a custom mob's id; or null, which must be there, for the base |

```json
{"op": "mob.variant", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "variant": "embers:ghoul"}
{"ok": null}
```

#### What they cost

A call costs 1,000 fuel and 8 for each byte of the request and of the reply.
On top of that comes what the operation does.

| Operation | Fuel |
|---|---|
| `world.is_loaded` | 100 |
| `world.block`, `world.light`, `world.state_id`, `world.level_number` | 2,000 |
| `world.biome` | 5,000 |
| `world.height` | 8,000 |
| `world.set_block` | 8,000, and 15,000 more with `"destroy"`. Then 200 for each cell its light is worked out at: about 800,000 for a lamp in the open, up to 3,000,000 for a hole in a wide roof and next to nothing for a stone on the ground. `block_set` pays for its light in the same way |
| `world.fill` | For each block of the box, changed or not: 5,000, with `"strict"` 1,500, with `"destroy"` 15,000, and 500 more with a filter |
| `world.find_blocks` | 25 for each block of the box, and 250 for each different block state in it times each block test. Where a test asks for a property that comes from the blocks beside, 1,000 more for each block it could be, times each block test |
| `world.raycast` | 5,000 and 100 for each block of `distance`. With `entities`, 100 for each entity of the level and a look-up for each in `ignore` |
| `world.explode` | 100,000 and 200 for each entity of the level. Then 250,000 times the power squared if it breaks blocks, and 60 for each block of the lines from it to every entity within twice its power: (2 × width + 2)² × (2 × height + 2) lines to each. It goes off after the event, and what has come near by then is paid for at that time. If that is more than half of the fuel the mod has left, the explosion is left out, and the log says so once |
| `world.drop_item` | 5,000 and the item's data |
| Data | 10,000 each time it is made: once to read, three times to change. 400 for each tag then, 1,000 more for each that is written, and 40 for each byte of SNBT given |
| An entity's UUID, looked up | 10 for each loaded entity of every level and 640 for each player. Every operation that takes one pays it, also for the `as` of `command.run` and a UUID in a command or a text component. Where only players are looked for it is less |
| `entity.get` | 5,000 and 5 for each mob of the level |
| `entity.find` | 100 for each entity of the level, what `entity.get` costs for each one returned, and 250 for each kind of entity there times each `type` |
| `entity.summon` | 10,000 and the data |
| `entity.set_attribute` | 5,000 and 1,500 for each modifier it has |
| `entity.tag`, `entity.untag` | 5,000, and for each tag it has 40 and 2 for each character |
| The rest of `entity` and `mob` | 5,000 |

An event that would need more fuel than the mod has left stops the mod, so
split large work over ticks: two of the largest fills don't fit in one event.
The light after a fill, or after a block set with `"strict"`, is worked out in
the ticks that follow and isn't charged.

## Commands

`command.register` adds a command. It works at any time, also in `vc_init`,
and the command is there until the mod stops.

```json
{"op": "command.register", "name": "heal", "description": "Heals players",
 "permission": 2,
 "args": [
   {"name": "who", "type": "players"},
   {"name": "amount", "type": "number", "min": 0.5, "max": 1024, "optional": true}
 ]}
```

```json
{"ok": {"names": ["heal", "gems:heal"]}}
```

| Argument | Default | |
|---|---|---|
| `name` | needed | 1 to 32 of `a-z`, `0-9`, `_` and `-`, a letter first |
| `description` | none | one line of up to 256 characters, for `/help` |
| `permission` | 0 | the level it needs: 0 everyone, 1 moderators, 2 gamemasters (cheats), 3 admins, 4 owners |
| `args` | none | the arguments, up to 16 |
| `forms` | | in place of `args`: 1 to 32 lists of arguments, each a way to write the command |

`names` is what it can be typed as. `/<mod id>:<name>` always works. `/<name>`
does when no command of the game has the name and no other mod had it first;
when that mod stops, the next one gets it. A mod can't replace a command of the
game: names of a dedicated server's own commands (`op`, `stop`, ...) are the
game's too, wherever the world runs. A mod can have 128 commands and all mods
1,024. The same name twice from one mod is an error.

### Arguments

Each argument is `{"name", "type"}` with what its type takes. The name is 1 to
32 letters, digits, `_`, `-`, `.` and `+`, once in a form. With
`"optional": true` it may be left out; only optional arguments can follow one,
and nothing can follow a `greedy`.

| Type | What is typed | What the mod gets |
|---|---|---|
| `literal` | the argument's own name | `true` |
| `word` | letters, digits, `_`, `-`, `.` and `+` | text |
| `text` | one such word, or anything in quotes | text |
| `greedy` | the rest of the line | text |
| `int` | a whole number, from `min` to `max` | number |
| `number` | a number, from `min` to `max` | number |
| `bool` | `true` or `false` | true or false |
| `choice` | one of `choices`: words without spaces, up to 64 characters each and 1,024 in a command | text |
| `player` | a name, UUID or selector for one player | UUID |
| `players` | the same for any number | list of UUIDs |
| `entity` | a name, UUID or selector for one player or entity | UUID |
| `entities` | the same for any number, 4,096 at most | list of UUIDs |
| `pos` | `1 64 -3`, `~ ~1 ~`, `^ ^ ^2`; whole x and z are a block's middle | `[x, y, z]` |
| `block_pos` | the same, a block | `[x, y, z]`, whole numbers |
| `block` | `oak_log[axis=x]` | a block |
| `item` | `diamond_sword[custom_name='Edge']` | an item with the count 1 |

The parser's own readers read them, so they are typed, suggested and refused
in the same words as in the game's commands. `min` and `max` can both be left
out. As in the game, someone below level 2 can type a name but no selector, and
an argument that finds nobody fails the command before the mod hears of it.

With `forms` the first that fits the whole line is used, so a subcommand is a
`literal`:

```json
{"op": "command.register", "name": "shop", "forms": [
  [{"name": "open", "type": "literal"}],
  [{"name": "price", "type": "literal"}, {"name": "item", "type": "item"},
   {"name": "gems", "type": "int", "min": 1, "max": 999}]
]}
```

### Where it works

A mod's command works wherever the game's do: chat of the host, split-screen
players and LAN guests (who don't need the mod), a dedicated server's console,
command blocks, functions, `/schedule`, `/execute ... run` and `return run`.
`/help` lists it, and it has suggestions and red error text as it is typed. To
someone below its level it doesn't exist.

- A function is parsed when it is loaded, before `vc_init` or after. When a
  mod's command comes or goes, all functions are parsed again at the end of the
  tick, or once 5 seconds have passed since the last time (and a tick more for
  every 8 KiB of functions), so register a mod's commands together. That isn't
  a `/reload`, so `#minecraft:load` doesn't run again. A
  function that uses a command nobody has doesn't load, and it does once the
  command is there. Functions have level 2, so one that uses a command of level
  3 or 4 doesn't load either.
- A LAN guest who clicks a text or dialog button that runs a mod's command is
  asked to confirm it first, since their own game doesn't know the command.

### When a command runs

The mod gets `command.called` at once, in the middle of the command, and can
use every operation:

```json
{"event": "command.called", "tick": 1200, "command": "heal",
 "args": {"who": ["b50ad385-829d-3141-a216-7e7d7539ba7f"], "amount": 4.0},
 "player": "b50ad385-829d-3141-a216-7e7d7539ba7f", "permission": 2,
 "level": "minecraft:overworld", "pos": [8.5, 61.0, 8.5], "rotation": [90.0, 0.0]}
```

- `command` is the name it was registered with. `args` has each argument that
  was given, by name.
- `player` or `entity` is who runs it, as `/execute as` says. The console
  and a command block have neither.
- `level`, `pos` and `rotation` (yaw, pitch) are where it runs, as
  `/execute in`, `at` and `rotated` say. `permission` is the level it runs at.

The answer is the command's result:

```json
{"result": 1, "feedback": {"text": "Healed 1 player", "color": "green"}}
```

| Answer | Default | |
|---|---|---|
| `result` | 1 | a whole number: what `/execute store result` stores |
| `feedback` | none | text or a text component, up to 16 KiB, for whoever ran it only |
| `error` | none | text, up to 1,024 characters: the command fails with it, its result is 0 and the rest is ignored |

No answer, or `null`, is a success with the result 1. A wrong answer (a
`result` that isn't whole, a `feedback` that isn't a component) fails the
command and says so; the mod goes on.

- **A mod that is stopped by its handler** (a trap, no fuel, an answer that
  isn't JSON) fails the command with `The mod Gems was stopped: ...`. Its
  commands are gone from then on. A function that was parsed with one skips
  that line until the functions are parsed again.
- **A mod that is busy.** A mod with less fuel than one event may use isn't
  called: the command fails with `The mod Gems is too busy; try again soon`. So
  players can't get a mod stopped by running its commands. A guest who has
  [done too much](#events) reads the same.
- **No mod runs inside another.** A mod's command run by any mod's
  `command.run` or its functions, its own included, fails with
  `A mod's command can't run while a mod is running`. Put what both need in a
  function of your code.

### Commands that are typed

`before.command` and `command` are about lines that a player or a dedicated
server's console typed: in chat, on a split-screen player's keyboard, by a CLI
agent, or by clicking text. `text` is the line without its slash. They come for
every line, also a wrong one and the game's `/stop`. If a mod cancels it,
nothing happens and nothing is shown. Commands inside functions and command
blocks, and those of `command.run`, aren't asked about or told.

```json
{"event": "before.command", "tick": 1200, "text": "time set day",
 "player": "b50ad385-829d-3141-a216-7e7d7539ba7f",
 "level": "minecraft:overworld", "pos": [8.5, 61.0, 8.5]}
```

### Running commands

```json
{"op": "command.run", "command": "execute if entity @e[type=cow,distance=..10]",
 "as": "b50ad385-829d-3141-a216-7e7d7539ba7f",
 "at": {"level": "minecraft:the_nether", "pos": [0.5, 64, 0.5], "rotation": [0, 0]}}
```

```json
{"ok": {"result": 3, "feedback": ["Test passed. Count: 3"], "errors": []}}
```

| Argument | Default | |
|---|---|---|
| `command` | needed | one line of up to 32,500 bytes, with or without the slash |
| `as` | the server | the UUID of a player or loaded entity, who `@s` is |
| `at` | where `as` is, or the world spawn | any of `level`, `pos` and `rotation` |

Without `as`, each command starts at the current world spawn in its own
level, including a custom level. A `/setworldspawn` earlier in the same
batch takes effect immediately. Each field of `at` overrides just that
field, so `{"at": {"pos": [8, 70, 8]}}` keeps the source's level.

`result` is what `/execute store result` would store, 0 when it failed.
`feedback` is what the command said, up to 100 lines, and `errors` what
it says in red. Nobody else reads either. As in the game, a failing
command inside a function says nothing, and `time`, `weather`, `gamerule` and
`difficulty` say nothing here, since the game changes them just after.

It always has the server's rights, whoever `as` is. So a mod with commands can
do to a world what an operator can. It can't reach a dedicated server's own
commands (`/op`, `/deop`, `/ban`, `/pardon`, `/kick`, `/whitelist`, `/stop`,
`/save-all`, `/publish` and the rest): they aren't in the parser that this,
`/execute`, functions and command blocks use. `/datapack create`, which writes
files, is refused too.

**What it costs.** 20,000 fuel and 40 for each byte of the line, 4,000 for each
command that runs (each line of a function is one), and then the work it does:
about 300 for each entity looked at and 4,800 for each block changed. A
function's macro lines are read again each time: 2,400 for each and 40 for each
of its bytes. A UUID costs [a look-up](#what-they-cost), and `/ride` 75 for
each mob of the levels. Putting something in more places costs what it takes in
the save as well, about 56 for each byte: `/clone` and `/place template` pay
for chests' items, signs' text and command blocks' commands, and `/give`,
`/item` and `/loot` for each stack's components. A mod that hasn't enough is
stopped, as everywhere, and the command ends there; what it did so far stays.
Land that `/forceload` keeps and that isn't in yet costs 9,830,400 for each
piece of 32 by 32 blocks a command loads. Commands load such land with at most
half of the fuel the mod has left. Beyond that they say "That position is not
loaded", and the land comes in by itself while the game runs, so the mod can
try again later. The land `/summon` needs costs the same, but without that
limit. A mod that hasn't enough for it gets "The command does too much at once
and stopped", and that land doesn't come in by itself.
`/place` costs 5,000,000 and a template's blocks, `/datapack` 20,000,000, and
`/locate` and `/reload` 40,000,000, most of what an event may use.

**What it can't do**, so that a mistake doesn't end the game: add an entity or
item when the loaded levels have 4,096, a score when the scoreboard has 65,536
or 16,384 holders, or to `/data`'s storage when it holds 250,000 values (16
letters of text count as one more).

What its commands leave behind, such as a command block or a scheduled
function, is the game's from then on: it costs the mod nothing and has the
game's limits.

## Scores

The `score` operations change the world's scoreboard with the code of
`/scoreboard`, so what is shown, teams and the save follow. Nobody is told.

| Operation | Reply |
|---|---|
| `score.get {objective, holder}` | the score, or `null` when it has none |
| `score.set {objective, holder, value}` | the score |
| `score.add {objective, holder, value}` | the new score; one that wasn't there was 0. `value` may be below 0, and it wraps around as in Java |
| `score.objective {action: "create", name, criterion?, title?}` | `true`, or `false` when there is one with that name |
| `score.objective {action: "remove", name}` | `true`, or `false` when there is none |
| `score.objective {action: "list"}` | `[{"name", "criterion", "title", "display"}]` |
| `score.display {slot, objective?}` | whether it changed; without `objective` the slot shows nothing |

```json
{"op": "score.add", "objective": "gems", "holder": "Alex", "value": 5}
{"ok": 12}
{"op": "score.objective", "action": "create", "name": "gems", "title": {"text": "Gems", "color": "green"}}
{"ok": true}
{"op": "score.objective", "action": "list"}
{"ok": [{"name": "gems", "criterion": "dummy", "title": {"text": "", "extra": [{"text": "Gems", "color": "green"}]}, "display": "integer"}]}
{"op": "score.display", "slot": "sidebar", "objective": "gems"}
{"ok": true}
```

- `holder` is a player's name (in any case while they are online) or UUID, a
  loaded entity's UUID, or any other name of up to 64 characters without
  spaces, such as `#total`. Selectors and `*` are for `command.run`. A player
  who isn't online is found by UUID only if they have a score, and not when more
  than 2,048 names have one; give the name then.
- `value` is a whole number of 32 bits. An objective whose `criterion` the game
  counts itself (`health`) can't be set.
- `name` is 1 to 64 letters, digits, `_`, `-`, `.` and `+`. `criterion` is as
  for `/scoreboard`, `dummy` without it. `title` is text or a component of up
  to 4 KiB, the name without it. `list` gives a plain one as text and a styled
  one as a component with its parts in `extra`. `display` is `integer` or
  `hearts`.
- `slot` is `list`, `sidebar`, `below_name` or `sidebar.team.<colour>`.
- A mod can't add an objective when there are 1,024, or a score when the
  scoreboard has 65,536, or a holder when it has 16,384.

## Sounds and particles

What `/playsound`, `/stopsound` and `/particle` do, for the host, split-screen
players and LAN guests.

```json
{"op": "effect.sound", "sound": "minecraft:block.bell.use", "level": "minecraft:overworld", "pos": [8.5, 61, 8.5], "volume": 2}
{"ok": 3}
```

| `effect.sound` | Default | |
|---|---|---|
| `sound` | needed | an id of up to 256 bytes, also one that only a resource pack has. A player whose game doesn't know it hears nothing |
| `level` and `pos`, or `entity` | each player's own place | where it is; `entity` is a UUID, and the sound stays where that entity is now |
| `players` | everyone | up to 256 names or UUIDs of players in the game |
| `category` | `master` | `master`, `music`, `record`, `weather`, `block`, `hostile`, `neutral`, `player`, `ambient` or `ui` |
| `volume` | 1 | 0 or more. Above 1 it is heard farther away, 16 blocks for each |
| `pitch` | 1 | 0 to 2; below 0.5 sounds like 0.5 |
| `min_volume` | 0 | 0 to 1: how loud those too far away hear it |

The reply is how many players it was played to. A mod can play 256 sounds in a
tick.

`effect.stop_sound {sound?, category?, players?}` stops one sound, one
category's or, with neither, every sound, and returns `null`.

```json
{"op": "effect.stop_sound", "category": "music", "players": ["Alex"]}
{"ok": null}
{"op": "effect.particle", "particle": "flame", "level": "minecraft:overworld", "pos": [8.5, 62, 8.5], "delta": [0.5, 0.5, 0.5], "count": 20}
{"ok": 2}
```

| `effect.particle` | Default | |
|---|---|---|
| `particle` | needed | as `/particle` takes it, with its options: `flame`, `block{block_state:"minecraft:stone"}` |
| `level`, `pos` | needed | |
| `delta` | `[0, 0, 0]` | how far they spread; with a `count` of 0, the way one particle flies |
| `speed` | 0 | 0 or more |
| `count` | 1 | 0 to 16,384 |
| `force` | `false` | seen from 512 blocks away in place of 32 |
| `players` | everyone | up to 256 names or UUIDs: who has to be near |

The reply is how many of `players` are near enough; with none, nothing is
shown. The particles are the level's, so others who are near see them too. A
mod can show 16,384 particles in 256 calls in a tick. A kind the game doesn't
draw yet (`elder_guardian`) is an error that says so.

## Custom blocks and items

Definitions are read once at launch. Ids are `mod_id:file_name`.

```json
{
  "name": "Lucky Block",
  "textures": { "all": "lucky_blocks:block/lucky_block" },
  "shape": "cube",
  "render": "opaque",
  "hardness": 1.5, "resistance": 6.0,
  "tool": "pickaxe", "level": "stone", "requires_tool": true,
  "sound": "stone", "light": 7, "opacity": 15,
  "facing": "horizontal",
  "properties": { "lit": ["false", "true"] },
  "drops": "self", "flammable": false, "gravity": false,
  "random_ticks": false,
  "item": { "max_stack": 64, "tab": "building_blocks" }
}
```

- Every field may be left out. The defaults make a plain stone-like cube:
  hardness 1, resistance equal to the hardness, no light, `building_blocks`.
  An unknown field is ignored with a warning in the log. Any other mistake
  refuses the whole mod, with the file and field of each one named.
- `textures`: `all`, or by face: `north`, `south`, `east`, `west`, `up` and
  `down`, with `front`, `back`, `side`, `top`, `bottom` and `end` for groups
  of them. They describe the block facing north. A cross takes `cross`.
- `shape`: `cube`, `cross`, `none` or a list of boxes in sixteenths
  (`[[0, 0, 0, 16, 8, 16]]`, eight at most). `render`: `opaque`, `cutout` or
  `translucent`. A blockstates file in the mod's `assets/` replaces the
  generated model. [Its assets](#its-assets) says where pictures come from.
- `hardness` -1 is a block that can't be broken. `level` (`wood`, `stone`,
  `copper`, `iron`, `gold`, `diamond` or `netherite`) only counts with
  `requires_tool`. `sound` is one of Java's block sound types in lower case
  (`stone`, `wood`, `amethyst`, ...). `opacity` is 15 for an opaque cube and 0
  for anything else unless given.
- `facing`: `none`, `axis`, `horizontal` or `all`. It adds the property
  `axis` or `facing`, set as the block is placed: the front towards the
  player. `properties` adds up to four named properties; the first value of
  each is its default. A block may have 64 states.
- `drops`: `self`, `none` or `loot`, the table `<mod_id>:blocks/<name>` in the
  mod's `data/`. Without that table a `loot` block drops nothing. No loot
  table is read for the other two.
- `flammable` burns and catches fire as planks do. `gravity` falls as sand
  does.

```json
{
  "name": "Ruby Pickaxe",
  "texture": "gems:item/ruby_pickaxe",
  "max_stack": 1, "durability": 900, "rarity": "rare",
  "tool": { "kind": "pickaxe", "level": "diamond", "speed": 9.0, "damage": 5.0, "attack_speed": 1.2 },
  "food": null, "fuel_ticks": 0, "glint": false,
  "lore": ["Red, and very sharp."], "tab": "tools_and_utilities"
}
```

- A block's item is made for it. A file in `items/` can't have the name of
  one of the mod's blocks.
- `tool`: `damage` and `attack_speed` are what the tooltip shows. `level` is
  what the tool can mine and how well it enchants; it decides nothing else
  that Java ties to a material, so no ingot repairs the tool on an anvil (two of them combine),
  piglins ignore a gold-level one and a smithing table can't upgrade it.
- `food`: `{ "nutrition": 4, "saturation": 2.4, "can_always_eat": false }`.
  A tool can't also be food.

**Numbers.** States 23373–24575, items 4096–8191 and texture layers
5747–6770 belong to mods. They are assigned at launch in order of mod id, then
name, so the same mods give the same numbers. They are never saved. All mods
together may have 1139 states, 4095 items and 1023 textures: the last 64
states and the last item are for placeholders, and the first layer is their
texture. A mod that doesn't fit is refused and the next ones still load.

**Saves.** A chunk record lists the names of the mod states in it, and a mod
item is written by name. A name whose mod is missing becomes a placeholder: a
visible purple-and-black block or an unusable item that keeps the name,
properties and count, and turns back when the mod returns. Every distinct
missing block takes one of the states no mod uses. When none is left the game
says so, the rest look alike, and their names are kept in the chunk's record.
All missing items share one item number. Their stacks don't merge, and pistons
don't move missing blocks. When a mod comes back with other properties on a
block, each value it still has is kept and the rest are its defaults. A chunk
or stack without mod content is written exactly as before, so a world that
never used mods stays readable by 1.12. [Saves](saves.md#blocks-and-items-of-mods)
has the formats.

**What mod content doesn't do yet.** It has no statistics of its own.

## Custom mobs

A custom mob is a named variant of an existing mob, not a new body:

```json
{
  "name": "Ember Wolf", "base": "minecraft:wolf",
  "texture": "embers:entity/ember_wolf",
  "health": 30.0, "attack": 6.0, "speed": 0.34, "follow_range": 24.0,
  "loot_table": "embers:entities/ember_wolf",
  "fire_immune": true, "burns_in_daylight": false,
  "spawn": { "biomes": ["#minecraft:is_nether"], "weight": 8, "group": [1, 3] },
  "egg": { "tab": "spawn_eggs" }
}
```

It keeps its base's model, sounds and behaviour except where the file or the
mod's code says otherwise. Only `name` and `base` are needed; a field left
out keeps the base's value. A file that is wrong is refused with the field
and what it may be, and the mod's other files still load.

- `base`: any of the game's mobs except the ender dragon (its parts and path
  belong to the End's fight) and the wither (its health runs its shield, boss
  bar and attacks).
- `name`: 1 to 64 characters, no formatting codes. It is what death messages,
  `/summon` and F3 say. As for any mob, only a name tag shows a name over its
  head.
- `health` 1–1024, `attack` 0–2048, `follow_range` 1–128. For slimes, magma
  cubes and sulfur cubes the numbers are the large one's, and smaller ones
  keep Java's proportions. A wolf's health is the same wild and tame.
- `speed` 0–1, as Java's `movement_speed` (a zombie's is 0.23), in the air
  too. Bats, phantoms, vexes, squid, glow squid and shulkers move at a pace of
  their own and refuse it. A horse's replaces its random speed.
- `loot_table`: a data pack's table, or the mod's own from its `data/`. A
  table nothing defines drops nothing. `minecraft:entities/<mob>` drops what
  that mob drops. Experience and worn gear are the base's.
- `texture`: replaces the base's own coat in every climate, colour and mood.
  What lies over the coat (a collar, a saddle, armour, a villager's clothes,
  wool, glowing eyes, a breeze's wind, a warden's lights, a mooshroom's
  mushrooms) stays; a horse's markings go. The picture has the proportions of
  the base's and is fitted to its size. An allay's robe and wings and a vex's
  tail and wings may be partly see-through, as Java's are. A baby uses
  `<texture>_baby`, and the base's when there is none (a small sulfur cube is
  a baby). A slime's shell is part of its picture; a sulfur cube's is not. A
  tropical fish's picture is the small body's (`tropical_a`), without a
  pattern or a dye, and a pufferfish's is worn by all three of its sizes.
- `spawn`: 1 to 64 biomes or biome tags, a `weight` of 1–1000 beside Java's
  own entries, and a `group` of 1–16 (one mob without it). Java's caps, pack
  walk and distances apply, and the light its base's category needs: dark for
  monsters, light for animals. Rules Java has for one species only (wolves on
  grass, slimes in slime chunks) don't. A structure's own spawn list still
  replaces the biome's. Bases Java never spawns by itself (golems, villagers,
  the allay) refuse `spawn`.
- `egg`: an item `mod_id:<mob>_spawn_egg` on the creative tab `tab`, with the
  base's egg's colours or its own, `"colors": ["#3a1a10", "#ff8a2a"]`, unless
  the mod has a picture `item/<mob>_spawn_egg`. On a
  spawner it spawns the mob in front, since a spawner holds the game's mobs.

**What becomes of one.** Growing up and taming keep it. Two of the same custom
mob have a custom baby; any other pair has the base's. A split slime and a
zombie's reinforcements are custom too. A conversion (a zombie that drowns, a
pig struck by lightning) makes Java's mob and ends it. Eggs it lays or spawns
hatch as the base, an allay's copy is the base, and a bucket doesn't pick one
up.

**Saves.** The mob's record keeps the id beside its attributes. If the mod is
missing the mob is saved unchanged and plays as its base, with the base's
health and name, and turns back when the mod returns. `/summon` accepts the
id. A LAN guest is sent the id and the name, so one without the mod sees the
base under the right name.

**Mod code.** `mob.variant` makes a mob a custom one of the same base, or its
base again, keeping its share of health. `mob.intent` steers any mob, custom
or not, in place of its own goals:

```json
{ "move_to": [10, 64, -3], "speed": 1.2, "within": 1.5 }
{ "look_at": "<uuid>" }
{ "attack": "<uuid>", "speed": 1.3 }
{ "stop": true }
```

- A place is three numbers or an entity's UUID. `speed` is a goal's modifier
  on the mob's own speed, above 0 and up to 4, and `within` 0.5–64 blocks.
- It holds until `mob.clear_intent`, another intent, or it can't go on: the
  mob dies or leaves, whoever it names dies, leaves or can't be attacked, or
  the mob gets nowhere for ten seconds. Then the mob is its own again.
- It uses the navigation and move controls of the mob's own goals. Ghasts,
  happy ghasts and nautiluses go in a straight line.
- `attack` is a melee blow once a second with the mob's own damage, whatever
  the mob does by itself. A mob with no attack damage is refused unless its
  file gives it some, and so is a creeper.
- It waits while a rider steers the mob, and while it sleeps, sits on its
  owner's order, trades, or is dug in, rolled up or frozen. A lead holds
  it, and its ten seconds don't run out meanwhile. A mob that rides something
  looks and hits but doesn't walk.
- Bats, phantoms, vexes, squid, glow squid, shulkers and the wither can't be
  steered.
- It is not saved: a mob that is unloaded and comes back has none.

## Players

The `player` operations work on everyone in the game: the host, split-screen
players, LAN guests, a dedicated server's players and command-line agents, in
every loaded level. A player is named by UUID. Each operation is done when it
answers. Only what is on screens, and a kick, follow after the events being
delivered.

An operation for one player takes `"player": uuid`. One marked *several* takes
exactly one of `"player": uuid`, `"players": [uuid, ...]` (256 at most) and,
where it says so, `"all": true`. A player who doesn't exist is an error, and
then nothing happened for the others either.

*Dead players* can be looked up, sent text and dialogs, kicked, and have their
game mode, advancements and spawn point changed. `give`, `take`, `set_slot`, a
change with `experience` or `hunger` and `menu.show` are errors, `"Alex is
dead"`, until they respawn. *Players between levels* (also a host watching the
End credits) can do everything but have items put on the ground and be shown a
menu. *Agents* have no screen: text for `players` or `all` skips them, and
menus and dialogs for them are errors.

**Text** (`text`, `title`, `reason`...) is a string or one of Java's text
components, with `translate`, `score`, `selector` and `nbt` filled in for each
reader, by the server at the world's spawn. As JSON, and once filled in, it is
8 KiB at most; a title, subtitle, action bar or menu title 2 KiB. One text
reads the NBT of 16 things at most. All mods together can send one player
128 KiB of text and dialogs each tick; more is an error, and nobody of that
operation gets it.

`player.list` returns everyone, the host first and the rest by name, each as
the short form of `player.get`:

```json
{"op": "player.get", "player": "5627dd98-e6be-3c21-b8a8-e92344183641"}

{"player": "5627dd98-e6be-3c21-b8a8-e92344183641", "name": "Steve", "kind": "guest",
 "permission": 0, "level": "minecraft:overworld", "in_level": true, "pos": [8.5, 71.0, -3.2],
 "health": 20.0, "dead": false, "game_mode": "survival",

 "rotation": [90.0, 12.5], "max_health": 20.0, "food": 20.0, "saturation": 5.0,
 "experience": {"level": 3, "points": 4, "progress": 0.31, "total": 31},
 "selected": 0, "sneaking": false, "sprinting": false, "flying": false, "on_ground": true,
 "main_hand": {"id": "minecraft:diamond_sword", "count": 1}, "off_hand": null}
```

The first block is the short form. `kind` is `host`, `seat` (split screen),
`guest` (over the network) or `agent` (through the CLI listener).
`permission` is the player's current command level, 0 to 4. A CLI agent
gets at most level 2, even with a higher entry on a dedicated server's
operator list. Turning off agent cheats limits it to level 0. `in_level` is false
between levels, when `level` is where they go. `rotation` is yaw and pitch in
Java's degrees. `experience.points` are those since the last level, `progress`
the bar from 0 to 1. `selected` is the hotbar slot, 0 to 8.

| Operation | Arguments (default) | Reply |
|---|---|---|
| `player.message` | *several*, `all`; `text` | how many players |
| `player.actionbar` | *several*, `all`; `text` | how many players |
| `player.title` | *several*, `all`; at least one of `title`, `subtitle`, `times` `[fade in, stay, fade out]` in ticks (0 to 1,000,000), `clear` (false), `reset` (false) | how many players |
| `player.give` | `item`; `count` (the item's; 1 to 100 stacks), `drop` (false) | `{"given", "dropped", "left"}` |
| `player.take` | `item`; `count` (the item's, or 1; 0 to 1,000,000), `all` (false), `whole` (false) | `{"taken", "left"}` |
| `player.inventory` | `slots` (all but the ender chest) | `{slot: item or null}` |
| `player.set_slot` | `slot`, `item` | the item that was there, or null |
| `player.game_mode` | `mode` (as it is): `survival`, `creative`, `adventure`, `spectator` | the game mode |
| `player.experience` | `points` or `levels`, `set` (false) | `experience` as in `player.get` |
| `player.hunger` | `food` (0 to 20, whole), `saturation` (0 to 20), `exhaustion` (0 to 4) | `{"food", "saturation", "exhaustion"}` |
| `player.advancement` | `advancement`; `grant` (as it is), `criterion` (all) | `{"done", "changed", "criteria": {name: true or false}}` |
| `player.spawn_point` | `pos` `[x, y, z]` with `yaw` (0) and `pitch` (0), or `clear`; neither only asks | `{"kind", "level", "pos", "yaw", "pitch"}` or null |
| `player.kick` | `reason` ("Kicked by an operator"; 1,024 bytes) | null |

- `player.message` is a line of chat. The host and split-screen players share
  one chat, so a line that is the same for all of them is there once. `title`
  does `reset`, `clear`, `times`, `subtitle` and `title` in that order.
- `player.give`: `given` went in the inventory. What didn't fit is `left`, and
  the mod's to deal with, or with `drop` on the ground at the player's feet
  and in `dropped`. The three add up to `count`. Between levels nothing can be
  dropped, nor in a level with 8,192 entities loaded, so it is in `left`. Each
  stack costs 500 fuel, 5,000 more with `drop`, and about 56 for each byte the
  item takes in the save.
- `player.take`: `item` as text is what `/clear` takes: `minecraft:arrow`,
  `#minecraft:logs`, `*`, with or without `[component tests]`. As an object it
  must be the same item with the same components; its `count` is only the
  default for `count`. It takes from the inventory, armor, off hand and
  cursor, not from the ender chest or an open screen. `taken` can be fewer
  than `count`, unless `whole`, which takes all of them or none. `left` is how
  many matching items are still there. `count` 0 only counts.
- Slots go by Java's names: `hotbar.0` to `hotbar.8`, `inventory.0` to
  `inventory.26`, `armor.head`, `armor.chest`, `armor.legs`, `armor.feet`,
  `weapon.mainhand` (the selected hotbar slot), `weapon.offhand`,
  `player.cursor` and `enderchest.0` to `enderchest.26`. `player.inventory`
  also takes ranges: `hotbar.*`, `armor.*`, `enderchest.*`. Armor in a slot it
  can't be worn in is an error, except on the head, as with `/item`.
- `player.set_slot`: the item that was there is gone from the player: the mod
  has it now. `item` must be there; null empties the slot.
- `player.experience` adds, or with `set` sets, points or levels, as
  `/experience` does. Without either it only answers. So do `player.hunger`,
  `player.advancement` and `player.game_mode` without a change. Saturation is
  never more than the food.
- `player.spawn_point` sets a point in the Overworld, as `/spawnpoint` does.
  `kind` is `point`, `bed` or `anchor`. Null is the world's spawn.
- `player.kick` works for `guest` players only. The host, a split-screen
  player (it plays at the host's computer) and an agent are errors. The player
  leaves after the events being delivered, with what was sent to them before.

```json
{"op": "player.message", "all": true, "text": {"text": "The shop is open", "color": "gold"}}
{"op": "player.actionbar", "player": "5627dd98-...", "text": "3 coins"}
{"op": "player.title", "players": ["5627dd98-..."], "title": "Day 3", "times": [10, 40, 10]}
{"op": "player.give", "player": "5627dd98-...", "item": {"id": "minecraft:arrow", "count": 64}, "drop": true}
{"given": 40, "dropped": 24, "left": 0}
{"op": "player.take", "player": "5627dd98-...", "item": "minecraft:emerald", "count": 5, "whole": true}
{"taken": 5, "left": 2}
{"op": "player.inventory", "player": "5627dd98-...", "slots": ["armor.*", "weapon.offhand"]}
{"armor.chest": null, "armor.feet": null, "armor.head": {"id": "minecraft:iron_helmet", "count": 1}, "armor.legs": null, "weapon.offhand": null}
{"op": "player.set_slot", "player": "5627dd98-...", "slot": "hotbar.0", "item": "minecraft:compass"}
{"op": "player.game_mode", "player": "5627dd98-...", "mode": "adventure"}
{"op": "player.experience", "player": "5627dd98-...", "levels": -1}
{"op": "player.hunger", "player": "5627dd98-...", "food": 20, "saturation": 5}
{"op": "player.advancement", "player": "5627dd98-...", "advancement": "minecraft:story/mine_stone", "grant": true}
{"done": true, "changed": true, "criteria": {"get_stone": true}}
{"op": "player.spawn_point", "player": "5627dd98-...", "pos": [0, 70, 0], "yaw": 90}
{"op": "player.kick", "player": "5627dd98-...", "reason": "The round is over"}
```

## Screens

`dialog.show` uses Java's data-driven [dialogs](gameplay.md): text, items,
inputs and buttons. A button whose action is `custom` or `dynamic/custom`
sends `dialog.answered` with `player`, the `dialog`'s number, the action's
`id` and its `payload`, which for `dynamic/custom` holds the inputs' values. As in Java, a button with
another action, and closing a dialog that has no exit action, sends nothing.
An `id` without a namespace comes back with `minecraft:` before it, and a
slider's value as a number with a fraction, such as `4.0`.

`menu.show` opens a chest-like menu of 1 to 6 rows of nine. A menu has an
owner (the mod), a name, a styled title, and a rule for each slot:

| Slot | Meaning |
|---|---|
| `normal` | Items go in and out as in a chest |
| `output` | Items can only be taken |
| `locked` | A picture: nothing moves |
| `button` | A picture that reports clicks |

Several players can look into one menu, in any level, and it can be changed
while it is open. It ends when its last player closes it, dies, changes level
or leaves, or when the mod closes it. What is in its `normal` and `output`
slots then goes where the menu's `on_close` says:

- `return`: to that last player, or on the ground where it doesn't fit;
- `drop`: on the ground by that player;
- `keep`: put away with the world, and back in the slots the next time the mod
  makes a menu with the same name. The items the mod makes such a menu with
  are only its first ones: once players have emptied it, it stays empty.

`menu.clicked` has `player`, `menu`, `name`, `slot`, `click` and `button`, and
is sent for `button` slots only. `click` is one of Java's click types: `pickup`,
`quick_move`, `swap`, `clone`, `throw` or `pickup_all`. A double click sends
`pickup` twice and then `pickup_all`. `button` is 0 left or 1 right, for
`swap` the hotbar slot (0 to 8, or 40 for the off hand), for `throw` 1 with
the whole stack, and 2 for `clone`, which only Creative players send.
`menu.closed` has `player`, `menu` and `name`, once for each player who was
looking.

A player who is dead, a spectator or between levels can't be shown a menu.
Dialogs and menus work for the host, split-screen players and LAN guests with
no mod installed. A split-screen player's opens in their own view and is
answered as that player.

### Menus

`menu.show` makes a menu and opens it for one or several players, in place of
the screen they have open. Everyone gets it, or nobody and an error. The
menu's number is the mod's to keep: other mods' menus are "there is no menu".

| Operation | Arguments (default) | Reply |
|---|---|---|
| `menu.show` | `player` or `players`; `rows` (1 to 6), `title` (none), `slots` (none), `rest` (`normal`): the kind of the slots not in `slots`, `on_close` (`return`), `name` (`menu`; needed for `keep`; 128 bytes) | `{"menu": number}` |
| `menu.show` | `player` or `players`; `menu`: one of the mod's own that is open, for more players | `{"menu": number}` |
| `menu.get` | `menu` | `{"name", "title", "rows", "on_close", "players", "slots"}` |
| `menu.update` | `menu`; `title`, `slots` or both; `take` (false) | `{"replaced": [{"slot", "item"}, ...]}` |
| `menu.close` | `menu`; `player` or `players` (everyone who looks) | how many looked |

An entry of `slots` is `{"slot": 0 to rows × 9 - 1, "kind", "item"}`, from the
top left. In `menu.show` a `kind` left out is `rest`. In `menu.update` a
`kind` or `item` left out stays as it is, and `"item": null` empties the slot;
where the kind changes between one that holds real items (`normal`, `output`)
and one that shows a picture (`locked`, `button`) without a new `item`, the
slot is emptied, so a picture never becomes an item. A slot named twice is an
error. `menu.get` lists every slot, and in `players` who looks, the longest
first.

```json
{"op": "menu.show", "player": "5627dd98-...", "rows": 1, "title": "Shop", "rest": "locked", "slots": [
  {"slot": 0, "kind": "normal"},
  {"slot": 8, "kind": "button", "item": {"id": "minecraft:emerald", "components": {"minecraft:custom_name": "Buy"}}}]}
{"menu": 7}
{"op": "menu.get", "menu": 7}
{"name": "menu", "title": "Shop", "rows": 1, "on_close": "return", "players": ["5627dd98-..."],
 "slots": [{"slot": 0, "kind": "normal", "item": {"id": "minecraft:diamond", "count": 3}}, ...]}
{"op": "menu.update", "menu": 7, "take": true, "slots": [{"slot": 0, "item": {"id": "minecraft:diamond", "count": 2}}]}
{"replaced": [{"slot": 0, "item": {"id": "minecraft:diamond", "count": 3}}]}
{"op": "menu.close", "menu": 7}
```

**No item is lost.** `menu.update` answers with the real items it put
something else in place of, as they were at that moment: a player may have
moved them since the mod last looked. They have gone where the menu's
`on_close` says, as if it had closed: to the player who has looked the longest
(what doesn't fit drops), on the ground by them, or away with the menu's kept
items. With `"take": true` they are the mod's instead, and gone unless it does
something with them. That is how a mod takes a payment: read the slot with
`menu.get`, put back one fewer with `take`, and give the goods. A kept menu
holds 256 replaced stacks at most; then `menu.update` is an error until it
closes.

Every player shown a menu gets one `menu.closed`, however it ended: they
closed it, died, left the level or the game, were shown another menu, or the
mod closed it. Showing a menu again to a player who has it open changes
nothing. When several look, the last to go settles the items; `menu.close` for
everyone leaves them to the one who has looked the longest. When a mod is
stopped, and when the world closes, its menus close and the items go the same
way. There can be 1,024 menus at once and 1,024 kept ones, of all mods.

### Dialogs

| Operation | Arguments (default) | Reply |
|---|---|---|
| `dialog.show` | `player` or `players`; `dialog`: Java's dialog JSON, or the id of one from a data pack | `{"dialog": number}` |
| `dialog.close` | `player` or `players`; `dialog` (any of the mod's) | how many players it was closed for |

`dialog.show` takes the place of a dialog that is open. Everyone gets it, or
nobody and an error. The number is this showing's, counted by each mod for
itself. A dialog is 64 KiB at most, as JSON and in the text it shows.
`dialog.close` closes the dialog this mod showed the player last, or its
waiting screen (`after_action` `wait_for_response`), and never another's. It
also counts a player who has closed it, since Java's client doesn't say so.

```json
{"op": "dialog.show", "player": "5627dd98-...", "dialog": {"type": "minecraft:confirmation", "title": "Buy a sword?",
  "yes": {"label": "Yes", "action": {"type": "custom", "id": "shop:buy", "payload": {"item": "sword"}}},
  "no": {"label": "No"}}}
{"dialog": 3}
{"op": "dialog.close", "player": "5627dd98-...", "dialog": 3}
1
```

Only the mod that showed a dialog hears its answer, and only for an `id` that
one of its buttons, or of the dialogs they open, sends. It hears one answer
for each showing; with `after_action` `none` the dialog stays open and can be
answered again. An answer that was on its way when the mod showed the same
player another dialog with the same `id` counts for the new one.

### What a mod hears

These events go to the mod whose menu or dialog it is, with no subscription.
Subscribing to them does nothing: a mod never hears about another's.

```json
{"event": "menu.clicked", "tick": 90, "player": "5627dd98-...", "menu": 7, "name": "menu", "slot": 8, "click": "pickup", "button": 0}
{"event": "menu.closed", "tick": 95, "player": "5627dd98-...", "menu": 7, "name": "menu"}
{"event": "dialog.answered", "tick": 99, "player": "5627dd98-...", "dialog": 3, "id": "shop:buy", "payload": {"item": "sword"}}
```

`payload` is what the player's game sent, or null, and a changed game can send
anything: check it. It is 64 KiB at most. Of one player's clicks and answers,
40 reach the mods at once and one more each tick; an answer counts one more
for every 2 KiB. The rest are dropped, but `menu.closed` never is, and one
player's clicks never push out another's. A dialog can pause a single-player
game: its answer is delivered all the same, and `tick` stands still meanwhile.

Menus and dialogs come from server code. Client code can't open a screen of its
own.

## Client code

A mod's client half runs in the game of each player who has the mod: in
single-player, on the LAN host, and on a guest of a LAN world or a dedicated
server, for the guest's own mods. A dedicated server runs none. It hears `tick`
once a client tick, its timers, its keys and, from its server half, `message`.
Those are also the only times it runs: it is never called while the game draws.
It has no storage and can't ask about the world.

**Seats.** A window has one player at the keyboard and up to three more in split
screen. Each is a *seat* with a view of its own. One instance of the client code
serves all of them. Seat 0 is the keyboard's player and 1, 2 and 3 are the others
in the order of their views. When one leaves, or is in another level and
has no view, those after it move up, so keep the player's UUID to remember
someone. Operations that take a seat take
`"seat": 1` or `"player": "<uuid>"`, not both. A seat or player that isn't at
this window is an error.

There is no player in `vc_init`, so an operation that names or reads a seat
is an error there. `hud.set` without a seat works. Every operation here may be
used in any event.

### HUD

A mod shows named *lists* of elements. The game keeps them and draws them each
frame, until the mod changes them, it stops or the world closes.
Setting a list again with the same contents costs no drawing.

Lists are drawn over the game's own HUD: the crosshair, hotbar, hearts, sidebar,
titles and boss bars. They are drawn under F3, the fade of sleep, captions,
chat, the player list, toasts, the name of a split-screen player in their view
and every screen. Mods are drawn in load order, a mod's lists in the order they
were first set, and a list's elements in the order they are given, later ones on
top. F1 hides them. They are clipped to the player's view.

All distances are GUI pixels, as in Java's GUI: they grow with the GUI Scale
option. Fractions are allowed, and edges fall on whole pixels of the window.

`hud.set` puts a list in place of the one with that id. Reply: `null`.

| Argument | Default | |
|---|---|---|
| `id` | required | 1 to 64 characters |
| `elements` | required | The elements below. An empty list shows nothing |
| `anchor` | `"top_left"` | `top_left`, `top`, `top_right`, `left`, `center`, `right`, `bottom_left`, `bottom` or `bottom_right` of the view |
| `x`, `y` | 0 | How far the list is from that edge, inward: from the right edge leftward and from the bottom upward. From the middle, rightward and downward. -4096 to 4096 |
| `width`, `height` | the box around (0, 0) and every element | The size of the box that is placed at the anchor, 0 to 8192. It doesn't clip. Give it to keep a list still while its text changes |
| `seat` or `player` | every seat | Whose view. A list for every seat is also for those who join later |

Elements are placed from (0, 0), which is the top left corner of a box whose size
is given. Otherwise the box grows left and up as well, for elements with a
negative place and text aligned to the right or the center, and (0, 0) is where
that leaves it: a text aligned to the right at 0 in a `top_right` list ends at the
edge of the view.

A list for one seat is shown there in place of every seat's list with that id;
an empty one hides it. Setting a list for every seat removes the seats' own with
that id. A seat's lists go when its player leaves the window.

```json
{"op": "hud.set", "id": "mana", "anchor": "bottom_left", "x": 4, "y": 4, "elements": [
  {"type": "rect", "width": 90, "height": 22, "color": "#80000000", "border": "#FFFFFF"},
  {"type": "item", "x": 3, "y": 3, "item": {"id": "minecraft:lapis_lazuli", "count": 12}},
  {"type": "text", "x": 23, "y": 3, "text": {"text": "Mana", "bold": true}, "color": "aqua"},
  {"type": "bar", "x": 23, "y": 13, "width": 60, "value": 0.6, "color": "#3366FF"}
]}
```

`hud.remove {id, seat? | player?}` removes a list: without a seat, the one for
every seat and the seats' own; with one, only that seat's own. Reply: whether
there was one.

```json
{"op": "hud.remove", "id": "mana"}
```

`hud.clear {seat? | player?}` does the same for all of the mod's lists. Reply:
whether there were any.

```json
{"op": "hud.clear", "seat": 1}
```

**Elements.** Each has a `type`, and `x` and `y` from -4096 to 4096 (default
0). Sizes are 0 to 8192. A colour is `"#RRGGBB"`, `"#AARRGGBB"` with its opacity
first, or one of Java's sixteen names such as `"dark_red"`. One element that is
wrong refuses the whole request, and the error names it
(`elements[3]: "color" must be ...`).

`rect`: a filled rectangle, a border or both.

| Field | Default | |
|---|---|---|
| `width`, `height` | required | |
| `color` | none | The inside. One of `color` and `border` is needed |
| `border` | none | Drawn inside the rectangle's edges |
| `border_width` | 1 | 0 to 8192; at most half the rectangle is border |

```json
{"type": "rect", "x": 2, "y": 2, "width": 80, "height": 20, "color": "#80000000", "border": "gold"}
```

`text`:

| Field | Default | |
|---|---|---|
| `text` | required | Text or a text component as in `/tellraw`, up to 1,024 characters. `keybind` shows the player's key, a mod's own as `"<mod_id>:<key id>"`. `translate` is filled in when the list is set. Click and hover events do nothing |
| `color` | `"white"` | Where the component has no colour of its own. Its opacity is the whole text's |
| `shadow` | `true` | |
| `align` | `"left"` | `x` is each line's left end, `center` its middle or `right` its right end |
| `scale` | 1 | 0.25 to 16 |
| `wrap` | none | Breaks lines wider than this, 1 to 8192, measured before `scale`. A newline always breaks |

```json
{"type": "text", "x": 40, "y": 6, "text": {"text": "Press ", "extra": [{"keybind": "magic:cast"}]}, "align": "center"}
```

A line is 9 high before `scale`. The game's font has Latin letters only; any
other character is drawn as a box, as everywhere in the game.

`item`: an item as in a slot, 16 by 16 before `scale`.

| Field | Default | |
|---|---|---|
| `item` | required | An item, not an empty one |
| `scale` | 1 | 0.25 to 16 |
| `decorations` | `true` | With its count and its damage bar |

```json
{"type": "item", "x": 4, "y": 4, "item": {"id": "minecraft:diamond_sword", "components": {"minecraft:damage": 300}}}
```

`image`: a picture, or part of one, stretched to `width` by `height`.

| Field | Default | |
|---|---|---|
| `texture` | required | A texture's id without `textures/` and `.png`: `"magic:gui/orb"` is `assets/magic/textures/gui/orb.png` in the mod or a resource pack. Of the game's own, the `block/` and `item/` ones |
| `width`, `height` | 16 | |
| `part` | the whole picture | `[x, y, width, height]` in the picture's pixels, each 0 to 1024. What is outside the picture is left off. The game's own count as 16 by 16 |
| `color` | `"white"` | Multiplies the picture, its opacity too |

```json
{"type": "image", "texture": "magic:gui/orb", "width": 24, "height": 24, "part": [0, 0, 32, 32], "color": "#C0FFFFFF"}
```

A picture may be 1,024 by 1,024 pixels; one with a side over 320 is shown in less
detail. An animated one shows its first frame. It appears within a few ticks of
being named. One that doesn't exist or can't be read is the purple and black
square, with a line in the log. All mods' pictures share an area of 1,024 by 332
and one of 878 by 180 pixels; those that no list shows any more make room, and
what still doesn't fit is the purple and black square.

`bar`: a rectangle that is filled part of the way.

| Field | Default | |
|---|---|---|
| `width` | required | |
| `height` | 5 | |
| `value` | required | How full it is, 0 to 1. Less or more counts as 0 or 1 |
| `color` | `"white"` | The full part |
| `background` | `"black"` | The empty part |
| `border`, `border_width` | none, 1 | As for `rect`. The bar is inside it |
| `toward` | `"right"` | `right`, `left`, `up` or `down` |

```json
{"type": "bar", "width": 60, "value": 0.6, "color": "#3366FF", "background": "#80000000", "toward": "right"}
```

**Limits.** A mod may have 64 lists, with 1,024 elements, 128 items among them
and 4,096 characters of text together. All mods together may have 4,096, 512 and
16,384. A request over one of these is an error and changes nothing. A text
component may be 32 KiB, counted with its translations filled in and 16 bytes
for each object in it. An item's components may be 16 KiB of JSON and 16 levels
deep, and all the different ones a mod shows while the world is open 1 MiB;
damage doesn't count. One view draws up to 8,192 quads for a mod and 16,384 for
all (a character of text is one, or more with a shadow or in bold), covering the
view up to 8 times for a mod and 24 for all. The lists past that aren't drawn,
and the log says so once.

### Keys

`key.register` adds a key, in `vc_init` only. Reply: `null`.

| Argument | Default | |
|---|---|---|
| `id` | required | `[a-z0-9_.-]{1,64}`, unique in the mod |
| `name` | required | What the player reads in Key Binds: text or a text component, 1 to 64 characters on one line, without its styles |
| `default` | none: not bound | Java's name for a key or mouse button: `"key.keyboard.k"`, `"key.keyboard.left.alt"`, `"key.mouse.4"`. One that doesn't exist, and Escape, leave the key unbound, with a line in the log |
| `pad` | none | The button for players with a controller: `"up"`, `"left"` or `"right"` on the D-pad. They can't change it |

```json
{"op": "key.register", "id": "cast", "name": "Cast a Spell", "default": "key.keyboard.k", "pad": "up"}
```

A mod may have 64 keys. They are in Options → Controls → Key Binds under the
mod's name, after the game's own, and are rebound and reset like those. A key
that another binding uses is marked on both, even when both are on their defaults,
and pressing it does both. The game's debug keys don't count: they take a key
only while F3 is held, and the mod doesn't get that press. "Reset Keys" resets
the keys of the mods that are there. A changed key is saved in `options.txt` as
`key_<mod_id>:<id>=<key>` and stays there while the mod is away; 1,024 are kept
at most.

`key.pressed` is sent when a player presses the key while playing, and
`key.released` when they let go. Nothing is sent while a screen, the chat or the
death screen is open. If one opens while the key is held, or the player leaves,
`key.released` comes at the next client tick. Every `key.pressed` is
followed by one `key.released`, unless the world closes first.

```json
{"event": "key.pressed", "tick": 812, "id": "cast", "seat": 0, "player": "<uuid>"}
{"event": "key.released", "tick": 815, "id": "cast", "seat": 0, "player": "<uuid>"}
```

### What it knows

`screen.info {seat? | player?}` describes a view, seat 0's by default:

```json
{"op": "screen.info", "seat": 0}
{"ok": {
  "seat": 0, "width": 427.0, "height": 240.0, "scale": 2.0,
  "screen": null, "hud": true, "debug": false, "language": "en_us",
  "seats": [{"seat": 0, "player": "<uuid>", "name": "Alex"}]
}}
```

- `width` and `height` are the view's in GUI pixels, and `scale` the pixels of
  the window in one of them. A small split-screen view may have a smaller
  scale than the option says.
- `screen` is the kind of screen that is open, or null: `inventory`,
  `crafting`, `furnace`, `chest`, `brewing`, `enchanting`, `anvil`,
  `grindstone`, `merchant`, `smithing`, `stonecutter`, `loom`, `cartography`,
  `beacon`, `mod_menu`, `sign`, `book`, `dialog`, `chat`, `death`, `credits`,
  or `menu` for the pause menu, options and anything else.
- `hud` is false while F1 hides the HUD, and `debug` true while F3 is shown.
- `language` is the code of the game's language, and `seats` everyone at the
  window.

`screen.text_size {text, wrap?, scale?}` says how much room a text takes, with
the arguments of a `text` element:

```json
{"op": "screen.text_size", "text": "Mana", "scale": 2}
{"ok": {"width": 48.0, "height": 18.0, "lines": 1}}
```

The width has the gap after the last letter in it, as in Java: a pixel before
`scale`.

`client.player {seat? | player?}` is what a player's own HUD and F3 screen
show, seat 0's by default, and nothing else:

```json
{"op": "client.player"}
{"ok": {
  "seat": 0, "player": "<uuid>", "name": "Alex",
  "world": "New World", "guest": false, "fps": 120.0,
  "level": "minecraft:overworld", "game_mode": "survival",
  "health": 17.0, "max_health": 20.0, "absorption": 0.0, "food": 18, "armor": 7,
  "air": 300, "max_air": 300, "experience": {"level": 5, "progress": 0.25},
  "selected": 0, "held": {"id": "minecraft:diamond_pickaxe", "count": 1}, "offhand": null,
  "reduced": false,
  "pos": [12.5, 64.0, -3.25], "rotation": [90.0, -12.5], "biome": "minecraft:plains",
  "light": {"block": 7, "sky": 15}, "time": {"day": 2, "time": 6000},
  "target_block": {"pos": [12, 63, -5], "block": {"id": "minecraft:stone", "properties": {}}},
  "target_entity": {"type": "minecraft:pig", "name": "Pig"}
}}
```

- `world` is the world's name; for a `guest` it is the server's address.
- `health` and `absorption` are in half hearts, `food` in half icons, `air` in
  ticks. `selected` is the hotbar slot, 0 to 8.
- `rotation` is Java's yaw and pitch in degrees. `light` is at the player's
  feet, as in F3. `biome` is null where the terrain isn't loaded yet.
- `target_block` and `target_entity` are what the crosshair is on within reach,
  or null. An invisible mob or player isn't told.
- When the game rule `reduced_debug_info` is on, `reduced` is true and the
  fields after it are null.

Both `screen.info` and `client.player` show the game as it was when the events of
this tick were handed out.

## Multiplayer

**Joining.** Both sides send their mods in the handshake (since protocol 23,
[format](lan.md#mods)) and compare them before anything of the world is sent.
A guest needs every mod that adds blocks or items, in the same version with
the same definitions, and must have no other mod that adds any, because the
numbers of blocks and items have to be equal on both sides. The numbers are
compared as well. A custom mob with an egg adds an item. Mods with only code,
data, art or custom mobs without an egg don't matter to the guest.

If they differ, the guest sees a list of the mods it lacks, has in another
version, has with other definitions and has too many of, with what to do about
each. The host writes one line to its log. The multiplayer screen shows how
many mods a server has, their names in the tooltip, and in red that they don't
fit. A dedicated server with `hide-online-players=true` tells only the count.

**Messages.** The server half and the client half of a mod talk with
`net.send`. A mod can only reach its own other half.

| Operation | Server code | Client code |
|---|---|---|
| `net.send {channel, data?, to?}` | To the player `to` (a UUID), to a list of players, or without `to` to everyone whose game has the mod | - |
| `net.send {channel, data?, player?}` | - | To the server, from the computer's own player or the split-screen player `player` (a UUID) |
| `net.has {player}` | Whether that player's game runs the mod's client code | - |
| `net.has {}` | - | Whether the server runs the mod's server code; `false` until the game has joined |

- `channel` is `<mod_id>:<name>`: the sending mod's own id and a name of 1 to
  64 of `a-z`, `0-9`, `_`, `-`, `.` and `/`.
- `data` is any JSON value of up to 32 KiB as text, `null` if left out.
- `net.send` returns the number of games the message went to: 0 or 1 from
  client code. Players without the mod and players who aren't there are left
  out silently. A wrong channel, `data` that is too long, `to` in client code
  and `player` in server code are errors.

It arrives as the event `message` at the other half, without a subscription:

```json
{"op": "net.send", "channel": "gems:shop", "data": {"open": true}, "to": "0f1e2d3c-..."}
{"event": "message", "tick": 812, "player": "0f1e2d3c-...", "channel": "gems:shop", "data": {"open": true}}
```

`player` is a UUID. In server code it is the player who sent the message; the
server fills it in, so a guest can't pretend to be somebody else. In client
code it is the player the message is for: the computer's own, or on a split
screen the seat it is meant for. A computer runs a mod's client code once, so
a message to everyone comes once for each player there. The host's own client
half and split-screen players get theirs without the network; everything else
is the same for them.

`net.has` works from `player.join` on, so that event can greet a player whose
game has the mod. Client code has no event for joining; it can ask `net.has`
in `tick`.

Messages from a guest are untrusted: check `data` as you would check what a
stranger typed. These bounds hold for each mod and player, in both directions:

| Bound | Value |
|---|---|
| Messages at once | 64, and 16 more each tick |
| Bytes of `data` at once | 256 KiB, and 64 KiB more each tick |
| Waiting for a slow connection | 1 MiB, with the world's own packets |

The receiving side counts again, with room for twice as many at once. A mod
with less than half its fuel left gets no messages until it has more, and none
from a guest who has [done too much](#events), so players can't use up its
time. What is over a bound is dropped, with one warning in the log, and
`net.send` doesn't count it. A message can also be lost when a player leaves,
so don't rely on one for anything that must be saved.

## The Mods screen

**Mods** is on the title screen and in **Options**, which the pause menu has
too. It lists every package in the mods folder, the ones that need attention
first, with its icon, name, version, authors and state: on, off, on or off
after a restart, not loaded, or stopped, the last two with the reason. A mod's
page adds its description, what it adds, what it needs, which mods need it,
its warnings, licence, homepage, id and file. A homepage has to be `http` or
`https` and opens through the game's link question.

- **Turn Off** and **Turn On** write `mods.json` at once and count from the
  next launch. The game can't restart itself, so the screen says to. If other
  mods need the one turned off, or it needs one that isn't on, the game asks
  first. A `mods.json` that can't be read or written is left as it is, and the
  screen says why.
- **Open Mods Folder** makes the folder if there is none. An empty list says
  where it is.
- What a mod says about itself is cut to a length and shown without
  formatting codes or control characters. An icon is a PNG of at most
  128 x 128 and 1 MiB, checked before it is decoded. Any other gives a plain
  tile and a line in the log.
- A mod that is stopped while a world is open gives one notice in the corner
  and one line in the chat for each reason. The notice waits until the world
  has loaded and the last notice is gone, and names the mods that stopped
  since. The mod's page has the reason until another world opens. A dedicated
  server's operators read the line in the chat, also those who join later.

## Worlds and safety

`level.txt` records the mods a world was last saved with, as
`mods=[{"id": ..., "name": ..., "version": ...}]` in load order, and has no
such line for a world that never had one.

**A missing mod is never forgotten.** A save writes the mods that are loaded,
then every other mod the world has had, with the version it was last saved
with and `"missing": true`. The world may still hold that mod's blocks,
items, mobs and stored data. Once the mod is loaded again the entry is an
ordinary one. Nothing removes an entry, also when the last of the mod's
blocks is gone.

**Opening it asks first** when one of those mods isn't installed, is turned
off, was refused, or is loaded with another major version. The question lists
them and offers **Back Up and Open**, **Open Anyway** and **Cancel**. The
world list marks such a world with "Mods missing" or "Mods changed". When a
world was already saved without them, a fourth answer, **Open and Stop
Asking**, adds `"ask": false` to their entries. The question comes back when
another mod goes missing or one returns with another major version. `--world`
asks as the list does. `--new` and scripted runs ask nothing.

A dedicated server has nobody to ask. It logs each such mod and refuses to
start unless `--allow-missing-mods` is given, whatever `"ask"` says.

Safe Mode loads the world with no mod code
and no mod packs, but keeps blocks and items: they show the missing texture
and their definitions' names, and custom mobs keep their pictures. A mod's storage is saved in
`<world>/mods/<id>.json` and stays there while the mod is away. If that file
can't be read, or is a symbolic link, the mod isn't started in that world and
the file is left alone.

## Code layout

```text
src/mods/
  mod.rs        the public face: Mods, what the game holds and calls
  limits.rs     every limit above
  manifest.rs   mod.json, ids, versions
  package.rs    folders and zips, read safely
  packs.rs      data/ and assets/ as packs, within their limits
  loader.rs     discovery, order, refusals, mods.json
  listing.rs    what the Mods screen shows of each package, made safe
  world.rs      a world's mods against this launch's, and their record
  launch.rs     registers every mod's blocks, items and mobs, once
  runtime.rs    wasmi: instances, fuel, memory, the imports
  events.rs     event names, subscriptions, the queue, before events
  storage.rs    a mod's saved data
  values.rs     blocks, items, players and entities as JSON
  data.rs       NBT as JSON or SNBT, and merging it
  ops/          one file per operation group, and the table of them
  content/      block and item definitions; the registry; saves
  mobs/         custom mob definitions, their eggs, textures and biomes
src/resource_pack/mods.rs  the pictures of mod blocks, items, eggs and mobs
src/app/mods.rs the game's side: starting, ticking, draining, saving
src/app/mods/   the Mods screen, menus; client code's HUD (hud.rs), keys
                (keys.rs) and what it knows of the players (scene.rs)
src/lan/mods.rs the mod list in the handshake, the comparison, status, messages
src/app/lan/mods.rs  the messages between the halves, on the game's side
sdk/rust/       the Rust crate mods are written with (its own workspace)
sdk/examples/   example mods, built and tested in CI
```

Library code (`src/mods`) has no window, GPU or audio dependency and builds
with `--no-default-features`.
