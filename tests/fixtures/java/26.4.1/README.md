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

## `flat_features.json`

The features a Superflat world runs from its biome's lists
(`FlatLevelGeneratorSettings.adjustGenerationSettings`) and the two lava
lakes, where the older fixtures lack them: worlds of noise make some of
those with code of the game's own. `src/world/java_feature/mod.rs` reads it
after `../26.3/features.json` and `../26.4/ice_caves.json`
([record](../../../../docs/verification/2026-12-22-v1.14-track-14-superflat.md)):

- `steps`: the features of every biome of the three dimensions and The Void
  by decoration step;
- `placed`, `configured`, `providers` and `tags`: what those reach that
  neither older file has. No name in an older file reaches one of these, so
  worlds of noise stay as they are; a test in
  `src/world/terrain/flat/tests.rs` checks it;
- `changed`: three configured features that 26.4 changed since the older
  file was made. Worlds of noise keep the older ones and flat worlds read
  these.

Names, numbers and conditions only; no Mojang code or assets.

`tools/extract_java_flat_features.py` imports the 26.3 tool, which imports
the item one. Copy the three into an empty folder on the sandbox, with the
two older fixtures, and run there:

```sh
python3 -I -c 'import sys, runpy; sys.path.insert(0, "."); sys.argv.pop(0); runpy.run_path(sys.argv[0], run_name="__main__")' \
    extract_java_flat_features.py /home/user/java/26.4.1/server/data/minecraft \
    --known features.json ice_caves.json --output flat_features.json
```

## `flat_foreign.json`

What Java makes of 19 flat worlds of the Nether's and the End's biomes, on
open, hollow, thin and high layers, printed by the server jar's own code. For
each world:

- `settings`: its layers, biome and switches as Java's JSON has them, which
  are also what the tool is asked;
- `steps`: the features it runs, step by step
  (`FlatLevelGeneratorSettings.adjustGenerationSettings`);
- `changed`: how many blocks of each kind those changed in `chunks` chunks
  round the origin, for the first seed;
- `starts`: the four starts nearest the origin of every structure set, for two
  seeds, as in `flat_structures.json`.

`src/world/terrain/flat/foreign_tests.rs` compares the game's worlds with it
([record](../../../../docs/verification/2026-12-22-v1.14-track-14-superflat.md)).

`tools/JavaFlatDecoration.java` loads the data as `JavaFlatStructures.java`
does, makes each world's chunks with `FlatLevelSource.buildTerrain` and runs
`FeaturePlacer.placeWithBiomeCheck` over them in rows, with the random streams
`ChunkGenerator.applyBiomeDecoration` gives them. It starts no server and
builds no structure. Original code that only calls the jar's public API. Run
it on the sandbox in an empty folder that holds copies of both tools and of
this file:

```sh
J=/home/user/java/26.4.1
CP=$J/versions/26.4.1/server-26.4.1.jar:$(find $J/libraries -name '*.jar' | tr '\n' ':')
jq 'map_values(.settings)' flat_foreign.json > worlds.json
javac -cp "$CP" -d out JavaFlatStructures.java JavaFlatDecoration.java
java -cp "out:$CP" JavaFlatDecoration worlds.json 32 12345 -7311026468235466081 \
    | sed -n 's/^.*JSON {/{/p' | python3 -c \
    'import json, sys; print(json.dumps(json.load(sys.stdin), separators=(",", ":"), sort_keys=True))' \
    > flat_foreign.json
```

## `flat_structures.json`

Where a Superflat world's structures stand, printed by the server jar's own
code: for two seeds and each flat preset, the four starts of every structure
set nearest the origin (the structure, its Java chunk, the box of all its
pieces and their number), and the first ten stronghold ring positions, which
are the same in every flat world. The box is the one the structure starts
with: pyramids, igloos, shipwrecks and ocean ruins take their height from the
land when they are built. `src/world/terrain/flat/tests.rs` compares the
game's structures with it
([record](../../../../docs/verification/2026-12-22-v1.14-track-14-superflat.md)).

