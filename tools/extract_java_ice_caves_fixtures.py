#!/usr/bin/env python3
"""Extract Java 26.4's ice caves and its other world generation changes (v1.9 Track 5).

Reads the pinned official Java 26.4 server artifact and the 26.4 data
generator's `biome_parameters` report, and writes what generation 11 follows:

- the `ice_caves` biome: temperature, downfall, carvers, ordered feature
  steps, spawn lists and visual and audio attributes;
- its multi-noise parameters, with the dripstone and sulfur caves' (whose
  humidity 26.4 narrowed to -1..0.7);
- the `ice_cave_gradient` noise and the `ice_cave_bands` and
  `biome_surface/ice_caves` material rules;
- the ice caves' placed and configured features (the 21 `ice_cave_ore_*`
  placements, `ice_crevasse`, `large_icicle`, `icicle_cluster`,
  `ice_crystals`, `snow_layers`) with every block state provider and block
  tag they reach, expanded to block ids;
- the 26.4 forms of features 26.4 changed that generation 11 places
  differently: `large_dripstone` (now `large_speleothem`), the warm ocean
  vegetation's corals and the brown and red mushroom patches (their
  `below_heightmap` light rule), each with its configured feature inline;
- the biome tags 26.4 added or changed, expanded to biome ids;
- Adventuring Time (`advancement/adventure/adventuring_time.json`), whose
  26.4 form adds the ice caves.

Facts only: no Mojang template, texture or code is copied.

    java -DbundlerMainClass=net.minecraft.data.Main -jar server-26.4.jar --reports --output gen-26.4
    python3 tools/extract_java_ice_caves_fixtures.py server-26.4.jar gen-26.4/reports \\
        --output tests/fixtures/java/26.4/ice_caves.json
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

SERVER_SHA1 = "61082a6d523bb729ae1e775a0c3c74bdee576c27"
VERSION = "26.4"
PREFIX = "data/minecraft/worldgen/"
TAGS = "data/minecraft/tags/block/"
BIOME_TAGS = "data/minecraft/tags/worldgen/biome/"

ICE_CAVES_PLACED = [
    "large_icicle",
    "ice_cave_ore_coal_upper",
    "ice_cave_ore_coal_lower",
    "ice_cave_ore_iron_upper",
    "ice_cave_ore_iron_middle",
    "ice_cave_ore_iron_small",
    "ice_cave_ore_gold",
    "ice_cave_ore_gold_lower",
    "ice_cave_ore_redstone",
    "ice_cave_ore_redstone_lower",
    "ice_cave_ore_diamond",
    "ice_cave_ore_diamond_medium",
    "ice_cave_ore_diamond_large",
    "ice_cave_ore_diamond_buried",
    "ice_cave_ore_lapis",
    "ice_cave_ore_lapis_buried",
    "ice_cave_ore_copper",
    "ice_cave_ore_gravel",
    "ice_cave_ore_diorite_upper",
    "ice_cave_ore_diorite_lower",
    "ice_cave_ore_andesite_upper",
    "ice_cave_ore_andesite_lower",
    "snow_layers",
    "ice_crystals",
    "icicle_cluster",
    "ice_crevasse",
]
# Changed in 26.4 in a way generation 11 places differently (26.3's forms
# stay in ../26.3/features.json and ../26.3/vegetation.json).
CHANGED_PLACED = [
    "large_dripstone",
    "warm_ocean_vegetation",
    "brown_mushroom_normal",
    "brown_mushroom_taiga",
    "brown_mushroom_old_growth",
    "brown_mushroom_swamp",
    "brown_mushroom_dappled_forest",
    "red_mushroom_normal",
    "red_mushroom_taiga",
    "red_mushroom_old_growth",
    "red_mushroom_swamp",
]
EXTRA_TAGS = ["blocks_fluid_flow", "base_stone_overworld", "overrides_mushroom_light_requirement"]
CHANGED_BIOME_TAGS = [
    "is_overworld",
    "is_cave",
    "spawns_cold_variant_farm_animals",
    "spawns_cold_variant_frogs",
    "spawns_snow_foxes",
    "spawns_white_rabbits",
    "stronghold_biased_to",
    "has_structure/mineshaft",
    "has_structure/ruined_portal_standard",
    "has_structure/trial_chambers",
    "spawns_cold_variants_underground",
    "generated_in_below_zero_retrogen",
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


def strings(value):
    """Every string in a JSON value (a `tag` key's value as `#tag`)."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, list):
        for v in value:
            yield from strings(v)
    elif isinstance(value, dict):
        for k, v in value.items():
            if k == "tag" and isinstance(v, str):
                yield "#" + v
            yield from strings(v)


def extract(server, reports):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError("not the pinned official Java 26.4 server artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read(f"META-INF/versions/{VERSION}/server-{VERSION}.jar")
    parameters = json.loads((reports / "biome_parameters" / "minecraft" / "overworld.json").read_text())
    with zipfile.ZipFile(io.BytesIO(data)) as jar:
        names = set(jar.namelist())

        def read(path):
            return json.loads(jar.read(path))

        def exists(kind, name):
            return f"{PREFIX}{kind}/{name}.json" in names

        placed, configured, providers, tags = {}, {}, {}, {}

        def walk(roots):
            todo = list(roots)
            while todo:
                kind, name = todo.pop()
                table = {"placed_feature": placed, "feature": configured, "block_state_provider": providers}[kind]
                if name in table or not exists(kind, name):
                    continue
                value = read(f"{PREFIX}{kind}/{name}.json")
                table[name] = strip(value)
                for s in strings(value):
                    if s.startswith("#"):
                        tags.setdefault(strip(s[1:]), None)
                        continue
                    ref = strip(s)
                    for k in ("placed_feature", "feature", "block_state_provider"):
                        if exists(k, ref):
                            todo.append((k, ref))

        walk([("placed_feature", n) for n in ICE_CAVES_PLACED])

        # The changed placements, each with its configured feature inline
        # (26.3's of the same name stay the earlier generations').
        changed = {}
        for name in CHANGED_PLACED:
            p = strip(read(f"{PREFIX}placed_feature/{name}.json"))
            if isinstance(p["feature"], str):
                p["feature"] = strip(read(f"{PREFIX}feature/{p['feature']}.json"))
            for s in strings(p):
                if s.startswith("#"):
                    tags.setdefault(strip(s[1:]), None)
            changed[name] = p

        def expand(tag, seen):
            path = f"{TAGS}{tag}.json"
            if path not in names or tag in seen:
                return []
            seen.add(tag)
            out = []
            for v in read(path)["values"]:
                v = v["id"] if isinstance(v, dict) else v
                out += expand(strip(v[1:]), seen) if v.startswith("#") else [strip(v)]
            return out

        for extra in EXTRA_TAGS:
            tags.setdefault(extra, None)
        tags = {t: sorted(set(expand(t, set()))) for t in sorted(tags)}

        def expand_biomes(tag, seen):
            path = f"{BIOME_TAGS}{tag}.json"
            if tag in seen:
                return []
            seen.add(tag)
            out = []
            for v in read(path)["values"]:
                v = v["id"] if isinstance(v, dict) else v
                out += expand_biomes(strip(v[1:]), seen) if v.startswith("#") else [strip(v)]
            return out

        biome_tags = {t: sorted(set(expand_biomes(t, set()))) for t in CHANGED_BIOME_TAGS}

        biome = strip(read(f"{PREFIX}biome/ice_caves.json"))
        bands = strip(read(f"{PREFIX}material_rule/overworld/ice_cave_bands.json"))
        surface = strip(read(f"{PREFIX}material_rule/overworld/biome_surface/ice_caves.json"))
        noise = read(f"{PREFIX}noise/ice_cave_gradient.json")
        steps = {"ice_caves": biome["features"]}
        adventuring = read("data/minecraft/advancement/adventure/adventuring_time.json")
        return {
            "reference": {
                "version": VERSION,
                "server_sha1": SERVER_SHA1,
                "sources": [
                    "data/minecraft/worldgen/biome/ice_caves.json",
                    "reports/biome_parameters/minecraft/overworld.json (data generator)",
                    "data/minecraft/worldgen/noise/ice_cave_gradient.json",
                    "data/minecraft/worldgen/material_rule/overworld/ice_cave_bands.json",
                    "data/minecraft/worldgen/material_rule/overworld/biome_surface/ice_caves.json",
                    "data/minecraft/worldgen/placed_feature/*.json",
                    "data/minecraft/worldgen/feature/*.json",
                    "data/minecraft/worldgen/block_state_provider/*.json",
                    "data/minecraft/tags/block/*.json",
                    "data/minecraft/tags/worldgen/biome/*.json",
                    "data/minecraft/advancement/adventure/adventuring_time.json",
                ],
            },
            "biome": {
                "temperature": biome["temperature"],
                "downfall": biome["downfall"],
                "has_precipitation": biome["has_precipitation"],
                "carvers": biome["carvers"],
                "effects": biome["effects"],
                "attributes": biome["attributes"],
            },
            "biome_parameters": {
                strip(e["biome"]): e["parameters"]
                for e in parameters["biomes"]
                if strip(e["biome"]) in ("ice_caves", "dripstone_caves", "sulfur_caves", "lush_caves")
            },
            "noise": {"ice_cave_gradient": noise},
            "ice_cave_bands": [
                {
                    "block": r["then_run"]["result_state"],
                    "min": r["if_true"]["min_threshold"],
                    "max": r["if_true"]["max_threshold"],
                    "noise": r["if_true"]["noise"],
                }
                for r in bands["sequence"]
            ],
            "biome_surface": surface,
            "steps": steps,
            "placed": placed,
            "configured": configured,
            "providers": providers,
            "tags": tags,
            "changed": changed,
            "biome_tags": biome_tags,
            "adventuring_time": {
                "criteria": adventuring["criteria"],
                "requirements": adventuring["requirements"],
            },
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("server", type=Path, help="the official Java 26.4 server.jar")
    parser.add_argument("reports", type=Path, help="the 26.4 data generator's reports folder")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    text = json.dumps(extract(args.server, args.reports), separators=(",", ":"), sort_keys=True)
    args.output.write_text(text + "\n")


if __name__ == "__main__":
    main()
