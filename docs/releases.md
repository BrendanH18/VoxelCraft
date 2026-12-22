# Building downloadable releases

The release packages target Windows x64 and macOS 13+ on Apple Silicon. Intel
Macs and Linux are supported for source builds but have no release package.
No verified publisher signing certificates or notarization are used.

See [published updates](delivery-records.md#published-updates) for the
versions players received and [the latest public download](https://github.com/BrendanH18/VoxelCraft/releases/latest)
for what the updater offers now.

## Automated builds

`.github/workflows/release.yml` builds on native Windows and Mac (Apple silicon)
GitHub-hosted runners using the Rust toolchain `rust-toolchain.toml` pins (the
one CI tests with) and the committed Cargo.lock. It checks
formatting, runs Clippy and tests, generates dependency license notices, then
packages and smoke-tests the downloads. Windows uses a static C runtime so users
do not need a separate Visual C++ redistributable installation.

- Push a `release/*` branch to build downloadable workflow artifacts.
- A manual workflow run builds artifacts, without publishing.
- Push a two-part version tag, such as `v0.9` or `1.0` (owner, 2026-10-22),
  to build both packages. The tag names Cargo version `0.9.0` / `1.0.0`, and
  `packaging/check-version.py` rejects a tag that doesn't match Cargo.toml.
  A three-part tag such as `v0.9.1` still works for a fix release. CI points
  the bundled notices' VoxelCraft source link at the built commit
  (`packaging/source-link.py`), since no `v0.9.0` tag exists. When both
  packages pass, the workflow creates a **draft** GitHub Release with signed
  SHA-256 checksums and the notes from `packaging/RELEASE-NOTES.md`.
  The workflow never publishes automatically.
  Rerunning a tag build refreshes an existing draft's downloads; published
  releases are left unchanged.
- Each package job may run for 150 minutes.

Update Cargo.toml, Cargo.lock and the release notes together for each version.
Before pushing a tag, check out the exact commit it will point at and check
that the tag names that commit's Cargo version, as the build will (the
`v0.15` tag of 2026-11-18 failed here because Cargo.toml still said 0.14.0).
Use the tag you are about to push:

```sh
git checkout --detach <commit> && git status --short   # nothing listed
GITHUB_REF_TYPE=tag GITHUB_REF_NAME=<tag> python3 packaging/check-version.py
```

Review both package jobs, the signed checksums and the draft's player-facing
notes before publishing through GitHub Releases. Check that the upgrade
advice, known limitations and filenames match the version being shipped.
Do not move published version tags or replace published binaries; create a new
version for fixes so downloads remain identifiable.

## Confirm publication

Keep approval, tagging, draft creation and publication separate. A release
preparation change can record approval and any playtest exception. Wait for
GitHub to report a public, stable release before marking it shipped.

After publishing as the latest release, run this from the release version
on Boat. The check uses the game's public GitHub endpoint without a token,
compares the offered version with Cargo, downloads both packages and checks
their sizes, SHA-256 hashes and Ed25519 signature. It installs nothing.
It is opt-in because ordinary builds can be ahead of the public release.

```sh
scripts/boat-check.sh -- 'cargo test --profile ci --locked --bin voxelcraft -- --ignored --exact update::tests::published_release_matches_this_build --nocapture'
```

Confirm that **one test passed** and the printed release link names the
intended tag. Record that link, GitHub's `published_at` time in UTC, the
tagged commit and any bundled versions in
[published updates](delivery-records.md#published-updates). Include the
[save fixture from the published tag](saves.md#published-release-fixtures)
with that record so the upgrade tests cover the new download. Update the
[release plan](roadmap.md#release-plan) to match. If the updater still
offers a previous release, report that separately and check again before
claiming the new update is available. A playtest waiver leaves the
[requirement inventory](requirements.md) unchanged.

## Updates

From v0.10 the game updates itself from the latest *published* GitHub Release
([Updating VoxelCraft](updates.md)). Publishing a draft offers that version to
every player, so publish only what everyone should get.

- The tag build signs `SHA256SUMS.txt` with the `UPDATE_SIGNING_KEY` secret
  (`packaging/sign-checksums.sh`) and attaches `SHA256SUMS.txt.sig`. Without
  the secret, or with a key missing from `packaging/update-keys.txt`, the
  build fails: games refuse unsigned releases. See
  [the signing key](updates.md#the-signing-key).
- The updater finds its download by name, so keep the asset names
  (`VoxelCraft-<version>-windows-x64-Setup.exe`,
  `VoxelCraft-<version>-macos-apple-silicon.dmg`) unchanged.
- The release body is the in-game "what's new" text.
- The installer's update mode (`/UPDATE=1 /WAITPID=<pid>`) waits for the game
  to exit and reopens it afterwards; the Windows smoke test exercises it.

Players on v0.9 and earlier update by hand, as
[Updating VoxelCraft](updates.md#updating-by-hand-v09-and-earlier) describes.

## Local macOS build

Install the desired Rust target(s), then build with the deployment target set:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release --locked --target aarch64-apple-darwin
cargo install cargo-about --locked --features cli --version 0.9.3
cargo about generate --locked --fail --target aarch64-apple-darwin \
  --output-file packaging/THIRD-PARTY-LICENSES.html packaging/licenses.hbs
bash packaging/macos/package.sh aarch64-apple-darwin
bash packaging/macos/smoke-test.sh dist/VoxelCraft-0.3.0-macos-apple-silicon.dmg
```

For an Intel Mac source build, use `x86_64-apple-darwin` instead. The smoke test
must run on a machine capable of executing the packaged architecture. The script creates
`VoxelCraft.app` (with the `voxelcraft-agent` client in `Contents/MacOS`), adds
metadata/icons/notices and an Applications shortcut, then
produces a compressed DMG in `dist/`. Its ad-hoc integrity signature supplies no
developer identity and does not satisfy Gatekeeper's publisher/notarization checks.

## Local Windows build

Use Windows with Rust's MSVC toolchain, Visual Studio C++ build tools, and
[Inno Setup 6](https://jrsoftware.org/isinfo.php). In PowerShell:

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release --locked --target x86_64-pc-windows-msvc
cargo install cargo-about --locked --features cli --version 0.9.3
cargo about generate --locked --fail --target x86_64-pc-windows-msvc `
  --output-file packaging/THIRD-PARTY-LICENSES.html packaging/licenses.hbs
./packaging/windows/package.ps1
```

The installer in `dist/` installs the game and `voxelcraft-agent.exe` for the
current user. It creates Start Menu shortcuts for the game and for hosting
agent players on loopback, optionally a desktop shortcut, and an uninstaller. Its
stable AppId lets later versions upgrade the same installation. Keep that ID.
The automated install/reinstall/uninstall test runs only on disposable CI runners.

## Player data and old saves

The default data root is `%LOCALAPPDATA%\VoxelCraft` on Windows and
`~/Library/Application Support/VoxelCraft` on Mac. Worlds live under
`saves/<name>`, settings in `saves/options.txt`, custom skins in `skins/`
([custom skins](gameplay.md#custom-skins)), and logs in `voxelcraft.log`
and `voxelcraft.previous.log`. Installers never remove this directory.

On the first normal launch, if `<data-root>/saves` does not exist, `./saves` in
the working directory is copied into it. Originals remain untouched; the copy
is staged before it becomes visible, and failures stop startup rather than
silently creating a fresh world. Symlinks/special files require manual import.
To migrate source-build saves automatically, launch the new binary from the old
repository folder before launching the installed shortcut. After a first launch
has created the new saves directory, quit and manually copy individual world
folders instead, preserving any newer worlds.

`--data-dir <folder>` uses an isolated root and never imports legacy saves. Use
it for screenshots, development experiments and manual release testing.
World names are limited to 1–64 ASCII letters, digits, hyphens or underscores;
Windows reserved device names are rejected on all platforms.

Save downgrades are unsupported. This version reads older furnace saves,
but versions from before experience was added cannot read the new furnace
records and discard their saved contents and cooking state. Before upgrading,
quit the game and copy each complete `saves/<name>` world folder, including
its dimension subfolders, to a backup outside the active saves directory.
To return to an older build, restore its pre-upgrade backup while the game
is closed; keep the upgraded world separately rather than opening it in that build.

From v0.11 every save records the version that wrote it (`version=0.11.0` in
`level.txt`; older worlds have none and show as "unknown"). Select World shows
it, and opening a world saved by a newer version first shows Java's
"Downgrading a world is not supported" prompt: **Create Backup and Load**,
**I Know What I'm Doing!** or **Cancel**. That backup, and Edit World's
**Make Backup**, copy the one world to
`<data-root>/backups/<date>_<time>_<folder>/` (UTC), which is never pruned.

The [save-compatibility policy](saves.md) says which saves the game opens, how
they are migrated and backed up, and how a damaged save is recovered.

## Unsigned first launch

Windows SmartScreen may offer **More info → Run anyway**. Windows 11 Smart App
Control or managed-device policies may block unsigned code with no exception.
See [Microsoft's documentation](https://learn.microsoft.com/en-us/windows/apps/develop/smart-app-control/overview).

Mac users copy the app to Applications, try launching once, then use
**System Settings → Privacy & Security → Open Anyway**, when available.
See [Apple's instructions](https://support.apple.com/en-us/102445).
These packages do not disable security settings or strip quarantine metadata.

## Manual validation before publishing

CI verifies binary launch through a headless benchmark, package contents and
Windows install/reinstall/uninstall with preserved save fixtures. It does not
verify the graphics/audio/input experience or downloaded-file security prompts.
On clean personal test machines, with the actual downloaded artifacts:

1. Install and launch through Finder or the Start Menu, without Rust installed.
2. Confirm the unsigned-app prompt instructions match the device's policy.
3. Play survival and creative; check graphics, audio, input and fullscreen.
4. Change options, modify a world, quit and reopen; verify both persist. On Mac,
   check Command-Q as well as closing the window or using Save and Quit to Title.
5. Reinstall/replace the app, then uninstall; verify saves remain.
6. Test the oldest supported OS and each advertised architecture before claiming
   full compatibility. A minimum deployment target does not replace those tests.

Icons are generated from procedural geometry by
`python3 packaging/generate-icons.py`. Commit the PNG, ICO and ICNS outputs.
Dependency notices are generated for each build and are not committed.
