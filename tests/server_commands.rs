//! v1.4 Track 5: Java 26.3's target selectors, `/execute` and the commands
//! built on them, run in a headless game. Messages come from the 26.3
//! client's `en_us.json`; see
//! `docs/verification/2026-12-03-v1.4-track-5-commands.md`.
mod common;

use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{self, LevelRef, Output, PlayerRef, Reply, Server, TitleChange};
use voxelcraft::entity::tags::Tags;
use voxelcraft::entity::{Ctx, Entities, MobKind, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::session::stats::Custom;
use voxelcraft::simulation::effects::Effect;
use voxelcraft::simulation::lighting::SpawnLight;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

/// A host "Ada" and a guest "Bo", in an empty sky.
struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
    level: PermissionLevel,
    outputs: Vec<Output>,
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
            level: PermissionLevel::Owners,
            outputs: Vec::new(),
        }
    }

    fn run_as(&mut self, player: usize, line: &str) -> Reply {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let players = players.collect();
        let levels =
            vec![LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities }];
        let mut server = Server::new(players, Dimension::Overworld, levels, &self.rules, 7);
        let reply = server.run(player, self.level, line);
        self.outputs = std::mem::take(&mut server.outputs);
        reply
    }

    /// The feedback of a command that works.
    #[track_caller]
    fn ok(&mut self, line: &str) -> String {
        let reply = self.run_as(0, line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        reply.feedback.join("\n")
    }

    /// The first error line of one that doesn't.
    #[track_caller]
    fn err(&mut self, line: &str) -> String {
        let reply = self.run_as(0, line);
        assert!(reply.feedback.is_empty(), "{line}: {reply:?}");
        reply.errors.first().unwrap_or_else(|| panic!("{line} worked")).clone()
    }

    fn spawn(&mut self, kind: MobKind, x: f64) {
        self.entities.spawn(kind, FEET + DVec3::X * x);
    }

    fn session(&mut self, i: usize) -> &mut PlayerSession {
        &mut self.players[i].1
    }
}

#[test]
fn selectors_find_who_java_would() {
    let mut g = Game::new();
    g.spawn(MobKind::Zombie, 2.0);
    g.spawn(MobKind::Zombie, 6.0);
    g.spawn(MobKind::Cow, 3.0);
    let count = |g: &mut Game, s: &str| {
        let reply = g.run_as(0, &format!("execute if entity {s}"));
        match reply.feedback.first() {
            Some(line) => line.strip_prefix("Test passed. Count: ").unwrap().parse::<i32>().unwrap(),
            None => {
                assert_eq!(reply.errors, ["Test failed"], "{s}");
                0
            }
        }
    };
    for (selector, n) in [
        ("@e", 5),
        ("@a", 2),
        ("@p", 1),
        ("@r", 1),
        ("@s", 1),
        ("@n", 1),
        ("Ada", 1),
        ("Nobody", 0),
        ("@e[type=zombie]", 2),
        ("@e[type=minecraft:zombie,distance=..3]", 1),
        ("@e[type=!zombie]", 3),
        ("@e[type=!player,limit=2,sort=nearest]", 2),
        ("@e[type=#undead]", 2),
        ("@a[name=Bo]", 1),
        ("@a[name=!Bo]", 1),
        ("@a[gamemode=creative]", 0),
        ("@a[level=0]", 2),
        ("@a[level=1..]", 0),
        ("@e[type=zombie,x=8.5,y=150,z=8.5,distance=5..7]", 1),
        ("@e[x=10,y=149,z=8,dx=1,dy=2,dz=1,type=!player]", 2),
        ("@e[tag=a]", 0),
        ("@e[tag=]", 5),
    ] {
        assert_eq!(count(&mut g, selector), n, "{selector}");
    }
}

#[test]
fn selector_errors_are_javas() {
    let mut g = Game::new();
    for (line, error) in [
        ("kill @x", "Unknown selector type '@x'"),
        ("kill @e[foo=1]", "Unknown option 'foo'"),
        ("kill @e[type=nothing]", "Invalid or unknown entity type 'minecraft:nothing'"),
        ("kill @e[type=zombie]", "No entity was found"),
        ("gamemode creative Nobody", "No player was found"),
        ("xp query @a levels", "Only one player is allowed, but the provided selector allows more than one"),
        ("damage @e 1", "Only one entity is allowed, but the provided selector allows more than one"),
        (
            "gamemode creative @e",
            "Only players may be affected by this command, but the provided selector includes entities",
        ),
        ("kill @e[distance=-1]", "Distance cannot be negative"),
        ("kill @e[limit=0]", "Limit must be at least 1"),
        ("kill @e[type=cow", "Expected end of options"),
    ] {
        assert_eq!(g.err(line), error, "{line}");
    }
    let reply = g.run_as(0, "kill @e[foo=1]");
    assert_eq!(reply.errors.len(), 2, "the context follows: {reply:?}");
    assert!(reply.errors[1].ends_with("<--[HERE]"), "{reply:?}");
}

#[test]
fn players_without_permission_have_no_commands() {
    let mut g = Game::new();
    g.level = PermissionLevel::All;
    for line in [
        "title @a clear",
        "execute as @a run kill",
        "fill 8 150 8 8 150 8 stone",
        "clone 8 150 8 8 150 8 9 150 8",
        "advancement grant @s everything",
        "damage @s 1",
        "particle flame",
        "playsound block.bell.use",
        "tag @s add a",
        "recipe give @s *",
        "kill @e",
    ] {
        assert_eq!(g.err(line), "Unknown or incomplete command. See below for error", "{line}");
    }
    // `/execute` runs only what its player may.
    g.level = PermissionLevel::Gamemasters;
    g.ok("execute run say hi");
    // The host's world settings stay the host's.
    let reply = g.run_as(1, "execute run difficulty hard");
    assert_eq!(reply.errors, ["This command is host-only"]);
}

