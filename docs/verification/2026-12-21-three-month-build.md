# Three months of roadmap work, 2026-12-21

[Current plan](../roadmap.md#three-month-build) · [Requirement inventory](../requirements.md) · [Player guide](../gameplay.md)

The release plan orders the work by version and leaves dates open. I
treated each month as a milestone on 1.12.0, the first unreleased build
at `86aa3842`. The ten isolated implementations and the shared pack
and command changes are integrated at `42013025`. The later fixes and
checks below use that combined tree. The Java comparison target is 26.4.
Each linked record identifies the observed classes or data, tests, and
differences that remain.

## What changed

| Milestone | Change | Evidence |
| --- | --- | --- |
| 1 | Retire an old pack after the last reader releases it. Keep an installed world usable during a failed replacement. | [Ownership](2026-12-21-pack-ownership.md) and [pack selection, validation and recovery](2026-12-21-pack-reload.md) |
| 1 | Open and re-save worlds written by published versions, preserve visiting players and their Nether progress, and detect missing release fixtures. | [Release saves from 1.0, 1.8, 1.10 and 1.11](2026-12-21-release-save-compatibility.md) |
| 2 | Use shared session actions for anvil, grindstone, smithing and trade results. | [Inventory accounting, offer selection and adapters](2026-12-21-shared-workstations.md) |
| 2 | Release open menus, equipment under edit, mounts and customers on travel, death and disconnect. | [Player departure and restart](2026-12-21-player-departure.md) |
| 2 | Send guests the host's appearance changes and clear old state. | [State packet, loopback and captures](2026-12-21-lan-appearance.md) |
| 3 | Navigate to a goat's run-up, strafe and retreat where appropriate, and maintain Wither targets. | [Movement and combat](2026-12-21-navigation.md) |
| 3 | Generate pending loot on inventory access, keep ungenerated data intact on passive reads and enforce spectator restrictions. | [Containers, comparators, automation, storage operations and restart](2026-12-21-container-loot.md) |
| 3 | Authorise sign actions on the server and tie an edit to its editor, side and serial. | [Sign interactions](2026-12-21-sign-interactions.md) |
| 3 | Resolve written pages, display item lore and share lectern pages with authorised readers. | [Books, lecterns and lore](2026-12-21-books-lore.md) |
| 3 | Apply tag and recipe changes in ordinary gameplay, and resolve nested loot tables, providers and slots against the same generation. | [Gameplay tags](2026-12-21-gameplay-tags.md) and [brewing, providers and nested slots](2026-12-21-pack-reload.md) |

Protocol 22 requires matching hosts and guests. Mob appearance uses
State (5), a sign edit uses 60 and a lectern page uses 61. Tag 59
remains free. No new block, item, terrain or state ID was allocated.
The individual records describe additive fields and persistence tests.

## Review and integration

Each Opus review used a fixed snapshot. The following issues changed
the implementation during integration.

1. Compile functions with the candidate's tags, recipes and advancements.
   Preserve newly discovered packs and compose two requests in one
   function. Distinguish valid, unsupported declarations from broken data.
2. Keep a merchant's claim during a freeze and release it on closure.
   Filter nonpositive entry weights when choosing loot. Show the cause
   of an open failure and clean up a failed new-world directory.
3. Clear a failed `--new` request before the next open. A [regression test](../../tests/save_compat/game.rs)
   checks the next world’s Overworld, Nether and End level files byte for
   byte after opening it. Keep streaming
   terrain when clocks are frozen, release the old pack at the title
   screen, include built-in registries during recovery and check ZIP
   integrity.
4. A guest has to be reading the current book and pass the host's
   protection checks to turn or take it. A local CLI placement leaves
   no unowned sign editor behind.
5. Compare the live and removed forms of a waterlogged chest consistently
   when recovering its name. Suppress old block entity drops and XP at
   removal during command replacements. Honour the last write when a
   command clears and refills a dropped item. Bound nested writes per
   command. The process still interns distinct payloads permanently.

The container merge combined mutable first reads with a separate,
read-only block view for loot conditions and slot copies. A command
source can count a plain range without rolling it. A limited group can
finish on the first holder and leave a later chest unopened. A nested
structure table inherits the same opener, random source and pack
generation. The host checks menu validity and the player's game mode
before changing slots.

## Placing a block with stored data

The four [block data readers](../../src/commands/block_nbt.rs) are
available to `/setblock` for signs, chest-backed inventories, lecterns and
command blocks. A state change or a change to the loaded data counts.
Using `keep` on an occupied cell changes neither. Unsupported kinds with
inline data still fail before placement. Item use, block predicates and
`/fill` have their own arguments.

```text
/setblock 10 150 10 barrel{LootTable:"minecraft:chests/village/village_cartographer",LootTableSeed:42L}
/setblock 10 150 10 chest{Items:[{Slot:3b,id:"minecraft:diamond",count:5}]}
/setblock 7 146 4 lectern[has_book=true]{Book:{id:"minecraft:writable_book",count:1}}
```

The tag replaces the entity's supported fields. Use `/data merge block`
to retain other fields. Comparing stored slots and the pending table
avoids generating items just to test for a change. A valid table takes
precedence over `Items`. The [container and command block tests](../../tests/nbt_data.rs)
cover repeats, empty tags, strict placement, rejected changes, replacing
the same block's inventory, and reopening deferred loot. They also check
names and locks. The input uses the same item predicates as other locks.
An unsupported predicate fails a direct command before it replaces the
existing block. A name can include styling. See the
[optional save field](../saves.md#region-files) and
[block name tests](../../src/world/kept/tests.rs).

A lectern's state can specify `facing`, `has_book` and `powered`. Its
stored book and page are independent. Written pages resolve on the
server when loaded. The [lectern tests](../../tests/books_lore.rs)
compare repeated commands, changed scores, clamping and persisted pages.

`/clone` copies the stored inventory, name, lock and pending loot together.
It also copies a lectern's book and page. A move clears the source after
taking its snapshot. A destination with the same block state still loses
old data absent at the source. `/execute if blocks` compares these fields.
The [world operations](../../src/world/command_edits.rs) cover those
records, signs and command blocks. Other specialised block inventories
still have separate storage and are outside this change.

The 26.4 server classes checked in the
[reference snapshot](../development.md#java-reference-on-boat) were
`BlockInput`, `SetBlockCommand`, `BlockEntity`, `LecternBlock`,
`LecternBlockEntity`, `RandomizableContainer`, `BaseContainerBlockEntity`,
`LockCode`, `CommandBlockEntity`, `CloneCommands` and `ExecuteCommand`.
The comparison covers behaviour and field names. The game's existing
codecs still define which fields and block kinds it can represent.

## Checks on the combined code

Use `scripts/boat-check.sh --` with the quoted Cargo commands below.
The local checks use the pinned formatter and documentation checker.
The milestone records above include the separate branch checks. See
the [final integrated runs](#final-integrated-runs) for the result
after the five reviews. Counts overlap between configurations and runs.

A pre-merge client run passed 272 tests across the relevant application,
integration and library targets. A second run passed 81 tests covering
nested slots, pending pack changes, recovery layouts and released saves.
The live-window cycle is a separate opt-in test. The first run of the
nested-slot test expected an assignment to double an input. The corrected
case uses an explicit increment and checks both the output and saved
contents.

### Earlier integration runs

The 272-test run included 37 application tests, 189 integration tests
and 46 library tests. The 81-test run included five application tests.
Clippy passed with warnings denied in both runs.

```sh
scripts/boat-check.sh -- 'cargo clippy --profile ci --locked --lib --bin voxelcraft --test pack_loot_context --test books_lore \
  --test death_and_respawn --test shared_workstations --test text_commands --test gameplay_tags --test \
  lan_loopback --test predicates --test command_leftovers --test sign_interactions -- -D warnings &&
cargo test --profile ci --locked --bin voxelcraft -- books_lore:: lan::lectern:: sign_click \
  sign_editor_typing appearance_tests:: reload_across_levels departure_tests:: frozen_levels_release \
  trading::tests:: workstation_tests:: release_tests:: &&
cargo test --profile ci --locked --no-fail-fast --test pack_loot_context --test pack_loot_leftovers \
  --test pack_loot_tags --test predicates --test datapacks --test command_leftovers --test books_lore \
  --test death_and_respawn --test shared_workstations --test text_commands --test lan_loopback --test \
  sign_interactions --test gameplay_tags --test pack_behaviour_tags &&
cargo test --profile ci --locked --lib -- loot_data:: datapack:: world::loot:: commands::items:: \
  commands::text::'

scripts/boat-check.sh -- 'cargo test --profile ci --locked --no-fail-fast --test datapacks --test pack_brewing --test \
  pack_ownership --test predicates --test save_compat --test command_leftovers &&
cargo test --profile ci --locked --bin voxelcraft -- pack_recovery screens_fit_every_window \
  world_creation_cleans_up release_tests:: &&
cargo clippy --profile ci --locked --lib --bins --test books_lore --test command_leftovers --test \
  datapacks --test death_and_respawn --test gameplay_tags --test java_workstations --test lan_loopback \
  --test mob_navigation --test mob_navigation_swim_fly --test pack_behaviour_tags --test pack_brewing \
  --test pack_dispense_behavior --test pack_loot_context --test pack_loot_leftovers --test \
  pack_loot_tags --test pack_models_round2 --test pack_ownership --test pack_recipes --test \
  pack_tags_26_4 --test predicates --test recipe_book --test save_compat --test shared_workstations \
  --test sign_interactions --test text_commands -- -D warnings'
```

The first combined run at `42013025` passed client Clippy and 561 tests
(289 integration, 194 library and 78 application). Five tests were
ignored. The subsequent runs below include the review fixes and more
targets.

### Final integrated runs

The fifth review covered the merged snapshot `42013025`. The changes to
block replacement, loot limits, inline block data, copying, names, locks
and the two new capture scenes came afterwards. The following runs
exercise those changes on Linux. Clippy checks the library, binaries
and the 28 changed integration targets with warnings denied. The test
commands select 78 integration targets plus the library and application
modules listed below. The table counts each passing test once per target
and configuration, across the [main runs](#commands-to-repeat-the-final-runs)
and the [additional module tests](#commands-for-the-additional-module-tests).

| Configuration | Library | Integration | Application | Total passed | Failed | Ignored by default |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Client, `79c2deb7` | 1,533 | 699 | 320 | 2,552 | 0 | 13 |
| Headless, `79c2deb7` | 1,520 | 692 | — | 2,212 | 0 | 11 |

The main runs passed 1,658 client and 1,438 headless tests. The
additional module runs passed 774 more library tests in each build,
including CLI trading, Nether mob behaviour and dispenser actions. All
125 additional application tests passed. Five also ran in the main
selection, covering release saves and settings, failed creation,
pack recovery and screen layout. They count once in the table.

Clippy passed in both configurations. Four of the ignored tests passed
in the [opt-in runs](#opt-in-checks) below. The remaining ignored tests
are manual measurements. They cover pathfinding, redstone dust, background
level ticks, chunk entity sync, mob movement, skylight, bubble columns,
mixer time and sound bank startup. The two audio measurements occur only
in the client configuration.

### Opt-in checks

Four more tests passed on the client build. The totals above exclude
these runs.

- [Overworld navigation](../../tests/mob_navigation.rs) used seed 7.
  Eight of fifteen zombies reached the player on generated terrain.
- [Nether navigation](../../tests/mob_navigation_swim_fly.rs) started
  twenty striders in lava and twenty ashore. After 30 simulated seconds,
  35 of the 40 were in lava.
- [Storage transactions](../../tests/storage_transactions.rs) ran 600
  actions for each of seeds 100 through 139. All 24,000 actions completed,
  including 231 reloads. The run checked comparator signals 1,295,262
  times across 87,698 simulation ticks.
- The [Linux save cycle](../../tools/save_fixtures/cycle-current.sh)
  launched the game and the agent client under Xvfb, reached the chest,
  closed the window, reopened the world and closed it again. Both
  processes exited with status 0. The game saved 91 chunks, loaded all
  91 on reopening and saved eight the second time. The fixture retained
  two records with 101 placed blocks. The [save test](../../tests/save_compat.rs)
  detected one expected state change. A daylight detector's power
  changed from zero to twelve, states 1281 and 1293 in
  [the block table](../../src/world/redstone_blocks.rs). Its identity
  stayed the same.

### Scripted scenes

All nine tests in the [capture tool suite](../../tools/test_capture_scenes.py)
passed. Three [scenes](../../tools/capture_scenes.json) ran at 1280 × 720
under Xvfb with Mesa lavapipe, on the same source as the client tests.
When a scene uses `--command`, `--open-block` now waits for those commands
to finish. Without commands it still opens at the original point before
scripted rides and controller seats.

- `lectern-inline-book` opened page 1 of 2. The heading was blue, the
  selector showed Ada in green and the scoreboard supplied 27 in red.
  The forward arrow, Done and Take Book were visible.
- `container-inline-loot` showed the title “Survey supplies” and two
  stacks in the middle row. Screen titles use the plain name.
- The existing `sign-edit` scene showed the text cursor, all four lines
  inside the board and the Done button.

The script saves PNGs and a manifest under `target/captures/combined`.
These scenes check presentation. The tests above cover permissions,
the first roll, the saved contents and repeated access.

### Commands to repeat the final runs

```sh
targets="--test books_lore --test command_leftovers --test container_loot --test datapacks \
  --test death_and_respawn --test gameplay_tags --test java_workstations --test \
  lan_loopback --test mob_navigation --test mob_navigation_swim_fly --test nbt_data --test \
  pack_behaviour_tags --test pack_brewing --test pack_dispense_behavior --test \
  pack_loot_context --test pack_loot_leftovers --test pack_loot_tags --test \
  pack_models_round2 --test pack_ownership --test pack_recipes --test pack_tags_26_4 \
  --test predicates --test recipe_book --test save_compat --test shared_workstations \
  --test sign_interactions --test storage_transactions --test text_commands"
related="--test adventure_and_locks --test anvil_naming --test background_levels --test \
  bees --test command_blocks --test command_followups --test command_travel --test \
  copper_golem_survival --test crafter --test dedicated_command_blocks --test \
  dedicated_server --test dedicated_server_config --test dispensing --test \
  entity_chat_commands --test entity_storage --test fishing_loot --test functions --test \
  headless_simulation --test hopper_sides --test java_block_loot --test java_block_mining \
  --test java_brewing --test java_bundles --test java_recipes --test java_registry --test \
  lan_dimensions --test lan_progress --test lan_status --test minecarts --test \
  mounts_and_water --test optimize_world --test pistons --test players_across_levels \
  --test process_persistence --test progression_save --test resource_pack_models --test \
  resource_packs --test save_dimensions --test save_interrupted --test server_commands \
  --test session_consumption --test shared_mining --test shared_placement --test \
  shared_screen_ranges --test shared_use --test stack_components --test styled_text --test \
  waxing --test workstations --test world_commands"
modules="datapack:: loot_data:: commands::items:: session::workstations:: \
  session::departure:: world::brewing:: entity::animals::ram:: lan::headless:: \
  world::container_loot:: world::loot:: world::automation:: world::jukebox:: \
  world::redstone:: world::double_chest:: entity::copper_golem:: session::storage:: \
  world::kept:: world::container_sides:: world::wood:: world::furnace:: \
  world::workstations:: world::utilities:: world::bees:: world::chest:: \
  world::command_edits:: resource_pack:: agent::menu:: crafting:: session::interact:: \
  session::wood:: session::recovery:: session::books:: session::archaeology:: \
  session::mining:: session::recipes:: commands::text:: commands::blocks:: \
  commands::template:: world::explosion:: world::piston:: world::dispensing:: \
  entity::minecart:: entity::villager:: commands::function:: commands::datapack:: \
  commands::compute:: commands::loot:: commands::sign:: commands::books:: \
  inventory::components:: inventory::extra:: session::bundles:: session::advancements:: \
  session::consumption:: session::placement:: session::copper_golem:: entity::look:: \
  entity::path:: entity::mob::brain_walk:: entity::wither:: entity::mounts:: \
  entity::nether::retreat:: entity::chunk_storage:: content::books:: \
  content::shulker_box:: text::tests:: commands::block_nbt:: commands::data:: \
  commands::command_block:: world::command_block:: commands::entity_nbt:: \
  commands::stack_nbt:: inventory::tests::"
app="app::lan:: app::containers:: app::hands:: app::agents:: app::trading:: \
  app::workstations:: app::sign_edit:: app::books:: app::inventory:: app::screen:: \
  app::save::release_tests:: pack_recovery screens_fit_every_window \
  world_creation_cleans_up reload_across_levels freeze app::gamepad:: app::pad_menu:: \
  app::clicks:: app::agent_menu:: app::server::tests:: app::across_levels:: \
  app::advancements:: app::guest_travel:: app::recipe_book:: \
  app::commands::tests::release_fixtures app::settings::tests::every_release_options \
  sign_click sign_editor_typing audio::tests::"

scripts/boat-check.sh -- "cargo clippy --profile ci --locked --lib --bins $targets -- -D warnings &&
cargo test --profile ci --locked --lib -- $modules &&
cargo test --profile ci --locked --no-fail-fast $targets $related &&
cargo test --profile ci --locked --bin voxelcraft -- $app"

scripts/boat-check.sh -- "cargo clippy --profile ci --locked --no-default-features --lib --bins $targets -- -D warnings &&
cargo test --profile ci --locked --no-default-features --lib -- $modules &&
cargo test --profile ci --locked --no-default-features --no-fail-fast $targets $related"

scripts/boat-check.sh -- 'cargo test --profile ci --locked --test mob_navigation --test mob_navigation_swim_fly --test \
  storage_transactions -- --ignored --nocapture &&
bash tools/save_fixtures/cycle-current.sh'
scripts/boat-check.sh --no-cargo -- 'python3 -m unittest tools/test_capture_scenes.py'
scripts/boat-capture.sh --out target/captures/combined --scene lectern-inline-book --scene \
  container-inline-loot --scene sign-edit

cargo fmt --check
rustfmt --edition 2024 --check tools/save_fixtures/release.rs
git diff --check 86aa3842
python3 tools/check_doc_links.py
```

### Commands for the additional module tests

```sh
otherLib="advancement::tests:: agent::tests:: agent::village_agent_tests:: \
  agent::command::tests:: checksum::tests:: commands::chat::tests:: \
  commands::fillbiome::tests:: commands::tags:: content::banner_patterns::tests:: \
  content::chorus::teleport_tests:: content::item_display::tests:: \
  content::mining::pack_tests:: creative::tests:: enchant::tests:: \
  enchant::loot_metadata_tests:: entity::animals::tests:: entity::aquatic::tests:: \
  entity::bobber::tests:: entity::equipment::tests:: entity::fox::tests:: \
  entity::frog::tests:: entity::happy_ghast::tests:: entity::mob::skylight_tests:: \
  entity::mob::equipment_effect_tests:: entity::mob::motion_tests:: \
  entity::mob::hurt_cooldown_tests:: entity::mob::dolphin::tests:: \
  entity::mob::goals::tests:: entity::mob::ground::tests:: \
  entity::mob::nether_ai::tests:: entity::mob_steps::tests:: entity::tests:: \
  entity::colored_sheep_tests:: entity::monster_spawns::tests:: \
  entity::nautilus::tests:: entity::nether::tests:: entity::panda::tests:: \
  entity::portal_travel::tests:: entity::shulker::tests:: entity::sniffer::tests:: \
  entity::spawn_rules::tests:: entity::sulfur_cube::tests:: \
  entity::villager_poi::tests:: entity::zombie_villager::tests:: grindstone::tests:: \
  lan::tests:: nbt::binary::tests:: physics::tests:: player::travel::tests:: \
  player::travel::powder_snow_tests:: session::allay::tests:: \
  session::allay::hand_tests:: world::block::tests:: world::bubble::tests:: \
  world::chunk_records::tests:: world::dismount::tests:: \
  world::dispense_behavior::tests:: world::fire::tests:: world::frosted_ice::tests:: \
  world::growth::tests:: world::block_state_tests:: world::rule_tests:: world::tests:: \
  world::remesh_tests:: world::potent_sulfur::tests:: world::rails::tests:: \
  world::redstone_order::tests:: world::sculk::tests:: world::shape::tests:: \
  world::shulker_box::tests:: world::snowy::tests:: world::vibration::tests::"
otherApp="app::commands::tests:: app::console::tests:: app::dialogs::tests:: \
  app::dimension::tests:: app::enchanting::tests:: app::hud::tests:: \
  app::levels::tests:: app::pause_tests:: app::toggle_tests:: app::save::tests:: \
  app::server_commands::tests:: app::settings::tests:: app::startup::tests:: \
  app::title::tests:: audio::subtitles::tests::"
scripts/boat-check.sh -- "cargo test --profile ci --locked --lib -- $otherLib &&
cargo test --profile ci --locked --bin voxelcraft -- $otherApp &&
cargo test --profile ci --locked --no-default-features --lib -- $otherLib"
```

The local format and whitespace checks passed. The documentation checker
reported zero broken links in 423 Markdown files.

## Remaining scope

The [requirements](../requirements.md) retain the two Partial rows for
commands and packs. Passing tests and software-rendered captures leave
the owner's ordinary play outstanding. The records describe limits such
as single-projectile crossbow storage, whole-result workstation transfers,
the supported sign and book interactions, and remaining data-pack and
navigation differences. This build leaves the outstanding owner
decisions, independent split-screen dimensions and internet hosting out
of scope. No release or publication was performed.

The full CI matrix is the gate on a pushed pull request or on main.
Boat's Linux checks do not exercise Apple Metal, the macOS bundle, the
Windows installer or platform-specific console handling. The Boat
scripts report that Socket Firewall Free does not cover rustup or
apt-get. Locked Cargo fetches use the firewall and checks run offline.
