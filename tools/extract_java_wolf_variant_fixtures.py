#!/usr/bin/env python3
"""Extract v1.5 Track 1's wolf coat facts from the pinned official Java 26.3 server jar.

Covers every `data/minecraft/wolf_variant/*.json` (its adult and baby
texture names and its spawn conditions), the biome tags those conditions
name, expanded, and the criteria of `husbandry/whole_pack`. No VoxelCraft
source or existing fixture is consulted.
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1

VARIANTS = "data/minecraft/wolf_variant/"
ADVANCEMENT = "data/minecraft/advancement/husbandry/whole_pack.json"


def strip(name):
    if not name.startswith("minecraft:"):
        raise ValueError(f"not a minecraft id: {name}")
    return name[len("minecraft:") :]


def textures(assets):
    if set(assets) != {"wild", "tame", "angry"}:
        raise ValueError(f"unexpected wolf assets: {sorted(assets)}")
    prefix = "entity/wolf/"
    out = {}
    for key, value in assets.items():
        path = strip(value)
        if not path.startswith(prefix):
            raise ValueError(f"unexpected wolf texture: {value}")
        out[key] = path[len(prefix) :]
    return out


def condition(entry):
    if set(entry) - {"condition", "priority"}:
        raise ValueError(f"unexpected spawn condition: {entry}")
    out = {"priority": entry["priority"]}
    if "condition" in entry:
        c = entry["condition"]
        if c.get("type") != "minecraft:biome" or set(c) != {"type", "biomes"}:
            raise ValueError(f"unexpected spawn condition: {c}")
        biomes = c["biomes"]
        if not isinstance(biomes, str):
            raise ValueError(f"unexpected biome list: {biomes}")
        if biomes.startswith("#"):
            out["biome_tag"] = strip(biomes[1:])
        else:
            out["biome"] = strip(biomes)
    return out


def extract(server):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError("server jar is not the selected official Java 26.3 artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read("META-INF/versions/26.3/server-26.3.jar")
    with zipfile.ZipFile(io.BytesIO(data)) as jar:

        def read(path):
            return json.loads(jar.read(path))

        variants = {}
        tags = {}
        for path in sorted(n for n in jar.namelist() if n.startswith(VARIANTS) and n.endswith(".json")):
            name = path[len(VARIANTS) : -len(".json")]
            v = read(path)
            if set(v) != {"assets", "baby_assets", "spawn_conditions"}:
                raise ValueError(f"unexpected wolf variant fields in {name}: {sorted(v)}")
            conditions = [condition(c) for c in v["spawn_conditions"]]
            variants[name] = {
                "assets": textures(v["assets"]),
                "baby_assets": textures(v["baby_assets"]),
                "spawn_conditions": conditions,
            }
            for c in conditions:
                if "biome_tag" in c:
                    tag = read(f"data/minecraft/tags/worldgen/biome/{c['biome_tag']}.json")
                    values = tag["values"]
                    if any(not isinstance(b, str) or b.startswith("#") for b in values):
                        raise ValueError(f"nested biome tag {c['biome_tag']}")
                    tags[c["biome_tag"]] = sorted(strip(b) for b in values)
        criteria = {}
        for key, c in read(ADVANCEMENT)["criteria"].items():
            if c["trigger"] != "minecraft:tame_animal":
                raise ValueError(f"unexpected trigger: {c['trigger']}")
            components = c["conditions"]["entity"]["predicate"]["minecraft:components"]
            criteria[strip(key)] = strip(components["minecraft:wolf/variant"])
    return {
        "reference": "Minecraft Java Edition 26.3",
        "server_sha1": SERVER_SHA1,
        "sources": [
            "data/minecraft/wolf_variant/*.json",
            "data/minecraft/tags/worldgen/biome/*.json",
            ADVANCEMENT,
        ],
        "variants": variants,
        "biome_tags": tags,
        "whole_pack": criteria,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        fixture = extract(args.server)
    except (OSError, ValueError, KeyError, zipfile.BadZipFile) as error:
        parser.error(str(error))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(fixture, indent=2, sort_keys=True) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
