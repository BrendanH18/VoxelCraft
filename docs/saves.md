# Saves and save compatibility

This policy covers upgrades, backups and recovery from interrupted or
damaged saves (UX-05b and UX-04a in the [requirement inventory](requirements.md)).
The test records cover the [original 1.0 policy](verification/2026-11-25-v1.0-track-01-saves.md),
[region storage](verification/2026-11-26-v1.0-track-03b-region-storage.md)
and [upgrades from published releases since 1.0](verification/2026-12-21-release-save-compatibility.md).
Where the player data folder is and how
an old source build's saves are imported is in
[releases](releases.md#player-data-and-old-saves); the updater's backups are
in [updates](updates.md).

## What a world is on disk

Each world is a folder `saves/<name>` in the player data folder:

| File | What it holds |
| --- | --- |
| `level.txt` | `key=value` lines: the seed, the player and everything global, the containers, block entities and entities of the overworld chunks that were loaded when it was saved (`region_chunks` names those chunks), the version that saved it (`version`, from v0.11), the world generator (`worldgen`, from v0.13) and, when it isn't a default world, its [type and options](#a-worlds-type-and-options) (from v1.14) |
| `level.txt_old` | The `level.txt` the last save replaced (Java's `level.dat_old`), from 1.0 |
| `region/r.<x>.<z>.vxr` | The overworld's chunk records, one file per region of 16 x 16 columns (see [region files](#region-files)), from 1.0 |
| `chunks.bin` | Before 1.0: the overworld chunks the player changed, run-length encoded. 1.0 reads it and moves its chunks into the region files at the first save |
| `chunks.bin_old` | The `chunks.bin` that first save moved into region files, kept unchanged, from 1.0 |
| `nether/`, `end/` | The same `level.txt`, `level.txt_old`, `region/` and (before 1.0) `chunks.bin` for the other built-in levels |
| `dimensions/<namespace>/<path>/` | A [custom dimension](custom-dimensions.md) has its own `level.txt`, `level.txt_old` and `region/`. The pack or mod supplies the definition each time the world opens. Keep a copy with your backup. |
| `mods/<id>.json` | What a [mod](mods.md) stored in this world, one file for each mod that did (v1.13); `level.txt`'s `mods` lists the mods it was last saved with and the [ones that are away](#a-worlds-mods) |
| `icon.png` | The world's picture in Select World |
| `session.lock` | Held while a game has the world open (Java's `session.lock`) |

Beside the worlds, `saves/options.txt` holds the options and
`saves/hotbars.txt` the saved creative hotbars. The folder above holds
`debug-profile.json`, the Debug Options' choice in Java's own form
(v1.14; an entry this game doesn't have is kept as it is), and
`screenshots/`. Recovery can leave
`chunks.bin.unknown-<secs>`, `chunks.bin.damaged-<secs>`,
`level.txt.damaged-<secs>`, `level.txt_corrupted_<date>`,
`region/r.<x>.<z>.vxr.damaged-<secs>` and `region.unsaved-<secs>` in a world
folder; the game never deletes them.

A dedicated server stores the world under its configured `level-name`
(`world` by default). Its `level.txt` holds guest profiles in `agents`
and has no host player. The server reads `server.properties` and the player
lists, including `ops.json` and `whitelist.json`, beside the world folder.

## Region files

From 1.0 a chunk keeps everything it owns on disk once it unloads, as Java's
`RegionFile` storage does (v1.0 Track 3b, owner decision 2026-11-26): its
blocks if the player changed them, its block entities (chests, furnaces,
spawners, trial spawners and vaults, brushable blocks, beehives, campfires,
decorated pots, signs, shelves, bookshelves, banners, lecterns, jukeboxes,
creaking hearts, sculk, copper golem statue names, beacons, conduits,
crafters, potent sulfur and stored falling blocks), its scheduled fluid and
fire ticks, and its entities and dropped items. Loading the chunk reads them
back; a chunk with no record regenerates from the seed, as before. Memory
then holds only the loaded chunks' state, however far the player travels.

**The file.** A region covers 16 x 16 columns of 32-block chunks (512 x 512
blocks, the ground a Java region covers) and every chunk row of them. As
in Java's `RegionFile`, it starts with a table, then holds the records in
4096-byte sectors, so one chunk is rewritten without touching the others: a
new record goes into free sectors, then the table entry moves to it, then
the old sectors are free.

| Bytes | What |
| --- | --- |
| 0–7 | `VXREGION` |
| 8–11 | file version 1 (little-endian, as every number here) |
| 12–19 | the newest [save generation](#region-files) of any record written to the file (0 in files written before the 1.0 review fixes) |
| 20–4095 | zero |
| 4096–36863 | 4096 entries of 8 bytes: the record's first sector (0: none) and its length in bytes. Entry `(row * 16 + z) * 16 + x` is the chunk at those coordinates modulo 16 |
| 36864 on | records, each starting a sector, padded to the next |

A record is `VXK1`, its payload's length, the payload's FNV-1a 64-bit
checksum and the payload. Payload version 1: the version byte, the chunk's
position, then the blocks (a flag, then `chunks.bin`'s `VXC4` runs), the
block entities as the level file's keys and texts, the water, lava and
bubble-column cells and the fire cells with their delays, and the entity
batches (each a list of the level file's entity keys). `world::region`
documents each field. A chunk that holds a [mod's
blocks](#blocks-and-items-of-mods) is written as payload version 2, which
adds the names of those blocks.

**Writing.** Unloading a chunk queues its record; an I/O thread (Java's
`IOWorker`) writes it, and a chunk read while its record waits gets the
queued one. At most 4096 chunks wait; past that the game waits for the
disk. Autosaves queue changed blocks and refresh running fire delays
even when the fire's age has stayed the same. The I/O thread writes
the level files after every record queued before them, so a level file
never names a record that isn't on disk. Every save first brings back
the entities of chunks that loaded since the last game tick (streaming goes on while the game is
paused), so the level file that now holds those chunks holds their
entities. Quitting, changing dimension, `/save` and the LAN host's
save wait until everything is written before the world closes. A failed
write shows "Could not save the world" as a failed save always has; the
record stays queued (and readable) and is written again with the next
batch, and the level file (and moving `chunks.bin` aside) waits until every
record queued before it is on disk, and every region table that failed to
be rewritten is (such a file stays open until it is), so a later save
writes the failed records first. A dimension change whose save failed
doesn't happen: the player stays, and steps out of the portal to try
again; a respawn whose anchor is gone, and whose fall back to the
Overworld can't be saved, leaves the player where they are.

A partial update to an existing chunk needs the previous record. If reading
or decoding it fails, the writer keeps the record intact and queues the
update for the next save. A missing slot can start empty. If the problem
persists and the game exits, the pending change is lost.

After a read error the game can display regenerated terrain while
the original record is unreadable. Until the blocks change, autosave
and eviction preserve the original record's edits. If the record
held the chunk's state, it also keeps its block entities, mobs and
fire delays. The level file omits regenerated containers and time
spent in the chunk, so saving again before revisiting it cannot
overwrite the record with those temporary values. A falling block
passing through the chunk stays in the level file with its motion.
If the level file held the state, eviction transfers that state
when the writer can read the record again. Editing the regenerated
blocks can still replace the unread blocks. Items placed in a
temporary container can disappear when the original record returns.

**The level file and the records.** The level file still holds the state
of the chunks loaded successfully when it was saved, in the keys it
always used, and `region_chunks` lists those chunks. Loading one of those
chunks reads its blocks and any current fire schedule from its record.
The level file supplies the other state until the chunk unloads. The
level file also holds `fluid_ticks` (the loaded chunks' scheduled fluid
ticks, which before 1.0 were never saved), `stored_index` (the bed and job
claims of villagers, and the heart-bound creakings, stored in records),
`entity_ids` (the next mob and cart ids, which stored entities keep) and
`save_generation` (1.0 review fixes, 2026-11-26). Redstone and hopper
scheduling (`redstone`, `automation`) stay in the level file whole: they
run on a world-wide clock.

In 1.15, an optional `i,x,y,z,state` entry in the existing `redstone`
v2 value records a block that [strict placement](verification/2026-12-25-v1.15-placement.md)
left deliberately idle. A powered observer, powered lightning rod, level
seven composter, sniffer egg, frogspawn, frosted ice or fire would otherwise
start a timer as the chunk loads. The entry applies only to that exact
state. Replacing it or scheduling a real tick clears the entry. Older
saves without these entries keep the repair for missing ticks.

Generated Nether fire also uses the idle marker. Lighting a new fire
at the same position starts its own timer. The optional region property
`fire_state` stores `generation|index,age;...` for idle fire cells in
chunk block order. The generation here counts saves, independently
of the terrain generator version. Active fires still use the record's
delay list. A snapshot as recent as the level file, or a newer one
from an interrupted save, can restore the correct delays. Older records
without this property keep the existing missing-tick repair.

The optional `bubble_edges` field in the level or a chunk record
remembers a bubble column waiting
for the next chunk above or below. Each `x,y,z,mask` entry identifies
the start of a row and which of its 32 cells still need a check. A
vertical bar separates entries. The field disappears once the work is
done. The existing `fluid_ticks` format is unchanged.

The same schedule now keeps pending ticks for sculk sensors, calibrated
sensors, shriekers and catalysts. If an old save has already lost one of
these ticks, the loader cannot tell it apart from intentional idle placement.

Golems made of iron or snow and trader llamas can stand in the same spot.
The loader uses their saved UUIDs or nonzero local IDs to detect duplicates.
Old records with neither ID remain separate. An End fight with a living
dragon appends an optional `;flight` section to its existing entry. Missing
or unreadable flight data uses the old starting position.

In 1.15 a firework rocket or small fireball that has cleared its shooter
records `left_owner`. Older records check for clearance again on the
next tick. A launched fireball with changed acceleration can also carry
`expires`, so a deflection preserves its lifetime limit. A summoned
fireball with explicit acceleration can still wait indefinitely. See the
[projectile checks](verification/2026-12-27-v1.15-audit.md#arrows-and-fireballs).

**Save generations.** Each level file save is numbered (`save_generation`,
one more each save), and every record the game writes, and the header of
its region file, carries the number of the level file save it goes with:
that save's, or the next one's for a record written between saves (a chunk
unloading). A region file whose number is above the level file's was
written by a session that stopped before its next level file was written.
In that session an entity the level file holds may have walked into a
chunk the level file doesn't hold and been stored in its record, so the
level file and the record both have it. Opening the dimension reads the
entities of those region files' records (except the chunks the level file
holds, whose records' entities are ignored anyway): the records' copies are
newer, so the level file's copies of those mobs and carts are dropped, and
each comes back once, from its record, when its chunk loads. Only ids the
records saved count (a mob saved without a uid matches nothing), and the
next mob uid, cart id and villager merchant id move past every one of them
before the level file's entities load, so nothing loaded or spawned
afterwards takes one.
The session's own saves then number past every region file's.

When the level file carries a falling block for a chunk whose record
it could not read, the block keeps its entity UUID or gets one in the
existing `falling` entry. If the chunk loads and unloads before the
next save finishes, the record can contain a newer copy. The game
then restores that copy once, including its motion. This check
requires two saved identities to match. It cannot match a block that
has already landed to a falling entity in an older save.

**Entities between dimensions** (v1.0 final Track F2,
[record](verification/2026-11-28-v1.0-final-f2-portals.md); since v1.0
final F11, [record](verification/2026-11-28-v1.0-final-f11-dimensions.md),
the other dimensions run in the background, so a traveller arrives at once
or as soon as the ground around its arrival has streamed in). A mob, item,
projectile, cart or boat on its way through a portal into another
dimension when the game saves is kept in the root level
file's `portal_arrivals` key, written only while one waits: a JSON list,
each entry the destination (`to`), the route Java's portal gave it
(`nether` with the trip's `target`, `along_x`, `offset`, `vel` and, once
the search has found an exit portal outside the loaded area, `at`;
`end_spawn`; `world_spawn`; `at` with a `pos`), the root entity's `width`,
`height` and `yaw`, and the entity with its passengers as a `batch` of
the level file's entity keys and texts, as a region record's entity batch
holds them. When that dimension next loads, each one arrives where its
route leads and joins the level there (and its chunk's record when the
chunk unloads). A crossing between levels assigns the destination's next
mob, cart and merchant IDs. A gateway trip within one level keeps
the original IDs. A vehicle carrying the host while the host waits
to arrive is saved the same way. Saves without the key load as before.
A save from before F11 whose travellers wait for a dimension the player
isn't in opens that dimension in the background when the world loads, and
they arrive there then; so do portals owed to the Nether
(`owed_nether_portals`) and pearls waiting with their owners in a level
the owner isn't in.

**Interrupted End gateway trips (1.15).** A first trip through a
gateway can require an island and a return link. The `at` route
stores the bottom centre of the actual exit in `pos`, the entry in
`gateway_entry` and the island origin in `gateway_island` if needed.
Already linked trips still use `linked_gateway`. A host on foot can
have a separate `host_gateway` entry with `exit`, `vel` and the same
link information. It disappears on arrival. Throwing a pearl through
the gateway leaves a mounted host's vehicle at the entry side once
the trip starts. In an older save, recovery requires a unique gateway
on cooldown and the exact loading position. The player's own cooldown
can be zero after a pearl throw. Old on-foot saves cannot restore
the original velocity. See the
[interrupted first trips](../src/app/dimension/custom_tests/gateways/first_trip.rs).

**Boats looking for their lead holder (1.15).** After a crossing,
`portal_boat_leashes` accompanies the boat in the level file or its
region record until the lookup ends. It pairs each boat's id with a
player, fence position or entity UUID. Old local mob and boat numbers
alone cannot identify the holder in the new level. The optional key
disappears when there are no pending lookups. The cart record and LAN
packet keep their old formats.

**Chunk tickets** (v1.0 final F11). A dimension's level file (the root one
for the Overworld) keeps its `PORTAL` tickets, Java's persistent
`chunk_tickets`, under `chunk_tickets`, written only while it has some: a
JSON list of `{"type": "portal", "chunk": [x, z], "level", "ticks_left"}`,
with `chunk` in 16-block Java chunks and `level` 30 for the radius 3
Java places. When the world opens, a dimension the player isn't in whose
level file has tickets runs in the background until they run out. Saves
without the key load as before.

**What v1.14's mob rules add.** Each is a key in the mob's own record,
written only when it says something new, so a world that uses none of it
saves as 1.13 did and an older build reads past it: a lit creeper's
`ignited`, a jockey's chicken's `chicken_jockey`, and in a trader llama's
record (in `villagers`, where it always was) `mount`, `age`, `forced_age`,
`age_locked`, `animal` and `persistent`. A rider and its mount are both
saved while one rides the other, with the `riding` id mounts have used since
0.15. A trader llama without `mount` loads creamy, wild and at its old
health. A Halloween pumpkin is equipment like any other. A villager turned
out of bed keeps the game time it got up (Java's `LAST_WOKEN`) in `woken`,
for the 100 ticks it matters.

**What flies or burns** when a world closes is there when it opens again:
arrows, thrown items and potions, fireworks, fireballs, eyes of ender,
shulker bullets, a dragon's fireballs and primed TNT. Before v1.14 this held
in the Nether, the End and chunks that had unloaded, but those in the
Overworld's loaded chunks were lost: they were in `level.txt`, and the game
passed over them as it opened the world. A world an older version saved still
has them.

The dimension's `kept` entry records the names and components of placed
blocks. Its original row has a position, a plain name and the component
field, which can include a lock and a pending loot table. A styled name
adds an optional fourth field. The three-field form still loads and is
still written for plain names. The LAN view uses the plain name for
screen titles. See [container name tests](../src/world/kept/tests.rs)
and [command and clone tests](../tests/nbt_data.rs).

A scripted run (screenshots, benchmarks) reads region files but never
writes them, and a LAN client has none.

## Blocks and items of mods

From 1.13 [mods](mods.md#custom-blocks-and-items) can add blocks and items.
They get their numbers when the game starts, so another set of mods gives
other numbers. Saves therefore hold their names and never a number. Whatever
holds nothing of a mod is written byte for byte as 1.12 wrote it
([test](../tests/save_bytes.rs)), so a world without mod content still opens
in 1.12.

| Where | Without mod content | With it |
| --- | --- | --- |
| A chunk record | payload version 1 | payload version 2: after the blocks' flag byte 1 comes a `u32` count of names, then each name as a `u32` length and UTF-8 text such as `gems:lamp[facing=north,lit=true]`. In the runs, an id from 32768 up means the name at `id - 32768`. The other fields are those of version 1 |
| `chunks.bin`, which is only written when the region folder can't be used | header `VXC4` | header `VXC5`: each chunk's bytes start with a `u8`. 0 is followed by `VXC4` runs, 1 by the names and runs of a version 2 record |
| An item stack (inventories, chests, bundles, dropped items, `hotbars.txt`) | the item's number, its count and its components | the number 8191, which no item has, and the token `gems.ruby` in the field of the `item_name` component: `8191:3:0::0::0:~:~:~:~:~:gems.ruby`. A stack that also has that component writes its key after the token and a `.` |
| A falling block, a block a piston is moving, a block an enderman carries | the state's number | the token `gems.lamp/facing.north/lit.true` where the number stands |

A token is the name with `.` for `:` and `=`, and `/` before each property,
since the text records are split at `:`, `,`, `;` and `|`. Ids and property
names can't hold a `.` or a `/`.

**Names that lead nowhere.** When a mod is missing or no longer has the
block or item, its name becomes a placeholder:

- A **block** becomes a purple and black cube. It can be seen, walked on and
  broken, but not pushed by a piston. It is written back under the name it
  was read with, properties included. Broken, it drops an item that keeps
  the block's name.
- An **item** becomes an unusable purple and black one. Its token, count and
  components stay as they were, so the saved text is the same with and
  without the mod. Placeholders don't merge into one stack.
- When the mod is back, the next load finds the name again and the block or
  item is itself.
- A **changed block** is matched property by property: a value the new
  version still has is kept, and any other property takes its default.

The last 64 of the mods' block states are kept for placeholders, and the
states no mod took serve too. Each distinct block name in the save takes one
until the game closes. When none is left, the game says so in its log. The
chunk's other missing blocks then all show the same placeholder and their
names are kept beside the chunk, so region records still write every one
back. Three things lose the name in that case only: a block copied by a
command, a chunk written to `chunks.bin`, and a falling, pushed or carried
block (16 states are held back for those, so this takes a further 16 names).

### A world's mods

`level.txt`'s `mods` line is a JSON list with an entry for each mod:

```text
mods=[{"id":"gems","name":"Gems","version":"1.2.0"},{"ask":false,"id":"bees","missing":true,"name":"Bees","version":"0.3.0"}]
```

- The loaded mods come first, in load order, with `id`, `name` and `version`.
- Then comes every other mod the world was ever saved with, with
  `"missing": true` and the version it last had. A save never drops one,
  since the world may still hold its blocks, items, mobs or stored data.
- `"ask": false` means the player chose not to be asked about that missing
  mod again. The entry loses both keys when the mod is loaded at a save.
- A world that never had a mod has no line, so it is written as 1.12 wrote
  it. An entry without a valid id or version is ignored, and the first of two
  with one id counts. At most 1,024 are read.

[Opening a world without its mods](mods.md#worlds-and-safety) says when the
game asks. A release before 1.13 doesn't know the line and leaves it out of
its next save, as it does with every key it doesn't know.

### Numbers from the mods' ranges

A number from the mods' ranges in a save was never written by any release.
A block state there becomes a placeholder, and an item leaves its slot
empty.

**In 1.12 and older.** A chunk with mod blocks has a payload version 1.12
doesn't know, so 1.12 reads it as [damaged](#interrupted-and-damaged-saves):
it regenerates that chunk, tells the player, and keeps a copy of the region
file. A `VXC5` file is kept aside as `chunks.bin.unknown-<secs>`. A stack of
a mod's item leaves its slot empty and the rest of the container loads, as
for any item 1.12 doesn't know. Falling, pushed and carried mod blocks are
skipped. The next save in 1.12 then drops all of these, so take the backup
the game offers before going back.

## A world's type and options

From v1.14 ([record](verification/2026-12-22-v1.14-track-0-world-options.md))
`level.txt` names what a world was created with, in three keys. Each is
written only when the world differs from a default one, so an ordinary
world's files stay as they were.

| Key | What it holds | Without it |
| --- | --- | --- |
| `world_type` | The world type, as the Overworld's generator in Java's world presets is written: `{"type":"minecraft:flat","settings":{…}}` for Superflat, with its layers, biome, lakes, features and structures as Java's flat settings have them; `minecraft:noise` with a `biome_source` and `settings` for Large Biomes, Amplified and Single Biome; `{"type":"minecraft:debug"}` for Debug Mode | Default |
| `generate_structures` | `false` when Generate Structures was off | On |
| `bonus_chest` | `pending` until the bonus chest stands, then `placed`. The chest is placed as the world is made, so `pending` is only on disk if the game ended before its first save was complete. The next start then keeps the chest that reached the disk or places it again in the same spot | None was asked for |

A debug world's mobs have `"exhibit": true` in their records, for Java's
`NoAI` and `Invulnerable` together. Older versions ignore it, and the mobs
then move, fall and can be hurt.

Everything is by name, and blocks of mods can be layers. The options hold
for all of the world's dimensions and never change: chunks nobody has changed
aren't saved, so unexplored land depends on them as it does on the seed. The
game, the dedicated server and Optimize World read them before they write
anything. If one can't be read, names something this version doesn't know, a
biome for example, or has a setting it doesn't know, **the
world doesn't open** and nothing in it is changed. The error says what is
wrong. Re-Create says so too, instead of making another kind of world; from a
world it can read it copies all three, whatever the type
([record](verification/2026-12-22-v1.14-track-17-create-world-screens.md)). A
setting this version doesn't know isn't passed over, because the next save
would drop it.

**An older VoxelCraft ignores these keys.** v1.13 and earlier open such a
world as an ordinary one: explored and built land is what was saved, but
every chunk nobody has changed comes out as Default land, so a flat world
grows hills beside its buildings, and structures are back. Its first save
also drops the three keys, and from then on the world is a Default one in
every version. The only guard is the question every world from a newer
version asks (Downgrading a world is not supported): choose **Create Backup
and Load** there, or restore the keys from a backup's `level.txt`.

## Item components set on a stack

A command, a data pack or a mod can give a stack components of its own, such
as `attribute_modifiers`, `potion_contents` or `max_damage` (v1.14). They
are saved with the stack, in the game's part of its `custom_data`: the
key `voxelcraft`, then `components`, a JSON object with Java's ids and
values, and `!minecraft:food` for one that is taken away.

- A [debug stick](map-making.md#edit-a-block-with-the-debug-stick)
  remembers a property name for each block ID in `debug_stick_state`.
  A light item stores a selected brightness in `block_state`. The
  normal stack codec carries both through containers and player saves.
- A stack without them is written byte for byte as before
  ([test](../tests/save_bytes.rs)).
- Versions before 1.14 leave that part of `custom_data` out. There the stack
  opens without these components, and stays without them once saved.
- A component a later version adds is left out when this one reads it, and the
  stack keeps the rest.
- An item's own value is not kept: `iron_sword[max_damage=250]` is a plain
  iron sword.
- A potion, arrow or cloud in flight that has contents of its own keeps
  the stack it came from in the optional key `item`.
- A cooldown that a stack's own `use_cooldown` started isn't saved, as in
  Java (`Player.cooldowns` is kept in memory only).
- Attribute modifiers that worn or held items give are worked out again
  on loading and never saved.

A loaded crossbow keeps the item number it had, 841. Commands, data packs
and mods see `minecraft:crossbow` with `minecraft:charged_projectiles`.

## Which saves open

- **Every tagged build from v0.8.0 to v0.18** has a fixture world in
  `tests/fixtures/saves/<tag>/` that its own build made, and
  `tests/save_compat.rs` opens every one of them, checks its blocks, inventory,
  armour, chest, player, agent player, mobs and dropped items, then saves it
  and reads it back.
- **Every public release from 1.0 onward** has a [fixture from its own
  writer](#published-release-fixtures). The tests upgrade both desktop and
  dedicated worlds, including data in unloaded chunks, progress and items
  held by returning players and, where supported, a guest in the Nether.
- **Worlds from v0.7.0 and earlier** have no fixture. The readers for their
  formats stay (the one-byte `VXC1` chunk records, v0.4's bone blocks,
  pre-v0.6 terrain), and unit tests cover them, but 1.0 doesn't promise them.
- **A world saved by a newer version** asks first, as Java's `WorldOpenFlows`
  does: "Downgrading a world is not supported", with **Create Backup and
  Load**, **I Know What I'm Doing!** and **Cancel**. Downgrades stay
  unsupported, but they never destroy data the older build can't read (see
  [unknown data](#unknown-data)).
- A LAN client never writes a save; the host's world is the host's.

## How an older world is brought up to date

Loading converts the world in memory. The first save writes this build's
format, keeps the level file it replaced as `level.txt_old`, and records
this version. A dedicated server makes that save at startup, before a
player joins.

**Region files (1.0).** A world from before 1.0 has a `chunks.bin` and a
level file without `region_chunks`, which holds every chunk's state. It
opens as it always did: chunks come from `chunks.bin`, the level file's
containers and entities load. Its first save moves into region files every
`chunks.bin` chunk, every container and block entity of a chunk that isn't
loaded and every entity stored in one, writes the level file with only the
loaded chunks' state and `region_chunks`, and only then moves `chunks.bin`
to `chunks.bin_old` (kept, never deleted), and the level file it replaced to
`level.txt_old` as every save does. `tests/save_compat.rs` migrates each
v0.x fixture this way and reopens it from the region files. If the
game stops before that first save finished, the world opens next time as
the last save left it: a `chunks.bin` beside region files and a level file
without `region_chunks` means the region files were written by a session
that never completed a save, and they are moved aside as
`region.unsaved-<secs>`. A `chunks.bin` chunk that already has its blocks in
a record (the game stopped between writing the records and moving
`chunks.bin` aside) gives way to the record. Backups follow
[the rules below](#backups): the updater's backup holds the world from
before the update, and the replaced files are kept beside it.

**Chunks.** `chunks.bin` starts with a header naming its record format:

| Header | Block state ids | First written by |
| --- | --- | --- |
| `VXC1` | one byte, 0–255 | before v0.5 |
| `VXC2` | two bytes, below 4,096 | v0.5 |
| `VXC3` | two bytes, below 16,384 | v0.9 |
| `VXC4` | two bytes, below 32,768 (`STATE_CAPACITY`) | v0.12 |

A save writes the oldest header whose range holds every state it stores, so
an older build can still open a world that uses nothing it lacks. The
fixtures show it: v0.8.0 to v0.11 wrote `VXC2`, v0.12 on `VXC4`. Block state
ids, item ids and the orderings saves use are append-only, so a saved id
means the same thing in every later build; the fixture test checks that the
name each release gave every block it placed still names the same state.
Loading widens `VXC1` records and stands v0.4's axis-less bone blocks
upright.

**Level files.** `level.txt` is read line by line; keys the build doesn't
know are ignored, and a missing key takes its default. Records whose shape
changed are converted as they are read: for example a mob's `armor` and
`glint` became `equipment` slots in v0.14, and a villager's restock time an
absolute tick in v0.15 (both checked by `tests/entity_storage.rs`), and the
saved `time` is a fraction of a day, so a world from the ten-minute days
loads at the same time of day. A world keeps the generator that made it for
life: `worldgen` names it (worlds from before v0.13 have none and are
generation 1), because unmodified chunks are never saved and a different
generator would move the terrain around the player's builds. The host's game
mode is `mode`; once it has changed, `previous_mode` (v1.14, Java's
`previousPlayerGameType`) names the one before, for F3 + N to go back to.

New 1.15 worlds use [generation 13](verification/2026-12-27-v1.15-audit.md#generation-and-heightmaps)
for mansion stairs and terrain height checks. When an unedited row
is built again, its heightmaps and placement of plants, snow and
soul fire use the built-in tags. A pack reload can still change
what a player can plant. Opening an existing world keeps its original
generation, including where the player has yet to visit.

**Water mobs' looks (v1.14).** A salmon keeps its size in `salmon_size`
(`"small"`, `"medium"`, `"large"`), a tropical fish its variety in
`tropical_fish` (`pattern`, `base_color` and `pattern_color`, by Java's
names) and a glow squid that was hit its dark ticks in `dark_ticks`. Only
mobs spawned since v1.14 have them, and older builds ignore them. A mob
saved without them writes none: a salmon is medium and a tropical fish keeps
its old number, which picks one of Java's named fish. A filled fish bucket
stores the new looks in unused bits of the number it always had, and bit 28
says they are there.

**Options.** `options.txt` is read the same tolerant way: an unknown key is
ignored, a value that can't be read keeps its default, and values out of
range are clamped. Key bindings saved under older names are migrated. The
desktop fixtures from v0.8.0 through v0.18, 1.0, 1.8 and 1.10 keep their
options across a save (`every_release_options_file_loads_and_resaves_stably`).
The 1.11 and [1.12](../tests/fixtures/saves/1.12/manifest.json) fixtures
exercise dedicated server settings and player lists. The 1.12 world
also has a chest named “Supplies” in gold. The tests check its name
and colour again after its contents move to a region file.

## Unknown data

Java drops what it can't read: a block state it can't decode becomes its
default when the section loads (`SerializableChunkData`, "Recoverable errors
when loading section"), an unknown item becomes an empty stack
(`ItemStack.OPTIONAL_CODEC`), and an unknown entity is skipped ("Skipping
Entity with id", `EntityType`). 1.0 does the same, except for block
states:

- A **block state id this build doesn't register** but that fits the format
  (a newer build's block) stays in the chunk with its id. It behaves as an
  invisible, non-solid placeholder and is written back unchanged, so the
  block returns if the world goes back to a build that knows it. Java turns
  it into air instead; this is a deliberate difference.
- A **block or item of a mod** that isn't installed becomes a placeholder
  that keeps its name ([blocks and items of mods](#blocks-and-items-of-mods)).
- A state id outside the format's range makes that chunk record malformed:
  the chunk regenerates and the player is told (see
  [recovery](#interrupted-and-damaged-saves)).
- An **item id** this build doesn't register leaves its slot empty, as in
  Java, and the rest of the inventory or container loads.
- A **mob** whose kind this build doesn't know is skipped, as in Java.
- A **level file key** this build doesn't know is ignored. Renaming a world
  keeps every line, but the game's next save writes only the keys it knows,
  so a newer build's extra data is dropped by an older build's save. That is
  why downgrades ask for a backup first.
- A **`chunks.bin` in a newer format** (a `VXC` header with a version this
  build doesn't know) fails to load; the dimension's terrain regenerates and
  the next save moves the file to `chunks.bin.unknown-<secs>` instead of
  replacing it.
- A file in `region/` that isn't named exactly as the game names region
  files (`r.00.0.vxr`, `r.+1.0.vxr`) is ignored.
- A **region file of a newer version** (file version above 1), or one that
  can't be opened at all, is moved aside to `r.<x>.<z>.vxr.damaged-<secs>`:
  its chunks regenerate, the player is told, and the dimension's other
  region files load as usual (1.0 review fixes, 2026-11-26; before them one
  such file stopped all region storage for the session). A scripted run
  leaves the file where it is and reads its chunks as missing. A record
  whose payload version is newer reads as damaged (below).

## Backups

- **Before an update**, the updater copies the whole saves folder, options
  included, to `backups/<date>_<time>-before-<version>/` while holding every
  world's session lock, and keeps the newest three such copies (owner,
  2026-10-22; [updates](updates.md)). A world open in another window stops
  the backup rather than being copied halfway through.
- **Before opening a world saved by a newer version**, **Create Backup and
  Load** copies that world to `backups/<date>_<time>_<folder>/`. Edit World's
  **Make Backup** does the same at any time. These copies are never pruned.
- **Before restoring a level file**, the recovery screen backs the world up
  the same way, as Java's `RecoverWorldDataScreen` does.
- **Every save** keeps the level file it replaces as `level.txt_old`, and a
  damaged file is copied aside before anything replaces it.
- Opening an older world in a newer build is not backed up again: the
  updater's backup already holds it, and a hand-installed build's player is
  told to copy their saves first ([releases](releases.md#player-data-and-old-saves)).

## Interrupted and damaged saves

If opening stops at a data-pack error, the world data itself may still
be intact. Use **Back**, repair or move the named pack and open the
world again. Before using **Safe Mode**, [back up the entire save](#backups).
Safe Mode starts with the built-in data. Saving and quitting keeps the
world's previous pack order and disabled list. A successful `/reload`
looks for repaired packs in that order. A successful pack selection
command changes the selection. Saving in Safe Mode can still lose
progress that depends on a missing pack. See [playing with packs](gameplay.md#resource-and-data-packs)
or [dedicated server recovery](lan.md#dedicated-server).

On a new world the desktop game and dedicated server write the seed,
generation settings and pack selection before any dimension can put
terrain on disk. This first `level.txt` has `initial_level=1`. If the game
stops before its first regular save, reopening uses the same seed and
finishes setting up the starting area. The next regular save removes
the marker. A scripted capture doesn't create this record.

The explicit `--new` option replaces old terrain, including pack levels
and the old recovery copy. Back up the world first. The game stages the
replacement in `.replacing/` and restores old files if a move fails. If
it stops mid-replacement and leaves `.replacing/level.txt`, it refuses
to open a mix of both worlds. Keep a copy of the whole folder, including
`.replacing/`, and restore the last complete backup.

A save writes the region records as [above](#region-files) (before 1.0,
`chunks.bin` to `chunks.bin.tmp`, renamed into place), then writes
`level.txt` the way Java's `Util.safeReplaceFile` writes `level.dat`: to
`level.txt.tmp`, then the current file becomes `level.txt_old`, then the new
one takes its place (moving the old one back if that rename fails). Neither
the game nor Java flushes the files to disk first, so a power cut can still
leave a file short; every case below is covered by
`tests/save_interrupted.rs` or the game's own tests, and none of them opens
as a fresh world.

| What happened | What the player gets |
| --- | --- |
| The game stopped while writing the temporary files | The last complete save opens; the leftovers are overwritten by the next save |
| It stopped after `chunks.bin` was replaced but before the level file | The chunks are the newer save's, the player and containers the previous one's |
| It stopped between the two level-file renames, or `level.txt` was lost | `level.txt` is missing and `level.txt_old` holds the previous save: the recovery screen below |
| `level.txt` is cut off, empty or can't be parsed | Select World marks the world "Failed to load world summary" and its button becomes **Attempt to Recover**; `--world` opens the same screen |
| Both root level files are gone but saved terrain or another dimension's level file remains | Select World lists the world as unreadable, even if the only surviving chunks belong to a disabled pack. Restore from the backups folder. |
| `chunks.bin` is cut off, or a chunk record is malformed | Every intact chunk loads; the rest regenerate, as Java's `ChunkMap` regenerates a chunk it fails to read. The damaged file is first copied to `chunks.bin.damaged-<secs>`, and chat says how many chunks were kept, with a pointer on the action bar |
| A region file is cut off (its table, or records past its end) | Opening the dimension finds it: every chunk whose record is whole loads, the rest regenerate, the file is first copied to `r.<x>.<z>.vxr.damaged-<secs>`, and chat says how many of the file's chunks were kept. The next write to the file repairs its table |
| A region record is damaged (its checksum, length or contents don't read) | Found when the chunk loads: that chunk regenerates, the file is copied aside once, and chat says so |
| A region file can't be opened, or is from a newer version | It is moved aside to `r.<x>.<z>.vxr.damaged-<secs>`, its chunks regenerate, chat says so, and the dimension's other region files load. If the region folder itself can't be read, or can't even be checked for, saving that dimension is refused ("Could not save the world") rather than writing a `chunks.bin` the next launch would mistake for an unfinished migration |
| The game stopped while records were being written | Each record is written into free sectors before its table entry points at it, so a chunk reads as its last record or its one before; the level file is only written after the records queued before it, all of them written |
| The game stopped after records were written but before the next level file | Mobs, carts and carried falling blocks with matching identities in both places return once, from the [newer record](#region-files). Dropped items, orbs and falls without matching identities can come back twice. |
| A Nether, End or pack level's `level.txt` is damaged | The game keeps the damaged file as `level.txt.damaged-<secs>` and tries `level.txt_old`. If neither file works, chat reports the loss. Intact region records still supply the containers and entities they hold. Anything stored only in the level files is lost, including container and entity data in a legacy `chunks.bin` world. |

**The recovery screen** is Java's `RecoverWorldDataScreen`: "Failed to load
world", the folder, and for the level file and its kept copy when each was
written and what is wrong with it ("No issues", "Missing file" or the error).
**Attempt to Restore** is enabled when the level file is unreadable and its
kept copy reads; otherwise its tooltip says "No state to recover from
available". Restoring backs the world up, moves the unreadable file to
`level.txt_corrupted_<date>` and the kept copy into its place, then "Recovery
done" offers **Continue** or **Back**. Continue reads the restored world
again and runs the same checks as Select World. A newer save or one using
custom dimensions can prompt for a backup of the restored world. If both
apply, the newer-version warning takes priority. Java can show both prompts
and also offers a **Report a Bug** button.

## What may never change after 1.0

- Block state ids, item ids, and every enum ordering a save stores are
  append-only. New content takes new ids from a reserved range; a retired id
  keeps its meaning and is never reused.
- The `chunks.bin` record layout and the meaning of `VXC1` to `VXC5`. A new
  layout takes a new header, which older builds keep aside unread. 1.0 still
  reads every `chunks.bin` it promises to open.
- The region file layout of [file version 1](#region-files), its `region/`
  folder and `r.<x>.<z>.vxr` names, the record frame (`VXK1`, length,
  checksum) and payload versions 1 and 2, and the meaning of the keys a record
  holds (the level file's). A new layout takes a new file or payload
  version; a newer file version is left alone, a newer payload regenerates
  its chunk.
- `region_chunks`, `fluid_ticks`, `stored_index`, `entity_ids` and
  `save_generation` keep their meaning in the level file, and bytes 12–19
  of a region file's header theirs.
- The keys of an entry in [`mods`](#a-worlds-mods), and that a missing mod's
  entry stays.
- How a mod's blocks and items are [named](#blocks-and-items-of-mods). Their
  numbers (states 23373–24575, items 4096–8191) are never saved and no
  release gives them to content of its own.
- The file names in [the table above](#what-a-world-is-on-disk) and the
  `key=value` form of `level.txt` and `options.txt`. An existing key keeps
  its meaning and value format; new data goes in new keys; a retired key's
  name is never reused.
- A world's generator: `worldgen` numbers are never reused or changed, a new
  generator takes a new number, and each old generator's output stays pinned
  by its chunk hash tests.
- The names and form of [`world_type`, `generate_structures` and
  `bonus_chest`](#a-worlds-type-and-options), that they are missing in a
  default world, and what the generator makes of each type once a release has
  made worlds of it.
- The `version` key, written by every save.
- Every [published release from 1.0 on](#published-release-fixtures) adds
  a fixture made by its own build to `tests/fixtures/saves/`.
  Checked-in fixtures stay unchanged, so the oldest promise remains
  covered by the tests.

## Platform checks (UX-04a)

| Check | Where it runs |
| --- | --- |
| Start, build and save a world, quit by closing the window, reopen and quit again, on Linux | `tools/save_fixtures/cycle-current.sh` on Boat (Linux has no release package, so this is the `ci` source build) |
| Install the two ZIP examples, save two players in different levels, back up the world and rejoin in reverse order | [Custom level save cycle](verification/2026-12-25-v1.15-integration.md#installable-examples-and-a-new-desktop-session) on Boat and [the same trip in a 1.14 world](verification/2026-12-25-v1.15-integration.md#bringing-a-114-world-into-115). Each backup is compared with the save. |
| The same cycle for every tagged release v0.8.0–v0.18 | `tools/save_fixtures/run-tag.sh` on Boat, once per tag; its results are the fixtures |
| A world built and saved in the Nether and the End by v0.18 (v1.0 R17) | `tools/save_fixtures/make-dimension-fixture.sh v0.18` on Boat (after `build-tag.sh v0.18`); its result is `tests/fixtures/saves/dimensions-v0.18`, checked by `tests/save_dimensions.rs` |
| Windows install, reinstall, the updater's install and rollback, and uninstall keeping a save | CI's Windows installer job ([releases](releases.md#manual-validation-before-publishing)) |
| The Mac disk image mounted read-only, its signatures and the app launched from it | CI's Mac package job (`packaging/macos/smoke-test.sh`) |
| Installing the Mac app from the disk image, launching it from Finder, saving, quitting with Command-Q and with the window's close button, and reopening | The owner, on a Mac |
| Installing with the Windows installer, launching from the Start Menu, playing, saving, quitting and reopening | The owner, on Windows |
| Updating a real install to the next release, with its pre-update backup | The owner (row UX-04b) |

## How the fixtures are made

### Published release fixtures

When a release joins [Published updates](delivery-records.md#published-updates),
add its tagged save to `tests/fixtures/saves/<tag>/` and its expectations to
[`releases.rs`](../tests/save_compat/releases.rs). The
[coverage test](../tests/save_compat/published.rs) checks the table's tag and
commit against the fixtures. It works in a shallow clone. A Cargo version
change, an unpublished tag or a milestone bundled into another download
doesn't require a fixture. For example, 1.8 was the public download for
1.1 through 1.8. Keep earlier fixtures unchanged.

[`make-release.sh`](../tools/save_fixtures/make-release.sh) checks a Git
archive's commit and builds the archived game with its locked dependencies
on Boat. It adds a [test driver](../tools/save_fixtures/release.rs) to the
temporary source tree. The driver sets up a small world through the tagged
game's APIs, then calls that game's save and settings paths or its dedicated
server's shutdown path. The script copies the resulting files whole,
including the region headers and padding, and records their SHA-256 hashes.
The client-enabled test checks every hash. All upgrade writes use temporary
copies.

Choose a scenario for the new tag in the script and add assertions for
newly saved state. To reproduce a run in a fresh worktree check sandbox,
start at the repository root with the published tag available locally.
This example stages 1.11 under the ignored `target/` folder.

```sh
boat limits
tag=1.11
commit=$(git rev-parse --verify "refs/tags/$tag^{commit}")
mkdir -p target/release-fixtures
git archive --format=tar.gz -1 --output="target/release-fixtures/$tag.tar.gz" "$commit"
VC_BOAT_IDLE=300 scripts/boat-check.sh --no-cargo -- 'mkdir -p "$HOME/release-src"'
id=$(cat "$(git rev-parse --git-path boat-check/sandbox)")
boat scp "target/release-fixtures/$tag.tar.gz" "$id:/home/user/release-src/$tag.tar.gz"
driver=tools/save_fixtures/make-release.sh
scripts/boat-check.sh --no-cargo -- bash "$driver" stage "$tag" "$commit"
scripts/boat-check.sh -- sfw cargo fetch --locked --target x86_64-unknown-linux-gnu \
    --manifest-path "/home/user/release-fixtures/$tag/Cargo.toml"
VC_BOAT_IDLE=300 scripts/boat-check.sh -- bash "$driver" write "$tag" "$commit"
boat scp -r "$id:/home/user/release-output/$tag" "target/release-fixtures/$tag"
```

For a new release, inspect the output for private data and copy only the
new tag directory to `tests/fixtures/saves/`. For reproduction, compare the
output with the checked-in fixture on Boat. Never copy it over the original.
Once the fixture is in the checkout, the comparison and tests run as follows.

```sh
scripts/boat-check.sh --no-cargo -- diff -r "/home/user/release-output/$tag" "tests/fixtures/saves/$tag"
scripts/boat-check.sh -- 'cargo test --profile ci --locked --test save_compat &&
    cargo test --profile ci --locked --bin voxelcraft -- app::save::release_tests app::commands::tests::release_fixtures app::settings::tests::every_release_options &&
    cargo test --profile ci --locked --no-default-features --test save_compat'
scripts/boat-check.sh --done
```

### Original v0.x fixtures

`tools/save_fixtures/` also holds the historical scripts. For each tag a Boat
sandbox named `voxelcraft-saves-<tag>` clones the repository, builds the tag's game and
agent client with the `ci` profile (tags before v0.16 get v0.16's `ci`
profile appended to their `Cargo.toml`; their code is untouched) and runs
`make-fixture.sh` under Xvfb with Mesa's software Vulkan. The run starts a
new survival world (seed 20261125) with `--place`, `--give`, `--wear`,
`--spawn` and `--drop`, places every block from a fixed list that the tag
knows (`probe.rs` asks the build), and has an agent player fill a chest,
then closes the window, which saves the world. A copy is then opened and
closed once more. `collect.py` copies the save into the repository with a
`manifest.json` of what the run placed. The world's `chunks.bin` keeps only
the run's own chunk records (`trim_chunks.py`, byte for byte): the dozens of
terrain chunks the simulation touched near spawn would make each fixture
close to a megabyte. From 1.0 a world keeps its chunks in region files, and
`trim_regions.py` keeps the same records in them, each frame byte for byte
in its table slot (v1.0 Track 1b). Nothing else in a fixture is edited. The
game logs `region storage: N chunk records in the overworld` when it opens
a world's region files, and `saved N overworld chunk records to … written)`
when a save it waited for is on disk; `collect.py` reads both, and counts
the records in the first run's region files itself. That trimming step
applies to the optional live-run check. The published release fixtures
above keep complete region files.

For the [live check](../tools/save_fixtures/cycle-current.sh), the first
launch uses `--still-mobs` to keep the four spawned mobs near their
starting positions while the agent fills the chest. The
[compatibility test](../tests/save_compat.rs) looks for each within 24
blocks of its start. Mobs move as usual on reopening and in runs of
tagged releases.
