#!/usr/bin/env python3
"""Extract Java 26.3's Overworld surface plant patches (v1.0 second gap round R7).

Reads the pinned official Java 26.3 server artifact and writes, for every
placed feature in an Overworld biome's `vegetal_decoration` step whose
configured feature is a `simple_block` or a `block_column` placed by the
shared patch placement (a count or rarity, `in_square`, a heightmap, the
biome filter, a count of tries, a trapezoid or constant `offset` and a
`block_predicate_filter`), or a `simple_random_selector` of such patches
(the forests' tall flowers):

- the placement modifiers, as Java lists them;
- the configured feature (its block or column provider);
- the biomes that list it;

and each Overworld biome's ordered `vegetal_decoration` list, from which
the game rebuilds Java's feature order (`FeatureSorter`).

Facts only: no Mojang template or texture is copied.
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1

PREFIX = "data/minecraft/worldgen/"
VEGETAL_DECORATION = 9
PATCH_FEATURES = ("simple_block", "block_column")


def strip(value):
    """`minecraft:` ids without the namespace, recursively."""
    if isinstance(value, str):
        return value[len("minecraft:") :] if value.startswith("minecraft:") else value
    if isinstance(value, list):
        return [strip(v) for v in value]
    if isinstance(value, dict):
        return {k: strip(v) for k, v in value.items()}
    return value


def extract(server):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError("not the pinned official Java 26.3 server artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read("META-INF/versions/26.3/server-26.3.jar")
    with zipfile.ZipFile(io.BytesIO(data)) as jar:

        def read(path):
            return strip(json.loads(jar.read(PREFIX + path)))

        biome_files = sorted(
            n[len(PREFIX + "biome/") : -len(".json")]
            for n in jar.namelist()
            if n.startswith(PREFIX + "biome/") and n.endswith(".json")
        )
        orders = {}
        for name in biome_files:
            biome = read(f"biome/{name}.json")
            steps = biome.get("features", [])
            # Overworld biomes place the ores; the Nether and the End don't.
            if len(steps) <= VEGETAL_DECORATION or "ore_coal_upper" not in steps[6]:
                continue
            orders[name] = steps[VEGETAL_DECORATION]
        patches = {}
        for name in sorted({f for order in orders.values() for f in order}):
            placed = read(f"placed_feature/{name}.json")
            feature = placed["feature"]
            if isinstance(feature, str):
                feature = read(f"feature/{feature}.json")
            types = [p["type"] for p in placed["placement"]]
            # A `simple_random_selector` of patches (the forests' tall
            # flowers) counts too: each choice is a placed patch of its own.
            choices = feature.get("features", []) if feature["type"] == "simple_random_selector" else []
            selector = bool(choices) and all(
                isinstance(c, dict) and isinstance(c.get("feature"), dict) and c["feature"]["type"] in PATCH_FEATURES
                for c in choices
            )
            if not selector and (feature["type"] not in PATCH_FEATURES or "offset" not in types):
                continue
            for f in [c["feature"] for c in choices] if selector else [feature]:
                # Named providers live in the `block_state_provider` registry.
                if isinstance(f.get("to_place"), str):
                    f["to_place"] = read(f"block_state_provider/{f['to_place']}.json")
                for layer in f.get("layers", []):
                    if isinstance(layer["provider"], str):
                        layer["provider"] = read(f"block_state_provider/{layer['provider']}.json")
            patches[name] = {
                "placement": placed["placement"],
                "feature": feature,
                "biomes": sorted(b for b, order in orders.items() if name in order),
            }
        return {
            "reference": {
                "version": "26.3",
                "server_sha1": SERVER_SHA1,
                "sources": [
                    "data/minecraft/worldgen/biome/*.json (vegetal_decoration, step 9)",
                    "data/minecraft/worldgen/placed_feature/<patch>.json",
                    "data/minecraft/worldgen/feature/<patch's feature>.json",
                ],
            },
            "vegetal_decoration": orders,
            "patches": patches,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(extract(args.server), indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
