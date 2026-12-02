#!/usr/bin/env python3
"""Trace walking mobs tick by tick on the vanilla Java 26.3 server.

v1.2 Track 3 (MOB-02a, MOB-02c, PLY-05a). Unpacks the pinned official
server jar (its bundled libraries and `server-26.3.jar`), compiles
`tools/java_ground_walks/GroundWalkTrace.java` against them and runs it:
the harness starts the server in its own JVM, freezes the tick, builds each
scene below, spawns the scene's mob with its goals removed, starts its
navigation (`PathNavigation.moveTo`) or gives it an impulse, and ticks only
that mob, recording the server's own positions, motions and yaws. The
result is `tests/fixtures/java/26.3/ground_walks.json`, which
`src/entity/mob/ground/tests.rs` replays through VoxelCraft's ground movement.

Needs `java` and `javac` from JDK 25 or newer (the 26.3 server's
requirement) on `PATH`. Run it on a Boat sandbox, never on the owner's
machines. It accepts Mojang's EULA for the scratch server it starts, as
`tools/java_server_trace.py` does.
"""

import argparse
import hashlib
import json
import subprocess
import tempfile
import urllib.request
import zipfile
from pathlib import Path

from extract_java_item_fixtures import SERVER_SHA1

SOURCE = f"https://piston-data.mojang.com/v1/objects/{SERVER_SHA1}/server.jar"
HARNESS = Path(__file__).resolve().parent / "java_ground_walks" / "GroundWalkTrace.java"
OUTPUT = Path(__file__).resolve().parent.parent / "tests" / "fixtures" / "java" / "26.3" / "ground_walks.json"
PROPERTIES = """online-mode=false
level-type=minecraft\\:flat
generate-structures=false
spawn-protection=0
view-distance=3
simulation-distance=3
spawn-monsters=false
spawn-animals=false
max-tick-time=-1
sync-chunk-writes=false
"""


def band(x0):
    """A scene's cleared area and stone floor (y 98 and 99) from `x0`."""
    area = [[x0, 96, -10], [x0 + 30, 108, 10]]
    floor = ["minecraft:stone", [x0, 98, -10], [x0 + 30, 99, 10]]
    return area, floor


def walk(name, kind, x0, start, to, fills=(), ticks=60, speed=1.0, yrot=0.0, events=()):
    area, floor = band(x0)
    return {
        "name": name,
        "kind": kind,
        "area": area,
        "fills": [floor, *fills],
        "pos": start,
        "yrot": yrot,
        "ticks": ticks,
        "events": [{"tick": 0, "do": "move_to", "to": to, "speed": speed}, *events] if to else list(events),
    }


SCENES = [
    # A zombie crossing flat ground, turning from +Z to +X on the way.
    walk("zombie_flat", "minecraft:zombie", 0, [2.5, 100.0, 0.5], [12.5, 100.0, 0.5], ticks=110),
    # Around the end of a two-high wall: the path's corner.
    walk(
        "zombie_corner",
        "minecraft:zombie",
        40,
        [42.5, 100.0, 0.5],
        [51.5, 100.0, 1.5],
        fills=[["minecraft:stone", [46, 100, -3], [46, 101, 3]]],
        ticks=130,
    ),
    # Up onto a block: `MoveControl`'s jump.
    walk(
        "zombie_step",
        "minecraft:zombie",
        80,
        [82.5, 100.0, 0.5],
        [92.5, 101.0, 0.5],
        fills=[["minecraft:stone", [86, 100, -10], [110, 100, 10]]],
        ticks=100,
    ),
    # Up onto bottom slabs: `maxUpStep`, no jump.
    walk(
        "zombie_slab",
        "minecraft:zombie",
        120,
        [122.5, 100.0, 0.5],
        [132.5, 100.0, 0.5],
        fills=[["minecraft:smooth_stone_slab", [126, 100, -10], [150, 100, 10]]],
        ticks=100,
    ),
    # Knocked back while standing: `travel`'s friction after the impulse.
    walk(
        "zombie_knockback",
        "minecraft:zombie",
        160,
        [162.5, 100.0, 0.5],
        None,
        ticks=30,
        events=[{"tick": 2, "do": "knockback", "power": 0.4, "x": -1.0, "z": -0.25}],
    ),
    # Knocked back while walking a path, then walking on.
    walk(
        "zombie_knockback_walking",
        "minecraft:zombie",
        200,
        [202.5, 100.0, 0.5],
        [214.5, 100.0, 0.5],
        ticks=140,
        yrot=-90.0,
        events=[{"tick": 12, "do": "knockback", "power": 0.5, "x": 1.0, "z": 0.3}],
    ),
    # A cow on packed ice: `getFrictionInfluencedSpeed` and the ice's drag.
    walk(
        "cow_ice",
        "minecraft:cow",
        240,
        [242.5, 100.0, 0.5],
        [250.5, 100.0, 0.5],
        fills=[["minecraft:packed_ice", [240, 99, -10], [270, 99, 10]]],
        ticks=150,
        yrot=-90.0,
    ),
    # A strider walking across lava and coming to rest at its path's end
    # (MOB-02c).
    walk(
        "strider_lava",
        "minecraft:strider",
        280,
        [284.5, 99.5, 0.5],
        [290.5, 99.0, 0.5],
        fills=[["minecraft:lava", [283, 99, -6], [300, 99, 6]]],
        ticks=200,
        yrot=-90.0,
    ),
]


