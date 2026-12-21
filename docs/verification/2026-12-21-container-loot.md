# Deferred container loot access, 2026-12-21

BLD-05a / DEF-05. Implemented with automated evidence. Ordinary play and
the full CI suite remain separate. This follows the
[December 10 inventory of gaps](2026-12-10-v1.10-track-7-packs-loot.md).
There are no new content, save, or network identifiers.

## Reference and scope

I inspected the Java 26.4 client in the Boat snapshot `voxelcraft-javaref`
under `/home/user/java/26.4/client/net/minecraft` (client SHA-1
`4c2bf9e253762186ec9d85a4583ace96caa2a82e`). I used the following
observations to implement the behavior in Rust.

| Java classes | Behavior checked |
| --- | --- |
| `RandomizableContainer`, `RandomizableContainerBlockEntity`, `LootTable` | Clear the pending table before filling. Use the center of the block, the seed or named sequence, and an optional opener. A server owns generation. |
| `ChestBlock`, `CompoundContainer`, `AbstractContainerMenu`, `ComparatorBlock` | Both halves must open before a player gets a menu. Right precedes left. A slot read reaches one half, an emptiness check can stop early, and comparator fullness reads all accessible slots. An obstructed chest gives zero. |
| `BlockItemAccessor`, `Container`, `SlotCollection` | The command addresses one physical block. Slot availability and ordinary slot counts need no inventory read. An item filter or item copy can require one. |
| `HopperBlockEntity`, `DispenserBlockEntity`, `TransportItemsBetweenContainers`, `JukeboxBlockEntity` | The first access can be an enabled hopper's own emptiness check, a transfer, a dispenser's slot pick, a golem's arrival at a chest, or a playlist advance. A search can stop after the first suitable stack. |
| `CrafterBlockEntity`, `ShulkerBoxBlock`, `Containers` | The crafter reads its backing list directly, including for comparator output and removal. Its menu and writes still unpack. Survival mining opens a box with player context. Creative checks emptiness first without an opener. Other box drops can carry the pending table. |
| `ServerPlayerGameMode`, `ServerPlayer`, `LockCode` | Spectators can view a generated inventory through a lock. A pending table prevents the menu and produces the spectator overlay. No player roll, ordinary interaction or container click results. |
| `SeededContainerLoot`, `ItemStack`, `TooltipDisplay` | `item.container.loot_table.unknown` gives a white `???????` line before known contents. The `container_loot` and `container` details can be hidden independently. |

## What changed

- [Container generation](../../src/world/container_loot.rs) distinguishes a
  passive view from a server inventory read. A real read takes only the
  live table. Filling, replacing a slot, and writing back a double chest
  preserve the other generated stacks. A nonzero seed leaves named
  sequences untouched. A removed or unknown table is consumed once.
  [Structure loot](../../src/world/loot.rs) keeps the existing explorer-map
  handling and passes the real context to conditions, modifiers and nested
  pack tables.
- [Player opens](../../src/session/archaeology.rs) check access before
  rolling either half. The opener supplies `THIS_ENTITY`, selected hand
  and luck, and receives one `player_generates_container_loot` trigger per
  generated table. A later open after a comparator, command, jukebox or
  transfer gets no second roll. Spectator views do not count as lid or
  trapped-chest viewers, alert piglins, or permit inventory edits.
- [Command slots](../../src/commands/items.rs) distinguish counts, filtered
  counts and item reads. Saving, inspecting block data, copying a pending
  block with `/clone` and checking a slot number leave its table pending.
  A replacement that skips block-entity removal effects discards the table
  without spilling it. A replacement box in the same cell
  cannot inherit a previous drop's table or already rolled contents.
- [Comparators](../../src/world/redstone.rs),
  [automation](../../src/world/automation.rs) and
  [jukeboxes](../../src/world/jukebox.rs) use the inventory access path
  when they reach the contents. No scan of pending tables was added.
  Displaying the playlist preview, looking for a target, checking a stale
  dispense request, and idle or blocked ticks do not generate loot. A
  replacement hopper must receive its own tick before finishing a pull.
  A replacement dropper with an identical roll cannot be charged for the
  previous dropper's queued delivery.
- [Item details](../../src/inventory/extra.rs), the desktop and controller
  menus, and creative search share the waiting-loot line. It works on any
  item carrying the component. Hiding the component, hiding all details,
  and hiding only the known contents are distinct.

## Evidence

[Integration tests](../../tests/container_loot.rs) exercise a pack and
overrides of children of a built-in reward table. The diamond requires
the block center `(8.5, 145.5, 8.5)`. A player holding the stick in hotbar
slot 2 with Luck II receives one iron ingot and three emeralds per diamond.
A comparator gets the diamonds alone. The playlist fixture moves a
single disc out of a chest or a tagged barrel, then cannot play a
duplicate. Mining checks the single box drop in Survival and Creative.

