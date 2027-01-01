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
too. Finished mods to read and copy from are in
[`sdk/examples`](../sdk/README.md).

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
of the handler's parameter says which event it is for. [The
reference](mods.md#events) has them all, and `voxelcraft_mod::event` has a type
for each: `block.broken` is `BlockBroken`. An event of a later game that has no
type in the crate yet is heard by its name: `on.named("some.event", |_, e| ...)`.

**Operations** are functions in the crate's modules, one module for each group:
`game.time` is `game::time`. [The reference](mods.md#operations) has them all,
and one without a function runs by its name: `call("game.time", json!({}))`.
Each returns a `Result`. Hand an error back with `?`: the crate writes it to
the log, and the mod goes on.

**Options.** What an operation needs is in the function's parentheses. When it
also has options, they follow as methods, and `run` does it:
`world::set_block(level, pos, "minecraft:chest").keep().run()?`. The compiler
warns when `run` is missing. A single option is a parameter that may be `None`.
What a mod makes and shows, such as a menu, a dialog or a title, is a value you
build first and then hand over: `menu::show(player, Menu::new(3).title("Shop"))?`.

**What stays.** The mod's memory lasts while the world is open. What must
outlast that goes into `storage`, which the game saves with the world. Timers
aren't saved, so set them in `start`.

**The start function** runs before the world is there. It can read the storage
and set timers. For anything else wait for the event `ServerStart`.

`cargo doc --open -p voxelcraft-mod`, in your mod's folder, opens the crate's
documentation. Everything in it has an example.

## What code can do

Each part below is a group of operations with the events that go with it. The
code is complete: it needs only a start function that names its handlers, and
the first part has one.

### Blocks: `world`

With an axe, the whole trunk falls:

```rust
use voxelcraft_mod::event::BlockBroken;
use voxelcraft_mod::{Handlers, Result, world};

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, e: BlockBroken| fell(e));
    Ok(())
}

fn fell(e: BlockBroken) -> Result {
    let with_an_axe = e.tool.is_some_and(|tool| tool.id.ends_with("_axe"));
    if !with_an_axe || !e.block.id.ends_with("_log") {
        return Ok(());
    }
    let mut next = e.pos.up(1);
    while world::block(e.level, next)?.id == e.block.id {
        // Breaks it as a player does: with particles, and it drops.
        world::set_block(e.level, next, "minecraft:air").destroy().run()?;
        next = next.up(1);
    }
    Ok(())
}
```

- A block is written as in commands. `"minecraft:oak_stairs[facing=west]"` works
  wherever a block is asked for, and `Block` holds the parts of one.
- `world::fill` changes up to 8,192 blocks at once, for much less fuel than one
  after the other. `world::find_blocks` finds the nearest ones of a kind.
- `world::raycast` says what somebody looks at, and `world::height` where the
  ground is.
- What a chest or a sign holds is NBT as JSON: `world::block_data` reads it, and
  `.data(json!({...}))` sets it.
- Only loaded land can be read and changed. For the rest there is an error;
  `world::is_loaded` asks first. `/forceload add`, run as a command, keeps
  [land where nobody is](map-making.md#keep-land-loaded) loaded.

Your own changes don't come back as `BlockBroken`, which is for what players do
by hand. To see every change of some blocks, whatever made it, use
`on.block_changed(["minecraft:tnt"], handler)`.

### Entities: `entity`

Players, mobs, items and boats are entities, each with a UUID. This makes a
zombie that is hurt call the others:

```rust
use voxelcraft_mod::event::EntityHurt;
use voxelcraft_mod::{Result, entity, mob};

fn call_for_help(_: &mut (), e: EntityHurt) -> Result {
    let Some(attacker) = e.attacker.filter(|_| e.kind == "minecraft:zombie") else { return Ok(()) };
    for zombie in entity::find(e.level).kind("minecraft:zombie").near(e.pos, 20.0).limit(10).run()? {
        mob::attack(zombie.uuid, attacker, 1.2)?;
        entity::effect(zombie.uuid, "minecraft:speed").ticks(100).run()?;
    }
    Ok(())
}
```

- `entity::find` returns up to 64 entities, or as many as `limit` says up to
  512, each with its kind, place, health and tags. `entity::get` looks at one.
- `entity::summon` makes a mob and returns its UUID. `.data(json!({...}))` is
  the NBT of `/summon`.
- `entity::hurt(who, amount).kind("minecraft:magic").by(attacker)` is what
  `/damage` does. The damage type decides whether armour helps.
- A tag (`entity::tag`) stays with an entity when the world is saved. That is
  how a mod knows its own again.
- A UUID may belong to someone who left or to a chunk that isn't loaded. The
  error says so, and `if let Ok(...)` is often all that is needed.

### Mobs: `mob`

A mob does what it always does until a mod tells it something else:

```rust
use voxelcraft_mod::event::EntityUsed;
use voxelcraft_mod::{Result, entity, mob};

/// A cow that is shown an apple follows whoever holds it.
fn lure(_: &mut (), e: EntityUsed) -> Result {
    if e.kind == "minecraft:cow" && e.item.is_some_and(|item| item.id == "minecraft:apple") {
        mob::move_to(e.entity, e.player).speed(1.25).within(2.0).run()?;
        entity::tag(e.entity, "lured")?;
    }
    Ok(())
}
```

`mob::stop` makes it stand still, and `mob::clear_intent` gives it back its own
will. It has it back anyway once the one it follows is gone, when it gets
nowhere for ten seconds, and when the world is opened again. `mob::variant`
makes a mob one of [your own](mods.md#custom-mobs).

### Commands: `command`

A command of your own is one line for each way to write it. The game checks what
is typed, suggests it and lists the command in `/help`:

```rust
use std::collections::BTreeMap;
use voxelcraft_mod::command::{Caller, Permission, block_pos, choice, word};
use voxelcraft_mod::{BlockPos, Handlers, Result, entity, storage};

type Places = BTreeMap<String, BlockPos>;

fn start(on: &mut Handlers<Places>) -> Result<Places> {
    on.command("place")
        .description("Goes to places with a name")
        .permission(Permission::Gamemasters)
        .sub("set", (word("name"), block_pos("where").optional()), set)
        .sub("go", (word("name"), choice("how", ["walk", "fly"]).optional()), go);
    Ok(storage::get("places")?.unwrap_or_default())
}

/// `/place set <name> [<where>]`
fn set(places: &mut Places, by: Caller, (name, at): (String, Option<BlockPos>)) -> Result<String> {
    places.insert(name.clone(), at.unwrap_or(by.pos.block()));
    storage::set("places", places)?;
    Ok(format!("{name} is set"))
}

/// `/place go <name> [walk|fly]`
fn go(places: &mut Places, by: Caller, (name, how): (String, Option<String>)) -> Result<&'static str> {
    let player = by.a_player()?;
    let there = places.get(&name).ok_or("There is no such place")?;
    let up = if how.as_deref() == Some("fly") { 20.0 } else { 0.0 };
    entity::teleport(player, there.center() + voxelcraft_mod::Vec3::new(0.0, up, 0.0)).run()?;
    Ok("Here you are")
}
```

- The function gets who runs the command and the arguments' values, already with
  their types. An `optional()` one is an `Option`.
- It returns what the player reads, or a number for `/execute store`, or a
  `Reply` with both. An error is read in red, and the command has failed.
- Everyone may use a command unless it has a `permission`. `Gamemasters` are
  those who may cheat.

`command::run("time set day")` runs any line as the server does and returns what
it said. `CommandTyped` is what somebody types, and `on.before` can refuse it.

### Scores: `score`

```rust
use voxelcraft_mod::event::{EntityDied, ServerStart};
use voxelcraft_mod::score::{self, Slot};
use voxelcraft_mod::{Result, info};

fn prepare(_: &mut (), _: ServerStart) -> Result {
    // False when the world has it already.
    if score::create("hunters").title("Monsters hunted").run()? {
        score::display(Slot::Sidebar, "hunters")?;
    }
    Ok(())
}

fn hunted(_: &mut (), e: EntityDied) -> Result {
    if let Some(killer) = e.killer {
        let count = score::add("hunters", killer, 1)?;
        info!("{killer} has {count}");
    }
    Ok(())
}
```

They are the scores of `/scoreboard`, so commands and data packs see them, and
the world saves them. A holder is an entity's UUID or any name. `prepare` waits
for `ServerStart` because the start function runs before the world is there.

### Sounds and particles: `effect`

```rust
use voxelcraft_mod::effect::{self, Category};
use voxelcraft_mod::{Level, Result, Uuid, Vec3};

fn celebrate(player: Uuid, level: Level, pos: Vec3) -> Result {
    // All who are near hear this one.
    effect::sound("minecraft:entity.firework_rocket.launch").at(level, pos).volume(2.0).run()?;
    // Only one player hears this one.
    let bell = effect::sound("minecraft:block.note_block.bell").at_entity(player).to([player]);
    bell.category(Category::Record).pitch(1.5).run()?;
    effect::particle("minecraft:happy_villager", level, pos).count(30).delta(Vec3::new(0.5, 1.0, 0.5)).run()?;
    Ok(())
}
```

A sound of the mod's own is a file in `assets/<id>/sounds/` and a line in
`sounds.json`, as in a resource pack.

### Refusing things

What a mod refuses never happens. A before event is asked about in the middle of
the action, so its handler can't use the world: it goes by what the event says
and by what the mod remembers.

```rust
use std::collections::BTreeSet;
use voxelcraft_mod::event::{BlockBroken, BlockChanged, Explosion};
use voxelcraft_mod::{Answer, BlockPos, Handlers, Result, storage};

/// Beacons nobody can break or blow up.
type Beacons = BTreeSet<BlockPos>;

fn start(on: &mut Handlers<Beacons>) -> Result<Beacons> {
    on.block_changed(["minecraft:beacon"], |beacons: &mut Beacons, e: BlockChanged| {
        if e.to.id == "minecraft:beacon" { beacons.insert(e.pos) } else { beacons.remove(&e.pos) };
        storage::set("beacons", beacons)
    });
    on.before(|beacons: &mut Beacons, e: &BlockBroken| refuse(beacons.contains(&e.pos)));
    on.before(|beacons: &mut Beacons, e: &Explosion| refuse(e.blocks.iter().any(|b| beacons.contains(b))));
    Ok(storage::get("beacons")?.unwrap_or_default())
}

fn refuse(it: bool) -> Answer {
    if it { Answer::Cancel } else { Answer::Allow }
}
```

These events can be refused: `Chat`, `CommandTyped`, `PlayerAttack`,
`BlockBroken`, `BlockPlaced`, `BlockUsed`, `ItemUsed`, `ItemDropped`,
`ItemPickedUp`, `EntityUsed`, `EntityHurt` and `Explosion`. Only what players
and the world do is asked about, not what a mod's own operations do.

Keep these handlers cheap. Each guest of a world can have a mod use so much
fuel and no more; what they do beyond that, by flooding the chat for example,
is refused without asking the mod, and events that need no answer come later.
So a protection always holds, but a slow handler makes players wait. [The
reference](mods.md#events) has the numbers.

## Players and their screens

Server code talks to players, changes what they have, and opens menus and
dialogs for them. Everyone sees those, also players without the mod. Client
code draws on the HUD, has keys of its own and knows what its player sees.
Two finished mods show most of it:
[`bell_shop`](../sdk/examples/bell_shop/README.md) is a shop, and
[`way_back`](../sdk/examples/way_back/README.md) leads back to a place.

Where there is more to say than one text, the last argument is a value you
build: `player::title(who, "Welcome")` does, and so does
`player::title(who, Title::new("Welcome").subtitle("Mind the bell"))`.

### Players and text

A player is a `Uuid`, which every event about a player has. What only shows
something takes a list of them too, or `Everyone`.

```rust
use voxelcraft_mod::player::{self, Everyone, Take, Title};
use voxelcraft_mod::text::{Action, Color, Text};
use voxelcraft_mod::{Item, Result, Uuid};

fn sell_a_cake(buyer: Uuid) -> Result {
    // All five, or none if there are fewer.
    let paid = player::take(buyer, Take::new("minecraft:emerald").count(5).whole())?;
    if paid.taken == 0 {
        player::actionbar(buyer, Text::new("That is 5 emeralds").color(Color::RED))?;
        return Ok(());
    }
    let cake = Item::new("minecraft:cake").named(Text::new("The Cake").color(Color::GOLD)).lore(["It's real"]);
    player::give_or_drop(buyer, cake)?;
    player::title(buyer, Title::new("Enjoy!").times(5, 40, 10))?;
    let name = player::get(buyer)?.name;
    let more = Text::new("[me too]").underlined().hover("Say it").click(Action::suggest_command("Me too!"));
    player::message(Everyone, Text::new(name).bold().push(" bought the cake ").push(more))?;
    Ok(())
}
```

- `Text` is Java's text component. Anything that takes one takes a plain `&str`
  or `String` as well. `Text::translate` shows words in the reader's language.
- `give` returns what fitted. `give_or_drop` puts the rest on the ground.
- `Take::new` finds items as `/clear` does, also by tag and component. A named
  item comes back from the game with its name written in another way, so to
  find it again use `Take::exactly(item)`, not `==`.
- `player` also has inventories, experience, hunger, game modes, advancements,
  spawn points and `kick`.
- What changes a dead player's items or body is an error until they respawn.

### Menus

A menu is a chest screen with one to six rows. Slots count from 0 at the top
left, nine to a row. An item in a `button` slot can't be taken, and a click on
it comes to the mod.

```rust
use voxelcraft_mod::event::{MenuClicked, PlayerJoin};
use voxelcraft_mod::menu::{self, Change, Kind, Menu};
use voxelcraft_mod::player::{self, GameMode};
use voxelcraft_mod::{Handlers, Item, Result};

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, e: PlayerJoin| -> Result {
        let choose = Menu::new(1)
            .title("How do you want to play?")
            .rest(Kind::Locked)
            .button(3, Item::new("minecraft:iron_sword").named("Survival"))
            .button(5, Item::new("minecraft:grass_block").named("Creative"));
        menu::show(e.player, choose)?;
        Ok(())
    });
    on.event(|_, e: MenuClicked| -> Result {
        let mode = if e.slot == 3 { GameMode::Survival } else { GameMode::Creative };
        player::set_game_mode(e.player, mode)?;
        menu::update(e.menu, Change::new().item(4, Item::new("minecraft:lime_dye").named("Done")))?;
        Ok(())
    });
    Ok(())
}
```

- A slot is `Normal` unless you say otherwise: players put things in and take
  them out. `Output` only gives, `Locked` only shows, and `Button` is for
  clicks. `rest` is for the slots that aren't named.
- `menu::get` reads what is in the slots. What players leave in a menu goes
  back to the last one who looked, or on the ground with `drop_items`. With
  `keep` the menu's contents are saved with the world under a name.
- `menu::share` shows an open menu to more players. All see the same slots.
- `MenuClosed` comes when a player no longer looks, for whatever reason.

### Dialogs

A dialog has text, things to fill in and buttons. A button's `answer` sends
what was filled in to the mod, by the names the inputs were given.

```rust
use serde::Deserialize;
use voxelcraft_mod::dialog::{self, Button, Checkbox, Dialog, Slider, TextBox};
use voxelcraft_mod::event::{DialogAnswered, PlayerJoin};
use voxelcraft_mod::{Handlers, Result, player};

/// What comes back.
#[derive(Deserialize)]
struct Party {
    name: String,
    guests: u32,
    cake: bool,
}

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, e: PlayerJoin| -> Result {
        let form = Dialog::confirm("A party", Button::new("Plan it").answer("party"), "Another day")
            .body("Who is it for, and how many will come?")
            .input(TextBox::new("name", "Name").max_length(20))
            .input(Slider::new("guests", "Guests", 1..=12).step(1).initial(4))
            .input(Checkbox::new("cake", "With cake").ticked());
        dialog::show(e.player, form)?;
        Ok(())
    });
    on.event(|_, e: DialogAnswered| -> Result {
        let party: Party = e.read()?;
        // A changed game can send anything.
        if !(1..=12).contains(&party.guests) {
            return Err("that many don't fit".into());
        }
        let cake = if party.cake { "with cake" } else { "without cake" };
        player::message(e.player, format!("A party for {}, {} guests, {cake}", party.name, party.guests))?;
        Ok(())
    });
    Ok(())
}
```

- `notice` has one button, `confirm` two and `choices` as many as you like.
  `list` leads to other dialogs.
- With several buttons or dialogs, look at `e.id`: it is what `answer` was
  given. `answer_with` sends values of the button's own along.
- An answer comes from the player's game. So check what matters, and look up
  prices and rights in the mod.
- Closing a dialog without a button that answers tells the mod nothing.
- A `click` with `Action::answer` works in a dialog's text. In chat it reaches
  no mod; there use `Action::run_command`.

### Keys

Client code registers its keys in its start function. The player finds them
under Options, Controls, Key Binds and can change them. A key can also be on
up, left or right of a controller's D-pad.

```rust
use voxelcraft_mod::event::{KeyPressed, KeyReleased};
use voxelcraft_mod::key::{self, Key, Pad};
use voxelcraft_mod::{Handlers, Result, info};

voxelcraft_mod::entry!(client = start);

fn start(on: &mut Handlers) -> Result {
    key::register(Key::new("whistle", "Whistle").starts_on("key.keyboard.j").pad(Pad::Up))?;
    on.event(|_, e: KeyPressed| info!("{} pressed {}", e.player, e.id));
    on.event(|_, e: KeyReleased| info!("{} let go of {}", e.player, e.id));
    Ok(())
}
```

A key does something only in the player's own game. To change the world, send
a message to the server half, as [`net`](mods.md#multiplayer) does, and let it
decide whether the player may.

### Drawing on the HUD

A `List` of things hangs from a corner, an edge or the middle of the view. The
game draws it in each frame until the mod sets another list with the same id or
removes it.

```rust
use voxelcraft_mod::event::Tick;
use voxelcraft_mod::hud::{self, Anchor, Bar, Icon, Label, List, Rect};
use voxelcraft_mod::text::Color;
use voxelcraft_mod::{Handlers, Item, Result, client};

voxelcraft_mod::entry!(client = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, _: Tick| draw());
    Ok(())
}

/// How much air is left, while there is less than all of it.
fn draw() -> Result {
    let me = client::player(0)?;
    if me.air == me.max_air {
        hud::remove("air")?;
        return Ok(());
    }
    let list = List::new(Anchor::Left)
        .offset(4, 0)
        .draw(Rect::new(80, 20).color(Color::BLACK.opacity(0.5)))
        .draw(Icon::new(Item::new("minecraft:pufferfish")).at(2, 2))
        .draw(Label::new("Air").at(21, 2))
        .draw(Bar::new(55, f64::from(me.air) / f64::from(me.max_air)).at(21, 13).color(Color::AQUA));
    hud::set("air", list)
}
```

- Distances are in the pixels of the GUI Scale option. A thing's place is its
  top left corner, counted from the list's. Later things cover earlier ones.
- Setting the same list again in every tick costs next to nothing.
- There are also `Image`s of your own, from `assets/<id>/textures/`.
- In split screen each player has a HUD: `set_for` names one, by the `player`
  that key events have, and `set` is for everyone at this window.

### What the player's game knows

`client::player` has what a player's own HUD and F3 screen show: health, food,
what they hold, where they are and what they look at. `pos`, `rotation` and
others are `None` in a world with the game rule `reduced_debug_info`.
`screen::info` has the size of the view, which screen is open and who plays at
this window, and `screen::text_size` measures text before you draw a box
around it.

Client code knows nothing else about the world. Let the server half
[send](mods.md#multiplayer) what it needs.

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
| `guests do more at once than mod ... has fuel for; ...` (in the log) | A player floods the game, or a handler takes too much fuel for each event. See [Refusing things](#refusing-things) |
| `mod ... is low on fuel; an explosion it asked for was left out` (in the log) | An explosion costs more the more is near it when it goes off. Set off fewer at once |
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
| Fuel for the events of one guest at once | 20,000,000, and 5,000,000 more each tick for all guests together |
| Memory | 64 MiB, or up to 256 with `memory_mib` |
| One `.wasm` file | 16 MiB |
| Stored values | 4 MiB for each mod |
| A message between the halves | 32 KiB |
| Lines in the log | 100 at once, and 2 more each tick |

To compare: an event whose handler runs an operation or two costs 40,000 to
80,000, so a mod can have more than a hundred of them in every tick.
`--check-mod` prints what the start costs. [The reference](mods.md#the-webassembly-interface)
has every limit.

With the profile above, a mod is 150 to 300 KB. `opt-level = 3` runs a little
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
