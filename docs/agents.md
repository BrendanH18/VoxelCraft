# Hosted agents and slash commands

[← Gameplay](gameplay.md)

A desktop host can now share its world with up to eight CLI-controlled players.
Agents have independent positions, inventories, health, hunger and creative
flight. Blocks, dropped items, chests, time and weather belong to the host.
The world continues ticking at 20 Hz while the host uses menus or loses focus.
Local gamepad players can join split-screen (see "Gamepad players" below);
other desktops join through [Open to LAN](lan.md).

## Installed builds

The downloads include the `voxelcraft-agent` client beside the game:

- **Windows:** the Start Menu entry **VoxelCraft (host agent players)** opens
  the game hosting on `127.0.0.1:4242`. The client is installed as
  `%LOCALAPPDATA%\Programs\VoxelCraft\voxelcraft-agent.exe` (the default
  install folder).
- **Mac:** both programs are inside the app. Host from Terminal, then connect:

```sh
/Applications/VoxelCraft.app/Contents/MacOS/voxelcraft --agent-listen 127.0.0.1:4242
/Applications/VoxelCraft.app/Contents/MacOS/voxelcraft-agent --player builder observe
```

On Windows, run `voxelcraft-agent.exe --player builder observe` from that
folder in PowerShell or Command Prompt. Pick a world on the title screen first:
hosting starts once a world is loaded.

## Launch and connect from source

```sh
cargo run --release -- --world agents --agent-listen 127.0.0.1:4242
cargo run --release --no-default-features --bin voxelcraft-agent -- --player builder observe 2
```

After building, use `target/release/voxelcraft-agent` directly. Each invocation
rejoins the named player. Commands return one JSON object on stdout; errors
return `ok: false` and a one-shot invocation exits with status 1. Transport
errors go to stderr. No GPU, window or audio device is needed by the CLI.
With no command arguments it reads plain command lines from stdin:

```sh
printf 'observe\nlook 0 -30\nmove 1 0 20\nobserve 2\nleave\n' |
  target/release/voxelcraft-agent --player builder
```

A timed command responds after its last **real** simulation tick. `move` and
`mine` accept 1–200 ticks (up to ten seconds); agents cannot fast-forward the
shared world. Look angles are degrees: yaw 0 faces +X, yaw 90 faces +Z;
positive pitch looks up. Wait until `state.loaded` is true before moving.
`observe 1` or `observe 2` includes nearby cells; null cells are unloaded.

