//! A compass finds buried treasure: use it, and it rings, higher the nearer
//! the treasure is. Whoever digs it up gets a point.

use std::f64::consts::TAU;

use voxelcraft_mod::event::{BlockBroken, BlockUsed, ItemUsed, ServerStart};
use voxelcraft_mod::score::{self, Slot};
use voxelcraft_mod::world::{self, HeightMap};
use voxelcraft_mod::{
    BlockPos, Handlers, Level, Result, Uuid, Vec3, effect, info, json, random_below, random_float, storage,
};

/// Treasures are only in the Overworld.
const LEVEL: Level = Level::Overworld;
/// How many blocks away one is buried. As far as this the world is always
/// loaded.
const NEAREST: f64 = 12.0;
const FARTHEST: f64 = 32.0;
/// How many blocks deep.
const DEEP: i32 = 3;
const LOOT: [&str; 4] =
    ["minecraft:emerald", "minecraft:diamond", "minecraft:golden_apple", "minecraft:experience_bottle"];

voxelcraft_mod::entry!(server = start);

fn start(on: &mut Handlers) -> Result {
    on.event(|_, _: ServerStart| -> Result {
        // Only in a new world: later a player may want something else there.
        if score::create("treasures").title("Treasures found").run()? {
            score::display(Slot::Sidebar, "treasures")?;
        }
        Ok(())
    });
    on.event(|_, e: ItemUsed| if e.item.id == "minecraft:compass" { ring(e) } else { Ok(()) });
    on.event(|_, e: BlockUsed| found(e.player, e.level, e.pos));
    on.event(|_, e: BlockBroken| found(e.player, e.level, e.pos));
    Ok(())
}

/// A player used a compass. While they hold the button this comes 5 times a
/// second.
fn ring(e: ItemUsed) -> Result {
    if e.level != LEVEL {
        return Ok(());
    }
    // Each player's treasure is stored under their UUID.
    let key = e.player.to_string();
    let chest = match storage::get(&key)? {
        Some(chest) if still_there(chest)? => chest,
        _ => {
            let chest = bury(e.pos)?;
            storage::set(&key, &chest)?;
            info!("a treasure waits at {} {} {}", chest.x, chest.y, chest.z);
            chest
        }
    };
    // From 0.5 far away up to 2 beside it.
    let far = (e.pos.distance(chest.center()) / FARTHEST).min(1.0);
    let bell = effect::sound("minecraft:block.note_block.bell").at_entity(e.player).to([e.player]);
    bell.pitch(2.0 - 1.5 * far).run()?;
    Ok(())
}

/// Someone else may have found it, or a creeper.
fn still_there(chest: BlockPos) -> Result<bool> {
    // Where nothing is loaded nobody was.
    Ok(!world::is_loaded(LEVEL, chest)? || world::block(LEVEL, chest)?.id == "minecraft:chest")
}

/// Buries a chest somewhere around a place.
fn bury(around: Vec3) -> Result<BlockPos> {
    let (angle, far) = (random_float() * TAU, NEAREST + random_float() * (FARTHEST - NEAREST));
    let spot = (around + Vec3::new(angle.cos(), 0.0, angle.sin()) * far).block();
    // The one is on top of trees, the other on top of water.
    let ground = world::height(LEVEL, spot.x, spot.z, HeightMap::OceanFloor)?.min(world::height(
        LEVEL,
        spot.x,
        spot.z,
        HeightMap::MotionBlockingNoLeaves,
    )?);
    let chest = BlockPos::new(spot.x, ground - DEEP, spot.z);
    let loot = LOOT[random_below(LOOT.len() as u32) as usize];
    world::set_block(LEVEL, chest, "minecraft:chest")
        .data(json!({"Items": [{"Slot": 13, "id": loot, "count": 1 + random_below(4)}]}))
        .run()?;
    Ok(chest)
}

