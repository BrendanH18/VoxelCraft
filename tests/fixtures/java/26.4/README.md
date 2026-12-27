# Java 26.4 reference fixtures

Java 26.4 ("Deep Freeze", released 2026-12-08) is the reference version
from v1.9 ([roadmap §1.2](../../../../docs/roadmap.md#12-reference-version-policy)).
This folder holds what 26.4 changes. Every fixture under `../26.3/` that
`version_diff.json` doesn't name stays the reference for 26.4 too.
Where 26.4's copy replaced a 26.3 file outright, only 26.4's is kept.

Official artifacts, from Mojang's version manifest
(`https://piston-meta.mojang.com/v1/packages/f28593f100192e4ff35c66734d29aad86fc7afd8/26.4.json`):

| Jar | SHA-1 |
| --- | --- |
| client | `4c2bf9e253762186ec9d85a4583ace96caa2a82e` |
| server | `61082a6d523bb729ae1e775a0c3c74bdee576c27` |

## `actor_sheets.txt`

Resource-pack path stems and sheet sizes for the pasture animals and
undead. These are file names and header dimensions from the client above.
The atlas paint is original. Run this in Boat beside the verified client
to regenerate the fixture.

```sh
python3 - <<'PY' > actor_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
families = {"chicken", "cow", "sheep", "zombie", "skeleton"}
with zipfile.ZipFile("client-26.4.jar") as archive:
    for name in sorted(archive.namelist()):
        path = name[len(prefix):-4]
        if name.startswith(prefix) and name.endswith(".png") and path.split("/")[0] in families:
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `equine_sheets.txt`

v1.12 Track 4: resource-pack path stems and sheet sizes for the horse,
donkey, mule, skeleton horse, zombie horse and llama textures, their
markings, saddles, horse armor, carpets and trader decor (the llama's
spit excluded). File names and header dimensions only; the atlas paint
is original. Run it in `/home/user/java/26.4` on a sandbox started from
the `voxelcraft-javaref` snapshot:

```sh
python3 -I - <<'PY' > equine_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
families = {
    "horse",
    "llama",
    "equipment/horse_body",
    "equipment/horse_saddle",
    "equipment/donkey_saddle",
    "equipment/mule_saddle",
    "equipment/skeleton_horse_saddle",
    "equipment/zombie_horse_saddle",
    "equipment/llama_body",
}
with zipfile.ZipFile("client.jar") as archive:
    for name in sorted(archive.namelist()):
        path = name[len(prefix):-4]
        if (
            name.startswith(prefix)
            and name.endswith(".png")
            and path.rsplit("/", 1)[0] in families
            and "spit" not in path
        ):
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `nether_end_sheets.txt`

v1.12 Track 3: the same names and header sizes for the End's and the
Nether's mobs that the mob atlas paints (the enderman and its eyes, the
endermite, blaze, ghast, magma cube, piglins, hoglins and striders, and
the strider's saddle). Java's ghast sheets are 128 × 64, twice
`GhastModel`'s 64 × 32 layer; the atlas keeps the layer's size. The atlas
paint is original. Regenerate it in Boat beside the verified client:

```sh
python3 - <<'PY' > nether_end_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
paths = [
    "blaze/blaze", "enderman/enderman", "enderman/enderman_eyes", "endermite/endermite",
    "equipment/strider_saddle/saddle", "ghast/ghast", "ghast/ghast_shooting", "hoglin/hoglin",
    "hoglin/hoglin_baby", "hoglin/zoglin", "hoglin/zoglin_baby", "piglin/piglin", "piglin/piglin_baby",
    "piglin/piglin_brute", "piglin/zombified_piglin", "piglin/zombified_piglin_baby", "slime/magmacube",
    "strider/strider", "strider/strider_baby", "strider/strider_cold", "strider/strider_cold_baby",
]
with zipfile.ZipFile("client-26.4.jar") as archive:
    for path in sorted(paths):
        print(path, *struct.unpack(">II", archive.open(prefix + path + ".png").read(24)[16:24]))
PY
```

## `golem_illager_sheets.txt`

v1.14 Track 10: the same names and header sizes for the golems (the iron
golem's cracks and the copper golem's eyes included), the witch, the
illagers, the vex, the ravager and the evoker's fangs. The atlas paint is
original. Regenerate it in Boat beside the verified client:

```sh
python3 - <<'PY' > golem_illager_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
families = {"copper_golem", "illager", "iron_golem", "snow_golem", "witch"}
with zipfile.ZipFile("client-26.4.jar") as archive:
    for name in sorted(archive.namelist()):
        path = name[len(prefix):-4]
        if name.startswith(prefix) and name.endswith(".png") and path.split("/")[0] in families:
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `monster_boss_sheets.txt`

v1.14 Track 11: the names and header sizes for the monsters and bosses the
mob atlas paints (the slime and sulfur cube, silverfish, phantom, guardians,
shulkers, breeze, creaking, warden, wither and Ender Dragon) and their eyes,
wind, lights and armour. The atlas paint is original. Regenerate it in Boat
beside the verified client:

```sh
python3 - <<'PY' > monster_boss_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
folders = [
    "breeze", "creaking", "enderdragon", "guardian", "phantom", "shulker", "silverfish", "slime", "sulfur_cube",
    "warden", "wither",
]
others = ["enderdragon/dragon_fireball", "guardian/guardian_beam", "slime/magmacube"]
with zipfile.ZipFile("client-26.4.jar") as archive:
    for name in sorted(archive.namelist()):
        path = name[len(prefix):-4]
        if name.startswith(prefix) and name.endswith(".png") and path.split("/")[0] in folders and path not in others:
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `water_boat_sheets.txt`

v1.14 Track 13: the same names and header sizes for the fish, squids,
dolphin, axolotl, turtle, tadpole, frog, boats, rafts and cushions, from the
26.4.1 client. The atlas paint is original. Run it in
`/home/user/java/26.4.1` on a sandbox started from the `voxelcraft-javaref`
snapshot:

```sh
python3 -I - <<'PY' | LC_ALL=C sort > water_boat_sheets.txt
import struct
import zipfile

prefix = "assets/minecraft/textures/entity/"
families = {"fish", "squid", "dolphin", "axolotl", "turtle", "tadpole", "frog", "boat", "chest_boat", "cushion"}
with zipfile.ZipFile("client.jar") as archive:
    for name in archive.namelist():
        path = name[len(prefix):-4]
        if name.startswith(prefix) and name.endswith(".png") and path.split("/")[0] in families:
            print(path, *struct.unpack(">II", archive.open(name).read(24)[16:24]))
PY
```

## `water_boat_models.txt`

v1.14 Track 13: every part and box of the same models, as numbers only. A
small Java program on Boat called 26.4.1's `LayerDefinitions.createRoots()`
from the client jar and printed the fields of each `LayerDefinition`, so
nothing was read off by hand. `src/entity/model/water_tests.rs` compares the
game's boxes with it. The lines are:

- `layer` with the `ModelLayerLocation`, then `size` with the texture's
  width and height;
- `part` with its path, `x y z`, `xRot yRot zRot` and `xScale yScale zScale`
  (`PartPose`);
- `cube`, a box of the part above it: origin, size, `CubeDeformation`,
  texture offset, whether it is mirrored and how many faces it draws.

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
them, for the advanced tooltip; the game's table since v1.9. From the 26.4
data generator's reports:

```sh
python3 tools/extract_java_item_component_fixtures.py gen-26.4/reports \
    --server server-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/item_components.json
```

## `statistics.json`

v1.9 Track 6: 26.4's item, block and entity type registries in their own
order, its custom statistics and its number formats, which the
statistics (`session::stats`) read since v1.9. Statistics are saved by name, so the new order changes no
save. With the unpacked 26.4 server's libraries and versions jars as
`$JARS`:

```sh
java -cp "$JARS" tools/JavaStatistics.java tests/fixtures/java/26.4/statistics.json 26.4
```

## `dragon_flight.json`

v1.9 Track 6: the Ender Dragon's flight recorded from the 26.4 server,
tick by tick; 26.4 steers it vertically ten times as hard as 26.3 did
(`ydd * 0.1`). The tool runs the server on a new superflat world with
ticking frozen, summons dragons with a `DragonPhase`, `Motion` and
`Rotation`, and after each `tick step 1` reads their `Pos`, `Motion`,
`Rotation` and `Health`:

- `hover`: `HOVERING` (fly speed 1), summoned moving and turned away,
  flying back to where it stood on its first tick;
- `dying`: `DYING` (fly speed 3) with no fight, flying to the top of
  (0, 0) until it dies within 10 blocks.

The game's flight must match every tick's position and motion within 1e-9
and yaw within 1e-4 degrees:

```sh
python3 tools/extract_java_dragon_flight_fixtures.py server-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/dragon_flight.json
```

## `registry_gaps.json`

An authored ledger, not extracted data: each block, item and potion 26.4
adds that the game doesn't register yet, with the v1.9 track that owns
it. `tests/java_registry.rs` fails when a new name has no entry or an
entry's name is registered. 26.3's names stay in `../26.3/registry_gaps.json`.
`calcite_stairs`, `calcite_slab` and `calcite_wall` have no entry: the
game had its own calcite stairs, slab and wall before Java added them, so
those names resolve already.

## `sound_events.json`

The sound events 26.4 adds to 26.3, with their subtitle keys and English
text, silent events and attenuation distances (v1.9 Track 3). The game
merges it over `../26.3/sounds.json`'s subtitles (`audio::block_sounds`).
Both `sounds.json` assets come from the asset store by SHA-1 (asset
indexes 34 and 36; the tool's docstring has the URLs):

```sh
python3 tools/extract_java_sound_event_additions.py client-26.4.jar \
    sounds-26.3.json sounds-26.4.json \
    --output tests/fixtures/java/26.4/sound_events.json
```

## `freezing.json`

The Freezing effect's data (v1.9 Track 3): the `immune_to_*` and freeze
entity type tags (with the two 26.3 tags they replace confirmed gone), the
`freeze_immune_wearables` and `knocks_back_players_even_with_zero_damage`
item tags, the `tradeable` potion tag, the 13 brewing recipes that name the
ice ball or a freezing potion, the effects `nether/all_effects` and
`nether/all_potions` require, the `freezing` particle's sprites and the
English names:

```sh
python3 tools/extract_java_freezing_fixtures.py client-26.4.jar \
    --output tests/fixtures/java/26.4/freezing.json
```

## `mob_effects.json`

Every 26.4 mob effect, in registry order (v1.9 Track 3: Freezing is the
41st, with no ambient particle option of its own and the
`apply_effect_freezing` added sound): id, field, effect class, category,
colour, whether it is instantaneous, attribute modifiers, particle
override, sound played when added, blend durations and any extra
constructor arguments, with `MobEffectCategory`'s tooltip formatting and
each effect's en_us name. The tool walks every instruction of the
`MobEffects` static initializer and fails on any form it does not know.
`tests/java_effects.rs` checks both directions; the particle, sound and
blend facts are recorded but not compared, because the game does not model
them per effect:

```sh
python3 tools/extract_java_effect_fixtures.py server-26.4.jar \
    --client client-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/mob_effects.json
```

## `default_attributes.json`

Every entity type's attribute bases (v1.9 Track 4, which adds the
frostbite): the game's attribute table since v1.9. Run with Java 25, with the unpacked 26.4 server's libraries
and versions jars on the class path:

```sh
java -cp "$JARS" tools/JavaDefaultAttributes.java \
    tests/fixtures/java/26.4/default_attributes.json 26.4
```

## `villagers.json`

The villager professions, trades, trade tags and gossip data from the
26.4 server (v1.9 Track 4: the wandering trader's ice crystal and icicle
trades and the changed farmer, weaponsmith and `#common` files); the
game's trade table since v1.9. For each profession level and the wandering
trader's three sets it records the trade set (how many offers are drawn,
whether duplicates are allowed) and its `#villager_trade/...` tag resolved
in file order, with every `villager_trade` entry normalized with the codec
defaults of `VillagerTrade`. The optional `trade_rebalance` data pack ships
disabled and is not read. `entity::villager_fixture_tests` compares both
ways:

```sh
python3 tools/extract_java_villager_fixtures.py server-26.4.jar \
    tests/fixtures/java/26.4/villagers.json --version 26.4
```

## `sulfur_cube.json`

The sulfur cube's entity type, constants, attributes, archetypes (26.4
adds Cold), tags, loot table and sulfur caves spawn entry (v1.9 Track 4);
the game's fixture since v1.9:

