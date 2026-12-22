#!/usr/bin/env bash
# Builds the example mods of sdk/examples into folders the game can load:
#
#   scripts/build-mods.sh            sdk/target/mods/<mod>/, ready to copy
#   scripts/build-mods.sh --test     also checks the SDK, runs its tests and
#                                    the game's tests with these mods, and
#                                    checks each one with --check-mod
#
# With CARGO_TARGET_DIR set, the SDK builds in its folder `sdk`. The game's
# tests look for the mods in $VC_MOD_EXAMPLES, or in sdk/target/mods. On
# Boat: scripts/boat-check.sh -- scripts/build-mods.sh --test
set -euo pipefail
cd "$(dirname "$0")/.."

test=
case "${1:-}" in
    '') ;;
    --test) test=1 ;;
    *)
        echo "usage: scripts/build-mods.sh [--test]" >&2
        exit 2
        ;;
esac

channel() { sed -n 's/^channel *= *"\(.*\)"/\1/p' "$1"; }
if [ "$(channel rust-toolchain.toml)" != "$(channel sdk/rust-toolchain.toml)" ]; then
    echo "build-mods: rust-toolchain.toml and sdk/rust-toolchain.toml name different versions of Rust" >&2
    exit 1
fi
if ! command -v sfw >/dev/null; then
    echo "build-mods: needs Socket Firewall to fetch the SDK's crates (npm install -g sfw)" >&2
    exit 1
fi

root=$PWD
target=${CARGO_TARGET_DIR:+$CARGO_TARGET_DIR/sdk}
target=${target:-$root/sdk/target}
wasm=wasm32-unknown-unknown

# Cargo in the SDK's own workspace. It takes the toolchain of the folder it
# runs in, and the linker flags of a CI runner aren't for WebAssembly.
sdk() (
    cd sdk
    unset RUSTFLAGS
    export CARGO_TARGET_DIR=$target
    "$@"
)

CARGO_NET_OFFLINE=false sdk sfw cargo fetch --locked
sdk cargo build --locked --release --workspace --target "$wasm"

mods=$target/mods
rm -rf "$mods" "$target/checks"
# The mods in sdk/checks are only for the game's tests, and go beside these.
for source in sdk/examples/*/ sdk/checks/*/; do
    name=$(basename "$source")
    to=$mods/$name
    case "$source" in sdk/checks/*) to=$target/checks/$name ;; esac
    mkdir -p "$to"
    cp -R "$source/mod/." "$to/"
    # A mod of content only has no code to build.
    if [ -f "$source/Cargo.toml" ]; then
        cp "$target/$wasm/release/$name.wasm" "$to/"
    fi
done
echo "build-mods: the mods are in $mods"
[ -n "$test" ] || exit 0

sdk cargo fmt --all --check
sdk cargo clippy --locked --workspace --all-targets -- -D warnings
sdk cargo clippy --locked --workspace --target "$wasm" -- -D warnings
sdk cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" sdk cargo doc --locked --no-deps -p voxelcraft-mod

export VC_MOD_EXAMPLES=$mods
cargo test --profile ci --locked --bin voxelcraft --test mod_examples -- mods::tests::examples the_examples
for mod in "$mods"/*/; do
    cargo run --quiet --profile ci --locked --bin voxelcraft -- --check-mod "$mod"
done
