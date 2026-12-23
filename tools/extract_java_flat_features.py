#!/usr/bin/env python3
"""Extract the features Java 26.4.1 decorates flat worlds with (v1.14 Track 14).

A Superflat world with `features` runs every feature its biome lists but
those of two steps (`FlatLevelGeneratorSettings.adjustGenerationSettings`),
and with `lakes` two lava lakes. Worlds of noise place some of them from
code of the game's own, so the older fixtures (`26.3/features.json`,
`26.4/ice_caves.json`) lack them. This reads the server jar's data and
writes what those lack:

- `steps`: every Overworld biome's features by step, The Void's too;
- the placed and configured features they reach, by name;
- the named block state providers and the block tags those use;
- `changed`: configured features an older fixture has as an older release's.
  Worlds of noise keep those, so the game reads these for flat worlds only.

Nothing else an older fixture names may differ from it: the tool stops if it
does, as the game merges the files by name.

Facts only: no Mojang template or texture is copied.
"""

import argparse
import json
import sys
from pathlib import Path

from extract_java_feature_fixtures import strip, strings

# `GenerationStep.Decoration`: the steps a flat world leaves to its
# structures (`UNDERGROUND_STRUCTURES`, `SURFACE_STRUCTURES`).
SKIPPED_STEPS = (3, 4)
# `adjustGenerationSettings`' own.
LAKES = ("lake_lava_underground", "lake_lava_surface")
# Placed for `VoidStartPlatformFeature`, and an Overworld biome's mark.
VOID, MARK = "void_start_platform", "ore_coal_upper"
KINDS = {"placed": "placed_feature", "configured": "feature", "providers": "block_state_provider"}


def extract(data, known):
    def read(path):
        return json.loads((data / path).read_text())

    def exists(kind, name):
        return (data / "worldgen" / kind / f"{name}.json").is_file()

    steps = {}
    for path in sorted((data / "worldgen/biome").glob("*.json")):
        features = strip(json.loads(path.read_text())).get("features", [])
        if any(name in (MARK, VOID) for step in features for name in step):
            steps[path.stem] = features
    roots = {f for features in steps.values() for i, s in enumerate(features) if i not in SKIPPED_STEPS for f in s}

    tables = {table: {} for table in KINDS}
    tags = set()
    todo = [("placed", name) for name in sorted(roots | set(LAKES))]
    while todo:
        table, name = todo.pop()
        if name in tables[table] or not exists(KINDS[table], name):
            continue
        value = read(f"worldgen/{KINDS[table]}/{name}.json")
        tables[table][name] = strip(value)
        for s in strings(value):
            if s.startswith("#"):
                tags.add(strip(s[1:]))
            else:
                todo += [(other, strip(s)) for other in KINDS]

    def expand(tag, seen):
        path = data / "tags/block" / f"{tag}.json"
        if tag in seen or not path.is_file():
            return []
        seen.add(tag)
        out = []
        for v in read(f"tags/block/{tag}.json")["values"]:
            v = v["id"] if isinstance(v, dict) else v
            out += expand(strip(v[1:]), seen) if v.startswith("#") else [strip(v)]
        return out

    tables["tags"] = {tag: sorted(set(expand(tag, set()))) for tag in sorted(tags)}
    changed = {}
    for table, entries in tables.items():
        for name in sorted(entries):
            old = next((k[table][name] for k in known if name in k[table]), None)
            if old is None:
                continue
            if table == "configured" and old != entries[name]:
                changed[name] = entries[name]
            elif table != "tags" and old != entries[name]:
                raise ValueError(f"{table} {name} differs from the older fixture's")
            if table == "tags" and not set(old) <= set(entries[name]):
                raise ValueError(f"tag {name} lost blocks of the older fixture's")
            if table == "tags" and old != entries[name]:
                print(f"tag {name} gained {sorted(set(entries[name]) - set(old))}", file=sys.stderr)
            del entries[name]
    return {"steps": steps, "changed": changed, **tables}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("data", type=Path, help="the server jar's data/minecraft folder")
    parser.add_argument("--known", type=Path, nargs="+", required=True, help="the older fixtures, the first one first")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    known = [json.loads(p.read_text()) for p in args.known]
    text = json.dumps(extract(args.data, known), separators=(",", ":"), sort_keys=True)
    args.output.write_text(text + "\n")


if __name__ == "__main__":
    main()
