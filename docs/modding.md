# Making a mod

[← Back to VoxelCraft](../README.md) · [Documentation index](README.md) · [Every event and operation](mods.md)

This guide goes from an empty folder to a mod that runs in the game. It needs
VoxelCraft 1.13 or later. A mod is a folder with a file `mod.json`, and it may
have

- **blocks, items, mobs and recipes**, which are JSON files and pictures and
  need no programming ([the first mod below](#a-mod-without-code));
- **code**, which hears what happens in the world and changes it
  ([the second](#a-mod-with-code)). It is a WebAssembly file, which the game
  runs in a sandbox: it can do what [the reference](mods.md) lists and nothing
  else on the computer.

This guide writes code in Rust, with the crate `voxelcraft-mod` from
[`sdk/rust`](../sdk/rust/README.md). [Other languages](#other-languages) work
too. Three finished mods are in [`sdk/examples`](../sdk/README.md).

## Where things are

| | Windows | Mac | Linux |
|---|---|---|---|
| Data folder | `%LOCALAPPDATA%\VoxelCraft` | `~/Library/Application Support/VoxelCraft` | `~/.local/share/VoxelCraft` |
| The program | `%LOCALAPPDATA%\Programs\VoxelCraft\voxelcraft.exe` | `/Applications/VoxelCraft.app/Contents/MacOS/voxelcraft` | `target/release/voxelcraft`, built from source |

- Mods go into the folder `mods` in the data folder, each in a folder or a zip
  of its own. Make `mods` if it isn't there. For a dedicated server
  (`voxelcraft --server DIR`) it is `DIR/mods`.
- The log is `voxelcraft.log` in the data folder, and `DIR/logs/latest.log`
  for a server.

`voxelcraft` in the commands below stands for the program's path. On Windows
the game isn't a console program, so PowerShell doesn't wait for it: write
`| Out-Host` after a command whose output you want to read.

## A mod without code

Make a folder `gems` with these files:

```text
gems/
  mod.json
  content/blocks/ruby_block.json
  assets/gems/textures/block/ruby_block.png
```

`mod.json` says what the mod is. `id` may have small letters, digits and `_`,
and it is the first half of the name of everything in the mod. `api` is always
1.

```json
{
  "id": "gems",
  "name": "Gems",
  "version": "1.0.0",
  "api": 1,
  "description": "A block of ruby."
}
```

`content/blocks/ruby_block.json` makes the block `gems:ruby_block`, and an
item for it:

```json
{
  "name": "Block of Ruby",
  "textures": { "all": "gems:block/ruby_block" },
  "hardness": 5.0,
  "tool": "pickaxe",
  "sound": "metal"
}
```

The picture is 16 by 16 pixels. Draw your own: art copied from Minecraft or
from another mod isn't yours to give away.

Check the mod:

```sh
voxelcraft --check-mod gems
```

```text
Gems 1.0.0 (gems), a folder
  block gems:ruby_block "Block of Ruby"
  resource pack: 1 file for gems
  no code
No errors.
```

Copy the folder into `mods`, start the game, open a world with commands and
type `/give @s gems:ruby_block`.

The reference has all there is to say about [blocks and
items](mods.md#custom-blocks-and-items) and [mobs](mods.md#custom-mobs).
Recipes, loot tables and tags go into `data/<id>/`, as in any data pack.
[`sdk/examples/moonstone`](../sdk/examples/moonstone/README.md) is a mod like
this one, with an item and recipes.

## A mod with code

### 1. Install Rust

Get Rust from [rustup.rs](https://rustup.rs), then add what it needs to make
WebAssembly:

```sh
rustup target add wasm32-unknown-unknown
```

The crate needs Rust 1.88 or later; `rustup update` brings the newest.

### 2. Make the crate

```sh
cargo new --lib hello_mod
cd hello_mod
```

Replace `Cargo.toml` with this:

```toml
[package]
name = "hello_mod"
version = "1.0.0"
edition = "2024"

[lib]
# cdylib makes the .wasm file, and rlib lets `cargo test` use the code.
crate-type = ["cdylib", "rlib"]

[dependencies]
voxelcraft-mod = { git = "https://github.com/BrendanH18/VoxelCraft", tag = "1.13" }

# Small code that still runs well.
[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

The crate isn't on crates.io, so Cargo takes it from the game's repository,
which is a download of over 100 MB the first time. With a copy of the
repository on your computer, name its folder instead:
`voxelcraft-mod = { path = "../VoxelCraft/sdk/rust" }`.

### 3. Write the code

Replace `src/lib.rs` with this:

```rust
use voxelcraft_mod::event::{Chat, PlayerJoin};
use voxelcraft_mod::{Answer, Handlers, Result, info, storage};

/// What the mod keeps in memory while the world is open.
#[derive(Default)]
struct Hello {
    joined: u32,
}

// The game calls `start` once, when the world opens.
voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers<Hello>) -> Result<Hello> {
    on.event(Hello::greet);
    on.before(Hello::listen);
    Ok(Hello::default())
}

impl Hello {
    /// After a player joined.
    fn greet(&mut self, e: PlayerJoin) -> Result {
        self.joined += 1;
        // The storage is saved with the world.
        let visits = storage::get(&e.name)?.unwrap_or(0) + 1;
        storage::set(&e.name, &visits)?;
        info!("Hello {}! Visit number {visits}, and player number {} today.", e.name, self.joined);
        Ok(())
    }

    /// Before a chat message is sent, which can be refused.
    fn listen(&mut self, e: &Chat) -> Answer {
        if e.text.contains("creeper") { Answer::Cancel } else { Answer::Allow }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft_mod::testing::Game;
    use voxelcraft_mod::{Uuid, json};

    #[test]
    fn it_counts_visits() {
        let mut game = Game::server(start);
        game.store("Alex", 4);
        game.send(json!({
            "event": "player.join", "player": Uuid(1), "name": "Alex",
            "level": "minecraft:overworld", "pos": [0.5, 64.0, 0.5]
        }));
        assert_eq!(game.stored("Alex"), Some(json!(5)));
        let said = game.send(json!({
            "event": "before.chat", "player": Uuid(1), "name": "Alex", "text": "a creeper!",
            "level": "minecraft:overworld", "pos": [0.5, 64.0, 0.5]
        }));
        assert_eq!(said, Answer::Cancel);
    }
}
```

### 4. Name the mod

The mod itself goes into a folder of its own, `mod`, beside `src`. Make it,
and in it `mod.json`:

```json
{
  "id": "hello_mod",
  "name": "Hello",
  "version": "1.0.0",
  "api": 1,
  "description": "Greets everyone.",
  "server": "hello_mod.wasm"
}
```

`server` names the code that runs with the world.

### 5. Build and check it

```sh
cargo test
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/hello_mod.wasm mod/
voxelcraft --check-mod mod
```

`cargo test` runs the test above without the game. `--check-mod` reads the mod
as the game does, starts its code in the same sandbox and prints what it
found:

```text
Hello 1.0.0 (hello_mod), a folder
  server code hello_mod.wasm, 152 KiB, uses answer, call, log, read
    vc_init ran, with 65934 of 50000000 fuel and 1152 of 65536 KiB of memory
    listens to player.join, before.chat
No errors.
```

It opens no window and changes nothing. It ends with exit code 1 when there is
an error, so a build script can rely on it. If the mod requires others, name
their folders too.

### 6. Play

Copy the folder `mod` into the game's `mods` folder and give it a better name,
such as `hello_mod`. Start the game and open a world. The log then has

```text
mod hello_mod 1.0.0 (Hello) loaded, with server code
[hello_mod] Hello Alex! Visit number 1, and player number 1 today.
```

Lines a mod writes start with its id in brackets. The game reads mods only
when it starts, so after each change build, copy and start it again. While you
work on a mod, start the game with `--mods-dir` and a folder of your own, and
your ordinary mods stay out of it.

To give the mod to others, make a zip with `mod.json` at its top, not inside a
folder. It works in `mods` as it is.

## How code works

**Two halves.** Server code runs once, where the world is: in single-player,
on the computer that opened its world to the LAN, or on a dedicated server.
It can change the world. Client code (`"client"` in `mod.json`,
`entry!(client = start)`) runs in the game of every player who has the mod and
only sees that player's side. The two can
[send each other messages](mods.md#multiplayer);
[`sdk/examples/day_clock`](../sdk/examples/day_clock/README.md) shows how. To
join a world, a player needs those of its mods that add blocks or items (a
custom mob's spawn egg is an item). Without a mod's client code they only miss
what that code does.

**Events.** `on.event` hears what has happened, with every operation at hand.
`on.before` is asked about what is going to happen and can refuse it, but can
only use its own memory, storage, timers, random numbers and the log. The type
of the handler's parameter says which event it is for. An event that has no
type in the crate yet is heard by its name:
`on.named("explosion", |_, e| ...)`.

**Operations** are functions in the crate's modules: `storage`, `timer`,
`game`, `net`. One without a function there runs by its name:
`call("game.time", json!({}))`. [The reference](mods.md#operations) has them
all. Each returns a `Result`. Hand an error back with `?`: the crate writes it
to the log, and the mod goes on.

**What stays.** The mod's memory lasts while the world is open. What must
outlast that goes into `storage`, which the game saves with the world. Timers
aren't saved, so set them in `start`.

**The start function** runs before the world is there. It can read the storage
and set timers. For anything else wait for the event `ServerStart`.

`cargo doc --open -p voxelcraft-mod`, in your mod's folder, opens the crate's
documentation. Everything in it has an example.

## When it doesn't work

Run `voxelcraft --check-mod <folder>` first, then look into the log.

### Building

| Message | What it means |
|---|---|
| ``can't find crate for `core` ``, ``the `wasm32-unknown-unknown` target may not be installed`` | Run `rustup target add wasm32-unknown-unknown` |
| There is no `.wasm` file | `Cargo.toml` lacks `crate-type = ["cdylib", "rlib"]`, or the build lacks `--target wasm32-unknown-unknown` |
| ``symbol `vc_api` is already defined`` | `entry!` may be in the mod once. Name both halves in it: `entry!(server = a, client = b)` |
| ``linking with `rust-lld` failed``, `undefined symbol: ...` | The code, or a crate it uses, calls a function of the system or of C code, and there is none here |

### Loading

The mod is left out, and the world plays without it.

| Message | What it means |
|---|---|
| `its mod.json is inside "..." and must be at the top` | The zip holds the folder instead of what is in it |
| `mod.json names "...", which isn't in it` | The `.wasm` file wasn't copied, or has another name |
| `"..." needs "__wbindgen_..." from "__wbindgen_...", which no mod has` | One of its crates is made for web pages. Look for a feature that turns that off, or use another crate |
| `"..." needs "..." from "wasi_snapshot_preview1", which no mod has` | It was built for `wasm32-wasip1`. Build for `wasm32-unknown-unknown` |
| `"..." needs "...", which this version doesn't have` | The mod uses something from a later version of the game |
| `"..." doesn't export "vc_api"` | The code has no `entry!` |
| `"..." is larger than 16384 KiB` | Build with `--release`; a debug build is mostly notes for a debugger |
| `it was made for mod API 2, and this game has API 1` | `api` in `mod.json` must be 1 |
| `it needs "..." 1.0.0 or a later 1.x, which isn't installed` | Add the mod named in `requires`; for `--check-mod`, name its folder too |
| `content/blocks/x.json: hardness: ...` | That field is wrong, and the rest of the line says what it may be |

### Running

The game says `The mod ... was stopped`, and the world plays on without the
mod until it is opened again.

| Message | What it means |
|---|---|
| `it crashed; its last lines in the log may say why` | The code panicked. The line above in the log has the message and the place in the source |
| `it ran out of fuel: it did too much at once, or never finished` | One event took more than the [limit](#limits). Look for an endless loop, or do the work in parts with a timer |
| `it ran out of fuel: it did too much for too many ticks in a row` | It does more than its share in every tick. Do less, or less often |
| `it needs more memory than its 64 MiB` | Set `memory_mib` in `mod.json`, up to 256, if it really needs more |
| `the mod can't start: ...` (in the log) | The start function returned this error |
| `this code has no client half; take "client" out of mod.json` (in the log) | `mod.json` names code for a half that `entry!` doesn't |
| `the event has another form than expected: ...` (in the log) | The mod was built with a crate of another version than the game |

A handler that never runs is usually for the other half (client code hears
only `tick`, `timer` and `message`), or was never given to `on`.

If a handler reports that an operation can't be used in a before event, do
that work in the event itself, after it has happened.

## Limits

Code gets *fuel*, about one unit for each simple instruction, so a mod behaves
alike on every computer.

| | |
|---|---|
| Fuel for one event | 50,000,000 |
| Fuel in every tick, tick after tick | 10,000,000 |
| Memory | 64 MiB, or up to 256 with `memory_mib` |
| One `.wasm` file | 16 MiB |
| Stored values | 4 MiB for each mod |
| A message between the halves | 32 KiB |
| Lines in the log | 100 at once, and 2 more each tick |

To compare: an event whose handler runs an operation or two costs 40,000 to
80,000, so a mod can have more than a hundred of them in every tick.
`--check-mod` prints what the start costs. [The reference](mods.md#the-webassembly-interface)
has every limit.

With the profile above, a mod is 150 to 200 KB. `opt-level = 3` runs a little
faster and is a fifth larger. A debug build has 6 to 7 MB and needs about
three times the fuel. It works too, but use it only to look for a mistake.

## Other languages

Anything that makes a WebAssembly module can make a mod. The module exports
its `memory`, `vc_api`, `vc_init` and `vc_event`, and uses the functions of
[the interface](mods.md#the-webassembly-interface), which exchange JSON text.
It may import nothing else, so choose a target without WASI and without
JavaScript.

This is a whole mod in C. It writes every `player.join` event to the log:

```c
#define GAME(name) __attribute__((import_module("voxelcraft"), import_name(#name))) extern
#define MOD(name) __attribute__((export_name(#name)))

GAME(call) int game_call(const char *text, int length);
GAME(read) int game_read(char *to, int most);
GAME(log) void game_log(int level, const char *text, int length);

static char text[65536];

MOD(vc_api) int api(void) { return 1; }

MOD(vc_init) void init(void) {
    static const char ask[] = "{\"op\": \"events.subscribe\", \"events\": [\"player.join\"]}";
    game_call(ask, sizeof ask - 1);
    // The reply: {"ok": null}, or {"error": "..."}.
    game_log(3, text, game_read(text, sizeof text));
}

MOD(vc_event) void event(int length) {
    // An event may be longer than this buffer, and the rest is lost then.
    game_log(2, text, game_read(text, sizeof text));
}
```

It takes `clang` and LLVM's linker for WebAssembly, `wasm-ld`, which is in the
package `lld` on Linux:

```sh
clang --target=wasm32 -O2 -ffreestanding -nostdlib -Wl,--no-entry -o hello_c.wasm hello.c
```

The rules that are easy to miss:

- After `call`, the reply waits until `read` takes it. In `vc_event` the event
  waits in the same way. `read` takes everything at once, so give it a buffer
  of the length `call` returned or `vc_event` was given.
- `answer` is for before events: `{"cancel": true}` refuses. Without an answer
  it happens.
- `vc_api` may not call anything.
- State numbers of `block_get` change from one start of the game to the next.
  Keep names.
