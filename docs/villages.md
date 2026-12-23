# Villages and villagers

Village content uses append-only block states 900–968. All workstation
blocks have original procedural textures. Barrels use the saved 27-slot
chest inventory, shared by host, controller players and CLI agents.
Smokers cook food and blast furnaces smelt ores/raw metals/ancient debris
in five seconds, burning fuel twice as fast (eight items per coal).
Their inventories, progress and XP survive saves, and lit states emit 13.

Grindstones use two inputs and a result in the host/controller screens.
CLI agents use `grindstone [second-hotbar-slot]` while targeting one.
Repair combines remaining durability plus floor(5% maximum durability).
Non-curse enchantments are removed, curses and custom names survive,
uncursed enchanted books become books, and prior work resets according
to the retained curses. XP is uniformly chosen from ceil(sum/2) through
2*ceil(sum/2)-1, where sum is the removed enchantments' minimum cost.
Taking the result consumes inputs once and releases XP orbs.

Craftable: job sites, hay bales and fast furnaces. Bells are village loot /
creative only, as in Java. A shovel makes dirt paths; paths are 15/16 high
and drop dirt. Hay bales support three placement axes and multiply fall damage
by Java 26.3's 0.2f before flooring (shared player environment and landing tests).

Barrels face `getNearestLookingDirection().getOpposite()`, so placing one while
looking mostly down or up opens it upward or downward (ids 2523 and 2524,
`barrels_open_vertically_when_placed_looking_up_or_down`). While somebody
looks inside, the block is its open state (32562–32567, `world::turned_blocks`)
and its front shows the open top.

Current simplifications: lectern books, loom banners, cartography maps,
stonecutter UI and wall/ceiling grindstones (twelve attach/facing states and
rotated shapes) are not implemented. Hay-bale player and performance acceptance remain open.
Blast-furnace equipment recycling is not yet implemented.

## Java references