| Command | Effect |
|---|---|
| `help`, `players` | Command reference or active player profiles across all dimensions, with each player's ID, position and dimension |
| `catalog [query]` | Search available items; returns names, command names, IDs and stack limits |
| `observe [0..2]` | Position, dimension, health, hunger, inventory, target and optional nearby cells |
| `look yaw pitch` | Set camera direction |
| `move forward right ticks [jump sprint sneak]` | Physics input; axes −1 through 1; sneak also descends in flight |
| `wait ticks`, `mine ticks` | Wait or hold mining with normal tool speed, harvest rules and wear |
| `eat` | Eat or drink one of the selected item over its Java use time (32 ticks for most food, 40 for honey bottles), when hungry (or always-edible) and in survival |
| `draw [ticks]` | Hold use with the selected bow or crossbow for 1..200 ticks (default 25): a bow shoots at that draw (full power at 20), a crossbow loads at 25 ticks, and a charged crossbow fires at once. Needs an arrow and an aim away from blocks that take use. Emits a shot event |
| `sleep` | Use the targeted bed as Java does: it becomes the respawn point, then the agent lies down if it is dark (night or a thunderstorm), the bed is within 3 blocks and nothing solid is over it, and no monster is near. A refusal is an error with Java's message, such as `You may not rest now; there are monsters nearby`. Any action other than `observe`, `wait` or a still `move` gets up, as does damage |
| `select 1..9`, `fly on/off` | Choose hotbar slot or toggle creative flight |
| `place`, `attack`, `drop` | Place selected block, hit a targeted mob, or drop selected stack. For a spectator `attack` sees through what it looks at instead, until `move` with `sneak` (v1.14) |
| `craft item` | Craft once with available recipe alternatives; larger recipes require targeting a crafting table. Under `limited_crafting` only unlocked recipes craft; crafting unlocks the recipe |
| `recipe id [max]` | The recipe book's click on an unlocked recipe (Java ID such as `oak_planks` or `minecraft:oak_planks`): Java's placement fills the 2x2 grid (or the targeted crafting table's 3x3) from the inventory, one set or every set with `max`, takes the results and returns what's left |
| `recipes [all\|craftable] [query]` | The unlocked recipes the book shows for the current grid, each with `craftable` and `new` (highlighted) flags; `craftable` lists only those, `all` ignores the book's filter. `observe` reports `recipe_book` (known and new counts, open and filter settings) |
| `chest take/put slot` | Transfer a stack using chest slot 0–26; put uses selected hotbar slot |
| `bundle slot [stack]` | Take a stack out of the bundle in inventory slot 0–35 (hotbar first): the front stack, or the contents tooltip's cell 0–11 (0 the front) as the mouse wheel or a controller's right stick picks one; it goes into the inventory, and what doesn't fit is dropped |
| `slot click N [right]`, `slot drag even\|one\|clone N...`, `slot collect N`, `slot swap N 1..9\|offhand`, `slot throw N [all]`, `slot toss [one]` | Java's inventory clicks on your own inventory screen, by Java slot (0–35 hotbar first, 36–39 the armour from the boots up, 40 the off-hand), with a cursor stack kept between commands: pick up or put down, drag the held stack across slots (shared evenly, one each, or in creative a full stack each), gather matching items as a double click does, swap with a hotbar slot or the off-hand, throw from a slot, or throw the held stack ([v1.0 final F1](verification/2026-11-28-v1.0-final-f1-inventory.md)) |
| `slot menu click N [right]`, `slot menu shift N`, `slot menu drag even\|one\|clone N...`, `slot menu collect N`, `slot menu swap N 1..9\|offhand`, `slot menu throw N [all]` | The same clicks, and the shift-click, on the screen of the container you ride or aim at (chests, barrels, shulker boxes, hoppers, dispensers, droppers, crafters, your ender chest, chest and hopper minecarts, furnaces and brewing stands), by Java menu slot: the container's own slots first, then the main inventory and the hotbar after them (a single chest's 27 are 0–26, its main inventory 27–53 and hotbar 54–62). The container opens for each command with the checks a use of it makes (lid, lock, loot table) ([v1.10 Track 2](verification/2026-12-10-v1.10-track-2-lan-ui.md)) |
| `sign x y z front\|back ["line", ...]` | Write up to four lines on one side of a sign within reach, as the sign editor's Done does (a JSON array keeps spaces) |
| `furnace take/put slot` | Slot is `input`, `fuel` or `output`; move items through the aimed furnace; put uses the selected hotbar slot, output is take-only and taking releases stored XP |
| `anvil 1..9` | On the targeted anvil, combine the selected stack with that hotbar slot (repair with material, merge two of an item, or apply an enchanted book), paying levels; the result replaces the selected stack |
| `anvil name <text>` | On the targeted anvil, rename the selected stack (Java's 50-character limit; blank text clears a custom name) for one level plus its prior-work penalty, at most 39 |
| `enchanting 1..3` | Take that offer of the targeted enchanting table for one of the selected item, paying 1–3 levels and lapis from the inventory; `observe` lists the offers (cost and clue) under `target.enchanting_offers` |
| `smithing` | At the targeted smithing table, upgrade the selected diamond tool or armor using one Netherite upgrade template and one Netherite ingot from the inventory |
| `respawn`, `leave` | Respawn a dead agent at its own spawn or deactivate the named profile |

Agents stay active between CLI invocations until `leave` or host shutdown.
Names are 1–24 ASCII letters, digits or underscores and identify saved
profiles. The CLI can create a new profile while the world holds fewer
than 32. Returning players can use their existing profiles even in a
world with more [LAN guests](lan.md). Inventory, vitals, dimension, position,
respawn point and mode save with the world. Profiles start inactive after
restarting and rejoin in their saved dimension. New players start beside
the desktop host. On a dedicated server they start at the shared spawn,
including its level and facing. Two CLI clients using the same name
control the same player. The host, controllers and network guests reserve
their names while playing. A player accepts one timed input at a time. Observations
can still be queried while it runs. Different names act concurrently. Chest
transfers and crafting commit on the game thread, preventing simultaneous item
duplication. Each dimension loads chunks around its own players. Overlapping
growth and fire ranges tick once.

For creative building, start the host with `--agent-cheats`, then run:

```sh
target/release/voxelcraft-agent --player builder gamemode creative
target/release/voxelcraft-agent --player builder give stone 64
target/release/voxelcraft-agent --player builder fly on
```

With cheats on, agents can use `tp x y z`, `rotate @s yaw pitch`,
`setblock x y z block`, `time noon`, `weather clear`, `defaultgamemode mode`
and [`dimension <level>`](#travelling-independently).
Agents start without cheats. The host can grant gamemaster commands
with `--agent-cheats` while the world has **Allow Cheats** on. A world
created with `--agent-cheats` has that option enabled. For an existing
world, `--allow-commands` turns it on. A dedicated server also checks the
player's operator level. Giving the listener command access does not
promote a player on the server. The same two checks apply to the
[spawn protection](lan.md) exemption, including for a first click after
joining or a mining action already in progress. Without permission a
command answers as Java's does, `Unknown or incomplete command. See below
for error` followed by the command and `<--[HERE]`. A new agent starts in
the world's default game mode.

A Creative agent with operator access can use the
[debug stick](map-making.md#edit-a-block-with-the-debug-stick). Face a
block and run `attack` to select a property or `place` to change its
value. Holding `mine` repeats the selection after the usual delay.
The action reply carries the feedback in `message`. Observing the world
again does not repeat that message.

## In-game console

Press **/**, **T**, or **`** to open the console. `/help` lists the commands
you can use and `/help <command>` shows usage. The CLI agent keeps its own
help. In the [suggestion list](gameplay.md#command-suggestions), highlight
a choice with Up/Down and press Tab, or click it. Escape hides the list.
With it closed, Up/Down browse history and Escape closes the console.
Enter runs the line.
Text entry consumes gameplay keys. Offline play pauses while the console is
open; hosted play continues. The commands that need permission work only
while the world's **Allow Cheats** is on (set on Create New World, changed
in World Options, or turned on by `--allow-commands`; a world saved before
1.0 has no setting and opens with Java's default, on only in Creative,
v1.12); with it off, Java's level-0 commands (`/help`, `/seed`,
`/players`) still work and the rest answer `Unknown or incomplete command`,
as Java's do (v1.0 R17d). Try `/help`, `/give diamond_pickaxe`,
`/gamemode creative`, `/tp 0 150 0`, `/time night`, `/weather rain`,
`/setblock 4 150 0 glowstone` or `/dimension nether`.

Turn the camera without the mouse, as in Java:

- `/rotate @s <yaw> <pitch>` sets the facing. Yaw 0 faces south (+Z), 90
  west, 180 north and -90 east. Pitch -90 looks up and 90 looks down.
  `~` makes a value relative, so `/rotate @s ~90 ~` turns right a quarter.
- `/rotate @s facing <x y z>` looks at a point.
- `/rotate @s facing entity <target> [eyes|feet]` faces an entity.
- `/tp @s <x y z> <yaw> <pitch>` and `/tp @s <x y z> facing …` move, then
  turn. `/teleport` is the same command.

### Target selectors and Java's commands (v1.4)

Commands that act on players or entities take Java's targets: a player's
name, `@p` (nearest player), `@a` (all players), `@r` (a random player),
`@s` (you), `@e` (all entities) and `@n` (nearest entity). Options narrow
them: `type`, `name`, `tag`, `distance`, `x` `y` `z`, `dx` `dy` `dz`,
`limit`, `sort`, `gamemode`, `level`, `x_rotation`, `y_rotation` and
`advancements`. For example, `/kill @e[type=zombie,distance=..20]`,
`/give @a bread 5` or `/tp Bo @s`. These commands take them: `/clear`,
`/damage`, `/effect`, `/enchant`, `/execute`, `/gamemode`, `/give`, `/kill`,
`/recipe`, `/rotate`, `/spawnpoint`, `/tag`, `/title`, `/tp` and `/xp`.

| Command | Does |
| --- | --- |
| `/advancement grant\|revoke <players> everything\|only\|from\|through\|until …` | Gives or takes advancements |
| `/clone <from> <to> <destination> [replace\|masked\|filtered <block>] [force\|move\|normal]` | Copies a box of blocks |
| `/damage <entity> <amount> [type]` | Hurts one entity |
| `/execute as\|at\|positioned\|rotated\|facing\|align\|anchored\|in\|if\|unless … run <command>` | Runs a command as someone, somewhere, or only when a test holds |
| `/fill <from> <to> <block> [outline\|hollow\|destroy\|keep\|replace [filter]]` | Fills a box with a block |
| `/particle <type> [position] …` | Shows particles |
| `/playsound <sound> [source] [players] …` | Plays a sound for players |
| `/recipe give\|take <players> *\|<recipe>` | Unlocks or locks recipes |
| `/tag <entities> add\|remove\|list [tag]` | Puts a saved tag on entities |
| `/title <players> title\|subtitle\|actionbar\|times\|clear\|reset …` | Shows big text on screens |

Tab completes their arguments too. `/fill` and `/clone` take at most the
`max_block_modifications` game rule's blocks (32,768). The older short forms
(`/give dirt 64`, `/kill`) work as before. CLI agents use the same
commands with `--agent-cheats`. The
[v1.4 record](verification/2026-12-03-v1.4-track-5-commands.md) lists what
differs from Java.

### Items with their own components (v1.14)

`/give` and `/item` take Java 26.4.1's component syntax:
`item[component=value,…]`, and `!component` to take one of the item's own
away. Data packs' recipes and loot tables, and the items in `/summon`'s
and `/setblock`'s data, take the same components. These work as in Java,
for you, guests, split-screen players and CLI agents:

| Component | What the stack does |
| --- | --- |
| `block_state`, `debug_stick_state` | Set a light's brightness or remember which property to edit on each block type |
| `attribute_modifiers` | Changes damage, attack speed, armour, health, speed and any other attribute while it is in the slot it names, on players and mobs |
| `potion_contents`, `potion_duration_scale`, `suspicious_stew_effects` | Effects, colour and name of a potion, tipped arrow or stew |
| `consumable`, `food`, `use_remainder`, `use_cooldown` | Eaten or drunk, what it does then, what stays in the hand, how long until the next |
| `equippable`, `glider`, `death_protection`, `blocks_attacks` | Worn, flown with, saves you once, blocks hits |
| `weapon`, `tool`, `max_damage`, `unbreakable`, `damage_resistant` | Wear per hit and shield disabling, what it digs and how fast, durability, what can't destroy it |
| `enchantable`, `repairable`, `max_stack_size` | At the enchanting table, at the anvil, in a slot |
| `item_name`, `rarity`, `enchantment_glint_override`, `item_model`, `lore`, `tooltip_display` | How it looks and reads |
| `charged_projectiles`, `intangible_projectile` | What a crossbow fires, arrows nobody can pick up |

Try `/give @s stick[max_damage=100,max_stack_size=1,tool={rules:[{blocks:"#mineable/pickaxe",speed:12,correct_for_drops:true}]}]`
or `/give @s apple[use_cooldown={seconds:5},consumable={on_consume_effects:[{type:"teleport_randomly"}]}]`.

`tooltip_style` is kept but changes nothing yet. A component the game
doesn't support is refused with a message; the
[record](verification/2026-12-22-v1.14-track-6-items-and-tooltips.md#components-still-refused)
lists them. One component may take 32 KiB of JSON and nest 96 levels deep,
and a crossbow holds at most 64 projectiles.

### Rotation and teleport details

As in Java, a whole x or z names the block's centre (`/tp @s 3 64 3` lands
at 3.5, 64, 3.5). `facing` looks from your feet, not your eyes, and `~`
in its point counts from where you stood before the teleport. Java's
target-less `/tp x y z` takes no rotation. The camera stops at 89° up or
down, where Java allows 90°. The CLI agent accepts the same commands
with cheats on.
`--open-console` starts with it visible for screenshots, and `--command
<line>` runs a console line once a scripted scene is ready.
The command style follows [Minecraft's slash command interface](https://www.minecraft.net/en-us/article/minecraft-commands).

## Split-screen views

Watch agents play in split-screen next to your own view. Start the host with
`--split-screen builder` (up to three comma-separated names), or type
`/splitscreen builder` in the console; run it again with the same name to
stop following that player. `/splitscreen off` stops following agents.
Controllers keep their own views until they leave.
`/splitscreen side` or `/splitscreen stacked` (the default) arranges two
views left/right or top/bottom. `--split-layout side` sets this at launch.

Three or four views use quarters, with three players' third view spanning the
bottom. The host keeps the top or left view, with its menus and inventory.
Each followed player gets a first-person view showing their held item, block
target and mining cracks. Their HUD shows their name, hotbar, health, armor,
hunger and air, plus a death message. Everyone else, the host included,
appears as a player model. Terrain around followed players loads and draws at
the full render distance however far apart you are. Profiles that are offline
drop out of the layout until they reconnect.

### Gamepad players

Press Start on a connected gamepad to join as a local player. Each controller
gets its own view and plays the profile it used last in this world (or the
first free one from Player2 to Player8), keeping that profile's inventory,
position, dimension and respawn point for next time. New profiles
start next to the host, on free ground, in the world's game mode; below a host in the air,
or at the world spawn if that is lava or the void. Up to three controllers can
play beside the keyboard player. A command-line agent can't take over a
profile that a controller is using.

| Control | Action |
| --- | --- |
| Left stick / right stick | Move / look |
| A | Jump (double-tap to fly in creative); respawn after death; leave a bed |
| RT | Mine (hold) and attack, exactly like the left mouse button |
| LT | Use, exactly like the right mouse button: place (hold to repeat), eat, draw a bow, fill or empty buckets, light fires, till and plant, put on armor, open doors, gates, chests, furnaces and crafting tables, or sleep |
| LB / RB | Previous / next hotbar slot |
| B | Drop one item (hold to drop the stack) |
| Left stick click | Sprint until you stop walking forward |
| Right stick click | Toggle sneaking (flying down while flying; sneak with something in either hand to build against containers) |
| Y | Inventory, crafting and (in creative) every item |
| Back (Select) | Advancements: this player's own advancement screen |
| Start | Pause menu: resume, Advancements, Statistics or leave the game |

Controller players' hands run the same code as the mouse, so tools wear,
critical hits, two-block doors and beds, slabs, buckets and bows behave the
same for everyone.

Menus open inside the player's own view while the world keeps running. Move
with the D-pad or left stick. A takes, places, swaps or merges a stack (like a
left click), X takes half or places one (like a right click), and Y is a
shift-click: between the hotbar and the rest of the inventory, onto or off
armor, into or out of an open chest, or into a furnace's input or fuel slot.
LB/RB switch between the inventory, crafting (everything you can make right
now; A crafts one, Y as many as fit; 3x3 recipes need a crafting table opened
with LT) and, in creative, every item. B closes, putting any held stack back.

Advancements and Statistics open the same screens as the keyboard player's
Game Menu, in the controller player's own view and with their own progress
and statistics (saved with their profile). The D-pad or left stick moves
between tabs, advancements, rows and buttons; A presses, and B, Start or Done
goes back to the pause menu (to the game, for the screen Back opened). Each
view shows its own player's advancement toasts down its right edge, with
their sounds.

Placing a sign or using one opens its editor in the player's view, with an
on-screen keyboard. Move over the keys with the D-pad or left stick. A types,
X deletes, Y switches to capitals and symbols, and LB/RB move between the
four lines. B, Start or the Done key writes the text, as closing Java's
screen does. Lines stop at the sign's width.

An unplugged controller freezes its player until it reconnects.
`/splitscreen off` keeps controller views.

### Travelling independently

The keyboard player, controller players, agents and LAN guests can each
travel alone. When one steps through a portal, uses an End gateway or
follows an ender pearl, everyone else can keep playing where they are.
Commands move the players they target. For example, with cheats on,
`/execute in the_nether run tp Player2 8 80 8` sends just Player2 to the
Nether. Use `/tp Player2 Host` to bring them back, replacing `Host` with
your profile name. A spectator watching a travelling player follows them.

Each player's controls, commands and menus act in their own dimension.
Agents can walk through portals. A spectator can aim at one and use
`place`. With cheats on, `dimension nether` uses the origin portal,
`dimension end` uses the End platform and `dimension overworld` returns
to the player's Overworld spawn. With the [workshop pack](custom-dimensions.md)
enabled, `dimension workshop:rooms/blue_floor` takes the agent to the same
coordinates in the workshop. To land on the floor, use
`execute in workshop:rooms/blue_floor run tp @s 0.5 64 0.5`.
The agent gets a reply when a trip starts.
The `players` command reports the destination during travel. Requests
that need the player while they are between levels return a retry message.
Use `observe` again after arrival and check `state.loaded` before moving.
An agent's `respawn` waits for the destination ground before replying.
See the [travel and input record](verification/2026-12-24-v1.15-independent-player-travel.md).

Controller players, agents and LAN guests can ride boats, minecarts and
mounts through portals. Steer the vehicle into the portal. Everyone
aboard travels together. A ride shared with the keyboard player stays put.
To leave the End aboard a vehicle, every player riding it must have seen
the credits. On a first visit, dismount before using the exit.
If a trip is interrupted while the exit loads, look for the
[vehicle](verification/2026-12-24-v1.15-guest-vehicles.md) at the entrance.

Sleeping follows Java 26.4.1 ([v1.14 Track 4](verification/2026-12-22-v1.14-track-4-nights.md)).
Each dimension counts its own players. Night and rain end once
`players_sleeping_percentage` of those in the Overworld (everyone, by
default) have been in bed for 100 ticks. Spectators, dead players and
unplugged controllers don't count, nor does anyone in the Nether or the End,
the host included. Each change is told to everyone in that dimension above
the hotbar ("1/2 players sleeping", then "Sleeping through this night"). A
bed holds one sleeper, and A gets up. Each player, agents included,
respawns at the bed they last used, even one they couldn't sleep in yet
(`observe` reports it as `spawn_bed`). Using a charged respawn anchor in
the Nether sets it as the player's spawn instead (`spawn_anchor`).
Respawning there consumes one charge. An empty or obstructed anchor sends
the player to the world spawn. Returning from the End alive costs no charge.

The speakers carry a shared mix. A sound uses the nearest listener in a
view of the level it came from. If you and a controller player stand at
the same coordinates in different levels, each hears footsteps and block
changes from their own level. Close the last view of a level and its
sounds stop.
Wind, cave and rain ambience play at the loudest level any viewed player would
hear, and the mix is muffled in proportion to how many of them have their head
underwater.

## LAN and raw protocol

Bind `--agent-listen 0.0.0.0:4242 --agent-token <at-least-16-characters>` to
accept LAN agents; connect with `--connect HOST_IP:4242 --token <same-token>`.
This is a local-network, plaintext control protocol. A token authenticates all
agent access with the same permissions. Use loopback for same-computer agents.

Tools may bypass the CLI and send newline-terminated JSON over TCP:

```json
{"version":1,"player":"builder","command":"observe 2","token":"optional-shared-token"}
```

Requests are bounded to 4096 bytes, command text to 1024 bytes, concurrent
connections to 16 and queued requests to 64. Each response contains `ok` and
`version`. Observations include the server tick, the agent's local time,
weather and player state. Unknown versions, malformed input and permission failures return
structured errors. Invalid JSON closes the connection after its error response;
valid JSON requests with command or permission errors can continue using it.
Timeouts and host shutdown end outstanding requests.

## Current limits

Agent movement waits for supporting terrain to load. A change of dimension
ends the traveller's current movement and closes their open container.
On a first trip home through the End portal, a controller player sees
the credits in their own panel and can skip them with Start, A or B.
CLI agents return immediately.
Controller, CLI and LAN players riding together can cross in one vehicle.
A ride shared with the keyboard player or with a player on a nested mount
stays behind. A save during a crossing keeps the riders with their
vehicle at the entrance. If the game cannot keep levels loaded, local players still follow
the host and independent `dimension` requests are unavailable.
[Desktop LAN joining](lan.md) uses a separate versioned binary transport;
the JSON-lines agent protocol remains unchanged. Every player has a stable ID (the host is 0; agent profiles
keep theirs in the save and `players` reports them). Hostile mobs chase the
nearest survival player, host or agent; melee, skeleton arrows and explosions
hurt agents with armor, knockback and death drops. Mobs spawn around every
player with per-player caps and stay loaded while any player is near.
Environmental survival damage, death drops and pickups work.
The CLI shares the desktop use path for `place`: blocks, doors, levers and other
usable blocks, buckets and bottles, ender pearls, splash potions, eyes of ender,
and equipping held armor. It also has crafting, chest and storage-vehicle
transfers, anvil, enchanting, grindstone, trade, smithing, eating and sleeping
commands. Screens without a corresponding command, such as a beacon's,
and riding controls still require the desktop player or a controller player.
Agents cannot mine multi-cell doors or beds.
