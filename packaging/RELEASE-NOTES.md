VoxelCraft 1.15.0 lets you **add dimensions to your world**, build maps
with structure blocks and turn a floating item into a switch. In split
screen, one player can head to the Nether while another stays home.

**Back up your worlds and update everyone together.** Players and servers
need the same game version. 1.15.0 uses protocol 25. From 0.10.0 or later,
choose **Update and Restart** on the title screen. From 0.9.0 or earlier,
install by hand.

If you're coming from 1.12.0, this also includes 1.14.0's world types,
mob textures and survival changes, and 1.13.0's
[mods](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/modding.md).
Check older farms and pens. Since 1.14.0, animals can be hurt by cacti,
campfires and being pushed into walls.
From 1.11.0, it also includes 1.12.0's faster loading and Enhanced graphics.

**Enhanced graphics needs more graphics power than 1.11.0 did.** Its
effects are on after you upgrade, unless you play with Classic. If the
game runs slower, open **Video Settings** and set **Effects** to OFF, lower
**Render Scale**, or switch **Graphics** to Classic.

**Old worlds and Allow Cheats.** A world last saved by 0.18.0 or earlier
now opens with Allow Cheats off unless it's a Creative world, as in
Java. Turn it back on from the pause menu: **World Options… → Allow
Cheats**.

If you're coming from 1.10.0, this also includes 1.11.0's dedicated
server. From 1.8.0, it also includes independent travel on LAN and the
ice caves, icicles, frostbites and Freezing effect from Java 26.4.
Changes since earlier versions are listed below.

VoxelCraft is an unofficial fan project, inspired by Minecraft Java Edition. It
is not affiliated with or endorsed by Mojang Studios or Microsoft, and it
contains no Minecraft code or assets.

Choose the download for your computer.

- **Windows 10/11 x64** — `VoxelCraft-1.15.0-windows-x64-Setup.exe`
- **Mac with Apple Silicon (M-series), macOS 13+** — `VoxelCraft-1.15.0-macos-apple-silicon.dmg`

## What's new in 1.15.0

### Build a world with more than three dimensions

Data packs and VoxelCraft mods can add up to 16 custom dimensions to a
save. Pick the terrain, biomes, sky and sounds. Each level keeps its own
builds, creatures and world border.

