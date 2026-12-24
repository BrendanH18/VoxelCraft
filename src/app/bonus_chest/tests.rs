//! The bonus chest of a world made on this machine and of a server's, and
//! that a crash, a reload and an open chest never give it a second one.

use std::sync::Arc;

use glam::IVec3;
use voxelcraft::mods::Installed;

use crate::app::Game;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::test_config;
use crate::app::startup::WorldData;
use crate::world::block::Block;
use crate::world::bonus_chest::LOOT_TABLE;
use crate::world::storage::Storage;
use crate::world::terrain::Dimension;
use crate::world::world_type::{BONUS_CHEST_KEY, BonusChest};

/// Opens the world of `f`, or makes it with the command line's `options`.
fn start(f: &Folder, options: &[&str]) -> Game {
    let args = [&["--screenshot", "unused.png", "--seed", "42"][..], options].concat();
    let args = crate::parse_args_from(args.iter().map(|a| a.to_string())).unwrap();
    let installed = Arc::new(Installed::none());
    let level = crate::app::read_level(&Storage::new(f.0.join("world")), false).unwrap();
    let data = WorldData::open(&Storage::new(f.0.join("world")), level, None, &installed).unwrap();
    Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
}

/// Every chest that has the bonus chest's loot, or had it, around the spawn.
fn chests(game: &Game) -> Vec<IVec3> {
    let spawn = game.world_spawn.div_euclid(IVec3::splat(16)) * 16;
    let world = &game.world;
    let column = |x, z| (world.generator.dimension.min_y()..world.generator.dimension.max_y()).map(move |y| (x, y, z));
    (0..256)
        .flat_map(|i| column(spawn.x + i % 16, spawn.z + i / 16))
        .map(|(x, y, z)| IVec3::new(x, y, z))
        .filter(|&p| world.get_block(p).is_some_and(|b| b.base() == Block::CHEST) && world.sky_exposed(p + IVec3::Y))
        .collect()
}

/// Saves the game's world as a crash would leave it: the land and what is in
/// it on disk, the level file still from before.
fn crash_after_the_land(f: &Folder, mut game: Game) {
    game.save();
    drop(game);
    let level = f.0.join("world/level.txt");
    let text = std::fs::read_to_string(&level).unwrap();
    let old = format!("{BONUS_CHEST_KEY}=placed");
    assert!(text.contains(&old), "{text}");
    std::fs::write(&level, text.replace(&old, &format!("{BONUS_CHEST_KEY}=pending"))).unwrap();
}

#[test]
fn a_new_world_has_one_bonus_chest_for_good() {
    let f = Folder::new("bonus-chest");
    let game = start(&f, &["--bonusChest"]);
    assert_eq!(game.bonus_chest, BonusChest::Placed);
    let [at] = chests(&game)[..] else { panic!("one chest: {:?}", chests(&game)) };
    assert_eq!(at.div_euclid(IVec3::splat(16)).with_y(0), game.world_spawn.div_euclid(IVec3::splat(16)).with_y(0));
    assert_eq!(game.world.container_loot(at).map(|l| l.loot_table).as_deref(), Some(LOOT_TABLE));
    assert!(
        [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
            .iter()
            .any(|&side| game.world.get_block(at + side) == Some(Block::TORCH))
    );
    // The host isn't inside it.
    let feet = game.session.player.pos.floor().as_ivec3();
    assert!(feet != at || game.session.player.pos.y >= f64::from(at.y) + 0.875);

    // It never reached the disk: made again, in the same place.
    drop(game);
    let _ = std::fs::remove_dir_all(f.0.join("world"));
    let game = start(&f, &["--bonusChest"]);
    assert_eq!(chests(&game), [at]);
    // Only the land did.
    crash_after_the_land(&f, game);
    let game = start(&f, &[]);
    assert_eq!((game.bonus_chest, chests(&game)), (BonusChest::Placed, vec![at]));

    // Opened, emptied and taken away, it stays away.
    let mut game = game;
    game.world.unpack_container_loot(at, None);
    assert!(game.world.chest(at).unwrap().slots.iter().any(|s| s.is_some()));
    game.world.set_block(at, Block::AIR);
    game.save();
    drop(game);
    for _ in 0..2 {
        let mut game = start(&f, &["--bonusChest"]);
        for _ in 0..3 {
            game.tick();
        }
        assert_eq!((game.bonus_chest, chests(&game)), (BonusChest::Placed, Vec::new()));
        game.save();
    }
}

/// `WorldCreationUiState.isBonusChest` for a world of this machine, and
/// `Main.createNewWorldData` for a server's, which asks only its option.
#[test]
fn a_hardcore_world_has_one_only_on_a_server() {
    let f = Folder::new("bonus-chest-hardcore");
    let game = start(&f, &["--bonusChest", "--hardcore"]);
    assert_eq!((game.bonus_chest, chests(&game)), (BonusChest::Off, Vec::new()));
    drop(game);

    let f = Folder::new("bonus-chest-server");
    let mut config = test_config(&f.0);
    (config.hardcore, config.bonus_chest) = (true, true);
    let args = crate::parse_args_from(["--server".to_string()]).unwrap();
    let host = crate::app::server::open(&args, config).unwrap();
    assert!(host.hardcore);
    assert_eq!((host.bonus_chest, chests(&host).len()), (BonusChest::Placed, 1));
}

/// A world made in another dimension waits until its Overworld runs.
#[test]
fn a_world_started_in_the_nether_waits_for_its_overworld() {
    let f = Folder::new("bonus-chest-nether");
    let mut game = start(&f, &["--bonusChest", "--dimension", "nether"]);
    game.tick();
    assert_eq!((game.dimension, game.bonus_chest), (Dimension::Nether, BonusChest::Pending));
    game.save();
    drop(game);
    let mut game = start(&f, &[]);
    assert_eq!(game.bonus_chest, BonusChest::Pending, "kept pending on disk");
    let overworld = game.open_level(Dimension::Overworld);
    game.tick();
    assert_eq!(game.bonus_chest, BonusChest::Placed);
    let near = game.world_spawn.div_euclid(IVec3::splat(16)).with_y(0);
    let loot = |p: IVec3| game.levels[overworld].world.container_loot(p).is_some_and(|l| l.loot_table == LOOT_TABLE);
    let column = |i: i32| (-64..320).map(move |y| near * 16 + IVec3::new(i % 16, y, i / 16));
    assert_eq!((0..256).flat_map(column).filter(|&p| loot(p)).count(), 1);
}
