# Overworld structures (v0.6)

The generator now builds desert pyramids, jungle temples, swamp huts,
igloos, pillager outposts, shipwrecks, ocean ruins and ocean monuments.
Existing villages, monster rooms, mineshafts and strongholds remain in
place. Structures use original layouts with Minecraft's recognizable
materials and major rooms; these are not copies of Mojang's templates.

## Stronghold doors

Java's `randomSmallDoor` draws `nextInt(5)`: 0-1 an opening, 2 a wooden door,
3 iron-bar grates and 4 an iron door with a stone button on each side. The
draw sequence is unchanged, so layouts are identical; entry value 4 and the
prison hall's two cells now place iron doors (`StrongholdPieces`
`generateSmallDoor` and `PrisonHall`). `placeBlock` does not rotate block
states, so the door buttons face world north and south whatever the piece's
orientation and may float, as in Java. Covered by
`entry_doors_include_iron_doors_with_buttons`.

## Generation 7 (v1.0 final F5)

New worlds since the v1.0 final structure track (generation 7) follow
four more Java 26.3 rules, checked against the 26.3 server jar
([record](verification/2026-11-28-v1.0-final-f5-structures.md)):

- **Mineshaft chest minecarts.** Where a corridor rolls a chest
  (`MineShaftCorridor.createChest`, one in a hundred at each support's two
  sides), it lays a rail of a random axis (north-south or east-west) and
  a chest minecart spawns on it, filled from `abandoned_mineshaft`. The
  cart is an ordinary saved entity; its cell joins the saved generation
  receipts, so it never spawns twice. Earlier generations keep plain
  chests. The cart's contents are rolled when it spawns rather than when
  it is first opened.
- **Stronghold biome search.** Each of the 128 ring positions moves, as
  `ChunkGeneratorStructureState.generateRingPositions` does, to a random
  `#stronghold_biased_to` biome (sampled at y 0) in the 57 × 57 quart
  square round its chunk's centre (112 blocks), drawn by the position's
  own `random.fork()`; it stays where no cell matches. VoxelCraft's biomes
  are its own (FE-01), so the moved chunks differ from Java's for the same
  seed. Each search runs when its stronghold is first needed. Eyes of
  ender and `/locate` lead to the moved start.
- **Dry deep dark.** Java's overworld `aquifers.exclusion` (erosion below
  -0.225 at a depth parameter above 0.9) keeps aquifer cells round the
  deep dark dry, so no cave water pours into an ancient city there; the
  lava sea below y -54 is unchanged.
