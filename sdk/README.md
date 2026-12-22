# Making mods for VoxelCraft

[← Back to VoxelCraft](../README.md) · [Author's guide](../docs/modding.md) · [Every event and operation](../docs/mods.md)

| Folder | What it is |
|---|---|
| [`rust/`](rust/README.md) | `voxelcraft-mod`, the crate mods are written with in Rust |
| [`examples/moonstone/`](examples/moonstone/README.md) | A block, an item and two recipes, without code |
| [`examples/rainy_day/`](examples/rainy_day/README.md) | Server code that acts on the world and remembers something |
| [`examples/day_clock/`](examples/day_clock/README.md) | Server code and client code that talk to each other |
| [`examples/bell_shop/`](examples/bell_shop/README.md) | Server code with a menu, a dialog and players who pay |
| [`examples/way_back/`](examples/way_back/README.md) | Client code with a key and something on the HUD |
| [`examples/treasure_hunt/`](examples/treasure_hunt/README.md) | A compass that finds buried chests: events, blocks, scores and sounds |
| [`examples/bodyguard/`](examples/bodyguard/README.md) | A golem that follows and fights: a command, mobs and a before event |
| [`checks/`](checks/) | Mods that only test the crate in the real game: [`screens`](checks/screens/src/lib.rs) and [`worlds`](checks/worlds/src/lib.rs) |

Start with the [author's guide](../docs/modding.md). It goes from an empty
folder to a mod that runs.

This folder is a Cargo workspace of its own, with its own
[`rust-toolchain.toml`](rust-toolchain.toml), so the game's build knows
nothing of it. From the repository's folder:

```sh
scripts/build-mods.sh          # the examples, in sdk/target/mods, ready to copy
scripts/build-mods.sh --test   # and every check CI runs on this folder
```

The crate and the examples may be used under the MIT license or the Apache
License 2.0, as you prefer, like the game. Copy from the examples as you like.
