# Java 26.4.1 reference fixtures

Java 26.4.1 (released 2026-12-17) is the reference version from v1.13
([record](../../../../docs/verification/2026-12-22-v1.13-track-2-java-26-4-1.md)).
It changes no registry, block state, recipe, tag, loot table, model,
texture or sound, so every fixture under `../26.4/` and `../26.3/` stays
the reference for 26.4.1 too. This folder holds the comparison that shows
it, and what has been extracted since.

Official artifacts, from Mojang's version manifest
(`https://piston-meta.mojang.com/v1/packages/2e78ccd27d8b41f8450ba452a9d47689ee544578/26.4.1.json`):

| Jar | SHA-1 |
| --- | --- |
| client | `c51ee711a01fe08367403248f57ab6be85b372ac` |
| server (the bundler) | `20079a472e74225dc17f924ae69eb7710b372f58` |

## `version_diff.json`

What differs between 26.4 and 26.4.1: the usual comparison of registries,
block states, data and assets, which is empty, and under `every_file` a
comparison by content of all 33,833 files of the client jar and all 18,230
of the server's own jar, leaving out only `META-INF/`. It names each class
added or changed by its top-level class. The 1,511 structure templates
under `restamped` differ only in the data version that every release
stamps into them. Names only; no Mojang code, data or assets.

Run it in `/home/user/java` on a sandbox started from the
`voxelcraft-javaref` snapshot
([Java reference on Boat](../../../../docs/development.md#java-reference-on-boat)),
with the tool copied in:

```sh
python3 -I compare_java_versions.py \
    --old-name "Minecraft Java Edition 26.4" \
    --old-client 26.4/client.jar --old-reports 26.4/generated/reports \
    --new-name "Minecraft Java Edition 26.4.1" \
    --new-client 26.4.1/client.jar --new-reports 26.4.1/generated/reports \
    --every-file \
    --old-server 26.4/versions/26.4/server-26.4.jar \
    --new-server 26.4.1/versions/26.4.1/server-26.4.1.jar \
    --output version_diff.json
```

## `block_states.json`

Every block's properties with their values, in Java's order, and its
default state: the data generator's `reports/blocks.json` with the blocks
that have the same properties and defaults put together (1,311 blocks in
123 groups), and no state numbers. The game reads it for the properties
that commands, data packs and mods name a block's state by
(`src/commands/blocks/states.rs`,
[record](../../../../docs/verification/2026-12-22-v1.13-track-14-block-properties.md)).
Names only; no Mojang code or assets.

Run it in `/home/user/java` as above:

```sh
python3 -I extract_java_block_states.py 26.4.1/server.jar 26.4.1/generated/reports \
    --output block_states.json
```

## `world_types.json`

What makes a world's type, from the server jar's data
(`data/minecraft`): the names of the structure sets and biomes, the nine
flat world presets and the order their screen shows them in (the tag
`flat_level_generator_preset/visible`), and the Overworld's generator in
each world preset. `src/world/world_type/tests.rs` compares the game's own
lists with it
([record](../../../../docs/verification/2026-12-22-v1.14-track-0-world-options.md)).
Names, layer heights and switches only; no Mojang code or assets.

Run it in `/home/user/java/26.4.1/server/data/minecraft` as above, with
Bash and `jq`:

```sh
names() { ls "worldgen/$1" | sed 's/\.json$//' | jq -R . | jq -s .; }
each() { jq -n "[inputs | {(input_filename | split(\"/\")[-1] | rtrimstr(\".json\")): $2}] | add" worldgen/"$1"/*.json; }
jq -nS --argjson sets "$(names structure_set)" --argjson biomes "$(names biome)" \
    --argjson visible "$(jq .values tags/worldgen/flat_level_generator_preset/visible.json)" \
    --argjson flat "$(each flat_level_generator_preset .)" \
    --argjson worlds "$(each world_preset '.dimensions["minecraft:overworld"].generator')" \
    '{structure_sets: $sets, biomes: $biomes, visible_flat_presets: $visible, flat_presets: $flat, overworld_generators: $worlds}' \
    > world_types.json
```

## `block_items.json`

The item each block is (`Block.asItem`), for the 158 blocks whose item
doesn't have the block's own id; `air` stands for no item. Superflat
Customization shows its layers as these items, and
`src/app/title/create/flat.rs` compares them for every block the game has
([record](../../../../docs/verification/2026-12-22-v1.14-track-17-create-world-screens.md#second-review)).
Names only; no Mojang code or assets.

It is what this program prints, compiled and run on a sandbox as above
against `26.4.1/versions/26.4.1/server-26.4.1.jar` and
`26.4.1/libraries/`, without the lines whose two ids are the same:

```java
void main() {
    net.minecraft.SharedConstants.tryDetectVersion();
    net.minecraft.server.Bootstrap.bootStrap();
    for (var block : net.minecraft.core.registries.BuiltInRegistries.BLOCK) {
        IO.println(net.minecraft.core.registries.BuiltInRegistries.BLOCK.getKey(block).getPath() + " "
            + net.minecraft.core.registries.BuiltInRegistries.ITEM.getKey(block.asItem()).getPath());
    }
}
```

## `view_blocking.json`

Which blocks cover the view of a player whose eye is in them. Java's own
`BlockState.isViewBlocking` answered it for every state of every block,
for a box 0.1 across at the middle (y 0.5), the foot (0.06) and the top
(0.94) of its cell. `seen` lists what a block's states answered, one digit
for each height; a block that isn't listed answered `000` in every state.
`every_block_covers_the_view_where_javas_does` in
`src/world/view_blocking.rs` reads it
([record](../../../../docs/verification/2026-12-22-v1.14-track-7-hands-view-hud.md)).
Names only; no Mojang code or assets.

A short program run against the server's classes with JDK 25 printed it.
After `Bootstrap.bootStrap()` it bound the vanilla tags with
`TagLoader.loadTagsForExistingRegistries` (some blocks ask them), then
called this for each state, counting a state whose `getRenderShape()` is
`INVISIBLE` as `0`, as `LevelExtractor.getViewBlockingState` does:

```java
state.isViewBlocking(EmptyBlockGetter.INSTANCE, BlockPos.ZERO,
    new AABB(0.45, y - 0.05, 0.45, 0.55, y + 0.05, 0.55))
```

## `default_components.json`

What an item's stacks have before a command or a data pack sets their own
(`Item.components()`), for the 18 components with a rule behind them that a
stack can set in this game: each different value once, with the items that
have it, from the data generator's `reports/minecraft/components/item`.
`max_stack_size` 64 and `rarity` common are left out. `attribute_modifiers`
stay in [`26.4/item_predicates.json`](../26.4/item_predicates.json). The
game reads it so that a stack given its item's own value stays a plain
stack, and so that `/data` and item predicates see the defaults
(`src/inventory/own.rs`,
[record](../../../../docs/verification/2026-12-22-v1.14-track-6-items-and-tooltips.md)).
Names and numbers only; no Mojang code or assets.

Run it in `/home/user/java` as above:

```sh
python3 -I extract_java_item_component_defaults.py 26.4.1/generated/reports \
    --output default_components.json
```
