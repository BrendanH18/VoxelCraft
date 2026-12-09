#!/usr/bin/env python3
"""Compare the blocks of two Java versions' structure templates (v1.9 Track 5).

`tools/compare_java_versions.py` lists every structure template 26.4
rewrote, because 26.4 changed every template's data version and the way
fluid states are written. This reads both versions' server artifacts and
compares what a template places: its size, each block's position, block
id and properties (fluid properties and the `waterlogged` flag compared
by what they mean, not how they are written), its block entities' ids and
its jigsaw connectors' names, targets and pools,
and lists only the templates whose layout really changed, with the
positions that differ. Names and coordinates only: no template is copied.

    python3 tools/compare_java_structure_templates.py server-26.3.jar server-26.4.jar \\
        --output target/structure-template-diff.json
"""

import argparse
import gzip
import hashlib
import io
import json
import struct
import zipfile
from pathlib import Path

SERVERS = {
    "33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c": "26.3",
    "61082a6d523bb729ae1e775a0c3c74bdee576c27": "26.4",
}


class Reader:
    """A minimal big-endian NBT reader."""

    def __init__(self, data):
        self.data = data
        self.at = 0

    def take(self, n):
        out = self.data[self.at : self.at + n]
        self.at += n
        return out

    def unpack(self, fmt):
        size = struct.calcsize(fmt)
        return struct.unpack(">" + fmt, self.take(size))[0]

    def string(self):
        return self.take(self.unpack("H")).decode("utf-8", "replace")

    def payload(self, tag):
        if tag == 1:
            return self.unpack("b")
        if tag == 2:
            return self.unpack("h")
        if tag == 3:
            return self.unpack("i")
        if tag == 4:
            return self.unpack("q")
        if tag == 5:
            return self.unpack("f")
        if tag == 6:
            return self.unpack("d")
        if tag == 7:
            return self.take(self.unpack("i"))
        if tag == 8:
            return self.string()
        if tag == 9:
            inner = self.unpack("b")
            return [self.payload(inner) for _ in range(self.unpack("i"))]
        if tag == 10:
            out = {}
            while True:
                inner = self.unpack("b")
                if inner == 0:
                    return out
                name = self.string()
                out[name] = self.payload(inner)
        if tag == 11:
            return [self.unpack("i") for _ in range(self.unpack("i"))]
        if tag == 12:
            return [self.unpack("q") for _ in range(self.unpack("i"))]
        raise ValueError(f"unknown NBT tag {tag}")

    def root(self):
        tag = self.unpack("b")
        self.string()
        return self.payload(tag)


def state_key(state):
    """A palette entry as `id[k=v,...]`, with fluid encodings normalised."""
    # Both versions write `id` and `properties` (older templates `Name`
    # and `Properties`).
    name = state.get("id", state.get("Name", ""))
    props = dict(state.get("properties", state.get("Properties", {})))
    # 26.4 writes fluids as `level`/`source` where 26.3 wrote `falling`.
    props.pop("falling", None)
    props.pop("source", None)
    if name in ("minecraft:water", "minecraft:lava") and props.get("level") == "8":
        props["level"] = "0"
    inner = ",".join(f"{k}={v}" for k, v in sorted(props.items()))
    return f"{name}[{inner}]" if inner else name


def blocks(nbt):
    palettes = nbt.get("palette") or (nbt.get("palettes") or [[]])[0]
    keys = [state_key(s) for s in palettes]
    out = {}
    for b in nbt.get("blocks", []):
        pos = tuple(b["pos"])
        tag = b.get("nbt", {})
        entity = tag.get("id", "")
        if entity == "minecraft:jigsaw":
            # A connector's name, target and pool decide how pieces join.
            entity += " " + " ".join(f"{k}={tag.get(k, '')}" for k in ("name", "target", "pool"))
        out[pos] = keys[b["state"]] + (f" {{{entity}}}" if entity else "")
    return tuple(nbt.get("size", [])), out


def templates(server):
    data = server.read_bytes()
    version = SERVERS.get(hashlib.sha1(data).hexdigest())
    if version is None:
        raise ValueError(f"{server}: not a pinned official 26.3 or 26.4 server artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read(f"META-INF/versions/{version}/server-{version}.jar")
    out = {}
    with zipfile.ZipFile(io.BytesIO(data)) as jar:
        for name in jar.namelist():
            if name.startswith("data/minecraft/structure/") and name.endswith(".nbt"):
                raw = gzip.decompress(jar.read(name))
                out[name[len("data/minecraft/structure/") : -len(".nbt")]] = blocks(Reader(raw).root())
    return version, out


def compare(old_server, new_server):
    old_version, old = templates(old_server)
    new_version, new = templates(new_server)
    changed = {}
    for name in sorted(set(old) | set(new)):
        if name not in old or name not in new:
            changed[name] = {"added" if name in new else "removed": True}
            continue
        (old_size, a), (new_size, b) = old[name], new[name]
        diff = []
        for pos in sorted(set(a) | set(b)):
            if a.get(pos) != b.get(pos):
                diff.append({"pos": list(pos), old_version: a.get(pos), new_version: b.get(pos)})
        if diff or old_size != new_size:
            changed[name] = {"size": [list(old_size), list(new_size)], "blocks": diff}
    return {
        "reference": {"old": old_version, "new": new_version, "templates": len(new)},
        "changed": changed,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("old", type=Path, help="the older official server.jar")
    parser.add_argument("new", type=Path, help="the newer official server.jar")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(compare(args.old, args.new), indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