The restart test launches three separate processes with the same world
directory. The first saves a pending, zero-seed barrel. The second loads
it, compares the comparator's roll to a fresh control, empties it and
saves again. The third reloads, reads and opens the empty barrel. Its
stored random sequence still equals the control after one roll. The
test uses the existing chunk and level storage and the `chests`, `kept`
and `loot_sequences` properties.

The [world tests](../../src/world/container_loot/tests.rs) cover blocked
and double chests, comparator updates through a conductor, hopper cooldown
and power, a hopper cart, dispenser and dropper delivery, stale work,
same-cell replacements, replicas and the crafter exception. In one
regression, two explosions drop boxes from the same cell in one tick.
Only the first drop has generated stacks. The second has its own waiting
table and the named sequence is untouched.
[Command tests](../../tests/predicates.rs) use the live command dispatcher.
The shared session, controller/desktop hand adapter, CLI menu and storage
tests cover the interaction paths.

### Automated checks

These commands reproduce the targeted checks. I split the longer runs
across invocations of the same Boat sandbox. The check script runs
`sfw cargo fetch --locked` for the Linux target before running Cargo
offline. Socket Firewall Free does not cover `rustup` or Ubuntu's
`apt-get` used for capture dependencies.

```sh
modules="world::container_loot world::chest world::double_chest world::kept \
  world::automation world::container_sides world::dispensing world::jukebox \
  world::loot:: world::redstone world::crafter world::shulker_box \
  entity::copper_golem loot_data::slot session::archaeology agent::menu \
  creative:: inventory::extra world::composter world::copper:: \
  entity::minecart:: session::storage:: loot_data::table world::explosion world::piston"
common="--test container_loot --test predicates --test pack_loot_leftovers \
  --test storage_transactions --test hopper_sides --test crafter \
  --test redstone_components --test command_blocks --test workstations --test pistons"
extra="--test nbt_data --test server_commands --test game_events \
  --test creative_inventory --test pack_loot_context --test mounts_and_water \
  --test copper_golem_survival --test java_block_loot"
app="app::hands app::clicks app::gamepad app::lan app::screen \
  app::agent_menu app::containers app::hud app::pad_menu app::bundles"
changed="--test container_loot --test predicates --test storage_transactions"

long="cargo test --profile ci --locked --test storage_transactions -- \
  --ignored --exact storage_transactions_long"

scripts/boat-check.sh -- "cargo test --profile ci --locked --lib -- $modules"
scripts/boat-check.sh -- "VOXELCRAFT_STORAGE_FUZZ_FIRST=122 \
  VOXELCRAFT_STORAGE_FUZZ_SEEDS=1 VOXELCRAFT_STORAGE_FUZZ_STEPS=417 $long &&
  VOXELCRAFT_STORAGE_FUZZ_FIRST=108 \
  VOXELCRAFT_STORAGE_FUZZ_SEEDS=1 VOXELCRAFT_STORAGE_FUZZ_STEPS=57 $long &&
  cargo test --profile ci --locked $common $extra --no-fail-fast &&
  cargo test --profile ci --locked --bin voxelcraft -- $app &&
  cargo clippy --profile ci --locked --lib --bin voxelcraft $changed -- -D warnings"

# Independent deterministic seed ranges in the same sandbox.
scripts/boat-check.sh -- "pids=()
  for first in 100 110 120 130
  do
    VOXELCRAFT_STORAGE_FUZZ_FIRST=\$first VOXELCRAFT_STORAGE_FUZZ_SEEDS=10 $long &
    pids+=(\$!)
  done
  rc=0
  for pid in \"\${pids[@]}\"
  do
    wait \"\$pid\" || rc=\$?
  done
  exit \"\$rc\""

scripts/boat-check.sh -- "cargo clippy --profile ci --locked --no-default-features \
  --lib $changed -- -D warnings"
scripts/boat-check.sh -- "cargo test --profile ci --locked --no-default-features --lib -- $modules"
scripts/boat-check.sh -- "cargo test --profile ci --locked --no-default-features $common --no-fail-fast"
```

| Configuration | Library tests | Integration tests | Application tests | Clippy |
| --- | --- | --- | --- | --- |
| Client enabled | 275 passed | 226 passed in 18 targets | 66 passed | Passed with warnings denied |
| Headless | 275 passed | 132 passed in 10 targets | No client binary | Passed with warnings denied |

The manual dust-grid benchmark stayed ignored. All four long storage
runs passed, covering 24,000 operations with random saves, reloads and
chunk unloads. The short runs skip this long test by design. An earlier
combined run was interrupted as headless Clippy started. The completed
results above come from the separate reruns.

The long [storage test](../../tests/storage_transactions.rs) initially
reported a missing lingering potion on seed 108 after the dispenser's
pulse at step 56. Its ledger counted drops but missed newly launched
potions. It now counts each actual projectile once before it can land.
A missing shot, extra shot or wrong potion still fails conservation.
The 57-step reproduction failed at tick 170 before the ledger fix and
passed afterwards.

