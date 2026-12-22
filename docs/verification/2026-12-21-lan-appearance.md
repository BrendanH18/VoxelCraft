# Shared-world mob appearance, 2026-12-21

**Implemented, unverified.** Owner play is outstanding. This closes the
replication gaps recorded for the [Nether and End models](2026-12-14-v1.12-track-3-textured-nether-end.md)
and [equines](2026-12-14-v1.12-track-4-textured-equines.md). The reference
here is the host drawing the same mob with VoxelCraft's existing artwork.
Those records describe the model sources and their differences from Java.
This change adds no artwork, Java code, saved fields or registry entries.
The working tree was based on `86aa3842575a`.

## What travels

The desktop host and dedicated server use the same
[`Game::send_lan_state`](../../src/app/lan.rs). Each peer receives the mobs
in its own level, including when that level is running in the background.
The guest applies the pose before the existing
[model builder](../../src/entity/model.rs) draws the textured parts and
submits held items to the [item renderer](../../src/render/block_model.rs).

* A cold strider shows its cold coat and shiver, including on a calf. A
  saddle and occupied mount affect the layers and where the strider looks.
* The piglin's actual off-hand item drives both admiration and the left
  hand's item model. The main hand determines the weapon, including picked-up
  equipment. The pose also carries dancing, fighting, arm swing, spear
  use, crossbow draw and a zombified piglin's separate weapon choice.
* The running conversion flag makes piglins, brutes and hoglins shake.
  The guest needs only the renderer's positive-timer test. The host keeps
  the countdown, the barter, the piglin's pocket and the conversion itself.
* Leather horse armor carries an optional RGB triple. Black, white and
  undyed leather are distinct. Mount gear, coats, markings, chests, carpets,
  occupancy for reins, water, rearing, grazing, chewing and tail motion
  travel with the pose. The occupancy flag assigns no player to a seat.
* The guest receives the enderman's carried block and aggressive pose,
  the ghast's charge, the attack animation, the effective baby state
  (including negative age), the animation clock and the two light bytes the
  renderer uses. The replica honors slime and magma cube sizes through 127.
  The periodic look includes the UUID for team outline lookup.

## Bounds and lifetime

