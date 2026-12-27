#!/usr/bin/env python3
"""v1.6 Track 4 (DEF-05, resource packs): the Java 26.3 facts a resource
pack's overrides are resolved against.

Reads the pinned Java 26.3 client jar (its `assets/minecraft/blockstates`,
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
  the data pack check and Hide Splash Texts; v1.8 Track 4: the Language
  screen's and `record.nowPlaying`);
- `grass_items` (v1.8 Track 4): per item id whose definition's first tint
  is `minecraft:grass`, that tint source's `[temperature, downfall,
  colour]`: the colour (0xRRGGBB) is what `GrassColor.get` returns for
  them from the game's own `textures/colormap/grass.png`.

Usage: extract_java_resource_pack_fixtures.py CLIENT_JAR SOUNDS_JSON FIXTURE_JSON
Both the original client.jar and asset index 34's sounds.json are checked
by SHA-1 before use. An unpacked directory cannot verify the jar's identity.
JSON is read, and from the grass colour map the one pixel each grass item
looks up; no other texture and no sound is opened, and none is kept.
"""

import io
import json
import struct
import sys
import zipfile
import zlib
from pathlib import Path

from extract_java_registry_names import CLIENT_SHA1, names
from extract_java_sound_event_additions import OLD_SOUNDS_SHA1, pinned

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
    # v1.8 Track 4: the Language screen and a record's "Now Playing".
    "options.language",
    "options.language.title",
    "options.languageAccuracyWarning",
    "gui.language.search",
    "options.language.load_translations_failed",
    "options.language.empty_or_missing_translation",
    "record.nowPlaying",
]


def strip(name):
    return name.replace("minecraft:", "")


class Jar:
    def __init__(self, archive):
        self.archive = archive
        self.items = names(archive, "items")
        self.cache = {}

    def load(self, folder, name):
        p = f"assets/minecraft/{folder}/{name}.json"
        if p not in self.cache:
            self.cache[p] = json.loads(self.archive.read(p))
        return self.cache[p]

    def model(self, name):
        return self.load("models", strip(name))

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


def png_rgb(archive, path):
    """An 8-bit, non-interlaced RGB or RGBA PNG's pixels as 0xRRGGBB, in rows."""
    data = archive.read(path)
    pos, idat = 8, b""
    width = height = channels = 0
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        kind, body = data[pos + 4 : pos + 8], data[pos + 8 : pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or colour not in (2, 6) or interlace:
                raise ValueError(f"{path}: not an 8-bit RGB(A) PNG")
            channels = 3 if colour == 2 else 4
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    raw, stride = zlib.decompress(idat), width * channels
    rows, last = [], bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        mode, row = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for i in range(stride):
            left = row[i - channels] if i >= channels else 0
            up, corner = last[i], last[i - channels] if i >= channels else 0
            if mode == 1:
                row[i] = (row[i] + left) & 255
            elif mode == 2:
                row[i] = (row[i] + up) & 255
            elif mode == 3:
                row[i] = (row[i] + (left + up) // 2) & 255
            elif mode == 4:
                p = left + up - corner
                nearest = min((abs(p - left), 0, left), (abs(p - up), 1, up), (abs(p - corner), 2, corner))
                row[i] = (row[i] + nearest[2]) & 255
        rows.append(row)
        last = row
    return [
        (row[x * channels] << 16) | (row[x * channels + 1] << 8) | row[x * channels + 2]
        for row in rows
        for x in range(width)
    ]


def grass_items(jar):
    """Items whose definition's first tint source is `minecraft:grass`:
    its temperature and downfall, and the colour `GrassColor.get` gives
    them from the game's own grass colour map (`ColorMapColorUtil.get`)."""
    out = {}
    pixels = png_rgb(jar.archive, "assets/minecraft/textures/colormap/grass.png")
    for name in jar.items:
        model = jar.load("items", name).get("model", {})
        tints = model.get("tints") or []
        if tints and strip(tints[0].get("type", "")) == "grass":
            temperature, downfall = tints[0]["temperature"], tints[0]["downfall"]
            x = int((1.0 - temperature) * 255.0)
            y = int((1.0 - downfall * temperature) * 255.0)
            index = (y << 8) | x
            colour = pixels[index] if index < len(pixels) else 0xFF00FF
            out[name] = [temperature, downfall, colour]
    return out


def fixture(jar, version, sounds):
    textures_used, index = [], {}

    def tex(n):
        if n is None:
            return -1
        if n not in index:
            index[n] = len(textures_used)
            textures_used.append(n)
        return index[n]

    blocks = {}
    for block in names(jar.archive, "blockstates"):
        state = jar.load("blockstates", block)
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
    for item in jar.items:
        model = jar.load("items", item)["model"]
        if model.get("type") != "minecraft:model":
            continue
        model_name = model["model"]
        try:
            textures, _, chain = jar.resolved(model_name)
        except KeyError:  # No model file in the jar.
            continue
        if "item/generated" not in chain and strip(model_name) != "item/generated":
            continue
        layer0 = texture(textures, textures.get("layer0", ""))
        if layer0:
            items[item] = layer0
            tex(layer0)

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

    lang = jar.load("lang", "en_us")
    pack = version["pack_version"]
    return {
        "reference": f"Minecraft Java Edition {version['id']}",
        "client_sha1": CLIENT_SHA1,
        "sources": [
            "assets/minecraft/blockstates/*.json and models/**/*.json (first element face per world direction)",
            "assets/minecraft/items/*.json (plain minecraft:model definitions of item/generated models)",
            "minecraft/sounds.json from asset index 34 (WeighedSoundEvents weights)",
            "assets/minecraft/lang/en_us.json (the Resource Packs screen's keys)",
            "net.minecraft.SharedConstants (RESOURCE_PACK_FORMAT_MAJOR, _MINOR)",
        ],
        "resource_pack_format": [pack["resource_major"], pack["resource_minor"]],
        "textures": textures_used,
        "blocks": blocks,
        "items": items,
        "sound_weights": dict(sorted(weights.items())),
        "strings": {k: lang[k] for k in STRING_KEYS if k in lang},
        "grass_items": grass_items(jar),
    }


def main(client, sounds_path, out_path):
    client = Path(client)
    if client.is_dir():
        raise ValueError("expected the original Java 26.3 client.jar, got an unpacked directory")
    data = pinned(client, CLIENT_SHA1, "official Java 26.3 client artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        version = json.loads(archive.read("version.json"))
        if version.get("id") != "26.3":
            raise ValueError("expected Java 26.3 in the client's version.json")
        sounds = json.loads(pinned(Path(sounds_path), OLD_SOUNDS_SHA1, "Java 26.3 sounds.json asset"))
        result = fixture(Jar(archive), version, sounds)
    with open(out_path, "w") as f:
        json.dump(result, f, indent=0, sort_keys=False, separators=(",", ":"))
        f.write("\n")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
