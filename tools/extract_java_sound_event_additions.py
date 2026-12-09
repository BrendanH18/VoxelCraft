#!/usr/bin/env python3
"""Extract the sound events Java 26.4 adds to 26.3, with their subtitles.

`tests/fixtures/java/26.3/sounds.json` holds 26.3's subtitles and block
sound types; the game reads 26.4's added events from the overlay this tool
writes, `tests/fixtures/java/26.4/sound_events.json` (v1.9 Track 3). For
every event in 26.4's `minecraft/sounds.json` asset that 26.3's lacks it
records the subtitle key, the key's English text (the 26.4 client jar's
`assets/minecraft/lang/en_us.json`), whether it is silent (no subtitle) and
its attenuation distance where it isn't 16, as the 26.3 tool does.

Both `sounds.json` assets are asset objects, not in the jars: asset index 34
(26.3) and 36 (26.4) name them by SHA-1; download each from
`https://resources.download.minecraft.net/<first two hex digits>/<SHA-1>`.

Usage: extract_java_sound_event_additions.py client-26.4.jar \\
    sounds-26.3.json sounds-26.4.json \\
    --output tests/fixtures/java/26.4/sound_events.json
Never reads VoxelCraft source.
"""

import argparse
import hashlib
import io
import json
import zipfile
from pathlib import Path

CLIENT_SHA1 = "4c2bf9e253762186ec9d85a4583ace96caa2a82e"
OLD_SOUNDS_SHA1 = "7975165ad4a3c0cb3c05078b914eac0f2c3b5f5f"
NEW_SOUNDS_SHA1 = "47dd42d1c6987234530b4efc0d44d3c3eaebd7c7"
ASSET_INDEX = "36 (SHA-1 cfd8fc68af4ec633025523be2214337b2c1aa96f)"


def pinned(path, sha1, what):
    data = path.read_bytes()
    if hashlib.sha1(data).hexdigest() != sha1:
        raise ValueError(f"not the pinned {what}")
    return data


def attenuation(entry):
    distances = [s.get("attenuation_distance", 16) if isinstance(s, dict) else 16 for s in entry.get("sounds", [])]
    return max(distances) if distances else 16


def extract(client, old_sounds, new_sounds):
    client_data = pinned(client, CLIENT_SHA1, "official Java 26.4 client artifact")
    old = json.loads(pinned(old_sounds, OLD_SOUNDS_SHA1, "Java 26.3 sounds.json asset"))
    new = json.loads(pinned(new_sounds, NEW_SOUNDS_SHA1, "Java 26.4 sounds.json asset"))
    with zipfile.ZipFile(io.BytesIO(client_data)) as jar:
        lang = json.loads(jar.read("assets/minecraft/lang/en_us.json"))
    added = {event: entry for event, entry in sorted(new.items()) if event not in old}
    removed = sorted(event for event in old if event not in new)
    subtitles = {event: entry["subtitle"] for event, entry in added.items() if "subtitle" in entry}
    distances = {event: attenuation(entry) for event, entry in added.items()}
    return {
        "reference": "Minecraft Java Edition 26.4",
        "client_sha1": CLIENT_SHA1,
        "sounds_json_sha1": NEW_SOUNDS_SHA1,
        "previous_sounds_json_sha1": OLD_SOUNDS_SHA1,
        "asset_index": ASSET_INDEX,
        "sources": [
            "minecraft/sounds.json of 26.3 and 26.4 (the events 26.4 adds, and their subtitles)",
            "assets/minecraft/lang/en_us.json (subtitle text)",
        ],
        "removed_events": removed,
        "subtitle_text": {k: lang[k] for k in sorted(set(subtitles.values())) if k in lang},
        "subtitles": subtitles,
        "silent_events": sorted(event for event, entry in added.items() if "subtitle" not in entry),
        "attenuation_distances": {event: d for event, d in distances.items() if d != 16},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("client", type=Path, help="the Java 26.4 client jar")
    parser.add_argument("old_sounds", type=Path, help="Java 26.3's minecraft/sounds.json asset")
    parser.add_argument("new_sounds", type=Path, help="Java 26.4's minecraft/sounds.json asset")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = extract(args.client, args.old_sounds, args.new_sounds)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=1, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
