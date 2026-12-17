# Loading, ticks and drawing performance (2026-12-16)

[← Documentation index](../README.md) · [Performance design](../architecture.md#performance-design) · [Output digests](../development.md#output-digests-for-speed-ups)

- **Branch:** `t3/speed-up-project-10x` ([#198](https://github.com/BrendanH18/VoxelCraft/pull/198)),
  from `main` at `effbbf52`, the base of every comparison here.
- **Tested commit:** `f6d076bb`. The checks ran on its source before it was
  committed and moved onto `7bc9c8b9`, which only brought an `env_logger`
  bump and workflow files. What ran after review is under
  [Checks](#checks). Measurements marked as before the last change came from
  builds that were never committed, so no commit names them.
- **What:** the owner asked for the game to run ten times faster. This
  speeds up world loading, the simulation tick and drawing. None of it
  changes what the game generates, lights, meshes or simulates, apart from
  the numbering described under [What stays the same](#what-stays-the-same).
- **Where measured:** Boat `large` sandboxes (8 vCPU, x86_64 Linux,
  `rustc 1.100.0`) for CPU work, and a rented RTX A4000 with 8 vCPU of a
  Xeon Gold 6133 for frame rates. Compare rows within one table only.
- **Status:** measured and tested as below. Not measured on the reference
  Mac and not yet played by the owner.

## Summary

| Area | Before | After | Times faster |
|---|---:|---:|---:|
| Load the world, view distance 16 | 33.0 s | 2.05 s | 16 |
| Load the world, view distance 12 | 11.4 s | 1.22 s | 9.3 |
| Load the structure hotspot, view distance 8 | 7.82 s | 0.84 s | 9.4 |
| Load the world, view distance 8 | 4.85 s | 0.74 s | 6.5 |
| First terrain within 2 chunks drawn, view distance 8 | 4.67 s | 0.22 s | 21 |
| Frame rate on the GPU, view distance 16 | 72 fps | 235 fps | 3.3 |
| Frame rate on the GPU, view distance 8 | 204 fps | 481 fps | 2.4 |
| Game tick, five scenes | 1.76–2.05 ms | 1.19–1.41 ms | 1.3–1.6 |

Only loading reaches ten times. Frame rate and ticks don't: their cost is
now spread over many small parts, with no single large one left to remove.

## What changed

**Loading.**

- One worker generates a whole column's chunks and
  [lights the column](../../src/world/column_light.rs) as if nothing stood
  around it. The main thread only carries light across the column's sides.
  Before, each chunk was its own job, several workers repeated the column's
  shared work, and the main thread lit every cell.
- What several chunks need is kept in
  [caches](../../src/world/gen_cache.rs) that build each value once, with
  other workers waiting for it instead of repeating it.
- Ore veins are worked out only where an ore can be placed, noise uses
  precomputed tables, and plant rules are compiled once per biome.
- [Meshing](../../src/mesh.rs) finds visible faces with one row of bits at a
  time.
- Meshes go ahead of generation in the workers' queue, so nearby terrain is
  drawn first.
- The work queued for the workers follows what they finish in a frame. With
  a fixed queue, loading slowed down with the frame rate. Light may use an
  eighth of a slow frame (at most 10 ms) instead of always 2 ms, and the
  column queue doesn't grow while light is behind, because no chunk is
  meshed until light has settled.
- Crossing a chunk border scanned every queued fluid cell of the world for
  each chunk that unloaded. All unloading chunks now share one scan, and the
  load list is built by column instead of by chunk.

**Ticks.** Chunks mark [where a random tick can matter](../../src/world/random_ticks.rs),
so most picks end before reading a block. Block shape and spawning
questions are table lookups. Mob separation and spawning look up fewer
blocks and biomes.

**Drawing.** Terrain meshes sit in [plain lists](../../src/render/meshes.rs),
[draws](../../src/render/draws.rs) are collected before recording and need no
state changes between chunks, and translucent faces are ordered with one
radix sort. On Vulkan one indirect call draws each arena page. Metal and
Direct3D 12 take one call a draw, so the Mac gets everything but that.

## What stays the same

`src/perf_probe.rs` digests chunks of every generation (1 to 12) in all
three dimensions, the golden structure sets, light, meshes and 400 ticks of
two scenes: 170 digests. Those of generations 8 to 12 were new and were
taken from `effbbf52` before any change. All 170 pass on the final code,
169 of them with their old value.

The one that moved is `ticks.entities.entity_props`. Dumps of both builds
hold the same 13 minecarts, with the same loot in the same places. Their
running numbers differ, because whole columns now load together and so
chunks arrive in another order. The village birth list holds the same
entries in another order for the same reason.

23 screenshots from the old and new builds were compared by pixel on Boat.
Scenes that repeat exactly on the old build are identical or at most 1/255
off in a few pixels on the new one. The others differ as two runs of the
old build do, by mobs, particles and timing.

## Measurements

### Loading, meshing and ticks

`time_*` in `src/perf_probe.rs`, base against this branch, three runs each,
alternating, optimization level 3. Each value is the median with the range
in brackets. `play` loads at 60 frames a second with the game's light
budget. The last change (unloading and the load list) came after this table.

| Timing | Base | Change |
|---|---:|---:|
| `play` spawn, view distance 8, s | 4.853 [4.836–5.103] | 0.743 [0.707–0.820] |
| … all within 2 chunks drawn | 4.669 [4.636–4.902] | 0.220 [0.219–0.235] |
| … all within 4 chunks drawn | 4.786 [4.770–5.019] | 0.386 [0.337–0.420] |
| `play` spawn, view distance 12, s | 11.365 [11.328–11.438] | 1.221 [1.220–1.239] |
| `play` spawn, view distance 16, s | 32.991 [32.925–33.291] | 2.048 [2.013–2.088] |
| … all within 2 chunks drawn | 7.333 [1.977–7.672] | 0.219 [0.202–0.220] |
| `play` hotspot (10400, −2575), view distance 8, s | 7.822 [7.801–8.240] | 0.837 [0.820–0.870] |
| Nether, view distance 8, as fast as possible, s | 0.894 [0.867–0.990] | 0.450 [0.448–0.468] |
| End centre, view distance 8, as fast as possible, s | 0.122 [0.119–0.129] | 0.073 [0.069–0.074] |
| End outer islands, view distance 8, as fast as possible, s | 0.403 [0.398–0.405] | 0.231 [0.222–0.232] |
| Overworld generation at spawn, one thread, ms/chunk | 2.580 [2.573–2.614] | 1.272 [1.211–1.344] |
| Overworld generation at the hotspot, one thread, ms/chunk | 4.739 [4.700–4.746] | 2.151 [2.105–2.178] |
| Nether generation, one thread, ms/chunk | 0.700 [0.689–0.756] | 0.699 [0.683–0.710] |
| Meshing, one thread, ms/chunk (467,045 quads in both) | 1.099 [1.078–1.141] | 0.628 [0.604–0.633] |
| Tick, `survival`, ms | 1.761 [1.711–1.776] | 1.185 [1.173–1.327] |
| Tick, `entities`, ms | 1.826 [1.814–1.936] | 1.410 [1.388–1.439] |
| Tick, `automation`, ms | 1.865 [1.692–1.970] | 1.208 [1.134–1.357] |
| Tick, `hoppers`, ms | 2.047 [1.757–2.147] | 1.266 [1.196–1.282] |
| Tick, `village`, ms | 2.002 [1.930–2.085] | 1.258 [1.139–1.266] |

The world's part of a frame while loading takes about as long as before.
Its median p99 is 4.0 to 4.6 ms against 3.5 to 4.0 ms, for 6 to 16 times the
chunks a frame.

**Slow frames.** Load time by frame time, with the queue fixed as it was
earlier on this branch and as it is now (median of three):

| Frame time | Distance 8, fixed | Distance 8, now | Distance 16, fixed | Distance 16, now |
|---|---:|---:|---:|---:|
| 16.7 ms | 0.688 s | 0.686 s | 2.009 s | 1.875 s |
| 33.3 ms | 0.871 s | 0.703 s | 2.706 s | 1.941 s |
| 100 ms | 2.702 s | 0.901 s | 7.907 s | 2.202 s |

**Crossing chunk borders.** `--bench-tick streaming --rd 16`, two runs each:
the longest streaming step in a frame was 18.5 and 19.2 ms on the base
(30-second runs), 25.2 and 29.3 ms on this branch before the last change,
and 7.4 and 9.5 ms after it (40-second runs). At view distance 8 it was
6.1 and 6.3 ms on the base and is now 5.0 and 5.9 ms.

**Memory.** The caches and the work in flight cost memory. Peak resident
size of the `play` timings rose from 260 to 319 MiB at view distance 8 and
from 462 to 607 MiB at 16, the same in three runs within 5 MiB.

### Frame rate on a GPU

`--benchmark-offscreen`, release builds, 1920 × 1080, `enhanced` graphics,
seed 12345, 15-second samples. The order of the builds was reversed for the
second run at view distance 8. `load` is the benchmark's `cold_load_ms`.

| Scene | Build | Average fps | 1% low | p99, ms | Draw CPU, ms | Load, s |
|---|---|---:|---:|---:|---:|---:|
| `survival`, 8 | base | 206.1 / 201.4 | 56.6 / 49.2 | 13.1 / 15.8 | 3.71 / 3.71 | 7.4 / 7.1 |
| `survival`, 8 | change | 474.6 / 486.4 | 102.2 / 106.9 | 7.0 / 6.9 | 1.39 / 1.36 | 2.4 / 2.6 |
| `streaming`, 8 | base | 241.9 / 229.8 | 40.6 / 37.5 | 16.6 / 18.8 | 2.75 / 2.88 | 7.2 / 6.9 |
| `streaming`, 8 | change | 518.6 / 557.8 | 70.7 / 83.5 | 10.7 / 8.5 | 1.16 / 1.12 | 2.5 / 2.6 |
| `survival`, 16 | base | 72.0 | 25.5 | 28.0 | 10.83 | 98.8 |
| `survival`, 16 | change | 234.6 | 78.0 | 10.9 | 3.15 | 7.7 |

An earlier run on the same kind of machine also had a build of the change
held to one call a draw, as on Metal. It reached 432 and 421 fps in
`survival` at 8, where the Vulkan path reached 469 twice and the base 201
and 210. At 16 it reached 206 fps against 241 and 71. That run measured
`entities` at 8 too: 191 and 194 fps on the base, 305 and 321 on the change.

This is a slow processor for a game, so the numbers show the change, not
what the reference Mac reaches. The GPU runs came before the last change.

**Software rendering can't time loading.** The benchmark calls a world
loaded on the first frame with no chunk work pending. At two frames a second
every frame holds ticks, and flowing water or decaying leaves always leave a
chunk to mesh, so both builds wait about 100 s at view distance 16 although
this one has generated everything after about 5 s.

## Checks

On Boat, on the final code unless noted:

| Check | Result |
|---|---|
| `cargo clippy --profile ci --locked --lib --bins --tests -- -D warnings`, with and without `--no-default-features` | passed |
| `perf_probe::probe_` digests | 16 tests passed, 170 digests |
| `cargo test --profile ci --locked --lib --` `world::` `entity::` `physics::` `datapack::` `simulation::` `perf_probe::` `workers::` `app::` | 3,193 passed |
| Integration tests `soak`, `natural_spawning`, `simulation_activity`, `lighting_persistence`, `crops`, `block_states_persistence`, `model_states_persistence`, `placement_persistence`, `process_persistence`, `redstone_components`, `redstone_motion_persistence`, `redstone_order`, `spawn_eggs` | 78 passed |
| `cargo test --profile ci --locked --bin voxelcraft render::` (before the last change, which touches no drawing code) | 164 passed |

The soak test's cap on chunks being generated follows the new queue: at most
16 columns a worker. The full suite is CI's, on the pushed commit.

**After review**, on `f6d076bb` with the review's changes, which follow it on
the branch:

- A column job could bring back the old blocks of a chunk that was loaded
  at once for a piston, edited and unloaded while the job was pending.
  `main` had the same gap, but a worker now holds a chunk until its whole
  column is done, so it was wider here. Such a chunk is now read again
  instead. `a_late_column_does_not_replace_an_unloaded_edit` covers it with
  and without region storage and fails without the fix.
- Keeping the column queue halved for another frame while light is behind
  was timed at distances 8 and 16 and the three frame times above, three
  runs each. Only distance 16 at 33.3 ms moved by more than the runs' own
  spread (3.11 to 2.68 s). It gained nothing at the other two frame times,
  and distance 8 was 3 to 9% slower at the median, so the rule stays as it
  was.
- The soak's cap counts the workers the world starts and 12 chunks a column.
- Passed again: clippy on the library, the game and the soak test, and
  without default features on the library and the soak test; `world::`,
  `perf_probe::probe_`, `workers::` and `app::` (1,414 tests, all 170
  digests); and `soak`, `lighting_persistence`, `process_persistence`,
  `simulation_activity` and `redstone_motion_persistence`.

Not checked: the reference Mac, Metal and Direct3D 12 (CI builds and tests
macOS and Windows, but doesn't draw there), and ordinary play.
