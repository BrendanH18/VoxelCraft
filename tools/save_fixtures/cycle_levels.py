"""Exercise the example archives with the desktop and two CLI players on Boat.

Run with cycle-levels.sh under scripts/boat-check.sh. Both launches use the
normal mods folder and a world pack. Only the first builds the rooms.
Use --archives-only to export the ZIP files without a game build or display.
"""

import argparse
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ADDRESS = "127.0.0.1:4255"
ROOM = "workshop:rooms/blue_floor"
RING = "high_meadow:observatory"
# Both are off the arrival points. Amber can still reach the switch from here.
STOPS = {"Amber": (0.875, 64, 0.5), "Iris": (4.125, 64, 8.75)}


def package(out, example, manifest):
    """Keep the manifest at the archive root, with no enclosing directory."""
    source = ROOT / "examples" / example
    path = out / (source.name + ".zip")
    files = {manifest: source / manifest}
    for p in sorted((source / "data").rglob("*")):
        if p.is_file() and not p.is_symlink() and p.suffix in (".json", ".mcfunction"):
            files[p.relative_to(source).as_posix()] = p
    for license_name in ("LICENSE-MIT", "LICENSE-APACHE"):
        files[license_name] = ROOT / license_name
    with tempfile.TemporaryDirectory(dir=out) as temporary:
        candidate = Path(temporary) / path.name
        with zipfile.ZipFile(candidate, "w") as archive:
            for name, file in files.items():
                info = zipfile.ZipInfo(name)
                info.create_system = 3  # Unix permissions and fixed timestamps on every host.
                info.external_attr = 0o100644 << 16
                archive.writestr(info, file.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)
        with zipfile.ZipFile(candidate) as archive:
            assert set(archive.namelist()) == set(files)
            for name, file in files.items():
                assert archive.read(name) == file.read_bytes(), name
        candidate.replace(path)
    print(f"Verified {path.name} with {len(files)} files and {manifest} at the root.")
    return path


def request(client, player, command):
    reply = subprocess.run(
        [client, "--connect", ADDRESS, "--player", player, command],
        capture_output=True,
        text=True,
        timeout=30,
    )
    if not reply.stdout:
        raise ConnectionError(reply.stderr)
    result = json.loads(reply.stdout)
    if not result["ok"]:
        raise ValueError(f"{player} {command} failed. {result['error']}")
    return result


def wait_for(client, player, dimension, game):
    """A traveller has no current world until the arrival chunks are ready."""
    deadline = time.monotonic() + 240
    last = None
    while time.monotonic() < deadline:
        if game.poll() is not None:
            raise RuntimeError(f"Game exited with {game.returncode}")
        try:
            state = request(client, player, "observe")["state"]
        except ConnectionError as exc:
            last = str(exc)
        except ValueError as exc:
            if "travelling" not in str(exc):
                raise
            last = str(exc)
        else:
            last = (state["dimension"], state["position"], state["loaded"])
            if state["dimension"] == dimension and state["loaded"]:
                print(player, "arrived at", dimension, state["position"])
                return state
        time.sleep(0.25)
    raise RuntimeError(f"{player} did not reach {dimension}, last observation {last}")


def backup_and_load(game, data):
    """Opening a saved custom level brings up the experimental settings prompt."""
    deadline = time.monotonic() + 180
    log = data / "voxelcraft.log"
    while time.monotonic() < deadline:
        if game.poll() is not None:
            raise RuntimeError(f"Game exited before the backup prompt with {game.returncode}")
        # Wait for log rotation before reading. The first session can show a title screen too.
        if (
            (data / "voxelcraft.previous.log").exists()
            and log.exists()
            and "uploaded the title panorama" in log.read_text(errors="replace")
        ):
            # At 960x540 and default GUI scale, the centre of Create Backup and Load.
            (window,) = subprocess.check_output(
                ["xdotool", "search", "--onlyvisible", "--pid", str(game.pid)], text=True
            ).split()
            subprocess.run(["xdotool", "mousemove", "--window", window, "320", "274", "click", "1"], check=True)
            return
        time.sleep(0.25)
    raise RuntimeError("The experimental settings prompt did not appear")


def contents(folder):
    return {
        p.relative_to(folder): p.read_bytes() for p in folder.rglob("*") if p.is_file() and p.name != "session.lock"
    }


