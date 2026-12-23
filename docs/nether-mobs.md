# Nether mobs: piglins, brutes, hoglins, zoglins and striders

[← Back to VoxelCraft](../README.md) · [Mob parity](mob-parity.md) · [Bastions](bastions.md)

VoxelCraft v0.5 adds the Nether's living mobs. They follow Java Edition 1.21's
brains (`PiglinAi`, `PiglinBruteAi`, `HoglinAi`, `Zoglin`, `Strider`) as closely as
the engine allows. The retained v0.7 implementation adds riding and breeding. They walk Java ground
paths ([navigation record](verification/2026-10-14-mob-navigation.md)); striders walk
them across lava ([strider record](verification/2026-10-15-strider-lava-paths.md)). The remaining parts
are approximated or left out (see [Known gaps](#known-gaps)).

| Mob | Health | Box | Damage | XP | Drops |
|---|---|---|---|---|---|
| Piglin | 16 | 0.6 × 1.95 | 5 unarmed, 8 with golden sword (Normal), crossbow arrows | 5 | what it carries; gear 8.5% (+1% per Looting) on a player kill |
| Piglin brute | 50 | 0.6 × 1.95 | 13 with golden axe | 20 | golden axe 8.5% (+1% per Looting) |
| Hoglin | 40 | 1.4 × 1.4 | 3–8 and a toss; babies 0.5 | 5 (baby 3) | 2–4 porkchops (cooked if burning), 0–1 leather; babies nothing |
| Zoglin | 40 | 1.4 × 1.4 | 3–8 and a toss | 5 | 1–3 rotten flesh |
| Strider | 20 | 0.9 × 1.7 | — | 1–3 (baby 0) | 2–5 string; babies nothing |

Babies are half size. Looting adds to each drop as for other mobs.

## Code map

| File | What |
|---|---|
| `src/entity/nether.rs` | `NetherMob` state, sensing (players, mobs, dropped items), item pickup, bartering, anger broadcasts, mob-on-mob hits, zombification, bastion residents, spawn table, saving, tests |
| `src/entity/mob/nether_ai.rs` | per-tick movement and attacks, strider lava physics, knockback resistance |
| `src/entity/model/nether.rs` | box models |
| `src/audio/voices.rs` | piglin, hoglin and strider voices (brutes and zoglins use them pitched down) |
| `src/app/bow.rs` | the player's crossbow |
| `examples/nether_mobs_bench.rs` | entity-update cost against zombies |

Mobs now carry a `uid`, so mobs can target other mobs (`EntityEvent::MobHit`).
They also carry a `persistent` flag for mobs Java would never despawn. The look-around
(sensing) runs about twice a second per mob, at staggered times, over one shared
snapshot of the living mobs. Each mob's work is linear in the number of entities.
Sensing scans the shared snapshot for each Nether mob, so its worst-case work
is quadratic in the mob count; staggering keeps most scans off the same tick.

## Piglins

**Spawning.** Piglins spawn in groups of 4 at nether-wastes weight 15 (3–4 at weight 5 in crimson forests), against
zombified piglins' 100 (cap 4 per player). Java's `finalizeSpawn` rolls apply:
- 20% are babies, which carry nothing.
- Adults hold a crossbow half the time; otherwise a golden spear one time in ten
  (`createSpawnWeapon`, since v1.0 gap Track 2b) and a golden sword the rest.
- Each golden armor piece has a 10% chance.

**Hostility.** An adult attacks the nearest visible, targetable player within 16
blocks who wears no golden armor. One golden piece is enough, as in `isWearingGold`.
- Swords swing once a second (Java's 20-tick cooldown).
- Golden spears are never swung (`canUseNonMeleeWeapon`): since v1.0 gap Track 2b
  ([record](verification/2026-11-27-v1.0-gap-track-02b-spears.md), implemented,
  unverified) the fight runs `SpearApproach` (walk at the target until within 10
  blocks), `SpearAttack` (lower the spear for 14 + 275 ticks, charge, and within 2
  blocks or at the path's end run on to a spot 6–7 blocks past the target) and
  `SpearRetreat` (raise it and retreat 9–11 blocks for up to 100 ticks), every tick as
  brain behaviours. The lowered spear stabs whatever its ray crosses (see
  [mob parity](mob-parity.md#mob-spears-stabs-look-and-piglins-v10-gap-track-2b-implemented-unverified)).
- Crossbow piglins load for 25 ticks, then wait a pause of 1–2 s drawn once per shot.
  They shoot when they can see
  the target within 8 blocks and back away inside 5 (`BackUpIfTooClose(5, 0.75)`).

**Anger** lasts 600 ticks (30 s) and is not lifted by putting gold armor on.
- Opening a chest or barrel angers *idle* piglins within 16 blocks that can see the
  player.
- Breaking a block in `guarded_by_piglins` angers idle piglins within 16 blocks even
  unseen. The tagged blocks that exist are: chests, barrels, gold blocks, gilded
  blackstone, gold ore, deepslate gold ore and raw gold blocks.
- Idle means not admiring, fighting or fleeing.
- A hit adult fights back against the actual attacker, including melee, bow,
  crossbow and splash-potion hits. It and the target are broadcast to adult piglins
  and brutes within 16 blocks (`broadcastAngerTarget`).
- A hit baby runs for 100 ticks and alerts the adults.
- A player's hit stops admiring and puts the piglin off gold for 400 ticks.
- Piglins never retaliate against other piglins.

**Admiring and bartering.** A piglin notices wanted items within 9 blocks and walks
to them. Gold ingots and items in `piglin_loved` take priority even mid-fight, unless
a player's hit disabled admiring. The loved items that exist are: golden tools and
armor, gold blocks, gilded blackstone, gold ores, raw gold, clocks and glistering
melon slices. Gold items other branches add are matched by name.

It picks one ingot off a stack and holds it for 119 ticks (`ADMIRE_DURATION`):
- An adult then throws one roll of the bartering table toward the nearest player
  within 16 blocks, at Java's 0.3 blocks a tick, or in a random direction.
- Babies and loved non-currency items keep the item in their pocket.
- A hit while admiring loses the ingot (Java's `stopHoldingOffHandItem(false)`).
- Gold nuggets go straight into the pocket.
- Porkchops are eaten, with a 200-tick cooldown.
- Picking anything up makes the piglin persistent. `mobGriefing=false` disables
  pickup and bartering of dropped gold.
- Carried stacks keep wear, enchantments and names. A full pocket throws any
  overflow back into the world, keeping the items already stored.

**Zombification.** Outside the Nether, after 300 ticks, a piglin becomes a zombified
piglin. It keeps its age, armor, main-hand weapon (a crossbow or a brute's golden axe
too, as `convertTo` copies equipment), persistence and uid. A zombified piglin's
melee is Java's base 5 plus the held item's attack modifier (sword +3, axe +6); a
natural one holds the spawn golden sword, or one time in twenty a golden spear, which it
charges with through `SpearUseGoal` (v1.0 gap Track 2b); a spear adds no attack. Its
main hand drops at Java's default 8.5% on a player kill, randomly worn. Immune piglins
(`IsImmuneToZombification`) stay. The existing zombified piglin carries on: it is
neutral, angers its whole pack within 32 blocks for 30 s when one is hit, and spawns
in Nether packs. Conversion drops the pocket contents and the item being admired.

**Other behaviour:**
- Piglins attack wither skeletons on sight (their nemesis).
- They keep 6 blocks from zombified piglins and zoglins.
- Adults hunt adult hoglins (below).

### Bartering table (Java 1.21 `gameplay/piglin_bartering`)

Total weight 459. Counts are uniform and inclusive.

| Output | Weight | Chance | Count | Here |
|---|---|---|---|---|
| Enchanted book (Soul Speed) | 5 | 1.09% | 1 | ✓ Soul Speed I–III (v1.0 Track 5) |
| Iron boots (Soul Speed) | 8 | 1.74% | 1 | ✓ Soul Speed I–III (v1.0 Track 5) |
| Potion of fire resistance | 8 | 1.74% | 1 | ✓ |
| Splash potion of fire resistance | 8 | 1.74% | 1 | ✓ |
| Water bottle | 10 | 2.18% | 1 | ✓ |
| Iron nugget | 10 | 2.18% | 10–36 | ✓ |
| Ender pearl | 10 | 2.18% | 2–4 | ✓ |
| String | 20 | 4.36% | 3–9 | ✓ |
| Nether quartz | 20 | 4.36% | 5–12 | ✓ |
| Obsidian | 40 | 8.71% | 1 | ✓ |
| Crying obsidian | 40 | 8.71% | 1–3 | ✓ (block 1800) |
| Fire charge | 40 | 8.71% | 1 | ✓ |
| Leather | 40 | 8.71% | 2–4 | ✓ |
| Soul sand | 40 | 8.71% | 2–8 | ✓ |
| Nether brick | 40 | 8.71% | 2–8 | ✓ |
| Spectral arrow | 40 | 8.71% | 6–12 | empty roll (item missing) |
| Gravel | 40 | 8.71% | 8–16 | ✓ |
| Blackstone | 40 | 8.71% | 8–16 | ✓ |

Missing outputs keep their weights as empty rolls, as bastion loot does, so the other
odds stay Java's. About 9.8% of trades give nothing until those items exist. Rolls
use the entity RNG (seeded per world), not Java's loot random sequence. The same seed
gives the same trades.

## Piglin brutes

Brutes have Java's 50 health and always carry a golden axe: 7 attack + 6 = 13 on
Normal.
- They attack any visible player within 16 blocks, gold armor or not, and wither
  skeletons.
- They take part in piglin anger broadcasts both ways and ignore gold on the floor.
- They zombify like piglins.
- They never spawn naturally: only as bastion residents.

## Bastion residents

Java places bastion mobs while generating the structure. Here a bastion within 48
blocks of a player gets its residents once its corners and centre have loaded:
- Each piece draws from a small pool with empty slots, Java's mob pools reduced to
  this engine's four hand-made layouts.
- Housing: 2 piglins, 1 brute and an empty slot. Courtyard: 2 piglins and an empty
  slot. Tower: a piglin and a brute. Treasure hall: 2 brutes and 2 piglins. Bridge: a
  piglin or nothing. Rampart face: 2 piglins and a brute. Stables: 2 piglins and 4
  hoglins.
- Bastion piglins are adults and roll Java's pool weapons: unarmed 1, sword 4,
  crossbow 4.
- They start with Java's 30–120 s pause before hunting.
- Stable hoglins can't be hunted (`CannotBeHunted`).
- Residents are persistent. They remember their spot and walk back once 12 blocks
  away, a stand-in for Java's brute `HOME` memory.
- Each bastion rolls from its own seed, so every copy of a world gets the same
  residents.
- Populated bastions are saved, so residents are neither duplicated nor lost.
- Nothing is placed on Peaceful or outside the Nether.

## Hoglins and zoglins

**Hoglins:**
- They charge the nearest visible, targetable player within 16 blocks, gold or not.
  Adults attack every 40 ticks, babies every 15.
- An adult deals half its 6 attack plus a random part of it (3–8). It then throws the
  target (`HoglinBase.throwTarget`): 0.2–0.7 blocks a tick horizontally, up to 10°
  off straight away, and 0–0.5 blocks a tick upward, on top of the usual knockback.
  Babies nip for 0.5 and don't throw.
- They have 0.6 knockback resistance.
- **Repellents**: any `hoglin_repellents` block within 8 blocks across and 4 up or
  down pacifies a hoglin for 200 ticks, and it backs away. Nether portals and warped
  fungus count; potted warped fungus and respawn anchors are matched by name once
  they exist. The box is scanned once a second.
- A hit adult attacks back for 200 ticks and rallies adult hoglins within 16 blocks.
  A hit baby retreats for 5–20 s.
- Adults back off when adult piglins within 16 outnumber them.
- Babies trail the nearest adult when it's 5–16 blocks away.
- Outside the Nether, after 300 ticks, a hoglin becomes a zoglin.

**Hunting.** An adult piglin that may hunt, and hasn't for a while, picks a huntable
adult hoglin within 16 blocks (`StartHuntingHoglin`). The piglins around it join the
attack, and none of them hunt again for 30–120 s. A piglin hit by a hoglin whose
herd outnumbers the piglins retreats instead.

**Zoglins** are fire immune and undead, so Smite works on them.
- They attack the nearest mob or player within 16 blocks in every axis (the
  follow-range sensor box) and in sight, except creepers and other zoglins
  (`Zoglin.isTargetable`).
- They use the hoglin's tusk attack and throw.

**Spawning.** Hoglins spawn only from the crimson-forest entry (weight 9, groups of
3–4); see the spawn table. 20% spawn as babies. Bastion stables also contain
persistent hoglins.

**Breeding** is implemented through the retained shared animal interactions: feed adult hoglins crimson fungus. See [animals](animals.md) for the lifecycle and current acceptance limits.

## Striders

Striders are passive, fire immune and hurt by water and rain.
- They walk on lava: a lava source with no lava above holds them half a block up
  its cell, legs in the lava (Java's `LiquidBlock.STABLE_SHAPE`), and a strider
  sunk deeper rises (`floatStrider`).
- They walk Java paths (`StriderPathNavigation`): lava, fire and the cells beside
  them cost nothing, water is impassable, and lava counts as a stable destination.
  They stroll twice as often as other animals (`RandomStrollGoal(1.0, 60)`); once
  in lava they never pick dry land, since Java scores lava 10 and land `-Infinity`
  from lava.
- **Cold**: when neither the feet nor the block below are lava (Java's
  `strider_warm_blocks` rule), a strider turns purple-grey and shivers. It moves 34%
  slower (`SUFFOCATING_MODIFIER`). Out of lava, `StriderGoToLavaGoal` looks for lava
  within 8 blocks across and 2 up or down in Java's search order, then walks a path
  to it, searching again 200–400 ticks after each search.
- **Spawning**: on lava seas, where the lava has open air above (Java's
  `checkStriderSpawnRules`), at weight 60 in groups of 1–2 in every Nether biome.

## The spawn table and biomes

Spawns follow the biome under each attempt: `entity::spawn_lists` holds Java's
per-biome lists (see [Nether biomes](nether-biomes.md#mob-spawning)). The Java
1.21 lists are:

| Biome | Monsters | Creatures |
|---|---|---|
| Nether wastes | ghast 50 (4), zombified piglin 100 (4), magma cube 2 (4), enderman 1 (4), piglin 15 (4) | strider 60 (1–2) |
| Crimson forest | zombified piglin 1 (2–4), hoglin 9 (3–4), piglin 5 (3–4) | strider 60 (1–2) |
| Warped forest | enderman 1 (4) | strider 60 (1–2) |
| Soul sand valley | skeleton 20 (5), ghast 50 (4), enderman 1 (4) | strider 60 (1–2) |
| Basalt deltas | ghast 40 (1), magma cube 100 (2–5) | strider 60 (1–2) |

Natural Nether attempts use these biome weights through `nether_spawn`;
`MobKind::spawn_chance` continues to govern other dimensions.

## Crossbow

Items 840 (crossbow) and 841 (charged crossbow) are the first of the nether-mob item
range.
- A crossbow has Java's 465 uses.
- Holding use for 25 ticks loads it. That spends an arrow and turns the held stack
  into the charged form, keeping wear, enchantments and name. Everywhere a name is
  seen (commands, `/data`, data packs, mods) it is still `minecraft:crossbow`, with what
  it was loaded with in `minecraft:charged_projectiles` (v1.14); the saved number stays
  841. A loaded arrow with components of its own, or up to 64 projectiles set by a
  command, come out as they went in.
- Using a charged crossbow shoots at 3.15 blocks a tick and wears it by one per arrow.
- Quick Charge (weight 5, levels I-III) shortens loading to `floor((1.25 - 0.25 L) * 20)`
  ticks: 25, 20, 15 and 10. Multishot (weight 2, one level) looses three arrows, straight
  ahead and turned 10 degrees to each side about the shooter's up vector
  (`ProjectileWeaponItem.shoot`); loading still spends one arrow, only the straight one
  can be picked up, and each arrow wears the crossbow, so the volley stops if it breaks.
  Each further Multishot level a command sets adds two arrows and ten degrees; without
  Multishot, several loaded projectiles all go straight ahead.
  Piercing (weight 10, levels I-IV) lets an arrow pass through level + 1 mobs and discards
  it unhurt at the next (`AbstractArrow.onHitEntity`); it applies to mobs, not to PvP hits
  on players. Multishot and piercing are exclusive. Values come from
  `data/minecraft/enchantment/{multishot,piercing,quick_charge}.json`; the enchantments
  append to the save bits (ids 30..=32) and roll on the enchanting table, anvils, books,
  the master fletcher's crossbow and bastion chests like any other.
- Piglins drop crossbows as gear, bastion chests that list one now hold it
  (with the table's wear and enchantment roll), and fletcher trades naming the
  crossbow now resolve.

## Crying obsidian

Block 1800 (texture layer 1400) is Java's crying obsidian, added for bartering:
- Hardness 50, needs a diamond pickaxe, light level 10.
- Immune to explosions and pistons, like obsidian.
- Its texture is obsidian streaked with glowing violet tears.
- Bastion chests that list it (treasure, bridge, hoglin stable, other) now give
  it instead of an empty roll.
- It weeps falling tears from any side but its top (v1.14,
  [particles](particles.md)).

## Saves

New state lives in the dimension's `nether_mobs` level property, as JSON:
`{"mobs":[…], "bastions":[[x,y,z],…]}`.
- Each mob records kind, position, yaw, health, baby flag, golden armor slots, weapon
  (`none`, `golden_sword`, `crossbow`, `golden_axe`, and since v1.0 gap Track 2b
  `golden_spear`; a zombified piglin's as `held`),
  admired item and time left, pocket stacks, zombification timer, immunity, hunting
  flag and home.
- Only persistent mobs are saved. Ordinary spawns despawn like other mobs.
- Levels without the key load as before, and bad entries are skipped. Round trips are
  unit tested.
- Mob uids are not saved; they are handed out again on load.

## Sounds

Piglins, hoglins and striders have synthesized voices (ambient, hurt, death) through
the existing mob-voice path. Brutes and zoglins use the piglin and hoglin voices
pitched down (0.72–0.82). Admiring plays the piglin's ambient call, and zombifying
plays the zombified piglin's. Crossbow shots and loading use the bow sound at
different pitches.

## Known gaps

- **Riding**: saddled strider riding and warped-fungus-on-a-stick steering are implemented. Strider jockeys (a zombified piglin with a fungus stick on a saddled strider, 1 in 30 while monsters spawn; else a baby strider rider, 1 in 10) follow `Strider.finalizeSpawn` since v1.0 Track 7. Since the v1.0 gap-closing Track 2 ([record](verification/2026-11-27-v1.0-gap-track-02-hostile-ai.md), implemented, unverified):
  - The zombified piglin steers its strider (`Mob.getControllingPassenger`; it isn't in `#non_controlling_rider`): the strider's own movement goals stop (`updateControlFlags`), and the piglin's goals walk the strider's navigation with the strider's lava malus. A calm piglin strolls (`WaterAvoidingRandomStrollGoal`: one full update in 60 to a `LandRandomPos.getPos(10, 7)` spot), an angry one rides at its target. Like Java's, a steered strider no longer looks for lava on its own. A baby strider rider runs the strider's own goal table, so the adult keeps its own goals.
  - Baby piglins ride baby hoglins (`babySometimesRideBabyHoglin`): a baby that has seen a baby hoglin within 16 blocks (`PiglinSpecificSensor`, every 20 ticks) takes it as its ride target after 200–800 ticks, walks over at speed modifier 0.8 (`Mount`), and rides it for 200–600 ticks (`RIDE_DURATION`). It gets off (`DismountOrSkipMounting`) when the vehicle is dead, more than 8 blocks away or grown up, when either was hurt in the last 40 ticks, or when its piglin vehicle rides nothing; with no ride target left it gets off too (`updateActivity`), so riders dismount after a reload. `Piglin.startRiding` climbs the riders already aboard (`getTopPassenger(hoglin, 3)`), so babies stack at most three high. Seats: 0.875 on a baby hoglin (1.49375 on an adult), 0.98 on a baby piglin, less the baby piglin's 0.1875 vehicle attachment.
  - Since v1.0 gap Track 2c ([record](verification/2026-11-27-v1.0-gap-track-02c-looks.md), implemented, unverified): the riding piglin turns its head with the ride activity's looks (a player holding a loved item within 8 blocks, then `TriggerGate.triggerOneShuffled` over a player, a piglin or anything within 8, or nothing), followed by `LookAtTargetSink(45, 90)`; a strider jockey's zombified piglin looks around with its own `LookAtPlayerGoal` and `RandomLookAroundGoal`, while the steered strider's look goals stop (`updateControlFlags`) and its body holds still while it stands (`BodyRotationControl` with a mob passenger).
- **Breeding**: hoglins and striders use the retained shared breeding/temptation pipeline. Complete selected-reference acceptance remains under MOB-03.
- **Bartering**: every output exists since v1.0 Track 5 added Soul Speed
  ([record](verification/2026-11-25-v1.0-track-05-enchant-loot.md)).
- **Piglin details**:
  - Celebration (Java `StartCelebratingIfTargetDead`, `CELEBRATION_TIME` 300 ticks): when
    a piglin's attack target dies it walks to where the target fell (2 blocks of slack, 4 while
    dancing), and a dead hoglin starts a dance one time in ten (`wantsToDance`). Being hurt
    ends it, as `wasHurtBy` erases the memories. The location and dance state are saved. Java's
    dance pose lives in the client model, which the reference server jar lacks, so the arms-up
    bob and ear flap are an original approximation; the other celebrate-activity behaviours
    (stroll, hostile-player scan) use the retained idle code. Since v1.0 gap Track 2c the
    celebrating piglin's looks are Java's: a player holding a loved item within 14 blocks, or
    the `RunOne`'s look at a piglin within 8 (its stroll counted as doing nothing for 10 to 20
    ticks).
  - Crossbow piglins now use the existing ranged behavior against mob targets,
    and mob arrows resolve through shared mob-hit retaliation/loot handling.
    Java 26.3 `CrossbowAttack` consumes any living attack target; it has no
    player-only restriction. AI and arrow regression tests cover the change.
  - Adult piglins equip an admired piece of golden armor (Java
    `stopHoldingOffHandItem` → `equipItemIfPossible`); otherwise it goes to the
    pocket. Since v1.0 second gap round R12
    ([record](verification/2026-11-29-v1.0-r2-r12-hostiles-end.md), implemented,
    unverified) worn armor is replaced by `Piglin.canReplaceCurrentItem`: gold over
    anything else and never the reverse, then `Mob.compareArmor` (armor, toughness,
    enchantments, wear, a name), never over Curse of Binding; a piglin also picks up
    non-gold armor it would wear, and the replaced piece drops by its slot's chance.
    Weapons aren't compared (the piglin's weapon is `nether::Weapon`, not an item
    stack), so taking a preferred crossbow or spear while armed and brutes' better
    golden axes are not implemented.
  - Their pocket already has Java's eight slots, merging compatible stacks
    and throwing overflow. Existing regression tests cover saved components
    and full inventories; this inventory size is not a parity gap.
- **Peaceful**: `Mob.checkDespawn` discards entity types registered `notInPeaceful()`.
  In Java 26.3 those are piglin brutes, hoglins and zoglins; plain piglins are
  *not* in the list and stay. Peaceful here follows that list (a regression test
  pins it). Natural spawning of the Monster category, spawners and bastion
  residents are still skipped on Peaceful, including piglins.
- **Bastion residents** are spread over each piece's floor rather than placed at
  Java's exact jigsaw spots. Treasure-room magma cube spawners are still absent.
- **Crossbow**: crafted with Java's recipe with Multishot, Piercing, Quick Charge and
  durability enchantments, but no first-person
  loading pose (client presentation, not implemented). Device-free agents use the `draw [ticks]` command, which holds use through
  the shared session.
- **Line of sight** clips the existing collision boxes via bounded voxel traversal,
  matching Java 26.3 `LivingEntity.hasLineOfSight` (COLLIDER, Fluid.NONE, 128 blocks).
  Slab gaps and open gates no longer obscure targets; glass still does, as in Java.
  Thin/corner intersections and over-height fences have regression coverage.
  The underlying original block-shape catalogue remains an approximation.
- **Visibility**: hoglin hunts and wither-skeleton targets need a sight line (Java's
  `NEAREST_VISIBLE_*` memories). Nearby-adult piglin anger counts stay distance-based,
  as Java's nearby-adult sensor lists are.
- **Split-screen fog**: each view blends Nether biome fog around its own eye.

## What to check visually

Visual checks for the integrator:

- **Piglins**:
  - Proportions: wide 10-pixel head, snout, tusks, flopping ears.
  - Leather outfit with gold buckle; golden armor overlays.
  - Sword arm chopping; crossbow held level while fighting.
  - Golden spear (v1.0 gap Track 2b): held couched and level while charging, with
    the head turning toward the target rather than snapping.
  - The gold ingot raised in the off hand with the head bowed while admiring.
- **Brutes**: black, gold-trimmed tunic and golden axe swing.
- **Hoglins and zoglins**:
  - Body and crest height against the 1.4 box; head tilt and toss.
  - Tusk placement; zoglin colours and raw patches.
  - Babies at half size.
- **Striders**:
  - Red on lava, purple-grey and shivering on land.
  - Feet resting exactly on the lava surface, with no sinking or bobbing.
  - Leg stride.
- **Crossbow icons**: unloaded and charged.
- **Gameplay**:
  - Bartering items arcing toward the player.
  - Bastion residents standing on floors, not in walls or lava, across all four
    layouts.
  - Stable hoglins inside the pens.
  - Sound balance of the new voices.

## Performance

`cargo run --release --example nether_mobs_bench` steps 100 or 300 mobs for 400
fixed 50 ms updates around one player in gold armor, and compares zombies with a
mix of the five new kinds. Medians of five seeds, from two runs on the 3-core Linux
agent container:

| Mobs | Zombies | Nether mobs |
|---|---|---|
| 100 | 0.11–0.13 ms/update | 0.12–0.13 ms/update |
| 300 | 0.58 ms/update | 0.60–0.68 ms/update |

Sensing costs about as much as a zombie's per-tick player search. The superlinear
growth from 100 to 300 mobs came from the pairwise mob separation, which both kinds
paid: it scanned 8-block buckets within 4 blocks of every mob and recomputed each mob's
shape per pair. Separation now runs on its own grid sized to the widest mob (cell =
twice the largest half-width, nine cells per mob, per-mob data gathered once). On the
same bench on the 10-core Apple M5 (other agents were running) the medians moved from 0.055 → 0.055 (100 zombies),
0.71 → 0.21 (300 zombies), 0.22 → 0.09 (100 nether mobs) and 0.75 → 0.25 ms/update
(300 nether mobs), so the 100→300 growth is about 3× instead of 4–12×. The pushes
equal an all-pairs scan (`separation_matches_an_all_pairs_scan`). A pile of mobs on one
point is still quadratic, as in Java's `pushEntities`.

`cargo run --release -- --bench --rd 8` (headless terrain) is unaffected: none of
this runs during generation or meshing, and the quad output is identical. Medians
of five interleaved runs on the same container:

| | Base (`t3/roadmap-release-next`) | This branch |
|---|---|---|
| generate | 0.694 ms/chunk | 0.642 ms/chunk |
| light+mesh | 1.832 ms/chunk | 1.816 ms/chunk |
| stream rd=8 | 1.05 s | 1.05 s |
| quads | 148903 | 148903 |

These machines are slower and noisier than the Apple M5 figures in
[architecture](architecture.md#recorded-benchmarks-apple-m5-release-build).

## Sources

- [PiglinAi](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/piglin/PiglinAi.java),
  [Piglin](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/piglin/Piglin.java),
  [AbstractPiglin](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/piglin/AbstractPiglin.java),
  [PiglinBrute](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/piglin/PiglinBrute.java),
  [PiglinBruteAi](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/piglin/PiglinBruteAi.java)
- [Hoglin](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/hoglin/Hoglin.java),
  [HoglinAi](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/hoglin/HoglinAi.java),
  [HoglinBase](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/hoglin/HoglinBase.java),
  [Zoglin](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/Zoglin.java),
  [ZombifiedPiglin](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/ZombifiedPiglin.java)
- [PiglinSpecificSensor](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/ai/sensing/PiglinSpecificSensor.java)
- [Strider](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/Strider.java)
- [Bartering loot table](https://raw.githubusercontent.com/misode/mcmeta/1.21.5-data/data/minecraft/loot_table/gameplay/piglin_bartering.json)
- Biome spawn lists: `data/minecraft/worldgen/biome/*.json` in the same
  [mcmeta data branch](https://github.com/misode/mcmeta/tree/1.21.5-data/data/minecraft/worldgen/biome)