#[test]
fn execute_moves_its_source() {
    let mut g = Game::new();
    g.ok("execute positioned 10 151 10 run setblock ~ ~ ~ stone");
    assert_eq!(g.world.get_block(IVec3::new(10, 151, 10)), Some(Block::STONE));
    g.ok("execute as Bo at @s run setblock ~ ~1 ~ dirt");
    assert_eq!(g.world.get_block(IVec3::new(12, 151, 8)), Some(Block::DIRT));
    g.ok("execute align xyz positioned ~2 ~ ~ run setblock ~ ~ ~ glass");
    assert_eq!(g.world.get_block(IVec3::new(10, 150, 8)), Some(Block::GLASS));
    // South is +Z; `^ ^ ^2` follows the rotation.
    g.ok("execute rotated 0 0 run setblock ^ ^ ^2 glass");
    assert_eq!(g.world.get_block(IVec3::new(8, 150, 10)), Some(Block::GLASS));
    g.ok("execute facing entity Bo feet run setblock ^ ^ ^3 glass");
    assert_eq!(g.world.get_block(IVec3::new(11, 150, 8)), Some(Block::GLASS));
    g.ok("execute anchored eyes run setblock ^ ^ ^ glass");
    assert_eq!(g.world.get_block(IVec3::new(8, 151, 8)), Some(Block::GLASS));
    g.ok("execute positioned over world_surface run setblock ~ ~ ~ stone");
    assert_eq!(g.world.get_block(IVec3::new(8, 152, 8)), Some(Block::STONE));
    assert_eq!(g.err("execute in the_nether run setblock ~ ~ ~ stone"), "That position is not loaded");
    assert_eq!(g.err("execute in nowhere run say a"), "Unknown dimension 'minecraft:nowhere'");
    assert_eq!(g.err("execute align xx run say a"), "Invalid swizzle: expected combination of 'x', 'y' and 'z'");
    // Forked sources run once each.
    g.ok("execute as @a run say hi");
    let said: Vec<_> = g.outputs.iter().map(|o| o.broadcast().map(std::borrow::Cow::into_owned)).collect();
    assert_eq!(said, [Some("[Ada] hi".to_string()), Some("[Bo] hi".to_string())]);
    // An empty selection ends the chain without an error.
    assert_eq!(g.ok("execute as @e[type=cow] run say hi"), "");
    assert!(g.outputs.is_empty());
}

#[test]
fn execute_positioned_over_counts_the_water_in_leaves_but_skips_thick_snow() {
    let mut g = Game::new();
    g.ok("setblock 8 143 8 stone");
    g.ok("setblock 8 145 8 oak_leaves[waterlogged=true] strict");
    g.ok("setblock 8 149 8 oak_leaves strict");
    g.ok("setblock 8 155 8 snow[layers=8] strict");
    g.ok("execute positioned over motion_blocking_no_leaves run setblock ~ ~ ~ glass");
    assert_eq!(g.world.get_block(IVec3::new(8, 146, 8)), Some(Block::GLASS));
    g.ok("execute positioned over motion_blocking run setblock ~ ~ ~ dirt");
    assert_eq!(g.world.get_block(IVec3::new(8, 150, 8)), Some(Block::DIRT));
}

#[test]
fn execute_tests_its_conditions() {
    let mut g = Game::new();
    g.ok("fill 10 150 8 11 150 8 stone");
    for (condition, holds) in [
        ("block 10 150 8 stone", true),
        ("block 10 150 8 #minecraft:base_stone_overworld", true),
        ("block 10 150 8 dirt", false),
        ("dimension overworld", true),
        ("dimension the_end", false),
        ("loaded 8 150 8", true),
        ("loaded 100000 150 8", false),
        ("biome 8 150 8 the_end", false),
    ] {
        let reply = g.run_as(0, &format!("execute if {condition}"));
        assert_eq!(reply.errors.is_empty(), holds, "if {condition}: {reply:?}");
        let reply = g.run_as(0, &format!("execute unless {condition}"));
        assert_eq!(reply.errors.is_empty(), !holds, "unless {condition}: {reply:?}");
    }
    assert_eq!(g.ok("execute if blocks 10 150 8 10 150 8 11 150 8 all"), "Test passed. Count: 1");
    assert_eq!(g.err("execute if blocks 10 150 8 10 150 8 12 150 8 all"), "Test failed");
    assert_eq!(g.err("execute unless entity @a"), "Test failed. Count: 2");
    assert_eq!(
        g.err("execute if blocks -16 144 -16 31 159 31 -16 144 -16 all"),
        "Too many blocks in the specified area (maximum 32768, but specified 36864)"
    );
    g.ok("execute if block 10 150 8 stone unless entity @e[type=cow] run setblock 10 150 8 dirt");
    assert_eq!(g.world.get_block(IVec3::new(10, 150, 8)), Some(Block::DIRT));
    // v1.5: Track 2 runs scores and Track 3 the other store targets.
    assert_eq!(g.err("execute if score a b matches 1"), "Unknown scoreboard objective 'b'");
    assert_eq!(g.err("execute store result score a b run say a"), "Unknown scoreboard objective 'b'");
    assert_eq!(
        g.err("execute store result block 10 150 8 a int 1 run say a"),
        "The target block is not a block entity"
    );
}

