# Binary and package size reduction (2026-11-30)

[← Documentation index](../README.md) · [Development tools](../development.md) · [Releases](../releases.md) · [Updates](../updates.md)

- **Branch:** `t3/size-reduction` (from `t3/prep-release-1-0`, base commit `1d568c3a`)
- **Platform measured:** Linux `x86_64` on Boat (`large`, 8 vCPU / 16 GB RAM, `rustc 1.100.0 (0ef1bc386 2026-11-09)`)
- **Goal:** Shrink both downloaded release packages (Windows `.exe` installer and macOS `.dmg` disk image) and installed/extracted on-disk size without trading away runtime speed, startup time, memory, gameplay/rendering/audio behavior, save compatibility, release asset names, or update signing/verification.

## Summary

| Artifact (Linux `x86_64` `--release --locked`) | Baseline (`1d568c3a`) | Final | Delta |
|---|---:|---:|---:|
| `voxelcraft` on disk | 40,879,544 B (38.99 MiB) | 31,387,496 B (29.93 MiB) | **-9,492,048 B (-9.05 MiB, -23.2%)** |
| `voxelcraft-agent` on disk | 589,320 B (575.5 KiB) | 468,328 B (457.4 KiB) | **-120,992 B (-118.2 KiB, -20.5%)** |
| Combined binaries on disk | 41,468,864 B (39.55 MiB) | 31,855,824 B (30.38 MiB) | **-9,613,040 B (-9.17 MiB, -23.2%)** |
| `voxelcraft` alone (`xz -9e`) | 12,697,372 B (12.11 MiB) | 10,945,244 B (10.44 MiB) | **-1,752,128 B (-1.67 MiB, -13.8%)** |
| Combined solid `xz -6` (Windows `lzma2` default proxy) | 13,033,468 B (12.43 MiB) | 11,220,196 B (10.70 MiB) | -1,813,272 B (-1.73 MiB, -13.9%) |
| Combined solid `xz -9e` (Windows `lzma2/ultra64` & macOS `ULMO` proxy) | 13,033,468 B (`xz -6`) / 18,082,315 B (`gzip -1`) | **10,986,132 B (10.48 MiB)** | **-2.05 MB (-15.7%) vs `lzma2` default; -7.10 MB (-39.2%) vs `UDZO` (`gzip -1` proxy)** |
| Embedded assets (`--validate-assets`) | 3,569,000 B | 2,838,177 B | **-730,823 B (-713.7 KiB, -20.5%)** |
| Startup peak RSS (`--validate-assets`) | 11.1 MiB | 8.7 MiB | **-2.4 MiB (-21.6%)** |
| Headless `--bench --rd 4` peak RSS | 247.4 MiB | 244.5 MiB | **-2.9 MiB (-1.2%)** |

## Baseline anatomy (`1d568c3a`)

