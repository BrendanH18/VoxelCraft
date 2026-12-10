#!/usr/bin/env python3
"""Extract the facts v1.10 Track 8's world generation follows from Java 26.4.

Reads the pinned official Java 26.4 server artifact and writes:

- `nether_fossils`: each `nether_fossils/fossil_<n>` template's size and
  bone count (Java's `NetherFossilPieces.FOSSILS`);
- `ancient_city_skulls`: every skull in the `ancient_city/*` templates, by
  template, with its position, block and rotation;
- `abandoned_camps`: the `abandoned_camp` structure set, and per template
  its size, the containers, campfires, lanterns and straw bed halves it
  holds, the tree pools its connectors name (with counts), and its
  cushions' colours in the template's entity order; the tent and camp
  pools' elements and weights and the tree pools' features;
- `outpost`: the sizes of `pillager_outpost/base_plate` and the
  watchtowers;
- `features`: the 26.4 placed and configured forms of the cactus, lily
  pad, forest rock and fallen tree features, and the block and fluid tags
  they test.

Facts only (names, sizes, counts and positions): no Mojang template,
texture or code is copied.

    python3 tools/extract_java_worldgen_leftover_fixtures.py server-26.4.jar \\
        --output tests/fixtures/java/26.4/worldgen_leftovers.json
"""

import argparse
import collections
import gzip
import hashlib
import io
import json
import zipfile
from pathlib import Path

from compare_java_structure_templates import Reader

SERVER_SHA1 = "61082a6d523bb729ae1e775a0c3c74bdee576c27"
VERSION = "26.4"
STRUCTURES = "data/minecraft/structure/"
WORLDGEN = "data/minecraft/worldgen/"
TAGS = "data/minecraft/tags/"

PLACED = [
    "patch_cactus_desert",
    "patch_cactus_decorated",
    "patch_waterlily",
    "forest_rock",
    "fallen_oak_tree",
    "fallen_birch_tree",
    "fallen_super_birch_tree",
    "fallen_spruce_tree",
    "fallen_jungle_tree",
]
CONFIGURED = ["cactus", "waterlily", "forest_rock", "fallen_oak_tree"]
BLOCK_TAGS = [
    "supports_lily_pad",
    "supports_cactus",
    "sand",
    "forest_rock_can_place_on",
    "substrate_overworld",
    "dirt",
    "mud",
    "moss_blocks",
    "grass_blocks",
    "base_stone_overworld",
]
FLUID_TAGS = ["supports_lily_pad"]
KEPT = ("chest", "barrel", "campfire", "lantern", "straw_bed")


def name_of(state):
    return state.get("id", state.get("Name", "")).removeprefix("minecraft:")


def props_of(state):
    return state.get("properties", state.get("Properties", {}))


def template_facts(nbt):
    palette = nbt.get("palette") or (nbt.get("palettes") or [[]])[0]
    counts = collections.Counter()
    trees = collections.Counter()
    skulls = []
    for b in nbt.get("blocks", []):
        state = palette[b["state"]]
        name = name_of(state)
        if name.endswith(("_skull", "_head")) and name != "piston_head":
            skulls.append({"pos": b["pos"], "block": name, "rotation": int(props_of(state).get("rotation", -1))})
        if name == "jigsaw":
            pool = b.get("nbt", {}).get("pool", "").removeprefix("minecraft:")
            if pool.startswith("abandoned_camp/trees/"):
                trees[pool.removeprefix("abandoned_camp/trees/")] += 1
        elif name not in ("air", "structure_void") and any(k in name for k in KEPT):
            counts[name] += 1
    cushions = [
        e.get("nbt", {}).get("color", "white")
        for e in nbt.get("entities", [])
        if e.get("nbt", {}).get("id") == "minecraft:cushion"
    ]
    bones = sum(1 for b in nbt.get("blocks", []) if name_of(palette[b["state"]]) == "bone_block")
    return {
        "size": nbt.get("size", []),
        "counts": dict(sorted(counts.items())),
        "trees": dict(sorted(trees.items())),
        "cushions": cushions,
        "skulls": skulls,
        "bones": bones,
    }


def read_jar(server):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError(f"{server}: not the pinned official {VERSION} server artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read(f"META-INF/versions/{VERSION}/server-{VERSION}.jar")
    return zipfile.ZipFile(io.BytesIO(data))


def extract(server):
    jar = read_jar(server)

    def js(path):
        return json.loads(jar.read(path))

    def template(name):
        raw = gzip.decompress(jar.read(f"{STRUCTURES}{name}.nbt"))
        return template_facts(Reader(raw).root())

    names = sorted(
        n[len(STRUCTURES) : -len(".nbt")] for n in jar.namelist() if n.startswith(STRUCTURES) and n.endswith(".nbt")
    )
    fossils = {}
    for n in names:
        if n.startswith("nether_fossils/"):
            t = template(n)
            fossils[n] = {"size": t["size"], "bones": t["bones"]}
    skulls = {}
    for n in names:
        if n.startswith("ancient_city/"):
            t = template(n)
            if t["skulls"]:
                skulls[n] = {"size": t["size"], "skulls": t["skulls"]}
    camps = {}
    for n in names:
        if n.startswith("abandoned_camp/"):
            t = template(n)
            del t["skulls"], t["bones"]
            camps[n] = t
    pools = {}
    for n in sorted(jar.namelist()):
        prefix = f"{WORLDGEN}template_pool/abandoned_camp/"
        if n.startswith(prefix) and n.endswith(".json"):
            d = js(n)
            elements = []
            for e in d["elements"]:
                el = e["element"]
                loc = el.get("location", el.get("feature", el.get("element_type", "")))
                elements.append([loc.removeprefix("minecraft:"), e["weight"]])
            pools[n[len(f"{WORLDGEN}template_pool/") : -len(".json")]] = {
                "fallback": d.get("fallback", "").removeprefix("minecraft:"),
                "elements": elements,
            }
    structure_set = js(f"{WORLDGEN}structure_set/abandoned_camp.json")
    structures = {}
    for entry in structure_set["structures"]:
        s = entry["structure"].removeprefix("minecraft:")
        structures[s] = js(f"{WORLDGEN}structure/{s}.json")
    outpost = {
        n: template(n)["size"]
        for n in names
        if n.startswith("pillager_outpost/") and ("base_plate" in n or "watchtower" in n)
    }

    def tag(kind, t):
        return [v.removeprefix("minecraft:") for v in js(f"{TAGS}{kind}/{t}.json")["values"]]

    features = {
        "placed": {p: js(f"{WORLDGEN}placed_feature/{p}.json") for p in PLACED},
        "configured": {c: js(f"{WORLDGEN}feature/{c}.json") for c in CONFIGURED},
        "block_tags": {t: tag("block", t) for t in BLOCK_TAGS},
        "fluid_tags": {t: tag("fluid", t) for t in FLUID_TAGS},
    }
    return {
        "version": VERSION,
        "server_sha1": SERVER_SHA1,
        "nether_fossils": fossils,
        "ancient_city_skulls": skulls,
        "abandoned_camps": {
            "structure_set": structure_set,
            "structures": structures,
            "pools": pools,
            "templates": camps,
        },
        "outpost": outpost,
        "features": features,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("server", type=Path, help="the official Java 26.4 server jar")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    out = extract(args.server)
    args.output.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
