# DEF-05 pack ownership, 2026-12-21

This work addresses retention on reload, world switch and LAN replacement
from `86aa3842`. The [earlier recipe record](2026-12-07-v1.7-track-1-pack-recipes-rewards.md)
identified recipe groups and installed data that stayed allocated on every
reload. The baseline here is the repository's implementation and fixtures.
This change makes no new Java parity claim.

## Lifetimes and differences

- [Publication](../../src/datapack/active.rs) still accepts
  `active::install(Arc<DataPacks>)`. A writer prepares one immutable set of
  files, resolved tags, mining and path tables, dispenser entries, changed
  sounds, recipes, loot and advancements. One write lock publishes it.
  The previous owner drops after the lock is released. A reader can hold
  a snapshot across replacement, and a world manager can still own its
  source files independently. Reset removes the active snapshot.
- An atomic mask skips the shared lock for unchanged features. Changed
  [behaviour tags](../../src/datapack/game_tags.rs), mining rules and path
  types use indexed lookups under a short read lock. Named entity changes
  use a hash lookup. Longer operations take an owned snapshot before
  running other code. Tag suggestions borrow their names for the duration
  of the query. LAN guest installs include the host's changed sound sets
  in the same publication, even when only sounds changed.
- The [recipe book](../../src/crafting/book.rs) borrows built-in names,
  groups and entries. Pack views own their data. A stonecutter cache belongs
  to its recipe layer. A delayed lookup can only fill its own cache.
  [Recipe templates](../../src/datapack/recipes.rs) keep component data
  unexpanded until a result is needed, so loading an unused recipe does
  not intern its custom name. A [furnace tally](../../src/world/furnace.rs)
  owns a pack recipe name for as long as that tally or a copy needs it.
  Saves still encode the name as `item@ns@path:xp:count`.
- [Advancement trees](../../src/advancement.rs) have identities independent
  of allocation addresses. Layout and icon caches belong to the tree that
  supplied their input. [Trigger rules](../../src/session/advancements.rs)
  belong to the install, since changing only a tag can change a criterion.
  A player rebuilds the list of open rule indices on replacement, even at
  the same progress revision. The first event after a reload is retained
  until that check. An idle [headless LAN host](../../src/lan/headless.rs)
  drops stale reward functions and registries on its next tick, even if
  it never pays another reward. Closing the host releases the cache too.
- [Loot handles](../../src/datapack/game_loot.rs) carry their registries so
  a retained table can resolve nested references after replacement. The
  [built-in lookup](../../src/loot_data/builtin.rs) has slots only for
  known built-ins. A test checks that 1,024 distinct missing names leave
  the cache size unchanged and bare and namespaced aliases share a slot.
- [Resource-pack item transforms](../../src/resource_pack/models/items.rs)
  are plain values. [Pack captions](../../src/audio/subtitles.rs) live with
  the overlay and the frames still showing them. Neither uses a permanent
  list of previously seen values.

## Caller changes

`active()` returns an optional `Arc<Active>`. Code that needs several
related reads can keep that handle and borrow its tables. For example,
[command completion](../../src/commands/tags.rs) passes `packs.as_deref()`
to `names` so its iterator cannot escape its source. For a single result,
`View<T>` dereferences to a built-in value or a shared pack value.
`RecipeId::recipe`, `advancement::all` and the stonecutter menu use this
form. A pack result is read with `PackRecipe::result()`. A retained
`advancement::get` entry carries its tree, and loot rolls borrow an
override that carries its registries.

## Evidence

[Ownership tests](../../tests/pack_ownership.rs) use weak references to
check when the last strong owner disappears. The tests check retirement
before the next lookup, so a cache retaining even a single obsolete install
until its next use would fail. They cover 25 distinct installs, reset,
switching worlds with the first manager still alive, three readers holding
borrowed data through reset, a delayed view builder racing a replacement,
LAN host data followed by a sound-only install and empty remote, changes
to criterion tags and trigger indices through inventory changes and
recipe-book unlocks, and 32 saved furnace names. Repeated lookups within
one install must share a recipe, stonecutter menu and advancement view.
The [item model test](../../tests/pack_models_round2.rs) retains a transform
through uninstall and checks release of the baked models. The audio test
retains 32 successive captions through overlay clears and drops each frame.

