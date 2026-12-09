#!/usr/bin/env python3
"""Extract the Java 26.4 facts of v1.9 Track 1 (ice and calcite blocks).

Reads the pinned official Java 26.4 server artifact and writes the facts
VoxelCraft's packed ice brick, snow brick, calcite and chiseled soulshale
blocks follow:

- `blocks`: for each block, what `tools/JavaIceCalciteBlocks.java` reads
  from the bootstrapped registry (class, destroy time, explosion
  resistance, whether drops need the correct tool, friction, speed and
  jump factors, sound set, map colour id, note block instrument and state
  properties), plus the reference blocks they copy;
- `loot`: each block's loot table (`data/minecraft/loot_table/blocks/`);
- `block_tags` and `item_tags`: every tag holding each block or its item,
  nested tags expanded;
- `tags`: the full expanded 26.4 lists of the tags the track changes;
- `sound_sets`: the `data/minecraft/block_sound_set/` files the blocks use,
  and `subtitles`: each of their events' subtitle key, from the 26.4
  `minecraft/sounds.json` asset (asset index 36);
- `ancient_city`: the first pool of `chests/ancient_city` (rolls and
  every entry's item and weight), which 26.4 gives chiseled soulshale.

Facts only: names and numbers, no Mojang code, texture or sound. Needs
Java 25 (`javac` and `java`) on PATH.

Usage: extract_java_ice_calcite_fixtures.py server-26.4.jar sounds.json \
    --output tests/fixtures/java/26.4/ice_calcite_blocks.json

`sounds.json` is the `minecraft/sounds.json` object of the 26.4 asset index
(`https://resources.download.minecraft.net/47/47dd42d1c6987234530b4efc0d44d3c3eaebd7c7`).
"""

import argparse
import hashlib
import io
import json
import subprocess
import tempfile
import zipfile
from pathlib import Path

from extract_java_recipe_fixtures import SERVERS

VERSION = "26.4"
HARNESS = Path(__file__).with_name("JavaIceCalciteBlocks.java")
SOUNDS_SHA1 = "47dd42d1c6987234530b4efc0d44d3c3eaebd7c7"
ASSET_INDEX = "36 (SHA-1 cfd8fc68af4ec633025523be2214337b2c1aa96f)"

# The 19 blocks 26.4 adds that Track 1 registers, in creative order (chiseled
# soulshale, in no tab, last), then the calcite stairs, slab and wall the game
# had before Java added them.
NEW = [
    "packed_ice_bricks",
    "packed_ice_brick_stairs",
    "packed_ice_brick_slab",
    "packed_ice_brick_wall",
    "chiseled_packed_ice",
    "snow_bricks",
    "snow_brick_stairs",
    "snow_brick_slab",
    "snow_brick_wall",
    "calcite_pillar",
    "polished_calcite",
    "polished_calcite_stairs",
    "polished_calcite_slab",
    "polished_calcite_wall",
    "polished_calcite_bricks",
    "polished_calcite_brick_stairs",
    "polished_calcite_brick_slab",
    "polished_calcite_brick_wall",
    "chiseled_soulshale",
]
CALCITE_FORMS = ["calcite_stairs", "calcite_slab", "calcite_wall"]
# What the new blocks copy or sit beside, for comparison.
REFERENCES = ["packed_ice", "snow_block", "calcite", "ice", "blue_ice", "honey_block"]

CHANGED_BLOCK_TAGS = [
    "mineable/pickaxe",
    "mineable/shovel",
    "slabs",
    "stairs",
    "walls",
    "ice",
    "blocks_motion_no_leaves",
    "wall_post_override",
    "wall_side_shape_override",
]
CHANGED_ITEM_TAGS = [
    "slabs",
    "stairs",
    "walls",
    "sulfur_cube_archetype/fast_sliding",
    "sulfur_cube_archetype/slow_bouncy",
]


def strip(value):
    """`minecraft:` ids without the namespace, recursively."""
    if isinstance(value, str):
        return value[len("minecraft:") :] if value.startswith("minecraft:") else value
    if isinstance(value, list):
        return [strip(v) for v in value]
    if isinstance(value, dict):
        return {k: strip(v) for k, v in value.items()}
    return value


def run_harness(bundle, inner, ids):
    with tempfile.TemporaryDirectory(prefix="voxelcraft-java-ice-calcite-") as temporary:
        root = Path(temporary)
        server = root / "server.jar"
        server.write_bytes(inner)
        libraries = []
        for name in bundle.namelist():
            if name.startswith("META-INF/libraries/") and name.endswith(".jar"):
                target = root / "libraries" / Path(name).name
                target.parent.mkdir(exist_ok=True)
                target.write_bytes(bundle.read(name))
                libraries.append(str(target))
        classpath = ":".join([str(server), *libraries])
        classes = root / "classes"
        classes.mkdir()
        subprocess.run(
            ["javac", "-nowarn", "-Xlint:-deprecation", "-cp", classpath, "-d", str(classes), str(HARNESS)], check=True
        )
        out = root / "blocks.json"
        result = subprocess.run(
            ["java", "-cp", f"{classes}:{classpath}", "JavaIceCalciteBlocks", str(out), ",".join(ids)],
            capture_output=True,
            text=True,
            cwd=temporary,
        )
        if result.returncode != 0:
            raise RuntimeError("JavaIceCalciteBlocks failed:\n" + result.stdout[-2000:] + result.stderr[-4000:])
        return json.loads(out.read_text(encoding="utf-8"))