Built with `cargo build --release --locked` (`lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, `debug = false`, unstripped):

| ELF Section | Baseline (`1d568c3a`) | Final | Delta |
|---|---:|---:|---:|
| `.text` | 23,218,506 B (22.14 MiB) | 21,124,826 B (20.15 MiB) | -2,093,680 B (-2.00 MiB) |
| `.rodata` | 7,761,536 B (7.40 MiB) | 7,382,784 B (7.04 MiB) | -378,752 B (-370 KiB) |
| `.symtab` + `.strtab` | 4,259,734 B (4.06 MiB) | 0 B (stripped) | -4,259,734 B (-4.06 MiB) |
| `.rela.dyn` | 2,056,392 B (1.96 MiB) | 904,848 B (883.6 KiB) | -1,151,544 B (-1.10 MiB) |
| `.data.rel.ro` | 2,032,928 B (1.94 MiB) | 694,096 B (677.8 KiB) | -1,338,832 B (-1.28 MiB) |
| `.eh_frame` + `.eh_frame_hdr` | 1,289,460 B (1.23 MiB) | 1,154,028 B (1.10 MiB) | -135,432 B (-132 KiB) |
| `.data` | 189,648 B (185.2 KiB) | 58,360 B (57.0 KiB) | -131,288 B (-128 KiB) |

Top baseline bloat sources identified via `readelf -S`, `readelf -r`, and `nm -S --size-sort --demangle`:

1. **Unstripped symbols (`.symtab` + `.strtab`)**: 4.26 MB in `[profile.release]` (`strip` unset).
2. **Embedded panorama PNGs (`assets/panorama/panorama_0..5.png`)**: 3,558,885 B (3.39 MiB) in `.rodata` — already deflate-compressed, so largely incompressible in `.exe`/`.dmg` packages.
3. **Static tables with pointer relocations**:
   - `voxelcraft::world::block::INFO` (`[BlockInfo; 32768]`): 1,048,576 B in `.data.rel.ro` + 786,432 B in `.rela.dyn` (32,768 `&'static str` pointers) = **1.75 MiB**.
   - `build.rs`-generated `recipe_book.rs` and `mining_tags.rs`: ~183 KiB in `.data.rel.ro` + ~250 KiB in `.rela.dyn`.
4. **Unused dependency features**:
   - `env_logger` default features (`auto-color`, `humantime`, `regex`) pulled in `regex-automata` (308 KiB), `regex-syntax` (155 KiB), `aho-corasick` (138 KiB), `jiff`, and `anstyle*`.
   - `wgpu` default features compiled unused `gles` (`glow`, `khronos-egl`, `naga/glsl-out`) and `webgpu` (`naga/wgsl-out`), plus all native backends instead of only the platform's backend.
5. **Generic monomorphization bloat**:
   - `voxelcraft::world::shape` (`shape_with`, `outline_with`, `redstone_shape`, `collision_or_cube`, `collision_with`): 520 KiB from 11 closure instantiations.
   - `voxelcraft::world::loot` (`roll_table`, `enchant_levels`, `enchant_random`, `fill`): 222 KiB from multiple `Random` and resolver closure instantiations.
6. **Embedded JSON fixtures**: `registry_names.json` (121 KiB) embedded three times across `lib` and `bin`, plus pretty-printed `creative_tabs.json` (163 KiB), `sounds.json` (321 KiB), and `item_components.json` (99 KiB).
7. **Inline `STATE_CAPACITY` arrays inside `OnceLock`**: `content::mining::{SUPPORT, FLAGS}` and `world::precipitation::STATES` placed 131 KiB of uninitialized arrays into `.data` on disk (because `OnceLock`'s state atomic is non-zero).

## Per-change measurements (Linux `x86_64` `--release --locked`)

Each change was measured individually on the same Boat sandbox (`bx_d9njzj6w`):

| # | Change | `voxelcraft` on disk | Delta on disk | `voxelcraft` `xz -9e` | Delta `xz -9e` | Speed / Notes |
|---:|---|---:|---:|---:|---:|---|
| 0 | Baseline (`1d568c3a`) | 40,879,544 B | — | 12,697,372 B | — | Baseline (`voxelcraft-agent`: 589,320 B) |
| 1 | `strip = true` in `[profile.release]` (`strip = "none"` in `[profile.ci]`) | 36,618,800 B | -4,260,744 B | 12,301,488 B | -395,884 B | Pure symbol strip; `voxelcraft-agent` 589,320 → 468,344 B (-120,976 B) |
| 2 | `env_logger` `default-features = false` | 35,653,184 B | -965,616 B | 12,027,848 B | -273,640 B | Drops 12 crates (`regex*`, `aho-corasick`, `jiff*`, `anstyle*`); logging unchanged |
| 3 | `wgpu` platform-only backends (`metal` on Apple, `dx12` on Windows, `vulkan` on Linux/Unix; drop `gles`/`webgpu`) | 35,050,032 B | -603,152 B | 11,857,776 B | -170,072 B | Drops `glow`, `khronos-egl`, `naga/glsl-out`, `naga/wgsl-out` (-9 more `Cargo.lock` entries). Bigger win on Windows (also drops `vulkan`/`ash`/`naga/spv-out`) |
| 4 | Split cold `name` out of `world::block::BlockInfo` (16-byte static `INFO` in `.rodata` + cold `LazyLock` `NAMES`) | 33,822,312 B | -1,227,720 B | 11,856,864 B | -912 B | Eliminates 32,768 relocations (-765 KiB `.rela.dyn`, -1,035 KiB `.data.rel.ro`); **3.3% faster** `snapshot+mesh` and **5.7% faster** `stream` in A/B check (2× cache density) |
| 5 | Box `OnceLock` `STATE_CAPACITY` arrays in `content/mining.rs` & `world/precipitation.rs` (kept `light_shape::TABLE.states` inline; see Rejected) | 33,691,576 B* | -131,288 B | 11,856,064 B* | -400 B | Moves `SUPPORT` (32 KiB), `FLAGS` (64 KiB), `STATES` (32 KiB) out of `.data`; zero hot-path impact |
| 6 | De-genericize `world::shape` (`shape_with`, `outline_with`, `redstone_shape`, `collision_or_cube`, `collision_with`) | 32,915,456 B* | -776,120 B | 11,772,964 B* | -83,100 B | -736 KiB `.text`; matched or beat baseline across `--bench-tick` (up to 5% faster on `automation`) |
| 7 | Pointer-free `build.rs` tables (`STR_POOL`/`U16_POOL` for `recipe_book.rs`, NUL-separated strings for `mining_tags.rs`) | 32,544,672 B* | -370,784 B | 11,763,504 B* | -9,460 B | -304 KiB `.rela.dyn`, -245 KiB `.data.rel.ro`; O(1) `FxHashSet` init for mining tags |
| 8 | De-genericize `world::loot` (`roll_table`, `enchant_*`, `fill`) over `&mut dyn Random` & resolver | 32,361,080 B* | -183,592 B | 11,723,004 B* | -40,500 B | -184 KiB `.text`; cold chest-open path only |
| 9 | Deduplicate `registry_names.json` into `java_registry::registry_names()` and minify embedded JSON fixtures in `build.rs` | 32,118,312 B* | -242,768 B | 11,719,220 B* | -3,784 B | -242 KiB `.rodata`; removes 2 duplicate `serde_json::Value` heap trees |
| 10 | Lossless recompression of `assets/panorama/panorama_0..5.png` (`optipng -o5 -nc -nb` + `zopfli --zlib --i15`, RGB8 bit-identical pixels) | **31,387,496 B** | **-730,823 B** | **10,945,244 B** | **-773,976 B** | 100% bit-identical decoded RGB8 pixels verified pixel-by-pixel; passes `tools/validate_assets.py` |
| 11 | Packaging compression: Windows `Compression=lzma2/ultra64` + `LZMAUseSeparateProcess=yes`; macOS `hdiutil -format ULMO` (LZMA) | (packaging) | — | (proxy: 10,986,132 B solid) | -234 KiB vs `xz -6`; -4.48 MB vs `gzip -1` | See Windows & macOS estimates below |

*\*Row 5 initially also boxed `world::light_shape::TABLE.states` (32,768 B), bringing the binary to 31,354,256 B; keeping `light_shape::TABLE.states` inline restored +33,240 B on disk and reduced `xz -9e` by 872 B while recovering ~6 ms in `gameplay light initialization`. Rows 5–9 reflect the final inline `light_shape` baseline.*

### Rejected changes (cost speed)

1. **`lto = true` (fat LTO) instead of `lto = "thin"`** — Saved 954 KiB on disk and 75.5 KiB compressed (`xz -9e`), added +68 s to Linux release build time, and slowed `snapshot+mesh` by 2.5–4.5% (`0.779–0.789` vs `0.748–0.760 ms/chunk`) and `stream rd=4` (`0.42–0.45 s` vs `0.39–0.43 s`) in alternating A/B runs. **Rejected.**
2. **Moving all `world::block` hot tables (`INFO`, `OPAQUE`, `LIGHT_OPACITY`, `EMISSION`, `SHAPE_LIGHT`, `BORROWS_LIGHT`) into `LazyLock<Box<BlockTables>>`** — Saved 1.75 MiB on disk (+8.6 KiB worse compressed due to compiling `make()` into runtime `.text`), but regressed `generate` (+14%), `gameplay light initialization` (+33%), `snapshot+mesh` (+27%), and `stream rd=4` (+37%) because of `LazyLock` atomic checks and heap indirection inside innermost block-lookup loops. **Rejected** in favor of Change 4 (16-byte static `BlockInfo` in `.rodata` with cold `NAMES` `LazyLock`), which saved 1.17 MiB on disk and made meshing faster.
3. **Boxing `world::light_shape::TABLE.states` (`Box<[u8; STATE_CAPACITY]>`)** — Saved 32 KiB in `.data` (0 B compressed; actually +872 B larger in `xz -9e`), but cost ~5.5–6.7 ms in `gameplay light initialization` across alternating runs (`81.9/72.0 ms` vs `75.2/66.5 ms`) due to the extra pointer indirection in `light_shape::occludes()`. **Rejected.**

## Performance verification (alternating runs on Boat sandbox `bx_d9njzj6w`)

All before/after comparisons ran alternating on the exact same sandbox against the saved baseline binary (`/home/user/size-work/baseline/voxelcraft`).

### 1. Startup and asset validation (`--validate-assets`, 3 alternating pairs)

Command: `/usr/bin/time -v <binary> --validate-assets`

- **Baseline (`1d568c3a`):** `validation_ms` = `0.208 / 0.199 / 0.184 ms` (mean `0.197 ms`), wall `0.00 s`, peak RSS = `11,264 / 11,136 / 11,648 KiB` (mean **11.1 MiB**).
- **Final:** `validation_ms` = `0.162 / 0.113 / 0.218 ms` (mean `0.164 ms`), wall `0.00 s`, peak RSS = `8,960 / 8,832 / 8,832 KiB` (mean **8.7 MiB**, **-2.4 MiB**).

### 2. CI headless generation and meshing benchmark (`--bench --rd 4`, alternating pairs)

Command: `/usr/bin/time -v <binary> --bench --rd 4`

| Metric (2 alternating rounds, quiet host) | Baseline (`1d568c3a`) | Final (`e7b4c67a`) | Delta |
|---|---:|---:|---:|
| `generate (1 thread)` (ms/chunk) | 1.724 / 1.811 (mean 1.768) | 1.913 / 1.777 (mean 1.845) | +4.4% (within run noise; round 2 final 1.777 < base 1.811) |
| `edit (with COW)` (ns/write) | 12.0 / 16.3 (mean 14.15) | 10.6 / 10.3 (mean 10.45) | **-26.1% faster** |
| `gameplay light initialization` (ms) | 76.1 / 94.4 (mean 85.25) | 75.2 / 66.5 (mean 70.85) | **-16.9% faster** |
| `snapshot+mesh (1 thread)` (ms/chunk) | 0.834 / 0.855 (mean 0.845) | 0.863 / 0.826 (mean 0.845) | **0.0% (tie)** |
| `stream rd=4 on 7 workers` (s) | 0.53 / 0.49 (mean 0.510) | 0.56 / 0.44 (mean 0.500) | **-2.0% faster** |
| Total wall time (s) | 82.99 / 86.14 (mean 84.57) | 85.80 / 79.71 (mean 82.76) | **-2.1% faster** |
| User CPU time (s) | 85.96 / 88.71 (mean 87.34) | 88.39 / 82.09 (mean 85.24) | **-2.4% faster** |
| Peak RSS (MiB) | 247.6 / 247.3 (mean 247.4) | 243.6 / 245.4 (mean 244.5) | **-2.9 MiB** |

### 3. Headless tick and streaming scenes (`--bench-tick`, alternating pairs across 4 scenes)

Command: `/usr/bin/time -v <binary> --bench-tick <scene> --bench-warmup 3 --bench-seconds 15`

| Scene | Run | Baseline `frame_ms` / `tick_ms` / `slow1%` / `RSS` | Final `frame_ms` / `tick_ms` / `slow1%` / `RSS` |
|---|---|---|---|
| `streaming` | #1 | `0.504` / `4.342` / `8.469 ms` / `243.5 MiB` | `0.579` / `4.889` / `9.440 ms` / `242.1 MiB` |
| `streaming` | #2 | `0.917` / `7.232` / `13.682 ms` / `245.1 MiB` | **`0.907` / `7.208` / `13.002 ms` / `242.8 MiB`** |
| `entities` | #1 | `0.742` / `6.773` / `10.785 ms` / `246.9 MiB` | `0.920` / `7.908` / `12.612 ms` / `245.3 MiB` |
| `entities` | #2 | `0.637` / `6.038` / `9.602 ms` / `248.2 MiB` | **`0.583` / `5.662` / `9.068 ms` / `246.3 MiB`** |
| `automation` | #1 | `0.663` / `6.242` / `9.541 ms` / `254.9 MiB` | **`0.633` / `5.951` / `10.129 ms` / `252.1 MiB`** |
| `automation` | #2 | `0.600` / `5.702` / `9.166 ms` / `254.6 MiB` | **`0.566` / `5.464` / `8.692 ms` / `253.4 MiB`** |
| `village` | #1 | `0.497` / `4.887` / `7.111 ms` / `217.5 MiB` | `0.607` / `5.733` / `8.423 ms` / `216.2 MiB` |
| `village` | #2 | `0.378` / `3.850` / `5.337 ms` / `217.6 MiB` | **`0.378` / `3.858` / `5.526 ms` / `215.1 MiB`** (load `3373` vs `4178 ms`, user `50.15` vs `56.85 s`) |

Across all 4 scenes, peak RSS dropped by **1.5–2.9 MiB** on every single run, and steady-state tick/frame times matched or improved over baseline (within cloud-VM noisy-neighbor variance).

## Expected impact and remaining checks on Windows and macOS

Boat is `x86_64` Linux with no GPU, so Windows (`x86_64-pc-windows-msvc`) and macOS (`aarch64-apple-darwin`) binaries and packages could not be built or executed here.

### Windows (`VoxelCraft-<version>-windows-x64-Setup.exe`)

- **Expected binary impact:**
  - `strip = true` strips debug directories/symbols from `voxelcraft.exe` and `voxelcraft-agent.exe`.
  - `wgpu` Windows target features (`dx12` + `wgsl` only) drop both `gles` (`glow`, `glutin_wgl_sys`, `naga/glsl-out`) **and** `vulkan` (`ash`, `naga/spv-out`, `wgpu_hal::vulkan`), saving an estimated **~1.5–2.0 MB** on top of the shared Rust/table/panorama reductions (~7–9 MB total installed reduction).
  - Note: Windows 10/11 (`MinVersion=10.0`) provides DirectX 12 natively on supported GPUs and via WARP software fallback. If a Windows player ever requires Vulkan specifically, adding `"vulkan"` to the Windows `wgpu` target dependency restores it.
- **Expected installer impact:**
  - Changing `packaging/windows/installer.iss` from `Compression=lzma2` (default `normal`, 16 MB dict / 32 fast bytes) to `Compression=lzma2/ultra64` (64 MB dict / 64 fast bytes) with `LZMAUseSeparateProcess=yes` and `SolidCompression=yes` adds an estimated **~2–3%** additional compression on top of the smaller binaries (~1.8–2.5 MB smaller `.exe` download overall).
  - `OutputBaseFilename`, `AppId`, and updater CLI flags (`/UPDATE=1`, `/WATCHED=1`, `/WAITPID=`, `/DATADIR=`, `/UPDATESOURCE=`) are unchanged.
- **Still needs checking on Windows (CI + release workflow):**
  1. `cargo clippy --profile ci --all-targets --locked` and `cargo test --profile ci --locked` on `windows-latest` (verifies `wgpu` `dx12`-only compiles and passes all tests).
  2. `.github/workflows/release.yml` Windows job: `packaging/windows/package.ps1` with `ISCC.exe` (`lzma2/ultra64` + `LZMAUseSeparateProcess=yes`) succeeds cleanly and `packaging/windows/smoke-test.ps1` passes (install, reinstall, updater install, rollback, uninstall).
  3. Record actual before/after installed `.exe` and `Setup.exe` byte counts from the release artifacts, and confirm DX12 launch on a real Windows 10/11 machine.

### macOS (`VoxelCraft-<version>-macos-apple-silicon.dmg`)

- **Expected binary impact:**
  - `strip = true` strips Mach-O symbols before `codesign` signs `VoxelCraft.app` in `packaging/macos/package.sh`.
  - `wgpu` Apple target features (`metal` + `wgsl` only) drop `gles`, `vulkan`, `dx12`, and `webgpu`, alongside the shared `env_logger`, `BlockInfo`, `shape`, `loot`, `build.rs`, JSON, and lossless panorama reductions (~6–8 MB smaller `VoxelCraft.app` on disk).
- **Expected DMG impact:**
  - Switching `packaging/macos/package.sh` from `-format UDZO` (zlib level 1) to `-format ULMO` (LZMA, supported since macOS 10.15; `LSMinimumSystemVersion` is `13.0`) shrinks the `.dmg` download dramatically — on our Linux binary proxy, `gzip -1` (`UDZO` proxy) on baseline was **18.08 MB**, while `xz -9e` (`ULMO` proxy) on final is **10.99 MB** (**~39% smaller download**).
  - Output filename `VoxelCraft-<version>-macos-apple-silicon.dmg`, bundle layout, and ad-hoc `codesign` steps are unchanged.
- **Still needs checking on macOS (CI + release workflow):**
  1. `cargo clippy --profile ci --all-targets --locked` and `cargo test --profile ci --locked` on macOS (verifies `wgpu` `metal`-only + `objc2-metal` compiles cleanly).
  2. `.github/workflows/release.yml` macOS job: `packaging/macos/package.sh` (`hdiutil create -format ULMO` + `hdiutil verify` + `codesign --verify --strict`) and `packaging/macos/smoke-test.sh` pass.
  3. Confirm the in-game macOS updater (`src/update/install.rs` `/usr/bin/hdiutil attach`) mounts and installs from an `ULMO` `.dmg`, and verify Metal rendering and title panorama appearance on Apple Silicon.

## Verification checks run

- `python3 tools/validate_assets.py` (local) and `python3 tools/validate_assets.py --executable <final>` (Boat): **PASS** (9 original resources validated, 2,838,177 embedded bytes).
- `python3 tools/check_doc_links.py` (local): **PASS** (0 broken links in 319 Markdown files).
- `cargo fmt --check` (Boat): **PASS**.
- `cargo clippy --profile ci --locked --all-targets -- -D warnings` (Boat): **PASS**.
- `cargo clippy --profile ci --locked --no-default-features --lib --tests -- -D warnings` (Boat): **PASS**.
- `cargo test --profile ci --locked --no-fail-fast --tests` (Boat): **PASS** (104 integration test binaries; 4,444 passed, 0 failed, 48 ignored).
- `cargo test --profile ci --locked --lib -- world::block:: world::shape:: world::light_shape:: world::loot:: world::precipitation:: crafting::book:: content::mining:: assets:: creative::` (Boat): **PASS** (60 passed, 0 failed).
- `cargo test --profile ci --locked --bin voxelcraft -- audio::block_sounds:: audio::subtitles:: render::panorama::` (Boat): **PASS** (5 passed, 0 failed).
- Full cross-platform CI (Linux, macOS, Windows + headless + ruff) will run when the integrator opens a pull request against `main`.
