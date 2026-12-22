# Bodyguard

`/bodyguard` hires an iron golem. It goes where you go, and whoever hurts you
has to deal with it. You can't hurt it yourself, not even by accident.

```
/bodyguard
/bodyguard name Rocky the Third
/bodyguard dismiss
```

It shows

- a command with several ways to write it, an argument, answers and errors:
  `on.command("bodyguard")`;
- a before event that refuses something: `on.before` with `EntityHurt`. It can
  only look at what the mod has in memory, so the mod keeps its guards there;
- the same event after it has happened, which the guard answers with
  `mob::attack`;
- a mob that follows someone: `mob::move_to(golem, player)`, once a second
  from a timer, and `entity::teleport` when it is left behind;
- memory that is also stored, so that you have the same guard tomorrow.

`scripts/build-mods.sh`, run in the repository's folder, puts the finished mod
into `sdk/target/mods/bodyguard`. Copy that folder into the game's `mods`
folder. Every player may use the command, also where cheats are off. To see
the guard at work, wait for the night, or type `/summon husk` in a world where
commands are allowed.
