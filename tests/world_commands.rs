//! v1.7 Track 5 (DEF-03): Java 26.3's `/worldborder`, `/tick`,
//! `/forceload`, `/fillbiome`, `/place` and `/spreadplayers`, run in a
//! headless game, and the level data they save. Messages come from the
//! 26.3 client's `en_us.json`; see
//! `docs/verification/2026-12-07-v1.7-track-5-world-commands.md`.
use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Reply, Server};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::tick_rate::TickRate;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::border::WorldBorder;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo", in an empty sky over generated ground.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    rate: TickRate,
}

impl Game {
    fn new() -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
        };
        for _ in 0..10_000 {
            world.update(FEET);
            if loaded(&world) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(loaded(&world));
        let host = PlayerSession::new(PlayerId::HOST, FEET);
        let guest = PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0);
        Self {
            world,
            entities: Entities::new(1),
            rules: GameRules::default(),
            players: vec![("Ada", host), ("Bo", guest)],
            rate: TickRate::default(),
        }
    }

    fn run_with(&mut self, line: &str, level: PermissionLevel, tick_rate: bool) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        if tick_rate {
            server.tick_rate = Some(&mut self.rate);
        }
        server.run(0, level, line)
    }

    fn run(&mut self, line: &str) -> Reply {
        self.run_with(line, PermissionLevel::Owners, true)
    }

    /// The feedback of a command that works.
    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    /// The first error line of one that doesn't.
    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run(line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    /// Saves and reloads the level's extras, as a world reopened.
    fn reopen(&mut self) -> BTreeMap<String, String> {
        let mut props = BTreeMap::new();
        self.world.save_level_extras(&mut props);
        self.world.border = WorldBorder::default();
        self.world.forced.clear();
        self.world.biome_edits = Default::default();
        self.world.load_level_extras(&props);
        props
    }
}

#[test]
fn worldborder_says_what_java_says() {
    let mut g = Game::new();
    assert_eq!(g.ok("worldborder get"), "The world border is currently 59999968 block(s) wide");
    assert_eq!(g.ok("worldborder set 100"), "Set the world border to 100.0 block(s) wide");
    assert_eq!(g.err("worldborder set 100"), "Nothing changed. The world border is already that size");
    assert_eq!(g.err("worldborder set 0.5"), "World border cannot be smaller than 1 block wide");
    assert!(
        g.err("worldborder set 60000000").starts_with("Double must not be more than 5.9999968E7"),
        "Brigadier's bound, in Java's double form"
    );
    assert_eq!(g.ok("worldborder add 50 10s"), "Growing the world border to 150.0 block(s) wide over 10.00 second(s)");
    assert_eq!(g.world.border.lerp_target(), 150.0);
    assert_eq!(g.world.border.lerp_time(), 200);
    assert_eq!(g.ok("worldborder set 20 1s"), "Shrinking the world border to 20.0 block(s) wide over 1.00 second(s)");
    // Whole numbers are block centres (`Vec2Argument`'s `centerCorrect`).
    assert_eq!(g.ok("worldborder center 0 0"), "Set the center of the world border to 0.50, 0.50");
    assert_eq!(g.err("worldborder center 0 0"), "Nothing changed. The world border is already centered there");
    assert_eq!(g.ok("worldborder center 1.25 -3"), "Set the center of the world border to 1.25, -2.50");
    assert_eq!(g.ok("worldborder damage amount 1"), "Set the world border damage to 1.00 per block each second");
    assert_eq!(g.err("worldborder damage amount 1"), "Nothing changed. The world border damage is already that amount");
    assert_eq!(g.ok("worldborder damage buffer 2.5"), "Set the world border damage buffer to 2.50 block(s)");
    assert_eq!(
        g.err("worldborder damage buffer 2.5"),
        "Nothing changed. The world border damage buffer is already that distance"
    );
    assert_eq!(g.ok("worldborder warning distance 9"), "Set the world border warning distance to 9 block(s)");
    assert_eq!(
        g.err("worldborder warning distance 9"),
        "Nothing changed. The world border warning is already that distance"
    );
    assert_eq!(g.ok("worldborder warning time 30s"), "Set the world border warning time to 30.00 second(s)");
    assert_eq!(
        g.err("worldborder warning time 30s"),
        "Nothing changed. The world border warning is already that amount of time"
    );
    // Gamemasters may change it; players may not even see it.
    assert!(g.run_with("worldborder get", PermissionLevel::Gamemasters, true).errors.is_empty());
    assert!(!g.run_with("worldborder get", PermissionLevel::All, true).errors.is_empty());
}

