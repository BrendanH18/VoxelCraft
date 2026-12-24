#!/usr/bin/env python3
"""Tests of extract_java_item_component_defaults.py on reports made up here:
python3 -m unittest tools/test_extract_java_item_component_defaults.py"""

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import extract_java_item_component_defaults as tool


class Extract(unittest.TestCase):
    def components(self, items):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root) / "minecraft" / "components" / "item"
            folder.mkdir(parents=True)
            for name, components in items.items():
                components = {"minecraft:" + k: v for k, v in components.items()}
                (folder / (name + ".json")).write_text(json.dumps({"components": components}))
            return tool.extract(Path(root))["components"]

    def test_a_value_is_kept_once_with_its_items(self):
        out = self.components(
            {
                "axe": {"max_damage": 59, "max_stack_size": 1, "rarity": "common"},
                "hoe": {"max_damage": 59, "max_stack_size": 1, "rarity": "common"},
                "nugget": {"max_stack_size": 64, "rarity": "rare", "lore": []},
            }
        )
        self.assertEqual(out["max_damage"], [{"value": 59, "items": ["axe", "hoe"]}])
        # What nearly every item has is left out, as is what isn't kept.
        self.assertEqual(out["max_stack_size"], [{"value": 1, "items": ["axe", "hoe"]}])
        self.assertEqual(out["rarity"], [{"value": "rare", "items": ["nugget"]}])
        self.assertNotIn("lore", out)

    def test_the_fixture_has_the_kept_components(self):
        path = Path(__file__).parent.parent / "tests/fixtures/java/26.4.1/default_components.json"
        fixture = json.loads(path.read_text())["components"]
        self.assertEqual(sorted(fixture), sorted(tool.KEPT))
        for name, groups in fixture.items():
            items = [item for group in groups for item in group["items"]]
            self.assertEqual(len(items), len(set(items)), name)


if __name__ == "__main__":
    unittest.main()
