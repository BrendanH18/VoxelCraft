#!/usr/bin/env bash
# In the worktree's Boat check sandbox only. See docs/saves.md for the
# git archive, transfer and locked dependency fetch between the two steps.
set -euo pipefail
[[ $# == 3 ]] || { echo "usage: $0 stage|write TAG COMMIT" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
step=$1 tag=$2 commit=$3
[[ $tag =~ ^v?[1-9][0-9]*\.[0-9]+$ && $commit =~ ^[a-f0-9]{40}$ ]] || exit 2
archive=$HOME/release-src/$tag.tar.gz
src=$HOME/release-fixtures/$tag
out=$HOME/release-output/$tag

case "$step" in
    stage)
        # The Git archive's own pax header, not a commit inferred from the
        # checkout running this script. Consume all of gzip's output.
        archived=$(gzip -dc "$archive" | { git get-tar-commit-id; cat >/dev/null; })
        [[ $archived == "$commit" ]] || { echo "wrong archive for $tag: $archived" >&2; exit 1; }
        mkdir -p "$HOME/release-fixtures"
        mkdir "$src"
        tar -xzf "$archive" -C "$src"
        echo "$archived" >"$src/fixture-commit"
        exit ;;
    write)
        [[ $(cat "$src/fixture-commit") == "$commit" ]] || exit 1
        [[ ! -e $out ]] || { echo "refusing to replace $out" >&2; exit 1; } ;;
    *) echo "expected stage or write" >&2; exit 2 ;;
esac

# Only the temporary manifest gets the test features. One test module
# declaration gives the driver access to the release's private application.
# No production function, dependency or lockfile is patched.
mod=src/app/mod.rs
run=()
case "$tag" in
    1.0) features=() ;;
    1.8) features=(--features fixture_scores) ;;
    1.10) features=(--features fixture_dimensions) ;;
    1.11) features=(--features fixture_server); mod=src/app/server.rs ;;
    1.12) features=(--features fixture_styled_chest); mod=src/app/server.rs ;;
    *) echo "select the new release's fixture scenario first" >&2; exit 2 ;;
esac
if [[ $mod == src/app/mod.rs ]]; then
    bash "$here/../../scripts/boat-packages.sh" xvfb xauth mesa-vulkan-drivers libvulkan1 \
        libx11-6 libxcursor1 libxrandr2 libxi6 libxkbcommon-x11-0
    run=(xvfb-run -a)
fi

# The archived toolchain can predate the one boat-check.sh prepared.
channel=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$src/rust-toolchain.toml")
if ! rustup toolchain list | grep -Fq "$channel-"; then
    echo "Socket Firewall Free does not cover rustup, even when wrapped." >&2
    sfw rustup -q toolchain install "$channel" --profile minimal -c clippy -c rustfmt
fi
cd "$src"
compiler=$(rustc --version)
if [[ ! -e src/app/release_fixture.rs ]]; then
    sed -i '/^\[features\]$/a fixture_scores = []\nfixture_dimensions = ["fixture_scores"]\nfixture_server = ["fixture_dimensions"]\nfixture_styled_chest = ["fixture_server"]' Cargo.toml
    printf '\n#[cfg(test)]\n#[path = "release_fixture.rs"]\nmod release_fixture;\n' >>"$mod"
fi
cmp -s "$here/release.rs" src/app/release_fixture.rs || cp "$here/release.rs" src/app/release_fixture.rs
export VC_FIXTURE_RUN VC_FIXTURE_TAG="$tag"
VC_FIXTURE_RUN=$(mktemp -d)
trap 'rm -rf -- "$VC_FIXTURE_RUN"' EXIT
export XDG_RUNTIME_DIR="$VC_FIXTURE_RUN"
"${run[@]}" cargo test --quiet --profile ci --locked --offline --bin voxelcraft "${features[@]}" -- \
    release_fixture::write_release_fixture --nocapture

# Copy only files written by the tagged game. In particular, keep each
# region whole, including the table, checksums and save generation.
cd "$VC_FIXTURE_RUN"
files=(world/level.txt world/region/*.vxr)
if [[ -f server.properties ]]; then files+=(server.properties ops.json whitelist.json); else files+=(options.txt); fi
if [[ -d world/nether ]]; then files+=(world/nether/level.txt world/nether/region/*.vxr); fi
mkdir -p "$HOME/release-output"
mkdir "$out"
cp --parents "${files[@]}" "$out/"
{
    printf '{\n  "tag": "%s",\n  "commit": "%s",\n  "rustc": "%s",\n' "$tag" "$commit" "$compiler"
    printf '  "worldgen": %s,\n  "sha256": {\n' "$(sed -n 's/^worldgen=//p' world/level.txt)"
    sep=''
    for f in "${files[@]}"; do
        sum=$(sha256sum "$f")
        printf '%s    "%s": "%s"' "$sep" "$f" "${sum%% *}"
        sep=$',\n'
    done
    printf '\n  }\n}\n'
} >"$out/manifest.json"
wc -c "${files[@]}"
