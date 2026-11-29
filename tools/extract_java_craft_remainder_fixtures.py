#!/usr/bin/env python3
"""Extract Java 26.3's crafting remainders from the decompiled `Items` class.

`Item.Properties.craftRemainder` is code, not data, so this reads the
Vineflower output of the pinned client jar: every item registration whose
properties call `craftRemainder(X)` names the item `X` that a crafting grid
(`CraftingRecipe.defaultCraftingReminder`), a brewing stand
(`BrewingStandBlockEntity.doBrew`) and a furnace's fuel slot
(`AbstractFurnaceBlockEntity`) leave behind. Writes
`{"source": ..., "remainders": {item: remainder}}` with Java item ids.

Usage: extract_java_craft_remainder_fixtures.py Items.java --output FILE
"""

import argparse
import json
import re
from pathlib import Path

REGISTRATION = re.compile(
    r"public static final Item (\w+) = register\w*\(\s*(?:ItemIds\.(\w+)|[^,;]*?)[^;]*?;",
    re.S,
)
REMAINDER = re.compile(r"craftRemainder\((\w+)\)")


def remainders(source):
    by_constant = {}
    out = {}
    for m in REGISTRATION.finditer(source):
        constant, item_id = m.group(1), m.group(2)
        by_constant[constant] = (item_id or constant).lower()
        rest = REMAINDER.search(m.group(0))
        if rest:
            out[constant] = rest.group(1)
    return {by_constant[k]: by_constant[v] for k, v in sorted(out.items())}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("items_java", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    found = remainders(args.items_java.read_text())
    if not found:
        raise SystemExit("no craftRemainder calls found")
    data = {
        "source": "net.minecraft.world.item.Items (Vineflower, client e877b6a0), Item.Properties.craftRemainder",
        "remainders": dict(sorted(found.items())),
    }
    args.output.write_text(json.dumps(data, indent=2) + "\n")


if __name__ == "__main__":
    main()
