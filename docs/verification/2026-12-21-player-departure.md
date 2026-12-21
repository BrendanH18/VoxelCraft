# Player departure and return · 2026-12-21

[STR-03](../restructuring.md#str-03--shared-gameplay-actions-and-session-ownership) ·
[Players in other dimensions](2026-12-14-v1.12-track-1-players-across-levels.md) ·
[Text commands and riding](2026-12-14-v1.12-track-6-text-commands.md)

**Implemented, pending owner play.** This covers departure from a seat,
menu or level in the shared player work for v1.12 Tracks 1 and 6. Base
`86aa3842`. Departure itself adds no packet, ID, save key or enum
reordering. [The integrated build](2026-12-21-three-month-build.md)
uses LAN protocol 22.

## What the audit found

Guest dimension travel already dismounted the player in
`Game::depart_player`. Same-level server teleports also removed a rider.
Other paths could leave the vehicle occupied after the player had died
or moved. In particular, a passenger placed by `/ride` on an ordinary mob
could vanish into chunk storage or go through a portal separately. The
guest's crafting grid lived on the connection, out of reach during some
commands. A kill and respawn could both be received before the queued
death effects ran. A full inventory could also keep returned stacks in
the saved overflow indefinitely.

- The session detaches its own seat without moving the player away from a
  death or teleport location. Shared seats promote the remaining rider.
  The level keeps a sole departing rider's vehicle and mob passengers
  out of simulation until that profile returns. The existing entity
  records carry those seats through a restart. Level load checks the
  rider's identity, health and saved dimension and discards older copies
  superseded by chunk records before assigning any seat.
- The host and each agent own their inputs. A command finishes its
  gameplay effects before the next guest packet. Closing a screen
  releases that customer's merchant, clears transient selections and
  returns the cursor and inputs once. The host returns a lent Ender chest
  before leaving. Persistent block and vehicle slots stay with their
  containers. The same range and block checks apply to the host,
  controller and guest, including the crafting table's actual position.
- A normal death applies the inventory and vanishing rules to carried
  items and transient inputs together. With `keep_inventory` or for a
  spectator, the screen returns them. Closing a full menu drops excess
  in the source level. An online save settles a copy, leaving the live
  menu untouched. Restored overflow is released once on the player's
  next tick, including while the ground loads.

## Reference and limits

Read the official Java 26.4 server from the `voxelcraft-javaref` Boat
snapshot (server SHA-1 `61082a6d523bb729ae1e775a0c3c74bdee576c27`).

- `ServerPlayer.teleport`, `ServerPlayer.tick`, `Player.remove` and
  `Entity.setRemoved` distinguish ordinary teleport, passenger travel,
  an invalid menu, and removal from a level. An in-range table may stay
  open across a short same-level teleport.
- `ServerPlayer.die`, `Player.dropEquipment`, `PlayerList.respawn`,
  `AbstractContainerMenu.removed`, `dropOrPlaceInInventory`,
  `clearContainer`, `InventoryMenu.removed`, `CraftingMenu.removed` and
  `ItemCombinerMenu.removed` govern the old body, cursor and temporary
  inputs. Java can drop a removed or disconnected player's menu stacks
  directly. VoxelCraft retains its
  [guest return rule](2026-12-11-v1.11-server-reliability.md), returning
  them to inventory on logout and dropping only what cannot fit. It also
  applies its existing death rule to the grid. The standalone CLI retains
  its work slots through a keep-inventory respawn. Java's
  `BeaconMenu.removed` drops an unused payment. VoxelCraft continues to
  handle that payment with its other work slots.
- `Villager.mobInteract`, `Villager.startTrading` and
  `WanderingTrader.mobInteract` reserve a merchant before opening the
  menu. `AbstractVillager.stillValid` checks the same customer, life and
  range. `MerchantMenu.removed` releases the merchant, dropping payments
  for a dead or disconnected player. VoxelCraft retains its existing
  inventory rules for those payments. It now claims the merchant at
  screen open, so a second player cannot take a trade before the next
  mob tick or restore one after a bell or raid interrupted it.
- `PlayerList.remove`, `ServerPlayer.saveParentVehicle`,
  `loadAndSpawnParentVehicle` and `Entity.shouldBeSaved` distinguish a
  sole player's root vehicle from one shared with another player. Java
  saves that root with player data. VoxelCraft keeps it in the owning
  level's existing format, keyed by its rider. This change does not add
  multi-player vehicle portal travel or independent controller dimensions.
  It leaves recipe, trade, loot and workstation transactions to their
  respective implementations.

## Automated evidence

The server fixtures run a windowless game in temporary worlds. TCP guests
send inventory clicks, commands and respawn requests. Some tests put a
particular block, merchant, ride or payment in place directly, then use
the ordinary command, screen-close, disconnect or travel paths.

- [Server and LAN cases](../../src/app/lan/departure_tests.rs) cover a
  guest's cursor and grid during a kill followed by respawn in one poll,
  promotion of a second rider, losing and reclaiming access to the
  merchant, moving a host and controller while a guest stays behind, and
  a full inventory leaving the Nether on a trip rerouted to the End.
  One guest disconnects directly after a chest boat click. After restart
  the clicked stack belongs to the guest and the other stays in the boat.
  Two online saves leave a live grid untouched. Reopening the world and
  ticking twice releases only one copy of each excess stack.
- [Server restarts](../../src/app/server.rs) exercise a sole rider in the
  Nether and stale seats belonging to a missing, dead or wrong-level
  player, including a valid rider sharing with a stale one. Reloading
  the storage chunk checks that the empty carts survive. A
  [controller and CLI handoff](../../src/app/gamepad.rs) uses the
  loopback control socket, including refused requests.
- [Death and respawn](../../tests/death_and_respawn.rs) cover lethal pearl
  landing, a mismatched vehicle pointer, a rejected teleport, first-command
  rules and vanishing items. [Text commands](../../tests/text_commands.rs)
  exercise a nested forced ride through unloading, saving and teleport.
  [Chunk recovery](../../src/entity/chunk_storage.rs) checks a newer empty
  cart against an older occupied copy. [Portal travel](../../src/entity/portal_travel.rs)
  checks independent and accompanied arrivals.
- [LAN loopback](../../tests/lan_loopback.rs) disconnects a rider, assigns
  their old player ID to a different guest, then sends the new guest to
  the Nether. The lightweight LAN harness has temporary IDs and saves
  only position, dimension, statistics and advancements. It frees the
  seat on logout. The persistent vehicle and inventory checks use the
  dedicated game server.

The host cases use the real game paths without a renderer and the
controller cases use virtual seats. This is automated simulation and
persistence evidence. It leaves hands-on play and macOS and Windows
behavior unverified. If a level save fails, travel is refused after the
source screen was closed and items returned. An ordinary dismount stays
in effect. The existing accompanied portal path puts its vehicle back.
If the game is saved while a portal exit is loading, the existing pending
arrival format retains the vehicle as an independent arrival on restart.

## Checks

The targeted Rust checks ran in the worktree's Boat sandbox with
`scripts/boat-check.sh --` and the following commands joined by `&&`.

```sh
cargo clippy --profile ci --locked --lib --bin voxelcraft --test death_and_respawn \
  --test text_commands --test lan_loopback -- -D warnings
cargo test --profile ci --locked --test death_and_respawn --test text_commands \
  --test players_across_levels --test command_travel --test dedicated_server \
  --test lan_dimensions --test lan_loopback --test session_consumption \
  --test mounts_and_water --test shared_screen_ranges
cargo test --profile ci --locked --bin voxelcraft -- app::lan:: app::server:: \
  app::agents:: app::across_levels:: app::guest_travel:: app::gamepad:: \
  app::pad_menu:: app::dimension:: app::levels:: app::screen:: app::items:: \
  app::workstations:: app::save:: app::trading:: app::mobs:: app::agent_menu:: \
  app::server_commands:: app::startup:: app::portal_travel::
cargo test --profile ci --locked --lib -- agent:: session::stats:: \
  session::recovery:: session::consumption:: entity::portal_travel:: \
  entity::chunk_storage:: entity::mounts:: entity::relations:: entity::villager:: \
  entity::minecart:: entity::happy_ghast:: session::interact:: session::storage:: \
  lan::headless::
cargo clippy --profile ci --locked --no-default-features --lib \
  --test death_and_respawn --test text_commands --test lan_loopback -- -D warnings
cargo test --profile ci --locked --test death_and_respawn --test text_commands \
  --test players_across_levels --test command_travel --no-default-features \
  --test lan_dimensions --test lan_loopback --test session_consumption \
  --test mounts_and_water --test shared_screen_ranges
```

Default features passed Clippy with warnings denied, 66 integration tests,
130 application tests and 241 library tests. The first stale-seat test
assumed the startup save left all carts resident. Streaming their chunk
back in confirmed that the four unoccupied carts had been stored, while
the valid rider's boat stayed out of simulation until that player joined.

With default features disabled, Clippy and all 62 integration tests
passed. The four dedicated server tests need the application binary.
Local `cargo fmt --check`, `git diff --cached --check` and
`python3 tools/check_doc_links.py` passed. Boat used Socket Firewall
for locked crates and reported that its free tier does not cover
rustup. Full CI remains the repository-wide check.