#[test]
fn the_border_saves_with_the_level_and_old_worlds_get_javas_default() {
    let mut g = Game::new();
    // An old world's level file has no border: Java's default.
    let mut props = BTreeMap::new();
    g.world.save_level_extras(&mut props);
    assert!(props.is_empty(), "a new level's defaults stay out of its file");
    g.world.load_level_extras(&BTreeMap::new());
    assert_eq!(g.world.border, WorldBorder::default());
    assert_eq!(g.world.border.size(), 59_999_968.0);
    g.ok("worldborder center 100 -40");
    g.ok("worldborder set 64");
    g.ok("worldborder add 32 5s");
    g.ok("worldborder damage amount 0.5");
    g.ok("worldborder damage buffer 1");
    g.ok("worldborder warning distance 3");
    g.ok("worldborder warning time 10s");
    for _ in 0..20 {
        g.world.border.tick();
    }
    let before = g.world.border.clone();
    let props = g.reopen();
    assert!(props.contains_key("world_border"));
    let after = &g.world.border;
    assert_eq!(after.center(), (100.5, -39.5));
    assert_eq!((after.lerp_target(), after.lerp_time()), (96.0, before.lerp_time()));
    assert!((after.size() - before.size()).abs() < 1e-9, "a moving border reloads where it was");
    assert_eq!((after.damage_per_block, after.safe_zone), (0.5, 1.0));
    assert_eq!((after.warning_blocks, after.warning_time), (3, 200));
    // A damaged entry is the default border, as Java's codec failing is.
    let mut bad = BTreeMap::new();
    bad.insert("world_border".to_string(), "{\"center_x\":1e99}".to_string());
    g.world.load_level_extras(&bad);
    assert_eq!(g.world.border, WorldBorder::default());
}

#[test]
fn the_border_blocks_building_outside_it() {
    let mut g = Game::new();
    g.ok("worldborder center 8 8");
    g.ok("worldborder set 10");
    assert!(g.world.border.contains_block(IVec3::new(8, 150, 8)));
    assert!(g.world.border.contains_block(IVec3::new(13, 150, 8)));
    assert!(!g.world.border.contains_block(IVec3::new(14, 150, 8)));
    assert!(!g.world.border.contains_block(IVec3::new(8, 150, 2)));
}