- **Surface jigsaws on steep ground.** Villages, outposts and camps use
  Java's projection and `beard_thin` alone, without dropping pieces (see
  [villages](villages.md#generation-7-javas-terrain-adaptation)).

### Second gap round R8 (generation 7)

The same generation follows more of Java 26.3
([record](verification/2026-11-29-v1.0-r2-r8-structures.md)):

- **Desert pyramids, jungle temples, swamp huts and igloos** start at their
  start chunk's corner, check the biome at the chunk's middle block and
  surface height (pyramids and temples also need their four corners at sea
  level or above), turn by Java's draws, and stand on Java's heights.
  Desert pyramids (with the 26.3 cellar) and swamp huts are ports of
  Java's pieces; the jungle temple gains its chiseled stone bricks. Their
  mossy stone, chest and dispenser loot seeds come from each chunk's
  decoration random, as Java's. A hut's witch and cat share their cell.
- **Ocean ruins** pick warm or cold by the biome at the sea floor's height,
  draw their chest seeds from the decoration random, and spawn the 26.3
  templates' drowned counts, once per chunk a piece crosses.
- **Monuments** read the terrain with its caves (legs reach into a cave
  below), keep iceberg ice in their water box, and get seagrass and kelp on
  their roofs, as Java's vegetation grows after structures.
- **Conduits** remember their target across a reload.

## Placement and generation

Placement uses Java's 48-bit random source, region seeding constants,
16-block placement chunks, salts, spacing and separation. Monuments use
triangular spread. Outposts use the separate legacy one-in-five frequency
roll and exclude potential village placement chunks within ten chunks.
The engine still stores and meshes 32-block chunks.

Every placement first asks `Generator::allows` for its structure set, by
Java's name. In a world made with Generate Structures off, and for the sets a
flat world leaves out, nothing is built, `/locate` and maps find nothing and
eyes of ender don't fly
([v1.14](verification/2026-12-22-v1.14-track-0-world-options.md)). Dolphins
lead nowhere, cartographers sell no maps to one, and the mobs structures have
of their own don't spawn. What Java counts as a feature of a biome stays:
dungeons, fossils, desert wells and geodes
([record](verification/2026-12-22-v1.14-track-16-structures-bonus-chest-debug-locate.md)).

In a [Superflat world](overworld-terrain.md#superflat-worlds) the starts are
Java's too: stronghold rings are drawn from seed 0, and a structure of the
settings' list comes only where the world's biome is one of its own. All of
them stand on the layers. Mineshafts and strongholds never go under y = 2
there, because the generator's lowest height is 0. In land thinner than that,
as in the Overworld and Desert presets, a stronghold hangs over the grass as
the parts Java sets in air (doors, stairs, the portal room), and a mineshaft
leaves nothing at all
([v1.14](verification/2026-12-22-v1.14-track-14-superflat.md)).

A Single Biome world has no set that has nothing to build in its biome, as in
Java: a desert has villages, pyramids, outposts and strongholds, and no
monuments. Its villages and outposts start over the sea as well, on the
water's surface. A world of a Nether biome has fortresses, bastions and
ruined portals in its Overworld, a soul sand valley fossils too, and one of
End highlands or midlands has End cities
([types](overworld-terrain.md#world-types-v114)). All of this goes for a
Superflat world of such a biome as well.

| Structure | Spacing / separation (Java chunks) | Salt | Biomes |
|---|---:|---:|---|
| Desert pyramid | 32 / 8 | 14357617 | Desert |
| Jungle temple | 32 / 8 | 14357619 | Jungle, bamboo jungle |
| Swamp hut | 32 / 8 | 14357620 | Swamp |
| Igloo | 32 / 8 | 14357618 | Snowy plains, snowy taiga, snowy slopes |
| Pillager outpost | 32 / 8 | 165745296 | Plains, desert, savanna, taiga, snowy plains and mountain biomes |
| Shipwreck | 24 / 4 | 165745295 | Oceans and beaches |
| Ocean ruin | 20 / 8 | 14357621 | Oceans; sandstone in warm seas, stone brick in cold seas |
| Ocean monument | 32 / 5 | 10387313 | Deep ocean, with a surrounding ocean/river biome check |

Each layout is built deterministically, rotated, sorted by height and
cached. Generation paints only the blocks inside the requested chunk.
Discovery bounds cover all rotations, including the long shipwreck hull.
A bounded cache evicts one entry at capacity; parallel fills recheck for
an existing entry before eviction. Clearing the cache produces identical
blocks and loot seeds. There are no new block or item IDs in this feature.

Biome selection, terrain alignment and layouts belong to VoxelCraft's
terrain generator, so a seed does not produce Minecraft's complete world.

## Exploration and loot

`/locate structure` accepts `desert_pyramid`, `jungle_pyramid`, `swamp_hut`,
`igloo`, `pillager_outpost`, `shipwreck`, `ocean_ruin` and `monument`.
Aliases include `jungle_temple`, `witch_hut`, `outpost` and `ocean_monument`;
the `minecraft:` prefix is accepted. Console completion lists the main
names.

### How a search works

Everything that looks for a structure shares one search
(`world::structure_search`, Java's `ChunkGenerator.findNearestMapStructure`):
`/locate structure`, eyes of ender, dolphins, treasure and explorer maps in
chests and the cartographer's. Since v1.14
([record](verification/2026-12-22-v1.14-track-16-structures-bonus-chest-debug-locate.md))
it goes outwards from the asker's own placement region, ring by ring, and
stops at the first ring that has one of what is wanted. It looks at 100 rings
for commands, eyes and trades, and at 50 for chests and dolphins. On a ring it
takes the first start in Java's order, the lowest x first and then the lowest
z. Several structures looked for at once are compared on each ring, and the
nearer wins. So **the answer is the one Java gives, not always the
nearest there is**: the next region can hold one that is closer. Strongholds
are the exception, as in Java: all 128 are compared. The place named is the
corner of the start's chunk (the chest's cell for buried treasure).

A search asks each region only where its start would be and whether one
begins there. Of the structures, only ruined portals and Nether fossils have to
be laid out to know, and villages of the wanted kind in worlds older than
generation 7. A search that can't succeed (another dimension, a set that is
off, no biome for it) ends at once.

Kinds of one structure have names of their own: `village_plains` and the other
four villages, `ocean_ruin_warm` and `ocean_ruin_cold`, `mineshaft_mesa`, and
`abandoned_camp_<biome>`. `village`, `ocean_ruin`, `abandoned_camp` and
`ruined_portal` are any of theirs.

Pyramids contain four treasure chests and a pressure-plate TNT trap.
Jungle temples are a port of Java's `JungleTemplePiece` (bytecode-read from the
pinned server): a 12×10×15 piece on a 12×5×15 block of cobblestone that is
mossy 60% of the time, anchored at the start chunk's corner in a random
orientation with Java's piece frame (`getWorldX/Z`, mirror and rotation per
orientation). Inside are the stair-fed basement with the main chest behind
the first of two tripwire arrow traps, and a lever and sticky piston puzzle
(three levers, three pistons, a repeater and wire) guarding the hidden chest;
chests face as `StructurePiece.reorient` chooses. Differences: its three
chiseled stone bricks are stone bricks (the block does not exist yet), the
average ground height is taken over the whole footprint (Java averages only
the chunk being generated), and the puzzle's redstone is the engine's, so it
has not been played through.
Igloos have a bed, crafting table and furnace; half have a basement with
an accessible ladder, brewing stand and a chest containing a golden apple.
The basement shaft follows Java's `IglooPieces.addPieces` (bytecode-checked):
half of igloos get `nextInt(8) + 4` three-block pieces, so the laboratory floor is
12 to 33 blocks under the igloo floor. This changes the basement depth of
existing seeds (7 in 8 basement igloos lie deeper than before); surface layout
and non-basement igloos are unchanged.
Outposts have a climbable lookout tower and a loot chest. Shipwrecks have
supply, treasure and map-room chests; ruins have small and large chest
variants. Monuments contain flooded halls, two wings, a central tower,
sea lanterns, optional sponge rooms and an eight-block gold core.

Structure chests roll the Java 26.3 loot tables in
`src/world/loot_tables.json`, extracted from the Java data by
`tools/extract_java_structure_loot.py`. Separate pools stay separate.
26.3 differs from 1.21.5: desert pyramids drop leather and copper horse armor
instead of saddles, ocean ruins and the jungle temple/shipwreck tables gained
the copper/spear/nautilus entries, and shipwrecks and ruins roll an extra
nautilus-armor pool. The jungle temple book is a 30-level enchant, not a random
single enchantment; outpost goat horns are one of the four regular horns
(ponder, sing, seek, feel).
Entries whose item does not exist yet keep their original weight as an empty
result: buried treasure and plain maps, trim templates, copper horse armor,
nautilus armor, spears, experience bottles and suspicious stew. The
enchanted golden apple is registered and awarded.
Heart of the sea belongs in buried treasure and is not substituted into
shipwreck loot. The shared loot helper uses VoxelCraft's seeded layout RNG
and enchantment selection, rather than Java's exact loot random sequences
and inventory stack splitting.

Igloo furnaces and brewing stands register their functional state on
chunk load and preserve saved inventories. Generated dispensers keep their
one or two arrow stacks in the nine usable slots. Chest/dispenser inventories register when their chunk
loads; saved contents take precedence so emptying a container remains
permanent through regeneration. Normal storage, UI, agents and gamepads
use the existing container paths.

## Residents

Huts generate a persistent witch and black cat. Basement igloos generate a
villager and zombie villager in separate cages, plus a splash potion of
weakness in their brewing stand. Outposts generate crossbow pillagers and
continue spawning replacements inside their bounds when mob spawning is
on. Huts likewise support replacement witches.

Monuments generate exactly three persistent elder guardians, one in each
wing and one in the central tower. Ordinary guardians spawn naturally in
loaded monument water. Elders use charged beams and apply Mining Fatigue
III within 50 blocks; player kills drop one wet sponge. Population markers
are saved per dimension, so returning to a cleared structure or reloading
its chunks does not regenerate its initial residents. Peaceful suppresses
hostile residents while retaining cats and villagers.

See [aquatic mobs](aquatic-mobs.md) for swimming, buckets and combat.

## Remaining parity work

- Outpost ancillary pieces, generated golems/allays, patrols and raids.
- Igloo bed orientation rendering: beds carry no facing state in the block ID,
  so every bed draws the same way; rotated igloos keep the pair's geometry only.
- Shipwreck template variants, all floor orientations, buried treasure
  and exploration maps; `ocean_ruin` currently combines warm/cold variants.
- Ocean ruin clusters; exact monument room graphs and
  block-for-block Java structure templates.

## References

- [Java 1.21.5 structure set data extracted from the game](https://mcasset.cloud/1.21.5/data/minecraft/worldgen/structure_set/_all.json).
- [Java 1.21.5 chest loot data extracted from the game](https://github.com/misode/mcmeta/tree/1.21.5-data/data/minecraft/loot_table/chests).
- [Placement/frequency reference implementation](https://github.com/misode/deepslate/blob/main/src/worldgen/structure/StructurePlacement.ts).
