# Bell Shop

Click a bell and somebody comes: a menu opens with things to buy for emeralds.
A left click buys one lot. A right click asks how many you want. The lucky dip
is a stick, or something better.

It shows

- a [`menu`](../../../docs/modding.md#menus) with buttons, pictures nobody can
  take, and a slot that changes while the menu is open;
- a [`dialog`](../../../docs/modding.md#dialogs) with a slider, and how the
  answer becomes a Rust type;
- how a price is paid so that it can't go wrong: `Take::new(..).whole()` takes
  all of it or nothing, and the goods are handed over after that;
- why the answer of a dialog is checked: a player's game can be changed, so it
  says what is wanted, and the mod looks up what that costs.

It is server code only, so everyone on a server can use the shop, also without
the mod. Give yourself something to spend and something to ring:

```
/give @s emerald 64
/give @s bell
```

To sell something else, change the list `GOODS` at the top of
[`src/lib.rs`](src/lib.rs).

`scripts/build-mods.sh`, run in the repository's folder, puts the finished mod
into `sdk/target/mods/bell_shop`. Copy that folder into the game's `mods`
folder.
