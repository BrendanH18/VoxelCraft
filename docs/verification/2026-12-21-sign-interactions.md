# v1.12 Track 6 sign interactions, 2026-12-21

[Roadmap](../roadmap.md#v112-plan-2026-12-14) ·
[Requirements](../requirements.md) ·
[Earlier Track 6 evidence](2026-12-14-v1.12-track-6-text-commands.md#remaining-differences-from-java)

**Implemented, unverified in owner play.** This covers DEF-03 and BLD-05b
sign interactions on top of `86aa3842`. The command, use, save and network
checks below are automated.

## Authoring and use

With a supporting block at (10, 140, 10), this operator command puts a
greeting on the north-facing side of a standing sign.

```text
/setblock 10 141 10 oak_sign{allow_op_features:true,front_text:{messages:[{text:"Welcome",color:"green",click_event:{action:"run_command",command:"tellraw @s 'Hello'"}},"","",""]}}
```

An operator can also change a placed sign with `/data merge block` or
`/data modify block`. The same sign codec serves template block data.
Use `back_text` for the reverse and `is_waxed:true` to lock both sides.
The opt-in flag is separate from wax. It defaults to false, even for a
sign placed by an operator. A click on an action with the flag off gives
the player one red action-bar message, “Click actions are disabled for
this sign”.

- Use picks the sign with the player's ordinary block ray and the side
  from the player's position relative to the board. Standing, wall,
  hanging and wall hanging signs use the same path. Command defaults face
  north. Explicit rotation, facing, attachment and waterlogging use the
  existing block states.
- Each of the four **root** styles on the faced side can supply an
  action, including on an empty line. A component list uses the first
  component's root. Actions in siblings, hover text or typed strings
  cannot become root actions. The server takes the four roots in order
  before running any, so a command that removes the sign does not cancel
  later lines.
- `run_command` uses the existing command dispatcher, with the clicking
  player as `@s`, the sign's level and centre, zero rotation and
  permission level 2. The player keeps their own permissions. Command
  success, failure and administrator feedback stay silent. Commands that
  deliberately send messages, such as `tellraw`, still do so.
  `show_dialog` uses the dialog registry or an inline definition and
  `custom` uses the existing custom-action log. Other click types,
  including suggested commands and links, have no sign action.
- Waxed signs consume use and play their waxed-interaction sound. A
  successful dye, ink, glow ink or honeycomb use also runs the side's
  actions. Only an unwaxed sign without another editor accepts changes.
  The usual sneak bypass with an item in either hand and the hanging
  sign chaining rules still apply. A waxed side with a root
  `run_command` takes priority over chaining.
- A fresh placement opens the front. A later use opens the faced side
  for a player who can build when every message has a literal root and
  no sign action consumes the use. Submitting replaces all four lines
  with literals in their respective root styles. Empty roots retain
  their styles. The first visible child's style, links and extras do
  not carry over. The CLI's existing `sign` action opens and submits a
  named side locally in one step.

## Authority and saved data

The host, controller, CLI and dedicated guest all go through the shared
use path. A pending click belongs to one player and carries references
to that side's live components. Dispatch consumes it once, checking the
level, player state, ray, border, side, flag and roots again. Neither a
use nor an edit packet supplies a command or its source. An item's
custom data is never loaded as a sign's block entity.

An editor belongs to one player, block and side in the live level.
Submission checks ownership, build permission, reach, border, wax and
editability. A player leaving the level, dying or moving out of range
loses the editor. Replacement, waxing or a command changing the sign's
data also cancels it. Editors do not survive a save or a clone.

- **LAN tag 60** carries a `SignUpdate` with a 32-bit editor serial and
  exactly four literal lines of at most 384 UTF-16 units each. Four valid
  lines can exceed the 1,024-byte `Command` limit. The server supplies
  the position and side from its own open request, rechecks spawn
  protection and rejects unmatched or replayed edits. The old unbound
  `sign …` LAN action is rejected. The first `sign_edit` snapshot carries
  the board state, colour and four lines even if the nearby wood entries
  exceed the frame budget. Later snapshots keep only the active serial.
  The integrated build uses protocol 22 on both ends.
- The level and chunk wood records retain the plain `s:` entry and the
  `st:` entry with hex-encoded component JSON. `st:` now keeps the
  authored tree including the root, even when that root renders no
  characters. An optional `sx:x,y,z=enabled;front;back;revision` entry
  stores the opt-in bit, distinct four-message filtered copies as
  hex-encoded JSON and the last change's save generation. Missing fields
  in older saves grant no authority. Existing plain and styled saves
  still load. Older saves that flattened a line into rendered runs
  cannot recover a lost root style from those runs. A wood snapshot
  omits the grant and revision, and a replica ignores either even if
  sent one.
- After an interrupted save, a newer region record can hold a
  replacement sign in a cell where the level file still has a command.
  Recovery takes the newer sign as a unit, including an explicit
  revocation. A fresh placement always replaces any stale entry at that
  position. This follows the command-block precedent in
  [region storage](../../src/world/chunk_records.rs).
- A command clone copies the sign data. Water changes and rotation
  preserve it. A different wood or mount starts a new sign. The raw
  and filtered messages survive recolouring, waxing and reload. An
  edit replaces the edited side's filtered copy with the new literals.

## Reference and limits

Compared with Java 26.4 in the Boat `voxelcraft-javaref` snapshot. The
temporary reference sandbox was deleted. The implementation uses the
behaviour of `SignBlockEntity`, `SignText`, `SignBlock`,
`CeilingHangingSignBlock`, `WallHangingSignBlock`,
`ServerPlayerGameMode.useItemOn`, `BlockInput.place`,
`BlockItem.updateCustomBlockEntityTag`, `BlockEntityTypes.OP_ONLY_CUSTOM_DATA`,
`ComponentSerialization` and `ServerboundSignUpdatePacket`. No reference
code or assets were copied.

- VoxelCraft has no account filtering preference or moderation service.
  It displays and uses the raw side and preserves distinct valid
  `filtered_messages` for data and saves. It continues to use the
  existing font and edit-width limits.
- The operator paths here are block data and commands. VoxelCraft has
  no sign item component transfer for `sign_text_front`,
  `sign_text_back`, `waxed` or creative operator `block_entity_data`.
  A sign item places a fresh, unprivileged sign.
- The [combined build](2026-12-21-three-month-build.md#placing-a-block-with-stored-data)
  supports inline data for all four block data readers. General NBT on
  `/fill` and block predicates remains outside this change. Commands
  use the dispatcher's existing supported syntax and limits, including
  the integrated host restriction on guest `difficulty`, `gamerule`,
  `seed` and `setworldspawn` world commands. The game applies some
  commands, such as `time`, after dispatch. A later line cannot
  observe a deferred change during that dispatch.
- The device-free LAN test harness has no GUI or full set of game
  outputs. Its `place` action dispatches sign uses and its text edit
  requires a side granted by a prior use. The production dedicated
  server uses the full game and the serial-bound edit packet.
- Sign rendering still uses unresolved components for selector, score
  and NBT text and the existing mesh rebuild cadence for obfuscation.

## Integrated CLI behaviour

The [local agent dispatcher](../../src/app/agents.rs) relinquishes any
editor it acquired during placement on both success and error. The CLI
has no open sign screen. A later explicit edit still has to acquire its
own session. A guest with a graphical editor keeps the server-issued
serial and lock until they finish or leave.

## Evidence

- [Interaction tests](../../tests/sign_interactions.rs) use the command
  dispatcher, raycast, player sessions, clone, file-backed level
  save and reload, region unload and reload and interrupted save
  recovery. They cover both sides, command order and origin,
  permissions, disabled and stale clicks, inline dialogs, custom payloads,
  dye, wax, hanging sign chaining, filtered copies, root styles, literal
  edits and custom item data.
- [Game tests](../../src/app/server.rs) exercise desktop and controller
  hands, a CLI request, dedicated guest input over TCP, spawn protection,
  the sign editor and rejected updates. [Packet tests](../../src/lan.rs)
  cover the wire bounds. [Loopback tests](../../tests/lan_loopback.rs)
  cover the device-free harness.

### Targeted checks

The Rust commands ran on Boat with `scripts/boat-check.sh --`. CI runs
the full suite on the integrated change.

```sh
cargo clippy --profile ci --locked --lib --bin voxelcraft --test sign_interactions --test lan_loopback -- -D warnings
cargo test --profile ci --locked --test sign_interactions --test lan_loopback --test wood_track --test waxing --test text_commands --test nbt_data --test command_blocks --test server_commands
cargo test --profile ci --locked --bin voxelcraft -- sign help_for_a_cli
cargo test --profile ci --locked --lib -- sign world::wood:: commands::blocks:: lan::tests::
cargo clippy --profile ci --locked --no-default-features --lib --test sign_interactions --test lan_loopback -- -D warnings
cargo test --profile ci --locked --no-default-features --test sign_interactions --test lan_loopback
cargo test --profile ci --locked --test save_compat --test save_interrupted --test world_commands --test dedicated_command_blocks --test functions
cargo test --profile ci --locked --bin voxelcraft -- app::server::tests:: app::lan::tests:: app::agents::tests:: app::gamepad::tests:: app::hands::tests::
```

Both Clippy checks passed. The first eight integration targets passed
85 tests, and the library filter passed 57. The binary sign and CLI
filter passed 24 tests and skipped the existing manual timing report.
The headless run passed all 14 interaction and seven loopback tests.
The five additional save and command targets passed 36 tests, with
the existing live-game save cycle ignored. The server, LAN, agent,
gamepad and hands filter passed 66 tests. Some binary filters overlap.

Local `cargo fmt --check`, `git diff --check` and
`python3 tools/check_doc_links.py` passed. The Boat scripts used
Socket Firewall. The Free plan excludes rustup and apt-get even
when wrapped. Both the reference and check sandboxes were deleted.

### Visual checks

The `sign-actions` capture on Boat showed the glowing, waxed back of
the spruce sign on the left and the front of the oak sign on the
right. “TRAILS” was gold and “Read the map” aqua. “WELCOME” inherited
bold dark green from its empty root, with the raw words visible.
Both boards had an italic second line and a blank third line.
The `sign-edit` scene at 1280 × 720 and GUI scale 2 opened on the
standing oak sign. All four lines, the first-line caret and Done
button were visible. These are software Vulkan captures. Owner play
and macOS Metal remain unverified.

```sh
scripts/boat-capture.sh --out target/captures/sign-interactions --name sign-actions -- \
  --no-update-check --mute --no-vsync --world signs --new --seed 42 --creative \
  --pose 0,158.25,-1.6,90,0 --place '-1,158,0,stone' --place '0,158,0,stone' \
  --rd 4 --size 1280x720 --no-hud --time 0.25 --gamerule advance_time=false \
  --command '/setblock -1 159 0 oak_sign{allow_op_features:true,front_text:{messages:[{text:"",color:"dark_green",bold:true,click_event:{action:"run_command",command:"tellraw @s \"Welcome\""},extra:[{text:"WELCOME"}]},{text:"Front side",italic:true},"",{text:"Click to greet",underlined:true,color:"blue"}],filtered_messages:["Filtered","","",""]}}' \
  --command '/setblock 0 159 0 spruce_sign[rotation=0]{allow_op_features:true,is_waxed:true,back_text:{has_glowing_text:true,color:"white",messages:[{text:"TRAILS",bold:true,color:"gold"},{text:"Back side",italic:true},"",{text:"Read the map",color:"aqua",click_event:{action:"show_dialog",dialog:{type:"minecraft:notice",title:"Trails"}}}]}}'
scripts/boat-capture.sh --out target/captures/sign-editor --scene sign-edit
```
