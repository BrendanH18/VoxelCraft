# Everyday survival items

Append-only item IDs begin at 512; block states begin at 520.

Shears use Java's 238 durability, 15x leaves/cobweb speed and 5x wool speed.
Shearing a living sheep drops 1–3 wool and removes its fleece; a sheared
sheep cannot be sheared again and no longer drops wool on death.
Sheep drop wool in their current colour (see [colors](colors.md)). Grass-eating fleece regrowth is deferred.
Animals persist across saves, including per-animal state and age (see
[animals](animals.md)); v0.14 also saves strays, bogged, phantoms, potion
clouds and skeleton conversion clocks. Other natural hostile saves retain
their existing limits.

Recipes are checked against the recipe facts extracted from the Java 26.3
jar (`tests/fixtures/java/26.3/recipes.json`, compared by
`tests/java_recipes.rs`). The repository holds no copies of Minecraft's own
recipe files. Java references:
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/item/ShearsItem.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/animal/Sheep.java

Milk can be collected from cows with a bucket, including stacked empty
buckets. Creative keeps the bucket and gains one milk bucket. Drinking takes
32 ticks, works at full hunger, clears every effect, and returns the bucket. Mushroom stew restores 6 hunger/7.2 saturation and
returns its bowl. Beetroot soup now also restores 6 hunger/7.2 saturation,
uses six beetroots and a bowl, and returns the bowl after 32 ticks
([v0.15 crop evidence](verification/2026-11-04-v0.15-crops-bees.md)).

Brown/red mushrooms generate in caves, covered ground and swamps via an
isolated decoration pass. Random ticks spread with Java's 1/25 chance,
five-mushroom density limit and four-step random walk. `MushroomBlock.canSurvive`
is mirrored: mycelium, podzol and the nylium blocks (`overrides_mushroom_light_requirement`,
pinned in `building.json`) always allow a mushroom; otherwise it needs a solid
surface and `getRawBrightness(pos, 0)` below 13 from the propagated skylight
and block light, independent of time of day. Huge mushrooms are deferred.
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/item/MilkBucketItem.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/block/MushroomBlock.java

Snowballs stack to 16. Snow is the Java `snow` block with 1 to 8 layers
(`SnowLayerBlock`): ids 1910 and 2516..=2522, outline two sixteenths per layer
and collision one layer lower. A shovel breaks it for one snowball per layer
(silk touch keeps every layer as snow items), placing a layer on the top of a
snow block of fewer than eight stacks, and block light above 11 melts it on a
random tick. Four snowballs craft the full snow block.
Thrown snowballs and eggs use Java's 1.5 blocks/tick, 0.03 gravity and a small
inaccuracy. They knock mobs back. A snowball deals 3 damage only to blazes.
Eggs hatch with Java's 1/8 chance, and 1/32 of those hatch four chicks. Chicks
are half-size babies that grow up after 24000 ticks. Grown chickens lay one egg
every 6000–12000 ticks. Host, pad and CLI players throw through the shared use path.
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/projectile/Snowball.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/projectile/ThrownEgg.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/animal/Chicken.java

A compass points at world spawn: 32 icon frames, needle up when the holder
looks toward it, and a random wobble in the Nether and End. A clock uses 64
frames with noon as frame 0, matching Java's celestial angle, and wobbles
outside the Overworld. The wobble follows the Java client's `Wobbler`
(each game tick: velocity = (velocity + shortest delta to a fresh random target
* 0.1) * 0.8); the client classes are not in the server reference jar, so this
is written from the documented client behaviour and is unchecked against it. Both animate in the
inventory, the first-person hand and the third-person grip. An agent holding
one gets `compass` or `clock` on its observation.
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/item/CompassItem.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/item/ClockItem.java

Carrots and potatoes grow through Java's eight stages on farmland and drop
one crop when young, or one plus up to three (and fortune) bonus rolls of
4/7 when ripe. Ripe potatoes also drop a poisonous potato 2% of the time.
Zombies drop a carrot or a potato at 2.5% plus 1% per looting level.
Potatoes smelt into baked potatoes. A poisonous potato restores 2 hunger and
poisons for 5 seconds 60% of the time. Cake is a block of seven bites
(2 hunger and 0.4 saturation each) crafted from milk, sugar, egg and wheat;
the milk buckets come back. Pumpkin pie is pumpkin, sugar and egg.
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/block/CropBlock.java
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/block/CakeBlock.java

