# Day Clock

Each player's game is told what day it is and how the weather is. The mod has
two halves. The server half runs with the world and knows the answer. The
client half runs in every player's game, knows nothing about the world and
asks.

It shows

- both halves in one `.wasm` file: `entry!(server = ..., client = ...)`, and
  `mod.json` names the same file twice;
- messages in both directions with `net`, to one player and to everyone;
- one Rust type for a message, so that the halves can't disagree about it;
- how a client half finds out that it has joined a server with the mod.

`scripts/build-mods.sh`, run in the repository's folder, puts the finished mod
into `sdk/target/mods/day_clock`. Copy that folder into the game's `mods`
folder, on the server and on each player's computer. A player without it can
still join. The client half writes what it hears to the log of the player's
game:

```
[day_clock] day 1, Clear
[day_clock] day 1, Rain
```