`tools/JavaFlatStructures.java` loads the jar's data as a server does and
asks `FlatLevelSource.createState`, `StructurePlacement.isStructureChunk` and
`StructureSet.tryGenerateStartInChunk`; it starts no server. It calls
`validate` first, which takes the thin layers out of the land as opening a
world does, so Snowy Kingdom's villages stand on the ground under its snow.
Original code that only calls the jar's public API. Run it on the sandbox in
an empty folder that holds a copy of it:

```sh
J=/home/user/java/26.4.1
CP=$J/versions/26.4.1/server-26.4.1.jar:$(find $J/libraries -name '*.jar' | tr '\n' ':')
javac -cp "$CP" -d out JavaFlatStructures.java
java -cp "out:$CP" JavaFlatStructures 12345 -7311026468235466081 \
    | sed -n 's/^.*JSON {/{/p' | python3 -c \
    'import json, sys; print(json.dumps(json.load(sys.stdin), separators=(",", ":"), sort_keys=True))' \
    > flat_structures.json
```

## `land_air_models.json`

v1.14 Track 12: the boxes of Java's cat, ocelot, fox, parrot, goat, bee,
bee stinger, bat, polar bear, panda, armadillo, allay, sniffer, happy
ghast, harness and wolf armour models, adults and young, as its own
`LayerDefinitions.createRoots` builds them: each part's pose and its
boxes (origin, size, deformation, texture offset, mirrored). Numbers
only; `src/entity/model/mob_skins/land_air_tests.rs` compares the game's
rigs with it. Run it in `/home/user/java/26.4.1` as above, with the tool
copied in:

```sh
CP="client.jar:$(find libraries -name '*.jar' | tr '\n' ':')."
javac -cp "$CP" -d . JavaModelLayers.java
java -cp "$CP" JavaModelLayers land_air_models.json \
    allay#main armadillo#main armadillo_baby#main bat#main bee#main \
    bee_baby#main bee_stinger#main cat#collar cat#main cat_baby#collar \
    cat_baby#main fox#main fox_baby#main goat#main goat_baby#main \
    happy_ghast#main happy_ghast_baby#main happy_ghast_baby_harness#main \
    happy_ghast_baby_ropes#main happy_ghast_harness#main \
    happy_ghast_ropes#main ocelot#main ocelot_baby#main panda#main \
    panda_baby#main parrot#main polar_bear#main polar_bear_baby#main \
    sniffer#main sniffer_baby#main wolf_armor#main
```

## `land_air_sheets.txt`

The resource-pack path stems and sheet sizes of the same mobs' textures:
file names and header dimensions only; the atlas paint is original.
Java's happy ghast sheets are twice their model layers' 64 × 64, and so
are the atlas's.

```sh
python3 -I - <<'PY' > land_air_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
families = (
    "allay/",
    "armadillo/",
    "bat/",
    "bear/",
    "bee/",
    "cat/",
    "equipment/happy_ghast_body/",
    "equipment/wolf_body/armadillo_scute",
    "fox/",
    "ghast/happy_ghast",
    "goat/",
    "panda/",
    "parrot/",
    "sniffer/",
    "wolf/wolf_armor_",
)
with zipfile.ZipFile("client.jar") as archive:
    for name in sorted(archive.namelist()):
        path = name[len(prefix):-4]
        if name.startswith(prefix) and name.endswith(".png") and path.startswith(families):
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `standing_models.json`

v1.14 Track 19: the boxes of Java's minecart, end crystal, armor stand
(and the four armour layers it wears), lead knot and charged creeper's
armour models, written as `land_air_models.json` is.
`src/entity/model/standing_tests.rs` compares the game's with it.

```sh
java -cp "$CP" JavaModelLayers standing_models.json \
    minecart#main end_crystal#main armor_stand#main armor_stand#helmet \
    armor_stand#chestplate armor_stand#leggings armor_stand#boots \
    leash_knot#main creeper#armor
