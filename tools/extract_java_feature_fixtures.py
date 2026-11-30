#!/usr/bin/env python3
"""Extract Java 26.3's tree, cave and ocean features (v1.0 second gap round R7b).

Reads the pinned official Java 26.3 server artifact and writes, for the
placed features generation 7 places from Java's own data (the lush caves',
dripstone caves' and deep dark's features, the ocean vegetation, bamboo,
vines, pale moss patches, ice spikes, sulfur pools and every tree
selector), everything they reach:

- the placed features (`worldgen/placed_feature`), by name;
- the configured features (`worldgen/feature`), by name, trees included;
- the named block state providers (`worldgen/block_state_provider`);
- the block tags they test (`tags/block`), expanded to block ids;
- each Overworld biome's ordered feature steps, from which the game
  rebuilds Java's feature order (`FeatureSorter`).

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
TAGS = "data/minecraft/tags/block/"

# The placed features this fixture is for, and the configured features
# placed elsewhere in the engine but built from Java's data (trees).
ROOT_PLACED = [
    # Lush caves (vegetal decoration).
    "lush_caves_ceiling_vegetation",
    "cave_vines",
    "lush_caves_clay",
    "lush_caves_vegetation",
    "rooted_azalea_tree",
    "spore_blossom",
    "classic_vines_cave_feature",
    # Dripstone caves (local modifications, underground decoration).
    "large_dripstone",
    "dripstone_cluster",
    "pointed_dripstone",
    # Deep dark (underground decoration).
    "sculk_vein",
    "sculk_patch_deep_dark",
    # Oceans.
    "warm_ocean_vegetation",
    "seagrass_warm",
    "seagrass_normal",
    "seagrass_cold",
    "seagrass_river",
    "seagrass_swamp",
    "seagrass_deep_warm",
    "seagrass_deep",
    "seagrass_deep_cold",
    "kelp_cold",
    "kelp_warm",
    "sea_pickle",
    # Jungles, pale gardens, ice spikes, sulfur caves.
    "bamboo",
    "bamboo_light",
    "bamboo_vegetation",
    "vines",
    "pale_moss_patch",
    "ice_spike",
    "ice_patch",
    "sulfur_pool",
    # R7c: the sulfur caves' spikes (underground decoration).
    "sulfur_spike_cluster",
    "sulfur_spike",
]
ROOT_CONFIGURED = [
    "trees_plains",
    "trees_birch_and_oak_leaf_litter",
    "trees_birch",
    "birch_tall",
    "trees_flower_forest",
    "trees_taiga",
    "trees_grove",
    "trees_jungle",
    "trees_sparse_jungle",
    "bamboo_vegetation",
    "trees_savanna",
    "trees_snowy",
    "trees_windswept_hills",
    "trees_water",
    "trees_badlands",
    "trees_old_growth_pine_taiga",
    "trees_old_growth_spruce_taiga",
    "dark_forest_vegetation",
    "pale_garden_vegetation",
    "meadow_trees",
    "mushroom_island_vegetation",
    "mangrove_vegetation",
    "cherry",
    "cherry_bees_005",
    "swamp_oak",
    "acacia",
    "azalea_tree",
    # R7c: the rest of `TreeGrower`'s trees (saplings), and the dappled
    # forests' selector with its poplars.
    "birch",
    "birch_bees_005",
    "jungle_tree_no_vine",
    "dark_oak",
    "pale_oak_bonemeal",
    "trees_dappled_forest",
    "red_poplar",
    "orange_poplar",
    "yellow_poplar",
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
    """Every string in a JSON value."""
    if isinstance(value, str):
        yield value
    elif isinstance(value, list):
        for v in value:
            yield from strings(v)
    elif isinstance(value, dict):
        for k, v in value.items():
            if k == "tag":
                yield "#" + v if isinstance(v, str) else ""
            yield from strings(v)


def extract(server):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError("not the pinned official Java 26.3 server artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read("META-INF/versions/26.3/server-26.3.jar")
    with zipfile.ZipFile(io.BytesIO(data)) as jar:
        names = set(jar.namelist())

        def read(path):
            return json.loads(jar.read(path))

        def exists(kind, name):
            return f"{PREFIX}{kind}/{name}.json" in names

        placed, configured, providers, tags = {}, {}, {}, {}
        todo = [("placed_feature", n) for n in ROOT_PLACED] + [("feature", n) for n in ROOT_CONFIGURED]
        while todo:
            kind, name = todo.pop()
            table = {"placed_feature": placed, "feature": configured, "block_state_provider": providers}[kind]
            if name in table or not exists(kind, name):
                continue
            value = read(f"{PREFIX}{kind}/{name}.json")
            table[name] = strip(value)
            for s in strings(value):
                if s.startswith("#"):
                    tag = strip(s[1:])
                    if tag not in tags:
                        tags[tag] = None
                    continue
                ref = strip(s)
                for k in ("placed_feature", "feature", "block_state_provider"):
                    if exists(k, ref):
                        todo.append((k, ref))

        def expand(tag, seen):
            path = f"{TAGS}{tag}.json"
            if path not in names or tag in seen:
                return []
            seen.add(tag)
            out = []
            for v in read(path)["values"]:
                v = v["id"] if isinstance(v, dict) else v
                if v.startswith("#"):
                    out += expand(strip(v[1:]), seen)
                else:
                    out.append(strip(v))
            return out

        # Tags the engine also tests (`replaceable_by_trees`, the leaves and
        # logs a tree reads, the corals the coral features place).
        for extra in (
            "replaceable_by_trees",
            "leaves",
            "logs",
            "corals",
            "coral_blocks",
            "wall_corals",
            "base_stone_overworld",
            "features_cannot_replace",
            "sculk_replaceable_world_gen",
            "mangrove_roots_can_grow_through",
            "mangrove_logs_can_grow_through",
            "dirt",
            "sand",
            "air",
            "beneath_bamboo_podzol_replaceable",
            "replaceable_by_mushrooms",
        ):
            tags.setdefault(extra, None)
        tags = {t: sorted(set(expand(t, set()))) for t in sorted(tags)}
        tags["air"] = ["air", "cave_air", "void_air"]

        biome_files = sorted(
            n[len(PREFIX + "biome/") : -len(".json")]
            for n in names
            if n.startswith(PREFIX + "biome/") and n.endswith(".json")
        )
        steps = {}
        for name in biome_files:
            biome = strip(read(f"{PREFIX}biome/{name}.json"))
            features = biome.get("features", [])
            # Overworld biomes place the ores; the Nether and the End don't.
            if len(features) > 6 and "ore_coal_upper" in features[6]:
                steps[name] = features
        return {
            "reference": {
                "version": "26.3",
                "server_sha1": SERVER_SHA1,
                "sources": [
                    "data/minecraft/worldgen/biome/*.json (features)",
                    "data/minecraft/worldgen/placed_feature/*.json",
                    "data/minecraft/worldgen/feature/*.json",
                    "data/minecraft/worldgen/block_state_provider/*.json",
                    "data/minecraft/tags/block/*.json",
                ],
            },
            "steps": steps,
            "placed": placed,
            "configured": configured,
            "providers": providers,
            "tags": tags,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    text = json.dumps(extract(args.server), separators=(",", ":"), sort_keys=True)
    args.output.write_text(text + "\n")


if __name__ == "__main__":
    main()
