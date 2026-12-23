# Client particles

What gives off particles, how they are made and drawn, and what is still
open. The rules are Java 26.4.1's; the track that filled most of this in,
with its sources and differences, is
[v1.14 Track 8](verification/2026-12-22-v1.14-track-8-particles.md).

## How it works

The `particles` module (`src/particles/`) needs no graphics device. It has a
bounded mailbox of requests (1,024 a level) and one pool of 16,384 particles.
A full pool drops its oldest, as Java's does. Particles tick 20 times a
second, and each camera draws them between their last two places. Nothing in
the pool's tick, a spawn or a draw allocates.

| File | Holds |
| --- | --- |
| [types.rs](../src/particles/types.rs) | `Kind` (every type the game draws), `Burst`, and `System`, which owns the pool and makes what requests ask for |
| [providers.rs](../src/particles/providers.rs) | Java's providers for the types added since v1.14: size, speed, colour, life, gravity, light, and what a type's options change (`Detail`) |
| [motions.rs](../src/particles/motions.rs) | The particle classes that move or face in their own way |
| [moving.rs](../src/particles/moving.rs) | How blocks hold a particle, as Java's `Particle.move` has it |
| [blocks.rs](../src/particles/blocks.rs), [ambient.rs](../src/particles/ambient.rs) | The blocks' `animateTick`, the fluids that drip, block entities' client ticks, biomes and rain |
| [bodies.rs](../src/particles/bodies.rs) | Mobs, projectiles, clouds, sprinting and landing |
| [events.rs](../src/particles/events.rs) | Java's level and entity events that only make particles |
| [blast.rs](../src/particles/blast.rs) | What an explosion throws out |
| [vents.rs](../src/particles/vents.rs) | Potent sulfur's gas clouds and geysers |
| [sheet.rs](../src/particles/sheet.rs) | Where the newer sprites sit; the art is [render/particle_sheet.rs](../src/render/particle_sheet.rs) |

There are three ways to ask for particles:

- **What a client can see for itself**, it makes itself: blocks near a
  camera, trails, sprinting, dripping, effects. Nothing is sent for these.
- **An event** (`Request::Event`): what happened, where, and one number. Each
  client makes the particles, so a sculk shrieker's ten rings or a smash's
  750 crumbs are one small message.
- **A burst** (`Request::Burst`): a type, a count, a spread and a speed, as
  Java's `sendParticles` has them.

The game rules push requests in the same way for the host, split-screen
players, LAN guests and CLI agents. A headless build only fills and empties
the mailbox. Guests get the host's requests within 96 blocks, at most 128 a
snapshot, and read them with bounds on every number
([LAN](lan.md)).

Blocks stop a particle, but not one it is already in. Most of what a block
gives off starts with its box a little inside that block, so smoke rises up a
furnace's front instead of being pushed into the floor.

## Limits

- **Particles option**: All shows everything. Decreased leaves out one
  ordinary particle in three. Minimal leaves out all ordinary ones and skips
  the ambient search. The types Java marks as always shown (explosions, gusts,
  campfire smoke, the electric spark, sculk charges, damage hearts, geysers
  and others: `Kind::overrides_limiter`) ignore the option. The smoke and
  puffs an explosion throws out are for All only, as in Java.
- **Distance**: 32 blocks from a camera, or 128 for the types above. Campfire
  smoke is made for campfires within 144 blocks, so a signal fire is seen from
  afar.
- **Ambient search**: each camera looks at 667 random blocks within 16 blocks
  and 667 within 32 every tick, as `ClientLevel.animateTick` does. Views close
  together share one search.
- **Cost**: a table over every block state says in one lookup whether a block
  gives anything off, so a searched cell with nothing costs one read. Block
  entities with a client tick (campfires, spawners, vaults, conduits) are
  indexed as chunks load; nothing scans the world for them.

## Drawing

All particles are billboards in one instanced draw from a fixed buffer. Block
and item crumbs take a piece of the block's or item's own picture. The other
sprites are original art in a texture array of 256 layers of 32 × 32 pixels.
The older types fill a layer a frame; the newer share layers in cells of 8, 16
or 32 pixels, the sizes Java's own files have.

Sprites that glow (flames, sparks, sculk, drops of lava, tears) have Java's
emitted light.
The rest take the block and sky light where they are. Hard-edged sprites
write depth, so water tints what is behind it. Soft ones (smoke, ink, breath,
gas, the firework flash) are blended after them. The Enhanced graphics'
[Particle detail](graphics.md) brightens the glowing kinds and softens the
soft ones where they meet a wall.

A few types don't face the camera: a shriek's rings lie tilted, a vibration
points along its flight, and the trial spawner's detection flames stay
upright.

## What gives off what

Java 26.4.1's types, and what makes them in the game. Every one can also be
made with `/particle`, with its options, unless the last section says
otherwise.