```

## `standing_sheets.txt`

The resource-pack paths and sheet sizes of the same things' textures and
of the item frames' and the paintings': file names and header dimensions
only; the atlas paint is original.

```sh
python3 -I - <<'PY' > standing_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/"
names = (
    "block/glow_item_frame",
    "block/item_frame",
    "entity/armorstand/armorstand",
    "entity/creeper/creeper_armor",
    "entity/enchantment/enchanting_table_book",
    "entity/end_crystal/end_crystal",
    "entity/end_crystal/end_crystal_beam",
    "entity/guardian/guardian_beam",
    "entity/lead_knot/lead_knot",
    "entity/minecart/minecart",
)
with zipfile.ZipFile("client.jar") as archive:
    for name in sorted(archive.namelist()):
        path = name[len(prefix):-4]
        if name.startswith(prefix) and name.endswith(".png") and (path in names or path.startswith("painting/")):
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `structure_set_biomes.json`

For each structure set, the biomes one of its structures can start in: the
`biomes` of its structures (`worldgen/structure/*.json`), with the biome
tags they name written out. `src/world/terrain/noise_types_tests.rs`
compares the sets a Single Biome world has with it
([record](../../../../docs/verification/2026-12-22-v1.14-track-15-noise-world-types.md)).
Names only; no Mojang code or assets.

Run it in `/home/user/java/26.4.1/server/data/minecraft` as above:

```sh
python3 -I - > structure_set_biomes.json <<'E'
import json
from pathlib import Path

def names(entry):
    if not entry.startswith("#"):
        return {entry.removeprefix("minecraft:")}
    tag = Path("tags/worldgen/biome", entry.removeprefix("#minecraft:") + ".json")
    return set().union(*map(names, json.loads(tag.read_text())["values"]))

def biomes(structure):
    file = Path("worldgen/structure", structure.removeprefix("minecraft:") + ".json")
    listed = json.loads(file.read_text())["biomes"]
    return set().union(*map(names, [listed] if isinstance(listed, str) else listed))

sets = {}
for file in sorted(Path("worldgen/structure_set").glob("*.json")):
    structures = json.loads(file.read_text())["structures"]
    sets[file.stem] = sorted(set().union(*(biomes(s["structure"]) for s in structures)))
print('{\n "structure_set_biomes": {')
print(",\n".join(f'  "{k}": {json.dumps(v)}' for k, v in sets.items()))
print(" }\n}")
E
```

## `suffocation.json`

