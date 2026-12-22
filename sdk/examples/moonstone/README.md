# Moonstone

A block, an item and two recipes. It has no code, so there is nothing to
build: `mod/` is the mod.

- **Moonstone**: two quartz and one glowstone dust make two.
- **Moonstone lamp**: four moonstones in a square. It gives light 14.

| File in `mod/` | What it does |
|---|---|
| `mod.json` | Names the mod. Its `id` is the first half of every name below |
| `content/items/moonstone.json` | The item `moonstone:moonstone` |
| `content/blocks/moonstone_lamp.json` | The block `moonstone:moonstone_lamp`, and its item |
| `assets/moonstone/textures/` | Their pictures, 16 by 16 pixels, drawn for this example |
| `data/moonstone/recipe/` | The recipes, in the form of a data pack |

To try it, copy `mod/` into the game's `mods` folder as `moonstone`, start the
game and open a world where commands are allowed:

```
/give @s moonstone:moonstone 4
/setblock ~ ~ ~2 moonstone:moonstone_lamp
```

[The reference](../../../docs/mods.md#custom-blocks-and-items) has every field a
block and an item can have.
