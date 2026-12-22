# voxelcraft-mod

Write mods for [VoxelCraft](https://github.com/BrendanH18/VoxelCraft) in Rust.

```rust
use voxelcraft_mod::event::PlayerJoin;
use voxelcraft_mod::{Handlers, Result, info, storage};

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, e: PlayerJoin| greet(e));
    Ok(())
}

fn greet(e: PlayerJoin) -> Result {
    let visits = storage::get(&e.name)?.unwrap_or(0) + 1;
    info!("{} joined, visit number {visits}", e.name);
    storage::set(&e.name, &visits)
}
```

- An event is a type, and a handler's parameter says which one it is for.
- Operations are functions that return a `Result`. An error a handler returns
  is written to the game's log, and the mod goes on.
- What the crate has no function or type for yet works by its name:
  `call("group.operation", ...)` and `on.named("event.name", ...)`.
- `voxelcraft_mod::testing` runs a mod in `cargo test`, without the game.
- A panic is written to the log before the game stops the mod.

The [author's guide](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/modding.md)
goes from an empty folder to a mod that runs. The
[reference](https://github.com/BrendanH18/VoxelCraft/blob/main/docs/mods.md)
has every event and operation. `cargo doc --open` shows this crate's own
documentation.

## Adding to this crate

An **operation** is a function in the file of its group, `src/<group>.rs`:

```rust,ignore
/// Whether it rains. `level` ...
pub fn weather() -> Result<Weather> {
    call_as("game.weather", json!({}))
}
```

`call_as` turns the reply into the function's type, which may be `()`. A new
group is a new file and a line `pub mod <group>;` in `src/lib.rs`.

An **event** is an entry in the table `events!` in `src/event.rs`: its
documentation, its kind, its name and its fields. The kinds are `after`,
`cancel` for one that also has a `before.` form, and `blocks` for one that
needs a list of blocks.

```rust,ignore
/// A player broke a block.
cancel "block.broken" BlockBroken {
    /// Who broke it.
    player: Uuid,
}
```

Give each public item a line of documentation and, where it isn't obvious, a
short example: the examples are compiled and run. `tests/fake_game.rs` tests
the crate against a game made of canned replies.

MIT OR Apache-2.0.