#[test]
fn tick_says_what_java_says() {
    let mut g = Game::new();
    let reply = g.run_with("tick query", PermissionLevel::Owners, false);
    assert_eq!(reply.errors, ["The tick rate can't be changed here"]);
    let query = g.ok("tick query");
    let lines: Vec<&str> = query.lines().collect();
    assert_eq!(lines[0], "The game is running normally");
    assert_eq!(lines[1], "Target tick rate: 20.0 per second.");
    assert!(lines[2].starts_with("Average time per tick: ") && lines[2].ends_with("ms (Target: 50.0ms)"));
    assert!(lines[3].starts_with("Percentiles: P50: ") && lines[3].ends_with(". Sample: 100"), "{query}");
    assert_eq!(g.ok("tick rate 40"), "Set the target tick rate to 40.0 per second");
    assert_eq!(g.rate.rate(), 40.0);
    assert!(g.err("tick rate 0.5").starts_with("Float must not be less than 1.0"));
    assert_eq!(g.err("tick step"), "Unable to step the game - the game must be frozen first");
    assert_eq!(g.err("tick step stop"), "No tick step in progress");
    assert_eq!(g.ok("tick freeze"), "The game is frozen");
    assert!(g.rate.frozen());
    assert!(g.ok("tick query").starts_with("The game is frozen\n"));
    assert_eq!(g.ok("tick step"), "Stepping 1 tick(s)");
    assert_eq!(g.ok("tick step 2s"), "Stepping 40 tick(s)");
    assert_eq!(g.ok("tick step stop"), "Interrupted the current tick step");
    assert_eq!(g.ok("tick unfreeze"), "The game is running normally");
    assert_eq!(g.err("tick sprint stop"), "No tick sprint in progress");
    assert_eq!(g.ok("tick sprint 100"), "The game is sprinting");
    assert!(g.rate.sprinting());
    assert_eq!(g.ok("tick sprint 5"), "Interrupted the current tick sprint\nThe game is sprinting");
    assert!(g.ok("tick query").starts_with("The game is sprinting\nTarget tick rate: 40.0 per second (ignored"));
    assert_eq!(g.ok("tick sprint stop"), "Interrupted the current tick sprint");
    // Freezing ends a sprint.
    g.ok("tick sprint 100");
    g.ok("tick freeze");
    assert!(!g.rate.sprinting() && g.rate.frozen());
    // `/tick` is an admin's command.
    assert!(!g.run_with("tick query", PermissionLevel::Gamemasters, true).errors.is_empty());
    assert!(g.run_with("tick query", PermissionLevel::Admins, true).errors.is_empty());
}

#[test]
fn forceload_says_what_java_says_and_saves() {
    let mut g = Game::new();
    assert_eq!(g.err("forceload query"), "No force loaded chunks were found in minecraft:overworld");
    assert_eq!(g.ok("forceload add 0 0"), "Marked chunk [0, 0] in minecraft:overworld to be force loaded");
    assert_eq!(g.err("forceload add 0 0"), "No chunks were marked for force loading");
    assert_eq!(g.ok("forceload query"), "A force loaded chunk was found in minecraft:overworld at: [0, 0]");
    assert_eq!(
        g.ok("forceload add -20 -20 20 5"),
        "Marked 11 chunks in minecraft:overworld from [-2, -2] to [1, 0] to be force loaded"
    );
    // Listed in `ChunkPos.pack` order: by z, then by x as unsigned.
    assert_eq!(
        g.ok("forceload query"),
        "12 force loaded chunks were found in minecraft:overworld at: [0, -2], [1, -2], [-2, -2], [-1, -2], \
         [0, -1], [1, -1], [-2, -1], [-1, -1], [0, 0], [1, 0], [-2, 0], [-1, 0]"
    );
    assert_eq!(g.ok("forceload query 5 5"), "Chunk at [0, 0] in minecraft:overworld is marked for force loading");
    assert_eq!(
        g.err("forceload query 100 5"),
        "Chunk at [6, 0] in minecraft:overworld is not marked for force loading"
    );
    assert_eq!(
        g.err("forceload add 0 0 1000 1000"),
        "Too many chunks in the specified area (maximum 256, but specified 3969)"
    );
    assert_eq!(g.err("forceload add 30000000 0"), "That position is out of this world!");
    assert_eq!(g.ok("forceload remove 0 0"), "Unmarked chunk [0, 0] in minecraft:overworld for force loading");
    assert_eq!(g.err("forceload remove 0 0"), "No chunks were removed from force loading");
    let props = g.reopen();
    assert!(props.contains_key("forced_chunks"));
    assert_eq!(g.world.forced.len(), 11);
    assert!(g.world.forced.contains(&(-2, -2)) && !g.world.forced.contains(&(0, 0)));
    assert_eq!(g.ok("forceload remove all"), "Unmarked all force loaded chunks in minecraft:overworld");
    assert!(g.reopen().is_empty(), "nothing forced: nothing saved");
    assert!(g.world.forced.is_empty());
}

