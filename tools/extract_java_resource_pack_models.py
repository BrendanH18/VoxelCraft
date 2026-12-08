#!/usr/bin/env python3
"""v1.7 Track 3 (DEF-05, resource pack models): Java 26.3's own
blockstates, block and item models and item model definitions, the
built-in pack a resource pack's `blockstates/`, `models/` and `items/`
files are resolved against.

A pack that ships only `models/block/stone.json` reshapes stone because
Java's own `blockstates/stone.json` names that model; a pack model whose
parent is `minecraft:block/cube_all` takes that model's elements. So the
game needs Java's files to resolve a pack's, though it draws its own
blocks from its own tables when no pack is selected.

Reads the pinned official client jar and writes
`tests/fixtures/java/26.3/resource_pack_models.json.zlib`: minified JSON,
zlib-compressed (2.3 MB of JSON in 157 KB, since the game embeds it), with
`blockstates` (by block id), `models` (by path under `models/`, such as
`block/stone` or `item/generated`) and `items` (by item id), each the
jar's JSON unchanged. Only JSON is read; no texture is opened or kept.

Usage: extract_java_resource_pack_models.py CLIENT_JAR --output FIXTURE
"""

import argparse
import hashlib
import json
import zipfile
import zlib
from pathlib import Path

CLIENT_SHA1 = "e877b6a07acd633fb3bb475002175cec036e7b87"


def files(jar, folder):
    prefix = f"assets/minecraft/{folder}/"
    out = {}
    for name in sorted(jar.namelist()):
        if name.startswith(prefix) and name.endswith(".json"):
            out[name[len(prefix) : -len(".json")]] = json.loads(jar.read(name))
    return out


def extract(client):
    data = client.read_bytes()
    if hashlib.sha1(data).hexdigest() != CLIENT_SHA1:
        raise ValueError("not the pinned official Java 26.3 client artifact")
    with zipfile.ZipFile(client) as jar:
        return {
            "reference": "Minecraft Java Edition 26.3",
            "client_sha1": CLIENT_SHA1,
            "source": "assets/minecraft/blockstates, models and items (*.json)",
            "blockstates": files(jar, "blockstates"),
            "models": files(jar, "models"),
            "items": files(jar, "items"),
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", type=Path, help="official Java 26.3 client.jar")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    out = json.dumps(extract(args.client), separators=(",", ":"), sort_keys=False)
    args.output.write_bytes(zlib.compress(out.encode(), 9))


if __name__ == "__main__":
    main()