| Type | Given off by |
| --- | --- |
| `angry_villager` | villagers a player hits, and those who can't breed for want of a bed |
| `ash`, `white_ash`, `crimson_spore`, `warped_spore` | the Nether's biomes |
| `block` | breaking, mining, sprinting (cats and ocelots as well as players), landing, honey, brushing, a digging warden or sniffer, a breeze's slide, a broken armor stand or cushion |
| `block_crumble`, `dust_pillar` | a creaking falling apart; a mace's smash |
| `bubble` | anything entering or shot through water, drowning, fishing, squid, guardians, eyes of ender |
| `bubble_column_up`, `current_down`, `bubble_pop` | bubble columns; half their bubbles pop at the surface |
| `campfire_cosy_smoke`, `campfire_signal_smoke` | campfires; tall over a hay bale |
| `cherry_leaves`, `pale_oak_leaves`, the poplars' and `tinted_leaves` | leaves |
| `cloud` | an illusioner's mirror images, a wet sponge drying |
| `composter`, `happy_villager` | composters; bone meal, villagers (after a trade too), feeding young animals, dolphins, dried ghasts |
| `copper_fire_flame` | copper torches |
| `crit`, `enchanted_hit` | critical and enchanted hits, critical arrows, evokers' fangs |
| `damage_indicator`, `sweep_attack` | a player's blows |
| `dolphin` | dolphins near a player |
| `dragon_breath` | the dragon's breath, its fireball and its cloud |
| `dripping_`, `falling_` and `landing_lava`, `dripping_` and `falling_water` | lava and water over a ceiling, wet sponges, leaves in the rain |
| `dripping_`, `falling_` and `landing_honey`, `falling_nectar` | full beehives; bees |
| `dripping_dripstone_…`, `falling_dripstone_…` | pointed dripstone |
| `dripping_`, `falling_` and `landing_obsidian_tear` | crying obsidian |
| `dust` | redstone wire, torches, repeaters, levers and ore |
| `dust_color_transition` | an active sculk sensor |
| `dust_plume` | decorated pots |
| `effect`, `instant_effect`, `entity_effect` | splash and lingering potions, status effects, tipped and spectral arrows, bells, ravagers |
| `egg_crack` | sniffer eggs |
| `electric_spark` | lightning on copper, lightning rods in a storm |
| `enchant`, `nautilus` | enchanting tables; conduits |
| `end_rod`, `firework`, `flash` | end rods, shulker bullets; rockets |
| `explosion`, `explosion_emitter`, `poof` | explosions, which also throw out a puff or a wisp of smoke for each cell they reach; deaths, a creaking heart's creaking, turtle eggs a zombie stamps on, the dragon's end |
| `falling_dust` | sand, gravel and the like with nothing under them |
| `falling_spore_blossom`, `spore_blossom_air` | spore blossoms |
| `firefly`, `mycelium` | firefly bushes; mycelium and phantoms |
| `fishing`, `splash`, `rain` | the fish's wake; water, wolves, sweating villagers; rain |
| `flame`, `small_flame`, `soul_fire_flame`, `smoke`, `large_smoke` | torches, furnaces, candles, spawners, fire, TNT, fuses, blazes, brewing stands, wither roses, and the hiss of anything put out |
| `freezing` | Freezing |
| `glow`, `glow_squid_ink`, `squid_ink` | glow squid; both squids' ink |
| `gust`, `small_gust`, `gust_emitter_…` | wind charges and breezes; Wind Charged |
| `heart` | breeding and taming, allays |
| `infested`, `item_cobweb`, `item_slime`, `raid_omen`, `trial_omen` | the effects of those names (Weaving, Oozing); slimes landing |
| `item` | eating, broken tools, cracked wolf armor, thrown eggs, snowballs and potions |
| `lava` | lava, campfires |
| `note` | note blocks and jukeboxes |
| `noxious_gas`, `noxious_gas_cloud`, `sulfur_bubbles`, `geyser` and its three parts | potent sulfur under water |
| `ominous_spawning`, `trail`, `trial_spawner_detection` and `…_ominous`, `vault_connection` | ominous item spawners; creaking hearts and eyeblossoms opening or closing; trial spawners; vaults |
| `pause_mob_growth`, `reset_mob_growth` | golden dandelions |
| `portal`, `reverse_portal` | portals, gateways, ender chests, endermen, teleports; respawn anchors |
| `scrape`, `wax_on`, `wax_off` | axes and honeycomb on copper |
| `sculk_charge`, `sculk_charge_pop`, `sculk_soul`, `shriek`, `sonic_boom`, `vibration` | sculk spreading, catalysts, shriekers and wardens; whatever a sensor, shrieker, warden or allay hears |
| `sneeze`, `spit` | pandas; llamas |
| `snowflake` | anything wading in powder snow |
| `soul` | soul speed |
| `sulfur_cube_goo` | sulfur cubes landing |
| `underwater` | specks round a camera in water |
| `white_smoke` | dispensers, crafters, dried ghasts |
| `witch` | witches |

The counts, places, speeds and chances are from the Java methods, and
`tests/particles.rs` checks them block by block and event by event.

## Still open

- **Torches on walls** are v1.14 Track 1's; copper torches on walls are done.
- **`totem_of_undying`** is v1.14 Track 7's.
- **`elder_guardian`**: the curse shows the guardian's face, but `/particle`
  can't make it.
- **LAN**: guests don't see the smoke of food on a campfire, because the
  food isn't in what they are sent.
- **Shulker bullets** can't be hit, so they have no burst when they are.
- **`vibration` to something that moves** flies to where it was.
- **Barrier and light blocks** aren't in the game, so nothing marks them.
