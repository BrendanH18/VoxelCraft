# Shared workstation transactions, 2026-12-21

This is the anvil, grindstone, smithing and merchant part of
[STR-03](../restructuring.md#str-03--shared-gameplay-actions-and-session-ownership),
based on `86aa3842`. The evidence covers the game logic and input adapters.
It makes no release or owner-play claim.

## Ownership and behavior

[PlayerSession](../../src/session/workstations.rs) computes the result from
current inputs and the acting player's mode. A screen supplies the session's
work slots and cursor. A [command](../../src/agent.rs) supplies the selected
hotbar slot and any other inventory sources. Commands leave a screen's
cursor, work slots, name and selected offer alone.
The [Screen adapter](../../src/app/screen.rs) maps existing slots and plays
sounds after a successful take. The desktop, controller and LAN paths use
the same screen.

- A command targets the block or merchant under the crosshair at ordinary
  reach. An open menu checks the live block or living merchant, from the
  eye to its box at interaction range plus four. Players who are dead,
  sleeping or in spectator mode cannot take a result. The agent's ordinary
  wake-up rules still apply before it executes a command.
- A take spends inputs and fits the whole result on copies first. A cursor
  can merge only a compatible stack. Shift-click moves results to the hotbar
  from the right and then backwards through the main inventory. Returning
  an input starts at the top left of the main inventory. Commands replace an
  emptied held slot or use ordinary inventory order. An unsuccessful take
  spends no items, levels, stock or durability and creates no drops or XP.
- Anvils charge Survival and Adventure, including prior work and the
  too-expensive limit. Creative bypasses the level charge and wear.
  Material repair spends only what repaired the item. A rename by itself
  leaves the spare. Removing the left input invalidates the typed name
  even if an identical stack goes back before a redraw.
  Open menus, the controller's rename box and one-shot commands check
  the live `minecraft:anvil` block tag. Adding a block to the tag does
  not give that block an action to open a new menu.
- Grindstone inputs must be damageable or actually enchanted. A command
  requires the held item and any explicitly named second item. Either
  screen slot can supply a single enchanted item. A successful take awards
  XP once at the block, directly to the acting level's entities.
- Smithing reserves one item per occupied ingredient slot. A command can
  use a pack recipe with an absent template or addition, or supply more than
  one ingredient from one stack if its count covers every use. A take
  teaches the pack, trim or upgrade recipe and counts the actual output.
  Quick moves repeat for the same result item while each whole result fits.
- [Merchant transactions](../../src/session/workstations/trading.rs) use the
  actor's live price, payment slots, offer hint, stock and map readiness.
  Opening or buying cannot take over another assigned customer. Selecting
  an offer first makes sure both prior payments can be put back. A command
  can gather compatible stacks for each cost, including from multiple
  inventory slots. The costs draw from the same shrinking inventory. Both
  paths take through the [merchant's result slot](../../src/entity/villager.rs),
  count the trade for the actor, apply gossip and promotion once and put
  the orb half a block above the merchant's position.

## Reference and boundaries

Read the official Java 26.4 server in the project's `voxelcraft-javaref`
Boat snapshot (server SHA-1 `61082a6d523bb729ae1e775a0c3c74bdee576c27`).
The temporary reference sandbox was deleted. The implementation is original
Rust. The following methods informed the behavior and tests.

- `Player.isWithinBlockInteractionRange` and `isWithinEntityInteractionRange`,
  `AbstractContainerMenu.doClick`, `Slot.tryRemove` and
  `ResultContainer.removeItem`.
- `ItemCombinerMenu.stillValid` and `quickMoveStack`, `AnvilMenu.mayPickup`
  and `onTake`, `GrindstoneMenu` input predicates, `computeResult` and
  XP award, and `SmithingMenu.createResult` and `onTake`.
- `MerchantMenu.tryMoveItems`, `moveFromInventoryToPaymentSlot`,
  `quickMoveStack` and `canTakeItemForPickAll`, `MerchantContainer.updateSellItem`,
  `MerchantOffers.getRecipeFor`, `MerchantResultSlot.mayPickup` and `onTake`,
  `AbstractVillager.stillValid`, `Villager.mobInteract` and the villager
  and wandering trader implementations of `rewardTradeXp`.

Existing [workstation fixtures](2026-11-23-v0.17-workstations.md) and
[merchant evidence](2026-11-29-v1.0-r2-r17c-screens-options.md) describe the
26.3 calculations. The [recipe fixture](../../tests/fixtures/java/26.3/recipes.json)
also distinguishes upgrade IDs based on the output from trim IDs based on
the template.

The conservation rule is stricter than Java's partial menu
moves. If only part of a result fits, that take fails. Earlier completed
takes in the same shift-click stand. If either previous payment will not
fit, the selection and both payments stay put. A missing selected offer
does not silently fall back to another offer. An existing first-offer hint
retains the usual search behavior.

The integrated build claims the customer on open. A second player cannot
open the same merchant between ticks. Closing releases the merchant
immediately, including during `/tick freeze`. If a raid or a bell cancels
the trade, the old screen cannot pay out or reclaim the merchant. One-shot
commands can still use an unclaimed merchant. See the
[departure record](2026-12-21-player-departure.md) for closing on travel,
death and disconnection.
The menu re-evaluates the live recipe or price on a click. There is no new
preview token on the wire. A still-valid changed recipe yields its current
result. Reading offers can still initialize pending offers and explorer
maps. The merchant's random sequence model and its saved format stay
the same. The related [container work](2026-12-21-container-loot.md)
handles deferred loot.

## Evidence

[The shared tests](../../tests/shared_workstations.rs) drive parsed agent
commands and the menu session methods separately. For each path a writer
process repairs, renames, grinds, upgrades and trades. It saves the normal
inventory, XP, recipe book, statistics and entities through level storage.
A fresh reader process checks the named sword, unspent materials, player
levels, learned recipe, statistics, merchant uses, reputation, XP and orbs.
This is a storage round trip with explicit player properties. It does not
start a graphical client.

[Client tests](../../src/app/lan/workstation_tests.rs) exercise the existing
LAN slot decoder, controller buttons, real Screen clicks, quick moves,
drag admission, number-key swaps, throws and the profile writer for two
players. [Merchant screen tests](../../src/app/trading/tests.rs) also cover
failed reselection and changed customers. [Pack tests](../../tests/pack_recipes.rs)
cover overlapping ingredients, optional inputs, stale output, repeated
takes and insufficient room. The trim advancement test takes the item
through the session.

## Targeted checks

The local checks were `cargo fmt --check`, `git diff --cached --check` and
`python3 tools/check_doc_links.py`. Boat ran the following commands in
order through [the check wrapper](../../scripts/boat-check.sh). It fetched
locked crates through `sfw` and ran Cargo offline. Socket Firewall Free
does not cover rustup even when wrapped.

```sh
scripts/boat-check.sh -- 'cargo clippy --profile ci --locked --lib --bin voxelcraft \
  --test shared_workstations --test pack_recipes -- -D warnings &&
cargo test --profile ci --locked --bin voxelcraft -- app::lan::workstation_tests \
  app::lan::tests::slots_are_bounded app::trading::tests app::pad_menu::tests \
  app::agents::tests app::anvil::tests app::workstations::tests &&
cargo test --profile ci --locked --lib -- agent::village_agent_tests \
  agents_combine_on_an_anvil agents_rename_on_an_anvil agents_upgrade_held_diamond_gear \
  session::advancements::tests::machines_and_tables_earn_theirs \
  session::advancements::tests::villagers_trade entity::villager:: grindstone:: \
  smithing:: inventory::clicks:: &&
cargo test --profile ci --locked --test shared_workstations --test pack_recipes \
  --test workstations --test anvil_naming --test java_workstations --test java_equipment \
  --test recipe_book --test statistics --test storage_transactions &&
cargo clippy --profile ci --locked --no-default-features --lib \
  --test shared_workstations --test pack_recipes -- -D warnings &&
cargo test --profile ci --locked --no-default-features --test shared_workstations \
  --test pack_recipes --test workstations --test anvil_naming --test java_workstations \
  --test java_equipment --test recipe_book --test statistics --test storage_transactions \
  --test lan_loopback --test lan_progress'
```

Both Clippy runs passed with warnings denied. With client features enabled,
32 binary tests, 70 library tests and 79 integration tests passed.
With default features disabled, 86 integration tests passed, including
six LAN loopback tests and a guest progress test across a host restart.
The workstation restart test passed in both builds. Both ran the short
storage conservation test and skipped its explicitly ignored long fuzz
run. Formatting, whitespace and documentation links passed.

CI runs the full suite. There was no push or PR on this implementation
branch. No windowed client, device, live desktop LAN game or owner play
was exercised here. The Linux checks do not cover Metal or the other
platform builds.

## Anvil tag follow-up, 2026-12-22

The [regression test](../../tests/gameplay_tags/surfaces.rs) replaces the
anvil tag with stone and chipped anvils. On `ad226ae3` a command renamed
an item at an excluded anvil. With the fix it leaves the item and XP
alone. An open menu can rename an item after its chipped anvil becomes
stone. The test covers the host and the guest's tag packet, then checks
the opposite results on each return to the built-in tag.

The four integration targets passed 67 tests. The application passed
28 tests, including the controller and LAN workstation adapters. Clippy
passed with warnings denied.

```sh
scripts/boat-check.sh -- 'cargo test --profile ci --locked --test gameplay_tags \
  --test shared_workstations --test anvil_naming --test workstations &&
cargo test --profile ci --locked --bin voxelcraft -- app::pad_menu:: app::gamepad:: \
  app::screen:: app::anvil:: app::lan::workstation_tests:: &&
cargo clippy --profile ci --locked --lib --bin voxelcraft --test gameplay_tags -- -D warnings'
```