def unpack(jar, folder):
    """The class path of the bundled server: its libraries and the game."""
    with zipfile.ZipFile(jar) as bundle:
        joined = bundle.read("META-INF/classpath-joined").decode().split(";")
        versions = [line.split("\t")[2] for line in bundle.read("META-INF/versions.list").decode().splitlines()]
        for name in bundle.namelist():
            if name.startswith(("META-INF/libraries/", "META-INF/versions/")) and not name.endswith("/"):
                bundle.extract(name, folder)
    paths = [folder / "META-INF" / entry for entry in joined]
    paths += [folder / "META-INF" / "versions" / entry for entry in versions]
    return list(dict.fromkeys(str(p) for p in paths if p.suffix == ".jar" and p.exists()))


def fetch(cache):
    jar = cache / "server.jar"
    if not jar.exists():
        urllib.request.urlretrieve(SOURCE, jar)
    if hashlib.sha1(jar.read_bytes()).hexdigest() != SERVER_SHA1:
        raise SystemExit("not the pinned official Java 26.3 server artifact")
    return jar


def trace(jar, scenes):
    with tempfile.TemporaryDirectory(prefix="voxelcraft-ground-walks-") as temporary:
        folder = Path(temporary)
        classpath = unpack(jar, folder / "bundle")
        classes = folder / "classes"
        classes.mkdir()
        subprocess.run(
            ["javac", "-d", str(classes), "-cp", ":".join(classpath), str(HARNESS)],
            check=True,
        )
        spec = folder / "scenes.json"
        spec.write_text(json.dumps(scenes))
        run = folder / "server"
        run.mkdir()
        (run / "eula.txt").write_text("eula=true\n")
        (run / "server.properties").write_text(PROPERTIES)
        result = subprocess.run(
            [
                "java",
                "-Xmx2G",
                "--add-opens",
                "java.base/java.lang=ALL-UNNAMED",
                "-cp",
                ":".join([str(classes), *classpath]),
                "GroundWalkTrace",
                str(spec),
            ],
            cwd=run,
            capture_output=True,
            text=True,
            timeout=1800,
        )
        # The server's logger wraps standard output: "[...] [STDOUT]: TRACE {...}".
        lines = [line.split("TRACE ", 1)[1] for line in result.stdout.splitlines() if "TRACE {" in line]
        if result.returncode != 0 or len(lines) != len(scenes):
            log = "\n".join(line[:300] for line in (result.stdout + result.stderr).splitlines()[-60:])
            raise SystemExit(f"trace failed ({result.returncode}, {len(lines)} of {len(scenes)} scenes):\n{log}")
        return [json.loads(line) for line in lines]


def dump(fixture):
    """The fixture as JSON with one tick to a line."""
    lines = ["{"]
    lines += [f"  {json.dumps(key)}: {json.dumps(fixture[key])}," for key in ("source", "server_sha1", "harness")]
    lines.append('  "scenes": [')
    for i, scene in enumerate(fixture["scenes"]):
        lines.append("    {")
        for key, value in scene.items():
            if key != "trace":
                lines.append(f"      {json.dumps(key)}: {json.dumps(value)},")
        trace = scene["trace"]
        lines.append(
            f'      "trace": {{"name": {json.dumps(trace["name"])}, "path": {json.dumps(trace["path"])}, "ticks": ['
        )
        lines += [f"        {json.dumps(t)}," for t in trace["ticks"]]
        lines[-1] = lines[-1].rstrip(",")
        lines.append("      ]}")
        lines.append("    }," if i + 1 < len(fixture["scenes"]) else "    }")
    lines.append("  ]")
    lines.append("}")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cache", type=Path, default=Path("target/java"), help="where the server jar is kept")
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    args.cache.mkdir(parents=True, exist_ok=True)
    traces = trace(fetch(args.cache), SCENES)
    fixture = {
        "source": SOURCE,
        "server_sha1": SERVER_SHA1,
        "harness": "tools/java_ground_walks/GroundWalkTrace.java",
        "scenes": [dict(scene, trace=t) for scene, t in zip(SCENES, traces)],
    }
    args.output.write_text(dump(fixture))


if __name__ == "__main__":
    main()
