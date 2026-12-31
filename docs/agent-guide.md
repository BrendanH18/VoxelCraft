# Agent engineering guide

[Documentation index](README.md) · [Agent instructions](../AGENTS.md) · [Development tools](development.md)

Project instructions and engineering guidance live in this repository and are
versioned with the code. There is no separate agent-notes checkout to install.
`AGENTS.md` defines workflow; `docs/roadmap.md` defines goals and acceptance.
Task-specific assignments belong in GitHub issues, PR descriptions or the working
conversation. Keep only useful historical briefs in `docs/archive/briefs/`.

## Checks and feature evidence

Before handing work back, run the targeted checks in
[AGENTS.md](../AGENTS.md#before-handing-work-back) and let CI run the full
suite (owner, 2026-11-22). CI also runs a headless benchmark on Linux, macOS
and Windows. The **simulation without client dependencies** check covers
the headless Clippy, library and integration jobs in
[the workflow](../.github/workflows/ci.yml). For engine/shared-feature
changes, add the matching `--no-default-features` targeted check while
working, for example:

```sh
scripts/boat-check.sh -- 'cargo test --profile fast --locked --no-default-features --test <name>'
```

Tests validate every WGSL shader with naga. Check changed gameplay against the
roadmap's selected Java reference. Record setup, expected behavior, observed
results and the tested commit. Add meaningful regression cases for defects;
tests that repeat the implementation are not independent reference evidence.

Run save/restart and unload/reload checks for persistent state. Use an isolated
`--data-dir target/playtest`; do not overwrite a player's normal world. Inspect
old saves when IDs or storage change. Do not infer complete gameplay from a
successful constructor, screenshot or build.

## Visual checks

`--screenshot <file>` writes a PNG once the world loads and then exits.
`--pose x,y,z,yaw,pitch` takes angles in degrees. Add `--wait`, `--time`,
`--spawn`, `--give` and `--drop` for a reproducible scene. `--place x,y,z,<name>`
also accepts a raw block-state ID, useful for oriented states.

Build inspection platforms around y=150 to avoid placing the camera inside
terrain. Use `--data-dir target/screenshots` and write captures under `target/`.
In zsh, a scalar variable does not word-split: construct repeated `--place`
arguments with an array or a Python subprocess argument list. Full examples
are in [the development guide](development.md#screenshots-and-scripted-scenes).

## Performance checks

`cargo run --release -- --bench --rd 8` measures generation, meshing and
streaming without opening a GPU window. VoxelCraft uses 32-block chunks, so
`--rd 8` corresponds to a 256-block view distance, Java's 16 chunks.

Historical results live in [architecture](architecture.md#performance-design)
and dated performance reports. They are not the roadmap's 1080p/120 FPS
acceptance result. Releases no longer record frame-time runs (owner,
2026-11-27): measure when a reported problem or a change you suspect
needs it. Compare the same scene, seed, build, resolution, view distance
and hardware; report frame-time distribution, streaming behavior and memory
when relevant. The [restructuring plan](restructuring.md#str-01--reference-fixtures-and-performance-scenes)
defines the planned reproducible suite.

## Engine pointers

- Shaped blocks are boxes in `src/world/shape.rs`, meshed as detail quads with
  the flag in bit 31 of quad word 1.
- `World` owns sky and block light. Mesh workers read snapshots of both
  through `MeshInput::resolve_light`. See
  [the simulation boundary](architecture.md#simulation-boundary).
- Light propagation accounts for partial faces, including slabs and
  rotated stairs. See the [channel tests](../src/world/lighting.rs).
- [Mesh coverage](../src/mesh/material.rs) and face direction are
  independent. Pack and built-in textures share a [page plan](../src/render/atlas.rs).
  For pass order, per-view caches and bulk updates see
  [render views and mesh ownership](architecture.md#render-views-and-mesh-ownership).
- The [comparison scenes](development.md#comparison-scenes) include
  regressions for dense geometry, glass, hands, actors and portraits.
  The [graphics record](verification/2026-12-13-graphics-overhaul.md)
  lists the separate window and device-limit checks.
- First-person hand rendering lives in `src/render/hand.rs`; its animation
  lives in `src/app/hand.rs`.
- The Nether has no sky heightmap (`Dimension::has_sky`).
- Desktop LAN inventory and crafting updates are streamed separately from tick
  state through [the inventory adapter](../src/app/lan/inventory.rs).
- Consult `src/world/block.rs`, `src/item.rs`, the architecture's
  [ID/storage notes](architecture.md#block-and-texture-ids), and pending branches
  before allocating IDs. Preserve old save meanings and use the conversion APIs.

Update these pointers with the implementation rather than maintaining an
unversioned copy elsewhere.

## Older local worktrees

Keep each worktree's guidance with that worktree's code version. Preserve its
unique engineering notes when consolidating instructions into `AGENTS.md`, and
make `CLAUDE.md` contain only `@AGENTS.md`. Instruction files and shared settings
must remain visible to Git; ignore only machine-local settings and agent
worktrees. Do not restore the former external-note checkout hook or local
excludes for instruction files.
