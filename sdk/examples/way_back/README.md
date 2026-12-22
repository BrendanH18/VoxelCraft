# Way Back

Press B, or up on a controller's D-pad, and the mod remembers where you are. A
pointer at the top of the view then shows which way that is and how far. Press
it again to forget the place.

It shows

- a [`key`](../../../docs/modding.md#keys) of the mod's own, which the player
  can change under Options, Controls, Key Binds;
- a [`hud`](../../../docs/modding.md#drawing-on-the-hud) that is set anew each
  tick, with a box that is as large as its words
  ([`screen::text_size`](../../../docs/modding.md#what-the-players-game-knows));
- what a player's game knows about them (`client::player`), and what it hides
  when the game rule `reduced_debug_info` is on;
- a mod that works in split screen: each player has a place and a pointer of
  their own.

It is client code only. Whoever has it can use it on every server, and nobody
else needs it. Client code can't store anything, so the place is forgotten when
the world closes.

`scripts/build-mods.sh`, run in the repository's folder, puts the finished mod
into `sdk/target/mods/way_back`. Copy that folder into the game's `mods`
folder.
