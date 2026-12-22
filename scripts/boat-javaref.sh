#!/usr/bin/env bash
# Rebuild the Boat snapshot that holds the Java reference.
#
#   scripts/boat-javaref.sh --save   build voxelcraft-javaref in a fresh sandbox and save it
#
# The snapshot holds Mojang's official client and server jars of each reference release,
# their decompiled source, the data generator's reports and JDK 25, under /home/user/java
# (scripts/javaref-build.sh builds it and lists the releases). An agent that needs to read
# the reference starts its own sandbox from the snapshot instead of downloading and
# decompiling the jars again:
#
#   id=$(boat new --no-env --from voxelcraft-javaref --name voxelcraft-<purpose>-java --ttl 1800 --json \
#       | jq -r 'select(.event=="ready") | .id')
#   boat exec "$id" 'rg -n "getDestroyProgress" /home/user/java/26.4.1/client/net/minecraft/world'
#   boat delete "$id" --yes
#
# Save again after scripts/javaref-build.sh changes (a new reference release, say). A save uses
# one start and takes a few minutes. The build sandbox gets none of the account's secrets
# (--no-env), stops by itself within an hour whatever happens to this script, and is deleted
# when the save is ready. Needs the boat CLI, signed in, and jq.
# See docs/development.md#java-reference-on-boat.
set -euo pipefail
export BOAT_NO_UPDATE=1
snapshot=voxelcraft-javaref
ttl=3600
if [ $# -ne 1 ] || [ "$1" != --save ]; then sed -n '2,4p' "$0" | cut -c3- >&2; exit 2; fi
for tool in boat jq; do
    command -v "$tool" >/dev/null || { echo "boat-javaref: $tool is not installed" >&2; exit 2; }
done
cd "$(dirname "$0")/.."
commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain -- scripts/javaref-build.sh scripts/boat-packages.sh)" ] || commit+=" (modified)"

build="" saving=0
# A name only this run uses, so an interrupted create is found and deleted.
name="$snapshot-build-$(date +%Y%m%d-%H%M%S)-$$"
# shellcheck disable=SC2329
cleanup() {
    set +e
    trap '' INT TERM HUP
    # Interrupted while Boat made the sandbox: find it by its name.
    [ -n "$build" ] || build=$(boat list --all --json 2>/dev/null | jq -r --arg n "$name" \
        '[.sandboxes[]? | select(.name == $n)] | last | .id // empty' 2>/dev/null)
    [ -n "$build" ] || return 0
    if [ "$saving" = 1 ]; then
        # An unfinished save needs its source, and a stopped sandbox costs nothing.
        if boat stop "$build" --json >/dev/null 2>&1; then
            echo "boat-javaref: stopped the build sandbox $build; once boat snapshots shows $snapshot ready from it: boat delete $build --yes" >&2
        else
            echo "boat-javaref: couldn't stop the build sandbox $build (it stops by itself within $ttl s): boat stop $build; once boat snapshots shows $snapshot ready from it: boat delete $build --yes" >&2
        fi
    elif ! boat delete "$build" --yes --json >/dev/null 2>&1; then
        echo "boat-javaref: couldn't delete $build (it stops by itself within $ttl s): boat delete $build --yes" >&2
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

echo "boat-javaref: building $snapshot in a fresh sandbox ($name)" >&2
build=$(boat new --no-env --ttl "$ttl" --name "$name" --json \
    --file javaref/javaref-build.sh=scripts/javaref-build.sh \
    --file javaref/boat-packages.sh=scripts/boat-packages.sh \
    | jq -r 'select(.event == "ready") | .id' || true)
[ -n "$build" ] || { echo "boat-javaref: Boat started no sandbox (boat limits shows what is left)" >&2; exit 1; }
# `boat exec` prints JSON frames when its output isn't a terminal: show their text, and keep
# its exit code, which is the command's.
boat exec "$build" --timeout 0 --json -- bash /home/user/javaref/javaref-build.sh "$commit" \
    | jq -rRj --unbuffered 'fromjson? | select(.type == "stdout" or .type == "stderr") | .data' >&2 \
    || { echo "boat-javaref: the build failed, so $snapshot was not saved" >&2; exit 1; }
# The save runs in the background. Wait for this sandbox's save of the name (sourceSandboxId)
# to read ready; an older save of the name doesn't count.
echo "boat-javaref: saving $build as $snapshot" >&2
saving=1
boat snapshot "$build" "$snapshot" >/dev/null || { echo "boat-javaref: saving $snapshot failed" >&2; exit 1; }
deadline=$((SECONDS + 900)) status=""
while :; do   # poll once more after the deadline before giving up
    status=$(boat snapshots --json 2>/dev/null | jq -r --arg n "$snapshot" --arg id "$build" \
        '[.named[]? | select(.name == $n and .sourceSandboxId == $id) | .status][0] // ""' || true)
    case "$status" in ready|failed) break ;; esac
    [ "$SECONDS" -lt "$deadline" ] || break
    sleep 5
done
case "$status" in
    ready) saving=0; echo "boat-javaref: saved $snapshot" >&2 ;;   # the exit trap deletes the build sandbox
    failed) saving=0; echo "boat-javaref: saving $snapshot failed (boat snapshots shows why)" >&2; exit 1 ;;
    *) echo "boat-javaref: $snapshot isn't ready after about 15 minutes" >&2; exit 1 ;;
esac
