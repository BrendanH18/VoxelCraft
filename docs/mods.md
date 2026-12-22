# Mods

[← Back to VoxelCraft](../README.md) · [Documentation index](README.md) · [Architecture](architecture.md) · [v1.13 plan](roadmap.md#v113-plan-2026-12-22)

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
  [Track 1](verification/2026-12-22-v1.13-track-1-blocks-items.md). Their
  textures are still the placeholder.
- Custom mobs:
  [Track 3](verification/2026-12-22-v1.13-track-3-custom-mobs.md).
- The `world`, `entity` and `mob` operations:
  [Track 6](verification/2026-12-22-v1.13-track-6-world-entity-mob-operations.md).
- The menus, dialogs and sounds the `menu`, `dialog` and `effect` operations
  will use:
  [Track 4](verification/2026-12-22-v1.13-track-4-menus-dialogs-sounds.md).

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
   listen to its keys and send messages to its server half.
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

- `id`: `[a-z][a-z0-9_]{1,31}`, unique, and not `minecraft`, `voxelcraft` or
  `mod`. It is the namespace of the mod's content.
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

`level` is 0 Overworld, 1 Nether, 2 End. State numbers are valid for this
run only. Save names, never numbers.

A call is `{"op": "group.name", ...arguments}`. The reply is `{"ok": value}`
or `{"error": "text"}`. A wrong argument is an error, never a trap. A bad
pointer is a trap. Where an operation needs the world and has none, `call`
gives an error and `block_get` and `block_set` give -1.

**Limits.** Fuel, not time, so a mod behaves alike everywhere. One event may
use 50,000,000. A mod can have 100,000,000 at most and gets 10,000,000 back
each tick, so it can do a lot now and then but not in every tick. An operation
charges fuel for the work it asks for. The log says which mods take the time
when all of them together need more than 25 ms of each tick. Requests, replies and answers are at most
1 MiB. Calls go 4,096 deep at most, and a function table has 65,536 entries
at most. A mod that runs out of fuel, grows past its memory limit or goes too
deep is stopped. A module may have one memory, with 32-bit addresses, and
10,000 functions, 1,000 data segments and 1,000 globals; functions shorter
than 40 bytes on average are refused. The numbers live in one place in
`limits.rs`, except this last group, which is wasmi's strict set.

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
item.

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

| Event | Before | Fields besides `level` and `pos` |
|---|---|---|
| `server.start`, `server.stop`, `world.save` | | |
| `tick` | | every server tick; `level.tick` per level (not while `/tick freeze` holds). Client code hears `tick` too, once a client tick |
| `timer` | | `id`, `data`: a timer of the mod's own; no subscription needed |
| `player.join`, `player.leave`, `player.respawn` | | `player`, `name` |
| `player.changed_level` | | `player`, `from`, `to` |
| `chat` | yes | `player`, `text` |
| `command` | yes | `player` or none, `text` |
| `block.broken` | yes | `player`, `block`, `tool` |
| `block.placed` | yes | `player`, `block` |
| `block.used` | yes | `player`, `block`, `face`, `hand`, `item` |
| `block.changed` | | `from`, `to`; needs a `blocks` list in the subscription |
| `block.random_tick`, `block.neighbour` | | a mod's own blocks only |
| `item.used` | yes | `player`, `item`, `hand` |
| `entity.used` | yes | `player`, `entity`, `item`, `hand` |
| `entity.spawned`, `entity.removed` | | `entity`, `type`, `loaded` |
| `entity.hurt` | yes | `entity`, `amount`, `cause`, `attacker` |
| `entity.died` | | `entity`, `type`, `killer` |
| `player.died` | | `player`, `cause`, `killer` |
| `player.attack` | yes | `player`, `entity` |
| `item.dropped`, `item.picked_up`, `item.crafted` | drop, pick-up | `player`, `item` |
| `projectile.hit` | | `projectile`, `block` or none |
| `explosion` | yes | `power`, `blocks` |
| `dialog.answered`, `menu.clicked`, `menu.closed` | | see [Screens](#screens) |
| `message` | | `player`, `channel`, `data` (from the client half) |

A before event named in the "Before" column is `before.<name>`.

`player.join` and `player.leave` compare who is there at the end of each tick
with the tick before. When a world closes, everyone leaves, then
`server.stop` comes, then the world and the mods' data are saved.
`world.save` comes before every other save, except the one a host's trip to
another level makes in the middle of a tick; the data is saved then too.

## Operations

Each group is one file under `src/mods/ops/`, listed in one table, so tracks
add groups without touching each other's.

| Group | Operations |
|---|---|
| `events` | `subscribe`, `unsubscribe` |
| `storage` | `get`, `set`, `delete`, `keys`: JSON values saved with the world, 4 MiB a mod. Server code only |
| `timer` | `after {ticks, data?}`, `every {ticks, data?}` (both return an `id`), `cancel {id}`: in server ticks, delivered as `timer`. They aren't saved; set them again when the world opens |
| `game` | `info`, `mods`, `rule`, `set_rule`, `time`, `set_time`, `weather`, `set_weather`, `difficulty` |
| `world` | `block`, `set_block`, `fill`, `state_id`, `block_data`, `set_block_data`, `biome`, `light`, `height`, `is_loaded`, `raycast`, `explode`, `drop_item`, `find_blocks` |
| `entity` | `get`, `find`, `summon`, `remove`, `teleport`, `velocity`, `hurt`, `heal`, `data`, `merge_data`, `effect`, `clear_effect`, `attribute`, `set_attribute`, `tag`, `untag`, `ride` |
| `player` | `list`, `get`, `message`, `actionbar`, `title`, `give`, `take`, `inventory`, `set_slot`, `game_mode`, `experience`, `hunger`, `advancement`, `spawn_point`, `kick` |
| `command` | `register`, `run` |
| `score` | `get`, `set`, `add`, `objective`, `display` |
| `effect` | `sound`, `particle` |
| `mob` | `intent`, `clear_intent`, `variant` (custom mobs) |
| `dialog`, `menu` | `show`, `close`, `update` |
| `net` | `send` (server to one client or all; client to server) |
| `hud`, `key`, `screen` | client only |

`game.info` returns `game`, `api`, `tick`, `world`, `seed` (as text, since
JSON numbers can't hold every seed), `dedicated` and `hardcore`. `game.time`
returns `time` (0 to 23,999), `day` and `game_time`; `game.set_time {time}`
sets the time of the current day. `game.set_weather {weather, ticks?}` takes
`clear`, `rain` or `thunder`. Rules go by `/gamerule`'s names.

`world`, `entity` and `mob` are written out in full
[below](#world-entity-and-mob-operations).

`command.run` runs any command the shared parser knows, as the server or as a
player, and returns `{result, feedback, errors}`. The operator commands of a
dedicated server (`/op`, `/ban`, `/stop` and the rest) are not reachable.

### World, entity and mob operations

Server code only, and all but `world.state_id` need the whole game, so not in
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
| level | `"minecraft:overworld"`, `"minecraft:the_nether"` or `"minecraft:the_end"`. A level that isn't loaded is an error, except in `world.is_loaded` |
| block position | `[x, y, z]`, three whole numbers |
| place | `[x, y, z]`, three numbers, inside the world and, unless said, in a loaded chunk; it may be above or below the blocks |
| block | `{"id": ..., "properties": {...}}`, `"id"` or `"id[key=value]"`. Properties left out have the block's defaults |
| block test | A block, whose properties count only where they are given, or a tag: `"#minecraft:logs"`, `"#minecraft:logs[axis=y]"`. The tags are the 37 the game's `/fill` and `/clone` know, among them `logs`, `leaves`, `dirt`, `sand`, `coral_blocks` and `stone_ore_replaceables`; another is an error |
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
- An entity's UUID can't be changed. `Motion` is only kept for mobs, items
  and orbs; `entity.velocity` works for the rest too.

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
| `map` | optional, which blocks count: `"motion_blocking"` (the default: what stops movement, and fluids), `"motion_blocking_no_leaves"`, `"ocean_floor"` (not fluids) or `"world_surface"` (all but air) |

```json
{"op": "world.height", "level": "minecraft:overworld", "x": 10, "z": -3}
{"ok": 64}
```

**`world.is_loaded`** Whether the block at a position can be read and changed.
False, not an error, outside the world and in a level that isn't loaded.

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
| `velocity` | In blocks a tick; null for a decoration, an End crystal and the ender dragon |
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
| `type` | a mob's id or `"minecraft:lightning_bolt"`, which is what the game's `/summon` knows |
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
| `entity` | entity, but not a decoration, an End crystal or the ender dragon |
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
{"op": "entity.merge_data", "entity": "0b8f8a4e-2f0c-4e55-8f4e-6b1f3f2f7a10", "data": {"NoAI": true}}
{"ok": true}
```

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
On top of that comes what the operation does. A million is about half a
millisecond on a fast server.

| Operation | Fuel |
|---|---|
| `world.is_loaded` | 100 |
| `world.block`, `world.light`, `world.state_id` | 2,000 |
| `world.biome` | 5,000 |
| `world.height` | 8,000 |
| `world.set_block` | 8,000, and 15,000 more with `"destroy"`. Then 200 for each cell its light is worked out at: about 800,000 for a lamp in the open, up to 3,000,000 for a hole in a wide roof and next to nothing for a stone on the ground. `block_set` pays for its light in the same way |
| `world.fill` | For each block of the box, changed or not: 5,000, with `"strict"` 1,500, with `"destroy"` 15,000, and 500 more with a filter |
| `world.find_blocks` | 25 for each block of the box, and 250 for each different block state in it times each block test |
| `world.raycast` | 5,000 and 100 for each block of `distance`. With `entities`, 100 for each entity of the level and a look-up for each in `ignore` |
| `world.explode` | 100,000 and 100 for each entity of the level. Then 250,000 times the power squared if it breaks blocks, and 60 for each block of the lines from it to every entity within twice its power: (2 × width + 2)² × (2 × height + 2) lines to each |
| `world.drop_item` | 5,000 and the item's data |
| Data | 10,000 each time it is made: once to read, three times to change. 400 for each tag then, 1,000 more for each that is written, and 20 for each byte of SNBT given |
| An entity's UUID, looked up | 10 for each loaded entity of every level and 640 for each player |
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
  generated model.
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

**What mod content doesn't do yet.** It has no statistics of its own. Tags,
recipes and loot tables that name it need the mod's data pack.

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
  wool, glowing eyes) stays; a horse's markings go. The picture has the size
  of the base's. A baby uses `<texture>_baby`, and the base's when there is
  none. A mob the game still draws in coloured boxes takes no texture and
  looks like its base.
- `spawn`: 1 to 64 biomes or biome tags, a `weight` of 1–1000 beside Java's
  own entries, and a `group` of 1–16 (one mob without it). Java's caps, pack
  walk and distances apply, and the light its base's category needs: dark for
  monsters, light for animals. Rules Java has for one species only (wolves on
  grass, slimes in slime chunks) don't. A structure's own spawn list still
  replaces the biome's. Bases Java never spawns by itself (golems, villagers,
  the allay) refuse `spawn`.
- `egg`: an item `mod_id:<mob>_spawn_egg` on the creative tab `tab`, with the
  base's egg's colours or its own, `"colors": ["#3a1a10", "#ff8a2a"]`. On a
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

## Screens

`dialog.show` uses Java's data-driven [dialogs](gameplay.md): text, items,
inputs and buttons. A button whose action is `custom` or `dynamic/custom`
sends `dialog.answered` with `player`, the action's `id` and its `payload`,
which for `dynamic/custom` holds the inputs' values. As in Java, a button with
another action, and closing a dialog that has no exit action, sends nothing.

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

`menu.clicked` has `player`, `menu`, `slot`, `click` and `button`, and is sent
for `button` slots only. `click` is one of Java's click types: `pickup`,
`quick_move`, `swap`, `clone`, `throw` or `pickup_all`. A double click sends
`pickup` twice and then `pickup_all`. `button` is 0 left or 1 right, for
`swap` the hotbar slot (0 to 8, or 40 for the off hand), for `throw` 1 with
the whole stack, and 2 for `clone`, which only Creative players send.
`menu.closed` has `player` and `menu`, once for each player who was looking.

A player who is dead, a spectator or between levels can't be shown a menu.
Dialogs and menus work for the host, split-screen players and LAN guests with
no mod installed. A split-screen player's opens in their own view and is
answered as that player.

Client code draws a HUD as a list of rectangles, text, items and images
(`hud.set`), anchored to a corner or edge and clipped to the view. The game
keeps the list and redraws it, and never calls the mod while drawing. F1
hides it. `key.register` adds a rebindable key to Options → Controls.

## Multiplayer

- The host lists its mods in the handshake (protocol 23). A guest needs every
  mod that adds blocks or items, in the same version with the same content;
  otherwise it is refused with a list of what is missing or different. Mods
  without blocks and items are the host's business and need nothing from the
  guest.
- `net.send` carries up to 32 KiB on a channel named `mod_id:name` between a
  mod's server and client halves. It is dropped when the other side lacks the
  mod.
- The server list shows a server's mods.

## Worlds and safety

`level.txt` records the mods a world was last saved with, as
`mods=[{"id": ..., "name": ..., "version": ...}]` in load order, and has no
such line without mods. Opening it without
one of them, or with a different major version, asks first and offers a
backup. A dedicated server logs it and refuses to start unless
`--allow-missing-mods` is given. Safe Mode loads the world with no mod code
and no mod packs, but keeps blocks and items. A mod's storage is saved in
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
  loader.rs     discovery, order, refusals, mods.json
  launch.rs     registers every mod's blocks, items and mobs, once
  runtime.rs    wasmi: instances, fuel, memory, the imports
  events.rs     event names, subscriptions, the queue, before events
  storage.rs    a mod's saved data
  values.rs     blocks, items, players and entities as JSON
  data.rs       NBT as JSON or SNBT, and merging it
  ops/          one file per operation group, and the table of them
  content/      block and item definitions; the registry; saves
  mobs/         custom mob definitions, their eggs, textures and biomes
src/app/mods.rs the game's side: starting, ticking, draining, saving
src/app/mods/   the Mods screen, HUD, keys, menus
sdk/rust/       the Rust crate mods are written with (its own workspace)
sdk/examples/   example mods, built and tested in CI
```

Library code (`src/mods`) has no window, GPU or audio dependency and builds
with `--no-default-features`.