/// A player opened or broke a block. If it is their treasure, the hunt is
/// over.
fn found(player: Uuid, level: Level, pos: BlockPos) -> Result {
    let key = player.to_string();
    if level != LEVEL || storage::get(&key)? != Some(pos) {
        return Ok(());
    }
    storage::delete(&key)?;
    let count = score::add("treasures", player, 1)?;
    info!("treasure number {count} for {player}");
    effect::sound("minecraft:entity.player.levelup").at(level, pos.center()).volume(2.0).run()?;
    effect::particle("minecraft:happy_villager", level, pos.up(1).center())
        .count(40)
        .delta(Vec3::new(0.7, 0.7, 0.7))
        .run()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft_mod::testing::Game;

    const ALEX: Uuid = Uuid(1);

    fn world() -> Game {
        let mut game = Game::new();
        game.reply("score.objective", |_| Ok(json!(true)));
        game.reply("score.display", |_| Ok(json!(true)));
        game.reply("score.add", |_| Ok(json!(1)));
        game.reply("world.height", |a| Ok(json!(if a["map"] == "ocean_floor" { 70 } else { 64 })));
        game.reply("world.is_loaded", |_| Ok(json!(true)));
        game.reply("world.block", |_| Ok(json!({"id": "minecraft:chest"})));
        game.reply("world.set_block", |_| Ok(json!(true)));
        game.reply("effect.sound", |_| Ok(json!(1)));
        game.reply("effect.particle", |_| Ok(json!(1)));
        game.start_server(start);
        game
    }

    /// Uses a compass at `pos` and returns the pitch it rings with.
    fn compass(game: &mut Game, pos: Vec3) -> Option<f64> {
        game.take_calls();
        game.send(json!({
            "event": "item.used", "player": ALEX, "level": LEVEL, "pos": pos, "hand": "main", "on": null,
            "item": {"id": "minecraft:compass", "count": 1}, "sneaking": false, "acted": false
        }));
        assert!(game.trouble().is_empty(), "{:?}", game.trouble());
        game.take_calls().iter().find(|c| c["op"] == "effect.sound").and_then(|c| c["pitch"].as_f64())
    }

    fn treasure() -> Option<BlockPos> {
        storage::get(&ALEX.to_string()).unwrap()
    }

    #[test]
    fn the_compass_rings_higher_the_nearer_it_is() {
        let mut game = world();
        let home = Vec3::new(0.5, 64.0, 0.5);
        let first = compass(&mut game, home).unwrap();
        let chest = treasure().unwrap();
        let away = Vec3::new(chest.center().x, home.y, chest.center().z).distance(home);
        assert!((NEAREST - 1.0..FARTHEST + 1.0).contains(&away) && chest.y == 64 - DEEP, "{chest:?}");
        let near = compass(&mut game, chest.up(2).center()).unwrap();
        assert!((0.5..near).contains(&first) && near <= 2.0, "{first} {near}");
        assert_eq!(treasure(), Some(chest), "it is the same one");
        assert_eq!(compass(&mut game, home + Vec3::new(500.0, 0.0, 0.0)), Some(0.5));

        // Another block is nothing, and the chest is a point.
        let click = |pos: BlockPos| {
            json!({
                "event": "block.broken", "player": ALEX, "level": LEVEL, "pos": pos,
                "block": {"id": "minecraft:chest"}, "tool": null
            })
        };
        game.send(click(chest.up(1)));
        assert_eq!(treasure(), Some(chest));
        game.send(click(chest));
        assert_eq!(treasure(), None);
        assert!(game.take_calls().iter().any(|c| c["op"] == "score.add" && c["holder"] == ALEX.to_string()));

        // One that is gone is replaced.
        compass(&mut game, home);
        let chest = treasure();
        game.reply("world.block", |_| Ok(json!({"id": "minecraft:air"})));
        compass(&mut game, home);
        assert_ne!(treasure(), chest);
    }
}
