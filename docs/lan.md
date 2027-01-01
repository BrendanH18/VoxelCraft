# LAN play

[← VoxelCraft](../README.md)

VoxelCraft desktop instances can share a world over TCP. This is VoxelCraft's
own protocol; it does not connect to vanilla Minecraft servers.

## Host and join

1. Load a world, press **Esc → Open to LAN**, select the joining players'
   game mode (it starts at the world's default game mode),
   Command Access and PvP, then **Start LAN World**.
   The pause menu and chat show the chosen port. The world keeps ticking
   while the host's menus are open after publishing, as in Java Edition.
2. On another instance, select **Multiplayer**. A discovered world fills in
   its address when clicked. Alternatively type the host's LAN IP and port
   into Server Address, choose a local profile and press **Direct Connect**.
3. Use normal movement, left-click mining/combat, right-click use/place,
   **E** for inventory, **T** for chat, **Tab** for the player list and **Esc**
   for the menu. **Q** drops items. Every screen works: chests and barrels,
   furnaces, crafting, brewing stands, enchanting tables, anvils, grindstones,
   smithing tables, villager and wandering-trader trades, and boat, minecart
   and mount storage. Clicks, right clicks, shift transfers, armor slots and
   throwing the held stack out of a screen run on the host; search is a
   local view. The recipe book is the guest's own (saved by the host with
   its profile): the host sends it when it changes, and clicking a recipe,
   seeing new recipes and the open and filter settings go to the host,
   which places the ingredients.

