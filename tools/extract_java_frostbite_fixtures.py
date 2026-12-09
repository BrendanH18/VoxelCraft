#!/usr/bin/env python3
"""Extract the frostbite facts of v1.9 Track 4 from the pinned Java 26.4 jars.

Covers `EntityTypes.FROSTBITE` (category, size, eye height, passenger and
riding offsets, `notInPeaceful`), the static constants of `Frostbite`,
`RangedZombie`, `Zombie` and `ConversionTracker`, the
`entities/frostbite` loot table, every entity type tag that names the
frostbite (expanded) with the `frostbite_preferred_weapons` item tag, every
biome's `monster` spawn list (26.4 adds the frostbite and more strays to
the frozen biomes and adds the ice caves), and the spawn egg's English name
and two colours (the means of a two-cluster split of
`textures/item/frostbite_spawn_egg.png`, as `extract_java_creative_fixtures`
does for 26.3's eggs).

Usage, on a Boat sandbox with javap:

    python3 tools/extract_java_frostbite_fixtures.py server-26.4.jar client-26.4.jar \
        --output tests/fixtures/java/26.4/frostbite.json

Both jars are checked against their SHA-1. Unknown bytecode forms fail
rather than regenerating a guessed fixture. No VoxelCraft source or
existing fixture is consulted.
"""

import argparse
import hashlib
import io
import json
import subprocess
import tempfile
import zipfile
from pathlib import Path

from extract_java_creative_fixtures import egg_colours, png_rgba
from extract_java_gen5_fixtures import strip
from extract_java_item_component_fixtures import SERVERS
from extract_java_new_mob_fixtures import constants, number, ops

VERSION = "26.4"
CLIENT_SHA1 = "4c2bf9e253762186ec9d85a4583ace96caa2a82e"
ZOMBIE = "world.entity.monster.zombie."


def entity_type(code):
    """The `EntityType.Builder` calls that make `FROSTBITE`."""
    listing = ops(code)
    start = next(i for i, op in enumerate(listing) if "EntityTypeIds.FROSTBITE:" in op)
    end = next(i for i in range(start, len(listing)) if "putstatic" in listing[i] and "Field FROSTBITE:" in listing[i])
    part = listing[start:end]
    category = next(op.split("MobCategory.")[1].split(":")[0] for op in part if "MobCategory." in op)

    def before(call, count):
        i = next(i for i, op in enumerate(part) if f"{call}:" in op)
        values = [number(op) for op in part[i - count : i]]
        if any(v is None for v in values):
            raise ValueError(f"unrecognized {call} arguments")
        return values

    def varargs(call):
        """A one-element `float...` argument: `newarray float`, then the
        value, `fastore` and the call."""
        i = next(i for i, op in enumerate(part) if f"{call}:" in op)
        if not (part[i - 1] == "fastore" and part[i - 5] == "newarray float" and part[i - 6] == "iconst_1"):
            raise ValueError(f"unrecognized {call} arguments")
        value = number(part[i - 2])
        if value is None:
            raise ValueError(f"unrecognized {call} argument")
        return [value]

    width, height = before("sized", 2)
    return {
        "category": category.lower(),
        "width": float(width),
        "height": float(height),
        "eye_height": float(before("eyeHeight", 1)[0]),
        "passenger_attachment": float(varargs("passengerAttachments")[0]),
        "riding_offset": float(before("ridingOffset", 1)[0]),
        "client_tracking_range": int(before("clientTrackingRange", 1)[0]),
        "not_in_peaceful": any("notInPeaceful:" in op for op in part),
    }


def monster_count(value):
    """A spawn entry's `count`: a number or a uniform range, as (min, max)."""
    if isinstance(value, int):
        return value, value
    if value.get("type") == "minecraft:uniform":
        return value["min_inclusive"], value["max_inclusive"]
    raise ValueError(f"unrecognized spawn count {value}")


