#!/usr/bin/env python3
"""Extract the Nether biomes' mob spawn costs from the pinned Java 26.3 artifact.

No engine source or existing fixtures are consulted.
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1


def extract(data):
    def read(name):
        return json.loads(data.read("data/minecraft/" + name + ".json"))

    costs = {}
    for biome in ("nether_wastes", "soul_sand_valley", "crimson_forest", "warped_forest", "basalt_deltas"):
        costs[biome] = read("worldgen/biome/" + biome)["attributes"]["minecraft:gameplay/natural_mob_spawns"][
            "argument"
        ].get("spawn_costs", {})
    return {
        "reference": "Java 26.3",
        "server_sha1": SERVER_SHA1,
        "spawn_costs": costs,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    outer = args.server.read_bytes()
    assert hashlib.sha1(outer).hexdigest() == SERVER_SHA1, "not the pinned server"
    with zipfile.ZipFile(io.BytesIO(outer)) as bundler:
        inner = bundler.read("META-INF/versions/26.3/server-26.3.jar")
    with zipfile.ZipFile(io.BytesIO(inner)) as data:
        result = extract(data)
    args.output.write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
