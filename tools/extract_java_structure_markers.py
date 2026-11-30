#!/usr/bin/env python3
"""Print the structure-template facts R8 (2026-11-29) read from Java 26.3.

Reads the `.nbt` structure templates under a directory extracted from the
verified 26.3 server jar (`data/minecraft/structure/...`):

- `markers DIR`: each template's size, its `chest` and `drowned` data
  markers (structure blocks in DATA mode) and its containers, in template
  order (`underwater_ruin` and `igloo`, for the ocean ruins' chest seeds and
  drowned counts and the igloo's chest seed draws).
- `village DIR`: each village template's door and bed blocks and its
  entities (armor stands with their equipment and yaw), as JSON; the bed
  lines of `src/world/village/java_beds.txt` come from it.

Never reads VoxelCraft source; nothing decompiled or copied is written.
Runs on Python 3.9.
"""

import argparse
import gzip
import json
import os
import struct


def read(f, tag):
    if tag == 1:
        return struct.unpack(">b", f.read(1))[0]
    if tag == 2:
        return struct.unpack(">h", f.read(2))[0]
    if tag == 3:
        return struct.unpack(">i", f.read(4))[0]
    if tag == 4:
        return struct.unpack(">q", f.read(8))[0]
    if tag == 5:
        return struct.unpack(">f", f.read(4))[0]
    if tag == 6:
        return struct.unpack(">d", f.read(8))[0]
    if tag == 7:
        return f.read(read(f, 3))
    if tag == 8:
        return f.read(struct.unpack(">H", f.read(2))[0]).decode()
    if tag == 9:
        inner = read(f, 1)
        return [read(f, inner) for _ in range(read(f, 3))]
    if tag == 10:
        out = {}
        while True:
            inner = read(f, 1)
            if inner == 0:
                return out
            name = read(f, 8)
            out[name] = read(f, inner)
    if tag == 11:
        return [read(f, 3) for _ in range(read(f, 3))]
    if tag == 12:
        return [read(f, 4) for _ in range(read(f, 3))]
    raise ValueError(f"tag {tag}")


def load(path):
    with gzip.open(path) as f:
        tag = read(f, 1)
        read(f, 8)
        return read(f, tag)


def block_names(template):
    palette = template["palette"] if "palette" in template else template["palettes"][0]
    for block in template["blocks"]:
        entry = palette[block["state"]]
        yield block, entry.get("Name") or entry.get("id")


def markers(root):
    for name in sorted(os.listdir(root)):
        if not name.endswith(".nbt"):
            continue
        template = load(os.path.join(root, name))
        found = []
        for block, block_name in block_names(template):
            nbt = block.get("nbt")
            if nbt is None:
                continue
            if block_name == "minecraft:structure_block":
                found.append((block["pos"], nbt.get("metadata")))
            elif block_name in ("minecraft:chest", "minecraft:barrel", "minecraft:trapped_chest"):
                found.append((block["pos"], block_name))
        print(name, template["size"], found)


def village(root):
    out = {}
    for folder, _, files in os.walk(root):
        for name in sorted(files):
            if not name.endswith(".nbt"):
                continue
            path = os.path.join(folder, name)
            template = load(path)
            doors, beds = set(), set()
            for _, block_name in block_names(template):
                if block_name.endswith("_door"):
                    doors.add(block_name.split(":")[1])
                if block_name.endswith("_bed"):
                    beds.add(block_name.split(":")[1])
            entities = []
            for entity in template.get("entities", []):
                nbt = entity.get("nbt", {})
                kind = nbt.get("id", "")
                if kind and "villager" not in kind:
                    yaw = (nbt.get("Rotation") or [None])[0]
                    equipment = str(nbt.get("equipment"))
                    entities.append({"id": kind, "pos": entity.get("pos"), "yaw": yaw, "equipment": equipment})
            key = os.path.relpath(path, os.path.dirname(root))[: -len(".nbt")]
            if doors or beds or entities:
                out[key] = {"doors": sorted(doors), "beds": sorted(beds), "entities": entities}
    print(json.dumps(out, indent=1, sort_keys=True))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("markers", "village"))
    parser.add_argument("dir", help="an extracted data/minecraft/structure/<name> directory")
    args = parser.parse_args()
    (markers if args.mode == "markers" else village)(args.dir)


if __name__ == "__main__":
    main()
