#!/usr/bin/env python3
"""Compare two Java releases' official data and list what changed.

Used to scope a new reference version (26.3 to 26.4 for v1.9). Each side is
the official client jar plus the data generator's reports from the matching
server jar:

    java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar \\
        --reports --output out-26.4
    python3 tools/compare_java_versions.py \\
        --old-client client-26.3.jar --old-reports out-26.3/reports \\
        --new-client client-26.4.jar --new-reports out-26.4/reports \\
        --output tests/fixtures/java/26.4/version_diff.json

The output names registry entries added and removed (every registry in
`registries.json`), block state properties that changed, and the data and
asset files added, removed or changed under `data/minecraft/` and
`assets/minecraft/` in the client jar. It holds names only, no Mojang data
or assets.

`--every-file` is for a small release (26.4.1), where the record has to show
that nothing was missed. It compares every file of both jars by content:
under `every_file` the output then names the files added, removed or changed
in the client jar and in the server's own jar (the one the bundler unpacks to
`versions/<version>/`), textures, shaders and the root's `version.json`
included, with the classes grouped by their top-level class. Signature files
and the manifest are left out, since signing lists every file again. Every
release stamps its data version into every structure template; templates that
differ in nothing else are counted under `restamped` instead of being named,
here and in `files_changed`.
"""

import argparse
import gzip
import hashlib
import json
import struct
import zipfile
from pathlib import Path

# Asset folders whose files are compared by content; the rest (textures,
# sounds, shaders, fonts, texts) only by name, since a redrawn texture or a
# recompressed sound is not a gameplay change.
CONTENT_ASSETS = ("blockstates/", "items/", "models/", "lang/en_us.json", "sounds.json", "equipment/", "atlases/")


def sha1(path):
    return hashlib.sha1(Path(path).read_bytes()).hexdigest()


def registries(reports):
    data = json.loads((Path(reports) / "registries.json").read_text())
    return {name.split(":", 1)[-1]: set(k.split(":", 1)[-1] for k in reg["entries"]) for name, reg in data.items()}


def block_states(reports):
    data = json.loads((Path(reports) / "blocks.json").read_text())
    out = {}
    for name, block in data.items():
        props = block.get("properties", {})
        out[name.split(":", 1)[-1]] = {key: list(values) for key, values in sorted(props.items())}
    return out


def jar_files(client):
    files = {}
    with zipfile.ZipFile(client) as jar:
        for info in jar.infolist():
            name = info.filename
            if info.is_dir():
                continue
            if name.startswith("data/minecraft/"):
                files[name] = hashlib.sha1(jar.read(name)).hexdigest()
            elif name.startswith("assets/minecraft/"):
                rest = name[len("assets/minecraft/") :]
                compare = any(rest.startswith(prefix) for prefix in CONTENT_ASSETS)
                files[name] = hashlib.sha1(jar.read(name)).hexdigest() if compare else ""
    return files


def all_files(jar_path):
    """Every file of a jar by content, except its signatures and manifest."""
    with zipfile.ZipFile(jar_path) as jar:
        return {
            name: hashlib.sha1(jar.read(name)).hexdigest()
            for name in jar.namelist()
            if not name.endswith("/") and not name.startswith("META-INF/")
        }


# An NBT int named DataVersion: tag 3, the name's length, the name.
DATA_VERSION = b"\x03\x00\x0bDataVersion"


def stamp(template):
    """A template's NBT without its data version, and that version (None without exactly one)."""
    nbt = gzip.decompress(template)
    if nbt.count(DATA_VERSION) != 1:
        return nbt, None
    at = nbt.index(DATA_VERSION) + len(DATA_VERSION)
    return nbt[:at] + nbt[at + 4 :], struct.unpack(">i", nbt[at : at + 4])[0]


def restamped(old_jar, new_jar):
    """The templates of two jars that differ only in their data version, with both versions."""
    out = {}
    with zipfile.ZipFile(old_jar) as old, zipfile.ZipFile(new_jar) as new:
        for name in sorted(set(old.namelist()) & set(new.namelist())):
            if not name.endswith(".nbt"):
                continue
            a, b = old.read(name), new.read(name)
            if a != b:
                (rest_a, from_version), (rest_b, to_version) = stamp(a), stamp(b)
                if rest_a == rest_b and None not in (from_version, to_version):
                    out[name] = (from_version, to_version)
    return out


