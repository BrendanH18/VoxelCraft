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
  [Track 3](verification/2026-12-22-v1.13-track-3-custom-mobs.md), without the
  `mob` operations.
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
trades and the other registries. As in any pack, the terrain
(`dimension`, `dimension_type`, `worldgen`) is left out, and of `structure`
only the `.nbt` files that `/place template` places are read. No `pack.mcmeta`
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

`command.run` runs any command the shared parser knows, as the server or as a
player, and returns `{result, feedback, errors}`. The operator commands of a
dedicated server (`/op`, `/ban`, `/stop` and the rest) are not reachable.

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
  wool, glowing eyes) stays; a horse's markings go. The picture has the
  proportions of the base's and is fitted to its size. A baby uses
  `<texture>_baby`, and the base's when there is none. A mob the game still draws in coloured boxes takes no texture and
  looks like its base.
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
  launch.rs     registers every mod's blocks, items and mobs, once
  runtime.rs    wasmi: instances, fuel, memory, the imports
  events.rs     event names, subscriptions, the queue, before events
  storage.rs    a mod's saved data
  values.rs     blocks, items, players and entities as JSON
  ops/          one file per operation group, and the table of them
  content/      block and item definitions; the registry; saves
  mobs/         custom mob definitions, their eggs, textures and biomes
src/resource_pack/mods.rs  the pictures of mod blocks, items, eggs and mobs
src/app/mods.rs the game's side: starting, ticking, draining, saving
src/app/mods/   the Mods screen, HUD, keys, menus
sdk/rust/       the Rust crate mods are written with (its own workspace)
sdk/examples/   example mods, built and tested in CI
```

Library code (`src/mods`) has no window, GPU or audio dependency and builds
with `--no-default-features`.