The Multiplayer list shows each discovered world's name, address and player
count, and flags a world that needs a different VoxelCraft version. A world
with [mods](#mods) also shows how many it has, and their names in its tooltip;
it is red if this game's mods don't fit.

The local profile is stored in `lan-profile.txt` beside `saves`. Names contain
1–24 letters, digits or underscores. The same profile reconnects to its
inventory, progression, position and bed saved by the host. Two simultaneous
instances need different profile names. Profiles are offline identities,
without account authentication. Use this on a trusted local network.

Host console commands **/kick NAME** and **/pvp on|off** manage players, and
**/save-all** saves the world; like every command that needs permission,
they need the world's **Allow Cheats** (v1.0 R17d). Java's `/save-all`
needs the owner's level, so LAN players can't use it.
PvP defaults off. With it on, players fight with Java's rules: criticals while
falling, enchantment bonuses, Knockback and sprint shoves, Fire Aspect, sword
sweeps, Thorns, and arrows with Power, Punch and Flame. Command Access
(Java 26.3's `guestCommandAccess`) gives LAN players Java's gamemaster
commands, such as `/give`, `/gamemode`, `/tp`, `/xp`, `/effect` and
`/defaultgamemode`, while the world's Allow Cheats is on; with Allow Cheats
off it is greyed. It starts off each time the world opens, as Java's does.
Without it, a LAN player joining outside Hardcore is put into the LAN
game mode (Java's Force Game Mode, on by default); the other
world-management commands remain host-only. They can use
Java's target selectors and the [commands built on
them](agents.md#target-selectors-and-javas-commands-v14), and `/title` and
`/playsound` reach the players they name. `/rotate` and `/tp` turn the
camera of the LAN player they act on.

Players see each other's names (within 64 blocks, hidden while sneaking), arm
swings, eating and block-breaking cracks, and hear each other's footsteps,
blocks and fights.

The host's **Save and Quit to Title** saves all named players, including cursor
and crafting inputs, then sends `Server closed`. A leaving client never saves
or modifies the host's files. Connection and compatibility errors return to
Multiplayer with their reason. The gamepad and JSON-lines agent interfaces
continue to use their existing protocol; they cannot take control of an active
LAN profile.

Direct launch:

```sh
voxelcraft --world friends --host-lan 0.0.0.0:25565 --profile Host [--lan-cheats] [--lan-pvp]
voxelcraft --join 192.168.1.20:25565 --profile Alex
```

A world can only be open in one VoxelCraft process at a time: opening it claims
`session.lock` in the save folder (released when the game exits, even after a
crash), and a second window is sent back to the world list.

Port `0` selects a free port. Discovery sends VoxelCraft-tagged MOTD/port,
player-count and version announcements to Java's multicast group `224.0.2.60:4445` every 1.5 seconds;
entries expire after 5 seconds. Direct Connect supports hostname, IPv4 and
bracketed IPv6 addresses. Discovery may be unavailable when another process
has bound UDP 4445, or when multicast is filtered; Direct Connect still works.

## Dedicated server

v1.11 Track 0 ([record](verification/2026-12-11-v1.11-track-0-foundation.md))
runs the whole game as a dedicated server, as Java's `DedicatedServer` does:
no window, no sound and no host player.

```sh
voxelcraft --server [DIR] [--port 25565] [--seed N] [--bonusChest] [--safeMode]
           [--mods-dir FOLDER] [--no-mods] [--allow-missing-mods]
```

It opens the world in `DIR/world` (the current folder by default), or
creates it there with Java's `server.properties` defaults (Survival, Easy,
view and simulation distance 10), and listens on every interface, on the
port `server-port` names (25565 by default; `--port` overrides it, and `0`
picks a free port, which the log names). Guests join with **Direct Connect** or `voxelcraft --join`, as they
join a world opened to LAN; the server isn't announced on the LAN, as
Java's isn't. Each guest's progress is saved in its profile in the world,
and the level file holds no player. With nobody on for 60 seconds it saves
and stops ticking until someone joins (Java's `pause-when-empty-seconds`).

Before it says `Done`, the server loads the land that
[`/forceload`](map-making.md#keep-land-loaded) and recent portals keep
loaded, in every level, and logs how far it is as Java does (v1.16,
[record](verification/2026-12-31-v1.16-track-0-kept-loaded.md)). With
thousands of marked chunks that can take minutes. Ctrl-C ends the wait and
stops the server cleanly.

```text
Loading 25 persistent chunks...
Preparing spawn area: 28%
Time elapsed: 311 ms
```

Each line typed on standard input runs as a command from the server
itself, with the owner's permission level, at the world spawn in the
Overworld (a leading `/` is optional); a command with no target that needs
one (`/kill` alone) finds nobody, since the server is no entity.
Type `help` to list console commands or `help whitelist` to see usage.
In chat, `/help` and `/help <command>` show what that player can use.
`/locate structure <id>` and `/locate biome <id>` search from there too
(v1.12 Track 2, [record](verification/2026-12-14-v1.12-track-2-server-leftovers.md)),
and from a guest at level 2, a command block or `/execute`, from that
source's own position and dimension; the result is the distance. The
console completes nothing, as Java's doesn't. Commands that read or change
blocks reach the land `/forceload` keeps at any time, also while the server
is paused. `stop`
and the end of standard input save everything and exit 0, as do Ctrl-C and
SIGTERM on macOS and Linux, and Ctrl+C, Ctrl+Break and closing the console
window on Windows (v1.12 Track 2). Windows ends a closed console's process
about five seconds after the close, saved or not, so on a large world type
`stop` instead of closing the window.

If a selected data pack prevents the world from loading, the server
reports the error and stops. Back up the world and repair the pack or
move it out of the world's `datapacks` folder. The optional `--safeMode`
starts with only the built-in data. Saving can remove progress tied to
missing packs. An ordinary restart can discover the packs again.
While the server is running, a failed `/reload` keeps the previous data
and selection for every player.

[Mods](mods.md) in `DIR/mods` run on the server (v1.13). If the world was
last saved with a mod that is now missing, turned off or refused, or has
another major version, the server logs each one and doesn't start, and
nothing is changed. Put the mod back, or start with `--allow-missing-mods` to
open the world without it: its blocks and items are placeholders until the
mod is back, and its code doesn't run. The option is needed at each start for
as long as a mod is missing. A mod that is stopped while the server runs is in
the log, and operators read it in the chat, also when they join later.

### server.properties

v1.11 Track 1 ([record](verification/2026-12-11-v1.11-track-1-config-lifecycle.md))
configures the server with `DIR/server.properties`, as Java 26.4 does. At
every start the file is read and written back with every key Java 26.4
has: a missing file gets Java's defaults, a missing key is added, a bad
value is replaced by its default, and keys Java doesn't know are kept.
If the server can't read an existing file, it stops before opening the
world and leaves the file untouched. Edit it while the server is stopped.
When replacing the file, the server keeps its Unix owner, group and mode,
its Linux POSIX access list or its Windows discretionary access list.
If it cannot preserve those permissions, the original stays in place
and a command that needs to update the file fails.

| Key | Default | What it does here |
| --- | --- | --- |
| `server-ip`, `server-port` | every interface, `25565` | Where the server listens; `--port` overrides `server-port`. `0` picks a free port, which the log names. |
| `level-name` | `world` | The world's folder in `DIR`. |
| `level-seed` | random | The seed of a new world: a number, or text hashed as the Create World screen hashes it. |
| `level-type` | `minecraft:normal` | The type of a new world, by the id of Java's world preset: `minecraft:normal`, `minecraft:flat`, `minecraft:large_biomes`, `minecraft:amplified`, `minecraft:single_biome_surface` or `minecraft:debug_all_block_states`. Any other makes a `minecraft:normal` world and a warning in the log. |
| `generator-settings` | `{}` | A flat world's layers, biome and structures, as Java's JSON has them. Mistakes in it are logged and left out, and without `layers` it is Java's own flat world (bedrock, two of dirt and grass, with villages and strongholds); text that is no JSON object keeps the server from starting, as in Java. |
| `generate-structures` | `true` | Off, a new world has no villages, strongholds, fortresses or other structures. |
| `gamemode` | `survival` | The default game mode, set at every start: new players join in it. |
| `force-gamemode` | `false` | On, every player joins in the default game mode, and `/defaultgamemode` moves everyone online. |
| `difficulty` | `easy` | The server reads this at every start and writes changes made with `/difficulty` back to the file. Hardcore stays Hard. |
| `enable-status` | `true` | Turn this off to stop answering server list pings. Players can still connect directly. |
| `hide-online-players` | `false` | Turn this on to omit player names from the status reply. The online count and player limit stay visible. |
| `hardcore` | `false` | A new world is Hardcore: Hard, and a player who dies can only spectate. |
| `view-distance`, `simulation-distance` | `10` | Chunks sent to guests and ticked round them (2 to 32; guests also stop at the LAN's 8). |
| `pause-when-empty-seconds` | `60` | With nobody on this long, the server saves and stops ticking; `0` never pauses. |
| `log-ips` | `true` | The login line shows the player's address. |
| `allow-flight` | `false` | Nothing to change: guests move by the server's own physics, so nobody floats long enough to be kicked. |
| `motd`, `max-players`, `white-list`, `enforce-whitelist`, `op-permission-level`, `function-permission-level`, `spawn-protection`, `player-idle-timeout` | `A Minecraft Server`, `20`, `true`, `false`, `4`, `2`, `16`, `0` | The server list's status, and the operators and admission [below](#operators-whitelist-and-bans). Java 26.4 turns the whitelist **on** in a new file. |
| `online-mode` | `false` | Always written `false`: VoxelCraft has no accounts. |

`level-seed`, `level-type`, `generator-settings`, `generate-structures`,
`hardcore` and the `--bonusChest` option matter only when the server creates
its world ([record](verification/2026-12-22-v1.14-track-0-world-options.md)).
A world that is there keeps what it was made with.

`--bonusChest` puts a [bonus chest](gameplay.md#bonus-chest) at the world
spawn before the server says `Done`. As in Java it does so in a Hardcore world
too, which the Create World screen doesn't offer. It does nothing in a
`debug_all_block_states` world. A new [debug world](gameplay.md#debug-mode)
starts with Spectator as its default game mode whatever `gamemode` says; from
the second start on `gamemode` holds, as in Java, so set it to `spectator` to
keep new players in the air over the grid.

The other keys (`enable-rcon`, `enable-query`, the `resource-pack` keys,
`management-server-*`, `initial-enabled-packs` and the rest) are written with Java's defaults and
ignored. Java 26.4 has no `pvp` or `enable-command-block` key: they are the
`pvp` and `command_blocks_work` game rules. Players can hurt each other on
a server (the `pvp` rule's default, which VoxelCraft doesn't store yet),
and `command_blocks_work` decides whether command blocks run. A 64 x 64
`DIR/server-icon.png` (or the world's `icon.png`) is read for the server
list; any other size is logged and ignored.

### Logs

The log goes to standard output and to `DIR/logs/latest.log`, one line
each as Java's server writes them (`[HH:MM:SS] [Server thread/INFO]:
message`): the startup lines, each login with its address and position,
joins and leaves, chat (`[Not Secure] <Alex> hello`, since nothing is
signed), what the console's commands print (`System chat: …`), and the
stop. At every start, and at midnight, the last `latest.log` is
compressed to `logs/YYYY-MM-DD-N.log.gz`, named by the day it was written;
each day keeps its last 7, as Java's log4j setup does.

The server saves every 6000 ticks (five minutes at 20 ticks a second)
without a log line, as Java does, and not while `/save-off` holds.
When ticks fall over two seconds behind it logs Java's "Can't keep up! Is
the server overloaded? Running Xms or Y ticks behind" and skips them, at
most once every 15 seconds.

### Operators, whitelist and bans

v1.11 Track 2 ([record](verification/2026-12-11-v1.11-track-2-players-permissions.md))
keeps Java's four lists in the server's folder, in Java's JSON layouts, so
a Java server's files work as they are: `ops.json`, `whitelist.json`,
`banned-players.json` and `banned-ips.json`. Missing files are created
empty at start; a file that can't be read is logged, left untouched and
treated as empty until the list next changes. VoxelCraft has no accounts,
so a player is the offline-mode UUID Java derives from the name
(`OfflinePlayer:<name>`): Java's offline servers list the same UUIDs.

- **Permission levels.** A guest's level is its `ops.json` level (0 to 4),
  or 0 when it isn't an operator; Open to LAN's command access doesn't
  apply on a server. Each command needs Java's level: 2 for the cheat
  commands (`/time`, `/gamemode`, `/tp`, ...), 3 for `/kick`, `/op`,
  `/deop`, `/ban`, `/ban-ip`, `/banlist`, `/pardon`, `/pardon-ip`,
  `/whitelist` and `/setidletimeout`, 4 for `/save-all`, `/save-on`,
  `/save-off` and `/stop`. A command above a player's level doesn't exist
  for them. `/op` gives `op-permission-level` (4); functions run at
  `function-permission-level` (2). The console is level 4.
- **Joining.** In Java's order: a banned player is refused with the ban's
  reason (and its expiry, if it has one), a player not on the whitelist
  while `white-list` is on is refused ("You are not white-listed on this
  server!"; operators always may join), then a banned IP address, then a
  full server past `max-players` (20; an operator with
  `bypassesPlayerLimit` still joins). The refused guest's screen shows the
  text under "Failed to connect to the server". The same player joining
  again from elsewhere closes the old connection ("You logged in from
  another location").
- **Commands.** `/op`, `/deop`, `/ban <player> [reason]`,
  `/ban-ip <address|player> [reason]`, `/banlist [ips|players]`,
  `/pardon`, `/pardon-ip`, `/whitelist on|off|list|add|remove|reload`,
  `/kick <players> [reason]`, `/list [uuids]`, `/save-all [flush]`,
  `/save-on`, `/save-off`, `/setidletimeout <minutes>` and `/stop`, with
  Java's syntax and messages. Both forms of `/list` count everyone online
  once, including players in other dimensions and those travelling between
  them. You can specify a player by name even when they're offline.
  `@a`, `@p`, `@r` and `@s` select online players. What a command
  changes is told to the other online operators as `[Name: message]` and
  written to the server's log. `/kick` and bans disconnect the player with
  the reason on their screen. With `enforce-whitelist` on, turning the
  whitelist on, reloading it or removing a player disconnects the online
  players who aren't on it. `/save-off` stops the automatic saves (not
  `/save-all` or stopping). On the desktop only `/kick` exists: the host
  kicks LAN guests from a world opened to LAN.
- **[Command suggestions](gameplay.md#command-suggestions).** The host
  supplies choices as a guest types or presses **Tab**. The guest sees
  commands at their permission level, the literals (`/whitelist`'s,
  `/banlist`'s, `/save-all flush`),
  and Java's names for each: online players who aren't operators for
  `/op`, the operators for `/deop`, the banned players and addresses for
  `/pardon` and `/pardon-ip`, the whitelist for `/whitelist remove` and
  the online players not on it for `/whitelist add`, and the online
  players and `@a`, `@p`, `@r`, `@s` for `/ban` and `/kick`. A name matches
  where any part of it starts (`al` finds `big_alex`). `/ban-ip`'s
  address, reasons and `/setidletimeout`'s minutes suggest nothing.
- **Spawn protection.** Players who aren't operators can't break, place
  on or use blocks within `spawn-protection` (16) blocks of the world
  spawn, a square on the horizontal axes in the spawn's level. Moving
  the spawn to a custom level moves that square too. A CLI player needs
  both an operator entry and command access on the listener to be exempt.
  Protection is off while nobody is an operator, or at radius 0.
- **Idle timeout.** With `player-idle-timeout` above 0 (or set by
  `/setidletimeout`), a guest that hasn't moved a key, clicked, typed or
  used anything for that many minutes is disconnected ("You have been
  idle for too long!"); turning alone doesn't count, as in Java.

## Authority and wire format

The desktop host alone advances survival, mobs, world systems and inventories
at 20 Hz. Joining clients render a replica and send movement/look/button input.
Mouse press/release edges are queued in order so short taps survive movement
coalescing. Remote hands use `Game::puppet_body`, the same mining/use/combat rules as local
controllers. Slot clicks are bounded and checked against the actual host screen;
container reach and block type are rechecked before transfer. Client prediction
uses the engine's collision physics; acknowledged input is removed, remaining
inputs replay from the authoritative position/velocity. Remote player/mob
positions and arrows interpolate between snapshots.

Protocol **25** requires an exact protocol and game-version match (7 since
2026-11-27: a click carries the clicked bundle's selected stack, Java's
`ServerboundSelectBundleItemPacket`, as one more byte; 8 since 2026-11-30:
the Map packet carries map images; 9 since 2026-12-01, v1.1: map markers
carry banner names, arrows their effect colours, and particles add the egg
crack, so v1.1 builds, still versioned 1.0.0, refuse 1.0 peers; 10 since
2026-12-02, v1.2: the state carries an overlay message and nearby pots'
sherd sides, particles add teleport bursts, squid ink and gusts, and blocks
include vines on several faces, aged kelp and cave vines, snowy podzol and
mycelium, faced beds and hung bells; 11 since 2026-12-03, v1.3: the
state adds `pot_wobbles`, `off_swing`, `draw`, `draw_off`, and `illusion`; 12 since 2026-12-03, v1.4:
the state adds `advancements`, `statistics` and `shown`; 13 to 18 for
v1.5 to v1.10, each release's additions in its records; 19 since
2026-12-11, v1.11: the status exchange below; 20 since 2026-12-14,
v1.12: the player list, command suggestions and styled text).
Protocol 21 adds the list of choices in tag 57 (2026-12-19).
Protocol 22 carries the [mob appearance fields](verification/2026-12-21-lan-appearance.md)
in the existing State packet, tag 5, and adds
[sign updates](verification/2026-12-21-sign-interactions.md) on tag 60 and
[lectern pages](verification/2026-12-21-books-lore.md) on tag 61
(2026-12-21). Protocol 23 (2026-12-22, v1.13) adds the
[exchange of mods](#mods) on tags 62 and 63 and a mod's messages on tag 64,
and carries mods' menus and custom mobs in the existing State packet.
Protocol 24 (2026-12-23, v1.14) ends Welcome with the
[world's type and options](verification/2026-12-22-v1.14-track-0-world-options.md)
and measures [latency](verification/2026-12-22-v1.14-track-7-hands-view-hud.md)
on tag 37. Its State packet has optional fields for what a player is using
or sees through, for more of a mob's look and for an evoker's fangs.
Arrows, thrown potions and clouds in the State packet have an optional
`colour` (three numbers from 0 to 255) when their potion has a colour of its
own; its effects stay with the host. A Spectral Arrow's row says `spectral`,
for its colour and the sparks behind it. A guest's own state has an optional
`cooldowns` (group, seconds left, seconds in all) for what a stack's own
`use_cooldown` started. A group's name over 128 bytes travels as its first 64
and a hash, and the guest shortens its own stacks' names the same way. What
its held and worn stacks add to its attributes isn't sent: the guest works
that out from its inventory.
Protocol 25 (2026-12-24, v1.15) sends the host's
[custom dimensions](#custom-dimensions) on tag 43 and allows their keys in
Welcome and Map. Use the same build on both ends.

Each frame starts with a little-endian `u32` payload length, followed by a
packet byte. The maximum payload is 256 KiB. Hello includes a `u16` protocol
version, game version and profile. Welcome supplies the seed, generation
version, dimension and player ID. Since v1.14 it also carries the world's
[type and structures](saves.md#a-worlds-type-and-options) in at most
60,000 bytes of text, empty for a default world, else
`{"generate_structures":…,"generator":…}`. The guest's own generator takes
them for what the host doesn't send, such as biomes and the sea level, and a
guest that can't read them leaves. Input contains a sequence,
four `f32` values (yaw/pitch/forward/right), button bits and selected slot.
Nonfinite values, movement outside −1…1, unknown buttons/slots, malformed RLE
and out-of-range block states are rejected. Text is bounded to 1024 bytes.
A guest's book editor sends its own Book packet instead (issue #97): flags
(off-hand, signed), the title when signed, and up to 100 pages, each text a
`u16` count of UTF-16 units, the unit Java's limits count (32 for the title,
1024 per page), so the largest book, about 205 KB, fits a frame.

A guest requests suggestions with tag 56, a `u32` id and the command
line (wire limit 32,500 bytes, chat limit 1,024). The host answers the
latest request in each batch with tag 57, the same id, a `u16` byte
offset, a `u16` count and that many UTF-8 words with `u16` byte lengths.
There are at most 1,000 words and 32,500 bytes of text in a reply. Each
word replaces the suffix starting at the offset. The guest accepts only
the latest reply for the unchanged line while chat is open.

A connection may open with a status request (tag 50, empty) instead of
Hello, as Java's status protocol does (v1.11 Track 3,
[record](verification/2026-12-11-v1.11-track-3-saved-servers.md)). The
host, desktop or headless, answers with a status response (tag 51: Java's
`ServerStatus` JSON, the rest of the frame: `description`, `players`
with up to 12 sampled names, `version` and an optional 64×64 PNG
`favicon`), echoes one ping (tag 52, a `u64`), and closes with "Status
request has been handled" without admitting a player. A host keeps four
connections of room above its player cap so a full server still answers;
the cap applies at Hello. A host too old to know tag 50 drops the
connection; the Multiplayer screen then sends a Hello with protocol 0 and
reads the host's version from its "Version mismatch" refusal, so the row
shows the version as incompatible. With `enable-status=false` a dedicated
server closes both probes without a reply. A regular login still goes
through its version and admission checks.

The host sends each joined guest the server's player list (tag 53, v1.12
Track 1, [record](verification/2026-12-14-v1.12-track-1-players-across-levels.md)):
a `u16` count, then each player's name (a `u16` length and at most 24
bytes) and game mode (a byte: 0 Survival, 1 Creative, 2 Adventure, 3
Spectator), at most 2048 players. It goes on joining and whenever a
player joins, leaves or changes game mode, whatever level each is in, as
Java's `ClientboundPlayerInfoUpdatePacket` does. The guest's Tab list names
everyone on it, a spectator in italics; before the
first list arrives (or from a host without tag 53) it names the players
in its snapshots.

A guest who spectates (v1.14 Track 9,
[record](verification/2026-12-22-v1.14-track-9-keys-debug-spectators.md))
sends its look and its attack button as ever, and the host's rules decide
what the click sees through. The guest's own state then has an optional
`camera`: `eye`, the eye height to look from, and `player` or `entity` with
the number of what it watches, or neither for something without a number.
Then `of`, its kind and place, lets the guest find its own copy, to leave it
out of the view and to move with it between snapshots. Through a player,
`speed` and `use` (the item in use and the ticks it has been) say what
widens or narrows that player's own view
([record](verification/2026-12-23-v1.14-leftovers-spectators.md)). An older
host sends none of the three, and an older guest ignores them.
While the camera is there the guest takes its look and place from the host
and predicts nothing. The attack and use buttons are the whole of what it
asks for: the host decides what a click sees through, looks into or travels
by, refuses every change in a screen a spectator looks into, and plays no
sound for it. Two text commands carry the rest: `fly_speed <0..0.2>`,
the wheel's speed, and `spectator_teleport <name>`, the menu's. The host
takes either only from a spectator, refuses a speed that isn't a finite
number in that range, and looks the name up among its players. No packet tag
is used.

Who watches a player goes along when that player changes level, and lets go
of it there (`Entity.teleportSpectators`): the host's guests follow it, and
the host, if it spectates, follows a guest. Until the one they watch has
arrived they stay where it left. A player who dies or leaves the game is let
go of at once, as in Java. A mob that goes through a portal is let go of,
where Java takes its spectators along.

Tag 37 (v1.14 Track 7, [record](verification/2026-12-22-v1.14-track-7-hands-view-hud.md)) measures each guest's latency for
the Tab list's bars. Its first byte says which of two messages follows:

- 0, a `u64`: every 15 seconds the host sends each joined guest a number,
  and the guest sends it straight back. The host averages the round trips
  as Java does, `(latency × 3 + time) / 4`. It waits for one number at
  a time and ignores any other. The time is only for show.
- 1, host to guest: a `u16` count, then a name (a `u16` length and at most
  24 bytes) and a `u32` of milliseconds each, at most 2048. It goes to
  everyone every 600 ticks and to a guest as it joins. A player it doesn't
  name shows five bars: the host and those playing on its computer.

A player's snapshot carries what either hand is using as `use`
(`[animation, off-hand, ticks, length]`), which replaces `draw`,
`draw_off` and `eat`, and a guest's own its `totems`, the count that starts
the turn of whatever saved the player over the view, with the stack in `totem` when
that isn't a plain Totem of Undying. The animation is the stack's own when
its components choose one. `leave_bed` is the guest's Leave Bed button.

Chunk packets contain three `i32` coordinates and `(u16 length, u16 block
state)` RLE pairs totaling exactly 32³ cells. After Welcome the client asks
for its own render distance; the host streams the smaller of that and its own,
capped at 8 chunks (256 blocks, Java's 16), plus two rings so edge chunks have
all their meshing neighbours, nearest first. The host keeps that radius loaded
around every remote player. A joining client evicts nothing until the host has
sent its real position, so chunks already delivered are never dropped. When a
chunk the client has changes, the host sends just the changed cells (an Edits
packet: chunk position and `(u16 index, u16 state)` pairs) unless more than
1024 changed, and the whole chunk otherwise. Clients never generate terrain or
tick the world; fluids, fire, redstone and edits all arrive this way.

State packets carry bounded JSON within the binary frame, versioned with the
binary framing:

- the player's own state (vitals, XP, effects, seat) and its open
  screen (container contents, work slots, brewing stand, merchant offers or
  vehicle storage);
- an optional `elder_curse` event for the affected player only. Both
  boolean values show the image. Only `true` plays the sound. Restoring
  Mining Fatigue from a save does not repeat the event.
- other players as a lite pose, the host's own as anyone's: position, look,
  held item, armor, health, seat, arm swing, eating, sneaking, sprinting
  (`sprint`), gliding and `pose` (Java's `DATA_POSE`, numbered 0 standing,
  1 crouching, 2 swimming, 3 gliding, 4 spinning, 5 sleeping). The guest moves
  their legs, body, wings and swim itself, as `RemotePlayer.tick` does. Book
  and storage contents are omitted from other players' equipment, and a stack
  whose text is over 2 KiB leaves out what isn't seen on it;
- time and weather, including the optional `day_count` and
  `thunder_strength` fields. The guest applies the snapshot before
  replaying unacknowledged input, so rain can enable Riptide. Replay
  does not advance a horn or bundle timer again.
- nearby mobs. Each pose includes the mob's age group,
  animation clock and light. In a frozen game (`/tick freeze`) a mob whose
  clock stands still isn't animated. It also carries the active appearance fields,
  including a cold strider's coat and shiver, a piglin's hands and pose,
  conversion shake, an enderman's carried block and raised head, an
  illager's arms, a vex's charge, a ravager's bite, stun and roar, a copper
  golem's reach and spin, the potion a witch is drinking, a mount's
  coat, gear, leather horse armor dye, reins, tail and jump charge, a
  breeze's or warden's pose, a shulker's lid, a wither's side heads and
  charge, and a creeper's or sulfur cube's lit fuse. Since
  v1.14 it also carries a parrot's dance, how far a goat has lowered its
  head, what a panda holds to its mouth and whether a happy ghast has its
  ropes out. A hunting zombie's or skeleton's raised arms, how far a skeleton
  has drawn its `bow` and that a drowned or guardian `swims` travel the same
  way, and `beam` is where a guardian's beam ends and how far it has charged.
  `leash` is where a lead ends, with `knot` when that is a fence and `led_by`
  when it is a player, mob or boat.
  `act` is a short list of numbers for what a panda, polar bear, armadillo,
  sniffer or fox is doing, such as how far into its roll a panda is, how far
  a wet wolf has shaken and how long a sheep still grazes. `air` says that a
  parrot, bee, chicken, rabbit, turtle or axolotl is off the ground. A frog's
  croak, leap or tongue is its `pose`, a pufferfish's size `puff`, a glow
  squid's dark ticks `dark` and an axolotl playing dead `dead`. The next pose
  clears any of these fields it omits (a wither's heads stay where they were).
  The larger look supplies a salmon's size, a tropical fish's variety, a
  turtle's eggs, the name, collar, wool, profession, mount health and
  other equipment on first sight, after a level or mob kind change and once a
  second.
  The host sends the stride at the same times and while hurt. Guests
  derive the walk from motion in between.
- boats and minecarts (since v1.14 a boat's `row`, the angle of each paddle
  that rows, and `hurt`, its rocking from a hit, both left out while still),
  dropped items, arrows, thrown pearls, potions, snowballs, eggs and llama spit, fishing bobbers, eyes of ender, fireballs
  (since v1.14 also how long a pearl, potion, eye or thrown item has flown,
  how long an arrow that hit still shivers, which way an arrow, a trident or
  spit in flight pointed a tick ago, whether a rocket burns or was
  shot at an angle, and in an optional `stacks` the stacks of those thrown
  things that are more than their plain item, for a resource pack's models),
  an evoker's fangs once they rise (v1.14), dragon breath, XP orbs, primed
  TNT, falling blocks and the Ender Dragon fight (pose, health for the boss
  bar, crystals and beams, fireballs);
- the raid bar (`raid_bar`: the title code and progress) while the player is
  in a raid, as Java's `ServerBossEvent` shows it to every raid player
  (v1.0 final F6; a snapshot without one hides it);
- sounds (dense bank keys) and particle requests near the player (a
  teleport's portal particles as Java's two events, entity event 46 and
  level event 2017, since v1.2; most others too since v1.14, one event the
  guest makes the particles of, see [particles](particles.md)), and every
  player's block-breaking progress within 32 blocks. The guest plays its
  own riding and elytra loops, as Java's client starts them;
- the text of signs and the contents of shelves and chiseled bookshelves
  within 160 blocks, nearest first up to 64 KiB, sent when any of them
  changes or the player has moved 16 blocks since the last send;
- the sides of the decorated pots within 160 blocks that aren't four
  bricks (the 128 nearest, `x,y,z=sides`), sent when they change (v1.2);
- the food on the campfires within 160 blocks (`campfires`: each cell with
  its four stacks, not how far done they are) and the mobs in the spawners
  and trial spawners there (`cages`: the mob, and for a spawner how many
  waits it has begun and the ticks left of the last), the 128 nearest of
  each, sent when they change (v1.14). The guest draws them, turns the mobs
  and makes their smoke itself. Both are optional fields: an older host
  sends neither and an older guest ignores them;
- an overlay message for the player, once: the "… is locked!" of a lock
  that refused them (Java's `sendOverlayMessage`, v1.2);
- the song of a jukebox started within 64 blocks (`["nowplaying", song]` in
  `shown`), for "Now Playing" in the guest's own language (v1.14);
- a request to open the sign editor (Java's `openTextEdit`) after the player
  places or uses a sign. The first request supplies the text, colour, side
  and a serial. Later snapshots keep the serial while the edit remains
  valid. Done sends `SignUpdate` with the serial and four literal lines,
  each limited to 384 UTF-16 units. The host owns the position and side,
  checks the editor, permissions, reach, wax and spawn protection again,
  then consumes the request. A command or custom action on a sign runs
  from the server's saved text. A guest's ordinary edits cannot add one.

When a guest reads a lectern, the host sends the current page, page count,
position and open flag on tag 61. Page changes update a reader in reach.
The host closes the reader when the book is replaced or removed, or access
ends. Page and take requests require that guest to be reading that book
at that position. The server checks reach, game mode and spawn protection
again. Held books travel with the guest's inventory before the open request.

After a pack change, the host sends behaviour tags, block sound sets,
recipes, advancements and dialogs in that order (tags 22, 42, 15, 16, 30).
The [transfer code](../src/app/lan/pack_parts.rs) splits each payload into
parts of at most 128 KiB. The guest keeps its prior install through the
last dialog part. A missing, repeated or out-of-order kind fails the
transfer. A payload above 32 MiB gets an explicit placeholder so the
guest can clear that kind and report it. Recipe and advancement progress
wait for the matching install. If another reload happens during a
transfer, the current one finishes before the newest one starts.

Seated clients take their position from the host instead of predicting walking,
so boats, minecarts, pigs, striders, horses, llamas and camels work. Snapshots
are capped (256 mobs, items and arrows, 128 of each other entity) within 160
blocks; a crowded frame sheds extras, sign and shelf contents (sent again
next tick), decorations, items, mob looks, mobs, the detail of the open
screen's stacks and then that screen's contents rather than exceeding
256 KiB. Dropping the larger looks leaves the pose fields intact. Dropping
the whole list clears the guest's mobs. Both cases make the host retry the
looks on the next snapshot.

The host sends a guest's inventory, cursor and crafting grid on change, independently of
tick state ([#104](https://github.com/BrendanH18/VoxelCraft/issues/104)).
Each Inventory Part packet carries a final-part flag followed by up to
128 KiB of the serialized update. Large stacks already in the previous
inventory, such as a book moving to the cursor, travel as references.
The guest keeps the previous inventory until all parts arrive and continues
receiving movement acknowledgments during the transfer. Clicks outside the
inventory panel include the displayed revision so a delayed click cannot toss
a different stack after the cursor changes. The host ignores slot clicks
from before a pending multipart update. Crafting clicks include the grid size
so a delayed click from the 2×2 panel cannot affect the 3×3 table.
Spill stacks awaiting a drop stay on the host. Inventory updates are capped
at 32 MiB. If a storage payload exceeds the stack decoder's field limit or
the remaining update budget, the guest sees the item and the host retains its
contents. Saved guest inventories and Ender chests keep those contents
across reconnects. If either fails to load, the host refuses the login
and keeps the saved profile for recovery. Held books get first use of
the inventory payload budget. The host opens a held book for the guest
and accepts edits only after sending its full stack.

An open Ender chest travels in the 256 KiB tick snapshot, and so does a
chest or barrel. For an Ender chest, and for one whose stacks have over 64 KiB
to say, the host reserves room for every slot's item and count, then sends as much
detail as fits. A large shulker box can appear without its contents
while the host keeps the full stack and processes clicks against it.

Sockets are nonblocking during gameplay. Each peer has at most 2 MiB queued;
chunk sending yields at 512 KiB backlog and sends at most 32 new chunks per
host tick. Polling limits bytes, frames and accepts. A desktop host admits at
most eight joined guests. The LAN advertisement and `/list` include the
host for a total capacity of nine. A dedicated server admits
`max-players` (20 by default). Either accepts a few more connections, so a status
request or a refused player still gets an answer. These limits apply only to
players online. Worlds keep past guests' profiles in the `agents` array in
`level.txt` and load each session when that guest joins. Older builds read
only the first 32 profiles, so saving a larger world with an older build
can discard later profiles. An incomplete handshake expires after
5 seconds, inactive sockets after 15 seconds, and held input after 0.5 seconds.
Shutdown drains pending ordered frames with a 100 ms deadline before closing.

The game keeps each different item name, book and set of item components in
memory until it closes. So a guest's books, commands, anvil names, command
block edits and dialog answers may add 8 MiB of them at once, about 20 full
books, and 32 KiB more each second. All guests together may add 64 MiB at once
and 64 KiB each second, whatever names they join with. Past that the guest reads
`That is too much new text; wait a while` and these wait; everything else they
do goes on.

While clients are connected the host logs `LAN stats` every ten seconds: tick
time and bandwidth.

### Mods

v1.13 Track 11
([record](verification/2026-12-22-v1.13-track-11-multiplayer.md)). The
handshake is now Hello, Host Mods, Guest Mods, Dimensions, Welcome. The host
answers a Hello that has its protocol and game version with its mod list
(tag 62), the guest answers with its own (tag 63), and only then does the
host admit it. Each side sends a list even if it is empty. The version is
checked first, so another version gets "Version mismatch" as before. A dedicated
server also checks bans, the whitelist and room before it sends its list.
The guest sends its list even if it already knows that it doesn't fit, so that
the host can log why. It sends nothing else before its list: its connection
keeps what the game sends early and passes it on afterwards, in order. A host
closes a connection that answers with another packet.

A list is a count (`u8`, at most 64), a hash of the numbering (`u128`, 0
without custom content), and for each mod:

| Field | Form |
|---|---|
| flags | `u8`: 1 adds blocks or items, 2 has code for this side to talk to; others are refused |
| id, name, version | `u16` byte length and UTF-8, at most 32, 256 and 256 bytes |
| definitions | `u128`, only with flag 1: the hash of the mod's block and item definitions |

Numbers are little-endian. The numbering hash covers every registered state
and item in order. A wrong length, a count that isn't true, an id that isn't
one or comes twice, and bytes left over end the connection. Names and versions
lose control characters, `§` and direction marks and are cut to 64 characters
when they are read; a name with nothing left becomes the id.

Both sides compare the lists as [Mods](mods.md#multiplayer) describes
(`src/lan/mods.rs`). The one that refuses sends Disconnect with a reason of at
most 1,000 bytes. A mismatch looks like this in the host's log:

```
Alex can't join, their mods don't match: missing gems 1.2.0; not on the server: ores 0.3.0
```

Mod Message (tag 64) goes both ways after Welcome: the channel (`u16` length
and at most 97 bytes) and JSON text, the rest of the frame, at most 32 KiB.
A frame outside these bounds ends its own connection, like any bad
frame. Text that isn't JSON, a mod the receiver lacks and anything over the
message bounds are dropped. A side with more than 1 MiB queued for the other
sends no more messages until that has gone out.

The status JSON has a `mods` key if the host has any:
`{"count": 2, "content": "<32 hex digits>", "list": [{"id", "name", "version",
"content"}, ...]}`. The top `content` is one hash over the mods with blocks or
items and the numbering, missing when there are none; two games fit exactly
when theirs are equal. `list` is missing with `hide-online-players=true`. LAN
announcements add `[M]2/<32 hex digits>[/M]`, or `[M]2[/M]` without custom
content; the names come from one status request to each such game.

### Custom dimensions

After the mod lists agree, the host sends Dimensions exactly once, before
the first Welcome. Tag 43 is followed by the format version byte, currently
1. A little-endian `u16` counts the following UTF-8 bytes, at most 60,000.
An empty string clears the previous world's definitions. Otherwise the text
is a JSON object keyed by at most 16 custom level IDs. Each value holds the
level's type and generator. The host resolves references to pack-defined
types before sending them, so a guest needs no copy of the pack. The
definitions stay fixed across `/reload` and every trip in this connection.

The guest checks this data with the same reader that checks packs. It accepts
only a built-in name (`overworld`, `nether`, `end`) or a key in this host's
list in Welcome. Names are at most 192 bytes. On a trip, a new Welcome
precedes that level's chunks and state. The world seed, generation version,
player ID and root world options stay the same. The guest builds its local
generator from those options and the destination's definition. Invalid data,
out-of-order login packets and state naming another level end the connection.

The guest clears the old level's entities, particles and pending movement on
arrival. Maps belong to the whole save, so later patches still have the
original image to update. The map's dimension byte is 0, 1 or 2 for the
Overworld, Nether or End, or 3 followed by a `u16` byte count and the custom
key. A map can remember a removed level without allowing travel to it.
See the [LAN dimension checks](verification/2026-12-24-v1.15-lan-dimensions.md).

## Headless verification

The device-free protocol exerciser uses real `World` streaming, `Agent` physics
and validated actions. Its world is temporary, and its smaller state schema is
marked `harness`; it is for tests, not a dedicated desktop server. Desktop
clients reject it with an explicit explanation. v1.10 Track 1: it keeps a
level per dimension. Its `dimension <name>` command sends only the player
who runs it. The harness finds or builds an exit portal once that ground
has loaded. Each snapshot names the player's `dimension`. With `--save`,
each profile keeps its level
(`tests/lan_dimensions.rs`). The harness takes the list of custom levels
active when the host starts. Trips multiply X and Z by the source level's
coordinate scale divided by the destination's, then clamp the result to
the destination border. A returning player can join
directly in a custom level (`tests/lan_custom_dimensions.rs`).
It has no [mods](#mods), so a host with custom blocks or items refuses it, and
as a host it refuses a guest that has some.

```sh
cargo run --release --no-default-features --bin voxelcraft-lan -- \
  --host-lan 127.0.0.1:25566 --ticks 400
cargo run --release --no-default-features --bin voxelcraft-lan -- \
  --join 127.0.0.1:25566 --profile Loopback --ticks 100
cargo test --release --test lan_loopback -- --nocapture
```

The in-process loopback test opens real TCP connections with no window/GPU,
checks protocol/version rejection, exact initial chunk replication (including
extended block states), a validated placement replicated back to the client,
cheat rejection, a second client seeing the same edit, and clean disconnect.
Codec tests cover fragmented frames, bounded queues and malformed input;
desktop adapter tests cover slot context and player-state round trips.

On an Apple M5/macOS release build (2026-10-10), the isolated flat-platform
loopback fixture reached its first authoritative chunk in **2.55 ms**, with
**601 bytes** received at that point; placement round-trip was **12.93 ms**.
The full handshake/edit/cheat-rejection exercise received **29,093 bytes** and
sent **74 bytes**. Terrain workers run concurrently, so totals vary with the
number of additional chunks completing during the exercise. These figures
measure the fixture, not completion of a full rendered-world join.

A separate-process, generated-world harness run at 20 Hz reached handshake /
first chunk in **56.27 / 56.29 ms** (the CLI polls every 50 ms). Over the
40-poll/two-second client run it received **612 chunk snapshots**,
**3,527,700 bytes** and sent **1,055 bytes**: about **1.76 MB/s** including
initial terrain transfer. This is initial-load bandwidth, not steady state.

## Desktop acceptance checks

`tools/lan_check.py` runs a real desktop host in a throwaway data folder and
drives protocol clients through the P0A scenarios (needs a display and a
release build):

```sh
cargo build --release && python3 tools/lan_check.py
```

It still speaks protocol 6, which a host refuses today, so it has to be
brought up to date before it can run again. The tests in `src/app/lan/` and
`tests/lan_*.rs` cover what changed since.

It checks join timing; two players racing for one chest stack, one block and
its drop (items are conserved, the drop is picked up once); movement
acknowledgments while a guest carries two full books; death and respawn;
reconnecting to the same profile; a host restart from `/save-all`; portal entry
by a LAN player; a 2.8 km teleport streaming new terrain; joining while water,
lava, fire and primed TNT are active; PvP on and off; and the host traveling
through a portal into the Nether (before v1.10 its players followed; now
they stay).

Measured on an Apple M5 (macOS, release build, 2026-10-12, loopback):

| | |
|---|---|
| Handshake / first chunk / first state | 4–21 ms / 31–79 ms / 32–79 ms |
| Steady-state traffic, one idle client at spawn | about 27 KiB/s (under 1 KiB/s of it block edits) |
| Two active clients, one streaming new terrain | 50–240 KiB/s per client |
| Host tick with two clients | 3.6–5.5 ms average, 11–17 ms worst |
| New terrain after a 2.8 km teleport | 300+ chunks in 0.5 s |
| Joining a busy area (fluids, fire, TNT) | first state in 30–50 ms |
| Following the host to the Nether | 5–6 s (the 4 s portal wait plus loading) |

## Current limits

- v1.10 Track 1 ([record](verification/2026-12-10-v1.10-track-1-per-player-dimensions.md)):
  each LAN guest plays in its own dimension, as Java's players do. Its
  Nether portal, End portal, End gateway, pearl, `/tp` or `/execute in` to
  another dimension and its respawn move that guest alone, and the host's
  own trips leave the guests where they are. A guest in another level than
  the host's is streamed that level's chunks, entities, block events,
  sounds and particles, and its level keeps loading and ticking round it.
  Each guest's level is saved with its profile and it rejoins there; a
  profile from before v1.10 names the host's dimension and loads as
  before. The End credits roll on the guest's own screen the first time it
  leaves the End (`seen_credits` on the profile). Split-screen and agent
  players still share the host's view of the world and travel with the
  host. The players drawn are those of the guest's own level.
- v1.12 Track 1 ([record](verification/2026-12-14-v1.12-track-1-players-across-levels.md)):
  commands and selectors see every player in the game, whatever level it
  is in, as Java's `PlayerList` does: the console's, command blocks',
  functions' and every player's commands. `@a`, `@p`, `@r` and names reach
  players in other levels and between levels, and a UUID any player in a
  level; `distance`, `x`/`y`/`z` and `dx`/`dy`/`dz` keep a selector to the
  source's level. `/tp` to a player takes the one sent into that player's
  level. `/msg` and `/title` reach any guest, and `/playsound` the guests
  in the source's level, as Java's `PlaySoundCommand` does. Each guest's
  Tab list names every player (tag 53, below).
- A data pack payload too large to send (over 32 MiB, issue #147) clears
  that part of the guest's copy back to the built-in data, and the guest is
  told in red in its chat which part couldn't be sent.
- Profiles are offline identities on a trusted network: there are no accounts,
  and the transport is neither authenticated nor encrypted. This connects
  VoxelCraft to VoxelCraft only, not to Minecraft servers.
- Input is coalesced per server tick with correction and replay rather than a
  jitter buffer, so high-latency links (beyond a home LAN) will feel rubbery.
- PvP is remembered in the world's save (`lan_rules`) and is the default
  the next time it opens; Command Access starts off, as Java's does; the
  game mode starts at the world's default game mode.
- Automated checks run separate processes on one Mac; play across real
  Windows, macOS and Linux machines on a home network still needs a hands-on
  pass.

Reference behavior: [Minecraft Wiki: Java menu screens](https://minecraft.wiki/w/Tutorial:Menu_screen/Java_Edition)
and [setting up LAN worlds](https://minecraft.wiki/w/Tutorial:Setting_up_a_LAN_world).
Minecraft Wiki pages were robots-blocked in this environment; indexed wiki
material confirms Open to LAN, the mode/cheats controls, discovery/Direct
Connect and continued simulation while a published host menu is open.
