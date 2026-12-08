#!/usr/bin/env python3
"""Extract the block, entity type and item tags commands, loot conditions
and the game's tag-driven behaviour read from the pinned official Java 26.3
server artifact (`data/minecraft/tags/`). Block tags were added in v1.7
Track 2, so data packs can add to the mining, fire and other block tags,
and biome tags (`worldgen/biome`) in v1.7 Track 5 for `/fillbiome`.

Each tag lists its values as the data files do, without `minecraft:`; a
value starting with `#` is another tag of the same kind.

Usage: extract_java_command_tags.py server.jar --output src/commands/tags.json
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1


def tags(jar, kind):
    root = f"data/minecraft/tags/{kind}/"
    out = {}
    for name in sorted(jar.namelist()):
        if name.startswith(root) and name.endswith(".json"):
            values = json.loads(jar.read(name))["values"]
            ids = [v if isinstance(v, str) else v["id"] for v in values]
            out[name[len(root) : -len(".json")]] = [v.replace("minecraft:", "") for v in ids]
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server_jar", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    data = args.server_jar.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise SystemExit("not the pinned Java 26.3 server jar")
    outer = zipfile.ZipFile(io.BytesIO(data))
    inner = next(n for n in outer.namelist() if n.startswith("META-INF/versions/") and n.endswith(".jar"))
    jar = zipfile.ZipFile(io.BytesIO(outer.read(inner)))
    lines = []
    for kind in ("block", "entity_type", "item", "worldgen/biome"):
        rows = [f"  {json.dumps(t)}: {json.dumps(v)}" for t, v in tags(jar, kind).items()]
        lines.append(f" {json.dumps(kind)}: {{\n" + ",\n".join(rows) + "\n }")
    args.output.write_text("{\n" + ",\n".join(lines) + "\n}\n")


if __name__ == "__main__":
    main()