#[test]
fn fill_follows_its_modes_and_limit() {
    let mut g = Game::new();
    let at = |g: &Game, x, y, z| g.world.get_block(IVec3::new(x, y, z)).unwrap();
    assert_eq!(g.ok("fill 1 150 1 3 152 3 stone hollow"), "Successfully filled 26 block(s)");
    assert_eq!((at(&g, 1, 150, 1), at(&g, 2, 151, 2)), (Block::STONE, Block::AIR));
    assert_eq!(g.err("fill 1 150 1 3 152 3 stone hollow"), "No blocks were filled");
    assert_eq!(g.ok("fill 1 150 1 3 152 3 dirt replace air"), "Successfully filled 1 block(s)");
    assert_eq!(g.err("fill 1 150 1 3 152 3 glass keep"), "No blocks were filled");
    assert_eq!(g.ok("fill 1 150 1 4 150 1 glass keep"), "Successfully filled 1 block(s)");
    assert_eq!((at(&g, 1, 150, 1), at(&g, 4, 150, 1)), (Block::STONE, Block::GLASS));
    // Destroy breaks even blocks that will be put back in the same state.
    // Both synchronous breaks and deferred placements contribute to one fill.
    assert_eq!(g.ok("fill 1 150 1 4 150 1 stone destroy"), "Successfully filled 4 block(s)");
    assert!((1..=4).all(|x| at(&g, x, 150, 1) == Block::STONE));
}

#[test]
fn fill_keeps_outlines_and_properties() {
    let mut g = Game::new();
    let at = |g: &Game, x, y, z| g.world.get_block(IVec3::new(x, y, z)).unwrap();
    g.ok("fill 1 150 1 3 152 3 dirt");
    assert_eq!(g.ok("fill 1 150 1 3 152 3 stone outline"), "Successfully filled 26 block(s)");
    assert_eq!(at(&g, 2, 151, 2), Block::DIRT);
    g.ok("fill 5 150 1 5 150 1 oak_log[axis=x]");
    assert_eq!(g.ok("execute if block 5 150 1 oak_log[axis=x]"), "Test passed");
    assert_eq!(g.err("execute if block 5 150 1 oak_log[axis=y]"), "Test failed");
    g.ok("setblock 5 151 1 oak_stairs[facing=east,half=top]");
    assert_eq!(g.ok("execute if block 5 151 1 oak_stairs[half=top,facing=east]"), "Test passed");
    assert_eq!(g.err("setblock 5 151 1 stone[axis=x]"), "Block minecraft:stone does not have property 'axis'");
    assert_eq!(
        g.err("setblock 5 151 1 oak_log[axis=q]"),
        "Block minecraft:oak_log does not accept 'q' for axis property"
    );
    assert_eq!(g.err("setblock 5 151 1 nothing"), "Unknown block type 'minecraft:nothing'");
    assert_eq!(
        g.err("fill -16 144 -16 31 159 31 stone"),
        "Too many blocks in the specified area (maximum 32768, but specified 36864)"
    );
    g.rules.set("max_block_modifications", "8").unwrap();
    assert_eq!(
        g.err("fill 1 150 1 3 150 3 stone"),
        "Too many blocks in the specified area (maximum 8, but specified 9)"
    );
    assert_eq!(g.err("fill 1 150 1 3 1000 3 stone"), "That position is out of this world!");
    assert_eq!(g.err("fill 1 150 1 100000 150 3 stone"), "That position is not loaded");
}

#[test]
fn clone_reports_its_final_writes_after_clearing_barriers_and_copying_timers() {
    let mut g = Game::new();
    // CloneCommands counts only successful writes after the temporary
    // barriers. Placing that same barrier again is a no-op in LevelChunk.
    g.ok("setblock 1 150 1 barrier");
    g.ok("setblock 1 150 2 stone");
    assert_eq!(g.err("clone 1 150 1 1 150 1 1 150 2 move"), "No blocks were cloned");
    assert_eq!(g.world.get_block(IVec3::new(1, 150, 1)), Some(Block::AIR));
    assert_eq!(g.world.get_block(IVec3::new(1, 150, 2)), Some(Block::BARRIER));

    // copyAreaFrom runs before the count check, on the entire box.
    g.ok("setblock 1 150 3 composter[level=7]");
    g.ok("setblock 1 150 4 composter[level=7] strict");
    assert_eq!(g.err("clone 1 150 3 1 150 3 1 150 4 filtered stone"), "No blocks were cloned");
    for _ in 0..20 {
        g.world.tick_redstone();
    }
    assert_eq!(g.world.get_block(IVec3::new(1, 150, 4)), Some(voxelcraft::world::composter::state(8)));
}

