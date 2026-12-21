# Written books and loot lore, 2026-12-21

This follows up on the [v1.12 Track 6 text record](2026-12-14-v1.12-track-6-text-commands.md)
for DEF-03, DEF-05 and AUT-04c. The observations below cover item text
and lecterns. They make no release or owner-play claim.

## Reference and behaviour

I read the Java 26.4 server sources in the
[Boat Java snapshot](../development.md#java-reference-on-boat), under
`/home/user/java/26.4/server/net/minecraft`. No game assets or Java code
were imported.

| Source in the reference | Behaviour checked |
| --- | --- |
| `ServerPlayer.openItemGui`, `WrittenBookContent.resolveForItem` | Resolve the stack in the hand that was used, in the reader's command context, then notify the reader. The resolved bit prevents any second attempt. |
| `LecternBlock.placeBook`, `LecternBlockEntity.setBook` and `loadAdditional` | The one-argument setter and load both supply no player. Use game-master permission at the block centre with zero rotation. Only the placed copy changes. |
| `EntitySelector.checkPermissions`, `EntitySelectorParser`, `SelectorContents` | An at-sign selector requires game-master permission, including `@s`. Names and UUIDs can be literal. Only `@e` and `@n` add the alive check, so a dying source can still supply its own display name. |
| `ScoreContents`, `ComponentUtils.resolve`, `NbtContents` and `ResolutionContext` | Resolve score holders, formatted scores, selector separators, siblings, translation arguments, object fallback and show-text hover contents. Interpret NBT recursively or format tags. Stop descending past depth 100 and share the NBT counter across one resolution. |
| `WrittenBookContent.CODEC`, `resolvePage`, `ComponentSerialization.flatRestrictedCodec`, `GsonHelper.encodesLongerThan` | A title has at most 32 UTF-16 units. Generation is 0 through 3. A written page has at most 32,767 UTF-16 units of encoded component JSON, including escapes. The 100-page limit belongs to writable books. A syntax error preserves that page. One overlong result retains **all** original pages. Both outcomes mark the book resolved. |
| `SetLoreFunction`, `SetNameFunction.createResolver`, `ListOperation`, `ItemLore` and `ItemCommands.applyModifier` | Validate the requested loot entity. Resolve new lines at that entity's position and rotation with game-master permission. A command modifier's `this` is its executor. A missing entity or omitted target leaves the components unresolved. Apply the operation to the existing lines, with a 256-line limit. |

### What changes in a world

- [Component storage](../../src/commands/stack_nbt.rs) keeps structured pages
  and lore in the existing item fields. Plain pages, signed books and old
  saves remain readable. A literal page that looks like the saved style marker
  is escaped on entry. Cloning keeps the resolved state.
- [The item resolver](../../src/commands/text/item.rs) replaces the dynamic
  parts while retaining styles, click and hover data, translations and key
  binds. The client supplies its own key labels. Reading never runs a click
  action. `*` refers to the source's scoreboard identity where one exists.
  A selector returning more than one score holder leaves that page or line
  unchanged. A missing score displays as empty.
- [The authority](../../src/commands/books.rs) handles the host, controller,
  CLI and guest paths. Lecterns keep their own page index and comparator
  output. Placement, loading an unresolved saved book, a structure template
  and writing `Book` through `/data` use the block source. Opening the
  stand cannot rebind `@s` to the reader. Updating the pages issues no
  page-turn pulse.
- The guest's held stack is sent before the open request. An inventory
  transfer prioritises the selected book and budgets both large payloads and
  large lore. The [lectern sender](../../src/app/lan/lectern.rs) transmits
  only the current page to a reader within reach, then any changes and a
  close when the book disappears, is replaced or becomes inaccessible. The
  book model still comes from the block state. This uses LAN tag **61**
  in the integrated protocol 22. Both endpoints need the new packet.
- [Loot functions](../../src/loot_data/lore.rs) accept `replace_all`,
  `append`, `insert` and `replace_section`. The offset defaults to zero.
  A section's omitted size defaults to the number of new lines. A zero
  size inserts. A start beyond the old list or a result over 256 keeps
  the original list intact. Replacing with an empty list clears it.
  Conditions, named references and parameter validation go through the
  existing registry and function paths.
- The command environment looks up live entities and data. A gameplay roll
  can borrow the level mutably, so the game shares read-only player views,
  the scoreboard and command storage after tick functions. Only packs
  with contextual lore need these views. An entity selector or interpreted
  NBT can additionally request the loaded entity list. The breaker has a
  stable player ID, including when two players occupy the same position.
  In the integrated build, [pack publication](2026-12-21-pack-reload.md)
  shares the relevant registry and its text resolution scope.

## Integrated guest access

The [guest tests](../../src/app/lan/lectern.rs) also cover a page request
before opening, an entirely different lectern, a replaced book, moving
out of reach, a spectator and spawn protection. The host checks that it
sent this reader the current book before applying a button press. This
follows the active menu and permission checks in Java 26.4
`ServerGamePacketListenerImpl.handleContainerButtonClick` and
`LecternMenu.clickMenuButton`. The game uses its existing page channel.

## Evidence

- [Book and lore integration tests](../../tests/books_lore.rs) use commands,
  actual use actions, NBT round trips, stack and lectern saves, custom
  names, permissions, team prefixes, score formats, nested components,
  malformed input, oversized expansions and list boundaries. Installed tables exercise
  mining, a mob death and fishing. Command tables and inline and named
  modifiers exercise different executors, the recipient and absent loot
  parameters. [The template test](../../tests/command_leftovers.rs)
  checks the pages immediately after the placement command.
- [Server interaction tests](../../src/app/server/tests/books_lore.rs)
  connect a guest over loopback, change operator access, restart a
  dedicated server and read the frozen stack after a score change. They
  also exercise the integrated host's LAN permission switch, split-screen
  off-hand input, CLI use, and the lectern's shared page over TCP.
  [The device-free harness](../../tests/lan_loopback.rs) uses actual
  command packets for a held book and lectern. Packet tests include a
  book larger than a LAN frame, truncation, invalid flags and page bounds.

### Targeted checks

The client-enabled run passed Clippy with warnings denied, 151 tests in
15 integration targets, 66 library tests and 48 client tests. The client
tests include receipt of the resolved inventory before the first open
request, page updates without reopening the menu and taking the same
stack from the stand.

```sh
scripts/boat-check.sh -- '
  cargo clippy --quiet --profile ci --locked --lib --bin voxelcraft --test books_lore \
    --test predicates --test lan_loopback --test command_leftovers -- -D warnings &&
  cargo test --quiet --profile ci --locked --test books_lore --test text_commands --test styled_text \
    --test stack_components --test pack_loot_context --test pack_loot_leftovers --test pack_loot_tags \
    --test fishing_loot --test predicates --test lan_loopback --test entity_chat_commands \
    --test command_leftovers --test scoreboards --test world_commands --test server_commands &&
  cargo test --quiet --profile ci --locked --lib -- commands::text commands::selector \
    commands::chat commands::data commands::template commands::entity_nbt loot_data:: \
    content::books inventory::extra session::books world::workstations lan::tests \
    entity::bobber &&
  cargo test --quiet --profile ci --locked --bin voxelcraft -- \
    app::server::tests::books_lore app::lan:: app::books app::gamepad::tests
'
```

The headless configuration passed Clippy and 104 tests in nine
integration targets with client features disabled. Both configurations
include the 18 book and lore tests. Local `cargo fmt --check`,
`git diff --check` and `python3 tools/check_doc_links.py` passed.

```sh
scripts/boat-check.sh -- '
  cargo clippy --quiet --profile ci --locked --no-default-features --lib --test books_lore \
    --test predicates --test lan_loopback --test command_leftovers -- -D warnings &&
  cargo test --quiet --profile ci --locked --no-default-features --test books_lore --test text_commands \
    --test pack_loot_context --test entity_chat_commands --test fishing_loot --test stack_components \
    --test predicates --test lan_loopback --test command_leftovers
'
```

### Visual evidence

The two scripted scenes ran on Boat under Xvfb with Mesa's software
Vulkan driver. They used a 1280 × 720 window at GUI scale 3. The local
output folders and their capture manifests are ignored by Git.

- The first page of the two-page book showed a blue heading, the name
  `Ada` in green, the score `27` in red and the jump binding `Space` in
  purple. The forward arrow and Done button remained visible.
- The compass tooltip kept its original purple italic line. The three
  appended lines showed the same reader, score and key binding in green,
  red and aqua. The reader's name also retained its bold style.

```sh
scripts/boat-capture.sh --out target/captures/books-lore --name written-book -- \
  --new --seed 15 --profile Ada --survival --allow-commands \
  --pose 0.5,160,0.5,90,-20 --rd 3 --size 1280x720 --gui-scale 3 \
  --command '/scoreboard objectives add points dummy' \
  --command '/scoreboard players set @s points 27' \
  --command '/item replace entity @s weapon.mainhand with written_book[written_book_content={title:"Journal",author:"Bo",pages:[{text:"Expedition log\n\n",bold:true,color:"dark_blue",extra:[{text:"Reader: ",bold:false,color:"black"},{selector:"@s",color:"dark_green"},{text:"\nPoints: ",bold:false,color:"black"},{score:{name:"*",objective:"points"},color:"dark_red"},{text:"\n\nJump: ",bold:false,color:"black"},{keybind:"key.jump",color:"dark_purple"}]},"End"]}]' \
  --open-book

scripts/boat-capture.sh --out target/captures/books-lore-tooltip --name set-lore -- \
  --new --seed 15 --profile Ada --survival --allow-commands \
  --pose 0.5,160,0.5,90,-20 --rd 3 --size 1280x720 --gui-scale 3 \
  --command '/scoreboard objectives add points dummy' \
  --command '/scoreboard players set @s points 27' \
  --command '/item replace entity @s weapon.mainhand with compass[lore=["Expedition log"]]' \
  --command '/item modify entity @s weapon.mainhand {type:"set_lore",mode:"append",entity:"this",lore:[{text:"Reader: ",color:"dark_green",extra:[{selector:"@s",bold:true}]},{text:"Points: ",color:"red",extra:[{score:{name:"*",objective:"points"}}]},{text:"Jump: ",color:"aqua",extra:[{keybind:"key.jump"}]}]}' \
  --open-inventory --cursor 423,594
```

## Limits of this evidence

- The game shows the raw version of a filterable page or title. The input
  codec checks filtered alternatives too. This work does not add a chat
  filtering service or a second set of pages to player saves. Click and
  hover fields survive resolution. Book screens still lack hit testing
  for those events.
- The command checks use `/data` on a lectern and `/place template`.
  The [combined build](2026-12-21-three-month-build.md#placing-a-block-with-stored-data)
  also loads `Book` and `Page` on `/setblock`. Inline lectern data in
  `/fill` remains unsupported.
- Game tables that roll with the simulation use a per-tick view for
  nearby entities, scores and storage. Changes after that snapshot may
  first appear in the next tick. Values supplied directly by a loot
  context, including a mob's death, can update its view during the roll.
  Simulation entity NBT without a live command server includes position,
  motion, rotation, ground state, tags, player level and food, selected
  item and custom name where available. Some specialised predicates and
  other NBT fields require a richer environment. Block NBT needs a roll
  that can read a world. The device-free loopback harness has no
  scoreboard or command storage of its own. The dedicated server uses
  the game's full command environment.
- The saved-field ceiling is 8 MiB. The resolver also bounds work, JSON
  nesting and intermediate expansion. A book that expands past these
  limits keeps the original pages and marks them resolved. Lore keeps
  an unresolvable line and leaves the previous component intact if the
  replacement field would be too large. Very large guest inventories
  can omit lower-priority details from their 32 MiB display copy.
  These display limits leave the authoritative stacks intact. The saved
  identifiers and schema are unchanged.
- CI supplies the full suite and the macOS and Windows builds. These
  focused Linux checks do not cover Metal, physical controller use or
  owner play. The project scripts use Socket Firewall for package
  operations. Socket Firewall Free does not cover rustup or apt-get.
