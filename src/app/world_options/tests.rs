//! A world's options from each place it can be opened: the create screen,
//! the command line, a dedicated server, a save and a guest's join.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::json;
use voxelcraft::lan::{Connection, Packet};
use voxelcraft::mods::Installed;
use voxelcraft::optimize;

use super::*;
use crate::app::mods::tests::Folder;
use crate::app::server::tests::test_config;
use crate::app::startup::WorldData;
use crate::app::title::worlds::summary;
use crate::app::{App, Game};
use crate::world::block::Block;
use crate::world::storage::Storage;
use crate::world::terrain::Dimension;
use crate::world::world_type::{BONUS_CHEST_KEY, Layer, STRUCTURES_KEY, StructureSet, StructureSets, TYPE_KEY};

fn args(options: &[&str]) -> Args {
    crate::parse_args_from(options.iter().map(|a| a.to_string())).unwrap()
}

fn level(props: &[(&str, &str)]) -> LevelInfo {
    let props = props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    LevelInfo { seed: 1, player: None, props }
}

/// A flat world nothing else in these tests makes: without structures, of
/// two layers, in a desert.
fn sandy() -> WorldOptions {
    WorldOptions {
        kind: WorldKind::Flat(FlatSettings {
            layers: vec![Layer::new(1, Block::BEDROCK), Layer::new(5, Block::SANDSTONE)],
            biome: BiomeName::parse("desert").unwrap(),
            lakes: false,
            features: true,
            structures: Some(StructureSets::of(&[StructureSet::DesertPyramids])),
        }),
        structures: false,
    }
}

const SANDY: &str = r#"{"biome":"desert","features":true,"layers":[{"block":"bedrock","height":1},{"block":"sandstone","height":5}],"structure_overrides":"desert_pyramids"}"#;

#[test]
fn the_command_line_names_a_type() {
    let of = |text: &str| args(&["--world-type", text]).world_type.unwrap();
    assert_eq!(of("normal"), WorldKind::Default);
    assert_eq!(of("minecraft:large_biomes"), WorldKind::LargeBiomes);
    assert_eq!(of("amplified"), WorldKind::Amplified);
    assert_eq!(of("debug_all_block_states"), WorldKind::Debug);
    assert_eq!(of("single_biome_surface"), WorldKind::SingleBiome(BiomeName::PLAINS));
    assert_eq!(
        of("single_biome_surface=dark_forest"),
        WorldKind::SingleBiome(BiomeName::parse("dark_forest").unwrap())
    );
    assert_eq!(of("flat"), WorldKind::Flat(FlatSettings::default()));
    assert_eq!(of("flat=redstone_ready"), WorldKind::Flat(flat::preset("redstone_ready").unwrap().settings.clone()));
    let WorldKind::Flat(settings) = of("flat=bedrock,3*stone;desert") else { panic!("flat") };
    assert_eq!(settings.to_text(), "minecraft:bedrock,3*minecraft:stone;minecraft:desert");
    for (bad, why) in [
        ("default", "no world type default"),
        ("single_biome_surface=nowhere", "no biome nowhere"),
        ("amplified=2", "amplified takes no value"),
    ] {
        let e = crate::parse_args_from(["--world-type", bad].map(String::from)).err().unwrap();
        assert!(e.starts_with("--world-type: ") && e.contains(why), "{bad}: {e}");
    }
    // They set up one world, like `--seed`.
    let mut args = args(&["--world-type", "flat", "--no-structures", "--bonusChest"]);
    assert!(args.no_structures && args.bonus_chest);
    args.clear_one_shot();
    assert!(args.world_type.is_none() && !args.no_structures && !args.bonus_chest);
}

