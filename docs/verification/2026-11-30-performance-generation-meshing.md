# Generation, meshing, mob and lighting performance (2026-11-30)

[← Documentation index](../README.md) · [Development: Boat checks](../development.md#boat-checks) · [Headless tick benchmark](../development.md#headless-tick-and-streaming-benchmark)

- **Branch:** `t3/perf-generation-meshing`, from `t3/prep-release-1-0` at
  `ae12ed6d` (the size reduction, #131, merged); first written on `225392f2`
  and moved onto `ae12ed6d` before any measurement.
- **What:** six speed-ups that two measure-only investigations (GPT-6.2 Sol
  and Gemini 4 Neon, on `1d568c3a`) prototyped and the owner approved,
  implemented for real. None changes what the game generates, lights,
  meshes or simulates.
- **Where measured:** Boat `large` sandboxes (8 vCPU, 16 GB, x86_64 Linux,
  `rustc 1.100.0`), `ci` profile. Times are CPU time on that machine, not
  frame times on the reference Mac; compare rows within one sandbox only.
- **Status:** items 1 to 4 implemented, their output proven identical by
  digest and each measured faster beyond noise; items 5 and 6 measured no
  gain beyond noise and were reverted. Nothing here is player evidence. No
  agent played the game.

## Summary

| # | Item | Output | A/B (median, before → after) | In |
|---|---|---|---|---|
| 1 | Nether biome reuse (generation 7) | identical | Nether generation 7.27 → 0.87 ms/chunk (−88%); Nether streaming at rd 8 −61% | yes |
| 2 | Carved-terrain read memo, borrowed provider lists | identical | hotspot generation −31%; streaming −36% (rd 8), −32% (rd 12), −58% (hotspot, rd 8) | yes |
| 3 | Meshing fast path | identical, 442,191 quads | meshing 1.215 → 0.833 ms/chunk (−31%) | yes |
| 4 | Collision class table, O(1) spawn surface check | identical | `entities` mob phase −24%, tick −21%; `village` mob phase −11%, tick −4% | yes |
| 5 | Lighting flood reads, idle mesh passes | identical | light initialization −1.7% ± 12.3% over 13 pairs: noise | **no** (reverted) |
| 6 | Per-cell structure lookup for spawning | identical | no change in any tick scene or in the lookup timed alone | **no** (reverted) |

Items 1 to 4 together on the final merged tree: `1e5c355f` with the
probe against the branch's final code, 3 pairs:

| Measure (sandbox 3) | Merged base | Final head | Change |
|---|---|---|---|
| Nether generation, ms/chunk | 4.885 [4.849–4.929] | 0.691 [0.686–0.718] | −86% (7.1×) |
| Overworld generation round spawn, ms/chunk | 2.792 [2.790–2.794] | 2.663 [2.645–2.671] | −5% |
| Overworld generation at the hotspot, ms/chunk | 6.786 [6.731–6.818] | 4.412 [4.383–4.440] | −35% |
| Meshing, one thread, ms/chunk | 1.047 [1.030–1.051] | 0.718 [0.708–0.721] | −31% (442,191 quads in both) |
| Light initialization, ms (no shipped item) | 78.37 [75.68–82.40] | 77.44 [75.64–82.87] | within noise |
| Nether streaming, rd 8, s | 1.978 [1.947–2.099] | 0.769 [0.758–0.783] | −61% |
| Streaming round spawn, rd 8, s | 5.440 [5.278–5.551] | 3.472 [3.413–3.530] | −36% |
| Streaming round spawn, rd 12, s | 34.685 [34.646–35.075] | 19.648 [19.204–19.823] | −43% |
| Streaming at the hotspot, rd 8, s | 22.115 [21.829–22.153] | 8.158 [8.053–8.218] | −63% |
| `entities`: mob phase, mean, ms | 2.292 [1.976–2.369] | 1.666 [1.599–1.748] | −27% |
| `entities`: whole tick, mean, ms | 3.809 [3.063–3.928] | 3.033 [2.832–3.120] | −20% |
| `village`: mob phase, mean, ms | 2.050 [1.807–2.280] | 1.752 [1.630–1.754] | −15% |
| `village`: whole tick, mean, ms | 3.094 [2.712–3.884] | 3.041 [2.587–3.080] | within noise |
| `streaming`: mob phase, mean, ms | 2.162 [1.987–2.180] | 1.884 [1.762–1.889] | −13% |
| `streaming`: whole tick, mean / max, ms | 4.013 / 14.60 | 3.793 / 14.72 | within noise |
| Scene load (`entities`, `village`, `streaming`), ms | 5908 / 4506 / 5566 | 3703 / 3299 / 3517 | −37% / −27% / −37% |

Against the investigations' prototypes on `1d568c3a`: Nether generation
7.7× there, 7.1–8.4× here; streaming −33% (rd 8) and −45% (rd 12) there,
−32% to −43% here; the hotspot area's load 36.3 → 16.6 s there (−54%), its
streaming −58% to −63% here; meshing −35 to −37% there, −31% here; the mob phase
−16 to −22% there, −11 to −27% here. Their light initialization (−15%) and
the structure-search spikes didn't reproduce here (items 5 and 6).

## How it was proved and measured

### The output digests

`src/perf_probe.rs` (ignored tests) digests, with FNV-1a:

- **Generation:** the block IDs and structure features of every chunk in
  5 × 5 columns round spawn and 3 × 3 more in a second area per dimension
  (the Overworld's is the v1.0 soak's slow stretch of seed 12345 at
  x 10,400, z −2,575), in every row, for generations 1 to 7, in the
  Overworld, the Nether (7 × 7 and 5 × 5 columns) and the End, on seeds 0
  and 12345: 84 digests. Generation 7 also on `golden_v5`'s pinned sets
  (seeds 12345 and 42: each dimension's nearest villages, outposts,
  cities, chambers, mansions, monuments, shipwrecks, camps, fortresses,
  bastions and End cities, whole): 12 more.
- **Light and meshes:** gameplay block and sky light of every cell, and
  every packed quad and pass count, of seed 12345's 5 × 5 inner columns
  round spawn (Overworld, 7 × 7 loaded) and 3 × 3 (Nether, 5 × 5 loaded),
  lit and meshed as `--bench` does.
- **Ticks:** 400 ticks of the headless benchmark's `entities` scene (160
  mobs on a stone platform) and `village` scene (the nearest plains village,
  natural spawning on), seed 12345 at render distance 4, from settled light:
  the mob count, every mob's kind, id, position, velocity, angles and
  health, every saved entity property (`Entities::save_props`) and every
  block, block light and sky light in a 96 × 72 × 96 box round the scene.

The digests of the base were pinned (`PINNED` in `src/perf_probe.rs`), so
the probe now fails if any of them moves:

```sh
scripts/boat-check.sh -- 'cargo test --profile ci --locked --lib perf_probe::probe_ -- --ignored --test-threads 8'
```

**Results.** The base's 110 digests were taken on `ae12ed6d` with the
probe and pinned. The digests below were all taken, each build's in its own
run:

| Build | 106 digests (generation, golden sets, light, meshes, `entities` ticks) | Tick digests, one worker, 3 runs each |
|---|---|---|
| base (`ae12ed6d` + probe), twice | pinned | pinned (all 3 runs equal) |
| + item 1 | equal | equal |
| + item 2 | equal | equal |
| + item 3 | equal | equal |
| + item 4 | equal | equal |
| + item 5 (dropped) | equal | equal |
| + item 6 (dropped) | equal | equal |
| merged base (`1e5c355f` + probe) | equal (all 110, through the one-worker switch) | equal |
| merged head, items 1–4 and 6 | equal (all 110) | equal |
| final head, items 1–4 | equal (all 110; the probe's own pin check passed) | equal |

So the size reduction (#131) and the dependency upgrade merged since
moved no digest either.

**The village scene needs one worker.** The first runs digested the tick
scenes with the game's usual worker pool, and the `village` scene's mob
digests differed from run to run of one build (three different values in
the first eight runs, spread over the base and the items alike): with
several workers, chunks, and the villagers and other mobs they hold,
install in whichever order the workers finish, which reorders the mob list
and so every later random draw. Pinned to one CPU (`taskset -c 0`, so one
worker whose results arrive in submission order) each build gave the same
digests on every run, base and items alike; 36 such runs (3 of each build
in the table, and 6 more of item 3's) went into the table above. The
probe now gives its tick worlds one worker itself (a test-only
thread-local in `src/workers.rs`), and the merged base and the final head
reproduce the pinned values that way.

### The A/B runs

Each item was measured against the build just before it (the items stack
in order), alternating the two builds on one sandbox with nothing else
running on it, three pairs per measurement unless an item's table says
more. Sandbox 1 (this worktree's `boat-check` sandbox) measured items 1 to
3, sandbox 2 (`voxelcraft-perf-ab2`) items 4 to 6, and sandbox 3
(`voxelcraft-perf-final`) the merged tree; numbers compare only within
one sandbox. The timings are ignored tests in
the same file (`perf_probe::time_*`), each in a process of its own, and
the tick scenes are `voxelcraft --bench-tick SCENE --bench-seconds 30
--bench-warmup 5` (render distance 8, seed 12345):

| Timing | What it does |
|---|---|
| `time_nether_generation` | generation 7 Nether chunks, 7 × 7 columns round spawn, one thread (ms per chunk) |
| `time_overworld_generation` | generation 7 Overworld chunks, 5 × 5 columns round spawn and 3 × 3 at the hotspot, one thread |
| `time_light_and_meshing` | `--bench`'s gameplay light initialization of 7 × 7 columns, then single-thread meshing of the inner 5 × 5 |
| `time_stream_*` | `--bench`'s streaming pipeline on the worker pool: everything within the render distance generated, lit and meshed (seconds) |
| `time_structure_lookups` | spawning's structure lookup alone, once a tick on a flight, with the shared structure cache churned (item 6) |

```sh
# per build: the game and the lib test binary, then for example
libtest --ignored --exact --test-threads 1 --nocapture perf_probe::time_nether_generation
voxelcraft --bench-tick village --bench-seconds 30 --bench-warmup 5
```

## The items

### 1. Nether biome reuse (generation 7)

Generation 7's surface rules read the biome through Java's fuzzy zoom
(`NetherBiomeSource::zoomed`) at every solid block, and each read sampled
the four climate noises of the chosen quart. The zoom always picks one of
the four quart columns round the block (`(x − 2) >> 2` or one more, the
same for z; the Nether's biomes have no height), so `zoomed` now reads
those four labels from a per-thread memo of `NetherBiomeSource::quart`
and returns the shared label when all four agree, running the original
zoom only at a border. The memo is direct-mapped, 4,096 entries (a
256-block square of quarts, 96 KiB a thread), keyed by seed and quart; a
label is a pure function of the two, so a hit is what `quart` returns.
New test: `zoomed_matches_the_unmemoised_zoom` (every block of a 600 ×
200 area on two seeds read alternately, at varying heights, against the
plain zoom).

**Digests:** all 106 multi-worker digests (generation, golden sets,
light, meshes, `entities` ticks) of item 1's build equal the base's, and
its one-worker tick digests equal the base's in three runs out of three.

**A/B** (base → item 1, sandbox 1, 3 pairs; median [range]):

| Measure | Before | After | Change |
|---|---|---|---|
| Nether generation, ms/chunk | 7.270 [7.025–7.284] | 0.867 [0.865–0.895] | −88% (8.4×) |
| Nether streaming, rd 8, s | 2.862 [2.825–2.885] | 1.126 [1.040–1.160] | −61% |

### 2. Carved-terrain reads and feature data (generation 7)

Feature placement reads the terrain under the features through
`Base::block` (`src/world/java_placed.rs`), which ran `Carved::block`'s
cave, ravine and aquifer tests (`Caves::carved_at`) for every read, and
sculk patches, vein spreads and ore blobs read the same cells many times.
`Base` now remembers each read below its snapshot check: everything it
answers is the carved terrain and its painted strata, which no feature
write changes (writes go to `Overlay` and `Scratch` above it). The memo
lives as long as the `Base` (one Java chunk's decoration, or one chunk's
older-generation placement) and is cleared if it reaches 2²⁰ cells.
`BlockStateProvider`'s weighted and rule-based providers
(`java_feature::provide`) borrow their `entries` and `rules` arrays instead
of cloning them, in the same order with the same random calls.

**Digests:** all 106 equal the base's; one-worker ticks equal in 3 of 3.

**A/B** (item 1 → item 2, sandbox 1, 3 pairs):

| Measure | Before | After | Change |
|---|---|---|---|
| Overworld generation round spawn, ms/chunk | 3.564 [3.437–3.999] | 3.295 [3.189–3.697] | −8% (ranges overlap) |
| Overworld generation at the hotspot, ms/chunk | 8.304 [7.538–8.641] | 5.767 [5.222–5.804] | −31% |
| Streaming round spawn, rd 8, s | 7.647 [6.566–7.661] | 4.908 [4.301–5.252] | −36% |
| Streaming round spawn, rd 12, s | 41.133 [40.983–47.498] | 27.805 [25.601–29.618] | −32% |
| Streaming at the hotspot, rd 8, s | 27.314 [25.921–29.230] | 11.542 [10.275–11.587] | −58% |

### 3. Meshing fast path

`mesh_region`'s face sweep sent every cell of every face pass through the
general path. A per-state table (`sweep_classes`, one byte for each of the
32,768 states, built once) now settles two kinds of cell before it: cells
that draw nothing (render kind `Invisible`, no fluid, not waterlogged:
air, light blocks, barriers) and plain opaque cubes (kind `Opaque`, no
fluid, not waterlogged, no baked cube model) whose neighbour on that face
is opaque as the sweep sees it (`water_view`). Both are cells the general
path gives no quad and collects nothing for. Fluids, waterlogged blocks,
portals, beds and vaults, pistons and observers, cross and shaped blocks
still take the general path. New test: `sweep_classes_take_only_plain_cells`.

**Digests:** all 106 equal the base's (the mesh digest covers every
packed quad word and each pass's per-face counts); one-worker ticks equal
in 3 of 3.

**A/B** (item 2 → item 3, sandbox 1, 3 pairs):

| Measure | Before | After | Change |
|---|---|---|---|
| Meshing, one thread, ms/chunk | 1.215 [1.210–1.247] | 0.833 [0.795–0.865] | −31% |
| Packed quads | 442,191 | 442,191 | identical |
| Light initialization, ms (not targeted) | 118.8 [117.6–124.2] | 116.8 [92.9–118.8] | within noise |

### 4. Mob collision and the spawn check

`physics::cell_boxes_context` ran seven special-block tests (extended
pistons, scaffolding, powder snow, bamboo, speleothems, pitcher plants,
moving blocks) on every cell a moving box touches, air and full cubes
included. A per-state table (`cell_classes`) now settles the states none of
them, nor honey or a shaped block, can take: no collision, or one box
`Block::height` tall; every other state takes the general path
(`cell_boxes_general`), unchanged. New test:
`collision_classes_match_the_general_path` (every settled state, in three
collision contexts, against the general path).

Natural spawning's per-chunk check, `world_surface(x, z).is_some()`, scanned
the column down from the top every tick for every chunk round each player.
`World::has_world_surface` answers from the column's sky heightmap when it
holds a block (only a block stops sky light; the heightmap is kept with
every edit in sky-lit dimensions) and scans only columns whose heightmap
is empty, and in the Nether and End. New test:
`has_world_surface_agrees_with_the_surface_scan` (loaded and unloaded
columns, and a column dug to the void and refilled).

**Digests:** all 106 equal the base's; one-worker ticks equal in 3 of 3
(the `village` scene spawns naturally, so its digests cover the new
surface check and, with the `entities` scene, the collision table).

**A/B** (item 3 → item 4, sandbox 2, 3 pairs; `--bench-tick`, ms):

| Measure | Before | After | Change |
|---|---|---|---|
| `entities`: mob phase, mean | 3.036 [2.595–4.026] | 2.300 [1.999–2.385] | −24% |
| `entities`: whole tick, mean | 5.956 [4.782–7.501] | 4.686 [3.991–4.858] | −21% |
| `entities`: whole tick, p99 | 12.848 [9.330–13.424] | 10.565 [9.960–10.949] | −18% |
| `village`: mob phase, mean | 2.618 [2.603–2.999] | 2.341 [2.242–2.352] | −11% |
| `village`: whole tick, mean | 4.781 [4.695–5.567] | 4.585 [4.287–4.616] | −4% |

### 5. Lighting (dropped)

In `src/world/lighting.rs`: a queued seed already at full light skips its
neighbour scan (the scan only raises a level); `flood_from` passes over a
same-chunk neighbour with opacity 15 before reading its heightmap and
stored level (both unused for it); and the flood's same-chunk neighbours
are stored through one lookup of the chunk (`World::store_in`), in the
same order as before, so the chunks queued for remeshing keep their order.
In `World::stream`, the mesh pass no longer gathers and sorts the whole
dirty set every frame while nothing in it can start: when a pass finds
nothing to start or drop, it stays idle until something that could change
that happens (a worker's result, a chunk loaded or unloaded, a chunk marked
dirty, a change of background).

**Dropped: no gain beyond noise.** Its digests matched (all 106, and the
one-worker ticks in 3 of 3), but over 13 alternating pairs light
initialization went from 92.97 [77.46–104.40] to 90.01 [69.89–117.44] ms,
a paired change of −1.7% on average with a standard deviation of 12.3%
(8 of 13 pairs faster); streaming round spawn at rd 8 went from 3.510
[3.366–3.734] to 3.594 [3.404–3.766] s, and the `streaming` tick scene's
stream phase from 0.182 [0.132–0.197] to 0.160 [0.097–0.165] ms (3 pairs,
overlapping). Under the brief's rule it doesn't go in: the branch keeps the
commit and its revert, so it can be picked up again with a sharper
measurement (the investigations measured −15% light initialization).

### 6. The structure-search stall (dropped)

Natural spawning looks up the structures within 160 blocks of each
player every tick, on the main thread (`temples.near`). The investigations
found that a lookup whose structures weren't in the shared 256-entry
structure cache (which terrain generation churns) built them there, 10 to
15 ms each, giving 10–35 ms single-tick spikes when flying near
structures.
`Temples::near_cached` finds what `around` does for any 160-block square
centred in a 32-block cell once, keeps the last four cells, and takes what
they already found in the regions a new cell shares with them, so a
structure is built at most once while it stays in reach. Each query then
keeps exactly the regions and starts `around` would visit for its own
square, in the same order, and the same bounds filter as `near`, so it
returns the same structures in the same order. New test:
`near_cached_matches_near` (a 120-step walk that crosses cells and returns
to earlier ones).

**Dropped: no gain beyond noise.** Its digests matched (all 106, and the
one-worker ticks in 3 of 3), but nothing measured moved:

| Measure (item 5's build → item 6's) | Before | After | Pairs |
|---|---|---|---|
| `streaming`: whole tick, max, ms | 19.57 [15.16–29.14] | 16.74 [14.19–31.77] | 8 |
| `streaming`: mob phase, max, ms | 13.34 [7.38–21.31] | 8.89 [5.52–29.58] | 8 |
| `streaming`: mob phase, p99, ms | 6.06 [3.73–9.56] | 5.55 [4.16–7.83] | 8 |
| `hotspot`: mob phase, mean, ms | 2.11 [1.85–2.40] | 2.33 [1.92–2.56] | 5 |
| `village`: mob phase, mean, ms | 2.57 [2.44–4.57] | 3.16 [2.42–3.88] | 3 |
| Lookup alone, churned cache, ms a tick (sandbox 3: merged base → merged head with items 1–4 and 6) | 0.075 [0.075–0.076] | 0.074 [0.074–0.075] | 3 |
| … its slowest lookup, ms (the cold first one) | 90.1 [89.1–91.0] | 88.6 [88.5–89.9] | 3 |
| Lookup alone after a 2,400-block flight, slowest, ms | ≤ 0.004 | ≤ 0.003 | 5 |

The lookup timing (`time_structure_lookups`) runs spawning's lookup once a
tick along a flight at 12 blocks a second while the structures round four
chunk columns within 256 blocks are looked up each tick, as streaming's
generation does; its final form flies 2,400 blocks untimed first so the
shared cache has filled. In every run the only slow lookup was the first,
which builds the structures in reach (about 90 ms here) in both builds,
and after that every lookup in both builds found its structures in the
shared cache. The per-cell cache only saves rebuilding structures the
shared cache has evicted, and no measured scene evicted one that spawning
needed; it can't avoid a structure's first build, which is what a lookup
ahead of the generation workers pays. Fixing that without changing what
spawning sees needs the first build itself off the main thread (spawning
waiting on a worker's build in flight rather than starting its own, or
the workers building ahead of the player), which is a larger change than
this item and wasn't attempted. The commit and its revert stay on the
branch.

## Checks

On Boat, on the branch's code-final commit `5e837cd3` (the merge of
`1e5c355f`, items 1 to 4, the two reverts and the probe; only this record
follows it), in the worktree's `ci`-slot sandbox:

| Check | Result |
|---|---|
| `cargo fmt --check` | pass |
| `cargo clippy --profile ci --locked --all-targets -- -D warnings` | pass |
| `cargo clippy --profile ci --locked --no-default-features --lib --tests -- -D warnings` | pass |
| `cargo test --profile ci --locked --no-fail-fast --tests` | 4,448 passed, 0 failed, 67 ignored |
| `cargo test --profile ci --locked --lib perf_probe::probe_ -- --ignored --test-threads 8` | 11 passed: all 110 digests equal the pins |

The existing golden-hash tests (`generated_chunk_hashes_stay_identical`
and generations 2 to 6's) ran unchanged in the suite and pass. The new unit
tests are `zoomed_matches_the_unmemoised_zoom`,
`sweep_classes_take_only_plain_cells`,
`collision_classes_match_the_general_path` and
`has_world_surface_agrees_with_the_surface_scan`. CI runs the full suite on
the pushed commit.

Not checked: the desktop game itself (the meshing change is CPU-side and
its output is digested, but no frame was rendered on the reference Mac),
macOS and Windows builds (CI covers them), and saves (no saved format or
identifier changed). No agent played the game.
