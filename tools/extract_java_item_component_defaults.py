#!/usr/bin/env python3
"""Extract v1.14 Track 6's Java 26.4.1 default item components: what an
item's stacks have before a command or a data pack sets their own
(`Item.components()`).

The components with a rule behind them (`KEPT`) are recorded by value:
each different value once, with the items that have it. A value nearly
every item has (`COMMON`) is left out. `attribute_modifiers` are in
`item_predicates.json` (tools/extract_java_item_predicate_fixtures.py).

Names and numbers only, from the 26.4.1 data generator's reports
(`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports
--output out`, then `out/reports`).

Usage: extract_java_item_component_defaults.py out/reports \
    --output tests/fixtures/java/26.4.1/default_components.json
"""

import argparse
import json
from pathlib import Path

KEPT = [
    "blocks_attacks",
    "consumable",
    "damage_resistant",
    "death_protection",
    "enchantable",
    "enchantment_glint_override",
    "equippable",
    "food",
    "glider",
    "max_damage",
    "max_stack_size",
    "potion_duration_scale",
    "rarity",
    "repairable",
    "tool",
    "use_cooldown",
    "use_remainder",
    "weapon",
]
COMMON = {"max_stack_size": 64, "rarity": "common"}


def extract(reports):
    values = {name: {} for name in KEPT}
    for path in sorted((reports / "minecraft" / "components" / "item").glob("*.json")):
        components = json.loads(path.read_text())["components"]
        for name in KEPT:
            value = components.get("minecraft:" + name)
            if value is None or value == COMMON.get(name):
                continue
            key = json.dumps(value, sort_keys=True)
            values[name].setdefault(key, []).append(path.stem)
    return {
        "reference": "Minecraft Java Edition 26.4.1",
        "source": "the data generator's reports/minecraft/components/item/*.json",
        "components": {
            name: [{"value": json.loads(key), "items": items} for key, items in sorted(found.items())]
            for name, found in values.items()
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", type=Path, help="the 26.4.1 data generator's reports folder")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(extract(args.reports), sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
