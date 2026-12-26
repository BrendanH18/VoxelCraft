#!/usr/bin/env bash
# Two launches in Boat with the example ZIPs. Optionally create the save in 1.14 first.
# scripts/boat-check.sh -- 'bash tools/save_fixtures/cycle-levels.sh'
set -euo pipefail
cd "$(dirname "$0")/../.."
bash scripts/boat-packages.sh xvfb xauth mesa-vulkan-drivers libvulkan1 libx11-6 libxcursor1 libxrandr2 \
    libxi6 libxkbcommon-x11-0 xdotool
cargo build --profile ci --locked --offline --bin voxelcraft --bin voxelcraft-agent
# The host starts muted. Boat has no speakers, and ALSA underrun warnings can
# otherwise fill the log while Mesa compiles the shaders.
export RUST_LOG=warn,voxelcraft=info,voxelcraft::audio::device=error
TZ=UTC xvfb-run -a -s "-screen 0 1280x720x24 -nolisten tcp" python3 -u tools/save_fixtures/cycle_levels.py "$@"