```sh
python3 tools/extract_java_sulfur_cube_fixtures.py server-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/sulfur_cube.json
```

## `frostbite.json`

The frostbite (v1.9 Track 4): `EntityTypes.FROSTBITE`, the constants of
`Frostbite`, `RangedZombie`, `Zombie` and `ConversionTracker`, its loot
table, every entity type tag that names it (expanded) and
`#frostbite_preferred_weapons`, every biome's `monster` spawn list (26.4
adds the frostbite and more strays to the frozen biomes, and the ice
caves), and the spawn egg's English name and two colours (the means of a
two-cluster split of its texture, as `../26.3/spawn_eggs.json` has them).
The monster lists replace `../26.3/lighting_spawning.json`'s for the
game's spawn lists:

```sh
python3 tools/extract_java_frostbite_fixtures.py server-26.4.jar client-26.4.jar \
    --output tests/fixtures/java/26.4/frostbite.json
```

## `advancements.json`

An overlay of the advancements 26.4 changes or adds, laid over
`../26.3/advancements.json` (`advancement::vanilla_data`), with the tags
they name: How Did We Get Here? and A Furious Cocktail (v1.9 Track 3,
Freezing), Monster Hunter and Monsters Hunted (v1.9 Track 4, the
frostbite) and What Goes Around Comes Around (v1.9 Track 4, new):

