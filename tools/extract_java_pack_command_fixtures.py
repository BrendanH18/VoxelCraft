#!/usr/bin/env python3
"""Extract v1.9 Track 7's Java 26.4 pack data: the `dispense_behavior`
registry and each item's `minecraft:dispense_behavior` component, the
`block_sound_set` registry and its `sounds_wooden` tag, every damage type
tag, the new tags the game reads (pathfinding, fluids, sheep dyes, jukebox
containers, retrogen biomes) and `version.json`'s pack formats.

Names and numbers only. The data files come from the official 26.4 client
jar (its `data/minecraft/` tree is the built-in data pack's); the item
components from the 26.4 data generator's reports
(`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
--server --output out`, then `out/reports`).

`--old-sounds` maps the 26.3 `SoundType` names of
`tests/fixtures/java/26.3/sounds.json` to 26.4's sound sets: by name
(`WOOD` is `wood`), else the one set with the same volume, pitch and five
events.

Usage: extract_java_pack_command_fixtures.py client-26.4.jar out/reports \
    --old-sounds tests/fixtures/java/26.3/sounds.json \
    --output tests/fixtures/java/26.4/packs_commands.json
"""

import argparse
import hashlib
import json
import zipfile
from pathlib import Path

CLIENT_SHA1 = "4c2bf9e253762186ec9d85a4583ace96caa2a82e"
DATA = "data/minecraft/"
CUES = ("break", "step", "place", "hit", "fall")
# The tags Track 7 owns (and `is_cave`, which `generated_in_below_zero_retrogen` names).
TAGS = {
    "block": [
        "pathfinding/avoid_in_air",
        "pathfinding/damage_cautious",
        "pathfinding/damaging",
        "pathfinding/drop_down",
        "pathfinding/leaves",
        "pathfinding/open",
        "pathfinding/powder_snow",
        "pathfinding/rails",
        "pathfinding/sticky",
        "jukebox_containers",
    ],
    "item": ["jukebox_containers", "sheep_wool_dyes"],
    "fluid": None,
    "worldgen/biome": ["generated_in_below_zero_retrogen", "is_cave"],
}


def bare(name):
    """Drops `minecraft:`, also after a tag's `#`."""
    if name.startswith("#minecraft:"):
        return "#" + name[len("#minecraft:") :]
    return name[len("minecraft:") :] if name.startswith("minecraft:") else name


def files(jar, folder):
    prefix = DATA + folder + "/"
    out = {}
    for name in sorted(jar.namelist()):
        if name.startswith(prefix) and name.endswith(".json"):
            out[name[len(prefix) : -len(".json")]] = json.loads(jar.read(name))
    return out


def tag_values(tag):
    return [bare(v if isinstance(v, str) else v["id"]) for v in tag["values"]]


def strip(value):
    """Drops `minecraft:` from every string, recursively."""
    if isinstance(value, str):
        return bare(value)
    if isinstance(value, list):
        return [strip(v) for v in value]
    if isinstance(value, dict):
        return {k: strip(v) for k, v in value.items()}
    return value


def sound_set(raw):
    out = {"volume": raw.get("volume", 1.0), "pitch": raw.get("pitch", 1.0)}
    for cue in CUES:
        event = raw.get(f"{cue}_sound")
        if isinstance(event, dict):
            event = event["sound_id"]
        out[cue] = bare(event) if event is not None else None
    return out


def old_names(old_sounds, sets):
    """26.3 `SoundType` name to 26.4 sound set."""
    out = {}
    for name, t in old_sounds["sound_types"].items():
        if name.lower() in sets:
            out[name] = name.lower()
            continue
        same = [
            key
            for key, s in sets.items()
            if all(s[c] == (t[c] or None) for c in CUES)
            and abs(s["volume"] - t["volume"]) < 1e-6
            and abs(s["pitch"] - t["pitch"]) < 1e-6
        ]
        out[name] = same[0] if len(same) == 1 else None
    return out


def extract(client, reports, old_sounds):
    data = client.read_bytes()
    digest = hashlib.sha1(data).hexdigest()
    if digest != CLIENT_SHA1:
        raise ValueError("not the pinned official Java 26.4 client artifact")
    with zipfile.ZipFile(client) as jar:
        version = json.loads(jar.read("version.json"))
        dispense = {k: strip(v) for k, v in files(jar, "dispense_behavior").items()}
        sets = {k: sound_set(v) for k, v in files(jar, "block_sound_set").items()}
        set_tags = {k: tag_values(v) for k, v in files(jar, "tags/block_sound_set").items()}
        damage_tags = {k: tag_values(v) for k, v in files(jar, "tags/damage_type").items()}
        tags = {}
        for kind, wanted in TAGS.items():
            found = {k: tag_values(v) for k, v in files(jar, "tags/" + kind).items()}
            tags[kind] = found if wanted is None else {k: found[k] for k in wanted}
        transformers = sorted(files(jar, "block_transformer"))
    items = {}
    for path in sorted((reports / "minecraft" / "components" / "item").glob("*.json")):
        components = json.loads(path.read_text())["components"]
        behaviour = components.get("minecraft:dispense_behavior")
        if behaviour is not None:
            items[path.stem] = bare(behaviour)
    pack = version["pack_version"]
    return {
        "reference": "Minecraft Java Edition 26.4",
        "client_sha1": digest,
        "sources": [
            "version.json (pack_version)",
            "data/minecraft/dispense_behavior/*.json",
            "data/minecraft/block_sound_set/*.json and tags/block_sound_set/",
            "data/minecraft/tags/damage_type/, tags/fluid/ and the named block, item and biome tags",
            "data/minecraft/block_transformer/ (names)",
            "the data generator's reports/minecraft/components/item/*.json (minecraft:dispense_behavior)",
        ],
        "pack_formats": {
            "data": [pack["data_major"], pack["data_minor"]],
            "resource": [pack["resource_major"], pack["resource_minor"]],
        },
        "dispense_behavior": dispense,
        "item_dispense_behavior": items,
        "block_transformers": transformers,
        "block_sound_sets": sets,
        "block_sound_set_tags": set_tags,
        "sound_type_sets": old_names(old_sounds, sets),
        "damage_type_tags": damage_tags,
        "tags": tags,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", type=Path, help="the official Java 26.4 client.jar")
    parser.add_argument("reports", type=Path, help="the 26.4 data generator's reports folder")
    parser.add_argument("--old-sounds", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    old = json.loads(args.old_sounds.read_text())
    out = extract(args.client, args.reports, old)
    args.output.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