const NOT_LOADED: &str = "That position is not loaded";

/// Marks the chunk at `x`, 1000 and returns an x two chunks before it, the
/// last its ticket holds (`ChunkMap.FORCED_TICKET_LEVEL` is 31, a full
/// chunk's level 33). Nothing has loaded that land, as when `/forceload`
/// marked more than one command may load.
fn beside_a_mark(g: &mut Game, x: i32) -> i32 {
    g.world.force_chunks([(x >> 4, 1000 >> 4)]);
    assert!(!g.world.column_loaded(x, 1000) && !g.world.column_loaded(x - 32, 1000));
    x - 32
}

/// Java's `BlockPosArgument.getLoadedBlockPos` and `Level.hasChunkAt` ask
/// for the chunk's ticket (`ServerChunkCache.hasChunk`), and the read that
/// follows loads it. Nothing streams between these commands, as on a paused
/// server.
#[test]
fn every_command_reaches_the_land_forceload_keeps() {
    let mut g = Game::new();
    g.ok("setblock 0 150 0 gold_block");
    assert_eq!(g.err("setblock 1000 200 1000 stone"), NOT_LOADED);
    assert!(!g.world.column_loaded(1000, 1000), "nothing keeps it loaded");
    // What each says of the sky at X, 200, 1000.
    let works = [
        ("setblock X 200 1000 stone", "Changed the block at X, 200, 1000"),
        ("fill X 200 1000 X 202 1000 stone", "Successfully filled 3 block(s)"),
        ("clone 0 150 0 0 150 0 X 200 1000", "Successfully cloned 1 block(s)"),
        ("clone X 200 1000 X 200 1000 0 150 0", "Successfully cloned 1 block(s)"),
        (
            "fillbiome X 200 1000 X 200 1000 mushroom_fields",
            "1 biome entry/entries set between X, 200, 1000 and X, 200, 1000",
        ),
        ("compute block X 200 1000 integer 5", "Number provider returned value 5"),
        ("execute if block X 200 1000 air", "Test passed"),
        ("execute if biome X 200 1000 #is_overworld", "Test passed"),
        ("execute if blocks 1 150 0 1 150 0 X 200 1000 all", "Test passed. Count: 1"),
        ("execute positioned X 0 1000 positioned over world_surface unless block ~ ~-1 ~ air", "Test passed"),
    ];
    let refuses = [
        ("data get block X 200 1000", "The target block is not a block entity"),
        ("execute if data block X 200 1000 Items", "The target block is not a block entity"),
        ("item replace block X 200 1000 container.0 with stone", "Target position X, 200, 1000 is not a container"),
        ("loot insert X 200 1000 mine 0 150 0", "Target position X, 200, 1000 is not a container"),
        ("loot spawn 0 150 0 mine X 200 1000", "Block Air has no loot table"),
        ("place structure village_plains X 200 1000", "Failed to place structure"),
    ];
    let lines = works.iter().map(|w| (w, true)).chain(refuses.iter().map(|r| (r, false)));
    for (i, (&(line, answer), works)) in lines.enumerate() {
        g.run("setblock 0 150 0 gold_block");
        let x = beside_a_mark(&mut g, 2048 + 1024 * i as i32);
        let [line, answer] = [line, answer].map(|text| text.replace('X', &x.to_string()));
        assert_eq!(if works { g.ok(&line) } else { g.err(&line) }, answer, "{line}");
        assert!(g.world.column_loaded(x, 1000), "{line}");
    }
    // The first mark's ticket ends with chunk 130, at 2095, and the storage
    // column it is in at 2111.
    assert_eq!(g.ok("setblock 2111 200 1000 stone"), "Changed the block at 2111, 200, 1000");
    assert_eq!(g.err("setblock 2112 200 1000 stone"), NOT_LOADED);
    // `PlaceCommand.placeFeature` wants the chunks round the feature's too
    // (`checkLoaded`), and a mark doesn't hold a third one.
    let x = beside_a_mark(&mut g, 50_016);
    assert_eq!(g.err(&format!("place feature minecraft:oak {x} 200 1000")), NOT_LOADED);
    let inside = x + 16;
    let placed = format!("Placed \"minecraft:oak\" at {inside}, 200, 1000");
    assert_eq!(g.ok(&format!("place feature minecraft:oak {inside} 200 1000")), placed);
}