def extract(server, client):
    data = server.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVERS[VERSION]:
        raise ValueError(f"not the pinned official Java {VERSION} server artifact")
    client_data = client.read_bytes()
    if hashlib.sha1(client_data).hexdigest() != CLIENT_SHA1:
        raise ValueError(f"not the pinned official Java {VERSION} client artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundler:
        data = bundler.read(f"META-INF/versions/{VERSION}/server-{VERSION}.jar")
    with tempfile.TemporaryDirectory(prefix="voxelcraft-java-frostbite-") as temporary:
        path = Path(temporary) / "reference.jar"
        path.write_bytes(data)

        def inspect(name):
            return subprocess.check_output(
                ["javap", "-classpath", str(path), "-c", "-p", "-constants", "net.minecraft." + name], text=True
            )

        consts = {
            "frostbite": constants(inspect(ZOMBIE + "Frostbite")),
            "ranged_zombie": constants(inspect(ZOMBIE + "RangedZombie")),
            "zombie": constants(inspect(ZOMBIE + "Zombie")),
            "conversion_tracker": constants(inspect("world.entity.ConversionTracker")),
        }
        kind = entity_type(inspect("world.entity.EntityTypes"))

    with zipfile.ZipFile(io.BytesIO(data)) as jar:

        def read(name):
            return json.loads(jar.read(name))

        def expand(kind, name):
            out = []
            for value in read(f"data/minecraft/tags/{kind}/{name}.json")["values"]:
                value = value["id"] if isinstance(value, dict) else value
                if value.startswith("#"):
                    out.extend(expand(kind, strip(value[1:])))
                else:
                    out.append(strip(value))
            return out

        prefix = "data/minecraft/tags/entity_type/"
        entity_tags = {}
        for name in sorted(n for n in jar.namelist() if n.startswith(prefix) and n.endswith(".json")):
            tag = name[len(prefix) : -len(".json")]
            members = expand("entity_type", tag)
            if "frostbite" in members:
                entity_tags[tag] = members
        loot = read("data/minecraft/loot_table/entities/frostbite.json")
        loot.pop("random_sequence", None)
        spawns = {}
        prefix = "data/minecraft/worldgen/biome/"
        for name in sorted(n for n in jar.namelist() if n.startswith(prefix) and n.endswith(".json")):
            attribute = read(name).get("attributes", {}).get("minecraft:gameplay/natural_mob_spawns")
            if not attribute or attribute.get("modifier") != "overlay":
                raise ValueError(f"unexpected spawn attribute in {name}")
            monsters = attribute["argument"]["spawns_by_category"].get("monster", [])
            spawns[name[len(prefix) : -len(".json")]] = [
                {
                    "type": strip(e["type"]),
                    "weight": e["weight"],
                    "min": monster_count(e["count"])[0],
                    "max": monster_count(e["count"])[1],
                }
                for e in monsters
            ]
        item_tag = expand("item", "frostbite_preferred_weapons")

    with zipfile.ZipFile(io.BytesIO(client_data)) as jar:
        lang = json.loads(jar.read("assets/minecraft/lang/en_us.json"))
        base, spots = egg_colours(png_rgba(jar.read("assets/minecraft/textures/item/frostbite_spawn_egg.png")))

    return {
        "reference": f"Minecraft Java Edition {VERSION}",
        "server_sha1": SERVERS[VERSION],
        "client_sha1": CLIENT_SHA1,
        "sources": [
            "net.minecraft.world.entity.EntityTypes (FROSTBITE)",
            "net.minecraft.world.entity.monster.zombie.Frostbite, RangedZombie and Zombie (constants)",
            "net.minecraft.world.entity.ConversionTracker (constants)",
            "data/minecraft/loot_table/entities/frostbite.json",
            "data/minecraft/tags/entity_type (every tag naming the frostbite, expanded)",
            "data/minecraft/tags/item/frostbite_preferred_weapons.json",
            "data/minecraft/worldgen/biome (every biome's monster spawns)",
            "client assets/minecraft/textures/item/frostbite_spawn_egg.png and lang/en_us.json",
        ],
        "entity_type": kind,
        "name": lang["entity.minecraft.frostbite"],
        "constants": consts,
        "loot_table": loot,
        "entity_type_tags": entity_tags,
        "preferred_weapons": item_tag,
        "monster_spawns": spawns,
        "spawn_egg": {
            "item": "frostbite_spawn_egg",
            "name": lang["item.minecraft.frostbite_spawn_egg"],
            "base": base,
            "spots": spots,
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("server", type=Path)
    parser.add_argument("client", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(extract(args.server, args.client), indent=2, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
