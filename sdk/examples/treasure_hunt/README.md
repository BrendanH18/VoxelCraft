# Treasure Hunt

Use a compass, and a chest is buried somewhere near you, three blocks under the
ground. Use it again, and it rings: low when the treasure is far, high when you
stand on it. Dig it up and you get a point in the list at the side of the
screen. Then the next one waits. Every player has a treasure of their own.

It shows

- events that say what a player does: `ItemUsed`, `BlockUsed`, `BlockBroken`;
- finding the ground with `world::height` and placing a block with something
  in it: `world::set_block(...).data(...)`;
- an objective of the mod's own, shown to everyone: `score::create`,
  `score::display`, `score::add`;
- a sound that only one player hears, and particles: `effect::sound(...).to(...)`,
  `effect::particle`;
- the storage, so that a hunt goes on when the world is opened again.

`scripts/build-mods.sh`, run in the repository's folder, puts the finished mod
into `sdk/target/mods/treasure_hunt`. Copy that folder into the game's `mods`
folder. In a world where commands are allowed,

```
/give @s compass
```

saves looking for redstone. The treasures are in the Overworld only. The
game's log gives them away:

```
[treasure_hunt] a treasure waits at 21 61 -9
```
