#!/usr/bin/env python3
"""v1.6 Track 4 (DEF-05, resource packs): the Java 26.3 facts a resource
pack's overrides are resolved against.

Reads an unpacked Java client jar (its `assets/minecraft/blockstates`,
`models`, `items` and `lang/en_us.json`) and the asset index's
`minecraft/sounds.json`, and writes
`tests/fixtures/java/26.3/resource_packs.json`:

- `textures`: every texture name a block face or item layer names, once;
- `blocks`: per block id, each distinct blockstate variant's six world
  faces in the game's order (+X, -X, +Y, -Y, +Z, -Z) as indices into
  `textures` (-1: the model has no face that way), then a bit mask of the
  faces with a `tintindex`. A face is the first element face pointing
  that way in the variant's model turned by its `x` and `y`
  (`BlockModelRotation`); a multipart block's parts are taken in order,
  those without a `when` first;
- `items`: per item id whose definition is a plain `minecraft:model` of
  an `item/generated` model, its `layer0` texture;
- `sound_weights`: per sound event, the total weight of its vanilla
  `sounds` (`WeighedSoundEvents.getWeight`: each sound's `weight`, 1 by
  default, and an `event` reference the referenced event's total);
- `strings`: the `en_us.json` text of the keys the Resource Packs screen
  and the pack metadata use (v1.7 Track 4: and those of drag and drop,
  the data pack check and Hide Splash Texts).

Usage: extract_java_resource_pack_fixtures.py JAR_DIR SOUNDS_JSON FIXTURE_JSON
Only JSON is read; no texture or sound is opened or kept.
"""

import json
import os
import sys

DIRS = {
    "down": (0, -1, 0),
    "up": (0, 1, 0),
    "north": (0, 0, -1),
    "south": (0, 0, 1),
    "west": (-1, 0, 0),
    "east": (1, 0, 0),
}
# The game's face order: +X, -X, +Y, -Y, +Z, -Z.
GAME_FACE = {(1, 0, 0): 0, (-1, 0, 0): 1, (0, 1, 0): 2, (0, -1, 0): 3, (0, 0, 1): 4, (0, 0, -1): 5}

STRING_KEYS = [
    "resourcePack.title",
    "resourcePack.vanilla.name",
    "resourcePack.vanilla.description",
    "pack.available.title",
    "pack.selected.title",
    "pack.openFolder",
    "pack.folderInfo",
    "pack.dropInfo",
    "gui.packSelection.search",
    "pack.incompatible",
    "pack.incompatible.old",
    "pack.incompatible.new",
    "pack.incompatible.unknown",
    "pack.incompatible.confirm.title",
    "pack.incompatible.confirm.old",
    "pack.incompatible.confirm.new",
    "pack.incompatible.confirm.unknown",
    "pack.source.builtin",
    "pack.source.local",
    "options.resourcepack",
    "gui.done",
    "gui.yes",
    "gui.no",
    # v1.7 Track 4: drag and drop, Select Data Packs' check, Hide Splash Texts.
    "pack.dropConfirm",
    "pack.dropRejected.title",
    "pack.dropRejected.message",
    "pack.copyFailure",
    "symlink_warning.title.pack",
    "symlink_warning.message.pack",
    "dataPack.title",
    "dataPack.validation.working",
    "dataPack.validation.failed",
    "dataPack.validation.back",
    "dataPack.validation.reset",
    "options.hideSplashTexts",
    "options.hideSplashTexts.tooltip",
]


def strip(name):
    return name.replace("minecraft:", "")


class Jar:
    def __init__(self, root):
        self.root = os.path.join(root, "assets/minecraft")
        self.cache = {}

    def load(self, *path):
        p = os.path.join(self.root, *path)
        if p not in self.cache:
            with open(p) as f:
                self.cache[p] = json.load(f)
        return self.cache[p]

    def model(self, name):
        return self.load("models", strip(name) + ".json")

    def resolved(self, name):
        """The model's textures (child over parent) and its nearest elements."""
        textures, elements, chain = {}, None, []
        m = self.model(name)
        while True:
            chain.append(m)
            for k, v in m.get("textures", {}).items():
                textures.setdefault(k, v)
            if elements is None and "elements" in m:
                elements = m["elements"]
            parent = m.get("parent")
            if not parent or strip(parent).startswith("builtin/"):
                return textures, elements or [], [strip(c.get("parent", "")) for c in chain]
            m = self.model(parent)


