# Rainy Day

Every seventh day it rains from the morning until the evening. The mod is
server code: it runs once, where the world is.

It shows

- a timer, which costs less than looking in every tick;
- operations that read and change the world: `game::time`, `game::set_weather`;
- the world's storage, so that a player who clears the sky, or closes the
  world and comes back, isn't rained on again the same day;
- a test of all this without the game, at the end of `src/lib.rs`.

`scripts/build-mods.sh`, run in the repository's folder, puts the finished mod
into `sdk/target/mods/rainy_day`. Copy that folder into the game's `mods`
folder. To see it work without waiting for a week, use a world where commands
are allowed:

```
/time add 6d
```

Within five seconds it rains, and the game's log says

```
[rainy_day] day 7: rainy day number 1
```