/// Streams as a level does each tick, until all its tickets hold is in. Two
/// ticks let go of what commands only read (`TicketType.UNKNOWN`).
fn stream(g: &mut Game) {
    let mut tickets = voxelcraft::world::tickets::Tickets::default();
    tickets.set_forced(&g.world.forced);
    g.world.set_tickets(&tickets);
    g.world.set_tickets(&tickets);
    let started = std::time::Instant::now();
    g.world.update(FEET);
    while !g.world.kept_columns_missing().is_empty() {
        assert!(started.elapsed().as_secs() < 120, "kept land streams in");
        std::thread::sleep(std::time::Duration::from_millis(2));
        g.world.update(FEET);
    }
}

/// `FillCommand` and `ExecuteCommand.checkRegions` look at the corners
/// alone: reading what lies between them loads it, though nothing holds it.
/// `CloneCommands` wants all of it held (`Level.hasChunksAt`).
#[test]
fn fill_and_if_blocks_load_what_lies_between_two_marks() {
    let mut g = Game::new();
    for x in [1000, 1200] {
        g.ok(&format!("forceload add {x} 1000"));
    }
    let between = IVec3::new(1100, 200, 1000);
    assert_eq!(g.err("setblock 1100 200 1000 stone"), NOT_LOADED);
    assert_eq!(g.err("clone 1000 200 1000 1200 200 1000 1000 210 1000"), NOT_LOADED);
    assert_eq!(g.ok("execute if blocks 1000 200 1000 1200 200 1000 1000 210 1000 all"), "Test passed. Count: 201");
    assert_eq!(g.world.get_block(between), Some(Block::AIR));
    // It goes again, as nothing keeps it, and takes its blocks with it.
    stream(&mut g);
    assert_eq!(g.world.get_block(between), None);
    assert_eq!(g.ok("fill 1000 200 1000 1200 200 1000 stone"), "Successfully filled 201 block(s)");
    assert_eq!(g.world.get_block(between), Some(Block::STONE));
    stream(&mut g);
    assert_eq!(g.err("execute if block 1100 200 1000 stone"), NOT_LOADED);
    g.ok("forceload add 1100 1000");
    assert_eq!(g.ok("execute if block 1100 200 1000 stone"), "Test passed");
}

/// The outermost chunks a mark can be on: its ticket reaches past the last
/// position, and what it holds there is made as anywhere.
#[test]
fn a_mark_at_the_corner_of_the_world_holds_its_land() {
    let mut g = Game::new();
    for (x, z) in [(29_999_999, 29_999_999), (-30_000_000, -30_000_000)] {
        g.ok(&format!("forceload add {x} {z}"));
        assert!(g.world.kept_columns_missing().is_empty());
        g.ok(&format!("setblock {x} 200 {z} stone"));
    }
    assert_eq!(g.err("forceload add 30000000 0"), "That position is out of this world!");
}