A fishing rod (durability 64, enchantability 1) casts one bobber and reels it
on the next use. The bite wait is Java's 100–600 ticks, minus 100 per Lure
level; rain can count a tick twice and a roof can skip one. Reeling during
the nibble rolls Java 26.3's `gameplay/fishing` table: junk (weight 10,
quality -2), treasure (5, quality 2) and fish (85, quality -1), with Luck of
the Sea adding quality times its level. Only treasure requires open water, so
closed water (failing the 5×4×5 check) still yields fish and junk. Fish are
cod 60, salmon 25, tropical fish 2 and pufferfish 13. Junk is the full
reference table, including lily pads, ten ink sacs, tripwire hooks, damaged
leather boots and rods, and bamboo when the hook is in a jungle biome as the line is reeled.
Treasure bows and rods are worn up to 25% and, with books, enchanted at 30
levels from `#on_random_loot` (curses, frost walker and mending included).
Cooked cod and salmon smelt from the raw fish. The hook bobs on Java's per-tick
spring and snags the first mob it touches (box widened by 0.3); it then rides the
mob at 80% of its height and reeling pulls the mob a tenth of the way to the
player per tick and costs five uses (items on the ground are not hookable yet).
Since v1.14 a line runs from the hook to the rod, for every player's rod, and
a bite pulls the hook under as Java's does
([record](verification/2026-12-23-v1.14-track-19-flying.md)).
The rows are checked against `tests/fixtures/java/26.3/fishing.json`.
- https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/projectile/FishingHook.java
- Java 26.3 server `data/minecraft/loot_table/gameplay/fishing*.json`

## Off-hand, shield and totem of undying (v0.13)

The inventory has an off-hand slot (right of the crafting result in the
survival inventory, and left of the hotbar when filled). `F` swaps it with
the selected hotbar slot (an empty hand swaps with a full one); a controller
uses D-pad down, a CLI or LAN player the `swap` command. It is saved with the
inventory as a fifth field after the four armor pieces (older saves load with
it empty), dropped on death, and repaired by Mending. When the main hand's use
passes, Java tries the off-hand: `use_held` places blocks and torches, uses
buckets and other items from it, and eating or drinking falls back to it, all
through the same session code the desktop, controller, LAN and CLI paths share.
A held use the main hand starts (food it can eat, a bow, its own shield) keeps
the click; otherwise a bow or crossbow in the off-hand draws, loads or fires
([v1.0 final F1](verification/2026-11-28-v1.0-final-f1-inventory.md)).

