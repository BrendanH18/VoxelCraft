# Development tools

[← Back to VoxelCraft](../README.md) · [Documentation index](README.md) · [Architecture](architecture.md) · [Contributing](../CONTRIBUTING.md) · [Agent guide](agent-guide.md)

Run commands from the repository root. See the README for platform prerequisites.

## Checks

[CI](../.github/workflows/ci.yml) runs the full checks on pull requests and
pushes to `main`. Agents run [targeted checks](../AGENTS.md#before-handing-work-back)
in [Boat](#boat-checks) through `scripts/boat-check.sh -- CMD` while working.
The Rust checks are split as follows.

```sh
cargo fmt --check
cargo clippy --profile ci --locked --all-targets -- -D warnings
cargo test --profile ci --locked --config profile.ci.package.voxelcraft.codegen-units=4096 --lib -- --skip world::terrain::
cargo test --profile ci --locked --config profile.ci.package.voxelcraft.codegen-units=4096 --lib -- world::terrain::
cargo test --profile ci --locked --bins --test '[a-h]*'
cargo test --profile ci --locked --test '[!a-h]*'
cargo test --profile ci --locked --doc
```

The `ci` profile (in `Cargo.toml`, owner, 2026-11-21) uses `opt-level = 1`
and 64 codegen units with no cross-crate link-time optimisation for the
workspace crate and integration test binaries, while keeping dependencies at
`opt-level = 3` (`[profile.ci.package."*"]`). Its output goes to `target/ci/`.
Only shipped builds use `--release` ([releases](releases.md)).

The profile also unwinds on panic where release aborts (2026-12-11). Tests
always unwind, so while it inherited `panic = "abort"`, `cargo test` compiled
the library and every dependency twice: unwinding for the tests, and aborting
for the three binaries the integration tests depend on. Cargo's build graph
for `cargo test --profile ci` went from 575 units to 424. The binaries CI
runs from `target/ci/` (the benchmark, the LAN harness) therefore unwind
too; only a `--release` build aborts.

### The fast profile

Targeted checks use `--profile fast` (owner, 2026-12-30). It is `ci` with
incremental compilation on and 4096 codegen units for the game, so rustc can
reuse the modules an edit didn't touch. Its output goes to `target/fast/`.
CI, `boat-check.sh` with no command and `--full` keep `ci`.

Building the library tests again after an edit, on `large` Boat sandboxes
(2026-12-30):

| Build | `ci` | `fast` |
|---|---|---|
| Median | 364 s (3 builds) | 135 s (27 builds) |
| Range | 347–377 s | 61–729 s |
| First build, before the snapshot held a `fast` build | 317 s | 739–973 s |

Repeated small edits took 61–88 s, and moving every line of
`src/entity/mod.rs` down by one took 356 s. 8 of the 27 rebuilds were no
faster than `ci`: in most of them rustc compiled nearly everything again.
Reading the sandbox's disk was ruled out as the cause; what triggers it isn't
known. After an edit, Clippy on the library took 40 s and
`--test copper` 98–117 s, test run included.

Two faster-looking settings were measured and rejected:

- `opt-level = 0` for the game rebuilt in 60–102 s, but tests that pass in
  `ci` overflowed their stacks, and the `world::terrain::` tests took 929 s
  against 210 s.
- `lto = "off"` in `ci`. `lto = false` still optimises across the codegen units
  of one crate. Without that the terrain tests took 191–216 s against
  98–124 s, and a mod test overflowed its stack.

### How CI splits the checks

Linux, Windows and headless Linux each use five standard runners in
parallel. macOS uses four. Clippy checks all targets, including examples.
Two runners per configuration build
the library test harness. One runs `world::terrain::` tests, which take
about half the time, and the other uses the same filter with `--skip`.
Only these two jobs raise the workspace crate's codegen unit limit to
4096 so rustc can reuse more unchanged modules after edits.

On Linux and Windows the binary job also takes integration targets whose
names start with a lowercase a through h. The integration job takes every
other name and runs the doc tests. Cargo matches the quoted globs against
target names, so this also covers directory-based tests. Using `--tests`
would repeat the library tests. Linux checks the embedded assets with
`python3 tools/validate_assets.py --executable target/ci/voxelcraft`.

On macOS the binary job runs `--bins` and Clippy. The integration job runs
`--test '*'` and doc tests. Sharing a runner avoids waiting for a fifth Mac.
Clippy runs even if a binary test fails.

On desktop the binary job also runs the isolated audio mixer timing check
and, except on macOS, the generation and meshing benchmark. It takes the
game that the integration tests of its job start, `target/ci/voxelcraft`, so
on macOS the integration job runs it. `cargo run` would compile the library
and the game a second time: the tests' own crates turn on one more feature
of `memchr`, and Cargo names a build after the features of all that is below
it. That took 16 to 48 s a job with a warm compiler cache and 4 min 42 s to
6 min 27 s without ([2026-12-22](verification/2026-12-22-v1.14-track-18-ci-and-tests.md)).
The Mod SDK job still builds the game without the tests' crates. Headless
Linux adds
`--no-default-features` to each command except `cargo fmt`. Its integration
job runs the `headless` example and its binary job runs the
[long persistence tests](../scripts/ci-persistence.sh).
Four independent processes each check ten storage seeds, covering seeds
100–139 with 600 operations each, including random unloads and restarts.
The contraption test checks four clocks and a sugar cane farm across longer
save and unload cycles. To reproduce both checks on Boat, run
`scripts/boat-check.sh -- 'bash scripts/ci-persistence.sh'`.

Each platform's test jobs share a dependency cache. The integration job
writes it, except on macOS, where the binary job does because it also builds
Clippy's metadata. Standalone Clippy jobs have separate cache keys. Before
saving, `Swatinem/rust-cache` runs `cargo metadata` to list the dependencies
to keep. By then Cargo is offline, so every job fetches the crates of all
platforms, not only its own. With any missing, the command fails and the
action saves an empty cache under a key that is never written again, as the
first Clippy caches were. Each job that writes one first checks that the
command works.

After restoring dependencies,
the test jobs enable incremental compilation. A second cache holds only
`target/ci/incremental/voxelcraft-*`. The two library test jobs share
one cache, written by the non-terrain job. Binary and integration jobs
share the ordinary library's cache, written by the binary job. The platform,
architecture, toolchain, manifest and lockfile must match.

The key ends with a hash of the Git entries for `src/` and `build.rs`.
Jobs prefer a matching snapshot, then fall back to the latest compatible
one. Cargo still builds from the checkout, including changed fixtures and
embedded assets, and runs every selected test.

The library and binary jobs save compiler state only if their earlier
steps succeed. A failed test in either job skips that job's save step.
On a cache miss, the job creates a snapshot. On a fallback hit, PRs
refresh both macOS caches and both Windows caches to avoid spending
several minutes recompiling the same edits on every push. Pushes to
`main` refresh one platform per commit in rotation. Exact hits skip the
save step. Limiting writes leaves room for the dependency caches.

GitHub keeps 10 GB of caches per repository and evicts the least recently
used. After the test jobs of a pull request finish, `prune-caches` keeps the
last used cache of each kind and deletes the ones it replaced. Only a pull
request's own runs can read what it saved, so the **Cache cleanup** workflow
deletes the rest when it closes. Release builds don't
save caches for tags, which no other tag can read.

Integration tests that tick mobs in a synthetic world call
`Entities::update`, which takes any `MobWorld` as `dyn` and is compiled once
in the library. `Entities::update_difficulty` is generic, so each new world
type that calls it compiles the whole mob simulation again.

Each test job uploads `cargo-test-timings-<platform>-<suite>`. Measure
wall time from the start of path detection to the last required check,
including setup and cache transfers. The two successful PRs since the
previous split took [21 min 25 s](https://github.com/BrendanH18/VoxelCraft/actions/runs/50856309716)
and [23 min 2 s](https://github.com/BrendanH18/VoxelCraft/actions/runs/50988793950).
The December 22 target is half their median, about 11 min 7 s with warm caches.

The **mods** job runs `scripts/build-mods.sh --test`: it builds the
[mod SDK and its examples](../sdk/README.md) for WebAssembly, checks and tests
them, runs the game's tests with the built mods and `--check-mod` on each.
The required Linux check needs it too. Without the built mods the game's own
tests of them (`mod_examples`, `app::mods::tests::examples` and `examples_ui`)
are skipped with a message. To run all of it, use
`scripts/boat-check.sh -- scripts/build-mods.sh --test`.

The **ruff** job lints and format-checks the Python tools with
`sfw uvx ruff@0.17.6 check` and `sfw uvx ruff@0.17.6 format --check`
(settings in `ruff.toml`). It also runs `python3 -m unittest discover -s tools -p 'test_*.py'`, the campaign
ledger and `python3 tools/check_doc_links.py`. The link checker validates
relative links and `#anchor` targets in tracked Markdown files using
GitHub's heading-anchor rules. It prints each broken link as
`file:line: target`. Documentation-only PRs skip the Cargo chain unless a
changed file feeds the build or tests, such as `docs/game-rules.md`.
CI fetches locked crates through Socket Firewall and runs the checks
offline with `--locked`. Windows can't check certificate revocation for
the firewall's local proxy, so one Linux job fetches the crates
and shares only the registry index and crate archives with the five
Windows jobs. Commit `Cargo.lock` changes with the code that needs them.
The **Security** workflow
runs `cargo audit --deny warnings` weekly and on pull requests that change `Cargo.toml`,
`Cargo.lock` or `.github/workflows/security.yml`. The **CodeQL** workflow
analyses the workflows, Python, Rust and the one Java source on pushes to
`main`, pull requests and weekly. Dependabot proposes weekly
crate and GitHub Actions updates.

Linux Wayland title bars use winit's supported `wayland-csd-adwaita-crossfont`
backend with system FreeType and Fontconfig. X11, Wayland, window titles and
decoration controls remain enabled. This replaces the `ab_glyph` backend's
[unmaintained ttf-parser dependency](https://rustsec.org/advisories/RUSTSEC-2026-0192.html);
the [Linux build prerequisites](../CONTRIBUTING.md#set-up) include the native
font development libraries. Auditing denies warnings as well as vulnerabilities,
so unmaintained or unsound dependencies fail CI rather than silently passing.
The lockfile's Tokio dependency comes through `wasm-bindgen-futures` only for
its experimental Emscripten configuration; keep it patched even though desktop
builds do not use that path.

## Boat checks

`scripts/boat-check.sh` runs checks on a [Boat](https://boat.dev)
sandbox instead of this Mac. It needs the `boat` CLI, installed and signed in
(`curl -fsSL https://boat.dev/install | sh`), `jq` and git.

```sh
scripts/boat-check.sh          # cargo fmt here, then clippy and tests in Boat
scripts/boat-check.sh --full   # also the --no-default-features checks
scripts/boat-check.sh -- cargo test --profile fast --locked some_test   # any command
scripts/boat-check.sh --no-cargo -- python3 -m unittest tools/test_campaign_ledger.py
scripts/boat-check.sh --status # this worktree's sandbox
scripts/boat-check.sh --done   # delete it when the work ends
scripts/boat-check.sh --save   # rebuild the warm snapshot from origin's default branch
```

In Boat the script bootstraps Socket Firewall with `npm install -g sfw`
if needed. It runs `sfw cargo fetch --locked --target x86_64-unknown-linux-gnu`
before ordinary commands and warm builds. Cargo then runs offline, including
when a script starts it indirectly. Setup messages go to stderr so callers
can capture the command's stdout. Wrap other package installs in `-- CMD` with `sfw`
inside the sandbox. The script flags `apt-get` and `rustup` because
Socket Firewall Free does not cover them even when wrapped. For missing
system libraries it uses the signed Ubuntu archive over HTTPS. The proxy
rejects Boat's plain HTTP mirrors. The save-and-reopen script uses
the same [package helper](../scripts/boat-packages.sh) for Xvfb and Mesa.

For Python tests or reading logs, `--no-cargo -- CMD` skips the Rust
toolchain setup and crate fetch. It works even with a stale lockfile
and keeps Cargo offline. Use the ordinary `-- CMD` for anything that
builds the game, including `bash tools/save_fixtures/cycle-current.sh`.
The [two-player save cycle](verification/2026-12-25-v1.15-integration.md#installable-examples-and-a-new-desktop-session)
also builds both clients. It creates ZIPs of the [Workshop pack and
High Meadow mod](custom-dimensions.md) and uses a private X display.

```sh
scripts/boat-check.sh -- 'bash tools/save_fixtures/cycle-levels.sh'
```

For Cargo maintenance, pass `sfw cargo` and each argument separately,
as in `scripts/boat-check.sh -- sfw cargo update --workspace`. This
allows `update`, `generate-lockfile`, `fetch` and `install` to run through
the firewall without a prerequisite locked fetch. A quoted shell script
still runs offline. Changes to the sandbox checkout last until the next
sync. Copy any new lockfile out before then.

Agents use `-- CMD` (owner, 2026-11-22): the targeted tests and clippy for
what they changed while working, and the failing job or test when CI fails.
The default and `--full` modes run nothing CI doesn't, so they're for
reproducing a CI failure a narrower command can't, not a step before every
hand-off ([the targeted checks](../AGENTS.md#before-handing-work-back)).

The command runs in the sandbox under `set -euo pipefail` (found
2026-12-02). A filter that matches nothing, such as
`cargo test … | grep FAILED` on a passing run, ends the whole command
there, and everything after it prints nothing. Write filters as
`{ grep … || true; }`, or send the output to a file in the sandbox and read
it with a second check.

Each worktree has one long-lived sandbox (owner, 2026-11-21), named
`voxelcraft-check-<worktree>-<time>-<pid>` (unique to the run that made it,
so an interrupted create cleans up only its own sandbox), because the Boat
account's daily starts are shared by every project and one `boat run` per
check used a start each. The
first check creates it from the saved snapshot `voxelcraft-warm`
(`VC_BOAT_SNAPSHOT`), or bare when there is none, and records its id in the
worktree's git directory (`.git/.../boat-check/`). Every later check reuses
it:

1. `cargo fmt` runs here.
2. The working tree (tracked and untracked, non-ignored files) is pushed to
   a fresh directory in the sandbox.
3. It's synced into the checkout at `/home/user/voxelcraft` with
   `rsync --checksum --delete`: deleted files go, and only files whose
   contents changed are rewritten, with the current time. `boat push` keeps
   this computer's timestamps, which cargo could otherwise take for
   unchanged files.
4. The checks run there with `boat exec --timeout 0`. Cargo's target
   directory (`/home/user/target`) stays between checks, so a check rebuilds
   only what changed.

The sandbox stops as soon as each check ends, whatever its size (owner,
2026-11-22; it replaces the 2026-11-21 idle timeouts of 15 minutes, 5 on
`xlarge`). Idle time bills like work, while a stopped sandbox bills nothing,
and Boat keeps the machine, unbilled, for 10 minutes after the sandbox reads
`stopped`: a resume in that time, or while it is still `stopping`, usually
takes back the same machine, which [uses no start](https://docs.boat.dev/limits.md)
and restores nothing ([stop](https://docs.boat.dev/snapshots/stop.md#resume-within-10-minutes)).
So the next check resumes it, without `--type` unless its size must change
(a new size always needs a new machine and a start), and a check more than
10 minutes later uses one start and comes back from the snapshot, target
directory included. `VC_BOAT_IDLE=<seconds>` instead leaves the sandbox up
that long through auto-stop.

Boat's auto-stop is a deadline, not an idle timer. While a check runs, the
script keeps it 30 minutes ahead and renews it every 10 minutes from a loop
that first checks the script is still alive (owner, 2026-11-22; it was two
hours ahead, renewed every 30 minutes by a loop that outlived a killed
script). A check killed outright (`kill -9`) leaves its sandbox to stop by
itself within 30 minutes; an interrupted one (Ctrl-C, `kill`, a closed
terminal) stops it at once, even while Boat is still creating it.
`--stop` stops it by hand; `--done` deletes it and is how an agent ends its
work. Agents sharing a worktree each set
`VC_BOAT_SLOT`, so no two share a sandbox; a lock in the git directory stops
two checks in one slot from racing. Starts use `--fail-fast` and retry, so a
busy moment costs nothing. When a minute of those tries finds no machine, one
start waits for Boat to free one, for up to `VC_BOAT_WAIT` seconds (default
900; 0 gives up at once). An interrupted or timed-out wait cleans up like any
start, and a sandbox Boat finishes after the script stopped looking is adopted
or deleted by the slot's next run (2026-11-23: busy spells outlasted the minute while machines freed
within a few). When Boat refuses a start (no starts left today), the script
stops and says so.

Sandboxes are `large` (8 vCPU, 16 GB; `VC_BOAT_TYPE` to change it) for every
mode (owner, 2026-11-21). The test build runs out of memory on 8 GB, and
`xlarge` (16 vCPU, 32 GB) was slower, not faster: from the same warm state
it took 450 s to `large`'s 197 s for the test build after a source change
and 1,543 s to 1,006 s for the full chain, at about 2.8 times the price.
They start with `--no-env`, so none
of the account's stored secrets go in. The script installs the Linux audio,
device and font libraries and `rsync` when they're missing and installs the
Rust toolchain `rust-toolchain.toml` pins, the one CI and release builds use.

`--save` builds origin's default branch, not the worktree, in a fresh
sandbox named `voxelcraft-warm-build-<time>-<pid>`, runs the full checks
there, builds the `fast` profile's library Clippy and tests for the targeted
checks, and saves it, checkout and target directory included, as
`voxelcraft-warm`. The build sandbox is deleted when the script ends,
however it ends short of `kill -9`, or only stopped while a save from it may
still be running; a killed `--save` leaves it to stop within 30 minutes. New check
sandboxes start from a copy of it with every dependency built. Re-run it
after dependency or toolchain changes.

Earlier rules, kept for reading old records: builds ran on the Mac with
every worktree sharing one cargo target directory (2026-10-17; replaced on
2026-11-22, since a shared target could hand one worktree another's build
and its workaround, `touch build.rs` and `cargo clean --release -p
voxelcraft`, forced rebuilds before benchmarks), with at most four agents
in parallel (2026-10-17, set for the owner's 16 GB machine; lifted on
2026-11-21). Builds moved to Namespace on 2026-11-05, agents iterated on the
Mac again from 2026-11-20, and Boat took over the same day; each check then
used its own `boat run` and a daily start until the long-lived sandbox of
2026-11-21.

Sandboxes run Linux, like the Linux CI job: they check the code and tests
but not macOS- or Windows-only code, the GPU or performance. Run the game,
screenshots, scripted scenes and benchmarks locally; frame-time runs, when
one is made, are measured on the reference M5 MacBook Pro. CI runs the same checks on every
pull request on GitHub-hosted standard runners (owner, 2026-11-30; before
that, Linux and macOS ran on Namespace): `ubuntu-24.04`, `macos-26` and
`windows-latest`, with `Swatinem/rust-cache` keeping cargo's build between
runs.

## Java reference on Boat

The saved Boat snapshot `voxelcraft-javaref` holds the Java reference, ready
to read (owner, 2026-12-13). Before it, each agent that needed the reference
started a bare sandbox, downloaded the jars and decompiled the classes it
wanted: 120 such sandboxes in the two weeks to 2026-12-13, none from a
snapshot. Start a sandbox from the snapshot instead (ready in about four
seconds, measured 2026-12-13), read it with `boat exec`, and delete it when
the work ends:

```sh
id=$(boat new --no-env --from voxelcraft-javaref --name voxelcraft-<purpose>-java --ttl 1800 --json \
    | jq -r 'select(.event=="ready") | .id')
boat exec "$id" 'cat /home/user/java/README.md'
boat exec "$id" 'rg -n "getDestroyProgress" /home/user/java/26.4.1/client/net/minecraft/world'
boat exec "$id" 'javap -p -constants -classpath /home/user/java/26.4.1/client.jar net.minecraft.world.entity.player.Player'
boat delete "$id" --yes
```

`/home/user/java/<version>/` has one folder per reference release: 26.3,
26.4 and 26.4.1, the current reference:

| Path | Holds |
| --- | --- |
| `client.jar`, `server.jar`, `version.json` | Mojang's official jars (the server one is the bundler) and the piston-meta version file naming them |
| `client/` | the client jar decompiled: `net/minecraft/` and `com/mojang/`, beside the jar's `assets/` and `data/` |
| `server/` | the server's own jar decompiled, with its `data/` |
| `versions/<version>/server-<version>.jar`, `libraries/` | the bundler unpacked, for `javap -classpath` and for compiling against the server |
| `generated/reports/` | the data generator's reports (`blocks.json`, `registries.json`, `commands.json` and more) |
| `sounds.json` | `minecraft/sounds.json` from the asset index |

`java`, `javac` and `javap` are JDK 25, which the 26.x class files need, and
`/home/user/java/vineflower-1.11.1.jar` is the decompiler. The extraction
tools in `tools/` take these paths as their arguments once the worktree is
in the sandbox (`boat push "$id" .`). Nothing under `/home/user/java` is
VoxelCraft's to commit ([ground rules](../CONTRIBUTING.md#ground-rules)).

`scripts/boat-javaref.sh --save` rebuilds the snapshot in about five
minutes for three releases, using one start. It starts a fresh
sandbox with none of the account's secrets, runs
[`scripts/javaref-build.sh`](../scripts/javaref-build.sh) there, saves the
result under the same name and deletes the sandbox. The build script pins
each release by the SHA-1 of its version file, client jar and server jar, and
Vineflower by its SHA-256; it installs the JDK with the
[package helper](../scripts/boat-packages.sh) and fetches Vineflower from
Maven Central through Socket Firewall. Socket Firewall Free covers neither
`apt-get` nor Mojang's own downloads, which the SHA-1s check instead. To add
a reference release, add its line to `releases` in the build script and save
again.

## Headless simulation foundation

The `voxelcraft` library contains world simulation, collision, players,
survival, weather, entities, inventories, crafting and CPU mesh generation.
The default `client` feature adds the desktop executable and its window,
GPU, audio and UI dependencies. Disable it to use the engine without those
libraries or devices:

```sh
cargo clippy --profile ci --no-default-features --all-targets -- -D warnings
cargo test --profile ci --no-default-features
cargo run --profile ci --no-default-features --example headless
cargo run --profile ci --no-default-features --example headless -- --nether
cargo run --profile ci --no-default-features --example headless -- --end
```

The example streams terrain and advances 200 fixed gameplay ticks without
creating a window, GPU, audio device or render meshes. It runs faster than
real time and does not write saves. `World::new_headless` disables mesh jobs;
`simulation::tick_world` advances fluids, falling blocks, furnaces, fire,
random block ticks and cut-off leaves. `simulation::tick_player` uses the same
movement and survival code as singleplayer.

The desktop loop uses `FixedClock` at 20 Hz (50 ms), matching Java's normal
[gameplay tick rate](https://www.minecraft.net/en-us/article/minecraft-java-edition-1-20-3).
The player moves one Java tick per step (`src/player/travel.rs`). Rendering polls
streaming jobs independently and interpolates positions between ticks;
mouse look and the hand animation update each frame. Jump and mining taps
are retained until the next game tick. Offline pause clears
fractional clock time. Catch-up is bounded to five ticks per frame; a longer
stall discards excess elapsed time instead of taking one large physics step.
A day is Java's 24000 ticks, 20 minutes (the saved `time` is a day fraction, so older
ten-minute-day worlds load at the same time of day).

This is a foundation for LAN and split-screen. The client still owns the
singleplayer session, action validation, damage/death handling, dimension
travel and saves. The example is not a dedicated or multiplayer server.

Gameplay sky and block light are maintained by `World` in both feature configurations.
`set_block`, `explode`, terrain streaming and `simulation::tick_world` resolve
pending light changes before returning. When calling individual batched
world systems directly, call `update_block_light` before querying their
light. Dark chunks allocate no light arrays; lit chunks store two levels per
byte. Worker meshes carry geometry only and cannot overwrite gameplay light.
Covered crops require level 9 in their cell; saplings sample the cell above.
Growth reads propagated gameplay skylight, and
slabs/stairs retain their current opaque-cell lighting approximation.
`World::sky_light` returns an optional propagated level; incomplete neighboring
columns are unknown. `Ctx::spawn_light` takes explicit gameplay clock/weather
brightness from `simulation::lighting::SpawnLight`, separately from visual
daylight. See the [lighting/spawning evidence](verification/2026-10-13-lighting-spawning.md).

## Benchmarks

```sh
# Terrain generation and meshing; no window or GPU required.
cargo run --release -- --bench --rd 8

# CPU + GPU frame times for a 360° sweep at 1600 × 900; requires a GPU and windowing session.
cargo run --release -- --bench-render --rd 8 --pose 0,100,0,0,-10
```

`--bench` also times whole columns of each Superflat preset beside a Default
world's (`generate world type ...`).

Render distance uses **32-block chunks**: `--rd 8` spans 256 blocks,
`--rd 16` spans 512 blocks. See [recorded results and rendering design](architecture.md#performance-design).

### Headless tick and streaming benchmark

`--bench-tick SCENE` measures the main thread's simulation and streaming
work with no window or GPU, so it runs on Boat (v0.18 Track 10,
`src/tick_bench.rs`). It loads a world of the seed (default 12345) at
`--rd` (default 8) and the default 160-block simulation distance, builds
the scene, then paces itself to 240 frames a second for `--bench-warmup`
(default 10) and `--bench-seconds` (default 60) seconds. Each frame streams
the world around the camera with the real generation and mesh workers
(`World::update_players`, with the desktop game's 2 ms light budget) and
builds the entity mesh; before a frame's first tick it resolves the light
the tick can read, as the game does (since v1.0 Track 2 only light work
within a storage column of the block-ticking area, `World::settle_light_for_ticks`);
every 50 ms of wall time it runs one game
tick: the world rules, the automation entity pass,
piston pushes and the mob update with natural spawning, in `Game::tick`'s
order. It prints one JSON report: frame work (`frame_ms`, streaming plus
the ticks it ran), frames over 8.33 and 50 ms, the tick, each phase
(`stream`, `pre_tick_light`, `entity_mesh`, and the tick's `setup`, `world_rules`,
`automation`, `mobs` and `drops`), each world-rule step
(`world_rule_steps_ms`) and the phases of the slowest 1% of frames.
The entity mesh is built to Java's distances (`entity::draw_distance`);
`--bench-entity-cull fog` builds it the v0.18 way instead, to everything
within the clear Overworld fog's end (`min(1024, rd × 32 × √2)` blocks),
for comparison. The report gives `entity_cull` and `mean_drawn_mobs`.

| Scene | What it holds |
|---|---|
| `streaming` | The live scene's route: 12 blocks/s with lateral turns, 24 blocks above the generated surface |
| `survival` | The live scene's 12-block orbit at spawn |
| `entities` | The live scene's 160 mobs on a stone platform at dawn, no natural spawning (generation herds are kept, unlike the live scene) |
| `automation` | The live scene's 85 lit furnaces beside powered dust |
| `hoppers` | 100 chest–hopper–hopper–chest chains and ten hopper minecarts on a rail |
| `village` | The nearest plains village to the origin, with natural spawning |

```sh
scripts/boat-check.sh -- 'cargo build --profile ci --locked --bin voxelcraft && /home/user/target/ci/voxelcraft --bench-tick streaming'
```

The player's own movement and vitals, audio, particles, agents, LAN and
rendering are not in it, and its times are CPU time on the machine that
runs it: compare runs from one sandbox only, never with the reference Mac's
frame times. Worker threads share the sandbox's cores with the main thread,
so expect run-to-run noise; run each build at least twice. To profile, build
with frame pointers in a separate target directory and record the main
thread (`perf` installs in the sandbox with `apt-get install
linux-tools-common linux-tools-generic`):

```sh
CARGO_TARGET_DIR=/home/user/target-prof RUSTFLAGS="-C force-frame-pointers=yes" cargo build --profile ci --locked --bin voxelcraft
perf record -F 999 -g -- /home/user/target-prof/ci/voxelcraft --bench-tick streaming --bench-seconds 60
perf report --comm voxelcraft --children --percentage relative
```

The [v0.18 performance record](verification/2026-11-23-v0.18-performance.md)
has the measurements taken with it.

### Output digests for speed-ups

A speed-up must leave generation, light, meshes and the simulation bit
for bit as they were. `src/perf_probe.rs` holds ignored tests that digest
them (generated chunks of generations 1 to 13 in all three dimensions on
two seeds, generation 7's golden sets, the light and meshes of a lit area,
and 400 ticks of the `entities` and `village` scenes loaded with one
worker so they repeat). The digests were pinned before the 2026-11-30
work and, for generations 8 to 12, before the 2026-12-16 work.
Generation 13 keeps generation 12's digests for the sampled areas.
The [1.15 output comparison](verification/2026-12-27-v1.15-audit.md#output-digests)
separates earlier changes in the meshes and simulation from the effects
of mushroom light, herd placement and mob behaviour in this build.
Separate [mansion tests](../src/world/mansion/tests.rs) cover the stair
changes outside those areas. The `time_*` tests compare timings one
process per run, alternating the two builds. `time_play_*`
loads a world at 60 frames a second, or at one frame every `FRAME_MS`
milliseconds, and `time_ticks` times the tick scenes. See the records of
[2026-11-30](verification/2026-11-30-performance-generation-meshing.md) and
[2026-12-16](verification/2026-12-16-loading-ticks-and-drawing.md).

```sh
scripts/boat-check.sh -- 'cargo test --profile ci --locked --lib perf_probe::probe_ -- --ignored --test-threads 8'
```

A change that should alter output (a new generation) re-pins the digests
it moves and says why.

### Long-session soak

`examples/soak.rs` (v1.0 Track 3, `src/soak.rs`) runs a headless session
for hours of simulated time and samples everything that could grow without
bound. A creative-mode CLI-agent player (`Agent`, with its real session
tick) idles at a base in the Overworld (a wheat farm, the reference
contraptions' self-harvesting cane farm, an observer clock, a repeater
loop, a hopper chain, furnaces and a zombie spawner), walks and flies out
on a new heading each cycle, walks and flies in the Nether and flies out
across the End, `--leg-minutes` (default 10) of simulated time each. The
library's steps of `Game::tick` run around it, natural spawning on; it
autosaves every 5 simulated minutes, quits and reopens the world before
each Overworld walk and saves and reopens on every change of dimension.
Ticks run as fast as the machine allows, but the player only moves once
the chunks within 4 (128 blocks) of it have loaded, so the simulation never
runs on an empty world.

Every `--sample-seconds` (default 60) it writes a CSV row: resident memory
and threads (Linux), tick and streaming time, the save's size and time,
every entry count `World::diagnostics` and `Entities::diagnostics` expose
(queues, caches, retained per-position state, stored entities) and the size
of each saved property.

Like the game, it keeps unloaded chunks in region files (v1.0 Track 3b):
autosaves only queue the changed chunks' records (`save_ms` is the main
thread's part), saves before a reopen wait for the I/O thread
(`flush_ms`), and the `w.regions.*` columns count queued and written
records. `--chunks-file` runs it the way the game saved before 1.0 (every
unloaded chunk in memory, `chunks.bin` rewritten each save), for comparison.

```sh
scripts/boat-check.sh -- 'cargo build --profile ci --locked --no-default-features --example soak && /home/user/target/ci/examples/soak --hours 4 --rd 6 --csv target/soak/soak.csv; cat target/soak/soak.csv'
```

`tests/soak.rs` runs six simulated minutes of the same itinerary (about 12
seconds on Boat) and checks the bounds; the
[record](verification/2026-11-25-v1.0-soak.md) has the multi-hour runs,
and the [Track 3b record](verification/2026-11-26-v1.0-track-03b-region-storage.md)
those with region storage.

## Screenshots and scripted scenes

`--screenshot` waits for the world to load, writes a PNG, then exits.
`--pose` sets `x,y,z,yaw,pitch` (angles in degrees) and starts the player flying.
Use `--wait` to let the scene simulate before capture. To compare two
builds pixel for pixel, capture a paused scene with the animation clock held:
`--open-menu pause --animation-time 7.3`. Idle animations, clouds and water
follow the wall clock even while the game is paused, so without the held
clock two captures of one build differ. Scripted runs
(`--screenshot`, `--bench-render`) ignore saved options, so `--gui-scale auto|N`
sets the GUI Scale for the run (capped at what fits the window, as in the
options) and `--size WxH` the window's size in physical pixels.
`--gamerule advance_time=false` holds `--time` for the run, and
`--gamerule advance_weather=false` holds `--weather` (`clear`, `rain` or
`thunder`); any game rule the game enforces works. Saves and logs normally
use the [per-user data folder](releases.md#player-data-and-old-saves); add
`--data-dir target/screenshots` to isolate a scripted run. In `--place` and
`--spawn`, `~` for the y coordinate means the terrain surface
(`--spawn allay,x,y,z,item` also gives the allay an item to hold, any other
mob that item in its main hand, `--spawn kind,x,y,z,baby` spawns a baby and
`--spawn wolf,x,y,z[,baby],rusty:tame` picks a wolf's coat, tame or angry;
with `--still-mobs`, `--spawn kind,x,y,z,side` or `back` turns any mob, and
words such as `iron_golem,x,y,z,cracked:side` or `witch,x,y,z,drink` show a
golem's, witch's or illager's passing states, all listed in
`src/entity/capture_look.rs`;
`--spawn shulker,x,y,z,red:open:side` gives one of the
[monsters and bosses](../src/entity/capture_monster.rs) its turn from the camera
with `--still-mobs`, a cube its size, a shulker its dye and open lid, a
creaking its lit eyes and a wither its charge or armour;
`--spawn kind,x,y,z,spawner` puts a trial spawner there with that mob in its
cage;
`--spawn-dragon x,y,z,yaw[,ticks]` hovers an Ender Dragon there, or starts it
that many ticks into its death;
a textured land or air mob takes its variant and state the same way, as
names between colons: `cat,x,y,z,persian:collar_blue:sitting`,
`panda,x,y,z,brown:eating`, `happy_ghast,x,y,z,harness_red:ridden`,
`wolf,x,y,z,pale:armor_blue:high`. `front`, `angle`, `side`, `left` or
`back` says how it stands to the camera (`src/entity/land_air_look.rs`
lists the names);
`--spawn tropical_fish,x,y,z,kob:orange:white`, `salmon,x,y,z,large`,
`axolotl,x,y,z,blue`, `frog,x,y,z,cold` and the others `--help` lists pick a
water mob's looks);
`--place` also
takes a raw block id instead of a name, for oriented states such as stairs
facing east. Placing the lower half of a double plant (tall flowers, tall
seagrass, pitcher plants and mature pitcher crops) also places its upper half,
as item placement does. `--sign x,y,z,line|line|line|line` writes the front text of a
sign placed there (y must be a number).
`--pot x,y,z,back|left|right|front` gives a decorated pot placed there its
sides by item name, and the player the same pot as an item.
`--brush x,y,z,face,strokes` brushes the suspicious block at x,y,z from
that face (1–9 strokes, adding ocean-ruin loot if it has none) and holds
its dust stage for the capture.
`--decor x,y,z,face,item[,held]` hangs an item frame or painting
on, or stands an armor stand against, a face (`up`, `down`, `north`, `south`,
`east`, `west`) of the block at x,y,z, as the item would; a frame holds `held`
and a stand wears it.
`--dye colour[,colour...]` mixes those dyes (`DyedItemColor.applyDyes`) into
the first hotbar stack and every worn piece that is dyeable, after `--give`
and `--wear`: leather armor, leather horse armor and wolf armor.
`--open-menu title --screenshot <file>` captures the title screen instead
(the panorama holds still at its starting angle, so captures compare);
`select`, `create`, `multiplayer` and `direct` capture Select World, Create New
World, Play Multiplayer and Direct Connection, and `edit`, `recreate` and
`backup` capture Edit World, Re-Create and the newer-version backup prompt for
`--world`'s save (else the most recently played world). `create-world` and
`create-more` are Create New World's other tabs; `create-flat`,
`create-flat-presets` and `create-biome` the screens its Customize opens. All
of them take `--world-type` (below): `--open-menu create-flat --world-type
flat=water_world`.

A GPU readback failure or a PNG write failure during `--screenshot`,
`--item-review` or `--panorama` exits with status 1 and logs the
error. Check the exit status before consuming any files from that run.

These examples use a separate `screenshots` save. `--new` ignores its existing
save, which is replaced when the game saves; use a different `--world` name to
keep a previous scene.

```sh
# Landscape.
cargo run --release -- --world screenshots --new --seed 42 --creative \
    --screenshot shot.png --pose 0,190,0,45,-35

# Flowing water.
cargo run --release -- --world screenshots --new --seed 42 --creative \
    --place 0,~,0,water --pose 0,120,-10,90,-30 --wait 1.5 --screenshot water.png

# Mobs at night.
cargo run --release -- --world screenshots --new --seed 42 --creative \
    --spawn zombie,6,~,2 --spawn pig,4,~,-2 --time 0.75 \
    --pose 0.5,92,0.5,0,-8 --wait 1.5 --screenshot mobs.png
```

A world the run creates can be of another type: `--world-type <id>` takes
Java's preset ids (`large_biomes`, `amplified`, `flat`,
`single_biome_surface`, `debug_all_block_states`), with a flat preset or its
shared text after `=` (`flat=redstone_ready`,
`flat=bedrock,3*dirt,grass_block;plains`) or the biome, one of the Nether's,
the End's or `the_void` too (`single_biome_surface=desert`; [what the types
look like](overworld-terrain.md#world-types-v114)). `--no-structures` turns
Generate Structures off and `--bonusChest` asks for a bonus chest (not with
`--hardcore` or in a debug world). Like `--seed`, they don't change a world
that is there. A debug world always starts in Spectator at 0, 80, 0; its
blocks go south-east from 1, 70, 1 and its entities north-west from -8, 70, -8
([Debug Mode](gameplay.md#debug-mode)). A server takes its type from
[`server.properties`](lan.md#serverproperties).

For UI captures, add `--f3` for the debug overlay, `--open-inventory` for
the inventory, `--open-recipe-book` for the recipe book (in the inventory, or
beside a crafting table opened with `--open-block`; `--recipe-alternatives
oak_stairs` also opens the alternatives of the button making that item), `--creative-tab <id>` for
the creative inventory on a tab such as `building_blocks`, `search` or
`combat`, or `--open-menu pause|options|video|sound|controls|mouse|keybinds|accessibility|lan`
for the menus. Use `--weather rain` for rain (snow in cold biomes)
and `--give iron_pickaxe --give coal,16` to add items to the inventory.
`--drop` throws items in front of the player. In
survival, `--health 5 --air 6 --food 8` sets the vitals; `--health 0` opens the death
screen, and with `--hardcore` (which makes a world the run creates a Hardcore
world) it is the Hardcore death. `--open-block` opens any workstation or
container block, the crafting table included. To see a [map editor](map-making.md),
set a structure block or jigsaw with `--command` and pass its coordinates
to `--open-block` in Creative with commands enabled.
On a bed (both halves placed, the pose beside it, `--time 0.75`)
it lies down, and `--wait` shows the view fading. `--advancement "story/root nether/explore_nether,3"`
starts with advancements earned, or that many of one's requirements met;
`--advancement-view nether` opens the advancement screen on a tab, or on an
advancement's card (`nether/explore_nether`), and `--toast story/mine_stone`
keeps an advancement's toast on screen. `--stats jump=12,mined:stone=40` sets statistics (`--open-menu statistics|statistics_items|statistics_mobs` shows them), `--xp 30` sets the experience level and `--orbs 40` spawns orbs worth 40
points four blocks ahead. `--cursor 490,632` starts with the mouse at those window
pixels, so a capture shows what a hover shows (a slot's tooltip, or a chat
line's hover text with `--open-console`). `cargo test --release icon_sheet -- --ignored` writes every item icon
to `target/item_icons.png`.

To see two levels in a single capture, use `--pad-player play` and
`--pad-dimension` with a built-in name or the ID of a loaded pack
level. The second player starts at the host's coordinates and faces
the same way. The [split-workshop scene](../tools/capture_scenes.json)
then runs a function as Player2 to point their camera through the
observatory's copper ring.

`--press <keys>` (repeatable) sends input once the scene has loaded.
Use Java's key names. `--press f3+b` shows hitboxes, `--press f3+f6` opens
Debug Options, `--press 1` opens a spectator's menu and `--press mouse.left`
clicks. A final `+` keeps the keys held through the picture, as in
`--press f3+f4+` for the game mode switcher or `--press mouse.right+`
with a spyglass. The capture waits for a tick to process the input
unless the game is paused. Once players arrive, a private game holds
the scene still until the terrain in each view has finished meshing.
For example, `--press mouse.right`
in the [workshop](custom-dimensions.md#visit-both-levels-in-split-screen)
runs the switch's reward before the picture is taken.

`--command "/spectate @e[type=creeper,limit=1]"` captures a mob's view.

To point a capture at a structure, find it without starting the game:
`cargo run --release --no-default-features --example locate_structures -- 42`
prints the nearest village, outpost, ancient city, trial chamber, trail
ruins, ruined portal, buried treasure, ocean ruin, temple, shipwreck,
monument, stronghold, mineshaft and desert well to the origin for that seed
in the latest world generation, then the buried treasure chest's depth, the
nearest trail ruin's piece bounds (for cut-away poses), the nearest Nether
fossil and the eight nearest bastions with their kind (run it through
`scripts/boat-check.sh -- 'cargo run …'` to keep the build off the Mac).
To dig into buried content with `--place x,y,z,air`, list the cells top
down: removing a cell under sand or gravel first drops it into the hole. The camera looks along `(cos yaw, sin yaw)` in x and z,
so a pose of `x-40,y+35,z+40,-45,-30` looks down at a structure at `x,y,z`.
Underground structures need a camera in open air inside them and
`--effect night_vision,600` (or `night_vision,infinite`); `--effect` also
takes `ambient`, `hideparticles` and `hideicon` after the amplifier, as in
`--effect conduit_power,infinite,0,ambient`. `--no-hud` also hides the
inventory, so leave it off for UI captures. The
[2026-11-09 stabilisation pass](verification/2026-11-09-stabilisation-pass.md)
lists the poses it used.

### Screenshots on Boat

`scripts/boat-capture.sh` renders captures in this worktree's
[Boat sandbox](#boat-checks) and copies the PNGs back, so an agent can see a
visual change without running the game on the Mac:

```sh
scripts/boat-capture.sh --scene materials          # a group from the comparison scenes
scripts/boat-capture.sh --scene inventory --scene day
scripts/boat-capture.sh                            # every comparison scene
scripts/boat-capture.sh --name water -- --world w --new --seed 42 --creative \
    --place 0,~,0,water --pose 0,120,-10,90,-30 --rd 4 --size 1280x720
```

It runs through `scripts/boat-check.sh -- CMD`, so it uses the same sandbox,
slot (`VC_BOAT_SLOT`), lock and warm `ci` build, and the sandbox stops when
it ends. The first run on a sandbox installs Xvfb and Mesa's software Vulkan
driver (lavapipe). Each run builds the game with the `ci` profile, starts one
virtual X screen of 3840 × 2160 and runs
[`tools/capture_scenes.py`](../tools/capture_scenes.py), one game per capture
with its own data folder. The PNGs, `manifest.json` (the commit, the
renderer and every capture's settings and arguments) and the log of any
capture that failed land in `target/captures/<commit>[-dirty]/` (`--out`
picks another folder). The game sees `llvmpipe (LLVM …) (Vulkan)` as its GPU.

**Software captures show appearance only, never performance.** They run at
a few frames per second, and nothing about their timing says anything about
the Mac. The FPS counter that shows in UI captures is not a measurement.
Frame-time runs, when one is made, stay on the reference Mac
([§6.1](roadmap.md#61-reference-configuration-and-frame-time-gate)).

Differences from Metal seen so far (2026-11-23,
[record](verification/2026-11-23-v0.18-foundation.md)):

- Colour: the surface is an sRGB format on both, and textures are sRGB, so
  colours match to within rounding. UI flat colours are encoded the same
  way on both (see the [colour pipeline](art-and-ui.md#colour-pipeline)).
- Both renderers use one sample per pixel. For an unfiltered comparison
  leave Edge Smoothing off. The optional [filter](verification/2026-12-13-graphics-overhaul.md#world-edges)
  works on world colour and depth before hands and UI.
- Precision: llvmpipe computes in 32-bit floats like the Mac's GPU, but its
  texture filtering and derivative maths are not bit-identical: compare
  captures from one renderer with each other, never a Boat capture with a
  Mac capture pixel for pixel.
- Speed: a world at render distance 8 took about 5½ minutes to settle and
  capture on a `large` sandbox, so the comparison scenes use render
  distance 6 for world scenes, 4 for in-world UI scenes and 2 for the title
  screens.

### Item review sheets

`--item-review DIR` (v1.0 gap track 6) stages every registered item, one a
frame, and lays the frames into contact sheets `items-NN.png` in DIR, 6 ×
5 tiles each: the slot icon and the same icon three times as large under
its list index and Java id, the item lying dropped on a block 1.15 ahead
of the pose (at the bottom of its bob, turned to show two sides), and the
item held in first person. The list is every Java 26.3 item id the game
resolves, then the game's own variants; `--item-review-range 2,13,30-35`
picks entries by index. Run it at `--size 320x320` with a block placed
under the stage; the review runs in about 1½ minutes on Boat:

```sh
places=(); for x in -1 0 1 2 3 4; do for z in -2 -1 0 1 2; do places+=(--place "$x,150,$z,smooth_stone"); done; done
scripts/boat-capture.sh --out target/captures/item-review --name review -- --world review --new \
    --seed 42 --creative --pose 0.5,151,0.5,0,-24 --place 1,151,0,smooth_stone --size 320x320 --rd 2 \
    --time 0.25 --gamerule advance_time=false --weather clear --gamerule advance_weather=false \
    --animation-time 7.3 "${places[@]}" --item-review /home/user/captures/review
```

A larger `--size` (640x640) with a short range is a closer look at a few
items.

### The title panorama

The title screen's panorama is six 1024 x 1024 faces in
[`assets/panorama/`](../assets/panorama/), rendered by the game itself
(v0.18 Track 7, [record](verification/2026-11-23-v0.18-title.md)): a
savanna village with a pond and a river, seed 1234, seen from
-942, 78, 190 at time 0.2. `--panorama DIR` with `--screenshot`, a square
`--size` and a `--pose` renders the faces from the pose once the scene has
settled, one 90-degree view a frame (north, east, south, west, up, down,
`panorama_0` to `panorama_5`, Java's order), writes them as RGB PNGs and
then takes the screenshot. To regenerate them on Boat:

```sh
scripts/boat-capture.sh --out target/captures/panorama --name preview -- \
    --world w --new --seed 1234 --creative --pose -942,78,190,0,0 --rd 8 \
    --size 1024x1024 --no-hud --time 0.2 --gamerule advance_time=false \
    --weather clear --gamerule advance_weather=false --animation-time 7.3 \
    --panorama /home/user/captures/panorama
cp target/captures/panorama/panorama/panorama_*.png assets/panorama/
```

(`/home/user/captures` is the folder the script copies back.) Look at
every face before committing it, and keep `assets/manifest.json`'s
provenance in step with the seed and pose. A different size needs equal
power-of-two squares and `FACE_SIZE` in `src/title.rs`. The faces are
embedded in the executable (3.5 MB) and decoded on a thread when the title
first opens; the title shows the old turning sky until they are on the GPU.

### Comparison scenes

[`tools/capture_scenes.json`](../tools/capture_scenes.json) lists named,
reproducible before/after scenes. Groups include the following.

- `compositing` covers seven 1280 × 720 scenes at render distance 2.
  Run `scripts/boat-capture.sh --scene compositing`. In `window-materials`,
  follow the stripes behind clear and stained glass blocks and panes.
  `window-stack-local` and `window-stack-split` translate the same two
  layers and camera across a chunk boundary. Compare the central overlap
  away from the edges. The `window-reverse-local` and `window-reverse-split`
  pair face the other way, with blue nearest the camera.
  `window-main-hand` and `window-off-hand` swap a
  gold block and stained glass against the sky and a striped wall.
- `density` builds the two fence arrays that exceeded a single draw's
  index capacity. `coverage` compares glass and oak leaves at 16, 32 and
  64 blocks from the camera. Both groups use the audit's 640 × 360 view.
  On Boat the ignored `surface_sheet` test writes tiles, repetitions and
  mips to the path in `VC_SURFACE_SHEET`.
- The `edges` group captures `timber-roof` at 640 × 360 and
  2560 × 1440, and `timber-roof-smooth` at 640 × 360. Check the roof
  against the sky and the pixels inside the nearest wood grain.
- `superflat`: the nine Superflat presets of seed 12345, each at one of its
  structures, and Classic Flat's layers in a square hole.
- `materials`: a stone and ore wall over deepslate, a torch-lit stone room's
  ceiling, a stepped grass and dirt hillside, a small forest, sand dunes, a
  palette wall of 32 common blocks, and `material-items`: material blocks
  in the hotbar (stone held) and nine dropped blocks on grass and stone.
  All are built with `--place` high above the terrain, so they don't change
  when world generation does, and each is captured at 1920 × 1080 and
  1280 × 720 with Auto GUI scale.
- `mobs`: nine mobs and dropped items on uneven grass at sunrise (held
  below the sunburn threshold, so the undead survive the wait) and at
  midnight, and two close-ups pinned with `--still-mobs` (v0.18 Track 6):
  `mobs-still-farm` (chicken, pig, cow, sheep and wolf on one- and
  two-block steps, with dropped items) and `mobs-still-hostile` (villager,
  zombie, skeleton, creeper, enderman and spider) at noon, and four more
  pinned rows of the other mobs: `mobs-still-village-nether`,
  `mobs-still-animals`, `mobs-still-small` and `mobs-still-large`.
- `ui`: the survival HUD, inventory, recipe book, a crafting table with the
  recipe book, a furnace, the creative inventory on two tabs, the pause menu,
  Video Settings, Accessibility Settings, the death screen and the
  Hardcore death, each at 1920 × 1080 and 1280 × 720 with Auto and fixed
  scale-2 GUI scales. Auto is already the largest scale that fits (4 and
  3), so it is the "large" case. `sign-text` (one 1080p capture) shows
  three signs with accented, ASCII and full-width lines.
- `title`: the title screen, Select World with four fixed saves and empty,
  and Create New World, at the same four sizes. `world-list-icons` repeats
  the four saves with real icons: before its captures, the tool opens three
  of the saves once each with `--world-icon` (a scripted run that takes the
  world's icon by the game's usual first-visit rule and waits for it), and
  the pre-0.6 world keeps the default icon.
- `create`: Create New World's three tabs, the World tab for a Superflat and a
  Debug world, and the Superflat, preset and Single Biome screens, at
  1280 × 720 and GUI scales 2 and 3 (v1.14 Track 17).
- `atmosphere`: the seeded landscape at noon, dusk and midnight, in rain and
  a thunderstorm, inside a water tank, and in the Nether and the End. Track
  8 also added `underwater-ocean` beside the seed's monument,
  `nether-arrival` at the portal and `cave-ceiling-night` in a torch-lit
  room at midnight ([record](verification/2026-11-23-v0.18-atmosphere.md)).
  The v1.11 arrival faces a wall. Use `nether-overlook` for haze across
  a lava sea and `river-bend` for reflections against steep banks.
  `aquarium-ceiling` looks up through a glass roof from an air pocket.
- `effects` covers the [Enhanced effects](graphics.md) at 1280 × 720:
  `lamp-hall` (bloom, coloured light, occlusion), `lamp-rooms` (coloured
  light either side of a wall), `held-torch` (a lamp in the hand),
  `slatted-barn` (light shafts), `clear-pool` (water) and `wet-street`
  (materials and rain). To
  see one effect alone, capture a scene's arguments with
  `--graphics-effects off,NAME=high` added. `capture_scenes.py args NAME`
  prints them.
- `structures` includes `village-paddock` for afternoon lighting on hay,
  fences and trees. Compare the terrain separately from moving animals.
  Pair `paddock-window` with the UI scene `paddock-book` to see the
  same animals, stained glass and held items before and after opening
  the recipe book.
- In `mobs`, compare `pasture-coats`, `pasture-young` and `night-costumes`
  for climate, age, equipment and light. `mobs-frogs`, `mobs-axolotls`,
  `mobs-tropical-fish`, `mobs-water-night` and `boats` show the water mobs'
  variants and a boat of every wood. The ignored `mob_atlas_sheet`
  test writes the packed sheets to `VC_MOB_ATLAS_SHEET`.
- Also in `mobs`, `mobs-still-cats` to `mobs-still-wolf-armor` show each
  textured land and air mob from the front and the side, adult and young,
  in every variant, and `mobs-still-land-air-night` shows one of each by
  lantern light (v1.14 Track 12). `mobs-still-land-air-behind` and `-far`
  show them from other sides, and `mobs-still-unseen-gear` what an
  invisible one still wears. The ignored `mob_skins::sheet` test draws
  chosen models from five sides without a GPU. Set `VC_MOB_SHEET` to
  the looks and `VC_MOB_SHEET_OUT` to the PNG's path.
- `flying` holds everything that flies still: arrows and tridents, thrown
  items, experience orbs, arrows stuck in a player, and fishing lines in
  first and third person, from the side and in split screen (v1.14 Track
  19).
- In `ui`, compare `portrait-survival`, `portrait-book` and
  `portrait-creative` with their `-queued` variants. The latter opt in
  to Queue Notices. These six scenes use one 1280 × 720 view each.

Each scene records its seed, game mode, pose, placements, spawned mobs,
time, weather, dimension, resolution, GUI scale, render distance and held
animation time; `defaults` fills in what a scene leaves out, and every
scene holds the time and weather with game rules. `python3
tools/capture_scenes.py list` prints them, and `args NAME` prints the
command line of each variant. `scripts/boat-capture.sh` puts one folder of
PNGs per commit under `target/captures/`.

Run `scripts/boat-capture.sh --scene workshop` to compare the crystal
switch before and after a right click. Add `--scene workshop-editors`
to see the [lantern's Save, Load and jigsaw screens](map-making.md#copy-a-lantern).
Each scene aims at a block and presses Use. The
[desktop test](../src/app/dimension/custom_tests.rs) also clicks the
buttons and reopens the world to check the copy and the joint.

Each scene's `datapacks` list
names folders under [examples/datapacks](../examples/datapacks). The
runner copies those folders into a fresh `saves/capture/datapacks/`
under that scene's data directory before starting the game. To run
the printed arguments by hand, copy those packs first.

Moving animals and simulation
ticks during loading can differ between runs. `--still-mobs`
(capture-only) pins animals. A mob that has landed stops updating (no AI, movement, sunlight
burning or sounds), turns to face the starting camera and keeps its
lighting current; a mob placed standing on a full block is held from its
first tick, and fliers hold still after ten ticks. Withers don't fight,
shulkers keep their lids as they are and dragons stay where they were put.
The flag also restarts
the entity random sequence from the world seed before the scene's
scripted throws and spawns, so wool colours, babies and variants come out
the same every run, and the pinned scenes compare like with like.
`--burning` (capture-only, v1.0 gap Track 8d) starts the player alight
for ten minutes and holds `--still-mobs` mobs still on fire, for captures
of Java's flame; the `burning-mobs` and `burning-player` scenes instead
set mobs and the player alight the ordinary way (the noon sun, a fire
block), so they run on older commits too. `--show` (capture-only, v1.14
Track 7, repeatable) keeps something going until the capture:
`player,name,x,y,z,yaw[,item[,off]]` stands another player there, holding
the item (first, when later ones name the player);
`use,ticks[,off][,player]` holds the selected or off-hand item in use for
that long, for this player or another; `totem,ticks` shows
a totem that far through its turn over the view, with its burst;
`players[,name=ms...]` holds the Tab list open with those latencies;
`hotbar,text` shows the selected stack just arrived, with its name and
that action bar message; `saving` shows the autosave indicator; `asleep` lies the player down;
`sneak,player` has another player sneak; `distortion,percent` sets
Distortion Effects and `fov_effects,percent` FOV Effects (a `--pose`
player flies, which widens the view); `stuck,count[,player]` sticks arrows in this player or
another; and `fly,what,x,y,z[,dx,dy,dz][,fire]` (v1.14 Track 19) holds
something that flies there, pointed that way, on fire or not: `arrow` (or
`arrow:shaking`), `spectral_arrow`, `tipped_arrow`, `trident` (or
`trident:glint`), `snowball`, `egg`, `egg:blue`, `egg:brown`, `ice_ball`,
`experience_bottle`, `ender_pearl`, `eye_of_ender`, `splash_potion:id`,
`lingering_potion:id`, `firework_rocket` (or `firework_rocket:shot`),
`llama_spit`, `wind_charge`, `experience_orb:value` and `fishing_bobber`,
this player's line or `fishing_bobber:player`'s. `--turn <degrees per second>`
(capture-only) turns the camera into the captured frame: the frame before
it is drawn turned back by about one frame's turn, and the capture keeps
the `--pose` view, so motion blur and temporal smoothing show a camera in
motion (the `temporal` group). Only the camera turns. A scripted click
still aims along the pose.

`python3 tools/compare_captures.py target/captures/<before> target/captures/<after>`
puts each capture the two folders share side by side (before on the left)
in `target/captures/compare-<before>-<after>/`.

To add a scene, append it to the JSON with a new name, rather than changing
an existing scene, so earlier captures keep comparing like with like. The
`capture_scenes` integration test checks that every block, item, mob,
effect and setting it names exists.

### Renderer diagnostics

The [graphics record](verification/2026-12-13-graphics-overhaul.md)
gives the sampling regions, work totals and limits for the images above.
A capture logs its frame, settings, effects, traffic and per-view counters.
World benchmark JSON also records the individual visual options and
whether sun shadows are supported. These counters describe submitted
work and carry no claim about frame rates. For
every frame, set `RUST_LOG=warn,voxelcraft=info,voxelcraft::frames=debug`
in the environment of the game. `of_buffers_chunk_bytes` is included in
`buffer_bytes`, and `of_textures_animation_bytes` in `texture_bytes`.
A skipped frame drains pending writes and has separate diagnostics.
In each view, `loaded_mobs` counts loaded creatures. `mob_images` counts
camera candidates after culling, including illusion copies. Extra poses
needed by the sun alone appear in `shadow_only`.

The opt-in [surface test](../src/render/surface_tests.rs) opens a small
X11 window. Run it on Boat with software Vulkan. It checks real readbacks,
including reduced array limits and disabled optional device features.

```sh
scripts/boat-check.sh -- 'bash scripts/boat-packages.sh xvfb xauth mesa-vulkan-drivers libvulkan1 libx11-6 libxcursor1 libxrandr2 libxi6 libxkbcommon-x11-0 &&
  xvfb-run -a cargo test --profile ci --locked --bin voxelcraft -- render::surface_tests::window_and_reduced_device --ignored --nocapture'
```

## Hands-on runs

No release or check requires these (owner, 2026-11-14): the owner's play is
the hands-on evidence. If an agent is asked to play the game through
computer use anyway, it needs two things the scripted scenes don't. The game has to be an
app: a bare `target/release/voxelcraft` isn't listed, so wrap the build with
`scripts/test-app.sh BINARY`, which makes an ad-hoc signed
`target/hands-on/VoxelCraft Test.app` with its own bundle identifier, and
launch that with `open -n … --args --data-dir "$PWD/target/hands-on/data" --no-update-check`.
And the screen has to be unlocked: a locked session has no windows, so
attaching fails with `cgWindowNotFound` and windowed benchmark runs are
rejected as occluded. Check with
`ioreg -n Root -d1 -a | grep -A1 CGSSessionScreenIsLocked` before starting,
and leave hands-on play and gate runs for when the owner is at the machine
rather than working around the lock.

## Sound export

```sh
cargo run --release -- --export-sounds
```

Writes every synthesized sound to `target/sounds/*.wav` and prints statistics.
The game itself synthesizes the blocks' own sounds on their first use (v1.0
Track 3); the export renders all of them, the same bits.
This command exits without opening the game window. See [procedural sound](architecture.md#procedural-sound)
for synthesis and mixer details.

## Command-line reference

```sh
cargo run --release -- --help
```

`--help` and `--version` exit successfully when used alone. Flags and defaults
are defined in [src/main.rs](../src/main.rs).

## Live performance scene suite

The initial scene definitions are in `benchmarks/scenes.json`. Run
`python3 tools/benchmark_scenes.py` for three measured runs per scene, with ten
seconds of warm-up and sixty measured seconds (streaming uses 180 seconds).
The tool builds a release executable with a runtime source fingerprint, records
hardware and executable identity, and writes per-frame samples and summaries
under ignored `target/benchmarks/`. Set `CARGO_TARGET_DIR` normally if you use a
shared build cache. Run benchmarks on AC power without concurrent builds or GPU
workloads. A `building` run averaging exactly 120 FPS means something outside the
game held frames to the 120 Hz display (seen on battery on 2026-10-24), so its
figures measure the display, not the game.

Use `--quick --repeats 1` only to smoke-test the runner. Such results are always
ineligible for acceptance. `--native-resolution WIDTHxHEIGHT` writes a separate
native-resolution run; use a separate `--output` folder. The normal reference
configuration requests 1920 x 1080 physical pixels and rd=8. Each report records
the actual surface dimensions. VSync is disabled and the normal renderer,
world streaming and 20 Hz simulation remain active. Controlled camera flight
and initial health are explicit fixture overrides; these scenes do not replace
ordinary-player tests or the full roadmap biome/encounter matrix.
Survival and streaming cameras fly 24 blocks above the generator's surface along
their routes and face their direction of travel. The entity scene holds dawn with
no daylight cycle or natural spawning, so its 160 mobs do not burn. Until sampling
starts it also removes every mob outside that 160-mob fixture, because chunk
generation adds creature herds that `doMobSpawning` doesn't stop. The
`materials` scene clears the ground ahead of the camera and lays one state of
every v0.12 block (states 16384–29695) over a 25 x 25 grid three blocks
apart. It adds stone beside a block that needs support and writes text on
both sides of every sign. In front of the grid is a wall of item frames
holding items. Building it takes several seconds, which count toward cold
load but not toward warm-up or samples. Runs whose view or simulation distance
differs from `benchmarks/scenes.json` (256 and 160 blocks) are rejected.

Three atmosphere scenes (v0.18 Track 8,
[record](verification/2026-11-23-v0.18-atmosphere.md)) measure what the fog,
clouds and weather cost. `weather` flies the survival orbit in a full
thunderstorm held at noon (`advance_time` and `advance_weather` off), with
rain sheets, the rain fog, the storm's sky and clouds, and lightning bolts
and sky flashes. `underwater` clears a 35 x 35 column at spawn and builds a
glass-walled tank of still water 33 x 33 and 12 deep on sand with a fixed
scatter of seagrass, with the camera 5.5 blocks above its floor, turning:
water fog, the surface from below and translucent water. `nether` starts in
the Nether where its portal arrives for the seed and turns the camera in
place there. Their reports record the dimension and the rain and thunder
levels. Run them with `--scenes weather,underwater,nether`.

The two menu scenes open each screen in their `screens` list for two seconds
in turn. `menus` does this in a world at spawn, with the camera turning: the
pause menu, Options and each Options sub-screen, then the inventory. `title`
starts on the title screen with no world open and cycles through Select World,
Create New World, Multiplayer, Direct Connection, Options and its sub-screens.
The pause screens stop the simulation as Java's do, so these runs skip the
tick and pause checks. `title` also skips the view-distance check. Run just
these two with `--scenes menus,title`.

A benchmark run ignores keyboard, pointer, controller and focus input. It never
autosaves or saves, including when its window is closed. Its window asks for
focus and stays above other windows, since one started from a terminal or an
agent otherwise opens behind the active app; it can't show over a locked
screen or a display that has gone to sleep. Keep it visible and unobstructed. Frames skipped because the surface is hidden or
occluded are counted, and any skipped frame makes the run invalid.

Reports include average FPS, the reciprocal of the mean of the slowest 1% of
frames, p50/p95/p99/worst frame time, stalls over 50 ms, cold load and process
RSS. World scenes also report `frame_phases_ms`: mean milliseconds per phase
of the frame (streaming and polling, the due ticks, uploads, entity geometry,
the rest of the scene, acquiring the image, drawing, presenting) over all
frames, over the slowest 1% and over the frames that ran a tick, with `other`
for time outside the phases. At several hundred FPS the slowest 1% are the
tick frames, so read the gate's tail there before profiling the average. They also include completed versus expected simulation ticks, paused and
discarded simulation time, unpresented frames and entity populations at sample
start and end. Present mode is reported as requested and as resolved from the
surface's supported modes, along with the relevant options. GPU memory is
reported in two forms. The chunk quad arena's used and reserved bytes are always
recorded. Device-allocator totals are `null` where the backend provides no
allocator report, including Metal on macOS; `null` never means zero.
Where the adapter supports timestamp queries, benchmark runs time each
frame's render passes on the GPU (`gpu_timestamps` says whether they did).
The timestamps are read back a few frames late, so timing never stalls a
frame; a frame whose readback slot is still busy is left untimed. Each scene
report keeps `frame_acquire_ms` and `frame_gpu_ms` beside `frame_times_ms`,
and `gpu_timestamp_ms` gives GPU time (mean, p50, p99, slowest 1% mean,
worst) over all frames, the slowest 1% of frames, frames that waited more
than 4 ms to acquire an image and the rest. The timestamps include every
recorded render pass, including any final colour conversion. Copies,
queue writes and the wait for presentation are outside the pass times.
If the 64-pass budget is exceeded the whole timing sample is dropped.

Each report has `acceptance_eligible_configuration`, `run_valid` and
`ineligible_reasons`. A run is valid only with zero paused time, completed ticks
within max(2, 0.5%) of 20 per sampled second (neither applies to the menu
scenes), zero unpresented frames and, for
the entity scene, start and end populations within 5% of 160. The runner's
`reference_gate_passed` also requires every run's `frame_thresholds_passed`
(the 120 FPS gate offscreen, no frame over 50 ms windowed), enhanced graphics, an uncapped resolved
present mode, a matching source fingerprint, M5 hardware, all scenes and three
repeats. The fingerprint covers the files embedded by `build.rs`, including
`packaging/icons/*`. `reference_gate_problems` lists each failure. Run
`python3 -m unittest tools/test_benchmark_scenes.py` after changing the gate.
Neither this suite nor the older offscreen sweep alone proves 1.0 performance
acceptance.

Releases no longer run these suites (owner, 2026-11-27): they are for
diagnosing a reported performance problem or for a run the owner asks for.
The frame-time gate (owner, 2026-11-14; [roadmap §6.1](roadmap.md#61-reference-configuration-and-frame-time-gate))
needs two full suites at the measured commit. `--offscreen` runs the
gate itself: each scene is drawn into an offscreen image of the same size and
nothing is presented; each frame waits for the frame two back to finish on
the GPU, as a window's three images would make it, so the interval is the
larger of the CPU's and the GPU's time. A run passes with a 1% low of at
least 120 FPS and p99 at most 8.33 ms. The plain windowed suite then checks
for stalls: a run passes when no frame is over 50 ms. Offscreen runs also
compare builds when the window can't stay visible (add `--seconds N` for a
shorter sample, which never passes, and `--executable` for each build;
[example](verification/2026-11-14-drawable-wait.md)).

The low-level flags are `--benchmark-scene`, `--benchmark-output`,
`--benchmark-warmup`, `--benchmark-duration`, `--benchmark-offscreen`,
`--benchmark-frame-latency`, `--benchmark-window-mode`,
`--benchmark-no-gpu-timestamps` and `--size WIDTHxHEIGHT`.
The legacy `--bench-render` remains available for historical comparisons.

### Render-distance comparison

`scripts/compare-render-distance.sh` compares two builds' frame times at
several render distances in one command on the reference Mac (v1.0 Track
2). With no options it builds v0.17 and the current commit (`HEAD`;
uncommitted changes are left out) with `--release`, each in a temporary git
worktree, copying each binary out of the shared target folder before the
next build. It then runs the offscreen suite with each binary at render
distances 8, 16 and 24 (256, 512 and 768 blocks): the `survival`,
`streaming` and `entities` scenes, three 60-second runs each, about an hour
and ten minutes in all. It prints a Markdown table of each scene's mean
average FPS, 1% low, p99 and GPU p99 for both builds, with the change in 1%
low, and saves it as `table.md` beside the results in
`target/benchmarks/<date>-render-distance/`.

```sh
scripts/compare-render-distance.sh
scripts/compare-render-distance.sh --base v0.18 --rd "16 24" --scenes streaming --repeats 1 --seconds 30
scripts/compare-render-distance.sh --table target/benchmarks/2026-11-26-render-distance
```

`--base` and `--head` take any commit, `--rd` the render distances,
`--scenes` the scenes (both builds must have them), `--repeats` and
`--seconds` the runs, `--out` the folder, and `--table` reprints an earlier
run's table. The runner's `--rd` sets the render distance; anything but 8
is a comparison run, never gate evidence, and the summary says so.

### Presentation experiments

The runner can change how frames reach the screen. Each option is recorded
in the summary's `presentation_options` and in every run's `options`. The
defaults are the reference configuration and add no flags.

- `--frame-latency N` (1–3, default 2) sets the surface's maximum frame
  latency. On Metal, wgpu 30 clamps it to 1–2 and gives the layer one more
  drawable than that, so 1 means two drawables and both 2 and 3 mean three,
  the most a `CAMetalLayer` allows. Reports record
  `metal_maximum_drawable_count`.
- `--window-mode borderless` uses macOS's native fullscreen Space;
  `--window-mode exclusive` switches the display mode and asks for a
  1920 × 1080 mode, falling back to the largest. Reports record the mode
  the window ended up in and the display, with its modes for exclusive runs.
- `--no-gpu-timestamps` turns GPU timing off, to check it costs nothing.

The gate still needs 1920 × 1080 physical pixels. A borderless run on the
built-in display renders at the display's own size, so the game marks it
"resolution is not 1920x1080" and the run is invalid. Compare its acquire
waits and GPU time, not its FPS. An exclusive run is 1920 × 1080 only if the
display offers that mode. Even then, any frame latency or window mode other
than the default makes the protocol a "presentation experiment" that can't
pass the gate. Adopting one for the gate is the owner's decision in
[roadmap §6.1](roadmap.md#61-reference-configuration-and-frame-time-gate),
followed by a normal run with the new default.

The experiment owed for PERF-02/03 runs on the idle M5 on AC power with the
display held awake. The first command builds the executable; the rest reuse
a copy of it, so another checkout's build can't replace it. Each takes about
15 minutes.

```sh
out=target/benchmarks/$(date +%F)-presentation
scenes=building,automation,materials
caffeinate -d python3 tools/benchmark_scenes.py --scenes $scenes --output $out/reference
cp ${CARGO_TARGET_DIR:-target}/release/voxelcraft $out/voxelcraft
exe=$out/voxelcraft
caffeinate -d python3 tools/benchmark_scenes.py --executable $exe --scenes $scenes --output $out/no-gpu-timestamps --no-gpu-timestamps
caffeinate -d python3 tools/benchmark_scenes.py --executable $exe --scenes $scenes --output $out/latency-1 --frame-latency 1
caffeinate -d python3 tools/benchmark_scenes.py --executable $exe --scenes $scenes --output $out/borderless --window-mode borderless
caffeinate -d python3 tools/benchmark_scenes.py --executable $exe --scenes $scenes --output $out/exclusive --window-mode exclusive
```

`--frame-latency 3` isn't in the list because on Metal it is the same as the
default. Read each run's `gpu_timestamp_ms` in `summary.json`. A frame's
GPU time is measured after its own acquire, and the wait can depend on
earlier frames still in flight, so these are clues, not proof:

- If the frames that waited over 4 ms to acquire, and the frames just
  before them, show GPU times like the rest, the GPU is probably not late.
  The wait is then more likely the window server releasing a drawable, and
  the window-mode runs show whether skipping the compositor removes it.
- If the slowest 1%, or the frames before a slow acquire, show long GPU
  times, suspect the GPU work. Profile the GPU before changing presentation.
- If `no-gpu-timestamps` differs from `reference` by more than run-to-run
  noise, the timing itself costs something; say so in the record.
- If `latency-1` makes acquire waits longer, the drawable count matters, but
  three is already Metal's maximum.