/// `ServerLevel.setChunkForced`. A chunk's whole land is in when the command
/// returns, and the chunks themselves of the most one command may mark. Land
/// stays while it is marked and goes once it isn't, and only what is in
/// memory is `loaded` to `/execute`.
#[test]
fn forceload_loads_all_it_marks_and_remove_lets_it_go() {
    let mut g = Game::new();
    g.ok("forceload add -1000 1000");
    assert!(g.world.kept_columns_missing().is_empty(), "the two chunks round it too");
    g.ok("forceload remove all");
    assert_eq!(g.err("execute if loaded 1000 200 1000"), "Test failed");
    // Sixteen chunks each way, half a storage column off.
    g.ok("forceload add 1008 1008 1263 1263");
    assert_eq!(g.world.forced.len(), 256);
    for x in (1008..1264).step_by(16) {
        for z in (1008..1264).step_by(16) {
            assert!(g.world.column_loaded(x, z), "{x}, {z}");
        }
    }
    assert!(g.world.column_loaded(1263, 1263));
    assert_eq!(g.ok("execute if loaded 1000 200 1000"), "Test passed", "the same storage column");
    stream(&mut g);
    assert_eq!(g.ok("setblock 1100 200 1100 stone"), "Changed the block at 1100, 200, 1100");
    g.ok("forceload remove all");
    stream(&mut g);
    assert_eq!(g.err("execute if loaded 1100 200 1100"), "Test failed");
    assert_eq!(g.err("setblock 1100 200 1100 dirt"), NOT_LOADED);
}

#[test]
fn fillbiome_sets_cells_and_saves() {
    let mut g = Game::new();
    let at = IVec3::new(1, 141, 1);
    let generated = g.world.biome_name_at(at);
    assert_ne!(generated, "mushroom_fields");
    // v1.9 Track 7: Java 26.4 sets every block of the box (26.3 set the
    // 4 x 4 x 4 cells whose corners were in it).
    assert_eq!(
        g.ok("fillbiome 0 140 0 7 147 7 minecraft:mushroom_fields"),
        "512 biome entry/entries set between 0, 140, 0 and 7, 147, 7"
    );
    assert_eq!(g.world.biome_name_at(at), "mushroom_fields");
    assert_eq!(g.world.biome_name_at(IVec3::new(8, 141, 1)), generated, "only the box changes");
    assert_eq!(g.err("fillbiome 0 140 0 7 147 7 minecraft:mushroom_fields"), "No biome entries were changed");
    assert_eq!(g.err("fillbiome 0 140 0 7 147 7 desert replace minecraft:badlands"), "No biome entries were changed");
    assert_eq!(
        g.ok("fillbiome 0 140 0 3 143 3 desert replace #minecraft:is_overworld"),
        "64 biome entry/entries set between 0, 140, 0 and 3, 143, 3"
    );
    assert_eq!(g.world.biome_name_at(at), "desert");
    assert_eq!(g.ok("fillbiome 2 141 1 2 141 1 plains"), "1 biome entry/entries set between 2, 141, 1 and 2, 141, 1");
    assert_eq!(g.world.biome_name_at(IVec3::new(2, 141, 1)), "plains");
    assert_eq!(g.world.biome_name_at(IVec3::new(3, 141, 1)), "desert", "one block");
    assert!(
        g.err("fillbiome 0 140 0 7 147 7 minecraft:nowhere")
            .starts_with("Can't find element 'minecraft:nowhere' of type 'minecraft:worldgen/biome'")
    );
    assert!(
        g.err("fillbiome 0 140 0 7 147 7 desert replace #minecraft:nowhere")
            .starts_with("Can't find tag 'minecraft:nowhere' of type 'minecraft:worldgen/biome'")
    );
    g.rules.set("max_block_modifications", "100").unwrap();
    assert_eq!(
        g.err("fillbiome 0 140 0 7 147 7 desert"),
        "Too many blocks in the specified volume (maximum 100, but specified 512)"
    );
    assert_eq!(g.err("fillbiome 1000 140 1000 1003 140 1003 desert"), "That position is not loaded");
    let props = g.reopen();
    assert!(props.contains_key(voxelcraft::world::biome_edits::KEY));
    assert_eq!(g.world.biome_name_at(at), "desert");
    assert_eq!(g.world.biome_name_at(IVec3::new(5, 141, 1)), "mushroom_fields");
    assert_eq!(g.world.biome_name_at(IVec3::new(2, 141, 1)), "plains", "a block edit saves");
}