Seed 122 exposed a second issue with the test setup. An explosion removed
a comparator but left its furnace. The test rebuilt the comparator on
tick 1449 without running the placement hook and expected a reading of
five on tick 1453. It now calls the same `redstone_placed_by` as player
placement. The 417-step replay passed. The barrel placement test also
checks that this hook reaches the waiting table before the first tick
and gives the comparator its signal on the next tick.

Local `cargo fmt --check`, `git diff --cached --check` and
`python3 tools/check_doc_links.py` passed (zero broken links in 412
Markdown files). I removed the check sandbox with
`scripts/boat-check.sh --done` and deleted the reference sandboxes.
The full suite and macOS and Windows checks belong to CI.

### Visual checks

I inspected four 1280 × 720 captures from `scripts/boat-capture.sh` on Boat
with Mesa 25.2.8 lavapipe under Xvfb. I used the first hotbar slot of the
Survival inventory. The desktop scene can be reproduced with

```sh
scripts/boat-capture.sh --out target/captures/container-loot-waiting --name waiting -- \
  --no-update-check --mute --no-vsync --allow-commands --world capture --new --seed 12345 \
  --size 1280x720 --rd 2 --gamerule advance_time=false --gamerule advance_weather=false \
  --gamerule spawn_mobs=false --gamerule random_tick_speed=0 --gui-scale 3 --survival \
  --open-inventory --cursor 423,582 \
  --command '/item replace entity @s hotbar.0 with shulker_box[container_loot={loot_table:"minecraft:chests/simple_dungeon",seed:7}]' \
  --pose 0.5,120,0.5,0,-10 --wait 1
```

| Capture | Change to the command above | Observed |
| --- | --- | --- |
| `waiting` | None | Shulker box title, then a separate white line of seven question marks. |
| `hidden` | Add `tooltip_display={hidden_components:["minecraft:container_loot"]}` to the item. | Title only, with no blank extra row. |
| `hide-all` | Add `tooltip_display={hide_tooltip:true}` to the item. | The hovered item remains visible with no tooltip. |
| `pad` | Use `--gamerule fall_damage=false --pad-player inventory` in place of `--open-inventory` and target `@a`. | The second player's compact item label shows the name and waiting line inside their view. |

The first large scene did not settle promptly. I stopped it and used the
project's small UI scene settings. The pad scene disables fall damage so
the second player survives the elevated starting position. These captures
show appearance only.

## Combined command behavior

A further check against the Java 26.4 server covered
`SetBlockCommand`, `FillCommand`, `CloneCommands`, `PlaceCommand`,
`StructureTemplate.placeInWorld`, `LevelChunk.setBlockState` and the
`preRemoveSideEffects` methods on block entities. The update flag 256
suppresses the removal effects and still clears the replaced block
entity. This matters for a lectern's book dropped above its cell, stored
furnace experience and a jukebox's music as well as the item list.
An ordinary template cell without block entity data allows the normal
spill. A strict placement or a template cell carrying data suppresses it.
Explicit destruction still precedes any command replacement.

`LevelChunk` distinguishes a changed block type from an update to
the same block. `BlockBehaviour.shouldChangedStateKeepBlockEntity`
defaults to false. `CopperChestBlock` makes an exception for other
copper chests. A furnace lighting, a shelf taking water and a campfire
going out keep their contents. A different furnace type, shelf wood,
campfire type or hive type receives fresh storage.

- [World tests](../../src/world/container_loot/tests.rs) compare ordinary
  and command replacement of a furnace, brewing stand, lectern, campfire,
  decorated pot, jukebox, shelf and chiseled bookshelf. They also exercise
  all four combinations of strict mode and template data.
- [Kept component tests](../../src/world/kept/tests.rs) check the name
  of a waterlogged single chest during mining. Its live or just-removed
  waterlogged state and the dry state used by loot are compared in the
  same form.
- [Reload and first access](../../tests/container_loot.rs) starts with
  three chests pointing at one nested reward. A failed provider lookup
  leaves the original reward in place. A repaired reload changes the
  second chest's first roll without changing the opened chest. The last
  chest is opened with the pack disabled and stays empty when the pack
  comes back.
- [Command tests](../../tests/predicates.rs) distinguish counting a
  limited collection from streaming one item. Java's
  `SlotCollection.Limited.size` evaluates the inner size before clamping
  it. A filter can therefore access a later chest that an early stop on
  copies leaves alone. A second test addresses a dropped item's
  `contents` slot twice. As in `ItemEntity.setItem` and `tick`, a
  temporary empty value followed by a stack keeps the entity.

## Boundaries

- The [combined command path](2026-12-21-three-month-build.md#placing-a-block-with-stored-data)
  accepts a table and seed directly in `/setblock`. A table can also come
  from `/data merge block` or an item's `container_loot`. A read-only loot
  context sees the addressed block's own inventory snapshot. It cannot
  open a second inventory while evaluating the current roll.
- This change handles waiting tables. Existing generation that places
  already-filled structure chests and the legacy first-open record for
  bastions remain in place. No change to workstation actions, pack
  lifetime, validation or the supported set of loot functions is claimed.
