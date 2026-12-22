#!/usr/bin/env bash
# Run the long persistence tests after the headless integration build.
set -euo pipefail

run_ignored() {
    # An empty libtest filter succeeds. Require the named test to pass.
    cargo test --profile ci --locked --offline --no-default-features --test "$1" \
        -- --ignored --exact "$2" --color never |
        awk -v expected="test $2 ... ok" '{ print } $0 == expected { passed = 1 } END { exit !passed }'
}

run_ignored contraptions builds::soak_long_runs

# Each process has its own temporary save directory. Wait for all four
# ranges even if one fails, and propagate any failure to Actions.
pids=()
for first in 100 110 120 130; do
    VOXELCRAFT_STORAGE_FUZZ_FIRST=$first VOXELCRAFT_STORAGE_FUZZ_SEEDS=10 \
        VOXELCRAFT_STORAGE_FUZZ_STEPS=600 run_ignored storage_transactions storage_transactions_long &
    pids+=("$!")
done
status=0
for pid in "${pids[@]}"; do
    wait "$pid" || status=1
done
exit "$status"