def tag_reader(jar, kind):
    """Expanded members of `kind` (`block` or `item`) tags, memoised."""
    prefix = f"data/minecraft/tags/{kind}/"
    names = sorted(
        n[len(prefix) : -len(".json")] for n in jar.namelist() if n.startswith(prefix) and n.endswith(".json")
    )
    cache = {}

    def expand(tag):
        if tag not in cache:
            members = []
            for value in json.loads(jar.read(f"{prefix}{tag}.json"))["values"]:
                value = value["id"] if isinstance(value, dict) else value
                nested = value.startswith("#")
                for member in expand(strip(value[1:])) if nested else [strip(value)]:
                    if member not in members:
                        members.append(member)
            cache[tag] = members
        return cache[tag]

    return names, expand


def memberships(names, expand, ids):
    return {i: [t for t in names if i in expand(t)] for i in ids}


def extract(server, sounds_path):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVERS[VERSION]:
        raise ValueError(f"not the pinned official Java {VERSION} server artifact")
    sounds_data = sounds_path.read_bytes()
    if hashlib.sha1(sounds_data).hexdigest() != SOUNDS_SHA1:
        raise ValueError(f"not the pinned Java {VERSION} sounds.json asset")
    sounds = json.loads(sounds_data)
    ids = NEW + CALCITE_FORMS
    with zipfile.ZipFile(io.BytesIO(data)) as bundle:
        inner = bundle.read(f"META-INF/versions/{VERSION}/server-{VERSION}.jar")
        blocks = run_harness(bundle, inner, ids + REFERENCES)
    with zipfile.ZipFile(io.BytesIO(inner)) as jar:

        def read(path):
            return strip(json.loads(jar.read(f"data/minecraft/{path}.json")))

        block_names, block_tag = tag_reader(jar, "block")
        item_names, item_tag = tag_reader(jar, "item")
        loot = {i: read(f"loot_table/blocks/{i}") for i in ids}
        sets = sorted({b["sound_set"] for b in blocks.values() if b["sound_set"]})
        sound_sets = {s: read(f"block_sound_set/{s}") for s in sets}
        events = sorted({e for v in sound_sets.values() for e in v.values()})
        subtitles = {e: sounds[e].get("subtitle") for e in events}
        city = read("loot_table/chests/ancient_city")["pools"][0]
        ancient_city = {
            "rolls": city["rolls"],
            "entries": [{"name": e["name"], "weight": e.get("weight", 1)} for e in city["entries"]],
        }
        return {
            "reference": f"Minecraft Java Edition {VERSION}",
            "source": f"https://piston-data.mojang.com/v1/objects/{SERVERS[VERSION]}/server.jar",
            "server_sha1": SERVERS[VERSION],
            "sounds_json_sha1": SOUNDS_SHA1,
            "asset_index": ASSET_INDEX,
            "sources": [
                "tools/JavaIceCalciteBlocks.java after Bootstrap.bootStrap(): Block.defaultDestroyTime, "
                "getExplosionResistance, getFriction, getSpeedFactor, getJumpFactor, defaultMapColor().id; "
                "the default state's requiresCorrectToolForDrops, getSounds (the block_sound_set key), "
                "instrument and the state definition",
                "data/minecraft/loot_table/blocks/*.json and loot_table/chests/ancient_city.json (first pool)",
                "data/minecraft/tags/{block,item}/**/*.json, nested tags expanded",
                "data/minecraft/block_sound_set/*.json",
                "minecraft/sounds.json (asset): each sound set event's subtitle key",
            ],
            "new": NEW,
            "calcite_forms": CALCITE_FORMS,
            "blocks": blocks,
            "loot": loot,
            "block_tags": memberships(block_names, block_tag, ids),
            "item_tags": memberships(item_names, item_tag, ids),
            "tags": {
                "block": {t: block_tag(t) for t in CHANGED_BLOCK_TAGS},
                "item": {t: item_tag(t) for t in CHANGED_ITEM_TAGS},
            },
            "sound_sets": sound_sets,
            "subtitles": subtitles,
            "ancient_city": ancient_city,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path, help="official Java 26.4 server.jar (the bundler)")
    parser.add_argument("sounds", type=Path, help="the 26.4 minecraft/sounds.json asset")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    fixture = extract(args.server, args.sounds)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(fixture, indent=1) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