/// `DedicatedServerProperties.WorldDimensionData.create` in Java 26.4.1.
#[test]
fn a_servers_type_is_read_as_javas() {
    let of = |id: &str, settings: Value| from_server(id, &settings);
    assert_eq!(of("minecraft:normal", json!({})), Ok(WorldKind::Default));
    assert_eq!(of("large_biomes", json!({})), Ok(WorldKind::LargeBiomes));
    // Ids that are no presets, the names from before 1.19 among them: every
    // text Java can read as an id is looked up as one, so its table of the
    // old names is never reached.
    for id in ["default", "largebiomes", "", "Flat!", "mod:flat"] {
        assert_eq!(of(id, json!({})), Ok(WorldKind::Default), "{id}");
    }
    // Settings are a flat world's only, and without layers they are the
    // preset's own.
    assert_eq!(of("amplified", serde_json::from_str(SANDY).unwrap()), Ok(WorldKind::Amplified));
    assert_eq!(of("flat", json!({})), Ok(WorldKind::Flat(FlatSettings::default())));
    assert_eq!(of("minecraft:flat", serde_json::from_str(SANDY).unwrap()), Ok(sandy().kind));
    // What is wrong with them is left out.
    let settings =
        json!({"biome": "nowhere", "layers": [{"block": "nope", "height": 1}, {"block": "dirt", "height": 2}]});
    let Ok(WorldKind::Flat(read)) = of("flat", settings) else { panic!("flat") };
    assert_eq!((read.to_text().as_str(), read.structures), ("2*minecraft:dirt;minecraft:plains", None));
    let Ok(WorldKind::Flat(read)) = of("flat", json!({"biome": "minecraft:the_end", "layers": []})) else {
        panic!("flat")
    };
    assert_eq!(read.biome.name(), "the_end");
}

