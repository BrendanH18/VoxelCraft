# Gameplay guide

[← Back to VoxelCraft](../README.md) · [Development tools](development.md)

## Controls

These are the default keys. Options → Controls → Key Binds... rebinds
every one except Esc, under Java's names and categories, and Sneak and
Sprint can be set to Toggle there.

| Input | Action |
|---|---|
| Mouse | Look (click the window to capture the mouse) |
| W A S D | Move |
| Space | Jump / swim up / fly up — double-tap to toggle flying (creative) |
| Left Shift | Sneak: walk slowly and quietly, never off an edge, and hold on to ladders / fly down |
| Left Ctrl | Sprint |
| R | Toggle flying (creative); the old `F` binding moved so `F` can match Java. With a screen open: Repeat Recipe/Trade (v1.9, Java 26.4's `key.repeatRecipeOrTrade`): the recipe book places its last recipe again (with Shift, every set), and a villager's screen selects its last trade again |
| F | Swap the selected item with the off-hand (controller: D-pad down; CLI/LAN: `swap`) |
| Left / right click | Break / place block (hold to repeat); left click on a mob attacks it; the death screen's buttons |
| Middle click | Pick block (a spectator: open the [spectator menu](#spectators), or use its selected slot) |
| Q / Ctrl+Q | Drop one of the selected item / the whole stack (with the inventory open: from the slot under the mouse) |
| E | Inventory (click to move stacks; creative opens Java's creative inventory, see below) |
| C / X + 1–9 | Creative: save the hotbar to / load it from saved hotbar 1–9 (Save and Load Hotbar Activator) |
| Shift + click | In the inventory: move a stack between the open chest or furnace and the inventory (or between hotbar and main grid); on a crafting result, craft as many as fit |
| Right click on a door or fence gate | Open / close it |
| Shift + right click | With something in either hand, build against a crafting table, furnace, chest, door or gate instead of using it. With both hands empty it is used as without Shift |
| Hold / release right click with a bow | Draw / shoot an arrow (needs arrows in survival) |
| Right click with an off-hand item | When the main hand does nothing with the click (an empty hand, a sword, a block with no place to go), the off-hand item is used: torches and blocks place, food is eaten, a shield is raised |
| Hold right click with a shield | Raise it (blocks after 0.25 s; slows walking like eating) |
| Right click with flint and steel | Start a fire, light an obsidian portal frame or prime TNT (a fire charge primes TNT too) |
| Right click with a bucket | Scoop up a water or lava source / pour it out again |
| Right click with a hoe | Till grass, dirt or a dirt path (with air above) into farmland. Coarse dirt turns to dirt first; rooted dirt turns to dirt and drops hanging roots |
| Right click with a shovel | Flatten grass, dirt, podzol, coarse dirt, mycelium or rooted dirt (with air above) into a dirt path |
| Right click with seeds / bone meal | Sow wheat on farmland / make a crop, sapling, bamboo, moss, patch of grass or sea bed grow |
| G | Toggle survival / creative |
| 1–9, scroll wheel | Select hotbar slot |
| `[` / `]` | Decrease / increase render distance |
| /, T | Open chat. T starts without the slash on LAN. Enter submits, Esc closes, Up/Down browse history, the wheel scrolls seven lines (one with Shift), and Page Up/Page Down scroll a page. See [command suggestions](#command-suggestions) below. |
| Tab | List players (LAN), with their faces and connection bars |
| M | Mute / unmute sound (`--mute` starts muted, `--volume 0..1` sets the master volume) |
| V | Toggle vsync |
| F1 | Toggle HUD |
| F2 | Take a [screenshot](#screenshots) (works over menus and on the title screen too) |
| F3 | [Debug screen](#debug-screen) (on release). Held with another key it is a debug key: F3 + B hitboxes, F3 + F6 the options, and so on |
| F4 | Spectator: the watched mob's view effect on or off |
| F5 | Cycle first-person, behind and front views |
| Not bound | Toggle Cinematic Camera (the mouse turns the view smoothly) and Highlight Players (held, a spectator sees every player's outline); give them keys in Key Binds |
| F11 | Toggle fullscreen; Options → Fullscreen chooses Borderless (macOS native fullscreen Space) or Exclusive (native resolution), and it is remembered |
| Esc | Pause menu (the game pauses): Back to Game, Options..., Save and Quit to Title; Esc again goes back |
| Tab / arrows / Enter, Space in screens | Keyboard navigation in the inventory, containers, workstations, the creative screen and the recipe book (v1.9, Java 26.4's): Tab and Shift+Tab move between groups (each slot section, the recipe book's tabs, search box, filter and page, a workstation's list), the arrows move to the nearest element that way, Enter or Space clicks the focused slot or button as the left mouse button does (with Ctrl, the right; with Shift, a shift-click; hold it and press arrows to drag), and Ctrl+Tab steps through a focused tab bar. The cursor hides while the keyboard is in use, tooltips show under the focused element, and moving the mouse more than 7 GUI pixels or clicking returns to the mouse |

<a id="command-suggestions"></a>

**Command suggestions.** Type `/help` to list the commands you can use.
Try `/help locate` for usage. As you type, use **↑/↓** to highlight a
choice and **Tab** to fill it in, or click a row. The wheel scrolls a
long list under the pointer. Press **Tab** again or **Shift+Tab** to
cycle through alternatives. **Esc** hides the list and gives **↑/↓**
back to history. **Enter** runs exactly what's in the input line.

Click the green coordinates in a `/locate` result to put a teleport in
the input line. Check or edit the destination before pressing **Enter**.
For a structure, `~` keeps your current height.

**Creative inventory** (v0.18; [record](verification/2026-11-23-v0.18-creative.md)).
E in creative opens Java 26.3's creative screen: Building Blocks, Colored
Blocks, Natural Blocks, Functional Blocks and Redstone Blocks along the top
with Saved Hotbars and Search Items at its right end; Tools & Utilities,
Combat, Food & Drinks, Ingredients and Spawn Eggs along the bottom with
Survival Inventory at its right. Each tab lists Java's items in Java's
order (items the game doesn't have yet are left out) in a 9 x 5 grid that
scrolls with the wheel or the scrollbar. Click an item for one, Shift-click
for a full stack, middle-click for a full stack onto an empty cursor, a
number key to put a full stack in that hotbar slot, Q to throw one
(Ctrl+Q a stack); clicking another item or an empty cell with a stack held
deletes it, and Shift-clicking the hotbar clears that slot. T (the chat
key) jumps to Search, where typing filters by name. Survival Inventory
shows the armour, off-hand and inventory with Destroy Item (Shift-click it
to clear the inventory) and the player, who turns to follow the pointer.
Saved Hotbars shows the nine hotbars saved with C + a number key (X + the
number loads one); they are kept per install in `saves/hotbars.txt`.
Controllers page through the item tabs and Saved Hotbars with LB/RB (Y
loads a saved row, X saves it); the CLI agent's `catalog tabs`,
`catalog tab:<id>` and `hotbar save|load 1..9` do the same. Over a bundle
the mouse wheel picks one of its stacks to take out with a right click; on
a controller the right stick picks it (down the next, up the previous) for
X, and the CLI's `bundle <slot> [stack]` takes one out. A stack held on the
cursor hides other items' tooltips, as in Java; a bundle's still shows.

Tooltips show what Java 26.4.1's show (v1.14,
[record](verification/2026-12-22-v1.14-track-6-items-and-tooltips.md)): what
an item does "When in Main Hand:", "When on Chest:" and in the other slots,
with attack damage and speed as you would have them (green), armour,
toughness and knockback resistance (blue) and lowered values (red). Java
leaves Sharpness out of the damage. A potion or tipped arrow lists its
effects with level and time ("No Effects" without any), then "When
Applied:" and what they change. Long names and lines wrap at 170 pixels, as
Java's do. The recipe book's recipes and ghosts have the same tooltips. The
creative Search tab finds items by these lines too.

The survival inventory now uses Java's layout too: armour down the left, the
player beside it, the off-hand under the player and the 2 x 2 grid to the
right. A carved pumpkin goes in the helmet's slot (v1.14): put it there by
hand, with a number key or with Shift-click, since using one sets it down. It shows on
your head and on mobs' and armour stands', keeps endermen calm and gives no
armour; with Curse of Binding it stays on until you die.

Every container screen takes Java's other clicks
([v1.0 final F1 record](verification/2026-11-28-v1.0-final-f1-inventory.md)):
hold a stack and drag across slots with the left button to share it out
evenly, with the right button to put one in each, or (creative) with the
middle button to fill each with a full stack; double-click to gather
matching items onto the cursor; Shift + double-click to move every
matching stack of that part of the screen across. Over a slot, a number
key swaps it with that hotbar slot, F with the off-hand and Q throws one
(Ctrl+Q the stack), on every screen, with nothing held. The middle button
clones a slot's stack in creative on any screen. LAN guests do all of
these; a controller player holds A (shared evenly) or X (one each) with
a stack held and moves the cursor to drag, and double-presses A to gather
or Y to move every matching stack. A bow or crossbow in the off-hand draws when the main
hand's item doesn't use the click, and the off-hand item is drawn in your
left hand, in first and third person.

The world autosaves every two minutes and on exit; "Saving world" shows in
the bottom right corner while it does (Autosave Indicator turns that off).
In bed the chat is open with a **Leave Bed** button; Esc gets up too, and A
on a controller. A line you hadn't sent comes with you, and waits for the
next time you open the chat if you wake first. Switching away from
the window also pauses offline play, unless a screen is open. See [save backups and version compatibility](releases.md#player-data-and-old-saves)
before upgrading or returning to an older build.
A host started with `--agent-listen` keeps
simulating while menus are open. See [hosted agent CLI and console commands](agents.md).

**Options** (Esc → Options..., or Options... on the title screen) follows
Java 26.3's screens with the options VoxelCraft can honour: FOV; Music &
Sounds (Master Volume, a slider per sound category, Narrator/Voice, Closed
Captions); Video Settings
(Max Framerate, VSync, Reduce FPS When, GUI Scale, Fullscreen, Brightness,
Graphics, Improved Fog, Render and Simulation Distance, Clouds, Particles, Mipmap
Levels, Entity Shadows, Entity Distance, Menu Background Blur, Cloud
Distance, Weather Effect Radius, Sun Shadows, Reflections, Rain and Snow,
Edge Smoothing, Autosave Indicator, Attack Indicator, FPS Counter),
Controls (Mouse Settings
with Sensitivity, Scroll Sensitivity, Discrete Scrolling and Invert Mouse;
Key Binds; Sneak and Sprint Hold/Toggle); Chat Settings (Chat: Shown,
Commands Only or Hidden, Colors, Chat Text Opacity, Text Background
Opacity, Chat Text Size, Line Spacing, Chat Delay, Width, the Focused
and Unfocused Heights, Command Suggestions, Reduced Debug Info and Save
Unsent Chats); Accessibility Settings (Closed
Captions, Menu Background Blur, Text Background Opacity and Text
Background, Chat Text Opacity, Line Spacing, Chat Delay, View Bobbing,
Distortion Effects, FOV Effects, Darkness Pulsing, Damage Tilt, Hide Sky
Flashes, Panorama Scroll Speed, Queue Notices), Credits &
Attribution; Check for Updates; and [Mods](mods.md#the-mods-screen), which is
on the title screen too. Render Distance is shown in Java's
16-block chunks. As in Java 26.3, Difficulty and its lock are on the pause
menu's **World Options...** screen, where a change waits for Apply Changes
and locking asks first (Cancel drops the change); a LAN guest sees no
difficulty there. Changes apply immediately and are saved to
`saves/options.txt` inside the
[per-user data folder](releases.md#player-data-and-old-saves) when you
leave the screen; `[`/`]` and V adjust render distance and vsync in game.
`--rd`, `--volume`, `--no-vsync` and the graphics switches below override
saved options for the current session.

A paused game and the menus use little of the computer: they draw a new
picture when you do something, and otherwise only as often as the picture
changes. **Reduce FPS When** also slows a world nobody is playing. AFK, the
default, means 30 frames a second after a minute without input and 10 after
ten minutes; Minimized slows only a minimized window. Select World opens
with your last world selected, so Enter plays it.

### Graphics and visibility

**Enhanced** is the default. Sunlight falls across roofs, trees and
animals, and nearby banks appear in water. **Classic** keeps simpler
lighting and water. Switching presets in Video Settings also sets
Improved Fog to match. Your saved shadow, reflection and smoothing
choices return when you switch back to Enhanced.

| Control | What changes | Session switch |
|---|---|---|
| Graphics | Choose the lighting and water preset. | `--graphics classic\|enhanced` |
| Sun Shadows | Medium by default. High sharpens nearby shadows. Off removes them. If your device lacks support the button reads Unavailable. | `--sun-shadows off\|medium\|high` |
| Reflections | Medium by default. High gives more detail in reflected terrain. Off keeps sky reflections in Enhanced. | `--reflections off\|medium\|high` |
| Improved Fog | Blend the horizon into the sky. Enhanced also softens the distant view from altitude. | `--improved-fog on\|off` |
| Edge Smoothing | Soften diagonal steps in the world while keeping held items and the interface sharp. Off by default. | `--edge-smoothing on\|off` |
| Rain and Snow | Choose 25–100% opacity for falling rain and snow. Weather still affects play. | `--weather-opacity 60` |
| Accessibility → Queue Notices | Wait for space above a container before showing another notice. Each split-screen view checks its own inventory. Off by default. | `--queue-notices on\|off` |

See [the pen, river and inventory examples](verification/2026-12-13-graphics-overhaul.md)
for the same materials in different lighting and menus.

### Custom skins

From v1.5 you can wear your own skin. Put skin images in the `skins` folder
of the [per-user data folder](releases.md#player-data-and-old-saves), beside
`saves/` (for example `~/Library/Application Support/VoxelCraft/skins/` on a
Mac or `%LOCALAPPDATA%\VoxelCraft\skins\` on Windows). The game makes the
folder the first time you open **Choose Skin...**, and that screen shows its
full path. A skin is a PNG file, 64 x 64 pixels as Java's skin files are, or
an old-style 64 x 32 one, which is converted as Java converts it (the left
arm and leg copy the right ones, mirrored). The file must be at most 256 KB
and its name must end in `.png`; other files are listed with the reason they
can't be used.

Options → Skin Customization → **Choose Skin...** lists the files, with
**Default Skin** first. **Arm Model** switches between Classic (4-pixel) and
Slim (3-pixel) arms, and **Reset Skin** goes back to the default skin with
classic arms. The skin's outer layer follows the part toggles above them.
Your skin shows in third person, on your first-person arms and in the
inventory, and LAN players see it too. The choice is saved in `options.txt`
as `skin` (the file name) and `skinModel` (`wide` or `slim`). If the file is
later missing or isn't a skin, the game uses the default skin. Split-screen
players after the first wear the default skin. `--skin <png>` and
`--skin-model wide|slim` choose a skin for one session without saving it.

### Resource and data packs

**Resource packs** change what you see and hear on your own machine.
Put a folder or ZIP containing `pack.mcmeta` in `resourcepacks` next to
`saves`, or use **Options → Resource Packs... → Open Pack Folder**.
Select a pack by its icon and move it with the arrows. Higher packs win.
**Done** applies and saves your choices. The game asks before using an
incompatible format. The current resource pack format is 104.0.

A pack can supply textures, animations, block and item models, sounds,
music, translations and title splashes. Some special models and rendering
properties are still unsupported. To try a pack for one session, use
`--resource-pack <folder or zip>`.

**Data packs** belong to a world. Choose them when creating the world or
put a folder or ZIP containing `pack.mcmeta` in that world's `datapacks`
folder. The current data pack format is 129.0. The game reads recipes,
loot tables, tags, functions, advancements and dialogs. Packs cannot
replace the terrain generator. On a server, the host chooses the packs.

With command access, use `/datapack list` to see the current selection.
For a pack folder called `tools`, use `/datapack disable "file/tools"` or
`/datapack enable "file/tools"`. Use `/reload` to pick up edits and new
packs. A failed reload keeps the running world on the previous selection
and data. The log identifies the problem. Repair the files before
restarting, since the game reads the files on disk when it opens a world.
A bad function or an unused, unreadable tag can be left out individually.

If the world won't open, choose **Back**, fix or move the broken pack
out of `datapacks`, then open the world again. **Safe Mode** can open
an existing world with only the built-in data. Back up the whole save
first. Saving in Safe Mode can lose progress tied to missing packs.
Server operators can use [the same recovery option](lan.md#dedicated-server).
On the next ordinary start the game can discover packs in the folder again.

Packs can supply brewing recipes, change what animals eat and which
blocks support particular plants, and add lore to loot. The
[gameplay tag record](verification/2026-12-21-gameplay-tags.md) lists the
actions that read tags and the remaining exceptions.

### Signs and books

Use an unwaxed sign to edit the side you're facing. Only one player can
edit a sign at a time. A normal edit writes plain text. A map author
can give a sign an action with a command. See the
[sign examples](verification/2026-12-21-sign-interactions.md#authoring-and-use)
for the available actions and who may set them.

A written book can include names and scores. Opening it resolves the
pages once with the reader's permissions. A copy placed on a lectern
resolves at the block. Everyone reading that lectern sees the same page,
and turning it updates the other readers. Picking the book back up keeps
the resolved text.

Map authors can put a book on a lectern or assign loot to a barrel in
one `/setblock` command. An inline tag replaces the stored data, including
any items. Use `/data merge block` for partial edits. Copying a chest
with `/clone` keeps its name, lock and pending loot. Copying a lectern
keeps the book and its open page, and copying a monster spawner its mob
(v1.14). See the
[placement examples](verification/2026-12-21-three-month-build.md#placing-a-block-with-stored-data).

### Creating a world

**Create New World** (Singleplayer) has three tabs. Click a value to go to the
next one, hold Shift to go back, or turn the wheel over it.

- **Game**: the name, the game mode, the difficulty and Allow Cheats.
- **World**: the type, the seed, Generate Structures and Bonus Chest.
- **More**: the game rules and the data packs.

| World Type | What it is |
|---|---|
| Default | An ordinary world |
| Superflat | Flat layers of blocks. **Customize** lists them from the top down and removes one with **Remove Layer** |
| Large Biomes | Biomes four times as wide |
| AMPLIFIED | Enormous mountains, for a fast computer |
| Single Biome | One biome everywhere. **Customize** picks it, with a search box |
| Debug Mode | Every block state in a grid, to look at in Spectator. It's offered while Alt is held, with a mouse or a keyboard |

Superflat's **Presets** has nine worlds to start from, and a box with the
layers and the biome as text. Copy it to share a world, or paste someone
else's and choose **Use Preset**. A layer is `3*minecraft:dirt`, from the bottom
up with commas between, and the biome follows a semicolon.

Hardcore has no Bonus Chest and no cheats. Debug Mode has no structures or
chest, and fixes the game mode and Allow Cheats. What you chose before is back
when you leave either.

**Re-Create** (Select World) fills all of this in from a world you have: its
name, seed, type and layers, modes, switches, game rules and data packs. Java
forgets the type of a Large Biomes, Amplified or Single Biome world here;
VoxelCraft keeps it.

### Menus and frame rate

Menu Background Blur (Java's 0 to 10, default 5; 0 is OFF) blurs the
world and HUD behind the pause menu, Options and the other menus, with
Java's light in-world backdrop over it; inventories and workstations darken
the world instead, and the death screen has its own red backdrop.

A compact FPS counter can show at the top left (Options → Video Settings →
FPS Counter). It is off for a new options file; an existing
`options.txt` keeps whatever it saved. It averages presented frames over
half a second and stays readable in inventories and menus; F1 hides the
HUD, and F3 shows its own frame rate line instead of the compact counter.

<a id="screenshots"></a>

### Screenshots

F2 saves what the window shows, menus, chat and every split-screen view
included, as a PNG in `screenshots/` in the data folder. The file is named
by the date and time, such as `2026-12-22_17.09.31.png`; a second one in
the same second gets `_2`. The game keeps running while it is written. The
chat then says "Saved screenshot as" and the name: click it to open the
picture. Only files the game wrote there in this session open that way. If
the file can't be written, the chat says "Couldn't save screenshot" and why.
On the title screen the message is a toast.

<a id="debug-screen"></a>

### Debug screen

F3 shows Java 26.4's debug screen (v1.14;
[record](verification/2026-12-22-v1.14-track-9-keys-debug-spectators.md)):
the frame rate, your position, the server's tick time, memory, the settings
that cost the most and the computer's parts. While it shows, the crosshair
is three short lines for east (red), up (green) and south (blue).

![The F3 debug screen](images/debug.jpg)

**Debug Options** (F3 + F6) lists every entry the game has data for. Each is
OFF, In Overlay (while F3 shows) or Always. The search box filters the list,
and the profile buttons go back to Java's Default or Performance choice. Biome,
light, day, difficulty, what you look at, mob counts and the like are there,
off until you want them. So are two entries of this game's own,
`player_state` and `world_state`, with the health, movement, weather and seed
lines of the older screen. The choice is kept in `debug-profile.json` in the
data folder. GUI Scale at the bottom sizes the F3 text alone.

These keys work with F3 held, over any screen except Key Binds while it
waits for a key, and can be changed there under Debug, to mouse buttons too:

| Key | What it does |
|---|---|
| A | Rebuild every chunk's picture |
| B | Hitboxes: each entity's box, its eye level (red) and where it looks (blue) |
| C | Copy your place as a `/execute in ... run tp` command |
| D | Clear the chat |
| G | Chunk borders |
| H | Advanced item tooltips: durability, id and component count |
| I | Copy the block or entity you look at as a `/setblock` or `/summon` command, with its data when you may use such commands |
| N | Switch to Spectator, and back to the mode before, which a world remembers |
| P | Pause when the window loses focus, on or off |
| S | Save the textures the game makes itself to `screenshots/debug` |
| T | Reload the resource packs |
| V | The version, protocol and pack formats, in the chat |
| F4 | The game mode switcher: keep F3 held, press F4 for the next mode or point at one, and let F3 go |
| F6 | Debug Options |

N and F4 need permission to use `/gamemode`. The `reduced_debug_info` game
rule, or Reduced Debug Info in Chat Settings for you alone, takes away
hitboxes, chunk borders, C, I and the entries that say where you are.
Hitboxes, chunk borders and the F3 text are on the keyboard player's view;
as in Java, a controller has none of these keys.

<a id="spectators"></a>

### Spectators

A spectator flies through everything, and only other spectators see one, as
a faint head. The screen is bare: no hotbar, hearts or hand, and a crosshair
only over something a click works on, such as a chest (v1.14,
[record](verification/2026-12-22-v1.14-track-9-keys-debug-spectators.md),
[leftovers](verification/2026-12-23-v1.14-leftovers-spectators.md)).
Hardcore's Spectate World leads here too.

- **The menu.** A number key or the middle button opens a bar where the
  hotbar was. Its first two slots are Teleport to Player and Teleport to Team
  Member; press a slot's number to select it and again to use it, or turn the
  wheel and middle-click. Arrows turn the pages of a long list, and the ninth
  slot closes the menu. Left alone for five seconds, it fades away.
  Players who are spectators can't be gone to.
- **The wheel** changes your flying speed while the menu is closed, from a
  standstill to four times the usual. Another game mode, another dimension
  or a respawn puts it back.
- **Looking inside.** Right-click a block, chest cart, hopper cart or chest
  boat that has a screen to look into it. You can take, move and change
  nothing, no lid opens and nobody hears it, and a chest whose loot hasn't
  been made yet stays shut. An ender chest, an empty lectern and a donkey
  show you nothing. Your own inventory opens too.
- **Portals.** Flying through one does nothing, but a right-click goes
  through it: a Nether portal if there is a portal on the other side, an End
  portal, and an End gateway. A split-screen player shares the host's level,
  so only a gateway takes it.
- **Another's eyes.** Left-click a mob, a player, a cart, a boat, an item
  frame or other decoration, lit TNT, an End crystal, a falling block, a
  large fireball, a wind charge, a shulker's bullet or the dragon to see what
  it sees, and click again to go on to another. Through a player you also
  see their speed and drawn bow in the width of the view. Sneak to let go;
  the view ends by itself when the thing does or the player dies. A player
  who goes to another dimension takes you along, but not a split-screen
  player, who shares the host's level. A creeper sees in
  green squares, a spider through many eyes, and an enderman in reversed
  colours; F4 turns that off. When a player you watch goes to another
  dimension you go there too, and let go of them.
- **Highlight Players**, once it has a key, outlines every player while held.

LAN guests can do all of this. On a controller, LB and RB open the menu and
move along it, LT uses the selected slot, and RT sees through what you look
at. A CLI agent in Spectator mode uses `attack` for the same click, and
`/spectate` and `/tp` for the rest.

## World and survival features

- Infinite terrain from y=-64 through y=319, with climate-driven forest,
  mountain, river and ocean biomes, including cherry groves, mangrove swamps,
  bamboo jungles and pale gardens. Cheese, spaghetti and noodle caves open
  into aquifers, lush caves and dripstone caverns. Ocean beds grow kelp,
  seagrass and coral; aquatic plants hold water in their cells. Grass and
  leaves blend their colours across biome borders. Trees include oak,
  birch, spruce, acacia, jungle, dark oak, mangrove, cherry, pale oak and
  azalea. Cold seas and rivers freeze over; ice is slippery and broken ice
  turns back into water. New [Overworld structures](overworld-structures.md)
  include pyramids, temples, huts, igloos, outposts, shipwrecks, ocean ruins
  and monuments, with seeded loot and `/locate structure` support.
- [Superflat worlds](overworld-terrain.md#superflat-worlds) are made of
  layers of blocks. Java's nine presets, from Classic Flat to The Void, have
  their own biome, structures and features, and any list of layers up to the
  height limit works. A new world starts on dry ground near the origin, no
  animals come with the land, slimes appear in slime chunks by day, and the
  air only darkens at the very bottom of the world. The command line and a server's
  `level-type` make one ([options](development.md#screenshots-and-scripted-scenes),
  [server](lan.md#serverproperties)).
- Farming and growth, driven by Minecraft-style random block ticks in the
  chunks within 128 blocks (each block is picked about once a minute).
  Breaking tall grass sometimes drops wheat seeds; till grass or dirt with
  a hoe and sow them on the farmland. Farmland keeps Java's moisture 0–7:
  water within 4 blocks (at its level or one above) or rain on it soaks it
  to 7 and turns it dark, and without either it dries one level per random
  tick. Wheat grows through 8 stages in light 9 or more, about twice as
  fast on moist farmland (any moisture above 0), and ripe wheat drops
  wheat and 1-4 seeds (unripe wheat just its seed). Crops need light 8 to
  be planted and break when a neighbouring block changes while they're
  darker than that. Bare dry farmland, and farmland under a solid block,
  turns back to dirt, and jumping or falling onto farmland can trample it. Leaves drop their tree's
  sapling (1 in 20, jungle 1 in 40; oak leaves also apples, 1 in 200);
  planted on any soil, saplings grow into trees.
  Nether wart planted on soul sand ages through 4 stages (1 in 10 random
  ticks, in any light, ignoring bone meal); ripe wart drops 2-4, unripe 1.
  Sugar cane grows up to 3 blocks tall, and must be planted on grass, dirt
  or sand beside water. Like Java's, its top block ages one step per
  random tick and grows a new block on the 16th (2026-11-23). Grass spreads
  to lit dirt nearby and dies under blocks. Bone meal advances a crop 2-5
  stages, sometimes grows a sapling at once, and sprouts short grass, tall
  grass and the biome's own flowers around a grass block. It spreads moss
  and pale moss with their plants, makes short grass and ferns tall, and
  short dry grass tall in its own cell (v1.14; tall dry grass was two blocks
  high before), and adds one or two stalks to bamboo. Used on a block under
  water, it grows seagrass on the bed around, and corals too in a warm
  ocean. A dispenser does the same in the water in front of it. Crops and saplings
  grow with open sky or block light of at least 9, including torchlight
  under a roof. Crops sample their own
  cell; saplings sample the cell above. Skylight still uses an open-sky
  approximation.
- [Leaves, cactus, bamboo, ice and paths](verification/2026-12-22-v1.14-track-2-leaves-and-growth.md)
  follow Java's rules (v1.14). Leaves more than 6 blocks from a log, counted
  through other leaves, fall away one by one on random ticks after the log
  or leaf that joined them goes, and never at `random_tick_speed` 0. Leaves
  you place stay. So do leaves that never had a log, such as hedges in
  older worlds, until a log near them goes. A cactus stands on sand or
  another cactus, with nothing solid and no lava beside it; it grows to 3
  blocks and may flower. A block placed beside it breaks it. Its sides are a
  pixel in from its cell, so it hides nothing beside or under it and lets
  light by. Bamboo grows to
  12 to 16 stalks. Ice melts in block light above 10. A dirt path turns to
  dirt under a solid block, but not under a fence gate.
- Tall grass, ferns, dandelions, poppies and blue orchids (flowers grow in
  patches), dead bushes in deserts and badlands, sugar cane along the
  water, pumpkins on the plains and melons in jungles. Plants are
  drawn as two crossed planes, break instantly, need soil (any kind of dirt,
  podzol, moss, mud or farmland)
  beneath them and pop off when it goes. Water washes them away, but not
  sugar cane. Bamboo stands on sand and gravel too, and the Nether's fungi, roots
  and sprouts on nylium and soul soil. Torches and soul torches stand on the floor or lean from the side of
  a full block, whichever was clicked, and break and wash away the same way.
  Clicking tall grass with a block replaces it
- Weather, like Minecraft: rain and thunder run on independent timers with
  Java's `ServerLevel` ranges (clear spells of 10 to 150 minutes, rain of 10
  to 20 minutes, storms of 3 to 13 minutes, a thunder level that only shows
  while it rains) and fade in or out over 5 seconds. The day lasts Java's
  24000 ticks (20 minutes). Rain falls as snow in cold
  biomes and on high ground (as in Java, biomes cool from 17 blocks above
  sea level up: y = 80 in a Default world), and not at all in deserts,
  savannas and badlands. It greys and darkens the sky and clouds and draws
  the fog in (Java 26.3's weather layers and rain fog), hides the sun, moon and stars,
  stops at the first block overhead, waters
  farmland under open sky, keeps zombies and skeletons from burning, and
  can be heard drumming on the roof. The time of day and the weather are
  saved with the world
- Torches give off light level 14 (glowstone 15)
- Flood-fill sky and block light with smooth lighting and ambient occlusion
- Day/night cycle with a procedural sky: square sun and moon, sunset glow,
  rotating stars. Sky, fog and cloud colours, fog distances and clouds follow
  Java 26.3 (v0.18 Track 8): each biome's sky, fog and water fog colours
  blended around the eye, the day timeline, rain and thunder, the lava,
  powder snow, water, Blindness and Darkness fogs, and Java's flat (Fast)
  and block-shaped (Fancy) clouds drifting east, with the Clouds, Cloud
  Distance and Hide Sky Flashes options ([atmosphere record](verification/2026-11-23-v0.18-atmosphere.md)).
  Darkness also darkens the lightmap as Java's client does: it fades in and
  out over 22 ticks, lowers the Brightness option by its blend and takes a
  pulse of up to 0.45 off every light level every four seconds, so dim
  places go black while daylight and torchlight stay lit ([v1.0 gap Track 1](verification/2026-11-27-v1.0-gap-track-01-effects-damage.md))
- Flowing water: falls, spreads up to 7 blocks and only toward the nearest
  drop, dries up without a source, and forms infinite sources; lowered
  surfaces. A hole dug under a stream takes water from it and leaves what
  lies beyond
- Lava: flows like water but slower, as Java's: in the Overworld and the
  End a step every 1.5 s, 3 blocks from its source, turning toward a drop
  2 blocks away; in the Nether a step every 0.5 s, 7 blocks, toward a drop
  4 blocks away. Lava that was already lying in a saved world stays as it
  is until a block beside it changes; a spring in new ground starts to run
  as soon as it loads. It glows (light 15), fills caves below y = -54
  and some deep aquifers, burns players (4 damage every
  0.5 s) and mobs, and can be swum through with an orange haze. Where lava
  meets water a source hardens into obsidian, flowing lava into
  cobblestone, and lava pouring onto water turns it to stone. Lava over
  soul soil beside or under blue ice turns to basalt
- Blocks that hurt, players and mobs alike (v1.14, by Java 26.4.1's
  rules): a cactus takes 1 from whatever touches it, breaks boats and
  minecarts and destroys dropped items; a grown sweet berry bush takes 1
  from whoever moves in it, but not from foxes and bees, and slows mobs as
  it slows players; a magma block takes 1 from whoever stands on it
  without sneaking, on its edge too; a lit campfire takes 1, a soul
  campfire 2. Fire Resistance and Frost Walker boots stop magma and
  campfires. A body with its head in a solid block suffocates, 1 every
  0.5 s: falling sand and gravel can bury a player, and make traps for
  mobs. Leaves, glass and single slabs smother nobody
- A monster spawner shows the mob it makes, turning in its cage, faster as
  the next one comes near, while a player is within 16 blocks, and the bars
  behind it show (v1.14). A spawner put down new is an empty cage until a
  spawn egg is used on it.
  Food on a campfire lies where it was put, and guests see it too
- The void: under each dimension lies nothing. 64 blocks below its lowest
  block (y = -128 in the Overworld, y = -64 in the Nether and the End) the
  void takes 4 every 0.5 s from every living thing, in Creative too, and no
  totem or armor helps. Items, boats, minecarts and other loose things are
  gone there. The Overworld's and the Nether's bedrock keeps you out until
  you break it in Creative
- Fire: flint and steel lights empty space on a solid top or beside
  flammable blocks; successful uses spend one durability. Animated flames
  give off light level 15, spread through wood, leaves, wool and plants,
  and prime TNT with its normal four-second fuse. Fire burns out as it
  ages or loses its fuel; netherrack stays lit indefinitely, even in rain.
  Exposed rain and flowing water extinguish ordinary fire. Lava can start
  fires near combustible blocks. Players and mobs keep burning after
  leaving fire (8 seconds) or lava (15 seconds), until water or rain puts
  them out; zombified piglins resist both. Fire destroys dropped items,
  and burning blocks leave no loot. Punch fire to put it out, or replace
  it with a block. Fire ages survive saving and chunk reloads
- Bubble columns: water sources directly above soul sand lift entities and
  those above magma blocks drag them down, as in Java. The column runs up
  through every water source above its base, forms again when the base or
  the water changes (a 0.25 s step), and turns back into water when the
  base goes. Players, mobs, dropped items and boats are pushed (up to 0.7 / 1.8
  blocks per tick inside / at the surface of an upward column; 0.3 / 0.9 down),
  lose their fall distance, and a player whose eyes are in a column keeps
  and refills their air. Buckets, sponges and waterlogging treat it as a
  water source. See [the v0.13 carried items](verification/2026-10-30-v0.13-carried.md)
- Fire spreads and burns out by the rules in
  [that record's flammability table](verification/2026-10-30-v0.13-carried.md#flammability-table);
  netherrack and magma blocks burn forever (bedrock too in the End)
- Sand and gravel fall when unsupported, as free-moving blocks that land
  on the first solid block (replacing grass, leaf litter, one layer of snow
  and fluids in the way). In a cell that something else keeps they break into
  an item, and what was there stays: a torch, a flower, a rail, redstone, a
  pressure plate or a sign, and whatever is lower than a block, such as a
  slab, a carpet, soul sand, a chest or two layers of snow. Concrete powder,
  anvils and the dragon egg do the same. A cobweb holds them back, and water
  takes the harm out of a falling anvil. Knocking out a column's base drops
  the whole column. Sand and gravel that hang in the air in a cave or under a
  desert stay there until something changes beside them, then come down, one
  after another
- Walking, swimming and flying with AABB collision
- Nine mobs with Minecraft-style animated box models (see [Mobs](#mobs)):
  pigs, cows, sheep and chickens wander in herds and panic when hit;
  zombies, skeletons, creepers and spiders hunt at night. Skeletons shoot
  arcing arrows that stick in blocks, creepers hiss, swell and explode
  (blowing a crater in the world), spiders climb walls. Mobs avoid tall
  drops, float in water, flash red when hurt and topple over when killed;
  killing one drops its loot. All mobs,
  arrows and explosion smoke are drawn in a single draw call
- Survival and creative modes: timed block breaking with crack overlay,
  drops, a 36-slot inventory with stacks, and Java's tabbed creative
  inventory
- Crafting: a 2x2 grid in the survival inventory and a 3x3 grid at a
  crafting table (right-click it). Shaped recipes work anywhere in the
  grid and mirrored; click the result to craft one, and leftovers return
  to the inventory when the screen closes (thrown out if it's full).
- Recipe book (v0.18, Java 26.3's): the green book button beside the 2x2
  grid, the crafting table's grid and the furnace, smoker and blast furnace
  opens it to the left of the screen (over it on narrow windows). Recipes
  unlock as in Java: picking up an ingredient or the item, ten filled
  inventory slots (the chest), entering water (boats), crafting or smelting
  the recipe, and the crafting table from the first tick; a "New Recipe(s)
  Unlocked!" toast shows them and the book highlights them until seen. Tabs
  hold Java's categories (the compass tab shows all), the search box (or T)
  filters by name, and the filter button switches between "Showing All" and
  "Showing Craftable" (Smeltable, Blastable, Smokable). Red buttons lack
  ingredients; buttons with a shadow hold several recipes (right-click for
  them). Clicking a recipe moves one set of ingredients from the inventory
  into the grid (again for one more, shift for every set the items allow);
  without the items it shows a ghost of the recipe in the grid. R (Repeat
  Recipe/Trade) repeats the last recipe (v1.9; Java 26.4 moved it from
  Enter and Space). The book's open and filter state and the
  known recipes save with the player. With `/gamerule limited_crafting
  true` only unlocked recipes craft.
  Recipes: planks (each log makes its own kind; any planks work in
  recipes), sticks, crafting table, chest (8 planks in a ring), torches
  (coal or charcoal over a stick), bread (3 wheat in a row), bone meal (from
  a bone), sandstone, wool (from string), clay and bricks (4 clay balls or
  bricks), melon slices (from a melon), bows (3 sticks and 3 string),
  arrows (flint, stick and feather; gravel drops flint 1 time in 10), and pickaxes, shovels, axes,
  hoes and swords in wood, stone, iron, gold and diamond
- Tools follow Minecraft's mining rules: a block takes its hardness x 1.5
  seconds to mine with something that can harvest it and x 5 otherwise,
  divided by the tool's speed when it's the right kind (pickaxe for stone
  and ores, shovel for dirt, sand and gravel, axe for wood). Stone and ores
  only drop with a pickaxe of a high enough tier: wood or gold for stone
  and coal, stone for iron, iron for gold and diamond, diamond for
  obsidian. Stone by hand takes 7.5 s; with a wooden pickaxe 1.1 s, down
  to 0.19 s with gold. Tools lose 1 durability per block (swords 2) and 1
  per hit (other tools 2), and break when worn out. Melee damage comes from
  the held item: a fist 1, swords 4 (wood, gold) to 7 (diamond), axes,
  pickaxes and shovels less. Hitting while falling is a critical hit for
  1.5x damage
- Slabs: three stone, cobblestone, planks, sandstone, bricks or nether
  bricks in a row make six half-height slabs that mine like their full
  block. Placing a slab on top of the same slab makes the full block
- Stairs: six of the same blocks in a staircase make four stairs (stone,
  cobblestone, planks, sandstone, bricks or nether bricks). The low step
  faces you as you place them. You walk up slabs and stairs without
  jumping (step height 0.6, as in Minecraft), and mobs do too. Slabs and
  stairs keep sky and torch light out, so a slab roof shades the room below
- Fences (planks, stick, planks in two rows: 3) join up with each other,
  gates and solid blocks, and are 1.5 blocks tall to anything trying to
  jump them, so they pen animals in. Fence gates (stick, planks, stick in
  two rows) open with a right-click, swinging away from you
- Doors (6 planks in two columns: 3) stand two blocks tall on a solid
  block; right-click to open or close them. Breaking either half breaks
  both
- Ladders (7 sticks in an H: 3) hang on the side of a solid block and fall
  off when it's removed. Walk into one or hold Space to climb, hold Shift
  to hold on; ladders break falls
- Scaffolding and powder snow treat mobs, dropped items, experience orbs,
  primed TNT and armor stands as Java's `EntityCollisionContext` does
  (v1.0 final F7): anything whose feet are above a scaffolding block
  stands on it, and inside one it sinks to the top of the block below (or
  an unstable bottom block's rim), so an item dropped in a scaffolding
  tower settles a level down instead of popping out of the top. Powder
  snow holds up only rabbits, endermites, silverfish and foxes
  (`powder_snow_walkable_mobs`), mobs and armor stands wearing leather
  boots, falling blocks, and anything that has fallen more than 2.5 blocks
  (for a moment, on a 0.9-high shape); other mobs and items sink through
  it. Items track their fall distance for this (not saved); orbs, TNT and
  armor stands count it as zero, so they sink straight in after a long
  fall where Java first rests them a tick on the 0.9 shape
- Walls saved before posts were stored (v0.8 and older loaded every wall
  with its post up) get the post Java's `WallBlock` gives them as their
  chunk is first read from an old world's `chunks.bin`, without waiting
  for a neighbour to change (v1.0 final F7). A wall beside a never-edited
  chunk that hasn't loaded yet keeps its post until a neighbour changes
- TNT (5 gunpowder and 4 sand in a checkerboard): light it with flint and
  steel and it hops out of its block, flashing white and swelling for 4
  seconds before a blast stronger than a creeper's (power 4). TNT caught in
  a blast goes off within a second and a half, so stacks chain. Explosions
  hurt through armor, knock you back and drop some of what they destroy.
  As in Java, TNT remembers who lit it (with flint and steel, a fire charge
  or a burning projectile, or by a blast they were behind): a death in its
  blast reads "was blown up by" them, and the mobs it kills count as that
  player's; TNT lit by fire, redstone or a dispenser "blew up"
  ([gap Track 8e](verification/2026-11-28-v1.0-gap-track-08e-fire-tnt-credits.md)).
  Flying projectiles and primed TNT are saved with the world, burning ones
  still burning
- Buckets (3 iron ingots in a V, stack to 16): right-click a water or lava
  source to fill one and right-click a block to pour it out next to it.
  Creative keeps its empty bucket. A lava bucket smelts for 1000 s and
  leaves the empty bucket behind in the furnace
- Bows: hold right-click to draw (fully drawn after 1 s; the bar under the
  crosshair turns gold and the view zooms in a little) and release to
  shoot. A full draw deals 6 damage plus a random critical bonus of up to
  4; weaker draws fly slower and hit softer. Arrows arc, knock mobs back,
  stick in blocks and drop out when the block is broken. Walk over a stuck
  arrow to pick it back up (arrows shot in creative can't be collected).
  Bows have 384 uses
- Furnaces (8 cobblestone in a ring): right-click to open; put something
  to smelt on top and fuel below. Each item takes 10 s (200 ticks); coal
  and charcoal burn 80 s, logs, planks, crafting tables and chests 15 s,
  wooden tools 10 s and sticks 5 s, Java 26.3's full fuel list. Smelts iron
  and gold ore into ingots, sand into glass, cobblestone into stone, logs
  into charcoal, clay balls into bricks, clay into terracotta and raw meat
  into cooked meat. Smokers (food) and blast furnaces (ores and metal gear)
  cook twice as fast and burn fuel twice as fast. Timing follows Java's
  furnace tick for tick: an unfuelled furnace loses progress two ticks per
  tick, and changing the input item starts it over. A burning furnace glows
  (light 13) and smokes at its mouth, keeps smelting with its screen closed
  while its chunk is loaded, and is saved with the world; breaking one drops
  its contents
- Items beyond blocks, each with a procedurally drawn icon: sticks, coal,
  ingots, diamonds, food, mob materials, and pickaxes, shovels, axes, hoes
  and swords in five tiers with durability bars. Coal and diamond ore drop
  their items
- Survival health: 10 hearts, fall damage (1 per block beyond 3; water
  breaks falls; landing on an upward pointed dripstone tip adds 2.5 blocks
  and doubles it, "impaled on a stalagmite"), 15 s of air then drowning, a red hurt flash and shaking
  hearts. Dying shows
  Java's death screen ("You Died!", the cause and your score); everything
  you carried drops where you died. After a second its Respawn button
  brings you back at your bed or the world spawn with full health, and
  Title Screen asks "Are you sure you want to quit?" first. In Hardcore it
  says "Game Over!" and offers Spectate World (respawn as a spectator) and
  Title Screen, which leaves without asking. Escape does nothing there, and
  the game keeps running behind it. With `immediate_respawn` on you respawn
  at once, in Hardcore as a spectator. Creative is immune to damage.
  Health and air are saved with the world
- Beds follow Java 26.4.1 (v1.14 Track 4, [record](verification/2026-12-22-v1.14-track-4-nights.md)).
  Using one within 3 blocks, with nothing solid over it, makes it your
  respawn point at any hour ("Respawn point set" in chat). You lie down
  only when it is dark, from a little after sunset (tick 12523 on a clear
  day) or in a thunderstorm at any time, and, outside Creative, with no
  monster within 8 blocks across and 5 up or down. Slimes, phantoms and calm
  zombified piglins don't count. Falling asleep takes 100 ticks while the
  view darkens; then it is the morning of the next day and the rain stops.
  A hit, a jump or daylight gets you up, and so does leaving the game, so you
  come back beside the bed. A villager asleep in the bed is turned out first.
  With other players, `players_sleeping_percentage` of those in the Overworld
  must sleep, wherever the host is
- Hunger, like Minecraft: 10 drumsticks plus a hidden saturation buffer
  (5 at spawn). Exhaustion from sprinting (0.1 per block), swimming (0.01
  per block), jumping (0.05, 0.2 sprinting), mining (0.005), attacking
  (0.1) and taking damage (0.1) costs a point of saturation, then food,
  every 4. Health regenerates half a heart every 4 s from 18 food (costing
  6 exhaustion), or every 0.5 s with a full bar and saturation left; an
  empty bar starves you down to half a heart. You can't sprint at 6 food or
  less. Hold right-click with food for 1.6 s to eat (not when full); the
  Eating indicator below the crosshair shows the bite's progress. The hunger
  bar shows on the right above the hotbar, with air bubbles above it.
  Creative players don't get hungry. Hunger is saved with the world
- Break, place and pick blocks, with a selection outline and hotbar
- Chests (8 planks in a ring): right-click to open 27 slots of storage
  above your inventory. Their contents are saved with the world and drop
  when the chest is broken. Chests and furnaces face you when placed.
  If a chest has a pending loot table, opening it rolls the contents
  once. A hopper, comparator or item command can get there first.
  Spectators can view a filled chest but can't trigger a pending roll
  or move items. A shulker box with pending loot shows a tooltip hint.
- Dropped items, like Minecraft's: mined blocks, mob loot, furnace
  contents, plants that pop off or wash away, and a third of what an
  explosion destroys drop as small spinning blocks or item icons (extra
  copies for bigger stacks). They fall, slide, float up in water, burn in
  lava, merge with matching stacks nearby, and vanish after five minutes
  (the timer stops while their chunk is unloaded). Walk over them to pick
  them up (thrown items wait 2 s first). Q drops the selected item, Ctrl+Q
  the stack; clicking off the inventory window throws the held stack (right
  click: one item). Items that don't fit when a crafting screen closes are
  thrown out. Dropped items are saved with the world
- Experience, like Java Edition: coal, diamond and nether quartz ore (when
  harvested with the right pickaxe), killed mobs (5 for monsters, 1-3 for
  animals) and smelting drop glowing orbs that shimmer between yellow and
  green. Furnaces store what they smelt (0.7 per iron ingot, 1 per gold
  ingot or diamond, 0.35 per cooked meat, 0.1 for most blocks), recipe by
  recipe, and release it when you take from the output slot or break the
  furnace (each recipe's fraction rounds up by chance); a hopper emptying
  the output takes no experience and leaves it stored. Orbs drift
  toward the nearest player within 8 blocks, merge with same-sized orbs,
  burn in lava and fire, and vanish after five minutes. You absorb one orb
  every two ticks, with a ding, and a fanfare plays every five levels. The
  level curve is Java's (7 points for level 1, then 2L+7, 5L-38 and 9L-158).
  The green bar above the hotbar shows progress and the level. Dying drops
  7 points per level (at most 100) and loses the rest; the death screen
  shows your score. `/xp add|set <n> [points|levels]` and `/xp query`
  change it from the console. Experience and orbs are saved with the world
- Status effects, as Java has them: speed and slowness (+20% / -15% speed
  per level), strength and weakness (+3 / -4 melee damage per level),
  instant health and damage (4 / 6, doubling per level), regeneration and
  poison (a point every 50 / 25 ticks, halving per level; poison never
  kills), fire resistance, water breathing, night vision (fades in its last
  10 seconds), jump boost (higher jumps, a block less fall damage per
  level) and slow falling (an eighth of the gravity, no fall damage).
  Icons show in the top right (harmful and neutral ones in a second row,
  blinking in their last 10 seconds) and with name and time beside the
  inventory. `/effect give <effect> [seconds] [amplifier]` and `/effect
  clear [effect]` (or with Java's targets, `/effect give @a speed`; see the
  [console guide](agents.md#in-game-console)) use Java's ids for all 40
  Java effects (for Instant Health, Instant Damage and Saturation the number
  counts ticks and defaults to one); effects are saved, and death clears
  them.
- Potions: three glass in a V make three glass bottles, which fill from a
  water source (right click; the water stays). Hold right click to drink
  a potion (1.6 s, like eating, even when full); it applies its effect and
  leaves the bottle (creative keeps the potion). Java's 36 drinkable types
  whose effects exist are items, from the water bottle and the mundane,
  thick and awkward bases to long (extended) and strong (level II)
  variants with Java's durations; tooltips show the effect, level and
  time, and what the effect changes. A potion given effects, a colour or a
  name by a command or a data pack is drunk, thrown and shot as that, and
  its bottle, splash, cloud and arrow have the colour.
- Enchantments, with Java 1.21's levels, costs and effects: protection,
  fire/blast/projectile protection and feather falling (protection
  factors, capped at 80%), respiration (air lasts level + 1 times as
  long), aqua affinity, thorns (15% a level to hit back for 1-5 damage,
  using mainhand Looting), depth strider (half the bonus off the ground),
  sharpness (+0.5 a level + 0.5), smite and bane of arthropods
  (+2.5 a level against undead / spiders and silverfish, from a mob's
  weapon too, with Bane's slowness), knockback, fire
  aspect (4 s of fire a level; melee kills cook meat even in water, and fire
  kills within five seconds of a player hit award XP), looting (up to one
  more of each eligible drop a level; sheep still drop one wool), sweeping
  edge (sword hits on the ground sweep mobs next to the target within three
  blocks of the player for 1 + level / (level + 1) times base damage, plus
  each mob's enchantment bonus; Fire Aspect also applies to sweeps),
  efficiency (level² + 1 mining speed), silk touch (the block itself, no
  ore experience; spawners still award XP), fortune (Java's ore, crop,
  glowstone, melon, gravel and leaf bonuses),
  unbreaking, power, punch, flame, infinity, mending (picked-up
  experience repairs held or worn gear, two durability a point), and the
  curses of binding (worn armor stays on outside creative) and vanishing
  (gone on death). Digging is five times slower with your eyes underwater
  (unless aqua affinity) and again off the ground, like Java. Enchanted
  items shimmer purple; tooltips list enchantments (curses in red).
  `/enchant <enchantment> [level]` enchants the held item (a book becomes
  an enchanted book).
- Enchanting tables: a book over two diamonds and four obsidian. Right
  click for Java's screen: put in an unenchanted tool, weapon, armor
  piece, bow or book and lapis lazuli for three offers. Each shows Java's
  rune words, its lapis price (1-3) and level cost; hovering shows one of
  the enchantments it will give. Costs follow Java's formula from the
  bookshelves on the ring two blocks out at the table's height or one up
  (Java's 32 places, each needing air, a plant or another replaceable block
  halfway; up to 15 count), so a full ring reaches 30 levels, and the
  enchantments are rolled with Java's algorithm and random generator from
  your enchantment seed, which changes each time you enchant. Taking
  offer n costs n levels and n lapis (creative still pays the levels, as
  in Java, but no lapis); a book becomes an enchanted book. The table
  glows (light 7). Controller players have an enchanting tab, and agents
  `enchanting 1..3`.
- Anvils: three blocks of iron over an ingot over three ingots (a block
  of iron is nine ingots). They fall like sand and are placed broadside
  to you. Right click for Java's screen: repair a tool
  or armor piece with its material (a quarter of its durability per
  item), merge two of the same item (both remainders plus 12%, and their
  enchantments: equal levels go up one, conflicting ones cost a level
  each and are dropped), or apply an enchanted book (half the price).
  Costs are Java's: each enchantment's anvil cost per level, plus the
  prior-work penalty both items carry, which doubles plus one with each
  use; at 40 levels survival says "Too Expensive!". Renaming costs one
  level more (a rename alone is capped at 39 levels and adds no prior
  work). The screen's name box takes the left item's name; type over it
  (a blank box clears a custom name). On a controller, the anvil row's
  last entry opens a keyboard for the name; agents rename with
  `anvil name <text>`, and LAN guests' names go to the host. Each survival use
  has a 12% chance to chip the anvil (chipped, damaged, then it breaks),
  and an anvil that falls more than a block lands worn one step with a
  chance of 5% plus 5% per block fallen.
  Controller players have an anvil tab, and agents `anvil 1..9`.
- Grindstones remove every enchantment but curses, returning experience
  (half the enchantments' minimum costs up to twice that), and repair two
  of the same item (both remainders plus 5%); the result's prior-work
  penalty resets to what its curses need.
- Ancient debris buried in the Nether, concentrated around y 16, needs a
  diamond pickaxe and drops itself (Fortune has no effect). Smelt it for
  Netherite scrap and 2 XP per block. Four scraps plus four gold ingots in
  any arrangement on a crafting table make one Netherite ingot; nine
  ingots make a block of Netherite, which crafts back into nine ingots.
  Debris and Netherite blocks resist explosions, and their dropped items,
  scrap and ingots survive fire and float in lava.
- Netherite tools and armor (Java's stats): tools last 2031 uses, dig at
  speed 9 and harvest everything diamond can. Sword/shovel/pickaxe/axe/hoe
  attacks do 8/6.5/6/10/1 damage at 1.6/1/1.2/1/4 attacks per second.
  Armor pieces last 407/592/555/481 hits and give
  diamond's armor points plus 3 toughness each (big hits get through less)
  and 0.1 knockback resistance each. Enchantability 15, repaired with
  Netherite ingots on an anvil, and dropped Netherite gear survives fire
  and lava. They can't be crafted: diamond gear is upgraded with a
  Netherite upgrade smithing template and an ingot at a smithing table
  (two iron over four planks; axe; 1.5 furnace operations). Smithing uses
  one of each input and keeps the base's damage, enchantments, prior-work
  penalty and plain custom name. It works in the host, controller and
  agent (`smithing`) interfaces. Seven diamonds around a template over
  netherrack copy it (two templates). In survival, templates come from
  bastion remnant loot in the Nether: guaranteed in treasure chests and 10%
  in bridge, hoglin-stable and generic chests (`/locate structure
  bastion_remnant` finds one). Diamond armor now also has
  its toughness of 2 per piece.
- Lapis lazuli ore below y 32 (stone pickaxe or better) drops 4-9 lapis
  (with fortune's ore bonus) and 2-5 experience; nine make a block of
  lapis lazuli and back.
- Strongholds: 128 per world on Java's concentric rings (the first three
  1280-2816 blocks from the origin), sunk below sea level and built from
  Java's stronghold pieces: a spiral staircase, corridors, turns,
  stairways, crossing rooms (pillar, fountain or balcony with a chest),
  prison cells, five-way crossings, libraries with cobwebs and chests,
  chest corridors and one portal room, whose twelve End portal frames each
  hold an eye one time in ten, with a silverfish spawner on its stairs.
  Walls are randomly cracked or mossy stone bricks.
- Brewing: a blaze rod over three cobblestone makes a brewing stand.
  Right click it for Java's screen: blaze powder fuel (one powder brews 20
  times, shown by the bar), an ingredient slot and three bottle slots. A
  brew takes 20 seconds (400 ticks) and changes every bottle the
  ingredient works on; changing the ingredient or emptying the bottles
  stops it.
  Nether wart turns water bottles awkward; sugar, glistering melon slices
  (a melon slice in eight gold nuggets), spider eyes (one in three spiders
  drops one; eating it poisons you for 5 s) and blaze powder turn awkward
  potions into swiftness, healing, poison and strength (water bottles into
  mundane potions); glowstone dust makes level II potions (or thick
  potions from water). Sugar comes from sugar cane. Other Java ingredients
  (redstone, magma cream, ghast tears, golden carrots, rabbit's feet,
  pufferfish, phantom membranes, fermented spider eyes) don't exist yet.
- Procedurally generated, mipmapped block textures — the game ships no assets
- Procedural sound, synthesized in code at startup (~25 ms): material-specific
  break/place/footstep sounds (stone, wood, dirt, grass, gravel, sand, snow,
  leaves, glass, water), jump and landing thuds, splashes and swimming,
  creeper hisses and explosions, bow twangs,
  inventory clicks, wind and cave ambience with dripping water, positional
  panning and distance falloff, and a muffled mix while underwater

### Bonus Chest

A new world made with Bonus Chest on (v1.14,
[record](verification/2026-12-22-v1.14-track-16-structures-bonus-chest-debug-locate.md))
has a chest near its spawn, somewhere in the same 16 by 16 chunk, with a torch
on each side that can hold one. Where that chunk reaches into water the chest
can stand on the surface, without torches, as in Java. In it are Java's things
to start with: an axe and a pickaxe of wood or stone, food, and sticks, planks
or logs. There is one for each world, and where it stands depends on the seed.
Hardcore and Debug Mode worlds have none, except a Hardcore world of a
[dedicated server](lan.md#dedicated-server) started with `--bonusChest`.

### Debug Mode

The world type Debug Mode (v1.14, `debug_all_block_states`) shows every block
in each of its states, in Java's order, on a grid in the empty sky at y 70,
south-east of 0, 0. North-west of it stands each kind of mob, boat and
minecart under its own name, with a baby over each animal that has one.
Everyone starts in Spectator at 0, 80, 0, with commands on, at noon. Time,
weather and wandering traders are off and TNT doesn't explode. The game is
**frozen each time the world opens**: nothing flows, grows, burns or moves until
`/tick unfreeze` or `/tick step`, and the mobs of the grid stay still even
then. They hold and wear nothing, have their kind's first coat, and only
`/kill` ends one, a second later in a game that runs. Nothing else is generated,
but the Nether and the End are as in any world.

A block this game doesn't have yet leaves its place empty, so the others are
where Java has them. The floor of barriers that Java has at y 60 is one of
those, so a player who isn't in Spectator arrives on the grid's first block, a
stone at 1, 70, 3, and can fall into the void beside it. Item and block
displays, projectiles, item frames, paintings and the Ender Dragon are missing
from the entities.

## The Nether

Build a frame of obsidian (pour a water bucket over lava source blocks,
then mine the obsidian with a diamond pickaxe) at least 4 wide and 5 tall around an
empty inside of 2x3 up to 21x21; the corners can be left out. Light it
with flint and steel (iron ingot and flint, shapeless; 64 uses) to fill it
with a swirling portal. Stand in it for 4 seconds (the 81st tick; at once
in creative) to travel to the Nether, and the same way back; stepping out
lets the count run down four times as fast, and you can't go back until
you have been out of the exit portal for half a second, as in Java
([gap Track 8b](verification/2026-11-27-v1.0-gap-track-08b-details.md)).
Each block in
the Nether is eight in the overworld: the game looks for a portal within
16 blocks of the matching spot on the other side (128 coming back), and
builds one (on an obsidian ledge if there's nowhere to stand) if there
isn't. You come out where you stood in the portal you entered (across it,
up it and in front of it, scaled to the exit portal's size), nudged clear
of any block in the way, still looking and moving the way you were, and
turned a quarter, your momentum with you, if the two portals face
different ways. Nothing is placed or found beyond the world border,
29,999,984 blocks out. Spectators pass through Nether portals, End
portals and End gateways without travelling, as in Java
([gap Track 8](verification/2026-11-27-v1.0-gap-track-08-leftovers.md)); a
click takes them through ([Spectators](#spectators)).
With the `allow_entering_nether_using_portals` rule off, a portal refuses
the trip into the Nether once its count is up, but as in Java the trip
still owes the Nether its exit portal, built (if none is found within 16
blocks) when the Nether next loads; a sign being edited or a lectern's book
closes as you stand in a Nether portal, as the inventory does
([gap Track 8c](verification/2026-11-27-v1.0-gap-track-08c-details.md)).
Each portal block remembers which way its
portal stands (Java's `axis`), and breaking the frame along that way (or
above or below) puts the portal out; portals from saves made before
remember it from their frames when their chunk loads.

Mobs, dropped items, experience orbs, arrows, tridents, snowballs, eggs,
thrown potions, minecarts and boats go through Nether portals, End portals
and End gateways too, as in Java
([final Track F2](verification/2026-11-28-v1.0-final-f2-portals.md)): on
the tick after they touch one (no 4-second wait), taking any mob riding
them along, and then they can't use a portal for 15 seconds, a wait that
standing in a portal keeps restarting, so they don't bounce straight back.
The Wither, the Ender Dragon, a heart-bound creaking, a sleeping
villager and anything being ridden by another mob stay; a leash comes off
(no lead drops). Riding a minecart, boat, horse or other mount, you go with
it, at once, through a Nether portal: the vehicle comes out where it stood
in the portal, with you aboard. Only the dimension you're in runs, so an
entity sent to another dimension waits, out of the world, until you next
go there; it then arrives where Java would have put it at the moment it
left, in the exit portal the game finds or builds then (the same one, as
nothing there has changed), or on the End's platform, or on top of the
world spawn coming out of the End. Nothing happens to it in the meantime.

The Nether is a cavern world between a bedrock floor and roof: netherrack
cliffs and islands over a lava sea at y = 31, soul sand shores that drag
at your feet, gravel by the lava, quartz ore in the rock and glowstone
hanging from the ceilings. Nether fortresses (one per 432-block region,
laid out from Java's fortress pieces) rise from between y = 48 and 70:
nether brick bridges on pillars that reach down through the lava sea, small
fenced crossings, stair rooms and blaze spawner thrones, and through a
castle entrance hall, enclosed corridors with loot chests (one corner in
three: diamonds, iron, gold, golden gear, flint and steel, nether wart,
obsidian) and halls of nether wart on soul sand. There is no sky, weather
or day and night, just a steady dim glow in a red haze; water boils away,
and beds explode.
Netherrack smelts into nether bricks (four make a nether bricks block),
quartz ore drops nether quartz, and glowstone breaks into 2–4 glowstone
dust (four make a block). Nine gold nuggets make a gold ingot and back.

The Nether has Java's five biomes, each with its own fog colour, ambient
particles and music (see [Nether biomes](nether-biomes.md)): nether
wastes; crimson forests of red nylium, huge crimson fungi, roots and
weeping vines under drifting spores; warped forests of teal nylium, huge
warped fungi, sprouts and twisting vines; soul sand valleys of soul sand
and soul soil, basalt pillars, bone fossils and blue soul fire under
falling ash; and basalt deltas of basalt and blackstone, magma-rimmed lava
pools and basalt columns in white ash. Crimson and warped stems craft into
planks and a full set of building blocks that never burn; axes strip
stems; bone meal spreads nylium, grows forest floors, vines and huge fungi.
Soul torches (coal over a stick over soul sand or soil) and soul fire glow
at level 10, shroomlight at 15. `/locate biome crimson_forest` works in
the Nether and F3 shows the biome.

Each dimension keeps its own blocks, furnaces, chests and dropped items in
the save (the Nether in a `nether` folder inside the world's). Dying in
the Nether respawns you in the overworld. `--dimension nether` starts a
session there, as if you had just come through a portal.

## Mobs

| Mob | Health | Behaviour | Loot (player kills) |
|---|---|---|---|
| Pig | 10 | wanders, idles, looks around; panics when hit | 1–3 raw porkchop |
| Cow | 10 | like pigs | 1–3 raw beef, 0–2 leather |
| Sheep | 8 | like pigs | 1 wool |
| Chicken | 4 | like pigs; flutters down instead of falling | 1 raw chicken, 0–2 feathers |
| Zombie | 20 | chases within 24 blocks, hits for 3 every second; burns in sunlight; a baby may ride a chicken | 0–2 rotten flesh |
| Skeleton | 20 | keeps 5–10 blocks away, strafes, and shoots arrows (about 3 damage) when it can see you; burns in sunlight | 0–2 bones, 0–2 arrows |
| Creeper | 20 | walks up and lights a 1.5 s fuse within 3 blocks (kept lit within 7); flint and steel or a fire charge lights it for good; a fall adds 1.5 ticks a block to the fuse (to 0.25 s short of going off), which then burns down; explodes for up to 43 damage over 6 blocks, destroying blocks (not bedrock, obsidian or fluids) | 0–2 gunpowder |
| Spider | 16 | fast; climbs walls; hunts only in the dark or after being hit, bites for 2; one in a hundred carries a skeleton | 0–2 string |
| Zombified piglin | 20 | the Nether, in packs, and now and then out of an Overworld portal with a player within 128 blocks (more on harder difficulties); ignores you until you hit one, then the whole pack within 32 blocks chases you for 30 s and strikes with gold swords for 5 | 0–1 rotten flesh, 0–1 gold nuggets |
| Enderman | 40 | 2.9 blocks tall; rare at night in the Overworld and Nether, common in the End. Neutral until hit or until you look it in the eyes (within 64 blocks), then screams, opens its jaw and hits for 7. Freezes while you watch it (up close it teleports away), teleports toward you from more than 16 blocks, dodges arrows and tridents by teleporting (they fly on, and a burning arrow sets it alight), is hurt by water and rain, and wanders off by teleporting in daylight | 0–1 ender pearls |
| Blaze | 20 | Nether fortresses: from spawner cages and inside fortress pieces in groups of 2-3. Hovers, glows while charging, then fires bursts of three fireballs (5 damage, setting you alight) and hits for 6 up close; hurt by water and rain, immune to fire and lava | 0–1 blaze rods |
| Silverfish | 8 | strongholds: from the portal room's spawner; small and quick, chases and nibbles for 1 | nothing |
| Piglin | 16 | Nether packs of 4 and bastions; a fifth are babies. Adults attack players without golden armor with a golden sword (8) or a crossbow. Opening chests or breaking gold nearby angers them for 30 s, and a hit piglin alerts the others. Throw gold ingots to barter: one is admired for about 6 s, then traded for a roll of Java's table. They hunt baby hoglins and zombify after 15 s outside the Nether | what they carried; their gear sometimes |
| Piglin brute | 50 | bastions only; attacks any player, gold or not, with a golden axe for 13 | golden axe, sometimes |
| Hoglin | 40 | crimson forests and bastion stables; charges players every 2 s for 3-8 and tosses them, avoids nether portals and outnumbering piglins, becomes a zoglin outside the Nether | 2-4 porkchops, 0-1 leather |
| Zoglin | 40 | a zombified hoglin: attacks every mob and player but creepers and zoglins; immune to fire | 1-3 rotten flesh |
| Strider | 20 | walks on the lava seas; shivers, slows and heads for lava on dry land; hurt by water | 2-5 string |

Wolves, cats, parrots, foxes, rabbits and goats, breeding and leads are
covered in [animals](animals.md); horses, donkeys, mules, llamas, camels,
saddled pigs and striders, and boats in [boats and riding](mounts.md);
fish, dolphins, axolotls, turtles and guardians in [aquatic mobs](aquatic-mobs.md).

On October 31, by the computer's calendar, a quarter of the zombies and
skeletons that spawn wear a carved pumpkin or, one time in ten, a jack
o'lantern. It never drops. `VOXELCRAFT_DATE=10-31` in the environment plays
that day on any other.

Animals spawn on sky-exposed grass in herds (up to 4 of each kind). Overworld
monsters spawn as Java Edition's do: wherever it is dark enough, caves included,
in packs from chunks whose centre is within 128 blocks of a player, never within
24 blocks of one. They share Java's monster cap of 70 (per 289 chunks near
players, and per player), so players far apart each get their own. Inside
Nether fortress pieces, Java's fortress list also spawns blazes, packs of
zombified piglins and groups of skeletons, in any light. A mob that may despawn
goes once every player is more than 128 blocks away (64 for fish), or at random
once it has stood more than 32 blocks from everyone for 30 seconds; hostile mobs
chase the nearest survival player. Every mob burns
in lava. Player hits deal damage based on the held item, with knockback, at most
every 0.5 s: a fist deals 1, and swords deal 4–7 depending on their tier.
Hostile mobs ignore creative players. A mob, like a player, shrugs off a
hit no harder than the one it took within the last half second, and a
harder one lands only by what it adds, with no knockback; arrows bounce
off a mob or player that shrugs them off, and off creative players
([gap Track 8d](verification/2026-11-28-v1.0-gap-track-08d-combat-fire.md)).
Burning mobs and players are drawn in Java's flame, and snowballs, eggs,
pearls, potions, rockets and fishing hooks catch fire in fire or lava
and then light candles and campfires and prime TNT they hit, as burning
arrows do.

Ender pearls (stack of 16) are thrown with **right click**, at most once a
second (a pale veil drains from the hotbar slot): they fly like Java's
(about 50 blocks at 45°), and where they hit a block or a mob you teleport,
taking 5 damage.

Eyes of ender (an ender pearl and blaze powder) find strongholds. Right
click in the overworld to release one (it stays in your hand in a world
without strongholds): it drifts up to 12 blocks toward the
nearest stronghold, rising 8 (or sinking toward it once you're close),
hovers for four seconds, then drops back as an item four times in five and
shatters otherwise. Right click an empty End portal frame to put an eye in
it; when twelve frames with eyes ring a 3x3 hole, all facing in, the portal
opens with a deep rumble. Falling into an End portal takes you to the End's
obsidian platform on the next tick, as Java's `PortalProcessor` does
(rebuilt as you arrive: whatever stands in it breaks and drops, as Java's
`createEndPlatform` does); one in the End takes you back to your bed, your
charged respawn anchor in the Nether (which keeps its charge) or the world
spawn. Arriving, you can't use a portal for half a second, and
touching one meanwhile restarts that wait
([gap Track 8c](verification/2026-11-27-v1.0-gap-track-08c-details.md)).
Agents use eyes with `place`.

Inventory search filters creative items by name. Type in the search field
(automatically focused in creative), or press Ctrl+F. In survival and containers,
matching stacks are highlighted without moving any slots. Matching ignores case,
accepts underscores and requires every search word. Enter leaves the field;
Esc closes the inventory. Agents can use `catalog [query]` for the same search.

The End is reached through a stronghold's End portal, or with
`/dimension end` or `--dimension end`. Return with `/dimension overworld`.
It includes a seeded central end-stone island, ten obsidian pillars, an arrival platform, a void gap and outer islands.
In worlds made since the v1.0 gap-closing build (generation 7) the islands
are Java 26.3's own: the same seed gives the same island shapes, End
biomes, chorus highlands and End city spots as Java
([gap Track 4](verification/2026-11-27-v1.0-gap-track-04-the-end.md)),
and so is their decoration: the small floating islands among the
`small_end_islands`, the chorus plants of the highlands and, now and then
in the highlands, a return gateway that takes you straight back to the
arrival platform
([gap Track 4b](verification/2026-11-27-v1.0-gap-track-04b-end-leftovers.md)),
with Java's End cities standing where and as high as Java's do, piece for
piece (their blocks are VoxelCraft's own,
[gap Track 4c](verification/2026-11-27-v1.0-gap-track-04c-end-final.md));
older worlds keep their islands. Jumping into the End portal keeps your
momentum: you arrive facing west, still moving as you were relative to
where you faced. It has
a static violet sky, no weather or natural Overworld/Nether mob spawning, and
its own `end/` save folder. Water works; beds explode. End stone is mineable
with a pickaxe and appears in the creative catalog.

The Ender Dragon (200 health) guards the central island. An End crystal burns
on every pillar, two of them inside iron bar cages, and the nearest one heals
the dragon a point every half second along a visible beam. Crystals blow up
(power 6) when hit, shot or caught in a blast; breaking the one healing the
dragon hurts it for 10. Like Java's dragon it circles the pillars, flying
Java's route between its 24 fixed points around the island (at least 73
high, above whatever stands under each, pillars included; only the inner 12
once no crystal is left;
[v1.0 Track 7b](verification/2026-11-25-v1.0-track-07b-end-fight-seats.md)), sometimes
swoops at a player to spit a fireball that leaves a spreading cloud of
harmful breath, and sometimes lands on the exit portal's pillar. Perched, it
looks about for a player within 20 blocks and level with it, roars at them
(a growl every tick of the two-second roar, as Java's client plays it),
breathes fire, and looks again; after four flames, or with no one about for
five seconds, it takes off (or charges a player within 150). A player it has
chosen to strafe stays its target even after switching to creative, as in
Java. Its wings shove
and hurt players, its head bites for 10, and it smashes through any block but
Java's dragon-immune ones (end stone, obsidian and crying obsidian, bedrock,
iron bars, respawn anchors, reinforced deepslate, End portals and gateways),
silently, in a puff of smoke, leaving the water of a waterlogged block
(a bubble column it flies through turns to still water for a moment);
with `mobGriefing` off it breaks nothing, and every block in its way slows
it and its wing beat. Its wing beats set off sculk sensors. Head and neck hits do full damage, anywhere else a
quarter (plus up to one), and only a player's hits (or a blast) take its
health; arrows, tridents and a player's wind charges glance off a perched
dragon (an arrow or trident comes off alight for a second), and everything glances
off a dying one. Everything Java lets hit
it does here
([gap Track 4c](verification/2026-11-27-v1.0-gap-track-04c-end-final.md)):
snowballs and eggs stop on it (and break End crystals, as llama spit does
on its way past), an ender pearl
takes you to where it was a moment before it hit, splash and lingering
Harming hurt it and Healing mends it, wind charges sting it and push it,
tridents bounce off, firework blasts within five blocks of its feet hurt
it, a ghast's fireball explodes on it (the blast, not the fire, hurts it),
its fireballs, and any other dragon's, burst on it harmlessly, and a fishing hook can catch on
it. Blasts and wind push it about as in Java. Between its targets it
flies exactly as Java's `aiStep` moves it, checked tick for tick against
the Java server. The boss bar shows within 192 blocks of the
island's centre. Killed in flight, it first flies to the exit portal (at
one health, untouchable), as Java's does; then, or at once if killed while
perched, it rises for ten seconds in beams of light,
spilling 12,000 experience (500 for later kills), then the bedrock exit
portal opens, with the dragon egg on its pillar after the first kill. The egg
teleports up to 15 blocks when hit or used, and falls like sand. The fight
(dragon health, crystals, kills) is saved with the End.

Each dragon kill also opens an End gateway at one of 20 spots in a ring 96
blocks out from the island's centre (in a seeded order): a gateway block in a
one-high gap between bedrock caps. Throw an ender pearl into it (or touch it)
to go through. The first trip finds the outer islands like Java does: 1024
blocks straight out, then the nearest chunk with land, ten blocks above the
highest ground there (building a small island if the void goes on). An exit
gateway is built there, linked back, and you land on the highest ground
beside it. The links are saved with the End. Like Java's, a new gateway
shines a magenta beam the height of the world for ten seconds; once used
(by you or a pearl) it cools down for two seconds with a shorter purple beam,
doing nothing for anyone else meanwhile, and it flashes the same way every
two minutes. Arriving, you can't use a gateway for half a second, and
touching one meanwhile restarts that wait.

Mojang's [End Highlands overview](https://www.minecraft.net/en-us/article/around-block--end-highlands)
describes the larger progression being built toward.

## Sound categories

Every sound plays in one of Java 26.3's categories, and each has its own volume
(0–100%, OFF at zero) multiplied by Master Volume: Music, Jukebox/Note Blocks,
Weather, Blocks, Hostile Mobs, Friendly Mobs, Players, Ambient/Environment and
UI. They apply to sounds already playing. `options.txt` keeps `volume` and
`music_volume` and adds `volume_record`, `volume_weather`, `volume_block`,
`volume_hostile`, `volume_neutral`, `volume_player`, `volume_ambient` and
`volume_ui` (0..1); older files load with the new ones at full volume. Show
Subtitles, Directional Audio and the output device are not offered, and Java's
Voice (narrator) category is omitted.
