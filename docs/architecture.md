# Engine architecture

[← Back to VoxelCraft](../README.md) · [Development tools](development.md)

VoxelCraft builds its world, meshes, textures and sounds in Rust. This guide
covers the rendering and simulation choices behind the game.

## Performance design

| Technique | Why |
|---|---|
| 32³ chunks; uniform, byte-ID and palette storage | Uniform chunks store one u16; ordinary dense chunks stay 32 KiB, and chunks with up to 256 extended states use 32 KiB + a 512-byte palette |
| Bounded immutable surface-column cache | Reuses height and biome noise across vertical chunks; at most 512 columns (about 4 MiB plus cache headers), with noise calculated outside the worker lock |
| State-indexed light emission | A single byte lookup avoids orientation decoding in each lighting cell |
| Greedy meshing | Merges coplanar faces with identical texture/AO/light into one quad |
| Detail quads for shaped blocks | Stairs, fences and doors use the same quad record, flagged to cover part of a cell in 1/16 steps, so they share the chunk passes and face culling |
| Face-direction culling | Quads are grouped by facing per chunk; groups facing away from the camera are skipped (~45% fewer quads drawn) |
| 16-byte quad records with vertex pulling | The vertex shader expands each quad from a storage buffer; ~7x smaller than Minecraft's 4 vertices x 28 bytes. 12 bytes until v1.2 Track 9 added word 3 (quarter light levels, Java's darkest AO and a biome tint palette entry; [record](verification/2026-12-02-v1.2-track-09-biome-blend-light.md)) |
| Pooled quad arena | All chunk meshes share a few large GPU buffers (best-fit free list), so drawing needs no per-chunk buffer binds |
| One shared quad index buffer | No per-chunk index data |
| Mesh jobs read a snapshot of sky and block light with a two-block margin | Workers fill a 36³ region from shared light arrays and column heights for smooth lighting across chunk boundaries |
| Incremental gameplay block light, packed into nibbles only in lit chunks | Updates without render jobs; source removal and streaming relight from surviving sources |
| Worker thread pool with nearest-first scheduling | [Mesh jobs](../src/workers.rs) carry a ticket as well as a chunk version. An old completion cannot replace a reloaded chunk at the same coordinates |
| Whole columns as one generation job | A worker generates a column's chunks together and [lights them](../src/world/column_light.rs) as if nothing stood around them. The main thread only carries light across the column's sides |
| Generation caches that build each value once | What several chunks need (a Java chunk's decorations, structures, aquifers, ore veins) is [built by the first worker to ask](../src/world/gen_cache.rs); others wait for it instead of repeating it |
| Job queues that follow the workers | The main thread hands out work once a frame. `JobQueue` in [the world](../src/world/mod.rs) grows while workers run out between frames and shrinks when more is queued than they get through, so loading doesn't slow down with the frame rate |
| Random-tick maps | Each chunk [marks the 4³ areas](../src/world/random_ticks.rs) that hold a block with a random tick, so most of the thousands of picks a tick end before they read a block |
| Terrain draws collected before recording | Chunk positions sit in one instance buffer. On Vulkan [one indirect call](../src/render/draws.rs) draws an arena page; Metal and Direct3D 12 take one call a draw |
| Copy-on-write `Arc` chunk data | Mesh jobs snapshot neighbours without locks or copies |
| Frustum culling and per-view ordering | Draw opaque terrain near to far. [Order nearby translucent faces](../src/render/blend.rs) by view depth, with a coarser far set when the budgets run out |
| Camera-relative rendering, reverse-Z infinite projection | Stable precision far from the origin and at long view distances |
| Synchronous remesh of edited chunks only | Block edits appear the same frame; lighting ripples update on workers |
| Frames drawn when they're wanted | Playing is never held back. Menus draw at once on input and otherwise [only as often as they change](../src/app/pacing.rs): up to 84 frames a second for the title's panorama, 10 for a paused world or a window nobody can see |
| A launch that works side by side | The block art is drawn and the panorama decoded on other threads while the graphics device opens, and all render pipelines compile at once. [One log line](../src/launch.rs) says what each step took |
| Event-driven water simulation, batched per tick | Untouched oceans cost nothing; a flood tick takes ~0.5 ms and remeshes on workers |

### Recorded benchmarks (Apple M5, release build)

These are measurements recorded during development, not guarantees for other
hardware or scenes. Render timings use a 1600 × 900 viewport and synchronize
the GPU after every frame; they include CPU and GPU work.

```text
$ voxelcraft --bench --rd 8
generate (1 thread): 0.205 ms/chunk
light+mesh (1 thread): 0.655 ms per dense chunk, 149146 quads (27117 bytes/chunk GPU)
stream rd=8 on 9 workers: 2344 chunks loaded, 1576 meshed in 0.17 s

$ voxelcraft --bench-render --rd 8     # 1600x900, GPU-synchronised each frame
avg 1.17 ms (~855 fps) — 813 draw calls, 0.29M quads drawn

$ voxelcraft --bench-render --rd 16    # 512-block view distance
avg 2.40 ms (~417 fps) — 2652 draw calls, 0.76M quads drawn, 57 MB of quad data
```

The headless figures above were remeasured on 2026-10-07 (seed 12345, seven-run medians).
See [the regression investigation](performance-2026-10-07.md) for commit attribution,
phase timings and output verification. The render figures were recorded separately.

The render sweep was re-run on 2026-10-26 at `05831cd` (M5 on battery, three runs
each). It now draws more: 0.54M quads at `--rd 8` and 1.60M at `--rd 16`. Averages
were 2.36, 3.17 and 2.73 ms at `--rd 8` (median ~366 fps) and 7.54, 7.53 and
6.87 ms at `--rd 16` (median ~133 fps). The README quotes these medians.

Render distance is measured in 32-block chunks, so `--rd 8` is 256 blocks
(Minecraft's 16) and `--rd 16` is 512 blocks (Minecraft's 32).

## Block and texture IDs

`Block(pub u16)` indexes 32,768 static property entries directly (raised from
4096 to 16,384 for v0.9, owner decision 2026-10-20, and to 32,768 for v0.12,
owner decision 2026-10-25; one ID per Java state, waterlogged states
included). 32,768 is the most the block-item encoding allows
(`BLOCK_ITEM_BASE` 0x8000 + state). State IDs are
append-only and must be below `world::block::STATE_CAPACITY`; unregistered
entries remain invisible, including the unused IDs in legacy saves. Constants
and `Block(n)` construction retain their existing shape. Generation builds a
u16 scratch chunk, then chooses uniform storage, direct bytes for IDs below
256, byte palette indices for at most 256 distinct states, or direct u16 IDs.
Mesh jobs still take immutable `Arc<ChunkData>` snapshots; edits copy on write.
Palettes are expanded by row into meshing scratch storage, outside the lighting
and greedy-meshing loops. Repeated edits reuse palette entries; a full palette
is rebuilt to discard removed states before promoting to direct storage.

Unloaded chunks live in region files (v1.0 Track 3b, after Java's
`RegionFile`, `ChunkMap`, `IOWorker` and `EntityStorage`; the format and
its rules are in [saves](saves.md#region-files)). `world::region` is the
file format and its store: one file per 16 x 16 columns, a 4096-slot table
and 4096-byte sectors, records queued as patches and written by a
`region-io` thread, read by the generation workers (`Job::Generate`, which
makes whatever a record doesn't hold). `world::chunk_records` ties it to
the world: when chunks unload, `World::evict_chunks` takes their changed
blocks, block entity tables (each system's own level-file text for that
chunk, by swapping the chunk's entries in for the whole table), fluid and
fire ticks out of memory into their records; `World::restore_record` puts
them back when a chunk installs, before its block entities register.
`Entities::sync_chunk_entities` then stores the unloaded chunks' entities
as batches of the level file's entity keys, appended to the record, and
brings a loading chunk's batches back. Saves (`World::save_records`) queue
changed blocks, live fire delays and the state the level file held for
chunks that are no longer loaded. A fire snapshot carries its save
generation so it can survive an interrupted write of the level file.
Before the I/O thread writes the level file, `World::save_region_state`
matches its block entities and ticks to the ownership list in
`region_chunks`. A read error can leave an unmodified, regenerated
row in memory while the record still owns it. Such a row contributes
neither coordinates nor generated state to the snapshot. A falling
block passing through can still belong to the level file. Its motion
stays paired with it until the destination row can take both.
If an interruption leaves the same fall in both places, region
recovery uses the entity UUID to prefer the newer record. See
[interrupted saves](verification/2026-12-27-v1.15-audit.md#interrupted-reads-and-repeated-saves).
Worlds without a region store (tests, benchmarks, LAN
replicas) keep unloaded chunks in memory, as before.

Chunk files (`chunks.bin`, before 1.0, and the blocks inside region
records) hold RLE records of `(u16 run length, u16 state ID)`, both
little-endian, under a `VXC2` header, `VXC3` once any saved state is 4096
or above, or `VXC4` once any is 16,384 or above. Builds from before each
capacity raise refuse the newer header, and worlds that use no states newer
than a build knows stay readable by it. The reader also accepts
`VXC1` records with byte state IDs and preserves their numeric values. A
chunk file in a format this build doesn't know (a newer build's) fails to
load, and play continues on regenerated terrain; saving then renames it to
`chunks.bin.unknown-<unix seconds>` instead of replacing it. Runs that never
save, such as benchmarks and screenshots, leave it alone. Existing inventory,
container, entity and level IDs keep their meanings: block items below 256
retain their IDs; higher block states use `item::BLOCK_ITEM_BASE + state_id`
(currently `0x8000 + state_id`), except the explicitly reserved honey block
item 1072 (state 8128). Always convert with `Item::from_block` or
`Item::from`, rather than casting a block ID to an item ID.

Block texture constants and `BlockInfo::tex` are u16. Quads occupy
16 bytes since v1.2 Track 9 (12 before; word 3 holds quarter light levels,
the darkest AO and the biome tint, see `src/mesh.rs`). The first 12 layer
bits address 4096 layers. The low byte remains in word 1 and normal/cross
quads use word 1 bits 21..24 for the high bits. Detail quads use word 0
bits 5, 11 and 17, since their cell coordinates need only five bits.
[The fourth high bit](../src/render/shaders/chunk.wgsl)
uses bit 18 for fine geometry and bit 30 for other detail geometry.
Layer bit 12 (layers 4096–8191) is word 1 bit 29 on a normal or
cross quad, word 1 bit 25 on a baked Java face, and word 0 bit 31 on a
plain detail quad: a box face, rail or frogspawn (v1.9 Track 1; the shader
derives that quad's diagonal from its light instead). Fine quads and
model faces (plane code 29) still address 4096 layers. Baked Java
faces use the separate plane code 30. In the pack face table, bit 19
of each first vertex's third word marks a flame sprite. Moving the
sampled pixels to another layer leaves its shadow behaviour intact.
AO, lighting, bounds and normal-face corner coordinates retain full precision.
The [texture plan](../src/render/atlas.rs) divides logical layer numbers
by the adapter's page size. The page size can be odd. At v1.11's 5,651
block layers, a 2,048-layer device uses three block pages, a 1,024-layer
device six and a 707-layer device eight. Up to two separate arrays hold
item icons. Empty bindings reuse the first texture. A 32 × 32 pack entry
promotes only the page it lives on. The shader computes gradients before
page selection. On devices where both sets fit in one array each it
specialises away the page selection. The [device plan](../src/render/support.rs)
also checks vertex storage, draw capabilities and the fragment texture
budget. The fullest pipelines use all 16 sampled textures.
Item icons start at `tex::ITEM_BASE` (8,192) and 32 × 32 art starts at
`tex::BIG_BASE` (16,384). When appending block layers, update `tex::COUNT`
and check both the quad type's bit budget and the adapter limits.
New block states also need their registry properties,
base/orientation/material rules, recipes and creative-palette entries as usual.

## Render views and mesh ownership

The [world](../src/world/mod.rs) marks the sections whose two-block
meshing margin can read a changed cell. Light propagation marks readers
of changed values as well. The pending upload for a section holds its
latest mesh, including an empty replacement. Drain removals first so a
reload in the same frame wins. A scripted placement batch defers the
immediate rebuild until its outermost edit returns.

The [arena](../src/render/arena.rs) splits an oversized section at quad
boundaries. Each part has a copy of the tint palette and retains its
face-group ranges. A draw references at most 98,304 faces through the
shared index buffer. A translucent face also has a six-byte CPU centre
relative to the section. Each [view](../src/render/view.rs) builds its own
order from the final camera, including bob and hurt tilt. The order cache
tracks visible translucent mesh revisions. If several pages are needed,
a separate buffer gathers their translucent records and palettes. A turn
can change the order without changing the gathered records.

The [pose builder](../src/entity/model.rs) checks a mob's bounds against
the final camera and the snapped sun volume. After the ordinary distance
tests, an offscreen subject can still contribute a shadow. The F3 count
includes only camera candidates. A separate counter records poses kept
for the sun. Lead ends, name widths and active beam endpoints expand the
tested bounds.

The [frame](../src/render/mod.rs) records auxiliary sun, reflection and
outline images before composing the world. The sun cache and reflection
plane history belong to the view slot. Views submit in sequence so later
uniform and scratch writes cannot change earlier draws. Optional
[edge smoothing](../src/render/edges.rs) samples world colour and depth
within that viewport, before hands and HUD. The hands then reuse the
depth attachment after a clear. With the filter off, a separate range
of reversed depth lets hands share the main pass. A
[portrait](../src/render/portrait.rs) renders with its own globals and
depth and occupies a single quad in the menu. The
[presentation path](../src/render/presentation.rs) keeps screenshot and
icon copies available even without surface copy support. See the
[graphics record](verification/2026-12-13-graphics-overhaul.md) for
budgets and cases where sorting is approximate.

## Simulation boundary

`src/lib.rs` exposes the reusable engine without window, GPU or audio code.
The desktop executable imports that library. With `--no-default-features`,
the `client` dependencies and executable are excluded. A headless `World`
streams terrain and runs gameplay without mesh jobs; meshing scratch memory
is allocated only when an actual mesh is built.

Singleplayer advances movement, survival, weather, actions, world systems,
entities and time in fixed 50 ms steps. Rendering and worker polling run
independently, with position interpolation for the camera, mobs, arrows,
smoke, dropped items, falling blocks and primed TNT. The player moves one
Java tick per step (`Player::tick`, a port of `LivingEntity.travel` and
`Entity.move` with Java's swept collision); mob collision substeps remain at
most 1/120 second. Offline menus pause the game clock.

Gameplay sky and block light belong to `World`, with incremental removal and
increase queues. Edits, streaming and fixed world steps resolve light without
waiting for meshes. In addition to opacity, [light propagation](../src/world/lighting.rs)
checks [16 × 16 face masks](../src/world/light_shape.rs) for block states
that use their shape for light occlusion, including slabs and stairs. If the
two facing masks together cover the whole shared face, light cannot cross it.
Rotating a stair can therefore open or close a light path without changing
the block's opacity.

Render jobs read snapshots of this light and never write it back.
The chunk light arrays and column heights are shared
copy-on-write. Queueing a mesh job only takes
references to the 27 chunks' light and the nine columns' heights
(`LightSources`), and the worker builds the padded light region from them
(`MeshInput::resolve_light`), so the main thread does no per-cell copy. A
light write after a job is queued copies the shared array first, so the job
still sees the light of the moment it was queued (v0.18 Track 10). Crops, saplings and other growth
read this gameplay sky and block light, including in headless worlds.
Complete column heightmaps seed gameplay skylight, including in the End.
Uncertain light at incomplete loaded borders is explicitly unknown.

The optional desktop agent host accepts bounded, versioned JSON-lines TCP
requests. Network workers enqueue commands; the game thread validates and
executes them. Desktop and device-free agents use the same `PlayerSession` for
identity, movement, inventory, vitals, mode, workstation inputs and personal
spawn data. The session owns validated fixed-tick food/drink and mining transactions;
adapters handle sounds, hand animation and damage/death presentation. Streaming,
fire and growth use the union of active player ranges;
agent-only chunks outside the host view stay unmeshed. Named agent profiles
persist in the root level file. See [the CLI protocol and limitations](agents.md).

Controller and LAN players run the shared actions on their own session
(`hands::Actor` for hands, `screen::Screen` for container clicks). Each
player's state stays in that session. [Desktop LAN](lan.md) uses bounded
binary-framed TCP and authoritative chunk snapshots.
Split-screen is implemented, and each view blends its biome's fog and sky
colours around its own eye and keeps its own rain fog and water vision
(`voxelcraft::atmosphere`, v0.18 Track 8).
See [the headless smoke run and checks](development.md#headless-simulation-foundation).

### Levels the host isn't in (v1.0 final F11)

Java 26.3 ticks every dimension's `ServerLevel` each server tick, players
or not; what keeps a level's chunks loaded and ticking is its chunk
tickets ([record](verification/2026-11-28-v1.0-final-f11-dimensions.md)).
`voxelcraft::world::tickets` holds a level's tickets (`PORTAL`,
`ENDER_PEARL`, and a loading-only ticket for work waiting on ground) and
its `emptyTime`. `World::set_tickets` makes their simulation levels part
of the world's activity (`is_entity_ticking`, `is_block_ticking`) and
their loading levels part of what streams. A background world has no
host camera. In an empty level only tickets keep chunks loaded.
`simulation::tick_unattended_world_rules` runs the world part of its tick.

The host's level lives in `Game::world` and `Game::mobs.entities`.
Each other open [level](../src/app/levels.rs) owns its own world,
entities, players, tickets and empty timer. `Game::with_level` swaps
the selected level into those fields so the same code can handle
explosions, mob griefing, villagers, portals and other events everywhere.
The map store and loot sequences belong to the whole game and stay put.

`Game::unattended` means the host is elsewhere. A level can still have
controller, CLI or LAN players. They interact, ride vehicles and receive
events there. A host trip makes the swap permanent, leaving the old
level running in the background. Saving covers all open levels. A LAN
client only runs the level occupied by its player.

v1.12 Track 1 ([record](verification/2026-12-14-v1.12-track-1-players-across-levels.md)):
`Game::with_level` keeps the level it holds aside in `Game::across`
(`src/app/across_levels.rs`) instead of a local, so the commands' view
lends every online player (each with its level in
`commands::Server::player_levels`) and every loaded level, whichever is
swapped in. A command's effects for a player's screen or for a player of
another level wait in `Across::deferred` until the top level, where
every level is in place and every guest is among the peers. Levels the
host isn't in read the host's position only through `Game::host_here`.
The game time and `/schedule` go forward once a tick in the Overworld's
tick (`ServerLevel.tickTime`). The host's level does that work if the
Overworld hasn't opened yet.

### Pack levels and independent players (v1.15)

A [dimension definition](custom-dimensions.md) answers three questions.

- Which level owns this position? Use the exact `Dimension` for player
  locations, tickets, maps, commands, save paths and packets. A host and
  an agent can edit the same coordinates in two different worlds.
- Which terrain makes this column? A sibling generator keeps the seed,
  generation version and root options. Its own `terrain_options` and
  `Dimension::shape()` select the land and biome source.
- What happens here? Read the dimension type's rules. For example a
  portal scales coordinates between types and then clamps them against
  the **destination** level's border. Only the built-in Overworld gets
  its special spawners.

The [catalog](../src/world/custom_dimension/mod.rs) validates the whole
selection before opening a world. A running world has at most 16 extra
levels and 60,000 bytes of resolved definitions. Changing these requires
reopening the world. The immutable handles used in memory belong to
the process. Files and packets use names for custom levels. Separate
storage for references to a missing pack lets a map or compass outlive
that pack without making the level available to a command. The title
screen can validate a proposed selection without allocating handles.

[Level loading](../src/app/levels.rs) and [the command
adapter](../src/app/server_commands.rs) use the same loader. A command
can open a level while the server already borrows the live ones. The
adapter holds newly opened levels in stable slots until the command
returns, then moves them into the game. Tickets and players determine
which columns load. Ticks and selectors visit the three built-in levels
first, then resource keys ordered by path and namespace. A level opened
after its turn waits until the next tick.

Sibling worlds share [one worker pool](../src/workers.rs). Each level
owns its generator and result queue. A queued job carries a weak
reference, so closing a level discards pending work without closing
the queues of its siblings. A save waits for each background level's
region writes before replacing the level file. Any failure reaches the
game's save error even when the host's own level saved successfully.

[Player travel](../src/app/guest_travel.rs) moves a player and their
session from the source into a pending trip, then into the destination
when the ground is ready. Commands, controller input and CLI observations
look up the player's level first. During travel, world interactions wait.
For a [mounted party](../src/app/guest_travel/vehicles.rs), the source
holds the vehicle, passengers and cargo until the destination is ready.
Saving while they wait records the party together at the entrance.
[Sound listeners](../src/app/sound_instances.rs) pair each local view
with the level that owns it. A network guest gets events from that
level's queue. The player can leave the host's view and continue to
hear the world they occupy.

## Code layout

```text
src/
  lib.rs             reusable engine exports (no device dependencies)
  atmosphere.rs      Java 26.3's fog, sky and cloud colours and distances
                     (environment attributes, day timeline, weather layers,
                     fog environments); atmosphere/clouds.rs: the cloud
                     pattern and Java's cell mesh rules
  main.rs            desktop argument parsing, event loop
  launch.rs          times each step of a launch for one log line
  session.rs         actor-owned core state, personal spawn selection
  session/
    consumption.rs   fixed-tick food/drink validation and transactions
    mining.rs        actor-owned progress, validated destruction and outcomes
  content/
    mod.rs           shared plank ingredient tag (including explicit Nether fuel exceptions)
    fuel.rs          first furnace fuel definitions, in Java ticks
    mining.rs        build-embedded ice support tag and bounded state lookup
  survival_items/
    bucket.rs        shared fluid-bucket/bottle execution and client presentation effects
  simulation/
    mod.rs           fixed 20 Hz clock, world/player steps, interpolation
    survival.rs      health, hunger, exhaustion, regeneration (unit tested)
    weather.rs       weather state and precipitation queries
    lighting.rs      reference day/weather brightness supplied to entity rules
  app/
    mod.rs           window, input, fixed game ticks, rendering, damage entry point
    actions.rs       hotbar/mining state and consumption presentation mirror
    recipe_book.rs   Java's recipe book view: tabs, search, filter, pages,
                     ghost recipe, toast, layout and hit testing
    hud.rs           HUD: hotbar, hearts/food/bubbles, containers, death and F3
    pacing.rs        when a menu or a hidden window draws its next frame
    gui/             menu toolkit: screen stack, focus and navigation for mouse,
                     keyboard and controller, sliders, text fields and clipboard,
                     scrolling option lists, confirm and error screens
    menu.rs          pause menu and Open to LAN screen on the toolkit
    options/         Java's Options screen and sub-screens, shared by the title
                     screen and the pause menu
    title/           title screen, Select World, Edit World, Create New World,
                     the newer-version backup prompt, Multiplayer and the
                     update screen, all on the toolkit; the wordmark and
                     default world icon (art.rs)
    world_icon.rs    taking a world's icon.png on its first visit
    settings.rs      options file (per-user data folder: saves/options.txt)
    mods.rs          mods in a world: starting, ticking, lending the game, saving
    weather.rs       rain/snow render geometry
    mobs.rs          mob glue: melee, loot, explosions, entity events, --spawn
    items.rs         dropped items: spawning, pickup, throwing, death drops
    containers.rs    chest screens and shift-click quick moves
    enchanting.rs    enchanting table screen: item and lapis slots, offers
    anvil.rs         anvil input/result rules, level payment and wear
    smithing.rs      smithing table input/result screen and consumption
    farming.rs       hoe tilling, bone meal, trampling farmland
    doors.rs         doors, ladders and gates: placing, opening, breaking
    hand.rs          first-person hand animation: swings, item switches, bob
  mods/              sandboxed WebAssembly mods (docs/mods.md): packages, the
                     runtime, events, stored data; ops/ has the operations,
                     content/ the blocks and items, mobs/ the custom mobs,
                     check.rs --check-mod. The crate mods are written with
                     is a workspace of its own, sdk/ (sdk/README.md)
  inventory.rs       inventory slots, stacking, saved container overflow
  crafting.rs        crafting grids and recipes
  crafting/book/     v0.18 recipe book: Java recipe IDs and categories,
                     unlock criteria, per-player state and saves, placement
  mining.rs          mining speed, harvest rules, tool wear, melee damage
  item.rs            item registry: blocks, materials, food and tools
  enchant.rs         enchantments: Java's definitions, effects, table offers,
                     anvil rules, java.util.Random port
  smithing.rs        diamond-to-Netherite metadata-preserving transforms
  player/            Java player tick: travel, collision, fluids and currents
  physics.rs         shared AABB-vs-block collision, ray-vs-box test
  entity/
    mod.rs           mob list, spawning/despawning rules, events, explosions
    mob.rs           mob kinds, AI, movement and combat state
    projectile.rs    skeleton arrows
    nether.rs        piglins, brutes, hoglins, zoglins, striders: sensing, bartering,
                     anger, zombification, bastion residents, spawn table, saves
    mob/nether_ai.rs their per-tick movement, attacks and strider lava physics
    mob/selector.rs  Java's flagged GoalSelector, for dolphins and turtles
    mob/dolphin.rs   the dolphin's 26.3 goals, item play and treasure search
    mob/turtle.rs    the turtle's travel, go-home, go-to-water and egg goals
    model/nether.rs  their box models
    dragon.rs        the End fight: the dragon's phases, crystals, death, saves
    dragon/gateway.rs End gateways' block entities: age, cooldown, beams
    item.rs          dropped items: physics, merging, despawning, saving
    chunk_storage.rs entities of unloaded chunks: in their region records (in memory without one)
    model.rs         animated box models -> camera-relative box instances and triangles
    model/mob_skins/ v1.14 Java's textured models, one file per kind, and their art
    model/skins/     the runs of the mob atlas those textures are packed in
    model/flying.rs  arrows, tridents, thrown items, rockets, hooks and orbs
    settle.rs        rails, light and other world facts looked up before a view is drawn
    passing.rs       short-lived entities a spectator can look through
  mesh.rs            lighting + greedy meshing (runs on workers)
  workers.rs         thread pool
  bench.rs           headless generation/meshing benchmark
  audio/
    mod.rs           game-side handle, player-state sounds, device setup (cpal)
    sounds.rs        materials, sound ids and synthesis recipes
    mixer.rs         real-time mixer (voices, panning, underwater filter, limiter)
    dsp.rs           RNG, filters, envelopes, fades
    export.rs        --export-sounds WAV dump and stats
  world/
    mod.rs           chunk streaming, edits, heightmaps, raycasting
    lighting.rs      incremental gameplay block light, independent of meshes
    fluid.rs         water and lava flow simulation
    falling.rs       falling sand/gravel and anvils, what they land on
    yielding.rs      what gives way to fluids, buckets and falling blocks
    furnace.rs       furnace contents, smelting and fuel
    chest.rs         chest contents
    growth.rs        random block ticks: which rule each state has, crops, saplings, grass, bone meal
    leaves.rs        which leaves are cut off from their logs, and their decay
    cactus.rs        cactus support, growth and flowers
    bamboo.rs        bamboo growth
    bone_meal.rs     what bone meal grows from grass, moss, spreading plants and the sea bed
    dirt_path.rs     dirt paths under solid blocks
    plant_soils.rs   the soils plants take in a running world
    solid.rs         Java's `BlockState.isSolid`, for cacti and paths
    growth_states.rs leaf, cactus and bamboo states from 32612
    farmland.rs      farmland moisture 0-7, drying, trampling and turning to dirt
    fire.rs          scheduled fire ticks, spread, burnout and random-tick lava ignition
    chunk.rs         chunk storage
    block.rs         block registry
    shape.rs         box shapes of stairs, fences, gates, ladders and doors
    terrain.rs       world generation
    nether.rs        Nether caverns, biome surface rules, shared grid-column cache
    nether_biome.rs  Java's multi-noise Nether biomes, spawn costs
    nether_biome_blocks.rs  crimson/warped/soul blocks (ids 1600..=1793)
    nether_features.rs  huge fungi, vines, deltas, basalt columns (Java ports)
    nether_decoration.rs  per-chunk feature placement across chunk borders
    end.rs           the End: islands, pillars, podium, biomes, chorus, cities
    end/decoration.rs  generation 7's End decoration (Java's small islands,
                     return gateways and chorus on its decoration seed)
    end_islands.rs   Java's End noise router (generation 7's islands)
    nether_flora.rs  nylium, vine growth and Nether bone meal
    fortress.rs      Nether fortress layouts (Java's pieces), painted per chunk
    bastion.rs       bastion remnants: Java pieces (generations 1-2), templates (3)
    nether_fossil.rs Nether fossils in soul sand valleys (generation 3)
    stronghold.rs    stronghold rings and layouts (Java's pieces), painted per chunk
    structure.rs     shared structure-piece frames, chunk painting and chest loot
    jigsaw.rs        structure templates, pools and the jigsaw assembler (jigsaw/*.txt)
    relics.rs        fossils and desert wells, laid out once and clipped per chunk
    trail_ruins.rs   buried trail ruins on jigsaw templates
    loot.rs          Java loot tables (loot_tables.json), LootTable.fill, random sequences
    maps.rs          map items' saved data, MapItem.update, explorer maps
    brewing.rs       brewing stand contents and Java's brewing mixes
    spawner.rs       spawner table, structure spawners and chests on chunk load
    noise.rs         Perlin noise and hashing
    storage.rs       level files, chunks.bin (before 1.0), kept and damaged copies
    region.rs        region files, chunk records and their I/O thread
    chunk_records.rs what an unloading chunk takes to its record and gets back
  render/
    mod.rs           wgpu pipelines, culling, draw submission, screenshots
    arena.rs         pooled GPU storage for chunk quads
    atlas.rs         block and item texture pages, sizes and bindings
    blend.rs         per-view order for translucent terrain and objects
    view.rs          camera transforms and global resource bindings
    sun.rs           cached terrain and dynamic caster depth
    water.rs         reflection-plane selection and mirrored terrain
    horizon.rs       resident columns and streaming fog
    edges.rs         optional depth-aware world silhouettes
    portrait.rs      inventory player render target
    presentation.rs  surface recovery and colour conversion
    submission.rs    draw, pass and upload accounting
    entity.rs        entity pass (boxes as GPU instances, plus one dynamic vertex buffer per frame)
    block_model.rs   free-standing textured blocks (falling sand, dropped items)
    hand.rs          first-person hand and held item (Minecraft's transforms)
    item_sprites.rs  procedural item icons (separate pages from layer 8192)
    ui.rs            HUD geometry: rects, bitmap text, block icons, UI images
    panorama.rs      the title panorama: six faces, spin, blur
    textures.rs      procedural block textures
    shaders/         WGSL
```

## Procedural sound

Every sound is synthesized from noise, damped sinusoids, envelopes and
filters on a background thread, with 2–4 seeded variants each. Nearly all
are rendered on their first use (a block's also when the player first steps
on or hears it), then handed to the mixer. Only what every session needs is
made at startup: the menu click, the player's own steps, digging and hits,
note block notes, discs and the ambient loops (`Bank::lazy`).
Crunchy materials use filtered random-impulse "crackle" with a resonant
body band and a low thump; wood is a few inharmonic damped modes (a hollow
knock); glass breaks with a bright burst and falling tinkles; water is
swept low-passed noise plus rising-pitch bubbles. The mixer runs in the
audio callback: the game sends small commands over a bounded lock-free
channel, and up to 32 voices are resampled, panned and attenuated by
distance relative to the listener, then low-passed underwater and passed
through a peak limiter. With no audio device, the game logs a warning and
runs silently.

## Dependencies

wgpu and winit (graphics and windowing), cpal (audio output), glam (math),
bytemuck, crossbeam-channel, rustc-hash, png, pollster, log and
env_logger. The text font is VoxelCraft's own (`src/font.rs` and
`assets/font/glyphs.txt`, v0.18); `font8x8` was dropped with it. wasmi runs
the code of [mods](mods.md) (v1.13), without its default features.

## Release ID reservations (v0.9–v0.19)

Reserved on 2026-10-20 when `STATE_CAPACITY` rose to 16,384 (BLD-06), so
concurrent content work never collides. Allocate inside your release's range,
record each allocation in the table of the change that uses it, and leave
unused IDs unregistered. A release that outgrows its range takes the next
free block from the unassigned reserve, recorded here.
The ranges are unchanged by the 2026-10-22 renumbering: v0.10 (updates) and
v0.11 (menus and settings) add no states, so each later range kept its
content and took its release's new number.

Before reserving or allocating, print what the build registers
(2026-11-12): `cargo run --release --no-default-features --example id_map`
([source](../examples/id_map.rs)) lists the registered and free block
states, non-block item IDs and block texture layers, and the length of each
append-only ordering with whether saves and LAN carry its names or its
numbers. Range arguments such as `-- states:16000-16383 items:1540-1549`
make the run fail when a range holds a registered ID. It sees one checkout
only: reservations and pending branches are in these tables, and a texture
layer no block face names can still belong to a model, an icon or the HUD.
[`tests/id_map.rs`](../tests/id_map.rs) guards the item list, the texture
count, the potions' item IDs and the encodings the orderings must fit.

| Block states | Release | Use |
| --- | --- | --- |
| 2525–4095 | v0.12 | New building-material families' base states |
| 4096–7679 | v0.9 | Slab types and stair halves, shapes and waterlogged states (BLD-04a/b) |
| 7680–8191 | v0.9 | Door hinges, floor/ceiling buttons and levers, wall grindstones and other mounts (BLD-04c/e) |
| 8192–8703 | v0.9 | Waterlogged states of the other waterloggable families (BLD-04f) |
| 8704–9727 | v0.12 | Sign and banner rotations, waterlogged and hinged forms of new families |
| 9728–10239 | v0.13 | Terrain blocks and states |
| 10240–10751 | v0.14 | Structure blocks and states |
| 10752–11263 | v0.15 | Wildlife and crop states |
| 11264–11775 | v0.16 | Deep dark and trial chamber states |
| 11776–12287 | v0.17 | Village workstation and raid states |
| 12288–12799 | v0.18 | End and Wither states |
| 12800–14335 | v0.19 | Redstone and automation states |
| 14336–14591 | v0.15 | Copper golem statue states (2026-11-05 reservation) |
| 14592–15487 | v0.15 | Creaking, sniffer, ocean ruin and spare states (2026-11-05 reservation) |
| 15488–15999 | v0.16 | Trial chamber, weapon and spare states (2026-11-06 reservation) |
| 16000–16383 | v0.16 | Cinnabar and sulfur ([v0.16 tracks](#v016-the-end-and-the-wither-track-reservations), 2026-11-20) |
| 16384–32767 | v0.12 and later | Added by the 32,768 raise (2026-10-25); see the v0.12 tracks below |

### v0.12 track reservations

Reserved on 2026-10-25 when `STATE_CAPACITY` rose to 32,768, so the
[v0.12 tracks](delivery-records.md#v012-scope-building-materials) can run in
parallel. Each track allocates only inside its own rows. v0.12's older
ranges (2525–4095 and 8704–9727) are kept for the integrator and the data
pass; a track that outgrows its range asks for a block of them, or of the
reserve, and records it here.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 16384–20479 | 1080–1099 | 1776–1999 | 1. Wood (BLD-01a, BLD-04) |
| 20480–22527 | 1100–1109 | 2000–2127 | 2. Stone and minerals (BLD-01b) |
| 22528–24575 | 1110–1129 | 2128–2383 | 3. Copper (BLD-01c); v0.15's waxed forms are not in this range |
| 24576–28671 | 1130–1159 | 2384–2575 | 4. Colour (BLD-01d) |
| 28672–29695 | 1160–1189 | 2576–2767 | 5. Utilities and special blocks (BLD-05b, BLD-02b, ENV-04) |
| — | 1190–1199 | — | 6. Data pass (reference fuel items) |
| 29696–32767 | 1200–1299 | 2768–4095 | Unassigned reserve for v0.13 and later |

### v0.13 track reservations

Reserved on 2026-10-30 for the [v0.13 tracks](delivery-records.md#v013-scope-terrain).
The deep-dark blocks take the start of v0.16's range (deep dark and trial
chambers), since v0.13 generates them; v0.16 keeps 11520–11775.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | — | 2. Density terrain (no new blocks expected) |
| 9728–9983, 11264–11519 | 1200–1219 | 2768–2831 | 3. Underground: glow lichen, springs, ores, deep dark and sculk |
| 9984–10111 | 1220–1229 | 2832–2863 | 4. Giant trees and biome features |
| 10112–10239 | 1230–1239 | 2864–2895 | 5. Bubble columns, fire, offhand and shields |

v0.13 allocations (2026-10-30):

| Block states | Meaning | Record |
| --- | --- | --- |
| 9728–9855 | Glow lichen: `9728 + 64*wet + faces`, faces 1–63 in `Direction` bit order; 9728 and 9792 unregistered | [v0.13 underground](verification/2026-10-30-v0.13-underground.md) |
| 9856–9983 | Sculk vein, same layout; 9856 and 9920 unregistered | [v0.13 underground](verification/2026-10-30-v0.13-underground.md) |
| 11264–11266 | Sculk; sculk catalyst bloom false, true | [v0.13 underground](verification/2026-10-30-v0.13-underground.md) |
| 11268–11274 | Sculk sensor: `11268 + 4*wet + phase` (inactive, active, cooldown); 11271 unregistered | [v0.13 underground](verification/2026-10-30-v0.13-underground.md) |
| 11276–11283 | Sculk shrieker: `11276 + 4*wet + 2*shrieking + can_summon`; 11284–11519 free | [v0.13 underground](verification/2026-10-30-v0.13-underground.md) |
| 9984–9987 | Leaf litter, 1–4 segments | [v0.13 trees](verification/2026-10-30-v0.13-trees.md) |
| 10000–10003 | Wildflowers, 1–4 flowers | [v0.13 trees](verification/2026-10-30-v0.13-trees.md) |
| 10004–10009 | Bush, firefly bush, short dry grass, tall dry grass and its old upper half (made by generation and held in old saves, air once a chunk is loaded, since v1.14), cactus flower; 9988–9999 and 10010–10111 free | [v0.13 trees](verification/2026-10-30-v0.13-trees.md) |
| 10112, 10113 | Bubble column up (soul sand), down (magma); 10114–10239 free | [v0.13 carried](verification/2026-10-30-v0.13-carried.md) |
| (items) 1230, 1231 | Shield, totem of undying; items 1200–1229 and 1232–1239 unused | [v0.13 carried](verification/2026-10-30-v0.13-carried.md) |
| (texture layers) | Underground 2768–2784 (`cave_blocks::TEX`), plants 2832–2845 (`biome_plants::TEX`), bubbles 2864–2865 (`tex::BUBBLE_BASE`); the rest of each track's layers unused | the track records |

Texture layers, unlike state and item IDs, are never saved, so the
integrator may pack each track's layers together when merging; define a
track's layers as offsets from one base constant so that is a one-line
change. Block items still use `Item::from_block`; the item rows are for
items that place no block state (item frames, paintings, armor stands and
the like).

Allocations so far:

| Block states | Meaning | Record |
| --- | --- | --- |
| 4096–7059 | Stairs states beyond bottom, straight and dry: 76 per family in `slab_stair_states::FAMILIES` order | [slabs and stairs](verification/2026-10-20-slabs-stairs.md) |
| 7060–7215 | Slab states beyond bottom and dry: bottom wet, top dry, top wet, double, per family | [slabs and stairs](verification/2026-10-20-slabs-stairs.md) |
| 7680–7691 | Lever mounts 6–11 (floor and ceiling facing north, east, west), off then on | [doors and mounts](verification/2026-10-20-doors-mounts.md) |
| 7696–7767 | Button mounts 6–11 for stone, oak, crimson, warped, pale oak and bamboo | [doors and mounts](verification/2026-10-20-doors-mounts.md) |
| 7800–7903 | Right-hinge lower doors: oak, iron, then the 11 wood doors | [doors and mounts](verification/2026-10-20-doors-mounts.md) |
| 7904–7911 | Wall and ceiling grindstones | [doors and mounts](verification/2026-10-20-doors-mounts.md) |
| 7920–7927 | Lantern and soul lantern: standing or hanging, dry or wet | [doors and mounts](verification/2026-10-20-doors-mounts.md) |
| 8000–8039 | Stored wall UP=false, dry then wet, per `wall_states::FAMILIES`; existing wall IDs (including their wet partners) mean UP=true (owner-approved 2026-10-21); 8040–8127 remain reserved/unregistered | [wall posts and powered doors](verification/2026-10-21-wall-posts-powered-doors.md) |
| 8128 (8129–8143 reserved, unused) | Honey block; explicit block item 1072 and honey bottle item 1073; base texture maximum L=1762, honey side/top/bottom layers 1771–1773 (L+9..L+11), 1774 (L+12) reserved unused | [honey](verification/2026-10-21-honey-block.md) |
| 7936–7967 | Scaffolding: `7936 + distance + 8*bottom + 16*waterlogged`, distance 0–7; default 7943 | [scaffolding and powder snow](verification/2026-10-21-scaffolding-powder-snow.md) |
| 7968 | Powder snow; 7969–7999 remain unused in this task's reservation | [scaffolding and powder snow](verification/2026-10-21-scaffolding-powder-snow.md) |
| 8192–8476 | Waterlogged partners of 285 existing states (fences, bars, panes, walls, chains, trapdoors, rails, ladders, chests, leaves, amethyst, dripstone, dripleaves, roots, propagules, dead coral) and dry partners of sea pickles and live coral, in `waterlog::RUNS` order; append runs only at the end | [waterlogging](verification/2026-10-20-waterlogging.md) |
| 16384–16403 | Wood track: X then Z axis of oak, spruce, birch, jungle, acacia, dark oak, mangrove, cherry and pale oak logs and the bamboo block (`wood::LOGS`); the existing log ids mean Y | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 16416–16496 | Wood track: wood, stripped log and stripped wood per overworld wood, Y/X/Z: `16416 + 9*wood + 3*kind + axis` | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 16497–16499 | Wood track: block of stripped bamboo, Y/X/Z | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 16512–17023 | Wood track: trapdoors, buttons and plates of spruce, birch, jungle, acacia, dark oak, mangrove, cherry and polished blackstone, 64 per family (`wood::switches`; polished blackstone leaves its trapdoor slots unregistered) | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 17024–18559 | Wood track: standing, wall, hanging and wall hanging signs, 128 per wood (112 used; `wood::signs`) | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 18560–19327 | Wood track: shelves, 64 per wood (`wood::shelves`) | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 19328–19583 | Wood track: chiseled bookshelf, `19328 + 64*facing + slots`; 19584–20479 remain unused in the track's reservation | [v0.12 wood](verification/2026-10-25-v0.12-wood.md) |
| 20480–20511 | v0.12 stone and minerals full blocks (29 in `stone_blocks` order), then the quartz pillar's Y, X and Z axes; texture layers 2000–2035 (`stone_blocks::t`, offsets from `t::TEX`) | [stone and minerals](verification/2026-10-25-v0.12-stone.md) |
| 20512–21471 | Stairs for 12 v0.12 families, 80 states each (`slab_stair_states` local order, local 0 is the item); `slab_stair_states` families 39–50 | [stone and minerals](verification/2026-10-25-v0.12-stone.md) |
| 21472–21541 | Slabs for those 12 families plus cut and cut red sandstone, 5 states each: bottom, bottom wet, top, top wet, double; families 39–52 | [stone and minerals](verification/2026-10-25-v0.12-stone.md) |
| 21552–21595 | 11 v0.12 walls, 4 states each: UP, UP wet, no UP, no UP wet (`wall_states` families 20–30); 21542–21551 and 21596–22527 stay unused; items 1100–1109 unused | [stone and minerals](verification/2026-10-25-v0.12-stone.md) |
| 22528–23372 (23373–24575 reserved, unused) | v0.12 copper (BLD-01c), `world::copper`: per family, `stride` ids per oxidation stage (unaffected, exposed, weathered, oxidized) from its origin: block 22528 (stride 1; 22528 unused, the unaffected block stays 231), cut 22532, chiseled 22536, grate 22540 (2), bulb 22548 (4), stairs 22564 (80; `slab_stair_states` families 53–56), slab 22884 (5), door 22904 (24), trapdoor 23000 (32), bars 23128 (2), chain 23136 (6), lantern 23160 (4), chest 23176 (24: `type*8 + wet*4 + facing`, all registered since double chests, 2026-10-28), lightning rod 23272 (24 per stage; all registered since v0.15 track 1, including the 12 powered states per stage), torch 23368–23372 (standing, then wall facing south, north, east, west). No item IDs (all are block items). Texture layers 2128–2200: 18 per stage from 2128, then the torch | [copper](verification/2026-10-25-v0.12-copper.md) |
| 24576–27135 | v0.12 wool then concrete stairs, 16 colours each in `DyeColor` order, 80 states per family (`slab_stair_states` local order, local 0 is the item); `slab_stair_states` families 57–88 (the family field widened from 6 to 7 bits in memory only) | [colour](verification/2026-10-25-v0.12-colour.md) |
| 27136–27295 | Slabs for those 32 families, 5 states each: bottom, bottom wet, top, top wet, double | [colour](verification/2026-10-25-v0.12-colour.md) |
| 27296–27567 | Candles, plain then the 16 dyes, 16 states each: `(candles - 1) * 4 + lit * 2 + wet` | [colour](verification/2026-10-25-v0.12-colour.md) |
| 27568–27601 | Candle cakes, plain then the 16 dyes: unlit, lit; 27602–27615 stay unused | [colour](verification/2026-10-25-v0.12-colour.md) |
| 27616–27935 | Standing banners (16 rotations per colour), then wall banners (4 facings per colour, `Facing::ALL` order) | [colour](verification/2026-10-25-v0.12-colour.md) |
| 27936–27943 | Straw bed: foot then head, 4 facings each; 27944–28671 stay unused. Items 1130–1145 are the 16 cushions (1146–1159 unused); texture layers 2384–2456 (`colour_blocks::tex`, offsets from `tex::TEX`; 2457–2575 unused) | [colour](verification/2026-10-25-v0.12-colour.md) |
| 28672–28679 | Cauldrons: empty, water levels 1–3, lava, powder snow levels 1–3 (`utilities` module) | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28680–28713 | Flower pot, then 33 potted plants in `utilities::POTTED` order; 28714–28720 free for later potted plants | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28721–28726 | Lodestone; respawn anchor charges 0–4; 28727 unused | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28728–28791 | Campfires: `28728 + soul*32 + wet*16 + signal*8 + unlit*4 + facing` (north, east, south, west) | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28792–28871 | Coral wall fans: `28792 + dead*40 + colour*8 + dry*4 + facing` | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28872–28879 | Ender chests: `28872 + wet*4 + facing` | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28880–28903 | Trapped chests: `28880 + wet*12 + type*4 + facing` (type single, left, right; all registered since double chests, 2026-10-28) | [utilities](verification/2026-10-25-v0.12-utilities.md), [double chests](verification/2026-10-28-v0.12-double-chests.md) |
| 28904–28919 | Decorated pots: `28904 + wet*8 + cracked*4 + facing` | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28920–28951 | Big dripleaf `facing` and `tilt`: `28920 + wet*16 + tilt*4 + facing`; north with no tilt stays 1950 and its wet partner, so 28920 and 28936 are unregistered | [utilities](verification/2026-10-25-v0.12-utilities.md) |
| 28952–28967 | The plain chest's double halves: `28952 + wet*8 + (type - 1)*4 + facing` (left, right; north, east, south, west; `double_chest::PLAIN_DOUBLE`); the single chest stays 53–56 and its wet partners; 28968–29695 unused | [double chests](verification/2026-10-28-v0.12-double-chests.md) |
| (items) 1160–1163 | Item frame, glow item frame, painting, armor stand (`Item::ITEM_FRAME`…); 1164–1189 unused. Texture layers 2576–2685 (`utilities::t`, offsets from `utilities::TEX`); 2686–2727 the double chest halves' faces (`double_chest::tex`, 2026-10-28); 2728–2767 unused | [utilities](verification/2026-10-25-v0.12-utilities.md) |

Wood track textures use layers **1776–1984** as offsets from
`wood::tex::BASE` (stripped log sides and ends, quarter-turned log sides,
seven trapdoors, sign and hanging sign item sprites, shelf bodies and
fronts, and the chiseled bookshelf's top, side and 64 fronts); 1985–1999
stay unused. The track uses no item ids (1080–1099 stay unused): signs, hanging signs, shelves and
the chiseled bookshelf are block items (`Item::from_block`).

PLY-02c items: **1070 scaffolding**, **1071 powder snow bucket**. Scaffolding
uses its reserved item ID rather than `BLOCK_ITEM_BASE + state`. Powder snow
has no block item; pick-block returns its bucket. The original highest texture
layer at base `d17fb37` is **L = 1762** (soul lantern). This task allocates
**1763–1767**: scaffold top, scaffold side, powder snow, frozen full heart,
frozen half heart. **1768–1770** (L+6..L+8) stay unused; the other task owns
L+9..L+12. Textures are original procedural pixels.

### v0.14 track reservations

Reserved on 2026-11-03 for the [v0.14 tracks](roadmap.md#v014-scope-structures),
inside v0.14's state range 10240–10751. Items continue after v0.13's, and
texture layers after the bubble columns (2864–2895).

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | — | 1–3. Generation 3, the jigsaw engine and villages (no new blocks) |
| 10240–10367 | 1240–1244 | 2896–2911 | 4. Outposts and bastions on templates |
| 10368–10495 | 1245–1249 | 2912–2927 | 5a. Ruined portals and buried treasure |
| 10496–10623 | 1250–1254 | 2928–2943 | 5b. Fossils, Nether fossils, desert wells and trail ruins |
| 10624–10751 | 1255–1269 | 2944–2959 | 6. Maps, explorer maps and loot random sequences |

Track 5 was split in two on 2026-11-03 so four agents can run at once;
items 1255–1259 moved from track 5 to track 6, which needs an item for
each 26.3 explorer map type.

Used so far: tracks 4 and 5b allocated nothing. Track 6 used items
1255–1265 (map, filled map and the nine explorer maps) and texture
layers 2944–2959 (item sprites, the map colour palette and four
destination icons); 1266–1269 and
its block states stay free. Track 6 also appended enchantment save
indices 33–39 after Quick Charge (32): Loyalty, Impaling, Riptide,
Channeling, Density, Breach and Lunge, as book and loot metadata for
weapons the game doesn't have yet. They fit the `u128` three-bit
encoding (120 of 128 bits)
([maps record](verification/2026-11-03-v0.14-maps.md#allocations)).

### v0.15 track reservations

Reserved on 2026-11-04 for the [v0.15 tracks](roadmap.md#v015-scope-wildlife).
Block states use v0.15's range 10752–11263, plus the start of the
unassigned reserve for the waxed copper blocks, which mirror the
unwaxed copper layout (22528–23372). Items continue after v0.14's.
Texture layers start at 2960, after v0.14's map sprites.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 10752–10815 | 1270–1279 | 2960–2991 | 1. Lightning and undead mounts |
| 10816–11007, 29696–30719 | 1280–1299 | 2992–3135 | 2. Crops, bees and waxing |
| 11008–11135 | 1300–1329 | 3136–3263 | 3. Passive mobs |
| 11136–11199 | 1330–1349 | 3264–3295 | 4. Hostiles and tipped arrows |
| 11200–11263 | 1350–1359 | 3296–3327 | Integrator spare |

Track 3 allocations (2026-11-04, passive-mobs): item **1300** is suspicious
stew, **1301** the tadpole bucket, **1302** armadillo scute, **1303** brush
(armadillo use only) and **1304** wolf armor. State **11008** is frogspawn;
**11009–11011**, **11012–11014**, **11015–11017** are respectively ochre,
verdant and pearlescent froglight, each with axis order Y, X, Z. Procedural
block layers **3136–3145** contain frogspawn and three layers per froglight
(side, end, rotated side). States 11018–11135, items 1305–1329 and layers
3146–3263 remain reserved and unregistered. Original entity cuboids use the
procedural entity shader. Stew reuses the mushroom-stew icon; the tadpole
bucket appends an original item sprite. Saturation appends to the dynamic
effect-icon array. `Mooshroom`, `Bat`, `Frog`, `Tadpole`, `PolarBear`, `Panda`, `Armadillo`,
`Ocelot` append after the other tracks' kinds (after `Phantom`) in that order, saved as `mooshroom`, `bat`,
`frog`, `tadpole`, `polar_bear`, `panda`, `armadillo`, `ocelot`. Stew effect
codes 1–11 in `Stack::entity_data` and `mooshroom.stew` remain stable;
tadpole buckets use an item-specific age/health/age-lock bit payload.
Polar bear anger uses the existing saved simulation tick counter and stable
player/mob references. Its standing client selection box is distinct from
the ordinary server collision box; transient pose values replicate in look
snapshots. `forgive_dead_players` and `universal_anger` are Partial, with
polar-bear coverage. No identifiers are allocated for these hooks.
Wolf armor stores a dyed-colour flag at bit 24 and RGB in the lower 24
bits of its item-specific stack data. The complete equipped stack persists
and replicates; armadillo shell state, danger memory and scute timer save.
The brush, scute and armor append original dynamic item sprites; no
additional block layers or states are allocated.
Panda main/hidden genes save by Java names, and held food uses the existing
animal stack component; action poses replicate but restart on load.
Ocelot trust saves/replicates as a Boolean; its 2,400-tick loaded lifetime
restarts on load as Java tickCount does. Ocelots use the creature category
while remaining in the pinned jungle monster spawn lists.
CatSpawner adds no IDs. Cat appearance code zero retains the old all-black
coat; 1–10 use the remaining named variants, with the existing animal
component carrying save/replication/inheritance. The spawner countdown is
transient, as in Java; hut resident markers use the existing saved structure
set, with migration for earlier partial hut cat markers.
Frogspawn hatch timers reuse the saved scheduled-block tick queue. Detail
mesh coordinate code 31 encodes frogspawn's fractional 1.5/16 height;
ordinary integer coordinates and the quad format are unchanged. See
[track evidence](verification/2026-11-04-v0.15-passive-mobs.md).

New `MobKind` variants append after `Camel`; mob kinds are saved by name,
but `MobKind::ALL` order is the LAN index, so the integrator appends the
tracks' kinds in merge order: tracks 1, 2, 4, then 3 (`SkeletonHorse`,
`ZombieHorse`, `Bee`, `Stray`, `Bogged`, `Phantom`, then track 3's eight).
Each track records what it used here.

Track 1 allocation (2026-11-04, implemented/unverified): no new states,
items or texture layers from its reserved ranges. Registered the 48 previously
reserved copper powered-rod states 23284–23295, 23308–23319, 23332–23343 and
23356–23367, without changing the copper encoding. Appended MobKinds
`SkeletonHorse` / `ZombieHorse`, saved as `skeleton_horse` / `zombie_horse`.
Procedural entity geometry and synthesized thunder need no texture IDs.
See [track evidence and gaps](verification/2026-11-04-v0.15-lightning.md).

Track 2 crop slice (2026-11-04, implemented, unverified):
`world::crops` uses 10816–10823 for melon stem ages 0–7, 10824–10827
for its attached facings (`Facing::ALL`: S, N, E, W), 10828–10835 for
pumpkin stem ages 0–7, 10836–10839 for its attached facings, and
10840–10843 for beetroot ages 0–3. Item 1280 is beetroot soup; pumpkin
seeds (680), beetroot (682), melon seeds (1016), beetroot seeds (1017),
melon slices (283) and honey bottle (1073) retain their existing IDs.
Original crop textures use 2992–3007, offsets from `crops::t::BASE`:
eight stem ages, four attached silhouettes and four beetroot ages.
That initial slice appended no MobKinds. The continuation below allocates
bee and waxed content from the same reservation; see [track evidence](verification/2026-11-04-v0.15-crops-bees.md).

Track 2 bee continuation: 10844–10867 bee nest, 10868–10891 beehive
(`honey_level * 4 + facing`, S/N/E/W), 10892 honeycomb block. Item 1281
is honeycomb. Original hive/nest/comb layers 3008–3016 are offsets from
`bees::t::BASE`; the original bee model uses procedural entity colours,
and its original voice appends `Voice::Bee`. `MobKind::Bee` appends after
Camel (LAN index 54 in this track, subject to integration order). Hive
occupants use normal saved bee payloads in dimension property `beehives`;
Silk Touch items append an optional hex-encoded component to inventory
strings. Immutable item payloads are interned, keeping `Stack` Copy and
its optional hive component pointer-sized. They live until process exit.
States 10893–11007, items 1282–1299 and layers 3017–3135 remain unused.
The waxed copper allocation follows below.

Track 2 waxed copper continuation (implemented, unverified):
`copper::WAXED_FIRST = 29696`, with the same family/stage/local offsets as
22528–23367 (the unwaxed torch has no waxed form). The unaffected block
of copper retains 231 and maps to 29696. The mirror ends at 30536 exclusive:
840 registered states, including the 48 powered-rod locals that track 1
registered in the unwaxed layout. Remaining 30536–30719 stay unused. Stair/slab
families 89–92 append after the existing colours; no earlier family or
saved ID changes. All 56 default block items reuse their unwaxed textures;
no additional item IDs, layers or MobKinds. Sign waxing uses the existing
saved sign `waxed` flag. See [track evidence](verification/2026-11-04-v0.15-crops-bees.md).

The plain candle recipe adds no IDs or layers; it uses the existing plain
candle (27296), string and honeycomb.

Track 4 allocation (2026-11-04, implemented, unverified): **1330**
`tipped_arrow`, **1332** `lingering_potion`, **1333** `dragon_breath`.
Existing **1020** `phantom_membrane` is retained. Appended MobKinds are
`Stray`, `Bogged`, `Phantom`. No block states or reserved texture layers
consumed (models use procedural vertex colour/noise). Item 1331, 1334–1349,
block states 11136–11199 and layers 3264–3295 remain reserved, unused.
See [hostiles evidence](verification/2026-11-04-v0.15-hostiles.md).

### v0.15 copper golem reservations

Reserved on 2026-11-05 for the owner-approved
[copper golem slice](roadmap.md#v015-scope-wildlife), after inspecting main
and the retained track reservations. These are new allocations, not reuse
of unused slots belonging to previous tracks.

| Block states | Item IDs | Texture layers | Use |
| --- | --- | --- | --- |
| 14336–14591 | 1360–1367 reserved, unused | 3328–3339 used; 3340–3359 reserved | Copper golem statues: four oxidation stages, waxed/unwaxed, facing, pose and waterlogging; original block art |

Statues use block items; the separate item slots stay unregistered unless
the reference requires another item. `MobKind::CopperGolem` appends after
`Ocelot` in both the enum and `MobKind::ALL`; existing LAN indices and
saved names remain unchanged. Original mob models use the existing entity
mesh path. New sound enum members, if needed, append without reordering.
The mob implementation owns entity behavior, transport, state, model and
sound; the statue implementation owns block state registration, geometry,
recipes, loot and block-level oxidation. The integrator owns construction,
player interactions and the mob/statue transition with its persistence.
No other new identifiers are authorized by this reservation.

Implemented 2026-11-05: state encoding is
`14336 + (((waxed*4 + stage)*4 + pose)*2 + waterlogged)*4 + facing`,
using existing copper stage and `Facing::ALL` orders. Poses are standing,
sitting, running and star. Statue items store the pose ordinal in their
family-specific `Stack.entity_data`; `Stack.name` stores the custom name.
Sparse named statue block entities use the per-dimension `copper_golem_statues`
level property; absent old-save properties remain empty. All existing block,
item and mob identifiers retain their meanings; CopperGolem's LAN index is 68.
Mob cargo and antenna preserve complete stacks in the existing entity save
and replica envelopes. Weather deadlines read the saved global simulation age
already carried by `MapStorage.game_ticks`, which travels across dimensions
and is independent of the day clock. Container search uses a bounded BTree
position index and transient identities that change on replacement.
See the [integration evidence](verification/2026-11-05-v0.15-copper-golems.md).

### v0.15 final slice reservations

Reserved on 2026-11-05 for the [creaking, allay, sniffer and ocean ruin
tracks](roadmap.md#v015-scope-wildlife), from the start of the unassigned
state reserve (after the copper golem statues), the items after the copper
golem's reserved 1360–1367, and the texture layers after its reserved
3340–3359. Unused IDs stay unregistered and keep their track.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 14592–15103 | 1368–1379 | 3360–3423 | A. Creaking, resin and eyeblossoms |
| — | 1380–1384 | 3424–3439 | B. Allays |
| 15104–15231 | 1385–1394 | 3440–3503 | C. Sniffers, torchflowers and pitcher plants |
| 15232–15359 | 1395–1414 | 3504–3567 | D. Ocean ruins, suspicious sand and gravel, sherds |
| 15360–15487 | 1415–1419 | 3568–3599 | Integrator spare |

Track D allocation (2026-11-05, implemented, unverified): suspicious sand
15232–15235 and gravel 15236–15239 encode dusted 0–3. Item IDs 1395–1401
are angler, shelter, snort, blade, explorer, mourner and plenty pottery
sherds. Original sediment layers 3504–3511 are offsets from
`archaeology::t::BASE`; seven sherd icons append to the separate item atlas.
No MobKind is allocated. States 15240–15359, items 1402–1414 and layers
3512–3567 remain reserved, unused. The dimension `archaeology` property
stores brushable loot/progress. Track C's egg is resolved by Java name,
without assuming its item ID. See [Track D evidence](verification/2026-11-05-v0.15-ocean-ruins.md).


New `MobKind`s append after `CopperGolem` in the order Creaking, Allay,
Sniffer, taking LAN indices 69, 70 and 71; existing names and indices
keep their meanings. The unassigned reserve becomes 15488–16383.

Track A allocation (2026-11-05/06, implemented, unverified):

| Block states | Meaning |
| --- | --- |
| 14592–14609 | Creaking heart: `14592 + 6*axis + 2*activity + natural`; axes Y/X/Z, activities uprooted/dormant/awake |
| 14657–14719, 14721–14783 | Resin clump: `14656 + 64*waterlogged + faces`, faces 1–63 in `cave_blocks::DIRS` order; zero-face slots 14656/14720 stay unregistered |
| 14784–14786 | Resin block, resin bricks, chiseled resin bricks |
| 14792–14871 | Resin brick stairs: 80 states in the standard `slab_stair_states` local order |
| 14872–14876 | Resin brick slab: bottom dry/wet, top dry/wet, double |
| 14880–14883 | Resin brick wall: UP dry/wet, no-UP dry/wet; sides inferred as for existing walls |
| 14888–14889 | Open eyeblossom, closed eyeblossom (`world::eyeblossom`) |
| 14890–14891 | Potted open eyeblossom, potted closed eyeblossom |

Item **1368** is the resin brick. Original procedural block layers
**3360–3376**, offsets from `world::creaking::TEX`, contain three layers
per heart activity (side, end, turned side), resin clump, resin block,
resin bricks and chiseled resin bricks (3360–3372), then the open and closed
eyeblossoms and their two potted sides (3373–3376, `world::eyeblossom::TEX`). All remaining Track A IDs stay
reserved and unregistered. `MobKind::Creaking` appends at LAN index **69**,
saved as `creaking`; its component stores the heart position and animation
state, and the dimension's `creaking_hearts` property stores protector UIDs.
Unloaded hearts remain saved but only the loaded active set ticks.
See [Track A evidence and unfinished work](verification/2026-11-05-v0.15-creaking.md).

Track B allocation (2026-11-05, implemented, unverified): `MobKind::Allay`,
save/command name `allay`, LAN index **70** (69 stays reserved for Creaking).
No block states or items are allocated: allays use existing stacks and
amethyst shards. Layers 3424–3439 remain unused/reserved; the original
cuboid skin and wings use the existing entity shader's procedural per-texel
colour/noise material, and the held item uses its existing icon/block layer.
The new state/AI lives in `entity/allay.rs`, model in `entity/model/allay.rs`
and shared actor use in `session/allay.rs`. Two generation-3 cage resident
markers use existing structure-population persistence. See the
[allay record](verification/2026-11-05-v0.15-allays.md).

Track C allocation (2026-11-05, implemented, unverified):

| States / IDs | Meaning |
| --- | --- |
| 15104–15105 | Torchflower crop ages 0–1 |
| 15106, 15107 | Torchflower, potted torchflower |
| 15108–15117 | Pitcher crop: `15108 + age + 5*upper`, all ten Java states |
| 15118–15119 | Pitcher plant lower, upper |
| 15120–15122 | Sniffer egg hatch levels 0–2 |
| Items 1385–1386 | Torchflower seeds, pitcher pod |
| Block item 47888 | `Item::SNIFFER_EGG = Item::from_block(sniffer_egg::EGG)`; Track D resolves `archaeology/ocean_ruin_warm` through this constant |
| Layers 3440–3458 | Original crops/plants (16), egg cracks (3); offsets from `sniffer_plants::t::BASE` |
| MobKind `Sniffer` | Saved Java id `sniffer`, LAN 71; explicit wire mapping preserves 69–70 for the other tracks before integration |

15123–15231, 1387–1394 and 3459–3503 stay reserved and unregistered.
Sniffer activity, its loot-emitted latch, cooldown and up to 21
(dimension, position) explored memories save in the mob's `sniffer` object.
Eggs use the existing saved scheduled-tick queue; crops need no block entity.
See [Track C evidence](verification/2026-11-05-v0.15-sniffers.md), including
remaining navigation/presentation differences and checks.

### v0.16 track reservations

Reserved on 2026-11-06 for the [v0.16 tracks](roadmap.md#v016-scope-deep-dark-and-trials):
v0.16's own remaining states 11520–11775 (v0.13 used 11264–11283 for sculk;
11284–11519 stay with the v0.13 underground track), then the start of the
unassigned reserve, the items after v0.15's integrator spare 1415–1419 and
the texture layers after its 3568–3599. Unused IDs stay unregistered and
keep their track. The unassigned state reserve becomes 16000–16383.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 11520–11647 | 1420–1429 | 3600–3663 | A. Sculk and the warden |
| 11648–11775 | 1430–1469 | 3664–3759 | B. Ancient cities, loot and music |
| 15488–15743 | 1470–1494 | 3760–3855 | C. Trial chambers |
| 15744–15807 | 1495–1529 | 3856–3951 | D. Weapons |
| 15808–15999 | 1530–1549 | 3952–4031 | Integrator spare |

New `MobKind`s append after `Sniffer` in the order Warden (Track A, LAN
index 72), Breeze (Track C, 73); existing names and indices keep their
meanings. New `Enchantment`s append after `Lunge` in the order SwiftSneak
(Track B, save bit 40), WindBurst (Track D, 41). Each track records its
allocations below; projectile kinds, sound lists, icons and other append-only
orderings are reconciled by the integrator in the order A, B, C, D.

Track A allocation (2026-11-06, implemented, unverified): the calibrated
sculk sensor uses states **11520–11543** (`11520 + 12 * wet + 3 * facing +
phase`, `world::cave_blocks::calibrated_sensor`) and texture layers
**3600–3605** (`cave_blocks::ct`); 11544–11647, items 1420–1429 and layers
3606–3663 stay unused with the track. `MobKind::Warden` is LAN index **72**
(`warden`). Appended orderings: `Effect::Darkness` after `Saturation`
(saved by its Java id), `Sound::Warden` and `Sound::Sculk` after the
sniffer cues, the dimension key `sculk` and the player field
`warden_spawn_tracker`. Listener block entities (sensor power and last
frequency, shrieker warning level, catalyst cursors, vibration listeners)
live in `world::sculk`; game events in `world::vibration`
([record](verification/2026-11-06-v0.16-sculk-warden.md)).
**Track D allocation** (2026-11-06, [record](verification/2026-11-06-v0.16-weapons.md)):

| Kind | Used | Meaning |
| --- | --- | --- |
| Block states | 15744–15745 | Heavy core, dry and waterlogged (`world::heavy_core`) |
| Items | 1495, 1496 | Trident, mace (`crate::weapons`) |
| Items | 1497–1503 | Wooden, stone, copper, iron, golden, diamond, netherite spear |
| Texture layers | 3856–3858 | Heavy core top, side, bottom |
| Enchantment bit | 41 | `WindBurst` (explicit discriminant; bit 40 kept for Swift Sneak) |

States 15746–15807, items 1504–1529 and layers 3859–3951 stay unregistered.
The heavy core's item is block item `0x8000 + 15744`. Item icons append at
`passive_icon_base() + 19..=27`; `Sound::Weapon`, `MobSound::Weapon`, the
`tridents` entity property and `Mob.weapon` (saved as `main_hand`) are new
append-only orderings and keys for the integrator to sequence.
Track B allocation (2026-11-06, implemented, unverified;
[record](verification/2026-11-06-v0.16-ancient-cities.md)):

| Kind | Used | Meaning |
| --- | --- | --- |
| Block states | 11648, 11649 | jukebox, `has_record` false/true (`world::jukebox`) |
| Block states | 11650 | reinforced deepslate; 11651–11775 stay reserved, unregistered |
| Items | 1430, 1431, 1432 | echo shard, recovery compass, disc fragment 5 |
| Items | 1433–1454 | music discs in Java `Items` order: 13, cat, blocks, bounce, chirp, creator, creator_music_box, far, lava_chicken, mall, mellohi, stal, strad, ward, 11, wait, otherside, relic, 5, pigstep, precipice, tears; 1455–1469 stay reserved |
| Texture layers | 3664–3668 | jukebox side/top, reinforced deepslate side/top/bottom; 3669–3759 stay reserved |
| Enchantment | save bit 40 | `Enchantment::SwiftSneak` |
| Item icons | `passive_icon_base() + 19..+44` | the 25 track B items, after resin brick |
| Animated icons | after the clock frames | 32 recovery compass needle frames (`RECOVERY_FRAMES`); effect icons follow them |

No `MobKind`, LAN index or projectile kind. New `Feature::AncientCityChest`,
`Used::Jukebox`, the `jukeboxes` dimension save key and the player
`last_death` save key (`agents` profiles carry it too).
Track C allocation (2026-11-06, implemented, unverified):

| States / IDs | Meaning |
| --- | --- |
| 15488–15499 | Trial spawner: `15488 + trial_spawner_state + 6*ominous`, Java's state order (inactive, waiting for players, active, waiting for reward ejection, ejecting reward, cooldown) |
| 15504–15535 | Vault: `15504 + facing + 4*vault_state + 16*ominous`, facing in `Facing` order (south, north, east, west), states inactive, active, unlocking, ejecting |
| Items 1470–1473 | Trial key, ominous trial key, breeze rod, wind charge |
| Items 1474–1478 | Ominous bottle, amplifier 0–4 |
| Item 1479 | Trial explorer map (Java `buried_trial_chambers_map`) |
| Layers 3760–3786 | Spawner faces (12), vault faces (14), explorer map icon; `world::trial::TEX` offsets |
| MobKind `Breeze` | Saved `breeze`, appended after `Sniffer`; wire index **73** by explicit mapping, 72 left for Track A's warden |

States 15500–15503 and 15536–15743, and layers 3787–3855, stay reserved and
unregistered. Appended orderings for the integrator: `Effect::BadOmen` and
`Effect::TrialOmen` after `Saturation`; `thrown::Kind::WindCharge` (LAN 3)
and `BreezeWindCharge` (LAN 4) after `LlamaSpit`; `Voice::Breeze`;
`Sound::Breeze(breeze::Cue)` after the sniffer cues; nine item icons after
the resin brick. Block entities save in the dimension's `trial` property
and ominous item spawners in `ominous_item_spawners`. See
[Track C evidence](verification/2026-11-06-v0.16-trial-chambers.md).

Integration (2026-11-07): the orderings are now contiguous. `MobKind`
ends `Warden` (72), `Breeze` (73); `Enchantment` ends `SwiftSneak` (40),
`WindBurst` (41), with no reserved gaps or explicit mappings. Item icons
after the resin brick run Track B, D, C; sounds Warden, Sculk, Weapon,
Breeze; effects Darkness, BadOmen, TrialOmen
([integration record](verification/2026-11-07-v0.16-integration.md)).

### 2026-11-09 audit-fix reservations

The brewing/trade/registry audit repair owns item IDs **1530–1539** and
block texture layers **3952–3967**, carved from the v0.16 integrator spare.
Inspection found no existing registrations in either range (`weapons::RESERVED_END`
is the exclusive bound 1530; the heavy-core texture bound is exclusive 3952).

| Item IDs | Allocation |
|---|---|
| 1530 | Fermented spider eye |
| 1531–1532 | Invisibility, long Invisibility drinkable potions |
| 1533–1534 | Invisibility, long Invisibility splash potions |
| 1535–1539 | Remain reserved for this audit repair; unallocated |

All **3952–3967** block texture layers remain reserved and unallocated. These
items use the existing procedural item-icon array above `tex::ITEM_BASE`, whose
indices are computed at runtime; they consume no block texture layers.
`POTIONS[39..41]` appends the new types after the three Turtle Master entries.
Legacy drink/splash IDs 400–435 / 436–471 and Turtle Master IDs 1041–1046
retain their mappings. Lingering/tipped-arrow components store `potion index + 1`
and remain compatible. `Effect::Invisibility` appends after Trial Omen (bit 28);
effect saves use Java string IDs, so existing effects and masks keep their order.

### v0.17 build-5000 reservations

Reserved on 2026-11-12 for the [build-5000 campaign](verification/2026-11-12-build-5000/README.md),
after `examples/id_map.rs` showed every range below unregistered at
`b747c59`. Slices allocate only inside their own rows; unused IDs stay
unregistered with their row. Landing order decides the position of
appended enum variants (`MobKind`, `Effect`, `POTIONS`, thrown kinds,
sounds, item icons), which no released build has saved.

| Kind | Range | Use |
| --- | --- | --- |
| Item IDs | 1550–1553 | Chainmail helmet, chestplate, leggings, boots |
| Item IDs | 1554–1556 | Experience bottle, spectral arrow, spyglass |
| Item IDs | 1557–1558 | Writable book, written book |
| Item IDs | 1559–1560 | Blue egg, brown egg |
| Item IDs | 1561–1562 | Copper and netherite horse armor |
| Item IDs | 1563–1567 | Copper, iron, golden, diamond and netherite nautilus armor |
| Item IDs | 1568–1584 | Bundle, then the 16 dyed bundles in `DyeColor` order |
| Item IDs | 1585–1600 | The 16 harnesses in `DyeColor` order |
| Item IDs | 1601–1618 | The 18 armor trim smithing templates |
| Item IDs | 1619–1628 | The ten banner pattern items |
| Item IDs | 1629–1633 | The five missing explorer maps |
| Item IDs | 1634–1649 | Spare for the items area |
| Item IDs | 1650–1653, 1654–1657 | Drinkable, then splash wind charged, weaving, oozing and infested potions; 1658–1659 spare |
| Block states | 11776–12223 | Village workstation and raid states (lectern, loom, cartography table, stonecutter and the rest of v0.17's range) |
| Block states | 12224–12255 | Dried ghast: hydration × facing × waterlogged |
| Block states | 12256–12259 | Frosted ice ages 0–3; 12260–12287 spare |
| Texture layers | 3859–4095 | v0.17 and later blocks; layers are never saved, so the integrator may repack them |

### v0.15 villages and raids track reservations

Reserved on 2026-11-18 for the [v0.15 tracks](roadmap.md#v015-scope-villages-and-raids),
after `examples/id_map.rs` showed states 11776–12287 and items 1555–1560
and 1601–1659 unregistered at `9e72930c`. They keep the meanings the
[build-5000 reservations](#v017-build-5000-reservations) gave them and split
the spare rows between tracks. Each track allocates only inside its own
rows, records what it used here, and leaves unused IDs unregistered.
Texture layers are never saved and may be repacked at integration.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | 1634–1641 | 4040–4055 | A. Illagers: vindicators, evokers, vexes, ravagers, illusioners, pillager parity, held weapons |
| 11776–12223 | 1556, 1557–1558, 1619–1628, 1642–1645 | 3859–3951 | B. Workstations: stonecutter, loom and banner patterns (with the ominous banner), cartography table, books and the lectern, spyglass |
| 12224–12255 | 1646–1649 | 3968–3999 | C. New mobs: happy ghasts and dried ghasts, nautiluses and zombie nautiluses, camel husks, parched |
| 12256–12287 | 1555, 1559–1560, 1601–1618, 1650–1659 | 4000–4039 | D. Items and effects: spectral arrows, coloured eggs, armor trims, frosted ice, effect behaviour and the four potions |
| — | — | — | E. Raids (wave 2; no new IDs expected) |
| — | 1629–1633 | 4056–4071 | F. Woodland mansions and the five missing explorer maps (wave 2) |
| — | — | — | G. Village, trial chamber and ancient city template catalogues (wave 2) |
| — | — | — | H. Villager parity (wave 2) |
| — | — | 4072–4095 | Integrator spare |

Track C allocation (2026-11-18, implemented, unverified): block states
12224–12255 are the dried ghast, `12224 + ((hydration * 4 + facing) * 2 +
waterlogged)` in `Facing::ALL` order, all 32 used; texture layers
3968–3979 (3980–3999 unused); no item IDs (the dried ghast is a block
item; 1646–1649 stay unregistered). Appended: `MobKind` `HappyGhast`,
`Nautilus`, `ZombieNautilus`, `CamelHusk`, `Parched` after `Endermite`;
`Voice` the same five after `Endermite`; `Cause::PARCHED_ARROW` after
`BOGGED_ARROW`. See the [Track C record](verification/2026-11-18-v0.15-new-mobs.md).

Append-only orderings (`MobKind` and its LAN index, `Effect`, `POTIONS`,
sounds, item icons, thrown kinds, entity and dimension property keys) are
appended by each track on its own branch. No released build saves the new
members, so the integrator makes them contiguous in landing order and
records the result here. Saved names follow Java's registry names.

**Track E (raids, 2026-11-18, implemented, unverified)** allocated no block,
item or texture IDs. Appended orderings: `MobSound::Raid` (after
`Illager`) and `Sound::Raid` with `raid::Cue` `Horn`, `BellResonate`,
`VillagerCelebrate` (after the illager cues); the dimension property key
`raids` (after `workstations`); the player property `raid_omen_position`
(host level file and agent profiles). Mob records gain
`illager.raider.patrol_target`; raid witches save the `illager` object.
See the [Track E record](verification/2026-11-18-v0.15-raids.md).

**Track B allocations (2026-11-18).** Block states 11776–11787: the lectern's
`has_book`/`powered` states (`11776 + combo * 4 + facing`, combo 0 book,
1 powered, 2 both; the plain states stay 937–940), in `world::workstations`;
11788–12223 unused. Items 1556 spyglass, 1557 book and quill
(`writable_book`), 1558 written book, 1619–1628 the ten banner pattern items
in `Items` order (flower, creeper, skull, mojang, globe, piglin, flow,
guster, field masoned, bordure indented); 1642–1645 unused. Texture layers
3859–3944: the 43 banner pattern masks, two per pattern (top then bottom half
of the flag, `BANNER_PATTERNS` order), and 3945 the lectern's open book;
3946–3951 unused. Appended orderings: item icons (spyglass, the two books,
then the ten pattern items, after the bundles); dimension property key
`workstations` (banner block entities and lectern books, after
`ominous_item_spawners`); `SlotRef` and `Container` members and LAN slot
numbers 550–558, 600–699 (stonecutter recipes) and 700–799 (loom
patterns). The `banner` stack payload gained an optional `ominous` flag.
See the [Track B record](verification/2026-11-18-v0.15-workstations.md).

Track A (illagers, 2026-11-18) used none of its item IDs (1634–1641) or
texture layers (4040–4055): the illagers drop and hold existing items and
their models are untextured boxes, so the reservation stays free. It
appended `MobKind::Vindicator`, `Evoker`, `Vex`, `Ravager` and `Illusioner`
(LAN indices 75–79 on its branch, saved as `vindicator`, `evoker`, `vex`,
`ravager`, `illusioner`); `Voice::Vindicator`, `Evoker`, `Vex`, `Ravager`
and `Illusioner`; the sound family `Sound::Illager` with the 16
`illager::Cue`s after `Sound::Breeze`; `MobSound::Illager`; and the
unsaved `EntityEvent::MobArrow` and `MobGrief`. Mob records gain the
`illager` object (raid hook, spells, Johnny, vex owner, bound position and
life, ravager timers) and `can_pick_up_loot`. See the
[Track A record](verification/2026-11-18-v0.15-illagers.md).

**Track F allocation** (2026-11-18, implemented, unverified;
[record](verification/2026-11-18-v0.15-mansions.md)): items 1629–1633 are
the woodland mansion, desert pyramid, warm ocean ruins, buried mineshaft and
buried ancient city maps in that order (`world::explorer_maps`); texture
layers 4056–4060 are their icons and 4061–4065 their map decorations
(4066–4071 unused); no block states. Appended: `temples::Kind::Mansion`
(saved by name only as `/locate` input, never in saves),
`temples::LootTable::Mansion`, `fortress::Feature::MansionChest` (not
saved), and the map save's `references` list (destination tag and start
chunk; older saves load with none). The woodland mansion lives in
`world::mansion` and is painted, cached and located through `temples`.

**Track D allocation** (2026-11-18, implemented, unverified;
[record](verification/2026-11-18-v0.15-items-effects.md)):

| Kind | Used | Meaning |
| --- | --- | --- |
| Block states | 12256–12259 | Frosted ice ages 0–3 (`world::frosted_ice`); 12260–12287 stay unregistered |
| Items | 1555 | Spectral arrow (`Item::SPECTRAL_ARROW`) |
| Items | 1559, 1560 | Blue egg, brown egg (`content::farm_variant`) |
| Items | 1601–1618 | The 18 armor trim smithing templates in `TrimPattern` order (`content::trim`) |
| Items | 1650–1653, 1654–1657 | Wind charged, weaving, oozing and infested potions, then their splash potions; 1658–1659 stay unregistered |
| Texture layers | 4000–4003 | Frosted ice ages 0–3; 4004–4039 stay unused |
| Armor sheet layers | 19–54 | Trim pattern masks, outer then inner sheet per pattern (`entity::armor::trim_layer`; not saved) |

Appended orderings: `POTIONS` indices 41–44 (`wind_charged`, `weaving`,
`oozing`, `infested`; saved stacks keep the index in `entity_data` for
lingering potions and tipped arrows), `thrown::Kind::BlueEgg` and
`BrownEgg` (LAN indices 6 and 7), the item icons after the bundles
(spectral arrow, blue egg, brown egg, then the 18 templates),
`Sprite::TintedEgg`, `SpectralArrow` and `TrimTemplate`, and the mob save
key `farm_variant` (Java's variant name; absent for temperate and older
records). The charged-crossbow `entity_data` value `u32::MAX - 1`
(`entity::SPECTRAL_BOLT`) marks a spectral bolt. No `MobKind`, `Effect` or
sound is added; the four effects were registered in v0.14.

**Track H (villager parity, 2026-11-18; implemented, unverified):** no IDs
reserved or used. Appended: suspicious stew effect codes 12 (jump boost,
160 ticks), 13 (blindness, 120) and 14 (poison, 280) after 11 in
`entity::mooshroom::effect`, saved in a stew's `entity_data`, for the
farmer's trade stews. Villager records gain `last_restock` (absolute
ticks, replacing `last`, which older saves still convert from) and
`meeting` (the claimed bell); their gossip saves `decay` (absolute ticks,
replacing `day`), and `promote`/`promote_pending` are no longer written
(an old pending promotion lands on load). See the
[Track H record](verification/2026-11-18-v0.15-villagers.md).

**Wave 1 integration (2026-11-18).** Landing order B, A, D, C. `MobKind`
and `Voice` end `Endermite` (LAN 74), then Track A's `Vindicator`,
`Evoker`, `Vex`, `Ravager`, `Illusioner` (75–79), then Track C's
`HappyGhast`, `Nautilus`, `ZombieNautilus`, `CamelHusk`, `Parched`
(80–84). Item icons after the bundles run Track B (spyglass, the two
books, the ten pattern items), then Track D (spectral arrow, the two
eggs, the 18 templates). Each track's record gives the LAN indices it
had on its own branch; these are the merged ones.

**Track G** (2026-11-18, implemented, unverified;
[record](verification/2026-11-18-v0.15-catalogues.md)) allocated no block
states, items or texture layers and appended to no saved ordering. It adds
unsaved `fortress::Feature` members (`StructureLoot`, `VillageResident`,
`VillageBed`, generated from the seed and never written), the
`village::Resident` kinds of generation 4's spawn pieces (each spawn cell
recorded in the existing saved `births` list), and `jigsaw::Base::LootIn`.
`entity::cat_spawner` is now `pub(crate)` so the village catalogue can name
Java's cat variants.

### v0.16 The End and the Wither track reservations

Reserved on 2026-11-20 for the [v0.16 tracks](roadmap.md#v016-scope-the-end-and-the-wither)
(the release this table's first rows call v0.18, renumbered on 2026-11-13).
`examples/id_map.rs` at `53194210` showed states 12260–14335, 16000–16383,
19584–20479 and 30536–32767 unregistered (30536–30719 stay with the v0.15 crops track), non-block items free from 1658,
and texture layers 529–1099 unreferenced. A census of `render::textures::pixel`
at the same commit confirmed that every layer in 529–1099 draws the
missing-texture pattern, so no model, icon or HUD element paints it.
Poplar is a wood family and takes the unused rest of the v0.12 wood
track's states; cinnabar and sulfur take the unassigned reserve. Each
track allocates only inside its own rows, records what it used here, and
leaves unused IDs unregistered. Texture layers are never saved and may be
repacked at integration.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 12288–12415 | 1660–1674 | 529–608 | A. Outer End: End cities and ships, chorus, purpur, End rods, shulkers |
| 12416–12543 | 1675–1689 | 609–668 | B. Flight and storage: shulker boxes, elytra, fireworks |
| 12544–12799 | 1690–1704 | 669–748 | C. Wither and beacons: heads and skulls, the Wither, wither roses, Nether stars, beacons |
| 16000–16383, 19584–20479 | 1705–1729 | 749–948 | D. Generation 5 Overworld: poplar, shrubs, golden dandelions, shelf mushrooms, cinnabar and sulfur, the sulfur cube, nether gold ore, abandoned camps |
| 30720–30847 | 1730–1739 | 949–988 | E. Classic structures: infested blocks, dungeons, mineshafts, strongholds, fortresses (wave 2) |
| 30848–30975 | 1740–1749 | 989–1028 | F. Ocean structures: shipwrecks, monuments, the conduit (wave 2) |
| 30976–31103 | 1750–1759 | 1029–1048 | G. Dragon respawn and the exit audits (wave 2) |
| 31104–31231 | 1760–1769 | 1049–1099 | Integrator spare |

Block items are `BLOCK_ITEM_BASE + state` and need no item ID; the item
rows are for items without a block. Append-only orderings (`MobKind` and
its LAN index, `Effect`, sounds, item icons, thrown kinds, particle kinds,
entity and dimension property keys, `slab_stair_states::FAMILIES`,
`waterlog::RUNS`, `utilities::POTTED`) are appended by each track on its
own branch. No released build saves the new members, so the integrator
makes them contiguous in landing order (A, B, C, D, then E, F, G) and
records the result here. Saved names follow Java's registry names.

**Track B allocation** (flight and storage, 2026-11-20, implemented,
unverified; [record](verification/2026-11-20-v0.16-flight-storage.md)):

| Kind | Used | Meaning |
| --- | --- | --- |
| Block states | 12416–12517 | The 17 shulker boxes (`world::shulker_box`): `12416 + colour * 6 + facing`, colour 0 the plain box then `DyeColor` order, facing up, down, north, south, west, east (up first: the item's state); 12518–12543 stay unregistered |
| Items | 1675, 1676, 1677 | Elytra (`content::elytra`), firework rocket and firework star (`content::fireworks`); 1678–1689 stay unregistered |
| Texture layers | 609–659, 660 | Three per box colour (side, lid top, bottom), then the elytra's wing texture; 661–668 stay unused |

Appended orderings: item icons after v0.15 Track D's (elytra, firework
rocket, firework star); `Sound::Flight` with the twelve
`content::fireworks::Cue`s after `Sound::Raid`; `MobSound::Flight` after
`MobSound::Raid`; particle kinds `FireworkSpark` and `FireworkFlash` after
`Note`; the unsaved `EntityEvent::RocketBoost`, `FireworkBurst` and
`PlayerFirework`. Stack payloads gain the `container`, `fireworks` and
`firework_explosion` kinds (Java's component names), and the
charged-crossbow `entity_data` value `u32::MAX - 2`
(`session::ranged::FIREWORK_BOLT`) marks a loaded rocket whose `fireworks`
ride in the payload. Box contents are ordinary chest-table entries. No
`MobKind`, `Effect`, thrown kind, `slab_stair_states`/`waterlog`/`POTTED`
member or entity or dimension property key is added; rockets aren't saved.

**Track C (Wither and beacons) used:** block states 12544–12726
(`world::skulls`: 12544–12683 the seven heads unpowered,
`12544 + kind * 20 + local` with `SkullBlock.Types` order and `local` 0–15
a floor head's rotation, 16–19 a wall head's facing in `Facing::ALL`
order; 12684–12723 powered piglin then dragon heads, the only kinds whose
`powered` does anything; `world::wither_rose`: 12724 the wither rose,
12725 the potted wither rose; `world::beacon`: 12726 the beacon);
12727–12799 stay unregistered. Item 1690, the Nether star; 1691–1704 stay
free. The wither skeleton skull keeps its pre-v0.16 item 641 as the block
item of its floor state (`Item::from_block`/`Item::block`), so saved
skulls stay skulls. Texture layers 669–710 (heads 669–705, the rose and
its pot 706–707, the beacon's shell, core and beam 708–710); 711–748 stay
unused. Appended orderings: `MobKind::Wither` (after `Parched`, LAN index 85),
`audio::voices::Voice::Wither`, `Sound::Wither` and `Sound::Beacon`,
`MobSound::Wither`, the mob-head `gadgets::Instrument`s (`Zombie` to
`Piglin`, 16–21, outside `Instrument::ALL`), `Sprite::NetherStar` and its
item icon (after Track B's icons once merged), the `beacons` dimension property key, the
`wither_skulls` entity replica key, and the beacon screen's LAN slot
numbers 560–569. Its new `EntityEvent`s (`WitherBlast`, `WitherBreak`,
`WitherRose`, `ChargedBlast`), `Container::Beacon`, the beacon `SlotRef`s,
the controller's `Tab::Beacon` and `screen::Request::Close` are not saved.
See the [record](verification/2026-11-20-v0.16-wither-beacons.md).

**Track A (outer End), allocated 2026-11-20.** Block states 12288–12389 of
12288–12415 (`world::end_blocks`): 12288 purpur block, 12289–12291 purpur
pillar (axis y, x, z), 12292–12371 purpur stairs (an appended
`slab_stair_states` family, `PURPUR_FAMILY`, laid out like every v0.12
family), 12372–12376 purpur slab, 12377–12382 End rod (`facing` in Java's
`Direction` order), 12383 chorus plant (one state: the six connections are
read from the neighbours), 12384–12389 chorus flower (age 0–5);
12390–12415 stay unregistered. Items 1660–1662 of 1660–1674 (chorus fruit,
popped chorus fruit, shulker shell; `content::chorus`); 1663–1674 stay
unregistered. Texture layers 529–540 of 529–608 (nine block layers and three
item icons); 541–608 stay unused. Appended orderings: `MobKind::Shulker`
(LAN index 86 after the merge, behind Track C's `Wither` at 85; saved as `shulker`), `audio::voices::Voice::Shulker`,
`entity::MobSound::Shulker`, `particles::Kind::EndRod`,
`slab_stair_states::PURPUR_FAMILY` (after `RESIN_FAMILY`) and
`temples::LootTable::EndCity` (`chests/end_city_treasure`). No effects,
thrown kinds, property keys, `waterlog::RUNS` or `utilities::POTTED`
entries were added.

**Track D (generation 5 Overworld), 2026-11-20.** Used: states 16000–16107
(`world::gen5_blocks`: the eight cinnabar and sulfur blocks, potent sulfur
16008–16012, sulfur spikes 16016–16035, the six slabs 16040–16069 and walls
16070–16093, nether gold ore 16096, red shrub 16097, golden dandelion 16098
and its pot 16099, shelf mushrooms 16100–16107), 19584–19983
(`world::wood::poplar`: logs, wood and stripped blocks, planks, leaves,
sapling and pot, `forms` wood index 12's fence, gate and door, right-hinge
doors, slab, stairs, `wood::switches` family 8, `wood::Kind::Poplar`'s
signs and shelf) and 20000–20479 (the six cinnabar and sulfur stairs
families, 80 each, kept in the wood range and named by `gen5_blocks`);
items 1705 (poplar boat) and 1706 (poplar chest boat); texture layers
749–795. Unused and unregistered: 16013–16015, 16036–16039, 16094–16095,
16108–16383, 19638–19647, 19984–19999, items 1707–1729 and layers 796–948.
Appended orderings: seven `slab_stair_states::FAMILIES` after resin
(`TRACK_D_FIRST`: poplar, cinnabar, polished cinnabar, cinnabar bricks,
sulfur, polished sulfur, sulfur bricks), six `wall_states` family bytes
after resin's, two item icons after v0.15 Track D's, `wood::Kind::Poplar`,
`Wood::Poplar`, boat wood 10 (minecart codes 40 and 41) and the
`DappledForest` and `SulfurCaves` biomes (never saved). No `MobKind`,
`Effect`, sound, particle or `utilities::POTTED` entries in that first
slice. The second slice (same day) used items 1707 (`sulfur_cube_bucket`)
and 1708 (`abandoned_camp_map`) and texture layers 796 (the camp map icon)
and 797 (its decoration), and appended `MobKind::SulfurCube` (after
`Parched`, saved as `sulfur_cube`), `audio::voices::Voice::SulfurCube`,
`sulfur_cube::Cue` as `Sound::SulfurCube` and `MobSound::SulfurCube` (after
the raid cues), the bucket's item icon after the poplar chest boat's,
`temples::Kind::AbandonedCamp` (after `Mansion`; never saved) and the
`abandoned_camp` jigsaw library (generated, not a file). Still unused and
unregistered: states 16013–16015, 16036–16039, 16094–16095, 16108–16383,
19638–19647 and 19984–19999, items 1709–1729 and layers 798–948. Record:
[v0.16 generation 5 Overworld](verification/2026-11-20-v0.16-generation-5-overworld.md).

**Track H allocation (wave 1 leftovers, 2026-11-21, implemented,
unverified; [record](verification/2026-11-21-v0.16-wave-1-leftovers.md)).**
Reserved: the unused rest of Track D's rows for sulfur work (states
16108–16383 and the holes 16013–16015, 16036–16039 and 16094–16095, items
1709–1729, layers 798–948) and Track C's (states 12727–12799, items
1691–1704, layers 711–748) for the Wither. **Used: none.** Potent sulfur
and sulfur spike behaviour reuse Track D's states (16008–16012,
16016–16035), the spring templates are generated from existing blocks and
the geyser draws with existing particle kinds, so every id above stays
unregistered and free. Appended orderings: `Sound::Geyser` (the five
`world::potent_sulfur::Cue`s) after `Sound::SulfurCube`; the dimension
property key `potent_sulfur` and the entity property key `wither_skulls`
after `beacons` in `app::dimension::DIMENSION_KEYS`. No `MobKind`,
`Effect`, particle kind, item icon, `slab_stair_states`/`waterlog`/`POTTED`
entry or LAN index was added.

**Integrated order (2026-11-20).** Wave 1 landed B, C, A, D, and the
appended orderings follow that order: `MobKind` Wither (LAN 85), Shulker
(86), SulfurCube (87), with `Voice` and `MobSound` alike; `Sound` Flight,
Wither, Beacon, then SulfurCube; particle kinds FireworkSpark,
FireworkFlash, EndRod; item icons after v0.15 Track D's: elytra, firework
rocket, firework star (B), the Nether star (C), then poplar boat, poplar
chest boat and the sulfur cube bucket (D) (Track A's three items and the
camp map draw from block texture layers); `slab_stair_states` purpur
(`PURPUR_FAMILY`) then Track D's seven (`TRACK_D_FIRST`). Wave 2 (Tracks
E, F and G, with the owner's added Track H) followed on 2026-11-21; its
order is below the track paragraphs.

**Track E (classic structures), 2026-11-21, implemented, unverified.**
Block states 30720–30728 of 30720–30847 (`world::infested`): 30720
infested stone, 30721 infested cobblestone, 30722 infested stone bricks,
30723 infested mossy stone bricks, 30724 infested cracked stone bricks,
30725 infested chiseled stone bricks, 30726–30728 infested deepslate
(`axis` y, x, z; y the item's state); 30729–30847 stay unregistered. No
items (1730–1739 stay free) and no texture layers (949–988 stay unused):
each infested block draws its host's layers. No append-only ordering is
touched: no `MobKind`, `Effect`, sound, particle, item icon or property key.
The silverfish's goal state (`Mob::silverfish`) and generation 5's new
`stronghold::Kind::FillerCorridor` are never saved. Record:
[v0.16 classic structures](verification/2026-11-21-v0.16-classic-structures.md).

**Track F (ocean structures), 2026-11-21, implemented, unverified.** Used:
block states 30848 (`world::conduit::CONDUIT`, dry) and 30849 (its
waterlogged state, a `waterlog::pair` like the heavy core's), so the
conduit's block item is `BLOCK_ITEM_BASE + 30848`; texture layer 989 (the
conduit's shell; the active cage and eye draw as model boxes). Unused and
unregistered: states 30850–30975, items 1740–1749 (no new non-block item:
the nautilus shell and heart of the sea already existed) and layers
990–1028. Appended orderings: `Sound::Conduit` with
`world::conduit::Cue`'s five cues after `Sound::SulfurCube`, particle kind
`Nautilus` after `EndRod`, and the `conduits` dimension property key after
`beacons`. The conduit joins the block-entity index the banners and
beacons share (`colour_blocks::world::is_banner`) so LAN replicas animate
it. Not saved: `conduit::Event`, a conduit's target (mob uids are not
persistent). No `MobKind`, `Effect` (Conduit Power was registered in
2026-11-13's effect slice), item icon, thrown kind, `slab_stair_states`,
`wall_states` or `utilities::POTTED` member. New modules:
`world::monument`, `world::shipwreck` (with `templates`),
`world::worldgen_random`, `world::conduit`, `entity::conduit_hunt`,
`entity::model::conduit`, `app::conduit`. Record:
[v0.16 ocean structures](verification/2026-11-21-v0.16-ocean-structures.md).

**Track G (dragon respawn and the exit audits), 2026-11-21, implemented,
unverified; [record](verification/2026-11-21-v0.16-dragon-respawn.md).**
Used: item 1750 (`end_crystal`, `entity::crystal::END_CRYSTAL`) and texture
layer 1029 (its icon, drawn by the item from its own layer like the camp
map, so no item icon ordering is appended). No block state is used:
30976–31103, items 1751–1759 and layers 1030–1048 stay unregistered and
unused. Appended: the `end_crystals` dimension property key (after
`beacons`) and the `end_crystals` LAN replica key; `Cause::EXPLOSION`
("blew up", after `END_CRYSTAL` in `Cause::KNOWN`). Not saved: the
`EntityEvent`s `CrystalFire`, `ExitPortal`, `RespawnPillar` and
`QuietBlast` (after `WitherRose`), `session::interact::Used::CrystalPlaced`
and the `Arrival::PortalAt` travel state. The fight's saved `dragon`
property writes `-` where it kept the pillar crystal mask (older masks
still load) and appends `;r stage time x,y,z ...` during the respawn
ritual. No `MobKind`, `Effect`, sound, particle kind or `slab_stair_states`,
`waterlog` or `POTTED` member is added.

**Wave 2 integrated order (2026-11-21).** Wave 2 landed E, F, H, G, then
the M3 exit audit (no IDs). Appended orderings follow that order: `Sound`
SulfurCube, then Conduit (F, `CONDUIT_END`), then Geyser (H); particle kind
Nautilus (F) after EndRod; dimension property keys `conduits` (F),
`potent_sulfur` and `wither_skulls` (H), then `end_crystals` (G) after
`beacons`; LAN replica keys `wither_skulls` (H) and `end_crystals` (G).
No `MobKind`, `Effect`, item icon or `slab_stair_states` member was added,
so no LAN index or save ordering moved; `lan::PROTOCOL` stays 5, which
wave 1 already set apart from v0.15. Used IDs: states 30720–30728 (E) and
30848–30849 (F), items 1750 (G), layers 989 (F) and 1029 (G); Track H
used none. Everything else in wave 2's rows and the integrator spare
31104–31231 stays unregistered. [Integration record](verification/2026-11-21-v0.16-wave-2-integration.md).

### v0.17 Redstone and automation track reservations

Reserved on 2026-11-23 when the owner approved the v0.17 plan (milestone
M6), for ten parallel tracks after `examples/id_map.rs` at `8d49f02`
showed states 12800–14335 and items 1770–1849 unregistered. Each track
allocates only inside its own row, records what it used under its own
heading below, and leaves unused IDs unregistered. Texture layers are never
saved and may be repacked at integration. The integrator makes appended
orderings contiguous in landing order.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 12800–12831 | 1770–1774 | — | A. Java update order |
| 12832–13087 | 1775–1784 | 1164–1199 | B. Pistons |
| 13088–13343 | 1785–1799 | 1200–1239 | C1. Crafter |
| 13344–13599 | 1800–1814 | 1240–1269 | D1. Furnace minecart, rail and cart gaps |
| 13600–13631 | 1815–1819 | — | C2. Dispense table, sided transfers |
| 13632–13695 | 1820–1824 | 1270–1279 | E1. Sculk game events |
| 13696–13887 | 1825–1834 | 1280–1289 | E2. Other redstone components |
| 13888–13951 | 1835–1839 | 1290–1294 | G. Workstations |
| — | — | — | D2. Storage transactions; F. Reference contraptions |
| 13952–14335 | 1840–1849 | 1295–1299 | Integrator |

#### Track A allocation

Track A (2026-11-23, [record](verification/2026-11-23-v0.17-update-order.md))
used no block state, item ID or texture layer, and appended to no saved
ordering. The saved `redstone` dimension property is now `v2` (adds block
events `e`, drops the torch burnout deadline `b`; v1 still loads). States
12800–12831 stay unregistered; they would fit stored repeater locks (4
facings × 4 delays × 2 powered) if that difference is closed later.

#### Track B allocation

Pistons (2026-11-23, implemented, unverified;
[record](verification/2026-11-23-v0.17-pistons.md)) used **no** IDs: no block
state, item or texture layer in 12832–13087, 1775–1784 or 1164–1199 is
registered, and they stay free for the integrator. Java's `moving_piston`
is the existing state 1470 (`redstone_blocks::MOVING`); its `facing` and
`type` properties are read from the saved block entity, which always
matches them. Saved formats: the `automation` dimension property is now
`v2` (moving-cell `M` records; `v1` `m` records migrate on load); queued
piston events are Track A's block events in the `redstone` property. No
append-only ordering was extended.

#### Track D1 allocation

2026-11-23, implemented, unverified
([record](verification/2026-11-23-v0.17-d1-carts.md)): item **1800**, the
furnace minecart (`Item::FURNACE_MINECART`). No block state or texture
layer: every rail kind already had its waterlogged partner among the
BLD-04f states (rails 500–509 and special rails 1471–1506, partners from
8192), so 13344–13599, items 1801–1814 and layers 1240–1269 stay
unregistered. Appended orderings: `CartKind::Furnace` saves as cart code
**42**, after the poplar boats' 40 and 41; the furnace minecart's item icon
follows v0.16 Track D's (`GEN5_ICONS`); `Sound::Minecart` (rolling, inside,
inside underwater) follows `Sound::Geyser` (`GEYSER_END`). A furnace cart's
saved and LAN cart string appends `fuel,push_x,push_z`; every other cart
keeps its fifteen fields. New `EntityEvent::CartExplosion` and the
`EntityShot.arrow` field are internal and unsaved.

#### Track C1 allocation

The crafter (2026-11-23, implemented, unverified;
[record](verification/2026-11-23-v0.17-crafter.md)):

| Kind | Used | Meaning |
| --- | --- | --- |
| Block states | 13088–13135 | `world::crafter`: `13088 + orientation * 4 + triggered * 2 + crafting`, `orientation` in Java's `FrontAndTop` order (`down_east` 0 … `south_up` 11); the item is 13128, `north_up` and idle. 13136–13343 stay unregistered |
| Items | none | The crafter is a block item; 1785–1799 stay free |
| Texture layers | 1200–1210 | Front, front crafting, back, back triggered, side, side triggered, side crafting, top, top triggered, top crafting, bottom; 1211–1239 stay unused. A census of `render::textures::pixel` before the change found nothing painting 1200–1239 |

Appended orderings: `Sound::Crafter` (`Craft`, `Fail`) after
`Sound::Geyser`, and the `crafters` dimension property key after
`end_crystals`. The LAN chest snapshot gains an optional `crafter_disabled`
bit mask, which older guests ignore. No `MobKind`, `Effect`, item icon,
thrown kind, particle kind, entity property key or LAN slot number is
added.

#### Integrator allocation: sugar cane age

The farms follow-up (2026-11-23, implemented, unverified;
[record](verification/2026-11-23-v0.17-reference-contraptions.md#farms-follow-up-2026-11-23)),
from the integrator's row after a search of every pushed branch found
nothing using 13952 or above:

| Kind | Used | Meaning |
| --- | --- | --- |
| Block states | 13953–13967 | `world::sugar_cane`: sugar cane `AGE` 1–15 at `13952 + age`; age 0 stays state 92. 13952 and 13968–14335 stay unregistered |

No item, texture layer or appended ordering: every age is named, drawn,
dropped and picked as sugar cane.

### v0.18 Polish and performance track reservations

Reserved on 2026-11-23 when the owner approved the v0.18 plan (milestone
M7), for eleven parallel tracks after `examples/id_map.rs` at `d5c1fee`
showed states 13968–14335, items 1850–1999 and texture layers 1211–1299
and 4066–4095 unregistered. Layers 1211–1299 were v0.17 reservations that
no track used, and nothing references them; layers 4066–4095 are the 30
above the current count, which is 30 short of the 4096 a quad can address,
so new block textures should replace layers rather than add them. Each
track allocates only inside its own row, records what it used under its own
heading below, and leaves unused IDs unregistered. Texture layers are never
saved and may be repacked at integration. The integrator makes appended
orderings (sounds, particle kinds, item icons, options) contiguous in
landing order.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | 1850–1949 | — | 4. Creative inventory and spawn eggs (item icons sit after layer 4096 and need no block layer) |
| — | — | 1211–1259 | 3. Core material art |
| — | — | 1260–1279 | 8. Atmosphere |
| — | — | 1280–1289 | 6. Mobs |
| — | — | 1290–1294 | 9. Sound, subtitles and container lids |
| — | — | — | 0. Foundation; 1. Typography; 2. Shared UI; 5. Recipe book; 7. Title and worlds; 10. Performance |
| 13968–14335 | 1950–1999 | 1295–1299, 4066–4095 | Integrator |

#### Track 4 allocation

Items 1850–1936 are the 87 spawn eggs VoxelCraft registers
(`content::spawn_egg`), in the order of
`tests/fixtures/java/26.3/spawn_eggs.json`: the Spawn Eggs tab's (chicken
1850 to shulker 1935), then the Wither's egg (1936), which no tab lists.
Item 1937 is kept for the Ender Dragon's egg, left unregistered (its
`registry_gaps.json` entry says why); 1938–1949 are unused. No block
states or block texture layers. Item icons appended after the furnace
minecart's: 87 layers (`item::icon_count`), one per egg in id order.
In `Item::all_items` (and so `creative_palette` and its LAN codes) the eggs
come after the End crystal, v0.17's last entry, whose code stays 2645.
Appended orderings: key bindings `key.saveToolbarActivator` and
`key.loadToolbarActivator` after `key.swapOffhand` (`app::keys::Action`
and `options.txt`); LAN slot codes 405 (Destroy Item), 406 (an empty
creative cell) and 20000 + tab x 1000 + index (a creative stack that isn't
a plain `Item::creative_palette` entry, which keeps codes 1000+); the
dispenser output code 5 (`Output::Egg`, saved with pending dispenses); the
trial spawner's saved `entity` field.

#### Track 6 allocation

Track 6 (mobs) uses texture layers 1280–1289 for its ten mob material
patterns, in `entity::model::Pattern` order from `PATTERN_TEX` (1280):
wool, fur, hide, feather, mottle, bone, speckle, bristle, cloth and rot
(`render/mob_textures.rs`). It allocates no block states or items. Appended
orderings: the option `entityShadows` (Java's key) at the end of
`options.txt`; entity shader materials 5 (ground shadow) and 6 (patterned
box) after the slime shell's 4; byte 6 of `BoxInstance::shade`, which was
spare, now holds the box's pattern. Nothing new is saved.

#### Track 9 allocation

Track 9 (sound, subtitles and container lids) uses texture layer 1290 for
the barrel's open top (`world::lids::BARREL_OPEN_TEX`); 1291–1294 stay
unregistered. It allocates no block states or items (see the
[record](verification/2026-11-23-v0.18-sound.md)): until v1.14 the game drew
Java's barrel `open` property from the barrel's viewers, and since then open
barrels have [states of their own](#v114-track-reservations). Appended orderings:
`audio::Sound::Block` (Java event family × `BlockCue`) and
`audio::Sound::Container` after `Sound::Crafter`, keyed after the crafter's
cues; the options `showSubtitles`, `textBackgroundOpacity` and
`backgroundForChatOnly` (Java's keys) at the end of `options.txt`.

#### Track 8 allocation

Track 8 (atmosphere) allocates no block states, items or texture layers:
the clouds' pattern is generated at startup and the fog, sky and cloud
colours are computed, so the reserved layers 1260–1279 stay unregistered.
Appended orderings: the options `renderClouds`, `cloudRange` and
`hideLightningFlashes` (Java's keys and values) after Track 9's at the end of
`options.txt`'s display lines; `app::options::video::Id::Clouds` and
`CloudDistance` and `accessibility::Id::HideSkyFlashes` (screen ids, not
saved). The benchmark scene list (`performance::SCENES` and
`benchmarks/scenes.json`) gains `weather`, `underwater` and `nether` after
`streaming`.

### v1.0 acceptance track reservations

Reserved on 2026-11-25 when the owner approved the v1.0 acceptance build
plan ([roadmap](roadmap.md#v10-plan-2026-11-25)), for ten parallel tracks,
after `examples/id_map.rs` at `cfa8195` showed states 13968–14335, items
1937–2199 and texture layers 4066–4095 unregistered. Item 1937 stays the
Ender Dragon's spawn egg, as Track 4 of v0.18 kept it. Each track
allocates only inside its own row, records what it used in its
verification record (the integrator copies it here), and leaves unused IDs
unregistered. Texture layers are never saved and may be repacked at
integration; new block textures should replace layers rather than add
them, since only the 30 layers from the current count are certainly free.
The integrator makes appended orderings (enchantments, sounds, particle
kinds, item icons, options, game events) contiguous in landing order.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| 13968–14015 | — | — | 4. Farming and weather (farmland moisture 0–7) |
| — | 1950–1959 | — | 5. Enchanting, loot and damage |
| — | 1960–1969 | — | 6. Companions and villages |
| — | 1937, 1970–1979 | — | 7. Hostiles and mounts (1937: the Ender Dragon spawn egg) |
| 14016–14079 | 1980–1989 | — | 8. Generation (amethyst bud wall states and anything else it needs) |
| — | — | 4066–4079 | 10. Final art round (only if a redrawn tile can't replace its layer) |
| — | — | — | 1. Save compatibility; 2. Render-distance performance; 3. Long-session soak; 9. Controls and sculk |
| 14080–14335 | 1938–1949, 1990–2199 | 4080–4095 | Integrator |

### v1.0 gap-closing track reservations

Reserved on 2026-11-27 when the owner approved the gap-closing build
([roadmap](roadmap.md#v10-gap-plan-2026-11-27)), after
`examples/id_map.rs` at `ceadfc2` showed states 13974–14335, items
1938–1949 and 1957 up and texture layers 4066–4095 unregistered. The rules
of the acceptance reservations above apply: allocate only inside your
row, record what you used, leave the rest unregistered; the integrator
makes appended orderings contiguous in landing order.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | 1957–1961 | — | 1. Effects and mob damage |
| 13974–13989 | 1962–1966 | — | 2. Hostile AI |
| 13990–14005 | 1967–1971 | — | 3. Mounts and water |
| 14006–14021 | 1972–1976 | — | 4. The End |
| 14022–14037 | — | — | 5. Nether generation and portals (5b used 14022–14023: Nether portal `axis=x`, `axis=z`) |
| 14038–14053 | 1977–1981 | 4080–4087 | 6. Items and utilities (6b used layers 4080–4083: the spore blossom and small dripleaf item models; 6c used states 14038–14040: bamboo `age=0` with no, small and large leaves; 6d used layers 4084–4085: the spyglass's and trident's in-hand models) |
| 14054–14069 | — | 4066–4079 | 7. Art and motion |
| 14070–14335 | 1938–1949, 1982–2199 | 4088–4095 | Integrator (2026-11-28, the final wave, from this row: F3 visuals states 14070–14101 and layers 4088–4091; F4 sounds items 1982–1991; F5 structures states 14102–14133 and items 1992–2001; F7 physics states 14134–14165) |

### v1.0 second gap round reservations

Reserved on 2026-11-29 for the [second gap round](roadmap.md#v10-round-2-2026-11-29),
from the integrator's spare after the final wave (states 14166–14335,
items 2002–2199). Every texture layer up to 4095 is in use: R6 alone may
grow the block texture array, appending layers 4096–4223; other tracks
redraw within their existing layers or record what they need. The rules
of the reservations above apply.

R6 moved the item icons' base layer from 4096 to 8192, so block layers
4224–8191 are free; R6b takes 4224–4351 for 26.3's per-colour bed
textures, and R7c 4352–4383 for the dappled forest's tint.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | 2002–2003 | — | R1. Player movement and poses |
| — | 2004–2005 | — | R2. Player damage, effects and rules |
| — | 2006 | — | R3. Combat |
| 14166–14197 | 2007–2016 | — | R4. Building blocks |
| — | 2017–2021 | — | R5. Crafting and container screens |
| 14198–14213 | 2022–2026 | 4096–4351 | R6. Models and art (R6b: 4224–4351 added on 2026-11-29 for beds) |
| 14214–14229 | 2027–2031 | 4352–4383 | R7. Overworld terrain and features (R7c: layers added on 2026-11-30) |
| 14230–14245 | 2032–2036 | — | R8. Structures I |
| 14246–14261 | 2037–2041 | — | R9. Structures II, Nether, End and portals |
| — | 2042–2046 | — | R10. Mob movement and AI |
| — | 2047–2051 | — | R11. Animals, farming and mounts |
| — | 2052–2056 | — | R12. Hostile and Nether mobs, the End fight |
| — | 2057–2061 | — | R13. Villagers, raids and loot |
| 14262–14269 | 2062–2066 | — | R14. Progression |
| 14270–14301 | 2067–2076 | — | R15. Environment and redstone |
| — | — | — | R16. Sound and captions; R17. Screens, options, installers and saves |
| 14302–14317 | — | — | R6c. Dripleaf facings (from the integrator, 2026-11-30; R6c uses 14302–14316 and R6's 14211–14213, 14317 stays free) |
| 14318–14335 | 2077–2199 | — | Integrator |

### v1.1 track reservations

Reserved on 2026-12-01 when the owner approved the [v1.1 plan](roadmap.md#v11-plan-2026-12-01),
after `examples/id_map.rs` at `15448291` showed states 31232–32767, items
1957 up and texture layers 4357 up unregistered (4357–4383 stay R7c's).
The rules of the reservations above apply: allocate only inside your row,
record what you used in your verification record (the integrator copies it
here), leave the rest unregistered; the integrator makes appended orderings
contiguous in landing order.

The tracks merged in the order 1, 7, 2, 3, 6, 4, 5 (2026-12-02), so the
appended cues run `CrossbowHit`, Track 4's six, then `ChestLocked`. Each
track's record names what it used, copied below.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | — | 1. Saves and menus (used none) |
| 31232–31263 | — | — | 2. Movement and entity collision (used none) |
| — | 2200–2209 | 4384–4399 | 3. Combat and effects (used none; appended the `CrossbowHit` cue) |
| — | 2210–2219 | 4400–4415 | 4. Mobs and animals (used none; appended six cues and the `EggCrack` particle kind, 35) |
| 31264–31775 | 2220–2239 | 4416–4479 | 5. Blocks, storage and heads (used states 31264–31363: the `powered` states of the skeleton, wither skeleton, player, zombie and creeper heads; appended the `ChestLocked` cue) |
| 31776–31839 | 2240–2249 | — | 6. Redstone and generation leftovers (used none) |
| — | — | 4480–4799, and the new 32 × 32 page | 7. Texture budget (used layers 4480–4731 for the conduit wind's frames 1–21, the 32 × 32 page's first 26 layers for the signs, reached as layer 16384 up (`tex::BIG_BASE`), and 96 item icons appended after the rocket-loaded crossbow (`item::TRACK7_ICONS`); the old 16 × 16 sign layers 4272–4297 are no longer drawn) |
| 31840–32767 | 2250–2299 | 4800–8191 | Integrator |

### v1.2 track reservations

Reserved on 2026-12-02 when the owner approved the [v1.2 plan](roadmap.md#v12-plan-2026-12-02).
The v1.1 tracks used block states 31264–31363 only (Track 5), no item
IDs, texture layers 4480–4731 and the 32 × 32 page's first 26 layers
(Track 7), so states 31232–31263 and 31364 up (to `STATE_CAPACITY`,
32768), items 2200 up and layers 4384–4479 and 4732 up are free. The
rules of the reservations above apply: allocate only inside your row,
record what you used in your verification record (the integrator copies it
here), leave the rest unregistered; the integrator makes appended
orderings (sound cues, particle kinds, entity kinds) contiguous in landing
order.

The tracks merged in the order 5, 6, 4, 1, 3, 2, 10, 7, 2c, 2b, 8, 9
(2026-12-02), so the appended cues run `HorseArmorUnequip`,
`LlamaCarpetUnequip`, then `HostileSplash`. Each track's record names what
it used, copied below.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | — | 1. Illager AI (used none) |
| — | — | — | 2. Other mob AI, with follow-ups 2b and 2c (used none) |
| — | — | — | 3. Ground movement (used none) |
| — | 2200–2204 | — | 4. Collisions and physics (used none) |
| — | — | — | 5. LAN, controller and respawn (used none) |
| 31776–31903 | 2205–2219 | 4416–4479 | 6. Blocks, storage and villages (used states 31776–31787, hung bells: ceiling, single wall, double wall × four facings; layers 4416–4417, the conduit shell; appended the `HorseArmorUnequip` and `LlamaCarpetUnequip` cues and baked faces 4204–4271) |
| — | 2220–2229 | 4732–4799, 32 × 32 page layers 26–41 | 7. Sounds, particles, poses and rules (used layers 4732–4747, the skin in 16 tiles; appended the `HostileSplash` cue and particle kinds `SquidInk` 36, `GlowSquidInk` 37 and `Gust` 38) |
| 31364–31775 | 2230–2239 | 4384–4415 | 8. Block states (used states 31364–31600: vines 31364 + face mask, kelp ages 31396–31420, cave vine ages 31421–31470, snowy podzol 31471 and mycelium 31472, beds with facing 31473–31600; the `J_VINE_STATES` faces after Track 6's) |
| — | — | 4800–4831 | 9. Chunk mesh: Biome Blend and quarter light (used none) |
| — | 2240–2244 | 4832–5119, 32 × 32 page layers 42–105 | 10. Textured mob renderer (used none: its art is a separate 1024 × 512 mob atlas) |
| 31232–31263, 31904–32767 | 2245–2299 | 5120–8191, 32 × 32 page layers 106 up | Integrator |

### v1.3 track reservations

Reserved on 2026-12-02 when the owner approved the [v1.3 plan](roadmap.md#v13-plan-2026-12-02).
v1.2 used block states 31364–31600 and 31776–31787, no item IDs, texture
layers 4416–4417 and 4732–4747, and no 32 × 32 page layers (Track 10 used a
separate mob atlas). Each track allocates only inside its row, records what
it used in its verification record, and leaves the rest unregistered; the
integrator reconciles any appended enum orderings and bumps the LAN protocol
once if any track changes what crosses the wire.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | 4800–4863 (and mob atlas) | 1. Textured mobs round 2 & worn heads (used none of the block layers; extended the separate mob atlas in `src/entity/model/skins.rs`) |
| — | — | — | 2. Mob fluid/flying movement & AI edge cases (used none) |
| — | — | 4864–4927, 32 × 32 page layers 26–41 | 3. Poses, left-hand models, particles & LAN/block polish (used none; LAN protocol bumped to 11) |
| — | — | 4928–5119, 32 × 32 page layers 42–73 | 4. Smooth-light blending, colour-family art & dispensing (used none) |
| 31904–32767 | 2245–2299 | 5120–8191, 32 × 32 page layers 74 up | Integrator |

### v1.4 track reservations

Reserved on 2026-12-03 when the owner approved the [v1.4 plan](roadmap.md#v14-plan-2026-12-03).
v1.3 used no block states, item IDs or block texture layers. The rules of the
v1.2 reservations apply.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | — | 1. Statistics |
| — | — | — | 2. Advancement rules |
| — | — | 4800–4863 | 3. Advancement screen and toasts |
| 31904–31935 | 2245–2269 | 4864–4927, 32 × 32 page layers 26–41 | 4. Archaeology |
| — | — | — | 5. Commands |
| 31936–32767 | 2270–2299 | 4928–8191, 32 × 32 page layers 42 up | Integrator |

Track 4 used items 2245–2253 (the nine sherds) and layers 4864–4886 (the pot
sides), no block states and no page layers. It also took world generation 10,
archaeology table codes 4–5 and suspicious stew codes 15–37. The other tracks
and the integrator used no IDs or layers. The LAN protocol is 12.

### v1.5 track reservations

Reserved on 2026-12-04 when the owner approved the [v1.5 plan](roadmap.md#v15-plan-2026-12-04).
v1.4 used items 2245–2253 and layers 4864–4886 only, so block states
31904 up, items 2254 up and layers 4887 up are free. The rules of the v1.2
reservations apply: allocate only inside your row, record what you used in
your verification record (the integrator copies it here), leave the rest
unregistered; the integrator makes appended orderings (sound cues,
particle kinds, entity kinds) contiguous in landing order and bumps the
LAN protocol once.

| Block states | Item IDs | Texture layers | Track |
| --- | --- | --- | --- |
| — | — | 4928–4959 (and the mob atlas) | 1. Wolf coats |
| — | — | — | 2. Scoreboards and teams |
| — | — | 4960–4991 | 3. NBT paths, data and boss bars |
| 31936–31999 | 2270–2279 | 4992–5055 | 4. Command blocks |
| — | — | — | 5. Split-screen and LAN parity |
| — | — | — | 6. Custom skins |
| 32000–32767 | 2280–2299 | 5056–8191, 32 × 32 page layers 42 up | Integrator |

Track 4 used block states 31936–31971 (the three kinds × six facings ×
conditional; item states 31940, 31952 and 31964), item 2270 (the command
block minecart), layers 4992–5004 and minecart kind code 43, and appended
the minecart's creative palette code. Track 1 used no layers: the coats are
on the mob atlas, which grew from 1024 × 512 to 1024 × 1024. Tracks 2, 3, 5
and 6 and the integrator used no IDs or layers. Track 6's `Skin` packet is
LAN tag 13. The LAN protocol is 13.

### v1.6 track reservations

Reserved on 2026-12-06 when the owner approved the [v1.6 plan](roadmap.md#v16-plan-2026-12-06).
v1.5 used block states 31936–31971, item 2270 and layers 4992–5004, so
block states 31972 up, items 2271 up and layers 5005 up are free. The rules
of the v1.2 reservations apply: allocate only inside your row, record what
you used in your verification record (the integrator copies it here), leave
the rest unregistered; the integrator makes appended orderings (sound cues,
particle kinds, entity kinds) contiguous in landing order and bumps the
LAN protocol once. LAN packet tags 15 up are free; a track that needs one
takes it only from its row.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | 15–16 | 1. Data packs |
| — | — | — | — | 2. Functions |
| — | — | — | — | 3. Predicates and item modifiers |
| — | — | 5008–5039 | — | 4. Resource packs |
| — | — | — | 17–18 | 5. v1.5 follow-ups: commands and data |
| — | — | 5040–5071 | 19–20 | 6. v1.5 follow-ups: controller, split-screen and LAN |
| 31972–32767 | 2271–2299 | 5072–8191, 32 × 32 page layers 42 up | 21 up | Integrator |

Track 5 used LAN tag 17 (the `ScoreboardPart` packet); no track used
block states, items or texture layers (Track 4's packs replace existing
layers in place), and tags 15, 16 and 18–20 stay unused. The LAN protocol
is 14.

### v1.7 track reservations

Reserved on 2026-12-07 when the owner approved the [v1.7 plan](roadmap.md#v17-plan-2026-12-07).
v1.6 used LAN tag 17 only, so block states 31972 up, items 2271 up,
layers 5005 up and LAN tags 15, 16 and 18 up are free. The rules of the
v1.2 reservations apply: allocate only inside your row, record what you
used in your verification record (the integrator copies it here), leave
the rest unregistered; the integrator makes appended orderings (sound
cues, particle kinds, entity kinds) contiguous in landing order and bumps
the LAN protocol once.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | 15–16 | 1. Pack recipes and rewards |
| — | — | — | — | 2. Loot and tags from data |
| — | — | 5072–5199 | — | 3. Resource pack models |
| — | — | 5200–6199, 32 × 32 page layers 42–169 | — | 4. Resource pack art, sound and screens |
| — | — | 6200–6231 | 18–19 | 5. World commands |
| — | — | — | 20–21 | 6. Entity and chat commands |
| 31972–32767 | 2271–2299 | 5005–5071, 6232–8191, 32 × 32 page layers 170 up | 22 up | Integrator |

Track 1 used LAN tags 15 and 16 (`PackRecipes`, `PackAdvancements`);
Track 3 used layers 5072–5199 (5199 is the missing texture); Track 4 used
32 × 32 page layers 42–169 and none of its 16 × 16 layers; Track 5 used
LAN tags 18 and 19 (`WorldBorder`, `TickState`) and one layer for the
border's force field, which the integrator moved from 6200 to 5200 (in
Track 4's unused range) so the block array doesn't carry a thousand empty
layers; Tracks 2 and 6 and the integrator used no other IDs, layers or
tags, and no track used block states or items. The block texture array
ends at 5201. The LAN protocol is 15.

### v1.8 track reservations

Reserved on 2026-12-07 when the owner approved the [v1.8 plan](roadmap.md#v18-plan-2026-12-07).
v1.7 left block states 31972 up, items 2271 up, layers 5201 up, 32 × 32
page layers 170 up and LAN tags 20 up free. The rules of the v1.2
reservations apply: allocate only inside your row, record what you used in
your verification record (the integrator copies it here), leave the rest
unregistered; the integrator makes appended orderings (sound cues,
particle kinds, entity kinds) contiguous in landing order and bumps the
LAN protocol once.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | 20–21 | 1. Loot context and gameplay tables |
| — | — | — | 22–23 | 2. Tags in behaviour |
| — | — | 5201–5328 | — | 3. Pack models, round 2 |
| — | — | 5329–5456, 32 × 32 page layers 170–425 | 24 | 4. Pack art and languages |
| — | — | — | 25–26 | 5. Styled text |
| 31972–32099 | 2271–2274 | — | 27–28 | 6. Command leftovers |
| — | — | 5457–5488 | 29–32 | 7. Locator bar and dialogs |
| 32100–32767 | 2275–2299 | 5489–8191, 32 × 32 page layers 426 up | 33 up | Integrator |

Track 2 used LAN tag 22 (`PackTags`); Track 3 used layers 5201–5328;
Track 4 used layers 5329–5335 and none of its 32 × 32 page layers (v1.7's
32 × 32 page path is gone: with high-resolution pack art the whole block
array is built at 32 × 32); Track 5 used LAN tag 25 (`StyledChat`); Track
7 used layers 5457–5488 (5457–5469 original art, the rest for the sprites
packs' waypoint styles name) and LAN tags 29 to 32 (`Waypoint`,
`DialogRegistryPart`, `Dialog`, `CustomClick`). Tracks 1 and 6 and the
integrator used no IDs, layers or tags, and no track used block states or
items. Layers 5336–5456 are unregistered. The block texture array ends at
5489. The LAN protocol is 16.

### v1.9 track reservations

Reserved on 2026-12-08 when the owner approved the [v1.9 plan](roadmap.md#v19-plan-2026-12-08).
v1.8 left block states 31972 up, items 2271 up, layers 5336–5456 and 5489
up, and LAN tags 33 up free. Block states end at 32767
(`STATE_CAPACITY`), so v1.9 has 796. A stairs, slab and wall family takes
89 states here (80 + 5 + 4, as the resin bricks'), and Track 1 has five.
The rules of the v1.2 reservations apply: allocate only inside your row,
record what you used in your verification record (the integrator copies
it here), leave the rest unregistered; the integrator makes appended
orderings (sound cues, particle kinds, entity and mob kinds, effects,
potions, biomes) contiguous in landing order and bumps the LAN protocol
once. Track 5 alone moves new worlds to generation 11.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| 31972–32451 | — | 5489–5552 | — | 1. Ice and calcite blocks |
| 32452–32547 | 2290–2294 | 5553–5600 | 33–34 | 2. Icicles, ice crystals and brittle ice |
| — | 2271–2279 | 5601–5616 | 35–36 | 3. Freezing and the ice ball |
| — | 2280–2284 | 5617–5632 | 37–38 | 4. The frostbite and mob changes |
| — | — | 5633–5648 | 39 | 5. Ice caves |
| 32548–32563 | 2285–2289 | 5649–5664 | 40–41 | 6. Jukebox and gameplay changes |
| — | — | — | 42–43 (42 `PackSoundSets`; 43 unused) | 7. Packs and commands ([record](verification/2026-12-08-v1.9-track-7-packs-commands.md)) |
| — | — | 5665–5680 | 44 | 8. Presentation and accessibility |
| 32564–32767 | 2295–2319 | 5681–8191 | 45 up | Integrator |

Track 8 used none of its row: no block state, item, texture layer or LAN
tag ([record](verification/2026-12-08-v1.9-track-8-presentation-accessibility.md)).

Block items take their IDs from their blocks (`Item::from_block`), so
only the ice ball, the frostbite spawn egg, the Flurry disc and any item
forms a track needs come from the item column. Layers 5336–5456 stay
unregistered.

Track 1 used (2026-12-08, [record](verification/2026-12-08-v1.9-track-1-ice-calcite-blocks.md)):
block states 31972–32339 in `world::ice_calcite` (31972–31980 the full
blocks, with the calcite pillar's y, x and z axes at 31975–31977;
31984–32303 the stairs of packed ice bricks, snow bricks, polished calcite
and polished calcite bricks, 80 each; 32304–32323 their slabs;
32324–32339 their walls), leaving 31981–31983 and 32340–32451
unregistered; texture layers 5489–5498, leaving 5499–5552 unused; no item
IDs and no LAN tags. It appended four `slab_stair_states` families, wall
families 8–11 after generation 5's, and `BlockTag::WallSideShapeOverride`,
and inserted the `chiseled_soulshale` and `packed_ice` sound sets into the
sorted `audio::block_sounds::FAMILIES`, which moves every later set's
index. Its stairs and walls are the first shaped blocks to draw layers
from 4096, so a plain detail quad (a box face, rail or frogspawn) now
keeps layer bit 12 in word 0 bit 31, and `chunk.wgsl` works out the
diagonal that bit held from the quad's light words (`mesh.rs`'s
`WORD_DETAIL_LAYER_BIT_12`).

Track 2 used block states 32452–32507 (`world::ice_blocks`: icicles
32452–32491, ice crystals 32492–32503, brittle ice 32504–32507) and
texture layers 5553–5570; 32508–32547 and 5571–5600 stay unregistered.
Its three items are block items, so it used no item IDs, and it used no
LAN tags. It appended `IcicleLand`, `BrittleIceCrack`, `IceAmbient` and
`IceCrystalAmbient` to the sound cues, the `DoesNotBreakBrittleIce` entity
tag and four block tags to `datapack::game_tags`, and seven families to
`audio::block_sounds` ([record](verification/2026-12-08-v1.9-track-2-icicles-crystals-brittle-ice.md)).

Track 3 used items 2271–2275 (the Freezing and long Freezing potions
2271–2272, their splash potions 2273–2274, the ice ball 2275), no texture
layers (its icons are in the item and effect icon arrays, and the freezing
particle's six sprites take particle sprite slot 30) and no LAN tags; it
appended `Effect::Freezing`, the two potions, `thrown::Kind::IceBall`
(saved id 8), `particles::Kind::Freezing` and three sound cues
([record](verification/2026-12-08-v1.9-track-3-freezing-ice-ball.md)).

Track 4 used item 2280 (the frostbite spawn egg; 2281–2284 stay
unregistered), texture layer 5617 (the frostbite's frost crust,
`model::FROST_TEX`; 5618–5632 stay unused) and no LAN tags (37–38 stay
free: the frostbite syncs through its mob kind, and the freezing shake
through the mob's look). It appended `MobKind::Frostbite`,
`model::Pattern::Frost`, `EntityEvent::FrostWalk` and
`EntityEvent::ThrowIceBall`, the hostile goal `IceBall`, the sulfur cube's
`Cold` archetype, the voice and step cue `Frostbite`, the creature step
texture `Frost`, the damage cause `FROSTBITE_ICE_BALL` and five sound cues
(`ZombieConvertedToFrostbite`, `FrostbiteConvertedToZombie`,
`DrownedConvertedToZombie`, `ParrotImitateFrostbite`, `FrostbiteThrow`)
([record](verification/2026-12-08-v1.9-track-4-frostbite.md)).

Track 5 used no block states, items, layers or LAN tags (layers
5633–5648 and tag 39 stay free). It took world generation 11 and
appended `Biome::IceCaves` (after `SulfurCaves`), the atmosphere, tint
and climate tables' ice caves rows, the
ice-cave ore table (salts `0x1CE0_0001`–`0x1CE0_0015`, pocket
`0x1CE0_9C4E`) and five `java_placed` entries ([record](verification/2026-12-08-v1.9-track-5-ice-caves.md)).

Track 6 used block states 32548–32549 (the jukebox with
`playlist_mode=true`), item 2285 (`music_disc_flurry`), layers 5649
(`jukebox_bottom`) and 5650 (the Flurry icon), and no LAN tag; it
appended Flurry to `Item::all_items()` and `SONGS`, `jukebox::t26::END`
to `ENDS2` and `Used::Mudded` to the session's use results
([record](verification/2026-12-08-v1.9-track-6-jukebox-gameplay.md)).

### v1.10 track reservations

Reserved on 2026-12-10 when the owner approved the [v1.10 plan](roadmap.md#v110-plan-2026-12-10).
v1.9 left block states 32550 up, items 2276–2279, 2281–2284 and 2286 up,
layers 5651 up and LAN tags 33–41 and 43 up free. The rules of the v1.2
reservations apply: allocate only inside your row, record what you used in
your verification record (the integrator copies it here), leave the rest
unregistered; the integrator makes appended orderings (sound cues,
particle kinds, entity and mob kinds, effects, biomes) contiguous in
landing order and bumps the LAN protocol once. Only Track 8 may move new
worlds to generation 12.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | 43–46 | 1. Per-player dimensions |
| — | — | 5652–5667 | 47–48 | 2. LAN and UI leftovers |
| — | 2295–2299 | 5668–5683 | 49–50 | 3. Mob AI leftovers |
| — | 2300–2304 | 5684–5779 | 51 | 4. Textured mobs, round 3 |
| 32550–32599 | 2305–2309 | 5780–5811 | 52–53 | 5. Block, particle and sound polish |
| — | — | — | 54–55 | 6. Command leftovers |
| 32600–32649 | 2310–2314 | 5812–5827 | 56–57 | 7. Pack and loot leftovers |
| 32650–32699 | 2315–2319 | 5828–5859 | 58 | 8. Worldgen leftovers |
| 32700–32767 | 2320 up | 5860–8191 | 59 up | Integrator |

No track used its row (2026-12-10, the [track records](roadmap.md#v110-plan-2026-12-10)):
every block state, item ID, texture layer and LAN tag above stays
unregistered. Appended orderings, none saved by index: Track 4's 22 mob
atlas textures after `WOLF_COLLAR_BABY`; Track 5's `Cue::TrialOmenAdded`,
`particles::Kind::FallingDust` (index 40), `MobSound::EntitySplash`, the
`EMISSIVE` light-class bit and two `block_item_sprites::ITEMS` entries;
Track 6's `Payload::VillagerVariant` (saved by name); Track 7's block tag
(79 to 101) and item tag (45 to 89) variants and two item components;
Track 8's `Generation::V12` and `Feature::CampCushion`. The LAN protocol
is 18.

### v1.11 track reservations

Reserved on 2026-12-11 when the owner approved the [v1.11 plan](roadmap.md#v111-plan-2026-12-11).
v1.10 left block states 32550 up, items 2276–2279, 2281–2284 and 2286 up,
layers 5651 up and LAN tags 33–41 and 43 up free. The rules of the v1.10
reservations apply.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | 43–44 | 0. Foundation |
| — | — | — | 45–46 | 1. Configuration and lifecycle |
| — | — | — | 47–49 | 2. Players and permissions |
| — | — | 5652–5667 | 50–52 | 3. Saved servers |
| 32550 up | 2276 up | 5668 up | 53 up | Integrator |

Used (2026-12-11, the [track records](roadmap.md#v111-plan-2026-12-11)):
Track 3's LAN tags 50 (status request), 51 (status response) and 52
(ping); every other block state, item ID, texture layer and LAN tag above
stays unregistered. The LAN protocol is 19.

### v1.12 track reservations

Reserved on 2026-12-14 when the owner approved the [v1.12 plan](roadmap.md#v112-plan-2026-12-14).
v1.11 left block states 32550 up, items 2276–2279, 2281–2284 and 2286 up,
layers 5651 up (`tex::COUNT` is 5651) and LAN tags 33–41, 43–49 and 53
up free. The rules of the v1.10 reservations apply: allocate only inside
your row, record what you used in your verification record (the
integrator copies it here), leave the rest unregistered; the integrator
makes appended orderings (sound cues, particle kinds, entity and mob
kinds, mob atlas textures, effects) contiguous in landing order and bumps
the LAN protocol once. No track moves new worlds to another generation.
The mob atlas ([`skins.rs`](../src/entity/model/skins.rs), 1024 × 1024,
about 832 rows used after the graphics overhaul) is shared by Tracks 3
and 4: Track 4 owns growing `ATLAS_H` if their textures don't fit, and
Track 3 appends its textures without growing it.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | — | 0. CI reliability |
| — | — | — | 53–55 | 1. Players in other dimensions |
| — | — | — | 56–58 | 2. Dedicated server leftovers |
| — | — | 5651–5666 | 59 | 3. Textured mobs, Nether and End |
| — | — | 5667–5682 | 60 | 4. Textured mobs, horses and llamas |
| — | 2286–2290 | 5683–5698 | 61–62 | 5. Mob AI leftovers |
| — | 2291–2295 | 5699–5714 | 63–64 | 6. Text and command leftovers |
| 32550–32599 | 2296–2300 | 5715–5746 | 65–66 | 7. Block, item and screen polish |
| 32600–32619 | — | — | 67 | 8. Owner decisions 6 and 13 |
| 32620 up | 2276–2279, 2281–2284, 2301 up | 5747 up | 33–41, 43–49, 68 up | Integrator |

Used (2026-12-14, the [track records](roadmap.md#v112-plan-2026-12-14)):
Track 1's LAN tag 53 (the player list), Track 2's tags 56 (command
suggestion request) and 57 (its answer) and Track 4's texture layers
5667–5669 (the mount screen's slot sprites), which grow the block array
to 5670 layers with 5651–5666 unused. Every other block state, item ID,
texture layer and LAN tag above stays unregistered. Appended orderings,
none saved by index: Track 4's 68 mob atlas textures after
`FROSTBITE_OUTER_LAYER`, then Track 3's 21 (`ENDERMAN` to
`STRIDER_COLD_BABY`), with `ATLAS_H` grown to 2048 by Track 4; Track 2's
`"locate"` root and `Cmd::Locate`; Track 6's four `display::PARTICLES`
names and the `"lore"` component in `inventory::extra::MODELLED`. The
[command discovery follow-up](roadmap.md#v112-command-discovery) advances
the [LAN protocol](lan.md#authority-and-wire-format) from 20 to 21 for a
list of replacements in tag 57. No new tags or saved IDs are needed.

### Three-month build starting 2026-12-21

The [follow-up work](roadmap.md#three-month-build) advances the
[LAN protocol](lan.md#authority-and-wire-format) once to 22. The State
packet (5) carries [appearance](verification/2026-12-21-lan-appearance.md),
so reserved tag 59 remains unused. Tag 60 carries the four lines of a
[sign edit](verification/2026-12-21-sign-interactions.md) and its editor
serial. Tag 61 carries a [lectern page](verification/2026-12-21-books-lore.md).
Tag 62 remains unused. No content, terrain generation or saved enum
numbers were allocated. The optional sign `sx:` record supplements the
old text records. Book resolution and lore use the existing stack fields.

### v1.13 track reservations

Reserved on 2026-12-22 for the [v1.13 plan](roadmap.md#v113-plan-2026-12-22).
The rules of the v1.12 reservations apply. The three `mods` ranges are not
content numbers: they are handed out at launch, differ between sets of mods
and are never saved ([design](mods.md#custom-blocks-and-items)), so no
release may register content in them. States 23373–24575 were the unused end
of v0.12's copper reservation. States 24512–24575 and item 8191 are kept from
mods for the placeholders of what isn't installed; item 8191 is also the
number every mod item has in a save, next to its name
([format](saves.md#blocks-and-items-of-mods)).

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| 23373–24575 (mods) | 4096–8191 (mods) | 5747–6770 (mods; 5747 is the placeholder) | — | 1. Custom blocks and items |
| 32620–32639 | 2301–2310 | 5670–5700 | — | 2. Java 26.4.1 |
| — | — | — | 67 | 3. Custom mobs |
| — | — | — | 68–70 | 4. Screens and sounds |
| — | — | fills the mods range | — | 8. Mod packs and art |
| — | — | — | 71–72 | 10. Client mods |
| — | — | — | 62–66 | 11. Multiplayer (used 62–64: the host's mods, the guest's mods, a mod's message; 65 and 66 free) |
| 32640 up | 2276–2279, 2281–2284, 2311–4095, 8192 up | 5701–5746, 6771 up | 33–41, 43–49, 73 up | Integrator |

Used (2026-12-22, the [track records](roadmap.md#v113-plan-2026-12-22)):
Track 1's three mods ranges, with their placeholders, and Track 11's LAN
tags 62 (the host's mods), 63 (the guest's mods) and 64 (a mod's message).
Every other block state, item ID, texture layer and LAN tag above stays
unregistered: Java 26.4.1 added no content, and mods' menus and custom
mobs travel in the State packet (5). The
[LAN protocol](lan.md#authority-and-wire-format) is 23.

### v1.14 track reservations

Reserved on 2026-12-22 for the [v1.14 plan](roadmap.md#v114-plan-2026-12-22).
The rules of the v1.12 reservations apply: allocate only inside your row,
record what you used in your verification record, and leave the rest
unregistered. The integrator makes appended orderings (sound cues, particle
kinds, mob kinds, mob atlas textures) contiguous in landing order and sets the
LAN protocol to 24. Every track may add optional fields to the State packet
(5). Block states end at 32764, because 32765–32767 are test shapes and an item
id of `0x8000` and up is a block. 32704–32764 are kept for the
[v1.15 proposal](roadmap.md#v115-proposal)'s technical blocks.

| Block states | Item IDs | Texture layers | LAN tags | Track |
| --- | --- | --- | --- | --- |
| — | — | — | 33 | 0. World options |
| 32550–32611 | — | 5670–5679 | — | 1. Blocks that hang, lie and turn |
| 32612–32699 | — | 5680–5684 | — | 2. Leaves and growth |
| 32700–32703 | — | — | — | 3. Hazards, lava and the void |
| — | — | — | 34 | 4. Nights |
| — | — | — | 35 | 5. Small mob rules |
| — | 2286–2295 | 5685–5689 | 36 | 6. Items and tooltips |
| — | — | 5690–5694 | 37 | 7. Hands, view and HUD |
| — | — | 5695–5704 | 38 | 8. Particles |
| — | — | — | 39 | 9. Keys, debugging and spectators |
| — | — | mob atlas only | — | 10–13. Textured mobs |
| — | — | — | — | 14–18 |
| 32704 up | 2276–2279, 2281–2284, 2296–4095, 8192 up | 5705–5746, 6771 up | 40, 41, 43–49, 65, 66, 73 up | Integrator |

The mob atlas ([`skins.rs`](../src/entity/model/skins.rs), 1024 × 2048) is
shared by tracks 10 to 13. Each appends one run of textures after
`STRIDER_COLD_BABY`, keeps its sizes, paths and paint in modules of its own
and raises `ATLAS_H` only as far as its own textures need. The integrator joins
the runs in the order 10, 11, 12, 13 and sets the final height.

Used (2026-12-23, the [track records](roadmap.md#v114-plan-2026-12-22)):

- Block states: Track 1's 32550–32606 (wall torches, sideways deepslate and
  muddy mangrove roots, open barrels, turned petals and leaf litter), Track
  2's 32612–32667 (leaves placed, cut off and wet), 32676–32690 (cactus ages)
  and 32691–32696 (bamboo that has stopped growing), and Track 3's
  32700–32703 (lava's odd levels). 32607–32611, 32668–32675 and 32697–32699
  stay unregistered.
- Texture layers: Track 1's 5670–5675, Track 6's 5685–5689 (a potion's or
  tipped arrow's liquid, tinted), Track 7's 5690 (the view under water), a
  cactus's underside in 5695 and Track 19's beacon beam in 5701.
- LAN tag 37 (Track 7: a connection's delay). World options are a last field
  of `Welcome`, and everything else new is an optional field of the State
  packet (5). Tag 38 is still free. The
  [LAN protocol](lan.md#authority-and-wire-format) is 24.
- Mob atlas: 22, 44, 96 and 77 textures of Tracks 10 to 13, in that order,
  then 2 projectiles (536–537), Track 19's 7 of what flies (538–544) and 62 of
  what stands (545–606). Tracks 10 to 12 alone filled 1024 × 2048, so the atlas
  is now 2048 × 1792; 2048 is the widest texture every supported GPU takes.
- Entity shader materials 12 (see-through layers) and 13 (name tags).
- No item ID. The Nether's and the End's biomes and The Void joined the end of
  `Biome`, which saves store by name.

## v1.15 ID reservations

The [player-made worlds work](roadmap.md#v115-proposal) starts from
`41ace746`. The following ranges follow the IDs actually used by v1.14.
The three high test shapes at 32765–32767 and the mod ranges stay separate.

| Block states | Items | Texture layers | LAN tags | Use |
| --- | --- | --- | --- | --- |
| 32704–32705 | — | 5705–5736 shared by these five blocks | — | Barrier, dry and wet |
| 32706–32737 | — | — | — | Light, 16 levels dry then wet |
| 32738 | — | — | — | Structure void |
| 32739–32742 | — | — | 40 | Structure block, Save, Load, Corner and Data |
| 32743–32754 | — | — | 41 | Jigsaw, twelve orientations |
| — | 2296 | 5737 reserved, unused | — | [Debug stick](verification/2026-12-24-v1.15-debug-stick.md), using the stick sprite |
| — | — | — | 43 | Custom dimension definitions |

Protocol 25 covers the new packets and entity data together. Entity shader
materials 14–17 are reserved for display entities. The command-only giant
uses mob index 89, appended after Frostbite in `MobKind::ALL`. Custom dimension IDs
are namespaced strings in saves. The built-in dimensions keep their names,
folders and numeric codes.

The [1.15 audit](verification/2026-12-27-v1.15-audit.md) appends four
copper trumpet sounds at keys 2038–2041, in oxidation order. The
previous 2,038 sound keys retain their meanings. New worlds use
generation 13. The [terrain checks](../src/world/terrain/golden_v5.rs)
keep the generation 12 baseline alongside the new mansion steps and
heightmap placement rules. Regenerating an unedited row uses built-in
heightmap and support tags in generation 13, even after a pack reload.
See [save compatibility](saves.md) for
unfinished bubble columns and first trips through End gateways.

## Assessment branch ID reservations

The assessment inspected `main` and retained v0.7 `f5bf0d1` before allocating
these ranges. Preserve their meanings; do not reuse the unused patterned slots.

| Block states | Meaning |
| --- | --- |
| 2160–2164 | Hanging mangrove propagule ages 0–4 |
| 2200–2222 | Pale oak stairs/slab/fence/gate/door states |
| 2223–2245 | Bamboo stairs/slab/fence/gate/door states |
| 2246–2268 | Bamboo mosaic layout; only stairs/slab 2246–2250 are registered |
| 2269–2298 | Pale oak trapdoor/button/pressure plate states |
| 2299–2328 | Bamboo trapdoor/button/pressure plate states |
| 2360–2365 | Mud brick stairs/slab/wall |
| 2366–2371 | Prismarine stairs/slab/wall |
| 2372–2377 | Prismarine brick stairs/slab; 2377 is reserved, unregistered |
| 2378–2383 | Dark prismarine stairs/slab; 2383 is reserved, unregistered |
| 2400–2415 | Wall amethyst buds/clusters (GEN-02): facing south, north, east, west × small, medium, large, cluster |

| Item ids | Meaning |
| --- | --- |
| 1000–1039 | Retained v0.7 animal items |
| 1040 | Turtle helmet |
| 1041–1046 | Audit potion and splash-potion slots |
| 1047 | Enchanted golden apple (Java 26.3 `ENCHANTED_GOLDEN_APPLE`; 1041 was already an audit potion slot) |
| 1048–1049 | Unallocated; keep free |
| 1050–1069 | Java 26.3 copper equipment: tools 1050–1054 (pickaxe, shovel, axe, hoe, sword), copper nugget 1055, armor 1056–1059 (helmet, chestplate, leggings, boots); 1060–1069 reserved (spears) |

Texture layers 1753–1758 append pale oak/bamboo doors and trapdoors; existing
layer meanings remain intact. These definitions inherit the existing shaped
block representation; adding the family is not proof of complete Java state,
lighting or waterlogging parity. See the [content/resource evidence](verification/2026-10-12-content-and-assets.md).

## Focused application and simulation modules

`src/agent/command.rs` owns syntax, coordinates and completion;
`src/agent.rs` owns execution and timed inputs. Java's commands with target
selectors are in `src/commands/` (v1.4): they run on a borrowed view of the
players and loaded levels, and `src/app/server_commands.rs` builds it and
applies what they ask of the game for the host, LAN guests and agents. Entity tick coordination is in
`src/entity/lifecycle.rs` and population/cage activation in
`src/entity/spawning.rs`; individual AI/animal/mount systems retain their
existing modules. `src/entity/chunk_storage.rs` moves entities whose storage
chunk unloads out of the level and back when it loads (Java's per-chunk
entity sections); stored entities are saved in the dimension's existing
entity properties ([evidence](verification/2026-10-17-entity-storage.md)). Application startup, disk-save assembly, fixed gameplay
steps and client action adapters are in `src/app/startup.rs`, `save.rs`,
`tick.rs` and `player_actions.rs`; `src/app/levels.rs` runs the dimensions
the host isn't in ([levels the host isn't in](#levels-the-host-isnt-in-v10-final-f11)),
on `src/world/tickets.rs`. Window events and frame rendering remain
in the coordinator. Controller/CLI/desktop action ownership is a separate,
ongoing extraction; moving a file alone does not complete STR-03.
`src/session/placement.rs` owns validated block placement and actor outcomes;
`src/content/placement.rs` maps existing door-family states without adding IDs.
Client/CLI adapters retain other item interactions and presentation. See the
[placement evidence and remaining boundaries](verification/2026-10-13-shared-placement.md).

Turtle equipment uses standalone item **1040** for the turtle helmet.
The retained v0.7 animal reservation 1000–1039 remains untouched. Potion indices
36–38 append normal/long/strong Turtle Master. Their normal items reserve
1041–1043 and splash items 1044–1046, because the old ranges are full. Existing potion/item meanings
stay unchanged. The [turtle equipment report](verification/2026-10-12-turtle-equipment.md)
records the accompanying implementation and acceptance evidence.