The shield (item 1230, 336 durability, six planks around an iron ingot,
repaired with planks, Unbreaking and Mending apply) is raised by holding use
with it in either hand and blocks after 5 ticks. It is drawn raised in
your own view and on your body, and lowered again when it is disabled
([hands in use](player-rendering.md#hands-in-use-v114-track-7)). A raised shield stops
attacks from the front half (within 90 degrees of the view): melee, arrows and
explosion damage and their knockback; fall, drowning, fire, lava, hunger and
magic have no source and bypass it. A blocked hit of 3 or more half hearts wears
it by `1 + floor(damage)` (Unbreaking can save points; Creative loses none). An
axe hit that a shield blocks disables it for 5 seconds with a draining overlay
on its slot: a player's axe over LAN, and since the
[second gap round's R3](verification/2026-11-29-v1.0-r2-r3-combat.md) a
vindicator's, a piglin brute's or any mob's that holds one. Blocking plays
Java's `item.shield.block`, and a disabled or broken shield
`item.shield.break`. A full block pushes no one, as in Java 26.3
(`blockedByItem` pushes only after a partial block), except that a hoglin or
zoglin still tosses the blocker and a ravager may be stunned. Shields take
banner patterns ([v0.15 workstations](verification/2026-11-18-v0.15-workstations.md)).
Armor plays its material's equip sound however it goes on.

The totem of undying (item 1231, which evokers drop) cancels a lethal hit from either hand: 1 half heart, Regeneration II 45 s,
Absorption II 5 s and Fire Resistance 40 s; void damage bypasses it.
Using one spins it up over your view for 40 ticks and bursts green and
yellow sparks from you for 30, which everyone nearby sees (v1.14).

## Honeycomb and hives (v0.15, implemented, unverified)

Shear a honey-level-5 nest or hive for three honeycomb (one shears use),
or use a glass bottle for a honey bottle. A lit campfire's smoke prevents
anger. Six planks above/below three honeycomb craft a beehive; four
honeycomb craft a honeycomb block. Silk Touch preserves bees and honey in
an acquired nest/hive. Hive item components survive inventory serialization,
stack splitting, dropping and re-placement. See [the track record](verification/2026-11-04-v0.15-crops-bees.md).

Honeycomb also waxes copper, preserving its oxidation stage and other
properties. An axe removes wax on its first use, then scrapes oxidation on
later uses. Waxed copper never oxidizes. Wax a sign to preserve its text
and ink; its existing saved flag prevents further editing. The 56 waxed
copper items have comb recipes, with matching waxed construction recipes.

String above honeycomb crafts one plain candle. Existing dye recipes make
all sixteen dyed candles; those candles can be placed on an uneaten cake.
This completes their survival acquisition path (implemented, unverified).

## Tipped arrows (v0.15, implemented, unverified)

Stray and bogged player kills can drop Slowness and Poison tipped arrows
(item 1330). Their potion contents are a saved stack component, including
while loaded in a crossbow. Bows and crossbows prefer arrows held in the
offhand; tipped arrows are consumed even with Infinity. Ordinary-arrow
Infinity behavior is unchanged. These are offhand **ammunition**, not offhand
bow drawing. Pickup retains potion contents for the host, controllers and CLI.
Player-fired potion arrows use one-eighth effect duration; mob-fired custom
effects retain their Java durations. Glass bottles collect the existing End
fight's dragon breath. Splash potions brew with that breath into lingering
potions (item 1332), returning the bottle. Eight arrows around a lingering
potion craft eight matching tips. Thrown lingering potions create shrinking
clouds with a ten-tick wait, 600-tick duration and quarter-length effects.
Phantom membranes (existing item 1020) brew Slow Falling. Cloud cooldowns and
potion components persist; dragon breath is new item 1333. See [hostiles evidence](verification/2026-11-04-v0.15-hostiles.md)
for the tested slice and remaining parity gaps. Since v1.14 a brewed tipped
arrow in flight looks like a plain one, as in Java 26.4.1
([why](verification/2026-12-23-v1.14-track-19-flying.md#what-each-looks-like-now)).

Suspicious stew (v0.14 item 1300) comes from a flower-fed brown mooshroom or
shapeless crafting with a bowl, any two mushrooms and a supported
small flower. It takes 32 ticks to eat, works at full hunger, restores
6 hunger/7.2 saturation and returns a bowl. Effects are carried by the
stack; see [passive mob evidence](verification/2026-11-04-v0.15-passive-mobs.md).

Tadpole buckets (v0.14 item 1301) capture a tadpole with a water bucket,
retain age, health and name through inventory saves, and release both water
and a persistent tadpole. Slimeballs feed tadpoles and breed frogs; magma
cubes eaten by frogs supply the three axis-oriented froglight blocks. See
[passive mob evidence](verification/2026-11-04-v0.15-passive-mobs.md).

Armadillo scutes (1302) come from adult shedding or brushing. A brush (1303)
is crafted vertically from feather, copper ingot and stick, has 64 durability,
and supports armadillos and continuous suspicious-sand/gravel brushing. Every sherd decorates a pot side; see the [archaeology record](verification/2026-12-03-v1.4-track-4-archaeology.md). Six scutes in `X  /XXX/X X` craft
wolf armor (1304), with 64 durability. It accepts mixed dyes in a crafting
grid, washes in a water cauldron, repairs with scutes in an anvil or by
feeding an armored sitting wolf, and supports paired-grid repair. Owner-only
equipment actions and survival consumption use the shared authoritative
adapter. See [passive mob evidence](verification/2026-11-04-v0.15-passive-mobs.md).
