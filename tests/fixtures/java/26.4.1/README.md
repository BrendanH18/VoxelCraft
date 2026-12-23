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
