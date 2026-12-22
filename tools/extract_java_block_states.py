#!/usr/bin/env python3
"""Extract every block's state properties, their values and the default state.

Reads `reports/blocks.json` from the official data generator
(`--reports`) and groups the blocks that share the same properties and
defaults. Each property's values keep the generator's order, and the
properties of a block are in the order the generator lists them in.
"""

import argparse
import hashlib
import json
from pathlib import Path

# The server (the bundler) each reference release's reports were made with.
SERVERS = {
    "26.4.1": "20079a472e74225dc17f924ae69eb7710b372f58",
}


def definition(name, block):
    """A block's properties as `(name, default, values)`, its states checked."""
    properties = block.get("properties", {})
    states = block["states"]
    defaults = [s for s in states if s.get("default")]
    if len(defaults) != 1:
        raise ValueError(f"{name} has {len(defaults)} default states")
    default = defaults[0].get("properties", {})
    if set(default) != set(properties):
        raise ValueError(f"{name}'s default state lacks a property")
    count = 1
    for values in properties.values():
        count *= len(values)
    if count != len(states) or len({json.dumps(s.get("properties", {})) for s in states}) != count:
        raise ValueError(f"{name} has {len(states)} states, not {count}")
    return tuple((key, default[key], tuple(values)) for key, values in properties.items())


def extract(server, reports, version):
    digest = hashlib.sha1(server.read_bytes()).hexdigest()
    if digest != SERVERS[version]:
        raise ValueError(f"not the pinned official Java {version} server artifact")
    blocks = json.loads((reports / "blocks.json").read_text())
    groups = {}
    for name in sorted(blocks):
        namespace, _, path = name.partition(":")
        if namespace != "minecraft":
            raise ValueError(f"{name} is no vanilla block")
        groups.setdefault(definition(name, blocks[name]), []).append(path)
    return {
        "reference": f"Minecraft Java Edition {version}",
        "server_sha1": digest,
        "source": "the data generator's reports/blocks.json",
        "definitions": [
            {
                "properties": {key: {"default": default, "values": list(values)} for key, default, values in group},
                "blocks": names,
            }
            for group, names in sorted(groups.items(), key=lambda item: item[1][0])
        ],
    }


def compact(data):
    """JSON with one line for each property and for each group's blocks."""
    lines = ["{"]
    for key in ("reference", "server_sha1", "source"):
        lines.append(f" {json.dumps(key)}: {json.dumps(data[key])},")
    lines.append(' "definitions": [')
    groups = []
    for group in data["definitions"]:
        rows = [f"    {json.dumps(k)}: {json.dumps(v)}" for k, v in group["properties"].items()]
        properties = "{\n" + ",\n".join(rows) + "\n   }" if rows else "{}"
        groups.append(f'  {{\n   "properties": {properties},\n   "blocks": {json.dumps(group["blocks"])}\n  }}')
    lines.append(",\n".join(groups))
    lines.append(" ]")
    lines.append("}")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path, help="the official server.jar of --version")
    parser.add_argument("reports", type=Path, help="the data generator's reports directory")
    parser.add_argument("--version", choices=sorted(SERVERS), default="26.4.1")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(compact(extract(args.server, args.reports, args.version)))


if __name__ == "__main__":
    main()