The block states that smother a body whose eyes are in them
(`BlockState.isSuffocating`), each asked in a world with no other block:
`every_state` names the blocks all of whose states do, and `states_with`
the blocks only some of whose states do, by the property that decides it (a
double slab, a piston that isn't pushed out). `#causes_suffocation` is the
jar's own. The hazards test compares every state the game has with it
(`src/world/hazards/tests.rs`,
[record](../../../../docs/verification/2026-12-22-v1.14-track-3-hazards-lava-void.md)).
Names only; no Mojang code or assets.

`tools/JavaSuffocation.java` is original code that asks the game's own
classes. In `/home/user/java/26.4.1` on Boat, with the tool copied in:

```sh
CP="versions/26.4.1/server-26.4.1.jar:$(find libraries -name '*.jar' | tr '\n' ':')"
javac -cp "$CP" -d out JavaSuffocation.java
java -cp "$CP:out" JavaSuffocation > suffocation.json
```

## `projectile_sheets.txt`

The paths and sizes of the two projectile sheets the mob atlas took after
its water run, `textures/entity/enderdragon/dragon_fireball.png` and
`textures/entity/projectiles/wind_charge.png`: names and header dimensions
only, read as `land_air_sheets.txt` is. The atlas paint is original.

## `item_name_keys.json`

The prefix of every item's name key (`Item.getDescriptionId`), `block` or
`item`, with the ids that have it: 1,151 and 535. An item two blocks share has
one key, its own id's. `resource_pack::lang::item_key` is checked against it
([record](../../../../docs/verification/2026-12-23-v1.14-leftovers-looks.md)).
Names only; no Mojang code, text or assets.

Run it in `/home/user/java/26.4.1/generated/reports` on Boat as above:

```sh
python3 - > item_name_keys.json <<'E'
import json
from pathlib import Path

keys = {
    "reference": "Minecraft Java Edition 26.4.1",
    "source": "the data generator's reports/minecraft/components/item/*.json: "
    "the prefix of each item's minecraft:item_name key",
    "block": [],
    "item": [],
}
for file in sorted(Path("minecraft/components/item").glob("*.json")):
    key = json.loads(file.read_text())["components"]["minecraft:item_name"]["translate"]
    prefix, _, item = key.split(".", 2)
    assert item == file.stem, key
    keys[prefix].append(item)
print(json.dumps(keys, indent=0, separators=(",", ":")))
E
```

## `fluids_and_falls.json`

What a fluid and a falling block do at every block state, each asked in a
world with no other block: whether flowing fluid washes it away and by which
sides it can't come in or go on, whether a bucket's fluid takes its place,
whether sand over it starts to fall (`free`), whether a falling block may take
its cell (`gives_way`), and how high one comes to rest on it (`rest`, in
sixteenths). Blocks that answer alike stand in one group, whose `states` are
named by the properties that make a difference. `src/world/yielding/tests.rs`
compares every state the game has with it
([record](../../../../docs/verification/2026-12-23-v1.14-leftovers-fluids.md)).
Names and numbers only; no Mojang code or assets.

`tools/JavaFluidsAndFalls.java` is original code that asks the game's own
classes. In `/home/user/java/26.4.1` on Boat, with the tool copied in:

```sh
CP="versions/26.4.1/server-26.4.1.jar:$(find libraries -name '*.jar' | tr '\n' ':')"
javac -cp "$CP" -d out JavaFluidsAndFalls.java
java -cp "$CP:out" JavaFluidsAndFalls | sed -n 's/^.*JSON\[/[/p' > groups.json
python3 -I - > fluids_and_falls.json <<'E'
import json

def line(value):
    return json.dumps(value, separators=(",", ":"))

source = "Minecraft Java Edition 26.4.1, its own classes in an empty world (tools/JavaFluidsAndFalls.java)"
groups = ",\n".join("  " + line(group) for group in json.load(open("groups.json")))
print('{\n "source": ' + line(source) + ',\n "groups": [\n' + groups + "\n ]\n}")
E
```

## `flying_models.json`

v1.14 Track 19: the boxes of Java's arrow, trident, llama spit and wind
charge models, as `land_air_models.json` has the mobs'. Numbers only;
`src/entity/model/flying_tests.rs` compares what the game draws with it.
The arrow's two crossed planes are written as they stand: `ArrowModel`
builds them with a `texScaleV` of 0.8, which the tool doesn't write, so
their four pixels show five rows of the sheet.

```sh
java -cp "$CP" JavaModelLayers flying_models.json \
    arrow#main trident#main llama_spit#main wind_charge#main
```

## `flying_sheets.txt`

The resource-pack path stems and sheet sizes of the rest of what flies: file names and
header dimensions only; the atlas paint is original.

```sh
python3 -I - <<'PY' > flying_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
names = (
    "experience/experience_orb",
    "fishing/fishing_hook",
    "llama/llama_spit",
    "projectiles/arrow",
    "projectiles/arrow_spectral",
    "projectiles/arrow_tipped",
    "trident/trident",
)
with zipfile.ZipFile("client.jar") as archive:
    for path in names:
        header = archive.read(f"{prefix}{path}.png")[16:24]
        print(path, *struct.unpack(">II", header))
PY
```