#[test]
fn generator_settings_must_be_an_object() {
    assert_eq!(generator_settings(""), Ok(json!({})));
    assert_eq!(generator_settings(r#"{"layers": []}"#), Ok(json!({"layers": []})));
    for bad in ["3;minecraft:bedrock", "[]", "{", "null"] {
        assert!(generator_settings(bad).is_err_and(|e| e.starts_with("generator-settings: ")), "{bad}");
    }
}

#[test]
fn a_saved_world_keeps_its_own_options() {
    let new = crate::app::title::NewWorld {
        name: "w".into(),
        seed: None,
        mode: Default::default(),
        difficulty: Default::default(),
        hardcore: false,
        allow_commands: false,
        rules: Box::default(),
        data_packs: None,
        options: sandy(),
        bonus_chest: true,
    };
    let amplified = args(&["--world-type", "amplified", "--no-structures", "--bonusChest"]);
    // The create screen's, else the command line's, else a default world's.
    assert_eq!(starting(None, Some(&new), &amplified), Ok((Arc::new(sandy()), BonusChest::Pending)));
    let made = WorldOptions { kind: WorldKind::Amplified, structures: false };
    assert_eq!(starting(None, None, &amplified), Ok((Arc::new(made), BonusChest::Pending)));
    assert_eq!(starting(None, None, &args(&[])), Ok((Arc::default(), BonusChest::Off)));
    // A saved world's are its own, whatever else is asked for.
    let old = level(&[]);
    assert_eq!(starting(Some(&old), Some(&new), &amplified), Ok((Arc::default(), BonusChest::Off)));
    let mut saved = level(&[(BONUS_CHEST_KEY, "placed")]);
    sandy().to_props(&mut saved.props);
    assert_eq!(starting(Some(&saved), None, &amplified), Ok((Arc::new(sandy()), BonusChest::Placed)));
}

/// What a level file says beyond a default world.
fn saved_keys(dir: &std::path::Path) -> BTreeMap<String, String> {
    let keys = [TYPE_KEY, STRUCTURES_KEY, BONUS_CHEST_KEY];
    let mut props = Storage::new(dir).load_level().unwrap().props;
    props.retain(|k, _| keys.contains(&k.as_str()));
    props
}

fn kind_of(game: &Game) -> &WorldOptions {
    game.world.generator.options()
}

#[test]
fn a_world_with_options_is_made_saved_listed_and_reopened() {
    let f = Folder::new("world-options");
    let installed = Arc::new(Installed::none());
    let start = |options: &[&str]| {
        let args = args(&[&["--screenshot", "unused.png"][..], options].concat());
        let level = crate::app::read_level(&Storage::new(f.0.join("world")), false).unwrap();
        let data = WorldData::open(&Storage::new(f.0.join("world")), level, None, &installed).unwrap();
        Game::start(f.shell(installed.clone(), true), &args, &f.0, "world", None, data)
    };
    let mut game =
        start(&["--world-type", &format!("flat={}", "bedrock,5*sandstone;desert"), "--no-structures", "--bonusChest"]);
    let options = kind_of(&game).clone();
    let WorldKind::Flat(settings) = &options.kind else { panic!("flat") };
    assert_eq!(settings.to_text(), "minecraft:bedrock,5*minecraft:sandstone;minecraft:desert");
    assert!(!options.structures);
    assert_eq!(game.bonus_chest, BonusChest::Pending);
    // The levels that run in the background, and a trip.
    let nether = game.open_level(Dimension::Nether);
    let g = &game.levels[nether].world.generator;
    assert_eq!((g.dimension, &**g.options()), (Dimension::Nether, &options));
    assert!(g.is_flat() && !g.allows(StructureSet::NetherComplexes));
    game.save();
    drop(game);

    let world = f.0.join("world");
    let keys = saved_keys(&world);
    assert_eq!(keys[TYPE_KEY], options.kind.to_json().to_string());
    assert_eq!((keys[STRUCTURES_KEY].as_str(), keys[BONUS_CHEST_KEY].as_str()), ("false", "pending"));
    let listed = summary(&f.0, "world").unwrap();
    assert_eq!((listed.options.as_ref(), listed.bonus_chest), (Ok(&options), true));

    // Reopened, whatever the command line says, and saved again.
    let mut game = start(&["--world-type", "amplified"]);
    assert_eq!((kind_of(&game), game.bonus_chest), (&options, BonusChest::Pending));
    game.bonus_chest = BonusChest::Placed;
    game.save();
    drop(game);
    assert_eq!(saved_keys(&world)[TYPE_KEY], keys[TYPE_KEY]);
    assert_eq!(start(&[]).bonus_chest, BonusChest::Placed);

    // Optimize World leaves them as they are.
    optimize::run(&world, false, &optimize::Progress::default()).unwrap();
    assert_eq!(saved_keys(&world)[TYPE_KEY], keys[TYPE_KEY]);
}

/// Neither key nor change for a world of Java's own defaults.
#[test]
fn a_default_world_says_nothing_of_its_options() {
    let f = Folder::new("default-options");
    let installed = Arc::new(Installed::none());
    let args = args(&["--screenshot", "unused.png", "--world-type", "normal"]);
    let data = WorldData::open(&Storage::new(f.0.join("world")), None, None, &installed).unwrap();
    let mut game = Game::start(f.shell(installed, true), &args, &f.0, "world", None, data);
    assert_eq!(kind_of(&game), &WorldOptions::default());
    game.save();
    assert!(saved_keys(&f.0.join("world")).is_empty());
    let listed = summary(&f.0, "world").unwrap();
    assert_eq!((listed.options, listed.bonus_chest), (Ok(WorldOptions::default()), false));
}

/// A world of a later version, or one of a biome this version doesn't
/// know, is refused before anything is written, on every way in.
#[test]
fn a_world_that_cannot_be_read_stays_closed() {
    let f = Folder::new("unknown-options");
    let world = f.0.join("world");
    for (key, value) in [
        (TYPE_KEY, r#"{"type":"minecraft:caves"}"#.to_string()),
        (TYPE_KEY, "flat".to_string()),
        (TYPE_KEY, WorldKind::SingleBiome(BiomeName::PLAINS).to_json().to_string().replace("plains", "sky_isles")),
        (STRUCTURES_KEY, "maybe".to_string()),
    ] {
        Storage::new(&world).save(&level(&[("name", "Odd"), (key, &value)]), &[]).unwrap();
        let before = std::fs::read(world.join("level.txt")).unwrap();
        let mut app = App::new(args(&[]), f.0.clone());
        let e = app.prepare_world("world", None, false, false, &Installed::none()).err().expect("refused");
        assert!(matches!(e, crate::app::startup::OpenFailure::Access(_)), "the ordinary error screen: {e:?}");
        let said = e.message();
        assert!(said.starts_with("Can't open \"world\": ") && said.contains(key), "{said}");
        assert!(crate::app::server::open(&args(&["--server"]), test_config(&f.0)).is_none(), "a server");
        assert!(optimize::run(&world, false, &optimize::Progress::default()).is_err_and(|e| e.contains(key)));
        assert_eq!(std::fs::read(world.join("level.txt")).unwrap(), before, "{value}: nothing was changed");
        // Still in the list, where it can be deleted.
        assert!(summary(&f.0, "world").unwrap().options.is_err_and(|e| e.contains(key)));
    }
}

/// A server's own world and a guest in it: the same options in every
/// dimension, at the join and after a trip.
#[test]
fn a_servers_world_reaches_its_guests() {
    let f = Folder::new("server-options");
    let mut config = test_config(&f.0);
    config.level_type = "minecraft:flat".into();
    config.generator_settings = serde_json::from_str(SANDY).unwrap();
    config.generate_structures = false;
    config.bonus_chest = true;
    let args = args(&["--server"]);
    let mut host = crate::app::server::open(&args, config).unwrap();
    assert_eq!((kind_of(&host), host.bonus_chest), (&sandy(), BonusChest::Pending));
    drop(host.lan.host.take());
    drop(host);
    // Its properties are for a new world: this one keeps what it is.
    let mut host = crate::app::server::open(&args, test_config(&f.0)).unwrap();
    assert_eq!((kind_of(&host), host.bonus_chest), (&sandy(), BonusChest::Pending));

    let installed = Arc::new(Installed::none());
    let mut guest = f.guest(&mut host, "Alex", installed);
    assert_eq!(kind_of(&guest), &sandy());
    assert_eq!(guest.world.generator.sea_level(), -63);
    host.run_console_command("execute in minecraft:the_nether run tp Alex 8 100 8");
    let until = Instant::now() + Duration::from_secs(60);
    while guest.dimension != Dimension::Nether {
        assert!(Instant::now() < until, "Alex reaches the Nether");
        // As `Game::server_step`.
        host.poll_lan();
        let centers = host.agents.chunk_loading_positions(&host.gamerules);
        host.world.set_player_centers(&centers);
        host.world.update_background();
        host.tick();
        host.send_lan_state();
        guest.poll_lan();
        assert!(guest.lan.lost.is_none(), "{:?}", guest.lan.lost);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((guest.world.generator.dimension, kind_of(&guest)), (Dimension::Nether, &sandy()));

    // Another guest's first packet carries them too.
    let mut bo = Connection::connect(host.lan.host.as_ref().unwrap().address, "Bo").unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    let options = loop {
        assert!(Instant::now() < until, "Bo is welcomed");
        host.poll_lan();
        let welcome = bo.poll().unwrap().into_iter().find_map(|p| match p {
            Packet::Welcome { options, .. } => Some(options),
            _ => None,
        });
        if let Some(options) = welcome {
            break options;
        }
    };
    assert_eq!(*options, sandy());
}

/// A server doesn't make a world it can't generate, or start on settings
/// Java wouldn't read.
#[test]
fn a_server_refuses_a_world_it_cannot_make() {
    let f = Folder::new("server-refuses");
    let mut config = test_config(&f.0);
    config.level_type = "flat".into();
    // More layers than its level file could hold.
    let layers: Vec<Value> = (0..2000).map(|_| json!({"block": "stone", "height": 1})).collect();
    config.generator_settings = json!({"biome": "minecraft:warped_forest", "layers": layers});
    assert!(crate::app::server::open(&args(&["--server"]), config).is_none());
    assert!(!f.0.join("world/level.txt").exists());
}
