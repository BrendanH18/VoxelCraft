# Opening worlds and reloading packs, 2026-12-21

[Three-month build](../roadmap.md#three-month-build) ·
[Playing with packs](../gameplay.md#resource-and-data-packs) ·
[Pack ownership](2026-12-21-pack-ownership.md)

DEF-05 and DEF-03 remain Partial. The changes below have automated
evidence. They carry no release or owner-play claim.

## Which data becomes active

A running world can keep using its old data even after files on disk
have been damaged. The following operations are distinct.

| Operation | What it can change |
| --- | --- |
| `/datapack list` | Refresh the visible repository. The active selection survives a rescan. |
| `/reload`, `/datapack enable` or `disable` | Prepare a replacement. A failed request leaves the current selection, installed data and saves alone. Successive commands in a function start from the last successful request. |
| End of command dispatch | After the borrowed levels and players return, publish the successful replacement, compile functions against its IDs, remap progress and arrange guest transfers. |
| Ordinary open | Read the files on disk. There is no last-good data cache on disk to fall back to. A bad selected pack can prevent opening. |
| Explicit Safe Mode | Start with vanilla data and an empty disabled list. Ordinary discovery on a later start can find a repaired pack. Saving can discard progress defined only by a missing pack. |
| Return to title | Release the world's active registries. An outstanding reader retains its own snapshot until it finishes. |

[Discovery](../../src/datapack/repository.rs) distinguishes a removed
pack from an unreadable one. An enable request for a removed pack fails.
Discovery skips new packs that require unavailable features and keeps
newly discovered packs available across other selection changes. It
rejects links in world pack trees. A directory or ZIP must yield readable
metadata and the selected game data. Broken functions and unused bad tag
definitions can be logged and omitted individually. A missing dependency
required by a loaded registry entry can still reject the selection.

[Preparation and publication](../../src/datapack/reload.rs) retain the
checked bytes, repository, configuration, typed loot and dialogs in a
candidate. Publication never reopens the files. The gameplay loot layer
and the command server share a registry when their pack precedence is
the same. A file below vanilla can still matter to commands inspecting
that layer. `PackManager::open_world` is the playable path. The low-level
`open` API remains available to inspect broken packs. This work leaves
reload preparation synchronous. Large packs can still interrupt a frame.

[Command integration](../../src/app/server_commands.rs) captures the
previous advancement and recipe names before installation. The host,
controller seats, agents and guests in other levels or in transit rebind
by name, including unclaimed rewards, timestamps and pending recipe
events. The old recipe display indices cannot select a new recipe.
Functions compile after publication so references resolve against the
replacement. Reordering advancements preserves the player's earned ones.

[Guest transfers](../../src/app/lan/pack_parts.rs) keep the old selection
until all five kinds arrive in order. A repeated, skipped or out-of-order
kind fails the transfer. An oversized kind uses an explicit empty
replacement with a warning. A later change waits for the in-flight
transfer to finish. Progress waits for the matching install. See
[wire format and limits](../lan.md#authority-and-wire-format).

## What the loader checks

The Java reference was the 26.4 server and client in the
[Boat snapshot](../development.md#java-reference-on-boat). The source
names below are under `net.minecraft`. The checks used data shapes and
observed behaviour only.

| Reference | VoxelCraft behaviour and relevant differences |
| --- | --- |
| `ReloadCommand`, `DataPackCommand`, `MinecraftServer.reloadResources`, `ServerFunctionLibrary`, `TagLoader` | Installation follows successful preparation. Java can announce the start and later report failure. Here the caller of a rejected request gets the failure immediately. |
| `RegistryDataLoader.RELOADABLE_REGISTRIES`, `MappedRegistry.freeze`, `RegistryLoadTask`, `VanillaRegistries.validateLootData` | Check recipes, advancements, loot tables, predicates, item modifiers, slot sources and context integer and float providers. Errors reject the load. Warnings remain diagnostic. VoxelCraft also checks the dialogs, dispenser behaviours and block sound sets it reloads. |
| `ValidationContext`, `Validatable.validateHolder`, `LootDataType`, `LootPool`, `ConditionalProvider`, `DispatcherProvider` | Check bound entries, required parameters, nested references, cycles and tags. Standalone entries use their own context. A reference is checked again in its caller's context. Unreachable branches still need bound names. The validator limits registry reference nesting to 64. |
| `UniformContainerBase`, `WeightedList.nonEmptyCodec`, `WeightedRandom` | Loot entries can have signed weights. Nonpositive effective weights cannot win. A provider distribution needs a positive total at most 2,147,483,647. Its individual weights must be nonnegative. |
| `NestedLootTable`, `SetRandomPotionFunction`, `AllOfCondition`, `AnyOfCondition` | Candidate tags resolve within that load. An expanded table tag contributes separate choices. A non-expanded tag rolls its members together. Potion tags work in Safe Mode too. |
| `ComputeCommand`, `ItemCommands`, `SlotLoot`, `RangeSlotSource`, `SlotCollection` | The same context checks apply to inline and named arguments. A block-only source cannot be used as an ordinary command slot source. Loot copies selected stacks. Filtering and limiting respect order and slot gaps. |
| `BrewingRecipe`, `PotionIngredient`, `BrewingStandBlockEntity`, `RecipeManager.createCheck`, `MultiPackResourceManager.listResources` | Check the whole reagent stack, bottle and potion. Pack recipes and built-in replacements use the installed recipe generation. An in-progress brew still saves its ordinary state. No registry pointers go into a save. |
| `WorldOpenFlows`, `DatapackLoadFailureScreen`, server `Main` and `MinecraftServer.configurePackRepository` | Back returns to world selection. Safe Mode retries the same existing world. `voxelcraft --server DIR --safeMode` is the explicit server option. The desktop also shows a short reason and a warning about progress. |

[Registry checks](../../src/loot_data/validate.rs) and the
[provider traversal](../../src/loot_data/validate/providers.rs) use the
candidate's own tag membership. The built-in
[number providers](../../src/loot_data/number/builtin.rs) cover 30
definitions from the 26.4 integer and float provider folders. For example
a change to the reduction factor reaches the coal time provider that
refers to it. The [brewing checks](../../tests/pack_brewing.rs) cover
name replacement, reversion, mid-brew saves and a guest install.

There are deliberate limits. No new custom trim pattern storage was
introduced. A valid declaration can load without becoming craftable.
Fixed world generation and the resource-pack limits in the
[requirements](../requirements.md) remain. The supported game actions
for tags are recorded [separately](2026-12-21-gameplay-tags.md).
The [ownership checks](2026-12-21-pack-ownership.md) cover obsolete pack
generations. Materialised stack names and payloads still use the existing
interners. The evidence does not establish a process-wide memory ceiling.

## Loot slots and nested contents

I also checked the Java 26.4 server classes `ContentsSlotSource`,
`SlotCollection.FlatMapped`, `ContainerComponentManipulators`,
`SimpleMutableContainer`, `GrowableMutableContainer`,
`BundleContents.Mutable`, `ItemContainerContents.Mutable`,
`ChargedProjectiles.Mutable`, `ArrayItemProvider` and `ItemCommands`
in the same Boat snapshot.

- The [slot source](../../src/loot_data/slot.rs) uses the same filtered,
  ordered stream for item commands and loot copies. A limit outside
  `contents` counts children. A limit inside chooses owners. Copying
  retains empty positions. A loot entry only emits nonempty stacks.
  A plain slot count requires no inventory read. A filter can require
  one. A limit on copies stops before reading a later term, which can
  still have [unopened loot](2026-12-21-container-loot.md). A limit on
  a size query clamps the completed inner count.
- [Component edits](../../src/loot_data/slot/component.rs) write the
  owning stack once and count changes only if it accepts that write.
  Modifying existing items preserves gaps. Replacing can add container
  slots or merge compatible bundle entries within capacity. A loaded
  crossbow can store one supported projectile in the existing save
  representation. Java permits a longer list. An incompatible bolt
  or unrelated payload is left intact.
- The game rejects nested writes beyond the 8 MiB field limit or the
  JSON reader's nesting limit. One command can also encode at most
  8 MiB of changed component data across its targets. An owner whose
  replacement does not fit keeps its old stack. Other successful owners
  keep their writes. A filtered group shares its immutable predicate
  across repeated references. The source builder caps expanded nodes
  and range slots at 65,536. Reading nested contents has a separate
  65,536-element budget. Repeated references count every time they
  expand. These bounds protect the existing save reader and limit
  work on an unusually large source.
- [Command checks](../../tests/predicates.rs) cover executor and block
  contexts, nested replacements, bundle merging, saved crossbow data
  and repeatedly putting a box inside another box. The unit tests also
  repeat a group up to 30 levels and check for a rejected expansion
  without any write.

## Work limits

The validator records the size and depth of shared subtrees. If a pack
uses a provider twice, the traversal checks the definition once and
counts both uses. Expansion beyond 65,536 references or a path beyond
64 registry levels fails validation. The last successful installation
remains active.

Java 26.4's `UniformGenerator` uses `Mth.nextInt` with an inclusive
range and a positive signed bound. `BinomialDistributionGenerator`
consumes one random float per trial. Here a range wider than a signed
bound reports arithmetic failure in the number provider. The structure
reader uses zero for an invalid unsigned count or an oversized range.
Both table readers skip a weight sum above the signed maximum without
advancing the random source for that choice. A context shares 1,048,576
work units across rolls, expanded choices, trials, references and
modifiers. A table and its nested tables together may emit at most
65,536 stacks after splitting. Exhaustion clears the whole reward. The
[structure tests](../../src/world/loot.rs) check the random stream and
excessive rolls. These are VoxelCraft limits for extreme inputs. They
leave ordinary random draws unchanged.

## Recovery and file integrity

[World startup](../../src/app/startup.rs) checks the level and packs before
destructive new-world setup. An unsuccessful attempt consumes one-shot
options, including `--new`. A failed new-world pack copy cleans up the
folder it created. Backing out or refusing a server start leaves the
original save alone. Back up the world before choosing Safe Mode.

[ZIP reads](../../src/datapack/zip.rs) check the CRC of selected game data
and metadata. This is a stricter local safeguard. In a Boat probe with
JDK 25.0.5.1, changing the central-directory CRC of each of two nine-byte
test files, one stored and one deflated, still let
`ZipFile.getInputStream` return all nine bytes. Ordinary resource pack
ZIPs keep their existing permissive behaviour. The [reader](../../src/resource_pack/zip.rs)
uses the same [CRC routine](../../src/checksum.rs) as binary NBT.

## Evidence

- [Data pack integration](../../tests/datapacks.rs) exercises a working
  install, failure, repair, reordered IDs, deleted packs, repeated requests,
  unreadable ZIP members, link refusal, candidate tag resolution, invalid
  registry entries and replacements that reference other providers.
- [Nested table tests](../../tests/pack_loot_context.rs) check that the
  mining bonus in a built-in ore table requires a tool. An entity context
  fails and leaves the previous override intact. A generic context can
  roll the ore and cow tables together.
- [Server tests](../../src/app/server.rs) use a real operator connection
  in the Nether, the console, restart with damaged data, a Safe Mode
  restart and a repaired reload. Another test streams previously unseen
  terrain across a frozen level without advancing its clock.
- [Release-save tests](../../tests/save_compat/game.rs) reject a broken
  new-world attempt, open a real 1.10 save next, check both other
  dimension files and the region data, and check pack release on exit.
  [Published fixture provenance](2026-12-21-release-save-compatibility.md)
  covers all four 1.x writers.
- The software-rendered recovery screen showed the sample reason, repair
  hint, warning and both buttons at 960 × 540. The capture uses a
  demonstration prompt without a save. [Title tests](../../src/app/title/tests.rs)
  exercise the actual actions and window sizes separately.

```sh
scripts/boat-capture.sh --name pack-recovery --out target/captures/pack-recovery -- --open-menu pack-error --size 960x540 --gui-scale 3
```
