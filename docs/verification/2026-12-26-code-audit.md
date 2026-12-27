# Code audit and clean-up, 2026-12-26

An audit of the whole repository at `296f8aac` looked for unused data, dead
code, repeated logic and bugs. This records what was fixed, what was
removed and what is still open. Nothing here has been played yet.

## Fixed

Each has a regression test.

- The mod SDK's `Level` holds a custom dimension, so events and replies
  from one parse. `Level` gained the variant `Custom`, and `world.level_number`
  gives a level's number. A mod that matches `Level` exhaustively or casts
  it with `as` needs a small change ([mods](../mods.md)).
- Mobs killed by a blast no player caused drop their loot and equipment.
- A fishing catch flies to the player at Java's speed.
- A cauldron is a job site, so villagers can become leatherworkers.
- A banner keeps its patterns and name when placed.
- Survival follows the `max_health` attribute, above and below 20.
- Skeletons and witches move on when they lose a target they were walking to.
- Streamed music can't read past the end of its buffer.
- A data pack's unknown enchantment id is never rolled. It could crash the game.
- A `clamped` level value whose minimum isn't below its maximum is refused
  when the pack loads. It could crash the game.
- A blaze plays its burning sound, one tick in 24. This was found while
  removing the old mob AI.

## Removed or merged

- About 44,000 lines of extracted Java data no test read. The extractors no
  longer write those fields.
- The old mob AI the goal tables had replaced, and functions, fields and
  branches nothing used.
- Repeated logic in three batches: test contexts, mob voices, screens that
  open an editor, support checks, clicks, dye recipes, and small helpers
  (`Mth.getSeed`, `wrapDegrees`, the seed mix, shuffles, melee reach and
  `findNearestBlock`). Dolphins and foxes now use Java's exact float reach,
  which moves it by about 4e-8 blocks.

Repeated code in saving and loading was left alone until a test covers
every saved field.

## Two unreliable tests

- `odd_requests_leave_the_game_running_and_the_world_whole` passed by
  chance: before this work 2 of 235 ride requests and 1 of 235 intent
  requests went through. It now gives half of them living mobs.
- `a_pack_switch_and_a_mod_observatory_share_one_window_and_reopen_apart`
  failed 50 of 60 runs on the original code with 12 running at once. The
  crystal stands in the chunk beside the player's, and the test didn't wait
  for it. It now passes 120 of 120, as does
  `the_workshop_capture_reaches_the_switch_with_a_right_click`, which had the
  same gap.

## Checks

On Boat (x86_64 Linux) with the `ci` profile:

- `cargo clippy --all-targets -- -D warnings`, with and without default
  features: no warnings.
- Library, binary and integration tests: 8,534 passed, none failed. The last
  test fix came after this run. The `custom_tests` module, 120 repeats of the
  two workshop tests and Clippy ran again with it.
- `python3 -m unittest discover -s tools -p 'test_*.py'`, Ruff, the
  documentation links and `scripts/build-mods.sh --test`: all pass.

