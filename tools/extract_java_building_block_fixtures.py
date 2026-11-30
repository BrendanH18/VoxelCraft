#!/usr/bin/env python3
"""Extract the v1.0 second gap round's building-block facts (track R4) from
the Java 26.3 jar.

Compiles `JavaBuildingBlockVectors.java` against the verified official server
jar and its bundled libraries and runs it after `Bootstrap.bootStrap()`: every
block's `FireBlock` ignite and burn odds and `ignitedByLava`, whether its
states carry `WATERLOGGED` (and which fluid interfaces its class implements),
and which sides fences, walls and panes join it on. From the jar's bytecode it
checks the `FireBlock.tick` constants the game uses, and from its biome data
the biomes with `minecraft:gameplay/increased_fire_burnout`. Needs `javac`,
`java` and `javap` (JDK 25) on `PATH`. Never reads VoxelCraft source; nothing
decompiled or copied is written.
"""

import argparse
import hashlib
import io
import json
import re
import subprocess
import tempfile
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1

HARNESS = Path(__file__).with_name("JavaBuildingBlockVectors.java")
BIOMES = "data/minecraft/worldgen/biome/"


def run_harness(bundle, inner, root):
    server = root / "server.jar"
    server.write_bytes(inner)
    libraries = []
    for name in bundle.namelist():
        if name.startswith("META-INF/libraries/") and name.endswith(".jar"):
            target = root / "libraries" / Path(name).name
            target.parent.mkdir(exist_ok=True)
            target.write_bytes(bundle.read(name))
            libraries.append(str(target))
    classpath = ":".join([str(server), *libraries])
    classes = root / "classes"
    classes.mkdir()
    subprocess.run(
        ["javac", "-nowarn", "-Xlint:-deprecation", "-cp", classpath, "-d", str(classes), str(HARNESS)], check=True
    )
    result = subprocess.run(
        ["java", "-cp", f"{classes}:{classpath}", "JavaBuildingBlockVectors"],
        capture_output=True,
        text=True,
        cwd=root,
    )
    if result.returncode != 0:
        raise RuntimeError("JavaBuildingBlockVectors failed:\n" + result.stdout[-2000:] + result.stderr[-4000:])
    # The server's logger prefixes standard output with a timestamp; only the
    # oracle's JSON lines matter.
    lines = [re.sub(r"^\[[^]]*\] \[[^]]*\]: \[STDOUT\]: ", "", line) for line in result.stdout.splitlines()]
    return [json.loads(line) for line in lines if line.startswith('{"type"')]


def method(code, name):
    """One method's bytecode from `javap -c -p` output."""
    for block in code.split("\n\n"):
        head = block.strip().split("\n")[0]
        if re.search(rf"\s{name}\(", " " + head):
            return block
    raise ValueError(f"no method {name}")


def fire_rules(server):
    """The `FireBlock.tick` constants VoxelCraft's fire uses, checked in bytecode."""
    code = subprocess.check_output(
        ["javap", "-classpath", str(server), "-c", "-p", "net.minecraft.world.level.block.FireBlock"], text=True
    )
    delay = method(code, "getFireTickDelay")
    tick = method(code, "tick")
    burn_out = method(code, "checkBurnOut")
    ints = [int(v) for v in re.findall(r"(?:bipush|sipush)\s+(-?\d+)", tick)]
    floats = [float(v) for v in re.findall(r"// float ([0-9.]+)f", tick)]
    checks = {
        "tick delay 30 + nextInt(10)": re.findall(r"(?:bipush|sipush)\s+(\d+)", delay) == ["30", "10"],
        "rain 0.2 + 0.03 x age": floats[:2] == [0.2, 0.03],
        "burn-out chances 300 and 250, humid -50": [v for v in ints if v in (300, 250, -50)][:5]
        == [-50, 300, 300, 250, 250],
        "spread rate 100 + 100 per level above the first": ints.count(100) >= 2,
        "spread odds (ignite + 40 + 7 x difficulty) / (age + 30)": all(v in ints for v in (40, 7, 30)),
        "age 15 burns out one time in four": 15 in ints and "iconst_4" in tick,
        "burn-out fire age + nextInt(5) / 4, new fire chance nextInt(age + 10) < 5": all(
            re.search(rf"(?:iconst_|bipush\s+){v}\b", burn_out) for v in (10, 5, 4)
        ),
    }
    failed = [k for k, ok in checks.items() if not ok]
    if failed:
        raise ValueError(f"FireBlock bytecode changed: {failed}")
    return sorted(checks)


