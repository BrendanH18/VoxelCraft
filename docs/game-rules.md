# Game rules

Inventory of the game rules registered by Java Edition 26.3 and what VoxelCraft
enforces, for requirement PLY-03d. The registry, types, defaults and ranges were
read from `net.minecraft.world.level.gamerules.GameRules` in the 26.3 server jar
(`javap -c -p`); legacy names come from `GameRuleRegistryFix`; where each rule
is applied comes from the classes that read it. [`src/rules.rs`](../src/rules.rs)
holds the same table (`JAVA_RULES`) and a test keeps this file identical to it.

## Names and saves

- Java 26.1 renamed every rule to a snake_case registry id and made `/gamerule`
  take ids (`/gamerule keep_inventory true`, with or without `minecraft:`).
  VoxelCraft accepts the id, the namespaced id and the pre-26.1 camelCase name
  everywhere (console, saves, scripts) and completes ids.
- A world saves the `gamerules` property as `legacyName=value;...`, listing only
  non-default values, exactly as it always has, so existing worlds and older
  builds keep working. New rules use their datafixer legacy name.
- `doFireTick` and `allowFireTicksAwayFromPlayer` became one integer rule,
  `fire_spread_radius_around_player` (128: fire ticks within 128 blocks of a
  player, 0: never, -1: everywhere). Old saves convert as Java's datafixer does;
  new saves write `fireSpreadRadiusAroundPlayer`.
- Rules the engine lacks are not stored: `/gamerule pvp false`
  reports that the rule is not implemented and names the release that adds it.
- Three legacy names are `disable*` booleans that Java's datafixer inverts
  (`GameRuleRegistryFix.convertBooleanInverted`). `raids` is the one the
  engine enforces: `disableRaids=true` loads as `raids false`, and a world
  with raids off saves `disableRaids=true`.
- Create New World's More tab opens **Game Rules** (Java's Edit Game
  Rules, v1.0 final F6): every rule the engine enforces under Java's
  categories and names, an ON/OFF button or a number box each (out-of-range
  numbers grey Done), with the id, Java's description and the default as its
  tooltip. The new world starts with them; `--gamerule` still sets over them.
  Rules the engine lacks aren't listed. Re-Create fills in the old world's
  rules, and a Debug world takes none of them: its rules are the defaults
  with `advance_time` off, as Java's are. There is no in-world rule editor:
  `/gamerule` changes them in a world.
- A rule never changes saved IDs. Adding an implemented rule means moving its row
  from Missing to Implemented here, in `JAVA_RULES` and in a test; the test
  `docs_inventory_lists_every_rule_with_its_support_level` fails until they agree.

## Support levels

- **Implemented**: the engine enforces the rule wherever Java does for systems
  VoxelCraft has, and a test shows the effect and the Java default.