Try the [blue workshop](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/custom-dimensions.md#try-the-blue-workshop)
in a Creative world with commands enabled.

1. Close the world and copy the
   [workshop pack](https://github.com/BrendanH18/VoxelCraft/tree/main/examples/datapacks/workshop)
   into its `datapacks` folder. Look for `datapacks/workshop/pack.mcmeta`.
2. Reopen the world. Run `/function workshop:visit`, wait for the blue
   floor to appear, then run `/function workshop:lens`.
3. Face east and use the floating crystal. A star appears and the base
   lights up. Use the star to turn the light off again.
4. As the host, run `/dimension overworld` to go home. You can return
   to the workshop with the same visit command.

Keep a copy of the pack with the save. Removing it leaves the dimension's
files on disk. Restore the pack and reopen the world to visit it again.

### Make a map

- In Creative with operator access, turn on **Operator Items Tab** in
  **Controls**. The tab includes invisible barriers and lights at all
  16 brightness levels. Hold a barrier to see nearby barriers.
- **Structure blocks** save builds and place copies. Leave a structure
  void where the copy should keep an existing block. Ordinary air in
  the template clears that space. Use **jigsaws** to connect pieces
  selected from a pool. The [lantern example](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/map-making.md#copy-a-lantern)
  takes you through both editors.
- With a **debug stick**, press Attack to pick a property and Use to
  change it. Hold Sneak to cycle backwards.
- Put labels, items or blocks on display. Add an interaction entity to
  give players a target to click. `/summon` accepts every summonable type
  in the Java 26.4.1 registry. The fields you can set vary by type.
- **Debug Mode** has a barrier floor under the grid of block states.

### Travel separately

- Controller and command-line players can travel through portals while
  the keyboard player stays behind. Each player returns to their saved
  dimension when they reconnect. In split screen each view shows the
  weather, sky and terrain at that player's location.
- A controller player's first trip back from the End plays the credits
  in their own panel. Press Start, A or B to skip them.
- Guests riding together can take a vehicle through a portal. Dismount
  first if the keyboard player shares the ride.

## What's new in 1.14.0 (if you're coming from 1.13.0)

### New kinds of world

- **Create New World** has a **World Type**: Default, Superflat, Large
  Biomes, Amplified and Single Biome. Hold Alt for Debug Mode.
- **Superflat** has Java's nine presets, from Classic Flat to The Void.
  **Customize** removes layers and copies or pastes them as text, so you can
  share a world's layers. Villages and other structures stand where the
  preset allows them.
- **Single Biome** covers a world with one biome of your choice, the
  Nether's and the End's included.
- **Debug Mode** shows every block in one grid, and every mob, boat and
  minecart in another. Nothing can be changed there.
- **Generate Structures** can be switched off and a **Bonus Chest** switched
  on. **Re-Create** copies the world's type, game rules and data packs too.
- A dedicated server reads `level-type`, `generator-settings` and
  `generate-structures` from `server.properties` when it makes a world, and
  takes `--bonusChest`.
- Worlds you already have don't change, and neither does the land of a new
  Default world.

### Mobs

- The mobs that were still plain coloured boxes have Java's shapes and
  detailed textures: golems, illagers, witches, slimes, guardians, wardens,
  the Wither, the Ender Dragon, cats, foxes, bees, pandas, fish, squid,
  dolphins, turtles, frogs and more. So do boats and cushions. Resource packs
  and mods can replace every one of these textures.
- **Everything that flies, rolls or stands** has Java's shape and a detailed
  texture too: arrows, tridents, snowballs, fireworks and experience orbs,
  minecarts, armour stands, item frames, paintings and End crystals. So do
  lightning, leads, beacon beams and a fishing line. All 51 paintings are new,
  and the enchanting table has its book.
- Slimes and magma cubes stretch and squash as they jump. Iron golems crack
  as they weaken. A dying Ender Dragon breaks apart in rays of light.
- Salmon come in three sizes, and tropical fish in all of Java's patterns
  and colours. Buckets keep them.
- **Zombies besiege villages** on some nights. Skeletons sometimes ride
  spiders, and baby zombies chickens. Zombified piglins now and then step out
  of Nether portals.
- Light a creeper with flint and steel or a fire charge and it will blow up.
- Horses eat carrots, a wandering trader's llamas can be tamed, and you fall
  off a mount that goes too deep into water.
- You see the hearts of every mount you ride, pigs and striders included.
- A minecart tilts on slopes, rocks when it is hit and shows the light of its
  place.
- A lead runs from your hand, and a happy ghast carries a horse or a boat by
  four ropes. What burns or glows shines in the dark.
- Walking or landing on turtle eggs can break them.
- New sheep suit their climate: mostly brown in warm places, black in cold
  ones.
- A spawner shows the mob it makes, turning in its cage. A copied spawner
  keeps its mob.
- On October 31 some zombies and skeletons wear pumpkins.

### Survival

- **Being buried hurts.** Players and mobs suffocate inside solid blocks.
- **Cacti, berry bushes, magma and campfires** hurt mobs and items as they do
  in Java.
- **Falling out of the world** kills in every dimension, and takes what falls
  with you.
- Lava runs farther and faster in the Nether, and lava over soul soil beside
  blue ice makes basalt.
- Too many mobs crammed into one block hurt each other
  (`max_entity_cramming`).
- A bed halves the fall of whoever lands on it, and hay breaks the fall of a
  horse and its rider.
- **You can sleep only at night or in a thunderstorm.** Rain by day is no
  longer enough. A bed tells you why you can't sleep, and it sets your
  respawn point at any hour.
- Only players in the Overworld need to sleep to skip the night.

### Blocks

- **Torches go on walls**, and all torches look like Java's small sticks.
- **Leaves you place stay.** When you fell a tree, its other leaves fall away
  over time. Hedges and leaf roofs in your old worlds stay as they are.
- Cacti need sand and open sides, grow to three blocks and can flower.
- Ice melts beside bright lights.
- Bone meal brings up each biome's own flowers, spreads moss and works under
  water.
- Shovels and hoes work on every kind of soil Java allows, and more plants
  grow on more of them.
- Deepslate and muddy mangrove roots can lie on their side, petals and leaf
  litter turn to face you, and barrels open while somebody looks inside.
- Tracks laid side by side stay straight.
- **Water washes away** redstone, levers, carpets, heads and more, and finds
  its way to a drop as Java's does.
- Sand and gravel break on torches and flowers. They fall when something
  changes beside them, set off tripwires and pressure plates, and sculk hears
  them.
- With empty hands you can sneak and still open a chest or flip a lever.

### Items

- **Tooltips say what an item does**: a weapon's damage and speed, armour
  points, and what a potion's effects change.
- You can wear a carved pumpkin. It covers your view, and other players see
  it.
- Items from commands and data packs do what their components say, such as
  damage of their own, food that teleports you, or a chestplate that glides.
- Custom potions keep their colour in the bottle, on arrows, in the splash
  and in the cloud.
- All eight goat horns can be blown.

### Hands, view and screen

- Shields, brushes, spyglasses, horns, bows, tridents, food and drinks are
  held and used as in Java, in your own view and on other players.
- A totem of undying spins up over your view when it saves you.
- With your head inside a block you see that block. Your view narrows under
  water and in lava.
- Items landing in your hotbar bounce, and the name of what you hold shows
  whenever it changes.
- The Tab list shows each player's face and connection strength.
- There is a **Leave Bed** button, and you can chat from bed.
- Dozens of new particles: smoking furnaces, redstone sparkles, dripping
  water and lava, campfire smoke, dust from sprinting, trails behind
  projectiles and more. Smoke is darker than before, as in Java.

### Keys, F3 and Spectator

- **F2 takes a screenshot.** Click its name in the chat to open it.
- **F3** shows Java's debug screen, and F3 + F6 lets you choose its lines.
  Hitboxes (F3 + B), chunk borders (F3 + G), the game mode switcher (F3 + F4)
  and most other F3 keys work.
- **Spectators** can teleport to a player from a menu on the number keys, and
  see through a mob's or player's eyes with a left click. Sneak to stop. They
  can also look into chests, furnaces and everything else with a screen, go
  through a portal with a right click, and follow a player to another
  dimension.

### Commands

- `/locate` finds ancient cities, trail ruins and trial chambers almost at
  once. It, eyes of ender and treasure maps now choose the structure Java
  would.
- `/particle` takes nearly every particle type with its options.
- `/summon` makes minecarts, and a command can put any block in one.
- `/summon` with data makes a mob with nothing random about it, and
  `/summon`, `/data` and `/item` reach saddles, harnesses, carpets and
  animals' armour.
- `/spreadplayers` no longer puts players inside buildings.
- A loaded crossbow is a `minecraft:crossbow`, as in Java.

### Multiplayer

- Players on LAN and servers see each other sneak, swim, glide and sleep.
  They also see mobs raise their arms, draw bows and shake off water, and a
  guardian's beam.
- **Open to LAN** offers all four game modes.
- If the host is flying when you join, you start on the ground below.
- Songs, locked chests and other messages about what you did go to you, not to
  the host.
- Items with a lot of data no longer break a player's connection.

### Fixes

- Arrows, thrown potions, fireworks, lit TNT and eyes of ender near you in the
  Overworld are still there after you close and reopen a world.
- You no longer start, respawn or join inside a tree or a building, and the
  game no longer forgets a bed that is far away.
- Landing on a horse or in a boat or minecart ends your fall.
- Boats and minecarts wait while `/tick freeze` stops the game.
- Switching to another window no longer closes your inventory or chat.
- Resource packs show the right picture for open barrels, logs on their side,
  door tops, growing crops, tall plants, lit furnaces and lamps, copper bulbs,
  rails, respawn anchors and vaults.
- Dark bands on frozen seas are gone.
- A player who died in Spectator on LAN or in split screen can respawn.
- Leaving the End takes you to your charged respawn anchor, if you have one.
- Dying in The Void no longer kills you again as you respawn.
- A renamed snowball, pearl or potion is still a renamed one when it is thrown.
- Lanterns show their flame in your hand, tall flowers their blooms, and rabbit
  stew and beetroot soup sit in bowls. Pitcher plants hold together.
- The default skin has bare palms and proper soles.
- The ice that Frost Walker makes holds you up.
- Swords and tools in your hand face the right way. They were mirrored.
- Blocks keep the way they face while a piston moves them.
- A player's fall counts from its first tick after a teleport.

## What's new in 1.13.0 (if you're coming from 1.12.0)

### Playing with mods

- Choose **Mods** on the title screen or in **Options**, then **Open Mods
  Folder**. Put a mod's folder or `.zip` file in it and restart the game.
- The **Mods** screen lists each mod with what it adds, what it needs and
  anything that went wrong. You can turn mods on and off there. That counts
  from the next start.
- A mod can bring:
  - blocks, items and named kinds of the game's mobs, with their own
    pictures, names, recipes, loot and spawn eggs
  - commands, which work in chat, command blocks and functions and appear
    in `/help`
  - menus, dialogs, things drawn on your screen and keys, which you can
    change in **Controls**
  - its own data pack and resource pack contents.
- A mod that crashes, takes too long or uses too much memory is stopped. The
  game goes on and tells you why.
- **When a mod is missing** the game asks before it opens a world that used
  it, and offers to make a backup. The mod's blocks and items stay in the
  world as placeholders and come back with the mod. **Safe Mode** opens a
  world without running any mod.
- Mods can do a lot to a world, such as breaking blocks and running
  commands. Install the ones you trust.

### Mods in multiplayer

- To join a world or server you need the same mods with blocks or items as
  the host, in the same version. If yours don't fit, you see which ones are
  missing or different. The multiplayer screen shows a server's mods before
  you join.
- For mods that only add commands, rules or menus, the host is the only one
  who needs them.
- A dedicated server reads mods from the `mods` folder in its data folder.
  `--mods-dir` names another and `--no-mods` turns them off. It doesn't start
  with a world whose mods are missing unless you add `--allow-missing-mods`.

### Making mods

- A mod with blocks, items and recipes needs only text files and pictures.
  Mods with code are WebAssembly, and there's a Rust library for them.
  [Making a mod](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/modding.md)
  goes from an empty folder to a mod that runs, and the source code has
  example mods.
- `voxelcraft --check-mod <folder or zip>` tells you what is wrong with a mod
  without opening the game.

### Everything else

- The game now follows **Java Edition 26.4.1**. Speed widens your view to
  135 degrees at most, which you'll only notice with **FOV** above 90.
- `/attribute` on a mob's movement speed now changes how fast it moves.
- Data packs that add items to a tag such as `minecraft:planks` now change
  the game's own recipes, too.
- Commands, data packs and mods can use every property of every block, such
  as `/setblock ~ ~ ~ repeater[facing=east,delay=3]`. Blocks set without
  properties now face north, as in Java.
- Placing blocks follows Java more closely. Pillars such as basalt, bone
  blocks and hay bales lie along the side you put them on from every
  direction, trapdoors hang from the half of the block you click, and rails
  start along the way you look. A trapdoor or fence gate placed next to power
  closes again when the power goes.
- `/data` and `/setblock` can read and set the mob in a spawner.
- Dropped items, minecarts, boats, item frames, paintings and armour stands
  keep their UUID when you close the world, and with it their scores.

## What's new in 1.12.0 (if you're coming from 1.11.0)

### Opening and playing a world

- **Faster loading.** On our Linux test machines the Overworld loaded 6 to
  16 times faster, with the biggest gain at long render distances. The
  Nether and the End gained less. The game started in about a third of
  the time, and a paused world used about a tenth of the processor time.
- Menus have a plainer look, with each option's name on the left and its
  value on the right.
- **Select World** starts on your last world. Press Enter in the search
  box to play the selected world. You can drag scroll bars, and sliders
  keep their values visible while you adjust them.
- The loading screen fades as soon as the game is ready. Nearby terrain
  gets priority while the world loads, and groups of chunks share the
  work of generating terrain and lighting it.
- **Reduce FPS When** can lower the frame rate while you're away. A
  paused or minimized game also draws fewer frames. A host keeps the
  world ticking for other players.
- A failed `/reload` or pack selection change keeps your current data.
  Check the log, fix the files and try again. If a selected pack is
  still broken at startup, choose **Back** to repair or remove it.
  **Safe Mode** opens an existing world with just the built-in data.
  Back up your world first. Saving can remove progress that depends
  on a missing pack. On a dedicated server use `--safeMode`.
- Data packs can supply brewing recipes, change more of what animals eat
  and where plants can grow, and use number providers and slot sources
  in loot tables.
- A chest with a pending loot table fills when a player, comparator,
  hopper or command first reads its contents. Spectators can look
  inside once it has filled. A box with a waiting table shows a hint
  in its tooltip.
- Map authors can use `/setblock` to place a sign with actions, a
  lectern with a book, a container with items or loot, or a command
  block with a command. Supplying data replaces the stored fields.

### Graphics

- **Enhanced graphics**, the default in **Video Settings → Graphics**, now
  has shadows from the sun and moon, reflections in rivers and lakes, and
  the effects below, with a button for each kind. **Classic** keeps the
  simpler light and water.
  - **Light:** lamps, lava and the sun glow, block light takes the colour
    of its source, sunlight shows in the air, and held, dropped and
    burning things light what's around them.
  - **Water and heat:** waves, foam, flowing streams and falls, crusted
    lava, and air that ripples over fire.
  - **Sky:** clouds with depth, mist and fog, the moon's phases, shooting
    stars, rainbows and auroras.
  - **Surfaces:** relief and shine on blocks, wet ground in the rain,
    reflections in polished blocks, and plants that move in the wind.
- **Effects** sets these together: OFF, Default or High. High also turns
  on **Temporal Smoothing**. **Motion Blur**, **Depth of Field**, **Lens
  Flare**, **Color Grading** and **Edge Smoothing** are off until you choose
  them.
- **Render Scale** draws an Enhanced world at 50 to 100% of the window's
  resolution. Lower is faster, and menus and text stay sharp.
- If your graphics device can't draw the effects, their buttons read
  Unavailable and Enhanced draws without them.
- Large builds full of fences, panes and other detailed blocks no longer
  stop the game from drawing.
- Glass, water and other see-through blocks draw in the right order in
  every view, coloured glass keeps its colour across chunk borders, and
  the items in your hands draw correctly against windows.
- **Rain and Snow** can be faded to 25%, and **Improved Fog** adds a
  gradual haze into the sky.
- The inventory shows your character wearing their armour and holding
  their items.
- New original art for village blocks, cows, mooshrooms, chickens,
  sheep, skeletons, strays, bogged, wither skeletons, zombies, husks,
  drowned and frostbites.
- **Accessibility → Queue Notices** holds new notices until there's room
  beside an open container.
- If the graphics driver refuses a window size, the game tries again
  instead of stopping.

### Mobs

- **Textured models:** horses (seven coats, four markings, armour, saddle
  and reins), donkeys and mules with their chests, skeleton and zombie
  horses, llamas and trader llamas with their carpets and decor, and all
  their young; endermen with glowing eyes, endermites, blazes, ghasts,
  magma cubes, piglins, piglin brutes, zombified piglins, hoglins,
  zoglins and striders, which turn pale out of lava and wear a textured
  saddle. Piglins hold their weapons and the gold they admire, and
  brutes wear armour.
- The mount screen's empty slots show what goes in them.
- **Allays** panic when hurt, and panicking stops their dancing.
  **Ghastlings** follow players and grown happy ghasts and can be tempted
  again after a short wait.
- Mobs on a scoreboard team leave their teammates alone: wardens,
  piglins, hoglins, axolotls, wolves, cats, foxes, bees and the rest
  now check teams as Java does.
- Shulkers teleport the moment they're hit.
- A mob with no way to safety stands still instead of running blindly,
  and piglins and hoglins flee along a path.
- Goats find a clear run-up for a ram. A nearby crossbow piglin can
  back away while aiming. The Wither tracks a moving target and stops
  firing at a target it has lost.

### Multiplayer and servers

- **Commands reach everyone.** `@a`, `@p`, `@r`, player names, `/tp`,
  `/msg` and the other player commands find players in every dimension,
  and the **Tab list** names everyone online. `distance` and coordinates
  still keep a selector to its own dimension.
- Raid omens, raids and block sounds work for players in a dimension the
  host isn't in, and `/schedule` follows the Overworld's clock.
- **Dedicated servers:** `/locate structure` and `/locate biome` work in
  the server's window, for operators and in command blocks. **Tab**
  completes commands and names for players at their permission level.
  On Windows, **Ctrl+C**, Ctrl+Break and closing the window save and stop
  the server. Windows allows about five seconds after the window closes,
  so type `stop` for a large world.
- Other operators see a command's result as grey italic
  `[Name: message]`, as in Java.
- Guests see a cold strider's pale coat, the gold a piglin admires,
  the shake before conversion and the colour of dyed horse armour.
- Closing a trade frees the merchant immediately, even while ticks
  are frozen. A player leaving a world or crossing dimensions returns
  temporary work inputs to their own inventory. Overflow drops where
  they left. Another rider can stay in a shared boat.

### Text and commands

- **Find a command.** Use `/help` to see what you can run or try
  `/help locate` for usage. Choose a suggestion with the arrow keys and
  **Tab**, or click it. The server console accepts `help` too.
- Click the green coordinates in a `/locate` result to fill in `/tp`.
  You can edit the destination before you press **Enter**.
- **Styled text:** item lore (with `/give`, `/item` and `/data`),
  coloured and formatted mob names, sign lines on both sides, and
  written book pages.
- Signs can run a map author's commands or open a dialog. A player
  editing a sign writes plain text. Written books resolve player names
  and scores once, and readers of the same lectern share its page.
  The `set_lore` loot function adds or replaces item descriptions.
- `/ride` works with any mob, and a rider sits where Java seats it.
- `/particle` takes the block particles: `block`, `block_marker`,
  `falling_dust`, `dust_pillar` and `block_crumble`.
- `/tag` works on arrows, tridents, TNT, End crystals and the Ender
  Dragon.

### Blocks and items

- Shields block snowballs.
- Fireworks splash in water, and every splash starts at the water's
  surface.
- An icicle's frost shell and falling dust look as they do in Java.
- A lantern, torch or rail can't be placed on top of an open shulker
  box.
- **Creative search** reads the whole tooltip, and a `#` search shows the
  matching tags.
- The **recipe book** shows each alternative as a small recipe grid.

### Redstone

- A piston's moving block that is saved, or whose chunk unloads, repeats
  its last step when it comes back, as in Java, so a flying machine or
  door caught mid-move arrives a tick later.

### Workstations

- The anvil, grindstone, smithing table and merchant check the current
  inputs and the space for a result before spending anything. Shift-click
  stops when the next whole output won't fit.

## What's new in 1.11.0 (if you're coming from 1.10.0)

### Dedicated server

- **Run a world as a server.** `voxelcraft --server <folder>` opens or
  creates `<folder>/world` by default, with no game window, sound or
  local player. On Windows the program is
  `%LOCALAPPDATA%\Programs\VoxelCraft\voxelcraft.exe`. On a Mac it's
  `/Applications/VoxelCraft.app/Contents/MacOS/voxelcraft`. Players join
  with **Direct Connection** or from the server list.
  See the [server guide](https://github.com/BrendanH18/VoxelCraft/blob/1.12/docs/lan.md#dedicated-server).
- **`server.properties`**, written with Java 26.4's defaults on first
  start, sets the port, the message of the day, the world's name and
  seed, the game mode, difficulty, Hardcore, the view and simulation
  distances, the player limit and more. Like Java 26.4's, **a new
  server's whitelist is on**: add players with `/whitelist add <name>`
  in the server's window, or set `white-list=false`.
- **Returning guests.** Worlds can remember more than 32 visitors.
  `max-players` limits how many can play at once. Use `/list` to see
  everyone online across dimensions.
- **Server settings.** `/difficulty` changes survive a restart. Set
  `hide-online-players=true` to keep names out of server list replies,
  or `enable-status=false` to switch off replies while still allowing
  direct connections.
- **Operators, whitelist and bans** are kept in `ops.json`,
  `whitelist.json`, `banned-players.json` and `banned-ips.json`, in
  Java's formats, with `/op`, `/deop`, `/whitelist`, `/ban`, `/ban-ip`,
  `/pardon`, `/pardon-ip`, `/banlist`, `/kick`, `/list`, `/save-all`,
  `/save-on`, `/save-off`, `/setidletimeout` and `/stop`. Only operators
  can use cheat commands. Players who aren't operators can't build next
  to the world spawn (`spawn-protection`), and idle players can be
  disconnected (`player-idle-timeout`). A refused or kicked player sees
  why.
- **The server's window** takes commands, with or without a `/`, and
  logs what happens in Java's format, also to `logs/latest.log`; older
  logs are compressed by day. The world saves every five minutes, when
  everyone has left for a minute, and on `stop` (on a Mac also on
  Ctrl+C). On Windows, 1.11.0 needed `stop` before you closed the
  window. 1.12.0 also saves on Ctrl+C and when the window closes.
- **Host only on a trusted network.** Players choose their own names.
  The whitelist checks names, and anyone can use an allowed name, even
  an operator's. There is no account authentication or encryption.

### Multiplayer screen

- **Saved servers.** Add Server, Edit and Delete keep a list of servers,
  in Java's `servers.dat`; move them with the arrows or Shift+Up and
  Down. Each row shows the server's message of the day, its players and
  icon, its version, and its connection as signal bars, refreshed with
  **Refresh**. A server from 1.10.0 or older shows as incompatible.
- Being refused or disconnected now says "Failed to connect to the
  server" or "Connection Lost" with the reason, and offers **Back to
  Server List**.
- On a world opened to LAN, the host can now `/kick` a guest.

## What's new in 1.10.0 (includes 1.9.0)

### Travelling apart on LAN

- **Everyone travels on their own.** In a LAN world, each player now goes
  through Nether portals, End portals and End gateways alone, and so do
  ender pearls, `/tp`, `/execute in` and respawning at a bed or anchor in
  another dimension. The host's trips no longer pull everyone along. Each
  player sees their own dimension's terrain, mobs, sounds and weather,
  sees the End credits the first time they leave the End, and rejoins in
  the dimension they left from. Split-screen players still share the
  host's dimension.
- **LAN guests are told** when a data pack update is too large to send,
  and go back to the built-in recipes and advancements instead of keeping
  old ones.
- A LAN guest's death screen now waits, with Respawn greyed out, until
  the host answers.

### Mobs

- **Textured models:** camels, camel husks and their calves, pigs (all
  three climates, saddled, and piglets), creepers, spiders and cave
  spiders now use textured models shaped like Java's, and the nautilus's
  saddle and armour are drawn properly. Spider eyes glow, and cave
  spiders are their proper size. Camels sit, stand, dash and wear their
  saddle and reins.
- Mobs hitting other mobs now pass on their effects: frostbites freeze,
  husks make hungry, and burning zombies and Fire Aspect set targets
  alight. Mobs on a scoreboard team leave their teammates alone, and a
  shulker on a team defends it. Iron golems hold out a poppy.

### Blocks, sound and particles

- Icicles drip snow, attached icicles have their frosty shell, and
  icicles and ice crystals have their own item pictures. Magma and active
  sculk glow at full brightness.
- Items, boats, minecarts, TNT and projectiles splash when they land in
  water. Ladders, signs, lanterns and torches that lose their support
  break with their sound and particles. An open shulker box can hold up
  what's attached to its lid.
- Gaining Trial Omen plays its sound, and a snowball hitting a player
  flashes red with the hurt sound.

### Loot, packs and commands

- **Loot chests roll when first opened**, as in Java: by you, by a hopper
  touching them or when broken. Data packs can change many more block and
  item tags (fence joins, climbing, fall damage, spawning ground,
  enchanting, repair materials and more), arrows and tridents count as
  the killer in mob loot, and items can hide parts of their tooltip.
- Item predicates in `/execute if items`, `/clear` and loot all work now.
  `/give` accepts many more item components. In Adventure mode,
  `can_place_on` and `can_break` check block states and data, and lily
  pads and frogspawn place freely. Arrows, tridents, TNT, End crystals and
  the dragon can hold scores. The `reduced_debug_info` and
  `spectators_generate_chunks` rules work.

### Menus and options

- **New options:** Directional Audio (Sound), Web Links and Prompt on
  Links (Chat), and Monochrome Logo (Accessibility), which also colours
  the new loading screen.
- The inventory search bar takes keyboard focus, and the creative search
  understands `namespace:path` ids and `#tags`.

### New worlds: generation 12

- New worlds place cacti, lily pads, rocks and fallen trees only where
  the ground really suits them. Nether fossils come in 14 shapes, abandoned
  camps use a full catalogue of tents and campsites, and ancient cities have their
  two skeleton skulls. Worlds made before 1.10.0 keep their terrain.

### Fixes

- LAN guests using a bed now see "You can only sleep at night", "This
  bed is occupied" and "Respawn point set", as the host does.
- Loading chunks no longer waits for the world to finish saving, so
  terrain keeps streaming in while the game saves.
- Busy worlds do less work each tick: iron golems, minecarts, beehives,
  raids near villages, Nether spawning and data pack macro functions
  are cheaper, and the Ender Dragon's respawn rebuilds the End pillars
  without relighting and redrawing the world for every block.
- If the game can't confirm that an update started, it says so and keeps
  the download, so the installer can still roll back on Windows.

## Also in 1.10.0 — the 1.9.0 changes since 1.8.0

Everything here follows Minecraft Java Edition 26.4.

### Ice caves

- **Ice caves** form deep under the coldest oceans in new worlds: banded
  walls of packed ice and calcite, crevasses capped with brittle ice,
  icicles, ice crystals and snow, with strays and frostbites among their
  mobs. Worlds made before 1.9.0 keep their terrain.
- **Icicles** hang under packed ice and grow, melt near light and heat, and
  fall on whatever stands below. **Ice crystals** glow faintly. **Brittle
  ice** cracks under your feet and gives way after a few steps, and water
  beside blue ice can freeze into it.

### Blocks

- **New blocks:** packed ice bricks, chiseled packed ice, snow bricks, the
  calcite pillar, polished calcite, polished calcite bricks and chiseled
  soulshale, with stairs, slabs and walls. Calcite stairs, slabs and walls
  return as Java has them. Ice blocks have their own sounds.
- **Jukebox playlists:** a chest on top of a jukebox plays its discs in
  order and loops. The new disc **Flurry** is found in igloos.

### The frostbite and Freezing

- **The frostbite** is a zombie of frozen places that throws ice balls and
  freezes what it hits. A zombie stuck in powder snow becomes one, and a
  frostbite under water becomes a zombie. Leather armour on the zombie
  stops the change.
- **Freezing** is a new effect, with potions brewed from an Awkward Potion
  and an ice ball. Ice balls can be thrown or fired from a dispenser, and
  snowballs now push players.

### Gameplay

- Mushrooms stay on sturdy blocks in daylight, blocks washed away by water
  or lava break with particles and drops, carrot and warped fungus boosts
  last longer, and the Ender Dragon's fireballs no longer hit the dragon.
  Strays and frostbites are more common in frozen biomes. Wandering
  traders sell icicles and ice crystals, fletchers can sell Freezing tipped
  arrows, the farmer's cake costs 1 emerald and the weaponsmith's
  enchanted iron sword sells 3 times before it runs out.

### Menus and fog

- **Keyboard in menus:** in inventories, chests and workstations, Tab and
  the arrow keys move between slots and buttons, and Enter or Space clicks.
  **R** repeats your last recipe or villager trade.
- **Improved Fog** in Video Settings fades distant terrain into the sky.

### Packs and commands

- Data packs use format 129 and resource packs 104, as in Java 26.4.
  Packs can change what dispensers do, block sounds and how mobs find
  their way. `/effect` takes effect tags, and `/item`, `/kill`, `/time` and
  `/fillbiome` have Java 26.4's fixes.

## What's new in 1.8.0 (if you're coming from 1.0.0)

### Data packs

- Each world has a `datapacks` folder for Java-format data packs, as folders
  or zips. Choose them with **Data Packs** on Create New World, or with
  `/datapack enable|disable` and `/reload` in a running world.
- Packs replace and add crafting, cooking, campfire, smithing,
  stonecutting, transmute, dye and imbue recipes, which appear in the recipe
  book (LAN players see them too); chest, archaeology, block, mob, fishing
  and bartering loot; tags, which change mining tools, fire and how mobs
  are hurt; and advancements, whose rewards can teach recipes, give loot
  and run functions. They also bring functions, predicates and item
  modifiers. Packs that change world generation are not used: VoxelCraft
  keeps its own terrain and structures.
- Pack loot tables also change what shearing, harvesting, sniffers, pandas,
  turtles, carved pumpkins and charged creepers give, and can tell what
  killed a mob and with which weapon. Pack tags change far more of how
  blocks, items, mobs and biomes behave: what plants grow on, what can be
  climbed, what animals eat, what piglins love and which mobs fear the
  cold. LAN players mine by the host's tags.
- Select Data Packs has a search box, pack icons and Java's check before
  packs are applied, and both pack screens take packs dropped onto the
  window.

### Resource packs

- Put Java-format resource packs in the `resourcepacks` folder beside your
  saves and choose and order them in Options → Resource Packs. They can
  change block, item, mob and HUD textures, sounds, English text and the
  title screen's splashes. They can also reshape blocks and items with
  their own models, animate textures, recolour grass and leaves with colour
  maps, and replace the music and music discs.
- Packs can reshape fences, walls, glass panes, iron bars, redstone wire
  and other blocks that join their neighbours, and can make blocks glow,
  tint them, and change how falling blocks and primed TNT look.
- Pack items can change with the stack: its damage, count, custom model
  data, what it's charged with, who holds it and where it's shown. Packs
  can tint items, layer their art and make an item draw nothing.
- Art up to 32 × 32 now shows on blocks, items and particles in the world,
  not only in menus.
- **Language** in Options lists the languages your resource packs supply.
  VoxelCraft itself ships English, and some screens stay in English.
- **Hide Splash Texts** in Accessibility.

### Chat and text

- Chat, titles, boss bars, scoreboards and item names show colours, bold,
  italic, underlined, struck-through and scrambled text.
- With the chat open, click text to run or suggest a command, copy text or
  show a link, and hover over names, items and advancements for details.
- Command errors are red and show where the command went wrong.

### Locator bar and dialogs

- The locator bar takes the experience bar's place when other players are
  in your world and shows which way they are. Sneaking or wearing a carved
  pumpkin or a mob head hides you. `/waypoint` changes a dot's colour and
  style, and the `locator_bar` game rule turns the bar off.
- Dialogs: data packs and `/dialog` can show screens with text, items,
  buttons, text boxes, sliders and checkboxes. Packs can add them to the
  Game Menu and to the Quick Actions key (G).

### Advancements and statistics

- Java's advancements, in five tabs with its tree layout. Press L or open
  them from the Game Menu. Earning one shows a pop-up and tells the chat.
- Statistics for mining, crafting, fighting, travel and more, from the Game
  Menu, with General, Items and Mobs tabs.
- Every split-screen player has their own advancements, pop-ups and
  statistics, from their pause menu or the controller's Back button.

### Wolves

- Wolves come in Java's nine coats (pale, woods, ashen, black, chestnut,
  rusty, spotted, striped and snowy), each in its own biomes, and pups take
  a parent's coat. Tame wolves wear a dyed collar. Collect every coat for
  The Whole Pack.

### Custom skins

- Put a 64 × 64 (or old 64 × 32) skin image in the `skins` folder beside
  your saves and choose it in Options → Skin Customization, with classic or
  slim arms. LAN players see each other's skins, and each split-screen
  player can choose their own from their pause menu.

### Archaeology

- Nine new pottery sherds, and a pattern on decorated pots for every sherd.
- Suspicious sand in desert pyramids and desert wells, and sherds on trial
  chamber pots. These appear in worlds created with 1.4 or later.

### Commands

- Target selectors (`@p`, `@a`, `@r`, `@s`, `@e` and `@n`) in every command
  that takes players or mobs.
- `/execute`, `/fill`, `/clone`, `/damage`, `/title`, `/tag`, `/particle`,
  `/playsound`, `/recipe` and `/advancement`.
- `/scoreboard`, `/team` and `/trigger`: objectives and their criteria, the
  sidebar, the Tab list and scores under names; teams with colours, friendly
  fire, name tags and collision.
- `/data`, `/execute store` and `/execute if data`, `/summon` with data, the
  `nbt=` selector option and `/bossbar`, with its bars on screen.
- Command blocks (impulse, chain and repeating) and the command block
  minecart, for operators in Creative, with Java's edit screen and timing.
  Controller players can edit them too, and see custom boss bars.
- Functions: `/function` with macros, `/return`, `/schedule`, and the
  `load` and `tick` function tags, from data packs or command blocks.
- `/execute on`, `/execute summon`, `/execute if function` and
  `/execute if predicate`, and the `predicate=` selector option.
- `/item`, `/loot` and `/random`.
- Mobs and other entities can hold scores, and glowing outlines take their
  team's colour.
- `/tp` and `/execute in` can send any player to another dimension; as with
  portals, everyone travels with them.
- The world border, with `/worldborder`: a wall that can grow, shrink and
  move, warns as you near it and hurts you beyond it. Each dimension has its
  own.
- `/tick` to slow down, speed up, freeze or step the game; `/forceload`,
  `/fillbiome`, `/place feature` and `/spreadplayers`.
- `/attribute`, `/ride`, `/spectate`, `/tellraw`, `/msg` (`/tell`, `/w`),
  `/me`, `/teammsg`, `/list`, `/stopsound` and `/stopwatch`, and
  `/execute if items|slots|stopwatch`.
- Attributes now change the game: size, gravity, jump height, step height,
  safe fall distance, attack speed, mining speed and the rest.
- `/compute`, `/swing`, `/waypoint` and `/dialog`; `/place template` for
  structures a data pack supplies; `/execute if biome` with biome tags; and
  item tests on damage, enchantments and custom data in `/clear` and
  `/execute if items`.

### Mobs

- Mobs walk, swim and fly by Java's movement rules, and the remaining kinds
  (illagers, golems, guardians, phantoms, the Wither and others) pick targets
  and act as Java's do.
- Villagers, zombie villagers, wandering traders, rabbits and nautiluses have
  painted details: profession clothes, coats and hats.
- Mobs can wear heads, goats can be milked, and shears take gear off mounts.

### Light and colour

- Grass, leaves and water take each biome's Java colours and blend across
  biome borders. Biome Blend in Video Settings sets how far.
- Smooth lighting uses finer light levels, including on slabs and other
  partial blocks.

### Blocks and items

- Vines grow on several faces of a block and spread as Java's do, bells hang
  from ceilings and walls, and podzol and mycelium show snow.
- Sign text, tipped arrows, lingering potions and drawn bows have sharper art.
- Items in the left hand are held as Java holds them.
- Shulker boxes and other containers can be locked, as in Java.

### New worlds

- Powder snow appears in groves and on snowy slopes, and new worlds have
  Java's kelp, cave vine and vine growth. Existing worlds keep their terrain.

### Fixes

- Saving never writes through a link left in a world folder, and a world
  whose dimension or region folder is a link is refused rather than opened.
- Oversized data pack zips and pack music are refused or cut short instead
  of filling memory, and large data packs load with less memory.
- When the agent server has a token, it compares it in constant time and
  rejects requests that leave it out.

## What's new in 1.0.0 (if you're coming from 0.18.0 or earlier)

### Worlds and saves

- Worlds keep unloaded terrain, block entities and mobs in region files,
  as Java does, and save in the background a little at a time, so memory
  stays flat however far you travel and autosave doesn't stall the game.
- 1.0 opens worlds saved by every version from 0.8.0 on and brings them
  up to date as it loads them. Walls built in older versions get their
  proper posts on load. A world saved by a newer version asks before it
  opens, and an interrupted save never leaves a world half written.
- Arrows, potions, fireworks, fireballs, ender pearls and lit TNT are
  saved with the world, burning ones still burning, even in chunks you've
  left behind.
- Edit World can optimize a world, with Java's backup prompt and progress
  screen.
- Each world has its own Allow Cheats and default game mode, as in Java:
  new Survival worlds start with cheats off, and worlds from earlier
  versions keep commands on. World Options changes both.
- Places where players spend time grow harder over time (Java's local
  difficulty), and parrots on your shoulders are saved with you.

### New worlds: generation 7

- **The End:** Java's islands, small floating islands and return
  gateways, with chorus plants and End cities where Java puts them.
- **The Nether:** Java's surfaces (gravel and lava edges by the lava sea,
  soul sand near it, bare patches in the forests), Java's 37 features and
  the full bastion catalogue, all placed in Java's order, so glowstone
  hangs from bastions and fire sits on fortress floors.
- **The Overworld:** chest minecarts in mineshafts, strongholds placed by
  Java's biome search, ancient cities that cave water can't flood, and
  villages, outposts and camps that keep every building on steep ground.
- **Features:** Java's trees, huge mushrooms, fallen trees, coral reefs,
  kelp, bamboo, ice spikes and icebergs; lush caves with moss, cave vines,
  dripleaves and azaleas; dripstone caves; deep-dark sculk; ores in
  granite, diorite, andesite and tuff; frozen lava springs; the dappled
  forest's orange grass and leaves. Each chunk is decorated in Java's
  order, so trees and plants see each other.
- **Structures:** desert pyramids (with the cellar) and swamp huts are
  Java's own; village doors and beds use each style's wood and colours,
  with flower patches and armor stands; ancient cities and trial chambers
  shape the rock round them; trail ruins are buried; mansions sit on full
  foundations and hide infested stone in their trap room.
- Existing worlds keep the terrain they were created with.

### Portals and travel

- Nether portals are Java's thin plane, with their own sounds, timing and
  purple overlay, and you come out where you stood in the entry portal,
  keeping your view and speed. Spectators pass through without
  travelling, as in Java.
- Mobs, items, projectiles, minecarts and boats go through portals, and
  you can ride a horse, boat or minecart through one. The other
  dimensions run as Java's do: a mob you send through a portal walks on
  in its new dimension for 15 seconds, and an ender pearl keeps flying
  there and brings you across when it lands.
- End portals and gateways use Java's timing; gateways show Java's
  textured beam and cool down between trips. Falling blocks, End
  crystals, armor stands and lit TNT use portals too, and every portal
  cooldown is saved.

### The Ender Dragon

- The dragon flies Java's route tick for tick, lands on the portal to
  scan for players, and flies to the portal to die. Every projectile
  meets it as in Java, and with mob griefing off every block stops it.
- The dragon's wings knock back and hurt players and mobs, and its breath
  hurts mobs too.
- An Ender Dragon spawn egg (Creative or commands) spawns a free dragon.

### Mobs

- Every mob turns its head and body as Java's do and looks at players,
  its work and its target the way Java's does, with each kind's own eye
  height.
- Mobs have Java's hurt cooldown, so a weaker second hit does nothing and
  refused arrows bounce off.
- Zombies break wooden doors on Hard. Zombies, horsemen, camel-husk
  riders and piglins charge with spears.
- Villagers walk to their work and to each other, farm (harvesting,
  planting, composting, bone meal), throw each other food, play the work
  sound of their trade, hold up the trades they show you, shake their
  heads when they've nothing to offer, and wear Java's outfits for their
  biome, profession and level.
- Foxes stalk, crouch and pounce, faceplant in snow, sleep under cover,
  carry items in their mouths and defend the player they trust. Goats
  make Java's long jumps. Camels sit, stand and dash, horses rear and
  graze, and baby piglins ride baby hoglins.
- Every kind has its own baby model with Java's proportions and hitbox,
  and mobs walk, swing, flap, hop, swim and fall over as Java's do.
- Goat horns can be blown, and iron golems, llamas, camels, snow golems,
  phantoms, silverfish, turtles and many more have their own voices.
- Every animal and monster now chooses what to do by Java's own goals.
  Wolves leap and bite; cats sit on chests and beds, curl up on a
  sleeping owner and leave a morning gift; parrots fly as Java's and ride
  on your shoulders; rabbits hop and raid carrot farms; pandas show their
  personalities; bees pollinate, defend their hive and hold grudges;
  sniffers sniff and dig.
- Skeletons strafe and keep to the shade, creepers swell as Java's,
  spiders leap, endermen react to your stare, teleport and carry blocks,
  drowned head for water by day and come ashore at night, witches throw
  and drink as Java's, and blazes and ghasts attack on Java's timing.
  Piglins swap for better weapons and armor.
- Cold and warm cows, pigs and chickens have their own looks and voices,
  and wolves and cats have Java's sound variants. Crowded mobs get
  crushed, and mobs trample farmland.
- In raids, captains wear the banner, vindicators open doors and
  villagers hide in random homes; trades are drawn as Java draws them.

### Items and inventory

- Drag a stack across slots to share it out, double-click to collect, and
  use Java's other inventory shortcuts.
- The off-hand item is drawn in your hand, and bows and crossbows draw
  from either hand.
- Items in slots, in hands, on the ground, in frames and on shelves are
  drawn as Java draws them, with Java's angles and lighting, flat sprites
  for doors, lanterns and redstone parts, and 3D beds, banners and
  shields. Enchanted items glint wherever they are.
- Bundles have their sounds, show their contents and empty out when you
  hold use. F3+H shows advanced tooltips.
- Decorated pots show their sherd patterns, and items can be repaired in
  the crafting grid. Trading uses Java's merchant screen, with its trade
  slots. Held maps take Java's poses.
- Banners and shields list their patterns, the loom shows its result,
  banners can be marked on maps, and a lectern shows its book.

### Blocks and the world

- Stone, grass, sand, dirt, netherrack and the rest turn and mirror at
  random as Java's do; flowers, grass and bamboo sit at Java's small
  offsets; doors, trapdoors, panes, bars, hoppers, lanterns, repeaters,
  comparators, cocoa, cauldrons and glazed terracotta use Java's models.
- Fire has two textures, bells swing when rung, and pointed dripstone
  drips, splashes and has collision.
- Pistons push arrows, falling blocks, End crystals, armor stands and
  every other projectile, and break item frames and paintings. Mobs and
  items land on scaffolding and powder snow as Java's do.
- Farmland dries through Java's eight levels, crops die in the dark, pale
  oaks grow from saplings, and lightning strikes items and vehicles.
- Anvils, beds, brewing stands (with their bottles), campfires, candles,
  chains, crops, lecterns, pistons, signs, scaffolding, dripleaves and
  many more blocks have Java's shapes. Dripleaves face four ways, vines
  hang from ceilings, and saplings grow Java's trees.
- The Nether and the End are lit as Java lights them.

### Combat and effects

- Death messages are Java's: mobs and players by name, "while trying to
  escape", "using [weapon]", falls off ladders and vines, and TNT naming
  whoever lit it.
- Darkness and Night Vision light the world as Java's do. Arrows,
  tridents and other projectiles catch fire, burn as they fly, and light
  campfires and TNT; burning mobs and players show Java's flames.
- Soul Speed, trail ruin archaeology and the End city and mansion loot are
  in.
- Attacks play Java's sounds and sweeps show Java's sweep; mobs with axes
  disable shields; armor makes its own sound when you put it on.
- Poison and Wither respect armor, and the hearts show Java's poisoned,
  withered, frozen and hardcore styles. Splash water puts out fire and
  hurts endermen and blazes. A loaded crossbow shows its arrow or rocket,
  and arrows that hit you stay stuck in you for a while.

### Options and screens

- Entity Distance, Weather Effect Radius, Darkness Pulsing and Java's
  Chat Settings. Chat scrolls back with a scroll bar.
- Difficulty and its lock are on the pause menu's World Options, as in
  Java 26.3, and Create New World's More tab edits the game rules.
- Auto-Jump, Attack/Use Toggle, the Debug Modifier Key and Java's camera
  and view bobbing. LAN guests see the raid bar.
- Skin Customization, Main Hand (left-handed play), the sound output
  device and Sprint Window. The beacon, cartography table, book and sign
  editor screens are laid out as Java's, and menus blend their colours as
  Java's do.

### Art and sound

- Doors, trapdoors, chests, plants, corals, amethyst and more redrawn in
  0.18's style. Composters, brushing, discs and many mobs have their own
  sounds.
- Mobs step and swim with Java's sounds, babies and fish have their own
  voices, and redstone, blocks, trading and mobs' actions play their own
  sounds; all but a handful of Java's captions now appear. Minecarts,
  elytra, bees and guardian beams play continuous sounds, and leaves fall
  from trees.

## What's new in 0.18.0 (if you're coming from 0.17.0 or earlier)

### Blocks and mobs, redrawn

- Stone, dirt, grass, sand, gravel, wood, bricks and tiles, terracotta,
  copper, quartz, purpur, the dyed blocks, ores, Nether and End blocks,
  ice, snow and the workstations are redrawn: 472 textures in all. Stone
  walls no longer show a grid of panels, distant surfaces no longer
  streak, and grass is a calmer green.
- **Mipmap Levels** (Video Settings, 0 to 4) sets how smooth distant
  textures look.
- Every mob has new surface art and hand-drawn detail: faces, eyes,
  markings, and variants you can tell apart, such as a panda's
  personality. Mobs turn and walk smoothly between game ticks.
- Mobs, players, dropped items, experience orbs, minecarts, boats and TNT
  cast Java's soft ground shadows. Turn them off with **Entity Shadows**.

### Text

- A new original pixel font with Java's letter widths, so labels fit as
  they do in Java. It draws accented letters, which you can now type on
  signs, in books, in world names and in searches. Signs written in older
  versions show the same text as before.

### Fog, sky, light and clouds

- Fog, sky colour and lighting follow Java 26.3: fog thickens in rain and
  closes in underwater, in lava and in powder snow; torch-lit rooms take
  Java's warm light and nights are darker.
- Clouds are Java's block-shaped clouds. **Clouds** (Off, Fast, Fancy) and
  **Cloud Distance** are in Video Settings. **Hide Sky Flashes** stops
  lightning lighting up the sky.
- Water ripples keep the block art's pixel grid.

### Screens

- **Creative inventory:** Java's tabs in Java's order, scrolling, search,
  saved hotbars (C + 1–9 to save, X + 1–9 to load) and the survival
  inventory tab with Destroy Item.
- **Spawn eggs** in Creative, 87 of them. Use one on the ground,
  on water, on a spawner or on a mob of the same kind to spawn a baby, or
  load it into a dispenser.
- **The recipe book:** recipes unlock as you pick up their items, as in
  Java. Search, show only what you can craft, and click a recipe to fill
  the grid (Shift for every set). It works for crafting grids, furnaces,
  blast furnaces and smokers, and on controllers, for CLI agents and over
  LAN. The `limited_crafting` game rule works.
- **Java's death screen** with Respawn and Title Screen, and Game Over with
  Spectate World in Hardcore.
- Menus blur the world behind them (**Menu Background Blur**), and
  containers and workstations use Java's panels, slots, progress arrows
  and tooltips.
- **Anvils rename items:** the name box is on the anvil screen, on
  controllers and over LAN.
- The FPS counter is off by default in new installs. Saved options keep
  your choice.

### The title screen and worlds

- A new VoxelCraft wordmark over a turning panorama, with **Panorama Scroll
  Speed** in Accessibility Settings.
- Each world takes an icon from your view once it has loaded, shown in
  Select World. Edit World's **Reset Icon** clears it, and your next
  visit takes a new one.

### Sound

- Blocks have their own sounds: stone, deepslate, tuff, mud, copper,
  amethyst, the woods, candles, sculk and many more each sound different
  when you walk on, break, place or mine them, at Java's volumes and
  pitches.
- Chests, trapped, copper and ender chests open and close their lids, and
  barrels open, with their own sounds, for you and for other LAN players.
- **Closed Captions** show what you hear and which side it comes from, with
  **Text Background Opacity** and **Text Background** options.

### Performance

- Sign text is laid out once instead of every frame, light for newly
  loaded terrain is worked out over several frames instead of all at once,
  and several parts of the game tick cost less.

## What's new in 0.17.0 (if you're coming from 0.16.0 or earlier)

### Redstone in Java's order

- Blocks update their neighbours in Java's order and directions, and
  repeaters, comparators and observers take their turns as Java's do.
  Block update detectors, observer clocks, hopper clocks, item sorters and
  T flip-flops built from Java designs work, and keep working after you
  leave the area, save or restart.
- Every redstone component was checked against Java's: comparators read
  every container correctly, and observers notice fire burning.

### Pistons

- Slime and honey blocks move the blocks stuck to them, so flying machines
  and block-moving doors work. Every block moves, breaks or refuses to move
  as it does in Java: pumpkins and melons break off, for example.
- Pistons push mobs and players. Slime launches them, and honey carries
  them along.
- A short pulse makes a sticky piston spit its block out, as in Java.
- A moving block survives a save part way through its move.

### The crafter

- Craft with redstone: fill the crafter's grid by hand or with hoppers and
  give it a pulse, and it crafts one item and pushes it out of its face,
  into a container if there is one. Click an empty slot to switch it off,
  so hoppers fill only the slots you want. A comparator reads how many
  slots are filled.

### Dispensers, droppers and hoppers

- Dispensers handle items the way Java's do: they put armour, heads,
  saddles and carpets on mobs and players, shear, place shulker boxes and
  pumpkins, fill and empty buckets and bottles, use bone meal and flint and
  steel, light TNT, place boats and minecarts, and more.
- Hoppers pick up items from the area Java's do and move items on Java's
  timing, and every container takes items from the sides Java's do.

### Carts

- The furnace minecart: fuel it with coal or charcoal and it pushes itself
  and the carts in front of it.
- Rails can sit on hoppers, so a hopper under the track empties hopper and
  chest minecarts as they pass.
- Carts push and pick up mobs the way Java's do, slow down on waterlogged
  rails, and roll with their own sounds. A lit TNT minecart doesn't destroy
  the rails it sits on, and burning arrows and fireballs set it off.
- Villagers, wandering traders and golems stay in their cart when you save.

### Containers and workstations

- Furnaces, brewing stands, enchanting tables, anvils, grindstones and
  smithing tables follow Java's rules and costs. Hoppers no longer restart a
  furnace's cooking each time they top up its input.
- Four cases where moving items between containers, hoppers and carts lost
  items or missed a comparator update are fixed.
- On a keyboard, a number key over a container slot swaps it with that
  hotbar slot, and the drop key throws the item from the slot under the
  pointer.

### Sculk sensors

- Sculk sensors and the warden hear many more actions, as in Java,
  including redstone, pistons, dispensers, projectiles, containers and
  doors. A few are still missing (see the known limitations).

### Farms

- Sugar cane grows at Java's rate: it was growing four times too fast.
  Observer and piston sugar cane, pumpkin and melon farms work.

## What's new in 0.16.0 (if you're coming from 0.15.0 or earlier)

### The outer End (new worlds only)

- End cities and End ships on the outer islands, laid out by Java's rules,
  with their treasure chests, shulkers and `/locate`. Each ship carries an
  elytra in an item frame and a dragon head on its bow.
- Chorus plants and flowers grow in the highlands; chorus fruit teleports
  you, and popped chorus fruit makes purpur blocks, pillars, stairs and
  slabs. End rods.
- Shulkers peek, shoot Levitation bullets, teleport, and multiply when hit
  by their own bullets. They drop shulker shells.

### Flight and storage

- All 17 shulker boxes keep their contents when broken, can be dyed and
  washed in a cauldron, give comparator output and can't be nested.
- Elytra glide with Java's flight physics, wear out, are mended with
  phantom membrane, and hurt you if you fly into a wall.
- Firework stars and rockets in every shape, colour and fade, with trails
  and twinkles. Rockets boost elytra flight and can be fired from a
  crossbow.

### The Ender Dragon, again

- Place four End crystals on the exit portal to summon the dragon again,
  through every stage of Java's ritual. Later kills give 500 experience
  and open a new End gateway. The ritual survives saving mid-way.
- The dragon now appears at Java's height, and new worlds' End uses Java's
  spikes, gateways and exit podium.

### The Wither and beacons

- Every mob head and skull, on the floor or on a wall. Wear one to make
  its mob notice you later. Charged creepers blow heads off, wither
  skeletons drop their skulls, and note blocks play the head's mob.
- Build the Wither in any orientation. It charges up, fires skulls,
  armours itself at half health, breaks blocks and drops a Nether star.
  Mobs it kills leave wither roses.
- Beacons with pyramids of every size, coloured beams, primary and
  secondary powers and their own screen. Dispensers place wither skeleton
  skulls where they complete a Wither.

### New worlds: generation 5

- Poplar forests with poplar wood, boats and three colours of leaves;
  shrubs, golden dandelions and shelf mushrooms.
- Sulfur caves with cinnabar, sulfur, sulfur spikes and potent sulfur,
  whose geysers throw you into the air and whose gas causes Nausea. Sulfur
  springs. The sulfur cube, which can be caught in a bucket and eats the
  blocks you feed it.
- Abandoned camps with their loot and the abandoned camp map.
- Strongholds, mineshafts and fortresses built piece by piece the way Java
  builds them, with infested blocks in strongholds and mountains;
  silverfish hide in stone and wake their friends.
- Shipwrecks and ocean monuments rebuilt from Java's rules, with three
  elder guardians in every monument.
- Nether gold ore.

### The conduit

- Build a conduit frame from prismarine to get Conduit Power underwater:
  water breathing, faster mining and clear sight. A full frame attacks
  hostile mobs nearby.

### Fixes

- LAN guests can save long books without being disconnected, and each LAN
  guest hears its own raid horn.
- A dragon ritual started just before saving carries on after reloading.

## What's new in 0.15.0 (if you're coming from 0.14.0 or earlier)

### Raids and illagers

- Vindicators, evokers (with their fangs and vexes, and the blue sheep they
  turn red), ravagers and illusioners (by command only, as in Java).
  Pillagers aim and reload their crossbows the way Java's do.
- Mobs hold weapons and tools and wear armor that count in a fight, and
  mobs that can pick up loot equip what they find.
- Pillager patrols spawn in daylight, led by a captain carrying the
  ominous banner. Pillager captains drop an ominous bottle; drinking it
  gives Bad Omen, which becomes Raid Omen in a village and starts a raid.
- Raids follow Java's waves for each difficulty, with a bonus wave, riders
  on ravagers and the raid bar. Villagers run to shelter when the bell
  rings. Win and you get Hero of the Village: lower prices and gifts from
  the villagers. The `raids` and `spawn_patrols` game rules work.

### Villages and villagers (new worlds only for buildings)

- Villages are built from Java's full set of building pools: profession
  houses with their job sites, decorations, animal pens and abandoned
  villages.
- Villagers trade Java 26.3's default offers, with Java's prices, uses,
  restocks and levelling. They follow Java's daily schedules, gather at the
  meeting bell, spread gossip and remember a cure.
- The wandering trader sells Java's sets, except five offers whose items
  aren't in the game yet.

### Woodland mansions and maps

- Woodland mansions generate in dark forests in new worlds, with their
  rooms, vindicators and evokers, allays in the jail cells, and their loot.
- In worlds created in 0.15.0, the master cartographer sells the woodland
  mansion map. Desert pyramid, warm ocean ruin, buried mineshaft and buried
  ancient city maps exist too.
- Trial chambers and ancient cities have Java's full set of room kinds in
  new worlds.

### Workstations and books

- Stonecutters cut stone blocks one step at a time.
- Looms weave all of Java's banner patterns, including the ten pattern
  items. Shields carry banner patterns, cauldrons wash banners, and raid
  captains carry the ominous banner.
- Cartography tables copy, zoom out and lock maps.
- Write in a book and quill, sign it, and put it on a lectern to read and
  turn pages; a lectern powers a comparator.
- The spyglass zooms in.

### New mobs

- Happy ghasts grow from dried ghasts kept in water. Put a harness on one
  and up to four players can ride it.
- Nautiluses and zombie nautiluses swim in the oceans and take nautilus
  armor. Camel husks roam deserts with their riders, and the parched shoot
  weakness arrows.
- Chickens, cows and pigs come in warm and cold variants. Warm chickens lay
  brown eggs and cold chickens lay blue eggs.

### Items and effects

- Armor trims: the 18 smithing templates and every trim material.
- Spectral arrows make their target glow.
- Frost Walker freezes water into frosted ice.
- Glowing, Levitation, Health Boost, Wind Charged, Weaving, Oozing and
  Infested all act, and the four new potions (Wind Charging, Weaving,
  Oozing and Infestation) can be brewed. Every Java brewing recipe matches.

### Fixes

- A LAN guest's book written from the off-hand is saved in the off-hand.

## What's new in 0.14.0 (if you're coming from 0.13.0 or earlier)

### Structures (new worlds only)

Worlds created in 0.14.0 use a new structure generator. Structures are
placed where Java places them, from Java's pools, and filled with Java's
loot, but the buildings are VoxelCraft's own designs, so a Java seed
won't give you the same village.

- **Villages** in all five styles are assembled piece by piece from town
  centres, streets, houses, farms, pens and lamps. The ground is shaped
  to meet them instead of leaving houses on pillars.
- **Pillager outposts** and **bastion remnants** are rebuilt the same way,
  with their guards, and outposts keep two allays in their cage.
- **New structures:** Overworld and Nether fossils, desert wells, ruined
  portals (in the Overworld and the Nether), buried trail ruins, buried
  treasure on beaches (with the heart of the sea), warm and cold ocean
  ruins with drowned, **ancient cities** deep in the deep dark, and
  **trial chambers** underground.
- **Maps:** empty and filled maps, explorer and buried treasure maps in
  structure chests, and cartographers who sell explorer maps, including
  ones to ocean monuments and trial chambers.
- Newly generated chests in every world fill the way Java fills them.

### Weather and lightning

- Thunderstorms strike lightning. It starts fires, charges creepers, turns
  pigs into zombified piglins, villagers into witches and mooshrooms
  between red and brown, and cleans the age off copper. Lightning rods
  draw strikes and give a redstone pulse.
- Skeleton horse traps appear in storms. Skeleton and zombie horses can
  be ridden.
- Snow piles up in layers during snowfall.

### Farming and bees

- **Melons, pumpkins and beetroots** grow from seeds, with stems that
  attach to their fruit.
- **Bees, bee nests and beehives:** bees pollinate flowers, help crops
  grow and make honey. Collect honey bottles and honeycomb (use a
  campfire to calm them). Honeycomb **waxes copper** and signs, and
  candles can now be crafted.
- **Torchflowers and pitcher plants** grow from seeds that sniffers dig up.

### Animals and mobs

- **New animals:** bats, frogs (three kinds, with tadpoles, frogspawn and
  froglights), pandas with their personalities, polar bears, armadillos
  (brush them for scutes and make **wolf armor**), mooshrooms and
  suspicious stew, ocelots, and village and swamp-hut cats.
- **Copper golems:** build one from a carved pumpkin on a copper block.
  It sorts items out of copper chests into chests nearby and turns into a
  statue as it ages; scrape it with an axe to wake it.
- **The creaking** guards pale oak trees at night, freezes while you look
  at it, and can only be killed by breaking its creaking heart.
  **Eyeblossoms** open at night, and resin makes a new brick family.
- **Allays** collect the items you give them, follow note blocks and
  dance to jukeboxes. A dancing allay given an amethyst shard duplicates.
- **Sniffers** hatch from eggs found by brushing suspicious sand in warm
  ocean ruins.
- **New hostiles:** strays, bogged, phantoms (if you go too long without
  sleep), the **warden** and the **breeze**. Zombies turn into drowned
  underwater and husks into zombies.
- **Brushes** uncover suspicious sand and gravel, which hold pottery
  sherds and other finds.

### The deep dark

- **Sculk sensors** hear vibrations (wool muffles them) and give a
  redstone signal; calibrated sensors listen for one kind.
- **Sculk shriekers** warn you, bring Darkness and, in ancient cities,
  summon the warden.
- **Sculk catalysts** spread sculk where mobs die.
- **The warden** follows sound and smell, attacks with a sonic boom, and
  digs back down if left alone.
- **Ancient cities** hold echo shards, the **recovery compass**, Swift
  Sneak books, disc fragments and music discs.
- **Jukeboxes** play all 22 music discs (with VoxelCraft's own tunes),
  power comparators and make allays dance.

### Trial chambers

- **Trial spawners** call waves that grow with the number of players and
  then cool down for half an hour. **Ominous** trials start when you
  enter with Bad Omen, which becomes Trial Omen; drink an **ominous
  bottle** to get it.
- **Vaults** give each player their own reward for a **trial key**;
  ominous vaults take ominous keys.
- **The breeze** jumps, slides and shoots wind charges, and drops breeze
  rods. Throw **wind charges** to launch yourself.

### Weapons

- **The mace** (heavy core and breeze rod): hit while falling for a smash
  attack that resets your fall. Density, Breach and Wind Burst
  enchantments.
- **Tridents:** throw them, and enchant them with Loyalty, Riptide,
  Channeling or Impaling. Drowned can carry and throw them.
- **Spears** in every material: jab, or hold to charge, and the Lunge
  enchantment.

### Brewing and trades

- Brewing now matches Java's recipes: fermented spider eyes, Weakness,
  Night Vision from golden carrots, Leaping from rabbit's feet, every
  corrupted potion, and **Invisibility** (mobs see an invisible player
  only up close). Slow Falling, tipped arrows and lingering potions are in.
- Nine villager and wandering-trader offers that named the wrong item
  are back.

### Mob gear and new items

- **Mobs wear and drop their gear.** Every mob has Java's eight equipment
  slots with Java's drop chances: zombies can spawn holding an iron sword,
  spear or shovel, armor is enchanted on harder difficulties, Looting raises
  the odds, and what a mob picked up or was given is always dropped.
- **Zombie reinforcements.** Hurt zombies, husks, drowned and zombie
  villagers can call others to help, and about one in twenty is a leader
  with more health that can break doors. Every mob rolls Java's follow-range
  bonus.
- **Endermites** sometimes appear where an ender pearl lands, despawn after
  two minutes, and are hunted by endermen.
- **Chainmail armor** from armorer trades, **copper and netherite horse
  armor**, and **nautilus armor** items (nautiluses come later).
- **Bundles** in seventeen colours, with Java's weight rule, village loot
  and dyeing. **Harnesses** in sixteen colours can be crafted and dyed;
  happy ghasts to wear them come later.
- **Bottle o' Enchanting**: throw it for experience, fire it from a
  dispenser, buy it from clerics or find it in chests.
- **Dyed leather armor**: mix dyes on leather armor at a crafting table and
  wash it off in a cauldron.

### Effects, damage and enchantments

- **Eleven more status effects**: Health Boost, Glowing, Levitation,
  Conduit Power, Hero of the Village, Raid Omen, Wind Charged, Weaving,
  Oozing, Infested and Breath of the Nautilus, with `/effect` support.
  Effects can now be infinite, ambient or hidden, and stack the way Java's
  do. Some (such as Raid Omen) wait for the features that use them.
- **Damage types** follow Java's 51 types and their tags, so armor,
  protection enchantments, Fire Resistance and the damage game rules apply
  to exactly the damage they do in Java, and death messages match.
- All of Java's **enchantment definitions**, with their item and exclusivity
  rules (Soul Speed still isn't in).
- The `forgive_dead_players` and `universal_anger` game rules now work for
  every neutral mob.

### Performance

- Mobs are drawn in one batch on the GPU, and crowded scenes with mobs
  run faster.
- Mobs looking up the biome they're in no longer rebuild terrain, which
  cuts long frames while new land streams in.

## What's new in 0.13.0 (if you're coming from 0.12.0 or earlier)

### New terrain (new worlds only)

- The surface is no longer a heightmap: cliffs overhang, arches and
  overhangs form, and mountain peaks are jagged. Plains and oceans stay
  gentle. Steep faces and the undersides of overhangs show stone (or
  sandstone under sand), and badlands bands run through the cliffs.
- Caves and underground lakes follow the new shape, and caves open onto
  the surface.
- Worlds created before 0.13.0 keep the terrain they had, including the
  parts nobody has explored yet. Only worlds created in 0.13.0 or later get
  the new terrain.

### Underground

- **The deep dark:** far under mountainous ground, a cave biome of sculk,
  sculk veins, sculk catalysts, sculk sensors and sculk shriekers. They
  can be mined and placed, but the sensors and shriekers don't react yet:
  the warden comes in 0.16.
- **Glow lichen** grows on cave walls and gives off light. Shears collect
  it, and bone meal spreads it.
- **Water and lava springs** pour from cave and cliff walls.
- **Large ore veins:** copper through granite and iron through tuff deep
  underground, with blocks of raw copper and raw iron. Dripstone caves
  have bigger copper ore.
- All of this is generated in new worlds only, but the blocks themselves
  work everywhere.

### Trees and plants

New worlds have:

- **Giant spruce and pine trees** in old growth taigas, with podzol and
  coarse dirt around them, and mossy cobblestone boulders.
- **Giant jungle trees** with vines up the trunk and cocoa pods.
- Leaf litter, wildflowers, bushes, firefly bushes, short and tall dry
  grass, cactus flowers and fallen logs.

In every world, four spruce or jungle saplings in a square grow one of the
new giant trees.

### Bubble columns

- Water above soul sand pushes you up, and water above a magma block pulls
  you down. Inside a column you don't run out of air. Columns form in the
  world wherever there's water above magma.

### Off-hand and shields

- **The off-hand slot:** press **F** to swap the held item into your
  off-hand. It shows beside the hotbar and in your inventory. Torches,
  blocks, food and buckets work from it.
- **Flying in creative has moved from F to R.** If you never changed the
  key, your options move it for you.
- **Shields** (planks and an iron ingot): hold right click to block melee
  hits, arrows and explosions from the front. A blocked axe hit disables
  the shield for five seconds.
- **The totem of undying**, held in either hand, saves you from death,
  except in the void or from `/kill`. There's no way to get one in
  survival yet: evokers come with raids in 0.15.

### Fire

- How easily blocks catch fire and burn away now follows Java for more
  blocks: bookshelves, lecterns, composters, hay bales and mangrove roots
  burn, saplings, mushrooms and lily pads don't, and vines and dried kelp
  catch more slowly.

## What's new in 0.12.0 (if you're coming from 0.11.0 or earlier)

### Wood

- Logs, stems and the bamboo block lie along the axis you place them on, and
  an axe strips every log, wood and bamboo block. All nine `*_wood` blocks and
  their stripped forms are in.
- Trapdoors, buttons and pressure plates for every wood, and the polished
  blackstone button and plate.
- **Signs and hanging signs** of all 12 woods, standing, on walls and
  hanging. Write on both sides, colour the text with dyes and make it glow
  with glow ink. Controller players write with an on-screen keyboard, and
  LAN players get the same editor as the host.
- **Shelves** of every wood (three items, swapped with your hotbar, and
  chained three wide) and the **chiseled bookshelf**.

### Stone and minerals

- Polished tuff and tuff bricks; deepslate bricks and tiles; quartz, smooth,
  cut and chiseled sandstone and red sandstone; red nether bricks; end stone
  bricks; mossy stone brick shapes; blocks of coal and diamond; tinted glass.
- Every stairs, slab and wall of those families, and 99 stonecutter recipes
  (the stonecutter screen itself comes later).
- **Slime blocks:** you, mobs and dropped items bounce on them, and walking
  over one is slow.
- Calcite, deepslate and smooth stone stairs, slabs and walls and polished
  granite, diorite and andesite walls aren't in Java, so they can no longer be
  crafted. Blocks you already placed stay.

### Copper

- Every copper block, cut copper, stairs, slab, chiseled copper, grate, bulb,
  door, trapdoor, bars, chain, lantern, chest, lightning rod and the copper
  torch, in all four stages of age. Copper ages slowly; an axe scrapes it
  back. Waxing comes with bees.

### Colour

- **Banners** in 16 colours, standing and on walls (patterns come with the
  loom).
- **Candles** in 17 colours, up to four to a block, lit with flint and steel
  or a Flame arrow, and candle cakes. Candles can't be crafted until bees
  bring honeycomb.
- Wool and concrete stairs and slabs, the straw bed and the 16 cushions you
  can sit on.

### Around the house

- **Item frames** and glow item frames, **paintings** and **armor stands**.
  Arrows knock items out of frames and break frames, paintings, armor
  stands and cushions, and wear down boats and minecarts.
- **Cauldrons** hold water, lava and powder snow, fill from buckets,
  bottles, rain, snow and dripping stalactites, and put out a burning player
  (using up a level).
- **Campfires** and soul campfires cook, hurt, send up smoke signals and can
  be put out and relit.
- Flower pots, decorated pots, coral wall fans, falling and dripping pointed
  dripstone and tilting big dripleaves.
- **Lodestones:** use a compass on one and it points there, in any
  dimension, until the lodestone is broken. **Respawn anchors** charged with
  glowstone set your spawn in the Nether and explode anywhere else.
- **Chests, trapped chests and copper chests** pair into double chests, and
  every player has their own **ender chest**.

### Java's data

- Every recipe, drop, mining speed, fuel, compostable and repair material
  for the blocks and items in the game now matches Java 26.3, apart from
  dyeing leather, repairing in the crafting grid and copying banners.
- Explosions follow Java: blast resistance shields what's behind it, blocks
  drop by their loot rules, and items and experience lying in the blast are
  destroyed.

### Fixes

- A minimised or hidden game window no longer grows by gigabytes of memory
  while chunks load.
- Dropped items slide on ice as far as they do in Java.

## What's new in 0.11.0 (if you're coming from 0.10.0 or earlier)

### Title screen and worlds

- Java's title menu: **Singleplayer**, **Multiplayer**, **Options...** and
  **Quit Game**, with the version and the update button.
- **Select World** lists each world with its name, folder, when it was last
  played, its game mode and the version that last saved it, with a search
  box. Opening a world saved by a newer version warns you first and offers
  a backup.
- **Edit World** renames a world, makes a backup, opens the world and
  backups folders and copies the seed. **Re-Create** starts a new world
  with the same settings, and deleting a world asks first.
- **Create New World** has Java's Game and World tabs.
- Multiplayer and Direct Connection join LAN games.

### Options

- Java's **Options** screen and its **Video Settings**, **Music & Sounds**,
  **Controls**, **Mouse Settings**, **Key Binds** and **Accessibility
  Settings** screens, from both the title screen and the pause menu.
- **Key Binds:** rebind every keyboard and mouse action. Conflicting keys
  are highlighted, and you can reset one key or all of them.
- **GUI Scale** (Auto or a fixed size) changes the menus and HUD at once.
- **Music & Sounds** has a slider for each of Java's sound categories:
  music, jukebox and note blocks, weather, blocks, hostile and friendly
  creatures, players and ambient sounds, under the master volume.
- New options: Brightness, **Max Framerate** (120 by default, as in Java),
  Sneak and Sprint as Hold or Toggle, Scroll Sensitivity, Discrete
  Scrolling, Invert Mouse X and Y, Distortion Effects, FOV Effects, Damage
  Tilt and Java's difficulty lock (saved with each world).
- Render Distance is shown in Java's 16-block chunks.
- **Changed keys:** Sprint is Left Ctrl only (R no longer sprints), / or T
  opens the console (the backtick no longer does), and only [ and ] change
  render distance (- and = no longer do). Rebind any of them in Key Binds.

### Menus everywhere

- Mouse, keyboard (Tab, the arrow keys, Enter and Escape) and a controller
  (D-pad, A and B) reach every button, slider and text box, with visible
  hover and focus.
- Text boxes support selecting, word jumps, copy and paste.
- When a world can't be opened, saved, backed up, renamed or deleted, a
  screen says what happened and what to do. So does a failure to save your
  options when you close Options, leave a world or choose Skip This Version;
  a failure when quitting or pressing F11 is only logged.

## What's new in 0.10.0 (if you're coming from 0.9.0 or earlier)

### Updates in game

- When a new version is published, the title screen shows an **Update to…**
  button in the bottom-right corner. It opens the release notes with
  **Update and Restart**, **Release Page**, **Later** and **Skip This
  Version**.
- **Update and Restart** downloads the new version, checks that it was
  signed by VoxelCraft's release key, backs up all your worlds and options,
  installs it and reopens the game. Nothing downloads until you choose to
  update.
- Backups go to the `backups` folder beside your `saves` folder; the three
  most recent are kept.
- The game asks GitHub for the latest release when the title screen opens.
  It sends only the game's version, nothing about you or your worlds. Turn
  this off with **Options →
  Check for Updates** (from the next launch).

### Safer saves

- A world whose save file can't be read is no longer replaced by a fresh
  world: the game goes back to the title screen and says what went wrong.
- If saving fails, the game tells you instead of only writing it to the log.

## Known limitations

The [requirement inventory](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/requirements.md)
tracks differences from Minecraft Java Edition, including the Java 26.4
and 26.4.1 changes. Here are some you may notice.

- VoxelCraft uses its own world generation and original structure designs.
  The same seed produces different terrain in Minecraft. To see all the
  latest terrain and structures, create a new world.
- Every sound is VoxelCraft's own.
- Some menus still use English when you select a resource pack language.
- Custom dimensions use VoxelCraft's built-in terrain generators and
  biomes. A pack selection that adds dimensions and defines its own
  noise, features or biomes will fail to load.
- Commands and templates support a subset of Java's NBT fields. Check
  the [map-making guide](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/map-making.md)
  before importing a build.
- Click and hover actions on a written book page are saved, but the
  reader cannot activate them yet.
- Enhanced's new effects were mostly checked on Linux. If something looks
  wrong or runs slowly on your Windows PC or Mac, turn that effect off or
  choose Classic, and please report it.
- Mods made for Minecraft (Forge, Fabric, NeoForge, plugins) don't work.
  A mod can't add a new shape or animation for a mob. You install and
  update mods yourself.
- Streaming in new terrain quickly can still cause an occasional long
  frame. If a high render distance runs slowly, lower Render Distance or
  Cloud Distance, or set Clouds to Fast or Off.
- Updating in game works on Windows x64 and Apple Silicon Macs, for copies
  installed by the installer or dragged into a folder you can change, such as
  Applications. A Mac app run straight from the disk image shows a link to the
  release page instead.
- A new version that installs but doesn't start is replaced by the old one
  automatically, on Windows and on a Mac.
- Multiplayer connects to VoxelCraft worlds and servers only. Independent
  travel requires the game to keep the destination level loaded.

## Upgrading and saves

Players on 0.10.0 or later get this version from the title screen. Install
it by hand if you're on 0.9.0 or earlier; later versions then arrive in game.

1.15.0 opens worlds and options saved from 0.8.0 onward. Worlds keep the
terrain generator they were created with. For worlds from before 1.0.0,
the first save moves terrain into region files and keeps the original
`chunks.bin` as `chunks.bin_old`.

**Keep a backup before upgrading.** Quit the game or stop the server and
copy the whole world folder, including its dimension folders. To go back,
restore that copy. Older versions can lose new player and world data,
including guest profiles after the first 32 in versions before 1.11.0.
Versions before 1.0.0 also can't read region files. Versions before 1.13.0
lose the blocks and items of mods, and the list of mods a world was played
with. **Don't open a world of a new type in a version before 1.14.0.** It
makes ordinary hills wherever you haven't built, and the world stays an
ordinary one from then on. Versions before 1.15.0 can't load custom
dimensions or recognise the new map-making blocks.

If you last played before 1.14.0, watch for these changes in older worlds.

- An animal or villager that had grown into a wall steps out of it as the
  world loads. Pens and farms that push mobs into blocks now hurt them.
- Cacti beside a path or a pen hurt the animals that touch them.
- Leaves you placed before 1.14.0 stay.
- Lava in the Nether stays where it is until something beside it changes.
  Then it flows farther than before.

## Installing

These builds have **no verified publisher signature**; Mac downloads are also
**not notarized**. Windows may show a SmartScreen warning. If you trust the
download, choose **More info → Run anyway** when available. Windows Smart App
Control and managed-device policies can block unsigned apps outright.

On Mac, drag the app into Applications and try launching it once. If blocked,
open **System Settings → Privacy & Security → Open Anyway**, then confirm Open.
See [Apple's instructions](https://support.apple.com/en-us/102445).

To install this version over an older one, quit the game, then run the new
Windows installer over the old one, or replace the app in Applications on Mac.
Worlds, options and logs live in `%LOCALAPPDATA%\VoxelCraft` on Windows and
`~/Library/Application Support/VoxelCraft` on Mac, and updating or
uninstalling keeps them.

See the bundled **INSTALL.txt / READ ME FIRST.txt** for controls, migration
from source-build saves and troubleshooting. Checksums are in `SHA256SUMS.txt`,
signed in `SHA256SUMS.txt.sig`.

This game is still in development. Report problems with your OS, GPU, steps
to reproduce and `voxelcraft.log` through
[GitHub Issues](https://github.com/BrendanH18/VoxelCraft/issues).