The original pass left macOS, Windows and headless testing to CI.
The second round records [client and headless checks](2026-12-27-v1.15-audit.md#combined-checks),
[save and upgrade runs](2026-12-27-v1.15-audit.md#save-and-upgrade-checks),
an [output comparison](2026-12-27-v1.15-audit.md#output-digests)
and [software rendering checks](2026-12-27-v1.15-audit.md#screenshots).
Owner play remains open.

## Findings at the time of the audit

The audit found these 182 by reading the code against the Java
source. The [1.15 follow-up](2026-12-26-v1.15-reliability.md) addresses
13 medium and 28 low findings. The [next round](2026-12-27-v1.15-audit.md)
covers the remaining 21 medium and 120 low findings. All but one are
addressed. The enchanting text is partial. Each link gives the outcome
and its limits.

### Medium

- /give drops SNBT number types and refuses typed arrays in components. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- A book signed at the keyboard or by a LAN guest is always by "Player". [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- Taking a potion from a brewing stand with a number key or the drop key never fires BREWED_POTION. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- Sculk shriekers never answer players in a level the host isn't in. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- A raised shield does not stop explosions for LAN guests, split-screen seats and CLI agents. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- A resource pack's replacement for a loud sound loses the sound's long range. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- Loot and predicate contexts name a custom dimension `minecraft:<ns>:<path>`. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- /gamerule always returns 1 instead of the rule's value. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- books::wrap does not break an over-long word that follows another word. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- Link and signed-command confirmation screens show raw translation keys. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- The End fight's dragon loses its position, heading and phase on every save and reload. [Addressed](2026-12-26-v1.15-reliability.md#persistent-state)
- A blaze's fireball flies straight through mobs. [Addressed](2026-12-27-v1.15-audit.md#arrows-and-fireballs)
- A still happy ghast snaps to a half turn, not a quarter turn. [Addressed](2026-12-27-v1.15-audit.md#leads-and-happy-ghasts)
- A led boat can't be tied to a happy ghast (or any other mob). [Addressed](2026-12-27-v1.15-audit.md#leads-and-happy-ghasts)
- Burning in sunlight deals 2 damage a second instead of Java's 1. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- Wandering traders never flee vexes, pillagers, illusioners or zoglins. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- A pig or strider can't be steered with the stick in the off hand. [Addressed](2026-12-27-v1.15-audit.md#mounts-and-golem-construction)
- Nautiluses' 0.3 knockback resistance is declared and tested but never applied. [Addressed](2026-12-27-v1.15-audit.md#knockback-and-impaling)
- An arrow stuck for more than 10 seconds vanishes when its block is broken. [Addressed](2026-12-27-v1.15-audit.md#arrows-and-fireballs)
- Golems of one kind standing within 0.1 block of each other are reduced to one on load. [Addressed](2026-12-26-v1.15-reliability.md#persistent-state)
- The entity `movement` predicate multiplies a blocks-per-second velocity by 20 again. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- Attached icicles' frost shell draws the wrong texture: layer bit 12 is dropped for plane code 29. [Addressed](2026-12-27-v1.15-audit.md#moving-models-and-texture-details)
- Lava hurts a player anywhere in the block, not only below the lava's surface. [Addressed](2026-12-27-v1.15-audit.md#reach-and-fluid-contact)
- The player's attack_knockback attribute has no effect on mobs hit in melee. [Addressed](2026-12-27-v1.15-audit.md#knockback-and-impaling)
- Reach to a mob is limited by the block's centre instead of where the look ray meets the block. [Addressed](2026-12-27-v1.15-audit.md#reach-and-fluid-contact)
- Impaling does no extra damage to nautiluses and zombie nautiluses. [Addressed](2026-12-27-v1.15-audit.md#knockback-and-impaling)
- Hoppers and droppers ignore decorated pots. [Addressed](2026-12-27-v1.15-audit.md#containers-and-item-transfers)
- Blocks whose VoxelCraft name differs from the Java id get stone's map colour. [Addressed](2026-12-27-v1.15-audit.md#map-colours-and-block-properties)
- Kelp can't be placed on top of a kelp tip. [Addressed](2026-12-27-v1.15-audit.md#plant-support-and-turtles)
- Glow berries can't be placed under an aged cave vine. [Addressed](2026-12-27-v1.15-audit.md#plant-support-and-turtles)
- Saved ticks of sculk sensors, shriekers and catalysts are dropped on load, leaving them stuck. [Addressed](2026-12-26-v1.15-reliability.md#persistent-state)
- Redstone conductor test says yes for glowstone, sea lantern, TNT, redstone block, observer and pistons. [Addressed](2026-12-27-v1.15-audit.md#map-colours-and-block-properties)
- Sculk does not spread onto podzol, mycelium, sulfur or cinnabar. [Addressed](2026-12-27-v1.15-audit.md#sculk-and-dispensers)
- Wool stairs and wool slabs do not dampen vibrations. [Addressed](2026-12-27-v1.15-audit.md#sculk-and-dispensers)

### Low

- id_map example underflows when reporting free enchantment slots. [Addressed](2026-12-27-v1.15-audit.md#diagnostics)
- id_map reports thrown projectile kinds as not saved, but saves store their number. [Addressed](2026-12-27-v1.15-audit.md#diagnostics)
- --probe-village looks up village pieces in the wrong template library. [Addressed](2026-12-27-v1.15-audit.md#diagnostics)
- --help prints a line of code in two scripts. [Addressed](2026-12-27-v1.15-audit.md#diagnostics)
- `Item::lore` and `Item::named` overwrite the look of a text given as a JSON list. [Addressed](2026-12-27-v1.15-audit.md#item-text-and-entity-tooltips)
- One agent error reply lacks the protocol's version field. [Addressed](2026-12-27-v1.15-audit.md#server-commands-and-test-worlds)
- Clicking a filled beacon payment slot with the same item takes the payment out. [Addressed](2026-12-27-v1.15-audit.md#containers-and-item-transfers)
- Entity hover names some types wrongly. [Addressed](2026-12-27-v1.15-audit.md#item-text-and-entity-tooltips)
- The host's vehicle can't use a Nether portal in the End. [Addressed](2026-12-27-v1.15-audit.md#passengers-and-borders)
- Enchanting table rune text is not Java's word list or length. [Partial](2026-12-27-v1.15-audit.md#menus-and-enchanting)
- Shearing a hive with off-hand shears plays the bottle sound. [Addressed](2026-12-27-v1.15-audit.md#player-and-block-sounds)
- Off-hand slot shows no cooldown for pearls, wind charges, chorus fruit or goat horns. [Addressed](2026-12-27-v1.15-audit.md#menus-and-enchanting)
- Two tests share one server folder and can delete each other's world. [Addressed](2026-12-27-v1.15-audit.md#server-commands-and-test-worlds)
- Weapon sounds get a random pitch although their doc says Java plays them at pitch 1. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- Replaying queued inputs runs the guest's horn and bundle prediction timers extra times. [Addressed](2026-12-27-v1.15-audit.md#guest-effects-and-combat)
- Locator bar uses a 4-block third-person camera although the drawn camera may be farther back. [Addressed](2026-12-27-v1.15-audit.md#cameras-and-player-views)
- Some shield blocks are not reported for advancements. [Addressed](2026-12-27-v1.15-audit.md#guest-effects-and-combat)
- Guests get the elder guardian's Mining Fatigue without its curse sound or image. [Addressed](2026-12-27-v1.15-audit.md#guest-effects-and-combat)
- The elder guardian's curse image and sound are shown only to the desktop player. [Addressed](2026-12-27-v1.15-audit.md#guest-effects-and-combat)
- Player hurt sound ignores the damage type's effects: lava, fire blocks, magma, campfires and fireballs play the ordinary hurt cry. [Addressed](2026-12-27-v1.15-audit.md#player-and-block-sounds)
- Placing a book on a lectern is silent when a guest or second seat does it. [Addressed](2026-12-27-v1.15-audit.md#player-and-block-sounds)
- Controller cursor does not start on the hotbar in a double chest. [Addressed](2026-12-27-v1.15-audit.md#menus-and-enchanting)
- A player's own death message is sent to them under hideForOtherTeams. [Addressed](2026-12-27-v1.15-audit.md#guest-effects-and-combat)
- A console line that isn't valid UTF-8 stops the dedicated server. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- Custom dimensions are missing from the "Saving chunks for level" log lines. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- One unreadable byte in options.txt resets every option, and the next save makes it permanent. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- Cinematic camera eases when Java wouldn't if the remaining turn is exactly zero. [Addressed](2026-12-27-v1.15-audit.md#cameras-and-player-views)
- Split-screen views draw the block outline where the host view hides it. [Addressed](2026-12-27-v1.15-audit.md#cameras-and-player-views)
- The host never hears the lava burn sound. [Addressed](2026-12-27-v1.15-audit.md#player-and-block-sounds)
- Select Data Packs doesn't notice an edited pack.mcmeta in a folder pack. [Addressed](2026-12-27-v1.15-audit.md#menus-and-enchanting)
- Date splashes on the title screen use the UTC day, not the player's day. [Addressed](2026-12-27-v1.15-audit.md#menus-and-enchanting)
- Restoring a damaged world skips the newer-version and custom-dimension backup prompts. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- Wither blasts do not mark players as blown by an explosion. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- Shift-clicking a stonecutter, loom or cartography input returns it to the wrong end of the inventory. [Addressed](2026-12-27-v1.15-audit.md#containers-and-item-transfers)
- A pack record's own volume is applied wrongly. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- Parrots imitating a warden or the ender dragon play their own call. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- A command block's CustomName given as a text component is dropped, and an existing name is lost with it. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- /list on a full LAN world reports more players than its maximum. [Addressed](2026-12-27-v1.15-audit.md#server-commands-and-test-worlds)
- 'Function x returned n' is added to feedback without a matching entry in `said`, so operators are sent the wrong line. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- The advancement reward pickup sound is sent to players in other dimensions. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- `/execute if ` and `unless ` never suggest `function`. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- jf prints large and tiny floats differently from Java's Float.toString. [Addressed](2026-12-27-v1.15-audit.md#server-commands-and-test-worlds)
- /teleport refuses the negative edge that isInSpawnableBounds includes. [Addressed](2026-12-27-v1.15-audit.md#server-commands-and-test-worlds)
- Firework flight durations above 127 become 0 when a stack passes through NBT. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- Chat nbt components ignore `plain` and lose the coloured NBT that books and lore show. [Addressed](2026-12-27-v1.15-audit.md#item-text-and-entity-tooltips)
- Loot and predicate fluid checks report flowing water and lava as sources, without state. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- change_page without a page parses as page 0. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- One unsupported component drops all of a dialog item's components silently. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- Allays ignore a data pack's occludes_vibration_signals tag. [Addressed](2026-12-27-v1.15-audit.md#sculk-and-dispensers)
- A bobber that landed on a block stays 'on the ground' after the block is removed. [Addressed](2026-12-27-v1.15-audit.md#fishing-and-thrown-items)
- Arrows hurt an invulnerable mannequin. [Addressed](2026-12-27-v1.15-audit.md#mannequins-and-armor-stands)
- Mannequins burn and land as armor stands. [Addressed](2026-12-27-v1.15-audit.md#mannequins-and-armor-stands)
- Burnt, blasted and mob-broken armor stands follow entity_drops instead of block_drops. [Addressed](2026-12-27-v1.15-audit.md#mannequins-and-armor-stands)
- Any blast or mob spear stab destroys a mannequin outright. [Addressed](2026-12-27-v1.15-audit.md#mannequins-and-armor-stands)
- Decoration placement and support checks ignore moving pistons and raised shulker lids. [Addressed](2026-12-27-v1.15-audit.md#mannequins-and-armor-stands)
- Dispensers ignore an armor stand's DisabledSlots and never fill its off hand. [Addressed](2026-12-27-v1.15-audit.md#mannequins-and-armor-stands)
- A player's own firework rocket never hits them, because the two-tick owner grace is cancelled. [Addressed](2026-12-27-v1.15-audit.md#arrows-and-fireballs)
- Iron and snow golems can only be built upright. [Addressed](2026-12-27-v1.15-audit.md#mounts-and-golem-construction)
- A hatching dried ghast plays two sounds. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- A lead takes a mob off another player's lead. [Addressed](2026-12-27-v1.15-audit.md#leads-and-happy-ghasts)
- Leashing and unleashing a boat by hand is silent. [Addressed](2026-12-27-v1.15-audit.md#leads-and-happy-ghasts)
- Punching a moving TNT minecart primes it on the first hit, with a fixed 20-tick fuse. [Addressed](2026-12-27-v1.15-audit.md#minecarts-and-primed-tnt)
- Explosion damage to boats and carts is neither added up nor shown. [Addressed](2026-12-27-v1.15-audit.md#minecarts-and-primed-tnt)
- Skeletons without a bow hit for 3 instead of Java's default 2. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- Health Boost expiring over a weaker hidden Health Boost leaves a mob above its maximum health. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- A riding zombie's melee reach ignores its mount's box. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- Dolphins never follow a player riding a nautilus. [Addressed](2026-12-27-v1.15-audit.md#mounts-and-golem-construction)
- Fed baby dolphins' growth particles spread over twice the intended height. [Addressed](2026-12-27-v1.15-audit.md#mounts-and-golem-construction)
- Frogs take full fall damage on beds and shelf mushrooms. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- /attribute step_height is ignored for walking ravagers and copper golems. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- /attribute safe_fall_distance and fall_damage_multiplier have no effect on frogs and wolves. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- Mobs other than raiders and the 2b kinds retaliate against ghasts. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- Killer bunnies and llamas ignore scoreboard teams when they pick and keep targets. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- is_sand leaves out suspicious sand, against its own doc and the block tag. [Addressed](2026-12-27-v1.15-audit.md#plant-support-and-turtles)
- A snow golem keeps walking to where a dead target stood. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- Parched is missing from the skeleton weapon preference and pickup rules. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- Swimming striders play the hostile swim sound. [Addressed](2026-12-27-v1.15-audit.md#mounts-and-golem-construction)
- Primed TNT hops at half Java's upward speed. [Addressed](2026-12-27-v1.15-audit.md#minecarts-and-primed-tnt)
- An active conduit's cage, bob and eye move in tick steps because the partial tick is dropped. [Addressed](2026-12-27-v1.15-audit.md#cameras-and-player-views)
- Items held by villagers, wandering traders and witches don't tell item models who holds them. [Addressed](2026-12-27-v1.15-audit.md#cameras-and-player-views)
- Feeding cactus to an age-locked baby camel still makes it grow. [Addressed](2026-12-27-v1.15-audit.md#mounts-and-golem-construction)
- Piglin weapon preference ignores a data pack's #piglin_preferred_weapons. [Addressed](2026-12-27-v1.15-audit.md#targeting-and-weapons)
- A stacked passenger is left behind when its mount rides a cart or boat through a portal. [Addressed](2026-12-27-v1.15-audit.md#passengers-and-borders)
- A leashed boat keeps its lead through a portal. [Addressed](2026-12-27-v1.15-audit.md#passengers-and-borders)
- The critical arrow bonus can never reach Java's maximum. [Addressed](2026-12-27-v1.15-audit.md#arrows-and-fireballs)
- The raid centre ignores occupied bells and may count claims from another dimension. [Addressed](2026-12-27-v1.15-audit.md#villager-claims-and-raids)
- A villager egg's villager/variant is ignored when the egg makes a baby. [Addressed](2026-12-27-v1.15-audit.md#villager-claims-and-raids)
- Player-thrown snowballs, eggs, ice balls and wind charges use uniform spread instead of Java's triangular shoot noise. [Addressed](2026-12-27-v1.15-audit.md#fishing-and-thrown-items)
- Snowballs, eggs and ice balls apply drag before gravity, the reverse of Java's ThrowableProjectile.tick. [Addressed](2026-12-27-v1.15-audit.md#fishing-and-thrown-items)
- Vault eject sound ignores the ejection progress. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- A burning trident is recorded as not on fire in the loot context. [Addressed](2026-12-27-v1.15-audit.md#fishing-and-thrown-items)
- Hiding villagers can pick a different first bed than Java where a chunk section holds more than 12 beds. [Addressed](2026-12-27-v1.15-audit.md#villager-claims-and-raids)
- A newborn villager can take a bed still held by a villager in another dimension. [Addressed](2026-12-27-v1.15-audit.md#villager-claims-and-raids)
- When a warden digs away, the mob moved into its place skips an update. [Addressed](2026-12-27-v1.15-audit.md#movement-and-health)
- The mace's Wind Burst uses knockback resistance instead of explosion knockback resistance on mobs. [Addressed](2026-12-27-v1.15-audit.md#knockback-and-impaling)
- The burp after eating and the respawn-anchor deplete sound are never played. [Addressed](2026-12-27-v1.15-audit.md#player-and-block-sounds)
- A plain custom name starting with U+0001 makes the saved inventory unreadable. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- A suspicious stew with an infinite Jump Boost becomes an 8-second one. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- Dragon's breath made consumable leaves a glass bottle, which Java does not do. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- Harness gives advancement rewards in the Overworld to players in other levels. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- environment_attribute_check never holds, although the game has environment attributes. [Addressed](2026-12-27-v1.15-audit.md#environment-and-enchantments-in-loot)
- set_attributes amounts are never validated. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- --help omits four accepted benchmark scenes. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- The --gui-scale error names a flag that doesn't exist. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- clear_one_shot forgets --stats, --dye, --pot and --projectile. [Addressed](2026-12-26-v1.15-reliability.md#opening-an-existing-world)
- Moving piston heads are always drawn with the long arm; the extracted short=true models are never used. [Addressed](2026-12-27-v1.15-audit.md#moving-models-and-texture-details)
- Nether gold ore never drops experience. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- A mod block's FacingMode::All breaks look-direction ties the opposite way from Java. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- SNBT \u escapes refuse surrogate pairs that Java accepts. [Addressed](2026-12-26-v1.15-reliability.md#persistent-state)
- Lists of mixed tag types are written as corrupt binary NBT. [Addressed](2026-12-26-v1.15-reliability.md#persistent-state)
- Bubble column ambience plays about twice as often as in Java. [Addressed](2026-12-27-v1.15-audit.md#sound-range-and-event-timing)
- A bee's falling nectar is drawn as a tiny hanging drop, unlike falling_nectar. [Addressed](2026-12-27-v1.15-audit.md#moving-models-and-texture-details)
- Falling fluid beside frosted ice is treated as against a solid face. [Addressed](2026-12-27-v1.15-audit.md#reach-and-fluid-contact)
- The fifth pip of the level V ominous bottle is drawn outside the bottle. [Addressed](2026-12-27-v1.15-audit.md#moving-models-and-texture-details)
- Copper bulb windows are flat because the glass shading thresholds are never crossed. [Addressed](2026-12-27-v1.15-audit.md#moving-models-and-texture-details)
- A resource pack with a selector, score, nbt or object description isn't listed. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- Blockstate weights that add up past 2^31 make the variant pick loop for ever. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- The agent's use command brushes with the off hand while the main hand holds a trident, spear or spyglass. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- Dragon breath from the last held bottle does not land in the emptied hand. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- A LAN guest's pick-block selects the wrong stack for decorated pots and light blocks. [Addressed](2026-12-26-v1.15-reliability.md#interaction-and-travel)
- A lodestone compass in the off-hand never loses its target. [Addressed](2026-12-27-v1.15-audit.md#hand-use-and-item-data)
- Spear hits on the ender dragon bypass the player.attack mod event. [Addressed](2026-12-27-v1.15-audit.md#guest-effects-and-combat)
- A UUID part too long for 64 bits silently becomes zeros. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- Hopper minecarts fill matching stacks before earlier empty slots. [Addressed](2026-12-27-v1.15-audit.md#containers-and-item-transfers)
- The struck face is taken from the full cell cube instead of the bell's shape. [Addressed](2026-12-27-v1.15-audit.md#reach-and-fluid-contact)
- Bells rung by redstone, mobs or wind always swing as if they faced north. [Addressed](2026-12-27-v1.15-audit.md#reach-and-fluid-contact)
- Brown mushrooms and brewing stands give off no light (Java: 1). [Addressed](2026-12-27-v1.15-audit.md#map-colours-and-block-properties)
- Generated bubble columns are missing when the magma or soul sand is in the top layer of a 32-block chunk. [Addressed](2026-12-27-v1.15-audit.md#generation-and-heightmaps)
- Replacing a command block with another kind keeps the old block's command and settings. [Addressed](2026-12-26-v1.15-reliability.md#map-data-and-levels)
- Safe stand-up spots ignore the level's real world border. [Addressed](2026-12-27-v1.15-audit.md#passengers-and-borders)
- A dispenser filling a glass bottle posts no fluid_pickup game event. [Addressed](2026-12-27-v1.15-audit.md#sculk-and-dispensers)
- Failed entity-pass dispenses play the fail click without the smoke puff. [Addressed](2026-12-27-v1.15-audit.md#sculk-and-dispensers)
- Generated Nether fire starts ticking once its chunk is saved and reloaded. [Addressed](2026-12-27-v1.15-audit.md#generation-and-heightmaps)
- Note block instrument is chosen by whether the block's name contains "stone", so common blocks give the wrong sound. [Addressed](2026-12-27-v1.15-audit.md#map-colours-and-block-properties)
- Any enchantment tag in loot options is treated as #on_random_loot. [Addressed](2026-12-27-v1.15-audit.md#environment-and-enchantments-in-loot)
- Mansion staircases lose their first step, and the third-floor flight loses its last one. [Addressed](2026-12-27-v1.15-audit.md#generation-and-heightmaps)
- Weeping and twisting vines ignore sturdy faces of slabs and stairs. [Addressed](2026-12-27-v1.15-audit.md#plant-support-and-turtles)
- Breaking the top of tall seagrass leaves the lower half standing. [Addressed](2026-12-27-v1.15-audit.md#plant-support-and-turtles)
- Several MOTION_BLOCKING height scans use collision or skip waterlogged blocks instead of the heightmap tag. [Addressed](2026-12-27-v1.15-audit.md#generation-and-heightmaps)
- A partial patch overwrites a chunk's good record when reading it fails. [Addressed](2026-12-26-v1.15-reliability.md#persistent-state)
- Creative banner washing gives nothing when a matching clean banner is already carried. [Addressed](2026-12-27-v1.15-audit.md#containers-and-item-transfers)
- Armor-type completeness check uses proper subset, so a missing slot passes. [Addressed](2026-12-27-v1.15-audit.md#reference-tools)
- NBT reader skips byte arrays four bytes short. [Addressed](2026-12-27-v1.15-audit.md#reference-tools)
- Fixture states a client SHA-1 and version that the tool never checks. [Addressed](2026-12-27-v1.15-audit.md#reference-tools)
- The trace server lacks pause-when-empty-seconds, so runs longer than a minute stop ticking. [Addressed](2026-12-27-v1.15-audit.md#reference-tools)
- The trace sends the old gamerule name, so the day clock is not stopped. [Addressed](2026-12-27-v1.15-audit.md#reference-tools)
- A relative server jar path passes the hash check, then hangs for ten minutes. [Addressed](2026-12-27-v1.15-audit.md#reference-tools)
- run-tag.sh installs apt packages without sfw, unlike the shared boat-packages.sh. [Addressed](2026-12-26-v1.15-reliability.md#integration-checks)
