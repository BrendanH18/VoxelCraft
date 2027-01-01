# Map making

Use a world with commands enabled. In a shared world, the host decides who
can use operator tools. Switch to Creative with `/gamemode creative`.

To browse the tools, turn on **Operator Items Tab** under **Controls**.
On a controller, open Inventory with **Y** and press **LB** twice from
Building Blocks. The [Operator Utilities tab](verification/2026-12-24-v1.15-operator-seats.md)
has all sixteen light strengths. With an empty cursor, take one item
with **A** or a whole stack with **Y**. Each player needs Creative mode
and operator access, even when another player in the same window has both.

## Copy a lantern

Install the [blue workshop](custom-dimensions.md#try-the-blue-workshop).
Run `/function workshop:visit`, wait for the floor to appear, then run
`/function workshop:lantern`. The [building function](../examples/datapacks/workshop/data/workshop/function/lantern.mcfunction)
fills empty cells in that room only. Use a clear area for the copy.
Loading a template can replace existing blocks.

1. Open the structure block at **3 64 2** next to the lantern. The name
   is `workshop:lantern`. Its offset is `1 0 1` and its size is `3 6 3`.
   Press **Save** to write the template. **Done** only saves the settings.
2. Save and reopen the world if you like. Open the second structure
   block at **3 64 9**. Press **Load** to see the outline. The first
   press reads the size because this block started with an empty box.
3. Open it again and press **Load** to place the copy. Look at the
   two blocks beside its base. The diamond stays because the original
   has a structure void there. Ordinary air in the template erases the
   gold block.

The world keeps the file at `generated/workshop/structure/lantern.nbt`.
It is available in every level of the same save. To put another lantern
in a clear, loaded area, stand near the intended site and run
`/place template workshop:lantern ~2 ~ ~2`. A file in the save takes
precedence over a pack template of the same name.

## Place the lantern with a jigsaw

Back in the workshop, keep the area from X 11 to 13 and Z 3 to 5 clear.
This part shows how to turn your saved build into a piece a generator can
choose.

1. Run `/function workshop:connector`. The [function](../examples/datapacks/workshop/data/workshop/function/connector.mcfunction)
   replaces the copper cap on the original lantern with a jigsaw. Open
   it to see the name `workshop:cap` and the final copper block.
2. Use **Save** on the original structure block again. This updates the
   world’s template, which the [lantern pool](../examples/datapacks/workshop/data/workshop/worldgen/template_pool/lanterns.json)
   names as its only piece.
3. Run `/place jigsaw workshop:lanterns workshop:cap 1 12 70 4`.
   The new lantern has its cap at **12 69 4**. This pool places the named
   connector one block below the command position and turns it back into
   copper. Placing the same template with `/place template` keeps the
   jigsaw so you can edit it again.

For a bigger build, give a connector a target pool and the name of a
connector on the next piece. **Generate** starts in front of the edited
block. Choose at least one level to place pieces. **Keep Jigsaws** leaves
the connectors available for further editing. See the [jigsaw record](verification/2026-12-24-v1.15-jigsaw.md)
for matching rules, supported pool entries and limits.

For a bubble lift, include the soul sand and the water sources above it
in the piece. Put the base in place before the water. The first source
starts the column after 20 game ticks. If a jigsaw puts just the base
under existing water, the water can stay still. Break and replace the
base by hand to start it. A magma block works the same way and pulls
swimmers down.

## Make your own template

Get a block with `/give @s structure_block`. Place it beside your build.
Use the mode button to switch between **Save**, **Load** and **Corner**.
Hold Shift to go backwards or Alt to include **Data**. A controller cycles
through all four. Cancel discards the draft.

- In **Save**, enter a name such as `garden:arch`. The offset locates
  the first cell relative to the editor. The three sizes count blocks
  along X, Y and Z, up to 48 each. For a large build, put two **Corner**
  blocks just outside opposite corners, set the same name on both and
  press **Detect** on the Save block. The box leaves out the corner blocks.
- Use **Show Invisible Blocks** to distinguish ordinary air from structure
  voids, barriers and lights. **Include Entities** copies supported entities
  with fresh identities. It leaves players behind.
- A saved container brings its inventory along. A machine can resume
  partway through a recipe. A container with unopened loot rolls from
  the table when opened. See the [inventory record](verification/2026-12-24-v1.15-structure-inventories.md)
  for the fields saved with each kind of block.
- In **Load**, set the offset, mirror or rotate the build and check the
  preview. A copy with lower integrity leaves some cells untouched. Use
  the same nonzero seed to repeat a pattern. If you reuse that block for
  **Save**, reset the mirror and rotation in **Load** first. The outline
  remembers them, while **Save** always counts along positive X, Y and Z.
- Turn on **Strict Placement** in **Load** to keep saved block shapes
  even when the neighbours at the destination differ. A later change
  beside the build can still update those blocks. A restored inventory
  can also change a comparator reading. A template saves a crafter's
  slots. Its pending craft belongs to the level. Use `/clone` to copy
  [scheduled block ticks](verification/2026-12-25-v1.15-placement.md#saved-timers-and-limits)
  too. A craft already due at the destination keeps its time.
- A redstone pulse on **Save** takes a temporary snapshot in memory.
  Use the editor's **Save** button for a file you can reopen. Powering
  **Load** skips the preview. A large batch of pulses can take several
  ticks. **Corner** forgets a cached template and **Data** records metadata.

Take care with `/clone … move` on barriers. As in Java, **No blocks
were cloned** counts the final writes. A barrier can already have moved
by then. A filtered clone that matches no blocks can also copy pending
timers onto matching blocks in the destination area.

## Keep land loaded

Commands read and change blocks only where the land is loaded: around
players, or where something keeps it loaded. Anywhere else they answer
"That position is not loaded". To build where nobody is, mark the chunk
first. The numbers are block X and Z.

```text
/forceload add 1000 1000
/setblock 1000 80 1000 beacon
```

The land of a mark is there as soon as the command has run, within the
limits below. The next command can use it, and so can the next line of a
function. It makes no
difference whether a server has just started, is paused with nobody on it,
or has its time frozen or sprinting. Give a second X and Z to mark up to
256 chunks at once.

A mark also keeps the two chunks around it on every side loaded. Mobs and
items move only in the marked chunk itself. Redstone also works in the
chunks next to it.

Marks are saved in each level. Their land, and the mobs and items on it,
is back when the world opens, before the first tick. A dedicated server
waits for all of it. The game's own window waits about five seconds at most,
and the rest comes in while you play. `/forceload query`
lists the marks. `/forceload remove 1000 1000` takes one away and
`/forceload remove all` takes all of them.

- `/fill` and `/execute if blocks` need only their corners loaded and load
  what lies between them. `/clone` and `/fillbiome` need all of it loaded.
- `/execute if loaded` asks whether land is in memory at this moment. It
  doesn't load any.
- One command line, or one chain of `/execute`, can load about 120 pieces
  of land of 32 by 32 blocks. If it needs more, it says that it does too
  much at once. So do commands that together load more than about 1,000
  pieces of a level in one tick; a load of fewer than eight counts as eight.
  Marks themselves are never refused for that: what
  `/forceload` can't load at once comes in by itself a moment later, or
  when a command needs it. On a paused server it waits until someone joins
  or a command needs it.
- A level keeps the land of at most 4,096 marked chunks loaded. Commands
  reach the land of marks beyond those, but it doesn't stay.
- The [record](verification/2026-12-31-v1.16-track-0-kept-loaded.md) lists
  how this differs from Java.

## Invisible blocks

| Get the item | What it does |
| --- | --- |
| `/give @s barrier` | Blocks movement. Hold the item in Creative to see nearby barriers. |
| `/give @s light[block_state={level:"6"}]` | Places a light at level 6. Hold a light in your main hand to target one. Use it as a Creative operator to cycle the brightness. |
| `/give @s structure_void` | Tells a structure template to leave this cell untouched when placed. |

## Edit a block with the debug stick

In Creative with operator access, use `/give @s debug_stick` or take a
stick from **Operator Utilities** if the Operator Items Tab is enabled.
Point at a log and press **Attack** to select its axis. Press **Use** to
turn the log. The action bar shows the property and its new value.

- Attack cycles the stored properties, and Use cycles a property's values.
  Hold **Sneak** to go backwards. Sneaking also lets you change a block
  that would normally open an editor or container.
- A stick remembers its selection for each kind of block. For example,
  `/give @s debug_stick[debug_stick_state={furnace:lit}]` starts with
  the furnace's `lit` property selected.
- A nearer player or mob can block a click. A light is only targetable
  while the light item is in your main hand. The stick cannot force a
  connection that the game calculates from neighbours, such as the east
  side of a fence.

See the [debug stick record](verification/2026-12-24-v1.15-debug-stick.md)
for the stored properties and limits.

## Labels and clickable objects

In a clear workshop, run `/function workshop:visit`, then
`/function workshop:lens`. Look east from the arrival point. Use the
floating amethyst above the copper block. The base lights up, the
amethyst becomes a glowing star and the label changes to **Use the
star** in gold. Use the star to turn the light off and restore the
crystal.

The [setup function](../examples/datapacks/workshop/data/workshop/function/lens.mcfunction)
puts an item and a label above the base at **3 64 0**. The item is a
picture. A separate invisible interaction box catches the click. An
[advancement](../examples/datapacks/workshop/data/workshop/advancement/use_lens.json)
runs the [switch function](../examples/datapacks/workshop/data/workshop/function/toggle_lens.mcfunction)
as the player who clicked. It clears the use record and revokes the
advancement so the next click can switch the lamp back. No repeating
command or tick function runs while the lamp is idle.

The [working example](verification/2026-12-24-v1.15-display-entities.md#a-small-working-map)
combines a floating diamond, a label, a block display, a marker that stores
data and an invisible interaction box. Use the box and run the example's
second group of commands to tag the last player who clicked and move the
diamond. Use and attack have separate histories.

See the records for [block states](verification/2026-12-24-v1.15-map-blocks.md),
[templates](verification/2026-12-24-v1.15-structure-blocks.md) and
[display limits](verification/2026-12-24-v1.15-display-entities.md#limits).

## Give an entity a role

Stand beside an empty patch of ground and run
`/summon sheep ~2 ~ ~ {Tags:["guide"],CustomName:"Guide",CustomNameVisible:true,NoAI:true,Silent:true,Invulnerable:true}`.
The sheep holds still and shows its name. To let it walk again, run
`/data merge entity @e[type=sheep,tag=guide,sort=nearest,limit=1] {NoAI:false}`.
Its name and protection remain in place.

`NoGravity` controls falling. `Glowing` adds an outline. `Invisible` can
hide an armor stand while keeping its equipment visible. `HasVisualFire`
shows flames without lighting the entity on fire. See the
[entity flags](verification/2026-12-24-v1.15-entity-flags.md) for exceptions
and the [summon examples](verification/2026-12-24-v1.15-summon-objects.md)
for projectiles, vehicles and other objects.

For a larger landmark, stand in the open on a difficulty above Peaceful
and run `/summon giant ~6 ~ ~ {Tags:["landmark"],PersistenceRequired:true}`.
The [giant](verification/2026-12-24-v1.15-giant.md) stands twelve blocks
tall. It can fall and take damage, but it has no attack or pursuit goals.
Use `/kill @e[type=giant,tag=landmark]` to remove the ones you tagged.

With the workshop enabled, these two lines in a function light a path
before anyone visits. The first sets a location in the room. The second
places a sea lantern there if the space is empty.

```mcfunction
execute in workshop:rooms/blue_floor run summon marker 8.5 64 1.5 {Tags:[lantern_site]}
execute in workshop:rooms/blue_floor as @e[type=marker,tag=lantern_site,distance=0..] at @s run setblock ~ ~ ~ sea_lantern keep
```

The first command opens the target chunk. It can unload again once the
level stops using it. `distance=0..` restricts the second command to that
level. A tagged marker in the Overworld stays untouched.
