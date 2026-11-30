#!/usr/bin/env bash
# make-dimension-fixture.sh TAG [DISPLAY_NUM]: a Nether and End save fixture made by one tag's
# own game, in a Boat sandbox (v1.0 R17, row UX-05b). Never run it on the owner's machines: it
# builds and runs the game.
#
# Uses the build build-tag.sh made (~/t/TAG, ~/tgt/TAG). Under Xvfb with Mesa's software
# Vulkan the game:
#   1. creates a world in the Nether (--dimension nether), places a small build in the sky
#      chunks there (chunk y 3, blocks 96-127) with a chest, and saves by closing the window;
#   2. opens it again in the End (--dimension end), places another build there, and closes;
#   3. opens it once more as saved (in the End) and closes it: start, save, quit, reopen.
# Writes $VC_FIXTURE_OUT/dimensions-TAG (default ~/out/dimensions-TAG): world/ (the save:
# level.txt, nether/ and end/, each dimension's chunks.bin cut to chunk y 3 by trim_chunks.py),
# manifest.json (the tag, commit, seed and what each dimension holds) and the logs.
#   VC_FIXTURE_SRC     the source tree (default ~/t/TAG)
#   VC_FIXTURE_TARGET  its cargo target directory with a `ci` build (default ~/tgt/TAG)
set -uo pipefail
tag=$1 dnum=${2:-92}
here=$(cd "$(dirname "$0")" && pwd)
wt=${VC_FIXTURE_SRC:-$HOME/t/$tag}
bin=${VC_FIXTURE_TARGET:-$HOME/tgt/$tag}/ci
out=${VC_FIXTURE_OUT:-$HOME/out}/dimensions-$tag
rm -rf "$out"; mkdir -p "$out"
seed=20261129
# Each dimension's build: a 3 x 3 floor the player stands on, six marker blocks (a furnace
# among them) and a chest; names this tag knows (its own fixture placed them).
nether_blocks="glowstone nether_bricks shroomlight crimson_planks blackstone furnace"
end_blocks="purpur_block end_rod end_stone_bricks obsidian sea_lantern furnace"

Xvfb :$dnum -screen 0 1280x720x24 -nolisten tcp >/dev/null 2>&1 &
xvfb=$!
trap 'kill $xvfb 2>/dev/null' EXIT
sleep 1
export DISPLAY=:$dnum TZ=UTC RUST_LOG=info

close_game() {  # $1 pid
  local wins
  for _ in $(seq 1 60); do
    wins=$(xdotool search --name 'VoxelCraft' 2>/dev/null)
    [ -n "$wins" ] && break
    sleep 1
  done
  python3 "$here/close_window.py" $wins
  for _ in $(seq 1 120); do kill -0 "$1" 2>/dev/null || return 0; sleep 1; done
  echo "game did not exit after the close request"; kill -9 "$1"; return 1
}

# run NAME ARGS...: starts the game, lets it settle, closes it (the save on quit).
run() {
  local name=$1; shift
  "$bin/voxelcraft" --data-dir "$out/data" --world fixture --mute --rd 2 --no-update-check "$@" \
    >"$out/$name.stdout" 2>&1 &
  local pid=$!
  sleep 40
  close_game $pid
  wait $pid; echo "$name exit $?" >>"$out/runs.txt"
  cp "$out/data/voxelcraft.log" "$out/$name.log" 2>/dev/null
}

# build DIMENSION BLOCKS: --place arguments for the floor, the markers and a chest at y 100.
build() {
  local args=() i=0
  for x in 7 8 9; do for z in 7 8 9; do args+=(--place "$x,99,$z,stone"); done; done
  for b in $2; do args+=(--place "$((4 + i * 2)),100,4,$b"); i=$((i + 1)); done
  args+=(--place "12,100,8,chest")
  printf '%s\n' "${args[@]}"
}

: >"$out/runs.txt"
mapfile -t nether < <(build nether "$nether_blocks")
run nether --seed $seed --creative --dimension nether --pose 8.5,100,8.5,0,30 "${nether[@]}" \
  --give diamond_sword --give netherrack,16
mapfile -t end < <(build end "$end_blocks")
run end --dimension end --pose 8.5,100,8.5,0,30 "${end[@]}"
run reopen

mkdir -p "$out/world"
saved=$out/data/saves/fixture
cp -a "$saved/." "$out/world/"
rm -f "$out/world/session.lock" "$out/world/icon.png" "$out/world/chunks.bin"
for d in nether end; do
  python3 "$here/trim_chunks.py" "$saved/$d/chunks.bin" "$out/world/$d/chunks.bin" 3 >"$out/trim-$d.txt"
done
commit=$(git -C "$wt" rev-parse HEAD 2>/dev/null || echo "${VC_FIXTURE_COMMIT:-unknown}")
python3 - "$out" "$tag" "$commit" "$seed" "$nether_blocks" "$end_blocks" <<'EOF'
import json, sys
out, tag, commit, seed, nether, end = sys.argv[1:7]
def placed(names):
    floor = [{"name": "stone", "pos": [x, 99, z]} for x in (7, 8, 9) for z in (7, 8, 9)]
    marks = [{"name": n, "pos": [4 + i * 2, 100, 4]} for i, n in enumerate(names.split())]
    return floor + marks + [{"name": "chest", "pos": [12, 100, 8]}]
runs = dict(line.split(" exit ") for line in open(f"{out}/runs.txt").read().split("\n") if line)
json.dump({
    "tag": tag, "commit": commit, "seed": int(seed),
    "runs": {k: int(v) for k, v in runs.items()},
    "trimmed": {d: open(f"{out}/trim-{d}.txt").read().split() for d in ("nether", "end")},
    "nether": placed(nether), "end": placed(end),
}, open(f"{out}/manifest.json", "w"), indent=1)
EOF
cat "$out/runs.txt" "$out"/trim-*.txt
du -sh "$out/world" "$out/world"/*