def connection(line):
    """A block's masks, `[oak fence, nether brick fence, wall, pane]`."""
    if "all" in line:
        return {"all": line["all"]}
    return {"props": line["props"], "cases": dict(sorted(line["cases"].items()))}


def group(connect):
    """One entry per distinct connection rule, listing the blocks that share it."""
    groups = {}
    for block, rule in sorted(connect.items()):
        key = json.dumps(rule, sort_keys=True)
        groups.setdefault(key, dict(rule, blocks=[]))["blocks"].append(block)
    return sorted(groups.values(), key=lambda g: g["blocks"][0])


def extract(server_path):
    data = server_path.read_bytes()
    if hashlib.sha1(data).hexdigest() != SERVER_SHA1:
        raise ValueError("not the pinned official Java 26.3 server artifact")
    with zipfile.ZipFile(io.BytesIO(data)) as bundle:
        inner = bundle.read("META-INF/versions/26.3/server-26.3.jar")
        with tempfile.TemporaryDirectory(prefix="voxelcraft-java-building-blocks-") as temporary:
            root = Path(temporary)
            lines = run_harness(bundle, inner, root)
            rules = fire_rules(root / "server.jar")
    with zipfile.ZipFile(io.BytesIO(inner)) as jar:
        burnout = sorted(
            Path(name).stem
            for name in jar.namelist()
            if name.startswith(BIOMES)
            and name.endswith(".json")
            and json.loads(jar.read(name)).get("attributes", {}).get("minecraft:gameplay/increased_fire_burnout")
        )
    fire, lava, wet = {}, [], {}
    water = {"waterlogged": [], "bucket_pickup": [], "liquid_container": []}
    connect = {}
    summary = None
    for line in lines:
        kind = line.pop("type")
        if kind == "fire":
            block = line["block"]
            if line["ignite"] or line["burn"]:
                fire[block] = [line["ignite"], line["burn"]]
            if line["lava"]:
                lava.append(block)
            if line.get("wet_ignite") or line.get("wet_burn"):
                wet[block] = [line["wet_ignite"], line["wet_burn"]]
        elif kind == "water":
            for key in water:
                if line[key]:
                    water[key].append(line["block"])
            if line["simple_waterlogged"] and not line["waterlogged"]:
                raise ValueError(f"{line['block']}: SimpleWaterloggedBlock without WATERLOGGED")
        elif kind == "connect":
            connect[line["block"]] = connection(line)
        elif kind == "summary":
            summary = line
    if summary is None or len(connect) != summary["blocks"] or len(fire) < 100 or wet or len(burnout) < 5:
        raise ValueError("unexpected harness output")
    return {
        "reference": "Minecraft Java Edition 26.3",
        "server_sha1": SERVER_SHA1,
        "sources": [
            "tools/JavaBuildingBlockVectors.java run against the jar after Bootstrap.bootStrap(), for every block "
            "in BuiltInRegistries.BLOCK: FireBlock.getIgniteOdds/getBurnOdds (the maps FireBlock.bootStrap fills) "
            "on the default and waterlogged states and BlockStateBase.ignitedByLava; WATERLOGGED in the state "
            "definition and SimpleWaterloggedBlock, BucketPickup and LiquidBlockContainer; FenceBlock.connectsTo "
            "(oak and nether brick fences), WallBlock.connectsTo (cobblestone wall) and IronBarsBlock.attachsTo "
            "(glass pane) with BlockStateBase.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, side) for "
            "every state",
            "FireBlock.tick, getFireTickDelay and checkBurnOut bytecode (javap -c -p)",
            BIOMES + "*.json attributes minecraft:gameplay/increased_fire_burnout",
        ],
        "summary": {"blocks": summary["blocks"]},
        "fire": dict(sorted(fire.items())),
        "ignited_by_lava": sorted(lava),
        "fire_rules": rules,
        "increased_fire_burnout": burnout,
        "water": {k: sorted(v) for k, v in water.items()},
        "connection_masks": "[oak fence, nether brick fence, cobblestone wall, glass pane]; in each, bit 0: the "
        "neighbour is north of the connector, bit 1 east, bit 2 south, bit 3 west",
        "connect": group(connect),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.write_text(json.dumps(extract(args.server), indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
