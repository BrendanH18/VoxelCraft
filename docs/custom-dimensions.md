# Custom dimensions

In the 1.15 build, a [data pack](gameplay.md#resource-and-data-packs)
or a [mod](mods.md#its-data) can add levels to a world. You keep your
inventory when you travel between them. They share the world's seed and
game rules. Each level has its own terrain, entities, border, forced
chunks and save folder.

Use VoxelCraft's built-in terrain generators and biomes. Packs can mix
them and set the rules, sky and sounds for each level. A pack selection
that adds levels and defines its own noise, features or biomes will
fail to load. See [limits and recovery](#limits-and-recovery).

## Try the blue workshop

1. Copy the [workshop folder](../examples/datapacks/workshop) into
   `saves/<world>/datapacks/` while the world is closed. You should see
   `datapacks/workshop/pack.mcmeta`. A `workshop.zip` in the same
   `datapacks` folder works too, with `pack.mcmeta` at the root of the
   archive. Install one copy.
2. Open the world with commands enabled. For an existing world the
   experimental settings screen offers **Create Backup and Load**.
   Keep a backup before changing packs.
3. In chat run `/function workshop:visit`. You arrive on a blue floor at
   Y 64. Place something you can recognise, then save and reopen the world.
4. Run `/dimension overworld` on the host to return. Run the function
   again to visit the same room.

The workshop also contains two optional builds. Try the
[crystal switch](map-making.md#labels-and-clickable-objects) for a
light you operate by clicking a floating item, or
[copy a lantern](map-making.md#copy-a-lantern) with a structure block.

The [function](../examples/datapacks/workshop/data/workshop/function/visit.mcfunction)
uses a command you can also enter directly. It moves just the player who
ran it.

```text
/execute in workshop:rooms/blue_floor run tp @s 0.5 64 0.5
```

On a server console, replace `@s` with a player name. To prepare the room
before anyone arrives, run these commands. They affect only the workshop.

```text
/execute in workshop:rooms/blue_floor run worldborder set 1024
/execute in workshop:rooms/blue_floor run forceload add 0 0
```

The first command opens the level without generating its terrain. The
second [keeps the land](map-making.md#keep-land-loaded) at the origin
loaded. It is there when the command returns, so the next command can
already read or edit its blocks. Use `forceload remove 0 0` in the same
level when you no longer need it.

The desktop also accepts `--dimension workshop:rooms/blue_floor` with
`--world <name>`. To specify the position and view at launch, add
`--pose 0.5,64,0.5,0,0`. An unknown dimension stops the launch before
`--new` can replace any saved terrain.

## Package both examples

You can use the example folders directly. To share them as ZIPs, run
this command from a source checkout with Python 3.9 or later.

```sh
python3 tools/save_fixtures/cycle_levels.py --archives-only
```

It writes `workshop.zip` and `high_meadow.zip` to `target/level-examples/`
and checks each file against its source. The workshop goes in the
world's `datapacks/` folder. High Meadow goes in the game's `mods/`
folder. Leave the archives zipped and remove duplicate folder copies
from those locations before opening the world.

## Make another level

The path under `data/<namespace>/dimension/` supplies the level's name.
The [workshop file](../examples/datapacks/workshop/data/workshop/dimension/rooms/blue_floor.json)
is `data/workshop/dimension/rooms/blue_floor.json`, so its name is
`workshop:rooms/blue_floor`. Use lowercase letters, digits, underscores,
dots and hyphens. A slash can separate parts of the path. Save filenames,
device names, empty parts, trailing dots and parent directory references
are reserved. Both `workshop:rooms` and `workshop:rooms/blue_floor` can
exist in the same world.

The [High Meadow mod](../examples/mods/high_meadow) adds two levels
using data files alone. Put its folder or `high_meadow.zip` in the
[`mods` folder](modding.md#where-things-are) with `mod.json` at the
root of the folder or archive. Restart the game and open a world.
Its first level is `high_meadow:meadow`.
This is the whole [definition](../examples/mods/high_meadow/data/high_meadow/dimension/meadow.json).

```json
{
  "type": "minecraft:overworld",
  "generator": {
    "type": "minecraft:noise",
    "settings": "minecraft:overworld",
    "biome_source": {
      "type": "minecraft:fixed",
      "biome": "minecraft:meadow"
    }
  }
}
```

To alternate two Nether forests in 64-block squares, use this definition
for a second level. With a checkerboard, scale 0 gives 16-block squares
and each increment doubles the width up to the limits of the coordinate
system. The order of the biomes matters. Repeated entries repeat in the
pattern too.

```json
{
  "type": "minecraft:the_nether",
  "generator": {
    "type": "minecraft:noise",
    "settings": "minecraft:nether",
    "biome_source": {
      "type": "minecraft:checkerboard",
      "scale": 2,
      "biomes": ["minecraft:crimson_forest", "minecraft:warped_forest"]
    }
  }
}
```

The other way to mix biomes is `minecraft:multi_noise`. Choose a built-in
preset matching the terrain or give it a list of biomes with climate
parameters. Lists must use the terrain's biome family. The End also has
the `minecraft:the_end` source. See the [source and terrain compatibility
table](verification/2026-12-24-v1.15-dimension-generators.md#what-a-definition-can-select)
for details. VoxelCraft uses its own Overworld climate and terrain.

The generator makes the land. The type controls the environment. A
second Overworld-shaped level has its own identity, so it gets neither
the original Overworld's saved buildings nor its special wandering
trader, patrol and phantom spawners. A compass pointing to a lodestone
checks the exact level as well as its coordinates.

| Generator | Suitable built-in type | Vertical range |
| --- | --- | --- |
| Overworld noise, flat or debug | `minecraft:overworld` or `minecraft:overworld_caves` | −64 through 319 |
| Nether noise | `minecraft:the_nether` | 0 through 255 |
| End noise | `minecraft:the_end` | 0 through 255 |

You can also put a type object in `type`, or name a file under
`data/<namespace>/dimension_type/`. The type must match the generator's
vertical range. Only End terrain supports a dragon fight. A type's
`coordinate_scale` changes the horizontal coordinates used by
`execute in` and Nether portals. Explicit coordinates in `tp` still
mean exactly what you typed.

Ordinary Nether portals light in the Overworld and the Nether. An active
portal placed by a command in a custom level leads to the Nether. An End
portal there leads to the built-in End. Use a function or a command block
to make a return trip to your level.

## Build a moonlit observatory

High Meadow's [second level](../examples/mods/high_meadow/data/high_meadow/dimension/observatory.json)
pairs a flat floor with a [type called moonrise](../examples/mods/high_meadow/data/high_meadow/dimension_type/moonrise.json).
A bed sets your spawn there. Trying to sleep displays the message
“The moon stays still here.” The type sets the moon's angle and phase
and leaves the day and moon timelines off, so the view stays aligned
while time passes in other levels.

1. Run `/function high_meadow:visit`. Wait until the dark prismarine
   floor appears.
2. Run `/function high_meadow:build`. A ring of copper and sea lanterns
   frames the moon. The [building commands](../examples/mods/high_meadow/data/high_meadow/function/build.mcfunction)
   use `execute if dimension` to keep the work in the observatory and
   `keep` to fill only empty spaces. The ring fits in one chunk.
3. Walk through the ring, or run the [visit function](../examples/mods/high_meadow/data/high_meadow/function/visit.mcfunction)
   again to return to the viewing spot.

## Visit both levels in split screen

Install the Workshop pack and High Meadow mod together. With commands
enabled, run `/function workshop:visit`, wait for the blue floor, then
run `/function workshop:lens`. A second player can join with **Start**
on a controller. Use the [profile name](agents.md#split-screen-views)
shown when they join in place of `Player2` if it differs.

From the keyboard, run
`/execute as Player2 run function high_meadow:visit`. When the other
player sees the dark prismarine floor, run
`/execute as Player2 at @s run function high_meadow:build`.
The `as` selects who travels. The `at @s` also puts the building commands
in that player's level.

Click the floating crystal above the copper block. A star lights up the
Workshop while the second player looks through the copper ring. Save
and reopen the world. Join again with the same controller to return to
the two rooms. If the game can't identify a controller, it picks the
first free profile. You can check the name on joining.

To meet up in the workshop, run
`/execute as Player2 run function workshop:visit`. The second player
arrives on the blue floor with their own inventory.

## Limits and recovery

- The game can open up to 16 custom levels. A fully qualified level name
  can be up to 192 bytes. The combined definitions, including expanded
  dimension types, must fit in 60,000 bytes.
- Packs can select VoxelCraft's terrain and biomes. The game rejects
  custom noise, biome and feature definitions in a selection that adds
  dimensions. It also rejects replacements of the built-in dimensions
  and types. Check the error for the pack, file or field that needs attention.
- Changes to dimension definitions take effect the next time you open the
  world. `/reload` can update a function while the current levels keep
  running. A world's own pack takes precedence over a mod's data.
- Keep the definition and the [save](saves.md#what-a-world-is-on-disk)
  together. Removing the pack makes the level unavailable but leaves
  `dimensions/<namespace>/<path>/` in the save. Restoring the same pack
  makes those buildings accessible again. Reusing the same name with a
  different generator can put new terrain beside old buildings.
- If the pack is broken, close the world and repair it or restore a backup.
  [Safe Mode](gameplay.md#resource-and-data-packs) can open the world
  without the pack. Players can emerge at the same coordinates in another
  level, so check the ground before moving. Saving and quitting keeps
  the normal pack order and disabled list. Keep the backup until you
  have restored the pack and checked your work.
- `--new` replaces the save, including the levels of disabled packs.
  **Optimize World** inspects custom regions even when their packs are
  absent. It leaves their records unchanged.
