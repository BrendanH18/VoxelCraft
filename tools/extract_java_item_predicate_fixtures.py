#!/usr/bin/env python3
"""Extract v1.10 Track 6's Java 26.4 item component defaults: the values
the eleven item predicate types read when a stack doesn't set its own
component (`SingleComponentItemPredicate.matches` reads the stack's
component map, which holds its item's defaults).

- `attribute_modifiers`: every item whose default list isn't empty, each
  modifier as `[attribute, amount, id, operation, slot]`;
- `jukebox_playable`: each music disc's song;
- `has_default`: the items that carry `bundle_contents`, `container`,
  `fireworks`, `potion_contents`, `writable_book_content` (and, should a
  later version add them, `firework_explosion`, `trim`, `villager/variant`
  and `written_book_content`) by default, all at their empty values
  except the firework rocket's `{flight_duration: 1}`, which is recorded.

Names and numbers only, from the 26.4 data generator's reports
(`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
--output out`, then `out/reports`).

Usage: extract_java_item_predicate_fixtures.py out/reports \
    --output tests/fixtures/java/26.4/item_predicates.json
"""

import argparse
import json
from pathlib import Path

DEFAULTS = [
    "bundle_contents",
    "container",
    "firework_explosion",
    "fireworks",
    "potion_contents",
    "trim",
    "villager/variant",
    "writable_book_content",
    "written_book_content",
]


def bare(name):
    return name[len("minecraft:") :] if name.startswith("minecraft:") else name


def extract(reports):
    modifiers = {}
    songs = {}
    defaults = {name: {} for name in DEFAULTS}
    for path in sorted((reports / "minecraft" / "components" / "item").glob("*.json")):
        components = json.loads(path.read_text())["components"]
        item = path.stem
        entries = components.get("minecraft:attribute_modifiers") or []
        if entries:
            modifiers[item] = [
                [bare(m["type"]), m["amount"], m["id"], m["operation"], m.get("slot", "any")] for m in entries
            ]
        song = components.get("minecraft:jukebox_playable")
        if song is not None:
            songs[item] = bare(song)
        for name in DEFAULTS:
            value = components.get("minecraft:" + name)
            if value is not None:
                defaults[name][item] = value
    return {
        "reference": "Minecraft Java Edition 26.4",
        "source": "the data generator's reports/minecraft/components/item/*.json",
        "attribute_modifiers": modifiers,
        "jukebox_playable": songs,
        "has_default": {name: items for name, items in defaults.items() if items},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", type=Path, help="the 26.4 data generator's reports folder")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    out = extract(args.reports)
    args.output.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
