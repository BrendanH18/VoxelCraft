#!/usr/bin/env python3
"""Extract a Java release's block and item registry names from the official client.

Every block has a blockstate definition and every item an item model
definition under `assets/minecraft/`, so their file names are the registry
names. Display names come from `assets/minecraft/lang/en_us.json`.
"""

import argparse
import hashlib
import json
import zipfile
from pathlib import Path

CLIENT_SHA1 = "e877b6a07acd633fb3bb475002175cec036e7b87"
# Each reference release the game has been checked against, by its client jar.
CLIENTS = {
    "26.3": CLIENT_SHA1,
    "26.4": "4c2bf9e253762186ec9d85a4583ace96caa2a82e",
}
# Entities whose models are drawn from blockstate files; they are not blocks.
NOT_BLOCKS = {"item_frame", "glow_item_frame"}


def names(jar, folder):
    prefix = f"assets/minecraft/{folder}/"
    return sorted(
        n[len(prefix) : -len(".json")]
        for n in jar.namelist()
        if n.startswith(prefix) and n.endswith(".json") and "/" not in n[len(prefix) :]
    )


def extract(client, version="26.3"):
    data = client.read_bytes()
    digest = hashlib.sha1(data).hexdigest()
    if digest != CLIENTS[version]:
        raise ValueError(f"not the pinned official Java {version} client artifact")
    with zipfile.ZipFile(client) as jar:
        lang = json.loads(jar.read("assets/minecraft/lang/en_us.json"))
        blocks = [n for n in names(jar, "blockstates") if n not in NOT_BLOCKS]
        items = names(jar, "items")

    def label(kind, name):
        return lang.get(f"{kind}.minecraft.{name}") or lang.get(f"block.minecraft.{name}", "")

    return {
        "reference": f"Minecraft Java Edition {version}",
        "client_sha1": digest,
        "source": "assets/minecraft/blockstates/*.json, assets/minecraft/items/*.json, assets/minecraft/lang/en_us.json",
        "blocks": {n: label("block", n) for n in blocks},
        "items": {n: label("item", n) for n in items},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("client", type=Path, help="the official client.jar of --version")
    parser.add_argument("--version", choices=sorted(CLIENTS), default="26.3")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(extract(args.client, args.version), indent=1) + "\n")


if __name__ == "__main__":
    main()