#[test]
fn a_strict_wall_copy_keeps_its_post_setting_until_a_neighbour_update() {
    use glam::IVec2;
    use voxelcraft::world::{region::RegionStore, wall_states};

    let root = common::world_dir("commands", "strict-wall");
    let mut g = Game::new();
    let (store, _) = RegionStore::open(root.join("regions"), true).unwrap();
    g.world.attach_regions(store, Some(Default::default()), 0, true);
    let raised = Block::COBBLESTONE_WALL.with_water(true);
    let lowered = wall_states::with_up(raised, false);
    let walls = |g: &Game| [2, 6, 10].map(|x| g.world.get_block(IVec3::new(x, 150, 2)).unwrap());
    // An isolated wall normally has its post up. Only the ordinary
    // clone should recalculate it here.
    g.ok("setblock 2 150 2 cobblestone_wall[up=false,waterlogged=true] strict");
    g.ok("clone 2 150 2 2 150 2 6 150 2 strict");
    g.ok("clone 2 150 2 2 150 2 10 150 2");
    assert_eq!(walls(&g), [lowered, lowered, raised]);
    g.ok("setblock 7 150 2 stone strict");
    assert_eq!(walls(&g), [lowered, lowered, raised]);

    g.world.unload_test_column(IVec2::ZERO);
    g.world.flush_regions().unwrap();
    assert!(!g.world.is_loaded(IVec3::new(6, 150, 2)));
    g.world.load_test_column(IVec2::ZERO, 64);
    assert_eq!(walls(&g), [lowered, lowered, raised]);
    g.ok("setblock 7 150 2 air");
    assert_eq!(walls(&g), [lowered, raised, raised]);
    drop(g);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_block_command_makes_its_golem_visible_to_the_next_selector() {
    let mut g = Game::new();
    g.ok("setblock 8 150 1 carved_pumpkin strict");
    for (i, command) in
        ["setblock 1 150 1 carved_pumpkin", "fill 1 150 1 1 150 1 jack_o_lantern", "clone 8 150 1 8 150 1 1 150 1"]
            .into_iter()
            .enumerate()
    {
        g.ok("fill 1 148 1 1 149 1 snow_block");
        g.ok("setblock 1 150 1 carved_pumpkin strict");
        assert_eq!(g.entities.mobs.len(), i);
        g.ok("setblock 1 150 1 air");
        g.ok(command);
        assert_eq!(g.world.get_block(IVec3::new(1, 150, 1)), Some(Block::AIR));
        assert_eq!(g.entities.mobs.len(), i + 1);
        g.ok("execute if entity @e[type=snow_golem]");
    }
}

#[test]
fn setblock_rechecks_a_supplied_column_unless_the_write_is_strict() {
    use voxelcraft::world::bubble::UP;
    let mut g = Game::new();
    g.ok("setblock 1 150 1 bubble_column[drag=false]");
    g.ok("setblock 1 150 3 bubble_column[drag=false] strict");
    let cells = |g: &Game| [1, 3].map(|z| g.world.get_block(IVec3::new(1, 150, z)).unwrap());
    for _ in 0..4 {
        g.world.tick_redstone();
    }
    assert_eq!(cells(&g), [UP, UP]);
    g.world.tick_redstone();
    assert_eq!(cells(&g), [Block::WATER, UP]);
}

#[test]
fn cloned_water_and_bubble_columns_keep_their_remaining_block_ticks_on_reload() {
    use voxelcraft::world::bubble::{DOWN, UP};

    let mut g = Game::new();
    let tick = |g: &mut Game, n| {
        for _ in 0..n {
            g.world.tick_redstone();
        }
    };
    let cells = |g: &Game| [1, 2, 3].map(|z| g.world.get_block(IVec3::new(1, 150, z)).unwrap());
    g.ok("setblock 1 149 1 soul_sand");
    g.ok("setblock 1 150 1 water");
    tick(&mut g, 7);
    g.ok("clone 1 149 1 1 150 1 1 149 2 strict");
    // A normal copy starts its own 20-tick delay before copyAreaFrom.
    g.ok("clone 1 149 1 1 150 1 1 149 3");
    let saved = g.world.redstone_to_string();
    g.world.load_redstone(&saved);
    tick(&mut g, 12);
    assert_eq!(cells(&g), [Block::WATER; 3]);
    tick(&mut g, 1);
    assert_eq!(cells(&g), [UP, UP, Block::WATER]);
    tick(&mut g, 7);
    assert_eq!(cells(&g), [UP; 3]);
    g.ok("setblock 1 149 1 magma_block");
    tick(&mut g, 2);
    g.ok("clone 1 149 1 1 150 1 1 149 2 strict");
    let saved = g.world.redstone_to_string();
    g.world.load_redstone(&saved);
    tick(&mut g, 2);
    assert_eq!(cells(&g), [UP; 3]);
    tick(&mut g, 1);
    assert_eq!(cells(&g), [DOWN, DOWN, UP]);
}

#[test]
fn cloning_a_path_checks_the_roof_that_replaces_the_barrier() {
    let mut g = Game::new();
    g.ok("setblock 1 150 1 dirt_path");
    g.ok("clone 1 150 1 1 151 1 1 150 2");
    // Even a real roof next to the temporary barrier is gone before
    // the copied air sends its shape update to the path below.
    g.ok("setblock 1 151 3 stone");
    g.ok("clone 1 150 1 1 151 1 1 150 3");
    g.world.tick_redstone();
    for z in [2, 3] {
        assert_eq!(g.world.get_block(IVec3::new(1, 150, z)), Some(Block::DIRT_PATH));
    }
    // A real change to a solid roof still schedules the one-tick break.
    g.ok("setblock 1 151 3 stone");
    g.world.tick_redstone();
    assert_eq!(g.world.get_block(IVec3::new(1, 150, 3)), Some(Block::DIRT));
}

#[test]
fn clone_restores_a_hoppers_state_after_its_block_entity_data() {
    let mut g = Game::new();
    let dest = IVec3::new(1, 150, 3);
    g.ok("setblock 1 150 1 hopper[facing=down,enabled=true]{Items:[{Slot:2b,id:'minecraft:diamond'}]}");
    g.ok("setblock 1 149 3 redstone_block");
    g.ok("clone 1 150 1 1 150 1 1 150 3");
    assert_eq!(g.world.get_block(dest), g.world.get_block(IVec3::new(1, 150, 1)));
    assert_eq!(g.world.container_stack(dest, 2), Some(Stack::new(Item::DIAMOND, 1)));
    g.ok("setblock 2 150 3 stone");
    assert_ne!(g.world.get_block(dest), g.world.get_block(IVec3::new(1, 150, 1)));
}

#[test]
fn clone_copies_block_ticks_after_placement_and_keeps_the_first_destination_timer() {
    use voxelcraft::world::composter;
    let mut g = Game::new();
    let tick = |g: &mut Game, n| {
        for _ in 0..n {
            g.world.tick_redstone();
        }
    };
    let levels = |g: &Game, z| [1, 2, 3].map(|x| g.world.get_block(IVec3::new(x, 150, z)).and_then(composter::level));
    // Level 7 finishes after 20 ticks. The right cell will finish first.
    g.ok("setblock 2 150 1 composter[level=7]");
    tick(&mut g, 5);
    g.ok("setblock 1 150 1 composter[level=7]");
    g.ok("setblock 3 150 1 stone");
    tick(&mut g, 5);
    g.ok("clone 1 150 1 2 150 1 1 150 2 strict");
    g.ok("clone 1 150 1 2 150 1 1 150 3");
    // The block filter does not filter LevelTicks.copyAreaFrom. Only a
    // matching block runs the copied tick when its turn comes.
    g.ok("setblock 1 150 4 composter[level=7] strict");
    g.ok("clone 1 150 1 3 150 1 1 150 4 filtered stone");
    // Moving across the source clears both originals. Cell 2 still owns
    // its earlier deadline, and cell 3 receives a copy of that deadline.
    g.ok("clone 1 150 1 2 150 1 2 150 1 strict move");
    tick(&mut g, 9);
    assert_eq!(levels(&g, 1), [None, Some(7), Some(7)]);
    tick(&mut g, 1);
    assert_eq!(levels(&g, 1), [None, Some(8), Some(8)]);
    assert_eq!(levels(&g, 2), [Some(7), Some(8), None]);
    tick(&mut g, 5);
    assert_eq!(levels(&g, 2), [Some(8), Some(8), None]);
    assert_eq!(levels(&g, 4), [Some(8), None, None]);
    // Non-strict onPlace already scheduled both destination composters.
    assert_eq!(levels(&g, 3), [Some(7), Some(7), None]);
    tick(&mut g, 5);
    assert_eq!(levels(&g, 3), [Some(8), Some(8), None]);
}

#[test]
fn clone_copies_blocks_and_contents() {
    let mut g = Game::new();
    g.ok("setblock 1 150 1 chest");
    g.ok("setblock 2 150 1 stone");
    let chest = IVec3::new(1, 150, 1);
    g.world.chest_mut(chest).unwrap().slots[3] = Some(Stack::new(Item::DIAMOND, 5));
    assert_eq!(g.ok("clone 1 150 1 3 150 1 1 155 1"), "Successfully cloned 3 block(s)");
    let copy = g.world.chest(IVec3::new(1, 155, 1)).unwrap();
    assert_eq!(copy.slots[3].map(|s| s.count), Some(5));
    assert_eq!(g.err("clone 1 150 1 3 150 1 2 150 1"), "The source and destination areas cannot overlap");
    assert_eq!(g.ok("clone 1 150 1 3 150 1 1 157 1 masked"), "Successfully cloned 2 block(s)");
    assert_eq!(g.ok("clone 1 150 1 3 150 1 1 158 1 filtered stone"), "Successfully cloned 1 block(s)");
    assert_eq!(g.ok("clone 1 150 1 2 150 1 2 150 1 replace move"), "Successfully cloned 2 block(s)");
    assert_eq!(g.world.get_block(IVec3::new(1, 150, 1)), Some(Block::AIR));
    assert_eq!(g.world.get_block(IVec3::new(3, 150, 1)), Some(Block::STONE));
    assert_eq!(g.world.chest(IVec3::new(2, 150, 1)).unwrap().slots[3].map(|s| s.count), Some(5));
    assert!(g.world.drops.is_empty(), "nothing spilled: {:?}", g.world.drops);
    // Past the build limit a block is lost and not counted, as in Java.
    let top = g.world.max_y() - 1;
    for _ in 0..10_000 {
        g.world.update(FEET.with_y(f64::from(top)));
        if g.world.is_loaded(IVec3::new(5, top, 1)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    g.ok(&format!("fill 5 {} 1 5 {top} 1 stone", top - 1));
    assert_eq!(g.ok(&format!("clone 5 {} 1 5 {top} 1 6 {top} 1", top - 1)), "Successfully cloned 1 block(s)");
}

#[test]
fn tags_are_added_listed_and_removed() {
    let mut g = Game::new();
    g.spawn(MobKind::Cow, 2.0);
    assert_eq!(g.ok("tag @e add red"), "Added tag 'red' to 3 entities");
    assert_eq!(g.err("tag @e add red"), "Target either already has the tag or has too many tags");
    assert_eq!(g.ok("tag @e[type=cow] add blue"), "Added tag 'blue' to Cow");
    assert_eq!(g.ok("tag @e[type=cow] list"), "Cow has 2 tag(s): blue, red");
    assert_eq!(g.ok("tag @a list"), "The 2 entities have 1 total tag(s): red");
    assert_eq!(g.ok("execute if entity @e[tag=red,tag=!blue]"), "Test passed. Count: 2");
    assert_eq!(g.ok("tag Ada remove red"), "Removed tag 'red' from Ada");
    assert_eq!(g.err("tag Ada remove red"), "Target does not have this tag");
    assert_eq!(g.ok("tag Ada list"), "Ada has no tags");
    // A tagged cow is saved with its tags.
    let mut props = std::collections::BTreeMap::new();
    g.entities.save_props(&mut props);
    let mut loaded = Entities::new(2);
    loaded.load_props(&props);
    let cow = loaded.mobs.iter().find(|m| m.kind == MobKind::Cow).expect("the cow");
    assert_eq!(cow.tags.iter().collect::<Vec<_>>(), ["blue", "red"]);
    let saved = g.session(1).tags.serialize();
    assert_eq!(Tags::deserialize(&saved), g.session(1).tags);
}

#[test]
fn advancements_are_granted_and_revoked() {
    let mut g = Game::new();
    let one = "advancement grant @s only story/mine_stone";
    assert_eq!(g.ok(one), "Granted the advancement [Stone Age] to Ada");
    g.ok("advancement grant Bo only nether/all_effects");
    assert!(g.session(1).vitals.xp.level > 0, "its experience comes with it");
    assert_eq!(g.err(one), "Couldn't grant advancement [Stone Age] to Ada as they already have it");
    let all = voxelcraft::advancement::all().len();
    assert_eq!(g.ok("advancement grant @a everything"), format!("Granted {all} advancements to 2 players"));
    assert_eq!(
        g.err("advancement grant @a everything"),
        format!("Couldn't grant {all} advancements to 2 players as they already have them")
    );
    assert_eq!(g.ok("advancement revoke Bo only story/mine_stone"), "Revoked the advancement [Stone Age] from Bo");
    assert!(g.ok("advancement revoke Bo until story/mine_stone").starts_with("Revoked"));
    assert!(g.ok("advancement revoke Ada from story/root").starts_with("Revoked"));
    assert_eq!(
        g.err("advancement grant @s only story/mine_stone nothing"),
        "The advancement [Stone Age] does not contain the criterion 'nothing'"
    );
    assert_eq!(
        g.err("advancement grant @s only nothing"),
        "Can't find element 'minecraft:nothing' of type 'minecraft:advancement'"
    );
}

#[test]
fn printed_damage_uses_javas_plain_and_scientific_ranges() {
    for (input, shown) in [("0.0001", "1.0E-4"), ("0.001", "0.001"), ("9999999", "9999999.0"), ("10000000", "1.0E7")] {
        let mut g = Game::new();
        g.spawn(MobKind::Cow, 2.0);
        assert_eq!(g.ok(&format!("damage @n[type=cow] {input}")), format!("Applied {shown} damage to Cow"));
    }
}

#[test]
fn damage_and_kill_hurt_players_and_mobs() {
    let mut g = Game::new();
    g.spawn(MobKind::Cow, 2.0);
    assert_eq!(g.ok("damage @n[type=cow] 4"), "Applied 4.0 damage to Cow");
    assert_eq!(g.entities.mobs[0].health, 6.0);
    assert_eq!(g.ok("damage Bo 5 minecraft:magic"), "Applied 5.0 damage to Bo");
    assert_eq!(g.session(1).vitals.health, 15.0);
    assert_eq!(g.outputs, [Output::Hurt(PlayerId(1), false)]);
    g.session(1).set_mode(GameMode::Creative);
    assert_eq!(g.err("damage Bo 5"), "Target is invulnerable to the given damage type");
    assert!(g.err("damage Bo 5 nothing").starts_with("Can't find element 'minecraft:nothing'"));
    assert!(g.entities.items.is_empty());
    assert_eq!(g.ok("kill @e[type=cow]"), "Killed Cow");
    assert!(!g.entities.mobs[0].alive());
    g.spawn(MobKind::Zombie, 2.0);
    g.ok("damage @n[type=zombie] 1000 minecraft:player_attack by Bo");
    let ctx = Ctx {
        spawn_light: SpawnLight::NIGHT,
        players: Vec::new(),
        daylight: 0.0,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    };
    g.entities.update(0.05, &g.world, &ctx);
    g.players[1].1.settle_deeds(&mut g.entities);
    assert_eq!(g.session(1).stats.get(Custom::MobKills), 1);
    assert!(!g.entities.items.is_empty(), "the cow's beef");
    g.entities.items.clear();
    assert_eq!(g.ok("kill @a"), "Killed 2 entities");
    assert!(g.session(0).vitals.is_dead() && g.session(1).vitals.is_dead());
    g.entities.drop_from_block(Stack::new(Item::from_block(Block::DIRT), 1), FEET.as_ivec3());
    assert_eq!(g.entities.items.len(), 1);
    assert_eq!(g.ok("kill @e[type=item]"), "Killed Dirt");
    assert!(g.entities.items.is_empty());
}

#[test]
fn items_are_given_and_cleared() {
    let mut g = Game::new();
    assert_eq!(g.ok("give @a dirt 70"), "Gave 70 [Dirt] to 2 players");
    assert_eq!(g.ok("give Bo stone"), "Gave 1 [Stone] to Bo");
    assert_eq!(g.err("give @a dirt 6401"), "Can't give more than 6400 of [Dirt]");
    assert_eq!(g.err("give @a nothing"), "Unknown item 'minecraft:nothing'");
    assert_eq!(g.ok("clear @a dirt 0"), "Found 140 matching item(s) on 2 players");
    assert_eq!(g.ok("clear Ada dirt 5"), "Removed 5 item(s) from player Ada");
    assert_eq!(g.ok("clear Ada"), "Removed 65 item(s) from player Ada");
    assert_eq!(g.err("clear Ada #nothing"), "Unknown item tag 'minecraft:nothing'");
    assert_eq!(g.err("clear Ada"), "No items were found on player Ada");
    assert_eq!(g.ok("clear @a minecraft:stone"), "Removed 1 item(s) from 2 players");
}

#[test]
fn effects_enchantments_and_experience_take_targets() {
    let mut g = Game::new();
    g.spawn(MobKind::Cow, 2.0);
    // v1.9 Track 7: 26.4 passes the number of effects that took to the
    // same English text.
    assert_eq!(g.ok("effect give @e speed 10 1"), "Applied effect 3 to 3 targets");
    assert!(g.entities.mobs[0].effects.has(Effect::Speed));
    assert_eq!(g.ok("effect clear Bo speed"), "Removed effect 1 from Bo");
    assert_eq!(g.err("effect clear Bo"), "Target has no effects to remove");
    assert_eq!(g.ok("effect clear @e"), "Removed every effect from 2 targets");
    assert_eq!(g.err("enchant Bo sharpness"), "Bo is not holding any item");
    // `@s` as a mob names no player.
    assert!(g.run_as(0, "execute as @e[type=cow] run xp query @s levels").feedback.is_empty());
    g.ok("give Bo diamond_sword");
    assert_eq!(g.ok("enchant Bo sharpness 3"), "Applied enchantment Sharpness III to Bo's item");
    assert_eq!(
        g.err("enchant Bo sharpness 6"),
        "6 is higher than the maximum level of 5 supported by that enchantment"
    );
    assert_eq!(g.ok("xp add @a 3 levels"), "Gave 3 experience levels to 2 players");
    assert_eq!(g.ok("xp query Bo levels"), "Bo has 3 experience levels");
    assert_eq!(g.ok("xp set Bo 2 points"), "Set 2 experience points on Bo");
    assert_eq!(
        g.err("xp set Bo 1000 points"),
        "Cannot set experience points above the maximum points for the player's current level"
    );
}

#[test]
fn teleport_includes_the_negative_edges_and_excludes_the_positive_edges() {
    let mut g = Game::new();
    g.ok("tp Bo -30000000.0 -20000000 -30000000.0");
    let corner = DVec3::new(-30_000_000.0, -20_000_000.0, -30_000_000.0);
    assert_eq!(g.session(1).player.pos, corner);
    for coords in
        ["-30000000.01 0 0", "0 -20000000.01 0", "0 0 -30000000.01", "30000000.0 0 0", "0 20000000 0", "0 0 30000000.0"]
    {
        assert_eq!(g.err(&format!("tp Bo {coords}")), "Invalid position for teleport");
        assert_eq!(g.session(1).player.pos, corner);
    }
}

#[test]
fn players_and_mobs_are_moved() {
    let mut g = Game::new();
    g.spawn(MobKind::Cow, 2.0);
    assert_eq!(g.ok("tp Bo Ada"), "Teleported Bo to Ada");
    assert_eq!(g.session(1).player.pos, FEET);
    assert_eq!(g.ok("tp @e[type=cow] 4 151 4"), "Teleported Cow to 4.500000, 151.000000, 4.500000");
    assert_eq!(g.entities.mobs[0].pos, DVec3::new(4.5, 151.0, 4.5));
    assert_eq!(g.ok("tp Bo ~ ~5 ~ facing entity Ada"), "Teleported Bo to 8.500000, 155.000000, 8.500000");
    assert_eq!(g.session(1).player.pos.y, 155.0);
    assert_eq!(g.err("tp Bo 40000000 0 0"), "Invalid position for teleport");
    assert_eq!(g.ok("rotate Bo 90 0"), "Rotated Bo");
    // Java yaw 90 faces west.
    assert!(g.session(1).player.forward().x < -0.99);
    assert_eq!(g.ok("gamemode creative Bo"), "Set Bo's game mode to Creative Mode");
    assert_eq!(g.session(1).mode, GameMode::Creative);
    let told = Output::Chat(PlayerId(1), "Your game mode has been updated to Creative Mode".into());
    assert!(g.outputs.contains(&told));
    assert_eq!(
        g.ok("spawnpoint @a 1 150 2"),
        "Set spawn point to 1, 150, 2 [0.0, 0.0] in minecraft:overworld for 2 players"
    );
    assert_eq!(g.session(1).spawn_point, Some(IVec3::new(1, 150, 2)));
    assert_eq!(g.ok("execute at Bo run summon cow ~ ~ ~"), "Summoned new Cow");
    assert_eq!(g.entities.mobs.len(), 2);
}

#[test]
fn recipes_are_given_and_taken() {
    let mut g = Game::new();
    assert_eq!(g.ok("recipe give Bo oak_planks"), "Unlocked 1 recipe(s) for Bo");
    assert_eq!(g.err("recipe give Bo oak_planks"), "No new recipes were learned");
    assert_eq!(g.ok("recipe take Bo oak_planks"), "Took 1 recipe(s) from Bo");
    assert_eq!(g.err("recipe take Bo oak_planks"), "No recipes could be forgotten");
    assert!(g.ok("recipe give @a *").ends_with(" for 2 players"));
}

#[test]
fn titles_sounds_and_particles_reach_their_players() {
    let mut g = Game::new();
    assert_eq!(g.ok(r#"title Bo title {"text":"Hi ","extra":["there"]}"#), "Showing new title for Bo");
    assert_eq!(g.outputs, [Output::Title(PlayerId(1), TitleChange::Title("Hi there".into()))]);
    assert_eq!(g.ok("title @a times 1s 20 2t"), "Changed title display times for 2 players");
    assert_eq!(g.outputs[0], Output::Title(PlayerId::HOST, TitleChange::Times([20, 20, 2])));
    assert!(g.err("title @a title {").starts_with("Invalid chat component"));
    assert_eq!(g.ok("playsound block.bell.use block Bo"), "Played sound minecraft:block.bell.use to Bo");
    assert!(matches!(&g.outputs[..], [Output::Sound(PlayerId(1), s)] if s.source == 4 && s.volume == 1.0));
    assert_eq!(g.err("playsound block.bell.use block Bo 100 150 8"), "The sound is too far away to be heard");
    g.ok("playsound block.bell.use block Bo 100 150 8 1 1 0.5");
    assert!(matches!(&g.outputs[..], [Output::Sound(_, s)] if s.volume == 0.5 && s.pos.x > 14.0 && s.pos.x < 15.0));
    assert_eq!(g.ok("particle flame ~ ~ ~ 0 0 0 0.1 5"), "Displaying particle minecraft:flame");
    assert_eq!(g.entities.particles.len(), 1);
    assert_eq!(g.err("particle flame 100 150 8"), "The particle was not visible for anybody");
    assert_eq!(g.err("particle nothing"), "Unknown particle: minecraft:nothing");
    g.ok("particle block{block_state:stone} ~ ~ ~");
}

#[test]
fn old_forms_stay_with_the_old_parser() {
    let players = ["Ada".to_string(), "Bo".to_string()];
    for line in ["give dirt 64", "/give @s dirt", "kill", "tp 1 2 3", "recipe oak_planks", "time set day", "xp add 5"] {
        assert!(!commands::handles(line, &players), "{line}");
    }
    for line in ["rotate @s 90 0", "tp @s 1 2 3 facing 4 5 6", "/tp 1 2 3"] {
        assert!(commands::turns(line, &players), "{line}");
    }
    assert!(!commands::turns("time set day", &players));
    for line in [
        "kill @e",
        "give Bo dirt",
        "give @a dirt",
        "/tp Bo Ada",
        "recipe give @s *",
        "setblock ~ ~ ~ stone",
        "effect give Bo speed",
        "execute run say hi",
    ] {
        assert!(commands::handles(line, &players), "{line}");
    }
}

#[test]
fn tab_completes_the_new_syntax() {
    let players = ["Ada".to_string(), "Bo".to_string()];
    for (typed, completed) in [
        ("/tag B", "/tag Bo"),
        ("/tag Bo", "/tag Bo "),
        ("/tag Bo a", "/tag Bo add"),
        ("/execute pos", "/execute positioned"),
        ("/execute as @a run tit", "/execute as @a run title"),
        ("/advancement g", "/advancement grant"),
        ("/advancement grant Bo only story/mine_s", "/advancement grant Bo only story/mine_stone"),
        ("/fill 0 0 0 1 1 1 diamond_b", "/fill 0 0 0 1 1 1 diamond_block"),
        ("/kill @e[ty", "/kill @e[type="),
        ("/kill @e[type=zombie_v", "/kill @e[type=zombie_villager"),
        ("/clear Bo #plan", "/clear Bo #planks"),
        ("/kill @e[type=#und", "/kill @e[type=#undead"),
        ("/particle soul_f", "/particle soul_fire_flame"),
    ] {
        assert_eq!(commands::complete(typed, &players).as_deref(), Some(completed), "{typed}");
    }
    assert_eq!(commands::complete("/ti", &players), None, "the root word is the old completion's");
}

#[test]
fn suggestions_respect_branch_permissions_and_argument_boundaries() {
    use PermissionLevel::{Admins, All, Gamemasters, Owners};
    let options = |line: &str, level| {
        let (start, words) =
            commands::suggestions_with(line, &[], &commands::Known::default(), level, false).unwrap_or_default();
        words.into_iter().map(|word| format!("{}{word}", &line[..start])).collect::<Vec<_>>()
    };
    assert_eq!(options("/random r", All), ["/random roll"]);
    assert!(options("/datapack cr", Admins).is_empty());
    assert!(options("/execute as @a run tick ", Gamemasters).is_empty());
    assert!(options("/return run datapack cr", Admins).is_empty());
    assert_eq!(options("/return run datapack cr", Owners), ["/return run datapack create"]);
    assert!(options("/kill @e[", Gamemasters).iter().any(|s| s == "/kill @e[type="));
    assert_eq!(options("/kill @e[ty", Gamemasters), ["/kill @e[type="]);
    let current = options("/kill @s[", Gamemasters);
    assert!(!current.iter().any(|s| s.ends_with("limit=") || s.ends_with("sort=")));
    assert_eq!(
        options("/kill @e[type=zombie,t", Gamemasters),
        ["/kill @e[type=zombie,tag=", "/kill @e[type=zombie,team="]
    );
    assert_eq!(options("/kill @e[type=!zombie,ty", Gamemasters), ["/kill @e[type=!zombie,type="]);
    assert_eq!(options("/locate biome minecraft:crimson_f", Gamemasters), ["/locate biome minecraft:crimson_forest"]);
    assert_eq!(options("/locate ", Gamemasters), ["/locate biome", "/locate structure"]);
    assert_eq!(options("/place ", Gamemasters), ["/place feature", "/place jigsaw", "/place template"]);
    assert!(
        options("/place jigsaw minecraft:village/plains/town", Gamemasters)
            .iter()
            .any(|s| s == "/place jigsaw minecraft:village/plains/town_centers")
    );
    assert!(options("/place jigsaw ", All).is_empty());
    for name in ["oa", "minecraft:oa"] {
        let offered = options(&format!("/place feature {name}"), Gamemasters);
        assert!(offered.iter().any(|s| s == "/place feature minecraft:oak"));
    }
}

#[test]
fn one_command_does_a_bounded_amount_of_work() {
    let mut g = Game::new();
    for i in 0..300 {
        g.spawn(MobKind::Cow, f64::from(i % 10));
    }
    // 300^3 tests: refused instead of stalling the game.
    let error = g.err("execute as @e as @e as @e run tag @s add a");
    assert!(error.contains("Maximum number of contexts") || error.contains("too much"), "{error}");
    g.rules.set("max_command_forks", "10").unwrap();
    assert_eq!(g.err("execute as @e run say a"), "Maximum number of contexts (10) reached");
}