def texture(textures, ref, depth=0):
    # A texture may be an object naming its `sprite` (26.x's force_translucent form).
    ref = ref.get("sprite", "") if isinstance(ref, dict) else ref
    while ref.startswith("#") and depth < 16:
        ref = textures.get(ref[1:], ref)
        ref = ref.get("sprite", "") if isinstance(ref, dict) else ref
        depth += 1
    return None if ref.startswith("#") else strip(ref)


def turn(v, x, y):
    """`BlockModelRotation`: the variant's x rotation, then its y."""
    for _ in range(x // 90 % 4):
        v = (v[0], v[2], -v[1])
    for _ in range(y // 90 % 4):
        v = (-v[2], v[1], v[0])
    return v


def faces(jar, variant):
    textures, elements, _ = jar.resolved(variant["model"])
    out = [None] * 6
    tint = 0
    for element in elements:
        for d, face in element.get("faces", {}).items():
            g = GAME_FACE[turn(DIRS[d], variant.get("x", 0), variant.get("y", 0))]
            if out[g] is None:
                name = texture(textures, face.get("texture", ""))
                if name is None:
                    continue
                out[g] = name
                if "tintindex" in face:
                    tint |= 1 << g
    return out, tint


def variants(state):
    if "variants" in state:
        for v in state["variants"].values():
            yield from v if isinstance(v, list) else [v]
    else:
        parts = sorted(state["multipart"], key=lambda p: "when" in p)
        for p in parts:
            a = p["apply"]
            yield from a if isinstance(a, list) else [a]


def main(jar_dir, sounds_path, out_path):
    jar = Jar(jar_dir)
    names, index = [], {}

    def tex(n):
        if n is None:
            return -1
        if n not in index:
            index[n] = len(names)
            names.append(n)
        return index[n]

    blocks = {}
    for f in sorted(os.listdir(os.path.join(jar.root, "blockstates"))):
        block = f[: -len(".json")]
        state = jar.load("blockstates", f)
        seen = []
        multipart = "multipart" in state
        merged = [None] * 6
        merged_tint = 0
        for v in variants(state):
            fs, tint = faces(jar, v)
            if multipart:
                for i, n in enumerate(fs):
                    if merged[i] is None and n is not None:
                        merged[i] = n
                        merged_tint |= tint & (1 << i)
                continue
            row = [tex(n) for n in fs] + [tint]
            if any(t >= 0 for t in row[:6]) and row not in seen:
                seen.append(row)
        if multipart and any(merged):
            seen.append([tex(n) for n in merged] + [merged_tint])
        if seen:
            blocks[block] = seen

    items = {}
    for f in sorted(os.listdir(os.path.join(jar.root, "items"))):
        item = f[: -len(".json")]
        model = jar.load("items", f)["model"]
        if model.get("type") != "minecraft:model":
            continue
        try:
            textures, _, chain = jar.resolved(model["model"])
        except FileNotFoundError:
            continue
        if "item/generated" not in chain and strip(model["model"]) != "item/generated":
            continue
        layer0 = texture(textures, textures.get("layer0", ""))
        if layer0:
            items[item] = layer0
            tex(layer0)

    with open(sounds_path) as f:
        sounds = json.load(f)
    weights = {}

    def weight(event, depth=0):
        if event in weights:
            return weights[event]
        total = 0
        for s in sounds.get(event, {}).get("sounds", []):
            if isinstance(s, str):
                total += 1
            elif s.get("type") == "event":
                total += weight(strip(s["name"]), depth + 1) if depth < 8 else 0
            else:
                total += s.get("weight", 1)
        weights[event] = total
        return total

    for event in sounds:
        weight(event)

    lang = jar.load("lang", "en_us.json")
    fixture = {
        "reference": "Minecraft Java Edition 26.3",
        "client_sha1": "e877b6a07acd633fb3bb475002175cec036e7b87",
        "sources": [
            "assets/minecraft/blockstates/*.json and models/**/*.json (first element face per world direction)",
            "assets/minecraft/items/*.json (plain minecraft:model definitions of item/generated models)",
            "minecraft/sounds.json from asset index 34 (WeighedSoundEvents weights)",
            "assets/minecraft/lang/en_us.json (the Resource Packs screen's keys)",
            "net.minecraft.SharedConstants (RESOURCE_PACK_FORMAT_MAJOR, _MINOR)",
        ],
        "resource_pack_format": [97, 1],
        "textures": names,
        "blocks": blocks,
        "items": items,
        "sound_weights": dict(sorted(weights.items())),
        "strings": {k: lang[k] for k in STRING_KEYS if k in lang},
    }
    with open(out_path, "w") as f:
        json.dump(fixture, f, indent=0, sort_keys=False, separators=(",", ":"))
        f.write("\n")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