#[test]
fn place_feature_places_what_the_generator_has() {
    let mut g = Game::new();
    assert_eq!(
        g.err("place feature minecraft:no_such_feature 8 150 8"),
        "There is no feature with type \"minecraft:no_such_feature\""
    );
    assert_eq!(
        g.err("place jigsaw minecraft:village/plains/town_centers minecraft:missing_anchor 7 8 150 8"),
        "Failed to generate jigsaw"
    );
    assert_eq!(
        g.err("place jigsaw demo:no_pool demo:bottom 1 8 150 8"),
        "There is no template pool with type \"demo:no_pool\""
    );
    assert_eq!(g.err("place structure minecraft:village_plains 8 150 8"), "Failed to place structure");
    assert_eq!(
        g.err("place template minecraft:igloo/top 8 150 8 none none 1.0 0 strict"),
        "There is no template with ID \"minecraft:igloo/top\""
    );
    assert!(g.err("place jigsaw minecraft:a minecraft:b 21").starts_with("Integer must not be more than 20"));
    // Like Java's, a configured feature has no placement checks: a tree
    // grows in mid-air, on the dirt its trunk places under itself.
    assert_eq!(g.ok("place feature minecraft:oak 8 150 8"), "Placed \"minecraft:oak\" at 8, 150, 8");
    assert_ne!(g.world.get_block(IVec3::new(8, 150, 8)), Some(Block::AIR));
    assert_eq!(g.err("place feature minecraft:oak 1000 150 1000"), "That position is not loaded");
}

#[test]
fn spreadplayers_says_what_java_says() {
    let mut g = Game::new();
    let reply = g.run("spreadplayers 8 8 1 12 false @a");
    assert_eq!(reply.errors, Vec::<String>::new());
    let text = reply.feedback.join("\n");
    assert!(text.starts_with("Spread 2 entity/entities around 8.5, 8.5 with an average distance of "), "{text}");
    assert!(text.ends_with(" block(s) apart"), "{text}");
    for (_, session) in &g.players {
        let p = session.player.pos;
        assert!((p.x - 8.5).abs() <= 12.0 && (p.z - 8.5).abs() <= 12.0, "{p}");
        assert_eq!(p.x.fract().abs(), 0.5, "on a block's centre");
        // Where the ground is loaded, it is safe to stand on.
        if let Some(below) = g.world.get_block(IVec3::new(p.x.floor() as i32, p.y as i32 - 1, p.z.floor() as i32)) {
            assert!(below.is_solid() && !below.is_fluid(), "{p}: on safe ground");
        }
    }
    // Teams: every player without a team is one, so both land together.
    let text = g.ok("spreadplayers 8 8 1 12 true @a");
    // Java's average: two entities on one spot sum two `Double.MAX_VALUE`s.
    assert_eq!(text, "Spread 1 team(s) around 8.5, 8.5 with an average distance of Infinity block(s) apart");
    assert_eq!(g.players[0].1.player.pos, g.players[1].1.player.pos);
    assert!(
        g.err("spreadplayers 8 8 1000 1 false @a")
            .starts_with("Could not spread 2 entity/entities around 8.5, 8.5 (too many entities for space"),
    );
    assert!(g.err("spreadplayers 8 8 1 0 false @a").starts_with("Float must not be less than 1.0"));
    assert_eq!(
        g.err("spreadplayers 8 8 1 12 under -100 false @a"),
        format!("Invalid maxHeight -100; expected higher than world minimum {}", g.world.min_y())
    );
}
