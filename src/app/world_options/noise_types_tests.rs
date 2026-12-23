//! v1.14 Track 15: Large Biomes, Amplified and Single Biome worlds played
//! as a game: made from the command line, started on their land, changed,
//! saved and opened again.

use std::time::{Duration, Instant};

use glam::IVec3;
use voxelcraft::mods::Installed;

use super::*;
use crate::app::Game;
use crate::app::mods::tests::Folder;
use crate::app::startup::WorldData;
use crate::world::block::Block;
use crate::world::storage::Storage;
use crate::world::terrain::{Dimension, Generation, Generator};

/// The desktop game on the folder's world, with these options.
fn start(f: &Folder, options: &[&str]) -> Game {
    let installed = Arc::new(Installed::none());
    let line = [&["--screenshot", "unused.png", "--seed", "12345"][..], options].concat();
    let args = crate::parse_args_from(line.iter().map(|a| a.to_string())).unwrap();
    let storage = Storage::new(f.0.join("world"));
    let level = crate::app::read_level(&storage, false).unwrap();
    let data = WorldData::open(&storage, level, None, &installed).unwrap();
    Game::start(f.shell(installed, true), &args, &f.0, "world", None, data)
}

/// The blocks of the columns round the player, once they have loaded.
fn land(game: &mut Game) -> (IVec3, Vec<Block>) {
    let feet = game.session.player.pos.floor().as_ivec3();
    let cells: Vec<IVec3> = (-3..=3)
        .flat_map(|x| (-3..=3).map(move |z| (x * 4, z * 4)))
        .flat_map(|(x, z)| (-24..8).map(move |y| IVec3::new(x, y, z)))
        .map(|d| feet + d)
        .collect();
    let deadline = Instant::now() + Duration::from_secs(120);
    while cells.iter().any(|&c| game.world.get_block(c).is_none()) {
        assert!(Instant::now() < deadline, "the land round {feet} loads");
        game.world.update(game.session.player.pos);
        std::thread::sleep(Duration::from_millis(2));
    }
    (feet, cells.iter().map(|&c| game.world.get_block(c).unwrap()).collect())
}

fn console(game: &mut Game, line: &str) -> String {
    game.run_console_command(line).iter().map(|t| t.to_string()).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_noise_types_are_played_saved_and_reopened() {
    for (text, biome) in [
        ("large_biomes", None),
        ("amplified", None),
        ("single_biome_surface=cherry_grove", Some("cherry_grove")),
        ("single_biome_surface=dripstone_caves", Some("dripstone_caves")),
        ("single_biome_surface=crimson_forest", Some("crimson_forest")),
        ("single_biome_surface=the_end", Some("the_end")),
        ("single_biome_surface=the_void", Some("the_void")),
    ] {
        let f = Folder::new(&format!("noise-{}", text.replace('=', "-")));
        let mut game = start(&f, &["--world-type", text]);
        let options = (**game.world.generator.options()).clone();
        assert_eq!(options.kind, parse_type(text).unwrap());
        let (feet, before) = land(&mut game);
        // On dry land, or on the tree that grew there (`PlayerSpawnFinder`).
        let at = [-1, 0, 1].map(|y| game.world.get_block(feet + IVec3::Y * y).unwrap());
        let ground = game.world.generator.column(feet.x, feet.z).height;
        assert!(feet.y > ground && ground >= game.world.generator.sea_level(), "{text}: {feet} over {ground}");
        assert!(at[0].is_solid() && !at[1..].iter().any(|b| b.is_fluid()), "{text}: {:?}", at.map(Block::name));

        // `LocateCommand` finds the world's one biome where it stands, and
        // no other.
        if let Some(biome) = biome {
            let here = console(&mut game, &format!("locate biome {biome}"));
            assert!(here.starts_with(&format!("The nearest minecraft:{biome} is at [")), "{here}");
            assert!(here.ends_with("(0 blocks away)"), "{here}");
            let other = console(&mut game, "locate biome plains");
            assert_eq!(
                other, "Could not find a biome of type \"minecraft:plains\" within a reasonable distance",
                "{text}"
            );
        }

        // Something built on it stays, and the land round it comes back.
        let built = feet + IVec3::new(2, 3, 1);
        assert!(game.world.set_block(built, Block::GLOWSTONE));
        game.save();
        drop(game);
        let mut game = start(&f, &["--world-type", "flat"]);
        assert_eq!(**game.world.generator.options(), options, "{text}: its own, whatever the command line says");
        assert_eq!(land(&mut game), (feet, before), "{text}");
        assert_eq!(game.world.get_block(built), Some(Block::GLOWSTONE), "{text}");
        // Its Nether is an ordinary one.
        let nether = game.open_level(Dimension::Nether);
        let g = &game.levels[nether].world.generator;
        let ordinary = Generator::with_generation(12345, Dimension::Nether, Generation::LATEST);
        assert_eq!(g.nether_biome(100, 100), ordinary.nether_biome(100, 100));
    }
}

/// `/execute if biome` and a location predicate name a biome of another
/// dimension in a world made of it, flat or not.
#[test]
fn conditions_name_the_one_biome_of_a_world() {
    let flat = |biome: &str| format!("flat=minecraft:bedrock,2*minecraft:dirt;minecraft:{biome}");
    let single = |biome: &str| format!("single_biome_surface={biome}");
    for (kind, biome) in [
        (single("the_end"), "the_end"),
        (single("crimson_forest"), "crimson_forest"),
        (flat("nether_wastes"), "nether_wastes"),
        (flat("small_end_islands"), "small_end_islands"),
    ] {
        let f = Folder::new(&format!("conditions-{biome}"));
        let mut game = start(&f, &["--world-type", &kind]);
        let (feet, _) = land(&mut game);
        for (named, answer) in [(biome, "Test passed"), ("plains", "Test failed")] {
            let place = format!("execute positioned {} {} {}", feet.x, feet.y, feet.z);
            let id = format!("minecraft:{named}");
            let predicate = format!(r#"{{type:"minecraft:location_check",predicate:{{biomes:"{id}"}}}}"#);
            assert_eq!(console(&mut game, &format!("{place} if biome ~ ~ ~ {id}")), answer, "{kind}: {named}");
            assert_eq!(console(&mut game, &format!("{place} if predicate {predicate}")), answer, "{kind}: {named}");
        }
    }
}