```sh
python3 tools/extract_java_advancements.py server-26.4.jar --version 26.4 \
    --only nether/all_effects nether/all_potions adventure/kill_a_mob \
    adventure/kill_all_mobs adventure/what_goes_around_comes_around \
    --output tests/fixtures/java/26.4/advancements.json
```

## `entity_shadows.json`

Every entity renderer's ground shadow, from the 26.4 client (v1.9 integration: 26.4 adds the frostbite's
and the ice ball's renderers and Improved Fog's place in Quality &
Performance, and changes no other shadow). `tests/entity_shadows.rs`
reads it. Run with `javap` from OpenJDK 25 on the path:

```sh
python3 tools/extract_java_shadow_fixtures.py client-26.4.jar --version 26.4 \
    --output tests/fixtures/java/26.4/entity_shadows.json
```

## `recipes.json`

Every 26.4 recipe in `data/minecraft/recipe/*.json`, normalized (brewing is
a separate system and not included): the game's recipe check
(`tests/java_recipes.rs`) and the recipe book's shapes since v1.9 Track 1.
26.4 adds 52 recipes (the ice, snow brick and calcite families) to 26.3's
and changes none. Item tags stay by name in the recipes and are expanded
once in `item_tags`; a count of one is omitted. `cooking_speed` records the
furnace speed multiplier: every cooking recipe says 200 ticks, and
`AbstractFurnaceBlockEntity.getTotalCookTime` divides by the fuel's speed,
2.0 in a smoker or blast furnace, so they take 100.