## Scope

An outstanding reader may intentionally delay reclamation. Weak-reference
checks establish ownership and release. An allocator may retain pages for
reuse, so these checks make no claim about process resident memory.
Individual numeric recipe and advancement indices remain local to a
registry. Callers retaining a result across replacement keep its owner,
or look up its stable name in the new registry. Independent lookups can
observe different installs. Reload validation and selection remain separate
work. The existing inventory interning of materialized gameplay stacks,
including names and payloads that can outlive their source packs, is
unchanged. No saved IDs, file formats, LAN packet numbers or dependencies
changed.

## Checks

Both Clippy commands passed with warnings denied. All eight ownership
tests passed in both configurations, included in the integration counts.

| Configuration | Integration tests passed | Library tests passed | Client tests passed | Failed | Ignored |
| --- | ---: | ---: | ---: | ---: | ---: |
| Default features | 212 across 27 targets | 151 | 24 | 0 | 2 |
| No default features | 73 across 11 targets | 144 | N/A | 0 | 2 |

Each run skipped the existing pathfinding cost benchmark and live-game
restart test. Automated save compatibility and LAN reconnect checks ran
in both builds. No windowed game, hardware rendering or frame-time checks
ran. CI remains the full cross-platform check.

Local checks were `cargo fmt --check`, `git diff --check HEAD` and
`python3 tools/check_doc_links.py` (412 Markdown files, zero broken links).
`scripts/boat-check.sh --done` deleted this worktree's sandbox.

The Boat run used the locked CI profile on Linux, after `boat limits`
confirmed capacity. `scripts/boat-check.sh` fetched crates through `sfw`
and ran the checks offline. Socket Firewall Free does not cover rustup.

```sh
scripts/boat-check.sh -- 'cargo clippy --profile ci --locked --lib --bin voxelcraft \
  --test pack_ownership --test pack_recipes --test datapacks --test pack_dispense_behavior \
  --test java_workstations --test command_leftovers --test recipe_book --test java_item_models \
  --test pack_models_round2 -- -D warnings &&
cargo test --profile ci --locked --test pack_ownership --test datapacks \
  --test pack_behaviour_tags --test pack_tags_26_4 --test pack_dispense_behavior \
  --test pack_recipes --test recipe_book --test java_recipes --test java_workstations \
  --test workstations --test command_leftovers --test creative_inventory --test pack_loot_tags \
  --test pack_loot_context --test pack_loot_leftovers --test java_block_loot --test fishing_loot \
  --test predicates --test server_commands --test lan_progress --test java_item_models \
  --test pack_models_round2 --test resource_pack_models --test save_compat --test crafter \
  --test java_sounds --test resource_packs &&
cargo test --profile ci --locked --lib -- datapack:: advancement:: session::advancements:: \
  crafting::book:: world::furnace:: entity::path:: content::mining:: loot_data::builtin:: \
  resource_pack::models:: commands::tags:: world::dispense_behavior:: loot_data::validate:: \
  world::loot:: lan::headless:: &&
cargo test --profile ci --locked --bin voxelcraft -- app::advancements:: app::recipe_book:: \
  app::lan::pack_parts:: audio::subtitles:: audio::tests::a_pack_block_sound_set &&
cargo clippy --profile ci --locked --lib --no-default-features --test pack_ownership \
  --test pack_recipes --test datapacks --test pack_dispense_behavior --test java_workstations \
  --test command_leftovers --test recipe_book --test java_item_models --test pack_models_round2 \
  -- -D warnings &&
cargo test --profile ci --locked --no-default-features --test pack_ownership --test datapacks \
  --test pack_recipes --test pack_behaviour_tags --test pack_tags_26_4 \
  --test pack_dispense_behavior --test pack_loot_context --test recipe_book \
  --test pack_models_round2 --test lan_progress --test save_compat &&
cargo test --profile ci --locked --no-default-features --lib -- datapack:: advancement:: \
  session::advancements:: crafting::book:: world::furnace:: entity::path:: content::mining:: \
  loot_data::builtin:: resource_pack::models:: commands::tags:: world::dispense_behavior:: \
  loot_data::validate:: world::loot:: lan::headless::'
```
