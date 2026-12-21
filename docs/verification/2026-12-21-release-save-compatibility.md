# UX-05b · Upgrading published saves from 1.0 through 1.11

On 2026-12-21 the current reader opened, changed, saved and reopened
worlds written by all four [public downloads since 1.0](../delivery-records.md#published-updates).
The reader was the development build based on `86aa3842`. No change to
the production reader, writer, IDs or file formats was needed.

## Where the files came from

Each tag below resolves to the full commit in its linked manifest.
`worldgen` is the generator number in the root level file. Sizes count
the writer's files, excluding the manifest.

| Tag and manifest | Tagged commit | worldgen | Bytes | Scenario |
| --- | --- | ---: | ---: | --- |
| [1.0](../../tests/fixtures/saves/1.0/manifest.json) | `c329f5c3672b2907992d35f9f73cba731c749a16` | 7 | 141,394 | Desktop host and guest, original raid statistics and recipe book |
| [1.8](../../tests/fixtures/saves/1.8/manifest.json) | `242c1f3121def4468acbb6e14fc463967e7c87d9` | 10 | 142,835 | Advancements, mined-block statistics, styled item name, locator icon, scoreboard and command storage |
| [1.10](../../tests/fixtures/saves/1.10/manifest.json) | `ea24cb597c960fb0be445be6a464d08fa6edd81d` | 12 | 213,673 | Guest in the Nether, credits seen, charged anchor and aged brittle ice |
| [1.11](../../tests/fixtures/saves/1.11/manifest.json) | `0b4b511e78b9f5e76dc981ba93c5766db93e5f6d` | 12 | 245,326 | Dedicated world, 33 guests, guest respawn anchor, operator and whitelist files, piston in flight |

The [reproduction procedure](../saves.md#published-release-fixtures)
uses Git archives, a Boat check sandbox, Rust 1.100.0 on Linux x86-64
and each release's locked crates. The [driver](../../tools/save_fixtures/release.rs)
runs as a test inside an archive. The [script](../../tools/save_fixtures/make-release.sh)
adds one test module and declares test features to select the APIs that
existed at the tag. All serialization runs in the archived game.

The desktop games opened under Xvfb with software Vulkan. The driver
used the releases' test-column helpers to keep the world small, populated
it before the main loop and called the synchronous world and options
saves. The 1.11 server bound an ephemeral loopback port, ran its own
operator and whitelist commands, ticked redstone twice and saved on
shutdown. Its properties writer used a fixed comment date and an empty
management secret. All players and worlds are test data.

The collected files total 743,228 bytes and include six complete region
files. No record, header, padding, level, option or player list was
trimmed or rewritten. The first builds used archives limited to build
inputs with optimization level 1 and 64 code generation units. Fresh
builds from complete Git archives with each tag's original `ci` profile
reproduced every file and all four manifests byte for byte (`diff -r`).
The manifests pin the SHA-256 digest of each collected file. The
repository disables Git line-ending conversion on save fixtures so
Windows checkouts retain the same bytes.

## What the upgrade checked

- [Storage tests](../../tests/save_compat/published.rs) read the original
  version, seed and generator, verify which file owns each chest, then
  save with no columns loaded. The save advances the generation, keeps
  `level.txt_old` and moves the remaining chest into its region. Both
  chests, the two book pages (including a pipe, newline and Unicode),
  one cow and one dropped stack load from disk.
- [Application tests](../../tests/save_compat/game.rs) start each game on a
  private copy, restore Zoe's profile and check experience, enchantment
  seed, recipes, statistics, Ender chest and a named, damaged and enchanted
  pickaxe on both the desktop host and guest. The hosts retain Survival
  with commands enabled in a world whose default mode is Adventure.
  The later saves retain the advancement, six gold-named diamonds, the
  sidebar score and team, locator color and negative integer in command
  storage. A returning guest enters the saved Nether level.
- The game gives Zoe three more experience points, increases her score
  where present and uses one Nether anchor charge where applicable. It
  removes one emerald from a chest, unloads its column and places obsidian
  in the other column. It saves all open dimensions and
  starts again. The checks repeat with the new contents, the original
  generator and the current saving version. The first replacement leaves
  the historical root level byte-identical in `level.txt_old`.
- The dedicated server saves as soon as it opens. It still has no host,
  keeps all 33 visitor IDs and restores Zoe as guest 33 with her Nether
  spawn anchor. It retains Hard difficulty, the 40-player limit, a
  level-two operator and Zoe's whitelist entry. The 1.11 moving gold
  block recorded progress 1 and previous progress 0.5. The current
  reader starts it at 0.5 on both opens, then it completes the push
  and lands on the next two redstone ticks.

## Checks

Rust checks ran through `scripts/boat-check.sh --` in the worktree's
Boat sandbox. These commands used the locked `ci` profile.

| Command | Result |
| --- | --- |
| `cargo test --profile ci --locked --test save_compat --test save_dimensions --test save_interrupted --test optimize_world` | 25 passed, one optional live-run test ignored |
| Same four targets with `--no-default-features` | 25 passed, same optional test ignored |
| `cargo test --profile ci --locked --bin voxelcraft -- app::save::release_tests app::commands::tests::release_fixtures app::settings::tests::every_release_options` | Three passed, including all four upgrades, the v0.x command defaults and 14 desktop options files |
| `cargo test --profile ci --locked --test dedicated_server --test dedicated_server_config` | Five process tests passed, including guest return after restart and the server's player lists |
| `bash tools/save_fixtures/cycle-current.sh` | The optional live-run test passed separately. The Linux game placed 101 blocks, saved on window close and loaded all 90 original region records on reopen. Both exits returned 0. |
| `cargo clippy --profile ci --locked --lib --bin voxelcraft --test save_compat -- -D warnings` | Passed |
| `cargo clippy --profile ci --locked --no-default-features --lib --test save_compat -- -D warnings` | Passed |
| `cargo clippy --profile ci --locked --tests -- -D warnings` | Passed, including the application's test-only code |

Local `cargo fmt --check`, `rustfmt --edition 2024 --check tools/save_fixtures/release.rs`,
`git diff --cached --check` and `python3 tools/check_doc_links.py` passed.

The archive check rejected an intentionally mismatched tag and commit.
In a disposable sandbox copy, adding a public release row without a fixture
made `every_published_update_has_its_tagged_fixture` fail with the missing
tag. Restoring the original table made the same test binary pass. The
table is read at test time so Cargo can reuse a build across documentation
changes.

## Scope

The [save policy](../saves.md) upgrade tests exercise controlled worlds
without rendering frames in the current build. The separate Linux window
cycle created its own disposable world under Xvfb. These checks do not
cover every saved field, package installation, a platform-specific update
or the owner's play. CI runs the full suite. The development version has
no fixture obligation until it is recorded as a public download.
