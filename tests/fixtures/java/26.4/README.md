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

## `ice_caves.json`

v1.9 Track 5: the ice caves and what else generation 11 follows from
26.4's world generation. Facts only. It holds:

- the `ice_caves` biome file's climate, carvers, ordered feature steps,
  spawn lists and visual and audio attributes;
- the cave biomes' multi-noise boxes from the data generator's
  `biome_parameters` report;
- the `ice_cave_gradient` noise and the `ice_cave_bands` and
  `biome_surface/ice_caves` material rules;
- the biome's placed and configured features with the block state
  providers and block tags they reach, expanded to block ids;
- under `changed`, the 26.4 forms of placed features whose behaviour
  changed: the brown and red mushroom patches, whose new filter generation
  11 follows, and `large_dripstone` and `warm_ocean_vegetation`, kept as
  evidence that they changed only how they are written;
- the biome tags 26.4 added or changed, expanded to biome ids;
- Adventuring Time's 26.4 criteria and requirements.

Regenerate on a Boat sandbox:

```sh
java -DbundlerMainClass=net.minecraft.data.Main -jar server-26.4.jar --reports --output gen-26.4
python3 tools/extract_java_ice_caves_fixtures.py server-26.4.jar gen-26.4/reports \
    --output tests/fixtures/java/26.4/ice_caves.json
```

`tools/compare_java_structure_templates.py server-26.3.jar server-26.4.jar
--output target/structure-template-diff.json` lists the structure templates
whose blocks, block entities or jigsaw connectors changed, after setting
aside 26.4's new data version and fluid state format. Of 1,511 templates,
16 changed: fifteen abandoned camp pieces, and `snowy_shepherds_house_1`,
whose entrance connector 26.3 spelled `buidling_entrance`.
