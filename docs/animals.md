# Animals (Java 1.21)

Right-click two adults with their food to breed them. The same `place` action
works for CLI agents and gamepad players. Cows and sheep eat wheat, pigs eat
carrots/potatoes/beetroots, chickens eat wheat/pumpkin/melon/beetroot seeds, foxes eat sweet/glow berries, rabbits eat carrots/golden carrots/dandelions, goats eat wheat, cats eat raw
cod/salmon, hoglins eat crimson fungus, striders eat warped fungus, turtles eat
seagrass, and axolotls eat buckets of tropical fish (returning a water bucket).

Love mode lasts 30 seconds. Partners look for each other within eight blocks,
court for three seconds, and produce a baby and 1–7 XP. Adults wait five minutes
before breeding again; babies grow for twenty minutes. Feeding a baby removes
10% of its remaining growth time, rounded to whole seconds. Sheep inherit a
craftable mix of their parents' colours, or one parent's colour. Axolotl babies
inherit a parent's variant with the rare 1/1200 blue mutation.

Farm animals and offspring persist when unloaded. Age, courtship, food cooldown,
sheep colour/shearing and chicken egg timer survive saving. Chickens lay every
5–10 minutes; thrown eggs hatch with probability 1/8, producing four chicks on a
further 1/32 roll. Baby animals drop neither ordinary loot nor experience.

## Extending the shared breeding API

Add the species to `MobKind::is_breedable` and its food predicate to
`MobKind::breeding_food`. `Mob::ready_to_breed`, `Entities::use_animal` and
`Entities::animal_child` supply age, feeding, cooldown, courtship and offspring.
Mounts can apply additional attribute inheritance in `animal_child` after the
shared baby setup. `animals::State` is optional, preserving existing mob saves.

