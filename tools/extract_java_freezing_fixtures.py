#!/usr/bin/env python3
"""Extract Java 26.4's Freezing, freezing potion and ice ball data.

Writes `tests/fixtures/java/26.4/freezing.json` (v1.9 Track 3) from the
official 26.4 client jar, which carries the `data/minecraft/` pack as well
as the assets. Names and numbers only:

- the entity type tags 26.4 adds for effect immunity (`immune_to_*`) and
  the freeze tags, with the tags they replace confirmed absent;
- the item tags `freeze_immune_wearables` and
  `knocks_back_players_even_with_zero_damage`;
- the `tradeable` potion tag;
- every brewing recipe that names the ice ball or a freezing potion, as
  (input item, input potion, reagent, output item, output potion);
- the effect criteria of the advancements `nether/all_effects` and
  `nether/all_potions`;
- the `freezing` particle's sprite list;
- the English names the track uses.

Usage: extract_java_freezing_fixtures.py client-26.4.jar \\
    --output tests/fixtures/java/26.4/freezing.json
Never reads VoxelCraft source.
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

CLIENT_SHA1 = "4c2bf9e253762186ec9d85a4583ace96caa2a82e"

ENTITY_TAGS = [
    "freeze_hurts_extra_types",
    "immune_to_freezing",
    "immune_to_infested",
    "immune_to_oozing",
    "immune_to_poison",
    "immune_to_regeneration",
    "immune_to_weakness",
    "immune_to_wither",
    "undead",
]
REMOVED_ENTITY_TAGS = ["freeze_immune_entity_types", "ignores_poison_and_regen"]
ITEM_TAGS = ["freeze_immune_wearables", "knocks_back_players_even_with_zero_damage"]
LANG_KEYS = [
    "effect.minecraft.freezing",
    "item.minecraft.ice_ball",
    "item.minecraft.potion.effect.freezing",
    "item.minecraft.splash_potion.effect.freezing",
    "item.minecraft.lingering_potion.effect.freezing",
    "item.minecraft.tipped_arrow.effect.freezing",
    "entity.minecraft.ice_ball",
]


def strip(name):
    return name[len("minecraft:") :] if name.startswith("minecraft:") else name


def read_json(jar, path):
    return json.loads(jar.read(path))


def tag_values(jar, kind, name):
    return [strip(v) for v in read_json(jar, f"data/minecraft/tags/{kind}/{name}.json")["values"]]


def brewing(jar):
    recipes = {}
    prefix = "data/minecraft/recipe/brewing/"
    for path in sorted(n for n in jar.namelist() if n.startswith(prefix) and n.endswith(".json")):
        recipe = read_json(jar, path)
        text = json.dumps(recipe)
        if "freezing" not in text and "ice_ball" not in text:
            continue
        output = recipe["output"]
        recipes[path[len(prefix) : -len(".json")]] = {
            "input_item": strip(recipe["input"]["item"]),
            "input_potion": strip(recipe["input"]["potion_contents"]["potions"]),
            "reagent": strip(recipe["reagent"]["item"]),
            "output_item": strip(output["id"]),
            "output_potion": strip(output["components"]["minecraft:potion_contents"]["potion"]),
        }
    return recipes


def effect_criteria(jar, name):
    advancement = read_json(jar, f"data/minecraft/advancement/nether/{name}.json")
    effects = set()
    for criterion in advancement["criteria"].values():
        effects.update(criterion.get("conditions", {}).get("effects", {}))
    return sorted(strip(e) for e in effects)


def extract(client):
    data = client.read_bytes()
    if hashlib.sha1(data).hexdigest() != CLIENT_SHA1:
        raise ValueError("not the pinned official Java 26.4 client artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as jar:
        names = set(jar.namelist())
        lang = read_json(jar, "assets/minecraft/lang/en_us.json")
        removed = [t for t in REMOVED_ENTITY_TAGS if f"data/minecraft/tags/entity_type/{t}.json" in names]
        if removed:
            raise ValueError(f"26.4 still has {removed}")
        return {
            "reference": "Minecraft Java Edition 26.4",
            "client_sha1": CLIENT_SHA1,
            "sources": [
                "data/minecraft/tags/{entity_type,item,potion}/",
                "data/minecraft/recipe/brewing/",
                "data/minecraft/advancement/nether/all_effects.json and all_potions.json",
                "assets/minecraft/particles/freezing.json",
                "assets/minecraft/lang/en_us.json",
            ],
            "removed_entity_tags": REMOVED_ENTITY_TAGS,
            "entity_type_tags": {t: tag_values(jar, "entity_type", t) for t in ENTITY_TAGS},
            "item_tags": {t: tag_values(jar, "item", t) for t in ITEM_TAGS},
            "potion_tags": {"tradeable": tag_values(jar, "potion", "tradeable")},
            "brewing": brewing(jar),
            "advancement_effects": {a: effect_criteria(jar, a) for a in ["all_effects", "all_potions"]},
            "particle_sprites": {
                "freezing": [strip(t) for t in read_json(jar, "assets/minecraft/particles/freezing.json")["textures"]]
            },
            "english": {k: lang[k] for k in LANG_KEYS if k in lang},
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("client", type=Path, help="the Java 26.4 client jar")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    fixture = extract(args.client)
    args.output.write_text(json.dumps(fixture, indent=2, sort_keys=False) + "\n")


if __name__ == "__main__":
    main()