[Protocol 22](../lan.md#authority-and-wire-format) keeps the pose and its
appearance together in State (tag 5). Protocol 21 peers must update. Tag
59 was free and remains unused. No game version change is required.

* The [appearance encoder and reader](../../src/entity/look/appearance.rs)
  send a plain hand as an item ID. Otherwise the seven fields are item ID,
  count, wear, enchantment bits, item data, trim and lodestone presence.
  The two text fields are bounded to 32 bytes each on input. Hand items
  carry no names, lore, books' pages, contents, map IDs, destinations or
  arbitrary component data. The piglin's main hand is excluded from the
  periodic equipment record too. A resource pack that selects a special
  model by an omitted component can still differ.
* Each received pose replaces all of these transient fields. An omitted
  field clears the previous action or layer. A mob leaving the visible set
  is removed. A conversion that keeps the UID replaces the old kind
  immediately. A level change resets the guest's entities and the
  host's record of which looks that guest has seen.
* The existing limit is 256 nearby mobs, strictly within 160 blocks, in a
  frame with at most 256 KiB of payload. Under pressure the host can drop
  periodic looks and keep the poses. If it must drop the entire list,
  the guest clears it. The host retries the full looks on the next tick
  after either case. A completely unsent state cannot update the guest.
* The host sends the current stride on first sight, once per second and
  while hurt, since a hit can kick the legs without horizontal motion.
  The swing and attack countdown are independent. Between stride updates
  the guest derives walking from observed motion. Positions and angles
  retain the existing rounding and interpolation. The two views can be at
  different points between ticks.

## Evidence

The [appearance tests](../../src/entity/look/appearance/tests.rs) encode
and decode State frames and compare the host and guest model builder's
skinned boxes, materials, lighting and held items. They check changing and
clearing fields between larger looks, including changing or removing the
dye on armor, stopping conversion and ending admiration. A save round trip
through `Entities::nether_mobs_to_string` and `load_nether_mobs` precedes
the replication of a damaged, enchanted golden axe and a dyed, saddled
horse. Malformed IDs, colors, hand records and carried blocks are exercised.
A book with 100 pages in both hands stays out of the pose and periodic
equipment.

The [TCP tests](../../src/app/lan/appearance_tests.rs) run a dedicated
server with windowless guests through the regular connection, welcome,
snapshot and receive code. They compare the interpolated models from
`Entities::mesh`, replace a piglin with a zombified piglin under the same
UID, and use different horses with one UID in the Overworld and Nether.
Before the walk and swing fix a guest joining mid-action received three
zeros for swing, walk position and speed. It now gets the host's 0.5,
10.75 and 0.375. The range check moves the Nether horse out to exactly
160 blocks and back, with an oversized stride to check that a foal's
scaled pose stays finite.

The restart test checks the ingot and the dyed leather layer on first
join, stops the server with a disk save, reopens the same world and
reconnects the guest. The initial test checked too early and found no
ingot. The server stores unloaded entities in their chunk's region record.
The test now streams the returning player's column and synchronizes
entities before checking both the reopened host and the guest. Both
render the gold and the original RGB of (39, 153, 184).

The crowded world test creates 257 piglins, leaves room in State for 256
poses without their names, then leaves too little room for the list. It
checks both recoveries on the next tick over the same connection.

## Visual checks

Boat rendered four existing scenes at 1920 × 1080 using Mesa lavapipe
under Xvfb. Inspection showed purple cold and red warm striders at both
ages, the saddle on each adult coat, the enderman holding its grass block,
the piglin family with weapons and the red and undyed leather horse armor.
These single-player scenes establish how the existing art looks.

```sh
scripts/boat-capture.sh --scene mobs-still-striders-ghast --scene mobs-still-nether-end \
  --scene mobs-still-nether-babies --scene mobs-still-horse-armor --out target/captures/lan-appearance
```

For the guest checks a temporary test fixture in Boat opened a dedicated
server on loopback with a grass floor, a small lava pool and five
mobs held still at tick 217. It polled the connection and sent normal
level snapshots every 50 ms. The regular desktop client connected through
`--join`. Both runs used the same camera at 1440 × 810.

* In `lan-appearance-guest-active` the strider on lava is red and the one
  on grass is purple. The piglin lifts a gold ingot with its sword in the
  other hand. The two horses wear cyan and red leather armor.
* In `lan-appearance-guest-cleared` the host sent ten such snapshots, then
  extended the lava under the second strider, ended admiration and
  conversion, set the first horse's armor to undyed leather and removed
  the second's.
  The server log counted 154 snapshots on this connection. Both striders
  are now red. The piglin has lowered its empty left hand and still has
  its sword. The first horse wears plain leather and the second's coat
  is bare.

The commands below are the client side of those checks. The temporary
host fixture and the ignored local captures are outside the commit.

```sh
scripts/boat-capture.sh --name lan-appearance-guest-active --out target/captures/lan-appearance-guest-active -- \
  --no-update-check --mute --no-vsync --join 127.0.0.1:43059 --profile Alex \
  --size 1440x810 --rd 2 --no-hud --pose 8.5,129,16.65,0,-6 --wait 1
scripts/boat-capture.sh --name lan-appearance-guest-cleared --out target/captures/lan-appearance-guest-cleared -- \
  --no-update-check --mute --no-vsync --join 127.0.0.1:43059 --profile Alex \
  --size 1440x810 --rd 2 --no-hud --pose 8.5,129,16.65,0,-6 --wait 2
```

A still frame cannot establish motion. The tests compare the rotations
with and without cold or conversion, including when the effect clears
between full looks. The fixture exercises presentation over a connection
without advancing AI, bartering or converting in real time.

## Automated checks

The targeted Rust checks ran in the worktree's Boat sandbox with
`scripts/boat-check.sh -- '…'`. The script fetched locked crates through
`sfw` and ran Cargo offline. Socket Firewall Free does not cover `rustup`
or `apt-get`, even when wrapped. No dependencies changed.

Default-feature Clippy passed, including the test code with warnings
treated as errors. The LAN, level and server selection passed 58 app
tests. The three new socket tests also passed on each of five repeats.
The library selections passed 168, 97 and 40 tests. The six integration
targets passed 39 tests across equipment (16), levels (1), LAN loopback
(6), progress (1), status (3) and the v0.7 regressions (12). The level and
progress tests restart a separate `voxelcraft-lan` process.

```sh
cargo clippy --profile ci --locked --lib --bin voxelcraft -- -D warnings
cargo clippy --profile ci --locked --lib --bin voxelcraft --tests -- -D warnings
cargo test --profile ci --locked --bin voxelcraft --quiet -- app::lan:: app::across_levels:: app::server::
cargo test --profile ci --locked --bin voxelcraft --quiet -- app::lan::appearance_tests::
cargo test --profile ci --locked --lib --quiet -- entity::look:: entity::model::mob_skins:: \
  entity::nether:: entity::equipment:: entity::mounts:: entity::mob_anim:: lan::
cargo test --profile ci --locked --lib --quiet -- entity::model::rigged:: entity::camel_husk:: \
  entity::happy_ghast:: entity::lightning:: entity::nautilus:: entity::shulker:: entity::sulfur_cube:: \
  entity::mob::nether_ai:: entity::mob::tests::a_hit_kicks_the_legs \
  entity::mob::tests::an_attack_swings_the_arm_over_six_ticks entity::model::babies::
cargo test --profile ci --locked --lib --quiet -- entity::chunk_storage:: entity::motion:: \
  entity::holder:: entity::model::tests::
cargo test --profile ci --locked --test lan_loopback --test lan_dimensions --test lan_progress \
  --test lan_status --test java_mob_equipment --test release_0_7
```

Headless Clippy, the 168 headless library tests and the same 39
integration tests with client dependencies disabled all passed.

```sh
cargo clippy --profile ci --locked --no-default-features --lib -- -D warnings
cargo test --profile ci --locked --no-default-features --lib --quiet -- entity::look:: \
  entity::model::mob_skins:: entity::nether:: entity::equipment:: entity::mounts:: entity::mob_anim:: lan::
cargo test --profile ci --locked --no-default-features --test lan_loopback --test lan_dimensions \
  --test lan_progress --test lan_status --test java_mob_equipment --test release_0_7
```

Local `cargo fmt --check` and `git diff --check` passed.
`python3 tools/check_doc_links.py` reported zero broken links in 412 files.

CI is the full check. This worktree was not pushed, so there is no CI
result here. macOS Metal, Windows and ordinary player interaction remain
untested here. No frame-time run was made.
