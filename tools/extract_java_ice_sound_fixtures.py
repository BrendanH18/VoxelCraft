#!/usr/bin/env python3
"""Extract Java 26.4's ice sound types: v1.9 Track 2's sound overlay.

Java 26.4 gives ice, packed ice, blue ice, frosted ice, brittle ice, the
ice crystal and the icicle `SoundType`s of their own (26.3's ice played
`GLASS`), and adds the icicle's landing, brittle ice's crack and the ice
and ice crystal ambient events. The game reads
`tests/fixtures/java/26.3/sounds.json` and then this overlay,
`tests/fixtures/java/26.4/ice_sounds.json`, whose keys replace or add to
the 26.3 fixture's:

- `sound_types`: the seven ice sound sets (volume, pitch, five events and
  whether hit and fall play the step event's files). 26.4 replaced the
  `SoundType` constants with the `block_sound_set` data registry, so they
  come from the server jar's `data/minecraft/block_sound_set/<name>.json`
  (volume and pitch 1 unless a file sets them, as
  `BlockSoundSet.DIRECT_CODEC` reads it), named here by the
  `BlockSoundSets` constant, as the 26.3 fixture names its types;
- `block_sound_types` and `block_names`: every block whose set is one of
  them, from `Blocks.<clinit>` (`Properties.sound(BlockSoundSets.X)`), with
  its English name;
- `subtitles` and `subtitle_text`: each of those types' events and the
  four new events, from 26.4's `minecraft/sounds.json` asset and the client
  jar's `en_us.json`.

Reads three pinned official artifacts: the 26.4 server and client jars and
the `minecraft/sounds.json` asset (asset index 36 names it by SHA-1
`SOUNDS_SHA1`; download it from
`https://resources.download.minecraft.net/47/<SOUNDS_SHA1>`).

Usage: extract_java_ice_sound_fixtures.py server-26.4.jar client-26.4.jar
sounds.json --output tests/fixtures/java/26.4/ice_sounds.json (`javap` must
be on PATH). Never reads VoxelCraft source.
"""

import argparse
import hashlib
import io
import json
import re
import tempfile
import zipfile
from pathlib import Path

from extract_java_sound_fixtures import EVENTS, clinit, files, javap

SERVER_SHA1 = "61082a6d523bb729ae1e775a0c3c74bdee576c27"
CLIENT_SHA1 = "4c2bf9e253762186ec9d85a4583ace96caa2a82e"
SOUNDS_SHA1 = "47dd42d1c6987234530b4efc0d44d3c3eaebd7c7"
ASSET_INDEX = "36 (SHA-1 cfd8fc68af4ec633025523be2214337b2c1aa96f)"
TYPES = ("BLUE_ICE", "BRITTLE_ICE", "FROSTED_ICE", "ICE", "ICE_CRYSTAL", "ICICLE", "PACKED_ICE")
# Events the blocks play outside their `SoundType`.
EXTRA_EVENTS = ("block.brittle_ice.crack", "block.ice.ambient", "block.ice_crystal.ambient", "block.icicle.land")


def pinned(path, sha1, what):
    data = path.read_bytes()
    if hashlib.sha1(data).hexdigest() != sha1:
        raise ValueError(f"not the pinned {what}")
    return data


def sound_sets(jar):
    """The ice `block_sound_set` files, by `BlockSoundSets` constant."""
    out = {}
    with zipfile.ZipFile(jar) as archive:
        for name in TYPES:
            entry = json.loads(archive.read(f"data/minecraft/block_sound_set/{name.lower()}.json"))
            sound = {"volume": float(entry.get("volume", 1.0)), "pitch": float(entry.get("pitch", 1.0))}
            for kind in EVENTS:
                event = entry.get(f"{kind}_sound")
                if not isinstance(event, str) or not event.startswith("minecraft:"):
                    raise ValueError(f"block_sound_set/{name.lower()}: {kind}_sound is {event!r}")
                sound[kind] = event[len("minecraft:") :]
            out[name] = sound
    return out


