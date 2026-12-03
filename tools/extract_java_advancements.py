#!/usr/bin/env python3
"""Extract the advancements from the pinned official Java 26.3 server artifact.

Reads `data/minecraft/advancement/**` without `recipes/` (the recipe book
checks those criteria itself): each advancement's parent, criteria,
requirements, rewards and display, with its title and description from
`assets/minecraft/lang/en_us.json`. It also writes the entity type tags and
the biome lists the criteria name, so the game resolves them without the jar.

Display defaults follow `DisplayInfo`: frame `task`, toast and chat
announcement on, not hidden.

Usage: extract_java_advancements.py server.jar --output
       tests/fixtures/java/26.3/advancements.json
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1

ROOT = "data/minecraft/advancement/"


def strip(name):
    return name[len("minecraft:") :] if name.startswith("minecraft:") else name


def text(value, lang):
    if isinstance(value, str):
        return value
    if "translate" in value:
        return lang[value["translate"]]
    raise ValueError(f"unknown text component: {value}")


def display(value, lang):
    icon = value["icon"]
    known = {"icon", "title", "description", "background", "frame", "show_toast", "announce_to_chat", "hidden"}
    if set(value) - known:
        raise ValueError(f"unknown display fields: {sorted(set(value) - known)}")
    out = {
        "icon": strip(icon["id"]),
        "title": text(value["title"], lang),
        "description": text(value["description"], lang),
        "frame": value.get("frame", "task"),
        "toast": value.get("show_toast", True),
        "announce": value.get("announce_to_chat", True),
        "hidden": value.get("hidden", False),
    }
    if "components" in icon:
        out["icon_components"] = icon["components"]
    if "background" in value:
        out["background"] = strip(value["background"])
    return out


def tags(value, found):
    """Every `#minecraft:...` reference anywhere in the criteria."""
    if isinstance(value, dict):
        for v in value.values():
            tags(v, found)
    elif isinstance(value, list):
        for v in value:
            tags(v, found)
    elif isinstance(value, str) and value.startswith("#minecraft:"):
        found.add(value[len("#minecraft:") :])


def resolve(jar, kind, name):
    out = []
    for value in json.loads(jar.read(f"data/minecraft/tags/{kind}/{name}.json"))["values"]:
        value = value if isinstance(value, str) else value["id"]
        if value.startswith("#"):
            out += resolve(jar, kind, strip(value[1:]))
        else:
            out.append(strip(value))
    return out


def extract(server):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError("server jar is not the selected official Java 26.3 artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read("META-INF/versions/26.3/server-26.3.jar")
    with zipfile.ZipFile(io.BytesIO(data)) as jar:
        names = set(jar.namelist())
        lang = json.loads(jar.read("assets/minecraft/lang/en_us.json"))
        advancements, found = {}, set()
        for name in sorted(names):
            if not name.startswith(ROOT) or not name.endswith(".json") or name.startswith(ROOT + "recipes/"):
                continue
            value = json.loads(jar.read(name))
            entry = {"criteria": value["criteria"]}
            # `Advancement`'s default: every criterion is required.
            entry["requirements"] = value.get("requirements", [[c] for c in value["criteria"]])
            if "parent" in value:
                entry["parent"] = strip(value["parent"])
            if "rewards" in value:
                entry["rewards"] = value["rewards"]
            if "display" in value:
                entry["display"] = display(value["display"], lang)
            tags(value["criteria"], found)
            advancements[name[len(ROOT) : -len(".json")]] = entry
        resolved = {}
        for name in sorted(found):
            kinds = [
                k
                for k in ("item", "entity_type", "block", "damage_type")
                if f"data/minecraft/tags/{k}/{name}.json" in names
            ]
            if not kinds:
                raise ValueError(f"unknown tag: {name}")
            for kind in kinds:
                resolved.setdefault(kind, {})[name] = resolve(jar, kind, name)
        return {
            "source": {
                "server_sha1": SERVER_SHA1,
                "read": "server-26.3.jar data/minecraft/advancement, tags and lang/en_us.json",
            },
            "tags": resolved,
            "advancements": advancements,
        }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    fixture = extract(args.server)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(fixture, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