The check runs both ways: every recipe whose result and at least one
alternative per slot are registered must exist with the same shape
(mirrors are equal), count, cooking result, experience and time, and its
grids must craft it; every VoxelCraft recipe must have a Java counterpart.
Unregistered recipes are listed, not failed; intentional differences are in
the commented allow-lists in `tests/java_recipes/compare.rs`, and
`examples/recipe_audit.rs` prints the same report. See the
[recipe record](../../../../docs/verification/2026-10-27-v0.12-data-recipes.md):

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

## `worldgen_leftovers.json`

v1.10 Track 8: the facts generation 12's world generation leftovers
follow. Facts only (names, sizes, counts and positions). It holds:

- `nether_fossils`: each `nether_fossils/fossil_<n>` template's size and
  bone count, which the fourteen original generation 12 templates match;
- `ancient_city_skulls`: the skulls in the `ancient_city/*` templates
  (one skeleton skull each in `barracks` and `medium_pillar_1`), with
  their cells and rotations;
- `abandoned_camps`: the `abandoned_camp` structure set and structures,
  the tent, camp and tree pools, and per template its size, containers,
  campfires, lanterns, straw bed halves, tree connectors and cushion
  colours (`src/world/temples/camp_templates/facts.rs` is built from it).

Regenerate on a Boat sandbox (run without `-I`: the tool imports
`compare_java_structure_templates` from its own directory):

```sh
python3 tools/extract_java_worldgen_leftover_fixtures.py server-26.4.jar \
    --output tests/fixtures/java/26.4/worldgen_leftovers.json
```