def every_file(old_jar, new_jar, stamps):
    """The files that differ between two jars: classes by top-level class name, the rest by path.

    `stamps` is what `restamped` found in them.
    """
    old, new = all_files(old_jar), all_files(new_jar)
    kinds = {
        "added": set(new) - set(old),
        "removed": set(old) - set(new),
        "changed": {name for name in set(old) & set(new) if old[name] != new[name]} - set(stamps),
    }
    out = {
        "compared": len(set(old) | set(new)),
        "restamped": {"data_versions": sorted(set(stamps.values())), "templates": len(stamps)},
    }
    for kind, names in kinds.items():
        classes = {}
        for name in sorted(names):
            if name.endswith(".class"):
                classes.setdefault(name[: -len(".class")].split("$")[0], []).append(name.rsplit("/", 1)[-1])
        out[kind] = {
            "classes": classes,
            "files": sorted(name for name in names if not name.endswith(".class")),
        }
    return out


def group(names):
    """Group paths by their first two folders below the namespace."""
    out = {}
    for name in sorted(names):
        parts = name.split("/")
        # data/minecraft/<kind>/[<sub>/]file -> <root>/<kind>[/<sub>]
        key = "/".join([parts[0]] + parts[2:4] if len(parts) > 4 else [parts[0], parts[2]])
        out.setdefault(key, []).append("/".join(parts[2:]))
    return out


def compare(old_client, old_reports, new_client, new_reports, skip=()):
    old_regs, new_regs = registries(old_reports), registries(new_reports)
    regs = {}
    for name in sorted(set(old_regs) | set(new_regs)):
        old, new = old_regs.get(name, set()), new_regs.get(name, set())
        added, removed = sorted(new - old), sorted(old - new)
        if name not in old_regs:
            regs[name] = {"new_registry": True, "added": added}
        elif name not in new_regs:
            regs[name] = {"removed_registry": True, "removed": removed}
        elif added or removed:
            regs[name] = {"added": added, "removed": removed}

    old_states, new_states = block_states(old_reports), block_states(new_reports)
    changed_states = {
        name: {"old": old_states[name], "new": new_states[name]}
        for name in sorted(set(old_states) & set(new_states))
        if old_states[name] != new_states[name]
    }
    new_block_states = {name: new_states[name] for name in sorted(set(new_states) - set(old_states))}

    old_files, new_files = jar_files(old_client), jar_files(new_client)
    added = group(set(new_files) - set(old_files))
    removed = group(set(old_files) - set(new_files))
    changed = group(
        name
        for name in (set(old_files) & set(new_files)) - set(skip)
        if old_files[name] and old_files[name] != new_files[name]
    )
    return {
        "old": {"client_sha1": sha1(old_client)},
        "new": {"client_sha1": sha1(new_client)},
        "registries": regs,
        "new_block_states": new_block_states,
        "changed_block_states": changed_states,
        "files_added": added,
        "files_removed": removed,
        "files_changed": changed,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--old-client", required=True, type=Path)
    parser.add_argument("--old-reports", required=True, type=Path)
    parser.add_argument("--new-client", required=True, type=Path)
    parser.add_argument("--new-reports", required=True, type=Path)
    parser.add_argument("--old-name", default="Minecraft Java Edition 26.3")
    parser.add_argument("--new-name", default="Minecraft Java Edition 26.4")
    parser.add_argument("--every-file", action="store_true", help="also compare every file of both jars by content")
    parser.add_argument("--old-server", type=Path, help="with --every-file: the old server's unpacked jar")
    parser.add_argument("--new-server", type=Path, help="with --every-file: the new server's unpacked jar")
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if args.every_file and not (args.old_server and args.new_server):
        parser.error("--every-file needs --old-server and --new-server")
    stamps = restamped(args.old_client, args.new_client) if args.every_file else {}
    diff = compare(args.old_client, args.old_reports, args.new_client, args.new_reports, stamps)
    if args.every_file:
        diff["every_file"] = {
            "client": every_file(args.old_client, args.new_client, stamps),
            "server": every_file(args.old_server, args.new_server, restamped(args.old_server, args.new_server)),
        }
    diff["old"]["reference"] = args.old_name
    diff["new"]["reference"] = args.new_name
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(diff, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
