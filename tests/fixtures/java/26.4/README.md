# Java 26.4 reference fixtures

Java 26.4 ("Deep Freeze", released 2026-12-08) is the reference version
from v1.9 ([roadmap §1.2](../../../../docs/roadmap.md#12-reference-version-policy)).
This folder holds what 26.4 changes. Every fixture under `../26.3/` that
`version_diff.json` doesn't name stays the reference for 26.4 too.

Official artifacts, from Mojang's version manifest
(`https://piston-meta.mojang.com/v1/packages/f28593f100192e4ff35c66734d29aad86fc7afd8/26.4.json`):

| Jar | SHA-1 |
| --- | --- |
| client | `4c2bf9e253762186ec9d85a4583ace96caa2a82e` |
| server | `61082a6d523bb729ae1e775a0c3c74bdee576c27` |

## `version_diff.json`

Every registry entry, block state property and `data/minecraft/` or
`assets/minecraft/` file 26.4 adds, removes or changes against 26.3. Names
only. Regenerate on a Boat sandbox with OpenJDK 25:

```sh
java -DbundlerMainClass=net.minecraft.data.Main -jar server-26.3.jar --reports --output gen-26.3
java -DbundlerMainClass=net.minecraft.data.Main -jar server-26.4.jar --reports --output gen-26.4
python3 tools/compare_java_versions.py \
    --old-client client-26.3.jar --old-reports gen-26.3/reports \
    --new-client client-26.4.jar --new-reports gen-26.4/reports \
    --output tests/fixtures/java/26.4/version_diff.json
```

Textures, sounds and shaders are compared by name only; JSON assets and
every data file by content. Structure templates show as changed where
26.4 rewrote them (its data version and fluid state format changed), so a
listed template needs its blocks compared before it counts as a layout
change.

## `registry_names.json`

Every 26.4 block and item registry name with its English name; the
game's runtime name table (`java_registry::registry_names`) since v1.9:

```sh
python3 tools/extract_java_registry_names.py client-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/registry_names.json
```

## `item_components.json`

Each 26.4 item's default component count and the tracked components among
them, for the advanced tooltip; the game's table since v1.9 (26.3's stays
in `../26.3/`). From the 26.4 data generator's reports:

```sh
python3 tools/extract_java_item_component_fixtures.py gen-26.4/reports \
    --server server-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/item_components.json
```

## `registry_gaps.json`

An authored ledger, not extracted data: each block, item and potion 26.4
adds that the game doesn't register yet, with the v1.9 track that owns
it. `tests/java_registry.rs` fails when a new name has no entry or an
entry's name is registered. 26.3's names stay in `../26.3/registry_gaps.json`.
`calcite_stairs`, `calcite_slab` and `calcite_wall` have no entry: the
game had its own calcite stairs, slab and wall before Java added them, so
those names resolve already.

## `recipes.json`

Every 26.4 recipe, normalized as `../26.3/recipes.json` is: the game's
recipe check (`tests/java_recipes.rs`) and the recipe book's shapes
since v1.9 Track 1. 26.4 adds 52 recipes (the ice, snow brick and calcite
families) and changes none:

```sh
python3 tools/extract_java_recipe_fixtures.py server-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/recipes.json
```

## `recipe_book.json`

The 26.4 recipe book's server-side facts: each learnable recipe's type,
category, group and notification, its unlock criteria and the tags they
name. `--server-only` leaves out the client-side facts (categories, tabs,
labels, constants), which stay in `../26.3/recipe_book.json`:

```sh
python3 tools/extract_java_recipe_book_fixtures.py server-26.4.jar client-26.4.jar \
    --version 26.4 --server-only --output tests/fixtures/java/26.4/recipe_book.json
```

## `creative_tabs.json`

The creative tabs 26.4 builds, from running `CreativeModeTabs` against the
26.4 jars (`tools/JavaCreativeTabs.java`). `--tabs-only` writes this file
alone; the screen layout and the spawn eggs stay `../26.3/`'s:

```sh
python3 tools/extract_java_creative_fixtures.py server-26.4.jar client-26.4.jar \
    --version 26.4 --tabs-only --output-dir tests/fixtures/java/26.4
```

## `ice_calcite_blocks.json`

v1.9 Track 1's facts for the 19 new ice, snow brick, calcite and chiseled
soulshale blocks and calcite's stairs, slab and wall, plus the reference
blocks they copy (packed ice, the snow block, calcite, ice, blue ice and
the honey block): what `tools/JavaIceCalciteBlocks.java` reads from the
bootstrapped registry (destroy time, explosion resistance, whether drops
need the correct tool, friction, speed and jump factors, sound set, map
colour id, note block instrument and state properties), each block's loot
table, every tag holding each block and its item, the expanded lists of
the tags the track changes, the `block_sound_set` files and their
subtitles, and the first pool of `chests/ancient_city`. The subtitles come
from the 26.4 `minecraft/sounds.json` asset (asset index 36), which isn't
in the jars; the tool checks its SHA-1. Needs Java 25:

```sh
python3 tools/extract_java_ice_calcite_fixtures.py server-26.4.jar sounds.json \
    --output tests/fixtures/java/26.4/ice_calcite_blocks.json
```