- **Partial**: enforced for some systems; the note lists the gaps.
- **Missing**: governs a system VoxelCraft lacks; the release that adds it, from
  the [release plan](roadmap.md#release-plan). "unscheduled" means the roadmap has
  no owner yet and needs an owner decision.
- **Not applicable**: server or multiplayer behaviour, or a reference-only
  experiment, with no single-player effect today.

## Inventory

Types show the Java range for integers. Release is `-` where the rule is
enforced.

| Rule (26.3 id) | Legacy name | Type | Default | Status | Release | Notes |
|---|---|---|---|---|---|---|
| `advance_time` | `doDaylightCycle` | boolean | `true` | Implemented | - | Stops the day clock (`simulation::advance_day`); the moon phase follows the day count. Sleeping skips the night only when on (`Game::pass_the_night`). |
| `advance_weather` | `doWeatherCycle` | boolean | `true` | Implemented | - | Freezes the rain and thunder spell timers; the levels keep fading as in `ServerLevel.advanceWeatherCycle`. Sleeping clears rain only when on. |
| `allow_entering_nether_using_portals` | `allowEnteringNetherUsingPortals` | boolean | `true` | Implemented | - | Blocks Overworld to Nether travel only (`ServerLevel.isAllowedToEnterPortal`). Java computes the destination portal before the check; VoxelCraft checks first. |
| `block_drops` | `doTileDrops` | boolean | `true` | Implemented | - | Java gates `Block.popResource` and `popExperience` (v1.0 R2 audit of every drop site): mined blocks and their experience, explosions, beds, harvested sweet and glow berries, bone-mealed tall flowers, pink petals and wildflowers, a candle off a cake, armor stands and their equipment, an infested block's silverfish. Container contents (chests, furnaces, brewing stands, campfires, decorated pots, shelves, chiseled bookshelves), jukebox records, lectern books and brushed loot use plain item entities, which no rule gates. |
| `block_explosion_drop_decay` | `blockExplosionDropDecay` | boolean | `true` | Implemented | - | Beds, respawn anchors and end crystals: destroyed blocks drop with chance 1/power (`DESTROY_WITH_DECAY`). |
| `command_blocks_work` | `enableCommandBlocks` | boolean | `true` | Implemented | - | v1.5 Track 4: off, a command block or command block minecart that runs resets its success count to 0 and runs nothing (`BaseCommandBlock.performCommand`), and the edit screen answers "Command set: …, but command blocks are still disabled". |
| `command_block_output` | `commandBlockOutput` | boolean | `true` | Implemented | - | v1.5 Track 4: a command block's or command block minecart's feedback reaches operators' chat as `[@: …]` (`CommandSourceStack.broadcastToAdmins`, with `send_command_feedback` on too). |
| `drowning_damage` | `drowningDamage` | boolean | `true` | Implemented | - | Player-only, as `Player.isInvulnerableTo` with the `is_drowning` tag; mobs still drown. |
| `elytra_movement_check` | `disableElytraMovementCheck` | boolean | `true` | Not applicable | n/a | Server-side movement validation of remote players. |
| `ender_pearls_vanish_on_death` | `enderPearlsVanishOnDeath` | boolean | `true` | Implemented | - | A dead owner's pearls are discarded each tick (`ThrownEnderpearl.tick`). |
| `entity_drops` | `doEntityDrops` | boolean | `true` | Implemented | - | Gates broken boats, minecarts and cushions with their contents, item frames, paintings, leash knots and leads, a copper golem's lead, and (v1.0 R2) a falling block that breaks or can't settle (`FallingBlockEntity.tick`'s `spawnAtLocation`, pointed dripstone and scaffolding included). |
| `fall_damage` | `fallDamage` | boolean | `true` | Implemented | - | Player-only, as `Player.isInvulnerableTo` with the `is_fall` tag (fall, ender pearl, stalagmite); mobs still take fall damage. |
| `fire_damage` | `fireDamage` | boolean | `true` | Implemented | - | Player-only, `is_fire` tag: fire, burning, lava, magma, campfire and blaze fireballs. A ghast fireball's blast is explosion damage and is not blocked (its direct 6-damage hit, which is fire-tagged, is not modelled). |
| `fire_spread_radius_around_player` | `fireSpreadRadiusAroundPlayer` | integer -1..2147483647 | `128` | Implemented | - | Replaces `doFireTick` and `allowFireTicksAwayFromPlayer` (0: no fire ticks, -1: everywhere, else within the radius of a player). VoxelCraft saves it as `fireSpreadRadiusAroundPlayer` and still reads and accepts both older booleans. |
| `forgive_dead_players` | `forgiveDeadPlayers` | boolean | `true` | Implemented | - | A dying player's death step tells every neutral mob (bee, iron golem, polar bear, wolf, enderman, zombified piglin) in the box 32, 10 and 32 blocks around its block; those angry at it stop (`ServerPlayer.tellNeutralMobsThatIDied`, `NeutralMob.playerDied`). Off, the grudge holds and the respawned player is still the target (`entity::neutral`). Piglins still drop a dead foe either way. |
| `freeze_damage` | `freezeDamage` | boolean | `true` | Implemented | - | Powder snow freezing damage to players; off makes them immune to it (PLY-02c). |
| `global_sound_events` | `globalSoundEvents` | boolean | `true` | Not applicable | n/a | Only chooses whether dragon, wither and similar sounds reach players in other dimensions or far away. |
| `immediate_respawn` | `doImmediateRespawn` | boolean | `false` | Implemented | - | Skips the death screen (`GameRules::respawns_immediately`). The host respawns at once, in Hardcore as a spectator (Java's client respawns and the server sets Spectator); CLI agents and LAN guests in Hardcore still become spectators where they died. |
| `keep_inventory` | `keepInventory` | boolean | `false` | Implemented | - | Keeps inventory, vanishing items and experience; no orbs drop (`Player.dropEquipment`, `getBaseExperienceReward`). |
| `lava_source_conversion` | `lavaSourceConversion` | boolean | `false` | Implemented | - | Two lava sources over a solid floor make a source when on; off by default, unlike water. |
| `limited_crafting` | `doLimitedCrafting` | boolean | `false` | Implemented | - | v0.18 Track 5: only recipes the player has unlocked craft (special recipes always do), in the 2x2 and 3x3 grids on every input path; the crafter block is unaffected, as in Java ([recipe book record](verification/2026-11-23-v0.18-recipe-book.md)). |
| `locator_bar` | `locatorBar` | boolean | `true` | Implemented | - | v1.8 Track 7: off, every waypoint connection breaks and the bar is replaced by the experience bar; on, players track each other again (`ServerWaypointManager`). Saved as `locatorBar=false`. |
| `log_admin_commands` | `logAdminCommands` | boolean | `true` | Partial | - | v1.11 Track 2: a dedicated server logs a player's operator command (`/op`, `/ban`, `/whitelist`, `/kick`, ...) as `[Name: message]` (`CommandSourceStack.broadcastToAdmins`). Not yet: the feedback of the other commands a player runs, which Java logs too. A desktop game has no server log. |
| `max_block_modifications` | `commandModificationBlockLimit` | integer 1..2147483647 | `32768` | Implemented | - | The most blocks `/fill`, `/clone` and `/execute if blocks` take (v1.4). |
| `max_command_forks` | `maxCommandForkCount` | integer 0..2147483647 | `65536` | Implemented | - | The most contexts one `/execute` reaches (v1.4); a command also stops at a work budget of VoxelCraft's own. |
| `max_command_sequence_length` | `maxCommandChainLength` | integer 0..2147483647 | `65536` | Implemented | - | The most commands one run (a typed or command-block command, a function the game runs, a scheduled event) performs, as Java's `ExecutionContext` counts them: each function call, command and `/execute` step (v1.6 Track 2); and the most chain command blocks one command block's run reaches (v1.5 Track 4). |
| `max_entity_cramming` | `maxEntityCramming` | integer 0..2147483647 | `24` | Partial | - | v1.0 R2: a mob touching more than `max_entity_cramming - 1` pushable mobs takes 6 cramming damage one tick in four (`LivingEntity.pushEntities`); 0 turns it off. Oozing's slimes respect it. Not yet: players taking cramming damage, and players, boats and minecarts counting toward a mob's crowd (Java's `getPushableEntities` lists every pushable entity). |
| `max_minecart_speed` | `minecartMaxSpeed` | integer 1..1000 | `8` | Not applicable | n/a | Registered behind Java's experimental minecart feature flag; VoxelCraft keeps the stable minecart speed. |
| `max_snow_accumulation_height` | `snowAccumulationHeight` | integer 0..8 | `1` | Implemented | - | Caps snowfall accumulation at 0–8 layers; Java 26.3 random-tick attempts (ENV-03). |
| `mob_drops` | `doMobLoot` | boolean | `true` | Implemented | - | Gates the loot and experience of mobs that die (`LivingEntity.dropAllDeathLoot`). Sniffer digging gifts and breeding eggs remain enabled (Java 26.3 `dropFromGiftLootTable` / `spawnChildFromBreeding`; implemented, unverified, [Track C](verification/2026-11-05-v0.15-sniffers.md)). |
| `mob_explosion_drop_decay` | `mobExplosionDropDecay` | boolean | `true` | Implemented | - | Creeper and ghast blasts: drops survive with chance 1/power. |
| `mob_griefing` | `mobGriefing` | boolean | `true` | Partial | - | Gates creeper, ghast, wither and dragon block damage, fireball fires, zombie door breaking, silverfish, mob farmland trampling, fox berry eating, ravager leaves, evoker sheep, item pickup (villagers, piglins, allays, dolphins, mobs), Weaving's cobwebs and mobs' projectiles' block effects. It also gates snow golems' snow trails and mobs breaking turtle eggs, by standing on them or (v1.14) falling on them. |
| `natural_health_regeneration` | `naturalRegeneration` | boolean | `true` | Implemented | - | Gates food regeneration and Peaceful regeneration (health, saturation and food). |
| `player_movement_check` | `disablePlayerMovementCheck` | boolean | `true` | Not applicable | n/a | Server-side movement validation of remote players. |
| `players_nether_portal_creative_delay` | `playersNetherPortalCreativeDelay` | integer 0..2147483647 | `0` | Implemented | - | Ticks in a Nether portal for invulnerable players (Creative; spectators pass through portals). |
| `players_nether_portal_default_delay` | `playersNetherPortalDefaultDelay` | integer 0..2147483647 | `80` | Implemented | - | Ticks in a portal for survival and Adventure players (80 = 4 s). |
| `players_sleeping_percentage` | `playersSleepingPercentage` | integer 0..2147483647 | `100` | Implemented | - | Share of a level's players who must sleep, rounded up and at least one (`SleepStatus.sleepersNeeded`). Spectators don't count. Above 100 the night can't be slept through, and lying down says so. |
| `projectiles_can_break_blocks` | `projectilesCanBreakBlocks` | boolean | `true` | Implemented | - | `Projectile.mayBreak`: an `#impact_projectiles` projectile (arrows, tridents, snowballs, eggs, fireballs, wither skulls, firework rockets, wind charges) breaks chorus flowers and (v1.0 R2) decorated pots, and a trident faster than 0.6 pointed dripstone and sulfur spikes; a mob's projectile also needs `mob_griefing` (`mayInteract`). |
| `pvp` | `pvp` | boolean | `true` | Missing | v1.x | LAN sessions have their own player-versus-player toggle, off unless chosen; the rule joins the registry with multiplayer. |
| `raids` | `disableRaids` | boolean | `true` | Implemented | - | Stops every raid (`Raids.tick`) and keeps omens from starting one (`createOrExtendRaid`); the legacy name is inverted. v0.15 Track E. |
| `random_tick_speed` | `randomTickSpeed` | integer 0..2147483647 | `3` | Implemented | - | Random ticks per section per tick (`ServerChunkCache.tickChunks`). |
| `reduced_debug_info` | `reducedDebugInfo` | boolean | `false` | Implemented | - | v1.10 Track 6: the F3 screen drops what the 26.4 client's `DebugScreenEntry.isAllowed(true)` refuses (position, block, chunk, facing, biome or dimension, the day's time, weather, movement, what is looked at, and the seed), keeping the version, frame and tick rates and the render and memory statistics (`app::debug::entries`). v1.14 Track 9: it also stops F3 + B, C, G and I, hides hitboxes, chunk borders and the 3D crosshair, and the player's own Reduced Debug Info (Chat Settings) does the same for that player alone. LAN guests follow the host's rule through their state snapshot (Java's login packet and entity events 22 and 23). |
| `respawn_radius` | `spawnRadius` | integer 0..2147483647 | `10` | Implemented | - | Spread of the world spawn search (`PlayerSpawnFinder`). |
| `send_command_feedback` | `sendCommandFeedback` | boolean | `true` | Implemented | - | Quiet successful console commands; failures still print. CLI agents always receive results. |
| `show_advancement_messages` | `announceAdvancements` | boolean | `true` | Implemented | - | An announced advancement's line goes to every player's chat when a player completes it (`PlayerAdvancements.award`). v1.8 Track 5: the rule was still marked not applicable from before advancements existed, so the lines never showed. |
| `show_death_messages` | `showDeathMessages` | boolean | `true` | Partial | - | A player's death message goes to every player's chat and the log (`ServerPlayer.die`). A tamed wolf's, cat's, parrot's or nautilus's goes to its owner alone, in any dimension (`TamableAnimal.die`). |
| `spawner_blocks_work` | `spawnerBlocksEnabled` | boolean | `true` | Implemented | - | Stops monster cages from ticking (`BaseSpawner.serverTick`), and spawn eggs then fail on spawners and trial spawners ("Spawner blocks are not enabled", v0.18). |
| `spawn_mobs` | `doMobSpawning` | boolean | `true` | Implemented | - | Natural spawning and custom spawners; chunk-generation herds are not gated, as in Java. |
| `spawn_monsters` | `spawnMonsters` | boolean | `true` | Implemented | - | Hostile spawn categories only; animals and water creatures still spawn. With `spawn_mobs` it also gates the zombified piglins of Overworld Nether portals (v1.14). |
| `spawn_patrols` | `doPatrolSpawning` | boolean | `true` | Implemented | - | Gates the pillager patrol spawner (`PatrolSpawner.tick`). v0.15 Track E. |
| `spawn_phantoms` | `doInsomnia` | boolean | `true` | Implemented | - | Saved rest statistic and Java PhantomSpawner gate; see the v0.14 hostiles record. |
| `spawn_wandering_traders` | `doTraderSpawning` | boolean | `true` | Implemented | - | Gates the trader spawner. Like Java it also needs `spawn_mobs`. |
| `spawn_wardens` | `doWardenSpawning` | boolean | `true` | Implemented | - | Summoning sculk shriekers answer a fourth warning with a warden (v0.14). |
| `spectators_generate_chunks` | `spectatorsGenerateChunks` | boolean | `true` | Implemented | - | v1.10 Track 6: off, a spectator loads and generates no chunks (`ChunkMap.skipPlayer`, read again as the player moves or changes mode): a host spectator's view adds nothing to the load list (`World::set_spectator_view`) and shows what other players, tickets and its own earlier view keep loaded; a LAN guest spectator adds no simulation range, so it receives only chunks already loaded. Java's server also unloads the chunks the spectator left behind while its client keeps showing them; VoxelCraft keeps them loaded (and ticking) while they are in the host's view. |
| `spread_vines` | `doVinesSpread` | boolean | `true` | Implemented | - | Gates `VineBlock.randomTick` (v1.2 Track 8, `World::tick_vine`): vines spread sideways, up and down only when on. Cave, weeping and twisting vines grow either way, as in Java. |
| `tnt_explodes` | `tntExplodes` | boolean | `true` | Implemented | - | Without it TNT cannot be primed by fire, redstone, flint and steel, explosions or dispensers, and primed TNT and TNT minecarts fizzle. |
| `tnt_explosion_drop_decay` | `tntExplosionDropDecay` | boolean | `false` | Implemented | - | TNT blasts drop every destroyed block by default (decay is off). |
| `universal_anger` | `universalAnger` | boolean | `false` | Implemented | - | A player's hit leaves a neutral mob angry with no target (bees, wolves and zombified piglins pass it to their kind in follow range), and it then picks the nearest valid player it can see (`ResetUniversalAngerTargetGoal`, `isAngryAtAllPlayers`). Hit or chest-angered piglins turn on the nearest visible player and rally adults to theirs, and the 600-tick `UNIVERSAL_ANGER` memory lets them attack gold-wearing players (`PiglinAi`). |
| `water_source_conversion` | `waterSourceConversion` | boolean | `true` | Implemented | - | Two water sources beside flowing water over a solid floor make a source. |

## Difficulty

Difficulty is world state rather than a rule. In a world it is set on the
pause menu's World Options, with Java's lock (v1.0 final F6). The effects VoxelCraft implements,
with the Java class they were read from, are listed in
[the 2026-10-17 verification record](verification/2026-10-17-game-rules-difficulty.md).