Sources: [Breeding](https://minecraft.wiki/w/Breeding),
[Chicken](https://minecraft.wiki/w/Chicken),
[Sheep](https://minecraft.wiki/w/Sheep),
[Turtle](https://minecraft.wiki/w/Turtle),
[Axolotl](https://minecraft.wiki/w/Axolotl).

## Companions and life cycles

Bones tame wolves, raw fish tame cats, and seeds tame parrots. Each bone/fish
has a 1/3 success chance, each seed 1/10. Owners use a non-food item or empty
hand to toggle sitting. Standing companions follow their owner and teleport
when separated by more than twelve blocks. A pet's death
is told to its owner in chat, wherever they are, under `show_death_messages`.
Dye changes wolf/cat collars;
meat heals wolves before putting a healthy adult into love mode. Wolves defend
their owner and attack the owner's target (except creepers/ghasts). Tail angle
shows health; tamed wolves have forty health. Nearby cats scare creepers and
may bring a gift after their owner sleeps through the night.

Wolves have Java 26.3's nine coats (v1.5 Track 1, implemented, unverified;
[record](verification/2026-12-04-v1.5-track-1-wolf-coats.md)). A wolf takes
its biome's coat when it spawns, naturally or from a spawn egg: woods in
forests, snowy in groves, ashen in snowy taigas, black in old growth pine
taigas, chestnut in old growth spruce taigas, rusty in jungles, spotted in
savannas, striped in badlands and pale anywhere else. A pack shares its first
wolf's coat, a pup takes either parent's, and a spawn egg with a
`wolf/variant` component spawns that coat. Each coat has its own wild, tame
and angry look, and a tame wolf wears its dyed collar. Taming one of each
earns The Whole Pack.

Parrots imitate nearby hostile calls and perch on an owner's free shoulder;
jumping or entering water releases them. Cookies kill parrots. Foxes sleep
by day under cover, hunt, pick up ground items and eat carried food
([below](#foxes-v10-gap-tracks-2e-2f-and-2g-implemented-unverified)); bred foxes trust
the two players who fed their parents. Rabbits hop and drop rabbit meat/hide, with a
10% rabbit-foot chance on a player kill. Goats charge stationary players
and lose one of their two horns when a ram hits a block in Java's
`snaps_goat_horn` (or the block above it does): stone, packed ice, iron,
coal, copper and emerald ore, and the overworld woods' logs; babies keep
theirs. Either horn can break first, and one grown goat in ten spawns with
only one (both since v1.14 Track 12). The horn is one of the goat's group's
four instruments, and a
player blows it as Java's `InstrumentItem`: its own call heard to 256
blocks, `instrument_play` for sculk, and a 7-second cooldown on every horn
([v1.0 final F4](verification/2026-11-28-v1.0-final-f4-sounds.md),
implemented, unverified). Screaming goats have shorter ram cooldowns. Every
30 to 60 seconds an idle goat long jumps (Java's `LongJumpToRandomPos`,
[Track 2g](verification/2026-11-28-v1.0-gap-track-02g-farmers-goats.md),
implemented, unverified): it picks a spot within 5 blocks it can't walk to
within 8, over a solid block, with an arc at 65° to 80° its jumping box
clears, looks at it for two seconds and leaps, landing with a hoof's step;
the launch and landing sounds are original procedural stand-ins. Since
[Track 2h](verification/2026-11-28-v1.0-gap-track-02h-details.md) its
heading snaps to its body's at the launch (`setYRot(yBodyRot)`), and Jump
Boost lengthens the leap by 0.1 a level (`getJumpBoostPower`).

Sheep that spawn take Java's colours for the climate since v1.14
([record](verification/2026-12-22-v1.14-track-5-small-mob-rules.md)): mostly white in
temperate biomes, brown in warm ones and black in cold ones, with 5% each of
three others, 3% of a fourth and a pink one in 500 of the common colour. Sheep already in a world
keep theirs. Pigs, cows and chickens from spawn eggs, `/summon` without data
and villages also take their biome's variant since v1.14; naturally spawned
ones did before.

Sheep graze grass for two seconds, restoring wool and accelerating baby growth
by sixty seconds. `mobGriefing=false` preserves the grass while still restoring
wool. Pregnant turtles return to their imprinted beach, find sand within 16
blocks of where they are once within 9 of home, dig for ten seconds and lay
one to four eggs, then stay in love for 30 seconds
([goal evidence](verification/2026-10-19-dolphin-turtle-goals.md)). Eggs progress through two cracked stages before
hatching; sand is required. Progress is guaranteed on a random tick between
21600 and 22560 day ticks, and otherwise has a 1/500 chance. Babies imprint the
nest and drop a scute on growing up. Egg clusters have individual shell boxes.
Whoever stands on eggs breaks one with a chance of 1 in 100 each tick, and
whoever falls on them, from any height, with a chance of 1 in 3 (v1.14 for
players and for falls). A sneaking player and a stalking cat step carefully,
turtles and bats never break any, the zombie family doesn't by falling, and
mobs need `mob_griefing`. A server's spawn protection covers eggs too.

Sources: [Wolf](https://minecraft.wiki/w/Wolf), [Cat](https://minecraft.wiki/w/Cat),
[Parrot](https://minecraft.wiki/w/Parrot), [Fox](https://minecraft.wiki/w/Fox),
[Rabbit](https://minecraft.wiki/w/Rabbit), [Goat](https://minecraft.wiki/w/Goat).

## Foxes (v1.0 gap Tracks 2e, 2f and 2g, implemented, unverified)

Java 26.3's `Fox` goals, from the
[Track 2e record](verification/2026-11-27-v1.0-gap-track-02e-behaviours.md)
(code: `src/entity/fox.rs`, `src/entity/mob/fox.rs`). Red foxes target the
nearest chicken, rabbit or baby turtle on land within 32 blocks, then
schooling fish; snow foxes fish first. Farther than 6 blocks from a chicken
or rabbit a fox stalks it at 1.5, then crouches with its head tilted; fully
crouched with a clear path it pounces, biting within 2 blocks, and a pounce
landing nose down in snow leaves it faceplanted for 40 ticks. Other prey it
chases and bites (`FoxMeleeAttackGoal`), or leaps at within 4 blocks. By
day a fox under open sky looks for a dark covered spot, and sleeps under
cover once nothing alerts it within 12 blocks (prey, monsters, untamed pets,
untrusted players who aren't sneaking, other mobs awake); at night with
nothing around it sometimes sits and looks around. It walks to ripe sweet
berry bushes and glow berries within 12 blocks and, with `mobGriefing`,
picks them, keeping one in its mouth. It doesn't look at players while
faceplanted or interested, and keeps its head's pitch while crouching or
pouncing. Sleeping, sitting and crouching are saved.

Since [Track 2f](verification/2026-11-28-v1.0-gap-track-02f-behaviours.md):
a fox goes for the mob that last hurt the first player it trusts who is in
the world (`DefendTrustedTargetGoal`, before its prey), with an aggro call
when it starts and now and then after; while defending it doesn't flee,
panic or follow its parent. At night within six sections of a village it
sometimes strolls toward the village (`FoxStrollThroughVillageGoal`).
Thunder wakes it, and in a storm under open sky it looks for cover at once.
It has its own bite, sniff (on the way to berries), spit (dropping what it
held for food), chewing, sleeping and night screech sounds, and a
faceplanted fox kicks up the snow it is in. The aggro, bite, eat, screech,
sleep, sniff and spit sounds are original procedural stand-ins.

Since [Track 2g](verification/2026-11-28-v1.0-gap-track-02g-farmers-goats.md):
the trusted player's attacker can be a mob's projectile (arrows, tridents,
wind charges, llama spit, shulker bullets, Wither skulls) or, over LAN with
PvP, another player, whom the fox bites unless it trusts that player too
or the player is in Creative or spectating. A chewing fox sheds item
particles of what it eats. Since
[Track 2h](verification/2026-11-28-v1.0-gap-track-02h-details.md) a blaze's
fireball and a blast a mob is behind (a ghast's fireball, a creeper) record
it as the hurt player's attacker too.

## Leads and name tags

Craft two leads from five string, matching Java 26.3. Use a lead on a passive
or neutral animal (farm animals, companions, golems, hoglins, striders,
dolphins, axolotls) to hold it; using the animal again takes the lead back.
Leashed animals follow when the rope passes six blocks and the lead snaps,
dropping itself, past ten. Use a fence while holding animals to tie every
lead within seven blocks to a knot; hitting or using the knot releases
them. Leashes and knots are saved with the animal.

Name an anvil-renamed name tag onto any mob to give it a nameplate and
stop it despawning. It shows within 32 blocks, or as far as the mob's
`name_tag_distance` attribute says once `/attribute` has set it. Name tags
come from dungeon chests and fishing treasure. Sources: [Lead](https://minecraft.wiki/w/Lead),
[Name Tag](https://minecraft.wiki/w/Name_Tag).

## Bees (v0.15, implemented, unverified)

Bees originate as 2–3 saved occupants in naturally decorated tree nests.
Oak, birch and cherry saplings near flowers can also grow a nest (5%).
Flowers tempt and breed bees through the shared animal interaction. Bees
pollinate, carry nectar home and boost young crops below their flight path.
Hives hold three occupants and honey levels 0–5; bees wait inside at night,
in rain or behind a blocked exit. At honey 5, shears give three honeycomb,
and bottles give honey bottles. Campfire smoke prevents harvest anger.
Silk Touch transports the occupants and honey with the hive item. Mining without Silk Touch alerts nearby bees even with smoke; harvesting
an occupied hive alerts them without smoke. Successful stings poison
on Normal/Hard, remove the stinger and lead to the bee's death.

The app advances this with `Entities::update_world`, which commits hive
entry and crop changes in addition to the existing entity events. Hive
occupants live in the dimension's `beehives` property; free bees use normal
mob saves and LAN appearance data. Sources, allocations, checks and parity
gaps are in [the track record](verification/2026-11-04-v0.15-crops-bees.md).
## Mooshrooms and bats (v0.15, Java 26.3)

Implemented, unverified: mooshrooms generate in mushroom fields on mycelium
(weight 8, herds 4–8), share cow movement/goals and wheat breeding, and
inherit red/brown variants (1/1024 mutation when the parents match). Adult
mooshrooms give milk from buckets and mushroom stew from bowls; a brown
adult stores one flower's effect for its next bowl of suspicious stew.
Shears turn an adult into a cow and drop five matching mushrooms. The
`Mob::lightning_swap` hook changes red/brown; a lightning caller must
invoke it only once per bolt. State, age and stored effects save with the
animal. Adult death drops beef/leather; babies give no loot/XP.

Suspicious stew (1300) crafts shapelessly from a bowl, any two mushrooms and a supported small flower. It restores 6 hunger/7.2 saturation,
can be eaten at full hunger, takes 32 ticks, returns a bowl and applies the
flower effect. Components survive inventory/drop/network serialization.

Ambient bats have six health, no loot or XP, fly, and hang upside down on
conducting ceilings. Nearby living players (within four blocks with line
of sight), damage or removal of the ceiling wakes them. The pinned 26.3
spawn predicate uses world-surface height, base stone below, a 1/2 gate,
and raw brightness no higher than a random 0–3; it has no Halloween branch.

See the [verification record](verification/2026-11-04-v0.15-passive-mobs.md)
for sources, testing, missing flower inputs and presentation differences.

## Frogs and tadpoles (v0.15, Java 26.3)

Implemented, unverified: swamp and mangrove-swamp frogs use slimeballs for
temptation and breeding. One parent becomes pregnant and lays frogspawn on
water beside land; no baby frog is created. Frogspawn hatches after
3,600–11,999 loaded ticks into 2–5 persistent tadpoles. Tadpoles grow after
24,000 loaded ticks; slimeballs accelerate the remaining growth by ten
percent, rounded down to seconds. Water buckets retain age, health, name
and age lock. The growth location's Java cold/warm biome tags choose the
adult variant; biome temperature alone does not determine it.

Frogs walk, jump, swim, croak and catch size-one slimes or magma cubes with
their tongue. Slimes give slimeballs; magma cubes give ochre (temperate),
verdant (cold) or pearlescent (warm) froglights. All three lights emit 15,
place along the clicked face's axis and drop their unoriented item. See
[the record](verification/2026-11-04-v0.15-passive-mobs.md) for the bounded
brain implementation and remaining differences.

## Village and hut cats (v0.15, Java 26.3)

Implemented, unverified: CatSpawner attempts every 1,200 loaded ticks near a
living player. At least five occupied beds and fewer than five nearby cats
allow a village stray; the reference uses a fixed cat cap, rather than one
cat per five beds. Huts get one persistent black resident and can receive
periodic replacements after cats leave. Ten ordinary coats are eligible,
with all-black added at full moon. Original palettes, saved appearance and
existing fish taming/breeding are shared by these cats. See the
[record](verification/2026-11-04-v0.15-passive-mobs.md) for the pinned code's
periodic-hut variant ordering and POI/structure differences.

## Polar bears (v0.15, Java 26.3)

Implemented, unverified: snowy plains, ice spikes and the two frozen oceans
spawn groups of 1–2, with an adult followed by cubs. Frozen oceans require
ice; other entries use bright grass. Adults retaliate, defend nearby cubs,
hunt foxes, rear and warn before attacks, and swim with high water inertia.
Cubs panic, alert adults and age over 24,000 loaded ticks. Bears do not take
breeding food. Adults drop cod or salmon (cooked when burned); cubs drop
nothing. Anger references and their simulation-clock end survive saves;
standing poses replicate. See [the source and evidence record](verification/2026-11-04-v0.15-passive-mobs.md)
for exact constants, partial anger-rule coverage and remaining engine gaps.

## Pandas (v0.15, Java 26.3)

Implemented, unverified: jungle and bamboo-jungle spawning, two inherited
genes with independent mutation, recessive brown/weak expression and
trait-specific health, speed and actions. Bamboo tempts, breeds and ages
cubs; one nearby bamboo stalk permits breeding. Pandas sit and snack on
bamboo or dropped cake, cubs sneeze with rare slimeball gifts, playful
pandas roll and lazy ones lie on their backs. Worried pandas fear thunder
and avoid players/monsters; ordinary pandas retaliate once, aggressive ones
keep fighting, and bamboo calms them. A snacking panda chews every fifth
tick with six item particles of its food ahead of its face
(`addEatingParticles`, [Track 2h](verification/2026-11-28-v1.0-gap-track-02h-details.md);
the chewing sound is the game's stand-in for `PANDA_EAT`). Genes, age and carried food persist;
actions replicate. Since v1.14 each gene's face is a texture on Java's model
([Track 12](verification/2026-12-22-v1.14-track-12-textured-land-air.md)). See the
[record](verification/2026-11-04-v0.15-passive-mobs.md) for the exact gene
pool, timers, source data, focused checks and shared-engine differences.

## Armadillos and wolf armor (v0.15, Java 26.3)

Implemented, unverified: savanna and badlands armadillos eat spider eyes,
breed and age. Nearby sprinting/riding players, undead and recent attackers
create danger memory; armadillos roll, hide, peek and unroll. Their shells
reduce damage. Spiders avoid them. Adults shed scutes after 6,000–11,999
loaded ticks; brushing an adult gives another scute and costs 16 brush
durability, independently of shedding and mob drops.

Six scutes craft wolf armor. Only the owner equips an adult tamed wolf or
removes armor with shears; Binding blocks removal except in Creative.
Armor absorbs eligible hits in full, including its breaking hit, and wears
by the ceiling of the incoming damage. The owner repairs a sitting wolf's
armor eight points per scute, including scute consumption in Creative.
Dye mixing, water-cauldron washing, anvil and paired-grid repairs preserve
or clear components according to the native recipes. Equipped armor, color,
name and damage persist and replicate. The wolf wears Java's armor model
with original textures for its scutes, its dye and three stages of cracks
(v1.14 [Track 12](verification/2026-12-22-v1.14-track-12-textured-land-air.md));
item icons also show dye in inventory, the hand, drops and frames. See the
[record](verification/2026-11-04-v0.15-passive-mobs.md) for source details,
damage-type coverage and remaining navigation/presentation differences.

## Ocelots (v0.15, Java 26.3)

Implemented, unverified: jungle and bamboo-jungle ocelots spawn on grass or
leaves at sea level and above, with a two-thirds predicate independent of
brightness. The native data places them in monster spawn lists even though
their entity category is creature. Later natural pack members are kittens.
Untrusting ocelots flee players and can be scared away during fish temptation
by small movements/turns. Feeding raw cod/salmon within three blocks while
temptation runs has a one-third chance to establish global trust. It assigns
no owner or sitting command. Fish also breed ocelots and grow kittens;
offspring start untrusting. Ocelots stalk, sprint/leap at chickens and baby
land turtles, and repel creepers. Trust survives save/reload and replication;
untrusting ocelots become eligible for distance despawning only after 2,400
loaded ticks. Original spotted pelt, head and ringed tail render crouching
and sprint poses. See the [record](verification/2026-11-04-v0.15-passive-mobs.md)
for source details and remaining shared-engine/presentation differences.

## Creaking hearts, resin and eyeblossoms (v0.15)

Implemented, unverified: creaking heart axes, activity and natural states,
protector binding, watching/freezing, invulnerability, resin emission and
construction recipes use the shared simulation, placement, mining and mob
save/replication paths. Heart state and protector identity persist by dimension.
Player-built hearts also spawn non-persistent protectors. Resin clumps reuse
the multiface support, placement, waterlogging and shape paths; the masonry
family includes the standard stairs/slab and four stored wall states.

Generation 3 pale gardens grow Java's pale oak shape; one tree in ten is a
creaking tree, which holds a natural heart in its trunk when it has a log
enclosed by six others (roughly a third of them do), the survival source of
resin. Open and
closed eyeblossoms (also potted) follow the Overworld clock: random ticks
open them from tick 12600 and close them from 23401, and each change ripples
through the flowers within three blocks. Generation 3 places closed
eyeblossom patches in pale gardens. See [the source and verification record](verification/2026-11-05-v0.15-creaking.md)
for exact coverage and differences from Java 26.3.

## Allays (v0.15, Java 26.3)

Implemented, unverified: flying allays have 20 health, regenerate one point
every ten loaded ticks and do not spawn naturally or despawn by distance.
Use any item on an empty-handed allay to give one and link that actor;
empty-hand use takes it back and drops the collection slot. Drops of the
same item (and, for tipped arrows and lingering potions, the same potion;
names, wear and enchantments are ignored, as in Java) fill one stack, with
item-entity pickup delays and `mob_griefing` respected. Allays follow their liked player, retrieve nearby
items and throw collected items one at a time. Notes within sixteen blocks
select a delivery position for 600 ticks; repeat plays refresh the same
note. Wool blocks obstruct the vibration. Player and redstone notes share
the same event producer.

Generation-3 outpost allay cages hold two saved persistent residents. The
original cyan sprite has animated wings and a held-item model; voice and
action audio are synthesized. Liked/carried items, player and note memories,
pickup/duplication timers, pending vibration and dance state persist; LAN
replicates the model state. Shared actor use covers controller and CLI-agent
paths. Jukebox playback/music discs and woodland mansions do not exist;
survival dancing/duplication and mansion allays remain gaps. Sources and
remaining differences are in the [allay record](verification/2026-11-05-v0.15-allays.md).

## Voices and steps (v1.0 final F4, implemented, unverified)

Llamas and trader llamas, camels, turtles (a hatchling has its own hurt and
death cries and no call; an adult calls only on land), iron golems (no
ambient call, as in Java), snow golems, skeleton and zombie horses, donkeys,
mules, glow squid and wandering traders have their own original voices
instead of a cow's, slime's, fish's, horse's, squid's or villager's.
Iron golems, llamas, camels (`step_sand` on sand, red sand, suspicious sand
and concrete powder), silverfish and turtles (`shamble`, `shamble_baby`)
play their own footsteps every 1.67 blocks walked, as Java's
`Entity.move` does. [Record](verification/2026-11-28-v1.0-final-f4-sounds.md).
