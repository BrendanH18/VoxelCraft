#!/usr/bin/env python3
"""Extract the built-in loot tables a data pack's `loot_table` entry (or
`/loot ... loot <id>`) may name, from the pinned official Java 26.3 server
artifact (`data/minecraft/loot_table/`): the block, entity, gameplay,
shearing, harvest, carve, till, charged creeper and brush tables, with the
built-in predicates they reference (`data/minecraft/predicate/`). v1.8
Track 1 added it, so a pack table can reference them.

The chest, archaeology, pot, spawner, dispenser and equipment tables the
game rolls itself are in `src/world/loot_tables.json` and are left out
here.

One line a table or predicate, keyed by its id without `minecraft:`, the
JSON as the jar has it without whitespace.

Usage: extract_java_loot_tables.py server.jar --output src/loot_data/builtin_loot.json
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1

FOLDERS = ("blocks", "entities", "gameplay", "shearing", "harvest", "carve", "till", "charged_creeper", "brush")
TABLES = "data/minecraft/loot_table/"
PREDICATES = "data/minecraft/predicate/"


def files(jar, root, keep):
    out = {}
    for name in sorted(jar.namelist()):
        if not (name.startswith(root) and name.endswith(".json")):
            continue
        key = name[len(root) : -len(".json")]
        if keep(key):
            out[key] = json.loads(jar.read(name))
    return out


def section(name, found):
    rows = [f"  {json.dumps(k)}: {json.dumps(v, separators=(',', ':'))}" for k, v in found.items()]
    return f' "{name}": {{\n' + ",\n".join(rows) + "\n }"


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
    tables = files(jar, TABLES, lambda key: key.split("/")[0] in FOLDERS)
    predicates = files(jar, PREDICATES, lambda key: True)
    header = [
        ' "reference": "Minecraft Java Edition 26.3",',
        f' "server_sha1": "{SERVER_SHA1}",',
        f' "sources": "data/minecraft/loot_table/ ({len(tables)} tables), data/minecraft/predicate/ ({len(predicates)})",',
    ]
    body = section("predicates", predicates) + ",\n" + section("tables", tables)
    args.output.write_text("{\n" + "\n".join(header) + "\n" + body + "\n}\n")


if __name__ == "__main__":
    main()