@contextmanager
def host(binary, data, first):
    args = [
        binary,
        "--data-dir",
        data,
        "--world",
        "journey",
        "--no-update-check",
        "--mute",
        "--rd",
        "2",
        "--size",
        "960x540",
        "--agent-listen",
        ADDRESS,
        "--agent-cheats",
    ]
    if first:
        args += ["--creative", "--allow-commands", "--seed", "42", "--world-type", "flat"]
    with subprocess.Popen(args) as game:
        try:
            if not first:
                backup_and_load(game, data)
            yield game
            # Close only this game on the private X display, like the save compatibility check.
            windows = subprocess.check_output(["xdotool", "search", "--pid", str(game.pid)], text=True).split()
            subprocess.run([sys.executable, Path(__file__).with_name("close_window.py"), *windows], check=True)
            if game.wait(timeout=120):
                raise RuntimeError(f"Failed to close the game, status {game.returncode}")
        finally:
            if game.poll() is None:
                game.kill()
    print("Desktop closed normally.")


def cycle(binaries, data, first):
    client = binaries / "voxelcraft-agent"

    def check_block(player, where, block):
        result = request(client, player, f"execute if block {where} {block}")
        assert "Test passed" in result["message"], result

    with host(binaries / "voxelcraft", data, first) as game:
        if first:
            for player, visit in [("Amber", "workshop"), ("Iris", "high_meadow")]:
                wait_for(client, player, "overworld", game)
                request(client, player, "function " + visit + ":visit")
            wait_for(client, "Amber", ROOM, game)
            request(client, "Amber", "function workshop:lens")
            wait_for(client, "Iris", RING, game)
            request(client, "Iris", "function high_meadow:build")
            request(client, "Iris", "give diamond 3")
            for player, (x, y, z) in STOPS.items():
                request(client, player, f"tp {x} {y} {z}")
                request(client, player, "wait 2")
        # Reverse the joining order on reopen. Do not teleport or run a setup function.
        iris = wait_for(client, "Iris", RING, game)
        amber = wait_for(client, "Amber", ROOM, game)
        for name, state, count in [("Iris", iris, 3), ("Amber", amber, 0)]:
            assert math.dist(state["position"], STOPS[name]) < 0.001, (name, state["position"])
            assert sum(s["count"] for s in state["inventory"] if s["item"] == "diamond") == count, state["inventory"]
        expected = {"Amber": ROOM, "Iris": RING}
        players = request(client, "Amber", "players")["players"]
        assert {p["name"]: p["dimension"] for p in players} == expected, players
        check_block("Iris", "12 72 11", "sea_lantern")
        check_block("Iris", "3 64 0", "air")
        check_block("Amber", "12 72 11", "air")
        unlit, lit = "waxed_cut_copper", "ochre_froglight"
        before, after = (unlit, lit) if first else (lit, unlit)
        check_block("Amber", "3 64 0", before)
        request(client, "Amber", "look 0 0")
        request(client, "Amber", "place")
        request(client, "Amber", "wait 2")
        check_block("Amber", "3 64 0", after)
        print(f"Verified both levels and inventories. Amber switched {before} to {after}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target" / "level-examples")
    parser.add_argument("--archives-only", action="store_true", help="Write and check both ZIP files, then exit.")
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    pack = package(out, "datapacks/workshop", "pack.mcmeta")
    mod = package(out, "mods/high_meadow", "mod.json")
    if args.archives_only:
        return
    binaries = Path(os.environ["CARGO_TARGET_DIR"]) / "ci"
    subprocess.run([binaries / "voxelcraft", "--check-mod", mod], check=True, timeout=90)
    with tempfile.TemporaryDirectory() as temporary:
        data = Path(temporary)
        packs = data / "saves" / "journey" / "datapacks"
        packs.mkdir(parents=True)
        (data / "mods").mkdir()
        shutil.copy(pack, packs)
        shutil.copy(mod, data / "mods")
        cycle(binaries, data, True)
        saved = contents(packs.parent)
        assert saved[Path("datapacks") / pack.name] == pack.read_bytes()
        cycle(binaries, data, False)
        (backup,) = (data / "backups").glob("*_journey")
        assert not list(backup.rglob("session.lock"))
        assert saved == contents(backup), "backup differs from the world as saved before reopening"
        print(f"Verified {len(saved)} files in the backup against the first save.")


if __name__ == "__main__":
    main()