def block_sets(jar):
    """Each block whose properties name one of the ice sets: in
    `Blocks.<clinit>`, the `BlockItemIds` or `BlockIds` key a block is
    registered under precedes its `Properties.sound(BlockSoundSets.X)`, and
    the `Blocks` field the result is stored in follows it."""
    body = clinit(javap(jar, "net.minecraft.world.level.block.Blocks"))
    key = re.compile(r"getstatic\s+#\d+\s+// Field net/minecraft/references/Block(?:Item)?Ids\.(\w+):")
    store = re.compile(r"putstatic\s+#\d+\s+// Field (\w+):Lnet/minecraft/world/level/block/\w+;")
    sets = r"getstatic\s+#\d+\s+// Field net/minecraft/world/level/block/sounds/BlockSoundSets\.(\w+):"
    out = {}
    for match in re.finditer(sets, body):
        if match[1] not in TYPES:
            continue
        keys = key.findall(body, 0, match.start())
        stored = store.search(body, match.end())
        if not keys or not stored or stored[1] != keys[-1]:
            raise ValueError(f"can't tell which block BlockSoundSets.{match[1]} at {match.start()} belongs to")
        out[keys[-1].lower()] = match[1]
    return dict(sorted(out.items()))


def extract(server, client, sounds):
    data = pinned(server, SERVER_SHA1, "official Java 26.4 server artifact")
    client_data = pinned(client, CLIENT_SHA1, "official Java 26.4 client artifact")
    index = json.loads(pinned(sounds, SOUNDS_SHA1, "Java 26.4 sounds.json asset"))
    with zipfile.ZipFile(io.BytesIO(client_data)) as jar:
        lang = json.loads(jar.read("assets/minecraft/lang/en_us.json"))
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        inner = bundler.read("META-INF/versions/26.4/server-26.4.jar")
    with tempfile.TemporaryDirectory(prefix="voxelcraft-java-ice-sounds-") as temporary:
        jar = Path(temporary) / "server.jar"
        jar.write_bytes(inner)
        chosen = sound_sets(jar)
        blocks = block_sets(jar)
    used = set()
    for name, t in chosen.items():
        for kind in EVENTS:
            if t[kind] not in index:
                raise ValueError(f"SoundType.{name}.{kind}: {t[kind]} is not in sounds.json")
            used.add(t[kind])
        step = files(index, t["step"])
        t["hit_plays_step_files"] = files(index, t["hit"]) == step
        t["fall_plays_step_files"] = files(index, t["fall"]) == step
    for event in EXTRA_EVENTS:
        if event not in index:
            raise ValueError(f"{event} is not in sounds.json")
        used.add(event)
    subtitles = {event: index[event]["subtitle"] for event in sorted(used) if "subtitle" in index[event]}
    ice_blocks = {name: t for name, t in blocks.items() if t in chosen}
    return {
        "reference": "Minecraft Java Edition 26.4",
        "server_sha1": SERVER_SHA1,
        "client_sha1": CLIENT_SHA1,
        "sounds_json_sha1": SOUNDS_SHA1,
        "asset_index": ASSET_INDEX,
        "sources": [
            "minecraft/sounds.json (subtitle of each event)",
            "assets/minecraft/lang/en_us.json (subtitle text, block names)",
            "data/minecraft/block_sound_set/<name>.json (server jar)",
            "net.minecraft.world.level.block.Blocks.<clinit> (Properties.sound(BlockSoundSets.<name>))",
        ],
        "subtitle_text": {k: lang[k] for k in sorted(set(subtitles.values())) if k in lang},
        "subtitles": subtitles,
        "sound_types": chosen,
        "block_sound_types": ice_blocks,
        "block_names": {name: lang.get(f"block.minecraft.{name}", "") for name in ice_blocks},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("client", type=Path)
    parser.add_argument("sounds", type=Path, help="the minecraft/sounds.json asset")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = extract(args.server, args.client, args.sounds)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=1, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