- [GrindstoneMenu](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/inventory/GrindstoneMenu.java)
- [AbstractFurnaceBlockEntity](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/block/entity/AbstractFurnaceBlockEntity.java)
- [Java 1.21 data](https://github.com/InventivetalentDev/minecraft-assets/tree/1.21/data/minecraft)
- [RandomSpreadStructurePlacement](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/levelgen/structure/placement/RandomSpreadStructurePlacement.java)
- [JigsawStructure](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/levelgen/structure/structures/JigsawStructure.java)
- [Villager](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/npc/Villager.java)

## Generation

`/locate village` or `/locate structure village` locates the first valid
start going outwards ([how](overworld-structures.md#how-a-search-works)). Only the Overworld generates villages: plains, desert, savanna,
taiga and the generator's snowy biome map directly to the five Java sets.
Placement uses Java's 16-block chunks, 34 spacing, 8 separation,
10387312 salt, linear spread and legacy Java random, including negative
regions. Noise remains VoxelCraft's own, so starts are not vanilla seeds.

A well/meeting point grows streets through oriented connectors, then houses
and farms; branching stops at depth 6 and 80 blocks from the centre. Piece
boxes cannot overlap. Streets follow deterministic terrain columns; rigid
houses sit at their entrances and fill foundations downward. Cliffs/water
are rejected. Each chunk paints only its portion of the cached layout,
including foundations and clearing tree canopies above pieces. Eviction
and generation order do not change layouts.

Palettes use oak/cobble, sandstone, acacia/terracotta, spruce/cobble, and
spruce/snow roofs. Houses contain beds, a job site, a lit doorway and a
chest; farms have wheat/carrot/potato rows, irrigation, hay and composters.
Generated containers register immediately; saved entries override seeded
loot, including empty looted chests. House loot follows Java 1.21 biome
weights, 3–8 rolls and item counts. Unsupported loot remains weighted
empty rolls (berries, some seeds, signs, blue ice, beetroot soup). Saddles are
registered and the existing loot resolver includes them.

The compact house/street/farm/meeting pools are original geometry inspired
by Java's jigsaw pools. They do not reproduce the full vanilla NBT template
catalogue, pool weights, processor lists, abandoned variants, decorative
pools, terrain beard blending or specialized profession chest tables.
Snow roofs still use full snow blocks; snow layers now exist (1 to 8) but the village pieces have not been changed to place them.

Baseline on Apple M5, `--bench --rd 4`: 0.228 ms/generated chunk,
0.678 ms/dense chunk for light+mesh. Overlap painting, signed placement,
all five biome sets, seeded loot, cache regeneration and saved-container
precedence have regression coverage.

After village generation, the same idle-system benchmark measured 0.210
ms/generated chunk and 0.663 ms/dense light+mesh chunk (no material
regression; this fixed benchmark volume does not intersect a village).

## Generation 3: jigsaw villages

Worlds created by v0.14 and later (`worldgen=3`) build villages with the
jigsaw assembler in [`jigsaw.rs`](../src/world/jigsaw.rs) from the
templates and pools in [`jigsaw/village.txt`](../src/world/jigsaw/village.txt).
Worlds from v0.13 and earlier keep the layout described above, so their
untouched chunks never change. Random-spread candidate positions, start biome
eligibility, loot tables and resident registration retain their existing rules.
Generation 3 may reject starts whose terrain envelope cannot fit the finite
beard; locate skips those rejected starts.

The templates are original designs (owner, 2026-11-03), drawn once and
dressed per style through roles such as `$planks`, `$log`, `$roof_stairs`
and `$path`: two town centres (a covered well and a plaza with a bell and
lamps), five street pieces (long, short, crossroad and two turns, with a
dead-end fallback), a small house (one bed), a medium house (two beds), a
farm, an animal pen and a lamp post. Houses hold a chest, a job site and
beds; each bed head is a home whose villager spawns inside.

Assembly follows Java's `JigsawPlacement` with the village settings
(start pool `town_centers`, size 6, 80 blocks from the centre):

- the start template takes a random rotation and sits with its layer 0 on
  the top block at its centre;
- connectors are expanded breadth first; each one's pool is shuffled by
  weight, with the fallback pool after it, and only the fallback at the
  last depth; an empty element stops the connector;
- a candidate fits when, at some shuffled rotation, one of its shuffled
  connectors faces back at this one with a name equal to this connector's
  target, and its box lies inside the free space (the 80-block box minus
  the pieces already placed, or the parent's interior for connectors that
  point into it);
- rigid pieces (houses, wells) line their connector up with the parent's;
  streets and their children take their height from the surface at the
  connector; streets follow every column of the ground and cross water on
  planks.

Painting is clipped to each chunk and reads only the cached layout and the
terrain columns, so chunks agree whatever order or thread generates them.
Streets and other terrain-following pieces are painted before buildings,
so a street that follows the ground through a house's box never replaces
its chest, bed or job site. Generation 3 chooses rigid-piece ground planes
from unadapted seed-only terrain over the footprint and a two-block ring.
The plane stays as close to the centre/connector height as the envelope permits;
rigid-to-rigid joins stay aligned. Admissible floors are tried nearest that
preferred height first (lower height breaks ties). A combined-density check
checks the candidate and all nearby existing rigid pieces for the 2-block
support, 3-block first-ring and 3-block adjacent-step bounds; a candidate that
cannot fit falls through the existing shuffled pool. Only a rejected start piece removes a whole start.
A finite Java-shaped `beard_thin` contribution then shapes the density before
surface rules, carvers and features. The rigid-footprint clear-above pass is
disabled; foundations fill remaining air/water as a fallback. Trees and larger
ground features use adapted heights and avoid building footprints. A whole tree
is rejected when its crown intersects terrain in beard-influenced columns, so
raised ground does not clip a crown into a half-buried remnant.

Differences from Java: the templates and pools are VoxelCraft's, so no
seed reproduces a Java village; job sites are chosen per house rather than
fixed by profession buildings; there are no abandoned or zombie variants,
no decoration pools, and no animals or cats spawned with the pens. The
placement envelope is a generation-3 departure from Java: it restricts the
unadapted ground to six blocks either side of the ground plane, can shift
terrain-parent children, and rejects steeper candidates. The density conversion
and exact-square-root kernel also differ from Java's noise router and fast
inverse square root. The [terrain investigation and round 2 record](verification/2026-11-09-structure-terrain-blending.md)
explain the scope, measurements and remaining acceptance gaps.
Placement and selection priorities are all 0 and the start box isn't grown
by Java's "expansion hack".

![A generation 3 taiga village from above](images/v0.14-village-taiga.jpg)

![A generation 3 desert village](images/v0.14-village-desert.jpg)

## Generation 4: Java's catalogue

Generation 4 worlds (v0.15) build villages from Java 26.3's own pools:
every pool, weight, processor list, connector and resident of
`village_plains`, `_desert`, `_savanna`, `_snowy` and `_taiga`, with an
original template for each of the 478 template locations those pools
name, drawn by `src/world/village/catalogue.rs` from the facts in
`src/world/jigsaw/village_v4.txt`. Every style has a building for each of
the 13 professions with its job site fixed in place, meeting points with
bells, farms, animal pens and stables with Java's animals, lamps and
decorations. Residents come from Java's spawn pieces (villagers, cats,
iron golems, farm animals, horses, camels), not from beds; each spawns
once. About one village in fifty is abandoned: Java's zombie town centres,
whose pools and processors leave zombie villagers, cobwebs and no doors or
torches. Generation 3's templates below stay as they are for generation 3
worlds. See the [Track G record](verification/2026-11-18-v0.15-catalogues.md).

## Generation 7: Java's terrain adaptation

Generation 7 worlds (v1.0) place villages, pillager outposts and
abandoned camps the way Java 26.3's `JigsawPlacement` does, with no
generation 3 envelope ([v1.0 final F5 record](verification/2026-11-28-v1.0-final-f5-structures.md)).
The start's floor is projected to the `WORLD_SURFACE_WG` heightmap at the
centre of its box; a rigid piece joined to a terrain-matching piece (a
house off a street) stands at the heightmap at the street's connector
(`getFirstFreeHeight`), whichever way the connector faces; rigid-to-rigid
joins keep their parent's plane. Nothing is dropped for steep ground:
only the free-space checks reject a piece, and the `beard_thin` density
contribution then raises or cuts the ground round each rigid piece and
junction. The fallback foundation under rigid pieces is gone, as Java has
none, so on a slope steeper than the beard's 12-block kernel a house
overhangs or sinks into the hill as Java's does. Generations 3 to 6 keep
the envelope and foundations below.

Since the second gap round's R8
([record](verification/2026-11-29-v1.0-r2-r8-structures.md)), generation
7 villages also take Java 26.3's furnishings: each style's door wood (oak
in plains, jungle in the desert, acacia in the savanna, spruce in the
taiga and snowy villages), each template's bed colours (white and yellow
plains beds, cyan, green and lime desert beds, orange and red savanna beds, blue,
red and white snowy beds, blue and purple taiga beds), and the taiga
armorer house's two armor stands, one with an iron helmet and one with an
iron chestplate. Generations 4 to 6 keep oak doors, red beds and no stands.

## Residents and trading

Each generated house registers one resident and a permanent birth receipt.
Receipts are saved even if the villager dies, so regenerating an unmodified
chunk cannot duplicate it. One in five procedural residents starts as a baby;
babies grow over 24000 loaded simulation ticks (20 minutes), claim beds, and
wait until adulthood to claim jobs. Villagers have Java's 20 health, 0 kill XP,
crossed arms, noses, profession aprons, farmer hats and original nasal voices.

Adults claim the nearest unclaimed loaded job site within 48 blocks. Twelve
job-site professions are supported: farmer, fisherman, shepherd, fletcher,
librarian, cartographer, cleric, armorer, weaponsmith, toolsmith, butcher and
mason. Breaking a job site releases it. Untraded villagers become unemployed;
a villager with trade XP retains its profession and seeks a matching site.
Beds of every supported colour are claimed exclusively among villagers.
Sensors run once a second without allocating. The day follows Java 26.3's
`villager_schedule` timeline: adults idle from tick 10, work from 2000, meet
at their bell from 9000 (each bell takes 32 villagers, claimed within 48
blocks), idle from 11000 and rest from 12000; babies play from 3000 to 6000
and from 10000. Residents walk toward work, the bell or home, open wooden
doors, sleep near their beds, and flee zombies, husks, drowned and zombie
villagers within eight blocks, vexes within 8, vindicators and zoglins
within 10, evokers, illusioners and ravagers within 12 and pillagers within 15. Sleeping villagers lie down, and get up beside their beds. Unloaded or distant residents freeze
and remain saved; their POIs leave the loaded index when chunks unload.

Right-click a villager to see prices, stock, rank and level progress. Controller
LT opens its own Trading tab; A/X/Y on an offer completes one trade into that
player's inventory. CLI `trade` inspects the targeted merchant in the response's
`state.merchant`, and `trade 1` through `trade 10` buy its numbered offers.
The host console also accepts `/trade [1..10]`. Payments (including librarian
books) and result capacity are checked atomically. Insufficient payment, full
inventory, dead/baby/sleeping villagers, and depleted stock consume nothing.
Opening a screen holds that merchant still; leaving reach closes it.
`--open-trading` opens the targeted merchant after job acquisition for captures,
including a virtual `--pad-player play` screen.

Trades are Java 26.3's default data (`villager_trade`, drawn through each
level's `trade_set`), checked against `tests/fixtures/java/26.3/villagers.json`;
the [Track H record](verification/2026-11-18-v0.15-villagers.md) describes
them. Each level draws two distinct offers (three for the master librarian),
skipping entries for another villager type and entries naming items the
game lacks. Novice/Apprentice/Journeyman/Expert/Master thresholds are
0/10/70/150/250 XP. Enchanted gear and librarian books use Java enchantment
levels and price rules; treasure books cost double. Successful trades
release 3–6 player XP, plus 5 on a promotion, which in 26.3 is immediate and
grants Regeneration for 200 ticks. Prices add demand and then the
reputation discount, clamped once. While working, a villager within 1.73
blocks of its job site restocks up to twice a day, 2400 ticks apart; a new
day first applies the demand updates of the restocks it missed. Offers, enchantments, demand, stock, rank,
XP, bed/job claims, age, identity and restock counters survive dimension saves.
Older saves without the additive `villagers` property remain valid.

Villagers that reach their bed snap onto the head half, face along it and lie with the
head on the pillow (Java's sleeping pose: feet slid back `eyeHeight - 0.1`; the lying-down
animation is not interpolated, and the render is covered by a pose test, not a screenshot).
Villager-opened doors close again one second after no villager is within 1.6 blocks.
A player who uses a bed a villager is asleep in turns it out: it stands up beside
the bed and stays up for 100 ticks, and the player has to use the bed again to lie
down (v1.14 Track 4; that time is saved as `woken`).

Simplifications: procedural house templates/resident ages rather than vanilla
NBT assets; residents walk Java ground paths to their walk targets and open
the doors on them (see the [navigation record](verification/2026-10-14-mob-navigation.md)),
but the full villager brain is not ported. Trade selection uses each villager's
own seed rather than Java's world-wide random sequences, and entries naming
items the game lacks are redrawn. The leatherworker has no cauldron job site
yet. Raids remain
a gap; farmers on shift walk to ripe wheat, carrot or potato crops within five blocks of their
composter and cut and replant them (Java `HarvestFarmland`, gated by mobGriefing; replanting
is free instead of using seeds from the villager's inventory, and they do not compost or
use bone meal); round 2 implements breeding, gossip, reputation, golems, zombie
villagers and wandering traders below. Profession
aprons share an original base model across biomes; level badges are in the UI.

Additional Java references:
- [Normal trade tables and constructors](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/npc/VillagerTrades.java)
- [Villager schedules](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/schedule/Schedule.java)
- [POI acquisition](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/ai/behavior/AcquirePoi.java)
- [Merchant stock and demand](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/item/trading/MerchantOffer.java)

## Round 2 review: golems and zombie villagers

Player builds require a carved pumpkin or jack o'lantern placed last, two
snow blocks or the four-block iron T, including the iron pattern's empty
corners. Golems persist across unloading/saves. Iron golems have 100 health,
random 7.5–21.5 monster damage, player difficulty scaling, upward knockback,
crack stages and 25-health ingot repairs. Player-built golems never attack
players; other golems retaliate. They target nearby hostiles except creepers.
Creepers do not flee golems in Java. Snow golems throw snowballs that leave
their source correctly and do not award player-kill loot/XP; they suffer water
and heat damage, and leave a trail of snow layers under `mob_griefing`.

Village summoning requires sleep in the last 24000 ticks, no recently
detected golem, and three such villagers in the asking villager's box grown
by 10 blocks when it panics (checked every 100 ticks) or five when it has
just gossiped, plus a supported unobstructed spawn position. Each resident
remembers detecting a golem for 30 seconds; the memory survives saves and
distant villages summon independently. Remaining simplifications: a
spherical golem sensor rather than the complete Java brain memory/sensor
scheduling. Snow golem melting now follows Java 26.3's biome environment attribute: deserts,
all badlands and savanna variants, plus the Nether dimension. Cave biomes override
the surface biome. The extracted `mob_integrations.json` fixture and damage tests
cover the heat locations. Since v1.14 a golem that melts is hurt every tick as
in Java, which its hurt cooldown lets through every tenth tick, so it lasts a
second and a half ([record](verification/2026-12-22-v1.14-track-5-small-mob-rules.md)).

Zombies/husks/drowned attack villagers. Fatal attacks infect on Normal (50%)
and Hard (100%); Easy/Peaceful never infect. Natural zombies everywhere have
a 5% zombie-villager roll. Weakness plus a regular golden apple starts a
3600–6000-tick cure, removes Weakness and keeps the zombie persistent. Trades,
profession, XP, age, armor, weakness/conversion timers and golem health/build
state survive saves. Baby zombies remain babies until curing, then grow as
villagers. Conversion grants Strength I for its whole length (since v0.15
Track H; the cured villager then has Nausea for 200 ticks), and the Java one-percent special-block scan
accelerates curing with up to fourteen nearby beds/iron bars. Fractional ticks
survive saves. Natural armor is discarded at completion; picked-up equipment
and binding-curse handling await support for equipped item stacks. Cures
grant per-player gossip discounts, described below. Summoning and combat use reused spatial buckets rather
than per-mob full entity scans; collision broad phase shares that index.

## Breeding

Residents pick up dropped bread, carrots, potatoes and beetroot into eight
persistent slots. Bread is worth four food points, the vegetables one; both
parents need twelve. Awake, safe adults approach each other and court for
275–324 ticks with hearts. A free bed within 48 blocks and two empty blocks
above its head is required. Parents consume twelve points, receive a 6000-tick
cooldown on success, and the child claims the bed at age -24000. Babies grow
in loaded simulation time; food and parent cooldowns survive saves. Failed
bed checks produce angry particles. Beetroot is available as a food item;
beetroot crops and farmer harvesting are not implemented yet. Food pickup
obeys mobGriefing. Residents share excess stacks using Java's above-32 half
stack / above-24 excess rule, directly into a nearby hungry resident's
inventory instead of throwing an item entity.
Residents walk Java ground paths; a complete Java path-reachability test for
claiming beds is still absent.

## Composters

Composters have saved block levels 0–8 (filled states 961–968). Eligible
items use Java's 30/50/65/85/100 percent chances; the first level always
succeeds. One input is consumed even on a failed roll. Level 7 waits twenty
ticks before becoming ready (8), then use releases one bone meal and resets
it. Readiness ticks survive saves and unloaded chunks wait to process them.
The hollow collision/render shape fills with compost, with original compost
and ready textures in the village band. Comparators read the level directly.
Top hoppers insert compostables; bottom hoppers extract ready bone meal;
side insertion/extraction fails. All filled states remain farmer job sites.
Desktop, controller and CLI players share the composter action. Recipes and
workstation acquisition retain their existing Java behavior.

## Bells

Use rings a bell, as does a rising redstone edge; held power does not repeat.
An original metallic chime plays, and villagers within 32 blocks interrupt
work/trading and walk to their claimed beds to hide for fifteen seconds.
Hiding time survives saves. Bells are meeting POIs for trader spawning.
Raid detection/glow is deferred with raids, and the fixed bell geometry does
not yet swing. The existing floor-mounted model/orientation is retained.

## Zombie sieges

One Overworld night in ten, rolled at midnight (tick 18000), a siege is due
(`VillageSiege`, v1.14 Track 4, [record](verification/2026-12-22-v1.14-track-4-nights.md)).
It waits until a player who isn't a spectator stands in a village, picks a
spot 32 blocks from them, and tries for a zombie round it every third tick,
20 times. A zombie needs village ground that is dark enough, so a lit
village meets fewer. There are no sieges in biomes tagged
`#without_zombie_sieges` (mushroom fields), in Peaceful, or with
`spawn_mobs` or `spawn_monsters` off, and daylight ends one. As in Java,
none of it is saved: a world closed during the night forgets the siege.

## Wandering traders

Overworld traders attempt every 24000 ticks with Java's `nextInt(100) <= chance`
roll (26/51/76 percent) and a further one-in-ten roll, resetting to 25 on
success or when no player is alive. Attempts choose a living player and prefer a bell within 48 blocks;
ten candidate ground locations within 48 blocks need clear spawn space.
Two trader llamas attempt nearby spawns, follow their merchant through a
reused ID index, and share its despawn lifetime until somebody keeps them. Trader event spawning is
independent of difficulty, gated by doMobSpawning and doTraderSpawning.

Traders offer Java 26.3's two `buying`, two `uncommon` and five `common`
offers, each set drawn without duplicates, with exact quantities, prices and
stock caps, no leveling or restocking, through
the shared merchant UI/controller/CLI transaction. They disappear after
48000 loaded ticks (paused while trading), drink for 32 ticks to become
invisible when it is dark (Invisibility lasts 3600 ticks, after which they drink
again), and drink milk to reappear by day (Java `UseItemGoal`; the finish sounds are
procedural stand-ins). Offers, remaining
lifetime, destination, potion state, llama links and attempt progression
survive saves. Models and robes are original procedural geometry.

Remaining simplifications: entries naming absent items are redrawn, shared resident
navigation, merchant-linked trader llamas now render the existing procedural lead rope
(including after save/reload and through mob replicas); physical merchant-lead
breaking remains simplified. No held potion/milk model is drawn. Since v1.14 a
trader llama is a llama ([boats and riding](mounts.md#llamas-and-camels),
[record](verification/2026-12-22-v1.14-track-5-small-mob-rules.md)): it can be taken from its merchant, tamed and
kept.
Java 26.3's only excluded trader biome is `the_void` (`without_wandering_trader_spawns`),
which cannot generate here, so no exclusion is needed. A trader
can remain frozen in a loaded chunk beyond the common 128-block activation
radius, as other persistent village entities currently do.

## Reputation

Gossip is stored per player with Java's five weighted types and caps
(`GossipContainer`). Curing records the initiating player, grants
major-positive 20 and minor-positive 25 (125 initial reputation, 100 after
the temporary bonus decays), and repeat cures do not stack. Successful
trades add trading gossip; melee harm and nearby witnessed kills add
negative gossip. Gossip decays once 24000 ticks after the last decay, and a
villager within √5 blocks of another hears up to ten weighted picks of its
gossip when neither has gossiped in 1200 ticks; permanent cure gossip never
transfers. Host, controller and CLI prices/payments use the same player's
reputation, and gossip/cure identity survive saves. Older single-number
reputation migrates as a host-only legacy discount. Arrow and splash-potion damage from a player adds the same
hurt/kill gossip as melee (Java `VILLAGER_HURT`/`VILLAGER_KILLED`). A wild iron golem
targets a player within its `inflate(10, 8, 10)` box whom a villager in that box rates
at -100 or worse (`DefendVillageTargetGoal`); player-built golems still never do.
Gossip sensors keep the retained spherical radii.

Round 2 Java references:
- [Breeding behavior](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/ai/behavior/VillagerMakeLove.java)
- [Food sharing](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/ai/behavior/TradeWithVillager.java)
- [Zombie conversion](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/monster/ZombieVillager.java)
- [Trader event spawner](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/npc/WanderingTraderSpawner.java)
- [Trader potion and despawn behavior](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/npc/WanderingTrader.java)
- [Trader llama lifetime](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/entity/animal/horse/TraderLlama.java)
- [Composter probabilities and hopper containers](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/block/ComposterBlock.java)
- [Bell behavior](https://raw.githubusercontent.com/mahtomedi/minecraft/main/src/main/java/net/minecraft/world/level/block/entity/BellBlockEntity.java)
